//! From what the person set to how a program is started.

use crate::{
    Error, Result, Tools,
    catalog::{Agent, Helpers, How, Kind, Start},
    provider::{Format, Provider},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, ffi::OsString, path::PathBuf};

/// What the person set for one program.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Setup {
    /// Where the program is, when it is not found by itself.
    pub program: String,
    /// More words to start it with.
    pub args: String,
    pub env: BTreeMap<String, String>,
    pub knobs: BTreeMap<String, String>,
    /// Model, effort and whatever else the program itself offers, by its own names.
    pub options: BTreeMap<String, String>,
    /// Whether it may start helpers of its own.
    pub helpers: bool,
}

impl Default for Setup {
    fn default() -> Self {
        Self { program: String::new(), args: String::new(), env: BTreeMap::new(), knobs: BTreeMap::new(), options: BTreeMap::new(), helpers: true }
    }
}

/// What it works with: the account it is signed in to by itself, a key, or an endpoint of the person.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Use {
    #[default]
    Account,
    Key(String),
    Provider(Provider),
}

/// How a program is started, and what has to be known to talk to it.
#[derive(Clone, Debug, PartialEq)]
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    /// All of it. Nothing else of what Harnex itself was started with gets there.
    pub env: Vec<(String, String)>,
    /// It speaks Pi's own language and not the common one.
    pub(crate) pi: bool,
    /// Goes along when a conversation is opened.
    pub(crate) meta: Value,
    /// It reports helpers by itself, so they are not looked for among its tools.
    pub(crate) tells_helpers: bool,
    pub(crate) quiet_ways: Vec<&'static str>,
    /// It could not be told to do without helpers in any other way.
    pub ask_for_no_helpers: bool,
}

impl Launch {
    fn new(program: PathBuf) -> Self {
        Self { program, args: vec![], env: vec![], pi: false, meta: Value::Null, tells_helpers: false, quiet_ways: vec![], ask_for_no_helpers: false }
    }

    fn word(&mut self, word: impl Into<OsString>) -> &mut Self {
        self.args.push(word.into());
        self
    }

    /// The last one that is set counts.
    fn set(&mut self, name: &str, value: impl Into<String>) -> &mut Self {
        self.env.retain(|(each, _)| each != name);
        self.env.push((name.into(), value.into()));
        self
    }

    fn has(&self, name: &str) -> bool {
        self.env.iter().any(|(each, value)| each == name && !value.is_empty())
    }
}

impl Launch {
    /// The words for its own program when the person uses it by hand. Some only take the endpoint and
    /// the settings that way, and not from their surroundings.
    pub fn by_hand(&self, id: &str) -> Vec<String> {
        let mut words: Vec<String> = self.args.iter().map(|word| word.to_string_lossy().into_owned()).collect();
        let read = |wanted: &str| self.env.iter().find(|(name, _)| name == wanted).and_then(|(_, value)| serde_json::from_str::<Value>(value).ok());
        match id {
            "codex" => {
                let mut leaves = vec![];
                flat(String::new(), &read("CODEX_CONFIG").unwrap_or_default(), &mut leaves);
                words.extend(leaves.into_iter().flat_map(|(path, value)| ["-c".to_string(), format!("{path}={value}")]));
            }
            "pi" => if let Some(provider) = read("HARNEX_PROVIDER") && let Some(model) = provider["model"].as_str().filter(|model| !model.is_empty()) && let Ok(path) = crate::pi::extension() {
                words.extend(["-e".into(), path.display().to_string(), "--model".into(), format!("harnex/{model}")]);
            },
            _ => {}
        }
        words
    }
}

fn flat(path: String, value: &Value, out: &mut Vec<(String, String)>) {
    match value {
        Value::Object(all) => for (name, value) in all { flat(if path.is_empty() { name.clone() } else { format!("{path}.{name}") }, value, out) },
        Value::Null => {}
        value => out.push((path, value.to_string())),
    }
}

/// The key of an endpoint travels in here, never in a file or in the words of a command.
const KEY: &str = "HARNEX_PROVIDER_KEY";

