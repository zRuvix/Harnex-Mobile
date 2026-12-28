//! Everything the phone can ask for.

use crate::{devices, pair, place, serve::Server, update};
use anyhow::{Context, Result, anyhow, bail};
use base64::Engine;
use harnex_harness::{Answer, Config, Event, Hired, Input, Job, NewChat, Pick, Project, Schedule, Size};
use harnex_host::{files, git::Git, services, system, term::Runs};
use harnex_models::{Endpoint, Image, Model};
use harnex_tools::shell::Order;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{collections::{BTreeMap, HashMap}, path::{Path, PathBuf}, sync::{Arc, Mutex}, time::Duration};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// One phone that is connected.
pub struct Session {
    server: Arc<Server>,
    device: String,
    say: mpsc::Sender<Value>,
    /// What it looks at right now.
    looks: Mutex<HashMap<String, CancellationToken>>,
    shown: tokio::sync::Notify,
    /// Letters and fingers for the browser, one after the other as they came.
    fingers: mpsc::UnboundedSender<(i64, Value)>,
}

/// Everything a phone needs to show its first page.
pub async fn state(server: &Arc<Server>) -> Value {
    let hub = &server.hub;
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "arch": std::env::consts::ARCH,
        "now": harnex_harness::store::now(),
        "since": server.since,
        "about": system::about(),
        "config": hub.config(),
        "secrets": hub.secrets_set(),
        "projects": hub.projects(),
        "chats": hub.chats(),
        "apps": hub.apps.list(),
        "terms": server.terms.list(),
        "mcp": hub.mcp_states(),
        "browser": hub.has_browser(),
        "views": hub.browsing.views().await,
        "agents": hub.agents(),
        "queue": hub.queue(),
        "schedules": hub.schedules(),
        "updates": update::all(),
        "sandbox": harnex_sandbox::works(),
    })
}

fn take<T: DeserializeOwned>(ask: Value) -> Result<T> {
    serde_json::from_value(ask).map_err(|why| anyhow!("The app and the server do not understand each other: {why}. Update it under Server, Updates"))
}

#[derive(Deserialize)]
struct Id { id: String }

#[derive(Deserialize)]
struct At { path: PathBuf }

