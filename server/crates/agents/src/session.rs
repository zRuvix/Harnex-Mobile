//! One running agent: starting it, talking to it, and making sense of what it reports.

use crate::{
    Error, Launch, Result,
    peer::{Call, Peer},
};
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use serde_json::{Value, json};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    process::Stdio,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, Command},
    sync::{mpsc, oneshot},
};

/// The first start may have to download an adapter.
const START: Duration = Duration::from_secs(180);
const OPEN: Duration = Duration::from_secs(90);

/// Tools from elsewhere that an agent gets along.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct McpServer {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub url: String,
    pub headers: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelperState {
    Going,
    Done,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub text: String,
    /// `pending`, `in_progress` or `completed`.
    pub state: String,
}

/// How freely it should work, in the terms of its own modes. The questions that are left come to Harnex.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    /// Looks and makes a plan.
    Plan,
    /// Asks before it changes something.
    Ask,
    /// Works inside the project.
    Work,
}

/// A piece of what is said to an agent.
#[derive(Clone, Debug)]
pub enum Block {
    Text(String),
    Picture { mime: String, bytes: Vec<u8> },
    /// A file it can open itself.
    File { name: String, path: std::path::PathBuf, mime: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub mime: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToolState {
    #[default]
    Going,
    Done,
    Failed,
}

/// What becomes of a file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Diff {
    pub path: String,
    pub old: Option<String>,
    pub new: String,
}

/// Something it does: reading a file, running a command, making a picture.
#[derive(Clone, Debug, Default)]
pub struct Tool {
    pub id: String,
    pub title: String,
    /// `read`, `edit`, `delete`, `move`, `search`, `execute`, `think`, `fetch` or `other`.
    pub kind: String,
    pub state: ToolState,
    pub command: Option<String>,
    pub paths: Vec<String>,
    pub pictures: Vec<Picture>,
    pub diffs: Vec<Diff>,
    /// What came out, as text.
    pub output: String,
    /// It starts a helper.
    pub helper: bool,
    /// Where the program itself put a picture it made.
    pub saved: Option<String>,
}

#[derive(Debug)]
pub enum Incoming {
    Text(String),
    Thinking(String),
    Tool(Tool),
    Plan(Vec<Step>),
    Picture(Picture),
    /// How full its memory is, and what the conversation cost so far.
    Context { used: u64, size: u64, cost: Option<f64> },
    /// It started somebody of its own to do a part, or that one got on.
    Helper(Helper),
    /// What was said until now came from a helper and is not its answer.
    Cut,
    /// It waits. `Some(true)` is always, `Some(false)` once, `None` is no.
    May { tool: Tool, answer: oneshot::Sender<Option<bool>> },
    /// The program ended.
    Gone(String),
}

/// Somebody an agent started for a part of its work. What is `None` did not change.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Helper {
    pub id: String,
    pub title: Option<String>,
    /// What sort of helper it is, in the program's own words.
    pub kind: Option<String>,
    /// What it did last.
    pub line: Option<String>,
    pub state: Option<HelperState>,
}

