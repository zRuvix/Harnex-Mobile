//! Working with an agent of others: what it says and does becomes what the phone shows, and what it
//! wants to do is asked about by the same rules as with Harnex's own.

use crate::{
    allow::{self, Case, Verdict},
    changes,
    chat::Chat,
    config::Mode,
    crew::Ready,
    hub::Hub,
    item::{Helper as Under, Item, Mood, State, Step, StepState, Tool, What},
    store,
    turn::End,
    usage::Used,
};
use base64::Engine;
use harnex_agents::{Block, Error, HelperState, Incoming, Launch, Link, McpServer, Opt, SeenState, ToolState, Want};
use harnex_models::{Part, Usage};
use harnex_tools::{is_inside, place, shown};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio_util::sync::CancellationToken;

/// What a chat remembers about each agent it was with.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Kept {
    /// The conversation as the agent itself calls it.
    pub sessions: BTreeMap<String, String>,
    /// The folder those belong to.
    pub root: PathBuf,
    /// The last item each of them knows about.
    pub knows: BTreeMap<String, String>,
}

/// A program that runs for one chat. It stays for a while, so that the next word is quick.
pub(crate) struct Running {
    agent: String,
    root: PathBuf,
    launch: Launch,
    link: Arc<Link>,
    ears: UnboundedReceiver<Incoming>,
    session: String,
    options: Vec<Opt>,
    /// Rules still have to go into the first message.
    rules: Option<String>,
    cost: f64,
    pub used: Instant,
}

impl Running {
    pub async fn end(self) {
        self.link.end().await;
    }
}

const MOST_HANDED: usize = 24_000;

fn path_of(chat: &Chat) -> PathBuf {
    chat.dir.join("outside.json")
}

pub(crate) fn kept(chat: &Chat) -> Kept {
    store::load(&path_of(chat)).unwrap_or_default()
}

pub(crate) fn keep(chat: &Chat, kept: &Kept) {
    if let Err(why) = store::save(&path_of(chat), kept) {
        tracing::error!("What an agent knows could not be saved: {why}");
    }
}

pub(crate) fn forget(chat: &Chat) {
    let _ = std::fs::remove_file(path_of(chat));
}

/// What was said while this agent was not there, so that a switch loses nothing.
fn told_meanwhile(items: &[Item], after: Option<&str>, but: &[String], name: impl Fn(&str) -> String, now: &str) -> Option<String> {
    let from = match after { Some(id) => items.iter().position(|item| item.id == id).map_or(0, |at| at + 1), None => 0 };
    let mut lines = vec![];
    for item in items[from.min(items.len())..].iter().filter(|item| item.under.is_none() && !but.contains(&item.id)) {
        match &item.what {
            What::User { text, images, files, .. } => {
                let paths: Vec<String> = files.iter().map(|file| file.path.display().to_string()).collect();
                lines.push(format!("Person: {text}{}{}", if images.is_empty() { "" } else { " (with pictures)" }, if paths.is_empty() { String::new() } else { format!(" (with these files: {})", paths.join(", ")) }));
            }
            What::Text { text } => lines.push(format!("Agent: {text}")),
            What::Tool(tool) if tool.state == State::Done && matches!(tool.name.as_str(), "edit" | "write" | "run" | "apply_patch") => lines.push(format!("({}{})", tool.title, if tool.detail.is_empty() || tool.detail == tool.title { String::new() } else { format!(": {}", tool.detail.lines().next().unwrap_or_default().chars().take(200).collect::<String>()) })),
            _ => {}
        }
    }
    if lines.is_empty() {
        return None;
    }
    let mut text = lines.join("\n\n");
    if text.len() > MOST_HANDED {
        let from = (text.len() - MOST_HANDED..).find(|at| text.is_char_boundary(*at)).unwrap_or(0);
        text = format!("(earlier parts are left out)\n{}", &text[from..]);
    }
    Some(format!("[Harnex] You take over a conversation that the person had with another agent. You are {} now. This is what was said and done. It is for you to know, and not to be answered:\n<before>\n{text}\n</before>\n[Harnex] The person goes on with:", name(now)))
}

impl Hub {
    pub fn agent_name(&self, id: &str) -> String {
        harnex_agents::agent(id).map_or("Harnex", |known| known.name).into()
    }

