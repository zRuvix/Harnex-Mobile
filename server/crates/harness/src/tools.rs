//! The tools as the model sees them, and what happens when it uses one.

use crate::{
    allow::{self, Case, Verdict},
    browse, changes,
    chat::Answer,
    config::Mode,
    item::{Helper, Preview, Question, State, Step, StepState, Tool, What},
    prompt, skills, store,
    turn::Worker,
};
use base64::Engine;
use harnex_models::{Image, ToolSpec};
use harnex_tools::{edit, is_inside, patch, place, read, safety, search, shell, shown, web};
use serde_json::{Value, json};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

/// Who the tools are for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Main,
    Look,
    Work,
}

pub struct Outcome {
    pub text: String,
    pub images: Vec<Image>,
    pub error: bool,
}

impl From<Result<String, String>> for Outcome {
    fn from(done: Result<String, String>) -> Self {
        let error = done.is_err();
        Self { text: done.unwrap_or_else(|why| why), images: vec![], error }
    }
}

fn spec(name: &str, about: &str, fields: Value, needed: &[&str]) -> ToolSpec {
    ToolSpec { name: name.into(), description: about.into(), schema: json!({ "type": "object", "properties": fields, "required": needed }) }
}
fn s(about: &str) -> Value {
    json!({ "type": "string", "description": about })
}
fn n(about: &str) -> Value {
    json!({ "type": "integer", "description": about })
}
fn b(about: &str) -> Value {
    json!({ "type": "boolean", "description": about })
}

/// Models of this family were trained to write patches.
pub fn writes_patches(model: &str) -> bool {
    let model = model.to_lowercase();
    let short = model.rsplit('/').next().unwrap_or(&model);
    short.starts_with("gpt-5") || short.contains("codex")
}