/// The surroundings every program gets: those of the person, with the places Harnex installs to.
pub fn around(agent: &Agent, setup: &Setup, with: &Use, tools: &Tools, own: &[(String, String)]) -> Launch {
    let mut launch = Launch::new(PathBuf::new());
    launch.env = own.iter().filter(|(name, _)| !name.starts_with("HARNEX_")).cloned().collect();
    let path = own.iter().find(|(name, _)| name == "PATH").map_or("/usr/local/bin:/usr/bin:/bin", |(_, path)| path);
    launch.set("PATH", tools.path(path));
    // There is no screen here. With these, programs show an address instead of opening a window.
    for (name, value) in [("NO_BROWSER", "true"), ("NO_OPEN_BROWSER", "1"), ("BROWSER", "echo"), ("DISABLE_AUTOUPDATER", "1")] {
        if !launch.has(name) {
            launch.set(name, value);
        }
    }
    if let (Use::Key(key), Some(name)) = (with, agent.key) {
        launch.set(name, key.trim());
        if agent.id == "codex" {
            launch.set("CODEX_API_KEY", key.trim());
        }
    }
    let mut config = json!({});
    fill(agent, setup, with, &mut launch, &mut config);
    for (name, value) in &setup.env {
        launch.set(name, value);
    }
    launch
}

/// How to start one of them for Harnex to talk to.
pub fn launch(agent: &Agent, setup: &Setup, with: &Use, tools: &Tools, own: &[(String, String)]) -> Result<Launch> {
    let mut launch = around(agent, setup, with, tools, own);
    let path = launch.env.iter().find(|(name, _)| name == "PATH").map(|(_, path)| path.clone()).unwrap_or_default();
    let program = agent.find(&setup.program, tools, &path).ok_or_else(|| Error::Missing(agent.name.into()))?;
    let more = std::mem::take(&mut launch.args);
    match agent.start {
        Start::Itself(words) => {
            launch.program = program;
            launch.args.extend(words.iter().map(Into::into));
        }
        Start::Pi => {
            launch.program = program;
            launch.pi = true;
        }
        Start::Adapter { package, entry, program_in } => {
            launch.program = tools.find("node", &path).ok_or_else(|| Error::Missing("Node.js".into()))?;
            let entry = tools.adapter(package).join("node_modules").join(package).join(entry);
            if !entry.is_file() {
                return Err(Error::Missing(format!("The adapter for {}", agent.name)));
            }
            launch.word(entry).set(program_in, program.to_string_lossy());
        }
    }
    launch.args.extend(more);
    launch.tells_helpers = agent.helpers == Helpers::Told;
    // Whoever starts something with words of their own means them.
    launch.args.extend(split(&setup.args).into_iter().map(Into::into));
    launch.quiet_ways = agent.quiet_ways.iter().filter(|(_, needs)| needs.is_empty() || launch.has(needs)).map(|(way, _)| *way).collect();
    Ok(launch)
}

/// Writes a value to a place with dots in it.
fn put(at: &mut Value, path: &str, value: Value) {
    let mut at = at;
    for part in path.split('.') {
        at = &mut at[part];
    }
    *at = value;
}

