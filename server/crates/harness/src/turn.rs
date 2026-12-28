//! The loop. Ask the model, do what it wants, tell it what came out, and again, until it is through.

use crate::{
    chat::{Chat, Entry, Frozen, Talk},
    config::Mode,
    hub::Hub,
    item::{Mood, StepState, Tool, What},
    prompt, store,
    tools::{self, Kind},
    usage::Used,
};
use harnex_models::{Delta, Effort, Endpoint, Error, Message, Model, Part, Request, Role, Stop, ToolSpec, weigh};
use harnex_tools::shell;
use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
    sync::{Arc, Mutex, atomic::{AtomicU64, Ordering}},
    time::{Duration, Instant},
};
use tokio::sync::mpsc::unbounded_channel;
use tokio_util::sync::CancellationToken;

/// A helper that is not through after this many steps has lost its way.
const MOST_HELPER_STEPS: u32 = 120;

/// What was changed and what was tried since.
#[derive(Default)]
struct Care {
    /// Code was changed and nothing was run after it.
    open: bool,
    asked_to_check: bool,
    check_failed: u32,
    edits: HashMap<String, u32>,
    /// What was called with what, and what came out, to notice when it goes in circles.
    calls: HashMap<u64, u32>,
}

pub(crate) struct Worker {
    pub hub: Arc<Hub>,
    pub chat: Arc<Chat>,
    pub kind: Kind,
    /// The item of the helper on the phone. `None` for the agent itself.
    pub under: Option<String>,
    pub stop: CancellationToken,
    pub talk: Arc<Talk>,
    pub system: String,
    pub specs: Vec<ToolSpec>,
    pub endpoint: Endpoint,
    pub key: String,
    pub model: Model,
    pub effort: Effort,
    /// Tokens in the conversation, as the endpoint counted them last.
    pub filled: AtomicU64,
    care: Mutex<Care>,
}

pub(crate) enum End {
    Through,
    Stopped,
    Failed(String),
    /// Nothing is left for now. It goes on when there is room again.
    Limit { why: String, until: Option<u64> },
}

impl Worker {
    pub fn main(hub: Arc<Hub>, chat: Arc<Chat>, stop: CancellationToken) -> Result<Self, String> {
        let about = chat.about();
        let (endpoint, key, model) = hub.model(&about.pick)?;
        let frozen = chat.frozen.lock().unwrap().clone();
        let frozen = frozen.unwrap_or_else(|| {
            let config = hub.config();
            let mut specs = tools::specs(Kind::Main, &model.id, config.search != harnex_tools::web::Searcher::None, !crate::skills::find(Some(&chat.root()), &hub.skills_folder()).is_empty());
            specs.extend(hub.mcp.specs());
            let new = Frozen { system: prompt::SYSTEM.into(), tools: specs };
            chat.freeze(Some(new.clone()));
            new
        });
        Ok(Self { talk: chat.talk.clone(), filled: about.filled.into(), kind: Kind::Main, under: None, stop, system: frozen.system, specs: frozen.tools, endpoint, key, model, effort: about.effort, care: Mutex::default(), hub, chat })
    }

    pub fn for_helper(from: &Worker, item: &str, kind: Kind, system: &str) -> Self {
        // Looking around does not need the best model, when the person named a smaller one.
        let small = if kind == Kind::Look { from.hub.config().small.and_then(|pick| from.hub.model(&pick).ok()) } else { None };
        let (endpoint, key, model) = small.unwrap_or_else(|| (from.endpoint.clone(), from.key.clone(), from.model.clone()));
        let mut specs = tools::specs(kind, &model.id, from.specs.iter().any(|spec| spec.name == "search"), from.specs.iter().any(|spec| spec.name == "skill"));
        if kind == Kind::Work {
            specs.extend(from.specs.iter().filter(|spec| spec.name.starts_with("mcp__")).cloned());
        }
        Self { talk: Arc::default(), filled: 0.into(), kind, under: Some(item.into()), stop: from.stop.child_token(), system: system.into(), specs, endpoint, key, model, effort: from.effort, care: Mutex::default(), hub: from.hub.clone(), chat: from.chat.clone() }
    }