/// Something the program lets people choose: its model, how hard it thinks, how freely it works.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Opt {
    pub id: String,
    pub name: String,
    /// `model`, `effort`, `mode` or `other`.
    pub kind: String,
    pub value: String,
    pub choices: Vec<Pick>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pick {
    pub value: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub about: String,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Turn {
    pub input: u64,
    pub output: u64,
    pub cancelled: bool,
    pub refused: bool,
    pub cached: u64,
}

#[derive(Clone, Debug)]
pub struct Opened {
    pub session: String,
    /// It still knows what was said before.
    pub resumed: bool,
    /// It took the rules as part of what it is. Otherwise they go into the first message.
    pub knows_rules: bool,
    /// What can be chosen in it, as it is set now.
    pub options: Vec<Opt>,
}

pub struct Link {
    peer: Peer,
    /// Pi's process belongs to its translator instead.
    child: tokio::sync::Mutex<Option<Child>>,
    translator: Option<tokio::task::JoinHandle<()>>,
    can: Value,
    /// The version of the program, or of its adapter.
    pub version: String,
    ways: Value,
    launch: Launch,
    /// Its own conversation. Others that show up are those of its helpers.
    main: Arc<Mutex<String>>,
    /// What is set in the newer of the protocol's two ways.
    by_config: Mutex<Vec<String>>,
    /// True while an old conversation is read back, which nobody wants to see again.
    quiet: Arc<AtomicBool>,
}

impl Link {
    pub async fn start(launch: &Launch, cwd: &Path, incoming: mpsc::UnboundedSender<Incoming>) -> Result<Self> {
        let quiet = Arc::new(AtomicBool::new(false));
        let main = Arc::<Mutex<String>>::default();
        let ear = listen(incoming, quiet.clone(), main.clone(), launch.tells_helpers);
        let (peer, child, translator) = if launch.pi {
            let (ours, theirs) = tokio::io::duplex(1 << 20);
            let (input, output) = tokio::io::split(ours);
            let peer = Peer::new(input, output, ear);
            (peer.clone(), None, Some(tokio::spawn(crate::pi::translate(launch.clone(), theirs, peer.last_words.clone()))))
        } else {
            let mut child = spawn(launch, cwd)?;
            let (Some(input), Some(output), Some(errors)) = (child.stdout.take(), child.stdin.take(), child.stderr.take()) else { return Err(Error::Gone(String::new())) };
            let peer = Peer::new(input, output, ear);
            tokio::spawn(remember(errors, peer.last_words.clone()));
            (peer, Some(child), None)
        };
        let hello = json!({
            "protocolVersion": 1,
            "clientInfo": { "name": "harnex", "title": "Harnex", "version": env!("CARGO_PKG_VERSION") },
            "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false, "subagents": {} },
        });
        let can = peer.ask_soon("initialize", hello, START).await?;
        if can["protocolVersion"].as_u64() != Some(1) {
            return Err(Error::Said("It speaks a version of the protocol that Harnex does not know".into()));
        }
        let who = &can["agentInfo"];
        let version = who["version"].as_str().unwrap_or_default().to_string();
        Ok(Self { peer, child: child.into(), translator, can: can["agentCapabilities"].clone(), version, ways: can["authMethods"].clone(), launch: launch.clone(), main, quiet, by_config: Mutex::default() })
    }

    pub fn is_gone(&self) -> bool {
        self.peer.is_gone()
    }

    pub fn sees_pictures(&self) -> bool {
        self.can["promptCapabilities"]["image"] == true
    }

    /// It can go on with a conversation from before.
    pub fn resumes(&self) -> bool {
        !self.can["sessionCapabilities"]["resume"].is_null() || self.can["loadSession"] == true
    }

    /// Who is signed in, when the program says so in the words of the protocol.
    pub async fn account(&self) -> Option<crate::Account> {
        if self.can["auth"]["status"].is_null() {
            return None;
        }
        let said = self.peer.ask_soon("auth/status", json!({}), Duration::from_secs(20)).await.ok()?;
        let state = said["status"].as_str().or(said["state"].as_str())?;
        let account = &said["account"];
        let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
        Some(crate::Account { signed_in: state == "authenticated", who: text(if account["email"].is_string() { &account["email"] } else { &account["label"] }), plan: text(&account["plan"]) })
    }

    pub async fn plan(&self) -> Option<Vec<crate::Limit>> {
        if self.can["quota"].is_null() {
            return None;
        }
        crate::look::protocol_limits(&self.peer.ask_soon("quota/status", json!({}), Duration::from_secs(30)).await.ok()?)
    }

    /// Opens a conversation, or goes on with an old one where the agent can.
    pub async fn open(&self, cwd: &Path, tools: &[McpServer], rules: &str, old: Option<&str>) -> Result<Opened> {
        let session = &self.can["sessionCapabilities"];
        let http = self.can["mcpCapabilities"]["http"] == true;
        let pairs = |all: &BTreeMap<String, String>| all.iter().map(|(name, value)| json!({ "name": name, "value": value })).collect::<Vec<_>>();
        let servers: Vec<Value> = tools.iter().filter_map(|tool| match tool.url.as_str() {
            "" => Some(json!({ "name": tool.name, "command": tool.command, "args": tool.args, "env": pairs(&tool.env) })),
            url => http.then(|| json!({ "type": "http", "name": tool.name, "url": url, "headers": pairs(&tool.headers) })),
        }).collect();
        let mut params = json!({ "cwd": cwd, "mcpServers": servers });
        if !self.launch.meta.is_null() {
            params["_meta"] = self.launch.meta.clone();
        }
        let knows_rules = !session["systemPrompt"].is_null() && !rules.is_empty();
        if knows_rules {
            params["systemPrompt"] = json!({ "mode": "append", "content": [{ "type": "text", "text": rules }] });
        }
        if let Some(old) = old {
            let how = if !session["resume"].is_null() { Some("session/resume") } else if self.can["loadSession"] == true { Some("session/load") } else { None };
            if let Some(how) = how {
                let mut params = params.clone();
                params["sessionId"] = old.into();
                *self.main.lock().unwrap() = old.into();
                self.quiet.store(true, Ordering::Relaxed);
                let answer = self.enter(how, params).await;
                self.quiet.store(false, Ordering::Relaxed);
                match answer {
                    Ok(answer) => return Ok(Opened { session: old.into(), resumed: true, knows_rules, options: self.read(&answer) }),
                    Err(why @ (Error::Gone(_) | Error::SignIn)) => return Err(why),
                    Err(why) => tracing::info!("Could not go on with the old conversation: {why}"),
                }
            }
        }
        let answer = self.enter("session/new", params).await?;
        let id = answer["sessionId"].as_str().ok_or_else(|| Error::Said("It opened no conversation".into()))?.to_string();
        self.main.lock().unwrap().clone_from(&id);
        Ok(Opened { session: id, resumed: false, knows_rules, options: self.read(&answer) })
    }

    fn read(&self, answer: &Value) -> Vec<Opt> {
        *self.by_config.lock().unwrap() = answer["configOptions"].as_array().into_iter().flatten().filter_map(|option| option["id"].as_str().map(str::to_string)).collect();
        read_options(answer)
    }

    /// Asks to be let in. Some want to be told which of their ways to sign in counts, even when the
    /// person did that long ago. Only ways that open no window are tried.
    async fn enter(&self, how: &str, params: Value) -> Result<Value> {
        let first = self.peer.ask_soon(how, params.clone(), OPEN).await;
        let why = match first {
            Err(why @ Error::SignIn) => why,
            Err(Error::Said(why)) if why.to_lowercase().contains("auth") => Error::Said(why),
            other => return other,
        };
        let offered = |way: &str| self.ways.as_array().is_some_and(|ways| ways.iter().any(|each| each["id"] == way));
        for way in self.launch.quiet_ways.iter().filter(|way| **way == "cached_token" || offered(way)) {
            match self.peer.ask_soon("authenticate", json!({ "methodId": way }), OPEN).await {
                Ok(_) => return self.peer.ask_soon(how, params, OPEN).await,
                Err(why) => tracing::debug!("{way} did not let us in: {why}"),
            }
        }
        Err(match why { Error::Said(why) if !why.to_lowercase().contains("method") => Error::Said(why), _ => Error::SignIn })
    }

    /// Sets what the person chose, as far as the program offers it, and how freely it works.
    /// Gives back how everything is set now.
    pub async fn choose(&self, session: &str, mut options: Vec<Opt>, chosen: &BTreeMap<String, String>, want: Want) -> Vec<Opt> {
        let mut wanted: Vec<(String, String)> = chosen.iter().map(|(id, value)| (id.clone(), value.clone())).collect();
        // Another model may offer other efforts, so that one goes first.
        let order = |id: &str, options: &[Opt]| options.iter().find(|option| option.id == id).map_or(3, |option| match option.kind.as_str() { "model" => 0, "mode" => 2, _ => 1 });
        wanted.sort_by_key(|(id, _)| order(id, &options));
        if let Some(mode) = options.iter().find(|option| option.kind == "mode") {
            // Agents can decide for themselves what is safe. In Harnex the person does, so each is put
            // into the mode in which it asks. Codex runs harmless commands in a sandbox of its own.
            let names: &[&str] = match want { Want::Plan => &["plan", "read-only", "readonly", "architect", "ask", "default"], Want::Ask => &["read-only", "default", "manual", "normal", "code", "build", "approve", "ask"], Want::Work => &["workspace-write", "default", "manual", "normal", "code", "build", "approve"] };
            // Only Codex has a sandbox behind its modes. Elsewhere `read-only` cannot change anything at all.
            let codex = mode.choices.iter().any(|choice| choice.value == "workspace-write");
            let found = names.iter().filter(|name| codex || want == Want::Plan || **name != "read-only").find_map(|name| mode.choices.iter().find(|choice| choice.value == *name || choice.value.ends_with(&format!("#{name}"))));
            if let Some(found) = found {
                wanted.retain(|(id, _)| *id != mode.id);
                wanted.push((mode.id.clone(), found.value.clone()));
            }
        }
        for (id, value) in wanted {
            let Some(at) = options.iter().position(|option| option.id == id) else { continue };
            if options[at].value == value || !options[at].choices.iter().any(|choice| choice.value == value) {
                continue;
            }
            let kind = options[at].kind.clone();
            let answer = if self.by_config.lock().unwrap().contains(&id) || !matches!(kind.as_str(), "mode" | "model") {
                self.peer.ask_soon("session/set_config_option", json!({ "sessionId": session, "configId": id, "value": value }), OPEN).await
            } else if kind == "mode" {
                self.peer.ask_soon("session/set_mode", json!({ "sessionId": session, "modeId": value }), OPEN).await
            } else {
                self.peer.ask_soon("session/set_model", json!({ "sessionId": session, "modelId": value }), OPEN).await
            };
            match answer {
                Ok(answer) if answer["configOptions"].is_array() => options = self.read(&answer),
                Ok(_) => options[at].value = value,
                Err(why) => tracing::warn!("It did not take {id} = {value}: {why}"),
            }
        }
        options
    }

    /// Says something and waits until it is through with it. What it does meanwhile comes in as `Incoming`.
    pub async fn say(&self, session: &str, blocks: &[Block]) -> Result<Turn> {
        let pictures = self.sees_pictures();
        let prompt: Vec<Value> = blocks.iter().filter_map(|block| match block {
            Block::Text(text) => Some(json!({ "type": "text", "text": text })),
            Block::Picture { mime, bytes } => pictures.then(|| json!({ "type": "image", "mimeType": mime, "data": BASE64.encode(bytes) })),
            Block::File { name, path, mime } => Some(json!({ "type": "resource_link", "name": name, "mimeType": mime, "uri": file_url(path) })),
        }).collect();
        let answer = self.peer.ask("session/prompt", json!({ "sessionId": session, "prompt": prompt })).await?;
        let number = |key: &str| answer["usage"][key].as_u64().unwrap_or(0);
        Ok(Turn {
            input: number("inputTokens") + number("cachedWriteTokens"),
            cached: number("cachedReadTokens"),
            output: number("outputTokens") + number("thoughtTokens"),
            cancelled: answer["stopReason"] == "cancelled",
            refused: answer["stopReason"] == "refusal",
        })
    }

    /// Asks it to stop what it is doing. `say` then returns soon.
    pub fn stop(&self, session: &str) {
        self.peer.tell("session/cancel", json!({ "sessionId": session }));
    }

    pub async fn end(&self) {
        if let Some(translator) = &self.translator {
            translator.abort();
        }
        let mut child = self.child.lock().await;
        let Some(child) = child.as_mut() else { return };
        if let Some(id) = child.id() {
            // The whole group, or an adapter's own children would live on.
            let _ = Command::new("kill").args(["-TERM", "--", &format!("-{id}")]).stderr(Stdio::null()).status().await;
            if tokio::time::timeout(Duration::from_secs(2), child.wait()).await.is_ok() {
                return;
            }
        }
        let _ = child.kill().await;
    }
}

/// Starts the program with its input and output in our hands.
pub(crate) fn spawn(launch: &Launch, cwd: &Path) -> Result<Child> {
    let mut command = Command::new(&launch.program);
    command.args(&launch.args).env_clear().envs(launch.env.iter().map(|(name, value)| (name, value))).current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    // Its own group, so that what it started ends with it.
    command.process_group(0);
    Ok(command.spawn()?)
}

/// Keeps the last things it complained about, for when somebody asks why it stopped.
pub(crate) async fn remember(errors: impl tokio::io::AsyncRead + Unpin, words: crate::peer::LastWords) {
    let mut lines = BufReader::new(errors).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        tracing::debug!(target: "agent", "{line}");
        let mut words = words.lock().unwrap();
        words.push_back(line.chars().take(300).collect());
        if words.len() > 4 {
            words.pop_front();
        }
    }
}

