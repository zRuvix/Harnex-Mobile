//! What the server says by itself: a full disk, no memory left, something that crashed.

use crate::serve::Server;
use harnex_host::services;
use harnex_tools::shell::App;
use std::{collections::{HashMap, HashSet}, sync::Arc, time::{Duration, Instant}};

/// It has to get this much better before the same is said again.
const EASED: f64 = 4.0;

pub async fn watch(server: Arc<Server>) {
    let mut said: HashSet<&'static str> = HashSet::new();
    let mut tight = 0u32;
    let mut failed: Option<HashSet<String>> = None;
    let mut tries: HashMap<String, Vec<Instant>> = HashMap::new();
    let mut programs = server.hub.apps.listen();
    let mut every = tokio::time::interval(Duration::from_secs(20));
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut round = 0u32;
    loop {
        tokio::select! {
            _ = every.tick() => {}
            app = programs.recv() => {
                match app { Ok(app) => crashed(&server, &app, &mut tries), Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {} Err(_) => return }
                continue;
            }
        }
        let alerts = server.hub.config().alerts;
        if !alerts.on {
            failed = None;
            continue;
        }
        let state = server.meter.state(false);
        let part = |used: u64, all: u64| if all == 0 { 0.0 } else { used as f64 / all as f64 * 100.0 };
        let disk = part(state.disk, state.disk_all);
        if alerts.disk > 0 && disk >= f64::from(alerts.disk) {
            if said.insert("disk") {
                server.hub.tell_news("alert", "", &format!("The disk is {disk:.0}% full"), &format!("{:.1} GB are left. Old builds, logs and packages are the usual reason.", state.disk_all.saturating_sub(state.disk) as f64 / 1e9));
            }
        } else if disk < f64::from(alerts.disk) - EASED {
            said.remove("disk");
        }
        let memory = part(state.now.memory, state.memory_all);
        if alerts.memory > 0 && memory >= f64::from(alerts.memory) {
            // A build may need all of it for a moment. Only when it stays so is it worth a word.
            tight += 1;
            if tight >= 3 && said.insert("memory") {
                let most = state.top.iter().max_by_key(|process| process.memory).map(|process| format!(" {} uses the most, {:.1} GB.", process.name, process.memory as f64 / 1e9)).unwrap_or_default();
                server.hub.tell_news("alert", "", &format!("Memory is {memory:.0}% full"), &format!("It has been like this for a minute.{most}"));
            }
        } else {
            tight = 0;
            if memory < f64::from(alerts.memory) - EASED {
                said.remove("memory");
            }
        }
        round = round.wrapping_add(1);
        if round.is_multiple_of(3) && services::there() && (alerts.crashes || !alerts.services.is_empty()) {
            let Ok(now) = services::failed().await else { continue };
            // What was broken before anybody looked is no news.
            let before = failed.get_or_insert_with(|| now.iter().filter(|name| !alerts.services.contains(name)).cloned().collect());
            for name in &now {
                let kept = alerts.services.contains(name);
                if before.contains(name) || !(kept || alerts.crashes) {
                    continue;
                }
                let short = name.trim_end_matches(".service");
                if kept && may(&mut tries, name) {
                    let done = services::act(name, "restart").await;
                    server.hub.tell_news("alert", "", &format!("{short} failed"), &done.map_or_else(|why| format!("It could not be started again: {why}"), |()| "It was started again.".into()));
                    if server.hub.config().alerts.services.contains(name) { continue }
                } else {
                    server.hub.tell_news("alert", "", &format!("{short} failed"), if kept { "It was started again three times in ten minutes, and it still fails." } else { "This service of the system is not running any more." });
                }
                before.insert(name.clone());
            }
            before.retain(|name| now.contains(name));
        }
    }
}

/// At most three times in ten minutes. After that something is really wrong.
fn may(tries: &mut HashMap<String, Vec<Instant>>, name: &str) -> bool {
    let times = tries.entry(name.into()).or_default();
    times.retain(|at| at.elapsed() < Duration::from_secs(600));
    if times.len() >= 3 {
        return false;
    }
    times.push(Instant::now());
    true
}

fn crashed(server: &Arc<Server>, app: &App, tries: &mut HashMap<String, Vec<Instant>>) {
    // One that ends well did what it was for.
    if app.running || app.stopped || app.code == Some(0) {
        return;
    }
    let alerts = server.hub.config().alerts;
    if !alerts.on || !(alerts.crashes || alerts.restart) {
        return;
    }
    // Something that never ran has a mistake in it. Starting it again would not help.
    let ran = harnex_harness::store::now().saturating_sub(app.since) > 10_000;
    let again = alerts.restart && ran && may(tries, &app.id);
    let (hub, app) = (server.hub.clone(), app.clone());
    tokio::spawn(async move {
        let mut words = match app.code { Some(code) => format!("It ended with code {code}."), None => "It was ended from outside, perhaps because the memory was full.".into() };
        if again {
            tokio::time::sleep(Duration::from_secs(2)).await;
            words = match hub.apps.restart(&app.id).await { Ok(_) => format!("{words} It was started again."), Err(why) => format!("{words} It could not be started again: {why}") };
        } else if alerts.restart && ran {
            words += " It was started again three times already, so it stays off.";
        }
        if alerts.crashes {
            hub.tell_news("alert", app.chat.as_deref().unwrap_or_default(), &format!("{} crashed", app.name), &words);
        }
    });
}