fn fill(known: &Agent, setup: &Setup, with: &Use, launch: &mut Launch, config: &mut Value) {
    for knob in known.knobs {
        let Some(value) = setup.knobs.get(knob.id).map(|value| value.trim()).filter(|value| !value.is_empty()) else { continue };
        let on = value == "true";
        match (knob.how, knob.kind) {
            (How::Env(name), Kind::Switch) => if on { launch.set(name, "1"); },
            (How::Env(name), _) => { launch.set(name, value); }
            (How::Flag(name), Kind::Switch) => if on { launch.word(name); },
            (How::Flag(name), _) => { launch.word(name).word(value); }
            (How::Config(path), Kind::Switch) => put(config, path, on.into()),
            (How::Config(path), _) => put(config, path, value.into()),
        }
    }
    if let Use::Provider(provider) = with && let Some(door) = provider.door(known.takes) {
        launch.set(KEY, provider.key());
        share(known.id, provider, door.format, &door.url, launch, config);
    }
    if !setup.helpers {
        alone(known, launch, config);
    }
    match known.id {
        "codex" if *config != json!({}) => { launch.set("CODEX_CONFIG", config.to_string()); }
        "opencode" | "kilo" => {
            // Left alone they never ask. In Harnex the person decides, so they do.
            for what in ["edit", "bash", "webfetch", "external_directory"] {
                put(config, &format!("permission.{what}"), "ask".into());
            }
            launch.set(if known.id == "kilo" { "KILO_CONFIG_CONTENT" } else { "OPENCODE_CONFIG_CONTENT" }, config.to_string());
        }
        "goose" => { launch.set("GOOSE_MODE", "approve").set("GOOSE_TELEMETRY_ENABLED", "false"); }
        _ => {}
    }
}

/// Tells one of them about the provider everybody shares.
fn share(id: &str, provider: &Provider, format: Format, url: &str, launch: &mut Launch, config: &mut Value) {
    let (key, model) = (provider.key(), provider.model.trim());
    match id {
        "claude" => {
            launch.set("ANTHROPIC_BASE_URL", url);
            if provider.id == "anthropic" {
                launch.set("ANTHROPIC_API_KEY", key);
            } else {
                // The other one has to be empty, or it goes first.
                launch.set("ANTHROPIC_AUTH_TOKEN", key).set("ANTHROPIC_API_KEY", "");
            }
            if !model.is_empty() {
                launch.set("ANTHROPIC_MODEL", model);
                if provider.id != "anthropic" {
                    // It uses smaller ones for small things, and those names mean nothing elsewhere.
                    for name in ["ANTHROPIC_DEFAULT_HAIKU_MODEL", "ANTHROPIC_DEFAULT_SONNET_MODEL", "ANTHROPIC_DEFAULT_OPUS_MODEL"] {
                        launch.set(name, model);
                    }
                }
            }
        }
        "codex" => {
            put(config, "model_provider", "harnex".into());
            put(config, "model_providers.harnex", json!({ "name": provider.name, "base_url": url, "env_key": KEY, "wire_api": "responses" }));
            if !model.is_empty() {
                put(config, "model", model.into());
            }
            launch.set("MODEL_PROVIDER", "harnex");
        }
        "opencode" | "kilo" => {
            let npm = if format == Format::Anthropic { "@ai-sdk/anthropic" } else { "@ai-sdk/openai-compatible" };
            let url = if format == Format::Anthropic { format!("{}/v1", url.trim_end_matches('/')) } else { url.into() };
            let models = if model.is_empty() { json!({}) } else { json!({ model: { "name": model } }) };
            put(config, "provider.harnex", json!({ "npm": npm, "name": provider.name, "options": { "baseURL": url, "apiKey": format!("{{env:{KEY}}}") }, "models": models }));
            if !model.is_empty() {
                put(config, "model", format!("harnex/{model}").into());
                if config["small_model"].is_null() {
                    put(config, "small_model", format!("harnex/{model}").into());
                }
            }
        }
        "pi" => {
            let api = match format { Format::Anthropic => "anthropic-messages", Format::Chat => "openai-completions", Format::Responses => "openai-responses", Format::Google => "google-generative-ai" };
            let url = if format == Format::Google { format!("{}/v1beta", url.trim_end_matches('/')) } else { url.into() };
            launch.set("HARNEX_PROVIDER", json!({ "name": provider.name, "baseUrl": url, "api": api, "model": model }).to_string());
        }
        "grok" => {
            launch.set("GROK_MODELS_BASE_URL", url).set("XAI_API_KEY", key).set("GROK_CODE_XAI_API_KEY", key);
            if !model.is_empty() {
                launch.set("GROK_CONFIG", json!({ "models": { "default": model } }).to_string());
            }
        }
        "copilot" => {
            launch.set("COPILOT_PROVIDER_BASE_URL", url).set("COPILOT_PROVIDER_TYPE", if format == Format::Anthropic { "anthropic" } else { "openai" }).set("COPILOT_PROVIDER_API_KEY", key);
            if format == Format::Responses {
                launch.set("COPILOT_PROVIDER_WIRE_API", "responses");
            }
            if !model.is_empty() {
                launch.set("COPILOT_MODEL", model);
            }
        }
        "qwen" => {
            let (base, name, chosen, way) = match format {
                Format::Anthropic => ("ANTHROPIC_BASE_URL", "ANTHROPIC_API_KEY", "ANTHROPIC_MODEL", "anthropic"),
                Format::Google => ("GOOGLE_GEMINI_BASE_URL", "GEMINI_API_KEY", "GEMINI_MODEL", "gemini"),
                _ => ("OPENAI_BASE_URL", "OPENAI_API_KEY", "OPENAI_MODEL", "openai"),
            };
            launch.set(base, url).set(name, key).word("--auth-type").word(way);
            if !model.is_empty() {
                launch.set(chosen, model).word("--model").word(model);
            }
        }
        "goose" => {
            // It wants the address without its last part, and that part on its own.
            let (host, rest) = url.find("://").and_then(|at| url[at + 3..].find('/').map(|slash| url.split_at(at + 3 + slash))).unwrap_or((url, ""));
            let rest = rest.trim_matches('/');
            if format == Format::Anthropic {
                launch.set("GOOSE_PROVIDER", "anthropic").set("ANTHROPIC_HOST", url).set("ANTHROPIC_API_KEY", key);
            } else {
                launch.set("GOOSE_PROVIDER", "openai").set("OPENAI_HOST", host).set("OPENAI_BASE_PATH", if rest.is_empty() { "v1/chat/completions".into() } else { format!("{rest}/chat/completions") }).set("OPENAI_API_KEY", key);
            }
            launch.set("GOOSE_DISABLE_KEYRING", "1");
            if !model.is_empty() {
                launch.set("GOOSE_MODEL", model);
            }
        }
        "gemini" => {
            launch.set("GEMINI_API_KEY", key).set("GOOGLE_GEMINI_BASE_URL", url);
            if !model.is_empty() {
                launch.set("GEMINI_MODEL", model);
            }
        }
        _ => {}
    }
}