/// What can be chosen, whichever of the protocol's two ways the program uses to say so.
fn read_options(opened: &Value) -> Vec<Opt> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    let pick = |choice: &Value, id: &str| Pick { value: text(&choice[id]), name: text(&choice["name"]), about: text(&choice["description"]).chars().take(160).collect() };
    let mut options: Vec<Opt> = opened["configOptions"].as_array().into_iter().flatten().filter_map(|option| {
        let id = option["id"].as_str()?;
        let kind = match (option["category"].as_str().unwrap_or(id), id) {
            ("model", _) => "model",
            ("thought_level", _) | (_, "effort" | "reasoning_effort") => "effort",
            ("mode", _) => "mode",
            _ => "other",
        };
        // Long lists come in groups.
        let choices = option["options"].as_array().into_iter().flatten().flat_map(|each| each["options"].as_array().map_or_else(|| vec![each], |group| group.iter().collect())).map(|choice| pick(choice, "value")).collect();
        Some(Opt { id: id.into(), name: text(&option["name"]), kind: kind.into(), value: match &option["currentValue"] { Value::Bool(on) => on.to_string(), value => text(value) }, choices })
    }).collect();
    for (kind, name, list, now, id) in [("mode", "Mode", &opened["modes"]["availableModes"], &opened["modes"]["currentModeId"], "id"), ("model", "Model", &opened["models"]["availableModels"], &opened["models"]["currentModelId"], "modelId")] {
        if let Some(choices) = list.as_array().filter(|_| !options.iter().any(|option| option.kind == kind)) {
            options.push(Opt { id: kind.into(), name: name.into(), kind: kind.into(), value: text(now), choices: choices.iter().map(|choice| pick(choice, id)).collect() });
        }
    }
    options.retain(|option| !option.choices.is_empty());
    options
}

