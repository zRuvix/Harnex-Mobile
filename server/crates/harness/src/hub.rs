//! Everything in one place: what the server calls when the phone wants something.

use crate::{
    browse::Browsing,
    changes::{Changed, Changes},
    chat::{Answer, Chat, Waiting},
    config::{Config, Mode, Pick, Project, Secrets},
    item::{About, Event, Mood, News, What},
    mcp::Mcp,
    given::{self, Given},
    prompt, skills, store,
    turn::Worker,
    usage::Book,
};
use anyhow::{Context, Result, anyhow, bail};
use base64::Engine;
use harnex_models::{Client, Effort, Endpoint, Image, Message, Model, Part, Request, fill_in};
use harnex_tools::shell::Apps;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tokio::sync::{Semaphore, broadcast};
use tokio_util::sync::CancellationToken;

pub struct Hub {
    pub data: PathBuf,
    pub client: Client,
    /// For pages. It does not follow where they send on to by itself.
    pub(crate) pages: reqwest::Client,
    pub apps: Arc<Apps>,
    pub blobs: store::Blobs,
    pub(crate) secrets: Mutex<Secrets>,
    pub(crate) usage: Book,
    pub(crate) mcp: Arc<Mcp>,
    pub browsing: Arc<Browsing>,
    pub(crate) helpers: Semaphore,
    /// Ports on this machine that agents may not reach.
    pub(crate) closed: Vec<u16>,
    config: Mutex<Config>,
    projects: Mutex<Vec<Project>>,
    chats: Mutex<HashMap<String, Arc<Chat>>>,
    changes: Mutex<HashMap<PathBuf, Arc<Changes>>>,
    news: Mutex<VecDeque<News>>,
    pub(crate) crew: crate::crew::Crew,
    pub(crate) queue: Mutex<crate::later::Queue>,
    pub(crate) schedules: Mutex<Vec<crate::later::Schedule>>,
    modes: Mutex<HashMap<String, Mode>>,
    events: broadcast::Sender<Event>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct NewChat {
    /// Empty for a chat that belongs to no project.
    pub project: String,
    /// Who it is with. Empty is Harnex's own agent. `None` is whoever it usually is.
    pub agent: Option<String>,
    pub options: BTreeMap<String, String>,
    /// The first line of the text without one.
    pub title: String,
    pub text: String,
    pub images: Vec<Image>,
    pub files: Vec<Given>,
    pub pick: Option<Pick>,
    pub mode: Option<Mode>,
    pub effort: Option<Effort>,
    /// In a copy of the project, on a branch of its own.
    pub copy: bool,
}

impl Hub {
    pub async fn open(data: &Path, closed: Vec<u16>) -> Result<Arc<Self>> {
        for folder in ["", "chats", "blobs", "changes", "copies", "memory", "skills", "browser", "given"] {
            store::private_folder(&data.join(folder))?;
        }
        let mut config: Config = store::load(&data.join("config.json")).unwrap_or_default();
        if config.projects.as_os_str().is_empty() {
            config.projects = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/root".into()).join("projects");
        }
        let client = Client::new();
        let pages = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).connect_timeout(std::time::Duration::from_secs(15)).build()?;
        harnex_browser::also_in(data.parent().unwrap_or(data).join("tools/browsers"));
        let events = broadcast::channel(4096).0;
        let hub = Arc::new(Self {
            pages,
            apps: Arc::default(),
            blobs: store::Blobs(data.join("blobs")),
            secrets: Mutex::new(store::load(&data.join("secrets.json")).unwrap_or_default()),
            usage: Book::open(data.join("usage.jsonl")),
            mcp: Arc::default(),
            browsing: Browsing::new(data.join("browser"), closed.clone(), { let events = events.clone(); move || { let _ = events.send(Event::Views); } }),
            helpers: Semaphore::new(4),
            closed,
            projects: Mutex::new(store::load(&data.join("projects.json")).unwrap_or_default()),
            chats: Mutex::default(),
            changes: Mutex::default(),
            news: Mutex::new(store::load::<VecDeque<News>>(&data.join("news.json")).unwrap_or_default()),
            modes: Mutex::default(),
            crew: crate::crew::Crew::open(data),
            queue: Mutex::new(store::load(&data.join("queue.json")).unwrap_or_default()),
            schedules: Mutex::new(store::load(&data.join("schedules.json")).unwrap_or_default()),
            events,
            config: config.clone().into(),
            data: data.into(),
            client,
        });
        let mut goes_on = vec![];
        for entry in std::fs::read_dir(data.join("chats"))?.flatten() {
            let Some(about) = store::load::<About>(&entry.path().join("about.json")) else { continue };
            let was = about.mood;
            match hub.load(about, entry.path()) {
                Ok(chat) => if matches!(was, Mood::Working | Mood::Asking) { goes_on.push(chat) },
                Err(why) => tracing::error!("A chat could not be opened: {why:#}"),
            }
        }
        let (mcp, http) = (hub.mcp.clone(), hub.client.http().clone());
        tokio::spawn(async move { mcp.set(&http, &config.mcp).await });
        for chat in goes_on {
            hub.resume(&chat);
        }
        hub.link_skills();
        hub.tidy_given();
        hub.watch_clock();
        Ok(hub)
    }

