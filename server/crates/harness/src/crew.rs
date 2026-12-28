//! The agents of others: which are here, who is signed in, how much of a plan is left, and what
//! each works with. Nothing is started for this unless the person looks or a chat needs it.

use crate::{
    config::{Hired, Pick, Way},
    hub::Hub,
    item::Event,
    store,
};
use anyhow::{Context, Result, bail};
use harnex_agents::{AGENTS, Agent, Door, Format, Limit, Provider, Seen, SeenState, Tools, Use, agent, around, launch};
use harnex_models::Kind;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::{HashMap, HashSet}, path::PathBuf, sync::{Arc, Mutex}, time::Duration};

/// How much of a plan was used, and when that was asked.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Plan {
    pub at: u64,
    /// `None` when the agent does not tell.
    pub limits: Option<Vec<Limit>>,
}

impl Plan {
    /// One of its windows began anew since, so its number is not true any more.
    fn is_over(&self) -> bool {
        let now = store::now() as i64;
        self.limits.iter().flatten().any(|limit| limit.resets.is_some_and(|at| at <= now))
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    seen: HashMap<String, Seen>,
    plans: HashMap<String, Plan>,
    newest: HashMap<String, String>,
}

#[derive(Default)]
pub(crate) struct Crew {
    kept: Mutex<Kept>,
    looking: Mutex<HashSet<String>>,
}

/// What an agent works with right now, ready to be started.
pub(crate) struct Ready {
    pub agent: &'static Agent,
    pub hired: Hired,
    pub launch: harnex_agents::Launch,
}

impl Crew {
    pub fn open(hub: &std::path::Path) -> Self {
        Self { kept: Mutex::new(store::load(&hub.join("agents.json")).unwrap_or_default()), looking: Mutex::default() }
    }
}

impl Hub {
    pub fn tools(&self) -> Tools {
        Tools(self.data.parent().unwrap_or(&self.data).join("tools"))
    }

    pub(crate) fn hired(&self, id: &str) -> Hired {
        Self::fitting(id, self.config().agents.get(id).cloned().unwrap_or_default())
    }

    /// One without accounts works with a key from the start.
    fn fitting(id: &str, mut hired: Hired) -> Hired {
        if let Some(known) = agent(id).filter(|known| !known.account && hired.way == Way::Account) {
            hired.way = if known.key.is_some() { Way::Key } else { Way::Endpoint };
        }
        hired
    }

    fn own_path() -> &'static str {
        harnex_tools::shell::login_env().iter().find(|(name, _)| name == "PATH").map_or("/usr/local/bin:/usr/bin:/bin", |(_, path)| path)
    }

    pub(crate) fn program(&self, known: &Agent) -> Option<PathBuf> {
        known.find(&self.hired(known.id).setup.program, &self.tools(), Self::own_path())
    }

    /// The person's endpoint, the way the agents of others hear about it.
    fn provider(&self, pick: &Pick) -> Result<Provider, String> {
        let config = self.config();
        let endpoint = config.endpoints.iter().find(|endpoint| endpoint.id == pick.endpoint).ok_or("Its endpoint is not in the settings any more. Choose another one.")?;
        let url = endpoint.url.trim_end_matches('/').to_string();
        let (format, url) = match endpoint.kind {
            // Ours takes the address with or without the version. This language is spoken below it.
            Kind::Anthropic => (Format::Anthropic, url.trim_end_matches("/messages").trim_end_matches("/v1").to_string()),
            Kind::Responses => (Format::Responses, url.trim_end_matches("/responses").to_string()),
            Kind::Openai => (Format::Chat, url.trim_end_matches("/chat/completions").to_string()),
        };
        let id = if url.contains("api.anthropic.com") { "anthropic" } else { "own" };
        Ok(Provider { id: id.into(), name: endpoint.name.clone(), doors: vec![Door { format, url }], model: pick.model.clone(), key: self.key_of(&endpoint.id) })
    }

    /// Which of the person's endpoints an agent understands.
    fn fits(known: &Agent, kind: Kind) -> bool {
        known.takes.contains(&match kind { Kind::Anthropic => Format::Anthropic, Kind::Responses => Format::Responses, Kind::Openai => Format::Chat })
    }