    pub fn edited(&self, path: &Path) {
        let mut care = self.care.lock().unwrap();
        // Nobody can test a text.
        if !path.extension().is_some_and(|end| matches!(end.to_str(), Some("md" | "txt" | "svg" | "csv"))) {
            care.open = true;
            care.asked_to_check = false;
        }
        *care.edits.entry(path.display().to_string()).or_default() += 1;
    }

    pub fn checked(&self) {
        self.care.lock().unwrap().open = false;
    }

    /// For helpers: from the job to the report.
    pub async fn see_through(self: Arc<Self>, job: String) -> Result<String, String> {
        self.talk.add(None, Message::user(job));
        match self.work().await {
            End::Through => {
                let report = self.talk.messages().iter().rev().find(|message| message.role == Role::Assistant).map(Message::text).unwrap_or_default();
                if report.trim().is_empty() { Err("The helper ended without a report.".into()) } else { Ok(report) }
            }
            End::Stopped => Err("The person stopped it.".into()),
            End::Failed(why) | End::Limit { why, .. } => Err(format!("The helper could not go on: {why}")),
        }
    }

    pub async fn work(&self) -> End {
        let (mut steps, mut cut, mut too_long) = (0, 0, 0);
        loop {
            if self.stop.is_cancelled() {
                return End::Stopped;
            }
            steps += 1;
            if self.under.is_some() && steps > MOST_HELPER_STEPS {
                return End::Failed(format!("it was not through after {MOST_HELPER_STEPS} steps"));
            }
            if let Some(most) = self.hub.over_limit() {
                return End::Failed(format!("Today's limit of {most} tokens is reached. You can change it in the settings."));
            }
            let added = self.talk.entries().iter().rev().take_while(|entry| entry.message.role == Role::User).map(|entry| entry.message.weight()).sum();
            let fresh = if self.filled.load(Ordering::Relaxed) == 0 { weigh(&self.system) + self.specs.iter().map(|spec| weigh(&spec.schema.to_string()) + weigh(&spec.description)).sum::<u64>() + self.talk.messages().iter().map(Message::weight).sum::<u64>() } else { added };
            if self.is_full(fresh) && self.talk.entries().len() > 2
                && let Err(why) = self.compact().await {
                    return ended(why);
                }
            let reply = match self.answer().await {
                Ok(reply) => reply,
                // It counts differently than we thought.
                Err(Error::TooLong) if too_long < 2 => {
                    too_long += 1;
                    if let Err(why) = self.compact().await {
                        return ended(why);
                    }
                    continue;
                }
                Err(why) => return ended(why),
            };
            let calls: Vec<_> = reply.parts.iter().filter_map(|part| if let Part::Call { id, name, args, bad } = part { Some((id.clone(), name.clone(), args.clone(), bad.clone())) } else { None }).collect();
            if !reply.parts.is_empty() {
                self.talk.add(None, Message { role: Role::Assistant, parts: reply.parts });
            }
            if reply.stop == Stop::Refused {
                // Nothing of what it still wanted to do is done.
                self.talk.settle("Not done.");
                return End::Failed("The model declined to go on with this. Put it another way, or choose another model.".into());
            }
            if calls.is_empty() {
                if reply.stop == Stop::Length && cut < 3 {
                    cut += 1;
                    self.talk.add(None, Message::user("[Harnex] Your answer was cut because it got too long. Go on exactly where it stopped. Write long files in several steps."));
                    continue;
                }
                match self.may_finish().await {
                    None => return End::Through,
                    Some(more) => { self.talk.add(None, Message::user(more)); continue }
                }
            }
            cut = 0;
            let mut parts = self.use_tools(calls).await;
            if self.under.is_none() {
                // What the person said meanwhile. It is read now, and not after everything is done.
                for waiting in std::mem::take(&mut *self.chat.waiting.lock().unwrap()) {
                    parts.push(Part::Text { text: "[Harnex] The person says, while you work:".into() });
                    parts.extend(waiting.parts);
                    self.hub.is_read(&self.chat, &waiting.item, None);
                }
            }
            self.talk.add(None, Message { role: Role::User, parts });
        }
    }

