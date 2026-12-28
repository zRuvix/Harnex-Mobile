//! Sends requests, reads what streams back, and tries again when that makes sense.

use crate::{Delta, Endpoint, Error, Kind, Message, Model, Price, Reply, Request, Result, anthropic, fill_in, openai, responses, sse::Lines};
use futures_util::StreamExt;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::mpsc::UnboundedSender;
use tokio_util::sync::CancellationToken;

/// A model may think for minutes without a word, but a dead line should not hold up the work for ever.
const SILENCE: Duration = Duration::from_secs(300);
const TRIES: u32 = 8;

/// What an endpoint turned out not to understand. Learned from its answers, so nobody has to set it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quirks {
    pub no_usage: bool,
    pub no_effort: bool,
    pub no_thinking: bool,
    pub other_limit: bool,
    pub no_reasoning_back: bool,
}

#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    quirks: Arc<Mutex<HashMap<String, Quirks>>>,
}

/// What came out of trying an endpoint.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Tried {
    pub ok: bool,
    /// The model used a tool when it was told to. Without that it cannot work here.
    pub tools: bool,
    pub ms: u64,
    pub said: String,
}

enum Reader {
    Openai(openai::Reader),
    Responses(responses::Reader),
    Anthropic(anthropic::Reader),
}

impl Reader {
    fn read(&mut self, data: &str, out: &mut Vec<Delta>) -> Result<bool> {
        match self {
            Reader::Openai(reader) => reader.read(data, out),
            Reader::Responses(reader) => reader.read(data, out),
            Reader::Anthropic(reader) => reader.read(data, out),
        }
    }
    fn finish(self) -> Result<Reply> {
        match self {
            Reader::Openai(reader) => reader.finish(),
            Reader::Responses(reader) => reader.finish(),
            Reader::Anthropic(reader) => reader.finish(),
        }
    }
}

impl Default for Client {
    fn default() -> Self {
        Self::new()
    }
}

impl Client {
    pub fn new() -> Self {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let http = reqwest::Client::builder().connect_timeout(Duration::from_secs(20)).tcp_keepalive(Duration::from_secs(30)).pool_idle_timeout(Duration::from_secs(90)).user_agent("harnex-mobile/1").build().expect("a client");
        Self { http, quirks: Arc::default() }
    }

    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    /// Asks once, and again when the endpoint is busy or the line broke.
    pub async fn ask(&self, request: &Request<'_>, out: &UnboundedSender<Delta>, stop: &CancellationToken) -> Result<Reply> {
        let name = format!("{} {}", request.endpoint.url, request.model.id);
        let mut attempt = 0;
        let mut learned = 0;
        loop {
            let quirks = self.quirks.lock().unwrap().get(&name).copied().unwrap_or_default();
            let asked = tokio::select! {
                () = stop.cancelled() => return Err(Error::Stopped),
                asked = self.once(request, &quirks, out) => asked,
            };
            let why = match asked {
                Ok(reply) => return Ok(reply),
                Err(why) => why,
            };
            if let Error::Refused(text) = &why
                && learned < 5
                && let Some(better) = learn(quirks, text)
            {
                tracing::info!("{name}: {text}. Trying {better:?}");
                self.quirks.lock().unwrap().insert(name.clone(), better);
                learned += 1;
                continue;
            }
            attempt += 1;
            if !why.passes() || attempt >= TRIES {
                return Err(why);
            }
            let wait = match &why {
                Error::Busy { after: Some(after), .. } => (*after).min(Duration::from_secs(300)),
                _ => Duration::from_millis(1000 * (1 << attempt.min(6)) / 2 + jitter()),
            };
            let _ = out.send(Delta::Again { why: why.to_string(), wait, attempt });
            tokio::select! {
                () = stop.cancelled() => return Err(Error::Stopped),
                () = tokio::time::sleep(wait) => {}
            }
        }
    }