    pub(crate) fn session_of(&self, chat: &Chat, agent: &str) -> Option<String> {
        let kept = kept(chat);
        kept.sessions.get(agent).filter(|_| kept.root == chat.root()).cloned()
    }

    /// Who comes back or comes new to a chat hears what it missed.
    pub(crate) fn handed(&self, chat: &Chat, agent: &str, now: &[String]) -> Option<String> {
        let items = chat.everything();
        let kept = kept(chat);
        // Chats from before there were others know only one agent.
        if agent.is_empty() && kept.knows.is_empty() && !chat.talk.is_empty() {
            return None;
        }
        told_meanwhile(&items, kept.knows.get(agent).map(String::as_str), now, |id| self.agent_name(id), agent)
    }

    pub(crate) fn knows_all(&self, chat: &Chat, agent: &str) {
        let Some(last) = chat.everything().last().map(|item| item.id.clone()) else { return };
        let mut kept = kept(chat);
        kept.knows.insert(agent.into(), last);
        keep(chat, &kept);
    }

    pub(crate) fn allowed(&self, chat: &Chat) -> Vec<String> {
        let mut all = self.project(&chat.about().project).map(|project| project.allowed).unwrap_or_default();
        all.extend(chat.always.lock().unwrap().iter().cloned());
        all
    }

    pub(crate) fn is_own(&self, path: &Path) -> bool {
        let own = self.data.parent().unwrap_or(&self.data);
        let real = path.canonicalize().unwrap_or_else(|_| path.into());
        real.starts_with(own) && !real.starts_with(self.copies_folder()) && !real.starts_with(self.skills_folder())
    }

    /// The person's own words for every agent, for one that does not read Harnex's own prompt.
    fn rules_for(&self, chat: &Chat) -> String {
        let config = self.config();
        let mut out = String::from("You run on the person's own Linux server, and they talk to you from their phone through Harnex. The screen is small: lead with what matters and keep answers short. Nobody sits at this machine, so nothing can open a window here. When you start something that listens on a port, say the port, and the person can open it on the phone. Lines that start with [Harnex] come from the program you run in, not from the person.\n");
        if config.shared.rules && !config.about.trim().is_empty() {
            out.push_str(&format!("\nWhat the person wants from every agent:\n{}\n", config.about.trim()));
        }
        if let Some(project) = self.project(&chat.about().project) && !project.about.trim().is_empty() {
            out.push_str(&format!("\nWhat the person wants in this project:\n{}\n", project.about.trim()));
        }
        if chat.about().project.is_empty() {
            out.push_str("\nThis conversation belongs to no project. The folder you are in is only for this conversation. The person may just want to talk or ask something.\n");
        }
        out
    }

    fn servers(&self) -> Vec<McpServer> {
        let config = self.config();
        if !config.shared.mcp {
            return vec![];
        }
        config.mcp.iter().filter(|server| server.on).filter_map(|server| {
            let mut words = harnex_agents::split(&server.command).into_iter();
            let command = words.next().unwrap_or_default();
            if command.is_empty() && server.url.is_empty() {
                return None;
            }
            let mut env = server.env.clone();
            env.entry("PATH".into()).or_insert_with(|| self.tools().path(harnex_tools::shell::login_env().iter().find(|(name, _)| name == "PATH").map_or("/usr/bin:/bin", |(_, path)| path)));
            Some(McpServer { name: server.name.clone(), command, args: words.collect(), env, url: server.url.clone(), headers: server.headers.clone() })
        }).collect()
    }