pub fn specs(kind: Kind, model: &str, has_search: bool, has_skills: bool) -> Vec<ToolSpec> {
    let mut all = vec![
        spec("read", "Reads a file with line numbers, a picture, or lists a folder. Up to 2000 lines at once. For more, or for a part, use from and count.", json!({ "path": s("The path, from the project folder"), "from": n("The first line"), "count": n("How many lines") }), &["path"]),
        spec("grep", "Finds text in files with a regular expression (Rust syntax). Skips what .gitignore leaves out. Quicker and clearer than grep in a command.", json!({ "pattern": s("The regular expression"), "path": s("Where to look. The whole project without it"), "glob": s("Only files with names like this, such as *.ts or src/**/*.rs"), "show": { "type": "string", "enum": ["lines", "files", "count"], "description": "lines is the usual" }, "around": n("Lines to show before and after"), "ignore_case": b("Large and small letters are the same"), "most": n("At most this many lines, usually 200") }), &["pattern"]),
        spec("glob", "Finds files by name, the newest first.", json!({ "pattern": s("Like **/*.test.ts or src/**/index.*"), "path": s("Where to look") }), &["pattern"]),
        spec("run", "Runs a command in bash and gives back what it wrote. The folder it ends in is where the next one starts. Do not use it to read, find or change files: there are better tools for that.", json!({
            "command": s("The command"),
            "about": s("What it does, in at most 8 words, for the person"),
            "timeout": n("Seconds it may take, 120 without it, at most 1800"),
            "background": b("For what keeps running, like a server. It gives back an id for the app tool"),
            "outside": b("Runs outside the sandbox. The person is asked. Only when it cannot work otherwise"),
            "why": s("With outside: why it is needed, in one sentence for the person"),
        }), &["command"]),
        spec("app", "What you started with background: true. Reads what it wrote, stops it, starts it again, or lists all.", json!({ "do": { "type": "string", "enum": ["output", "stop", "restart", "list"] }, "id": s("Which one"), "wait": n("With output: waits up to this many seconds for it to end or to say more") }), &["do"]),
        spec("fetch", "Reads a web page or a document at an address, as text.", json!({ "url": s("The address") }), &["url"]),
    ];
    if has_search {
        all.push(spec("search", "Searches the web. Gives back titles, addresses and a few lines of each. Read the pages that matter with fetch.", json!({ "query": s("What to search for") }), &["query"]));
    }
    if browse::there() {
        all.push(spec("browser", "Uses a real browser, for pages that need scripts and to try out what you build. A page comes as text, and everything that can be pressed has a name like e12. After each step you get the page as it is now.", json!({
            "do": { "type": "string", "enum": ["open", "read", "click", "write", "choose", "key", "scroll", "back", "wait", "errors", "picture"], "description": "errors: what went wrong in the page's scripts. picture: how it looks" },
            "url": s("With open"), "name": s("With click, write and choose: like e12"), "text": s("With write: the text. choose: the option. key: like Enter. scroll: down, up, top or bottom. wait: words to wait for"), "enter": b("With write: presses Enter after it"), "from": n("With read: where to read on"),
        }), &["do"]));
    }
    if has_skills {
        all.push(spec("skill", "Opens the instructions of a skill from the list you were given.", json!({ "name": s("Its name") }), &["name"]));
    }
    if kind != Kind::Look {
        if writes_patches(model) {
            all.push(spec("apply_patch", "Changes, adds, moves or deletes files with a patch. It starts with *** Begin Patch and ends with *** End Patch. Between them: *** Update File: path with @@ parts, *** Add File: path with + lines, or *** Delete File: path. Each part has 3 lines of what is around, starting with a space.", json!({ "patch": s("The whole patch") }), &["patch"]));
        } else {
            all.push(spec("edit", "Changes parts of a file. Each edit says what is there now and what should be there instead. The old text has to be exactly as in the file, without line numbers, and has to be there only once: give enough around it. Put all edits of one file into one call. Either all are made or none.", json!({ "path": s("The file"), "edits": { "type": "array", "items": { "type": "object", "properties": { "old": s("What is there now"), "new": s("What should be there"), "all": b("Every place where it is") }, "required": ["old", "new"] } } }), &["path", "edits"]));
        }
        all.push(spec("write", "Makes a new file, or replaces everything in one. For changes to a file that is there, use the edit tools.", json!({ "path": s("The file"), "text": s("Everything that should be in it") }), &["path", "text"]));
    }
    if kind == Kind::Main {
        all.extend([
            spec("plan", "Your plan, shown to the person. Give all steps each time. Exactly one is `now` while you work.", json!({ "steps": { "type": "array", "items": { "type": "object", "properties": { "text": s("What to do, short"), "state": { "type": "string", "enum": ["open", "now", "done"] } }, "required": ["text", "state"] } } }), &["steps"]),
            spec("helper", "Gives a job to a helper with a memory of its own, and brings back its report. `look` helpers find things out and change nothing. `work` helpers can do everything you can. Call it several times at once for jobs that do not overlap. Do not use it for what takes you two steps yourself.", json!({ "kind": { "type": "string", "enum": ["look", "work"] }, "title": s("The job in at most 6 words"), "job": s("Everything it has to know: what to do or find, where, what it must not touch, and what to bring back") }), &["kind", "title", "job"]),
            spec("ask", "Asks the person something you cannot find out or decide yourself, and waits for the answer. Give options when there are a few likely answers, the one you would take first.", json!({ "question": s("The question, short"), "options": { "type": "array", "items": { "type": "string" } }, "several": b("More than one option can be right") }), &["question"]),
            spec("remember", "Keeps something about this project for all later chats: a command that works, a decision, a trap. One fact, one sentence. Not what stands in the files anyway, and never a password.", json!({ "fact": s("What to remember"), "instead_of": s("An older fact that is wrong now, word for word. It is taken out") }), &["fact"]),
            spec("preview", "Shows the person something that runs on this server, like a website you started. They see it on their phone.", json!({ "port": n("The port it listens on"), "path": s("The page, like /settings"), "about": s("What it is, in a few words") }), &["port"]),
        ]);
    }
    all.sort_by(|a, b| a.name.cmp(&b.name));
    all
}

/// These can run at the same time as others of their kind.
pub fn runs_beside(name: &str) -> bool {
    matches!(name, "read" | "grep" | "glob" | "fetch" | "search" | "helper" | "skill")
}

fn fingerprint(text: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

fn text_of<'a>(args: &'a Value, name: &str) -> Result<&'a str, String> {
    args[name].as_str().ok_or_else(|| format!("`{name}` is missing."))
}

pub(crate) fn first_line(text: &str, most: usize) -> String {
    let line = text.trim().lines().next().unwrap_or_default();
    let cut: String = line.chars().take(most).collect();
    if cut.len() < text.trim().len() { format!("{}…", cut.trim_end()) } else { cut }
}