    async fn once(&self, request: &Request<'_>, quirks: &Quirks, out: &UnboundedSender<Delta>) -> Result<Reply> {
        let (path, body, mut reader) = match request.endpoint.kind {
            Kind::Openai => ("chat/completions", openai::body(request, quirks), Reader::Openai(Default::default())),
            Kind::Responses => ("responses", responses::body(request, quirks), Reader::Responses(Default::default())),
            Kind::Anthropic => ("messages", anthropic::body(request, quirks), Reader::Anthropic(Default::default())),
        };
        let answer = self.head(self.http.post(place(request.endpoint, path)?), request.endpoint, request.key).header("accept", "text/event-stream").json(&body).send();
        let answer = tokio::time::timeout(SILENCE, answer).await.map_err(|_| Error::Net("It did not answer in 5 minutes".into()))?.map_err(net)?;
        if !answer.status().is_success() {
            return Err(refused(answer).await);
        }
        let streams = answer.headers().get("content-type").and_then(|kind| kind.to_str().ok()).is_none_or(|kind| !kind.starts_with("application/json"));
        let mut deltas = vec![];
        if !streams {
            // It does not stream. Then the whole answer is one event.
            let text = answer.text().await.map_err(net)?;
            if request.endpoint.kind != Kind::Openai {
                return Err(Error::Refused(format!("It answered without streaming: {}", text.chars().take(300).collect::<String>())));
            }
            reader.read(&text, &mut deltas)?;
            deltas.into_iter().for_each(|delta| { let _ = out.send(delta); });
            return reader.finish();
        }
        let mut bytes = answer.bytes_stream();
        let mut lines = Lines::default();
        'reading: loop {
            let next = tokio::time::timeout(SILENCE, bytes.next()).await.map_err(|_| Error::Net("It went silent for 5 minutes".into()))?;
            let events = match next {
                Some(chunk) => lines.take(&chunk.map_err(net)?),
                None => {
                    if let Some(last) = lines.end() {
                        reader.read(&last, &mut deltas)?;
                    }
                    break;
                }
            };
            for event in events {
                let done = reader.read(&event, &mut deltas)?;
                for delta in deltas.drain(..) {
                    let _ = out.send(delta);
                }
                if done {
                    break 'reading;
                }
            }
        }
        reader.finish()
    }

    fn head(&self, mut request: reqwest::RequestBuilder, endpoint: &Endpoint, key: &str) -> reqwest::RequestBuilder {
        if endpoint.kind == Kind::Anthropic {
            request = request.header("anthropic-version", "2023-06-01");
            if !key.is_empty() {
                // Endpoints of other companies often want it the other way, so they get both.
                request = request.header("x-api-key", key);
                if !endpoint.url.contains("api.anthropic.com") {
                    request = request.bearer_auth(key);
                }
            }
        } else if !key.is_empty() {
            request = request.bearer_auth(key);
            if endpoint.url.contains(".azure.com") {
                request = request.header("api-key", key);
            }
        }
        for (name, value) in &endpoint.headers {
            request = request.header(name, value);
        }
        request
    }

    /// The models an endpoint says it has.
    pub async fn models(&self, endpoint: &Endpoint, key: &str) -> Result<Vec<Model>> {
        let answer = self.head(self.http.get(place(endpoint, "models")?), endpoint, key).timeout(Duration::from_secs(30)).send().await.map_err(net)?;
        if !answer.status().is_success() {
            return Err(refused(answer).await);
        }
        let list: Value = answer.json().await.map_err(net)?;
        let host = url::Url::parse(&endpoint.url).ok().and_then(|url| url.host_str().map(str::to_string)).unwrap_or_default();
        let list = list["data"].as_array().or_else(|| list["models"].as_array()).or_else(|| list.as_array()).cloned().unwrap_or_default();
        let mut models: Vec<Model> = list
            .iter()
            .filter_map(|each| {
                let id = each["id"].as_str().or_else(|| each["name"].as_str()).or_else(|| each.as_str())?;
                let number = |names: &[&str]| names.iter().find_map(|name| each[*name].as_u64()).unwrap_or(0);
                let price = |name: &str| each["pricing"][name].as_str().and_then(|text| text.parse::<f64>().ok()).filter(|price| *price >= 0.0).map(|price| price * 1e6);
                let mut model = Model {
                    id: id.into(),
                    name: each["display_name"].as_str().or_else(|| each["name"].as_str()).filter(|name| *name != id).unwrap_or_default().into(),
                    context: number(&["context_length", "max_input_tokens", "context_window", "max_model_len", "max_context_length"]),
                    output: number(&["max_tokens", "max_output_tokens", "max_completion_tokens"]).max(each["top_provider"]["max_completion_tokens"].as_u64().unwrap_or(0)),
                    vision: each["architecture"]["input_modalities"].as_array().is_some_and(|all| all.iter().any(|kind| kind == "image")) || each["capabilities"]["image_input"]["supported"] == true,
                    price: price("prompt").zip(price("completion")).map(|(input, output)| Price { input, output, cached: price("input_cache_read").unwrap_or(input) }),
                };
                // A longest answer as long as everything leaves no room to read.
                if model.context > 0 && model.output > model.context / 2 {
                    model.output = 0;
                }
                let asked_vision = model.vision;
                fill_in(&mut model, &host);
                model.vision |= asked_vision;
                Some(model)
            })
            .collect();
        models.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(models)
    }

    /// Says hello, and sees whether the model can use a tool.
    pub async fn try_out(&self, endpoint: &Endpoint, key: &str, model: &Model) -> Tried {
        let from = std::time::Instant::now();
        let mut model = model.clone();
        model.output = model.output.clamp(1, 4000);
        let tools = [crate::ToolSpec { name: "ready".into(), description: "Says that you are ready.".into(), schema: json!({ "type": "object", "properties": { "word": { "type": "string" } }, "required": ["word"] }) }];
        let messages = [Message::user("Call the tool `ready` with the word \"yes\". Do nothing else.")];
        let request = Request { endpoint, key, model: &model, system: "You are being tested. Do exactly what you are asked.", tools: &tools, messages: &messages, effort: crate::Effort::Auto, session: "test" };
        let (out, _hears) = tokio::sync::mpsc::unbounded_channel();
        let asked = tokio::time::timeout(Duration::from_secs(60), async {
            // Not `ask`: whoever tries it wants to see the error, not eight attempts.
            let name = format!("{} {}", endpoint.url, model.id);
            for _ in 0..5 {
                let quirks = self.quirks.lock().unwrap().get(&name).copied().unwrap_or_default();
                match self.once(&request, &quirks, &out).await {
                    Err(Error::Refused(why)) if learn(quirks, &why).is_some() => { self.quirks.lock().unwrap().insert(name.clone(), learn(quirks, &why).unwrap()); }
                    other => return other,
                }
            }
            Err(Error::Refused("It refused every form of the request".into()))
        });
        let ms = |from: std::time::Instant| from.elapsed().as_millis() as u64;
        
        match asked.await {
            Ok(Ok(reply)) => {
                let tools = reply.parts.iter().any(|part| matches!(part, crate::Part::Call { name, .. } if name == "ready"));
                let said = Message { role: crate::Role::Assistant, parts: reply.parts }.text();
                Tried { ok: true, tools, ms: ms(from), said }
            }
            Ok(Err(why)) => Tried { ok: false, tools: false, ms: ms(from), said: why.to_string() },
            Err(_) => Tried { ok: false, tools: false, ms: ms(from), said: "It did not answer in a minute".into() },
        }
    }
}

