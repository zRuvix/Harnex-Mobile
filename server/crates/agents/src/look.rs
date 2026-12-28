//! What a program says of itself: its version, who is signed in, and whether there is a newer one.
//! Nothing here starts a conversation or reads the files a program keeps its sign-in in.

use crate::{Error, Launch, Link, Opt, Result, catalog::{Agent, Asks}};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{path::Path, process::{Output, Stdio}, time::Duration};
use tokio::{io::{AsyncBufReadExt, AsyncWriteExt, BufReader}, process::Command};

/// The account a program is signed in to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    pub signed_in: bool,
    /// An address, or whatever else it calls the person.
    pub who: String,
    /// What they pay for, in the words of whoever sells it.
    pub plan: String,
}

type Env = [(String, String)];

fn command(program: &Path, env: &Env) -> Command {
    let mut command = Command::new(program);
    command.env_clear().envs(env.iter().map(|(name, value)| (name, value))).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    command
}

async fn run(program: &Path, words: &[&str], env: &Env, seconds: u64) -> Result<Output> {
    let mut command = command(program, env);
    command.args(words).kill_on_drop(true);
    Ok(tokio::time::timeout(Duration::from_secs(seconds), command.output()).await.map_err(|_| Error::Slow)??)
}

/// The first thing in there that looks like a version: `codex-cli 0.180.0`, `2.1.358 (Claude Code)`.
fn version_in(text: &str) -> Option<String> {
    text.split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | ',' | '/')).map(|word| word.trim_start_matches('v')).find_map(|word| {
        let (first, rest) = word.split_once('.')?;
        (!first.is_empty() && first.bytes().all(|byte| byte.is_ascii_digit()) && rest.starts_with(|c: char| c.is_ascii_digit()))
            .then(|| word.chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+')).collect::<String>().trim_end_matches('.').into())
    })
}

/// The version of the program itself. Empty when it does not say.
pub async fn version(program: &Path, env: &Env) -> String {
    match run(program, &["--version"], env, 15).await {
        Ok(out) if out.status.success() => version_in(&String::from_utf8_lossy(&out.stdout)).or_else(|| version_in(&String::from_utf8_lossy(&out.stderr))).unwrap_or_default(),
        _ => String::new(),
    }
}

/// Who is signed in. `None` when this program has no way to say so.
pub async fn account(known: &Agent, program: &Path, env: &Env) -> Option<Account> {
    match known.asks {
        Asks::Protocol | Asks::Antigravity => None,
        Asks::Claude => {
            // It ends with an error when nobody is signed in, and says so in the same words.
            let out = run(program, &["auth", "status"], env, 20).await.ok()?;
            claude(&serde_json::from_slice(&out.stdout).ok()?)
        }
        Asks::Codex => tokio::time::timeout(Duration::from_secs(20), codex(program, env, "account/read", json!({ "refreshToken": false }))).await.ok()?.as_ref().map(codex_account),
        Asks::Grok => tokio::time::timeout(Duration::from_secs(25), grok(program, env, "authenticate", json!({ "methodId": "cached_token" }))).await.ok()?.and_then(|(ways, said)| grok_account(&ways, &said)),
    }
}

/// One of the windows a plan is measured in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limit {
    pub name: String,
    /// In percent.
    pub used: f64,
    /// When it starts again, in milliseconds.
    pub resets: Option<i64>,
    /// The same in the words of the program, when it only gives those.
    pub when: String,
    /// How much that is, where it is counted in credits or money: `315 of 500 credits used`.
    pub amount: String,
    /// Only the amount is known, and not which share of something it is.
    pub loose: bool,
}

/// How much of the plan is used up. Empty when there is no plan, `None` when it cannot be asked.
pub async fn limits(known: &Agent, program: &Path, env: &Env) -> Option<Vec<Limit>> {
    match known.asks {
        Asks::Protocol => None,
        Asks::Claude => {
            // It answers this itself. One that does not know the word would take it for a question
            // and start to work, so it gets a model that does not exist and can only fail.
            let words = ["-p", "/usage", "--model", "harnex-none", "--output-format", "json", "--no-session-persistence"];
            let mut command = command(program, env);
            command.args(words).current_dir(std::env::temp_dir()).kill_on_drop(true);
            let out = tokio::time::timeout(Duration::from_secs(40), command.output()).await.ok()?.ok()?;
            let said: Value = serde_json::from_slice(&out.stdout).ok()?;
            (said["is_error"] == false).then(|| claude_limits(said["result"].as_str().unwrap_or_default()))
        }
        Asks::Codex => tokio::time::timeout(Duration::from_secs(25), codex(program, env, "account/rateLimits/read", Value::Null)).await.ok()?.as_ref().map(codex_limits),
        Asks::Grok => tokio::time::timeout(Duration::from_secs(25), grok(program, env, "_x.ai/billing", json!({}))).await.ok()?.and_then(|(_, said)| grok_limits(&said)),
        Asks::Antigravity => {
            // Older ones take the word for a question to the model, or open a window to sign in.
            if !at_least(&version(program, env).await, [1, 5, 22]) {
                return None;
            }
            let mut env = env.to_vec();
            env.push(("AGY_CLI_DISABLE_AUTO_UPDATE".into(), "true".into()));
            let mut command = command(program, &env);
            command.args(["usage", "--output-format", "json"]).current_dir(std::env::temp_dir()).kill_on_drop(true);
            let out = tokio::time::timeout(Duration::from_secs(40), command.output()).await.ok()?.ok()?;
            String::from_utf8_lossy(&out.stdout).lines().find_map(|line| antigravity_limits(&serde_json::from_str(line).ok()?))
        }
    }
}

