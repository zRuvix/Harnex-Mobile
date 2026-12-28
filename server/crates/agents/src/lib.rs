//! The coding agents of others, each under its own name.
//!
//! Harnex speaks one language with all of them: the Agent Client Protocol, JSON-RPC over the
//! program's own input and output. Claude Code, Codex, Grok Build, OpenCode, Copilot and many more
//! understand it, two through a small adapter. Pi has a language of its own, which `pi.rs`
//! translates. Nothing else in Harnex knows which one it talks to.
//!
//! Each runs as its makers published it. Signing in happens in the program itself, never here.

mod catalog;
mod launch;
mod look;
mod peer;
mod pi;
mod provider;
mod session;
mod toolbox;

pub use catalog::{AGENTS, Agent, Get, Helpers, Kind, Knob, agent};
pub use launch::{Launch, Setup, Use, around, launch, split};
pub use provider::{Door, Format, Provider};
pub use peer::limit;
pub use look::{Account, Limit, Seen, SeenState, account, check, newest_at, plan, version, when};
pub use session::{Block, Diff, Helper, HelperState, Incoming, Link, McpServer, Opened, Opt, Pick, Picture, Step, Tool, ToolState, Turn, Want};
pub use toolbox::{ADAPTERS, Tools};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0} is not on this server")]
    Missing(String),
    #[error("It did not start: {0}")]
    Start(#[from] std::io::Error),
    #[error("Sign in to it first")]
    SignIn,
    /// The plan or the key has nothing left for now. `until` is in milliseconds, when it said so.
    #[error("{why}")]
    Limit { why: String, until: Option<u64> },
    #[error("{0}")]
    Said(String),
    #[error("It stopped. {0}")]
    Gone(String),
    #[error("It did not answer in time")]
    Slow,
}
pub type Result<T> = std::result::Result<T, Error>;
