//! Commands of an agent run in a sandbox of the Linux kernel itself. Nothing has to be installed.
//!
//! * Landlock decides about files: everything may be read except where secrets are, and only the
//!   project, temporary folders and package caches may be written.
//! * Seccomp takes away what a build never needs, and the internet when the person turned that off.
//! * `no_new_privs` comes with both, so `sudo` does nothing in here.
//!
//! The rules are put on the new process between `fork` and `exec` and can never be taken off again,
//! not by the command and not by anything it starts.

use landlock::{ABI, Access, AccessFs, CompatLevel, Compatible, PathBeneath, PathFd, Ruleset, RulesetAttr, RulesetCreated, RulesetCreatedAttr, RulesetStatus, Scope};
use seccompiler::{BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter, SeccompRule};
use std::{
    collections::BTreeMap,
    io,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    sync::OnceLock,
};

/// Names in a home folder that hold keys. A command in the sandbox cannot even read them.
const SECRET: &[&str] = &[".ssh", ".gnupg", ".aws", ".azure", ".kube", ".docker", ".netrc", ".git-credentials", ".pgpass", ".password-store", ".harnex", ".oci", ".claude", ".codex", ".bash_history", ".zsh_history", ".vault-token", ".terraform.d"];
/// Folders inside `.config` that do too.
const SECRET_CONFIG: &[&str] = &["gh", "gcloud", "hub", "rclone", "doctl", "op", "sops"];
/// Where tools keep what they download. They may write here, or no install would ever work.
const CACHES: &[&str] = &[".cache", ".npm", ".pnpm-store", ".local/share/pnpm", ".yarn", ".bun/install", ".cargo/registry", ".cargo/git", ".cargo/.package-cache", ".cargo/.global-cache", ".rustup/tmp", ".gradle", ".m2", "go/pkg", ".gem", ".bundle", ".composer", ".nuget", ".deno", ".local/share/virtualenvs", ".ivy2", ".pub-cache"];

#[derive(Clone, Debug, PartialEq)]
pub struct Rules {
    /// Folders that may be changed.
    pub write: Vec<PathBuf>,
    /// Folders that may not even be read, besides the usual ones.
    pub hide: Vec<PathBuf>,
    pub internet: bool,
}

/// Whether this kernel can do it. Without it, commands have to be asked about.
pub fn works() -> bool {
    static WORKS: OnceLock<bool> = OnceLock::new();
    *WORKS.get_or_init(|| {
        let mut probe = std::process::Command::new("/bin/true");
        let rules = Rules { write: vec!["/tmp".into()], hide: vec![], internet: true };
        enclose(&mut probe, &rules).is_ok() && probe.status().is_ok_and(|status| status.success())
    })
}

/// Puts the rules on a command that has not started yet.
pub fn enclose(command: &mut std::process::Command, rules: &Rules) -> io::Result<()> {
    let filter = calls(rules.internet).map_err(io::Error::other)?;
    let mut files = Some(files(rules).map_err(io::Error::other)?);
    // SAFETY: between fork and exec only system calls are made here. Everything that needs memory
    // was prepared above.
    unsafe {
        command.pre_exec(move || {
            let Some(files) = files.take() else { return Err(io::Error::from_raw_os_error(libc::EPERM)) };
            let status = files.restrict_self().map_err(|_| io::Error::from_raw_os_error(libc::EPERM))?;
            if status.ruleset == RulesetStatus::NotEnforced {
                return Err(io::Error::from_raw_os_error(libc::ENOSYS));
            }
            seccompiler::apply_filter(&filter).map_err(|_| io::Error::from_raw_os_error(libc::EPERM))
        });
    }
    Ok(())
}

fn files(rules: &Rules) -> Result<RulesetCreated, landlock::RulesetError> {
    let abi = ABI::V6;
    let all = AccessFs::from_all(abi);
    let read = AccessFs::from_read(abi);
    let mut set = Ruleset::default().set_compatibility(CompatLevel::BestEffort).handle_access(all)?.scope(Scope::Signal)?.create()?;
    let add = |set: RulesetCreated, path: &Path, access| -> Result<RulesetCreated, landlock::RulesetError> {
        let Ok(fd) = PathFd::new(path) else { return Ok(set) };
        // A rule for a single file may only hold what makes sense for a file.
        let access = if path.is_dir() { access } else { access & AccessFs::from_file(abi) };
        set.add_rule(PathBeneath::new(fd, access))
    };
    for path in readable(rules) {
        set = add(set, &path, read)?;
    }
    for path in ["/dev/null", "/dev/zero", "/dev/full", "/dev/random", "/dev/urandom", "/dev/tty", "/dev/ptmx", "/dev/pts", "/dev/shm", "/dev/fd"] {
        set = add(set, Path::new(path), all)?;
    }
    for path in writable(rules) {
        set = add(set, &path, all)?;
    }
    Ok(set)
}