/// The full address for a call. People paste addresses in every form: with and without `/v1`,
/// with a slash at the end, or the whole path from an example.
pub(crate) fn place(endpoint: &Endpoint, path: &str) -> Result<String> {
    let mut base = endpoint.url.trim().trim_end_matches('/').to_string();
    if !base.contains("://") {
        let near = base.starts_with("localhost") || base.starts_with("127.") || base.starts_with("10.") || base.starts_with("192.168.");
        base = format!("{}://{base}", if near { "http" } else { "https" });
    }
    let (address, query) = base.split_once('?').map_or((base.clone(), String::new()), |(address, query)| (address.trim_end_matches('/').into(), format!("?{query}")));
    let mut address = address;
    for end in ["/chat/completions", "/responses", "/messages", "/models"] {
        if let Some(short) = address.strip_suffix(end) {
            address = short.into();
            break;
        }
    }
    let url = url::Url::parse(&address).map_err(|_| Error::Refused(format!("{} is not an address", endpoint.url)))?;
    let has_version = url.path_segments().into_iter().flatten().any(|part| part.len() >= 2 && part.starts_with('v') && part[1..2].chars().all(|c| c.is_ascii_digit()));
    let needs = match endpoint.kind {
        Kind::Anthropic => !has_version,
        // An address with a path of its own, like /api/coding, is taken at its word.
        _ => !has_version && url.path().trim_matches('/').is_empty(),
    };
    Ok(format!("{address}{}/{path}{query}", if needs { "/v1" } else { "" }))
}