#[derive(Deserialize)]
struct In { project: String, #[serde(default)] chat: Option<String> }

fn from_home(path: &Path) -> PathBuf {
    match path.strip_prefix("~") { Ok(rest) => place::home().join(rest), Err(_) if path.as_os_str().is_empty() => place::home(), Err(_) => path.into() }
}

fn bytes(text: &str) -> Result<Vec<u8>> {
    base64::engine::general_purpose::STANDARD.decode(text).context("That arrived broken")
}
fn letters(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

impl Session {
    pub fn new(server: Arc<Server>, device: String, say: mpsc::Sender<Value>) -> Self {
        let (fingers, mut all) = mpsc::unbounded_channel::<(i64, Value)>();
        let (hub, answers) = (server.hub.clone(), say.clone());
        tokio::spawn(async move {
            while let Some((i, ask)) = all.recv().await {
                let done = match take::<Input>(ask["input"].clone()) {
                    Ok(input) => hub.browsing.input(ask["id"].as_str().unwrap_or_default(), input).await,
                    Err(why) => Err(why.to_string()),
                };
                // Nobody waits for most of these.
                if i > 0 {
                    let _ = answers.send(match done { Ok(value) => json!({ "i": i, "r": value }), Err(why) => json!({ "i": i, "e": { "code": "failed", "message": why } }) }).await;
                }
            }
        });
        Self { server, device, say, looks: Mutex::default(), shown: tokio::sync::Notify::new(), fingers }
    }

    pub fn end(&self) {
        for (_, stop) in self.looks.lock().unwrap().drain() {
            stop.cancel();
        }
    }

    fn looks_at(&self, topic: &str) -> bool {
        self.looks.lock().unwrap().contains_key(topic)
    }

    /// What of all that happens goes to this phone.
    pub fn wants(&self, event: &Event) -> Option<Value> {
        let chat = match event { Event::Item { chat, .. } | Event::More { chat, .. } | Event::Back { chat, .. } => Some(chat), _ => None };
        if chat.is_some_and(|chat| !self.looks_at(&format!("chat:{chat}"))) {
            return None;
        }
        let mut value = serde_json::to_value(event).ok()?;
        match event {
            Event::Projects => value["projects"] = json!(self.server.hub.projects()),
            Event::Agents => value["agents"] = json!(self.server.hub.agents()),
            Event::Later => { value["queue"] = json!(self.server.hub.queue()); value["schedules"] = json!(self.server.hub.schedules()); }
            // It has to be asked for, so it goes out on its own.
            Event::Views => {
                let (hub, say) = (self.server.hub.clone(), self.say.clone());
                tokio::spawn(async move { let _ = say.send(json!({ "ev": "views", "views": hub.browsing.views().await })).await; });
                return None;
            }
            Event::Config => { value["agents"] = json!(self.server.hub.agents()); value["config"] = json!(self.server.hub.config()); value["secrets"] = self.server.hub.secrets_set(); value["mcp"] = json!(self.server.hub.mcp_states()); }
            _ => {}
        }
        Some(value)
    }

    pub fn hear(self: Arc<Self>, text: &str) {
        #[derive(Deserialize)]
        struct Ask { i: i64, m: String, #[serde(default)] p: Value }
        let Ok(ask) = serde_json::from_str::<Ask>(text) else { return };
        if ask.m == "ping" {
            let _ = self.say.try_send(json!({ "i": ask.i, "r": null }));
            return;
        }
        // Keys have to arrive in the order they were pressed, so this one does not wait for its turn elsewhere.
        if ask.m == "term.write" {
            #[derive(Deserialize)]
            struct Write { id: String, data: String }
            if let Ok(write) = serde_json::from_value::<Write>(ask.p) {
                let _ = bytes(&write.data).and_then(|data| self.server.terms.write(&write.id, &data));
            }
            return;
        }
        if ask.m == "view.input" {
            let _ = self.fingers.send((ask.i, ask.p));
            return;
        }
        tokio::spawn(async move {
            let answer = match self.act(&ask.m, if ask.p.is_null() { json!({}) } else { ask.p }).await {
                Ok(value) => json!({ "i": ask.i, "r": value }),
                Err(why) => json!({ "i": ask.i, "e": { "code": "failed", "message": format!("{why:#}") } }),
            };
            let _ = self.say.send(answer).await;
        });
    }

    fn folder(&self, place: &In) -> Result<PathBuf> {
        let hub = &self.server.hub;
        if let Some(chat) = &place.chat {
            return Ok(hub.chat(chat)?.root());
        }
        Ok(hub.project(&place.project).context("That project is not there any more")?.folder)
    }

    fn git(&self, ask: &Value) -> Result<Git> {
        Ok(Git::new(&self.folder(&take(ask.clone())?)?, self.server.hub.github()))
    }

    async fn act(self: &Arc<Self>, what: &str, ask: Value) -> Result<Value> {
        let (server, hub) = (&self.server, &self.server.hub);
        let done = Ok(Value::Null);
        match what {
            "state" => Ok(state(server).await),
            "on" => self.look(take(ask)?),
            "off" => {
                #[derive(Deserialize)]
                struct Off { topic: String }
                if let Some(stop) = self.looks.lock().unwrap().remove(&take::<Off>(ask)?.topic) {
                    stop.cancel();
                }
                done
            }
            "news" => {
                #[derive(Deserialize)]
                struct Since { since: u64 }
                Ok(json!(hub.news_since(take::<Since>(ask)?.since)))
            }

            // Chats
            "chat.new" => {
                let _turn = server.once_turn.lock().await;
                let once = ask["once"].as_str().unwrap_or_default().to_string();
                if let Some(about) = server.done_before(&once) {
                    return Ok(about);
                }
                let about = json!(hub.new_chat(take::<NewChat>(ask)?).await?);
                server.remember(once, about.clone());
                Ok(about)
            }
            "chat.items" => {
                #[derive(Deserialize)]
                struct Items { id: String, #[serde(default)] since: u64, #[serde(default)] before: Option<String>, #[serde(default)] most: Option<usize> }
                let ask: Items = take(ask)?;
                let chat = hub.chat(&ask.id)?;
                let (items, more) = chat.items(ask.since, ask.before.as_deref(), ask.most.unwrap_or(60).min(300));
                Ok(json!({ "chat": chat.about(), "items": items, "more": more }))
            }
            "chat.item" => {
                #[derive(Deserialize)]
                struct One { id: String, item: String }
                let ask: One = take(ask)?;
                Ok(json!(hub.chat(&ask.id)?.item(&ask.item).context("That is not there any more")?))
            }
            "chat.say" => {
                #[derive(Deserialize)]
                struct Say { id: String, #[serde(default)] text: String, #[serde(default)] images: Vec<Image>, #[serde(default)] files: Vec<harnex_harness::Given>, #[serde(default)] once: String }
                let ask: Say = take(ask)?;
                let _turn = server.once_turn.lock().await;
                if server.done_before(&ask.once).is_none() {
                    hub.say(&ask.id, &ask.text, ask.images, &ask.files)?;
                    server.remember(ask.once, Value::Bool(true));
                }
                done
            }
            // A file for a message, while that is still being written. The answer is how much of it is here.
            "give.piece" => {
                #[derive(Deserialize)]
                struct Piece { id: String, from: u64, data: String, #[serde(default)] size: u64 }
                let ask: Piece = take(ask)?;
                if ask.from == 0 {
                    let (all, used) = system::disk(&place::root().display().to_string());
                    // Some room must stay free, or nothing here works any more.
                    if all > 0 && all - used < ask.size + (300 << 20) {
                        bail!("The disk of the server is too full for this file");
                    }
                }
                let (hub, bytes) = (hub.clone(), bytes(&ask.data)?);
                Ok(json!(tokio::task::spawn_blocking(move || hub.give_piece(&ask.id, ask.from, &bytes)).await??))
            }
            "give.drop" => { hub.give_drop(&take::<Id>(ask)?.id)?; done }
            "chat.answer" => {
                #[derive(Deserialize)]
                struct Says { id: String, ask: String, answer: Answer }
                let ask: Says = take(ask)?;
                hub.answer(&ask.id, &ask.ask, ask.answer)?;
                done
            }
            "chat.again" => { hub.again(&take::<Id>(ask)?.id)?; done }
            "chat.options" => Ok(json!(hub.options_of(&take::<Id>(ask)?.id).await?)),
            // Another agent takes over, other choices in it, or another project.
            "chat.hand" => {
                #[derive(Deserialize)]
                struct Hand { id: String, #[serde(default)] agent: Option<String>, #[serde(default)] options: BTreeMap<String, String>, #[serde(default)] project: Option<String> }
                let ask: Hand = take(ask)?;
                Ok(json!(hub.hand_over(&ask.id, ask.agent, ask.options, ask.project).await?))
            }
            "chat.stop" => { hub.stop(&take::<Id>(ask)?.id)?; done }
            "chat.seen" => { hub.seen(&take::<Id>(ask)?.id)?; done }
            "chat.compact" => { hub.compact(&take::<Id>(ask)?.id).await?; done }
            "chat.bring" => Ok(json!(hub.bring(&take::<Id>(ask)?.id).await?)),
            "chat.delete" => { hub.delete_chat(&take::<Id>(ask)?.id).await?; done }
            "chat.set" => {
                #[derive(Deserialize)]
                struct Set { id: String, title: Option<String>, pick: Option<Pick>, mode: Option<harnex_harness::Mode>, effort: Option<harnex_models::Effort>, archived: Option<bool> }
                let ask: Set = take(ask)?;
                Ok(json!(hub.set_chat(&ask.id, ask.title, ask.pick, ask.mode, ask.effort, ask.archived)?))
            }
            "chat.back" => {
                #[derive(Deserialize)]
                struct Back { id: String, item: String, files: bool, talk: bool }
                let ask: Back = take(ask)?;
                let (text, touched) = hub.back(&ask.id, &ask.item, ask.files, ask.talk).await?;
                Ok(json!({ "text": text, "files": touched }))
            }
            "blob" => {
                let name = take::<Id>(ask)?.id;
                Ok(json!(letters(&hub.blobs.get(&name).context("That picture is not there any more")?)))
            }

            // Projects
            "project.new" | "project.clone" => {
                #[derive(Deserialize)]
                struct New { name: String, #[serde(default)] url: String }
                let ask: New = take(ask)?;
                let name = if ask.name.trim().is_empty() { ask.url.trim_end_matches('/').trim_end_matches(".git").rsplit(['/', ':']).next().unwrap_or("project").to_string() } else { ask.name.trim().to_string() };
                let folder = hub.new_folder(&name)?;
                let git = Git::new(&folder, hub.github());
                let made = if what == "project.clone" { git.clone(&ask.url, &folder).await } else { git.init().await };
                if let Err(why) = made {
                    // Only the folder that was just made, and only when nothing is in it.
                    let _ = std::fs::remove_dir(&folder);
                    return Err(why);
                }
                Ok(json!(hub.add_project(&name, &folder)?))
            }
            "project.add" => {
                #[derive(Deserialize)]
                struct Add { #[serde(default)] name: String, folder: PathBuf }
                let ask: Add = take(ask)?;
                Ok(json!(hub.add_project(&ask.name, &from_home(&ask.folder))?))
            }
            "project.set" => { hub.set_project(take::<Project>(ask)?)?; done }
            "project.remove" => {
                #[derive(Deserialize)]
                struct Remove { id: String, #[serde(default)] files: bool }
                let ask: Remove = take(ask)?;
                hub.remove_project(&ask.id, ask.files).await?;
                done
            }
            "project.memory" => Ok(json!(hub.memory(&take::<Id>(ask)?.id))),
            "project.set_memory" => {
                #[derive(Deserialize)]
                struct Memory { id: String, text: String }
                let ask: Memory = take(ask)?;
                hub.set_memory(&ask.id, &ask.text)?;
                done
            }
            "project.find" => {
                #[derive(Deserialize)]
                struct Find { #[serde(flatten)] place: In, text: String }
                let ask: Find = take(ask)?;
                let folder = self.folder(&ask.place)?;
                Ok(json!(tokio::task::spawn_blocking(move || harnex_tools::search::find(&folder, &ask.text, 40)).await?))
            }
            "changes" => Ok(json!(hub.list_changes(&self.folder(&take(ask)?)?).await?)),
            "changes.keep" | "changes.undo" => {
                #[derive(Deserialize)]
                struct Which { #[serde(flatten)] place: In, #[serde(default)] names: Option<Vec<String>> }
                let ask: Which = take(ask)?;
                let changes = hub.changes_of(&self.folder(&ask.place)?);
                if what == "changes.keep" {
                    changes.keep(ask.names.as_deref()).await?;
                    return done;
                }
                Ok(json!(changes.undo(&ask.names.context("Say which")?).await?))
            }

            // Git
            "git" => {
                let git = self.git(&ask)?;
                let status = git.status().await?;
                let (log, branches) = if status.there { tokio::join!(git.log(60), git.branches()) } else { (Ok(vec![]), Ok(vec![])) };
                Ok(json!({ "status": status, "log": log?, "branches": branches.unwrap_or_default() }))
            }
            "git.show" => {
                let commit = ask["commit"].as_str().map(str::to_string);
                Ok(json!(self.git(&ask)?.show(commit.as_deref()).await?))
            }
            "git.init" => { self.git(&ask)?.init().await?; done }
            "git.commit" => {
                let paths: Option<Vec<String>> = take(ask["paths"].clone())?;
                Ok(json!(self.git(&ask)?.commit(ask["message"].as_str().unwrap_or_default(), paths.as_deref()).await?))
            }
            "git.push" => { self.git(&ask)?.push().await?; done }
            "git.pull" => { self.git(&ask)?.pull().await?; done }
            "git.fetch" => { self.git(&ask)?.fetch().await?; done }
            "git.switch" => { self.git(&ask)?.switch(ask["name"].as_str().unwrap_or_default(), ask["new"] == true).await?; done }
            "git.remote" => { self.git(&ask)?.set_remote(ask["url"].as_str().unwrap_or_default()).await?; done }
            "git.me" => { let (name, email) = Git::me().await; Ok(json!({ "name": name, "email": email })) }
            "git.set_me" => { Git::set_me(ask["name"].as_str().unwrap_or_default(), ask["email"].as_str().unwrap_or_default()).await?; done }
            "github.repos" => {
                let all = self.github(reqwest_get("https://api.github.com/user/repos?sort=pushed&per_page=100")).await?;
                Ok(all.as_array().into_iter().flatten().map(|repo| json!({ "name": repo["full_name"], "about": repo["description"], "url": repo["clone_url"], "private": repo["private"], "at": repo["pushed_at"] })).collect())
            }
            // Makes a repository on GitHub that only the person can see, and sends the project there.
            "github.publish" => {
                let git = self.git(&ask)?;
                let name = ask["name"].as_str().unwrap_or_default();
                let made = self.github(Request { post: Some(json!({ "name": name, "private": true })), url: "https://api.github.com/user/repos" }).await?;
                git.set_remote(made["clone_url"].as_str().context("GitHub did not say where it is")?).await?;
                git.push().await?;
                Ok(made["html_url"].clone())
            }

            // Files
            "files" => {
                let path = from_home(&take::<At>(ask)?.path);
                let path = path.canonicalize().unwrap_or(path);
                let list = path.clone();
                Ok(json!({ "path": path, "home": place::home(), "files": tokio::task::spawn_blocking(move || files::list(&list)).await?? }))
            }
            "file" => Ok(json!(files::read(&from_home(&take::<At>(ask)?.path))?)),
            "file.save" => {
                #[derive(Deserialize)]
                struct Save { path: PathBuf, text: String, #[serde(default)] at: Option<u64> }
                let ask: Save = take(ask)?;
                Ok(json!(files::write(&from_home(&ask.path), &ask.text, ask.at)?))
            }
            "file.piece" => {
                #[derive(Deserialize)]
                struct Piece { path: PathBuf, from: u64 }
                let ask: Piece = take(ask)?;
                Ok(json!(files::piece(&from_home(&ask.path), ask.from)?))
            }
            "file.put" => {
                #[derive(Deserialize)]
                struct Put { path: PathBuf, from: u64, data: String, last: bool }
                let ask: Put = take(ask)?;
                files::put(&from_home(&ask.path), ask.from, &ask.data, ask.last)?;
                done
            }
            "file.folder" => { files::make_folder(&from_home(&take::<At>(ask)?.path))?; done }
            "file.rename" => {
                #[derive(Deserialize)]
                struct Rename { path: PathBuf, to: PathBuf }
                let ask: Rename = take(ask)?;
                files::rename(&from_home(&ask.path), &from_home(&ask.to))?;
                done
            }
            "file.delete" => {
                let path = from_home(&take::<At>(ask)?.path);
                tokio::task::spawn_blocking(move || files::delete(&path, &place::root())).await??;
                done
            }

            // The agents of others
            "agents" => Ok(json!(hub.agents())),
            "agent.check" => { hub.check_agent(&take::<Id>(ask)?.id).await?; Ok(json!(hub.agents())) }
            "agent.newest" => { hub.newest_agents().await; Ok(json!(hub.agents())) }
            "agent.plan" => {
                let again = ask["again"] == true;
                Ok(json!(hub.plan_of(&take::<Id>(ask)?.id, again).await?))
            }
            "agent.set" => {
                #[derive(Deserialize)]
                struct Set { id: String, hired: Hired, #[serde(default)] key: Option<String> }
                let ask: Set = take(ask)?;
                hub.set_agent(&ask.id, ask.hired, ask.key).await?;
                done
            }
            // Something that runs in a terminal: getting it, signing in, or the program itself.
            "agent.run" => {
                #[derive(Deserialize)]
                struct Run { id: String, what: String, #[serde(default)] chat: Option<String>, #[serde(default)] folder: PathBuf, rows: u16, cols: u16 }
                let ask: Run = take(ask)?;
                let mut job = hub.agent_job(&ask.id, &ask.what, ask.chat.as_deref())?;
                if ask.chat.is_none() && ask.what == "open" {
                    job.folder = from_home(&ask.folder);
                }
                self.run(job, ask.rows, ask.cols)
            }
            // A sign-in that ends at an address of this very server, which the phone cannot open.
            "agent.callback" => {
                let url = reqwest::Url::parse(ask["url"].as_str().unwrap_or_default().trim()).context("That is not an address")?;
                if url.scheme() != "http" || !matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")) || url.port().is_none_or(|port| port == place::port()) {
                    bail!("Paste the whole address that begins with http://localhost");
                }
                let answer = reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).build()?.get(url).timeout(Duration::from_secs(20)).send().await.context("Nothing on the server waits for that any more. Start the sign-in again")?;
                if answer.status().is_client_error() || answer.status().is_server_error() {
                    bail!("The agent did not take it ({})", answer.status().as_u16());
                }
                done
            }

            // Later
            "queue.add" => { hub.queue_add(take(ask)?)?; done }
            "queue.change" => { let id = take::<Id>(ask.clone())?.id; hub.queue_change(&id, take(ask["new"].clone())?)?; done }
            "queue.remove" => { hub.queue_remove(&take::<Id>(ask)?.id); done }
            "queue.pause" => { hub.queue_pause(ask["paused"] == true); done }
            "queue.order" => { hub.queue_order(&take::<Vec<String>>(ask["ids"].clone())?); done }
            "schedule.set" => { hub.schedule_set(take::<Schedule>(ask)?)?; done }
            "schedule.remove" => { hub.schedule_remove(&take::<Id>(ask)?.id); done }
            "schedule.run" => { hub.schedule_run(&take::<Id>(ask)?.id)?; done }
            "zone" => { hub.set_zone(ask["zone"].as_i64().unwrap_or(0).clamp(-840, 840)); done }

            // The browser
            "view.open" => Ok(json!(hub.browsing.open(ask["url"].as_str().unwrap_or_default()).await.map_err(|why| anyhow!(why))?)),
            "view.steer" => { hub.browsing.steer(ask["id"].as_str().unwrap_or_default(), ask["how"].as_str().unwrap_or_default(), ask["url"].as_str().unwrap_or_default()).await.map_err(|why| anyhow!(why))?; done }
            "view.fit" => {
                let size: Size = take(ask["size"].clone())?;
                hub.browsing.fit(ask["id"].as_str().unwrap_or_default(), size).await.map_err(|why| anyhow!(why))?;
                done
            }
            // The phone has shown a picture and wants the next.
            "browser.forget" => { hub.browsing.forget().await.map_err(|why| anyhow!(why))?; done }
            "view.seen" => { self.shown.notify_one(); done }
            "browser.get" => self.run(hub.browser_job()?, ask["rows"].as_u64().unwrap_or(30) as u16, ask["cols"].as_u64().unwrap_or(80) as u16),

            // The server
            "server" => Ok(json!({ "state": server.meter.state(true), "history": server.meter.history() })),
            "server.ports" => Ok(json!(tokio::task::spawn_blocking(system::ports).await?.into_iter().filter(|port| port.port != place::port()).collect::<Vec<_>>())),
            "server.end" => {
                #[derive(Deserialize)]
                struct End { pid: u32, #[serde(default)] hard: bool }
                let ask: End = take(ask)?;
                system::end(ask.pid, ask.hard)?;
                done
            }
            "services" => Ok(json!(services::list().await?)),
            "service.act" => {
                #[derive(Deserialize)]
                struct Act { name: String, what: String }
                let ask: Act = take(ask)?;
                services::act(&ask.name, &ask.what).await?;
                done
            }
            "server.reboot" => { services::with_rights("systemctl", &["reboot"]).await?; done }
            "server.swap" => { crate::install::add_swap(ask["gb"].as_u64().unwrap_or(2)).await?; done }
            "server.update" => {
                // The app carries the newest program and sent it here already.
                let new = place::root().join("bin/harnex.new");
                crate::install::check_program(&new, ask["sha256"].as_str().unwrap_or_default())?;
                update::put(&new).await?;
                let server = server.clone();
                tokio::spawn(async move { tokio::time::sleep(Duration::from_millis(400)).await; server.again.notify_one(); });
                done
            }
            "updates" => Ok(json!({ "all": update::all(), "before": tokio::task::spawn_blocking(update::before).await? })),
            "server.back" => {
                update::back().await?;
                let server = server.clone();
                tokio::spawn(async move { tokio::time::sleep(Duration::from_millis(400)).await; server.again.notify_one(); });
                done
            }
            "server.restart" => { server.again.notify_one(); done }

            // Terminals
            "term.new" => {
                #[derive(Deserialize)]
                struct Open { #[serde(default)] folder: PathBuf, #[serde(default)] name: String, rows: u16, cols: u16 }
                let ask: Open = take(ask)?;
                let about = server.terms.open(&from_home(&ask.folder), &ask.name, ask.rows, ask.cols)?;
                self.tell_terms();
                Ok(json!(about))
            }
            "term.size" => {
                #[derive(Deserialize)]
                struct Size { id: String, rows: u16, cols: u16 }
                let ask: Size = take(ask)?;
                server.terms.resize(&ask.id, ask.rows, ask.cols)?;
                done
            }
            "term.name" => { server.terms.rename(ask["id"].as_str().unwrap_or_default(), ask["name"].as_str().unwrap_or_default())?; self.tell_terms(); done }
            "term.close" => { server.terms.close(&take::<Id>(ask)?.id)?; self.tell_terms(); done }

            // What keeps running
            "app.new" => {
                #[derive(Deserialize)]
                struct New { project: String, command: String, #[serde(default)] name: String }
                let ask: New = take(ask)?;
                let folder = hub.project(&ask.project).context("That project is not there any more")?.folder;
                Ok(json!(hub.apps.start(Order { command: &ask.command, folder: &folder, rules: None, env: &[] }, &ask.name, &ask.project, None).map_err(|why| anyhow!(why))?))
            }
            "app.stop" => { hub.apps.stop(&take::<Id>(ask)?.id).await.map_err(|why| anyhow!(why))?; done }
            "app.restart" => Ok(json!(hub.apps.restart(&take::<Id>(ask)?.id).await.map_err(|why| anyhow!(why))?)),
            "app.forget" => { hub.apps.forget(&take::<Id>(ask)?.id).await.map_err(|why| anyhow!(why))?; let _ = server.all.send(Some(json!({ "ev": "apps", "apps": hub.apps.list() }))); done }

            // Settings
            "config.set" => {
                let mut new: Config = take(ask)?;
                new.projects = from_home(&new.projects);
                hub.set_config(new).await?;
                done
            }
            "secret.set" => {
                #[derive(Deserialize)]
                struct Secret { name: String, value: String }
                let ask: Secret = take(ask)?;
                hub.set_secret(&ask.name, &ask.value)?;
                done
            }
            // Before it is saved, so the key can come along. Without one, the one that is kept counts.
            "endpoint.models" | "endpoint.try" => {
                #[derive(Deserialize)]
                struct Try { endpoint: Endpoint, #[serde(default)] key: Option<String>, #[serde(default)] model: Option<Model> }
                let mut ask: Try = take(ask)?;
                let known = hub.config().endpoints.into_iter().find(|endpoint| endpoint.id == ask.endpoint.id);
                let key = match ask.key.filter(|key| !key.is_empty()) {
                    Some(key) => key,
                    // A kept key only goes where it went before.
                    None if known.is_some_and(|known| origin(&known.url) == origin(&ask.endpoint.url)) => hub.key_of(&ask.endpoint.id),
                    None => String::new(),
                };
                if what == "endpoint.models" {
                    return Ok(json!(hub.client.models(&ask.endpoint, key.trim()).await?));
                }
                let mut model = ask.model.context("Choose a model first")?;
                harnex_models::fill_in(&mut model, origin(&ask.endpoint.url).rsplit('/').next().and_then(|host| host.split(':').next()).unwrap_or_default());
                ask.endpoint.models = vec![model.clone()];
                Ok(json!(hub.client.try_out(&ask.endpoint, key.trim(), &model).await))
            }
            "usage" => Ok(hub.usage_since(ask["from"].as_u64().unwrap_or(0), ask["zone"].as_i64().unwrap_or(0))),
            "skills" => Ok(json!(hub.skills(ask["project"].as_str()))),
            "skill" => {
                let name = ask["name"].as_str().unwrap_or_default();
                let skill = hub.skills(ask["project"].as_str()).into_iter().find(|skill| skill.name == name).context("That skill is not there")?;
                Ok(json!(std::fs::read_to_string(skill.path)?))
            }
            "skill.save" => { hub.save_skill(ask["name"].as_str().unwrap_or_default(), ask["about"].as_str().unwrap_or_default(), ask["text"].as_str().unwrap_or_default())?; done }
            "skill.delete" => { hub.delete_skill(ask["name"].as_str().unwrap_or_default())?; done }

            // Who may come in
            "devices" => Ok(devices::list().into_iter().map(|device| json!({ "id": device.id, "name": device.name, "at": device.at, "seen": server.seen(&device.id).unwrap_or(device.seen), "this": device.id == self.device })).collect()),
            "device.remove" => { devices::remove(&take::<Id>(ask)?.id)?; let _ = server.all.send(None); done }
            "device.name" => { let name = ask["name"].as_str().unwrap_or_default().trim().chars().take(40).collect::<String>(); devices::change(ask["id"].as_str().unwrap_or_default(), |device| device.name = name)?; let _ = server.all.send(None); done }
            "pair.new" => {
                #[derive(Deserialize)]
                struct New { #[serde(default)] host: Vec<String>, #[serde(default)] ssh: Option<u16> }
                let ask: New = take(ask)?;
                Ok(json!(pair::new(&ask.host, ask.ssh, 10).await?))
            }
            _ => bail!("This server is older than the app and does not know that yet. Update it under Server, Updates"),
        }
    }

    fn run(&self, job: Job, rows: u16, cols: u16) -> Result<Value> {
        // One at a time: the same job again takes the place of the old one.
        for old in self.server.terms.list().into_iter().filter(|term| term.what == job.what && term.agent == job.agent && (term.ended || job.what != "open")) {
            let _ = self.server.terms.close(&old.id);
        }
        let about = self.server.terms.start(&job.folder, &job.name, rows, cols, Some(Runs { words: job.words, env: job.env, agent: job.agent, what: job.what }))?;
        self.tell_terms();
        Ok(json!(about))
    }

    fn tell_terms(&self) {
        let _ = self.server.all.send(Some(json!({ "ev": "terms", "terms": self.server.terms.list() })));
    }

    async fn github(&self, request: Request) -> Result<Value> {
        let token = self.server.hub.github().context("Add your GitHub token in the settings first")?;
        let http = self.server.hub.client.http();
        let call = match request.post { Some(body) => http.post(request.url).json(&body), None => http.get(request.url) };
        let answer = call.bearer_auth(token).header("accept", "application/vnd.github+json").timeout(Duration::from_secs(30)).send().await.context("GitHub cannot be reached")?;
        let status = answer.status();
        let body: Value = answer.json().await.unwrap_or_default();
        if status.is_success() {
            return Ok(body);
        }
        bail!("GitHub says: {}", body["errors"][0]["message"].as_str().or(body["message"].as_str()).unwrap_or(status.as_str()))
    }

    /// Something the phone wants to see as it happens, until it looks away.
    fn look(self: &Arc<Self>, ask: Look) -> Result<Value> {
        let stop = CancellationToken::new();
        if let Some(old) = self.looks.lock().unwrap().insert(ask.topic.clone(), stop.clone()) {
            old.cancel();
        }
        let (kind, id) = ask.topic.split_once(':').unwrap_or((&ask.topic, ""));
        let (say, id) = (self.say.clone(), id.to_string());
        match kind {
            "chat" => { self.server.hub.chat(&id)?; }
            "host" => {
                let server = self.server.clone();
                tokio::spawn(async move {
                    let mut every = tokio::time::interval(Duration::from_secs(2));
                    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                    loop {
                        tokio::select! { () = stop.cancelled() => break, _ = every.tick() => {} }
                        if say.send(json!({ "ev": "host", "state": server.meter.state(true) })).await.is_err() {
                            break;
                        }
                    }
                });
            }
            "term" => {
                let (kept, until, ended, mut live) = self.server.terms.listen(&id, ask.from)?;
                let first = json!({ "data": letters(&kept), "until": until, "ended": ended });
                tokio::spawn(async move {
                    let mut at = until;
                    loop {
                        let mut piece = tokio::select! { () = stop.cancelled() => break, piece = live.recv() => match piece { Ok(piece) => piece, Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => { let _ = say.send(json!({ "ev": "term", "id": id, "lost": true })).await; break } Err(_) => break } };
                        // What comes close together goes together.
                        let mut data = piece.bytes.to_vec();
                        tokio::time::sleep(Duration::from_millis(12)).await;
                        while data.len() < 64_000 && let Ok(next) = live.try_recv() {
                            data.extend(next.bytes.iter());
                            piece = next;
                        }
                        // It was in the first part already.
                        let fresh = (piece.until.saturating_sub(at) as usize).min(data.len());
                        at = piece.until;
                        if say.send(json!({ "ev": "term", "id": id, "data": letters(&data[data.len() - fresh..]), "until": at, "ended": piece.ended })).await.is_err() || piece.ended {
                            break;
                        }
                    }
                });
                return Ok(first);
            }
            "view" => {
                let (server, me) = (self.server.clone(), self.clone());
                tokio::spawn(async move {
                    let mut watching = match server.hub.browsing.watch(&id).await {
                        Ok(watching) => watching,
                        Err(why) => { let _ = say.send(json!({ "ev": "view", "id": id, "why": why })).await; return }
                    };
                    let mut beat = tokio::time::interval(Duration::from_secs(60));
                    // Two may be under way, so that a slow line never has old pictures waiting in it.
                    let mut open = 0u32;
                    // Once a page rests, it is sent again as sharp as the phone is. The last few are kept,
                    // so that a blinking cursor does not make it blurred again and again.
                    let (mut sharp, mut shown, mut rests): (Vec<(u64, Value)>, u64, bool) = (vec![], 0, false);
                    let picture = |frame: &harnex_harness::Frame| json!({ "ev": "view", "id": id, "jpeg": letters(&frame.jpeg), "width": frame.width, "height": frame.height });
                    loop {
                        tokio::select! {
                            () = stop.cancelled() => break,
                            _ = beat.tick() => server.hub.browsing.stay().await,
                            () = me.shown.notified() => open = open.saturating_sub(1),
                            // One that got lost must not stop everything.
                            () = tokio::time::sleep(Duration::from_secs(4)), if open >= 2 => open = 0,
                            frame = watching.frames.recv(), if open < 2 => match frame {
                                Ok(frame) => {
                                    use std::hash::{DefaultHasher, Hash, Hasher};
                                    let mut hash = DefaultHasher::new();
                                    frame.jpeg.hash(&mut hash);
                                    let name = hash.finish();
                                    if name == shown { continue }
                                    shown = name;
                                    let known = sharp.iter().find(|(known, _)| *known == name).map(|(_, picture)| picture.clone());
                                    rests = known.is_none();
                                    open += 1;
                                    if say.send(known.unwrap_or_else(|| picture(&frame))).await.is_err() { break }
                                }
                                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                                Err(_) => { let _ = say.send(json!({ "ev": "view", "id": id, "over": true })).await; break }
                            },
                            () = tokio::time::sleep(Duration::from_millis(280)), if rests && open == 0 => {
                                rests = false;
                                if let Some(frame) = watching.sharp().await {
                                    let picture = picture(&frame);
                                    if sharp.len() > 4 { sharp.remove(0); }
                                    sharp.push((shown, picture.clone()));
                                    open += 1;
                                    if say.send(picture).await.is_err() { break }
                                }
                            }
                        }
                    }
                });
            }
            "log" => {
                let follow = services::follow(Some(id.as_str()).filter(|name| !name.is_empty()), 300)?;
                tokio::spawn(async move {
                    // All of it has to move in here. With only its lines, the program behind them would end at once.
                    let mut follow = follow;
                    let mut lines = vec![];
                    loop {
                        let open = tokio::select! { () = stop.cancelled() => break, count = follow.lines.recv_many(&mut lines, 400) => count > 0 };
                        if !open {
                            let _ = say.send(json!({ "ev": "log", "id": id, "lines": [], "over": true })).await;
                            break;
                        }
                        if say.send(json!({ "ev": "log", "id": id, "lines": std::mem::take(&mut lines) })).await.is_err() {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                });
            }
            "app" => {
                let (kept, mut live) = self.server.hub.apps.output(&id).map_err(|why| anyhow!(why))?;
                tokio::spawn(async move {
                    loop {
                        let mut text = tokio::select! { () = stop.cancelled() => break, text = live.recv() => match text { Ok(text) => text, Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue, Err(_) => break } };
                        tokio::time::sleep(Duration::from_millis(60)).await;
                        while text.len() < 64_000 && let Ok(more) = live.try_recv() {
                            text.push_str(&more);
                        }
                        if say.send(json!({ "ev": "output", "id": id, "text": text })).await.is_err() {
                            break;
                        }
                    }
                });
                return Ok(json!(kept));
            }
            _ => bail!("There is nothing like that to look at"),
        }
        Ok(Value::Null)
    }
}

#[derive(Deserialize)]
struct Look {
    topic: String,
    #[serde(default)]
    from: u64,
}

struct Request {
    url: &'static str,
    post: Option<Value>,
}

fn reqwest_get(url: &'static str) -> Request {
    Request { url, post: None }
}

/// `https://host:port` of an address.
fn origin(url: &str) -> String {
    url.split('/').take(3).collect::<Vec<_>>().join("/").to_lowercase()
}
