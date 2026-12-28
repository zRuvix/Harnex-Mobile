use super::*;
use crate::{client::{Quirks, learn_for_test, place, sort_out_for_test}, json::arguments, sse::Lines};
use serde_json::json;

fn endpoint(kind: Kind, url: &str) -> Endpoint {
    Endpoint { id: "e".into(), name: "E".into(), kind, url: url.into(), ..Default::default() }
}
fn model(id: &str) -> Model {
    Model { id: id.into(), context: 100_000, output: 8_000, vision: true, ..Default::default() }
}

fn talk() -> Vec<Message> {
    vec![
        Message::user("Fix it"),
        Message { role: Role::Assistant, parts: vec![
            Part::Thinking { text: "hm".into(), raw: Some(json!({ "type": "thinking", "thinking": "hm", "signature": "s" })) },
            Part::Text { text: "Looking".into() },
            Part::Call { id: "c1".into(), name: "read".into(), args: json!({ "path": "a" }), bad: None },
        ] },
        Message { role: Role::User, parts: vec![
            Part::Result { id: "c1".into(), name: "read".into(), text: "1 x".into(), images: vec![Image { mime: "image/png".into(), data: "AA".into() }], error: false },
            Part::Text { text: "also this".into() },
        ] },
    ]
}

#[test]
fn addresses_in_every_form() {
    for (kind, url, wanted) in [
        (Kind::Openai, "https://api.openai.com/v1", "https://api.openai.com/v1/chat/completions"),
        (Kind::Openai, "https://api.openai.com", "https://api.openai.com/v1/chat/completions"),
        (Kind::Openai, "https://openrouter.ai/api/v1/", "https://openrouter.ai/api/v1/chat/completions"),
        (Kind::Openai, "https://x.ai/v1/chat/completions", "https://x.ai/v1/chat/completions"),
        (Kind::Openai, "https://a.b/openai/deployments/x?api-version=1", "https://a.b/openai/deployments/x/chat/completions?api-version=1"),
        (Kind::Openai, "https://api.z.ai/api/coding/paas/v4", "https://api.z.ai/api/coding/paas/v4/chat/completions"),
        (Kind::Openai, "localhost:11434", "http://localhost:11434/v1/chat/completions"),
    ] {
        assert_eq!(place(&endpoint(kind, url), "chat/completions").unwrap(), wanted);
    }
    for (url, wanted) in [("https://api.anthropic.com", "https://api.anthropic.com/v1/messages"), ("https://api.z.ai/api/anthropic", "https://api.z.ai/api/anthropic/v1/messages"), ("https://api.anthropic.com/v1/", "https://api.anthropic.com/v1/messages")] {
        assert_eq!(place(&endpoint(Kind::Anthropic, url), "messages").unwrap(), wanted);
    }
}

#[test]
fn events_can_be_cut_anywhere() {
    let text = "event: a\r\ndata: {\"x\":\"é\"}\r\n\r\n: ping\n\ndata: b\ndata: c\n\ndata: last";
    for size in 1..12 {
        let mut lines = Lines::default();
        let mut got: Vec<String> = text.as_bytes().chunks(size).flat_map(|chunk| lines.take(chunk)).collect();
        got.extend(lines.end());
        assert_eq!(got, ["{\"x\":\"é\"}", "b\nc", "last"], "{size}");
    }
}

#[test]
fn broken_arguments_are_repaired_or_reported() {
    assert_eq!(arguments("").0, json!({}));
    assert_eq!(arguments("```json\n{\"a\":1}\n```").0, json!({ "a": 1 }));
    assert_eq!(arguments("{\"a\":\"x\ny\"}").0, json!({ "a": "x\ny" }));
    assert_eq!(arguments("\"{\\\"a\\\":1}\"").0, json!({ "a": 1 }));
    assert!(arguments("{\"a\": ").1.is_some());
}

