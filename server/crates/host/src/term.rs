//! Terminals that stay open while the phone is away.

use anyhow::{Result, anyhow, bail};
use serde::Serialize;
use std::{
    collections::{BTreeMap, VecDeque},
    fs::File,
    io::{Read, Write},
    os::fd::{AsRawFd, FromRawFd},
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::broadcast;

const KEPT: usize = 256 * 1024;

#[derive(Clone, Debug, Serialize)]
pub struct About {
    pub id: String,
    pub name: String,
    pub folder: String,
    pub made: u64,
    pub ended: bool,
    /// What it ended with, when it is known.
    pub code: Option<i32>,
    /// The agent it is for, and what is done to it. Empty for a terminal of the person.
    pub agent: String,
    pub what: String,
}

/// A program that runs in a terminal instead of a shell.
#[derive(Clone, Debug, Default)]
pub struct Runs {
    pub words: Vec<String>,
    /// All of its surroundings.
    pub env: Vec<(String, String)>,
    pub agent: String,
    pub what: String,
}

struct Term {
    about: Mutex<About>,
    pid: i32,
    master: Mutex<File>,
    /// What was written, and how much of all there was is not kept any more.
    kept: Mutex<(VecDeque<u8>, u64)>,
    live: broadcast::Sender<Piece>,
}

#[derive(Clone, Debug)]
pub struct Piece {
    /// Where in everything that was ever written this ends.
    pub until: u64,
    pub bytes: Arc<[u8]>,
    pub ended: bool,
}

#[derive(Default)]
pub struct Terms {
    all: Mutex<BTreeMap<String, Arc<Term>>>,
    count: Mutex<u32>,
    /// Rings when what ran in one is over.
    over: Over,
}

struct Over(broadcast::Sender<About>);
impl Default for Over {
    fn default() -> Self {
        Self(broadcast::channel(16).0)
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

fn size(rows: u16, cols: u16) -> libc::winsize {
    libc::winsize { ws_row: rows.clamp(2, 500), ws_col: cols.clamp(2, 1000), ws_xpixel: 0, ws_ypixel: 0 }
}

impl Terms {
    pub fn open(self: &Arc<Self>, folder: &Path, name: &str, rows: u16, cols: u16) -> Result<About> {
        self.start(folder, name, rows, cols, None)
    }

    /// Hears of every terminal in which the program ended.
    pub fn ends(&self) -> broadcast::Receiver<About> {
        self.over.0.subscribe()
    }

    pub fn start(self: &Arc<Self>, folder: &Path, name: &str, rows: u16, cols: u16, runs: Option<Runs>) -> Result<About> {
        {
            // Jobs that are over only stay to be read. The oldest make room.
            let mut all = self.all.lock().unwrap();
            let mut over: Vec<(u64, String)> = all.values().map(|term| term.about.lock().unwrap().clone()).filter(|about| about.ended && !about.what.is_empty()).map(|about| (about.made, about.id)).collect();
            over.sort();
            for (_, id) in over.iter().take(over.len().saturating_sub(4)) {
                all.remove(id);
            }
        }
        if self.all.lock().unwrap().values().filter(|term| !term.about.lock().unwrap().ended).count() >= 12 {
            bail!("Twelve terminals are open already. Close one first");
        }
        let (mut master, mut slave) = (-1, -1);
        let mut size = size(rows, cols);
        // SAFETY: the call fills in both descriptors, which are owned right after.
        let (master, slave) = unsafe {
            if libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null_mut(), &raw mut size) != 0 {
                return Err(anyhow!("No terminal could be opened: {}", std::io::Error::last_os_error()));
            }
            libc::fcntl(master, libc::F_SETFD, libc::FD_CLOEXEC);
            libc::fcntl(slave, libc::F_SETFD, libc::FD_CLOEXEC);
            (File::from_raw_fd(master), File::from_raw_fd(slave))
        };
        let shell = login_shell();
        let mut command = std::process::Command::new(runs.as_ref().and_then(|runs| runs.words.first()).unwrap_or(&shell));
        let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
        match &runs {
            Some(runs) => { command.args(runs.words.iter().skip(1)).env_clear().envs(runs.env.iter().map(|(name, value)| (name, value))); }
            None => { command.arg("-l"); }
        }
        command.current_dir(if folder.is_dir() { folder } else { Path::new(&home) }).env("TERM", "xterm-256color").env("COLORTERM", "truecolor").env("SHELL", &shell);
        if std::env::var_os("LANG").is_none() {
            command.env("LANG", "C.UTF-8");
        }
        for name in ["NOTIFY_SOCKET", "INVOCATION_ID", "JOURNAL_STREAM", "RUST_LOG", "SYSTEMD_EXEC_PID", "MEMORY_PRESSURE_WATCH", "MEMORY_PRESSURE_WRITE"] {
            command.env_remove(name);
        }
        command.stdin(slave.try_clone()?).stdout(slave.try_clone()?).stderr(slave);
        use std::os::unix::process::CommandExt;
        // SAFETY: only system calls between fork and exec.
        unsafe {
            command.pre_exec(|| {
                libc::setsid();
                if libc::ioctl(0, libc::TIOCSCTTY as _, 0) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut child = command.spawn()?;
        drop(command);
        let number = { let mut count = self.count.lock().unwrap(); *count += 1; *count };
        let about = About { id: format!("t{number}"), name: if name.is_empty() { format!("Terminal {number}") } else { name.into() }, folder: folder.display().to_string(), made: now(), ended: false, code: None, agent: runs.as_ref().map(|runs| runs.agent.clone()).unwrap_or_default(), what: runs.as_ref().map(|runs| runs.what.clone()).unwrap_or_default() };
        let over = self.over.0.clone();
        let mut from = master.try_clone()?;
        let term = Arc::new(Term { about: about.clone().into(), pid: child.id() as i32, master: master.into(), kept: Mutex::default(), live: broadcast::channel(1024).0 });
        self.all.lock().unwrap().insert(about.id.clone(), term.clone());
        std::thread::Builder::new().name("terminal".into()).stack_size(128 * 1024).spawn(move || {
            let mut buffer = [0u8; 16 * 1024];
            // Ends with an error when the last program in it is gone.
            while let Ok(count) = from.read(&mut buffer) {
                if count == 0 {
                    break;
                }
                term.wrote(&buffer[..count], false);
            }
            let code = child.wait().ok().and_then(|status| status.code());
            let about = { let mut about = term.about.lock().unwrap(); about.ended = true; about.code = code; about.clone() };
            term.wrote(b"", true);
            let _ = over.send(about);
        })?;
        Ok(about)
    }

    fn get(&self, id: &str) -> Result<Arc<Term>> {
        self.all.lock().unwrap().get(id).cloned().ok_or_else(|| anyhow!("That terminal is closed"))
    }

    pub fn about(&self, id: &str) -> Result<About> {
        Ok(self.get(id)?.about.lock().unwrap().clone())
    }

    pub fn list(&self) -> Vec<About> {
        let mut all: Vec<About> = self.all.lock().unwrap().values().map(|term| term.about.lock().unwrap().clone()).collect();
        all.sort_by_key(|about| about.made);
        all
    }

    /// Everything since `from` that is still kept, where that ends, and what comes from now on.
    pub fn listen(&self, id: &str, from: u64) -> Result<(Vec<u8>, u64, bool, broadcast::Receiver<Piece>)> {
        let term = self.get(id)?;
        let kept = term.kept.lock().unwrap();
        let (live, ended) = (term.live.subscribe(), term.about.lock().unwrap().ended);
        let until = kept.1 + kept.0.len() as u64;
        let skip = if from > until { 0 } else { from.saturating_sub(kept.1) as usize };
        Ok((kept.0.iter().skip(skip).copied().collect(), until, ended, live))
    }

    pub fn write(&self, id: &str, bytes: &[u8]) -> Result<()> {
        let term = self.get(id)?;
        let mut master = term.master.lock().unwrap();
        Ok(master.write_all(bytes)?)
    }

    pub fn resize(&self, id: &str, rows: u16, cols: u16) -> Result<()> {
        let term = self.get(id)?;
        let size = size(rows, cols);
        // SAFETY: a plain system call on a descriptor that is open.
        unsafe { libc::ioctl(term.master.lock().unwrap().as_raw_fd(), libc::TIOCSWINSZ as _, &raw const size) };
        Ok(())
    }

    pub fn rename(&self, id: &str, name: &str) -> Result<()> {
        self.get(id)?.about.lock().unwrap().name = name.trim().chars().take(40).collect();
        Ok(())
    }

    pub fn close(&self, id: &str) -> Result<()> {
        let term = self.get(id)?;
        self.all.lock().unwrap().remove(id);
        if !term.about.lock().unwrap().ended {
            // SAFETY: plain system calls. The session was made by `setsid` above.
            unsafe { libc::killpg(term.pid, libc::SIGHUP) };
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(2));
                if !term.about.lock().unwrap().ended {
                    // SAFETY: as above. The leader was not waited for yet, so the number is still its own.
                    unsafe { libc::killpg(term.pid, libc::SIGKILL) };
                }
            });
        }
        Ok(())
    }
}

impl Term {
    fn wrote(&self, bytes: &[u8], ended: bool) {
        let mut kept = self.kept.lock().unwrap();
        kept.0.extend(bytes);
        let over = kept.0.len().saturating_sub(KEPT);
        kept.0.drain(..over);
        kept.1 += over as u64;
        let _ = self.live.send(Piece { until: kept.1 + kept.0.len() as u64, bytes: bytes.into(), ended });
    }
}

fn login_shell() -> String {
    // SAFETY: a plain system call.
    let uid = unsafe { libc::getuid() };
    std::fs::read_to_string("/etc/passwd").ok().and_then(|text| text.lines().find_map(|line| { let parts: Vec<&str> = line.split(':').collect(); (parts.get(2)?.parse::<u32>().ok()? == uid).then(|| parts.get(6).map(|shell| shell.to_string()))? })).filter(|shell| !shell.ends_with("nologin") && !shell.ends_with("false") && Path::new(shell).exists()).unwrap_or_else(|| if Path::new("/bin/bash").exists() { "/bin/bash".into() } else { "/bin/sh".into() })
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn until(terms: &Terms, id: &str, what: &str) -> String {
        for _ in 0..100 {
            let text = String::from_utf8_lossy(&terms.listen(id, 0).unwrap().0).into_owned();
            if text.contains(what) {
                return text;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{what} never came")
    }

    #[tokio::test]
    async fn a_terminal_stays_and_catches_up() {
        let terms = Arc::new(Terms::default());
        let about = terms.open(Path::new("/tmp"), "", 30, 90).unwrap();
        terms.write(&about.id, b"stty size; echo a$((40+2))b; tty\n").unwrap();
        let text = until(&terms, &about.id, "/dev/pts/").await;
        assert!(text.contains("a42b") && text.contains("30 90"), "{text}");
        let (_, at, _, mut live) = terms.listen(&about.id, 0).unwrap();
        terms.resize(&about.id, 20, 40).unwrap();
        terms.write(&about.id, b"stty size\n").unwrap();
        until(&terms, &about.id, "20 40").await;
        assert!(live.recv().await.unwrap().until > at);
        let later = String::from_utf8_lossy(&terms.listen(&about.id, at).unwrap().0).into_owned();
        assert!(later.contains("20 40") && !later.contains("a42b"));
        // Control and C ends what runs, not the terminal.
        terms.write(&about.id, b"sleep 100\n").unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        terms.write(&about.id, b"\x03").unwrap();
        terms.write(&about.id, b"echo back$((1+1))\n").unwrap();
        until(&terms, &about.id, "back2").await;
        terms.write(&about.id, b"exit\n").unwrap();
        for _ in 0..40 { if terms.list()[0].ended { break } tokio::time::sleep(Duration::from_millis(50)).await }
        assert!(terms.list()[0].ended);
        terms.close(&about.id).unwrap();
        assert!(terms.list().is_empty());
    }
}