fn net(why: reqwest::Error) -> Error {
    // The useful part is at the bottom of the chain.
    let why = why.without_url();
    let mut deepest: &dyn std::error::Error = &why;
    while let Some(next) = deepest.source() {
        deepest = next;
    }
    Error::Net(deepest.to_string())
}

fn jitter() -> u64 {
    let mut byte = [0u8; 1];
    let _ = getrandom::fill(&mut byte);
    u64::from(byte[0]) * 2
}

async fn refused(answer: reqwest::Response) -> Error {
    let status = answer.status().as_u16();
    let after = answer.headers().get("retry-after").and_then(|value| value.to_str().ok()).and_then(|text| text.parse::<f64>().ok()).map(Duration::from_secs_f64);
    let text = answer.text().await.unwrap_or_default();
    let why = serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|value| ["/error/message", "/message", "/error", "/detail"].iter().find_map(|at| value.pointer(at).and_then(Value::as_str).map(str::to_string)))
        .unwrap_or_else(|| if text.trim_start().starts_with('<') { "It answered with a web page. Is the address right?".into() } else { text.chars().take(300).collect() });
    sort_out(status, &why, after)
}

/// An error that came in the middle of the stream.
pub(crate) fn from_event(error: &Value) -> Error {
    let why = error["message"].as_str().or_else(|| error.as_str()).unwrap_or("It failed without a reason");
    let kind = error["type"].as_str().or_else(|| error["code"].as_str()).unwrap_or_default();
    let status = error["code"].as_u64().unwrap_or(match kind {
        "overloaded_error" | "server_error" | "api_error" | "server_is_overloaded" => 529,
        "rate_limit_error" | "rate_limit_exceeded" => 429,
        "authentication_error" | "permission_error" => 401,
        "context_length_exceeded" => 413,
        _ => 400,
    });
    sort_out(status as u16, why, None)
}

fn sort_out(status: u16, why: &str, after: Option<Duration>) -> Error {
    let low = why.to_lowercase();
    let long = ["context length", "context_length", "context window", "prompt is too long", "maximum context", "too many tokens", "input is too long", "exceeds the limit of", "max_model_len", "reduce the length"].iter().any(|sign| low.contains(sign));
    match status {
        400 | 413 | 422 if long => Error::TooLong,
        401 | 403 => Error::Key(why.into()),
        // No money left does not get better by waiting.
        402 => Error::Refused(format!("The endpoint wants to be paid first: {why}")),
        429 if low.contains("quota") && low.contains("billing") => Error::Refused(why.into()),
        404 => Error::Refused(format!("Not found there. Check the address and the model: {why}")),
        408 | 409 | 425 | 429 | 500..=599 => Error::Busy { why: if why.is_empty() { format!("error {status}") } else { why.into() }, after },
        _ => Error::Refused(if why.is_empty() { format!("It answered with error {status}") } else { why.into() }),
    }
}

/// Reads from an error which part of the request it did not like.
fn learn(old: Quirks, why: &str) -> Option<Quirks> {
    let low = why.to_lowercase();
    let mut new = old;
    if low.contains("max_completion_tokens") || low.contains("max_tokens") && (low.contains("unsupported") || low.contains("not supported") || low.contains("instead")) {
        new.other_limit = true;
    }
    if low.contains("stream_options") || low.contains("include_usage") {
        new.no_usage = true;
    }
    if low.contains("effort") || low.contains("output_config") {
        new.no_effort = true;
    }
    if low.contains("signature") || low.contains("thinking` block") || low.contains("reasoning_content") || low.contains("reasoning_details") || low.contains("encrypted_content") || low.contains("encrypted content") {
        new.no_reasoning_back = true;
    } else if low.contains("thinking") {
        new.no_thinking = true;
    }
    (new != old).then_some(new)
}

#[cfg(test)]
pub(crate) fn learn_for_test(why: &str) -> Quirks {
    learn(Quirks::default(), why).unwrap_or_default()
}
#[cfg(test)]
pub(crate) fn sort_out_for_test(status: u16, why: &str) -> Error {
    sort_out(status, why, None)
}