/// What the phone shows while it runs and after.
pub fn title(name: &str, args: &Value) -> (String, String) {
    let get = |name: &str| args[name].as_str().unwrap_or_default().to_string();
    match name {
        "read" => (if matches!(get("path").trim_end_matches('/'), "" | "." | "./") { "Looked at the project folder".into() } else { format!("Read {}", get("path")) }, String::new()),
        "grep" => (format!("Searched for {}", first_line(&get("pattern"), 60)), [get("path"), get("glob")].iter().filter(|part| !part.is_empty()).cloned().collect::<Vec<_>>().join("  ")),
        "glob" => (format!("Looked for {}", get("pattern")), String::new()),
        "run" => (if get("about").is_empty() { first_line(&get("command"), 80) } else { first_line(&get("about"), 80) }, get("command")),
        "app" => (match get("do").as_str() { "stop" => "Stopped a program", "restart" => "Started a program again", "list" => "Looked at what is running", _ => "Read what a program wrote" }.into(), String::new()),
        "fetch" => (format!("Read {}", first_line(get("url").trim_start_matches("https://"), 70)), get("url")),
        "search" => (format!("Searched the web for {}", first_line(&get("query"), 60)), String::new()),
        "browser" => (match get("do").as_str() { "open" => format!("Opened {}", first_line(&get("url"), 60)), "click" => format!("Pressed {}", get("name")), "write" => format!("Wrote “{}”", first_line(&get("text"), 40)), "picture" => "Took a picture of the page".into(), "errors" => "Looked for errors on the page".into(), "read" => "Read the page".into(), "scroll" => "Went further down the page".into(), "back" => "Went a page back".into(), "wait" => format!("Waited for “{}”", first_line(&get("text"), 40)), _ => "Used the browser".into() }, String::new()),
        "skill" => (format!("Opened the skill {}", get("name")), String::new()),
        "edit" | "write" => (format!("{} {}", if name == "edit" { "Changed" } else { "Wrote" }, get("path")), String::new()),
        "apply_patch" => (patch::read(&get("patch")).ok().map_or("Changed files".into(), |steps| if steps.len() == 1 { format!("Changed {}", steps[0].path()) } else { format!("Changed {} files", steps.len()) }), String::new()),
        "plan" => ("Updated the plan".into(), String::new()),
        "helper" => (first_line(&get("title"), 80), get("job")),
        "ask" => (first_line(&get("question"), 80), String::new()),
        "remember" => (format!("Will remember: {}", first_line(&get("fact"), 80)), get("fact")),
        "preview" => (if get("about").is_empty() { format!("localhost:{}", args["port"]) } else { first_line(&get("about"), 60) }, String::new()),
        name => (name.strip_prefix("mcp__").unwrap_or(name).replace("__", ": "), if args.as_object().is_some_and(|args| !args.is_empty()) { serde_json::to_string_pretty(args).unwrap_or_default() } else { String::new() }),
    }
}

