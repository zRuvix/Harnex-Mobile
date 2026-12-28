//! OpenAI chat completions, the way nearly everybody speaks it.

use crate::{Delta, Effort, Error, Image, Part, Reply, Request, Result, Role, Stop, Usage, client::Quirks, json::arguments, new_id};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

fn picture(image: &Image) -> Value {
    json!({ "type": "image_url", "image_url": { "url": format!("data:{};base64,{}", image.mime, image.data) } })
}

pub fn body(request: &Request, quirks: &Quirks) -> Value {
    let mut messages = vec![json!({ "role": "system", "content": request.system })];
    for message in request.messages {
        match message.role {
            Role::Assistant => {
                let mut out = Map::new();
                out.insert("role".into(), "assistant".into());
                let text = message.text();
                out.insert("content".into(), if text.is_empty() { Value::Null } else { text.into() });
                let mut calls = vec![];
                for part in &message.parts {
                    match part {
                        // Models that think between calls want to read it again. Only those that sent it get it.
                        Part::Thinking { raw: Some(raw), .. } if !quirks.no_reasoning_back => {
                            for (name, value) in raw.as_object().into_iter().flatten() {
                                out.insert(name.clone(), value.clone());
                            }
                        }
                        Part::Call { id, name, args, .. } => calls.push(json!({ "id": id, "type": "function", "function": { "name": name, "arguments": args.to_string() } })),
                        _ => {}
                    }
                }
                if !calls.is_empty() {
                    out.insert("tool_calls".into(), calls.into());
                }
                messages.push(out.into());
            }
            Role::User => {
                // Results come first, each as a message of its own. They cannot hold pictures here,
                // so those follow in the next message.
                let mut content = vec![];
                for part in &message.parts {
                    match part {
                        Part::Result { id, name, text, images, .. } => {
                            messages.push(json!({ "role": "tool", "tool_call_id": id, "content": text }));
                            if !images.is_empty() && request.model.vision {
                                content.push(json!({ "type": "text", "text": format!("The picture from {name}:") }));
                                content.extend(images.iter().map(picture));
                            }
                        }
                        Part::Text { text } => content.push(json!({ "type": "text", "text": text })),
                        Part::Image(image) if request.model.vision => content.push(picture(image)),
                        Part::Image(_) => content.push(json!({ "type": "text", "text": "[A picture. This model cannot see pictures.]" })),
                        _ => {}
                    }
                }
                if content.len() == 1 && content[0]["type"] == "text" {
                    messages.push(json!({ "role": "user", "content": content[0]["text"] }));
                } else if !content.is_empty() {
                    messages.push(json!({ "role": "user", "content": content }));
                }
            }
        }
    }
    let mut body = json!({ "model": request.model.id, "messages": messages, "stream": true });
    if !quirks.no_usage {
        body["stream_options"] = json!({ "include_usage": true });
    }
    if !request.tools.is_empty() {
        body["tools"] = request.tools.iter().map(|tool| json!({ "type": "function", "function": { "name": tool.name, "description": tool.description, "parameters": tool.schema } })).collect();
    }
    let official = request.endpoint.url.contains("api.openai.com");
    body[if official != quirks.other_limit { "max_completion_tokens" } else { "max_tokens" }] = request.model.output.into();
    if official {
        body["prompt_cache_key"] = request.session.into();
    }
    if !quirks.no_effort && let Some(effort) = effort(request.effort) {
        body["reasoning_effort"] = effort.into();
    }
    body
}

pub(crate) fn effort(effort: Effort) -> Option<&'static str> {
    match effort {
        Effort::Auto => None,
        Effort::Low => Some("low"),
        Effort::Medium => Some("medium"),
        Effort::High => Some("high"),
        Effort::Max => Some("xhigh"),
    }
}

#[derive(Default)]
struct Call {
    id: String,
    name: String,
    args: String,
}

#[derive(Default)]
pub struct Reader {
    text: String,
    thinking: String,
    /// Under which name the thinking came. It goes back under the same.
    field: Option<&'static str>,
    details: Vec<Value>,
    calls: BTreeMap<u64, Call>,
    finish: Option<String>,
    usage: Usage,
    /// Inside `<think>`, which servers without a field for it leave in the text.
    tag: Tag,
}

#[derive(Default, PartialEq)]
enum Tag {
    #[default]
    Unknown,
    Inside,
    Outside,
}

