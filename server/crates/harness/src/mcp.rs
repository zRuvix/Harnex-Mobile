//! Tools from other programs, over the Model Context Protocol: started here and spoken to over
//! their input and output, or reached at an address.

use crate::config::McpServer;
use harnex_models::{Image, ToolSpec};
use reqwest::Client;
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    process::Stdio,
    sync::{Arc, Mutex, atomic::{AtomicU64, Ordering}},
    time::Duration,
};
use tokio::{io::{AsyncBufReadExt, AsyncWriteExt, BufReader}, sync::{mpsc, oneshot}};

const PROTOCOL: &str = "2025-06-18";

#[derive(Clone, Debug, Default, Serialize)]
pub struct McpState {
    pub name: String,
    pub on: bool,
    /// `ready`, `starting`, `failed` or `off`.
    pub state: String,
    pub why: String,
    pub tools: Vec<String>,
}

#[derive(Clone)]
struct Tool {
    /// What the model calls it.
    name: String,
    /// What the server calls it.
    real: String,
    about: String,
    schema: Value,
    only_reads: bool,
}

enum Line {
    Program { out: mpsc::UnboundedSender<String>, waits: Arc<Mutex<HashMap<u64, oneshot::Sender<Value>>>>, _child: tokio::process::Child },
    Address { http: Client, url: String, headers: Vec<(String, String)>, session: Mutex<Option<String>> },
}

struct Server {
    line: Line,
    next: AtomicU64,
    tools: Vec<Tool>,
}

#[derive(Default)]
pub struct Mcp {
    servers: Mutex<HashMap<String, Arc<Server>>>,
    states: Mutex<HashMap<String, McpState>>,
}

impl Mcp {
    /// Brings what runs in line with what is set. Slow servers do not hold up the others.
    pub async fn set(self: &Arc<Self>, http: &Client, wanted: &[McpServer]) {
        self.servers.lock().unwrap().clear();
        let mut states = HashMap::new();
        for server in wanted {
            states.insert(server.name.clone(), McpState { name: server.name.clone(), on: server.on, state: if server.on { "starting" } else { "off" }.into(), ..Default::default() });
        }
        *self.states.lock().unwrap() = states;
        futures_util::future::join_all(wanted.iter().filter(|server| server.on).map(|server| async move {
            let started = tokio::time::timeout(Duration::from_secs(60), Server::start(http, server)).await.unwrap_or_else(|_| Err("It did not answer in a minute.".into()));
            let mut states = self.states.lock().unwrap();
            let Some(state) = states.get_mut(&server.name) else { return };
            match started {
                Ok(new) => {
                    state.state = "ready".into();
                    state.tools = new.tools.iter().map(|tool| tool.real.clone()).collect();
                    self.servers.lock().unwrap().insert(server.name.clone(), Arc::new(new));
                }
                Err(why) => { state.state = "failed".into(); state.why = why }
            }
        }))
        .await;
    }

    pub fn states(&self) -> Vec<McpState> {
        let mut all: Vec<McpState> = self.states.lock().unwrap().values().cloned().collect();
        all.sort_by(|a, b| a.name.cmp(&b.name));
        all
    }

    pub fn specs(&self) -> Vec<ToolSpec> {
        let mut all: Vec<ToolSpec> = self.servers.lock().unwrap().values().flat_map(|server| server.tools.iter().map(|tool| ToolSpec { name: tool.name.clone(), description: tool.about.clone(), schema: tool.schema.clone() })).collect();
        all.sort_by(|a, b| a.name.cmp(&b.name));
        all
    }

    fn find(&self, name: &str) -> Option<(Arc<Server>, Tool)> {
        self.servers.lock().unwrap().values().find_map(|server| server.tools.iter().find(|tool| tool.name == name).map(|tool| (server.clone(), tool.clone())))
    }

    pub fn only_reads(&self, name: &str) -> bool {
        self.find(name).is_some_and(|(_, tool)| tool.only_reads)
    }

