//! Runs commands: some until they are done, some for as long as they are wanted.

use crate::{Outcome, both_ends};
use harnex_sandbox::Rules;
use std::{
    collections::HashMap,
    io::Read,
    os::{fd::AsRawFd, unix::process::CommandExt},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, atomic::{AtomicU32, Ordering}},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::{broadcast, watch};
use tokio_util::sync::CancellationToken;

/// How much of an output is kept, at each end of it.
const KEPT: usize = 400_000;
/// How much of it a model gets to read.
pub const SHOWN: usize = 24_000;

pub struct Order<'a> {
    pub command: &'a str,
    pub folder: &'a Path,
    /// `None` runs it without the sandbox.
    pub rules: Option<&'a Rules>,
    pub env: &'a [(String, String)],
}

pub struct Done {
    pub code: Option<i32>,
    pub output: String,
    pub late: bool,
    pub stopped: bool,
    /// Where the shell ended up, for the next command.
    pub folder: PathBuf,
    /// It left programs running, and they were ended.
    pub left: bool,
}

/// Keeps the start and the end of what comes in, and forgets the middle.
#[derive(Default)]
struct Kept {
    head: Vec<u8>,
    tail: std::collections::VecDeque<u8>,
    lost: usize,
}

impl Kept {
    fn add(&mut self, bytes: &[u8]) {
        let room = KEPT.saturating_sub(self.head.len()).min(bytes.len());
        self.head.extend_from_slice(&bytes[..room]);
        self.tail.extend(&bytes[room..]);
        let over = self.tail.len().saturating_sub(KEPT);
        self.tail.drain(..over);
        self.lost += over;
    }
    fn text(&self) -> String {
        let mut all = self.head.clone();
        if self.lost > 0 {
            all.extend_from_slice(format!("\n[… {} bytes left out …]\n", self.lost).as_bytes());
        }
        all.extend(self.tail.iter());
        clean(&String::from_utf8_lossy(&all))
    }
}

/// Without colors, and with lines that were written over shown as they ended up.
pub fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                Some('[') => while chars.next().is_some_and(|c| !('@'..='~').contains(&c)) {},
                Some(']') => while let Some(c) = chars.next() {
                    if c == '\u{7}' || (c == '\u{1b}' && chars.next_if_eq(&'\\').is_some()) {
                        break;
                    }
                },
                Some('(' | ')') => { chars.next(); }
                _ => {}
            },
            '\r' => {
                if chars.peek() != Some(&'\n') {
                    out.truncate(out.rfind('\n').map_or(0, |at| at + 1));
                }
            }
            '\u{8}' => { out.pop(); }
            c if c.is_control() && c != '\n' && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

/// The person's own settings, as their terminal has them. A service starts with nearly none, and
/// then nothing that was installed for the person would be found.
pub fn login_env() -> &'static [(String, String)] {
    static ENV: OnceLock<Vec<(String, String)>> = OnceLock::new();
    ENV.get_or_init(|| {
        let mark = "__HARNEX_ENV__";
        let mut command = std::process::Command::new(shell());
        command.args(["-lic", &format!("printf '{mark}'; env -0; printf '{mark}'")]).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).process_group(0);
        let found = command.output().ok().and_then(|out| {
            let text = String::from_utf8_lossy(&out.stdout).into_owned();
            text.split(mark).nth(1).map(|part| part.split('\0').filter_map(|pair| pair.split_once('=')).map(|(name, value)| (name.to_string(), value.to_string())).collect::<Vec<_>>())
        });
        let mut env = found.filter(|env| !env.is_empty()).unwrap_or_else(|| std::env::vars().collect());
        env.retain(|(name, _)| !matches!(name.as_str(), "_" | "SHLVL" | "PWD" | "OLDPWD" | "DBUS_SESSION_BUS_ADDRESS" | "XDG_RUNTIME_DIR" | "SSH_AUTH_SOCK" | "SSH_CONNECTION" | "SSH_CLIENT" | "SSH_TTY" | "NOTIFY_SOCKET" | "INVOCATION_ID" | "JOURNAL_STREAM") && !name.starts_with("HARNEX_") && !name.starts_with("BASH_FUNC_"));
        env
    })
}

