//! Every agent Harnex knows: how it is got, started, signed in to and out of, and what it is told
//! in words of its own.

use crate::{Tools, provider::Format, toolbox::quoted};
use serde::Serialize;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug)]
pub struct Agent {
    pub id: &'static str,
    pub name: &'static str,
    /// The name of its logo in the app.
    pub icon: &'static str,
    pub maker: &'static str,
    pub programs: &'static [&'static str],
    pub(crate) start: Start,
    pub get: Get,
    pub docs: &'static str,
    /// Words that sign in. Without any the program itself does it when it is opened.
    pub login: Option<&'static [&'static str]>,
    /// What the person has to know while they sign in.
    pub login_note: &'static str,
    /// There is an account to sign in to, and not only a key.
    pub account: bool,
    pub logout: &'static [&'static str],
    /// Words that open it for a person, when it is not the program alone.
    pub cli: Option<(&'static str, &'static [&'static str])>,
    /// Opens one conversation again. `{}` is its name.
    pub resume: &'static [&'static str],
    /// The variable that carries a key of the person, and the page where one is made.
    pub key: Option<&'static str>,
    pub key_page: &'static str,
    /// Which languages of a provider it understands, the best first. None: it only works with its own.
    pub takes: &'static [Format],
    pub helpers: Helpers,
    /// Ways to sign in that open no window, and the variable each one needs.
    pub(crate) quiet_ways: &'static [(&'static str, &'static str)],
    pub knobs: &'static [Knob],
    pub(crate) asks: Asks,
    pub draws: bool,
    /// Something its makers want people to know. Shown before anybody signs in.
    pub care: &'static str,
}

