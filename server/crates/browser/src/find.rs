//! Finds a browser that is already there.

use std::{path::{Path, PathBuf}, sync::OnceLock};

/// Where the app put one, when it did. Its folders have a version in their names.
static ALSO: OnceLock<PathBuf> = OnceLock::new();

pub fn also_in(folder: PathBuf) {
    let _ = ALSO.set(folder);
}

fn in_there(folder: &Path) -> Option<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(folder).ok()?.flatten().filter(|entry| entry.file_name().to_string_lossy().starts_with("chromium-")).flat_map(|entry| ["chrome-linux", "chrome-linux64", "chrome-linux-arm64"].map(|inside| entry.path().join(inside).join("chrome"))).filter(|path| path.is_file()).collect();
    found.sort();
    found.pop()
}

/// `HARNEX_BROWSER` first, then the usual names and places.
pub fn find() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("HARNEX_BROWSER") {
        return Some(PathBuf::from(path)).filter(|path| path.exists());
    }
    let named = ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser", "microsoft-edge", "brave-browser", "chrome", "msedge"];
    if let Some(ours) = ALSO.get().and_then(|folder| in_there(folder)) {
        return Some(ours);
    }
    // On Ubuntu `chromium-browser` can be a stub that only says where to get it.
    named.iter().filter_map(|name| which::which(name).ok()).find(|path| !std::fs::read(path).is_ok_and(|bytes| bytes.len() < 10_000 && String::from_utf8_lossy(&bytes).contains("snap install")))
}