fn file_url(path: &Path) -> String {
    let path = path.to_string_lossy().replace('\\', "/");
    let slash = if path.starts_with('/') { "" } else { "/" };
    let safe: String = path.bytes().map(|byte| if byte.is_ascii_alphanumeric() || b"/-_.~:".contains(&byte) { char::from(byte).to_string() } else { format!("%{byte:02X}") }).collect();
    format!("file://{slash}{safe}")
}

fn listen(incoming: mpsc::UnboundedSender<Incoming>, quiet: Arc<AtomicBool>, main: Arc<Mutex<String>>, tells: bool) -> impl FnMut(&Peer, Option<Call>) {
    // A later report on something it does leaves out what did not change.
    let mut tools: Vec<Tool> = vec![];
    let mut helpers = Helpers { tells, ..Helpers::default() };
    move |peer, call| {
        let Some(Call { method, params, id }) = call else {
            let why = peer.last_words.lock().unwrap().back().cloned().unwrap_or_default();
            let _ = incoming.send(Incoming::Gone(why));
            return;
        };
        match (method.as_str(), id) {
            ("session/update", _) if !quiet.load(Ordering::Relaxed) => {
                let update = &params["update"];
                let whose = params["sessionId"].as_str().unwrap_or_default();
                if let Some(news) = helpers.hear(update, whose, &main.lock().unwrap()) {
                    // Some mix the words of a helper into their own. They end when it does.
                    let cut = news.iter().any(|helper| matches!(helper.state, Some(HelperState::Done | HelperState::Failed)) && helpers.tools.contains_key(&helper.id));
                    news.into_iter().for_each(|helper| drop(incoming.send(Incoming::Helper(helper))));
                    if cut {
                        let _ = incoming.send(Incoming::Cut);
                    }
                    return;
                }
                for each in read_update(update, &mut tools) {
                    let _ = incoming.send(each);
                }
            }
            ("session/request_permission", Some(id)) => {
                let tool = merge(&params["toolCall"], &mut tools);
                let (answer, wait) = oneshot::channel();
                let _ = incoming.send(Incoming::May { tool, answer });
                let options = params["options"].clone();
                let peer = peer.clone();
                tokio::spawn(async move { peer.answer(id, Ok(json!({ "outcome": outcome(&options, wait.await) }))) });
            }
            (_, Some(id)) => peer.answer(id, Err((-32601, "Harnex does not do that".into()))),
            _ => {}
        }
    }
}

