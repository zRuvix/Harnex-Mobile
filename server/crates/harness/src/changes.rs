//! What was changed in a folder, and the way back.
//!
//! Harnex takes pictures of a project's files with git, but into a store of its own beside its other
//! data. The project's own `.git` is never touched by this: no commits, no branches, no surprises.
//! It works the same for folders that do not use git at all.
//!
//! Two things come out of it. *Changes* are everything since the person last said "keep", file by
//! file and part by part. *Coming back* puts the files to how they were before any message.

pub use crate::parts::Changed;
use crate::parts::{apply, read_diff};
use anyhow::{Result, anyhow, bail};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    ffi::OsStr,
    path::{Path, PathBuf},
    process::Stdio,
};
use tokio::{io::AsyncWriteExt, process::Command};

const LEFT_OUT: &str = ".git\nnode_modules\ntarget\n.venv\nvenv\n__pycache__\n.next\n.nuxt\n.gradle\n.DS_Store\n.cache\n*.pyc\n";
const KEPT: &str = "refs/harnex/kept";

pub struct Changes {
    folder: PathBuf,
    git: PathBuf,
    turn: tokio::sync::Mutex<()>,
}

impl Changes {
    /// `data` is where Harnex keeps these stores.
    pub fn new(folder: &Path, data: &Path) -> Self {
        let name: String = Sha256::digest(folder.as_os_str().as_encoded_bytes())[..10].iter().map(|byte| format!("{byte:02x}")).collect();
        Self { folder: folder.into(), git: data.join(format!("{name}.git")), turn: tokio::sync::Mutex::default() }
    }