    fn with(&self, known: &Agent, hired: &Hired) -> Result<Use, String> {
        Ok(match hired.way {
            Way::Account => Use::Account,
            Way::Key => {
                let key = self.secrets.lock().unwrap().agents.get(known.id).cloned().unwrap_or_default();
                if key.is_empty() {
                    return Err(format!("{} has no key yet. Add one in the settings, under Agents.", known.name));
                }
                Use::Key(key)
            }
            Way::Endpoint => {
                let provider = self.provider(&hired.endpoint)?;
                if provider.door(known.takes).is_none() {
                    return Err(format!("{} does not understand the endpoint {}. Choose another one for it.", known.name, provider.name));
                }
                Use::Provider(provider)
            }
        })
    }

    pub(crate) fn ready(&self, id: &str) -> Result<Ready, String> {
        let known = agent(id).ok_or("This server does not know that agent.")?;
        let hired = self.hired(id);
        if hired.off {
            return Err(format!("{} is turned off. Turn it on in the settings, under Agents.", known.name));
        }
        let with = self.with(known, &hired)?;
        let launch = launch(known, &hired.setup, &with, &self.tools(), harnex_tools::shell::login_env()).map_err(|why| format!("{why}. Install it in the settings, under Agents."))?;
        Ok(Ready { agent: known, hired, launch })
    }

    /// Everything the phone shows about them.
    pub fn agents(&self) -> Vec<Value> {
        let config = self.config();
        let keys: HashSet<String> = self.secrets.lock().unwrap().agents.keys().cloned().collect();
        let tools = self.tools();
        let kept = self.crew.kept.lock().unwrap();
        let looking = self.crew.looking.lock().unwrap().clone();
        AGENTS.iter().map(|known| {
            let hired = Self::fitting(known.id, config.agents.get(known.id).cloned().unwrap_or_default());
            let program = known.find(&hired.setup.program, &tools, Self::own_path());
            let seen = kept.seen.get(known.id).cloned().unwrap_or_default();
            let state = if program.is_none() { "missing" } else if hired.off { "off" } else {
                match seen.state { SeenState::Unknown => "unknown", SeenState::Ready => "ready", SeenState::SignIn => "sign_in", SeenState::Broken => "broken" }
            };
            json!({
                "id": known.id, "name": known.name, "icon": known.icon, "maker": known.maker, "docs": known.docs, "care": known.care, "source": known.source(),
                "state": state, "why": seen.why, "version": seen.version, "newest": kept.newest.get(known.id), "at": seen.at, "account": seen.account, "options": seen.options.iter().filter(|option| option.kind != "mode").collect::<Vec<_>>(),
                "ours": program.as_ref().is_some_and(|program| program.starts_with(&tools.0)), "program": program,
                "looking": looking.contains(known.id), "plan": kept.plans.get(known.id),
                "signs": known.account, "login_note": known.login_note, "logs_out": !known.logout.is_empty(), "resumes": !known.resume.is_empty(),
                "takes_key": known.key.is_some(), "key": keys.contains(known.id), "key_page": known.key_page,
                "endpoints": config.endpoints.iter().filter(|endpoint| Self::fits(known, endpoint.kind)).map(|endpoint| &endpoint.id).collect::<Vec<_>>(), "takes_endpoint": !known.takes.is_empty(), "takes": known.takes,
                "knobs": known.knobs, "hired": hired, "helpers": known.helpers != harnex_agents::Helpers::None,
            })
        }).collect()
    }

    pub(crate) fn seen_of(&self, id: &str) -> Option<Seen> {
        self.crew.kept.lock().unwrap().seen.get(id).cloned()
    }

    fn keep_crew(&self) {
        let _ = store::save(&self.data.join("agents.json"), &*self.crew.kept.lock().unwrap());
        self.emit(Event::Agents);
    }

    /// What was found out while it worked. That is newer than any check.
    pub(crate) fn note_seen(&self, id: &str, change: impl FnOnce(&mut Seen)) {
        {
            let mut kept = self.crew.kept.lock().unwrap();
            let seen = kept.seen.entry(id.into()).or_default();
            let before = seen.clone();
            change(seen);
            if *seen == before {
                return;
            }
            seen.at = store::now();
        }
        self.keep_crew();
    }