/// `Current week (all models): 16% used · day 4 of 7 · resets Dec 29, 4:30pm (Asia/Kolkata)`
fn claude_limits(said: &str) -> Vec<Limit> {
    said.lines().filter_map(|line| {
        let (name, rest) = line.trim().strip_prefix("Current ")?.split_once(": ")?;
        let used = rest.split_once("% used")?.0.trim().parse().ok()?;
        let when = rest.split_once("resets ").map(|(_, when)| when.split(" (").next().unwrap_or(when).trim()).unwrap_or_default();
        Some(Limit { name: match name { "session" => "5 hours".into(), "week (all models)" => "Week".into(), name => name.replacen("week (", "Week, ", 1).trim_end_matches(')').into() }, used, when: when.into(), ..Limit::default() })
    }).collect()
}

/// A plan has up to three kinds of limits at once: windows of hours and days, what a company lets one
/// person spend, and credits that were bought. Each is told by itself, because the lowest one counts.
fn codex_limits(said: &Value) -> Vec<Limit> {
    let every = &said["rateLimitsByLimitId"];
    // The one without a name is how older ones said it, and only stands for the same.
    let main = if every["codex"].is_object() { &every["codex"] } else { &said["rateLimits"] };
    let id = main["limitId"].as_str().unwrap_or("codex");
    // Some models are measured on their own.
    let others = every.as_object().into_iter().flatten().filter(|(one, _)| *one != id).map(|(id, one)| (one["limitName"].as_str().unwrap_or(id).to_string(), one));
    let mut all: Vec<Limit> = std::iter::once((String::new(), main)).chain(others).flat_map(|(of, one)| {
        ["primary", "secondary"].into_iter().filter_map(move |key| {
            let window = &one[key];
            let used = window["usedPercent"].as_f64()?;
            let name = match window["windowDurationMins"].as_i64() {
                Some(10_080) => "Week".into(),
                Some(1440) => "Day".into(),
                Some(minutes) if minutes >= 1440 => format!("{} days", minutes / 1440),
                Some(minutes) if minutes >= 60 => format!("{} hours", minutes / 60),
                Some(minutes) => format!("{minutes} minutes"),
                None => "Plan".into(),
            };
            Some(Limit { name: if of.is_empty() { name } else { format!("{name}, {of}") }, used, resets: window["resetsAt"].as_i64().map(|at| at * 1000), ..Limit::default() })
        })
    }).collect();
    let here = |key: &str| [main, &said["rateLimits"]].into_iter().map(|one| &one[key]).find(|one| one.is_object()).cloned().unwrap_or_default();
    let own = here("individualLimit");
    if let (Some(left), Some(most)) = (own["remainingPercent"].as_f64(), own["limit"].as_str().filter(|most| *most != "unlimited")) {
        let used = own["used"].as_str().unwrap_or("0");
        let amount = if own["unit"] == "usd" { format!("${} of ${} spent", short(used), short(most)) } else { format!("{} of {} credits used", short(used), short(most)) };
        all.push(Limit { name: "Your spending limit".into(), used: (100.0 - left).clamp(0.0, 100.0), resets: own["resetsAt"].as_i64().filter(|at| *at > 0).map(|at| at * 1000), amount, ..Limit::default() });
    }
    let credits = here("credits");
    if credits["hasCredits"] == true && credits["unlimited"] != true && let Some(balance) = credits["balance"].as_str().filter(|balance| !balance.is_empty()) {
        all.push(Limit { name: "Credits".into(), amount: format!("{} left", short(balance)), loose: true, ..Limit::default() });
    }
    all
}

/// `315.0000` is `315`, and `12.345` is `12.35`.
fn short(number: &str) -> String {
    number.parse::<f64>().map_or_else(|_| number.into(), |number| format!("{number:.2}").trim_end_matches('0').trim_end_matches('.').into())
}

fn at_least(version: &str, least: [u32; 3]) -> bool {
    let mut parts = version.split(['.', '-', '+']).map(|part| part.parse().unwrap_or(0));
    let here = [(); 3].map(|()| parts.next().unwrap_or(0));
    here >= least
}

