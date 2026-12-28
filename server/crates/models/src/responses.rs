//! OpenAI responses. Some of OpenAI's coding models are only offered this way.

use crate::{Delta, Error, Image, Part, Reply, Request, Result, Role, Stop, Usage, client::Quirks, json::arguments};
use serde_json::{Value, json};

fn picture(image: &Image) -> Value {
    json!({ "type": "input_image", "image_url": format!("data:{};base64,{}", image.mime, image.data) })
}

pub fn body(request: &Request, quirks: &Quirks) -> Value {
    let mut input = vec![];
    for message in request.messages {
        let mut content = vec![];
        for part in &message.parts {
            match (part, message.role) {
                (Part::Text { text }, Role::Assistant) => input.push(json!({ "type": "message", "role": "assistant", "content": [{ "type": "output_text", "text": text }] })),
                (Part::Thinking { raw: Some(raw), .. }, _) if raw["type"] == "reasoning" && !quirks.no_reasoning_back => input.push(raw.clone()),
                (Part::Call { id, name, args, .. }, _) => input.push(json!({ "type": "function_call", "call_id": id, "name": name, "arguments": args.to_string() })),
                (Part::Result { id, name, text, images, .. }, _) => {
                    input.push(json!({ "type": "function_call_output", "call_id": id, "output": text }));
                    if !images.is_empty() && request.model.vision {
                        content.push(json!({ "type": "input_text", "text": format!("The picture from {name}:") }));
                        content.extend(images.iter().map(picture));
                    }
                }
                (Part::Text { text }, _) => content.push(json!({ "type": "input_text", "text": text })),
                (Part::Image(image), _) if request.model.vision => content.push(picture(image)),
                (Part::Image(_), _) => content.push(json!({ "type": "input_text", "text": "[A picture. This model cannot see pictures.]" })),
                _ => {}
            }
        }
        if !content.is_empty() {
            input.push(json!({ "type": "message", "role": "user", "content": content }));
        }
    }
    let mut body = json!({
        "model": request.model.id,
        "instructions": request.system,
        "input": input,
        "stream": true,
        // Nothing is kept on their side. The reasoning comes back sealed, and is sent along again.
        "store": false,
        "include": ["reasoning.encrypted_content"],
        "max_output_tokens": request.model.output,
        "prompt_cache_key": request.session,
    });
    if !request.tools.is_empty() {
        body["tools"] = request.tools.iter().map(|tool| json!({ "type": "function", "name": tool.name, "description": tool.description, "parameters": tool.schema, "strict": false })).collect();
        body["parallel_tool_calls"] = true.into();
    }
    if !quirks.no_effort {
        let mut reasoning = json!({ "summary": "auto" });
        if let Some(effort) = crate::openai::effort(request.effort) {
            reasoning["effort"] = effort.into();
        }
        body["reasoning"] = reasoning;
    }
    body
}

#[derive(Default)]
pub struct Reader {
    items: Vec<Value>,
    writing: Option<(String, usize)>,
    end: Option<Value>,
}

impl Reader {
    pub fn read(&mut self, data: &str, out: &mut Vec<Delta>) -> Result<bool> {
        if data == "[DONE]" {
            return Ok(true);
        }
        let event: Value = serde_json::from_str(data).map_err(|_| Error::Net("It sent something that is not JSON".into()))?;
        match event["type"].as_str().unwrap_or_default() {
            "response.output_text.delta" | "response.refusal.delta" => out.push(Delta::Text(event["delta"].as_str().unwrap_or_default().into())),
            "response.reasoning_summary_text.delta" | "response.reasoning_text.delta" => out.push(Delta::Thinking(event["delta"].as_str().unwrap_or_default().into())),
            "response.reasoning_summary_part.added" => out.push(Delta::Thinking("\n\n".into())),
            "response.output_item.added" if event["item"]["type"] == "function_call" => {
                let name = event["item"]["name"].as_str().unwrap_or_default().to_string();
                out.push(Delta::Call { name: name.clone(), size: 0 });
                self.writing = Some((name, 0));
            }
            "response.function_call_arguments.delta" => {
                if let Some((name, size)) = &mut self.writing {
                    *size += event["delta"].as_str().unwrap_or_default().len();
                    out.push(Delta::Call { name: name.clone(), size: *size });
                }
            }
            "response.output_item.done" => self.items.push(event["item"].clone()),
            "response.completed" | "response.incomplete" => {
                self.end = Some(event["response"].clone());
                return Ok(true);
            }
            "response.failed" => return Err(crate::client::from_event(&event["response"]["error"])),
            "error" => return Err(crate::client::from_event(if event["error"].is_object() { &event["error"] } else { &event })),
            _ => {}
        }
        Ok(false)
    }

    pub fn finish(self) -> Result<Reply> {
        let Some(end) = self.end else { return Err(Error::Net("The answer broke off".into())) };
        let items = if self.items.is_empty() { end["output"].as_array().cloned().unwrap_or_default() } else { self.items };
        let mut parts = vec![];
        let mut stop = Stop::End;
        for item in items {
            match item["type"].as_str().unwrap_or_default() {
                "reasoning" => {
                    let text = item["summary"].as_array().into_iter().flatten().filter_map(|part| part["text"].as_str()).collect::<Vec<_>>().join("\n\n");
                    parts.push(Part::Thinking { text, raw: Some(json!({ "type": "reasoning", "id": item["id"], "summary": item["summary"], "encrypted_content": item["encrypted_content"] })) });
                }
                "message" => {
                    for part in item["content"].as_array().into_iter().flatten() {
                        if part["type"] == "refusal" {
                            stop = Stop::Refused;
                        }
                        if let Some(text) = part["text"].as_str().or_else(|| part["refusal"].as_str()).filter(|text| !text.is_empty()) {
                            parts.push(Part::Text { text: text.into() });
                        }
                    }
                }
                "function_call" => {
                    let (args, bad) = arguments(item["arguments"].as_str().unwrap_or_default());
                    parts.push(Part::Call { id: item["call_id"].as_str().unwrap_or_default().into(), name: item["name"].as_str().unwrap_or_default().into(), args, bad });
                    stop = Stop::Calls;
                }
                _ => {}
            }
        }
        if end["status"] == "incomplete" {
            stop = if end["incomplete_details"]["reason"] == "content_filter" { Stop::Refused } else { Stop::Length };
        }
        let usage = &end["usage"];
        let cached = usage["input_tokens_details"]["cached_tokens"].as_u64().unwrap_or(0);
        Ok(Reply { parts, stop, usage: Usage { input: usage["input_tokens"].as_u64().unwrap_or(0).saturating_sub(cached), cached, written: 0, output: usage["output_tokens"].as_u64().unwrap_or(0) } })
    }
}