fn shell() -> &'static str {
    static SHELL: OnceLock<&str> = OnceLock::new();
    SHELL.get_or_init(|| ["/bin/bash", "/usr/bin/bash"].into_iter().find(|path| Path::new(path).exists()).unwrap_or("/bin/sh"))
}

fn start(order: &Order, script: &str) -> Outcome<(tokio::process::Child, std::io::PipeReader)> {
    if !order.folder.is_dir() {
        return Err(format!("The folder {} is not there any more.", order.folder.display()));
    }
    let (reader, writer) = std::io::pipe().map_err(|why| why.to_string())?;
    let mut command = std::process::Command::new(shell());
    command.arg("-c").arg(script).current_dir(order.folder).env_clear().envs(login_env().iter().map(|(name, value)| (name, value)));
    command.envs([("TERM", "dumb"), ("NO_COLOR", "1"), ("PAGER", "cat"), ("GIT_PAGER", "cat"), ("GIT_TERMINAL_PROMPT", "0"), ("GIT_EDITOR", "true"), ("DEBIAN_FRONTEND", "noninteractive"), ("PYTHONUNBUFFERED", "1")]);
    // An agent changes a file twice in a second. Python would take the old one from its cache.
    command.env("PYTHONDONTWRITEBYTECODE", "1");
    command.envs(order.env.iter().map(|(name, value)| (name, value)));
    command.stdin(std::process::Stdio::null()).stdout(writer.try_clone().map_err(|why| why.to_string())?).stderr(writer);
    // A session of its own, so that all of it can be ended together.
    // SAFETY: only system calls between fork and exec.
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            libc::nice(5);
            Ok(())
        });
    }
    if let Some(rules) = order.rules {
        harnex_sandbox::enclose(&mut command, rules).map_err(|why| format!("The sandbox could not be set up: {why}"))?;
    }
    let child = tokio::process::Command::from(command).spawn().map_err(|why| format!("It could not be started: {why}"))?;
    if let Some(pid) = child.id() {
        // When the memory runs out, this goes first and not Harnex.
        let _ = std::fs::write(format!("/proc/{pid}/oom_score_adj"), "600");
    }
    // Reading must not hold on to anything when the other side is still open.
    // SAFETY: the descriptor belongs to `reader`.
    unsafe { libc::fcntl(reader.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) };
    Ok((child, reader))
}

fn end_group(pid: u32, signal: i32) -> bool {
    // SAFETY: a plain system call. The group was made by `setsid` above.
    unsafe { libc::killpg(pid as i32, signal) == 0 }
}

async fn end(pid: u32) {
    if end_group(pid, libc::SIGTERM) {
        for _ in 0..20 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            if !end_group(pid, 0) {
                return;
            }
        }
        end_group(pid, libc::SIGKILL);
    }
}