/// `2026-12-30T09:30:51.756+00:00` in milliseconds. Nothing for a time that stands for none.
pub(crate) fn moment(text: &str) -> Option<i64> {
    let (day, time) = text.split_once('T')?;
    let mut day = day.split('-').map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (day.next()??, day.next()??, day.next()??);
    let end = time.find(['Z', '+', '-']).unwrap_or(time.len());
    let mut clock = time[..end].split(':').map(|part| part.parse::<f64>().ok());
    let seconds = clock.next()?? * 3600.0 + clock.next()?? * 60.0 + clock.next().flatten().unwrap_or(0.0);
    let zone = time[end..].split_once(':').and_then(|(hours, minutes)| Some((hours.get(1..)?.parse::<i64>().ok()? * 60 + minutes.parse::<i64>().ok()?) * if hours.starts_with('-') { -1 } else { 1 })).unwrap_or(0);
    // Days since 1970, with a year that begins in March so that the odd day comes last.
    let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = y * 365 + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (m * 153 + 2) / 5 + day - 1 - 719_468;
    let at = (days * 86_400 - zone * 60) * 1000 + (seconds * 1000.0) as i64;
    (at > 0).then_some(at)
}

/// Asks Grok in the language it speaks with every app. It signs in with what it has itself, and no
/// conversation begins. Gives back the ways in it offers, and its answer.
async fn grok(program: &Path, env: &Env, what: &str, how: Value) -> Option<(Vec<String>, Value)> {
    let mut child = command(program, env).args(["agent", "stdio"]).current_dir(std::env::temp_dir()).stdin(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true).spawn().ok()?;
    let mut to = child.stdin.take()?;
    let mut lines = BufReader::new(child.stdout.take()?).lines();
    let hello = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": 1, "clientCapabilities": {}, "clientInfo": { "name": "harnex", "version": env!("CARGO_PKG_VERSION") } } });
    to.write_all(format!("{hello}\n").as_bytes()).await.ok()?;
    let mut ways = vec![];
    while let Some(line) = lines.next_line().await.ok()? {
        let Ok(said) = serde_json::from_str::<Value>(&line) else { continue };
        if said["id"] == 1 {
            ways = said["result"]["authMethods"].as_array()?.iter().filter_map(|way| Some(way["id"].as_str()?.to_string())).collect();
            // Without a sign-in of its own it would open a window for one.
            if !ways.iter().any(|way| way == "cached_token") {
                return Some((ways, Value::Null));
            }
            let next = json!({ "jsonrpc": "2.0", "id": 2, "method": what, "params": how });
            to.write_all(format!("{next}\n").as_bytes()).await.ok()?;
        } else if said["id"] == 2 {
            return Some((ways, said.get("result")?.clone()));
        }
    }
    None
}

fn grok_account(ways: &[String], said: &Value) -> Option<Account> {
    let text = |key: &str| said["_meta"][key].as_str().unwrap_or_default().to_string();
    match said {
        // With a key it works as well, and has nobody to name.
        Value::Null if ways.iter().any(|way| way == "xai.api_key") => None,
        Value::Null => Some(Account::default()),
        _ => Some(Account { signed_in: true, who: text("email"), plan: text("subscription_tier") }),
    }
}

fn grok_limits(said: &Value) -> Option<Vec<Limit>> {
    let all = said.get("config").unwrap_or(said);
    let money = |key: &str| all[key]["val"].as_f64().or_else(|| all[key]["val"].as_str()?.parse().ok());
    let period = &all["currentPeriod"];
    let resets = period["end"].as_str().or(all["billingPeriodEnd"].as_str()).and_then(moment);
    let weekly = period["type"] == "USAGE_PERIOD_TYPE_WEEKLY";
    let tier = said["subscription_tier"].as_str().or(all["subscriptionTier"].as_str()).unwrap_or_default();
    let limit = |name: &str, used: f64| Some(vec![Limit { name: name.into(), used: used.clamp(0.0, 100.0), resets, ..Limit::default() }]);
    if let Some(used) = all["creditUsagePercent"].as_f64() {
        return limit(if weekly { "Week" } else { "Month" }, used);
    }
    if let (Some(most @ 0.01..), Some(used)) = (money("monthlyLimit"), money("used")) {
        return limit("Month", used / most * 100.0);
    }
    // It leaves out what is nothing. Without a plan, or when something was spent, that would be a guess.
    let spent = ["used", "onDemandUsed"].into_iter().any(|key| money(key).is_some_and(|used| used > 0.0));
    if weekly && !spent && !tier.is_empty() && !tier.eq_ignore_ascii_case("free") { limit("Week", 0.0) } else { Some(vec![]) }
}

