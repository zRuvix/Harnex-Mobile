//! Anthropic messages. Other companies offer their models this way too.

use crate::{Delta, Effort, Error, Image, Part, Reply, Request, Result, Role, Stop, Usage, client::Quirks, json::arguments};
use serde_json::{Value, json};

/// How a model wants to be told to think.
#[derive(PartialEq)]
enum Thinks {
    /// It decides by itself. The effort steers it.
    Itself,
    /// Older ones get a number of tokens.
    Budget,
    /// Somebody else's model: say nothing about it.
    Unknown,
}

fn thinks(id: &str) -> Thinks {
    let id = id.to_lowercase();
    let Some(at) = id.find("claude") else { return Thinks::Unknown };
    let rest = &id[at..];
    let old = ["claude-3", "claude-2", "4-0", "4-1", "4-5", "4.1", "4.5", "sonnet-4-2", "opus-4-2"].iter().any(|old| rest.contains(old));
    if old { Thinks::Budget } else { Thinks::Itself }
}

fn picture(image: &Image) -> Value {
    json!({ "type": "image", "source": { "type": "base64", "media_type": image.mime, "data": image.data } })
}

pub fn body(request: &Request, quirks: &Quirks) -> Value {
    let official = request.endpoint.url.contains("api.anthropic.com");
    let mut messages: Vec<Value> = vec![];
    for message in request.messages {
        let mut content = vec![];
        for part in &message.parts {
            content.push(match part {
                Part::Text { text } if text.trim().is_empty() => continue,
                Part::Text { text } => json!({ "type": "text", "text": text }),
                Part::Image(image) if request.model.vision => picture(image),
                Part::Image(_) => json!({ "type": "text", "text": "[A picture. This model cannot see pictures.]" }),
                Part::Thinking { raw: Some(raw), .. } if !quirks.no_reasoning_back && raw["type"].is_string() => raw.clone(),
                Part::Thinking { .. } => continue,
                Part::Call { id, name, args, .. } => json!({ "type": "tool_use", "id": id, "name": name, "input": args }),
                Part::Result { id, text, images, error, .. } => {
                    let mut inside = vec![json!({ "type": "text", "text": if text.is_empty() { "(nothing)" } else { text } })];
                    if request.model.vision {
                        inside.extend(images.iter().map(picture));
                    }
                    let mut result = json!({ "type": "tool_result", "tool_use_id": id, "content": inside });
                    if *error {
                        result["is_error"] = true.into();
                    }
                    result
                }
            });
        }
        if content.is_empty() {
            content.push(json!({ "type": "text", "text": "(nothing)" }));
        }
        messages.push(json!({ "role": if message.role == Role::User { "user" } else { "assistant" }, "content": content }));
    }
    // The system text with the tools, and the last two things the person or a tool said: that way
    // the next request finds everything up to here in the cache.
    let mark = json!({ "type": "ephemeral" });
    let mut left = 2;
    for message in messages.iter_mut().rev().filter(|message| message["role"] == "user") {
        if let Some(last) = message["content"].as_array_mut().and_then(|content| content.last_mut()) {
            last["cache_control"] = mark.clone();
            left -= 1;
        }
        if left == 0 {
            break;
        }
    }
    let mut body = json!({
        "model": request.model.id,
        "max_tokens": request.model.output,
        "system": [{ "type": "text", "text": request.system, "cache_control": mark }],
        "messages": messages,
        "stream": true,
    });
    if !request.tools.is_empty() {
        body["tools"] = request
            .tools
            .iter()
            .map(|tool| {
                let mut spec = json!({ "name": tool.name, "description": tool.description, "input_schema": tool.schema });
                if official {
                    // Long files come in while they are written, so the app can show it.
                    spec["eager_input_streaming"] = true.into();
                }
                spec
            })
            .collect();
    }
    match thinks(&request.model.id) {
        Thinks::Itself if !quirks.no_thinking => {
            body["thinking"] = json!({ "type": "adaptive", "display": "summarized" });
            if !quirks.no_effort && let Some(effort) = level(request.effort) {
                body["output_config"] = json!({ "effort": effort });
            }
        }
        Thinks::Budget if !quirks.no_thinking => {
            let budget = match request.effort {
                Effort::Auto | Effort::Low => 0,
                Effort::Medium => 8_000,
                Effort::High => 16_000,
                Effort::Max => 31_000,
            };
            if budget > 0 && request.model.output > budget + 4_000 {
                body["thinking"] = json!({ "type": "enabled", "budget_tokens": budget });
            }
        }
        _ => {}
    }
    body
}

fn level(effort: Effort) -> Option<&'static str> {
    if effort == Effort::Max { Some("max") } else { crate::openai::effort(effort) }
}

#[derive(Default)]
pub struct Reader {
    blocks: Vec<(Value, String)>,
    stop: Option<String>,
    why: String,
    usage: Usage,
    done: bool,
}

