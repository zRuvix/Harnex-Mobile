//! Makes room when a conversation gets longer than a model can read.
//!
//! The whole conversation becomes one summary, written by the same model while it still knows
//! everything. The new conversation starts with that and nothing else. Keeping a few old messages
//! beside it sounds safer, but costs more and helps less.

use crate::{chat::Entry, turn::Worker};
use harnex_models::{Error, Message, Part, Role};

const ASK: &str = r#"[Harnex] The conversation is nearly as long as you can read. Write down everything that is needed to go on without it. Whoever continues has only this text and the files. Use no tools now. Write under these headings, and leave out those that are empty:

## What the person wants
Every request and wish, in their words where the words matter, also what they corrected.
## What is done
What was changed, in which files, and how it was checked.
## Where it stands
What you were doing just now, exactly, and what the next step is.
## What is open
Tasks, errors and questions that are left.
## What to know
Decisions and why, commands that work, what did not work, names and places in the code that matter.

Be exact with paths, names, commands and error texts. Do not repeat file contents that can be read again. Never write down passwords or keys."#;

impl Worker {
    /// Whether it is time. The last answer said how much is in there, the rest is estimated.
    pub(crate) fn is_full(&self, added: u64) -> bool {
        let fits = self.model.context;
        let answer = self.model.output.min(32_000).min(fits / 4);
        self.filled.load(std::sync::atomic::Ordering::Relaxed) + added + answer > fits * 92 / 100
    }

    pub(crate) async fn compact(&self) -> Result<(), Error> {
        self.chat.tell(|chat| if self.under.is_none() { chat.now = "Making room in its memory".into() });
        let mut messages = self.talk.messages();
        messages.push(Message::user(ASK));
        // The same system text and tools as always: then nearly all of this comes from the cache.
        let summary = match self.quietly(&self.system, &self.specs, &messages).await {
            Ok(text) if text.len() > 200 => text,
            Err(Error::Stopped) => return Err(Error::Stopped),
            // It does not fit any more, or the model used a tool after all. Then a shorter form of it is summed up.
            _ => {
                let short = shorten(&self.talk.messages(), self.model.context * 2);
                self.quietly("You sum up conversations between a person and a coding agent.", &[], &[Message::user(format!("{short}\n\n{ASK}"))]).await?
            }
        };
        let mut again = vec![];
        if self.under.is_none() {
            // The project may look different by now, so this is written anew.
            again.push(self.hub.first_words(&self.chat));
        }
        again.push(format!("[Harnex] This continues an earlier conversation. Here is what happened so far:\n\n{summary}\n\nGo on from where it stands. Read files again before you change them."));
        self.talk.replace(vec![Entry { item: None, message: Message { role: Role::User, parts: again.into_iter().map(|text| Part::Text { text }).collect() } }]);
        self.chat.seen.lock().unwrap().clear();
        self.filled.store(0, std::sync::atomic::Ordering::Relaxed);
        if self.under.is_none() {
            self.chat.freeze(None);
            self.chat.note("The conversation got long, so everything up to here was summed up.", false);
            self.chat.tell(|chat| chat.filled = 0);
        }
        Ok(())
    }
}

/// The conversation as text, with long results cut, and the middle left out if it is still too much.
fn shorten(messages: &[Message], most: u64) -> String {
    let mut out = String::new();
    for message in messages {
        for part in &message.parts {
            match part {
                Part::Text { text } => out.push_str(&format!("\n{}: {}\n", if message.role == Role::User { "PERSON" } else { "AGENT" }, harnex_tools::both_ends(text, 6000))),
                Part::Call { name, args, .. } => out.push_str(&format!("\nAGENT uses {name}: {}\n", harnex_tools::both_ends(&args.to_string(), 1200))),
                Part::Result { text, .. } => out.push_str(&format!("RESULT: {}\n", harnex_tools::both_ends(text, 1200))),
                _ => {}
            }
        }
    }
    harnex_tools::both_ends(&out, most as usize)
}
