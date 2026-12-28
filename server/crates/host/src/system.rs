//! Numbers from `/proc`: processor, memory, disk, network and processes.

use serde::Serialize;
use std::{
    collections::{HashMap, VecDeque},
    sync::Mutex,
    time::Instant,
};

#[derive(Clone, Debug, Default, Serialize)]
pub struct About {
    pub host: String,
    pub system: String,
    pub kernel: String,
    pub arch: String,
    pub cpu: String,
    pub cores: usize,
    pub user: String,
    pub addresses: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Now {
    pub at: u64,
    /// Percent of the whole machine.
    pub cpu: f32,
    pub memory: u64,
    /// Bytes a second.
    pub down: u64,
    pub up: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct State {
    pub now: Now,
    pub cores: Vec<f32>,
    pub load: [f32; 3],
    pub up_for: u64,
    pub memory_all: u64,
    pub swap: u64,
    pub swap_all: u64,
    pub disk: u64,
    pub disk_all: u64,
    /// Processes that take the most.
    pub top: Vec<Process>,
    pub processes: usize,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Process {
    pub pid: u32,
    pub name: String,
    pub command: String,
    pub user: String,
    /// Percent of one core.
    pub cpu: f32,
    pub memory: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Port {
    pub port: u16,
    pub pid: Option<u32>,
    pub name: String,
    /// Others can reach it too, as far as the firewall lets them.
    pub open: bool,
}

#[derive(Default)]
struct Before {
    at: Option<Instant>,
    cores: Vec<(u64, u64)>,
    net: (u64, u64),
    processes: HashMap<u32, u64>,
    /// The last hour, one value every ten seconds.
    history: VecDeque<Now>,
    kept_at: Option<Instant>,
}

#[derive(Default)]
pub struct Meter {
    before: Mutex<Before>,
}

fn text(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

pub fn about() -> About {
    let info = text("/proc/cpuinfo");
    let release = text("/etc/os-release");
    let field = |name: &str| info.lines().find(|line| line.starts_with(name)).and_then(|line| line.split_once(':')).map(|(_, value)| value.trim().to_string());
    About {
        host: text("/proc/sys/kernel/hostname").trim().into(),
        system: release.lines().find_map(|line| line.strip_prefix("PRETTY_NAME=")).unwrap_or("Linux").trim_matches('"').into(),
        kernel: text("/proc/sys/kernel/osrelease").trim().into(),
        arch: std::env::consts::ARCH.into(),
        cpu: field("model name").or_else(|| field("Hardware")).unwrap_or_else(|| if std::env::consts::ARCH == "aarch64" { "Arm".into() } else { "Unknown".into() }),
        cores: std::thread::available_parallelism().map_or(1, |count| count.get()),
        // SAFETY: a plain system call.
        user: user_name(unsafe { libc::getuid() }),
        addresses: addresses(),
    }
}

fn user_name(uid: u32) -> String {
    text("/etc/passwd").lines().find_map(|line| { let mut parts = line.split(':'); let name = parts.next()?; (parts.nth(1)?.parse::<u32>().ok()? == uid).then(|| name.to_string()) }).unwrap_or_else(|| uid.to_string())
}

/// The addresses other machines could know this one by.
pub fn addresses() -> Vec<String> {
    let mut out = vec![];
    // Asking for a way out does not send anything.
    for target in ["1.1.1.1:53", "[2606:4700:4700::1111]:53"] {
        let from = if target.starts_with('[') { "[::]:0" } else { "0.0.0.0:0" };
        if let Ok(socket) = std::net::UdpSocket::bind(from) && socket.connect(target).is_ok() && let Ok(address) = socket.local_addr() && !address.ip().is_unspecified() {
            out.push(address.ip().to_string());
        }
    }
    out
}

fn memory() -> HashMap<String, u64> {
    text("/proc/meminfo").lines().filter_map(|line| { let (name, value) = line.split_once(':')?; Some((name.to_string(), value.split_whitespace().next()?.parse::<u64>().ok()? * 1024)) }).collect()
}

/// All and used bytes of the disk a path is on.
pub fn disk(path: &str) -> (u64, u64) {
    let Ok(path) = std::ffi::CString::new(path) else { return (0, 0) };
    // SAFETY: `stat` is filled in by the call, and only read when it worked.
    unsafe {
        let mut stat: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(path.as_ptr(), &mut stat) != 0 {
            return (0, 0);
        }
        #[allow(clippy::unnecessary_cast)]
        let (size, all, free) = (stat.f_frsize as u64, stat.f_blocks as u64, stat.f_bavail as u64);
        (all * size, (all - free.min(all)) * size)
    }
}

impl Meter {
    /// How it is right now, compared with the last time somebody asked.
    pub fn state(&self, with_processes: bool) -> State {
        let mut before = self.before.lock().unwrap();
        let seconds = before.at.map_or(0.0, |at| at.elapsed().as_secs_f32()).max(0.001);
        let first = before.at.is_none();
        before.at = Some(Instant::now());
        // Each core: busy and all, in ticks.
        let cores: Vec<(u64, u64)> = text("/proc/stat").lines().filter(|line| line.starts_with("cpu")).map(|line| { let numbers: Vec<u64> = line.split_whitespace().skip(1).filter_map(|number| number.parse().ok()).collect(); let all: u64 = numbers.iter().take(8).sum(); (all - numbers.get(3).unwrap_or(&0) - numbers.get(4).unwrap_or(&0), all) }).collect();
        let mut busy: Vec<f32> = cores.iter().enumerate().map(|(i, (busy, all))| { let old = before.cores.get(i).copied().unwrap_or((0, 0)); let all = all.saturating_sub(old.1); if first || all == 0 { 0.0 } else { (busy.saturating_sub(old.0) as f32 / all as f32 * 100.0).clamp(0.0, 100.0) } }).collect();
        before.cores = cores;
        let cpu = if busy.is_empty() { 0.0 } else { busy.remove(0) };
        let net = text("/proc/net/dev").lines().skip(2).filter_map(|line| line.split_once(':')).filter(|(name, _)| !matches!(name.trim(), "lo") && !name.trim().starts_with("docker") && !name.trim().starts_with("veth") && !name.trim().starts_with("br-")).fold((0u64, 0u64), |sum, (_, rest)| { let numbers: Vec<u64> = rest.split_whitespace().filter_map(|number| number.parse().ok()).collect(); (sum.0 + numbers.first().unwrap_or(&0), sum.1 + numbers.get(8).unwrap_or(&0)) });
        let rate = |new: u64, old: u64| if first { 0 } else { (new.saturating_sub(old) as f32 / seconds) as u64 };
        let (down, up) = (rate(net.0, before.net.0), rate(net.1, before.net.1));
        before.net = net;
        let memory = memory();
        let get = |name: &str| memory.get(name).copied().unwrap_or(0);
        let now = Now { at: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64, cpu, memory: get("MemTotal").saturating_sub(get("MemAvailable")), down, up };
        if !first && before.kept_at.is_none_or(|at| at.elapsed().as_secs() >= 10) {
            before.kept_at = Some(Instant::now());
            before.history.push_back(now);
            while before.history.len() > 360 {
                before.history.pop_front();
            }
        }
        let load: Vec<f32> = text("/proc/loadavg").split_whitespace().take(3).filter_map(|number| number.parse().ok()).collect();
        let (disk_all, disk) = disk("/");
        let (mut top, mut processes) = (vec![], 0);
        if with_processes {
            (top, processes) = self.processes(&mut before, seconds, first);
        }
        State {
            now,
            cores: busy,
            load: [load.first().copied().unwrap_or(0.0), load.get(1).copied().unwrap_or(0.0), load.get(2).copied().unwrap_or(0.0)],
            up_for: text("/proc/uptime").split('.').next().and_then(|seconds| seconds.parse().ok()).unwrap_or(0),
            memory_all: get("MemTotal"),
            swap: get("SwapTotal").saturating_sub(get("SwapFree")),
            swap_all: get("SwapTotal"),
            disk,
            disk_all,
            top,
            processes,
        }
    }

    fn processes(&self, before: &mut Before, seconds: f32, first: bool) -> (Vec<Process>, usize) {
        // SAFETY: plain system calls.
        let (ticks, page) = unsafe { (libc::sysconf(libc::_SC_CLK_TCK) as f32, libc::sysconf(libc::_SC_PAGESIZE) as u64) };
        let mut times = HashMap::new();
        let mut all = vec![];
        for entry in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
            let Some(pid) = entry.file_name().to_str().and_then(|name| name.parse::<u32>().ok()) else { continue };
            let stat = text(&format!("/proc/{pid}/stat"));
            // The name is in brackets and can hold anything.
            let Some((start, rest)) = stat.rsplit_once(')') else { continue };
            let name = start.split_once('(').map(|(_, name)| name.to_string()).unwrap_or_default();
            let fields: Vec<&str> = rest.split_whitespace().collect();
            let number = |at: usize| fields.get(at).and_then(|field| field.parse::<u64>().ok()).unwrap_or(0);
            let time = number(11) + number(12);
            times.insert(pid, time);
            let used = before.processes.get(&pid).map_or(0, |old| time.saturating_sub(*old));
            all.push(Process { pid, name, command: String::new(), user: String::new(), cpu: if first { 0.0 } else { used as f32 / ticks / seconds * 100.0 }, memory: number(21) * page });
        }
        before.processes = times;
        let count = all.len();
        all.sort_by(|a, b| (b.cpu * 1e8 + b.memory as f32).total_cmp(&(a.cpu * 1e8 + a.memory as f32)));
        let mut top: Vec<Process> = all.iter().take(20).cloned().collect();
        all.sort_by_key(|process| std::cmp::Reverse(process.memory));
        for process in all.into_iter().take(20) {
            if !top.iter().any(|each| each.pid == process.pid) {
                top.push(process);
            }
        }
        for process in &mut top {
            process.command = text(&format!("/proc/{}/cmdline", process.pid)).replace('\0', " ").trim().chars().take(300).collect();
            process.user = std::fs::metadata(format!("/proc/{}", process.pid)).map(|about| user_name(std::os::unix::fs::MetadataExt::uid(&about))).unwrap_or_default();
        }
        (top, count)
    }

    pub fn history(&self) -> Vec<Now> {
        self.before.lock().unwrap().history.iter().copied().collect()
    }
}

/// Everything that listens for connections, and who it is.
pub fn ports() -> Vec<Port> {
    let mut found: HashMap<u16, (String, bool)> = HashMap::new();
    for file in ["/proc/net/tcp", "/proc/net/tcp6"] {
        for line in text(file).lines().skip(1) {
            let fields: Vec<&str> = line.split_whitespace().collect();
            // 0A means: it listens.
            if fields.get(3) != Some(&"0A") {
                continue;
            }
            let Some((address, port)) = fields[1].split_once(':') else { continue };
            let Ok(port) = u16::from_str_radix(port, 16) else { continue };
            let open = !(address == "0100007F" || address == "00000000000000000000000001000000" || address.ends_with("0100007F"));
            let entry = found.entry(port).or_insert_with(|| (fields.get(9).unwrap_or(&"").to_string(), open));
            entry.1 |= open;
        }
    }
    let mut owners: HashMap<String, (u32, String)> = HashMap::new();
    for entry in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|name| name.parse::<u32>().ok()) else { continue };
        for fd in std::fs::read_dir(entry.path().join("fd")).into_iter().flatten().flatten() {
            if let Some(inode) = std::fs::read_link(fd.path()).ok().and_then(|link| link.to_str().and_then(|link| link.strip_prefix("socket:[")).map(|inode| inode.trim_end_matches(']').to_string())) {
                owners.entry(inode).or_insert_with(|| (pid, text(&format!("/proc/{pid}/comm")).trim().into()));
            }
        }
    }
    let mut all: Vec<Port> = found.into_iter().map(|(port, (inode, open))| { let owner = owners.get(&inode); Port { port, pid: owner.map(|owner| owner.0), name: owner.map(|owner| owner.1.clone()).unwrap_or_default(), open } }).collect();
    all.sort_by_key(|port| port.port);
    all
}

/// Ends a process. First it is asked to, and with `hard` it is not.
pub fn end(pid: u32, hard: bool) -> anyhow::Result<()> {
    if pid <= 1 || pid == std::process::id() {
        anyhow::bail!("That would end the server or Harnex itself");
    }
    // SAFETY: a plain system call.
    if unsafe { libc::kill(pid as i32, if hard { libc::SIGKILL } else { libc::SIGTERM }) } == 0 {
        return Ok(());
    }
    let why = std::io::Error::last_os_error();
    if why.raw_os_error() == Some(libc::EPERM) {
        let done = std::process::Command::new("sudo").args(["-n", "kill", if hard { "-9" } else { "-15" }, &pid.to_string()]).output()?;
        if done.status.success() {
            return Ok(());
        }
    }
    anyhow::bail!("It cannot be ended: {why}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_make_sense() {
        let meter = Meter::default();
        meter.state(true);
        let until = Instant::now() + std::time::Duration::from_millis(300);
        while Instant::now() < until { std::hint::spin_loop() }
        let state = meter.state(true);
        assert!(state.memory_all > 100_000_000 && state.now.memory < state.memory_all);
        assert!(state.disk_all > state.disk && state.disk > 0);
        assert!(state.now.cpu > 0.0 && state.now.cpu <= 100.0 && !state.cores.is_empty());
        let me = state.top.iter().find(|process| process.pid == std::process::id()).expect("this test is busy");
        assert!(me.cpu > 20.0 && me.memory > 1_000_000 && !me.user.is_empty());
        assert_eq!(meter.history().len(), 1);
        assert!(!about().system.is_empty());
    }

    #[test]
    fn it_knows_who_listens() {
        let line = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = line.local_addr().unwrap().port();
        let found = ports().into_iter().find(|each| each.port == port).unwrap();
        assert_eq!(found.pid, Some(std::process::id()));
        assert!(!found.open);
        assert!(end(1, false).is_err());
    }
}
