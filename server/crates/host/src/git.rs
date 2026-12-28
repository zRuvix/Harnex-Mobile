//! Git, for the person: what changed, what was saved, and to and from GitHub.

use anyhow::{Result, bail};
use serde::Serialize;
use std::{path::{Path, PathBuf}, process::Stdio, time::Duration};
use tokio::process::Command;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Status {
    pub there: bool,
    pub branch: String,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub files: Vec<File>,
    pub remote: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct File {
    pub path: String,
    /// `new`, `changed`, `deleted`, `renamed` or `conflict`.
    pub state: &'static str,
}

#[derive(Clone, Debug, Serialize)]
pub struct Commit {
    pub id: String,
    pub title: String,
    pub who: String,
    pub at: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Branch {
    pub name: String,
    pub now: bool,
    pub remote: bool,
    pub at: u64,
}

pub struct Git {
    pub folder: PathBuf,
    /// Only ever told to github.com.
    pub token: Option<String>,
}

/// A name or an address that Git cannot take for an option.
fn plain(text: &str) -> Result<&str> {
    let text = text.trim();
    if text.is_empty() || text.starts_with('-') || text.chars().any(|c| c.is_control() || c.is_whitespace()) { bail!("\"{text}\" does not work as a name here") } else { Ok(text) }
}

/// An address without what may be hidden in it.
fn without_secret(url: &str) -> String {
    match url.split_once("://") {
        Some((kind, rest)) => { let (host, path) = rest.split_once('/').unwrap_or((rest, "")); format!("{kind}://{}/{path}", host.rsplit('@').next().unwrap_or(host)) }
        None => url.into(),
    }
}

impl Git {
    pub fn new(folder: &Path, token: Option<String>) -> Self {
        Self { folder: folder.into(), token }
    }

    fn command(&self, more: &[String]) -> Command {
        let mut command = Command::new("git");
        command.current_dir(&self.folder).stdin(Stdio::null()).kill_on_drop(true);
        // Files in a project can come from anywhere. None of them gets to start a program here.
        for (name, value) in [("core.hooksPath", "/dev/null"), ("core.fsmonitor", "false"), ("credential.helper", ""), ("protocol.ext.allow", "never"), ("core.quotePath", "false"), ("commit.gpgSign", "false"), ("tag.gpgSign", "false")] {
            command.arg("-c").arg(format!("{name}={value}"));
        }
        for each in more {
            command.arg("-c").arg(each);
        }
        command.env("GIT_TERMINAL_PROMPT", "0").env("GIT_EDITOR", "true").env("GIT_PAGER", "cat").env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes -o StrictHostKeyChecking=accept-new").env("LC_ALL", "C.UTF-8").env_remove("GIT_DIR").env_remove("GIT_WORK_TREE");
        if let (Some(token), Ok(me)) = (&self.token, std::env::current_exe()) {
            command.env("GIT_ASKPASS", me).env("HARNEX_ASKPASS", token);
        } else {
            command.env("GIT_ASKPASS", "/bin/false");
        }
        command
    }

    async fn run(&self, args: &[&str]) -> Result<String> {
        self.run_for(args, Duration::from_secs(60)).await
    }

    async fn run_for(&self, args: &[&str], most: Duration) -> Result<String> {
        let out = match tokio::time::timeout(most, self.command(&self.quiet().await).args(args).output()).await {
            Ok(Ok(out)) => out,
            Ok(Err(why)) if why.kind() == std::io::ErrorKind::NotFound => bail!("Git is not on this server"),
            Ok(Err(why)) => return Err(why.into()),
            Err(_) => bail!("Git took too long"),
        };
        if out.status.success() {
            return Ok(String::from_utf8_lossy(&out.stdout).into());
        }
        let why = String::from_utf8_lossy(&out.stderr);
        let low = why.to_lowercase();
        if low.contains("could not read username") || low.contains("authentication failed") || low.contains("terminal prompts disabled") || low.contains("permission denied (publickey") || low.contains("the requested url returned error: 403") {
            bail!("{}", if self.token.is_some() { "GitHub did not accept the token for this. It needs access to this repository" } else { "This needs your GitHub token. Add it in the settings" });
        }
        let why: Vec<&str> = why.lines().filter(|line| !line.starts_with("hint:") && !line.trim().is_empty()).collect();
        bail!("{}", without_secret(why[why.len().saturating_sub(6)..].join("\n").trim_start_matches("fatal: ")))
    }

    /// Settings of the project that would start programs, each turned off.
    async fn quiet(&self) -> Vec<String> {
        let Ok(out) = self.command(&[]).args(["config", "--local", "--includes", "--name-only", "--list", "-z"]).output().await else { return vec![] };
        String::from_utf8_lossy(&out.stdout)
            .split('\0')
            .filter_map(|name| {
                let low = name.to_lowercase();
                let end = low.rsplit('.').next()?;
                let value = match (low.split('.').next()?, end) {
                    ("filter", "clean" | "smudge" | "process") | ("diff", "command" | "textconv" | "external") | ("merge", "driver") | ("credential", "helper") => "",
                    ("filter", "required") => "false",
                    ("remote", "uploadpack") => "git-upload-pack",
                    ("remote", "receivepack") => "git-receive-pack",
                    ("remote", "vcs") => "none",
                    ("gpg", "program") => "/bin/false",
                    _ => return None,
                };
                Some(format!("{name}={value}"))
            })
            .collect()
    }

    pub async fn status(&self) -> Result<Status> {
        let Ok(text) = self.run(&["status", "--porcelain=v2", "--branch", "-z", "--untracked-files=all"]).await else { return Ok(Status::default()) };
        // A folder inside somebody else's repository is not one itself.
        let top = self.run(&["rev-parse", "--show-toplevel"]).await.unwrap_or_default();
        if Path::new(top.trim()) != self.folder.canonicalize().unwrap_or_else(|_| self.folder.clone()) {
            return Ok(Status::default());
        }
        let mut status = Status { there: true, ..Default::default() };
        let mut parts = text.split('\0');
        while let Some(part) = parts.next() {
            if let Some(rest) = part.strip_prefix("# branch.") {
                match rest.split_once(' ') {
                    Some(("head", name)) => status.branch = name.into(),
                    Some(("upstream", name)) => status.upstream = Some(name.into()),
                    Some(("ab", both)) => { let mut numbers = both.split(' ').map(|number| number.trim_start_matches(['+', '-']).parse().unwrap_or(0)); status.ahead = numbers.next().unwrap_or(0); status.behind = numbers.next().unwrap_or(0); }
                    _ => {}
                }
                continue;
            }
            let (state, path) = match part.as_bytes().first() {
                Some(b'?') => ("new", part.get(2..)),
                Some(b'u') => ("conflict", part.splitn(11, ' ').nth(10)),
                Some(b'1') => (state_of(part), part.splitn(9, ' ').nth(8)),
                // The old name comes after this one.
                Some(b'2') => { parts.next(); ("renamed", part.splitn(10, ' ').nth(9)) }
                _ => continue,
            };
            if let Some(path) = path {
                status.files.push(File { path: path.into(), state });
            }
        }
        status.files.truncate(3000);
        status.remote = self.run(&["config", "--get", "remote.origin.url"]).await.ok().map(|url| without_secret(url.trim())).filter(|url| !url.is_empty());
        Ok(status)
    }

    pub async fn log(&self, most: u32) -> Result<Vec<Commit>> {
        let text = self.run(&["log", &format!("-{}", most.min(500)), "--format=%h%x1f%s%x1f%an%x1f%ct"]).await.unwrap_or_default();
        Ok(text.lines().filter_map(|line| { let mut parts = line.split('\u{1f}'); Some(Commit { id: parts.next()?.into(), title: parts.next()?.into(), who: parts.next()?.into(), at: parts.next()?.parse::<u64>().ok()? * 1000 }) }).collect())
    }

    /// What one commit changed, or with nothing named what is not saved yet.
    pub async fn show(&self, commit: Option<&str>) -> Result<String> {
        let text = match commit {
            Some(id) => self.run(&["show", "--no-color", "--no-ext-diff", "--no-textconv", "--stat", "--patch", plain(id)?, "--"]).await?,
            None => self.run(&["diff", "--no-color", "--no-ext-diff", "--no-textconv", "HEAD", "--"]).await?,
        };
        Ok(harnex_tools::both_ends(&text, 300_000))
    }

    pub async fn branches(&self) -> Result<Vec<Branch>> {
        let text = self.run(&["for-each-ref", "--sort=-committerdate", "--format=%(refname)%1f%(HEAD)%1f%(committerdate:unix)", "refs/heads", "refs/remotes"]).await?;
        Ok(text
            .lines()
            .filter_map(|line| {
                let mut parts = line.split('\u{1f}');
                let name = parts.next()?;
                let (remote, name) = match name.strip_prefix("refs/heads/") { Some(name) => (false, name), None => (true, name.strip_prefix("refs/remotes/")?) };
                (!name.ends_with("/HEAD")).then(|| Branch { name: name.into(), remote, now: parts.next() == Some("*"), at: parts.next().and_then(|at| at.parse::<u64>().ok()).unwrap_or(0) * 1000 })
            })
            .collect())
    }

    pub async fn switch(&self, name: &str, new: bool) -> Result<()> {
        let name = plain(name)?;
        if new {
            self.run(&["switch", "-c", name]).await?;
        } else {
            // A branch that is only on GitHub so far gets one here with the same name.
            let own = name.strip_prefix("origin/").unwrap_or(name);
            self.run(&["switch", own]).await?;
        }
        Ok(())
    }

    pub async fn init(&self) -> Result<()> {
        self.run(&["init", "-b", "main"]).await.map(|_| ())
    }

    /// Saves everything, or only what is named.
    pub async fn commit(&self, message: &str, paths: Option<&[String]>) -> Result<String> {
        if message.trim().is_empty() {
            bail!("Write a few words about what changed");
        }
        let mut args = vec!["add", "-A", "--"];
        match paths {
            Some(paths) => args.extend(paths.iter().map(String::as_str)),
            None => args.push("."),
        }
        self.run(&args).await?;
        let mut args = vec![];
        let someone = self.run(&["config", "user.email"]).await.unwrap_or_default();
        if someone.trim().is_empty() {
            args.extend(["-c", "user.name=Harnex", "-c", "user.email=harnex@localhost"]);
        }
        args.extend(["commit", "--quiet", "--no-verify", "-m", message]);
        if let Some(paths) = paths {
            args.push("--");
            args.extend(paths.iter().map(String::as_str));
        }
        self.run(&args).await?;
        Ok(self.run(&["rev-parse", "--short", "HEAD"]).await?.trim().into())
    }

    pub async fn push(&self) -> Result<()> {
        let branch = self.run(&["branch", "--show-current"]).await?;
        let branch = plain(&branch)?;
        self.run_for(&["push", "--no-verify", "--set-upstream", "origin", &format!("HEAD:refs/heads/{branch}")], Duration::from_secs(600)).await.map(|_| ())
    }

    pub async fn pull(&self) -> Result<()> {
        self.run_for(&["pull", "--no-rebase", "--no-edit"], Duration::from_secs(600)).await.map(|_| ())
    }

    pub async fn fetch(&self) -> Result<()> {
        self.run_for(&["fetch", "--prune", "origin"], Duration::from_secs(300)).await.map(|_| ())
    }

    pub async fn set_remote(&self, url: &str) -> Result<()> {
        let url = plain(url)?;
        if self.run(&["remote", "get-url", "origin"]).await.is_ok() { self.run(&["remote", "set-url", "origin", url]).await? } else { self.run(&["remote", "add", "origin", url]).await? };
        Ok(())
    }

    /// The folder of `self` is where the new one goes into.
    pub async fn clone(&self, url: &str, into: &Path) -> Result<()> {
        let mut url = plain(url)?.to_string();
        // "owner/name" is how people write it.
        if url.split('/').count() == 2 && !url.contains(':') && !url.starts_with(['.', '/']) {
            url = format!("https://github.com/{url}");
        }
        if !(url.starts_with("https://") || url.starts_with("ssh://") || url.starts_with("git@") || cfg!(test)) {
            bail!("The address has to start with https:// or git@");
        }
        self.run_for(&["clone", "--", &url, &into.to_string_lossy()], Duration::from_secs(1800)).await.map(|_| ())
    }

    /// Who commits are from.
    pub async fn me() -> (String, String) {
        let git = Self::new(Path::new("/"), None);
        let get = async |name| git.run(&["config", "--global", name]).await.unwrap_or_default().trim().to_string();
        (get("user.name").await, get("user.email").await)
    }

    pub async fn set_me(name: &str, email: &str) -> Result<()> {
        let git = Self::new(Path::new("/"), None);
        git.run(&["config", "--global", "user.name", name.trim()]).await?;
        git.run(&["config", "--global", "user.email", email.trim()]).await.map(|_| ())
    }
}

fn state_of(line: &str) -> &'static str {
    let both = line.get(2..4).unwrap_or("..");
    if both.contains('D') { "deleted" } else if both.starts_with('A') { "new" } else { "changed" }
}

/// What Git wants to know, when it asks this program. A token goes to GitHub and to nobody else.
pub fn askpass(question: &str, token: &str) -> Option<String> {
    let address = question.split('\'').nth(1)?;
    let host = url_host(address)?;
    if host != "github.com" {
        return None;
    }
    Some(if question.starts_with("Username") { "x-access-token".into() } else { token.into() })
}

fn url_host(address: &str) -> Option<&str> {
    let rest = address.strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    Some(host.rsplit('@').next()?.split(':').next()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn work_is_saved_and_sent() {
        let root = tempfile::tempdir().unwrap();
        let far = root.path().join("far.git");
        std::process::Command::new("git").args(["init", "-q", "--bare", "-b", "main"]).arg(&far).status().unwrap();
        let folder = root.path().join("near");
        Git::new(root.path(), None).clone(far.to_str().unwrap(), &folder).await.unwrap();
        let git = Git::new(&folder, None);
        std::fs::write(folder.join("a b.txt"), "one\n").unwrap();
        let status = git.status().await.unwrap();
        assert!(status.there && status.branch == "main" && status.files.len() == 1 && status.files[0].path == "a b.txt" && status.files[0].state == "new");
        git.commit("First", None).await.unwrap();
        git.push().await.unwrap();
        std::fs::write(folder.join("a b.txt"), "two\n").unwrap();
        std::fs::write(folder.join("ü.txt"), "x").unwrap();
        assert_eq!(git.commit("Only one", Some(&["ü.txt".into()])).await.unwrap().len(), 7);
        let status = git.status().await.unwrap();
        assert_eq!((status.ahead, status.behind, status.files.len(), status.files[0].state), (1, 0, 1, "changed"));
        assert!(git.show(None).await.unwrap().contains("+two"));
        git.commit("Two", None).await.unwrap();
        git.switch("idea", true).await.unwrap();
        assert_eq!(git.branches().await.unwrap().iter().filter(|branch| branch.now).map(|branch| branch.name.as_str()).collect::<Vec<_>>(), ["idea"]);
        git.switch("main", false).await.unwrap();
        assert_eq!(git.log(10).await.unwrap().len(), 3);
        assert!(git.switch("--orphan", false).await.is_err());
    }

    #[tokio::test]
    async fn a_project_cannot_start_programs() {
        let root = tempfile::tempdir().unwrap();
        let git = Git::new(root.path(), None);
        git.init().await.unwrap();
        let sign = root.path().join(".git/ran");
        for (name, value) in [("filter.x.clean", format!("touch {}; cat", sign.display())), ("core.fsmonitor", format!("touch {}", sign.display())), ("core.hooksPath", "hooks".into())] {
            std::process::Command::new("git").current_dir(root.path()).args(["config", name, &value]).status().unwrap();
        }
        std::fs::create_dir(root.path().join("hooks")).unwrap();
        std::fs::write(root.path().join("hooks/pre-commit"), format!("#!/bin/sh\ntouch {}", sign.display())).unwrap();
        std::fs::set_permissions(root.path().join("hooks/pre-commit"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        std::fs::write(root.path().join(".gitattributes"), "* filter=x\n").unwrap();
        git.commit("Hello", None).await.unwrap();
        assert!(!sign.exists());
    }

    #[test]
    fn the_token_goes_to_github_only() {
        assert_eq!(askpass("Username for 'https://github.com': ", "k").as_deref(), Some("x-access-token"));
        assert_eq!(askpass("Password for 'https://x-access-token@github.com': ", "k").as_deref(), Some("k"));
        for bad in ["Password for 'https://github.com.evil.io': ", "Password for 'https://github.com@evil.io': ", "Password for 'http://github.com': ", "Password: "] {
            assert_eq!(askpass(bad, "k"), None, "{bad}");
        }
        assert_eq!(without_secret("https://me:secret@github.com/a/b"), "https://github.com/a/b");
    }
}
