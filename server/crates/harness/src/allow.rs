//! Decides what may happen by itself.

use crate::config::Mode;
use harnex_tools::safety;

#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Go { boxed: bool },
    /// `always` is what a yes for good would allow.
    Ask { why: String, always: Option<String>, grave: bool, boxed: bool },
    No(String),
}

/// Everything a decision depends on.
pub struct Case<'a> {
    pub mode: Mode,
    /// This server can put commands into a sandbox.
    pub can_box: bool,
    /// What the person allowed for this project.
    pub allowed: &'a [String],
    /// What the person said "always" to in this chat.
    pub always: &'a dyn Fn(&str) -> bool,
}

pub const PLAN: &str = "You are in plan mode: you may look at everything, but change nothing. Say what you would do, and the person can switch you to a mode where you may do it.";

/// A command. `outside` says that the agent wants it out of the sandbox, and why.
pub fn command(case: &Case, command: &str, outside: Option<&str>) -> Verdict {
    if safety::is_fatal(command) {
        return Verdict::No("Harnex never runs this: it would take the whole server, or Harnex itself, down with it.".into());
    }
    let grave = safety::is_grave(command);
    match case.mode {
        Mode::Full => Verdict::Go { boxed: false },
        Mode::Plan if grave || outside.is_some() => Verdict::No(PLAN.into()),
        // The sandbox sees to it that nothing is changed.
        Mode::Plan => if safety::is_harmless(command) || case.can_box { Verdict::Go { boxed: case.can_box } } else { Verdict::No(PLAN.into()) },
        _ if grave => Verdict::Ask { why: format!("{}This cannot be taken back, or it reaches beyond the project.", outside.filter(|why| !why.is_empty()).map(|why| format!("{}. ", why.trim_end_matches('.'))).unwrap_or_default()), always: None, grave: true, boxed: false },
        _ if outside.is_some() => {
            if safety::is_allowed(command, case.allowed) {
                return Verdict::Go { boxed: false };
            }
            let why = outside.unwrap_or_default().trim_end_matches('.');
            Verdict::Ask { why: format!("{why}{}It runs outside the sandbox.", if why.is_empty() { "" } else { ". " }), always: safety::rule_for(command), grave: false, boxed: false }
        }
        _ if safety::is_harmless(command) => Verdict::Go { boxed: case.can_box },
        Mode::Auto if case.can_box => Verdict::Go { boxed: true },
        _ if safety::is_allowed(command, case.allowed) => Verdict::Go { boxed: case.can_box },
        _ => Verdict::Ask { why: String::new(), always: safety::rule_for(command), grave: false, boxed: case.can_box },
    }
}

/// Changing a file.
pub fn write(case: &Case, inside: bool, own: bool) -> Verdict {
    if own {
        return Verdict::No("Harnex's own files are closed to agents.".into());
    }
    match case.mode {
        Mode::Full => Verdict::Go { boxed: false },
        Mode::Plan => Verdict::No(PLAN.into()),
        _ if !inside => Verdict::Ask { why: "This file is outside the project.".into(), always: None, grave: true, boxed: false },
        Mode::Auto => Verdict::Go { boxed: false },
        Mode::Ask if (case.always)("edit") => Verdict::Go { boxed: false },
        Mode::Ask => Verdict::Ask { why: String::new(), always: Some("edit".into()), grave: false, boxed: false },
    }
}

/// Something that leaves the server: a tool of an MCP server, or a page in the browser.
pub fn reach(case: &Case, name: &str, only_reads: bool) -> Verdict {
    match case.mode {
        Mode::Full => Verdict::Go { boxed: false },
        _ if only_reads || (case.always)(name) => Verdict::Go { boxed: false },
        Mode::Plan => Verdict::No(PLAN.into()),
        _ => Verdict::Ask { why: String::new(), always: Some(name.into()), grave: false, boxed: false },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case(mode: Mode, can_box: bool) -> Case<'static> {
        Case { mode, can_box, allowed: &[], always: &|_| false }
    }
    fn go(verdict: Verdict) -> bool {
        matches!(verdict, Verdict::Go { .. })
    }
    fn asks(verdict: Verdict) -> bool {
        matches!(verdict, Verdict::Ask { .. })
    }

    #[test]
    fn each_mode_does_what_it_says() {
        for (mode, look, test, push, outside) in [(Mode::Plan, "go", "go", "no", "no"), (Mode::Ask, "go", "ask", "ask", "ask"), (Mode::Auto, "go", "go", "ask", "ask"), (Mode::Full, "go", "go", "go", "go")] {
            let case = case(mode, true);
            for (verdict, wanted) in [(command(&case, "ls", None), look), (command(&case, "npm test", None), test), (command(&case, "git push", None), push), (command(&case, "npm test", Some("x")), outside)] {
                let is = match verdict { Verdict::Go { .. } => "go", Verdict::Ask { .. } => "ask", Verdict::No(_) => "no" };
                assert_eq!(is, wanted, "{mode:?}");
            }
        }
    }

    #[test]
    fn without_a_sandbox_free_means_asking() {
        assert!(asks(command(&case(Mode::Auto, false), "npm test", None)));
        assert!(go(command(&case(Mode::Auto, false), "ls", None)));
        assert!(!go(command(&case(Mode::Plan, false), "npm test", None)));
    }

    #[test]
    fn nobody_can_allow_the_end_of_the_server() {
        for mode in [Mode::Plan, Mode::Ask, Mode::Auto, Mode::Full] {
            assert!(matches!(command(&case(mode, true), "sudo rm -rf /", None), Verdict::No(_)));
            assert!(matches!(write(&case(mode, true), false, true), Verdict::No(_)));
        }
    }

    #[test]
    fn files() {
        assert!(go(write(&case(Mode::Auto, true), true, false)) && asks(write(&case(Mode::Auto, true), false, false)));
        assert!(asks(write(&case(Mode::Ask, true), true, false)));
        let always = Case { always: &|what| what == "edit", ..case(Mode::Ask, true) };
        assert!(go(write(&always, true, false)) && asks(write(&always, false, false)));
    }
}