/// Tells an agent's own reports from those of the helpers it started.
#[derive(Default)]
struct Helpers {
    /// It says by itself when it starts one.
    tells: bool,
    /// The words of each, until they make a line.
    said: HashMap<String, String>,
    /// Tools that turned out to be helpers, and whether a conversation was found for them.
    tools: HashMap<String, bool>,
    /// Which tool started which conversation.
    started: HashMap<String, String>,
}

impl Helpers {
    /// `None` when the report is the agent's own.
    fn hear(&mut self, update: &Value, whose: &str, main: &str) -> Option<Vec<Helper>> {
        let what = update["sessionUpdate"].as_str().unwrap_or_default();
        let text = |value: &Value| value.as_str().map(str::trim).filter(|text| !text.is_empty()).map(String::from);
        if what == "subagent_update" {
            let state = &update["state"];
            let state = match state["state"].as_str().or(state.as_str()).unwrap_or_default() {
                "running" | "requires_action" => Some(HelperState::Going),
                "idle" => Some(if matches!(state["stopReason"].as_str(), Some("cancelled" | "refusal" | "error")) { HelperState::Failed } else { HelperState::Done }),
                _ => None,
            };
            return Some(vec![Helper { id: text(&update["sessionId"])?, title: text(&update["title"]).or_else(|| text(&update["description"])), kind: text(&update["_meta"]["claudeCode"]["subagentType"]), line: None, state }]);
        }
        // Somebody else's conversation: one of its helpers at work.
        let parent = text(&update["_meta"]["claudeCode"]["parentToolUseId"]);
        let other = (!whose.is_empty() && !main.is_empty() && whose != main).then(|| whose.to_string()).or(parent);
        if let Some(mut id) = other {
            // A conversation nobody announced belongs to the tool that was used just before.
            if !self.tells && !self.tools.contains_key(&id) {
                id = match self.started.get(&id) {
                    Some(tool) => tool.clone(),
                    None => match self.tools.iter_mut().find(|(_, found)| !**found) {
                        Some((tool, found)) => {
                            *found = true;
                            self.started.insert(id, tool.clone());
                            tool.clone()
                        }
                        None => id,
                    },
                };
            }
            let line = match what {
                "tool_call" => text(&update["title"]),
                "agent_message_chunk" => {
                    let said = self.said.entry(id.clone()).or_default();
                    said.push_str(update["content"]["text"].as_str().unwrap_or_default());
                    // Its last words are what it found out. They are shown a sentence at a time.
                    let ends = said.ends_with(['.', '\n', '!', '?']) || said.len() > 200;
                    ends.then(|| std::mem::take(said)).and_then(|said| text(&said.trim().into()))
                }
                _ => None,
            };
            return Some(line.map(|line| Helper { id, line: Some(line.chars().take(200).collect()), state: Some(HelperState::Going), ..Helper::default() }).into_iter().collect());
        }
        if self.tells || !matches!(what, "tool_call" | "tool_call_update") {
            return None;
        }
        let id = text(&update["toolCallId"])?;
        let new = starts_helper(update);
        if new.is_none() && !self.tools.contains_key(&id) {
            return None;
        }
        let (title, kind) = new.unwrap_or_default();
        self.tools.entry(id.clone()).or_default();
        let state = match update["status"].as_str() {
            Some("completed") => Some(HelperState::Done),
            Some("failed") => Some(HelperState::Failed),
            _ => Some(HelperState::Going),
        };
        Some(vec![Helper { id, title, kind, line: None, state }])
    }
}

