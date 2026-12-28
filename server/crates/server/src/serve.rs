//! The part that runs all the time. It only listens on this machine itself: the phone gets here
//! through SSH, and then still has to say who it is.

use crate::{alerts, devices, pair, place, rpc, update};
use anyhow::{Context, Result};
use axum::{
    Router,
    extract::{Query, Request, State, WebSocketUpgrade, ws::{CloseFrame, Message, WebSocket}},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use futures_util::{SinkExt, StreamExt};
use harnex_harness::{Hub, store};
use harnex_host::{system::Meter, term::Terms};
use serde_json::{Value, json};
use std::{collections::{HashMap, VecDeque}, sync::{Arc, Mutex}, time::Duration};
use tokio::{net::{TcpListener, TcpStream}, sync::{broadcast, mpsc}};

pub struct Server {
    pub hub: Arc<Hub>,
    pub terms: Arc<Terms>,
    pub meter: Meter,
    /// Told to all phones, or `None` when who may come in has changed.
    pub all: broadcast::Sender<Option<Value>>,
    pub since: u64,
    pub again: tokio::sync::Notify,
    seen: Mutex<HashMap<String, u64>>,
    /// A phone on a bad line says something again when it heard no answer. It must not count twice.
    pub once_turn: tokio::sync::Mutex<()>,
    once: Mutex<VecDeque<(String, Value)>>,
}

pub async fn run() -> Result<()> {
    store::private_folder(&place::root())?;
    store::private_folder(&place::data())?;
    update::starts()?;
    let port = place::port();
    let listener = TcpListener::bind(("127.0.0.1", port)).await.with_context(|| format!("Port {port} is taken. Harnex may be running already: harnex status"))?;
    let hub = Hub::open(&place::data(), vec![port]).await?;
    let server = Arc::new(Server { hub, terms: Arc::default(), meter: Meter::default(), all: broadcast::channel(256).0, since: store::now(), again: tokio::sync::Notify::new(), seen: Mutex::default(), once_turn: Default::default(), once: Mutex::default() });
    tokio::spawn(watch(server.clone()));
    tokio::spawn(alerts::watch(server.clone()));
    tokio::spawn(jobs(server.clone()));
    let router = Router::new().route("/health", get(async || env!("CARGO_PKG_VERSION"))).route("/ws", get(enter)).route("/tunnel", get(tunnel)).with_state(server.clone());
    tracing::info!("Harnex {} listens on 127.0.0.1:{port}", env!("CARGO_PKG_VERSION"));
    let mut end = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::select! {
        done = axum::serve(listener, router) => done?,
        _ = end.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
        () = server.again.notified() => {
            server.hub.close().await;
            use std::os::unix::process::CommandExt;
            // The same process goes on as the new program, so whoever watches over it notices nothing.
            return Err(std::process::Command::new(place::program()).arg("serve").exec().into());
        }
    }
    server.hub.close().await;
    Ok(())
}

/// Looks after what changes from outside: the numbers for the chart, codes that ran out, phones that were removed.
async fn watch(server: Arc<Server>) {
    let stamp = || std::fs::metadata(place::devices()).and_then(|about| about.modified()).ok();
    let mut before = stamp();
    let mut round = 0u32;
    loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        round = round.wrapping_add(1);
        let now = stamp();
        if now != before {
            before = now;
            let _ = server.all.send(None);
        }
        // A program that is new here and still runs after half a minute works.
        if round == 15 && update::works() {
            let _ = server.all.send(Some(json!({ "ev": "updated", "updates": update::all() })));
        }
        if round.is_multiple_of(5) {
            server.meter.state(false);
            pair::clean();
        }
        if round.is_multiple_of(150) {
            server.keep_seen();
            before = stamp();
        }
    }
}