#[test]
fn the_same_talk_in_three_forms() {
    let (talk, model) = (talk(), model("m"));
    let tools = [ToolSpec { name: "read".into(), description: "d".into(), schema: json!({ "type": "object" }) }];
    let ask = |endpoint: Endpoint| -> serde_json::Value {
        let endpoint = &endpoint;
        let request = Request { endpoint, key: "", model: &model, system: "S", tools: &tools, messages: &talk, effort: Effort::High, session: "s" };
        match endpoint.kind {
            Kind::Openai => crate::openai::body(&request, &Quirks::default()),
            Kind::Responses => crate::responses::body(&request, &Quirks::default()),
            Kind::Anthropic => crate::anthropic::body(&request, &Quirks::default()),
        }
    };
    let body = ask(endpoint(Kind::Openai, "https://a.b/v1"));
    let roles: Vec<_> = body["messages"].as_array().unwrap().iter().map(|message| message["role"].as_str().unwrap()).collect();
    assert_eq!(roles, ["system", "user", "assistant", "tool", "user"]);
    assert_eq!(body["messages"][2]["tool_calls"][0]["function"]["arguments"], "{\"path\":\"a\"}");
    assert_eq!((body["max_tokens"].as_u64(), body["reasoning_effort"].as_str()), (Some(8000), Some("high")));

    let body = ask(endpoint(Kind::Anthropic, "https://api.anthropic.com"));
    assert_eq!(body["messages"][1]["content"][0]["signature"], "s");
    assert_eq!(body["messages"][2]["content"][0]["type"], "tool_result");
    assert_eq!(body["messages"][2]["content"][1]["cache_control"]["type"], "ephemeral");
    assert!(body.get("thinking").is_none(), "nothing is said about thinking to a model nobody knows");

    let body = ask(endpoint(Kind::Responses, "https://api.openai.com/v1"));
    let kinds: Vec<_> = body["input"].as_array().unwrap().iter().map(|item| item["type"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["message", "message", "function_call", "function_call_output", "message"]);
}

#[test]
fn claude_is_told_how_to_think() {
    let talk = [Message::user("x")];
    let place = endpoint(Kind::Anthropic, "https://api.anthropic.com");
    let ask = |id: &str, effort| -> serde_json::Value { let model = Model { output: 64_000, ..model(id) }; crate::anthropic::body(&Request { endpoint: &place, key: "", model: &model, system: "", tools: &[], messages: &talk, effort, session: "" }, &Quirks::default()) };
    assert_eq!(ask("claude-opus-5-6", Effort::High)["thinking"]["type"], "adaptive");
    assert_eq!(ask("claude-opus-5-6", Effort::High)["output_config"]["effort"], "high");
    assert!(ask("claude-opus-5-6", Effort::Auto).get("output_config").is_none());
    assert_eq!(ask("claude-haiku-4-5", Effort::High)["thinking"]["budget_tokens"], 16_000);
}

#[test]
fn openai_streams_are_put_together() {
    let mut reader = crate::openai::Reader::default();
    let mut out = vec![];
    for event in [
        json!({ "choices": [{ "delta": { "content": "<thi" } }] }), json!({ "choices": [{ "delta": { "content": "nk>so</think>\nHel" } }] }), json!({ "choices": [{ "delta": { "content": "lo" } }] }),
        json!({ "choices": [{ "delta": { "tool_calls": [{ "index": 0, "id": "a", "function": { "name": "read", "arguments": "{\"pa" } }] } }] }),
        json!({ "choices": [{ "delta": { "tool_calls": [{ "index": 0, "function": { "arguments": "th\":\"x\"}" } }, { "index": 1, "id": "b", "function": { "name": "grep", "arguments": "{}" } }] } }] }),
        json!({ "choices": [{ "delta": {}, "finish_reason": "tool_calls" }] }),
        json!({ "choices": [], "usage": { "prompt_tokens": 100, "completion_tokens": 7, "prompt_tokens_details": { "cached_tokens": 60 } } }),
    ] {
        assert!(!reader.read(&event.to_string(), &mut out).unwrap());
    }
    assert!(reader.read("[DONE]", &mut out).unwrap());
    let reply = reader.finish().unwrap();
    assert_eq!(reply.stop, Stop::Calls);
    assert_eq!((reply.usage.input, reply.usage.cached, reply.usage.output), (40, 60, 7));
    assert!(matches!(&reply.parts[0], Part::Thinking { text, .. } if text == "so"));
    assert!(matches!(&reply.parts[1], Part::Text { text } if text == "Hello"));
    assert!(matches!(&reply.parts[2], Part::Call { name, args, .. } if name == "read" && args["path"] == "x"));
    assert!(matches!(&reply.parts[3], Part::Call { id, .. } if id == "b"));
}

#[test]
fn an_answer_that_breaks_off_is_not_an_answer() {
    assert!(matches!(crate::openai::Reader::default().finish(), Err(Error::Net(_))));
    let mut reader = crate::anthropic::Reader::default();
    reader.read(&json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "a" } }).to_string(), &mut vec![]).unwrap();
    assert!(matches!(reader.finish(), Err(Error::Net(_))));
}

#[test]
fn errors_are_sorted_out() {
    assert!(matches!(sort_out_for_test(400, "This model's maximum context length is 8192"), Error::TooLong));
    assert!(matches!(sort_out_for_test(401, "no"), Error::Key(_)));
    assert!(sort_out_for_test(529, "").passes() && sort_out_for_test(429, "slow down").passes());
    assert!(!sort_out_for_test(429, "You exceeded your current quota, check your plan and billing").passes());
    assert!(learn_for_test("Unsupported parameter: 'max_tokens' is not supported, use 'max_completion_tokens' instead").other_limit);
    assert!(learn_for_test("Unknown name stream_options").no_usage);
    assert!(learn_for_test("messages.5.content.0: Invalid `signature` in `thinking` block").no_reasoning_back);
}