/// `{"status":"SUCCESS","command":{"name":"usage","data":{"groups":[{"name":"Gemini","buckets":[…]}]}}}`
fn antigravity_limits(said: &Value) -> Option<Vec<Limit>> {
    if said["status"] != "SUCCESS" || said["command"]["name"] != "usage" {
        return None;
    }
    let groups = said["command"]["data"]["groups"].as_array()?;
    let mut all: Vec<Limit> = groups.iter().flat_map(|group| {
        // Whose limit it is only matters when there are more of them.
        let of = group["name"].as_str().filter(|_| groups.len() > 1).unwrap_or_default().trim_end_matches(" Models");
        group["buckets"].as_array().into_iter().flatten().filter(|bucket| bucket["disabled"] != true).filter_map(move |bucket| {
            let left = bucket["remaining_fraction"].as_f64()?;
            let name = match bucket["window"].as_str().unwrap_or_default() {
                "5h" => "5 hours",
                "weekly" => "Week",
                _ => bucket["name"].as_str().unwrap_or("Plan"),
            };
            Some(Limit { name: if of.is_empty() { name.into() } else { format!("{name}, {of}") }, used: ((1.0 - left) * 100.0).clamp(0.0, 100.0), resets: bucket["reset_time"].as_str().and_then(moment), ..Limit::default() })
        })
    }).collect();
    all.sort_by_key(|limit| !limit.name.starts_with("5 hours"));
    Some(all)
}

fn claude(said: &Value) -> Option<Account> {
    let text = |key: &str| said[key].as_str().unwrap_or_default();
    let plan = match text("subscriptionType") {
        "" if text("authMethod").contains("api") => "API key".into(),
        "" => String::new(),
        plan => format!("Claude {}", title(plan)),
    };
    Some(Account { signed_in: said["loggedIn"].as_bool()?, who: text("email").into(), plan })
}

/// Codex tells it to programs that ask in its own language.
async fn codex(program: &Path, env: &Env, what: &str, how: Value) -> Option<Value> {
    let mut child = command(program, env).arg("app-server").stdin(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true).spawn().ok()?;
    let mut to = child.stdin.take()?;
    let mut lines = BufReader::new(child.stdout.take()?).lines();
    let hello = json!({ "id": 1, "method": "initialize", "params": { "clientInfo": { "name": "harnex", "title": "Harnex", "version": env!("CARGO_PKG_VERSION") } } });
    to.write_all(format!("{hello}\n").as_bytes()).await.ok()?;
    while let Some(line) = lines.next_line().await.ok()? {
        let Ok(said) = serde_json::from_str::<Value>(&line) else { continue };
        if said["id"] == 1 {
            let next = [json!({ "method": "initialized" }), json!({ "id": 2, "method": what, "params": how })];
            to.write_all(format!("{}\n{}\n", next[0], next[1]).as_bytes()).await.ok()?;
        } else if said["id"] == 2 {
            let _ = child.kill().await;
            return said.get("result").cloned();
        }
    }
    None
}

fn codex_account(said: &Value) -> Account {
    let account = &said["account"];
    let text = |key: &str| account[key].as_str().unwrap_or_default();
    let plan = match (text("type"), text("planType")) {
        ("apiKey", _) => "API key".into(),
        (_, "" | "unknown") => String::new(),
        // The name it has inside is the old one.
        (_, "team") => "ChatGPT Business".into(),
        (_, plan) => format!("ChatGPT {}", title(plan)),
    };
    let who = [text("email"), text("workspaceName")].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ");
    // Without an account it may still run on a provider that wants none.
    Account { signed_in: account.is_object() || said["requiresOpenaiAuth"] == false, who, plan }
}

fn title(word: &str) -> String {
    word.split(['_', '-']).map(|part| { let mut letters = part.chars(); letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect()) }).collect::<Vec<_>>().join(" ")
}

/// How it is with one agent, found out by asking it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Seen {
    /// When, in milliseconds. 0 is never.
    pub at: u64,
    pub version: String,
    pub state: SeenState,
    /// What is wrong, when something is.
    pub why: String,
    pub account: Option<Account>,
    /// Its models and whatever else can be chosen.
    pub options: Vec<Opt>,
    /// It can go on with a conversation from before.
    pub resumes: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SeenState {
    /// Nobody asked it yet.
    #[default]
    Unknown,
    Ready,
    SignIn,
    Broken,
}