    /// Asks one agent how it is: version, account, models. It takes a few seconds.
    pub async fn check_agent(self: &Arc<Self>, id: &str) -> Result<()> {
        let known = agent(id).context("This server does not know that agent")?;
        if !self.crew.looking.lock().unwrap().insert(id.into()) {
            return Ok(());
        }
        self.emit(Event::Agents);
        let seen = self.look_at(known).await;
        self.crew.looking.lock().unwrap().remove(id);
        {
            let mut kept = self.crew.kept.lock().unwrap();
            match seen {
                Some(seen) => {
                    // What another account had left says nothing about this one.
                    let who = seen.account.clone();
                    if kept.seen.insert(id.into(), seen).is_some_and(|before| before.account != who) { kept.plans.remove(id); }
                }
                None => { kept.seen.remove(id); kept.plans.remove(id); }
            }
        }
        self.keep_crew();
        Ok(())
    }

    fn quiet_folder(&self) -> PathBuf {
        let folder = self.data.join("quiet");
        let _ = store::private_folder(&folder);
        folder
    }

    async fn look_at(&self, known: &'static Agent) -> Option<Seen> {
        let program = self.program(known)?;
        let ready = match self.ready(known.id) {
            Ok(ready) => ready,
            Err(_) if self.hired(known.id).off => return self.seen_of(known.id),
            Err(_) if self.hired(known.id).way == Way::Key && !self.secrets.lock().unwrap().agents.contains_key(known.id) => return Some(Seen { at: store::now(), state: SeenState::SignIn, why: "It needs a key".into(), version: harnex_agents::version(&program, harnex_tools::shell::login_env()).await, ..Seen::default() }),
            Err(why) => return Some(Seen { at: store::now(), state: SeenState::Broken, why, ..Seen::default() }),
        };
        let folder = self.quiet_folder();
        let work = harnex_agents::check(known, &ready.launch, &program, ready.hired.way == Way::Account, &folder);
        let mut seen = tokio::time::timeout(Duration::from_secs(150), work).await.unwrap_or_else(|_| Seen { state: SeenState::Broken, why: "It did not answer in time.".into(), ..Seen::default() });
        seen.at = store::now();
        Some(seen)
    }

    /// Asks how much of the plan is used. Without `again`, what is younger than three minutes counts.
    pub async fn plan_of(self: &Arc<Self>, id: &str, again: bool) -> Result<Plan> {
        let known = agent(id).context("This server does not know that agent")?;
        let before = self.crew.kept.lock().unwrap().plans.get(id).cloned();
        if let Some(before) = before.clone().filter(|plan| !again && plan.at + 180_000 > store::now() && !plan.is_over()) {
            return Ok(before);
        }
        let program = self.program(known).with_context(|| format!("{} is not on this server", known.name))?;
        let ready = self.ready(id).map_err(|why| anyhow::anyhow!(why))?;
        // A key or an endpoint has no plan.
        let limits = if ready.hired.way == Way::Account {
            let folder = self.quiet_folder();
            // Asked together, so that the numbers stand under the account they belong to.
            let (limits, account) = tokio::join!(tokio::time::timeout(Duration::from_secs(90), harnex_agents::plan(known, &ready.launch, &program, &folder)), harnex_agents::account(known, &program, &ready.launch.env));
            if let Some(account) = account.filter(|account| account.signed_in) {
                self.note_seen(id, |seen| seen.account = Some(account));
            }
            limits.unwrap_or(None)
        } else { None };
        // One question without an answer does not mean that it never tells. The answer before says when it was given.
        if limits.is_none() && let Some(before) = before.filter(|plan| plan.limits.as_ref().is_some_and(|limits| !limits.is_empty())) {
            return Ok(before);
        }
        let plan = Plan { at: store::now(), limits };
        self.crew.kept.lock().unwrap().plans.insert(id.into(), plan.clone());
        self.keep_crew();
        Ok(plan)
    }

    /// Looks up whether there are newer ones.
    pub async fn newest_agents(self: &Arc<Self>) {
        let mut asks = tokio::task::JoinSet::new();
        for known in AGENTS.iter().filter(|known| self.program(known).is_some()) {
            let (Some((url, place)), http) = (harnex_agents::newest_at(known), self.client.http().clone()) else { continue };
            asks.spawn(async move {
                let said: Value = http.get(url).timeout(Duration::from_secs(20)).send().await.ok()?.json().await.ok()?;
                Some((known.id, said.pointer(place)?.as_str()?.to_string()))
            });
        }
        let found: Vec<_> = asks.join_all().await.into_iter().flatten().collect();
        let mut kept = self.crew.kept.lock().unwrap();
        for (id, version) in found {
            kept.newest.insert(id.into(), version);
        }
        drop(kept);
        self.keep_crew();
    }