/// Landlock can only allow. So a folder with something to hide in it is opened up, and everything
/// beside the hidden part is allowed one by one.
fn readable(rules: &Rules) -> Vec<PathBuf> {
    let home = home();
    let mut hidden: Vec<PathBuf> = rules.hide.clone();
    for home in [Some(home), Some(PathBuf::from("/root"))].into_iter().flatten() {
        hidden.extend(SECRET.iter().map(|name| home.join(name)));
        hidden.extend(SECRET_CONFIG.iter().map(|name| home.join(".config").join(name)));
    }
    hidden.extend(["/etc/shadow", "/etc/gshadow", "/etc/ssh", "/etc/sudoers", "/etc/sudoers.d", "/run/docker.sock", "/var/run/docker.sock", "/run/user", "/var/lib/docker", "/var/lib/harnex"].map(PathBuf::from));
    let hidden: Vec<PathBuf> = hidden.into_iter().filter_map(|path| path.canonicalize().ok()).collect();
    let mut out = vec![];
    open_up(Path::new("/"), &hidden, &mut out);
    out
}

fn open_up(folder: &Path, hidden: &[PathBuf], out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for path in entries.flatten().map(|entry| entry.path()) {
        if hidden.contains(&path) {
            continue;
        }
        if path.is_symlink() {
            continue; // What it points to counts by itself.
        }
        if hidden.iter().any(|each| each.starts_with(&path)) { open_up(&path, hidden, out) } else { out.push(path) }
    }
}

fn writable(rules: &Rules) -> Vec<PathBuf> {
    let home = home();
    let mut out: Vec<PathBuf> = ["/tmp", "/var/tmp"].iter().map(PathBuf::from).collect();
    out.extend(CACHES.iter().map(|name| home.join(name)).filter(|path| path.exists()));
    out.extend(rules.write.iter().filter_map(|path| path.canonicalize().ok()));
    out
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| "/root".into(), PathBuf::from)
}

/// Calls no build or test needs. They answer with an error instead of ending the program.
fn calls(internet: bool) -> Result<BpfProgram, seccompiler::BackendError> {
    let mut rules: BTreeMap<i64, Vec<SeccompRule>> = [libc::SYS_ptrace, libc::SYS_process_vm_readv, libc::SYS_process_vm_writev, libc::SYS_kexec_load, libc::SYS_bpf, libc::SYS_perf_event_open, libc::SYS_mount, libc::SYS_umount2, libc::SYS_pivot_root, libc::SYS_init_module, libc::SYS_finit_module, libc::SYS_delete_module, libc::SYS_reboot, libc::SYS_swapon, libc::SYS_swapoff, libc::SYS_keyctl, libc::SYS_add_key, libc::SYS_request_key, libc::SYS_io_uring_setup, libc::SYS_userfaultfd]
        .into_iter()
        .map(|call| (call, vec![]))
        .collect();
    if !internet {
        // No new connections. Programs can still talk to each other on this machine over pipes and files.
        let family = |family: i32| SeccompRule::new(vec![SeccompCondition::new(0, SeccompCmpArgLen::Dword, SeccompCmpOp::Eq, family as u64)?]);
        rules.insert(libc::SYS_socket, [libc::AF_INET, libc::AF_INET6, libc::AF_PACKET, libc::AF_VSOCK].into_iter().map(family).collect::<Result<_, _>>()?);
    }
    SeccompFilter::new(rules, SeccompAction::Allow, SeccompAction::Errno(libc::EPERM as u32), std::env::consts::ARCH.try_into()?)?.try_into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn run(script: &str, rules: &Rules) -> bool {
        let mut command = Command::new("sh");
        command.args(["-c", script]).stderr(std::process::Stdio::null()).stdout(std::process::Stdio::null());
        enclose(&mut command, rules).unwrap();
        command.status().unwrap().success()
    }

    #[test]
    fn a_command_stays_in_its_project() {
        if !works() {
            eprintln!("This kernel has no Landlock. Skipped.");
            return;
        }
        let around = tempfile::Builder::new().prefix("harnex-box").tempdir_in(home()).unwrap();
        let (project, other, secret) = (around.path().join("project"), around.path().join("other"), around.path().join("secret"));
        for folder in [&project, &other, &secret] {
            std::fs::create_dir(folder).unwrap();
            std::fs::write(folder.join("a"), "x").unwrap();
        }
        let rules = Rules { write: vec![project.clone()], hide: vec![secret.clone()], internet: true };
        let [project, other, secret] = [project, other, secret].map(|path| path.display().to_string());
        assert!(run(&format!("echo y > {project}/b && cat {project}/b && rm {project}/b"), &rules));
        assert!(run(&format!("cat {other}/a"), &rules), "it may read elsewhere");
        assert!(!run(&format!("echo y > {other}/a"), &rules), "it may not write elsewhere");
        assert!(!run(&format!("rm {other}/a"), &rules));
        assert!(!run(&format!("cat {secret}/a"), &rules), "secrets are hidden");
        assert!(!run(&format!("sh -c 'sh -c \"cat {secret}/a\"'"), &rules), "also from what it starts");
        assert!(!run("cat /etc/shadow", &rules));
        assert!(run("echo x > /tmp/harnex-box-test && rm /tmp/harnex-box-test && echo > /dev/null", &rules));
    }

    #[test]
    fn the_internet_can_be_off() {
        if !works() {
            return;
        }
        let script = "python3 -c 'import socket; socket.socket(socket.AF_INET).close()'";
        let rules = |internet| Rules { write: vec![], hide: vec![], internet };
        if run(script, &rules(true)) {
            assert!(!run(script, &rules(false)));
        }
    }
}