    /// The server was restarted while this one worked. It goes on by itself, but not for ever: if the
    /// work is what brings the server down, it must not do so again and again.
    fn resume(self: &Arc<Self>, chat: &Arc<Chat>) {
        let path = self.data.join("chats").join(&chat.id).join("resumed.json");
        let mut times: Vec<u64> = store::load(&path).unwrap_or_default();
        times.retain(|at| *at + 1_800_000 > store::now());
        chat.talk.settle("The server was restarted before this was done. Look at how things are before you do it again.");
        if times.len() >= 2 {
            chat.note("The server was restarted while this was working, for the third time in half an hour. Say \"go on\" when it should continue.", true);
            chat.mood(Mood::Failed);
            return;
        }
        times.push(store::now());
        let _ = store::save(&path, &times);
        chat.note("The server was restarted. It goes on.", false);
        if chat.about().agent.is_empty() { self.wake(chat) } else { chat.mood(Mood::Idle); let _ = self.again(&chat.id); }
    }

    fn load(self: &Arc<Self>, about: About, dir: PathBuf) -> Result<Arc<Chat>> {
        let root = match &about.copy {
            Some(_) => self.copies_folder().join(&about.id),
            None if about.project.is_empty() => {
                let own = self.copies_folder().join(&about.id);
                store::private_folder(&own)?;
                own
            }
            None => self.project(&about.project).ok_or_else(|| anyhow!("its project is gone"))?.folder,
        };
        let chat = Arc::new(Chat::new(about, root.clone(), dir, self.changes_of(&root), self.events.clone())?);
        self.chats.lock().unwrap().insert(chat.id.clone(), chat.clone());
        Ok(chat)
    }