/// Most start a helper with a tool. What it is called differs, what goes in hardly does. Gives back
/// what it is for and what sort it is.
fn starts_helper(update: &Value) -> Option<(Option<String>, Option<String>)> {
    let text = |value: &Value| value.as_str().map(str::trim).filter(|text| !text.is_empty()).map(String::from);
    let input = &update["rawInput"];
    let input = if input["arguments"]["prompt"].is_string() { &input["arguments"] } else { input };
    if input["prompt"].is_string() && ["subagent_type", "agent_type", "agent_name", "description"].iter().any(|key| input[key].is_string()) {
        return Some((text(&input["description"]).or_else(|| text(&update["title"])), ["subagent_type", "agent_type", "agent_name"].iter().find_map(|key| text(&input[key]))));
    }
    let kind = update["title"].as_str()?.strip_prefix("Delegating to agent '")?.trim_end_matches('\'').to_string();
    let words = kind.replace(['_', '-'], " ");
    Some((Some(words.chars().take(1).flat_map(char::to_uppercase).chain(words.chars().skip(1)).collect()), Some(kind)))
}

/// Picks the button that says what the person said.
fn outcome(options: &Value, answer: std::result::Result<Option<bool>, oneshot::error::RecvError>) -> Value {
    let Ok(answer) = answer else { return json!({ "outcome": "cancelled" }) };
    // "Always" stays with Harnex, where it can be taken back. The agent only hears a yes for this time.
    let wanted: &[&str] = if answer.is_some() { &["allow_once", "allow_always"] } else { &["reject_once", "reject_always"] };
    let found = wanted.iter().find_map(|kind| options.as_array()?.iter().find(|option| option["kind"] == *kind));
    match found {
        Some(option) => json!({ "outcome": "selected", "optionId": option["optionId"] }),
        None => json!({ "outcome": "cancelled" }),
    }
}

fn read_update(update: &Value, tools: &mut Vec<Tool>) -> Vec<Incoming> {
    match update["sessionUpdate"].as_str().unwrap_or_default() {
        "agent_message_chunk" => match update["content"]["text"].as_str() {
            Some(text) => vec![Incoming::Text(text.into())],
            None => picture(&update["content"]).map(Incoming::Picture).into_iter().collect(),
        },
        "agent_thought_chunk" => update["content"]["text"].as_str().map(|text| Incoming::Thinking(text.into())).into_iter().collect(),
        "tool_call" | "tool_call_update" => vec![Incoming::Tool(merge(update, tools))],
        "plan" => vec![Incoming::Plan(update["entries"].as_array().into_iter().flatten().filter_map(|entry| Some(Step { text: entry["content"].as_str()?.into(), state: entry["status"].as_str().unwrap_or("pending").into() })).collect())],
        "usage_update" => vec![Incoming::Context { used: update["used"].as_u64().unwrap_or(0), size: update["size"].as_u64().unwrap_or(0), cost: update["cost"]["amount"].as_f64() }],
        _ => vec![],
    }
}

fn picture(content: &Value) -> Option<Picture> {
    if content["type"] != "image" {
        return None;
    }
    let bytes = BASE64.decode(content["data"].as_str()?).ok()?;
    Some(Picture { mime: content["mimeType"].as_str().unwrap_or("image/png").into(), bytes })
}