impl Reader {
    pub fn read(&mut self, data: &str, out: &mut Vec<Delta>) -> Result<bool> {
        let event: Value = serde_json::from_str(data).map_err(|_| Error::Net(format!("It sent something that is not JSON: {}", data.chars().take(200).collect::<String>())))?;
        match event["type"].as_str().unwrap_or_default() {
            "message_start" => self.count(&event["message"]["usage"]),
            "content_block_start" => {
                let index = event["index"].as_u64().unwrap_or(0) as usize;
                let block = event["content_block"].clone();
                if block["type"] == "tool_use" {
                    out.push(Delta::Call { name: block["name"].as_str().unwrap_or_default().into(), size: 0 });
                }
                if let Some(text) = block["text"].as_str().filter(|text| !text.is_empty()) {
                    out.push(Delta::Text(text.into()));
                }
                self.blocks.resize(self.blocks.len().max(index + 1), (Value::Null, String::new()));
                self.blocks[index] = (block, String::new());
            }
            "content_block_delta" => {
                let Some((block, args)) = self.blocks.get_mut(event["index"].as_u64().unwrap_or(0) as usize) else { return Ok(false) };
                let delta = &event["delta"];
                let mut add = |name: &str, more: &str| {
                    let old = block[name].as_str().unwrap_or_default();
                    block[name] = format!("{old}{more}").into();
                };
                match delta["type"].as_str().unwrap_or_default() {
                    "text_delta" => {
                        let text = delta["text"].as_str().unwrap_or_default();
                        add("text", text);
                        out.push(Delta::Text(text.into()));
                    }
                    "thinking_delta" => {
                        let text = delta["thinking"].as_str().unwrap_or_default();
                        add("thinking", text);
                        if !text.is_empty() {
                            out.push(Delta::Thinking(text.into()));
                        }
                    }
                    "signature_delta" => add("signature", delta["signature"].as_str().unwrap_or_default()),
                    "input_json_delta" => {
                        args.push_str(delta["partial_json"].as_str().unwrap_or_default());
                        out.push(Delta::Call { name: block["name"].as_str().unwrap_or_default().into(), size: args.len() });
                    }
                    _ => {}
                }
            }
            "message_delta" => {
                if let Some(stop) = event["delta"]["stop_reason"].as_str() {
                    self.stop = Some(stop.into());
                    self.why = event["delta"]["stop_details"]["explanation"].as_str().unwrap_or_default().into();
                }
                self.count(&event["usage"]);
            }
            "message_stop" => { self.done = true; return Ok(true) }
            "error" => return Err(crate::client::from_event(&event["error"])),
            _ => {}
        }
        Ok(false)
    }

    fn count(&mut self, usage: &Value) {
        let take = |name: &str, to: &mut u64| if let Some(count) = usage[name].as_u64() { *to = count };
        take("input_tokens", &mut self.usage.input);
        take("cache_read_input_tokens", &mut self.usage.cached);
        take("cache_creation_input_tokens", &mut self.usage.written);
        take("output_tokens", &mut self.usage.output);
    }

    pub fn finish(self) -> Result<Reply> {
        if self.stop.is_none() && !self.done {
            return Err(Error::Net("The answer broke off".into()));
        }
        // An answer that does not fit its form is thrown away, calls and all. Asking again can work.
        if self.stop.as_deref() == Some("schema_enforcement_failed") {
            return Err(Error::Busy { why: "The answer did not fit its form".into(), after: None });
        }
        let mut parts = vec![];
        for (block, args) in self.blocks {
            match block["type"].as_str().unwrap_or_default() {
                "text" => {
                    let text = block["text"].as_str().unwrap_or_default();
                    if !text.trim().is_empty() {
                        parts.push(Part::Text { text: text.into() });
                    }
                }
                "thinking" | "redacted_thinking" => parts.push(Part::Thinking { text: block["thinking"].as_str().unwrap_or_default().into(), raw: Some(block) }),
                "tool_use" => {
                    let (args, bad) = if args.is_empty() && block["input"].is_object() { (block["input"].clone(), None) } else { arguments(&args) };
                    parts.push(Part::Call { id: block["id"].as_str().unwrap_or_default().into(), name: block["name"].as_str().unwrap_or_default().into(), args, bad });
                }
                _ => {}
            }
        }
        let stop = match self.stop.as_deref() {
            Some("tool_use") => Stop::Calls,
            Some("max_tokens" | "model_context_window_exceeded") => Stop::Length,
            Some("refusal") => Stop::Refused,
            _ if parts.iter().any(|part| matches!(part, Part::Call { .. })) => Stop::Calls,
            _ => Stop::End,
        };
        if stop == Stop::Refused && !self.why.is_empty() {
            parts.push(Part::Text { text: self.why });
        }
        Ok(Reply { parts, stop, usage: self.usage })
    }
}
