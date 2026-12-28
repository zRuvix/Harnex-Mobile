//! What the person set.

use harnex_agents::Setup;
use harnex_models::{Effort, Endpoint};
use harnex_tools::web::Searcher;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf};

/// How much an agent may do without asking.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Looks around and makes a plan. Changes nothing.
    Plan,
    /// Asks before every change and every command that does more than look.
    Ask,
    /// Works freely inside the project, in a sandbox. Asks before anything beyond it.
    #[default]
    Auto,
    /// Does everything without asking, outside the sandbox.
    Full,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pick {
    pub endpoint: String,
    pub model: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct McpServer {
    pub name: String,
    #[serde(default = "yes")]
    pub on: bool,
    /// A command to start, or
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// an address to ask.
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
}
fn yes() -> bool {
    true
}

/// What an agent of others works with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    /// The account it is signed in to by itself.
    #[default]
    Account,
    /// A key for its own service.
    Key,
    /// One of the person's endpoints.
    Endpoint,
}

/// What the person set for one agent of others.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hired {
    /// Nothing starts it until that changes.
    pub off: bool,
    pub way: Way,
    pub endpoint: Pick,
    #[serde(flatten)]
    pub setup: Setup,
}

/// What all agents get, whoever made them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shared {
    pub rules: bool,
    pub skills: bool,
    pub mcp: bool,
}
impl Default for Shared {
    fn default() -> Self {
        Self { rules: true, skills: true, mcp: true }
    }
}

/// When the server itself says something.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alerts {
    pub on: bool,
    /// In percent. 0 is never.
    pub disk: u8,
    pub memory: u8,
    /// Programs that ended by themselves with an error.
    pub crashes: bool,
    /// And starts those again that an agent or the person keeps running here.
    pub restart: bool,
    /// Services of the system that are started again when they fail.
    pub services: Vec<String>,
}
impl Default for Alerts {
    fn default() -> Self {
        Self { on: true, disk: 90, memory: 92, crashes: true, restart: true, services: vec![] }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// What this server is called on the phone.
    pub name: String,
    pub endpoints: Vec<Endpoint>,
    pub pick: Pick,
    /// For short looks around and titles. The usual model when there is none.
    pub small: Option<Pick>,
    pub mode: Mode,
    pub effort: Effort,
    /// What every agent should know, whatever it works on.
    pub about: String,
    pub search: Searcher,
    pub search_url: String,
    pub mcp: Vec<McpServer>,
    /// Tokens a day, all agents together. 0 is no limit.
    pub most_tokens: u64,
    /// Where projects are kept.
    pub projects: PathBuf,
    /// Who a new chat is with. Empty is Harnex's own agent.
    pub agent: String,
    pub agents: BTreeMap<String, Hired>,
    pub shared: Shared,
    pub alerts: Alerts,
    /// Goes on by itself when a plan has room again.
    pub go_on: bool,
    /// How many tasks of the queue run at the same time.
    pub at_once: u8,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            name: String::new(), endpoints: vec![], pick: Pick::default(), small: None, mode: Mode::default(), effort: Effort::default(), about: String::new(), search: Searcher::default(), search_url: String::new(), mcp: vec![],
            most_tokens: 0, projects: PathBuf::new(), agent: String::new(), agents: BTreeMap::new(), shared: Shared::default(), alerts: Alerts::default(), go_on: true, at_once: 1,
        }
    }
}

/// Kept in a file of its own. The phone can set these, and never gets them back.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Secrets {
    /// By the id of the endpoint.
    pub keys: BTreeMap<String, String>,
    pub search: String,
    pub github: String,
    /// By the id of the agent.
    pub agents: BTreeMap<String, String>,
}

/// One folder the person works on.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub folder: PathBuf,
    pub made: u64,
    /// What agents should know here, besides AGENTS.md.
    pub about: String,
    /// Runs after an agent changed something, before it may say that it is done.
    pub check: String,
    /// Commands the person allowed for good.
    pub allowed: Vec<String>,
    pub no_internet: bool,
}
