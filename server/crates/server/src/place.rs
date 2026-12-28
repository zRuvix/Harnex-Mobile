//! Where everything is kept on the server: all of it in `~/.harnex`.

use std::path::PathBuf;

pub fn home() -> PathBuf {
    std::env::var_os("HOME").filter(|home| !home.is_empty()).map(PathBuf::from).unwrap_or_else(|| "/root".into())
}

/// `HARNEX_HOME` puts it elsewhere, which is how the tests run beside a real one.
pub fn root() -> PathBuf {
    std::env::var_os("HARNEX_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".harnex"))
}

pub fn data() -> PathBuf {
    root().join("data")
}

pub fn devices() -> PathBuf {
    data().join("devices.json")
}

pub fn pairing() -> PathBuf {
    data().join("pairing.json")
}

pub fn program() -> PathBuf {
    root().join("bin/harnex")
}

/// The file SSH reads to know whose key may come in.
pub fn authorized() -> PathBuf {
    std::env::var_os("HARNEX_AUTHORIZED").map(PathBuf::from).unwrap_or_else(|| home().join(".ssh/authorized_keys"))
}

/// Only reachable from this machine itself, whatever the firewall lets through.
pub fn port() -> u16 {
    std::env::var("HARNEX_PORT").ok().and_then(|port| port.parse().ok()).unwrap_or(7420)
}
