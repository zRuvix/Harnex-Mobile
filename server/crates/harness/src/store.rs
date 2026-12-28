//! Files on disk. Plain JSON, so the person can look at everything and copy it.

use anyhow::{Context, Result};
use serde::{Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    io::Write,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

pub fn new_id(start: &str) -> String {
    let mut bytes = [0u8; 6];
    let _ = getrandom::fill(&mut bytes);
    format!("{start}{}", bytes.iter().map(|byte| format!("{byte:02x}")).collect::<String>())
}

/// A folder only the person can look into.
pub fn private_folder(path: &Path) -> Result<()> {
    std::fs::create_dir_all(path).with_context(|| format!("{} cannot be made", path.display()))?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
    Ok(())
}

/// Writes it beside the old one first, so a power cut never leaves half a file.
pub fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    let beside = path.with_extension(format!("new{}", new_id("")));
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&beside)?;
    file.write_all(bytes)?;
    file.sync_data()?;
    std::fs::rename(&beside, path)?;
    Ok(())
}

pub fn save<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    write(path, &serde_json::to_vec_pretty(value)?)
}

pub fn load<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let bytes = std::fs::read(path).ok()?;
    match serde_json::from_slice(&bytes) {
        Ok(value) => Some(value),
        Err(why) => {
            tracing::error!("{} cannot be read: {why}. It is kept beside as .broken", path.display());
            let _ = std::fs::copy(path, path.with_extension("broken"));
            None
        }
    }
}

/// Adds a line to a file of lines.
pub fn add<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let mut line = serde_json::to_vec(value)?;
    line.push(b'\n');
    let mut file = std::fs::OpenOptions::new().append(true).create(true).mode(0o600).open(path)?;
    file.write_all(&line)?;
    Ok(())
}

/// All lines of it. One that was cut by a power cut is left out.
pub fn lines<T: DeserializeOwned>(path: &Path) -> Vec<T> {
    let Ok(bytes) = std::fs::read(path) else { return vec![] };
    bytes.split(|byte| *byte == b'\n').filter(|line| !line.is_empty()).filter_map(|line| serde_json::from_slice(line).ok()).collect()
}

/// Pictures and other files, each under the fingerprint of what is in it.
pub struct Blobs(pub PathBuf);

impl Blobs {
    pub fn put(&self, bytes: &[u8], ending: &str) -> Result<String> {
        let name = format!("{}.{ending}", Sha256::digest(bytes)[..16].iter().map(|byte| format!("{byte:02x}")).collect::<String>());
        let path = self.0.join(&name);
        if !path.exists() {
            write(&path, bytes)?;
        }
        Ok(name)
    }
    pub fn get(&self, name: &str) -> Option<Vec<u8>> {
        let safe = name.len() < 60 && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'.') && !name.starts_with('.');
        safe.then(|| std::fs::read(self.0.join(name)).ok()).flatten()
    }
}
