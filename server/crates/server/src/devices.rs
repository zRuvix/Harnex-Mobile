//! The phones that were paired.

use crate::{keys, place};
use anyhow::{Context, Result, bail};
use harnex_harness::store;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub at: u64,
    #[serde(default)]
    pub seen: u64,
    /// Only the fingerprint of what the phone has to say. The phone has the real one.
    token: String,
}

pub fn list() -> Vec<Device> {
    store::load(&place::devices()).unwrap_or_default()
}

pub fn hash(text: &str) -> String {
    Sha256::digest(text.as_bytes()).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Takes the same time however much of it is right.
pub fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |sum, (a, b)| sum | (a ^ b)) == 0
}

pub fn random(count: usize) -> Vec<u8> {
    let mut bytes = vec![0; count];
    getrandom::fill(&mut bytes).expect("the system has random numbers");
    bytes
}

/// Lets a phone in for good. Gives back what it has to say each time.
pub fn add(name: &str, key: &str) -> Result<(Device, String)> {
    let token: String = random(32).iter().map(|byte| format!("{byte:02x}")).collect();
    let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
    let device = Device { id: store::new_id("d"), name: if name.trim().is_empty() { "Phone".into() } else { name.trim().into() }, at: store::now(), seen: store::now(), token: hash(&token) };
    keys::add(&device.id, key, None)?;
    let mut all = list();
    all.push(device.clone());
    store::save(&place::devices(), &all)?;
    Ok((device, token))
}

pub fn check(id: &str, token: &str) -> Option<Device> {
    list().into_iter().find(|device| device.id == id && same(&device.token, &hash(token)))
}

pub fn remove(id: &str) -> Result<Device> {
    let mut all = list();
    let named: Vec<&str> = all.iter().filter(|device| device.name == id).map(|device| device.id.as_str()).collect();
    if named.len() > 1 {
        bail!("More than one phone has that name. Say which one with its number: {}", named.join(", "));
    }
    let at = all.iter().position(|device| device.id == id || device.name == id).context("That device is not paired")?;
    let gone = all.remove(at);
    store::save(&place::devices(), &all)?;
    keys::remove(&gone.id)?;
    Ok(gone)
}

pub fn change(id: &str, with: impl FnOnce(&mut Device)) -> Result<()> {
    let mut all = list();
    with(all.iter_mut().find(|device| device.id == id).context("That device is not paired")?);
    store::save(&place::devices(), &all)
}