/// When something was installed, or somebody signed in, the agent is asked how it is now.
async fn jobs(server: Arc<Server>) {
    let mut ends = server.terms.ends();
    loop {
        let about = match ends.recv().await { Ok(about) => about, Err(broadcast::error::RecvError::Lagged(_)) => continue, Err(_) => return };
        let _ = server.all.send(Some(json!({ "ev": "terms", "terms": server.terms.list() })));
        if about.what == "browser" {
            let _ = server.all.send(Some(json!({ "ev": "browser", "there": server.hub.has_browser() })));
        }
        if !about.agent.is_empty() {
            let (hub, terms) = (server.hub.clone(), server.terms.clone());
            tokio::spawn(async move {
                let _ = hub.check_agent(&about.agent).await;
                // What went well needs no window. What went wrong stays, to be read.
                if about.code == Some(0) && matches!(about.what.as_str(), "logout") { let _ = terms.close(&about.id); }
            });
        }
    }
}

impl Server {
    pub fn done_before(&self, once: &str) -> Option<Value> {
        self.once.lock().unwrap().iter().find(|(name, _)| !once.is_empty() && name == once).map(|(_, value)| value.clone())
    }
    pub fn remember(&self, once: String, value: Value) {
        if once.is_empty() {
            return;
        }
        let mut all = self.once.lock().unwrap();
        all.push_back((once, value));
        while all.len() > 200 {
            all.pop_front();
        }
    }
    pub fn saw(&self, device: &str) {
        self.seen.lock().unwrap().insert(device.into(), store::now());
    }
    pub fn seen(&self, device: &str) -> Option<u64> {
        self.seen.lock().unwrap().get(device).copied()
    }
    fn keep_seen(&self) {
        for (id, at) in std::mem::take(&mut *self.seen.lock().unwrap()) {
            let _ = devices::change(&id, |device| device.seen = at);
        }
    }
}

/// A web page in some browser must not be able to talk to this, even one on this machine.
fn is_browser(headers: &HeaderMap) -> bool {
    headers.contains_key(header::ORIGIN) && std::env::var_os("HARNEX_DEV").is_none()
}