    pub fn listen(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    pub(crate) fn all_chats(&self) -> Vec<Arc<Chat>> {
        self.chats.lock().unwrap().values().cloned().collect()
    }

    pub(crate) fn emit(&self, event: Event) {
        let _ = self.events.send(event);
    }

    // Settings ---------------------------------------------------------------

    pub fn config(&self) -> Config {
        self.config.lock().unwrap().clone()
    }

    pub async fn set_config(&self, mut new: Config) -> Result<()> {
        for endpoint in &mut new.endpoints {
            if endpoint.id.is_empty() {
                endpoint.id = store::new_id("e");
            }
            let host = url::Url::parse(&endpoint.url).ok().and_then(|url| url.host_str().map(str::to_string)).unwrap_or_default();
            for model in &mut endpoint.models {
                fill_in(model, &host);
            }
        }
        // The usual model has to be one that is there.
        if self.pick_in(&new, &new.pick).is_none() {
            new.pick = new.endpoints.iter().find_map(|endpoint| endpoint.models.first().map(|model| Pick { endpoint: endpoint.id.clone(), model: model.id.clone() })).unwrap_or_default();
        }
        if new.small.as_ref().is_some_and(|small| self.pick_in(&new, small).is_none()) {
            new.small = None;
        }
        if !new.agent.is_empty() && harnex_agents::agent(&new.agent).is_none() {
            new.agent.clear();
        }
        store::save(&self.data.join("config.json"), &new)?;
        let old = std::mem::replace(&mut *self.config.lock().unwrap(), new.clone());
        {
            let mut secrets = self.secrets.lock().unwrap();
            secrets.keys.retain(|id, _| new.endpoints.iter().any(|endpoint| endpoint.id == *id));
            store::save(&self.data.join("secrets.json"), &*secrets)?;
        }
        if old.shared.skills != new.shared.skills {
            self.link_skills();
        }
        if old.mcp != new.mcp {
            let (mcp, http) = (self.mcp.clone(), self.client.http().clone());
            let events = self.events.clone();
            tokio::spawn(async move { mcp.set(&http, &new.mcp).await; let _ = events.send(Event::Config); });
        }
        self.emit(Event::Config);
        Ok(())
    }

    pub fn set_secret(&self, name: &str, value: &str) -> Result<()> {
        let mut secrets = self.secrets.lock().unwrap();
        let value = value.trim().to_string();
        match name {
            "search" => secrets.search = value,
            "github" => secrets.github = value,
            id if value.is_empty() => { secrets.keys.remove(id); }
            id => { secrets.keys.insert(id.into(), value); }
        }
        store::save(&self.data.join("secrets.json"), &*secrets)?;
        drop(secrets);
        self.emit(Event::Config);
        Ok(())
    }

    /// Which secrets are set. Never what they are.
    pub fn secrets_set(&self) -> serde_json::Value {
        let secrets = self.secrets.lock().unwrap();
        serde_json::json!({ "keys": secrets.keys.keys().collect::<Vec<_>>(), "search": !secrets.search.is_empty(), "github": !secrets.github.is_empty() })
    }

    pub fn github(&self) -> Option<String> {
        Some(self.secrets.lock().unwrap().github.clone()).filter(|key| !key.is_empty())
    }

    pub fn key_of(&self, endpoint: &str) -> String {
        self.secrets.lock().unwrap().keys.get(endpoint).cloned().unwrap_or_default()
    }

    fn pick_in(&self, config: &Config, pick: &Pick) -> Option<(Endpoint, Model)> {
        let endpoint = config.endpoints.iter().find(|endpoint| endpoint.id == pick.endpoint)?;
        Some((endpoint.clone(), endpoint.models.iter().find(|model| model.id == pick.model)?.clone()))
    }

    pub(crate) fn model(&self, pick: &Pick) -> Result<(Endpoint, String, Model), String> {
        let config = self.config();
        if config.endpoints.iter().all(|endpoint| endpoint.models.is_empty()) {
            return Err("There is no model yet. Add an endpoint in the settings first.".into());
        }
        let (endpoint, model) = self.pick_in(&config, pick).or_else(|| self.pick_in(&config, &config.pick)).ok_or("The model of this chat is not in the settings any more. Choose another one.")?;
        let key = self.key_of(&endpoint.id);
        Ok((endpoint, key, model))
    }

    pub(crate) fn over_limit(&self) -> Option<u64> {
        let most = self.config.lock().unwrap().most_tokens;
        (most > 0 && self.usage.today() >= most).then_some(most)
    }

    pub fn usage_since(&self, from: u64, zone: i64) -> serde_json::Value {
        self.usage.since(from, zone)
    }

    pub fn mcp_states(&self) -> Vec<crate::McpState> {
        self.mcp.states()
    }

    pub fn has_browser(&self) -> bool {
        crate::browse::there()
    }

    /// The words that put a browser on this server, for a terminal: the person may have to give a password.
    pub fn browser_job(&self) -> Result<crate::Job> {
        let tools = self.tools();
        store::private_folder(&tools.0)?;
        let env = harnex_tools::shell::login_env().to_vec();
        Ok(crate::Job { name: "Browser".into(), agent: String::new(), what: "browser".into(), words: vec!["/bin/bash".into(), "--noprofile".into(), "--norc".into(), "-c".into(), tools.get_browser()], env, folder: tools.0 })
    }

    // Skills -----------------------------------------------------------------

    pub fn skills_folder(&self) -> PathBuf {
        self.data.join("skills")
    }

    pub fn copies_folder(&self) -> PathBuf {
        self.data.join("copies")
    }

    pub fn skills(&self, project: Option<&str>) -> Vec<crate::Skill> {
        let folder = project.and_then(|id| self.project(id)).map(|project| project.folder);
        skills::find(folder.as_deref(), &self.skills_folder())
    }

    pub fn save_skill(&self, name: &str, about: &str, text: &str) -> Result<()> {
        let folder: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect::<String>().trim_matches('-').chars().take(40).collect();
        if folder.is_empty() {
            bail!("The skill needs a name with letters");
        }
        let place = self.skills_folder().join(&folder);
        store::private_folder(&place)?;
        store::write(&place.join("SKILL.md"), format!("---\nname: {folder}\ndescription: {}\n---\n{}\n", about.replace('\n', " ").trim(), text.trim()).as_bytes())?;
        self.link_skills();
        Ok(())
    }

    /// The person's skills appear where the agents of others look for theirs. They are only links, and
    /// nothing that was there is touched.
    pub(crate) fn link_skills(&self) {
        let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return };
        let own = self.skills_folder();
        if !own.starts_with(&home) {
            return;
        }
        let wanted = self.config().shared.skills;
        for place in [".agents/skills", ".claude/skills"].map(|place| home.join(place)) {
            for link in std::fs::read_dir(&place).into_iter().flatten().flatten().map(|entry| entry.path()) {
                if std::fs::read_link(&link).is_ok_and(|to| to.starts_with(&own) && (!wanted || !to.exists())) {
                    let _ = std::fs::remove_file(&link);
                }
            }
            if !wanted {
                continue;
            }
            for skill in std::fs::read_dir(&own).into_iter().flatten().flatten().filter(|entry| entry.path().join("SKILL.md").is_file()) {
                let link = place.join(skill.file_name());
                if link.symlink_metadata().is_err() && std::fs::create_dir_all(&place).is_ok() {
                    let _ = std::os::unix::fs::symlink(skill.path(), &link);
                }
            }
        }
    }

    pub fn delete_skill(&self, name: &str) -> Result<()> {
        let skill = skills::find(None, &self.skills_folder()).into_iter().find(|skill| skill.name == name).context("That skill is not there")?;
        let folder = skill.path.parent().filter(|folder| folder.starts_with(self.skills_folder())).context("Only skills that were made in the app can be deleted here")?;
        std::fs::remove_dir_all(folder)?;
        self.link_skills();
        Ok(())
    }

    // Projects ---------------------------------------------------------------

