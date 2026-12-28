//! `harnex`: the one program that goes on the server.

mod alerts;
mod devices;
mod install;
mod keys;
mod pair;
mod place;
mod rpc;
mod serve;
mod update;

use anyhow::{Result, bail};

const HELP: &str = "Harnex, coding agents for your phone

  harnex install              put it on this server and keep it running
  harnex pair                 make the code that binds a phone to this server
      --host 203.0.113.7        the address the phone should use
      --ssh-port 22             the port SSH has here
      --minutes 10              how long the code works
      --json                    for programs
  harnex devices              the phones that may come in
  harnex devices remove NAME  shut one out
  harnex status               is it running?
  harnex doctor               look for what is wrong
  harnex back                 take the version from before the last update
  harnex uninstall [--all]    take it away (--all: its settings and chats too)
";

fn main() {
    // Git asks this program for the token, when Harnex started Git.
    if let Ok(token) = std::env::var("HARNEX_ASKPASS") {
        match std::env::args().nth(1).and_then(|question| harnex_host::git::askpass(&question, &token)) {
            Some(answer) => println!("{answer}"),
            None => std::process::exit(1),
        }
        return;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = tokio::runtime::Builder::new_multi_thread().enable_all().build().map_err(Into::into).and_then(|runtime| runtime.block_on(run(&args)));
    if let Err(why) = done {
        eprintln!("\n{why:#}\n");
        std::process::exit(1);
    }
}

fn after<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().position(|arg| arg == name).and_then(|at| args.get(at + 1)).map(String::as_str)
}

fn day(at: u64) -> String {
    let ago = harnex_harness::store::now().saturating_sub(at) / 60_000;
    match ago { 0 => "just now".into(), 1..60 => format!("{ago} min ago"), 60..1440 => format!("{} h ago", ago / 60), _ => format!("{} days ago", ago / 1440) }
}

async fn run(args: &[String]) -> Result<()> {
    let has = |name: &str| args.iter().any(|arg| arg == name);
    match args.first().map(String::as_str) {
        Some("serve") => {
            tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into())).with_ansi(false).without_time().with_target(false).init();
            serve::run().await
        }
        Some("install") => {
            if has("--password-first") {
                install::take_password();
            }
            install::install().await?;
            if !has("--quiet") {
                println!("  Now make the code for your phone:\n\n    harnex pair\n");
            }
            Ok(())
        }
        Some("pair") => {
            if install::version_running().is_none() {
                bail!("Harnex is not running here. Start it with: harnex install");
            }
            let hosts: Vec<String> = after(args, "--host").map(|hosts| hosts.split(',').map(|host| host.trim().to_string()).collect()).unwrap_or_default();
            let minutes = after(args, "--minutes").and_then(|text| text.parse().ok()).unwrap_or(10);
            let shown = pair::new(&hosts, after(args, "--ssh-port").and_then(|text| text.parse().ok()), minutes).await?;
            if has("--json") {
                println!("{}", serde_json::to_string(&shown)?);
                return Ok(());
            }
            if let Some(picture) = pair::picture(&shown.link) {
                println!("\n{picture}");
            }
            println!("  Open Harnex on your phone, tap \"I have a code\" and paste this:\n\n{}\n", shown.code);
            println!("  Address  {}, SSH port {}, user {}", shown.hosts.join(" or "), shown.ssh, shown.user);
            println!("  Works    once, for {minutes} minutes. Whoever has it can control this server, so do not share it.\n");
            for note in shown.notes {
                println!("  Careful: {note}\n");
            }
            Ok(())
        }
        Some("devices") if args.get(1).is_some_and(|arg| arg == "remove") => {
            let Some(name) = args.get(2) else { bail!("Say which one: harnex devices remove NAME") };
            println!("{} cannot come in any more.", devices::remove(name)?.name);
            Ok(())
        }
        Some("devices") => {
            let all = devices::list();
            if all.is_empty() {
                println!("No phone is paired. Make a code with: harnex pair");
            }
            for device in all {
                println!("{:<16} {:<28} last here {}", device.id, device.name, day(device.seen));
            }
            Ok(())
        }
        Some("status") => {
            match install::version_running() {
                Some(version) => println!("Harnex {version} is running. {} paired.", match devices::list().len() { 1 => "1 phone is".into(), count => format!("{count} phones are") }),
                None => bail!("Harnex is not running. Start it with: harnex install"),
            }
            Ok(())
        }
        Some("doctor") => { doctor().await; Ok(()) }
        Some("back") => {
            update::back().await?;
            install::install().await?;
            println!("{} is back.", update::all().last().map(|update| update.to.clone()).unwrap_or_default());
            Ok(())
        }
        Some("uninstall") => install::uninstall(has("--all")),
        Some("--version" | "-V" | "version") => { println!("harnex {}", env!("CARGO_PKG_VERSION")); Ok(()) }
        None | Some("help" | "--help" | "-h") => { print!("{HELP}"); Ok(()) }
        Some(other) => bail!("\"{other}\" is not known.\n\n{HELP}"),
    }
}

/// Everything that usually goes wrong, one line each.
async fn doctor() {
    let line = |good: bool, name: &str, text: String| println!("  {} {name:<10} {text}", if good { "ok " } else { "BAD" });
    let about = harnex_host::system::about();
    let state = harnex_host::system::Meter::default().state(false);
    println!("\nHarnex {} on {} ({}, {} cores, {:.1} GB)\n", env!("CARGO_PKG_VERSION"), about.system, about.arch, about.cores, state.memory_all as f64 / 1e9);
    let version = install::version_running();
    line(version.is_some(), "Running", version.map_or("no. Start it with: harnex install".into(), |version| format!("version {version} on 127.0.0.1:{}", place::port())));
    let ssh = pair::ssh();
    let answers = std::net::TcpStream::connect(("127.0.0.1", ssh.port)).is_ok();
    line(answers, "SSH", if answers { format!("answers on port {}", ssh.port) } else { format!("does not answer on port {}", ssh.port) });
    for note in &ssh.notes {
        line(false, "SSH", note.clone());
    }
    let hosts = pair::hosts().await;
    line(!hosts.is_empty(), "Address", if hosts.is_empty() { "not known. Use: harnex pair --host ADDRESS".into() } else { hosts.join(", ") });
    let git = std::process::Command::new("git").arg("--version").output().ok().map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string());
    line(git.is_some(), "Git", git.unwrap_or("missing. Install it with: sudo apt install git".into()));
    line(harnex_sandbox::works(), "Sandbox", if harnex_sandbox::works() { "works, agents stay inside their project".into() } else { "this kernel is too old for it, so agents ask before every command".into() });
    let tight = state.memory_all < 2_500_000_000 && state.swap_all < 1_000_000_000;
    line(!tight, "Memory", if tight { "little of it and no swap. Add swap in the app, under Server".into() } else { format!("{:.1} GB, swap {:.1} GB", state.memory_all as f64 / 1e9, state.swap_all as f64 / 1e9) });
    line(state.disk_all.saturating_sub(state.disk) > 3 << 30, "Disk", format!("{:.0} GB free", state.disk_all.saturating_sub(state.disk) as f64 / 1e9));
    if !install::has_systemd() {
        let text = install::alone().trim_start_matches("Service").trim();
        line(!text.contains("no cron"), "Service", text.into());
    }
    println!();
}
