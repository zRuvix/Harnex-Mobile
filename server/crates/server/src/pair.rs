//! The one code that binds a phone to this server.
//!
//! In it are the address, the fingerprint of the server and a secret that works once and for a few
//! minutes. From the secret come two things: a key that opens SSH for nothing but Harnex, and a
//! word that Harnex itself wants to hear. The phone then sends a key of its own, made in its secure
//! hardware, and what was in the code is worth nothing any more.

use crate::{devices::{self, Device}, keys, place};
use anyhow::{Context, Result, bail};
use base64::Engine;
use harnex_harness::store;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{net::IpAddr, process::Command, time::Duration};

const LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const TRIES: u32 = 5;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Waiting {
    word: String,
    until: u64,
    tries: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Code {
    pub key_kind: u8,
    pub key: [u8; 32],
    pub seed: [u8; 16],
    pub ssh: u16,
    pub port: u16,
    pub user: String,
    pub hosts: Vec<String>,
    pub name: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Shown {
    pub code: String,
    pub link: String,
    pub until: u64,
    pub hosts: Vec<String>,
    pub ssh: u16,
    pub user: String,
    /// As `ssh` shows it, to compare by eye.
    pub fingerprint: String,
    pub notes: Vec<String>,
}

impl Code {
    /// Letters and digits only, without those that look alike: it can be copied with one tap, and typed.
    pub fn text(&self) -> String {
        let mut bytes = vec![1, self.key_kind];
        bytes.extend(self.key);
        bytes.extend(self.seed);
        bytes.extend(self.ssh.to_be_bytes());
        bytes.extend(self.port.to_be_bytes());
        for text in [&self.user, &self.hosts.join(","), &self.name] {
            let text = &text.as_bytes()[..text.len().min(255)];
            bytes.push(text.len() as u8);
            bytes.extend(text);
        }
        let check = Sha256::digest(&bytes);
        bytes.extend(&check[..3]);
        let mut out = String::from("HX1");
        let (mut held, mut count) = (0u32, 0);
        for byte in bytes {
            held = held << 8 | u32::from(byte);
            count += 8;
            while count >= 5 {
                count -= 5;
                out.push(LETTERS[(held >> count & 31) as usize] as char);
            }
        }
        if count > 0 {
            out.push(LETTERS[(held << (5 - count) & 31) as usize] as char);
        }
        out
    }

    #[cfg(test)]
    pub fn read(text: &str) -> Option<Self> {
        let clean: String = text.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| match c.to_ascii_uppercase() { 'O' => '0', 'I' | 'L' => '1', c => c }).collect();
        let (mut bytes, mut held, mut count) = (vec![], 0u32, 0);
        for letter in clean.strip_prefix("HX1")?.bytes() {
            held = held << 5 | LETTERS.iter().position(|each| *each == letter)? as u32;
            count += 5;
            if count >= 8 {
                count -= 8;
                bytes.push((held >> count & 255) as u8);
            }
        }
        let (bytes, check) = bytes.split_at_checked(bytes.len().checked_sub(3)?)?;
        if Sha256::digest(bytes)[..3] != *check || bytes[0] != 1 { return None }
        let mut at = 54;
        let mut next = || { let size = *bytes.get(at)? as usize; let text = String::from_utf8(bytes.get(at + 1..at + 1 + size)?.to_vec()).ok()?; at += 1 + size; Some(text) };
        Some(Self { key_kind: bytes[1], key: bytes[2..34].try_into().ok()?, seed: bytes[34..50].try_into().ok()?, ssh: u16::from_be_bytes([bytes[50], bytes[51]]), port: u16::from_be_bytes([bytes[52], bytes[53]]), user: next()?, hosts: next()?.split(',').map(str::to_string).collect(), name: next()? })
    }
}

fn derived(what: &str, seed: &[u8]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(what.as_bytes());
    hash.update(seed);
    hash.finalize().into()
}

/// The word Harnex wants to hear, from what is in the code.
pub fn word(seed: &[u8]) -> String {
    derived("harnex pair word 1", seed).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The key that opens SSH until the code runs out, as SSH writes it.
fn passing_key(seed: &[u8]) -> Result<String> {
    use ring::signature::KeyPair;
    let pair = ring::signature::Ed25519KeyPair::from_seed_unchecked(&derived("harnex pair ssh 1", seed)).map_err(|_| anyhow::anyhow!("no key"))?;
    let kind = b"ssh-ed25519";
    let mut bytes = vec![];
    for part in [&kind[..], pair.public_key().as_ref()] {
        bytes.extend((part.len() as u32).to_be_bytes());
        bytes.extend(part);
    }
    Ok(format!("ssh-ed25519 {}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

fn sudo(program: &str, args: &[&str]) -> Option<String> {
    // SAFETY: a plain system call.
    let root = unsafe { libc::geteuid() } == 0;
    let mut command = if root { Command::new(program) } else { let mut command = Command::new("sudo"); command.args(["-n", program]); command };
    let out = command.args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// What the SSH server is set to, as far as this user may know.
pub struct Ssh {
    pub port: u16,
    pub notes: Vec<String>,
}

pub fn ssh() -> Ssh {
    let mut notes = vec![];
    let sshd = ["/usr/sbin/sshd", "/usr/local/sbin/sshd", "/usr/bin/sshd"].into_iter().find(|path| std::path::Path::new(path).exists());
    let settings = sshd.and_then(|sshd| sudo(sshd, &["-T"])).unwrap_or_else(|| {
        let mut all = std::fs::read_to_string("/etc/ssh/sshd_config").unwrap_or_default();
        for entry in std::fs::read_dir("/etc/ssh/sshd_config.d").into_iter().flatten().flatten() {
            all = format!("{}\n{all}", std::fs::read_to_string(entry.path()).unwrap_or_default());
        }
        all
    });
    // The first line that names a setting is the one that counts.
    let get = |name: &str| settings.lines().map(str::trim).filter(|line| !line.starts_with('#')).find_map(|line| { let (key, value) = line.split_once(|c: char| c.is_whitespace())?; key.eq_ignore_ascii_case(name).then(|| value.trim().to_string()) });
    // The way this person came in just now is the way that works.
    let came = std::env::var("SSH_CONNECTION").ok().and_then(|text| text.split(' ').nth(3).and_then(|port| port.parse().ok()));
    let port = std::env::var("HARNEX_SSH_PORT").ok().and_then(|port| port.parse().ok()).or(came).or_else(|| get("port").and_then(|port| port.parse().ok())).unwrap_or(22);
    if get("allowtcpforwarding").is_some_and(|value| matches!(value.to_lowercase().as_str(), "no" | "remote")) {
        notes.push("SSH does not let anything through here. Set \"AllowTcpForwarding local\" in /etc/ssh/sshd_config and restart ssh.".into());
    }
    if get("pubkeyauthentication").is_some_and(|value| value.eq_ignore_ascii_case("no")) {
        notes.push("SSH does not take keys here. Set \"PubkeyAuthentication yes\" in /etc/ssh/sshd_config and restart ssh.".into());
    }
    if get("authorizedkeysfile").is_some_and(|value| !value.split_whitespace().any(|file| file.trim_start_matches("%h/") == ".ssh/authorized_keys")) {
        notes.push("SSH does not read ~/.ssh/authorized_keys here, so the phone could not get in. Add it to AuthorizedKeysFile in /etc/ssh/sshd_config.".into());
    }
    if sshd.is_none() {
        notes.push("No SSH server was found here.".into());
    }
    Ssh { port, notes }
}

/// What this server is known by: asked from SSH itself, so it is what the phone will see.
fn host_key(port: u16) -> Result<(u8, Vec<u8>)> {
    let kinds = [(1, "ecdsa-sha2-nistp256"), (2, "ssh-ed25519"), (3, "ssh-rsa")];
    let mut text = Command::new("ssh-keyscan").args(["-T", "5", "-t", "ecdsa,ed25519,rsa", "-p", &port.to_string(), "127.0.0.1"]).output().map(|out| String::from_utf8_lossy(&out.stdout).into_owned()).unwrap_or_default();
    if text.trim().is_empty() {
        for name in ["ecdsa", "ed25519", "rsa"] {
            text.push_str(&format!("x {}\n", std::fs::read_to_string(format!("/etc/ssh/ssh_host_{name}_key.pub")).unwrap_or_default().trim()));
        }
    }
    for (number, kind) in kinds {
        for line in text.lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.get(1) == Some(&kind) && let Some(bytes) = parts.get(2).and_then(|body| base64::engine::general_purpose::STANDARD.decode(body).ok()) {
                return Ok((number, bytes));
            }
        }
    }
    bail!("SSH does not answer on port {port} of this server, and the phone comes in through it. If it has another port, say so with --ssh-port")
}

fn is_private(address: &IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => address.is_private() || address.is_loopback() || address.is_link_local() || (address.octets()[0] == 100 && address.octets()[1] & 0xc0 == 64),
        IpAddr::V6(address) => address.is_loopback() || address.segments()[0] & 0xfe00 == 0xfc00 || address.segments()[0] & 0xff80 == 0xfe80,
    }
}

/// How others reach this server. A cloud server often does not know that itself, so somebody outside is asked.
pub async fn hosts() -> Vec<String> {
    let own: Vec<IpAddr> = harnex_host::system::addresses().iter().filter_map(|address| address.parse().ok()).collect();
    let mut out: Vec<String> = own.iter().filter(|address| !is_private(address)).map(ToString::to_string).collect();
    if !out.iter().any(|address| address.contains('.')) {
        let http = harnex_models::Client::new();
        for place in ["https://checkip.amazonaws.com", "https://api.ipify.org", "https://icanhazip.com"] {
            let ask = async { http.http().get(place).timeout(Duration::from_secs(6)).send().await.ok()?.error_for_status().ok()?.text().await.ok()?.trim().parse::<IpAddr>().ok() };
            if let Some(address) = ask.await {
                if !is_private(&address) && !out.contains(&address.to_string()) {
                    out.insert(0, address.to_string());
                }
                break;
            }
        }
    }
    // At home the phone may be in the same network. Elsewhere it does no harm: only this server can answer with its key.
    out.extend(own.iter().filter(|address| is_private(address) && !address.is_loopback() && address.is_ipv4()).map(ToString::to_string));
    out
}

/// Makes a new code. One that was not used is worth nothing from now on.
pub async fn new(host: &[String], ssh_port: Option<u16>, minutes: u64) -> Result<Shown> {
    let ssh = ssh();
    let port = ssh_port.unwrap_or(ssh.port);
    let (kind, key) = host_key(port)?;
    let hosts = if host.is_empty() { hosts().await } else { host.to_vec() };
    if hosts.is_empty() {
        bail!("The address of this server is not known. Say it with --host 203.0.113.7");
    }
    if hosts.iter().any(|host| host.is_empty() || !host.bytes().all(|byte| byte.is_ascii_alphanumeric() || b".-:".contains(&byte))) {
        bail!("The address looks wrong: {}", hosts.join(", "));
    }
    let seed: [u8; 16] = devices::random(16).try_into().expect("sixteen");
    let until = store::now() + minutes.clamp(1, 60) * 60_000;
    let about = harnex_host::system::about();
    let named = store::load::<harnex_harness::Config>(&place::data().join("config.json")).map(|config| config.name).filter(|name| !name.is_empty());
    let code = Code { key_kind: kind, key: Sha256::digest(&key).into(), seed, ssh: port, port: place::port(), user: about.user.clone(), hosts: hosts.clone(), name: named.unwrap_or(about.host).chars().take(40).collect() };
    store::private_folder(&place::root())?;
    store::private_folder(&place::data())?;
    store::save(&place::pairing(), &Waiting { word: devices::hash(&word(&seed)), until, tries: 0 })?;
    keys::add("pair", &passing_key(&seed)?, Some(until / 1000))?;
    let code_text = code.text();
    Ok(Shown {
        link: format!("harnex://pair/{code_text}"),
        code: code_text,
        until,
        hosts,
        ssh: port,
        user: about.user,
        fingerprint: format!("SHA256:{}", base64::engine::general_purpose::STANDARD_NO_PAD.encode(Sha256::digest(&key))),
        notes: ssh.notes,
    })
}

/// A phone says the word. It works once.
pub fn take(word: &str, name: &str, key: &str) -> Result<(Device, String)> {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = TURN.lock();
    let mut waiting: Waiting = store::load(&place::pairing()).context("No phone is expected right now. Make a new code on the server")?;
    if waiting.until < store::now() {
        forget();
        bail!("This code has run out. Make a new one on the server");
    }
    waiting.tries += 1;
    if waiting.tries > TRIES {
        forget();
        bail!("There were too many wrong tries. Make a new code on the server");
    }
    store::save(&place::pairing(), &waiting)?;
    if !devices::same(&waiting.word, &devices::hash(word)) {
        bail!("This code is not right, or a newer one was made");
    }
    let key = keys::proper(key)?;
    forget();
    devices::add(name, &key)
}

pub fn forget() {
    let _ = std::fs::remove_file(place::pairing());
    let _ = keys::remove("pair");
}

/// Old SSH servers do not know how to let a key run out, so Harnex takes it away itself.
pub fn clean() {
    if std::fs::exists(place::pairing()).unwrap_or(false) && store::load::<Waiting>(&place::pairing()).is_none_or(|waiting| waiting.until < store::now()) {
        forget();
    }
}

/// The same as a picture made of letters, for a camera.
pub fn picture(link: &str) -> Option<String> {
    let code = qrcode::QrCode::with_error_correction_level(link, qrcode::EcLevel::L).ok()?;
    let width = code.width() as i32;
    let dark = |x: i32, y: i32| (0..width).contains(&x) && (0..width).contains(&y) && code[(x as usize, y as usize)] == qrcode::Color::Dark;
    let mut out = String::new();
    for y in (-2..width + 2).step_by(2) {
        out.push_str("  \x1b[47;30m");
        for x in -2..width + 2 {
            out.push(match (dark(x, y), dark(x, y + 1)) { (true, true) => '█', (true, false) => '▀', (false, true) => '▄', _ => ' ' });
        }
        out.push_str("\x1b[0m\n");
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_code_says_everything_and_notices_a_slip() {
        let code = Code { key_kind: 1, key: [7; 32], seed: [9; 16], ssh: 22, port: 7420, user: "ubuntu".into(), hosts: vec!["140.238.1.2".into(), "10.0.0.5".into()], name: "Oracle ü".into() };
        let text = code.text();
        assert!(text.len() < 170, "{}", text.len());
        assert_eq!(Code::read(&text), Some(code.clone()));
        assert_eq!(Code::read(&format!(" {}\n {} ", &text[..40], text[40..].to_lowercase())), Some(code));
        let mut wrong = text.into_bytes();
        wrong[50] = if wrong[50] == b'A' { b'B' } else { b'A' };
        assert_eq!(Code::read(std::str::from_utf8(&wrong).unwrap()), None);
    }

    /// The phone has to come to the same from the same code. Its own test has these numbers too.
    #[test]
    fn what_comes_from_the_secret() {
        let seed = [9u8; 16];
        println!("{} {}", word(&seed), passing_key(&seed).unwrap());
        assert_eq!(word(&seed).len(), 64);
        assert!(keys::proper(&passing_key(&seed).unwrap()).is_ok());
        assert!(picture("harnex://pair/HX1ABC").unwrap().contains('█'));
    }
}