    pub fn projects(&self) -> Vec<Project> {
        self.projects.lock().unwrap().clone()
    }

    pub fn project(&self, id: &str) -> Option<Project> {
        self.projects.lock().unwrap().iter().find(|project| project.id == id).cloned()
    }

    /// Takes on a folder that is there already.
    pub fn add_project(&self, name: &str, folder: &Path) -> Result<Project> {
        let folder = folder.canonicalize().with_context(|| format!("{} is not there", folder.display()))?;
        let home = std::env::var_os("HOME").map(PathBuf::from);
        if !folder.is_dir() || folder.parent().is_none() || home.is_some_and(|home| home.starts_with(&folder)) || folder.starts_with(self.data.parent().unwrap_or(&self.data)) || ["/etc", "/usr", "/bin", "/lib", "/boot", "/proc", "/sys", "/dev"].iter().any(|closed| folder.starts_with(closed)) {
            bail!("Choose the folder of one project");
        }
        let mut projects = self.projects.lock().unwrap();
        if let Some(there) = projects.iter().find(|project| project.folder == folder) {
            return Ok(there.clone());
        }
        let name = if name.trim().is_empty() { folder.file_name().unwrap_or_default().to_string_lossy().into_owned() } else { name.trim().into() };
        let project = Project { id: store::new_id("p"), name, folder, made: store::now(), ..Default::default() };
        projects.push(project.clone());
        store::save(&self.data.join("projects.json"), &*projects)?;
        drop(projects);
        self.emit(Event::Projects);
        Ok(project)
    }