/// Starts it, asks who is signed in, and opens a conversation in which nothing is said, to see what
/// it offers. `own_account` is false when it was given a key or an endpoint.
pub async fn check(agent: &Agent, launch: &Launch, program: &Path, own_account: bool, folder: &Path) -> Seen {
    let mut seen = Seen { version: version(program, &launch.env).await, ..Seen::default() };
    if own_account {
        seen.account = account(agent, program, &launch.env).await;
    }
    if seen.account.as_ref().is_some_and(|account| !account.signed_in) {
        seen.state = SeenState::SignIn;
        return seen;
    }
    let (say, _hears) = tokio::sync::mpsc::unbounded_channel();
    let link = match Link::start(launch, folder, say).await {
        Ok(link) => link,
        Err(why) => { seen.state = SeenState::Broken; seen.why = why.to_string(); return seen }
    };
    if seen.version.is_empty() {
        seen.version.clone_from(&link.version);
    }
    seen.resumes = link.resumes();
    if own_account && seen.account.is_none() {
        seen.account = link.account().await;
    }
    match link.open(folder, &[], "", None).await {
        Ok(opened) => {
            // One that offers a choice of models and has none in it, has nobody to ask.
            let empty = matches!(agent.id, "kilo") && !opened.options.iter().any(|option| option.kind == "model" && !option.choices.is_empty());
            let out = own_account && seen.account.as_ref().is_some_and(|account| !account.signed_in);
            seen.state = if empty || out { SeenState::SignIn } else { SeenState::Ready };
            seen.options = opened.options;
        }
        Err(Error::Said(why)) if why.contains("GOOSE_PROVIDER") => seen.state = SeenState::SignIn,
        Err(Error::SignIn) => seen.state = SeenState::SignIn,
        Err(why) => { seen.state = SeenState::Broken; seen.why = why.to_string() }
    }
    link.end().await;
    seen
}

/// How much of the plan is used. First what the program itself says to people, then the protocol.
/// `None` when it does not tell.
pub async fn plan(agent: &Agent, launch: &Launch, program: &Path, folder: &Path) -> Option<Vec<Limit>> {
    if let Some(limits) = limits(agent, program, &launch.env).await {
        return Some(limits);
    }
    let (say, _hears) = tokio::sync::mpsc::unbounded_channel();
    let link = Link::start(launch, folder, say).await.ok()?;
    let said = link.plan().await;
    link.end().await;
    said
}

/// What `quota/status` of the protocol says.
pub(crate) fn protocol_limits(said: &Value) -> Option<Vec<Limit>> {
    let pools = said["pools"].as_array()?;
    Some(pools.iter().flat_map(|pool| {
        let of = pool["label"].as_str().filter(|_| pools.len() > 1).unwrap_or_default();
        pool["meters"].as_array().into_iter().flatten().filter_map(move |meter| {
            let used = meter["usedPercent"].as_f64().or_else(|| match (meter["used"].as_f64(), meter["remaining"].as_f64(), meter["limit"].as_f64()) {
                (Some(used), _, Some(limit)) if limit > 0.0 => Some(used / limit * 100.0),
                (_, Some(left), Some(limit)) if limit > 0.0 => Some(100.0 - left / limit * 100.0),
                _ => None,
            })?;
            let name = match meter["window"].as_str().unwrap_or_default() { "PT5H" => "5 hours", "P7D" | "P1W" => "Week", "P1D" => "Day", "P1M" | "P30D" => "Month", _ => meter["label"].as_str().unwrap_or("Plan") };
            Some(Limit { name: if of.is_empty() { name.into() } else { format!("{name}, {of}") }, used: used.clamp(0.0, 100.0), resets: meter["resetsAt"].as_str().and_then(moment), ..Limit::default() })
        })
    }).collect())
}

/// Where to look up the newest version, and where in the answer it is. Not all can be looked up.
pub fn newest_at(agent: &Agent) -> Option<(String, &'static str)> {
    match agent.get {
        crate::Get::Npm(package) => Some((format!("https://registry.npmjs.org/{package}/latest"), "/version")),
        crate::Get::Pip(package) => Some((format!("https://pypi.org/pypi/{package}/json"), "/info/version")),
        crate::Get::Script(_) => None,
    }
}

/// When a limit ends, in milliseconds, from the words of an error. Nothing when it does not say.
pub fn when(why: &str) -> Option<u64> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
    for word in why.split(|c: char| c.is_whitespace() || matches!(c, '|' | '(' | ')' | ',' | '"')) {
        let word = word.trim_end_matches(['.', ';']);
        if word.len() == 10 && word.bytes().all(|byte| byte.is_ascii_digit()) && let Ok(at) = word.parse::<u64>() {
            return Some(at * 1000).filter(|at| *at > now);
        }
        if word.contains('T') && let Some(at) = moment(word) {
            return Some(at as u64).filter(|at| *at > now);
        }
    }
    // `Try again in 3 days 4 hours 9 minutes.`
    let low = why.to_lowercase();
    if let Some(at) = clock(&low, now) {
        return Some(at);
    }
    let rest = ["again in ", "resets in ", "reset in ", "retry in ", "reset after ", "retry after "].iter().find_map(|word| low.split_once(word))?.1;
    let mut seconds = 0.0;
    let mut number: Option<f64> = None;
    for word in rest.split_whitespace().take(8) {
        let digits = word.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(word.len());
        let unit = if digits > 0 && let Ok(value) = word[..digits].trim_end_matches('.').parse::<f64>() { number = Some(value); &word[digits..] } else { word };
        let size = match unit.trim_end_matches(['.', ',']) { "d" | "day" | "days" => 86_400.0, "h" | "hr" | "hrs" | "hour" | "hours" => 3600.0, "m" | "min" | "mins" | "minute" | "minutes" => 60.0, "s" | "sec" | "secs" | "second" | "seconds" => 1.0, _ => continue };
        seconds += number.take().unwrap_or(0.0) * size;
    }
    (seconds > 0.0).then(|| now + (seconds * 1000.0) as u64)
}

