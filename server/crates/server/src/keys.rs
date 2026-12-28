//! Which keys may come in over SSH. Only lines that end in `harnex:…` are ever touched here.

use anyhow::{Context, Result, bail};
use base64::Engine;
use std::{io::Write, os::fd::AsRawFd, os::unix::fs::{OpenOptionsExt, PermissionsExt}, path::Path};

/// What a key may do: reach Harnex on this machine, and nothing else. No shell, no other port.
fn rights(until: Option<u64>) -> String {
    let mut out = format!("restrict,port-forwarding,permitopen=\"127.0.0.1:{}\",command=\"/bin/false\"", crate::place::port());
    if let Some(until) = until && ssh_version().is_none_or(|version| version >= (7, 7)) {
        out.push_str(&format!(",expiry-time=\"{}\"", local_time(until)));
    }
    out
}

pub fn ssh_version() -> Option<(u32, u32)> {
    let out = std::process::Command::new("ssh").arg("-V").output().ok()?;
    let text = String::from_utf8_lossy(&out.stderr).into_owned();
    let (first, rest) = text.split_once("OpenSSH_")?.1.split_once('.')?;
    Some((first.parse().ok()?, rest.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok()?))
}

/// SSH reads this as the time of the server's own clock on the wall.
fn local_time(at: u64) -> String {
    // SAFETY: `parts` is filled in by the call.
    unsafe {
        let at = at as libc::time_t;
        let mut parts: libc::tm = std::mem::zeroed();
        libc::localtime_r(&raw const at, &raw mut parts);
        format!("{:04}{:02}{:02}{:02}{:02}{:02}", parts.tm_year + 1900, parts.tm_mon + 1, parts.tm_mday, parts.tm_hour, parts.tm_min, parts.tm_sec)
    }
}

/// A public key as SSH writes it, and nothing more: no options, no second line.
pub fn proper(key: &str) -> Result<String> {
    let mut parts = key.split(' ');
    let (kind, body) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    if key.chars().any(char::is_control) || !matches!(kind, "ecdsa-sha2-nistp256" | "ssh-ed25519") {
        bail!("That is not a key of a phone");
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(body).context("That is not a key")?;
    // The key says its own kind once more inside.
    if bytes.len() < 40 || bytes.len() > 200 || bytes.get(4..4 + kind.len()) != Some(kind.as_bytes()) {
        bail!("That is not a key");
    }
    Ok(format!("{kind} {body}"))
}

fn change(path: &Path, change: impl FnOnce(&mut Vec<String>)) -> Result<()> {
    let folder = path.parent().context("no folder")?;
    if !folder.exists() {
        std::fs::create_dir_all(folder)?;
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))?;
    }
    // One at a time: the service and the command line can both want to.
    std::fs::create_dir_all(crate::place::data())?;
    let lock = std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(crate::place::data().join("keys.lock"))?;
    // SAFETY: a plain system call. The lock is gone when the file is closed.
    unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) };
    let old = std::fs::read_to_string(path).unwrap_or_default();
    let mut lines: Vec<String> = old.lines().map(str::to_string).collect();
    change(&mut lines);
    let mut new = lines.join("\n");
    if !new.is_empty() {
        new.push('\n');
    }
    if new == old {
        return Ok(());
    }
    let real = path.canonicalize().unwrap_or_else(|_| path.into());
    let mode = std::fs::metadata(&real).map_or(0o600, |about| about.permissions().mode() & 0o777);
    let beside = real.with_file_name(".authorized_keys.harnex");
    let _ = std::fs::remove_file(&beside);
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(mode).open(&beside)?;
    file.write_all(new.as_bytes())?;
    file.sync_all()?;
    std::fs::rename(&beside, &real)?;
    Ok(())
}

fn is_named(line: &str, name: &str) -> bool {
    line.trim_end().ends_with(&format!(" harnex:{name}"))
}

/// Lets a key in under a name. One that had the name before is out.
pub fn add(name: &str, key: &str, until: Option<u64>) -> Result<()> {
    let line = format!("{} {} harnex:{name}", rights(until), proper(key)?);
    change(&crate::place::authorized(), |lines| { lines.retain(|line| !is_named(line, name)); lines.push(line) })
}

pub fn remove(name: &str) -> Result<()> {
    change(&crate::place::authorized(), |lines| lines.retain(|line| !is_named(line, name)))
}

pub fn remove_all() -> Result<()> {
    change(&crate::place::authorized(), |lines| lines.retain(|line| !line.split_whitespace().last().is_some_and(|last| last.starts_with("harnex:"))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_keys_get_in() {
        let good = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl";
        assert_eq!(proper(good).unwrap(), good);
        assert_eq!(proper(&format!("{good} somebody")).unwrap(), good);
        for bad in ["", "ssh-ed25519", "ssh-ed25519 AAAA", "ssh-rsa AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl", &format!("{good}\nssh-ed25519 x"), &format!("command=\"x\" {good}")] {
            assert!(proper(bad).is_err(), "{bad}");
        }
    }
}