    /// An empty place for a new project.
    pub fn new_folder(&self, name: &str) -> Result<PathBuf> {
        let clean: String = name.trim().chars().map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '-' }).collect();
        let clean = clean.trim_matches(['-', '.']).to_string();
        if clean.is_empty() {
            bail!("The project needs a name");
        }
        let base = self.config().projects;
        std::fs::create_dir_all(&base)?;
        let folder = base.join(clean);
        if folder.exists() && std::fs::read_dir(&folder)?.next().is_some() {
            bail!("There is a folder with this name already. Open it instead, or take another name");
        }
        std::fs::create_dir_all(&folder)?;
        Ok(folder)
    }

    pub fn set_project(&self, new: Project) -> Result<()> {
        let mut projects = self.projects.lock().unwrap();
        let old = projects.iter_mut().find(|project| project.id == new.id).context("That project is not there")?;
        // Where it is does not change.
        *old = Project { folder: old.folder.clone(), made: old.made, ..new };
        store::save(&self.data.join("projects.json"), &*projects)?;
        drop(projects);
        self.emit(Event::Projects);
        Ok(())
    }

    pub(crate) fn allow_command(&self, project: &str, rule: &str) {
        if let Some(mut project) = self.project(project) && !project.allowed.iter().any(|each| each == rule) {
            project.allowed.push(rule.into());
            let _ = self.set_project(project);
        }
    }

    /// Takes it off the list. With `files`, the folder goes too.
    pub async fn remove_project(self: &Arc<Self>, id: &str, files: bool) -> Result<()> {
        let project = self.project(id).context("That project is not there")?;
        for app in self.apps.list().into_iter().filter(|app| app.project == id) {
            let _ = self.apps.forget(&app.id).await;
        }
        for chat in self.chats().into_iter().filter(|chat| chat.project == id) {
            self.delete_chat(&chat.id).await?;
        }
        {
            let mut projects = self.projects.lock().unwrap();
            projects.retain(|project| project.id != id);
            store::save(&self.data.join("projects.json"), &*projects)?;
        }
        self.changes_of(&project.folder).forget();
        self.changes.lock().unwrap().remove(&project.folder);
        let _ = std::fs::remove_file(self.memory_file(id));
        if files {
            std::fs::remove_dir_all(&project.folder)?;
        }
        self.emit(Event::Projects);
        Ok(())
    }

    pub fn changes_of(&self, folder: &Path) -> Arc<Changes> {
        self.changes.lock().unwrap().entry(folder.into()).or_insert_with(|| Arc::new(Changes::new(folder, &self.data.join("changes")))).clone()
    }

    fn memory_file(&self, project: &str) -> PathBuf {
        self.data.join("memory").join(format!("{}.md", project.chars().filter(char::is_ascii_alphanumeric).collect::<String>()))
    }

    pub fn memory(&self, project: &str) -> String {
        std::fs::read_to_string(self.memory_file(project)).unwrap_or_default()
    }

    pub fn set_memory(&self, project: &str, text: &str) -> Result<()> {
        store::write(&self.memory_file(project), text.as_bytes())
    }

    pub(crate) fn remember(&self, project: &str, fact: &str, instead_of: Option<&str>) -> Result<(), String> {
        let mut lines: Vec<String> = self.memory(project).lines().map(str::to_string).collect();
        if let Some(old) = instead_of.map(str::trim).filter(|old| !old.is_empty()) {
            lines.retain(|line| line.trim_start_matches("- ").trim() != old);
        }
        let new = format!("- {}", fact.trim().replace('\n', " "));
        if !lines.contains(&new) {
            lines.push(new);
        }
        // The oldest go first when it gets too much to read at every start.
        while lines.iter().map(String::len).sum::<usize>() > 12_000 {
            lines.remove(0);
        }
        self.set_memory(project, &format!("{}\n", lines.join("\n"))).map_err(|why| why.to_string())
    }

    // Chats ------------------------------------------------------------------

    pub fn chats(&self) -> Vec<About> {
        let mut all: Vec<About> = self.chats.lock().unwrap().values().map(|chat| chat.about()).collect();
        all.sort_by_key(|about| std::cmp::Reverse(about.at));
        all
    }

    pub fn chat(&self, id: &str) -> Result<Arc<Chat>> {
        self.chats.lock().unwrap().get(id).cloned().context("That chat is not there any more")
    }

    pub async fn new_chat(self: &Arc<Self>, new: NewChat) -> Result<About> {
        let project = if new.project.is_empty() { None } else { Some(self.project(&new.project).context("That project is not there any more")?) };
        self.have_all(&new.files)?;
        let config = self.config();
        let id = store::new_id("c");
        let agent = new.agent.unwrap_or_else(|| config.agent.clone());
        let pick = new.pick.unwrap_or_else(|| config.pick.clone());
        if agent.is_empty() {
            self.model(&pick).map_err(|why| anyhow!(why))?;
        } else {
            self.ready(&agent).map_err(|why| anyhow!(why))?;
        }
        let copy = match (&project, new.copy) { (Some(project), true) => Some(self.make_copy(project, &id).await?), _ => None };
        let title: String = if !new.title.trim().is_empty() { &new.title } else if !new.text.trim().is_empty() { &new.text } else { new.files.first().map_or("", |file| &file.name) }.trim().lines().next().unwrap_or("New chat").chars().take(60).collect();
        let about = About { id: id.clone(), project: project.map(|project| project.id).unwrap_or_default(), agent, options: new.options, title: if title.is_empty() { "New chat".into() } else { title }, pick, mode: new.mode.unwrap_or(config.mode), effort: new.effort.unwrap_or(config.effort), made: store::now(), at: store::now(), copy, ..Default::default() };
        let chat = self.load(about.clone(), self.data.join("chats").join(&id))?;
        self.emit(Event::Chat { chat: Box::new(about) });
        if !new.text.trim().is_empty() || !new.images.is_empty() || !new.files.is_empty() {
            self.say(&id, &new.text, new.images, &new.files)?;
            let hub = self.clone();
            let text = new.text.clone();
            if new.title.trim().is_empty() {
                tokio::spawn(async move { hub.name_it(&chat, &text).await });
            }
        }
        Ok(self.chat(&id)?.about())
    }

    /// A copy of the project on a branch of its own, with what is not committed yet.
    async fn make_copy(&self, project: &Project, id: &str) -> Result<String> {
        let folder = self.copies_folder().join(id);
        let branch = format!("harnex/{}", &id[1..]);
        let git = |at: PathBuf, args: Vec<String>| async move {
            let out = tokio::process::Command::new("git").args(["-c", "core.hooksPath=/dev/null", "-c", "core.fsmonitor=false", "-c", "user.name=Harnex", "-c", "user.email=harnex@localhost"]).arg("-C").arg(at).args(args).output().await?;
            if out.status.success() { Ok(String::from_utf8_lossy(&out.stdout).trim().to_string()) } else { Err(anyhow!("{}", String::from_utf8_lossy(&out.stderr).trim())) }
        };
        let words = |args: &[&str]| args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>();
        git(project.folder.clone(), words(&["rev-parse", "HEAD"])).await.map_err(|_| anyhow!("Working in a copy needs a project with Git and at least one commit"))?;
        git(project.folder.clone(), words(&["worktree", "add", "--quiet", "-b", &branch, &folder.display().to_string(), "HEAD"])).await?;
        let stash = git(project.folder.clone(), words(&["stash", "create"])).await.unwrap_or_default();
        if !stash.is_empty() {
            git(folder.clone(), words(&["stash", "apply", "--quiet", &stash])).await?;
        }
        // Nobody wants to install everything again. It is only a link.
        for name in ["node_modules", ".venv"] {
            if project.folder.join(name).is_dir() && !folder.join(name).exists() {
                let _ = std::os::unix::fs::symlink(project.folder.join(name), folder.join(name));
            }
        }
        self.changes_of(&folder).mark().await?;
        Ok(branch)
    }

    /// A short name for the chat, from the model itself. The first line of the message stays if that fails.
    async fn name_it(self: &Arc<Self>, chat: &Arc<Chat>, text: &str) {
        let config = self.config();
        let Ok((endpoint, key, mut model)) = self.model(config.small.as_ref().unwrap_or(&if chat.about().agent.is_empty() { chat.about().pick } else { config.pick.clone() })) else { return };
        if text.trim().chars().count() < 24 {
            return;
        }
        model.output = model.output.min(3000);
        let messages = [Message::user(format!("Give this request a title of 2 to 5 words, in its own language, without quotes and without a full stop. Answer with the title only.\n\n{}", text.chars().take(2000).collect::<String>()))];
        let request = Request { endpoint: &endpoint, key: &key, model: &model, system: "You name things.", tools: &[], messages: &messages, effort: Effort::Low, session: "title" };
        let (out, _hears) = tokio::sync::mpsc::unbounded_channel();
        let before = chat.about().title;
        if let Ok(reply) = self.client.ask(&request, &out, &CancellationToken::new()).await {
            let title = Message { role: harnex_models::Role::Assistant, parts: reply.parts }.text().trim().trim_matches(['"', '“', '”', '.']).lines().next().unwrap_or_default().to_string();
            if (2..=60).contains(&title.chars().count()) && chat.about().title == before {
                chat.tell(|about| about.title = title);
            }
        }
    }

    /// The person says something. If the agent is at work, it reads it at its next step.
    pub fn say(self: &Arc<Self>, id: &str, text: &str, images: Vec<Image>, files: &[Given]) -> Result<()> {
        let chat = self.chat(id)?;
        let text = text.trim();
        if text.is_empty() && images.is_empty() && files.is_empty() {
            bail!("There is nothing to say");
        }
        let mut names = vec![];
        for image in &images {
            let bytes = base64::engine::general_purpose::STANDARD.decode(&image.data).context("That is not a picture")?;
            names.push(self.blobs.put(&bytes, image.mime.rsplit('/').next().unwrap_or("png"))?);
        }
        let files = self.take_given(&chat, files)?;
        let told = match text.split_whitespace().next() {
            Some("/init") => prompt::INIT.to_string(),
            Some("/review") => format!("{}\n{}", prompt::REVIEW, text.trim_start_matches("/review").trim()),
            Some(word) if word.starts_with('/') && self.skills(Some(&chat.about().project)).iter().any(|skill| skill.name == word[1..]) => {
                let path = self.skills(Some(&chat.about().project)).into_iter().find(|skill| skill.name == word[1..]).map(|skill| skill.path).unwrap_or_default();
                // Not every agent knows skills, but all of them can read one.
                format!("Use the skill {} for this. It is written in {}.\n\n{}", &word[1..], path.display(), text[word.len()..].trim())
            }
            _ => text.to_string(),
        };
        let item = store::new_id("u");
        let mut parts: Vec<Part> = images.into_iter().map(Part::Image).collect();
        if !told.is_empty() {
            parts.push(Part::Text { text: told });
        }
        parts.extend(given::told(&files));
        {
            let mut waiting = chat.waiting.lock().unwrap();
            waiting.append(&mut chat.unheard.lock().unwrap());
            waiting.push(Waiting { item: item.clone(), parts });
        }
        chat.put(&item, None, What::User { text: text.into(), images: names, files, before: None, waits: chat.is_busy() });
        chat.tell(|about| { about.at = store::now(); about.archived = false; about.fresh = false; about.resume_at = None });
        self.wake(&chat);
        Ok(())
    }

    pub(crate) fn is_read(&self, chat: &Chat, item: &str, mark: Option<String>) {
        if let Some(What::User { text, images, files, .. }) = chat.item(item).map(|item| item.what) {
            chat.put(item, None, What::User { text, images, files, before: mark, waits: false });
        }
    }

    /// The first thing the model reads: where it is, and what the rules are.
    pub(crate) fn first_words(&self, chat: &Chat) -> String {
        let about = chat.about();
        let project = self.project(&about.project).unwrap_or_default();
        self.modes.lock().unwrap().insert(chat.id.clone(), about.mode);
        prompt::around(&self.config(), &project, &chat.root(), &skills::find(Some(&chat.root()), &self.skills_folder()), &self.memory(&about.project), about.mode, harnex_sandbox::works())
    }

    pub(crate) fn mode_changed(&self, chat: &Chat) -> Option<String> {
        let mode = chat.about().mode;
        let before = self.modes.lock().unwrap().insert(chat.id.clone(), mode);
        (before != Some(mode)).then(|| prompt::mode_line(mode, harnex_sandbox::works()))
    }

    pub fn answer(&self, id: &str, ask: &str, answer: Answer) -> Result<()> {
        let chat = self.chat(id)?;
        let tell = chat.asks.lock().unwrap().remove(ask).context("That question was answered already")?;
        tell.send(answer).map_err(|_| anyhow!("It does not wait for that any more"))
    }

    /// What the agent of a chat lets people choose, as it is now.
    pub async fn options_of(&self, id: &str) -> Result<Vec<harnex_agents::Opt>> {
        let about = self.chat(id)?.about();
        Ok(self.seen_of(&about.agent).map(|seen| seen.options).unwrap_or_default())
    }

    /// Another agent takes over, or it goes on in another project, or in none.
    pub async fn hand_over(&self, id: &str, agent: Option<String>, options: BTreeMap<String, String>, project: Option<String>) -> Result<About> {
        let chat = self.chat(id)?;
        let about = chat.about();
        // Other choices in the same agent count from its next turn on, so they can be made at any time.
        let moves = agent.as_ref().is_some_and(|agent| *agent != about.agent) || project.as_ref().is_some_and(|project| *project != about.project);
        if moves && chat.is_busy() {
            bail!("It is at work. Stop it first, or let it finish");
        }
        if let Some(agent) = agent.filter(|agent| *agent != about.agent) {
            if agent.is_empty() { self.model(&about.pick).map_err(|why| anyhow!(why))?; } else { self.ready(&agent).map_err(|why| anyhow!(why))?; }
            self.part(&chat).await;
            chat.note(&format!("{} takes over from here.", self.agent_name(&agent)), false);
            chat.tell(|about| { about.agent = agent; about.options = options; about.model.clear(); about.filled = 0; about.resume_at = None; if about.mood != Mood::Idle { about.mood = Mood::Idle } });
        } else if !options.is_empty() {
            chat.tell(|about| about.options.extend(options));
        }
        if let Some(project) = project.filter(|project| *project != about.project) {
            if about.copy.is_some() {
                bail!("This chat works in a copy of its project, so it stays there");
            }
            let folder = if project.is_empty() { let own = self.copies_folder().join(&about.id); store::private_folder(&own)?; own } else { self.project(&project).context("That project is not there any more")?.folder };
            self.part(&chat).await;
            chat.move_to(folder.clone(), self.changes_of(&folder));
            // What its own agent was told about the folder is not true any more, so it starts anew and hears what was said.
            chat.talk.replace(vec![]);
            crate::outside::forget(&chat);
            let name = self.project(&project).map(|project| project.name);
            chat.note(&name.map_or("It belongs to no project now.".into(), |name| format!("It works in {name} now.")), false);
            chat.tell(|about| { about.project = project; about.filled = 0; about.plan.clear() });
        }
        Ok(chat.about())
    }

    pub fn stop(&self, id: &str) -> Result<()> {
        let chat = self.chat(id)?;
        if chat.about().resume_at.is_some() {
            chat.tell(|about| { about.resume_at = None; if about.mood == Mood::Limited { about.mood = Mood::Idle; about.now = "Stopped".into() } });
        }
        if let Some(stop) = self.chat(id)?.running.lock().unwrap().as_ref() {
            stop.cancel();
        }
        Ok(())
    }

    /// Changes what a chat works with. It counts from its next step on.
    pub fn set_chat(&self, id: &str, title: Option<String>, pick: Option<Pick>, mode: Option<Mode>, effort: Option<Effort>, archived: Option<bool>) -> Result<About> {
        let chat = self.chat(id)?;
        if let Some(pick) = &pick {
            self.model(pick).map_err(|why| anyhow!(why))?;
            // Another family of models may want other tools. An answer that is being written has its own.
            if *pick != chat.about().pick {
                chat.freeze(None);
            }
        }
        chat.tell(|about| {
            if let Some(title) = title.map(|title| title.trim().chars().take(80).collect::<String>()).filter(|title| !title.is_empty()) { about.title = title }
            if let Some(pick) = pick { about.pick = pick }
            if let Some(mode) = mode { about.mode = mode }
            if let Some(effort) = effort { about.effort = effort }
            if let Some(archived) = archived { about.archived = archived }
        });
        Ok(chat.about())
    }

    pub fn seen(&self, id: &str) -> Result<()> {
        self.chat(id)?.tell(|about| about.fresh = false);
        Ok(())
    }

    /// Sums the conversation up now, because the person wants room.
    pub async fn compact(self: &Arc<Self>, id: &str) -> Result<()> {
        let chat = self.chat(id)?;
        if !chat.about().agent.is_empty() {
            bail!("{} looks after its own memory", self.agent_name(&chat.about().agent));
        }
        let stop = CancellationToken::new();
        {
            let mut running = chat.running.lock().unwrap();
            if running.is_some() {
                bail!("It is at work. Stop it first, or let it finish");
            }
            if chat.talk.entries().len() < 3 {
                bail!("There is nothing to sum up yet");
            }
            *running = Some(stop.clone());
        }
        chat.mood(Mood::Working);
        let done = match Worker::main(self.clone(), chat.clone(), stop) { Ok(worker) => worker.compact().await.map_err(|why| why.to_string()), Err(why) => Err(why) };
        *chat.running.lock().unwrap() = None;
        chat.mood(Mood::Idle);
        if !chat.waiting.lock().unwrap().is_empty() {
            self.wake(&chat);
        }
        done.map_err(|why| anyhow!(why))
    }

    /// Back to before one of the person's messages: the files, the conversation, or both.
    /// Gives back the text of that message, to write it differently.
    pub async fn back(&self, id: &str, item: &str, files: bool, talk: bool) -> Result<(String, Vec<String>)> {
        let chat = self.chat(id)?;
        if chat.is_busy() {
            bail!("It is at work. Stop it first");
        }
        let Some(What::User { text, before, .. }) = chat.item(item).map(|item| item.what) else { bail!("That message is not there") };
        let mut touched = vec![];
        if files {
            touched = chat.changes().back_to(before.as_deref().context("How the files were then is not known")?).await?;
        }
        if talk {
            let mixed = !crate::outside::kept(&chat).knows.keys().all(String::is_empty);
            if mixed {
                // Others cannot forget a part, so all start anew and hear what is left.
                self.part(&chat).await;
                chat.talk.replace(vec![]);
                chat.freeze(None);
                crate::outside::forget(&chat);
            } else if !Hub::cut_talk(&chat, item) {
                bail!("The conversation from back then was summed up already. Only the files can go back that far");
            }
            chat.take_back(chat.after(item).into_iter().map(|item| item.id).collect());
            chat.tell(|about| { about.plan.clear(); about.filled = 0; about.mood = Mood::Idle; about.now = String::new() });
        }
        chat.seen.lock().unwrap().clear();
        Ok((text, touched))
    }

    pub async fn list_changes(&self, folder: &Path) -> Result<Vec<Changed>> {
        self.changes_of(folder).list().await
    }

    /// What an agent did in its copy gets into the project.
    pub async fn bring(&self, id: &str) -> Result<Vec<String>> {
        let chat = self.chat(id)?;
        let about = chat.about();
        if about.copy.is_none() {
            bail!("This chat works in the project itself");
        }
        let project = self.project(&about.project).context("The project is gone")?;
        let into = self.changes_of(&project.folder);
        into.mark().await?;
        chat.changes().bring_into(&into).await
    }

    pub async fn delete_chat(&self, id: &str) -> Result<()> {
        let chat = self.chat(id)?;
        self.stop(id)?;
        for _ in 0..50 {
            if !chat.is_busy() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        for app in self.apps.list().into_iter().filter(|app| app.chat.as_deref() == Some(id) && chat.about().copy.is_some()) {
            let _ = self.apps.forget(&app.id).await;
        }
        self.part(&chat).await;
        self.browsing.close(id).await;
        let about = chat.about();
        if let (Some(branch), Some(project)) = (&about.copy, self.project(&about.project)) {
            for name in ["node_modules", ".venv"] {
                let link = chat.root().join(name);
                if link.is_symlink() {
                    let _ = std::fs::remove_file(link);
                }
            }
            let git = |args: Vec<String>| tokio::process::Command::new("git").args(["-c", "core.hooksPath=/dev/null"]).arg("-C").arg(&project.folder).args(args).output();
            let _ = git(vec!["worktree".into(), "remove".into(), "--force".into(), chat.root().display().to_string()]).await;
            let _ = git(vec!["branch".into(), "-D".into(), branch.clone()]).await;
            chat.changes().forget();
            self.changes.lock().unwrap().remove(&chat.root());
        }
        self.forget_given(&chat);
        let own = self.copies_folder().join(&about.id);
        if about.copy.is_none() && own.is_dir() {
            self.changes_of(&own).forget();
            self.changes.lock().unwrap().remove(&own);
            let _ = std::fs::remove_dir_all(own);
        }
        self.chats.lock().unwrap().remove(id);
        chat.forget();
        self.emit(Event::Gone { chat: id.into() });
        Ok(())
    }

    // News -------------------------------------------------------------------

    pub(crate) fn news(&self, kind: &str, chat: &Chat, text: &str) {
        self.tell_news(kind, &chat.id, &chat.about().title, text);
    }

    pub(crate) fn news_asks(&self, chat: &Chat, text: &str, ask: &str, wants: &str) {
        self.keep_news(News { at: store::now(), kind: "asks".into(), chat: chat.id.clone(), title: chat.about().title, text: text.chars().take(200).collect(), ask: ask.into(), wants: wants.into() });
    }

    /// Something worth a notification that belongs to no chat, or to one.
    pub fn tell_news(&self, kind: &str, chat: &str, title: &str, text: &str) {
        self.keep_news(News { at: store::now(), kind: kind.into(), chat: chat.into(), title: title.into(), text: text.chars().take(200).collect(), ask: String::new(), wants: String::new() });
    }

    fn keep_news(&self, news: News) {
        {
            let mut all = self.news.lock().unwrap();
            all.push_back(news.clone());
            while all.len() > 60 {
                all.pop_front();
            }
            let _ = store::save(&self.data.join("news.json"), &*all);
        }
        self.emit(Event::News { news });
    }

    pub fn news_since(&self, at: u64) -> Vec<News> {
        self.news.lock().unwrap().iter().filter(|news| news.at > at).cloned().collect()
    }


    /// Before the server ends: what runs is ended in order. Chats stay marked as working, so they go on later.
    pub async fn close(&self) {
        for chat in self.all_chats() {
            self.part(&chat).await;
        }
        self.apps.stop_all().await;
    }
}