/// Runs a command to its end. `hear` gets what it writes, as it comes.
pub async fn run(order: Order<'_>, limit: Duration, hear: impl Fn(&str), stop: &CancellationToken) -> Outcome<Done> {
    let note = std::env::temp_dir().join(format!("harnex-{}-{}", std::process::id(), unique()));
    let script = format!("trap 'pwd -P > \"{}\" 2>/dev/null' EXIT\n{}", note.display(), order.command);
    let (mut child, reader) = start(&order, &script)?;
    let pid = child.id().unwrap_or(0);
    // SAFETY: the pipe is owned here and closed only when this is dropped.
    let mut pipe = unsafe { tokio::io::unix::AsyncFd::register(reader) }.map_err(|why| why.to_string())?;
    let mut kept = Kept::default();
    let (mut late, mut stopped, mut code) = (false, false, None);
    let mut buffer = vec![0u8; 64 * 1024];
    let until = Instant::now() + limit;
    let mut ended: Option<Instant> = None;
    loop {
        // Once the command itself is through, what is still in the pipe gets a moment.
        let wait = ended.map_or(until, |at| at + Duration::from_millis(250));
        tokio::select! {
            ready = pipe.readable_mut() => {
                let mut ready = ready.map_err(|why| why.to_string())?;
                match ready.try_io(|pipe| pipe.get_mut().read(&mut buffer)) {
                    Ok(Ok(0) | Err(_)) => break,
                    Ok(Ok(count)) => { kept.add(&buffer[..count]); hear(&clean(&String::from_utf8_lossy(&buffer[..count]))); }
                    Err(_) => {}
                }
            }
            status = child.wait(), if ended.is_none() => { code = status.ok().and_then(|status| status.code()); ended = Some(Instant::now()); }
            () = tokio::time::sleep_until(wait.into()) => { if ended.is_none() { late = true; } break }
            () = stop.cancelled(), if ended.is_none() => { stopped = true; break }
        }
    }
    if ended.is_none() && !late && !stopped {
        // It closed its output and may still be at it.
        tokio::select! {
            status = child.wait() => code = status.ok().and_then(|status| status.code()),
            () = tokio::time::sleep_until(until.into()) => late = true,
            () = stop.cancelled() => stopped = true,
        }
    }
    let left = !late && !stopped && end_group(pid, 0);
    end(pid).await;
    let _ = child.wait().await;
    let folder = std::fs::read_to_string(&note).ok().map(|text| PathBuf::from(text.trim_end())).filter(|folder| folder.is_dir()).unwrap_or_else(|| order.folder.into());
    let _ = std::fs::remove_file(&note);
    Ok(Done { code, output: kept.text(), late, stopped, folder, left })
}

impl Done {
    /// How a model reads it.
    pub fn told(&self, limit: Duration) -> String {
        let mut out = both_ends(self.output.trim_end(), SHOWN);
        let mut add = |line: String| { if !out.is_empty() { out.push('\n'); } out.push_str(&line) };
        if self.stopped {
            add("[The person stopped it.]".into());
        } else if self.late {
            add(format!("[It was ended after {} seconds. Give a longer timeout if it needs one, or background: true for something that keeps running, like a server.]", limit.as_secs()));
        } else if let Some(code) = self.code.filter(|code| *code != 0) {
            add(format!("[exit code {code}]"));
        } else if self.code.is_none() {
            add("[It was ended by a signal. There may not be enough memory.]".into());
        } else if self.output.trim().is_empty() {
            add("[Done. It wrote nothing.]".into());
        }
        if self.left {
            add("[Programs it left running in the background were ended. Use background: true for those.]".into());
        }
        out
    }
}

