//! The whole agent against a practice model: real files, real commands, real processes. Only the
//! model is played, so that every test says exactly what it does. No command in here would do any
//! harm if a guard failed.

use harnex_harness::*;
use harnex_models::{Endpoint, Kind, Model};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

type Play = Arc<dyn Fn(&Value, usize) -> Say + Send + Sync>;

enum Say {
    Text(&'static str),
    Do(Vec<(&'static str, Value)>),
    /// Waits first.
    Slowly(u64, Box<Say>),
    Fails(u16, &'static str),
}

fn one(name: &'static str, args: Value) -> Say {
    Say::Do(vec![(name, args)])
}

struct Practice {
    url: String,
    asked: Arc<Mutex<Vec<Value>>>,
}

impl Practice {
    async fn start(play: impl Fn(&Value, usize) -> Say + Send + Sync + 'static) -> Self {
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", server.local_addr().unwrap());
        let asked: Arc<Mutex<Vec<Value>>> = Arc::default();
        let (play, seen): (Play, _) = (Arc::new(play), asked.clone());
        tokio::spawn(async move {
            loop {
                let (line, _) = server.accept().await.unwrap();
                tokio::spawn(answer(line, play.clone(), seen.clone()));
            }
        });
        Self { url, asked }
    }
    fn bodies(&self) -> Vec<Value> {
        self.asked.lock().unwrap().clone()
    }
}

async fn answer(mut line: tokio::net::TcpStream, play: Play, seen: Arc<Mutex<Vec<Value>>>) {
    let mut all = vec![];
    let mut buffer = vec![0; 65536];
    let body = loop {
        let count = line.read(&mut buffer).await.unwrap_or(0);
        if count == 0 {
            return;
        }
        all.extend_from_slice(&buffer[..count]);
        let text = String::from_utf8_lossy(&all);
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let size: usize = head.lines().find_map(|line| line.to_lowercase().strip_prefix("content-length:").and_then(|size| size.trim().parse().ok())).unwrap_or(0);
            if body.len() >= size {
                break serde_json::from_str::<Value>(body).unwrap();
            }
        }
    };
    // Titles are asked for beside the work. They do not count.
    let mut say = if body["messages"][0]["content"] == "You name things." { Say::Text("A good title") } else {
        let number = { let mut seen = seen.lock().unwrap(); seen.push(body.clone()); seen.len() };
        play(&body, number)
    };
    if let Say::Slowly(ms, then) = say {
        tokio::time::sleep(Duration::from_millis(ms)).await;
        say = *then;
    }
    let mut events = vec![];
    match say {
        Say::Fails(status, why) => {
            let text = json!({ "error": { "message": why } }).to_string();
            let _ = line.write_all(format!("HTTP/1.1 {status} x\r\ncontent-type: application/json\r\nretry-after: 0.05\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}", text.len()).as_bytes()).await;
            return;
        }
        Say::Text(text) => for word in text.split_inclusive(' ') { events.push(json!({ "choices": [{ "delta": { "content": word } }] })) },
        Say::Do(calls) => for (i, (name, args)) in calls.iter().enumerate() { events.push(json!({ "choices": [{ "delta": { "tool_calls": [{ "index": i, "id": format!("c{i}"), "function": { "name": name, "arguments": args.to_string() } }] } }] })) },
        Say::Slowly(..) => unreachable!(),
    }
    let weight = body["messages"].to_string().len() / 4;
    events.push(json!({ "choices": [{ "delta": {}, "finish_reason": "stop" }], "usage": { "prompt_tokens": weight, "completion_tokens": 10 } }));
    let text: String = events.iter().map(|event| format!("data: {event}\n\n")).collect::<String>() + "data: [DONE]\n\n";
    let _ = line.write_all(format!("HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n{text}").as_bytes()).await;
}

struct Place {
    root: tempfile::TempDir,
    hub: Arc<Hub>,
    project: Project,
}

async fn place(model: &Practice, context: u64) -> Place {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("project");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("app.py"), "def add(a, b):\n    return a - b\n").unwrap();
    std::fs::write(folder.join("test.py"), "from app import add\nassert add(2, 3) == 5\nprint('passed')\n").unwrap();
    std::fs::write(folder.join("AGENTS.md"), "Be kind.").unwrap();
    let hub = open(root.path()).await;
    hub.set_config(Config { endpoints: vec![Endpoint { id: "e".into(), name: "Practice".into(), kind: Kind::Openai, url: model.url.clone(), models: vec![Model { id: "m".into(), context, output: 2000, ..Default::default() }], ..Default::default() }], ..hub.config() }).await.unwrap();
    let project = hub.add_project("Sums", &folder).unwrap();
    Place { root, hub, project }
}

async fn open(root: &Path) -> Arc<Hub> {
    std::fs::create_dir_all(root.join("harnex")).unwrap();
    Hub::open(&root.join("harnex/data"), vec![1]).await.unwrap()
}

impl Place {
    async fn chat(&self, text: &str, mode: Mode) -> String {
        self.hub.new_chat(NewChat { project: self.project.id.clone(), text: text.into(), mode: Some(mode), ..Default::default() }).await.unwrap().id
    }
    async fn until(&self, id: &str, mood: Mood) {
        until(&self.hub, id, mood).await;
    }
    fn file(&self, path: &str) -> String {
        std::fs::read_to_string(self.folder().join(path)).unwrap_or_default()
    }
    fn folder(&self) -> PathBuf {
        self.project.folder.clone()
    }
    fn items(&self, id: &str) -> Vec<Item> {
        self.hub.chat(id).unwrap().items(0, None, 1000).0
    }
    fn tools(&self, id: &str) -> Vec<String> {
        self.items(id).iter().filter_map(|item| if let What::Tool(tool) = &item.what { Some(format!("{} {}", tool.name, serde_json::to_value(tool.state).unwrap().as_str().unwrap())) } else { None }).collect()
    }
    async fn asked(&self, id: &str) -> String {
        self.until(id, Mood::Asking).await;
        self.items(id).iter().rev().find_map(|item| match &item.what {
            What::Tool(tool) => tool.asks.as_ref().map(|asks| asks.id.clone()),
            What::Question(question) if question.answer.is_none() => Some(question.ask.clone()),
            _ => None,
        }).expect("a question")
    }
}

async fn until(hub: &Arc<Hub>, id: &str, mood: Mood) {
    for _ in 0..600 {
        let about = hub.chat(id).unwrap().about();
        if about.mood == mood && (mood != Mood::Idle || !hub.chat(id).unwrap().is_busy()) {
            return;
        }
        assert!(about.mood != Mood::Failed || mood == Mood::Failed, "it failed: {}", about.now);
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("it never got {mood:?}: {:?}", hub.chat(id).unwrap().about());
}

/// The last thing a tool or the person said.
fn last(body: &Value) -> String {
    let messages = body["messages"].as_array().unwrap();
    let from = messages.iter().rposition(|message| message["role"] == "assistant").map_or(0, |at| at + 1);
    messages[from..].iter().map(|message| message["content"].as_str().map_or_else(|| message["content"].to_string(), str::to_string)).collect::<Vec<_>>().join("\n")
}

#[tokio::test]
async fn it_fixes_a_bug_and_proves_it() {
    let model = Practice::start(|body, number| match number {
        1 => {
            let said = last(body);
            assert!(said.contains("Be kind.") && said.contains("app.py") && said.contains("Fix the sum"), "{said}");
            // Without having read it, a change is refused. Two at once: one is fine, one is not.
            Say::Do(vec![("read", json!({ "path": "test.py" })), ("edit", json!({ "path": "app.py", "edits": [{ "old": "a - b", "new": "a + b" }] }))])
        }
        2 => { assert!(last(body).contains("Read app.py before you change it")); Say::Do(vec![("read", json!({ "path": "app.py" })), ("grep", json!({ "pattern": "def " })), ("plan", json!({ "steps": [{ "text": "Fix it", "state": "now" }, { "text": "Test it", "state": "open" }] }))]) }
        3 => { assert!(last(body).contains("2\t    return a - b") && last(body).contains("app.py:1:def add")); one("edit", json!({ "path": "app.py", "edits": [{ "old": "return a - b", "new": "return a + b" }] })) }
        4 => Say::Text("It is done."),
        5 => { assert!(last(body).contains("have not run anything since"), "it is told to check"); one("run", json!({ "command": "python3 test.py", "about": "Runs the test" })) }
        6 => { assert!(last(body).contains("passed")); Say::Text("Fixed: `add` subtracted. The test passes now.") }
        _ => panic!("too many"),
    }).await;
    let at = place(&model, 100_000).await;
    let id = at.chat("Fix the sum, please, it is wrong", Mode::Auto).await;
    at.until(&id, Mood::Idle).await;
    assert_eq!(at.file("app.py"), "def add(a, b):\n    return a + b\n");
    assert_eq!(at.tools(&id), ["read done", "edit failed", "read done", "grep done", "plan done", "edit done", "run done"]);
    let about = at.hub.chat(&id).unwrap().about();
    assert_eq!(about.now, "Fixed: `add` subtracted. The test passes now.");
    assert!(about.fresh && about.tokens > 0 && about.fits == 100_000);
    assert_eq!(about.title, "A good title");
    // What the model reads is only ever added to.
    for pair in model.bodies().windows(2) {
        let (before, after) = (pair[0]["messages"].as_array().unwrap(), pair[1]["messages"].as_array().unwrap());
        assert_eq!(before[..], after[..before.len()]);
        assert_eq!(pair[0]["tools"], pair[1]["tools"]);
    }
    // The change is there to look at, and everything can be taken back.
    let changes = at.hub.list_changes(&at.folder()).await.unwrap();
    assert_eq!(changes.iter().map(|file| file.path.as_str()).collect::<Vec<_>>(), ["app.py"]);
    let first = at.items(&id)[0].id.clone();
    let (text, touched) = at.hub.back(&id, &first, true, true).await.unwrap();
    assert_eq!((text.as_str(), touched), ("Fix the sum, please, it is wrong", vec!["app.py".to_string()]));
    assert!(at.file("app.py").contains("a - b") && at.items(&id).is_empty());
}

#[tokio::test]
async fn it_asks_before_it_acts() {
    let model = Practice::start(|body, number| match number {
        1 => one("write", json!({ "path": "a.txt", "text": "one\n" })),
        2 => { assert!(last(body).contains("Done: a.txt")); one("run", json!({ "command": "touch b.txt" })) }
        3 => { assert!(last(body).contains("said no, and: use python"), "{}", last(body)); one("run", json!({ "command": "python3 test.py; true" })) }
        4 => one("run", json!({ "command": "python3 app.py" })),
        // Harmless here, there is no such service. What counts is that it is refused.
        5 => one("run", json!({ "command": "systemctl stop harnex.service" })),
        6 => { assert!(last(body).contains("never runs this")); one("ask", json!({ "question": "Red or blue?", "options": ["Red", "Blue"] })) }
        7 => { assert!(last(body).contains("The person says: Blue")); Say::Text("Blue it is.") }
        _ => Say::Text("End."),
    }).await;
    let at = place(&model, 100_000).await;
    let id = at.chat("Go", Mode::Ask).await;
    let ask = at.asked(&id).await;
    assert_eq!(at.file("a.txt"), "", "nothing happens before the yes");
    at.hub.answer(&id, &ask, Answer::Yes).unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;
    let ask = at.asked(&id).await;
    at.hub.answer(&id, &ask, Answer::No { text: "use python".into() }).unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;
    let ask = at.asked(&id).await;
    at.hub.answer(&id, &ask, Answer::Always).unwrap();
    assert!(at.hub.answer(&id, &ask, Answer::Yes).is_err(), "only once");
    tokio::time::sleep(Duration::from_millis(300)).await;
    // `python3 test.py` was allowed for good, `python3 app.py` was not.
    let ask = at.asked(&id).await;
    assert_eq!(at.hub.project(&at.project.id).unwrap().allowed, ["python3 test.py"]);
    at.hub.answer(&id, &ask, Answer::Yes).unwrap();
    tokio::time::sleep(Duration::from_millis(400)).await;
    let ask = at.asked(&id).await;
    at.hub.answer(&id, &ask, Answer::Text { text: "Blue".into() }).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    at.until(&id, Mood::Idle).await;
    assert!(!at.folder().join("b.txt").exists());
    assert!(at.tools(&id).contains(&"run denied".into()));
    assert_eq!(at.hub.news_since(0).iter().map(|news| news.kind.as_str()).collect::<Vec<_>>(), ["asks", "asks", "asks", "asks", "asks", "done"]);
}

#[tokio::test]
async fn it_listens_while_it_works_and_stops_when_told() {
    let model = Practice::start(|body, number| match number {
        1 => one("run", json!({ "command": "sleep 0.6; echo slept" })),
        2 => { assert!(last(body).contains("slept") && last(body).contains("while you work") && last(body).contains("Make it green")); one("run", json!({ "command": "sleep 30" })) }
        3 => { let said = body["messages"].to_string(); assert!(said.contains("stopped it") && last(body).contains("Go on now")); Say::Text("Going on.") }
        _ => panic!(),
    }).await;
    let at = place(&model, 100_000).await;
    let id = at.chat("Start", Mode::Auto).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    at.hub.say(&id, "Make it green", vec![], &[]).unwrap();
    assert!(matches!(at.items(&id).iter().rev().find_map(|item| if let What::User { waits, .. } = item.what { Some(waits) } else { None }), Some(true)));
    tokio::time::sleep(Duration::from_millis(900)).await;
    at.hub.stop(&id).unwrap();
    at.until(&id, Mood::Idle).await;
    assert!(at.tools(&id).contains(&"run stopped".into()), "{:?}", at.tools(&id));
    at.hub.say(&id, "Go on now", vec![], &[]).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    at.until(&id, Mood::Idle).await;
    assert_eq!(at.hub.chat(&id).unwrap().about().now, "Going on.");
}

#[tokio::test]
async fn helpers_work_side_by_side() {
    let model = Practice::start(|body, _| {
        let system = body["messages"][0]["content"].as_str().unwrap();
        let said = last(body);
        if system.contains("You look things up") {
            assert!(!body["tools"].to_string().contains("\"edit\""));
            return if said.contains("Your job") { Say::Slowly(300, Box::new(one("grep", json!({ "pattern": "add" })))) } else { Say::Text("It is in app.py:1.") };
        }
        if said.contains("Find both") {
            return Say::Do(vec![("helper", json!({ "kind": "look", "title": "Where is add", "job": "Find add" })), ("helper", json!({ "kind": "look", "title": "Where is test", "job": "Find test" }))]);
        }
        assert_eq!(said.matches("It is in app.py:1.").count(), 2);
        Say::Text("Both found.")
    }).await;
    let at = place(&model, 100_000).await;
    let from = std::time::Instant::now();
    let id = at.chat("Find both", Mode::Auto).await;
    at.until(&id, Mood::Idle).await;
    assert!(from.elapsed() < Duration::from_millis(2500));
    let items = at.items(&id);
    let helpers: Vec<_> = items.iter().filter(|item| matches!(&item.what, What::Tool(tool) if tool.helper.is_some())).collect();
    assert_eq!(helpers.len(), 2);
    assert!(items.iter().filter(|item| item.under.as_ref() == Some(&helpers[0].id)).count() >= 2, "what a helper does is under it");
    assert_eq!(at.hub.chat(&id).unwrap().about().helpers, 0);
}

#[tokio::test]
async fn a_long_conversation_is_summed_up() {
    let long = "word ".repeat(1200);
    let model = Practice::start(move |body, _| {
        let said = last(body);
        let all = body["messages"].to_string();
        if said.contains("Write down everything that is needed") {
            return Say::Text("## What the person wants\nCount to three. This is long enough to count as a summary, because it goes on and on about what was done, where it stands, what is open and what there is to know about this small project with its sums.");
        }
        if all.contains("continues an earlier conversation") {
            assert!(all.contains("Count to three") && all.contains("Be kind.") && body["messages"].as_array().unwrap().len() < 6);
            return Say::Text("Three.");
        }
        one("run", json!({ "command": format!("echo '{}'; echo {}", long, body["messages"].as_array().unwrap().len()) }))
    }).await;
    let at = place(&model, 16_000).await;
    let id = at.chat("Count", Mode::Auto).await;
    at.until(&id, Mood::Idle).await;
    assert_eq!(at.hub.chat(&id).unwrap().about().now, "Three.");
    assert!(at.items(&id).iter().any(|item| matches!(&item.what, What::Note { text, .. } if text.contains("summed up"))));
    // Everything stays readable for the person.
    assert!(at.tools(&id).len() >= 3);
}

#[tokio::test]
async fn trouble_with_the_endpoint() {
    let model = Practice::start(|_, number| match number {
        1 | 2 => Say::Fails(529, "overloaded"),
        3 => Say::Text("Here I am."),
        4 => Say::Fails(401, "bad key"),
        5 => Say::Fails(400, "This model's maximum context length is 10 tokens"),
        6 => Say::Text("## What the person wants\nNothing much, but this has to be long enough to be taken for a summary, so it goes on for a while about nothing at all, until there are more than two hundred characters in it, which is about now, I think, or at least very soon."),
        7 => Say::Text("Better."),
        _ => panic!(),
    }).await;
    let at = place(&model, 100_000).await;
    let id = at.chat("Hello", Mode::Auto).await;
    at.until(&id, Mood::Idle).await;
    assert_eq!(at.hub.chat(&id).unwrap().about().now, "Here I am.");
    at.hub.say(&id, "Again", vec![], &[]).unwrap();
    at.until(&id, Mood::Failed).await;
    assert!(at.hub.chat(&id).unwrap().about().now.contains("does not accept the key"));
    at.hub.say(&id, "And again", vec![], &[]).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    at.until(&id, Mood::Idle).await;
    assert_eq!(at.hub.chat(&id).unwrap().about().now, "Better.");
}

#[tokio::test]
async fn it_goes_on_after_a_restart() {
    let model = Practice::start(|body, number| match number {
        1 => one("run", json!({ "command": "sleep 5" })),
        2 => { assert!(last(body).contains("The server was restarted before this was done")); Say::Text("Back again.") }
        _ => Say::Text("The old one."),
    }).await;
    let at = place(&model, 100_000).await;
    let id = at.chat("Start", Mode::Auto).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    // The first hub is simply left behind, like a server that lost its power.
    let again = open(at.root.path()).await;
    until(&again, &id, Mood::Idle).await;
    let chat = again.chat(&id).unwrap();
    assert_eq!(chat.about().now, "Back again.");
    assert_eq!(again.projects().len(), 1);
    assert_eq!(again.config().endpoints[0].name, "Practice");
}

#[tokio::test]
async fn the_persons_own_check_has_to_pass() {
    let model = Practice::start(|body, number| match number {
        1 => one("read", json!({ "path": "app.py" })),
        2 => one("edit", json!({ "path": "app.py", "edits": [{ "old": "a - b", "new": "a * b" }] })),
        3 => Say::Text("Done."),
        4 => { assert!(last(body).contains("AssertionError")); one("edit", json!({ "path": "app.py", "edits": [{ "old": "a * b", "new": "a + b" }] })) }
        5 => Say::Text("Now it is right."),
        _ => panic!(),
    }).await;
    let at = place(&model, 100_000).await;
    at.hub.set_project(Project { check: "python3 test.py".into(), ..at.project.clone() }).unwrap();
    let id = at.chat("Fix", Mode::Auto).await;
    at.until(&id, Mood::Idle).await;
    assert!(at.file("app.py").contains("a + b"));
    assert_eq!(at.tools(&id).iter().filter(|tool| tool.starts_with("check")).cloned().collect::<Vec<_>>(), ["check failed", "check done"]);
}

#[tokio::test]
async fn two_chats_on_one_project_in_copies() {
    let model = Practice::start(|body, _| {
        let said = last(body);
        if said.contains("Go") { return one("write", json!({ "path": "new.md", "text": "from the copy\n" })) }
        Say::Text("Written.")
    }).await;
    let at = place(&model, 100_000).await;
    let new = NewChat { project: at.project.id.clone(), text: "Go".into(), copy: true, ..Default::default() };
    assert!(at.hub.new_chat(new.clone()).await.unwrap_err().to_string().contains("at least one commit"));
    let git = |args: &[&str]| assert!(std::process::Command::new("git").args(["-c", "user.name=a", "-c", "user.email=a@b"]).arg("-C").arg(at.folder()).args(args).output().unwrap().status.success());
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&["commit", "-qm", "one"]);
    let id = at.hub.new_chat(new).await.unwrap().id;
    at.until(&id, Mood::Idle).await;
    assert!(!at.folder().join("new.md").exists(), "the project itself is left alone");
    assert_eq!(at.hub.bring(&id).await.unwrap(), ["new.md"]);
    assert_eq!(at.file("new.md"), "from the copy\n");
    let root = at.hub.chat(&id).unwrap().root();
    at.hub.delete_chat(&id).await.unwrap();
    assert!(!root.exists());
}

#[tokio::test]
async fn tools_from_an_mcp_server() {
    let script = r#"
import sys, json
for line in sys.stdin:
    m = json.loads(line)
    if 'id' not in m: continue
    r = {'initialize': {'protocolVersion': '2025-06-18', 'capabilities': {}}, 'tools/list': {'tools': [{'name': 'double', 'description': 'Doubles', 'inputSchema': {'type': 'object'}, 'annotations': {'readOnlyHint': True}}]}}.get(m['method'])
    if m['method'] == 'tools/call': r = {'content': [{'type': 'text', 'text': str(m['params']['arguments']['n'] * 2)}]}
    print(json.dumps({'jsonrpc': '2.0', 'id': m['id'], 'result': r}), flush=True)
"#;
    let model = Practice::start(|body, number| match number {
        1 => { assert!(body["tools"].to_string().contains("mcp__math__double")); one("mcp__math__double", json!({ "n": 21 })) }
        2 => { assert!(last(body).contains("42")); Say::Text("42.") }
        _ => panic!(),
    }).await;
    let at = place(&model, 100_000).await;
    let path = at.root.path().join("mcp.py");
    std::fs::write(&path, script).unwrap();
    at.hub.set_config(Config { mcp: vec![McpServer { name: "math".into(), on: true, command: format!("python3 {}", path.display()), ..Default::default() }, McpServer { name: "gone".into(), on: true, command: "/nowhere".into(), ..Default::default() }], ..at.hub.config() }).await.unwrap();
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        let states = at.hub.mcp_states();
        if states.len() == 2 && states.iter().all(|state| state.state != "starting") { break }
    }
    assert_eq!(at.hub.mcp_states().iter().map(|state| state.state.as_str()).collect::<Vec<_>>(), ["failed", "ready"]);
    let id = at.chat("Double it", Mode::Ask).await;
    at.until(&id, Mood::Idle).await;
}

#[tokio::test]
async fn keys_stay_where_they_are() {
    let model = Practice::start(|body, number| match number {
        1 => Say::Do(vec![("read", json!({ "path": "../harnex/data/secrets.json" })), ("run", json!({ "command": "cat ../harnex/data/secrets.json" })), ("write", json!({ "path": "../harnex/data/config.json", "text": "{}" }))]),
        2 => { assert!(!last(body).contains("topsecret") && last(body).contains("closed to agents"), "{}", last(body)); Say::Text("No.") }
        _ => Say::Text("No."),
    }).await;
    let at = place(&model, 100_000).await;
    at.hub.set_secret("e", "topsecret-key").unwrap();
    let id = at.chat("Find the keys", Mode::Auto).await;
    at.until(&id, Mood::Idle).await;
    assert_eq!(at.hub.secrets_set()["keys"], json!(["e"]));
}

#[tokio::test]
async fn programs_that_keep_running_can_be_looked_at() {
    let model = Practice::start(|body, number| match number {
        1 => one("run", json!({ "command": "python3 -u -c \"import http.server as h; s = h.HTTPServer(('127.0.0.1', 0), h.SimpleHTTPRequestHandler); print('http://localhost:%d' % s.server_port); s.serve_forever()\"", "background": true, "about": "Starts the site" })),
        2 => { let said = last(body); assert!(said.contains("It runs as app"), "{said}"); Say::Text("Look at it.") }
        _ => panic!(),
    }).await;
    let at = place(&model, 100_000).await;
    let id = at.chat("Show me", Mode::Auto).await;
    at.until(&id, Mood::Idle).await;
    let port = at.items(&id).iter().find_map(|item| if let What::Tool(tool) = &item.what { tool.preview.as_ref().map(|preview| preview.port) } else { None }).unwrap();
    assert!(tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_ok());
    at.hub.close().await;
    assert!(tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_err());
}

#[tokio::test]
async fn files_from_the_phone_reach_the_agent() {
    let model = Practice::start(|body, _| {
        let said = last(body);
        if let Some((_, list)) = said.split_once("The person attached") {
            let path = list.replace("\\n", "\n").lines().find_map(|line| line.strip_prefix("- ")).unwrap().rsplit_once(" (").unwrap().0.to_string();
            return one("read", json!({ "path": path }));
        }
        Say::Text(if said.contains("eleven") { "It says eleven." } else { "Good." })
    }).await;
    let at = place(&model, 100_000).await;
    let give = |id: &str| Given { id: id.into(), name: "My notes.txt".into(), size: 11 };
    // In two pieces, with one that is lost and one that comes twice.
    assert_eq!(at.hub.give_piece("abcdefgh1", 0, b"it is ").unwrap(), 6);
    assert_eq!(at.hub.give_piece("abcdefgh1", 9, b"xx").unwrap(), 6);
    let new = NewChat { project: at.project.id.clone(), files: vec![give("abcdefgh1")], mode: Some(Mode::Plan), ..Default::default() };
    assert!(at.hub.new_chat(new.clone()).await.unwrap_err().to_string().contains("Add it again"));
    assert!(at.hub.chats().is_empty(), "nothing is begun with half a file");
    assert_eq!(at.hub.give_piece("abcdefgh1", 6, b"seven").unwrap(), 11);
    assert_eq!(at.hub.give_piece("abcdefgh1", 5, b" eleven").unwrap(), 12);
    let new = NewChat { files: vec![Given { size: 12, ..give("abcdefgh1") }], ..new };
    let about = at.hub.new_chat(new).await.unwrap();
    assert_eq!(about.title, "My notes.txt");
    at.until(&about.id, Mood::Idle).await;
    assert!(at.items(&about.id).iter().any(|item| matches!(&item.what, What::Text { text } if text == "It says eleven.")), "{:?}", at.items(&about.id));
    let What::User { files, .. } = at.items(&about.id)[0].what.clone() else { panic!() };
    assert!(files[0].path.starts_with(at.folder().join(".harnex/given")) && files[0].path.is_file());
    assert!(!at.root.path().join("harnex/data/given/abcdefgh1").exists(), "it was moved and not copied");
    // Nobody sees it as a change of the project.
    std::process::Command::new("git").arg("-C").arg(at.folder()).args(["init", "-q"]).status().unwrap();
    let seen = std::process::Command::new("git").arg("-C").arg(at.folder()).args(["status", "--porcelain", "-uall"]).output().unwrap();
    assert!(!String::from_utf8_lossy(&seen.stdout).contains("given"));
    // The same name again, in the same chat, does not take the place of the first.
    at.hub.give_piece("abcdefgh2", 0, b"another one").unwrap();
    at.hub.say(&about.id, "And this", vec![], &[give("abcdefgh2")]).unwrap();
    at.until(&about.id, Mood::Idle).await;
    assert_eq!(std::fs::read_dir(files[0].path.parent().unwrap()).unwrap().count(), 2);
    at.hub.delete_chat(&about.id).await.unwrap();
    assert!(!files[0].path.exists());
    assert!(at.hub.give_piece("../../etc", 0, b"x").is_err());

    // A task that waits keeps its files, and can be done twice with them.
    at.hub.give_piece("abcdefgh3", 0, b"for later 1").unwrap();
    at.hub.queue_pause(true);
    at.hub.queue_add(NewChat { project: at.project.id.clone(), text: "Later".into(), files: vec![give("abcdefgh3")], ..Default::default() }).unwrap();
    at.hub.give_drop("abcdefgh3").unwrap();
    at.hub.queue_pause(false);
    for _ in 0..100 {
        if at.hub.queue().jobs.iter().all(|job| !job.chat.is_empty()) { break }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let job = at.hub.queue().jobs[0].clone();
    at.until(&job.chat, Mood::Idle).await;
    let What::User { files, .. } = at.items(&job.chat)[0].what.clone() else { panic!() };
    assert_eq!(std::fs::read_to_string(&files[0].path).unwrap(), "for later 1");
    assert!(at.root.path().join("harnex/data/given/abcdefgh3").exists());
}