    pub async fn call(&self, name: &str, args: &Value) -> Result<(String, Vec<Image>), String> {
        let (server, tool) = self.find(name).ok_or("This tool is not connected any more.")?;
        let result = tokio::time::timeout(Duration::from_secs(300), server.ask("tools/call", json!({ "name": tool.real, "arguments": args }))).await.map_err(|_| "It did not answer in 5 minutes.")??;
        let (mut text, mut images) = (vec![], vec![]);
        for part in result["content"].as_array().into_iter().flatten() {
            match part["type"].as_str().unwrap_or_default() {
                "text" => text.push(part["text"].as_str().unwrap_or_default().to_string()),
                "image" => images.push(Image { mime: part["mimeType"].as_str().unwrap_or("image/png").into(), data: part["data"].as_str().unwrap_or_default().into() }),
                "resource" => text.push(part["resource"]["text"].as_str().map_or_else(|| part["resource"].to_string(), str::to_string)),
                _ => text.push(part.to_string()),
            }
        }
        if text.is_empty() && !result["structuredContent"].is_null() {
            text.push(result["structuredContent"].to_string());
        }
        let text = harnex_tools::both_ends(&text.join("\n"), 60_000);
        if result["isError"] == true { Err(text) } else { Ok((text, images)) }
    }
}

