//! Puts Harnex on this server and takes it off again.

use crate::{keys, place};
use anyhow::{Context, Result, bail};
use harnex_harness::store;
use std::{io::IsTerminal, os::unix::fs::PermissionsExt, path::Path, process::{Command, Stdio}, time::Duration};

const UNIT: &str = "/etc/systemd/system/harnex.service";
const LINK: &str = "/usr/local/bin/harnex";

fn is_root() -> bool {
    // SAFETY: a plain system call.
    unsafe { libc::geteuid() == 0 }
}

/// What sudo wants to hear, when the app sent it along for this one time.
static PASSWORD: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// The first line that comes in is the password for sudo. It is kept nowhere.
pub fn take_password() {
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    let _ = PASSWORD.set(line.trim_end_matches(['\r', '\n']).to_string());
}

/// With more rights. It may ask for the password when somebody sits in front of it.
fn rights(program: &str, args: &[&str]) -> Result<()> {
    if let Some(password) = PASSWORD.get().filter(|_| !is_root()) {
        let mut child = Command::new("sudo").args(["-S", "-p", "", program]).args(args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().context("sudo could not be started")?;
        std::io::Write::write_all(&mut child.stdin.take().context("no way in")?, format!("{password}\n").as_bytes())?;
        let out = child.wait_with_output()?;
        if !out.status.success() {
            bail!("{program}: {}", String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("it did not work"));
        }
        return Ok(());
    }
    let mut command = if is_root() { Command::new(program) } else { let mut command = Command::new("sudo"); if !std::io::stdin().is_terminal() { command.arg("-n"); } command.arg(program); command };
    let out = command.args(args).stdout(Stdio::null()).stderr(Stdio::piped()).stdin(Stdio::inherit()).output().with_context(|| format!("{program} could not be started"))?;
    if !out.status.success() {
        bail!("{program}: {}", String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("it did not work"));
    }
    Ok(())
}

fn put(text: &str, path: &str) -> Result<()> {
    let beside = place::root().join("part");
    store::write(&beside, text.as_bytes())?;
    let done = rights("install", &["-m", "644", &beside.to_string_lossy(), path]);
    let _ = std::fs::remove_file(beside);
    done
}

fn has(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|folder| folder.join(program).exists()))
}

pub fn has_systemd() -> bool {
    Path::new("/run/systemd/system").exists()
}

/// On servers with SELinux, like Oracle Linux, systemd only starts what is marked as a program.
pub fn mark(program: &Path) {
    if Path::new("/sys/fs/selinux/enforce").exists() {
        let _ = Command::new("chcon").args(["-t", "bin_t"]).arg(program).output();
    }
}

/// Is it a program for this machine, whole, and Harnex?
pub fn check_program(path: &Path, sha256: &str) -> Result<()> {
    use sha2::{Digest, Sha256};
    let bytes = std::fs::read(path).context("The new program did not arrive")?;
    let sum: String = Sha256::digest(&bytes).iter().map(|byte| format!("{byte:02x}")).collect();
    if !crate::devices::same(&sum, &sha256.to_lowercase()) {
        bail!("The new program arrived broken. Try again");
    }
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
    let out = Command::new(path).arg("--version").output().context("The new program does not run on this server")?;
    if !out.status.success() || !String::from_utf8_lossy(&out.stdout).starts_with("harnex ") {
        bail!("The new program does not run on this server");
    }
    Ok(())
}

pub fn unit() -> String {
    // SAFETY: a plain system call.
    let uid = unsafe { libc::getuid() };
    let (user, home, root) = (harnex_host::system::about().user, place::home(), place::root());
    format!(
        "# Made by `harnex install`. `harnex uninstall` takes it away.
[Unit]
Description=Harnex, coding agents for your phone
After=network-online.target
Wants=network-online.target

[Service]
User={user}
Environment=HOME={home}
Environment=HARNEX_HOME={root}
WorkingDirectory={home}
ExecStart={program} serve
Restart=always
RestartSec=2
# Harnex ends its own programs in order. What is left after that goes too.
KillMode=mixed
TimeoutStopSec=20
# When a build eats all the memory, the build ends and not Harnex.
OOMPolicy=continue
OOMScoreAdjust=-300
LimitNOFILE=65536
# The way around the sandbox of the agents: asking systemd to start something for them.
InaccessiblePaths=-/run/user/{uid}/bus -/run/user/{uid}/systemd

[Install]
WantedBy=multi-user.target
",
        home = home.display(),
        root = root.display(),
        program = place::program().display()
    )
}