    /// One answer from the model, shown on the phone while it is written.
    async fn answer(&self) -> Result<harnex_models::Reply, Error> {
        let messages = self.talk.messages();
        let request = Request { endpoint: &self.endpoint, key: &self.key, model: &self.model, system: &self.system, tools: &self.specs, messages: &messages, effort: self.effort, session: &self.chat.id };
        let (out, mut deltas) = unbounded_channel();
        let asked = async {
            let reply = self.hub.client.ask(&request, &out, &self.stop).await;
            drop(out);
            reply
        };
        let show = async {
            let mut now = Writing::default();
            let mut tick = tokio::time::interval(Duration::from_millis(60));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tokio::select! {
                    delta = deltas.recv() => match delta {
                        Some(delta) => self.take(&mut now, delta),
                        None => break,
                    },
                    _ = tick.tick() => self.send(&mut now),
                }
            }
            self.close(&mut now);
            now
        };
        let (reply, now) = tokio::join!(asked, show);
        match reply {
            Ok(reply) => {
                let usage = reply.usage;
                let total = usage.total();
                self.filled.store(total, Ordering::Relaxed);
                let about = self.chat.about();
                let cost = self.hub.usage.add(Used { at: store::now(), project: about.project, chat: self.chat.id.clone(), agent: String::new(), endpoint: self.endpoint.name.clone(), model: self.model.id.clone(), usage, cost: 0.0, priced: false }, self.model.price);
                self.chat.tell(|chat| {
                    chat.tokens += total;
                    chat.cost += cost;
                    if self.under.is_none() {
                        chat.filled = total;
                        chat.fits = self.model.context;
                    }
                });
                Ok(reply)
            }
            Err(why) => {
                // Half an answer is no answer: the model does not know about it either.
                if !matches!(why, Error::Stopped) {
                    self.chat.take_back(now.made);
                }
                Err(why)
            }
        }
    }

    fn take(&self, now: &mut Writing, delta: Delta) {
        match delta {
            Delta::Text(text) => {
                self.open(now, false);
                now.held.push_str(&text);
            }
            Delta::Thinking(text) => {
                self.open(now, true);
                now.held.push_str(&text);
            }
            Delta::Call { name, .. } => {
                self.close(now);
                if now.call != name && self.under.is_none() {
                    let words = match name.as_str() { "edit" | "write" | "apply_patch" => "Writing a change", "run" => "Writing a command", "helper" => "Briefing a helper", _ => "Choosing the next step" };
                    self.chat.tell(|chat| chat.now = words.into());
                    now.call = name;
                }
            }
            Delta::Again { why, wait, attempt } => {
                self.chat.take_back(std::mem::take(&mut now.made));
                *now = Writing::default();
                let seconds = wait.as_secs().max(1);
                self.chat.tell(|chat| chat.now = format!("{why}. Trying again in {seconds} s ({attempt})"));
            }
        }
    }

    fn open(&self, now: &mut Writing, thinks: bool) {
        if now.item.as_ref().is_some_and(|(_, is, _)| *is != thinks) {
            self.close(now);
        }
        if now.item.is_none() {
            let id = store::new_id(if thinks { "h" } else { "m" });
            self.chat.put(&id, self.under.as_deref(), if thinks { What::Thinking { text: String::new(), ms: 0 } } else { What::Text { text: String::new() } });
            now.made.push(id.clone());
            now.item = Some((id, thinks, Instant::now()));
            if self.under.is_none() {
                self.chat.tell(|chat| chat.now = if thinks { "Thinking" } else { "Writing" }.into());
            }
        }
    }

    fn send(&self, now: &mut Writing) {
        if let (Some((id, ..)), false) = (&now.item, now.held.is_empty()) {
            self.chat.more(id, &std::mem::take(&mut now.held));
        }
    }

    /// The text is complete. Now it is saved.
    fn close(&self, now: &mut Writing) {
        self.send(now);
        let Some((id, thinks, from)) = now.item.take() else { return };
        let Some(item) = self.chat.item(&id) else { return };
        match item.what {
            What::Text { text } | What::Thinking { text, .. } if text.trim().is_empty() => { now.made.retain(|made| *made != id); self.chat.take_back(vec![id]) }
            What::Thinking { text, .. } => self.chat.put(&id, None, What::Thinking { text: text.trim().into(), ms: from.elapsed().as_millis() as u64 }),
            What::Text { text } => {
                let line: String = text.trim().lines().next_back().unwrap_or_default().chars().take(140).collect();
                self.chat.put(&id, None, What::Text { text: text.trim().into() });
                if !thinks && self.under.is_none() {
                    self.chat.tell(|chat| chat.now = line);
                }
            }
            _ => {}
        }
    }

    /// Asks without showing anything.
    pub async fn quietly(&self, system: &str, tools: &[ToolSpec], messages: &[Message]) -> Result<String, Error> {
        let (out, _hears) = unbounded_channel();
        let request = Request { endpoint: &self.endpoint, key: &self.key, model: &self.model, system, tools, messages, effort: self.effort, session: &self.chat.id };
        let reply = self.hub.client.ask(&request, &out, &self.stop).await?;
        let about = self.chat.about();
        let total = reply.usage.total();
        let cost = self.hub.usage.add(Used { at: store::now(), project: about.project, chat: self.chat.id.clone(), agent: String::new(), endpoint: self.endpoint.name.clone(), model: self.model.id.clone(), usage: reply.usage, cost: 0.0, priced: false }, self.model.price);
        self.chat.tell(|chat| { chat.tokens += total; chat.cost += cost });
        Ok(Message { role: Role::Assistant, parts: reply.parts }.text())
    }

    /// Does everything the model asked for. What only looks runs at the same time, the rest in order.
    async fn use_tools(&self, calls: Vec<(String, String, serde_json::Value, Option<String>)>) -> Vec<Part> {
        let mut parts = vec![];
        let mut hints = vec![];
        let mut rest = calls.as_slice();
        while !rest.is_empty() {
            let beside = rest.iter().take_while(|call| tools::runs_beside(&call.1)).count().clamp(1, 12);
            let (group, after) = rest.split_at(beside);
            rest = after;
            let items: Vec<String> = group.iter().map(|(_, name, args, _)| self.begin(name, args)).collect();
            let done = futures_util::future::join_all(group.iter().zip(&items).map(|((_, name, args, bad), item)| self.call(item, name, args, bad.as_deref()))).await;
            for ((id, name, args, _), done) in group.iter().zip(done) {
                hints.extend(self.circles(name, args, &done.text));
                parts.push(Part::Result { id: id.clone(), name: name.clone(), text: if done.text.is_empty() { "(nothing)".into() } else { done.text }, images: done.images, error: done.error });
            }
        }
        hints.dedup();
        parts.extend(hints.into_iter().map(|text| Part::Text { text }));
        parts
    }

    /// Notices when the same thing is tried over and over.
    fn circles(&self, name: &str, args: &serde_json::Value, came: &str) -> Option<String> {
        let mut care = self.care.lock().unwrap();
        let mut hasher = DefaultHasher::new();
        (name, args.to_string(), came).hash(&mut hasher);
        let count = care.calls.entry(hasher.finish()).or_default();
        *count += 1;
        if *count == 3 && !matches!(name, "app" | "plan") {
            return Some(format!("[Harnex] You used {name} three times in the same way, and the same came out each time. Something you assume is wrong. Look at it from another side before you go on."));
        }
        if matches!(name, "edit" | "apply_patch" | "write")
            && let Some((path, count)) = care.edits.iter_mut().find(|(_, count)| **count >= 12) {
                *count = 0;
                return Some(format!("[Harnex] You changed {path} twelve times now. Stop for a moment: is this still the right way? Read the whole file once more, and think about what really causes the problem."));
            }
        None
    }

    /// It says that it is done. Is it? Gives back what it should hear if not.
    async fn may_finish(&self) -> Option<String> {
        let mode = self.mode();
        let (open, asked, failed) = { let care = self.care.lock().unwrap(); (care.open, care.asked_to_check, care.check_failed) };
        if self.kind == Kind::Look || mode == Mode::Plan {
            return None;
        }
        let project = self.hub.project(&self.chat.about().project).unwrap_or_default();
        let changed = !self.care.lock().unwrap().edits.is_empty();
        if self.kind == Kind::Main && !project.check.trim().is_empty() && changed && failed < 3 {
            if let Some(why) = self.check(&project.check).await {
                self.care.lock().unwrap().check_failed += 1;
                return Some(format!("[Harnex] The person set a check that runs before you are done: `{}`. It fails:\n{why}\nFix what is wrong, or say why it cannot pass.", project.check));
            }
            let mut care = self.care.lock().unwrap();
            care.edits.clear();
            care.open = false;
            return None;
        }
        if open && !asked {
            self.care.lock().unwrap().asked_to_check = true;
            return Some("[Harnex] You changed code and have not run anything since. Check that it works now: the tests, the build, or the program itself. Compare it with what was asked. If there is really nothing to run here, just give the person your closing words again.".into());
        }
        None
    }

    /// Runs the person's own check. It was set by the person, so nobody is asked.
    async fn check(&self, command: &str) -> Option<String> {
        let item = store::new_id("t");
        self.chat.put(&item, None, What::Tool(Box::new(Tool { name: "check".into(), title: "Checking the work".into(), detail: command.into(), ..Default::default() })));
        self.chat.tell(|chat| chat.now = "Checking the work".into());
        let from = Instant::now();
        let limit = Duration::from_secs(900);
        let done = shell::run(shell::Order { command, folder: &self.chat.root(), rules: None, env: &[] }, limit, |_| {}, &self.stop).await;
        let (ok, text) = match &done { Ok(done) => (done.code == Some(0) || done.stopped, done.told(limit)), Err(why) => (false, why.clone()) };
        self.chat.tool(&item, true, |tool| { tool.state = if ok { crate::item::State::Done } else { crate::item::State::Failed }; tool.output = text.clone(); tool.ms = from.elapsed().as_millis() as u64 });
        (!ok).then_some(text)
    }
}

