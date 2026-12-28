//! A real browser for agents, when this server has one. It is started when it is first needed and
//! ended when nobody used it for a while, because it needs a lot of memory.

use crate::store;
use harnex_browser::{Browser, Input, Options, Size, Tab, Watching};
use harnex_models::Image;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{path::PathBuf, sync::Arc, time::{Duration, Instant}};
use tokio::sync::{Mutex, mpsc};

pub struct Browsing {
    profile: PathBuf,
    closed: Vec<u16>,
    running: Mutex<Option<(Arc<Browser>, Instant)>>,
    /// The tabs the person opened. They are kept when the browser itself rests.
    mine: std::sync::Mutex<Vec<Mine>>,
    /// How large the person's screen is.
    size: std::sync::Mutex<Option<Size>>,
    told: Box<dyn Fn() + Send + Sync>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Mine {
    id: String,
    url: String,
    title: String,
}

/// One tab, as the phone shows it.
#[derive(Clone, Debug, Serialize)]
pub struct View {
    pub id: String,
    /// The chat whose agent uses it. Empty for the person's own.
    pub chat: String,
    pub url: String,
    pub title: String,
    pub loading: bool,
    pub taken: bool,
    pub live: bool,
}

pub fn there() -> bool {
    harnex_browser::find().is_some()
}

impl Browsing {
    /// `told` is called whenever a tab goes somewhere.
    pub fn new(profile: PathBuf, closed: Vec<u16>, told: impl Fn() + Send + Sync + 'static) -> Arc<Self> {
        let mine = store::load(&profile.with_extension("json")).unwrap_or_default();
        let new = Arc::new(Self { profile, closed, running: Mutex::default(), mine: std::sync::Mutex::new(mine), size: std::sync::Mutex::default(), told: Box::new(told) });
        let weak = Arc::downgrade(&new);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(60)).await;
                let Some(browsing) = weak.upgrade() else { return };
                let mut running = browsing.running.lock().await;
                if running.as_ref().is_some_and(|(_, used)| used.elapsed() > Duration::from_secs(600)) {
                    *running = None;
                    drop(running);
                    (browsing.told)();
                }
            }
        });
        new
    }

    async fn tab(self: &Arc<Self>, chat: &str) -> Result<Arc<Tab>, String> {
        let mut running = self.running.lock().await;
        if running.as_ref().is_none_or(|(browser, _)| browser.is_closed()) {
            let (changed, mut hears) = mpsc::unbounded_channel();
            let weak = Arc::downgrade(self);
            tokio::spawn(async move {
                while hears.recv().await.is_some() {
                    // Pages tell many small things at once.
                    tokio::time::sleep(Duration::from_millis(150)).await;
                    while hears.try_recv().is_ok() {}
                    let Some(browsing) = weak.upgrade() else { return };
                    (browsing.told)();
                }
            });
            let options = Options { window: false, aura: false, closed_ports: self.closed.clone() };
            *running = Some((Arc::new(Browser::start(&self.profile, options, changed).await.map_err(|why| why.to_string())?), Instant::now()));
        }
        let (browser, used) = running.as_mut().ok_or("The browser is gone.")?;
        *used = Instant::now();
        browser.tab(chat).await.map_err(|why| why.to_string())
    }

    // What the person sees and does ------------------------------------------------

    fn keep(&self, change: impl FnOnce(&mut Vec<Mine>)) {
        let mut mine = self.mine.lock().unwrap();
        change(&mut mine);
        let _ = store::save(&self.profile.with_extension("json"), &*mine);
    }

    pub async fn views(&self) -> Vec<View> {
        let live = match self.running.lock().await.as_ref() { Some((browser, _)) if !browser.is_closed() => browser.tabs(), _ => vec![] };
        let mut mine = self.mine.lock().unwrap();
        for one in mine.iter_mut() {
            if let Some(tab) = live.iter().find(|tab| tab.owner == one.id && tab.url != "about:blank") {
                one.url.clone_from(&tab.url);
                one.title.clone_from(&tab.title);
            }
        }
        let _ = store::save(&self.profile.with_extension("json"), &*mine);
        let mut all: Vec<View> = mine.iter().map(|one| { let tab = live.iter().find(|tab| tab.owner == one.id); View { id: one.id.clone(), chat: String::new(), url: one.url.clone(), title: one.title.clone(), loading: tab.is_some_and(|tab| tab.loading), taken: true, live: tab.is_some() } }).collect();
        all.extend(live.into_iter().filter(|tab| !mine.iter().any(|one| one.id == tab.owner)).map(|tab| View { id: tab.owner.clone(), chat: tab.owner, url: tab.url, title: tab.title, loading: tab.loading, taken: tab.taken, live: true }));
        all
    }

    /// The tab with this name, awake and as large as the person's screen.
    async fn view(self: &Arc<Self>, id: &str) -> Result<Arc<Tab>, String> {
        let mine = self.mine.lock().unwrap().iter().find(|one| one.id == id).cloned();
        let there = match self.running.lock().await.as_mut() { Some((browser, used)) => { *used = Instant::now(); browser.tab_of(id) } None => None };
        let tab = match (there, &mine) {
            (Some(tab), _) => tab,
            (None, Some(mine)) => {
                let tab = self.tab(id).await?;
                if mine.url != "about:blank" && !mine.url.is_empty() {
                    tab.go_yourself(&mine.url).await.map_err(|why| why.to_string())?;
                }
                tab
            }
            (None, None) => return Err("That tab is closed.".into()),
        };
        if mine.is_some() {
            if !tab.info().taken { tab.take(true) }
            let size = *self.size.lock().unwrap();
            if let Some(size) = size { tab.fit(size).await.map_err(|why| why.to_string())? }
        }
        Ok(tab)
    }

    pub async fn open(self: &Arc<Self>, url: &str) -> Result<String, String> {
        if self.mine.lock().unwrap().len() >= 8 {
            return Err("Eight tabs are open already. Close one first.".into());
        }
        let id = store::new_id("v");
        self.keep(|mine| mine.push(Mine { id: id.clone(), url: String::new(), title: String::new() }));
        let done = async {
            let tab = self.view(&id).await?;
            if !url.trim().is_empty() { tab.go_yourself(url).await.map_err(|why| why.to_string())? }
            Ok(())
        }.await;
        if let Err(why) = done {
            self.keep(|mine| mine.retain(|one| one.id != id));
            return Err(why);
        }
        (self.told)();
        Ok(id)
    }

    /// `go`, `back`, `forward`, `reload`, `take`, `give`, or `stop`, which closes it.
    pub async fn steer(self: &Arc<Self>, id: &str, how: &str, url: &str) -> Result<(), String> {
        if how == "stop" {
            self.keep(|mine| mine.retain(|one| one.id != id));
            self.close(id).await;
            (self.told)();
            return Ok(());
        }
        let tab = self.view(id).await?;
        match how {
            "go" => tab.go_yourself(url).await,
            "take" => { tab.take(true); Ok(()) }
            "give" => { tab.take(false); Ok(()) }
            how => tab.turn(how).await,
        }.map_err(|why| why.to_string())
    }

    /// Everything it keeps is deleted: what the person is signed in to, and what pages stored.
    pub async fn forget(&self) -> Result<(), String> {
        let mut running = self.running.lock().await;
        if let Some((browser, _)) = running.take() {
            browser.end().await;
        }
        self.keep(Vec::clear);
        let gone = if self.profile.exists() { std::fs::remove_dir_all(&self.profile) } else { Ok(()) };
        drop(running);
        (self.told)();
        gone.map_err(|why| why.to_string())
    }

    pub async fn fit(self: &Arc<Self>, id: &str, size: Size) -> Result<(), String> {
        // An agent reads the page at its own size, so only the person's tabs change.
        if self.mine.lock().unwrap().iter().any(|one| one.id == id) {
            *self.size.lock().unwrap() = Some(size);
            self.view(id).await?;
        }
        Ok(())
    }

    pub async fn input(self: &Arc<Self>, id: &str, input: Input) -> Result<Value, String> {
        self.view(id).await?.input(input).await.map_err(|why| why.to_string())
    }

    pub async fn watch(self: &Arc<Self>, id: &str) -> Result<Watching, String> {
        self.view(id).await?.watch().await.map_err(|why| why.to_string())
    }

    /// Somebody still looks, so it does not rest.
    pub async fn stay(&self) {
        if let Some((_, used)) = self.running.lock().await.as_mut() {
            *used = Instant::now();
        }
    }

    // What agents do ------------------------------------------------------------

    pub async fn close(&self, chat: &str) {
        if let Some((browser, _)) = self.running.lock().await.as_ref() {
            browser.close_tab(chat).await;
        }
    }

    pub async fn act(self: &Arc<Self>, chat: &str, args: &Value) -> Result<(String, Vec<Image>), String> {
        let tab = self.tab(chat).await?;
        let word = |name: &str| args[name].as_str().filter(|text| !text.is_empty()).ok_or_else(|| format!("`{name}` is missing."));
        let done = match args["do"].as_str().unwrap_or_default() {
            "open" => tab.go(word("url")?).await,
            "read" => tab.read(args["from"].as_u64().unwrap_or(0) as usize).await,
            "click" => tab.click(word("name")?).await,
            "write" => tab.write(word("name")?, args["text"].as_str().unwrap_or_default(), args["enter"] == true).await,
            "choose" => tab.choose(word("name")?, word("text")?).await,
            "key" => tab.press(word("text")?).await,
            "scroll" => tab.scroll(args["text"].as_str().unwrap_or("down")).await,
            "back" => tab.back().await,
            "wait" => tab.wait_for(word("text")?, Duration::from_secs(15)).await,
            "errors" => { let errors = tab.errors(); return Ok((if errors.is_empty() { "No errors since you last asked.".into() } else { errors.join("\n") }, vec![])) }
            "picture" => {
                use base64::Engine;
                let bytes = tab.picture().await.map_err(|why| why.to_string())?;
                return Ok(("The page as it looks now.".into(), vec![Image { mime: "image/png".into(), data: base64::engine::general_purpose::STANDARD.encode(bytes) }]));
            }
            other => return Err(format!("There is no `{other}`. Use open, read, click, write, choose, key, scroll, back, wait, errors or picture.")),
        };
        done.map(|text| (text, vec![])).map_err(|why| why.to_string())
    }
}