/// `resets 3:45pm (UTC)`, `resets Jan 3 at 5pm`, `reset at Mon 15:00`: the next time a clock shows that.
fn clock(low: &str, now: u64) -> Option<u64> {
    let rest = ["resets ", "reset at ", "again at "].iter().find_map(|word| low.split_once(word))?.1;
    let (mut month, mut day, mut week, mut minute) = (None, None, None, None);
    let words: Vec<&str> = rest.split(|c: char| c.is_whitespace() || matches!(c, ',' | '(' | ')')).filter(|word| !word.is_empty()).take(7).collect();
    for (index, word) in words.iter().enumerate() {
        let word = word.trim_end_matches('.');
        let name = word.get(..3).unwrap_or_default();
        if let Some(at) = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"].iter().position(|each| *each == name) {
            month = Some(at as i32);
        } else if let Some(at) = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"].iter().position(|each| *each == name) {
            week = Some(at as i32);
        } else if month.is_some() && day.is_none() && let Ok(at) = word.trim_end_matches(|c: char| c.is_ascii_alphabetic()).parse::<i32>() && !word.ends_with('m') {
            day = Some(at);
        } else if minute.is_none() && word.starts_with(|c: char| c.is_ascii_digit()) {
            let half = if word.ends_with('m') { word } else { words.get(index + 1).copied().filter(|word| matches!(*word, "am" | "pm")).unwrap_or_default() };
            let mut parts = word.trim_end_matches(['a', 'p', 'm']).split(':').map(|part| part.parse::<i32>().ok());
            let (hour, minutes) = (parts.next()??, parts.next());
            if half.is_empty() && minutes.is_none() {
                continue;
            }
            let hour = if half.ends_with("pm") { hour % 12 + 12 } else if half.ends_with("am") { hour % 12 } else { hour };
            minute = Some(hour * 60 + minutes.flatten().unwrap_or(0)).filter(|minute| *minute < 1440);
        }
    }
    let minute = minute?;
    // They say it the way the clock of this server goes, or in the time of Greenwich.
    let plain = ["utc", "gmt"].iter().any(|zone| words.contains(zone));
    (0..370).find_map(|ahead| {
        let guess = (now / 1000) as i64 + ahead * 86_400;
        // SAFETY: both read a number and write a plain structure that belongs to this function.
        let (there, at) = unsafe {
            let mut there: libc::tm = std::mem::zeroed();
            if plain { libc::gmtime_r(&guess, &mut there) } else { libc::localtime_r(&guess, &mut there) };
            (there.tm_hour, there.tm_min, there.tm_sec) = (minute / 60, minute % 60, 0);
            there.tm_isdst = if plain { 0 } else { -1 };
            let at = if plain { libc::timegm(&mut there) } else { libc::mktime(&mut there) };
            (there, at as u64 * 1000)
        };
        (at > now && month.is_none_or(|month| month == there.tm_mon) && day.is_none_or(|day| day == there.tm_mday) && week.is_none_or(|week| week == there.tm_wday)).then_some(at)
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_clock_in_a_limit_is_understood() {
        // 2100-01-01, 00:00 in Greenwich, which is a Friday.
        let now = 4_102_444_800_000;
        let hours = |all: u64| Some(now + all * 3_600_000);
        assert_eq!(clock("resets 3pm (utc)", now), hours(15));
        assert_eq!(clock("resets 3:30pm (utc)", now), hours(15).map(|at| at + 1_800_000));
        assert_eq!(clock("resets 12am (utc)", now), hours(24));
        assert_eq!(clock("resets jan 3 at 5pm (utc)", now), hours(48 + 17));
        assert_eq!(clock("resets jan 3, 5 pm (utc)", now), hours(48 + 17));
        assert_eq!(clock("resets mon 15:00 utc", now), hours(72 + 15));
        assert_eq!(clock("resets soon", now), None);
        assert_eq!(clock("resets in 3 days 4 hours", now), None);
    }

    use super::*;

    #[test]
    fn versions_are_found_in_what_programs_say() {
        for (said, version) in [("2.1.358 (Claude Code)\n", "2.1.358"), ("codex-cli 0.180.0", "0.180.0"), ("grok 1.0.77 (50ca579fa996)", "1.0.77"), ("v3.2.1-beta.4", "3.2.1-beta.4"), ("tool/1.2 linux", "1.2"), ("GitHub Copilot CLI 1.0.129.", "1.0.129")] {
            assert_eq!(version_in(said).as_deref(), Some(version));
        }
        assert_eq!(version_in("error: something failed."), None);
    }

    #[test]
    fn the_end_of_a_limit_is_found_in_words() {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
        let near = |text: &str, seconds: u64| { let at = when(text).unwrap(); assert!(at.abs_diff(now + seconds * 1000) < 3000, "{text}: {at}") };
        near("You've hit your usage limit. Try again in 3 days 4 hours 9 minutes.", 3 * 86_400 + 4 * 3600 + 9 * 60);
        near("Rate limit reached, please retry in 90s", 90);
        near("Try again in 1h 5m", 3900);
        assert_eq!(when("Claude AI usage limit reached|4102444800"), Some(4_102_444_800_000));
        assert_eq!(when("resets at 2100-01-01T00:00:00Z."), Some(4_102_444_800_000));
        assert_eq!(when("It failed"), None);
    }

    #[test]
    fn the_protocols_own_words_for_a_plan_are_read() {
        let said = json!({ "pools": [{ "poolId": "a", "label": "Pro", "meters": [{ "meterId": "1", "label": "x", "usedPercent": 12.5, "window": "PT5H", "resetsAt": "2100-01-01T00:00:00Z" }, { "meterId": "2", "label": "Credits", "used": 5, "limit": 20 }] }] });
        let all = protocol_limits(&said).unwrap();
        assert_eq!(all.iter().map(|one| (one.name.as_str(), one.used, one.resets.is_some())).collect::<Vec<_>>(), [("5 hours", 12.5, true), ("Credits", 25.0, false)]);
        assert_eq!(protocol_limits(&json!({ "pools": [] })), Some(vec![]));
        assert_eq!(protocol_limits(&json!({})), None);
    }

    #[test]
    fn limits_are_read() {
        let all = claude_limits("You are using your subscription\n\nCurrent session: 6% used · 36m of 5h · resets Dec 26, 7:20pm (Asia/Kolkata)\nCurrent week (all models): 16% used · day 4 of 7 · resets Dec 29, 4:30pm (Asia/Kolkata)\nCurrent week (Opus): 2.5% used\n\n  74%  Start fresh");
        assert_eq!(all.iter().map(|one| (one.name.as_str(), one.used, one.when.as_str())).collect::<Vec<_>>(), [("5 hours", 6.0, "Dec 26, 7:20pm"), ("Week", 16.0, "Dec 29, 4:30pm"), ("Week, Opus", 2.5, "")]);
        assert!(claude_limits("You are using an API key").is_empty());
        let main = json!({ "limitId": "codex", "primary": { "usedPercent": 4, "windowDurationMins": 300, "resetsAt": 1798288341 }, "secondary": { "usedPercent": 1, "windowDurationMins": 10080, "resetsAt": null } });
        let all = codex_limits(&json!({ "rateLimits": main, "rateLimitsByLimitId": { "codex": main, "fast": { "limitId": "fast", "limitName": "Fast", "primary": { "usedPercent": 90, "windowDurationMins": 1440 }, "secondary": null } } }));
        assert_eq!(all.iter().map(|one| (one.name.as_str(), one.used, one.resets)).collect::<Vec<_>>(), [("5 hours", 4.0, Some(1_798_288_341_000)), ("Week", 1.0, None), ("Day, Fast", 90.0, None)]);
        // A company plan: two windows, what this person may spend, and credits. The same one under both names counts once.
        let window = |used: u32, minutes: u32| json!({ "usedPercent": used, "windowDurationMins": minutes, "resetsAt": 1798288341 });
        let team = json!({ "limitId": null, "primary": window(16, 300), "secondary": window(48, 10080), "individualLimit": { "unit": "credit", "limit": "500.0000", "used": "315.0000", "remainingPercent": 37, "resetsAt": 1798761600 }, "credits": { "hasCredits": true, "unlimited": false, "balance": "1204.5000" }, "planType": "team" });
        let all = codex_limits(&json!({ "rateLimits": team, "rateLimitsByLimitId": { "codex": team } }));
        assert_eq!(all.iter().map(|one| (one.name.as_str(), one.used, one.amount.as_str(), one.loose)).collect::<Vec<_>>(), [("5 hours", 16.0, "", false), ("Week", 48.0, "", false), ("Your spending limit", 63.0, "315 of 500 credits used", false), ("Credits", 0.0, "1204.5 left", true)]);
        let free = json!({ "primary": window(16, 10080), "individualLimit": { "unit": "usd", "limit": "unlimited", "used": "3", "remainingPercent": 100, "resetsAt": 0 }, "credits": { "hasCredits": false, "unlimited": false, "balance": "0" } });
        assert_eq!(codex_limits(&json!({ "rateLimits": free, "rateLimitsByLimitId": null })).len(), 1);
    }

    #[test]
    fn grok_and_antigravity_are_read() {
        assert_eq!(moment("2026-12-30T09:30:51.756+00:00"), Some(1_798_623_051_756));
        assert_eq!(moment("2026-12-30T15:00:51.756+05:30"), Some(1_798_623_051_756));
        assert_eq!((moment("2024-02-29T00:00:00Z"), moment("1970-01-01T00:00:00Z"), moment("soon")), (Some(1_709_164_800_000), None, None));
        let mut said = json!({ "config": { "currentPeriod": { "type": "USAGE_PERIOD_TYPE_WEEKLY", "end": "2026-12-30T09:30:51.756+00:00" }, "prepaidBalance": { "val": 0 } }, "subscription_tier": "X Premium+" });
        let read = |said: &Value| grok_limits(said).unwrap().into_iter().map(|one| (one.name, one.used)).collect::<Vec<_>>();
        assert_eq!(read(&said), [("Week".to_string(), 0.0)]);
        said["config"]["creditUsagePercent"] = json!(41.5);
        assert_eq!(read(&said), [("Week".to_string(), 41.5)]);
        assert!(read(&json!({ "config": { "currentPeriod": { "type": "USAGE_PERIOD_TYPE_WEEKLY" } }, "subscription_tier": "Free" })).is_empty());
        assert!(read(&json!({ "config": { "currentPeriod": { "type": "USAGE_PERIOD_TYPE_WEEKLY" }, "onDemandUsed": { "val": "3" } }, "subscription_tier": "Pro" })).is_empty());
        assert_eq!(read(&json!({ "config": { "monthlyLimit": { "val": "200" }, "used": { "val": 50 } } })), [("Month".to_string(), 25.0)]);
        assert_eq!(grok_account(&["grok.com".into()], &Value::Null), Some(Account::default()));
        assert_eq!(grok_account(&["xai.api_key".into()], &Value::Null), None);
        assert_eq!(grok_account(&[], &json!({ "_meta": { "email": "a@b.c", "subscription_tier": "X Premium+" } })).unwrap().plan, "X Premium+");

        // What 1.6.4 really said.
        let one = antigravity_limits(&json!({ "status": "SUCCESS", "command": { "name": "usage", "data": { "groups": [{ "name": "Gemini Models", "buckets": [
            { "id": "gemini-weekly", "name": "Weekly Limit Remaining", "window": "weekly", "remaining_fraction": 0.9986051917076111, "reset_time": "2027-01-02T12:31:26Z" },
            { "id": "gemini-5h", "name": "Five Hour Limit Remaining", "window": "5h", "remaining_fraction": 0.9944208264350891, "reset_time": "2026-12-26T17:31:26Z" }] }] } } })).unwrap();
        assert_eq!(one.iter().map(|one| (one.name.as_str(), one.used < 1.0, one.resets.is_some())).collect::<Vec<_>>(), [("5 hours", true, true), ("Week", true, true)]);
        let all = antigravity_limits(&json!({ "status": "SUCCESS", "command": { "name": "usage", "data": { "groups": [{ "name": "Other Models", "buckets": [] }, { "name": "Gemini Models", "buckets": [
            { "id": "gemini-5h", "window": "5h", "remaining_fraction": 0.75, "reset_time": "2026-12-30T09:30:51.756Z" },
            { "id": "gemini-weekly", "window": "weekly", "remaining_fraction": 1, "reset_time": "1970-01-01T00:00:00Z" },
            { "id": "gone", "window": "weekly", "remaining_fraction": 1, "disabled": true }] }] } } })).unwrap();
        assert_eq!(all.iter().map(|one| (one.name.as_str(), one.used, one.resets)).collect::<Vec<_>>(), [("5 hours, Gemini", 25.0, Some(1_798_623_051_756)), ("Week, Gemini", 0.0, None)]);
        assert!(antigravity_limits(&json!({ "status": "ERROR", "error": "no" })).is_none());
        assert!(at_least("1.5.22", [1, 5, 22]) && at_least("1.10.0", [1, 5, 22]) && !at_least("1.5.9", [1, 5, 22]) && !at_least("", [1, 5, 22]));
    }

    #[test]
    fn accounts_are_told_apart() {
        assert_eq!(claude(&json!({ "loggedIn": true, "email": "a@b.c", "subscriptionType": "pro" })), Some(Account { signed_in: true, who: "a@b.c".into(), plan: "Claude Pro".into() }));
        assert!(!claude(&json!({ "loggedIn": false, "authMethod": "none" })).unwrap().signed_in);
        assert_eq!(claude(&json!({})), None);
        let codex = codex_account(&json!({ "account": { "type": "chatgpt", "email": "a@b.c", "planType": "team", "workspaceName": "Tea" }, "requiresOpenaiAuth": true }));
        assert_eq!(codex, Account { signed_in: true, who: "a@b.c, Tea".into(), plan: "ChatGPT Business".into() });
        assert!(!codex_account(&json!({ "account": null, "requiresOpenaiAuth": true })).signed_in);
    }
}