    /// Starts the program, or takes the one that is still there.
    async fn enter(&self, chat: &Chat, ready: &Ready) -> Result<Running, Error> {
        let root = chat.root();
        let mut slot = chat.outside.lock().await;
        if let Some(there) = slot.take() {
            if there.agent == ready.agent.id && there.root == root && there.launch == ready.launch && !there.link.is_gone() {
                return Ok(there);
            }
            there.end().await;
        }
        drop(slot);
        chat.tell(|about| about.now = format!("Starting {}", ready.agent.name));
        let (say, ears) = unbounded_channel();
        let link = Arc::new(Link::start(&ready.launch, &root, say).await?);
        let rules = self.rules_for(chat);
        let old = self.session_of(chat, ready.agent.id);
        let opened = match link.open(&root, &self.servers(), &rules, old.as_deref()).await {
            Ok(opened) => opened,
            Err(why) => { link.end().await; return Err(why) }
        };
        let mut kept = kept(chat);
        if kept.root != root {
            kept = Kept { root: root.clone(), ..Kept::default() };
        }
        if !opened.resumed {
            // It starts with nothing, so everything that was said is new to it.
            kept.knows.remove(ready.agent.id);
        }
        kept.sessions.insert(ready.agent.id.into(), opened.session.clone());
        keep(chat, &kept);
        self.note_seen(ready.agent.id, |seen| { seen.state = SeenState::Ready; seen.why.clear(); if !opened.options.is_empty() { seen.options.clone_from(&opened.options) } });
        Ok(Running { agent: ready.agent.id.into(), root, launch: ready.launch.clone(), link, ears, session: opened.session, options: opened.options, rules: (!opened.knows_rules && !opened.resumed).then_some(rules), cost: 0.0, used: Instant::now() })
    }

    /// One turn with an agent of others: from what the person said to its last word.
    pub(crate) async fn run_outside(self: &Arc<Self>, chat: &Arc<Chat>, stop: &CancellationToken) -> End {
        loop {
            let waiting = std::mem::take(&mut *chat.waiting.lock().unwrap());
            if waiting.is_empty() {
                return End::Through;
            }
            let about = chat.about();
            let ready = match self.ready(&about.agent) {
                Ok(ready) => ready,
                Err(why) => { self.unread(chat, waiting); return End::Failed(why) }
            };
            let before = match tokio::time::timeout(Duration::from_secs(90), chat.changes().mark()).await {
                Ok(Ok(mark)) => Some(mark),
                _ => None,
            };
            let entering = self.enter(chat, &ready);
            let mut running = match tokio::select! { done = entering => done, () = stop.cancelled() => { self.unread(chat, waiting); return End::Stopped } } {
                Ok(running) => running,
                Err(why) => { self.unread(chat, waiting); return self.gone_wrong(chat, &ready, why).await }
            };
            let want = match about.mode { Mode::Plan => Want::Plan, Mode::Ask => Want::Ask, _ => Want::Work };
            let mut chosen = ready.hired.setup.options.clone();
            chosen.extend(about.options.clone());
            running.options = running.link.choose(&running.session, std::mem::take(&mut running.options), &chosen, want).await;
            let model = running.options.iter().find(|option| option.kind == "model").map(|option| option.choices.iter().find(|choice| choice.value == option.value).map_or(option.value.clone(), |choice| choice.name.clone())).unwrap_or_default();
            chat.tell(|about| { about.model.clone_from(&model); about.now = "Thinking".into() });

            let ids: Vec<String> = waiting.iter().map(|each| each.item.clone()).collect();
            let mut blocks = vec![];
            let mut first: Vec<String> = running.rules.take().map(|rules| format!("[Harnex] {rules}")).into_iter().collect();
            first.extend(self.handed(chat, &about.agent, &ids));
            if about.mode == Mode::Plan && !running.options.iter().any(|option| option.kind == "mode" && option.value.contains("plan")) {
                first.push("[Harnex] The person wants a plan and no changes. Look at what you need, change nothing, and say what you would do.".into());
            }
            if ready.launch.ask_for_no_helpers {
                first.push("[Harnex] The person does not want you to start other agents or helpers.".into());
            }
            if !first.is_empty() {
                blocks.push(Block::Text(format!("{}\n", first.join("\n\n"))));
            }
            for each in waiting {
                for part in each.parts {
                    match part {
                        Part::Text { text } => blocks.push(Block::Text(text)),
                        Part::Image(image) => {
                            let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(&image.data) else { continue };
                            if running.link.sees_pictures() {
                                blocks.push(Block::Picture { mime: image.mime, bytes });
                            } else if let Ok(name) = self.blobs.put(&bytes, image.mime.rsplit('/').next().unwrap_or("png")) {
                                // It cannot be shown one, but perhaps it can open the file.
                                let path = std::env::temp_dir().join("harnex-pictures").join(&name);
                                let _ = path.parent().map(std::fs::create_dir_all);
                                let _ = std::fs::write(&path, &bytes);
                                blocks.push(Block::File { name, path, mime: image.mime });
                            }
                        }
                        _ => {}
                    }
                }
                self.is_read(chat, &each.item, before.clone());
            }
            let end = self.listen_to(chat, &mut running, &blocks, &model, stop).await;
            running.used = Instant::now();
            let gone = running.link.is_gone();
            if gone { running.end().await } else { *chat.outside.lock().await = Some(running) }
            match end {
                Ok(()) => self.knows_all(chat, &about.agent),
                Err(Error::Said(why)) if why == "stopped" => { self.knows_all(chat, &about.agent); return End::Stopped }
                Err(why) => return self.gone_wrong(chat, &ready, why).await,
            }
            if chat.waiting.lock().unwrap().is_empty() {
                return End::Through;
            }
        }
    }

