//! What the phone shows of a chat, in the order it happened.

use crate::config::{Mode, Pick};
use harnex_models::Effort;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    #[default]
    Running,
    Asking,
    Done,
    Failed,
    Denied,
    Stopped,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    /// Goes up with every change in the chat. The phone asks for what is newer than the last it saw.
    pub rev: u64,
    pub at: u64,
    /// Set when a helper did this and not the agent itself: the item of the helper.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub under: Option<String>,
    #[serde(flatten)]
    pub what: What,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum What {
    User {
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<String>,
        /// Files that were given with it, and where they are.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<crate::given::Put>,
        /// How the files were before, to be able to come back here.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<String>,
        /// The agent was busy and has not read it yet.
        #[serde(default)]
        waits: bool,
    },
    Text { text: String },
    Thinking { text: String, #[serde(default)] ms: u64 },
    Tool(Box<Tool>),
    Question(Question),
    Note { text: String, #[serde(default)] bad: bool },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tool {
    /// `read`, `edit`, `run` and so on. The phone picks the icon by it.
    pub name: String,
    pub title: String,
    pub state: State,
    pub ms: u64,
    /// The whole command, or what else is worth opening.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub detail: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub output: String,
    /// The output is longer. `chat.item` has all of it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cut: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<FileChange>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asks: Option<Asks>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub helper: Option<Helper>,
    /// Something runs there that can be looked at.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<Preview>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Preview {
    pub port: u16,
    #[serde(default)]
    pub path: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FileChange {
    pub path: String,
    pub added: usize,
    pub removed: usize,
    /// Each starts with a space, `+`, `-` or `@`.
    pub lines: Vec<String>,
}

/// It waits for a yes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Asks {
    pub id: String,
    pub why: String,
    /// What "always" would allow from now on. Without it there is no "always".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub always: Option<String>,
    /// It cannot be taken back, or it leaves the sandbox.
    #[serde(default)]
    pub grave: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Helper {
    pub kind: String,
    pub steps: u32,
    pub now: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Question {
    pub ask: String,
    pub text: String,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub several: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mood {
    #[default]
    Idle,
    Working,
    /// It waits for the person.
    Asking,
    Failed,
    /// The plan or the key has nothing left. It goes on when there is room again.
    Limited,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    #[default]
    Open,
    Now,
    Done,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub text: String,
    #[serde(default)]
    pub state: StepState,
}

/// One chat, as a list shows it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct About {
    pub id: String,
    /// Empty when it belongs to no project.
    pub project: String,
    /// Who it is with. Empty is Harnex's own agent.
    pub agent: String,
    /// What was chosen in that agent, by its own names.
    pub options: BTreeMap<String, String>,
    /// The model it uses, in the words of the agent.
    pub model: String,
    /// When it goes on by itself, in milliseconds.
    pub resume_at: Option<u64>,
    pub title: String,
    pub mood: Mood,
    pub pick: Pick,
    pub mode: Mode,
    pub effort: Effort,
    pub made: u64,
    /// When something last happened.
    pub at: u64,
    /// When it started to work on what it does now.
    pub since: u64,
    /// What it does or said last, in one line.
    pub now: String,
    pub plan: Vec<Step>,
    /// How full its memory is, and how much fits.
    pub filled: u64,
    pub fits: u64,
    pub tokens: u64,
    pub cost: f64,
    pub helpers: u32,
    /// It works in a copy of the project, on a branch of its own.
    pub copy: Option<String>,
    /// Something new since the person last looked.
    pub fresh: bool,
    pub archived: bool,
    pub rev: u64,
}

/// What everybody who listens is told.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "ev", rename_all = "snake_case")]
pub enum Event {
    Chat { chat: Box<About> },
    Gone { chat: String },
    Item { chat: String, item: Box<Item> },
    /// More of a text that is being written.
    More { chat: String, item: String, text: String },
    /// Items from this one on were taken back.
    Back { chat: String, items: Vec<String> },
    Projects,
    Config,
    /// Something about the agents of others changed.
    Agents,
    /// The queue or a schedule.
    Later,
    /// A tab of the browser went somewhere.
    Views,
    /// Worth a notification on the phone.
    News { news: News },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct News {
    pub at: u64,
    /// `done`, `asks`, `failed`, `limit` or `alert`.
    pub kind: String,
    pub chat: String,
    pub title: String,
    pub text: String,
    /// The question that waits, so that it can be answered from the notification.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ask: String,
    /// `yes` for one that can be answered with a yes or a no right there, `text` for one that wants words, `look`
    /// for one that has to be seen first.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub wants: String,
}