impl Server {
    async fn start(http: &Client, set: &McpServer) -> Result<Self, String> {
        let line = if set.url.is_empty() {
            let mut command = tokio::process::Command::new("/bin/sh");
            command.arg("-c").arg(format!("exec {}", set.command)).env_clear().envs(harnex_tools::shell::login_env().iter().map(|(name, value)| (name, value))).envs(&set.env);
            let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true).process_group(0).spawn().map_err(|why| format!("It could not be started: {why}"))?;
            let (mut input, output) = (child.stdin.take().ok_or("no input")?, child.stdout.take().ok_or("no output")?);
            let waits: Arc<Mutex<HashMap<u64, oneshot::Sender<Value>>>> = Arc::default();
            let (out, mut hears) = mpsc::unbounded_channel::<String>();
            tokio::spawn(async move {
                while let Some(line) = hears.recv().await {
                    if input.write_all(line.as_bytes()).await.is_err() || input.write_all(b"\n").await.is_err() || input.flush().await.is_err() {
                        break;
                    }
                }
            });
            let (answers, back) = (waits.clone(), out.clone());
            tokio::spawn(async move {
                let mut lines = BufReader::new(output).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
                    if message["method"].is_string() {
                        // It asks for something. Only a ping gets an answer.
                        if !message["id"].is_null() {
                            let answer = if message["method"] == "ping" { json!({ "jsonrpc": "2.0", "id": message["id"], "result": {} }) } else { json!({ "jsonrpc": "2.0", "id": message["id"], "error": { "code": -32601, "message": "Not here" } }) };
                            let _ = back.send(answer.to_string());
                        }
                    } else if let Some(wait) = message["id"].as_u64().and_then(|id| answers.lock().unwrap().remove(&id)) {
                        let _ = wait.send(message);
                    }
                }
                answers.lock().unwrap().clear(); // It ended. Whoever waits hears it.
            });
            Line::Program { out, waits, _child: child }
        } else {
            Line::Address { http: http.clone(), url: set.url.clone(), headers: set.headers.iter().map(|(name, value)| (name.clone(), value.clone())).collect(), session: Mutex::default() }
        };
        let mut server = Self { line, next: AtomicU64::new(1), tools: vec![] };
        server.ask("initialize", json!({ "protocolVersion": PROTOCOL, "capabilities": {}, "clientInfo": { "name": "harnex-mobile", "version": env!("CARGO_PKG_VERSION") } })).await?;
        server.say("notifications/initialized").await;
        let start: String = set.name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).take(20).collect();
        let mut from: Option<String> = None;
        for _ in 0..20 {
            let page = server.ask("tools/list", from.as_ref().map_or_else(|| json!({}), |from| json!({ "cursor": from }))).await?;
            for tool in page["tools"].as_array().into_iter().flatten() {
                let real = tool["name"].as_str().unwrap_or_default().to_string();
                let name: String = format!("mcp__{start}__{}", real.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect::<String>()).chars().take(64).collect();
                let schema = if tool["inputSchema"].is_object() { tool["inputSchema"].clone() } else { json!({ "type": "object", "properties": {} }) };
                server.tools.push(Tool { name, real, about: tool["description"].as_str().unwrap_or_default().chars().take(2000).collect(), schema, only_reads: tool["annotations"]["readOnlyHint"] == true });
            }
            from = page["nextCursor"].as_str().map(str::to_string);
            if from.is_none() {
                break;
            }
        }
        Ok(server)
    }

    async fn ask(&self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let message = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let answer = match &self.line {
            Line::Program { out, waits, .. } => {
                let (tell, wait) = oneshot::channel();
                waits.lock().unwrap().insert(id, tell);
                out.send(message.to_string()).map_err(|_| "It ended.")?;
                wait.await.map_err(|_| "It ended before it answered.")?
            }
            Line::Address { .. } => self.post(&message).await?.ok_or("It gave no answer.")?,
        };
        if let Some(error) = answer.get("error").filter(|error| !error.is_null()) {
            return Err(error["message"].as_str().map_or_else(|| error.to_string(), str::to_string));
        }
        Ok(answer["result"].clone())
    }

    async fn say(&self, method: &str) {
        let message = json!({ "jsonrpc": "2.0", "method": method });
        match &self.line {
            Line::Program { out, .. } => { let _ = out.send(message.to_string()); }
            Line::Address { .. } => { let _ = self.post(&message).await; }
        }
    }

    async fn post(&self, message: &Value) -> Result<Option<Value>, String> {
        let Line::Address { http, url, headers, session } = &self.line else { return Ok(None) };
        let mut request = http.post(url).header("accept", "application/json, text/event-stream").header("mcp-protocol-version", PROTOCOL);
        for (name, value) in headers {
            request = request.header(name, value);
        }
        if let Some(session) = session.lock().unwrap().as_ref() {
            request = request.header("mcp-session-id", session);
        }
        let mut answer = request.json(message).send().await.map_err(|why| format!("It cannot be reached: {}", why.without_url()))?;
        if let Some(new) = answer.headers().get("mcp-session-id").and_then(|id| id.to_str().ok()) {
            *session.lock().unwrap() = Some(new.into());
        }
        let status = answer.status();
        if !status.is_success() {
            let text: String = answer.text().await.unwrap_or_default().chars().take(200).collect();
            return Err(if status.as_u16() == 401 { "It wants a sign-in. Add a header with your key.".into() } else { format!("It answered with {status}. {text}") });
        }
        if message["id"].is_null() {
            return Ok(None);
        }
        if !answer.headers().get("content-type").and_then(|kind| kind.to_str().ok()).is_some_and(|kind| kind.contains("event-stream")) {
            return answer.json().await.map(Some).map_err(|_| "It did not answer with JSON.".into());
        }
        // The answer comes as an event, perhaps after others.
        let mut rest = String::new();
        while let Some(chunk) = answer.chunk().await.map_err(|_| "The line broke.")? {
            rest.push_str(&String::from_utf8_lossy(&chunk));
            while let Some(end) = rest.find('\n') {
                let line: String = rest.drain(..=end).collect();
                if let Some(value) = line.trim().strip_prefix("data:").and_then(|data| serde_json::from_str::<Value>(data.trim()).ok()).filter(|value| value["id"] == message["id"]) {
                    return Ok(Some(value));
                }
            }
        }
        Err("It ended before it answered.".into())
    }
}
