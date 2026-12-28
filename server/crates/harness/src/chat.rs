//! One agent and everything that was said.

use crate::{
    changes::Changes,
    item::{About, Event, Item, Mood, State, What},
    store,
};
use anyhow::Result;
use harnex_models::{Message, Part, Role, ToolSpec};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tokio::sync::{broadcast, oneshot};
use tokio_util::sync::CancellationToken;

/// What the person says to a question.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "say", rename_all = "snake_case")]
pub enum Answer {
    Yes,
    Always,
    No { #[serde(default)] text: String },
    Text { text: String },
}

/// A message as it is kept, with the item on the phone that it came from.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Entry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    pub message: Message,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Line {
    /// Everything before does not count any more.
    New { again: Vec<Entry> },
    One(Entry),
}

/// What the model reads. It is only ever added to, so that the endpoint's cache stays warm.
#[derive(Default)]
pub(crate) struct Talk {
    list: Mutex<Vec<Entry>>,
    file: Option<PathBuf>,
}

impl Talk {
    fn open(file: PathBuf) -> Self {
        let mut list = vec![];
        for line in store::lines::<Line>(&file) {
            match line {
                Line::New { again } => list = again,
                Line::One(entry) => list.push(entry),
            }
        }
        Self { list: list.into(), file: Some(file) }
    }

    pub fn add(&self, item: Option<String>, message: Message) {
        let entry = Entry { item, message };
        if let Some(file) = &self.file && let Err(why) = store::add(file, &entry) {
            tracing::error!("The conversation could not be saved: {why}");
        }
        self.list.lock().unwrap().push(entry);
    }

    pub fn replace(&self, again: Vec<Entry>) {
        if let Some(file) = &self.file && let Err(why) = store::add(file, &Line::New { again: again.clone() }) {
            tracing::error!("The conversation could not be saved: {why}");
        }
        *self.list.lock().unwrap() = again;
    }

    pub fn messages(&self) -> Vec<Message> {
        self.list.lock().unwrap().iter().map(|entry| entry.message.clone()).collect()
    }

    pub fn entries(&self) -> Vec<Entry> {
        self.list.lock().unwrap().clone()
    }

    pub fn is_empty(&self) -> bool {
        self.list.lock().unwrap().is_empty()
    }

    /// After a stop or a restart there can be calls nobody answered. An endpoint would not accept that.
    pub fn settle(&self, why: &str) {
        let missing: Vec<Part> = {
            let list = self.list.lock().unwrap();
            let Some(last) = list.last().filter(|entry| entry.message.role == Role::Assistant) else { return };
            last.message.parts.iter().filter_map(|part| if let Part::Call { id, name, .. } = part { Some(Part::Result { id: id.clone(), name: name.clone(), text: why.into(), images: vec![], error: true }) } else { None }).collect()
        };
        if !missing.is_empty() {
            self.add(None, Message { role: Role::User, parts: missing });
        }
    }
}

/// The part of a request that must stay the same for the whole conversation.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Frozen {
    pub system: String,
    pub tools: Vec<ToolSpec>,
}

pub(crate) struct Waiting {
    pub item: String,
    pub parts: Vec<Part>,
}

pub struct Chat {
    pub id: String,
    /// The folder it works in: the project, its copy, or one of its own.
    root: Mutex<PathBuf>,
    pub(crate) dir: PathBuf,
    about: Mutex<About>,
    items: Mutex<Vec<Item>>,
    pub(crate) talk: Arc<Talk>,
    pub(crate) frozen: Mutex<Option<Frozen>>,
    pub(crate) waiting: Mutex<Vec<Waiting>>,
    /// What an agent could not take in because it did not start. It gets it when it goes on.
    pub(crate) unheard: Mutex<Vec<Waiting>>,
    pub(crate) running: Mutex<Option<CancellationToken>>,
    pub(crate) asks: Mutex<HashMap<String, oneshot::Sender<Answer>>>,
    /// Files it knows, with the fingerprint of what it read.
    pub(crate) seen: Mutex<HashMap<PathBuf, u64>>,
    /// Where its shell is.
    pub(crate) folder: Mutex<PathBuf>,
    /// What the person said "always" to, for this chat.
    pub(crate) always: Mutex<HashSet<String>>,
    changes: Mutex<Arc<Changes>>,
    /// The program of others that this chat talks to, while it runs.
    pub(crate) outside: tokio::sync::Mutex<Option<crate::outside::Running>>,
    events: broadcast::Sender<Event>,
}

