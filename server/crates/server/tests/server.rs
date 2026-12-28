//! The whole program, from outside, as a phone talks to it.

use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::{path::Path, process::{Child, Command, Stdio}, time::Duration};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::TcpStream};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message};

const PHONE: &str = "ecdsa-sha2-nistp256 AAAAE2VjZHNhLXNoYTItbmlzdHAyNTYAAAAIbmlzdHAyNTYAAABBBEmKSENjQEezOmxkZMy7opKgwFB9nkt5YRrYMjNuG5N87uRgg6CLrbo5wAdT/y6v0mKV0U2w0WZ2YB/++Tpockg=";

struct Server { child: Child, home: tempfile::TempDir, port: u16 }

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn harnex(home: &Path, port: u16) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_harnex"));
    command.env("HOME", home).env("HARNEX_HOME", home.join(".harnex")).env("HARNEX_PORT", port.to_string()).env("HARNEX_SSH_PORT", "22").env_remove("SSH_CONNECTION").stdin(Stdio::null());
    command
}

impl Server {
    async fn start() -> Self {
        let home = tempfile::tempdir().unwrap();
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let child = harnex(home.path(), port).arg("serve").stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        let server = Self { child, home, port };
        server.up().await;
        server
    }
    async fn up(&self) {
        for _ in 0..100 {
            if TcpStream::connect(("127.0.0.1", self.port)).await.is_ok() { return }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("it does not start");
    }
    fn keys(&self) -> String {
        std::fs::read_to_string(self.home.path().join(".ssh/authorized_keys")).unwrap_or_default()
    }
    /// What `harnex pair` would leave behind, without an SSH server to ask.
    fn expect(&self, word: &str, minutes: i64) {
        use sha2::{Digest, Sha256};
        let hash: String = Sha256::digest(word).iter().map(|byte| format!("{byte:02x}")).collect();
        let until = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64 + minutes * 60_000;
        std::fs::write(self.home.path().join(".harnex/data/pairing.json"), json!({ "word": hash, "until": until, "tries": 0 }).to_string()).unwrap();
    }
    async fn phone(&self) -> Phone {
        Phone { line: connect_async(format!("ws://127.0.0.1:{}/ws", self.port)).await.unwrap().0, next: 0, events: vec![] }
    }
    async fn paired(&self) -> (Phone, String, String) {
        self.expect("word", 5);
        let mut phone = self.phone().await;
        let answer = phone.ask("pair", json!({ "word": "word", "name": "My phone", "key": PHONE })).await.unwrap();
        assert!(answer["state"]["about"]["cores"].as_u64().unwrap() > 0);
        (phone, answer["device"].as_str().unwrap().into(), answer["token"].as_str().unwrap().into())
    }
}

struct Phone { line: WebSocketStream<MaybeTlsStream<TcpStream>>, next: u64, events: Vec<Value> }

impl Phone {
    async fn hear(&mut self) -> Option<Value> {
        loop {
            match tokio::time::timeout(Duration::from_secs(15), self.line.next()).await.expect("it said nothing") {
                Some(Ok(Message::Text(text))) => return Some(serde_json::from_str(&text).unwrap()),
                Some(Ok(Message::Close(_)) | Err(_)) | None => return None,
                _ => {}
            }
        }
    }
    async fn ask(&mut self, what: &str, more: Value) -> Result<Value, String> {
        self.next += 1;
        let id = self.next;
        self.line.send(Message::Text(json!({ "i": id, "m": what, "p": more }).to_string().into())).await.map_err(|why| why.to_string())?;
        while let Some(value) = self.hear().await {
            if value["i"] == id {
                return if value["e"].is_null() { Ok(value["r"].clone()) } else { Err(value["e"]["message"].as_str().unwrap().into()) };
            }
            self.events.push(value);
        }
        Err("closed".into())
    }
    async fn until(&mut self, fits: impl Fn(&Value) -> bool) -> Value {
        if let Some(at) = self.events.iter().position(&fits) { return self.events.remove(at) }
        loop {
            let value = self.hear().await.expect("closed");
            if fits(&value) { return value }
        }
    }
}

#[tokio::test]
async fn a_code_works_once_and_a_phone_can_be_shut_out() {
    let server = Server::start().await;
    std::fs::create_dir(server.home.path().join(".ssh")).unwrap();
    std::fs::write(server.home.path().join(".ssh/authorized_keys"), "ssh-ed25519 AAAA me@home").unwrap();
    // Nobody is expected.
    assert!(server.phone().await.ask("pair", json!({ "word": "word", "key": PHONE })).await.unwrap_err().contains("No phone"));
    server.expect("word", -1);
    assert!(server.phone().await.ask("pair", json!({ "word": "word", "key": PHONE })).await.unwrap_err().contains("run out"));
    // Wrong words use it up.
    server.expect("word", 5);
    for _ in 0..5 { assert!(server.phone().await.ask("pair", json!({ "word": "wrong", "key": PHONE })).await.unwrap_err().contains("not right")) }
    assert!(server.phone().await.ask("pair", json!({ "word": "word", "key": PHONE })).await.unwrap_err().contains("too many"));
    // A key that is not one gets no line, and the word stays.
    server.expect("word", 5);
    assert!(server.phone().await.ask("pair", json!({ "word": "word", "key": "ssh-ed25519 AAAA\nssh-ed25519 BBBB" })).await.is_err());
    let (mut phone, device, token) = server.paired().await;
    assert!(server.phone().await.ask("pair", json!({ "word": "word", "key": PHONE })).await.is_err());
    let keys = server.keys();
    assert!(keys.starts_with("ssh-ed25519 AAAA me@home\n") && keys.lines().count() == 2, "{keys}");
    let line = keys.lines().nth(1).unwrap();
    assert!(line.starts_with(&format!("restrict,port-forwarding,permitopen=\"127.0.0.1:{}\"", server.port)) && line.ends_with(&format!("harnex:{device}")), "{line}");
    // The same phone again, a wrong token, and something else first.
    assert!(server.phone().await.ask("auth", json!({ "device": device, "token": token })).await.is_ok());
    assert!(server.phone().await.ask("auth", json!({ "device": device, "token": "x" })).await.is_err());
    assert_eq!(server.phone().await.ask("state", json!({})).await.unwrap_err(), "closed");
    // The token itself is nowhere on the server.
    assert!(!std::fs::read_to_string(server.home.path().join(".harnex/data/devices.json")).unwrap().contains(&token));
    assert_eq!(phone.ask("devices", json!({})).await.unwrap()[0]["this"], true);
    // Shut out from the command line, while it is connected.
    let out = harnex(server.home.path(), server.port).args(["devices", "remove", "My phone"]).output().unwrap();
    assert!(out.status.success());
    phone.until(|value| value["ev"] == "removed").await;
    assert_eq!(server.keys(), "ssh-ed25519 AAAA me@home\n");
    assert!(server.phone().await.ask("auth", json!({ "device": device, "token": token })).await.is_err());
}

#[tokio::test]
async fn a_phone_controls_the_server() {
    let server = Server::start().await;
    let (mut phone, device, token) = server.paired().await;
    let home = server.home.path();
    // A project with Git, a file in it, and what changed.
    let project = phone.ask("project.new", json!({ "name": "Shop" })).await.unwrap();
    let id = project["id"].as_str().unwrap().to_string();
    let folder = project["folder"].as_str().unwrap().to_string();
    assert!(folder.starts_with(home.canonicalize().unwrap().to_str().unwrap()), "{folder}");
    phone.ask("changes", json!({ "project": id })).await.unwrap();
    phone.ask("file.save", json!({ "path": format!("{folder}/src/a.txt"), "text": "one\n" })).await.unwrap();
    assert_eq!(phone.ask("file", json!({ "path": format!("{folder}/src/a.txt") })).await.unwrap()["text"], "one\n");
    assert_eq!(phone.ask("project.find", json!({ "project": id, "text": "a.t" })).await.unwrap(), json!(["src/a.txt"]));
    assert_eq!(phone.ask("changes", json!({ "project": id })).await.unwrap()[0]["path"], "src/a.txt");
    assert_eq!(phone.ask("git", json!({ "project": id })).await.unwrap()["status"]["files"][0]["state"], "new");
    phone.ask("git.commit", json!({ "project": id, "message": "First" })).await.unwrap();
    assert_eq!(phone.ask("git", json!({ "project": id })).await.unwrap()["log"][0]["title"], "First");
    assert!(phone.ask("project.new", json!({ "name": "../../x" })).await.is_err() || !home.join("x").exists());
    assert!(phone.ask("file.delete", json!({ "path": "~/.harnex/data" })).await.is_err());
    // Numbers, as they change.
    phone.ask("on", json!({ "topic": "host" })).await.unwrap();
    assert!(phone.until(|value| value["ev"] == "host").await["state"]["memory_all"].as_u64().unwrap() > 0);
    phone.ask("off", json!({ "topic": "host" })).await.unwrap();
    // A terminal that is still there after the line broke.
    let term = phone.ask("term.new", json!({ "folder": folder, "rows": 30, "cols": 80 })).await.unwrap()["id"].as_str().unwrap().to_string();
    phone.ask("on", json!({ "topic": format!("term:{term}") })).await.unwrap();
    let write = |text: &str| json!({ "i": 0, "m": "term.write", "p": { "id": term, "data": base64::engine::general_purpose::STANDARD.encode(text) } }).to_string();
    for key in "echo he$((1+1))llo\n".chars() { phone.line.send(Message::Text(write(&key.to_string()).into())).await.unwrap() }
    let mut seen = String::new();
    while !seen.contains("he2llo") {
        let value = phone.until(|value| value["ev"] == "term").await;
        seen.push_str(&String::from_utf8_lossy(&base64::engine::general_purpose::STANDARD.decode(value["data"].as_str().unwrap()).unwrap()));
    }
    assert!(seen.contains("echo he$((1+1))llo"), "keys came out of order: {seen}");
    drop(phone);
    let mut phone = server.phone().await;
    let state = phone.ask("auth", json!({ "device": device, "token": token })).await.unwrap()["state"].clone();
    assert_eq!((state["terms"][0]["id"].as_str(), state["projects"][0]["name"].as_str()), (Some(term.as_str()), Some("Shop")));
    let kept = phone.ask("on", json!({ "topic": format!("term:{term}") })).await.unwrap();
    assert!(String::from_utf8_lossy(&base64::engine::general_purpose::STANDARD.decode(kept["data"].as_str().unwrap()).unwrap()).contains("he2llo"));
    phone.ask("term.close", json!({ "id": term })).await.unwrap();
    // A key goes in and never comes out.
    phone.ask("secret.set", json!({ "name": "github", "value": "not-a-real-token" })).await.unwrap();
    let state = phone.ask("state", json!({})).await.unwrap();
    assert!(state["secrets"]["github"] == true && !state.to_string().contains("not-a-real-token"));
    assert!(phone.ask("what", json!({})).await.unwrap_err().contains("older"));
}

#[tokio::test]
async fn a_page_on_the_server_comes_through_the_tunnel() {
    let server = Server::start().await;
    let (mut phone, device, token) = server.paired().await;
    let id = phone.ask("project.new", json!({ "name": "Site" })).await.unwrap();
    std::fs::write(Path::new(id["folder"].as_str().unwrap()).join("index.html"), "<h1>Hello from the server</h1>").unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let app = phone.ask("app.new", json!({ "project": id["id"], "command": format!("python3 -m http.server {port} --bind 127.0.0.1"), "name": "Site" })).await.unwrap();
    let get = async |token: &str, port: u16| {
        let mut line = TcpStream::connect(("127.0.0.1", server.port)).await.unwrap();
        line.write_all(format!("GET /tunnel?port={port} HTTP/1.1\r\nhost: x\r\nconnection: upgrade\r\nupgrade: harnex-tunnel\r\nauthorization: Bearer {device}.{token}\r\n\r\n").as_bytes()).await.unwrap();
        let mut head = vec![];
        while !head.ends_with(b"\r\n\r\n") { head.push(line.read_u8().await.unwrap()) }
        (String::from_utf8(head).unwrap(), line)
    };
    let mut answer = get(&token, port).await;
    for _ in 0..50 { if answer.0.contains(" 101 ") { break } tokio::time::sleep(Duration::from_millis(100)).await; answer = get(&token, port).await; }
    assert!(answer.0.contains(" 101 "), "{}", answer.0);
    answer.1.write_all(b"GET / HTTP/1.0\r\n\r\n").await.unwrap();
    let mut page = String::new();
    answer.1.read_to_string(&mut page).await.unwrap();
    assert!(page.contains("Hello from the server"));
    assert!(get("wrong", port).await.0.contains(" 401 "));
    assert!(get(&token, server.port).await.0.contains(" 400 "));
    let kept = phone.ask("on", json!({ "topic": format!("app:{}", app["id"].as_str().unwrap()) })).await.unwrap();
    assert!(kept.is_string());
    phone.ask("app.stop", json!({ "id": app["id"] })).await.unwrap();
    phone.until(|value| value["ev"] == "app" && value["app"]["running"] == false).await;
    // A web page cannot get in, wherever it is open.
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    let mut ask = format!("ws://127.0.0.1:{}/ws", server.port).into_client_request().unwrap();
    ask.headers_mut().insert("origin", "http://evil.example".parse().unwrap());
    assert!(connect_async(ask).await.is_err());
}
