//! Files from the phone that belong to a message. They arrive in pieces while the person still
//! writes, and move to where the agent works once the message is sent.

use crate::{chat::Chat, hub::{Hub, NewChat}, store};
use anyhow::{Context, Result, bail};
use harnex_models::Part;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    io::{Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

/// A file that was sent before, by the name the phone gave it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Given {
    pub id: String,
    pub name: String,
    pub size: u64,
}

/// The same file once an agent has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Put {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
}

const DAY: u64 = 86_400_000;
const FOLDER: &str = ".harnex/given";

/// Only the last part of a name, without what a file system or a shell could trip over.
fn clean(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let mut name: String = last.chars().filter(|letter| !letter.is_control()).collect::<String>().trim().trim_start_matches(['.', '-']).to_string();
    while name.len() > 160 {
        // The ending says what it is, so the start gets shorter.
        name.remove(0);
    }
    if name.is_empty() { "file".into() } else { name }
}

/// A name that is not taken yet in this folder.
fn free(folder: &Path, name: &str) -> PathBuf {
    let (start, end) = match name.rsplit_once('.') { Some((start, end)) if !start.is_empty() => (start, format!(".{end}")), _ => (name, String::new()) };
    (1..).map(|n| folder.join(if n == 1 { name.to_string() } else { format!("{start} ({n}){end}") })).find(|path| path.symlink_metadata().is_err()).unwrap()
}

impl Hub {
    fn given_file(&self, id: &str) -> Result<PathBuf> {
        if !(8..=40).contains(&id.len()) || !id.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
            bail!("That is not the name of a file");
        }
        Ok(self.data.join("given").join(id))
    }

    /// Takes a piece and says how much of the file is here now. A piece that comes twice does no
    /// harm, and after one that got lost the phone goes on from what is said here.
    pub fn give_piece(&self, id: &str, from: u64, bytes: &[u8]) -> Result<u64> {
        let path = self.given_file(id)?;
        let mut file = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(&path)?;
        let there = file.metadata()?.len();
        if from > there {
            return Ok(there);
        }
        file.seek(SeekFrom::Start(from))?;
        file.write_all(bytes)?;
        file.set_len(from + bytes.len() as u64)?;
        Ok(from + bytes.len() as u64)
    }

    pub fn give_drop(&self, id: &str) -> Result<()> {
        if !self.given_for_later().contains(id) {
            let _ = std::fs::remove_file(self.given_file(id)?);
        }
        Ok(())
    }

    /// Whether all of them are here, before anything is begun with them.
    pub(crate) fn have_all(&self, files: &[Given]) -> Result<()> {
        for file in files {
            let there = std::fs::metadata(self.given_file(&file.id)?).map(|about| about.len()).ok();
            if there != Some(file.size) {
                bail!("{} is not on the server any more. Add it again", clean(&file.name));
            }
        }
        Ok(())
    }

    /// What tasks that did not start yet, or start again and again, still need.
    fn given_for_later(&self) -> HashSet<String> {
        let ids = |new: &NewChat| new.files.iter().map(|file| file.id.clone()).collect::<Vec<_>>();
        self.queue().jobs.iter().flat_map(|job| ids(&job.new)).chain(self.schedules().iter().flat_map(|one| ids(&one.new))).collect()
    }

    /// Puts them into the folder the agent works in, where every agent may read. Git does not see them.
    pub(crate) fn take_given(&self, chat: &Chat, files: &[Given]) -> Result<Vec<Put>> {
        self.have_all(files)?;
        if files.is_empty() {
            return Ok(vec![]);
        }
        let top = chat.root().join(FOLDER);
        let folder = top.join(&chat.id);
        std::fs::create_dir_all(&folder).with_context(|| format!("{} cannot be made", folder.display()))?;
        if !top.join(".gitignore").exists() {
            std::fs::write(top.join(".gitignore"), "# Files that were given to agents from the phone\n*\n")?;
        }
        let later = self.given_for_later();
        let mut out = vec![];
        for file in files {
            let name = clean(&file.name);
            let (from, to) = (self.given_file(&file.id)?, free(&folder, &name));
            // A task that starts again needs it again, unchanged.
            if later.contains(&file.id) || std::fs::rename(&from, &to).is_err() {
                std::fs::copy(&from, &to).with_context(|| format!("{name} could not be put into the project"))?;
                if !later.contains(&file.id) {
                    let _ = std::fs::remove_file(&from);
                }
            }
            out.push(Put { name, path: to, size: file.size });
        }
        Ok(out)
    }

    /// What was sent and then never used, like a message that was not finished.
    pub(crate) fn tidy_given(&self) {
        let later = self.given_for_later();
        for entry in std::fs::read_dir(self.data.join("given")).into_iter().flatten().flatten() {
            let old = entry.metadata().and_then(|about| about.modified()).ok().and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok()).is_some_and(|at| at.as_millis() as u64 + 3 * DAY < store::now());
            if old && !later.contains(entry.file_name().to_string_lossy().as_ref()) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    /// Goes with the chat it was given to.
    pub(crate) fn forget_given(&self, chat: &Chat) {
        let _ = std::fs::remove_dir_all(chat.root().join(FOLDER).join(&chat.id));
    }
}

/// How an agent hears of them. Every agent can open a file by its path.
pub(crate) fn told(files: &[Put]) -> Option<Part> {
    if files.is_empty() {
        return None;
    }
    let list: Vec<String> = files.iter().map(|file| format!("- {} ({} bytes)", file.path.display(), file.size)).collect();
    Some(Part::Text { text: format!("[Harnex] The person attached {} from their phone:\n{}\nOpen what you need by its path. Git does not see this folder, so copy a file to its place when it should become part of the project.", if files.len() == 1 { "this file" } else { "these files" }, list.join("\n")) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_made_safe() {
        assert_eq!(clean("../../etc/passwd"), "passwd");
        assert_eq!(clean("C:\\a\\Fire character.glb"), "Fire character.glb");
        assert_eq!(clean(".bashrc"), "bashrc");
        assert_eq!(clean("--help"), "help");
        assert_eq!(clean("a\nb.txt"), "ab.txt");
        assert_eq!(clean(".."), "file");
        assert!(clean(&format!("{}.blend", "ä".repeat(200))).ends_with(".blend"));
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("a.txt"), "").unwrap();
        assert_eq!(free(root.path(), "a.txt"), root.path().join("a (2).txt"));
        assert_eq!(free(root.path(), "b"), root.path().join("b"));
    }
}