impl Chat {
    pub(crate) fn new(about: About, root: PathBuf, dir: PathBuf, changes: Arc<Changes>, events: broadcast::Sender<Event>) -> Result<Self> {
        store::private_folder(&dir)?;
        let chat = Self {
            id: about.id.clone(),
            folder: root.clone().into(),
            root: root.into(),
            talk: Arc::new(Talk::open(dir.join("talk.jsonl"))),
            frozen: Mutex::new(store::load(&dir.join("frozen.json"))),
            items: Mutex::new(Self::read_items(&dir.join("items.jsonl"))),
            about: about.into(),
            dir,
            waiting: Mutex::default(),
            unheard: Mutex::default(),
            running: Mutex::default(),
            asks: Mutex::default(),
            seen: Mutex::default(),
            always: Mutex::default(),
            changes: changes.into(),
            outside: Default::default(),
            events,
        };
        store::save(&chat.dir.join("about.json"), &*chat.about.lock().unwrap())?;
        Ok(chat)
    }

    /// The last line about an item is the one that counts. `null` means it was taken back.
    fn read_items(path: &Path) -> Vec<Item> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Kept { Gone { gone: Vec<String> }, Item(Box<Item>) }
        let mut items: Vec<Item> = vec![];
        let mut place: HashMap<String, usize> = HashMap::new();
        for line in store::lines::<Kept>(path) {
            match line {
                Kept::Gone { gone } => { items.retain(|item| !gone.contains(&item.id)); place = items.iter().enumerate().map(|(at, item)| (item.id.clone(), at)).collect() }
                Kept::Item(item) => match place.get(&item.id) {
                    Some(at) => items[*at] = *item,
                    None => { place.insert(item.id.clone(), items.len()); items.push(*item) }
                },
            }
        }
        // Whatever was going on when it ended is not going on any more.
        for item in &mut items {
            if let What::Tool(tool) = &mut item.what && matches!(tool.state, State::Running | State::Asking) {
                tool.state = State::Stopped;
                tool.asks = None;
            }
        }
        items
    }

    pub fn root(&self) -> PathBuf {
        self.root.lock().unwrap().clone()
    }

    pub(crate) fn changes(&self) -> Arc<Changes> {
        self.changes.lock().unwrap().clone()
    }

    /// It works somewhere else from now on.
    pub(crate) fn move_to(&self, root: PathBuf, changes: Arc<Changes>) {
        *self.folder.lock().unwrap() = root.clone();
        *self.root.lock().unwrap() = root;
        *self.changes.lock().unwrap() = changes;
        self.seen.lock().unwrap().clear();
        self.always.lock().unwrap().clear();
        self.freeze(None);
    }

    pub fn about(&self) -> About {
        self.about.lock().unwrap().clone()
    }

    /// Changes what is known about it, and tells everybody.
    pub(crate) fn tell(&self, change: impl FnOnce(&mut About)) {
        let about = {
            let mut about = self.about.lock().unwrap();
            let before = about.clone();
            change(&mut about);
            if *about == before {
                return;
            }
            about.rev += 1;
            about.clone()
        };
        if let Err(why) = store::save(&self.dir.join("about.json"), &about) {
            tracing::error!("The chat could not be saved: {why}");
        }
        let _ = self.events.send(Event::Chat { chat: Box::new(about) });
    }

    pub(crate) fn emit(&self, event: Event) {
        let _ = self.events.send(event);
    }

    /// Adds an item, or puts it in place of the one with the same name.
    pub(crate) fn put(&self, id: &str, under: Option<&str>, what: What) {
        self.place(id, under, what, true);
    }

    fn place(&self, id: &str, under: Option<&str>, what: What, keep: bool) {
        let rev = { let mut about = self.about.lock().unwrap(); about.rev += 1; about.rev };
        let item = {
            let mut items = self.items.lock().unwrap();
            match items.iter_mut().rev().find(|item| item.id == id) {
                Some(item) => { item.rev = rev; item.what = what; item.clone() }
                None => {
                    let item = Item { id: id.into(), rev, at: store::now(), under: under.map(str::to_string), what };
                    items.push(item.clone());
                    item
                }
            }
        };
        if keep && let Err(why) = store::add(&self.dir.join("items.jsonl"), &item) {
            tracing::error!("An item could not be saved: {why}");
        }
        self.emit(Event::Item { chat: self.id.clone(), item: Box::new(short(item)) });
    }

    /// Changes a tool that is under way.
    pub(crate) fn tool(&self, id: &str, keep: bool, change: impl FnOnce(&mut crate::item::Tool)) {
        let Some(mut item) = self.item(id) else { return };
        if let What::Tool(tool) = &mut item.what {
            change(tool);
            self.place(id, None, item.what, keep);
        }
    }

    /// More of a text while it is written. Only the end of it is kept.
    pub(crate) fn more(&self, id: &str, more: &str) {
        let mut items = self.items.lock().unwrap();
        if let Some(item) = items.iter_mut().rev().find(|item| item.id == id) {
            match &mut item.what {
                What::Text { text } | What::Thinking { text, .. } => text.push_str(more),
                What::Tool(tool) => {
                    tool.output.push_str(more);
                    if tool.output.len() > 40_000 {
                        let from = (tool.output.len() - 20_000..).find(|at| tool.output.is_char_boundary(*at)).unwrap_or(0);
                        tool.output.drain(..from);
                    }
                }
                _ => {}
            }
        }
        drop(items);
        self.emit(Event::More { chat: self.id.clone(), item: id.into(), text: more.into() });
    }

    pub(crate) fn take_back(&self, ids: Vec<String>) {
        if ids.is_empty() {
            return;
        }
        self.items.lock().unwrap().retain(|item| !ids.contains(&item.id));
        let _ = store::add(&self.dir.join("items.jsonl"), &serde_json::json!({ "gone": ids }));
        self.emit(Event::Back { chat: self.id.clone(), items: ids });
    }

    pub fn item(&self, id: &str) -> Option<Item> {
        self.items.lock().unwrap().iter().rev().find(|item| item.id == id).cloned()
    }

    /// Items that are newer than `since`. Without it: the last `most`, and whether there are older ones.
    pub fn items(&self, since: u64, before: Option<&str>, most: usize) -> (Vec<Item>, bool) {
        let items = self.items.lock().unwrap();
        if since > 0 {
            return (items.iter().filter(|item| item.rev > since).cloned().map(short).collect(), false);
        }
        let end = before.and_then(|id| items.iter().position(|item| item.id == id)).unwrap_or(items.len());
        // What helpers did comes along, but does not count.
        let mut from = end;
        let mut count = 0;
        while from > 0 && count < most {
            from -= 1;
            count += usize::from(items[from].under.is_none());
        }
        (items[from..end].iter().cloned().map(short).collect(), from > 0)
    }

    /// Everything, the oldest first.
    pub(crate) fn everything(&self) -> Vec<Item> {
        self.items.lock().unwrap().clone()
    }

    pub(crate) fn after(&self, id: &str) -> Vec<Item> {
        let items = self.items.lock().unwrap();
        items.iter().position(|item| item.id == id).map(|at| items[at..].to_vec()).unwrap_or_default()
    }

    pub(crate) fn freeze(&self, frozen: Option<Frozen>) {
        let path = self.dir.join("frozen.json");
        match &frozen {
            Some(frozen) => { let _ = store::save(&path, frozen); }
            None => { let _ = std::fs::remove_file(path); }
        }
        *self.frozen.lock().unwrap() = frozen;
    }

    pub fn is_busy(&self) -> bool {
        self.running.lock().unwrap().is_some()
    }

    pub(crate) fn note(&self, text: &str, bad: bool) {
        self.put(&store::new_id("n"), None, What::Note { text: text.into(), bad });
    }

    pub(crate) fn mood(&self, mood: Mood) {
        self.tell(|about| about.mood = mood);
    }

    pub(crate) fn forget(&self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Long outputs travel only when somebody opens them. On a phone every kilobyte counts.
fn short(mut item: Item) -> Item {
    if let What::Tool(tool) = &mut item.what {
        if tool.output.len() > 1500 {
            let from = (tool.output.len() - 1200..).find(|at| tool.output.is_char_boundary(*at)).unwrap_or(0);
            tool.output.drain(..from);
            tool.cut = true;
        }
        for change in &mut tool.changes {
            if change.lines.len() > 60 {
                change.lines.truncate(60);
                tool.cut = true;
            }
        }
    }
    item
}