async fn enter(State(server): State<Arc<Server>>, headers: HeaderMap, up: WebSocketUpgrade) -> Response {
    if is_browser(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    up.max_message_size(24 << 20).max_frame_size(24 << 20).on_upgrade(move |socket| talk(server, socket))
}

/// The first thing said has to be who it is. Everything else ends it.
async fn greet(server: &Arc<Server>, socket: &mut WebSocket) -> Option<devices::Device> {
    let first = tokio::time::timeout(Duration::from_secs(20), socket.recv()).await.ok()??.ok()?;
    let Message::Text(text) = first else { return None };
    if text.len() > 10_000 {
        return None;
    }
    let ask: Value = serde_json::from_str(&text).ok()?;
    let get = |name: &str| ask["p"][name].as_str().unwrap_or_default().to_string();
    let answer = match ask["m"].as_str()? {
        "auth" => devices::check(&get("device"), &get("token")).map(|device| (device, json!({}))).ok_or(("removed", "This phone is not paired with the server any more.".to_string())),
        "pair" => {
            let (word, name, key) = (get("word"), get("name"), get("key"));
            tokio::task::spawn_blocking(move || pair::take(&word, &name, &key)).await.ok()?.map(|(device, token)| { tracing::info!("{} was paired", device.name); let more = json!({ "device": device.id, "token": token }); (device, more) }).map_err(|why| ("pair", why.to_string()))
        }
        _ => return None,
    };
    match answer {
        Ok((device, mut more)) => {
            more["state"] = rpc::state(server).await;
            socket.send(Message::Text(json!({ "i": ask["i"], "r": more }).to_string().into())).await.ok()?;
            Some(device)
        }
        Err((code, why)) => {
            // Guessing gets slow.
            tokio::time::sleep(Duration::from_millis(700)).await;
            let _ = socket.send(Message::Text(json!({ "i": ask["i"], "e": { "code": code, "message": why } }).to_string().into())).await;
            let _ = socket.send(Message::Close(Some(CloseFrame { code: 4001, reason: "".into() }))).await;
            None
        }
    }
}

async fn talk(server: Arc<Server>, mut socket: WebSocket) {
    let Some(device) = greet(&server, &mut socket).await else { return };
    server.saw(&device.id);
    let (mut out, mut from) = socket.split();
    let (say, mut said) = mpsc::channel::<Value>(2000);
    let session = Arc::new(rpc::Session::new(server.clone(), device.id.clone(), say));
    let mut hub = server.hub.listen();
    let mut apps = server.hub.apps.listen();
    let mut all = server.all.subscribe();
    let mut beat = tokio::time::interval(Duration::from_secs(25));
    let mut heard = tokio::time::Instant::now();
    loop {
        let next = tokio::select! {
            biased;
            value = said.recv() => match value { Some(value) => value, None => break },
            message = from.next() => {
                heard = tokio::time::Instant::now();
                match message {
                    Some(Ok(Message::Text(text))) => session.clone().hear(&text),
                    Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                    _ => {}
                }
                continue;
            }
            event = hub.recv() => match event {
                Ok(event) => match session.wants(&event) { Some(value) => value, None => continue },
                // It was too slow and missed something. It asks for everything again.
                Err(broadcast::error::RecvError::Lagged(_)) => json!({ "ev": "lost" }),
                Err(_) => break,
            },
            app = apps.recv() => match app { Ok(app) => json!({ "ev": "app", "app": app }), Err(broadcast::error::RecvError::Lagged(_)) => json!({ "ev": "lost" }), Err(_) => break },
            told = all.recv() => match told {
                Ok(Some(value)) => value,
                _ => {
                    if devices::list().iter().all(|each| each.id != device.id) {
                        let _ = out.send(Message::Text(json!({ "ev": "removed" }).to_string().into())).await;
                        break;
                    }
                    json!({ "ev": "devices" })
                }
            },
            _ = beat.tick() => {
                if heard.elapsed() > Duration::from_secs(80) {
                    break;
                }
                server.saw(&device.id);
                // A phone without network takes nothing in. It must not hold anything up here.
                match tokio::time::timeout(Duration::from_secs(20), out.send(Message::Ping(Default::default()))).await { Ok(Ok(())) => continue, _ => break }
            }
        };
        match tokio::time::timeout(Duration::from_secs(30), out.send(Message::Text(next.to_string().into()))).await { Ok(Ok(())) => {} _ => break }
    }
    session.end();
}

/// Carries a connection to a program on this server, so the phone can look at what an agent built
/// without anything being open to the internet.
async fn tunnel(Query(query): Query<HashMap<String, String>>, headers: HeaderMap, mut request: Request) -> Response {
    let known = headers.get(header::AUTHORIZATION).and_then(|value| value.to_str().ok()?.strip_prefix("Bearer ")?.split_once('.')).and_then(|(id, token)| devices::check(id, token));
    if is_browser(&headers) || known.is_none() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(port) = query.get("port").and_then(|port| port.parse::<u16>().ok()).filter(|port| *port != place::port() && *port != 0) else { return StatusCode::BAD_REQUEST.into_response() };
    let target = match TcpStream::connect(("127.0.0.1", port)).await { Ok(line) => Ok(line), Err(_) => TcpStream::connect(("::1", port)).await };
    let Ok(mut target) = target else { return StatusCode::BAD_GATEWAY.into_response() };
    let Some(upgrade) = request.extensions_mut().remove::<hyper::upgrade::OnUpgrade>() else { return StatusCode::UPGRADE_REQUIRED.into_response() };
    tokio::spawn(async move {
        if let Ok(upgraded) = upgrade.await {
            let _ = tokio::io::copy_bidirectional(&mut hyper_util::rt::TokioIo::new(upgraded), &mut target).await;
        }
    });
    (StatusCode::SWITCHING_PROTOCOLS, [(header::CONNECTION, "upgrade"), (header::UPGRADE, "harnex-tunnel")]).into_response()
}