    fn command(&self) -> Command {
        let mut command = Command::new("git");
        for setting in ["core.autocrlf=false", "core.hooksPath=/dev/null", "core.quotePath=false", "commit.gpgSign=false", "gc.auto=0", "user.name=Harnex", "user.email=harnex@localhost", "core.fsmonitor=false", "core.untrackedCache=true", "core.compression=1", "advice.addEmbeddedRepo=false"] {
            command.args(["-c", setting]);
        }
        for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
            command.env_remove(name);
        }
        command
    }

    async fn git<S: AsRef<OsStr>>(&self, args: impl IntoIterator<Item = S>) -> Result<Vec<u8>> {
        run(self.command().arg("--git-dir").arg(&self.git).args(args), None).await
    }

    async fn word<S: AsRef<OsStr>>(&self, args: impl IntoIterator<Item = S>) -> Result<String> {
        Ok(String::from_utf8_lossy(&self.git(args).await?).trim().into())
    }

    async fn ready(&self) -> Result<()> {
        if !self.git.join("HEAD").exists() {
            run(Command::new("git").args(["init", "--quiet", "--bare"]).arg(&self.git), None).await?;
            std::fs::create_dir_all(self.git.join("info"))?;
            std::fs::write(self.git.join("info/exclude"), LEFT_OUT)?;
        }
        Ok(())
    }

    /// How the folder looks right now. Quick when little has changed since the last time.
    async fn picture(&self) -> Result<String> {
        self.ready().await?;
        let mut add = self.command();
        add.arg("--git-dir").arg(&self.git).arg("--work-tree").arg(&self.folder).current_dir(&self.folder);
        run(add.args(["add", "--all", "--ignore-errors", "."]), None).await.or_else(|why| if why.to_string().contains("adding files failed") || why.to_string().contains("ermission") { Ok(vec![]) } else { Err(why) })?;
        let tree = self.word(["write-tree"]).await?;
        self.commit(&tree).await
    }

    async fn commit(&self, tree: &str) -> Result<String> {
        self.word(["commit-tree", tree, "-m", "How it was"]).await
    }

    /// Remembers how everything is, and gives that a name.
    pub async fn mark(&self) -> Result<String> {
        let _turn = self.turn.lock().await;
        let now = self.picture().await?;
        self.git(["update-ref", &format!("refs/harnex/marks/{now}"), &now]).await?;
        if self.kept().await.is_none() {
            self.git(["update-ref", KEPT, &now]).await?;
        }
        Ok(now)
    }

    async fn kept(&self) -> Option<String> {
        self.word(["rev-parse", "--verify", "--quiet", KEPT]).await.ok().filter(|name| !name.is_empty())
    }

    async fn between(&self, from: &str, to: &str) -> Result<Vec<Changed>> {
        let text = self.git(["diff", "--no-color", "--no-ext-diff", "--no-textconv", "--no-renames", "--unified=3", from, to, "--"]).await?;
        Ok(read_diff(&String::from_utf8_lossy(&text)))
    }

    /// Everything that is different from what the person last kept.
    pub async fn list(&self) -> Result<Vec<Changed>> {
        let _turn = self.turn.lock().await;
        let now = self.picture().await?;
        match self.kept().await {
            Some(kept) => self.between(&kept, &now).await,
            None => { self.git(["update-ref", KEPT, &now]).await?; Ok(vec![]) }
        }
    }

    async fn content(&self, state: &str, path: &str) -> Option<Vec<u8>> {
        self.git(["cat-file", "blob", &format!("{state}:{path}")]).await.ok()
    }

    /// The person is fine with these files as they are now. Without names: with all of them.
    pub async fn keep(&self, paths: Option<&[String]>) -> Result<()> {
        let _turn = self.turn.lock().await;
        let now = self.picture().await?;
        let Some(paths) = paths else { self.git(["update-ref", KEPT, &now]).await?; return Ok(()) };
        let kept = self.kept().await.unwrap_or_else(|| now.clone());
        // The kept state with only these files taken from now.
        let index = self.git.join("keep.index");
        let _ = std::fs::remove_file(&index);
        let with = |args: Vec<String>, input: Option<Vec<u8>>| { let mut command = self.command(); command.arg("--git-dir").arg(&self.git).env("GIT_INDEX_FILE", &index).args(args); async move { run(&mut command, input.as_deref()).await } };
        with(vec!["read-tree".into(), kept], None).await?;
        for path in paths {
            let entry = self.word(["ls-tree", &now, "--", path]).await?;
            let line = match entry.split_once('\t') {
                Some((about, _)) => { let mut about = about.split(' '); let (mode, _, hash) = (about.next().unwrap_or("100644"), about.next(), about.next().unwrap_or_default()); format!("{mode} {hash}\t{path}\n") }
                None => format!("0 {}\t{path}\n", "0".repeat(40)),
            };
            with(vec!["update-index".into(), "--index-info".into()], Some(line.into_bytes())).await?;
        }
        let tree = String::from_utf8_lossy(&with(vec!["write-tree".into()], None).await?).trim().to_string();
        let new = self.commit(&tree).await?;
        self.git(["update-ref", KEPT, &new]).await?;
        Ok(())
    }

    /// Takes changes out of the files again: the parts with these names, or everything in files with these.
    pub async fn undo(&self, names: &[String]) -> Result<Vec<String>> {
        let _turn = self.turn.lock().await;
        let now = self.picture().await?;
        let Some(kept) = self.kept().await else { return Ok(vec![]) };
        let names: HashSet<String> = names.iter().cloned().collect();
        let mut touched = vec![];
        for file in self.between(&kept, &now).await? {
            let whole = names.contains(&file.path);
            let undone: HashSet<String> = file.parts.iter().filter(|part| whole || names.contains(&part.id)).map(|part| part.id.clone()).collect();
            if undone.is_empty() {
                continue;
            }
            let before = self.content(&kept, &file.path).await;
            let wanted = match &before {
                Some(before) if !file.binary && undone.len() < file.parts.len() => Some(apply(before, &file.parts, &undone)),
                None if undone.len() < file.parts.len() => continue,
                before => before.clone(),
            };
            self.write(&file.path, wanted.as_deref())?;
            touched.push(file.path);
        }
        Ok(touched)
    }

    /// Puts the files back to how they were at a mark. Gives back which ones that changed.
    pub async fn back_to(&self, mark: &str) -> Result<Vec<String>> {
        if mark.len() < 40 || !mark.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            bail!("That is not a place to come back to");
        }
        let _turn = self.turn.lock().await;
        let now = self.picture().await?;
        // So that this can be undone too.
        self.git(["update-ref", &format!("refs/harnex/marks/{now}"), &now]).await?;
        let mut touched = vec![];
        for file in self.between(&now, mark).await? {
            let wanted = self.content(mark, &file.path).await;
            self.write(&file.path, wanted.as_deref())?;
            touched.push(file.path);
        }
        Ok(touched)
    }

    /// Puts what was changed here into another folder. Files that were changed there too are merged.
    /// Either all of it gets in, or nothing.
    pub async fn bring_into(&self, other: &Changes) -> Result<Vec<String>> {
        let _turn = self.turn.lock().await;
        let _other = other.turn.lock().await;
        let now = self.picture().await?;
        let Some(kept) = self.kept().await else { return Ok(vec![]) };
        let mut writes = vec![];
        for file in self.between(&kept, &now).await? {
            let (before, wanted) = (self.content(&kept, &file.path).await, self.content(&now, &file.path).await);
            let there = std::fs::read(other.place(&file.path)?).ok();
            if there == wanted {
                continue;
            }
            let merged = if there == before {
                wanted
            } else {
                match (&there, &before, &wanted) {
                    (Some(there), Some(before), Some(wanted)) if !file.binary => Some(self.merge(there, before, wanted).await?.ok_or_else(|| anyhow!("{} was changed in the project too, in the same lines. Ask the agent to bring its copy up to date first.", file.path))?),
                    _ => bail!("{} was changed in the project too. Look at it yourself first.", file.path),
                }
            };
            writes.push((file.path, merged));
        }
        for (path, content) in &writes {
            other.write(path, content.as_deref())?;
        }
        self.git(["update-ref", KEPT, &now]).await?;
        Ok(writes.into_iter().map(|(path, _)| path).collect())
    }

    async fn merge(&self, there: &[u8], before: &[u8], wanted: &[u8]) -> Result<Option<Vec<u8>>> {
        let folder = self.git.join("merge");
        std::fs::create_dir_all(&folder)?;
        let paths = [("there", there), ("before", before), ("wanted", wanted)].map(|(name, bytes)| (folder.join(name), bytes));
        for (path, bytes) in &paths {
            std::fs::write(path, bytes)?;
        }
        let out = self.command().args(["merge-file", "-p", "--quiet"]).args(paths.iter().map(|(path, _)| path)).stdin(Stdio::null()).output().await?;
        Ok(out.status.success().then_some(out.stdout))
    }

    fn place(&self, path: &str) -> Result<PathBuf> {
        let place = harnex_tools::place(&self.folder, path);
        if Path::new(path).is_absolute() || path.split('/').any(|part| part.eq_ignore_ascii_case(".git") || part == "..") || !(place.is_symlink() || harnex_tools::is_inside(&self.folder, &place)) {
            bail!("{path} is not a place in this project");
        }
        Ok(place)
    }

    fn write(&self, path: &str, content: Option<&[u8]>) -> Result<()> {
        let place = self.place(path)?;
        let Some(content) = content else {
            std::fs::remove_file(&place)?;
            // A folder that is empty now was only there for it.
            let mut folder = place.parent();
            while let Some(each) = folder.filter(|each| *each != self.folder && std::fs::remove_dir(each).is_ok()) {
                folder = each.parent();
            }
            return Ok(());
        };
        if let Some(folder) = place.parent() {
            std::fs::create_dir_all(folder)?;
        }
        if place.is_symlink() {
            std::fs::remove_file(&place)?;
        }
        Ok(std::fs::write(place, content)?)
    }

    pub fn forget(&self) {
        let _ = std::fs::remove_dir_all(&self.git);
    }
}

