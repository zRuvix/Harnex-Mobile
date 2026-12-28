//! A new program in place of this one, and back again when it does not work.
//!
//! Before it takes over, the new one has to start next to this one and answer, with a folder of its
//! own. Should it then still fail with the real data, the third start puts the old one back.

use crate::{install, place};
use anyhow::{Context, Result, bail};
use harnex_harness::store;
use serde::{Deserialize, Serialize};
use std::{path::{Path, PathBuf}, process::{Command, Stdio}, time::Duration};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    #[default]
    Trying,
    Good,
    /// It did not work, and the old one is back.
    Back,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Update {
    pub from: String,
    pub to: String,
    pub at: u64,
    pub state: State,
    starts: u32,
}

fn file() -> PathBuf {
    place::data().join("updates.json")
}

/// The newest last.
pub fn all() -> Vec<Update> {
    store::load(&file()).unwrap_or_default()
}

fn keep(mut all: Vec<Update>) {
    while all.len() > 20 {
        all.remove(0);
    }
    let _ = store::save(&file(), &all);
}

fn old() -> PathBuf {
    place::root().join("bin/harnex.old")
}

fn version_of(program: &Path) -> Option<String> {
    let out = Command::new(program).arg("--version").output().ok()?;
    String::from_utf8_lossy(&out.stdout).trim().strip_prefix("harnex ").map(str::to_string)
}

/// The version that would come back.
pub fn before() -> Option<String> {
    old().is_file().then(|| version_of(&old())).flatten()
}

/// Starts it beside this one, with nothing of the person's in reach, and waits for its answer.
async fn try_out(program: &Path) -> Result<()> {
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port();
    let folder = place::root().join("trial");
    let _ = std::fs::remove_dir_all(&folder);
    store::private_folder(&folder)?;
    let mut child = tokio::process::Command::new(program).arg("serve").env("HARNEX_HOME", &folder).env("HOME", &folder).env("HARNEX_PORT", port.to_string()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true).spawn().context("The new program does not start")?;
    let mut answers = false;
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        if let Ok(Some(_)) = child.try_wait() {
            break;
        }
        if install::version_at(port).is_some() {
            answers = true;
            break;
        }
    }
    let _ = child.kill().await;
    let _ = std::fs::remove_dir_all(&folder);
    if answers { Ok(()) } else { bail!("The new program does not work on this server, so everything stays as it is") }
}

/// Puts the program that was sent in place. The caller then starts anew.
pub async fn put(new: &Path) -> Result<()> {
    try_out(new).await?;
    let to = version_of(new).unwrap_or_default();
    let now = place::program();
    std::fs::copy(&now, old())?;
    std::fs::rename(new, &now)?;
    install::mark(&now);
    let mut all = all();
    all.push(Update { from: env!("CARGO_PKG_VERSION").into(), to, at: store::now(), ..Update::default() });
    keep(all);
    Ok(())
}

/// The person wants the version from before.
pub async fn back() -> Result<()> {
    if !old().is_file() {
        bail!("There is no older version here");
    }
    let new = place::root().join("bin/harnex.new");
    std::fs::copy(old(), &new)?;
    put(&new).await
}

/// At every start: counts how often a new program was started, and gives up on it after the third.
pub fn starts() -> Result<()> {
    let mut all = all();
    let Some(last) = all.last_mut().filter(|last| last.state == State::Trying && last.to == env!("CARGO_PKG_VERSION")) else { return Ok(()) };
    last.starts += 1;
    if last.starts < 4 || !old().is_file() {
        keep(all);
        return Ok(());
    }
    last.state = State::Back;
    keep(all);
    tracing::error!("This version ended three times right after its start. The one from before is put back.");
    std::fs::rename(old(), place::program())?;
    install::mark(&place::program());
    use std::os::unix::process::CommandExt;
    Err(Command::new(place::program()).arg("serve").exec().into())
}

/// It has been running for a while, so it works.
pub fn works() -> bool {
    let mut all = all();
    let Some(last) = all.last_mut().filter(|last| last.state == State::Trying) else { return false };
    last.state = State::Good;
    keep(all);
    true
}
