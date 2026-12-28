//! What systemd runs, and what it wrote.

use anyhow::{Result, bail};
use serde::Serialize;
use serde_json::Value;
use std::process::Stdio;
use tokio::{io::{AsyncBufReadExt, BufReader}, process::{Child, Command}, sync::mpsc};

#[derive(Clone, Debug, Serialize)]
pub struct Service {
    pub name: String,
    pub about: String,
    /// `active`, `failed`, `inactive` and so on.
    pub state: String,
    pub detail: String,
    /// It starts with the server.
    pub starts: bool,
}

fn proper(name: &str) -> Result<&str> {
    if !name.is_empty() && name.len() < 200 && !name.starts_with('-') && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_.@:\\".contains(&byte)) { Ok(name) } else { bail!("{name} is not the name of a service") }
}

pub fn there() -> bool {
    std::path::Path::new("/run/systemd/system").exists()
}

pub async fn list() -> Result<Vec<Service>> {
    if !there() {
        bail!("This server does not use systemd");
    }
    let json = |args: &'static [&'static str]| async move {
        let out = Command::new("systemctl").args(args).stdin(Stdio::null()).output().await?;
        Ok::<Value, anyhow::Error>(serde_json::from_slice(&out.stdout).unwrap_or(Value::Null))
    };
    let (units, files) = tokio::try_join!(json(&["list-units", "--type=service", "--all", "--output=json", "--no-pager"]), json(&["list-unit-files", "--type=service", "--output=json", "--no-pager"]))?;
    let starts = |name: &str| files.as_array().into_iter().flatten().any(|file| file["unit_file"] == name && file["state"] == "enabled");
    let mut all: Vec<Service> = units
        .as_array()
        .into_iter()
        .flatten()
        .filter(|unit| unit["load"] != "not-found")
        .map(|unit| {
            let get = |name: &str| unit[name].as_str().unwrap_or_default().to_string();
            Service { starts: starts(&get("unit")), name: get("unit"), about: get("description"), state: get("active"), detail: get("sub") }
        })
        .collect();
    // What needs attention comes first, then what runs.
    all.sort_by_key(|service| (match service.state.as_str() { "failed" => 0, "activating" => 1, "active" if service.detail == "running" => 2, "active" => 3, _ => 4 }, service.name.to_lowercase()));
    Ok(all)
}

/// Runs something that may need more rights. On most cloud servers the first user has them without a password.
/// Services that failed and are down.
pub async fn failed() -> Result<Vec<String>> {
    let out = Command::new("systemctl").args(["list-units", "--type=service", "--state=failed", "--plain", "--no-legend", "--no-pager"]).output().await?;
    Ok(String::from_utf8_lossy(&out.stdout).lines().filter_map(|line| line.split_whitespace().next()).filter(|name| name.ends_with(".service")).map(str::to_string).collect())
}

pub async fn with_rights(program: &str, args: &[&str]) -> Result<String> {
    // SAFETY: a plain system call.
    let root = unsafe { libc::geteuid() } == 0;
    let mut command = if root { Command::new(program) } else { let mut command = Command::new("sudo"); command.arg("-n").arg(program); command };
    let out = command.args(args).stdin(Stdio::null()).output().await?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into());
    }
    let why = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if why.contains("password is required") {
        bail!("This needs your sudo password. Do it in the terminal");
    }
    bail!("{}", if why.is_empty() { "It did not work".into() } else { why })
}

pub async fn act(name: &str, what: &str) -> Result<()> {
    let name = proper(name)?;
    if !matches!(what, "start" | "stop" | "restart" | "enable" | "disable") {
        bail!("{what} is not something to do with a service");
    }
    if name.trim_end_matches(".service") == "harnex" && what != "restart" {
        bail!("Without this one the phone could not reach the server any more");
    }
    if matches!(name.trim_end_matches(".service"), "ssh" | "sshd") && matches!(what, "stop" | "disable") {
        bail!("The phone reaches the server through this one");
    }
    with_rights("systemctl", &[what, name]).await.map(|_| ())
}

/// The log of a service, or of everything. New lines come until `Follow` is dropped.
pub struct Follow {
    pub lines: mpsc::Receiver<String>,
    _child: Child,
}

/// Can this user read the whole journal without more rights? On Ubuntu the first user can.
fn may_read() -> bool {
    // SAFETY: a plain system call.
    if unsafe { libc::geteuid() } == 0 {
        return true;
    }
    ["/var/log/journal", "/run/log/journal"].iter().filter_map(|folder| std::fs::read_dir(folder).ok()).flatten().flatten().any(|machine| std::fs::File::open(machine.path().join("system.journal")).is_ok())
}

pub fn follow(name: Option<&str>, last: u32) -> Result<Follow> {
    let mut args = vec!["--no-pager".to_string(), "--output=short-iso".into(), "--follow".into(), format!("--lines={}", last.min(2000))];
    if let Some(name) = name {
        args.push(format!("--unit={}", proper(name)?));
    }
    let mut command = if may_read() || !std::path::Path::new("/usr/bin/sudo").exists() {
        let mut command = Command::new("journalctl");
        command.args(args);
        command
    } else {
        // Nobody but root may end what sudo started. So it ends itself when its input closes, which happens when nobody looks any more.
        let mut command = Command::new("sudo");
        command.args(["-n", "sh", "-c", "journalctl \"$@\" & reader=$!; cat > /dev/null; kill $reader", "journal"]).args(args);
        command
    };
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true).spawn().map_err(|_| anyhow::anyhow!("There is no journal on this server"))?;
    let (tell, lines) = mpsc::channel(500);
    for output in [child.stdout.take().map(|out| Box::new(out) as Box<dyn tokio::io::AsyncRead + Send + Unpin>), child.stderr.take().map(|out| Box::new(out) as Box<dyn tokio::io::AsyncRead + Send + Unpin>)].into_iter().flatten() {
        let tell = tell.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(output).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if tell.send(line).await.is_err() {
                    break;
                }
            }
        });
    }
    Ok(Follow { lines, _child: child })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_names_of_services() {
        for name in ["", "-x", "a b", "a;b", "../x", "$(x)"] {
            assert!(proper(name).is_err(), "{name}");
        }
        assert!(proper("getty@tty1.service").is_ok());
        assert!(act("harnex.service", "stop").await.is_err() && act("ssh", "stop").await.is_err() && act("x", "mask").await.is_err());
    }
}