fn ended(why: Error) -> End {
    if matches!(why, Error::Stopped) {
        return End::Stopped;
    }
    let why = why.to_string();
    match harnex_agents::limit(&why) { Some(until) => End::Limit { why, until }, None => End::Failed(why) }
}

/// What is being written right now.
#[derive(Default)]
struct Writing {
    item: Option<(String, bool, Instant)>,
    held: String,
    made: Vec<String>,
    call: String,
}

impl Hub {
    /// Starts the agent of a chat, if it does not run already.
    pub(crate) fn wake(self: &Arc<Self>, chat: &Arc<Chat>) {
        let stop = CancellationToken::new();
        {
            let mut running = chat.running.lock().unwrap();
            if running.is_some() {
                return;
            }
            *running = Some(stop.clone());
        }
        let (hub, chat) = (self.clone(), chat.clone());
        tokio::spawn(async move {
            chat.tell(|about| { about.mood = Mood::Working; about.since = store::now(); about.at = store::now(); about.now = "Starting".into() });
            let outside = !chat.about().agent.is_empty();
            let end = if outside { hub.run_outside(&chat, &stop).await } else { hub.run(&chat, &stop).await };
            *chat.running.lock().unwrap() = None;
            let last = chat.about().now;
            match end {
                End::Through => {
                    chat.tell(|about| { about.mood = Mood::Idle; about.at = store::now(); about.fresh = true; about.helpers = 0; if about.plan.iter().all(|step| step.state == StepState::Done) { about.plan.clear() } });
                    hub.news("done", &chat, &last);
                }
                End::Stopped => {
                    chat.talk.settle("The person stopped it before it was done.");
                    chat.tell(|about| { about.mood = Mood::Idle; about.at = store::now(); about.helpers = 0; about.now = "Stopped".into() });
                    chat.note("You stopped it.", false);
                }
                End::Limit { why, until } => {
                    chat.talk.settle("It was not done, because the plan or the key has nothing left for now.");
                    hub.limited(&chat, &why, until);
                }
                End::Failed(why) => {
                    chat.talk.settle("It was not done, because the work was interrupted.");
                    chat.note(&why, true);
                    chat.tell(|about| { about.mood = Mood::Failed; about.at = store::now(); about.fresh = true; about.helpers = 0; about.now = why.clone() });
                    hub.news("failed", &chat, &why);
                }
            }
            hub.turn_over();
            // Something may have come in at the very last moment.
            if !chat.waiting.lock().unwrap().is_empty() && !stop.is_cancelled() {
                hub.wake(&chat);
            }
        });
    }

