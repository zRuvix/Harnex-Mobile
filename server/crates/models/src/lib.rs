//! One way to talk to every model.
//!
//! The harness keeps a conversation as plain [`Message`]s. This crate turns them into what an
//! endpoint expects, reads the answer while it streams, and gives it back in the same shape.
//! Three kinds of endpoint are known: OpenAI chat completions (which nearly every provider and
//! every local server speaks), OpenAI responses, and Anthropic messages.
//!
//! A conversation is only ever added to. That keeps the provider's prompt cache warm, and it is
//! what lets a model read its own earlier reasoning again.

mod anthropic;
mod client;
mod json;
mod known;
mod openai;
mod responses;
mod sse;

pub use client::{Client, Tried};
pub use known::fill_in;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, time::Duration};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Openai,
    Responses,
    Anthropic,
}

/// Where models are, and which ones the person uses there. The key is kept apart from this.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Endpoint {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub kind: Kind,
    pub url: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub models: Vec<Model>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Model {
    pub id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// How many tokens fit in, answer included.
    #[serde(default)]
    pub context: u64,
    /// The longest answer to ask for.
    #[serde(default)]
    pub output: u64,
    #[serde(default)]
    pub vision: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<Price>,
}

/// US dollars for a million tokens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Price {
    pub input: f64,
    pub output: f64,
    #[serde(default)]
    pub cached: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    User,
    Assistant,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub parts: Vec<Part>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Image {
    pub mime: String,
    /// Base64.
    pub data: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Part {
    Text { text: String },
    Image(Image),
    /// What the model thought. `raw` is what the endpoint wants back, unchanged.
    Thinking {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        raw: Option<Value>,
    },
    Call {
        id: String,
        name: String,
        args: Value,
        /// Set when the model wrote something that is not JSON. It is told so instead of guessing.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bad: Option<String>,
    },
    Result {
        id: String,
        name: String,
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<Image>,
        #[serde(default)]
        error: bool,
    },
}

impl Message {
    pub fn user(text: impl Into<String>) -> Self {
        Self { role: Role::User, parts: vec![Part::Text { text: text.into() }] }
    }

    pub fn text(&self) -> String {
        self.parts.iter().filter_map(|part| if let Part::Text { text } = part { Some(text.as_str()) } else { None }).collect::<Vec<_>>().join("\n")
    }

    /// A careful guess at how many tokens this is. Endpoints say how many it really was afterwards.
    pub fn weight(&self) -> u64 {
        self.parts
            .iter()
            .map(|part| match part {
                Part::Text { text } => weigh(text),
                Part::Thinking { text, raw } => weigh(text).max(raw.as_ref().map_or(0, |raw| raw.to_string().len() as u64 / 6)),
                Part::Image(_) => 1600,
                Part::Call { name, args, .. } => weigh(name) + weigh(&args.to_string()) + 8,
                Part::Result { text, images, .. } => weigh(text) + images.len() as u64 * 1600 + 8,
            })
            .sum::<u64>()
            + 4
    }
}

/// Code runs at about 3.5 characters a token, other scripts at less.
pub fn weigh(text: &str) -> u64 {
    let wide = text.chars().filter(|c| !c.is_ascii()).count() as u64;
    let plain = text.len() as u64 - text.chars().filter(|c| !c.is_ascii()).map(|c| c.len_utf8() as u64).sum::<u64>();
    plain * 2 / 7 + wide
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub schema: Value,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effort {
    /// Whatever the model does by itself.
    #[default]
    Auto,
    Low,
    Medium,
    High,
    Max,
}

pub struct Request<'a> {
    pub endpoint: &'a Endpoint,
    pub key: &'a str,
    pub model: &'a Model,
    pub system: &'a str,
    pub tools: &'a [ToolSpec],
    pub messages: &'a [Message],
    pub effort: Effort,
    /// The same for the whole conversation. Some providers use it to find their cache again.
    pub session: &'a str,
}

/// What comes in while the model answers.
#[derive(Clone, Debug, PartialEq)]
pub enum Delta {
    Text(String),
    Thinking(String),
    /// It started to write a call. `size` grows while it does.
    Call { name: String, size: usize },
    /// The answer broke off and is asked for again: forget what came in so far.
    Again { why: String, wait: Duration, attempt: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    End,
    Calls,
    /// The answer was cut because it got too long.
    Length,
    Refused,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    /// Read fresh.
    pub input: u64,
    /// Read from the provider's cache.
    pub cached: u64,
    /// Written to it.
    pub written: u64,
    pub output: u64,
}

impl Usage {
    pub fn total(&self) -> u64 {
        self.input + self.cached + self.written + self.output
    }
    pub fn add(&mut self, more: Usage) {
        self.input += more.input;
        self.cached += more.cached;
        self.written += more.written;
        self.output += more.output;
    }
    pub fn cost(&self, price: Price) -> f64 {
        ((self.input as f64 + self.written as f64 * 1.25) * price.input + self.cached as f64 * price.cached + self.output as f64 * price.output) / 1e6
    }
}

#[derive(Clone, Debug)]
pub struct Reply {
    pub parts: Vec<Part>,
    pub stop: Stop,
    pub usage: Usage,
}

#[derive(Clone, Debug, thiserror::Error)]
pub enum Error {
    #[error("The endpoint does not accept the key: {0}")]
    Key(String),
    #[error("The conversation is too long for this model")]
    TooLong,
    #[error("The endpoint is busy: {why}")]
    Busy { why: String, after: Option<Duration> },
    #[error("The endpoint cannot be reached: {0}")]
    Net(String),
    #[error("{0}")]
    Refused(String),
    #[error("Stopped")]
    Stopped,
}

impl Error {
    pub fn passes(&self) -> bool {
        matches!(self, Error::Busy { .. } | Error::Net(_))
    }
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn new_id(start: &str) -> String {
    let mut bytes = [0u8; 9];
    let _ = getrandom::fill(&mut bytes);
    format!("{start}_{}", bytes.iter().map(|byte| format!("{byte:02x}")).collect::<String>())
}

#[cfg(test)]
mod tests;