async fn run(command: &mut Command, input: Option<&[u8]>) -> Result<Vec<u8>> {
    let mut child = command.env("GIT_TERMINAL_PROMPT", "0").stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true).spawn().map_err(|why| if why.kind() == std::io::ErrorKind::NotFound { anyhow!("Git is not installed on this server") } else { why.into() })?;
    if let (Some(input), Some(mut pipe)) = (input, child.stdin.take()) {
        pipe.write_all(input).await?;
    }
    let out = child.wait_with_output().await?;
    if out.status.success() { Ok(out.stdout) } else { bail!("{}", String::from_utf8_lossy(&out.stderr).trim().trim_start_matches("fatal: ")) }
}

/// A change to one file, for the phone.
pub fn difference(path: &str, before: &str, after: &str) -> crate::item::FileChange {
    let diff = similar::TextDiff::from_lines(before, after);
    let mut out = crate::item::FileChange { path: path.into(), ..Default::default() };
    for part in diff.unified_diff().context_radius(3).iter_hunks() {
        if out.lines.len() < 600 {
            out.lines.push(part.header().to_string().trim_end().into());
        }
        for change in part.iter_changes() {
            let mark = match change.tag() {
                similar::ChangeTag::Delete => { out.removed += 1; '-' }
                similar::ChangeTag::Insert => { out.added += 1; '+' }
                similar::ChangeTag::Equal => ' ',
            };
            if out.lines.len() < 600 {
                out.lines.push(format!("{mark}{}", change.value().trim_end_matches(['\n', '\r']).chars().take(400).collect::<String>()));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Place { _root: tempfile::TempDir, folder: PathBuf, data: PathBuf }
    fn place() -> Place {
        let root = tempfile::tempdir().unwrap();
        let (folder, data) = (root.path().join("project"), root.path().join("data"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        Place { _root: root, folder, data }
    }

    #[tokio::test]
    async fn changes_are_kept_undone_and_taken_back() {
        let at = place();
        let write = |path: &str, text: &str| { let path = at.folder.join(path); std::fs::create_dir_all(path.parent().unwrap()).unwrap(); std::fs::write(path, text).unwrap() };
        let read = |path: &str| std::fs::read_to_string(at.folder.join(path)).ok();
        let long: String = (0..30).map(|i| format!("{i}\n")).collect();
        write("a.txt", &long);
        write("b.txt", "b\n");
        write("node_modules/x", "x");
        let changes = Changes::new(&at.folder, &at.data);
        let start = changes.mark().await.unwrap();
        assert!(changes.list().await.unwrap().is_empty());
        // Two parts in one file, a new file, and one that is gone.
        write("a.txt", &long.replace("\n3\n", "\nthree\n").replace("\n25\n", "\nmany\n"));
        write("new/c.txt", "c\n");
        std::fs::remove_file(at.folder.join("b.txt")).unwrap();
        let list = changes.list().await.unwrap();
        assert_eq!(list.iter().map(|file| (file.path.as_str(), file.how, file.parts.len())).collect::<Vec<_>>(), [("a.txt", "changed", 2), ("b.txt", "gone", 1), ("new/c.txt", "new", 1)]);
        changes.undo(&["a.txt#0".into(), "b.txt".into()]).await.unwrap();
        assert_eq!(read("a.txt").unwrap(), long.replace("\n25\n", "\nmany\n"));
        assert_eq!(read("b.txt").as_deref(), Some("b\n"));
        changes.keep(Some(&["a.txt".into()])).await.unwrap();
        assert_eq!(changes.list().await.unwrap().iter().map(|file| file.path.as_str()).collect::<Vec<_>>(), ["new/c.txt"]);
        changes.back_to(&start).await.unwrap();
        assert_eq!(read("a.txt").unwrap(), long);
        assert!(!at.folder.join("new").exists());
        changes.keep(None).await.unwrap();
        assert!(changes.list().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_copy_comes_back_into_the_project() {
        let (one, two) = (place(), place());
        for at in [&one, &two] {
            std::fs::write(at.folder.join("a"), "1\n2\n3\n4\n5\n6\n7\n").unwrap();
        }
        let (copy, project) = (Changes::new(&one.folder, &one.data), Changes::new(&two.folder, &two.data));
        copy.mark().await.unwrap();
        project.mark().await.unwrap();
        std::fs::write(one.folder.join("a"), "one\n2\n3\n4\n5\n6\n7\n").unwrap();
        std::fs::write(two.folder.join("a"), "1\n2\n3\n4\n5\n6\nseven\n").unwrap();
        assert_eq!(copy.bring_into(&project).await.unwrap(), ["a"]);
        assert_eq!(std::fs::read_to_string(two.folder.join("a")).unwrap(), "one\n2\n3\n4\n5\n6\nseven\n");
        std::fs::write(one.folder.join("a"), "ONE\n").unwrap();
        std::fs::write(two.folder.join("a"), "uno\n").unwrap();
        assert!(copy.bring_into(&project).await.unwrap_err().to_string().contains("same lines"));
        assert_eq!(std::fs::read_to_string(two.folder.join("a")).unwrap(), "uno\n");
    }

    #[test]
    fn a_difference_is_shown() {
        let change = difference("a", "1\n2\n3\n", "1\ntwo\n3\n4\n");
        assert_eq!((change.added, change.removed), (2, 1));
        assert_eq!(change.lines, ["@@ -1,3 +1,4 @@", " 1", "-2", "+two", " 3", "+4"]);
    }
}