    /// It could not even start, so what the person said still waits to be read.
    fn unread(&self, chat: &Chat, waiting: Vec<crate::chat::Waiting>) {
        for each in &waiting {
            self.is_read(chat, &each.item, None);
        }
        *chat.unheard.lock().unwrap() = waiting;
    }

    async fn gone_wrong(self: &Arc<Self>, chat: &Chat, ready: &Ready, why: Error) -> End {
        match why {
            Error::SignIn => {
                self.note_seen(ready.agent.id, |seen| seen.state = SeenState::SignIn);
                End::Failed(format!("Sign in to {} first. That is in the settings, under Agents.", ready.agent.name))
            }
            Error::Limit { why, until } => {
                let until = match until {
                    Some(at) => Some(at),
                    // It did not say when. Perhaps its plan does.
                    None => self.plan_of(ready.agent.id, true).await.ok().and_then(|plan| plan.limits).and_then(|limits| limits.iter().filter(|limit| limit.used >= 99.0 && !limit.loose).filter_map(|limit| limit.resets).max()).map(|at| at as u64),
                };
                End::Limit { why, until }
            }
            Error::Gone(why) => End::Failed(format!("{} stopped. {why}", ready.agent.name).trim().into()),
            why => { tracing::info!("{} in {}: {why}", ready.agent.name, chat.id); End::Failed(format!("{}: {why}", ready.agent.name)) }
        }
    }

    async fn listen_to(self: &Arc<Self>, chat: &Arc<Chat>, running: &mut Running, blocks: &[Block], model: &str, stop: &CancellationToken) -> Result<(), Error> {
        // What it still said about something older.
        while running.ears.try_recv().is_ok() {}
        let (link, session) = (running.link.clone(), running.session.clone());
        let mut hears = Hears { hub: self.clone(), chat: chat.clone(), agent: running.agent.clone(), root: running.root.clone(), stop: stop.clone(), writing: None, held: String::new(), tools: HashMap::new(), helpers: HashMap::new(), cost: running.cost, spent: 0.0, priced: false };
        let say = link.say(&session, blocks);
        tokio::pin!(say);
        let mut tick = tokio::time::interval(Duration::from_millis(60));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut stopping: Option<tokio::time::Instant> = None;
        let done = loop {
            let late = async { match stopping { Some(at) => tokio::time::sleep_until(at).await, None => std::future::pending().await } };
            tokio::select! {
                biased;
                Some(news) = running.ears.recv() => hears.hear(news),
                done = &mut say => break done,
                () = stop.cancelled(), if stopping.is_none() => { link.stop(&session); stopping = Some(tokio::time::Instant::now() + Duration::from_secs(10)); }
                // It does not listen. Then it is ended.
                () = late => { link.end().await; break Err(Error::Said("stopped".into())) }
                _ = tick.tick() => hears.send(),
            }
        };
        while let Ok(news) = running.ears.try_recv() {
            hears.hear(news);
        }
        hears.close();
        hears.settle(done.is_ok() && stopping.is_none());
        running.cost = hears.cost;
        let about = chat.about();
        if let Ok(turn) = &done {
            let usage = Usage { input: turn.input, cached: turn.cached, written: 0, output: turn.output };
            if usage.total() > 0 || hears.spent > 0.0 {
                self.usage.note(Used { at: store::now(), project: about.project, chat: chat.id.clone(), agent: running.agent.clone(), endpoint: self.agent_name(&running.agent), model: if model.is_empty() { self.agent_name(&running.agent) } else { model.into() }, usage, cost: hears.spent, priced: hears.priced });
                chat.tell(|about| { about.tokens += usage.total(); about.cost += hears.spent });
            }
        }
        if stopping.is_some() {
            return Err(Error::Said("stopped".into()));
        }
        match done? {
            turn if turn.refused => Err(Error::Said("The model declined to go on with this. Put it another way, or choose another model.".into())),
            _ => Ok(()),
        }
    }

