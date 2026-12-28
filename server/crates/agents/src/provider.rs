//! The person's own endpoint, for the agents of others: a key and an address that Harnex passes on
//! to each in the words that agent understands. Nobody has to set up the same thing in five programs.

use serde::{Deserialize, Serialize};

/// The language a provider speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    /// Anthropic's Messages.
    Anthropic,
    /// OpenAI's Chat Completions, which most others speak too.
    Chat,
    /// OpenAI's Responses.
    Responses,
    /// Google's Gemini.
    Google,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Door {
    pub format: Format,
    pub url: String,
}

/// An endpoint from the settings. Its key goes to the program in a variable, never in a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Provider {
    pub id: String,
    pub name: String,
    pub doors: Vec<Door>,
    pub model: String,
    pub key: String,
}

impl Provider {
    /// The best way in for somebody who understands these.
    pub fn door(&self, takes: &[Format]) -> Option<&Door> {
        takes.iter().find_map(|format| self.doors.iter().find(|door| door.format == *format))
    }

    /// Local ones want a key too, but do not look at it.
    pub fn key(&self) -> &str {
        if self.key.is_empty() { "none" } else { &self.key }
    }
}