impl Worker {
    fn case<'a>(&'a self, allowed: &'a [String], always: &'a dyn Fn(&str) -> bool) -> Case<'a> {
        Case { mode: self.mode(), can_box: harnex_sandbox::works(), allowed, always }
    }

    pub(crate) fn mode(&self) -> Mode {
        if self.kind == Kind::Look { Mode::Plan } else { self.chat.about().mode }
    }

    async fn permit(&self, item: &str, verdict: Verdict) -> Result<bool, String> {
        self.hub.permit(&self.chat, &self.stop, item, verdict).await
    }

    async fn wait_for(&self, id: &str, about: &str) -> Option<Answer> {
        self.hub.wait_for(&self.chat, &self.stop, id, about, "text").await
    }

    /// Does one call, from asking to reporting. The item is there already.
    pub(crate) async fn call(&self, item: &str, name: &str, args: &Value, bad: Option<&str>) -> Outcome {
        let from = Instant::now();
        let done = if let Some(raw) = bad {
            Err(format!("What you gave was not valid JSON, so nothing was done. It began with: {}", raw.chars().take(200).collect::<String>())).into()
        } else if self.stop.is_cancelled() {
            Err("The person stopped it before it started.".to_string()).into()
        } else if !self.specs.iter().any(|spec| spec.name == name) {
            Err(format!("There is no tool called {name}. There are: {}", self.specs.iter().map(|spec| spec.name.as_str()).collect::<Vec<_>>().join(", "))).into()
        } else {
            self.act(item, name, args).await
        };
        let images: Vec<String> = done.images.iter().filter_map(|image| { let bytes = base64::engine::general_purpose::STANDARD.decode(&image.data).ok()?; self.hub.blobs.put(&bytes, image.mime.rsplit('/').next().unwrap_or("png")).ok() }).collect();
        let stopped = self.stop.is_cancelled();
        self.chat.tool(item, true, |tool| {
            tool.ms = from.elapsed().as_millis() as u64;
            if tool.state != State::Denied {
                tool.state = if stopped && done.error { State::Stopped } else if done.error { State::Failed } else { State::Done };
            }
            if !matches!(name, "read" | "edit" | "write" | "apply_patch" | "plan" | "remember" | "preview") || done.error {
                tool.output = done.text.chars().take(40_000).collect();
            }
            tool.images.extend(images);
        });
        done
    }

    async fn act(&self, item: &str, name: &str, args: &Value) -> Outcome {
        let root = &self.chat.root();
        let stop = AtomicBool::new(false);
        match name {
            "read" => {
                let path = match text_of(args, "path") { Ok(path) => self.find(path), Err(why) => return Err(why).into() };
                if let Err(why) = self.may_look(&path) {
                    return Err(why).into();
                }
                let (from, count) = (args["from"].as_u64().unwrap_or(1) as usize, args["count"].as_u64().map(|count| count as usize));
                match read::read(&path, from, count) {
                    Ok(read::Shown::Text { text, .. }) => { self.saw(&path); Ok(text).into() }
                    Ok(read::Shown::Picture { mime, data }) => Outcome { text: format!("The picture {}", shown(root, &path)), images: vec![Image { mime: mime.into(), data }], error: false },
                    Err(why) => Err(why).into(),
                }
            }
            "grep" => {
                let ask: search::Grep = match serde_json::from_value(args.clone()) { Ok(ask) => ask, Err(why) => return Err(why.to_string()).into() };
                let start = ask.path.as_deref().map_or_else(|| root.clone(), |path| self.find(path));
                if let Err(why) = self.may_look(&start) {
                    return Err(why).into();
                }
                self.apart(move |root| search::grep(&root, &start, &ask, &AtomicBool::new(false))).await.into()
            }
            "glob" => {
                let pattern = match text_of(args, "pattern") { Ok(pattern) => pattern.to_string(), Err(why) => return Err(why).into() };
                let start = args["path"].as_str().map_or_else(|| root.clone(), |path| self.find(path));
                self.apart(move |root| search::glob(&root, &start, &pattern, &stop)).await.into()
            }
            "run" => self.run(item, args).await.into(),
            "app" => self.app(args).await.into(),
            "fetch" => match text_of(args, "url") {
                Ok(url) => tokio::select! { done = web::fetch(&self.hub.pages, url, &self.hub.closed) => done.into(), () = self.stop.cancelled() => Err("Stopped".to_string()).into() },
                Err(why) => Err(why).into(),
            },
            "search" => {
                let config = self.hub.config();
                let key = self.hub.secrets.lock().unwrap().search.clone();
                match text_of(args, "query") { Ok(words) => web::search(&self.hub.pages, &config.search, &config.search_url, &key, words).await.into(), Err(why) => Err(why).into() }
            }
            "browser" => {
                let what = args["do"].as_str().unwrap_or_default();
                let near = what == "open" && args["url"].as_str().is_some_and(|url| ["http://localhost", "http://127.0.0.1", "localhost", "127.0.0.1"].iter().any(|start| url.starts_with(start)));
                let looks = near || matches!(what, "open" | "read" | "scroll" | "back" | "wait" | "errors" | "picture");
                let always = |what: &str| self.chat.always.lock().unwrap().contains(what);
                let verdict = allow::reach(&self.case(&[], &always), "browser", looks || self.mode() == Mode::Auto);
                if let Err(why) = self.permit(item, verdict).await {
                    return Err(why).into();
                }
                match self.hub.browsing.act(&self.chat.id, args).await { Ok((text, images)) => Outcome { text, images, error: false }, Err(why) => Err(why).into() }
            }
            "skill" => {
                let name = args["name"].as_str().unwrap_or_default();
                skills::find(Some(root), &self.hub.skills_folder()).iter().find(|skill| skill.name == name).map_or_else(|| Err(format!("There is no skill called {name}.")), skills::open).into()
            }
            "edit" => self.edit(item, args).await.into(),
            "write" => self.write(item, args).await.into(),
            "apply_patch" => self.patch(item, args).await.into(),
            "plan" => self.plan(args).into(),
            "helper" => self.helper(item, args).await.into(),
            "ask" => self.ask(item, args).await.into(),
            "remember" => match text_of(args, "fact") {
                Ok(fact) => self.hub.remember(&self.chat.about().project, &safety::without_secrets(fact), args["instead_of"].as_str()).map(|()| "Remembered.".to_string()).into(),
                Err(why) => Err(why).into(),
            },
            "preview" => {
                let Some(port) = args["port"].as_u64().and_then(|port| u16::try_from(port).ok()) else { return Err("`port` is missing.".to_string()).into() };
                if self.hub.closed.contains(&port) || tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_err() {
                    return Err(format!("Nothing listens on port {port}. Start it with background: true, read what it wrote, and try again.")).into();
                }
                self.chat.tool(item, false, |tool| tool.preview = Some(Preview { port, path: args["path"].as_str().unwrap_or("/").into() }));
                Ok("The person can open it now.".to_string()).into()
            }
            name if name.starts_with("mcp__") => {
                let always = |what: &str| self.chat.always.lock().unwrap().contains(what);
                let verdict = allow::reach(&self.case(&[], &always), name, self.hub.mcp.only_reads(name));
                if let Err(why) = self.permit(item, verdict).await {
                    return Err(why).into();
                }
                tokio::select! {
                    done = self.hub.mcp.call(name, args) => match done { Ok((text, images)) => Outcome { text, images, error: false }, Err(why) => Err(why).into() },
                    () = self.stop.cancelled() => Err("Stopped".to_string()).into(),
                }
            }
            _ => Err(format!("There is no tool called {name}.")).into(),
        }
    }

    /// Searching a big folder must not hold up everything else.
    async fn apart(&self, work: impl FnOnce(PathBuf) -> Result<String, String> + Send + 'static) -> Result<String, String> {
        let root = self.chat.root();
        tokio::select! {
            done = tokio::task::spawn_blocking(move || work(root)) => done.unwrap_or_else(|_| Err("It broke down.".into())),
            () = self.stop.cancelled() => Err("Stopped".into()),
        }
    }

    /// A path from the model. After `cd`, commands and files mean the same folder only for commands,
    /// so a path that is not there from the project is tried from where the shell is.
    fn find(&self, path: &str) -> PathBuf {
        let from_root = place(&self.chat.root(), path);
        if from_root.exists() || Path::new(path).is_absolute() {
            return from_root;
        }
        let from_shell = place(&self.chat.folder.lock().unwrap(), path);
        if from_shell.exists() { from_shell } else { from_root }
    }

    fn is_own(&self, path: &Path) -> bool {
        self.hub.is_own(path)
    }

    fn may_look(&self, path: &Path) -> Result<(), String> {
        let real = path.canonicalize().unwrap_or_else(|_| path.into());
        let secret = self.mode() != Mode::Full && real.components().any(|part| matches!(part.as_os_str().to_str(), Some(".ssh" | ".gnupg" | ".aws" | ".netrc" | ".git-credentials"))) && !is_inside(&self.chat.root(), path);
        if self.is_own(path) || secret { Err("This is closed to agents: there are keys in it.".into()) } else { Ok(()) }
    }

    fn saw(&self, path: &Path) {
        if let Ok(bytes) = std::fs::read(path) {
            self.chat.seen.lock().unwrap().insert(path.into(), fingerprint(&bytes));
        }
    }

    /// The text of a file that is about to be changed. It has to be the one the agent knows.
    fn known(&self, path: &Path) -> Result<Option<String>, String> {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(why) if why.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(why) => return Err(format!("{} cannot be read: {why}", shown(&self.chat.root(), path))),
        };
        match self.chat.seen.lock().unwrap().get(path) {
            None if !bytes.is_empty() => return Err(format!("Read {} before you change it.", shown(&self.chat.root(), path))),
            Some(seen) if *seen != fingerprint(&bytes) => return Err(format!("{} was changed since you read it, perhaps by the person or a command. Read it again.", shown(&self.chat.root(), path))),
            _ => {}
        }
        String::from_utf8(bytes).map(Some).map_err(|_| "This is not a text in UTF-8. Change it with a command.".into())
    }

    /// Writes files after asking, and shows what changed. All were worked out before the first is written.
    async fn put(&self, item: &str, writes: Vec<(PathBuf, Option<String>, Option<String>)>) -> Result<String, String> {
        let root = &self.chat.root();
        let shown_changes: Vec<_> = writes.iter().map(|(path, before, after)| changes::difference(&shown(root, path), before.as_deref().unwrap_or(""), after.as_deref().unwrap_or(""))).collect();
        self.chat.tool(item, false, |tool| tool.changes = shown_changes.clone());
        let always = |what: &str| self.chat.always.lock().unwrap().contains(what);
        for (path, ..) in &writes {
            // One yes covers all files of this change, so the strictest answer counts for all.
            let verdict = allow::write(&self.case(&[], &always), is_inside(root, path), self.is_own(path));
            if !matches!(verdict, Verdict::Go { .. }) {
                self.permit(item, verdict).await?;
                break;
            }
        }
        let mut notes = vec![];
        for (path, _, after) in &writes {
            let name = shown(root, path);
            match after {
                Some(text) => {
                    if let Some(folder) = path.parent() {
                        std::fs::create_dir_all(folder).map_err(|why| format!("{name}: {why}"))?;
                    }
                    std::fs::write(path, text).map_err(|why| format!("{name} could not be written: {why}"))?;
                    self.saw(path);
                    if path.extension().is_some_and(|end| end == "json") && !name.contains("tsconfig") && let Err(why) = serde_json::from_str::<Value>(text) {
                        notes.push(format!("{name} is not valid JSON now: {why}"));
                    }
                }
                None => std::fs::remove_file(path).map_err(|why| format!("{name} could not be deleted: {why}"))?,
            }
            self.edited(path);
        }
        let sum = shown_changes.iter().map(|change| format!("{} (+{} −{})", change.path, change.added, change.removed)).collect::<Vec<_>>().join(", ");
        Ok(format!("Done: {sum}{}", if notes.is_empty() { String::new() } else { format!("\n{}", notes.join("\n")) }))
    }

    async fn edit(&self, item: &str, args: &Value) -> Result<String, String> {
        let path = self.find(text_of(args, "path")?);
        let mut list = args["edits"].clone();
        // Some models write the list as text, or give one edit without a list.
        if let Some(text) = list.as_str() {
            list = serde_json::from_str(text).map_err(|_| "`edits` is not a list.")?;
        }
        if list.is_null() && !args["old"].is_null() {
            list = json!([args]);
        }
        let edits: Vec<edit::Edit> = serde_json::from_value(list).map_err(|why| format!("`edits` is not right: {why}"))?;
        if edits.is_empty() {
            return Err("There are no edits.".into());
        }
        let before = self.known(&path)?.ok_or_else(|| format!("{} does not exist. Make it with write.", shown(&self.chat.root(), &path)))?;
        let after = edit::apply(&before, &edits)?;
        self.put(item, vec![(path, Some(before), Some(after))]).await
    }

    async fn write(&self, item: &str, args: &Value) -> Result<String, String> {
        let path = place(&self.chat.root(), text_of(args, "path")?);
        let before = self.known(&path)?;
        self.put(item, vec![(path, before, Some(text_of(args, "text")?.into()))]).await
    }

    async fn patch(&self, item: &str, args: &Value) -> Result<String, String> {
        let mut writes = vec![];
        for step in patch::read(text_of(args, "patch")?)? {
            let path = self.find(step.path());
            match step {
                patch::Step::Add { text, .. } => { let before = self.known(&path)?; writes.push((path, before, Some(text))) }
                patch::Step::Delete { .. } => { let before = self.known(&path)?.ok_or_else(|| format!("{} does not exist.", path.display()))?; writes.push((path, Some(before), None)) }
                patch::Step::Update { to, parts, path: name } => {
                    let before = self.known(&path)?.ok_or_else(|| format!("{name} does not exist."))?;
                    let after = patch::apply(&before, &parts).map_err(|why| format!("{name}: {why}"))?;
                    match to {
                        Some(to) => { writes.push((path, Some(before.clone()), None)); writes.push((place(&self.chat.root(), &to), None, Some(after))) }
                        None => writes.push((path, Some(before), Some(after))),
                    }
                }
            }
        }
        self.put(item, writes).await
    }

    /// Where commands may write.
    fn rules(&self) -> harnex_sandbox::Rules {
        let project = self.hub.project(&self.chat.about().project).unwrap_or_default();
        let mut write = vec![];
        if self.mode() != Mode::Plan {
            write.push(self.chat.root());
            // The history of a copy is kept with the project.
            if self.chat.about().copy.is_some() {
                write.push(project.folder.join(".git"));
            }
        }
        harnex_sandbox::Rules { write, hide: vec![self.hub.data.clone()], internet: !project.no_internet }
    }

    async fn run(&self, item: &str, args: &Value) -> Result<String, String> {
        let command = text_of(args, "command")?;
        let outside = (args["outside"] == true).then(|| args["why"].as_str().unwrap_or_default());
        let allowed = self.hub.allowed(&self.chat);
        let verdict = allow::command(&self.case(&allowed, &|_| false), command, outside);
        let boxed = self.permit(item, verdict).await?;
        let rules = self.rules();
        let folder = self.chat.folder.lock().unwrap().clone();
        let folder = if folder.is_dir() { folder } else { self.chat.root() };
        let order = shell::Order { command, folder: &folder, rules: boxed.then_some(&rules), env: &[] };
        if args["background"] == true {
            return self.start_app(item, order, args["about"].as_str().unwrap_or_default()).await;
        }
        let limit = Duration::from_secs(args["timeout"].as_u64().unwrap_or(120).clamp(1, 1800));
        let held = std::sync::Mutex::new((String::new(), None::<Instant>));
        let done = shell::run(order, limit, |text| {
            // The phone sees what comes, a few times a second and never all of a flood.
            let mut held = held.lock().unwrap();
            held.0.push_str(text);
            if held.1.is_none_or(|last| last.elapsed() > Duration::from_millis(250)) {
                let mut text = std::mem::take(&mut held.0);
                if text.len() > 4000 {
                    let from = (text.len() - 3000..).find(|at| text.is_char_boundary(*at)).unwrap_or(0);
                    text.drain(..from);
                }
                self.chat.more(item, &text);
                held.1 = Some(Instant::now());
            }
        }, &self.stop)
        .await?;
        if is_inside(&self.chat.root(), &done.folder) || !boxed {
            *self.chat.folder.lock().unwrap() = done.folder.clone();
        }
        if done.code == Some(0) {
            self.checked();
        }
        let mut told = done.told(limit);
        if boxed && done.code != Some(0) && ["ermission denied", "peration not permitted", "ead-only file system", "EACCES", "EPERM", "no new privileges"].iter().any(|sign| done.output.contains(sign)) {
            told.push_str("\n[It ran in a sandbox that may only write in the project and in temporary folders. If that is why it failed and there is no way around it, run it again with outside: true.]");
        }
        if done.folder != folder {
            told.push_str(&format!("\n[Now in {}]", done.folder.display()));
        }
        if done.code == Some(0) && !done.stopped { Ok(safety::without_secrets(&told)) } else { Err(safety::without_secrets(&told)) }
    }

    async fn start_app(&self, item: &str, order: shell::Order<'_>, about: &str) -> Result<String, String> {
        let app = self.hub.apps.start(order, about, &self.chat.about().project, Some(&self.chat.id))?;
        // Until it says where it listens, or for a few seconds.
        let mut port = None;
        for _ in 0..24 {
            tokio::time::sleep(Duration::from_millis(250)).await;
            let (said, _) = self.hub.apps.output(&app.id)?;
            port = port_in(&said);
            if port.is_some() || !self.hub.apps.app(&app.id)?.running || self.stop.is_cancelled() {
                break;
            }
        }
        let (said, _) = self.hub.apps.output(&app.id)?;
        let now = self.hub.apps.app(&app.id)?;
        if let Some(port) = port.filter(|port| now.running && !self.hub.closed.contains(port)) {
            self.chat.tool(item, false, |tool| tool.preview = Some(Preview { port, path: "/".into() }));
        }
        let said = harnex_tools::both_ends(said.trim(), 6000);
        if now.running { Ok(format!("It runs as {}.\n{said}", app.id)) } else { Err(format!("It ended at once{}.\n{said}", now.code.map(|code| format!(" with exit code {code}")).unwrap_or_default())) }
    }

    async fn app(&self, args: &Value) -> Result<String, String> {
        let apps = &self.hub.apps;
        let id = args["id"].as_str().unwrap_or_default();
        let project = self.chat.about().project;
        if !id.is_empty() && apps.app(id)?.project != project {
            return Err("That program belongs to another project.".into());
        }
        match args["do"].as_str().unwrap_or("output") {
            "list" => { let all: Vec<String> = apps.list().into_iter().filter(|app| app.project == project).map(|app| format!("{}: {} ({})", app.id, app.command, if app.running { "running" } else { "ended" })).collect(); Ok(if all.is_empty() { "Nothing is running.".into() } else { all.join("\n") }) }
            "stop" => { apps.stop(id).await?; Ok("Stopped.".into()) }
            "restart" => { apps.restart(id).await?; tokio::time::sleep(Duration::from_secs(2)).await; Ok(format!("Started again.\n{}", harnex_tools::both_ends(apps.output(id)?.0.trim(), 6000))) }
            _ => {
                if let Some(wait) = args["wait"].as_u64() {
                    apps.wait(id, Duration::from_secs(wait.min(600)), &self.stop).await?;
                }
                let app = apps.app(id)?;
                Ok(format!("[{}]\n{}", if app.running { "running".into() } else { format!("ended{}", app.code.map(|code| format!(" with exit code {code}")).unwrap_or_default()) }, harnex_tools::both_ends(apps.output(id)?.0.trim(), shell::SHOWN)))
            }
        }
    }

    fn plan(&self, args: &Value) -> Result<String, String> {
        let mut steps: Vec<Step> = serde_json::from_value(args["steps"].clone()).map_err(|why| format!("`steps` is not right: {why}"))?;
        steps.truncate(40);
        let open = steps.iter().filter(|step| step.state != StepState::Done).count();
        self.chat.tell(|chat| chat.plan = steps);
        Ok(if open == 0 { "All steps are done.".into() } else { format!("{open} steps are open.") })
    }

    async fn ask(&self, item: &str, args: &Value) -> Result<String, String> {
        let id = store::new_id("q");
        let text = text_of(args, "question")?.to_string();
        let options: Vec<String> = args["options"].as_array().into_iter().flatten().filter_map(|option| option.as_str().map(str::to_string)).take(8).collect();
        let mut question = Question { ask: id.clone(), text: text.clone(), options, several: args["several"] == true, answer: None };
        let shown = format!("{item}q");
        self.chat.put(&shown, None, What::Question(question.clone()));
        let answer = match self.wait_for(&id, &first_line(&text, 160)).await {
            Some(Answer::Text { text } | Answer::No { text }) if !text.trim().is_empty() => text,
            Some(Answer::Yes | Answer::Always) => "Yes".into(),
            Some(_) => "No answer. Decide yourself.".into(),
            None => { question.answer = Some(String::new()); self.chat.put(&shown, None, What::Question(question)); return Err("Stopped before the person answered.".into()) }
        };
        question.answer = Some(answer.clone());
        self.chat.put(&shown, None, What::Question(question));
        Ok(format!("The person says: {answer}"))
    }

    async fn helper(&self, item: &str, args: &Value) -> Result<String, String> {
        let kind = if args["kind"] == "work" { Kind::Work } else { Kind::Look };
        if kind == Kind::Work && self.mode() == Mode::Plan {
            return Err(allow::PLAN.into());
        }
        let job = text_of(args, "job")?.to_string();
        // On a small server too many at once would only slow each other down.
        let _seat = self.hub.helpers.acquire().await.map_err(|_| "Harnex is ending.")?;
        self.chat.tell(|chat| chat.helpers += 1);
        self.chat.tool(item, false, |tool| tool.helper = Some(Helper { kind: if kind == Kind::Work { "work" } else { "look" }.into(), ..Default::default() }));
        let project = self.hub.project(&self.chat.about().project).unwrap_or_default();
        let system = if kind == Kind::Work { prompt::WORK } else { prompt::LOOK };
        let map = search::map(&self.chat.root(), 80);
        let first = format!("The project is {} in {}.\n{map}\n\n{}\n\nYour job:\n{job}", project.name, self.chat.root().display(), if project.about.is_empty() { String::new() } else { format!("The person wants in this project: {}", project.about) });
        let worker = Arc::new(Worker::for_helper(self, item, kind, system));
        let done = Box::pin(worker.see_through(first)).await;
        self.chat.tell(|chat| chat.helpers = chat.helpers.saturating_sub(1));
        done
    }

    /// A tool that is under way, for `turn`.
    pub(crate) fn begin(&self, name: &str, args: &Value) -> String {
        let id = store::new_id("t");
        let (title, detail) = title(name, args);
        self.chat.put(&id, self.under.as_deref(), What::Tool(Box::new(Tool { name: name.into(), title: title.clone(), detail: safety::without_secrets(&detail), ..Default::default() })));
        self.chat.tell(|chat| chat.now = title.clone());
        if let Some(under) = &self.under {
            self.chat.tool(under, false, |tool| if let Some(helper) = &mut tool.helper { helper.steps += 1; helper.now = title });
        }
        id
    }
}