/// Where it comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Get {
    Npm(&'static str),
    Pip(&'static str),
    /// What its makers say to run.
    Script(&'static str),
}

/// How a program is asked who is signed in, and how much of the plan is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asks {
    /// Only what the protocol says.
    Protocol,
    Claude,
    Codex,
    Grok,
    /// It only says how much is used, and not who is signed in.
    Antigravity,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Start {
    /// The program understands the protocol itself, with these words after its name.
    Itself(&'static [&'static str]),
    /// A small Node.js program stands in between and is told where the program is.
    Adapter { package: &'static str, entry: &'static str, program_in: &'static str },
    /// Pi speaks a language of its own. `pi.rs` translates.
    Pi,
}

/// Whether it starts helpers of its own, and how that is turned off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Helpers {
    /// It reports each one as a conversation of its own.
    Told,
    /// They show up as one of its tools.
    Tool,
    None,
}

/// Something that can be set for one agent and that its program calls by a name of its own.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Knob {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    #[serde(flatten)]
    pub kind: Kind,
    #[serde(skip)]
    pub(crate) how: How,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case", tag = "as", content = "of")]
pub enum Kind {
    Switch,
    Text,
    Pick(&'static [(&'static str, &'static str)]),
}

/// How the program hears about it.
#[derive(Clone, Copy, Debug)]
pub(crate) enum How {
    /// A variable. A switch that is on sets it to 1.
    Env(&'static str),
    /// Words behind the program's name. A switch that is on adds them, a text follows them.
    Flag(&'static str),
    /// A place in the settings that are handed over as JSON, with dots between the parts.
    Config(&'static str),
}

const fn env(id: &'static str, name: &'static str, about: &'static str, kind: Kind, how: &'static str) -> Knob {
    Knob { id, name, about, kind, how: How::Env(how) }
}
const fn flag(id: &'static str, name: &'static str, about: &'static str, kind: Kind, how: &'static str) -> Knob {
    Knob { id, name, about, kind, how: How::Flag(how) }
}
const fn config(id: &'static str, name: &'static str, about: &'static str, kind: Kind, how: &'static str) -> Knob {
    Knob { id, name, about, kind, how: How::Config(how) }
}

use Format::{Anthropic, Chat, Responses};
use Kind::{Pick, Switch, Text};

const NONE: Agent = Agent {
    id: "", name: "", icon: "", maker: "", programs: &[], start: Start::Itself(&["acp"]), get: Get::Script(""), docs: "", login: None, login_note: "", account: true, logout: &[], cli: None, resume: &[],
    key: None, key_page: "", takes: &[], helpers: Helpers::Tool, quiet_ways: &[], knobs: &[], asks: Asks::Protocol, draws: false, care: "",
};

pub const AGENTS: &[Agent] = &[
    Agent {
        id: "claude", name: "Claude Code", icon: "claude", maker: "Anthropic", programs: &["claude"],
        start: Start::Adapter { package: "@agentclientprotocol/claude-agent-acp", entry: "dist/index.js", program_in: "CLAUDE_CODE_EXECUTABLE" },
        get: Get::Npm("@anthropic-ai/claude-code"), docs: "https://code.claude.com/docs", login: Some(&["auth", "login"]), login_note: "Open the page, sign in, copy the code it shows you and paste it here.", logout: &["auth", "logout"], resume: &["--resume", "{}"],
        key: Some("ANTHROPIC_API_KEY"), key_page: "https://platform.claude.com/settings/keys", takes: &[Anthropic], helpers: Helpers::Told, asks: Asks::Claude,
        care: "You sign in to Claude Code itself, in its own words. Harnex never sees or keeps that sign-in.",
        knobs: &[
            env("helperModel", "Model for its helpers", "Leave it empty to let it choose.", Text, "CLAUDE_CODE_SUBAGENT_MODEL"),
            env("output", "Longest answer", "In tokens.", Text, "CLAUDE_CODE_MAX_OUTPUT_TOKENS"),
            env("quietNet", "Only the connections it needs", "No statistics and no reports of errors.", Switch, "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC"),
        ],
        ..NONE
    },
    Agent {
        id: "codex", name: "Codex", icon: "openai", maker: "OpenAI", programs: &["codex"],
        start: Start::Adapter { package: "@agentclientprotocol/codex-acp", entry: "dist/index.js", program_in: "CODEX_PATH" },
        get: Get::Npm("@openai/codex"), docs: "https://developers.openai.com/codex", login: Some(&["login", "--device-auth"]), login_note: "Open the page and type the code you see here.", logout: &["logout"], resume: &["resume", "{}"],
        key: Some("OPENAI_API_KEY"), key_page: "https://platform.openai.com/api-keys", takes: &[Responses], helpers: Helpers::Told, asks: Asks::Codex, draws: true,
        quiet_ways: &[("api-key", "CODEX_API_KEY"), ("api-key", "OPENAI_API_KEY")],
        knobs: &[
            config("net", "Commands may use the network", "Inside its own sandbox.", Switch, "sandbox_workspace_write.network_access"),
            config("search", "Searching the web", "Where it looks things up.", Pick(&[("cached", "What is stored"), ("live", "Live"), ("disabled", "Not at all")]), "web_search"),
            config("summary", "What it tells of its thinking", "", Pick(&[("auto", "As it likes"), ("concise", "Short"), ("detailed", "In detail"), ("none", "Nothing")]), "model_reasoning_summary"),
        ],
        ..NONE
    },
    Agent {
        id: "antigravity", name: "Antigravity", icon: "antigravity", maker: "Google", programs: &["agy"], start: Start::Itself(&["acp", "--process-per-session"]),
        get: Get::Script("curl -fsSL https://antigravity.google/cli/install.sh | bash"), docs: "https://antigravity.google/docs/cli/reference/", login_note: "It opens and shows an address. Sign in there and paste what you get.",
        key: Some("GEMINI_API_KEY"), key_page: "https://aistudio.google.com/apikey", quiet_ways: &[("gemini-api-key", "GEMINI_API_KEY")], asks: Asks::Antigravity,
        care: "Google does not support other apps that use Antigravity with a personal Google account, and says it may suspend the account. A Gemini API key is the safe way.",
        knobs: &[
            flag("sandbox", "Commands in a sandbox", "They then cannot reach what is outside of the project.", Switch, "--sandbox"),
            flag("agent", "Which of its agents", "Leave it empty for its usual one.", Text, "--agent"),
            flag("quiet", "No statistics", "It then sends nothing about how it is used.", Switch, "--disable-telemetry"),
        ],
        ..NONE
    },
    Agent {
        id: "grok", name: "Grok Build", icon: "grok", maker: "xAI", programs: &["grok"], start: Start::Itself(&["agent", "stdio"]),
        get: Get::Script("curl -fsSL https://x.ai/cli/unified/install.sh | bash"), docs: "https://docs.x.ai/build/overview", login: Some(&["login", "--device-auth"]), login_note: "Open the page and type the code you see here.", logout: &["logout"],
        takes: &[Chat, Responses], key: Some("XAI_API_KEY"), key_page: "https://console.x.ai", quiet_ways: &[("cached_token", ""), ("xai.api_key", "XAI_API_KEY")], asks: Asks::Grok,
        knobs: &[
            env("fetch", "Reading pages", "Its own way to read pages.", Pick(&[("1", "On"), ("0", "Off")]), "GROK_WEB_FETCH"),
            env("memory", "Its own memory", "What it remembers from one conversation to the next.", Pick(&[("1", "On"), ("0", "Off")]), "GROK_MEMORY"),
        ],
        ..NONE
    },
    Agent {
        id: "cursor", name: "Cursor", icon: "cursorApp", maker: "Cursor", programs: &["cursor-agent"], start: Start::Itself(&["acp"]),
        get: Get::Script("curl https://cursor.com/install -fsS | bash"), docs: "https://cursor.com/cli", login: Some(&["login"]), login_note: "Open the page and sign in. It notices by itself.", logout: &["logout"], key: Some("CURSOR_API_KEY"), key_page: "https://cursor.com/dashboard", ..NONE
    },
    Agent {
        id: "opencode", name: "OpenCode", icon: "opencode", maker: "SST", programs: &["opencode"], start: Start::Itself(&["acp"]),
        get: Get::Npm("opencode-ai"), docs: "https://opencode.ai/docs", login: Some(&["auth", "login"]), login_note: "Choose a provider with the arrow keys, then do what it says.", logout: &["auth", "logout"], resume: &["--session", "{}"], takes: &[Chat, Anthropic],
        care: "It has some free models that work without signing in.",
        knobs: &[
            config("small", "Model for small things", "For titles and the like, as provider/model.", Text, "small_model"),
            env("lsp", "Language servers", "", Pick(&[("false", "On"), ("true", "Off")]), "OPENCODE_DISABLE_LSP_DOWNLOAD"),
            flag("pure", "Without plugins", "", Switch, "--pure"),
        ],
        ..NONE
    },
    Agent {
        id: "pi", name: "Pi", icon: "pi", maker: "Earendil", programs: &["pi"], start: Start::Pi,
        get: Get::Npm("@earendil-works/pi-coding-agent"), docs: "https://pi.dev", login_note: "Type /login in it and choose a provider.", resume: &["--session-id", "{}"], takes: &[Chat, Anthropic, Responses], helpers: Helpers::None,
        knobs: &[
            flag("tools", "Tools it has", "Names with commas between them. Leave it empty for its usual ones.", Text, "--tools"),
            flag("noSkills", "Without skills", "", Switch, "--no-skills"),
            flag("noContext", "Without AGENTS.md", "It then does not read what the project says about itself.", Switch, "--no-context-files"),
        ],
        ..NONE
    },
    Agent {
        id: "command", name: "Command Code", icon: "command", maker: "Command Code", programs: &["command-code", "commandcode", "cmdc"], start: Start::Itself(&["acp"]),
        get: Get::Npm("command-code"), docs: "https://commandcode.ai/docs", login: Some(&["login"]), login_note: "Open the page and sign in.", logout: &["logout"], resume: &["--resume", "{}"], key: Some("COMMAND_CODE_API_KEY"), key_page: "https://commandcode.ai/studio",
        knobs: &[env("local", "Only your own providers", "Nothing goes to Command Code itself. Add a provider with /connect in it first.", Switch, "CMD_LOCAL_ONLY")],
        ..NONE
    },
    Agent {
        id: "gemini", name: "Gemini CLI", icon: "gemini", maker: "Google", programs: &["gemini"], start: Start::Itself(&["--acp", "--skip-trust"]),
        get: Get::Npm("@google/gemini-cli"), docs: "https://geminicli.com/docs", account: false, login_note: "Google ended the sign-in with a personal account for this one. It needs a key.", key: Some("GEMINI_API_KEY"), key_page: "https://aistudio.google.com/apikey", quiet_ways: &[("gemini-api-key", "GEMINI_API_KEY")],
        knobs: &[flag("extensions", "Extensions it has", "Names with commas between them, or none.", Text, "--extensions")],
        ..NONE
    },
    Agent {
        id: "copilot", name: "GitHub Copilot", icon: "github", maker: "GitHub", programs: &["copilot"], start: Start::Itself(&["--acp"]),
        get: Get::Npm("@github/copilot"), docs: "https://docs.github.com/copilot/how-tos/copilot-cli", login: Some(&["login", "--device-code"]), login_note: "Open the page and type the code you see here.", resume: &["--resume", "{}"], takes: &[Chat, Anthropic, Responses], key: Some("COPILOT_GITHUB_TOKEN"), key_page: "https://github.com/settings/personal-access-tokens/new",
        knobs: &[flag("noMcps", "Without its own GitHub tools", "", Switch, "--disable-builtin-mcps"), flag("noRules", "Without the project's instructions", "", Switch, "--no-custom-instructions")],
        ..NONE
    },
    Agent {
        id: "qwen", name: "Qwen Code", icon: "qwen", maker: "Alibaba", programs: &["qwen"], start: Start::Itself(&["--acp"]),
        get: Get::Npm("@qwen-code/qwen-code"), docs: "https://qwenlm.github.io/qwen-code-docs", login_note: "Choose how to sign in with the arrow keys.", resume: &["--resume", "{}"], takes: &[Chat, Anthropic], key: Some("OPENAI_API_KEY"), key_page: "https://bailian.console.aliyun.com", quiet_ways: &[("openai", "OPENAI_API_KEY")],
        knobs: &[
            flag("depth", "How deep helpers may go", "1 means that helpers have none of their own.", Text, "--max-subagent-depth"),
            flag("fallback", "Model when the first is busy", "Up to three, with commas between them.", Text, "--fallback-model"),
        ],
        ..NONE
    },
    Agent {
        id: "kilo", name: "Kilo Code", icon: "kilo", maker: "Kilo", programs: &["kilo"], start: Start::Itself(&["acp"]),
        get: Get::Npm("@kilocode/cli"), docs: "https://kilo.ai/docs", login: Some(&["auth", "login"]), login_note: "Choose a provider with the arrow keys, then do what it says.", logout: &["auth", "logout"], resume: &["--session", "{}"], takes: &[Chat, Anthropic],
        knobs: &[config("small", "Model for small things", "For titles and the like, as provider/model.", Text, "small_model"), flag("pure", "Without plugins", "", Switch, "--pure")],
        ..NONE
    },
    Agent {
        id: "droid", name: "Factory Droid", icon: "droid", maker: "Factory", programs: &["droid"], start: Start::Itself(&["exec", "--output-format", "acp"]),
        get: Get::Npm("droid"), docs: "https://docs.factory.com", login_note: "It opens and shows a code. Type it on the page it names.", resume: &["--resume", "{}"], key: Some("FACTORY_API_KEY"), key_page: "https://app.factory.ai/settings/api-keys", quiet_ways: &[("factory-api-key", "FACTORY_API_KEY")],
        knobs: &[flag("quiet", "No statistics", "", Switch, "--no-telemetry"), flag("local", "Conversations stay here", "They are not copied to Factory.", Switch, "--no-cloud-sync")],
        ..NONE
    },
    Agent {
        id: "cline", name: "Cline", icon: "cline", maker: "Cline", programs: &["cline"], start: Start::Itself(&["--acp"]),
        get: Get::Npm("cline"), docs: "https://docs.cline.bot", login: Some(&["auth"]), login_note: "Choose how to sign in with the arrow keys.", cli: Some(("cline", &["-i"])), resume: &["-i", "--id", "{}"], ..NONE
    },
    Agent {
        id: "auggie", name: "Augment", icon: "auggie", maker: "Augment Code", programs: &["auggie"], start: Start::Itself(&["--acp"]),
        get: Get::Npm("@augmentcode/auggie"), docs: "https://docs.augmentcode.com/cli", login: Some(&["auth", "login", "--headless"]), login_note: "Open the page, sign in, and paste the answer here.", logout: &["auth", "logout"],
        knobs: &[flag("tools", "Tools it has", "Names with commas between them. Leave it empty for its usual ones.", Text, "--tools")], ..NONE
    },
    Agent {
        id: "qoder", name: "Qoder", icon: "qoder", maker: "Qoder", programs: &["qodercli"], start: Start::Itself(&["--acp"]),
        get: Get::Npm("@qoder-ai/qodercli"), docs: "https://docs.qoder.com/cli", login: Some(&["login"]), login_note: "Open the page and sign in.", resume: &["--resume", "{}"],
        knobs: &[flag("output", "Longest answer", "In tokens.", Text, "--max-output-tokens")], ..NONE
    },
    Agent {
        id: "vibe", name: "Mistral Vibe", icon: "vibe", maker: "Mistral", programs: &["vibe-acp"], start: Start::Itself(&[]),
        get: Get::Pip("mistral-vibe"), docs: "https://docs.mistral.ai/mistral-vibe", login: Some(&["--setup"]), login_note: "Do what it says, or give it a key instead.", cli: Some(("vibe", &[])), key: Some("MISTRAL_API_KEY"), key_page: "https://console.mistral.ai/api-keys", ..NONE
    },
    Agent {
        id: "goose", name: "Goose", icon: "goose", maker: "Agentic AI Foundation", programs: &["goose"], start: Start::Itself(&["acp"]),
        get: Get::Script("curl -fsSL https://github.com/aaif-goose/goose/releases/download/stable/download_cli.sh | CONFIGURE=false bash"), docs: "https://goose-docs.ai", login: Some(&["configure"]), login_note: "Choose a provider with the arrow keys and give it your key.", cli: Some(("goose", &["session"])), takes: &[Chat, Anthropic], ..NONE
    },
    Agent {
        id: "kimi", name: "Kimi Code", icon: "kimi", maker: "Moonshot AI", programs: &["kimi"], start: Start::Itself(&["acp"]),
        get: Get::Npm("@moonshot-ai/kimi-code"), docs: "https://www.kimi.com/code/docs/en", login: Some(&["login"]), login_note: "Open the page and type the code you see here.", logout: &["logout"], resume: &["--session", "{}"], ..NONE
    },
    Agent {
        id: "kiro", name: "Kiro", icon: "kiro", maker: "Amazon", programs: &["kiro-cli"], start: Start::Itself(&["acp"]),
        get: Get::Script("curl -fsSL https://cli.kiro.dev/install | bash"), docs: "https://kiro.dev/docs/cli", login: Some(&["login", "--use-device-flow"]), login_note: "Open the page and type the code you see here.", logout: &["logout"], ..NONE
    },
    Agent {
        id: "junie", name: "Junie", icon: "junie", maker: "JetBrains", programs: &["junie"], start: Start::Itself(&["--acp=true"]),
        get: Get::Script("curl -fsSL https://junie.jetbrains.com/install.sh | bash"), docs: "https://junie.jetbrains.com/docs", login_note: "It opens and asks how you want to sign in.", key: Some("JUNIE_API_KEY"), key_page: "https://junie.jetbrains.com/cli", ..NONE
    },
];

pub fn agent(id: &str) -> Option<&'static Agent> {
    AGENTS.iter().find(|agent| agent.id == id)
}

impl Agent {
    /// The program, when it is on this server.
    pub fn find(&self, own: &str, tools: &Tools, path: &str) -> Option<PathBuf> {
        if !own.trim().is_empty() {
            return tools.find(own.trim(), path);
        }
        self.programs.iter().find_map(|program| tools.find(program, path))
    }

    /// Where a program of this name would be when Harnex put it there.
    fn is_ours(&self, program: &std::path::Path, tools: &Tools) -> bool {
        program.starts_with(&tools.0)
    }

    pub fn needs_node(&self) -> bool {
        matches!(self.get, Get::Npm(_)) || matches!(self.start, Start::Adapter { .. })
    }

    /// Where it comes from, in the words a person can check.
    pub fn source(&self) -> String {
        match self.get {
            Get::Npm(package) => format!("npm install -g {package}"),
            Get::Pip(package) => format!("uv tool install {package}"),
            Get::Script(line) => line.into(),
        }
    }

    /// Everything that puts it on this server, or puts the newest one there, as one shell script.
    pub fn install(&self, tools: &Tools) -> String {
        let mut script = format!("set -eo pipefail\nmkdir -p {}\n", quoted(&tools.0.join("bin")));
        if self.needs_node() {
            script += &tools.get_node();
            script += &format!("export PATH={}/node/bin:$PATH\n", quoted(&tools.0));
        }
        script += &format!("echo \"Getting {}\"\n", self.name);
        script += &match self.get {
            Get::Npm(package) => tools.npm(&format!("{package}@latest")),
            Get::Pip(package) => tools.uv(package),
            Get::Script(line) => format!("{}{line}\n", include_str!("unpack.sh")),
        };
        if let Start::Adapter { package, .. } = self.start {
            script += &tools.get_adapter(package);
        }
        script += &format!("hash -r\necho\necho \"{} is here.\"\n", self.name);
        script
    }

    /// Takes away what Harnex put there. What the person installed in another way is left alone.
    pub fn remove(&self, tools: &Tools, program: &std::path::Path) -> Result<String, String> {
        if !self.is_ours(program, tools) {
            return Err(format!("{} was not installed by Harnex. Turn it off here, or take it away the way it came.", self.name));
        }
        Ok(match self.get {
            Get::Npm(package) => format!("set -e\nexport PATH={0}/node/bin:$PATH\nnpm uninstall -g --prefix {0}/npm --loglevel=error {package}\necho \"{1} is gone. What it kept in your home folder is still there.\"\n", quoted(&tools.0), self.name),
            Get::Pip(package) => format!("set -e\n{}uv tool uninstall {package}\necho \"{} is gone.\"\n", tools.uv_env(), self.name),
            Get::Script(_) => return Err(format!("{} has an installer of its own. Turn it off here instead.", self.name)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_agent_is_complete() {
        assert!(AGENTS.len() >= 21);
        let mut seen = std::collections::HashSet::new();
        for agent in AGENTS {
            assert!(seen.insert(agent.id) && !agent.name.is_empty() && !agent.icon.is_empty() && !agent.programs.is_empty() && agent.docs.starts_with("https://"), "{}", agent.id);
            assert!(agent.account || agent.key.is_some(), "{} has no way in", agent.id);
            assert!(agent.key.is_none() || agent.key_page.starts_with("https://"), "{}", agent.id);
            assert!(!agent.login_note.is_empty(), "{}", agent.id);
            assert!(agent.install(&Tools("/t".into())).contains("set -eo pipefail"));
        }
    }
}