fn merge(update: &Value, tools: &mut Vec<Tool>) -> Tool {
    let id = update["toolCallId"].as_str().unwrap_or_default();
    let at = tools.iter().position(|tool| tool.id == id).unwrap_or_else(|| {
        if tools.len() > 200 {
            tools.remove(0);
        }
        tools.push(Tool { id: id.into(), kind: "other".into(), ..Tool::default() });
        tools.len() - 1
    });
    let tool = &mut tools[at];
    if let Some(title) = update["title"].as_str().filter(|title| !title.is_empty()) {
        tool.title = title.into();
    }
    if let Some(kind) = update["kind"].as_str() {
        tool.kind = kind.into();
    }
    match update["status"].as_str() {
        Some("completed") => tool.state = ToolState::Done,
        Some("failed") => tool.state = ToolState::Failed,
        _ => {}
    }
    tool.helper |= starts_helper(update).is_some();
    let input = &update["rawInput"];
    if tool.kind == "execute" && tool.command.is_none() && !tool.title.is_empty() {
        // Some only say it in the title.
        tool.command = Some(tool.title.clone());
    }
    match &input["command"] {
        Value::String(command) => tool.command = Some(command.clone()),
        Value::Array(words) => tool.command = Some(words.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")),
        _ => {}
    }
    let mut paths: Vec<String> = update["locations"].as_array().into_iter().flatten().filter_map(|place| Some(place["path"].as_str()?.into())).collect();
    let content = update["content"].as_array().map(Vec::as_slice).unwrap_or_default();
    paths.extend(content.iter().filter(|each| each["type"] == "diff").filter_map(|each| Some(each["path"].as_str()?.to_string())));
    paths.dedup();
    if !paths.is_empty() {
        tool.paths = paths;
    }
    tool.pictures = content.iter().filter(|each| each["type"] == "content").filter_map(|each| picture(&each["content"])).collect();
    let diffs: Vec<Diff> = content.iter().filter(|each| each["type"] == "diff").filter_map(|each| Some(Diff { path: each["path"].as_str()?.into(), old: each["oldText"].as_str().map(Into::into), new: each["newText"].as_str().unwrap_or_default().into() })).collect();
    if !diffs.is_empty() {
        tool.diffs = diffs;
    }
    let text: Vec<&str> = content.iter().filter(|each| each["type"] == "content").filter_map(|each| each["content"]["text"].as_str()).collect();
    let raw = &update["rawOutput"];
    let raw = raw.as_str().or_else(|| ["formatted_output", "aggregated_output", "output", "stdout", "text", "content"].iter().find_map(|key| raw[key].as_str()));
    if !text.is_empty() {
        tool.output = text.join("\n");
    } else if let Some(raw) = raw.filter(|raw| !raw.is_empty()) {
        tool.output = raw.into();
    }
    if let Some(more) = update["_meta"]["terminal_output_delta"]["data"].as_str().or(update["_meta"]["terminal_output"]["data"].as_str()) {
        tool.output.push_str(more);
    }
    tool.output = bare(&tool.output);
    tool.saved = update["rawOutput"]["savedPath"].as_str().map(Into::into);
    let now = tool.clone();
    // A picture is passed on once, not with every later report.
    tool.pictures.clear();
    tool.saved = None;
    now
}

/// Some put what a command wrote into a block of code. On the phone it is shown as one anyway.
fn bare(text: &str) -> String {
    let trimmed = text.trim();
    let inner = trimmed.strip_prefix("```").and_then(|rest| rest.split_once('\n')).and_then(|(_, rest)| rest.strip_suffix("```"));
    match inner { Some(inner) if !inner.contains("```") => inner.trim_end().into(), _ => text.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_is_completed_by_what_was_said_before() {
        let mut tools = vec![];
        merge(&json!({ "toolCallId": "1", "title": "Run the tests", "kind": "execute", "rawInput": { "command": ["npm", "test"] } }), &mut tools);
        let tool = merge(&json!({ "toolCallId": "1", "status": "completed" }), &mut tools);
        assert_eq!((tool.title.as_str(), tool.kind.as_str(), tool.state), ("Run the tests", "execute", ToolState::Done));
        assert_eq!(tool.command.as_deref(), Some("npm test"));
    }

    #[test]
    fn what_changed_and_what_came_out_are_kept() {
        let mut tools = vec![];
        merge(&json!({ "toolCallId": "1", "title": "Edit a.rs", "kind": "edit", "content": [{ "type": "diff", "path": "/p/a.rs", "oldText": "a", "newText": "b" }] }), &mut tools);
        let tool = merge(&json!({ "toolCallId": "1", "status": "completed", "content": [{ "type": "content", "content": { "type": "text", "text": "```sh\nfine\n```" } }] }), &mut tools);
        assert_eq!((tool.diffs[0].new.as_str(), tool.output.as_str(), tool.paths[0].as_str()), ("b", "fine", "/p/a.rs"));
        let Incoming::Thinking(text) = read_update(&json!({ "sessionUpdate": "agent_thought_chunk", "content": { "type": "text", "text": "hm" } }), &mut tools).remove(0) else { panic!() };
        assert_eq!(text, "hm");
    }

    #[test]
    fn a_picture_codex_made_is_found() {
        let mut tools = vec![];
        let update = json!({ "sessionUpdate": "tool_call_update", "toolCallId": "g", "title": "Image generation", "status": "completed",
            "content": [{ "type": "content", "content": { "type": "image", "mimeType": "image/png", "data": BASE64.encode(b"png") } }],
            "rawOutput": { "status": "completed", "savedPath": "/home/a/.codex/generated_images/t/a.png" } });
        let Incoming::Tool(tool) = read_update(&update, &mut tools).remove(0) else { panic!() };
        assert_eq!(tool.pictures, [Picture { mime: "image/png".into(), bytes: b"png".into() }]);
        assert_eq!(tool.saved.as_deref(), Some("/home/a/.codex/generated_images/t/a.png"));
        let Incoming::Tool(again) = read_update(&json!({ "sessionUpdate": "tool_call_update", "toolCallId": "g" }), &mut tools).remove(0) else { panic!() };
        assert!(again.pictures.is_empty());
    }

    #[test]
    fn helpers_are_told_apart() {
        let mut helpers = Helpers { tells: true, ..Helpers::default() };
        let new = json!({ "sessionUpdate": "subagent_update", "sessionId": "child", "title": "Find the bug", "state": { "state": "running" } });
        assert_eq!(helpers.hear(&new, "main", "main").unwrap()[0], Helper { id: "child".into(), title: Some("Find the bug".into()), state: Some(HelperState::Going), ..Helper::default() });
        let step = helpers.hear(&json!({ "sessionUpdate": "tool_call", "toolCallId": "1", "title": "Read a.rs" }), "child", "main").unwrap();
        assert_eq!((step[0].id.as_str(), step[0].line.as_deref()), ("child", Some("Read a.rs")));
        assert!(helpers.hear(&json!({ "sessionUpdate": "tool_call", "toolCallId": "2", "title": "Read b.rs" }), "main", "main").is_none());
        let end = json!({ "sessionUpdate": "subagent_update", "sessionId": "child", "state": { "state": "idle", "stopReason": "end_turn" } });
        assert_eq!(helpers.hear(&end, "main", "main").unwrap()[0].state, Some(HelperState::Done));

        let mut helpers = Helpers::default();
        let tool = json!({ "sessionUpdate": "tool_call", "toolCallId": "9", "title": "task", "rawInput": { "description": "Look around", "prompt": "Look", "subagent_type": "explore" } });
        assert_eq!(helpers.hear(&tool, "main", "main").unwrap()[0].kind.as_deref(), Some("explore"));
        assert_eq!(helpers.hear(&json!({ "sessionUpdate": "tool_call_update", "toolCallId": "9", "status": "completed" }), "main", "main").unwrap()[0].state, Some(HelperState::Done));
    }

    #[test]
    fn both_ways_to_offer_a_choice_are_read() {
        let new = json!({ "configOptions": [{ "id": "m", "name": "Model", "category": "model", "currentValue": "a", "options": [{ "name": "G", "options": [{ "value": "a", "name": "A" }, { "value": "b", "name": "B" }] }] }], "modes": { "currentModeId": "ask", "availableModes": [{ "id": "ask", "name": "Ask" }] } });
        let options = read_options(&new);
        assert_eq!((options[0].kind.as_str(), options[0].choices.len(), options[1].kind.as_str(), options[1].value.as_str()), ("model", 2, "mode", "ask"));
    }

    #[test]
    fn always_stays_with_harnex() {
        let options = json!([{ "optionId": "a", "kind": "allow_always" }, { "optionId": "b", "kind": "allow_once" }, { "optionId": "c", "kind": "reject_once" }]);
        assert_eq!(outcome(&options, Ok(Some(true)))["optionId"], "b");
        assert_eq!(outcome(&options, Ok(None))["optionId"], "c");
        assert_eq!(outcome(&json!([]), Ok(None))["outcome"], "cancelled");
    }

    #[test]
    fn a_path_becomes_an_address() {
        assert_eq!(file_url(Path::new("/a b/ü.png")), "file:///a%20b/%C3%BC.png");
    }
}
