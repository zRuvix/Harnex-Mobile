//! Working with an agent of others, against one that is played by a script: the same protocol the
//! real ones speak, and every answer known beforehand.

use harnex_harness::*;
use serde_json::{Value, json};
use std::{path::Path, sync::Arc, time::Duration};

const AGENT: &str = r#"#!/usr/bin/env python3
import json, os, sys, threading, time
out = threading.Lock()
def send(m):
    with out: sys.stdout.write(json.dumps({"jsonrpc": "2.0", **m}) + "\n"); sys.stdout.flush()
def tell(s, u): send({"method": "session/update", "params": {"sessionId": s, "update": u}})
def say(s, t): tell(s, {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": t}})
log = open(os.environ["LOG"], "a")
mode, model, number, waits, stop = "default", "small", 0, {}, threading.Event()
def options(): return [{"id": "model", "name": "Model", "category": "model", "currentValue": model, "options": [{"value": "small", "name": "Small one"}, {"value": "large", "name": "Large one"}]},
                       {"id": "mode", "name": "Mode", "category": "mode", "currentValue": mode, "options": [{"value": "default", "name": "Default"}, {"value": "plan", "name": "Plan"}]}]
def ask(s, call):
    global number
    number += 1
    mine, waits[number] = number, threading.Event()
    send({"id": mine, "method": "session/request_permission", "params": {"sessionId": s, "toolCall": call, "options": [{"optionId": "yes", "kind": "allow_once"}, {"optionId": "no", "kind": "reject_once"}]}})
    waits[mine].wait()
    return waits[mine].said == "yes"
def turn(id, s, p):
    text = "\n".join(b.get("text", "") for b in p)
    log.write(json.dumps({"text": text, "mode": mode, "model": model, "session": s}) + "\n"); log.flush()
    last = text.strip().splitlines()[-1]
    if "limit" in last and not os.path.exists(os.environ["LOG"] + ".free"):
        return send({"id": id, "error": {"code": -32003, "message": "Usage limit reached", "data": {"resetsAt": "2100-01-01T00:00:00Z"}}})
    if last == "sleep":
        stop.wait(20)
        return send({"id": id, "result": {"stopReason": "cancelled"}})
    if last == "edit":
        call = {"toolCallId": "e1", "title": "Edit a.txt", "kind": "edit", "locations": [{"path": os.getcwd() + "/a.txt"}], "content": [{"type": "diff", "path": os.getcwd() + "/a.txt", "oldText": "one\n", "newText": "two\n"}]}
        tell(s, {"sessionUpdate": "tool_call", "status": "pending", **call})
        if ask(s, call):
            open("a.txt", "w").write("two\n")
            tell(s, {"sessionUpdate": "tool_call_update", "toolCallId": "e1", "status": "completed"})
            say(s, "Changed it.")
        else:
            tell(s, {"sessionUpdate": "tool_call_update", "toolCallId": "e1", "status": "failed"})
            say(s, "Left it.")
    elif last.startswith("run "):
        call = {"toolCallId": "r1", "title": last[4:], "kind": "execute", "rawInput": {"command": last[4:]}}
        tell(s, {"sessionUpdate": "tool_call", "status": "pending", **call})
        ok = ask(s, call)
        tell(s, {"sessionUpdate": "tool_call_update", "toolCallId": "r1", "status": "completed" if ok else "failed", "content": [{"type": "content", "content": {"type": "text", "text": "fine"}}]})
        say(s, "Ran." if ok else "Not run.")
    else:
        tell(s, {"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "Hm."}})
        tell(s, {"sessionUpdate": "plan", "entries": [{"content": "Think", "status": "completed"}, {"content": "Do", "status": "in_progress"}]})
        say(s, "You said: "); say(s, last)
    tell(s, {"sessionUpdate": "usage_update", "used": 500, "size": 1000, "cost": {"amount": 0.25, "currency": "USD"}})
    send({"id": id, "result": {"stopReason": "end_turn", "usage": {"inputTokens": 100, "outputTokens": 20}}})
for line in sys.stdin:
    m = json.loads(line)
    id, method, p = m.get("id"), m.get("method"), m.get("params", {})
    if method is None: w = waits[id]; w.said = m["result"]["outcome"].get("optionId"); w.set()
    elif method == "initialize": send({"id": id, "result": {"protocolVersion": 1, "agentInfo": {"name": "Fake", "version": "1.0"}, "authMethods": [], "agentCapabilities": {"promptCapabilities": {"image": True}, "sessionCapabilities": {"resume": {}}, "quota": {}}}})
    elif method == "quota/status": send({"id": id, "result": {"pools": [{"poolId": "p", "label": "Pro", "meters": [{"meterId": "a", "label": "x", "usedPercent": 40, "window": "PT5H"}]}]}})
    elif method == "session/new":
        if os.path.exists(os.environ["LOG"] + ".out"): send({"id": id, "error": {"code": -32000, "message": "Authentication required"}})
        else:
            log.write(json.dumps({"new": p}) + "\n"); log.flush()
            send({"id": id, "result": {"sessionId": f"s{os.getpid()}", "configOptions": options()}})
    elif method == "session/resume": log.write(json.dumps({"resume": p["sessionId"]}) + "\n"); log.flush(); send({"id": id, "result": {"configOptions": options()}})
    elif method == "session/set_config_option":
        if p["configId"] == "mode": mode = p["value"]
        else: model = p["value"]
        send({"id": id, "result": {"configOptions": options()}})
    elif method == "session/prompt": threading.Thread(target=turn, args=(id, p["sessionId"], p["prompt"]), daemon=True).start()
    elif method == "session/cancel": stop.set()
    elif id is not None: send({"id": id, "error": {"code": -32601, "message": "no"}})
"#;

struct Place {
    root: tempfile::TempDir,
    hub: Arc<Hub>,
    project: Project,
}

async fn place() -> Place {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("project");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("a.txt"), "one\n").unwrap();
    let program = root.path().join("fake");
    std::fs::write(&program, AGENT).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let hub = open(root.path()).await;
    let mut config = hub.config();
    config.about = "Speak kindly.".into();
    config.mcp = vec![McpServer { name: "notes".into(), on: true, command: "notes-server --quiet 'a b'".into(), ..Default::default() }];
    for id in ["goose", "kiro"] {
        let mut hired = Hired::default();
        hired.setup.program = program.display().to_string();
        hired.setup.env.insert("LOG".into(), root.path().join(id).display().to_string());
        config.agents.insert(id.into(), hired);
    }
    hub.set_config(config).await.unwrap();
    let project = hub.add_project("Words", &folder).unwrap();
    Place { root, hub, project }
}

async fn open(root: &Path) -> Arc<Hub> {
    Hub::open(&root.join("harnex/data"), vec![1]).await.unwrap()
}

impl Place {
    async fn chat(&self, agent: &str, text: &str, mode: Mode) -> String {
        self.hub.new_chat(NewChat { project: self.project.id.clone(), agent: Some(agent.into()), text: text.into(), mode: Some(mode), ..Default::default() }).await.unwrap().id
    }
    async fn until(&self, id: &str, mood: Mood) -> About {
        for _ in 0..600 {
            let about = self.hub.chat(id).unwrap().about();
            if about.mood == mood && (mood == Mood::Asking || !self.hub.chat(id).unwrap().is_busy()) {
                return about;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("{:?} never came: {:#?}", mood, self.items(id))
    }
    fn items(&self, id: &str) -> Vec<Item> {
        self.hub.chat(id).unwrap().items(0, None, 1000).0
    }
    fn texts(&self, id: &str) -> Vec<String> {
        self.items(id).into_iter().filter_map(|item| if let What::Text { text } = item.what { Some(text) } else { None }).collect()
    }
    fn log(&self, agent: &str) -> Vec<Value> {
        std::fs::read_to_string(self.root.path().join(agent)).unwrap_or_default().lines().map(|line| serde_json::from_str(line).unwrap()).collect()
    }
    fn answer(&self, id: &str, answer: Value) {
        let ask = self.items(id).into_iter().rev().find_map(|item| if let What::Tool(tool) = item.what { tool.asks } else { None }).unwrap();
        self.hub.answer(id, &ask.id, serde_json::from_value(answer).unwrap()).unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn it_talks_and_is_counted() {
    let at = place().await;
    let id = at.chat("goose", "Hello", Mode::Auto).await;
    let about = at.until(&id, Mood::Idle).await;
    assert_eq!(at.texts(&id), ["You said: Hello"]);
    assert!(at.items(&id).iter().any(|item| matches!(&item.what, What::Thinking { text, .. } if text == "Hm.")));
    assert_eq!((about.tokens, about.cost, about.filled, about.fits, about.model.as_str(), about.plan.len()), (120, 0.25, 500, 1000, "Small one", 2));
    // The same rules and servers as for Harnex's own agent.
    let log = at.log("goose");
    assert_eq!(log[0]["new"]["mcpServers"][0]["args"], json!(["--quiet", "a b"]));
    assert!(log[1]["text"].as_str().unwrap().contains("Speak kindly."));
    // It goes on in the same conversation, and hears no rules twice.
    at.hub.hand_over(&id, None, [("model".to_string(), "large".to_string())].into(), None).await.unwrap();
    at.hub.set_chat(&id, None, None, Some(Mode::Plan), None, None).unwrap();
    at.hub.say(&id, "More", vec![], &[]).unwrap();
    let about = at.until(&id, Mood::Idle).await;
    let log = at.log("goose");
    assert_eq!((log[2]["model"].as_str(), log[2]["mode"].as_str(), about.model.as_str()), (Some("large"), Some("plan"), "Large one"));
    assert_eq!(log[2]["session"], log[1]["session"]);
    assert_eq!(log[2]["text"], "More");
    assert_eq!(about.tokens, 240);
    let usage = at.hub.usage_since(0, 0);
    assert_eq!((usage["agents"]["goose"]["asked"].as_u64(), usage["agents"]["goose"]["cost"].as_f64()), (Some(2), Some(0.25)));
    // After a restart it still knows it.
    at.hub.close().await;
    let hub = open(at.root.path()).await;
    let at = Place { hub, ..at };
    at.hub.say(&id, "Again", vec![], &[]).unwrap();
    at.until(&id, Mood::Idle).await;
    let log = at.log("goose");
    assert_eq!(log[log.len() - 2]["resume"], log[1]["session"]);
    assert_eq!(log[log.len() - 1]["text"], "Again");
    let plan = at.hub.plan_of("goose", true).await.unwrap().limits.unwrap();
    assert_eq!((plan[0].name.as_str(), plan[0].used), ("5 hours", 40.0));
}

#[tokio::test(flavor = "multi_thread")]
async fn it_asks_by_the_same_rules() {
    let at = place().await;
    let file = at.project.folder.join("a.txt");
    // Asking: the person decides, and sees what would change.
    let id = at.chat("goose", "edit", Mode::Ask).await;
    at.until(&id, Mood::Asking).await;
    let news = at.hub.news_since(0).pop().unwrap();
    assert_eq!((news.kind.as_str(), news.wants.as_str(), news.ask.is_empty()), ("asks", "yes", false));
    let tool = at.items(&id).into_iter().find_map(|item| if let What::Tool(tool) = item.what { Some(tool) } else { None }).unwrap();
    assert_eq!((tool.name.as_str(), tool.changes[0].path.as_str(), tool.changes[0].added), ("edit", "a.txt", 1));
    at.answer(&id, json!({ "say": "no" }));
    at.until(&id, Mood::Idle).await;
    assert_eq!((std::fs::read_to_string(&file).unwrap().as_str(), at.texts(&id)[0].as_str()), ("one\n", "Left it."));
    // Free inside the project.
    let id = at.chat("goose", "edit", Mode::Auto).await;
    at.until(&id, Mood::Idle).await;
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "two\n");
    // And it can be taken back.
    let first = at.items(&id).into_iter().find(|item| matches!(item.what, What::User { .. })).unwrap();
    at.hub.back(&id, &first.id, true, true).await.unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\n");
    assert!(at.items(&id).is_empty());
    // Looking is free, more than that is asked about, and the end of the server is never allowed.
    for (command, mode, wanted) in [("ls -la", Mode::Auto, "Ran."), ("mkfs.ext4 /dev/nothing", Mode::Full, "Not run."), ("npm test", Mode::Plan, "Not run."), ("npm test", Mode::Full, "Ran.")] {
        let id = at.chat("goose", &format!("run {command}"), mode).await;
        at.until(&id, Mood::Idle).await;
        assert_eq!(at.texts(&id), [wanted], "{command}");
    }
    let id = at.chat("goose", "run npm test", Mode::Auto).await;
    at.until(&id, Mood::Asking).await;
    at.answer(&id, json!({ "say": "always" }));
    at.until(&id, Mood::Idle).await;
    let id = at.chat("goose", "run npm test -- one", Mode::Auto).await;
    at.until(&id, Mood::Idle).await;
    assert_eq!(at.texts(&id), ["Ran."]);
}

#[tokio::test(flavor = "multi_thread")]
async fn another_one_takes_over_and_knows_what_was_said() {
    let at = place().await;
    // A chat that belongs to nothing has a folder of its own.
    let id = at.hub.new_chat(NewChat { agent: Some("goose".into()), text: "My number is seven".into(), ..Default::default() }).await.unwrap().id;
    at.until(&id, Mood::Idle).await;
    let root = at.hub.chat(&id).unwrap().root();
    assert!(root.starts_with(at.hub.copies_folder()) && root != at.project.folder);
    at.hub.hand_over(&id, Some("kiro".into()), Default::default(), None).await.unwrap();
    at.hub.say(&id, "What was it?", vec![], &[]).unwrap();
    at.until(&id, Mood::Idle).await;
    let heard = at.log("kiro").last().unwrap()["text"].as_str().unwrap().to_string();
    assert!(heard.contains("Person: My number is seven") && heard.contains("You are Kiro now") && heard.ends_with("What was it?"), "{heard}");
    // The first one comes back and hears only what it missed.
    at.hub.hand_over(&id, Some("goose".into()), Default::default(), Some(at.project.id.clone())).await.unwrap();
    assert_eq!(at.hub.chat(&id).unwrap().root(), at.project.folder);
    at.hub.say(&id, "And now?", vec![], &[]).unwrap();
    at.until(&id, Mood::Idle).await;
    let heard = at.log("goose").last().unwrap()["text"].as_str().unwrap().to_string();
    assert!(heard.contains("What was it?") && heard.ends_with("And now?"));
    at.hub.delete_chat(&id).await.unwrap();
    assert!(!root.exists() && at.project.folder.exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn limits_stops_and_missing_accounts() {
    let at = place().await;
    let id = at.chat("goose", "limit", Mode::Auto).await;
    let about = at.until(&id, Mood::Limited).await;
    assert!(about.resume_at.is_some() && at.hub.news_since(0).last().unwrap().kind == "limit");
    std::fs::write(at.root.path().join("goose.free"), "").unwrap();
    at.hub.again(&id).unwrap();
    let about = at.until(&id, Mood::Idle).await;
    assert_eq!(about.resume_at, None);
    assert!(at.texts(&id)[0].starts_with("You said:"));
    // Stopped by the person.
    let id = at.chat("goose", "sleep", Mode::Auto).await;
    tokio::time::sleep(Duration::from_millis(900)).await;
    at.hub.stop(&id).unwrap();
    assert_eq!(at.until(&id, Mood::Idle).await.now, "Stopped");
    // Nobody is signed in: what was said is not lost.
    std::fs::write(at.root.path().join("kiro.out"), "").unwrap();
    let id = at.chat("kiro", "Hello", Mode::Auto).await;
    assert!(at.until(&id, Mood::Failed).await.now.contains("Sign in to Kiro first"));
    let state = |id: &str| at.hub.agents().into_iter().find(|agent| agent["id"] == id).unwrap()["state"].clone();
    assert_eq!((state("kiro"), state("goose")), (json!("sign_in"), json!("ready")));
    std::fs::remove_file(at.root.path().join("kiro.out")).unwrap();
    at.hub.again(&id).unwrap();
    at.until(&id, Mood::Idle).await;
    assert_eq!(at.texts(&id), ["You said: Hello"]);
    // Turned off is off.
    let mut hired = at.hub.config().agents["kiro"].clone();
    hired.off = true;
    at.hub.set_agent("kiro", hired, None).await.unwrap();
    let refused = at.hub.new_chat(NewChat { agent: Some("kiro".into()), text: "Hi".into(), ..Default::default() }).await.unwrap_err();
    assert!(refused.to_string().contains("turned off"));
    at.hub.check_agent("goose").await.unwrap();
    let goose = at.hub.agents().into_iter().find(|agent| agent["id"] == "goose").unwrap();
    assert_eq!((goose["options"].as_array().unwrap().len(), goose["options"][0]["kind"].as_str()), (1, Some("model")));
}

#[tokio::test(flavor = "multi_thread")]
async fn tasks_wait_for_their_turn() {
    let at = place().await;
    let new = |text: &str| NewChat { project: at.project.id.clone(), agent: Some("goose".into()), text: text.into(), mode: Some(Mode::Auto), ..Default::default() };
    at.hub.queue_pause(true);
    for text in ["one", "sleep", "three"] {
        at.hub.queue_add(new(text)).unwrap();
    }
    let ids: Vec<String> = at.hub.queue().jobs.iter().map(|job| job.id.clone()).collect();
    at.hub.queue_order(&[ids[2].clone(), ids[1].clone(), ids[0].clone()]);
    at.hub.queue_pause(false);
    let mut order = vec![];
    for _ in 0..400 {
        tokio::time::sleep(Duration::from_millis(25)).await;
        let queue = at.hub.queue();
        let running: Vec<_> = queue.jobs.iter().filter(|job| serde_json::to_value(job.state).unwrap() == "running").collect();
        assert!(running.len() <= 1);
        if let Some(job) = running.first().filter(|job| !job.chat.is_empty()) {
            if order.last() != Some(&job.new.text) { order.push(job.new.text.clone()) }
            if job.new.text == "sleep" { let _ = at.hub.stop(&job.chat); }
        }
        if queue.jobs.iter().all(|job| serde_json::to_value(job.state).unwrap() == "done") { break }
    }
    assert!(at.hub.queue().jobs.iter().all(|job| serde_json::to_value(job.state).unwrap() == "done"), "{:?}", at.hub.queue());
    assert_eq!(order.first().map(String::as_str), Some("three"));
    // One that is due starts by itself.
    let one = Schedule { name: "Morning look".into(), on: true, new: new("Good morning"), every: Every::Once { at: store::now() + 1500 }, ..Default::default() };
    at.hub.schedule_set(one).unwrap();
    for _ in 0..200 {
        if at.hub.schedules()[0].chat.is_empty() { tokio::time::sleep(Duration::from_millis(50)).await } else { break }
    }
    let one = at.hub.schedules().remove(0);
    assert!(!one.on && one.why.is_empty());
    assert_eq!(at.until(&one.chat, Mood::Idle).await.title, "Morning look");
}