impl Reader {
    pub fn read(&mut self, data: &str, out: &mut Vec<Delta>) -> Result<bool> {
        if data == "[DONE]" {
            return Ok(true);
        }
        let event: Value = serde_json::from_str(data).map_err(|_| Error::Net(format!("It sent something that is not JSON: {}", data.chars().take(200).collect::<String>())))?;
        if let Some(why) = event.get("error").filter(|why| !why.is_null()) {
            return Err(crate::client::from_event(why));
        }
        if let Some(usage) = event.get("usage").filter(|usage| usage.is_object()) {
            let all = usage["prompt_tokens"].as_u64().unwrap_or(0);
            let cached = usage["prompt_tokens_details"]["cached_tokens"].as_u64().or_else(|| usage["prompt_cache_hit_tokens"].as_u64()).unwrap_or(0);
            self.usage = Usage { input: all.saturating_sub(cached), cached, written: 0, output: usage["completion_tokens"].as_u64().unwrap_or(0) };
        }
        let choice = &event["choices"][0];
        let delta = if choice["delta"].is_object() { &choice["delta"] } else { &choice["message"] };
        for field in ["reasoning_content", "reasoning"] {
            if let Some(text) = delta[field].as_str().filter(|text| !text.is_empty()) {
                self.field.get_or_insert(field);
                if self.field == Some(field) {
                    self.thinking.push_str(text);
                    out.push(Delta::Thinking(text.into()));
                }
            }
        }
        if let Some(details) = delta["reasoning_details"].as_array() {
            self.details.extend(details.iter().cloned());
        }
        if let Some(text) = delta["content"].as_str().filter(|text| !text.is_empty()) {
            self.words(text, out);
        }
        for (place, call) in delta["tool_calls"].as_array().into_iter().flatten().enumerate() {
            let mut index = call["index"].as_u64().unwrap_or(place as u64);
            // Some servers leave the index out and start each call with a new id.
            if call["index"].is_null() && let Some(id) = call["id"].as_str() {
                index = self.calls.iter().find(|(_, each)| each.id == id).map_or(self.calls.len() as u64, |(index, _)| *index);
            }
            let known = self.calls.entry(index).or_default();
            if let Some(id) = call["id"].as_str().filter(|id| !id.is_empty()) {
                known.id = id.into();
            }
            if let Some(name) = call["function"]["name"].as_str().filter(|name| !name.is_empty() && known.name != *name) {
                known.name.push_str(name);
            }
            match &call["function"]["arguments"] {
                Value::String(text) => known.args.push_str(text),
                value @ Value::Object(_) => known.args = value.to_string(),
                _ => {}
            }
            out.push(Delta::Call { name: known.name.clone(), size: known.args.len() });
        }
        if let Some(why) = choice["finish_reason"].as_str() {
            self.finish = Some(why.into());
        }
        Ok(false)
    }

    fn words(&mut self, text: &str, out: &mut Vec<Delta>) {
        if self.tag == Tag::Unknown {
            self.text.push_str(text);
            let start = self.text.trim_start();
            if let Some(rest) = start.strip_prefix("<think>") {
                let rest = rest.to_string();
                self.text.clear();
                self.tag = Tag::Inside;
                return self.words(&rest, out);
            }
            if "<think>".starts_with(start) {
                return; // Not enough to tell yet.
            }
            self.tag = Tag::Outside;
            out.push(Delta::Text(self.text.clone()));
        } else if self.tag == Tag::Inside {
            self.thinking.push_str(text);
            if let Some(end) = self.thinking.find("</think>") {
                let after = self.thinking[end + 8..].trim_start().to_string();
                self.thinking.truncate(end);
                self.tag = Tag::Outside;
                if !after.is_empty() {
                    self.words(&after, out);
                }
            } else if !text.is_empty() {
                out.push(Delta::Thinking(text.into()));
            }
        } else {
            self.text.push_str(text);
            out.push(Delta::Text(text.into()));
        }
    }

    pub fn finish(self) -> Result<Reply> {
        if self.finish.is_none() && self.calls.is_empty() && self.text.is_empty() {
            return Err(Error::Net("The answer broke off".into()));
        }
        let mut parts = vec![];
        if !self.thinking.is_empty() || !self.details.is_empty() {
            let mut raw = Map::new();
            if !self.details.is_empty() {
                raw.insert("reasoning_details".into(), self.details.into());
            } else if let Some(field) = self.field {
                raw.insert(field.into(), self.thinking.clone().into());
            }
            parts.push(Part::Thinking { text: self.thinking, raw: (!raw.is_empty()).then_some(raw.into()) });
        }
        if !self.text.trim().is_empty() {
            parts.push(Part::Text { text: self.text });
        }
        let called = !self.calls.is_empty();
        for call in self.calls.into_values().filter(|call| !call.name.is_empty()) {
            let (args, bad) = arguments(&call.args);
            parts.push(Part::Call { id: if call.id.is_empty() { new_id("call") } else { call.id }, name: call.name, args, bad });
        }
        let stop = match self.finish.as_deref() {
            Some("length") => Stop::Length,
            Some("content_filter") => Stop::Refused,
            _ if called => Stop::Calls,
            _ => Stop::End,
        };
        Ok(Reply { parts, stop, usage: self.usage })
    }
}