    pub async fn set_agent(self: &Arc<Self>, id: &str, hired: Hired, key: Option<String>) -> Result<()> {
        let known = agent(id).context("This server does not know that agent")?;
        if let Some(key) = key {
            let mut secrets = self.secrets.lock().unwrap();
            if key.trim().is_empty() { secrets.agents.remove(id); } else { secrets.agents.insert(id.into(), key.trim().into()); }
            store::save(&self.data.join("secrets.json"), &*secrets)?;
        }
        let mut config = self.config();
        let before = config.agents.insert(id.into(), hired.clone()).unwrap_or_default();
        self.set_config(config).await?;
        if before.way != hired.way || before.endpoint != hired.endpoint || before.setup != hired.setup {
            self.crew.kept.lock().unwrap().plans.remove(known.id);
        }
        let hub = self.clone();
        if !hired.off && self.program(known).is_some() {
            tokio::spawn(async move { hub.check_agent(known.id).await });
        } else {
            self.emit(Event::Agents);
        }
        Ok(())
    }

    /// The words a terminal runs for one of these jobs: `install`, `remove`, `login`, `logout`, `open`.
    /// Gives back the name of the terminal, the program with its words, and its surroundings.
    pub fn agent_job(&self, id: &str, what: &str, chat: Option<&str>) -> Result<Job> {
        let known = agent(id).context("This server does not know that agent")?;
        let tools = self.tools();
        store::private_folder(&tools.0)?;
        let hired = self.hired(id);
        let with = if matches!(what, "login" | "logout" | "install" | "remove") { Use::Account } else { self.with(known, &hired).map_err(|why| anyhow::anyhow!(why))? };
        let around = around(known, &hired.setup, &with, &tools, harnex_tools::shell::login_env());
        let mut job = Job { name: known.name.into(), agent: id.into(), what: what.into(), env: around.env.clone(), folder: self.quiet_folder(), ..Job::default() };
        let program = || self.program(known).with_context(|| format!("{} is not on this server yet", known.name));
        let shell = |script: String| vec!["/bin/bash".to_string(), "--noprofile".into(), "--norc".into(), "-c".into(), script];
        match what {
            "install" => job.words = shell(known.install(&tools)),
            "remove" => job.words = shell(known.remove(&tools, &program()?).map_err(|why| anyhow::anyhow!(why))?),
            "login" => {
                let program = program()?;
                job.env.retain(|(name, _)| name != "SSH_CONNECTION");
                // Programs then know that nobody sits in front of this machine.
                job.env.push(("SSH_CONNECTION".into(), "127.0.0.1 0 127.0.0.1 22".into()));
                job.words = std::iter::once(program.display().to_string()).chain(known.login.unwrap_or_default().iter().map(|word| word.to_string())).collect();
            }
            "logout" => {
                if known.logout.is_empty() {
                    bail!("{} has no words for that. Open it and sign out in it", known.name);
                }
                job.words = std::iter::once(program()?.display().to_string()).chain(known.logout.iter().map(|word| word.to_string())).collect();
            }
            _ => {
                let mut program = program()?;
                let mut words: Vec<String> = vec![];
                if let Some((other, with)) = known.cli {
                    program = tools.find(other, Self::own_path()).with_context(|| format!("{other} is not on this server"))?;
                    words.extend(with.iter().map(|word| word.to_string()));
                }
                if let Some(chat) = chat {
                    let chat = self.chat(chat)?;
                    job.folder = chat.root();
                    if let Some(session) = self.session_of(&chat, id).filter(|_| !known.resume.is_empty()) {
                        words = known.resume.iter().map(|word| word.replace("{}", &session)).collect();
                    }
                }
                words.extend(around.by_hand(id));
                words.extend(harnex_agents::split(&hired.setup.args));
                job.words = std::iter::once(program.display().to_string()).chain(words).collect();
            }
        }
        Ok(job)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Job {
    pub name: String,
    pub agent: String,
    pub what: String,
    pub words: Vec<String>,
    pub env: Vec<(String, String)>,
    pub folder: PathBuf,
}