    async fn run(self: &Arc<Self>, chat: &Arc<Chat>, stop: &CancellationToken) -> End {
        loop {
            let waiting = std::mem::take(&mut *chat.waiting.lock().unwrap());
            let goes_on = waiting.is_empty();
            if goes_on && !chat.talk.entries().last().is_some_and(|entry| entry.message.role == Role::User) {
                return End::Through;
            }
            if !goes_on {
                // How the files were before this, so that the person can come back to it.
                let before = match tokio::time::timeout(Duration::from_secs(90), chat.changes().mark()).await {
                    Ok(Ok(mark)) => Some(mark),
                    Ok(Err(why)) => { tracing::warn!("The files could not be remembered: {why}"); None }
                    Err(_) => None,
                };
                let mut parts = vec![];
                if chat.talk.is_empty() {
                    parts.push(Part::Text { text: self.first_words(chat) });
                } else if let Some(mode) = self.mode_changed(chat) {
                    parts.push(Part::Text { text: mode });
                }
                let ids: Vec<String> = waiting.iter().map(|each| each.item.clone()).collect();
                if let Some(text) = self.handed(chat, "", &ids) {
                    parts.push(Part::Text { text });
                }
                let first = waiting[0].item.clone();
                for each in waiting {
                    parts.extend(each.parts);
                    self.is_read(chat, &each.item, before.clone());
                }
                let new = Message { role: Role::User, parts };
                // After a stop the last message can be from the person already. Two in a row are put together.
                let mut entries = chat.talk.entries();
                match entries.last_mut().filter(|entry| entry.message.role == Role::User) {
                    Some(last) => { last.message.parts.extend(new.parts); last.item = last.item.take().or(Some(first)); chat.talk.replace(entries) }
                    None => chat.talk.add(Some(first), new),
                }
            }
            let worker = match Worker::main(self.clone(), chat.clone(), stop.clone()) {
                Ok(worker) => worker,
                Err(why) => return End::Failed(why),
            };
            let end = worker.work().await;
            self.knows_all(chat, "");
            match end {
                End::Through if !chat.waiting.lock().unwrap().is_empty() => {}
                end => return end,
            }
        }
    }

    /// Takes a conversation back to before one of the person's messages.
    pub(crate) fn cut_talk(chat: &Chat, item: &str) -> bool {
        let mut entries: Vec<Entry> = chat.talk.entries();
        let Some(at) = entries.iter().position(|entry| entry.item.as_deref() == Some(item)) else { return false };
        entries.truncate(at);
        chat.talk.replace(entries);
        true
    }
}