    /// Ends the program of a chat, for instance because it is to work somewhere else now.
    pub(crate) async fn part(&self, chat: &Chat) {
        if let Some(running) = chat.outside.lock().await.take() {
            running.end().await;
        }
    }

    /// Programs nobody spoke to for a while give their memory back. Their conversation is kept.
    pub(crate) async fn rest(&self) {
        for chat in self.all_chats() {
            if chat.is_busy() {
                continue;
            }
            let Ok(mut slot) = chat.outside.try_lock() else { continue };
            if slot.as_ref().is_some_and(|running| running.used.elapsed() > Duration::from_secs(600)) && let Some(running) = slot.take() {
                running.end().await;
            }
        }
    }
}

/// Turns what comes in into items.
struct Hears {
    hub: Arc<Hub>,
    chat: Arc<Chat>,
    agent: String,
    root: PathBuf,
    stop: CancellationToken,
    /// The text that is being written: its item, whether it is a thought, and since when.
    writing: Option<(String, bool, Instant)>,
    held: String,
    /// Its tools by its own names, with their items.
    tools: HashMap<String, (String, Instant)>,
    helpers: HashMap<String, String>,
    cost: f64,
    spent: f64,
    priced: bool,
}

impl Hears {
    fn hear(&mut self, news: Incoming) {
        match news {
            Incoming::Text(text) => self.write(&text, false),
            Incoming::Thinking(text) => self.write(&text, true),
            Incoming::Tool(tool) => { self.tool(&tool); }
            Incoming::Plan(steps) => self.chat.tell(|about| about.plan = steps.into_iter().map(|step| Step { text: step.text, state: match step.state.as_str() { "completed" => StepState::Done, "in_progress" => StepState::Now, _ => StepState::Open } }).collect()),
            Incoming::Picture(picture) => {
                self.close();
                if let Ok(name) = self.hub.blobs.put(&picture.bytes, picture.mime.rsplit('/').next().unwrap_or("png")) {
                    self.chat.put(&store::new_id("t"), None, What::Tool(Box::new(Tool { name: "image".into(), title: "Made a picture".into(), state: State::Done, images: vec![name], ..Tool::default() })));
                }
            }
            Incoming::Context { used, size, cost } => {
                if let Some(cost) = cost {
                    // It counts for the whole conversation, and starts again when the program does.
                    self.spent += if cost >= self.cost { cost - self.cost } else { cost };
                    self.cost = cost;
                    self.priced = true;
                }
                self.chat.tell(|about| { if used > 0 { about.filled = used } if size > 0 { about.fits = size } });
            }
            Incoming::Helper(helper) => {
                let new = !self.helpers.contains_key(&helper.id);
                let item = self.helpers.entry(helper.id.clone()).or_insert_with(|| store::new_id("t")).clone();
                if new {
                    self.close();
                    self.chat.put(&item, None, What::Tool(Box::new(Tool { name: "helper".into(), title: helper.title.clone().unwrap_or_else(|| "A helper".into()), helper: Some(Under { kind: helper.kind.clone().unwrap_or_default(), ..Under::default() }), ..Tool::default() })));
                }
                let over = matches!(helper.state, Some(HelperState::Done | HelperState::Failed));
                self.chat.tool(&item, over || new, |tool| {
                    if let Some(title) = helper.title { tool.title = title }
                    if let Some(under) = &mut tool.helper && let Some(line) = &helper.line { under.steps += 1; under.now.clone_from(line) }
                    match helper.state { Some(HelperState::Done) => tool.state = State::Done, Some(HelperState::Failed) => tool.state = State::Failed, _ => {} }
                });
            }
            Incoming::Cut => self.close(),
            Incoming::May { tool, answer } => {
                let item = self.tool(&tool);
                let verdict = self.judge(&tool);
                let (hub, chat, stop) = (self.hub.clone(), self.chat.clone(), self.stop.clone());
                tokio::spawn(async move {
                    let said = hub.permit(&chat, &stop, &item, verdict).await;
                    if said.is_err() {
                        chat.tool(&item, true, |tool| if tool.state == State::Running { tool.state = State::Denied });
                    }
                    let _ = answer.send(said.is_ok().then_some(false));
                });
            }
            Incoming::Gone(_) => {}
        }
    }