/// Finds "http://localhost:5173" and the like in what a server wrote when it started.
pub fn port_in(text: &str) -> Option<u16> {
    ["localhost:", "127.0.0.1:", "0.0.0.0:", "[::]:", "[::1]:"].iter().filter_map(|start| {
        let at = text.find(start)? + start.len();
        let digits: String = text[at..].chars().take_while(char::is_ascii_digit).collect();
        digits.parse().ok().filter(|port| *port > 0).map(|port| (at, port))
    }).min().map(|(_, port)| port)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_are_found() {
        assert_eq!(port_in("  ➜  Local:   http://localhost:5173/\n"), Some(5173));
        assert_eq!(port_in("Serving on 0.0.0.0:8000 (http://localhost:8001)"), Some(8000));
        assert_eq!(port_in("nothing"), None);
    }

    #[test]
    fn everybody_gets_the_right_tools() {
        let names = |kind, model| specs(kind, model, false, false).into_iter().map(|spec| spec.name).collect::<Vec<_>>();
        assert!(names(Kind::Main, "claude-opus-5-6").contains(&"edit".into()) && !names(Kind::Main, "claude-opus-5-6").contains(&"apply_patch".into()));
        assert!(names(Kind::Main, "openai/gpt-5.2-codex").contains(&"apply_patch".into()));
        assert!(!names(Kind::Look, "x").iter().any(|name| ["edit", "write", "helper", "ask"].contains(&name.as_str())));
        let mut sorted = names(Kind::Main, "x");
        sorted.sort();
        assert_eq!(sorted, names(Kind::Main, "x"), "the same order every time, for the cache");
    }
}