fn unique() -> u32 {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Something that keeps running: a dev server, a watcher, a bot.
#[derive(Clone, Debug, serde::Serialize)]
pub struct App {
    pub id: String,
    pub name: String,
    pub command: String,
    pub folder: PathBuf,
    /// The project it belongs to.
    pub project: String,
    /// Who started it: a chat, or nobody when the person did.
    pub chat: Option<String>,
    pub pid: u32,
    pub since: u64,
    pub running: bool,
    pub code: Option<i32>,
    /// Somebody ended it. It did not crash.
    pub stopped: bool,
}

struct Held {
    app: Mutex<App>,
    kept: Mutex<Kept>,
    news: broadcast::Sender<String>,
    over: watch::Receiver<bool>,
    rules: Option<Rules>,
    env: Vec<(String, String)>,
}

/// All of them. `changed` rings when one starts or ends.
pub struct Apps {
    all: Mutex<HashMap<String, Arc<Held>>>,
    changed: broadcast::Sender<App>,
}

impl Default for Apps {
    fn default() -> Self {
        Self { all: Mutex::default(), changed: broadcast::channel(64).0 }
    }
}

impl Apps {
    pub fn listen(&self) -> broadcast::Receiver<App> {
        self.changed.subscribe()
    }

    pub fn start(self: &Arc<Self>, order: Order<'_>, name: &str, project: &str, chat: Option<&str>) -> Outcome<App> {
        self.start_as(&format!("app{}", unique()), order, name, project, chat)
    }

    fn start_as(self: &Arc<Self>, id: &str, order: Order<'_>, name: &str, project: &str, chat: Option<&str>) -> Outcome<App> {
        if self.list().iter().filter(|app| app.running).count() >= 24 {
            return Err("There are 24 programs running already. End one first.".into());
        }
        let (mut child, reader) = start(&order, order.command)?;
        let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
        let app = App { id: id.into(), name: if name.is_empty() { order.command.chars().take(60).collect() } else { name.into() }, command: order.command.into(), folder: order.folder.into(), project: project.into(), chat: chat.map(str::to_string), pid: child.id().unwrap_or(0), since, running: true, code: None, stopped: false };
        let (over_in, over) = watch::channel(false);
        let held = Arc::new(Held { app: app.clone().into(), kept: Mutex::default(), news: broadcast::channel(256).0, over, rules: order.rules.cloned(), env: order.env.to_vec() });
        self.all.lock().unwrap().insert(app.id.clone(), held.clone());
        let _ = self.changed.send(app.clone());
        let apps = self.clone();
        tokio::spawn(async move {
            // SAFETY: the pipe is owned here and closed only when this is dropped.
            let Ok(mut pipe) = (unsafe { tokio::io::unix::AsyncFd::register(reader) }) else { return };
            let mut buffer = vec![0u8; 32 * 1024];
            let mut ended = false;
            loop {
                tokio::select! {
                    ready = pipe.readable_mut() => {
                        let Ok(mut ready) = ready else { break };
                        match ready.try_io(|pipe| pipe.get_mut().read(&mut buffer)) {
                            Ok(Ok(0) | Err(_)) => break,
                            Ok(Ok(count)) => {
                                held.kept.lock().unwrap().add(&buffer[..count]);
                                let _ = held.news.send(clean(&String::from_utf8_lossy(&buffer[..count])));
                            }
                            Err(_) => {}
                        }
                    }
                    status = child.wait(), if !ended => {
                        ended = true;
                        held.app.lock().unwrap().code = status.ok().and_then(|status| status.code());
                    }
                    () = tokio::time::sleep(Duration::from_millis(300)), if ended => break,
                }
            }
            if !ended {
                let status = child.wait().await;
                held.app.lock().unwrap().code = status.ok().and_then(|status| status.code());
            }
            let app = { let mut app = held.app.lock().unwrap(); app.running = false; app.clone() };
            let _ = over_in.send(true);
            let _ = apps.changed.send(app);
        });
        Ok(app)
    }

    fn get(&self, id: &str) -> Outcome<Arc<Held>> {
        self.all.lock().unwrap().get(id).cloned().ok_or_else(|| format!("There is no program {id}."))
    }

    pub fn list(&self) -> Vec<App> {
        let mut all: Vec<App> = self.all.lock().unwrap().values().map(|held| held.app.lock().unwrap().clone()).collect();
        all.sort_by_key(|app| std::cmp::Reverse((app.running, app.since)));
        all
    }

    pub fn app(&self, id: &str) -> Outcome<App> {
        Ok(self.get(id)?.app.lock().unwrap().clone())
    }

    /// What it wrote so far, and what it writes from now on.
    pub fn output(&self, id: &str) -> Outcome<(String, broadcast::Receiver<String>)> {
        let held = self.get(id)?;
        let kept = held.kept.lock().unwrap();
        Ok((kept.text(), held.news.subscribe()))
    }

    pub async fn stop(&self, id: &str) -> Outcome<()> {
        let held = self.get(id)?;
        let (pid, running) = { let app = held.app.lock().unwrap(); (app.pid, app.running) };
        if running {
            held.app.lock().unwrap().stopped = true;
            end(pid).await;
            let mut over = held.over.clone();
            let _ = tokio::time::timeout(Duration::from_secs(5), over.wait_for(|over| *over)).await;
        }
        Ok(())
    }

    /// Starts it again the way it was started before.
    pub async fn restart(self: &Arc<Self>, id: &str) -> Outcome<App> {
        self.stop(id).await?;
        let held = self.get(id)?;
        let app = held.app.lock().unwrap().clone();
        self.start_as(&app.id, Order { command: &app.command, folder: &app.folder, rules: held.rules.as_ref(), env: &held.env }, &app.name, &app.project, app.chat.as_deref())
    }

    pub async fn forget(&self, id: &str) -> Outcome<()> {
        self.stop(id).await?;
        if let Some(held) = self.all.lock().unwrap().remove(id) {
            let _ = self.changed.send(held.app.lock().unwrap().clone());
        }
        Ok(())
    }

    /// Waits until it ends or has said something new, for as long as `most`.
    pub async fn wait(&self, id: &str, most: Duration, stop: &CancellationToken) -> Outcome<()> {
        let mut over = self.get(id)?.over.clone();
        tokio::select! {
            _ = over.wait_for(|over| *over) => {}
            () = tokio::time::sleep(most) => {}
            () = stop.cancelled() => {}
        }
        Ok(())
    }

    pub async fn stop_all(&self) {
        let running: Vec<String> = self.list().into_iter().filter(|app| app.running).map(|app| app.id).collect();
        for id in running {
            let _ = self.stop(&id).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn go(command: &str, seconds: f64) -> Done {
        run(Order { command, folder: Path::new("/tmp"), rules: None, env: &[] }, Duration::from_secs_f64(seconds), |_| {}, &CancellationToken::new()).await.unwrap()
    }

    #[tokio::test]
    async fn commands_say_what_happened() {
        let done = go("echo out; echo err >&2; exit 3", 5.0).await;
        assert_eq!((done.output.as_str(), done.code), ("out\nerr\n", Some(3)));
        assert!(done.told(Duration::ZERO).ends_with("[exit code 3]"));
        assert_eq!(go("mkdir -p /tmp/hx-a && cd /tmp/hx-a", 5.0).await.folder, Path::new("/tmp/hx-a"));
        assert_eq!(go("cd /usr && exit 1", 5.0).await.folder, Path::new("/usr"));
        assert!(go("true", 5.0).await.told(Duration::ZERO).contains("wrote nothing"));
    }

    #[tokio::test]
    async fn nothing_stays_behind() {
        let from = Instant::now();
        let done = go("sleep 60 & sleep 61", 0.3).await;
        assert!(done.late && from.elapsed() < Duration::from_secs(4));
        let done = go("sleep 62 & echo hi", 5.0).await;
        assert!(done.left && done.output == "hi\n" && from.elapsed() < Duration::from_secs(6));
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!std::process::Command::new("pgrep").args(["-f", "^sleep 6[012]$"]).status().unwrap().success());
    }

    #[tokio::test]
    async fn it_can_be_stopped() {
        let stop = CancellationToken::new();
        let later = stop.clone();
        tokio::spawn(async move { tokio::time::sleep(Duration::from_millis(200)).await; later.cancel() });
        let done = run(Order { command: "echo a; sleep 50", folder: Path::new("/tmp"), rules: None, env: &[] }, Duration::from_secs(60), |_| {}, &stop).await.unwrap();
        assert!(done.stopped && done.output == "a\n");
    }

    #[tokio::test]
    async fn a_lot_of_output_is_fine() {
        let done = go("seq 1 400000", 20.0).await;
        assert!(done.output.starts_with("1\n2\n") && done.output.ends_with("400000\n") && done.output.len() < 900_000);
        assert!(done.told(Duration::ZERO).len() < SHOWN + 300);
    }

    #[tokio::test]
    async fn programs_keep_running_until_they_are_stopped() {
        let apps = Arc::new(Apps::default());
        let app = apps.start(Order { command: "trap 'echo bye; exit 0' TERM; echo ready; while :; do sleep 0.1; done", folder: Path::new("/tmp"), rules: None, env: &[] }, "", "p", None).unwrap();
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert_eq!(apps.output(&app.id).unwrap().0, "ready\n");
        apps.stop(&app.id).await.unwrap();
        assert!(!apps.app(&app.id).unwrap().running);
        let said = apps.output(&app.id).unwrap().0;
        assert!(said.starts_with("ready\n") && said.ends_with("bye\n"), "{said}");
        assert_eq!(apps.restart(&app.id).await.unwrap().id, app.id);
        apps.forget(&app.id).await.unwrap();
        assert!(apps.list().is_empty());
    }

    #[test]
    fn output_is_cleaned() {
        assert_eq!(clean("\u{1b}[31mred\u{1b}[0m\r\n10%\r50%\r100%\nab\u{8}c\u{1b}]0;title\u{7}"), "red\n100%\nac");
    }
}