    /// Whether it may, by the same rules as for Harnex's own agent. There is no sandbox around this one.
    fn judge(&self, tool: &harnex_agents::Tool) -> Verdict {
        let allowed = self.hub.allowed(&self.chat);
        let always = |what: &str| self.chat.always.lock().unwrap().contains(what);
        let case = Case { mode: self.chat.about().mode, can_box: false, allowed: &allowed, always: &always };
        if let Some(command) = &tool.command {
            return allow::command(&case, command, None);
        }
        let paths: Vec<PathBuf> = tool.paths.iter().map(|path| place(&self.root, path)).collect();
        match tool.kind.as_str() {
            "edit" | "delete" | "move" => {
                let inside = !paths.is_empty() && paths.iter().all(|path| is_inside(&self.root, path));
                allow::write(&case, inside, paths.iter().any(|path| self.hub.is_own(path)))
            }
            "read" | "search" => {
                let secret = paths.iter().any(|path| self.hub.is_own(path) || path.components().any(|part| matches!(part.as_os_str().to_str(), Some(".ssh" | ".gnupg" | ".aws" | ".netrc" | ".git-credentials"))));
                match (secret, case.mode) { (true, Mode::Full) | (false, _) => Verdict::Go { boxed: false }, _ => Verdict::No("This is closed to agents: there are keys in it.".into()) }
            }
            "think" | "fetch" => Verdict::Go { boxed: false },
            _ => allow::reach(&case, &tool.title, false),
        }
    }

    fn write(&mut self, text: &str, thinks: bool) {
        if text.is_empty() {
            return;
        }
        if self.writing.as_ref().is_some_and(|(_, is, _)| *is != thinks) {
            self.close();
        }
        if self.writing.is_none() {
            let id = store::new_id(if thinks { "h" } else { "m" });
            self.chat.put(&id, None, if thinks { What::Thinking { text: String::new(), ms: 0 } } else { What::Text { text: String::new() } });
            self.chat.tell(|about| about.now = if thinks { "Thinking" } else { "Writing" }.into());
            self.writing = Some((id, thinks, Instant::now()));
        }
        self.held.push_str(text);
    }

    fn send(&mut self) {
        if let (Some((id, ..)), false) = (&self.writing, self.held.is_empty()) {
            self.chat.more(id, &std::mem::take(&mut self.held));
        }
    }

    fn close(&mut self) {
        self.send();
        let Some((id, _, from)) = self.writing.take() else { return };
        match self.chat.item(&id).map(|item| item.what) {
            Some(What::Text { text } | What::Thinking { text, .. }) if text.trim().is_empty() => self.chat.take_back(vec![id]),
            Some(What::Thinking { text, .. }) => self.chat.put(&id, None, What::Thinking { text: text.trim().into(), ms: from.elapsed().as_millis() as u64 }),
            Some(What::Text { text }) => {
                let line: String = text.trim().lines().next_back().unwrap_or_default().chars().take(140).collect();
                self.chat.put(&id, None, What::Text { text: text.trim().into() });
                self.chat.tell(|about| about.now = line);
            }
            _ => {}
        }
    }