pub async fn install() -> Result<()> {
    let say = |text: &str| println!("  {text}");
    println!("\nHarnex {}\n", env!("CARGO_PKG_VERSION"));
    store::private_folder(&place::root())?;
    store::private_folder(&place::data())?;
    let me = std::env::current_exe()?;
    let program = place::program();
    if me.canonicalize().ok() != program.canonicalize().ok() || !program.exists() {
        std::fs::create_dir_all(program.parent().context("no folder")?)?;
        let beside = program.with_extension("part");
        std::fs::copy(&me, &beside)?;
        std::fs::set_permissions(&beside, std::fs::Permissions::from_mode(0o755))?;
        std::fs::rename(&beside, &program)?;
    }
    mark(&program);
    say(&format!("Program    {}", program.display()));
    if !has("git") {
        say("Git        is missing, installing it");
        let done = if has("apt-get") { rights("apt-get", &["update", "-qq"]).and_then(|()| rights("apt-get", &["install", "-y", "-qq", "git"])) } else if has("dnf") { rights("dnf", &["install", "-y", "-q", "git"]) } else if has("apk") { rights("apk", &["add", "git"]) } else { Err(anyhow::anyhow!("there is no installer known here")) };
        if let Err(why) = done {
            say(&format!("Git        could not be installed ({why}). Please install it yourself, agents need it"));
        }
    }
    if has_systemd() {
        let done = put(&unit(), UNIT).and_then(|()| rights("systemctl", &["daemon-reload"])).and_then(|()| rights("systemctl", &["enable", "harnex.service"])).and_then(|()| rights("systemctl", &["restart", "harnex.service"]));
        match done {
            Ok(()) => say("Service    harnex.service, it starts with the server"),
            Err(why) => { say(&format!("Service    not possible without sudo ({why})")); by_itself()?; say(alone()) }
        }
    } else {
        by_itself()?;
        say(alone());
    }
    // So that `harnex pair` works from everywhere.
    if rights("ln", &["-sfn", &program.to_string_lossy(), LINK]).is_err() {
        let local = place::home().join(".local/bin");
        let _ = std::fs::create_dir_all(&local);
        let _ = std::fs::remove_file(local.join("harnex"));
        let _ = std::os::unix::fs::symlink(&program, local.join("harnex"));
    }
    for _ in 0..60 {
        if version_running().is_some() {
            say("Running    yes\n");
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    bail!("It was installed, but it does not answer. Look at: harnex doctor")
}

/// What starts Harnex after the server was restarted, when systemd does not.
pub fn alone() -> &'static str {
    if has("crontab") { "Service    runs now, and cron starts it with the server" } else { "Service    runs now. There is no systemd and no cron here, so after a restart of the server run: harnex install" }
}

/// Without systemd: started now, and by cron with the server.
fn by_itself() -> Result<()> {
    use std::os::unix::process::CommandExt;
    let program = place::program();
    if has("crontab") {
        let old = Command::new("crontab").arg("-l").output().map(|out| String::from_utf8_lossy(&out.stdout).into_owned()).unwrap_or_default();
        let mut lines: Vec<&str> = old.lines().filter(|line| !line.ends_with("# harnex")).collect();
        let line = format!("@reboot HARNEX_HOME='{}' '{}' serve >/dev/null 2>&1 # harnex", place::root().display(), program.display());
        lines.push(&line);
        let mut child = Command::new("crontab").arg("-").stdin(Stdio::piped()).spawn()?;
        std::io::Write::write_all(child.stdin.as_mut().context("no way in")?, format!("{}\n", lines.join("\n")).as_bytes())?;
        child.wait()?;
    }
    stop_other();
    let log = std::fs::OpenOptions::new().create(true).append(true).open(place::data().join("harnex.log"))?;
    let mut command = Command::new(&program);
    command.arg("serve").current_dir(place::home()).stdin(Stdio::null()).stdout(log.try_clone()?).stderr(log);
    // SAFETY: only a system call between fork and exec.
    unsafe { command.pre_exec(|| { libc::setsid(); Ok(()) }) };
    command.spawn()?;
    Ok(())
}

/// Ends a Harnex of this user that was started without systemd.
fn stop_other() {
    let Ok(program) = place::program().canonicalize() else { return };
    let find = || std::fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok()).filter(|pid| *pid != std::process::id() && std::fs::read_link(format!("/proc/{pid}/exe")).is_ok_and(|exe| exe.to_string_lossy().trim_end_matches(" (deleted)") == program.to_string_lossy()) && std::fs::read_to_string(format!("/proc/{pid}/cmdline")).is_ok_and(|line| line.contains("\0serve"))).collect::<Vec<_>>();
    for pid in find() {
        // SAFETY: a plain system call.
        unsafe { libc::kill(pid as i32, libc::SIGTERM) };
    }
    for _ in 0..100 {
        if find().is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Which version answers on this machine, if any.
pub fn version_running() -> Option<String> {
    version_at(place::port())
}

pub fn version_at(port: u16) -> Option<String> {
    use std::io::{Read, Write};
    let mut line = std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(2)).ok()?;
    line.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    line.write_all(b"GET /health HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\n\r\n").ok()?;
    let mut text = String::new();
    line.read_to_string(&mut text).ok()?;
    text.starts_with("HTTP/1.1 200").then(|| text.rsplit("\r\n\r\n").next().unwrap_or_default().trim().to_string())
}

/// Takes the program and the phones' keys away. Projects stay, and so does the data unless it is asked for.
pub fn uninstall(all: bool) -> Result<()> {
    if Path::new(UNIT).exists() {
        rights("systemctl", &["disable", "--now", "harnex.service"])?;
        rights("rm", &["-f", UNIT])?;
        rights("systemctl", &["daemon-reload"])?;
    }
    if let Ok(out) = Command::new("crontab").arg("-l").output() {
        let old = String::from_utf8_lossy(&out.stdout).into_owned();
        if old.lines().any(|line| line.ends_with("# harnex")) {
            let mut child = Command::new("crontab").arg("-").stdin(Stdio::piped()).spawn()?;
            let left: Vec<&str> = old.lines().filter(|line| !line.ends_with("# harnex")).collect();
            std::io::Write::write_all(child.stdin.as_mut().context("no way in")?, format!("{}\n", left.join("\n")).as_bytes())?;
            child.wait()?;
        }
    }
    stop_other();
    keys::remove_all()?;
    if std::fs::read_link(LINK).is_ok_and(|to| to == place::program()) {
        let _ = rights("rm", &["-f", LINK]);
    }
    let local = place::home().join(".local/bin/harnex");
    if std::fs::read_link(&local).is_ok_and(|to| to == place::program()) {
        let _ = std::fs::remove_file(local);
    }
    let _ = std::fs::remove_dir_all(place::root().join("bin"));
    if all {
        std::fs::remove_dir_all(place::data())?;
        let _ = std::fs::remove_dir_all(place::root().join("tools"));
        if Path::new("/etc/apparmor.d/harnex-chromium").exists() {
            let _ = rights("rm", &["-f", "/etc/apparmor.d/harnex-chromium"]);
        }
        let _ = std::fs::remove_dir(place::root());
        println!("Harnex is gone, and everything it kept. Your projects are where they were.");
    } else {
        println!("Harnex is gone. Your projects are where they were, and its settings and chats are still in {}.", place::data().display());
    }
    Ok(())
}

/// Small servers run out of memory when something is built. Room on the disk helps.
pub async fn add_swap(gb: u64) -> Result<()> {
    use harnex_host::services::with_rights;
    let file = "/swapfile.harnex";
    if Path::new(file).exists() {
        bail!("There is a swap file from Harnex already");
    }
    let gb = gb.clamp(1, 8);
    let (all, used) = harnex_host::system::disk("/");
    if all.saturating_sub(used) < (gb + 3) << 30 {
        bail!("There is not enough free disk for that");
    }
    let mb = (gb * 1024).to_string();
    // Not `fallocate`: some file systems refuse to swap to what it makes.
    let done = async {
        with_rights("dd", &["if=/dev/zero", &format!("of={file}"), "bs=1M", &format!("count={mb}"), "status=none"]).await?;
        with_rights("chmod", &["600", file]).await?;
        with_rights("mkswap", &[file]).await?;
        with_rights("swapon", &[file]).await
    };
    if let Err(why) = done.await {
        let _ = with_rights("rm", &["-f", file]).await;
        return Err(why);
    }
    let table = std::fs::read_to_string("/etc/fstab").unwrap_or_default();
    if !table.contains(file) {
        put(&format!("{}\n{file} none swap sw 0 0\n", table.trim_end()), "/etc/fstab")?;
    }
    Ok(())
}
