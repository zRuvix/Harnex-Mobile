//! Harnex's own agent.
//!
//! A [`Hub`] holds everything: settings, projects and chats. Each [`Chat`] is one agent with a
//! conversation of its own. When it has something to do, `turn` runs its loop: ask the model, do
//! what it wants with `tools`, tell it what came out, until it is through. `allow` decides what may
//! happen without asking. `Changes` can undo all of it.

mod allow;
mod asking;
mod browse;
mod changes;
mod chat;
mod compact;
mod config;
mod crew;
mod given;
mod hub;
mod item;
mod later;
mod mcp;
mod outside;
mod parts;
mod prompt;
mod skills;
pub mod store;
mod tools;
mod turn;
mod usage;

pub use browse::View;
pub use harnex_browser::{Frame, Input, Size};
pub use changes::{Changes, difference};
pub use chat::{Answer, Chat};
pub use config::{Alerts, Config, Hired, McpServer, Mode, Pick, Project, Secrets, Shared, Way};
pub use crew::{Job, Plan};
pub use later::{Every, Queue, Schedule};
pub use given::{Given, Put};
pub use hub::{Hub, NewChat};
pub use item::{About, Event, Item, Mood, News, What};
pub use mcp::McpState;
pub use parts::{Changed, Part};
pub use skills::Skill;
pub use usage::{Day, Used};