/// Takes its helpers away, in its own words where it has some for that.
fn alone(known: &Agent, launch: &mut Launch, config: &mut Value) {
    match known.id {
        "claude" => launch.meta = json!({ "claudeCode": { "options": { "disallowedTools": ["Agent", "Task"] } } }),
        "codex" => {
            put(config, "features.multi_agent", false.into());
            put(config, "features.multi_agent_v2", false.into());
        }
        "opencode" | "kilo" => put(config, "permission.task", "deny".into()),
        "grok" => { launch.set("GROK_SUBAGENTS", "0"); }
        "copilot" => { launch.word("--excluded-tools=task"); }
        "qwen" => { launch.word("--exclude-tools").word("agent"); }
        "droid" => { launch.word("--remove-tools").word("Task"); }
        "qoder" => { launch.word("--disallowed-tools").word("Agent"); }
        _ => launch.ask_for_no_helpers = known.helpers != Helpers::None,
    }
}

/// Words the way a terminal takes them apart, with quotes around those that have spaces in them.
pub fn split(line: &str) -> Vec<String> {
    let mut words = vec![];
    let mut word: Option<String> = None;
    let mut quote = None;
    for c in line.chars() {
        match quote {
            Some(end) if c == end => quote = None,
            Some(_) => word.get_or_insert_default().push(c),
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            None if c.is_whitespace() => words.extend(word.take()),
            None => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    words
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{agent, provider::Door};

    fn filled(id: &str, setup: Setup, with: &Use) -> Launch {
        around(agent(id).unwrap(), &setup, with, &Tools("/t".into()), &[("PATH".into(), "/bin".into())])
    }
    fn of<'a>(launch: &'a Launch, name: &str) -> &'a str {
        launch.env.iter().find(|(each, _)| each == name).map_or("", |(_, value)| value)
    }
    fn router() -> Use {
        let door = |format, url: &str| Door { format, url: url.into() };
        Use::Provider(Provider { id: "openrouter".into(), name: "OpenRouter".into(), doors: vec![door(Format::Anthropic, "https://r/api"), door(Format::Chat, "https://r/api/v1"), door(Format::Responses, "https://r/api/v1")], model: "maker/one".into(), key: "k".into() })
    }

    #[test]
    fn one_provider_reaches_each_in_its_own_words() {
        let router = router();
        let claude = filled("claude", Setup::default(), &router);
        assert_eq!((of(&claude, "ANTHROPIC_BASE_URL"), of(&claude, "ANTHROPIC_AUTH_TOKEN"), of(&claude, "ANTHROPIC_MODEL")), ("https://r/api", "k", "maker/one"));
        assert!(claude.env.contains(&("ANTHROPIC_API_KEY".into(), String::new())));
        let codex = filled("codex", Setup::default(), &router);
        let config: Value = serde_json::from_str(of(&codex, "CODEX_CONFIG")).unwrap();
        assert_eq!(config["model_providers"]["harnex"]["base_url"], "https://r/api/v1");
        assert_eq!(config["model_providers"]["harnex"]["env_key"], KEY);
        let opencode = filled("opencode", Setup::default(), &router);
        let config: Value = serde_json::from_str(of(&opencode, "OPENCODE_CONFIG_CONTENT")).unwrap();
        assert_eq!(config["model"], "harnex/maker/one");
        // The key is in its variable and nowhere else.
        assert!(!config.to_string().contains("\"k\""));
        // This one only works with its own.
        assert!(of(&filled("droid", Setup::default(), &router), KEY).is_empty());
    }

    #[test]
    fn a_key_goes_where_it_belongs() {
        assert_eq!(of(&filled("grok", Setup::default(), &Use::Key("x ".into())), "XAI_API_KEY"), "x");
        assert_eq!(of(&filled("grok", Setup::default(), &Use::Account), "XAI_API_KEY"), "");
        assert!(of(&filled("grok", Setup::default(), &Use::Account), "PATH").starts_with("/t/npm/bin:"));
    }

    #[test]
    fn helpers_can_be_taken_away() {
        let no = || Setup { helpers: false, ..Setup::default() };
        assert_eq!(filled("claude", no(), &Use::Account).meta["claudeCode"]["options"]["disallowedTools"][0], "Agent");
        assert!(of(&filled("codex", no(), &Use::Account), "CODEX_CONFIG").contains("\"multi_agent\":false"));
        assert!(of(&filled("opencode", no(), &Use::Account), "OPENCODE_CONFIG_CONTENT").contains("\"task\":\"deny\""));
        assert!(filled("vibe", no(), &Use::Account).ask_for_no_helpers);
    }

    #[test]
    fn what_is_set_gets_there() {
        let knobs = [("net", "true"), ("search", "live")].map(|(a, b)| (a.to_string(), b.to_string())).into();
        let config: Value = serde_json::from_str(of(&filled("codex", Setup { knobs, ..Setup::default() }, &Use::Account), "CODEX_CONFIG")).unwrap();
        assert_eq!((&config["sandbox_workspace_write"]["network_access"], &config["web_search"]), (&json!(true), &json!("live")));
        let knobs = [("noSkills", "true"), ("noContext", "false"), ("tools", "read,bash")].map(|(a, b)| (a.to_string(), b.to_string())).into();
        assert_eq!(filled("pi", Setup { knobs, ..Setup::default() }, &Use::Account).args, ["--tools", "read,bash", "--no-skills"]);
    }

    #[test]
    fn words_are_taken_apart_like_in_a_terminal() {
        assert_eq!(split(r#"--a "b c" --d='e f'  g"#), ["--a", "b c", "--d=e f", "g"]);
        assert!(split("  ").is_empty());
    }
}