    /// Shows one of its tools, new or changed. Gives back its item.
    fn tool(&mut self, tool: &harnex_agents::Tool) -> String {
        let new = !self.tools.contains_key(&tool.id) || tool.id.is_empty();
        if new {
            self.close();
            self.tools.insert(tool.id.clone(), (store::new_id("t"), Instant::now()));
        }
        let (item, from) = self.tools[&tool.id].clone();
        let name = if tool.command.is_some() { "run" } else { match tool.kind.as_str() { "edit" | "delete" | "move" => "edit", "read" => "read", "search" => "grep", "fetch" => "fetch", "execute" => "run", "think" => "think", _ => "tool" } };
        let root = format!("{}/", self.root.display());
        // Some put a shell around it, or a name before it. The command itself says it best.
        let title = tool.command.as_deref().map(|command| ["/bin/bash -lc ", "bash -lc ", "/bin/bash -c ", "bash -c ", "/bin/sh -c "].iter().find_map(|shell| command.strip_prefix(shell)).map_or(command, |inner| inner.trim_matches(['\'', '"'])).lines().next().unwrap_or_default().to_string()).filter(|title| !title.is_empty()).unwrap_or_else(|| tool.title.clone());
        let title: String = title.replace(&root, "").trim().trim_matches('`').chars().take(200).collect();
        let images: Vec<String> = tool.pictures.iter().filter_map(|picture| self.hub.blobs.put(&picture.bytes, picture.mime.rsplit('/').next().unwrap_or("png")).ok()).collect();
        let diffs: Vec<_> = tool.diffs.iter().map(|diff| changes::difference(&shown(&self.root, &place(&self.root, &diff.path)), diff.old.as_deref().unwrap_or_default(), &diff.new)).filter(|change| change.added + change.removed > 0).collect();
        let over = tool.state != ToolState::Going;
        let line = tool.command.clone().unwrap_or_else(|| title.clone()).lines().next().unwrap_or_default().chars().take(140).collect::<String>();
        let fill = |shown: &mut Tool| {
            shown.name = name.into();
            if !title.is_empty() { shown.title.clone_from(&title) }
            if let Some(command) = &tool.command { shown.detail.clone_from(command) }
            if !tool.output.is_empty() { shown.output = tool.output.chars().take(40_000).collect() }
            if !diffs.is_empty() { shown.changes = diffs }
            shown.images.extend(images);
            if !matches!(shown.state, State::Asking | State::Denied) {
                shown.state = match tool.state { ToolState::Going => State::Running, ToolState::Done => State::Done, ToolState::Failed => State::Failed };
            }
            if over { shown.ms = from.elapsed().as_millis() as u64 }
        };
        if new {
            let mut shown = Tool::default();
            fill(&mut shown);
            self.chat.put(&item, None, What::Tool(Box::new(shown)));
        } else {
            self.chat.tool(&item, over, fill);
        }
        if !over && self.chat.about().mood == Mood::Working {
            self.chat.tell(|about| about.now = line);
        }
        item
    }

    /// Nothing may look as if it still went on after the end.
    fn settle(&mut self, good: bool) {
        for item in self.tools.values().map(|(item, _)| item).chain(self.helpers.values()) {
            if self.chat.item(item).is_some_and(|item| matches!(&item.what, What::Tool(tool) if matches!(tool.state, State::Running | State::Asking))) {
                self.chat.tool(item, true, |tool| { tool.state = if good { State::Done } else { State::Stopped }; tool.asks = None });
            }
        }
        let _ = &self.agent;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_switch_hands_over_what_was_said() {
        let item = |id: &str, what| Item { id: id.into(), rev: 1, at: 1, under: None, what };
        let said = |text: &str| What::User { text: text.into(), images: vec![], files: vec![], before: None, waits: false };
        let items = [item("1", said("Hello")), item("2", What::Text { text: "Hi" .into() }), item("3", said("More")), item("4", What::Text { text: "Sure".into() }), item("5", said("Now you"))];
        let all = told_meanwhile(&items, None, &["5".into()], |_| "Codex".into(), "codex").unwrap();
        assert!(all.contains("Person: Hello") && all.contains("Agent: Sure") && !all.contains("Now you") && all.contains("You are Codex now"));
        let some = told_meanwhile(&items, Some("2"), &["5".into()], |_| "x".into(), "x").unwrap();
        assert!(!some.contains("Hello") && some.contains("More"));
        assert_eq!(told_meanwhile(&items, Some("4"), &["5".into()], |_| "x".into(), "x"), None);
    }
}
