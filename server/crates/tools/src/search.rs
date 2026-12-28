//! Finds text and files. It knows what `.gitignore` leaves out, and needs no other program.

use crate::{Outcome, shown};
use globset::{Glob, GlobSetBuilder};
use grep_regex::RegexMatcherBuilder;
use grep_searcher::{BinaryDetection, Searcher, SearcherBuilder, Sink, SinkContext, SinkMatch};
use ignore::WalkBuilder;
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::SystemTime,
};

#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default)]
pub struct Grep {
    pub pattern: String,
    pub path: Option<String>,
    /// Only files with names like this.
    pub glob: Option<String>,
    /// `lines` (the usual), `files` or `count`.
    pub show: Option<String>,
    /// Lines around each find.
    pub around: usize,
    pub ignore_case: bool,
    pub most: Option<usize>,
}

/// Too much, or nobody's business.
macro_rules! SKIPPED {
    () => { ".git" | "node_modules" | ".harnex" | ".ssh" | ".gnupg" | ".aws" };
}

fn walk(root: &Path, glob: Option<&str>) -> Outcome<WalkBuilder> {
    let mut walk = WalkBuilder::new(root);
    walk.hidden(false).require_git(false).max_filesize(Some(5_000_000)).filter_entry(|entry| !matches!(entry.file_name().to_str(), Some(SKIPPED!())));
    if let Some(glob) = glob {
        let mut set = GlobSetBuilder::new();
        for each in brace_free(glob) {
            set.add(Glob::new(&each).map_err(|why| why.to_string())?);
            if !each.contains('/') {
                set.add(Glob::new(&format!("**/{each}")).map_err(|why| why.to_string())?);
            }
        }
        let set = set.build().map_err(|why| why.to_string())?;
        let base = root.to_path_buf();
        walk.filter_entry(move |entry| {
            if matches!(entry.file_name().to_str(), Some(SKIPPED!())) {
                return false;
            }
            entry.file_type().is_some_and(|kind| kind.is_dir()) || set.is_match(entry.path().strip_prefix(&base).unwrap_or(entry.path()))
        });
    }
    Ok(walk)
}

fn brace_free(glob: &str) -> Vec<String> {
    if glob.contains('{') { vec![glob.trim().into()] } else { glob.split(',').map(|each| each.trim().to_string()).filter(|each| !each.is_empty()).collect() }
}

struct Lines<'a> {
    out: &'a mut Vec<String>,
    name: String,
    only: bool,
    count: usize,
    most: usize,
}

impl Sink for Lines<'_> {
    type Error = std::io::Error;
    fn matched(&mut self, _: &Searcher, found: &SinkMatch<'_>) -> Result<bool, Self::Error> {
        self.count += 1;
        if !self.only {
            for (i, line) in found.lines().enumerate() {
                self.out.push(line_of(&self.name, found.line_number().unwrap_or(0) + i as u64, line, ':'));
            }
        }
        Ok(self.out.len() < self.most)
    }
    fn context(&mut self, _: &Searcher, near: &SinkContext<'_>) -> Result<bool, Self::Error> {
        if !self.only {
            self.out.push(line_of(&self.name, near.line_number().unwrap_or(0), near.bytes(), '-'));
        }
        Ok(true)
    }
    fn context_break(&mut self, _: &Searcher) -> Result<bool, Self::Error> {
        if !self.only {
            self.out.push("--".into());
        }
        Ok(true)
    }
}

fn line_of(name: &str, number: u64, line: &[u8], mark: char) -> String {
    let text = String::from_utf8_lossy(line);
    let text = text.trim_end();
    let cut: String = text.chars().take(400).collect();
    format!("{name}{mark}{number}{mark}{cut}{}", if cut.len() < text.len() { " […]" } else { "" })
}

pub fn grep(root: &Path, start: &Path, ask: &Grep, stop: &AtomicBool) -> Outcome<String> {
    let matcher = RegexMatcherBuilder::new().case_insensitive(ask.ignore_case).multi_line(true).build(&ask.pattern).map_err(|why| format!("The pattern is not right: {why}. To find it as it stands, put \\ before signs like ( [ {{ . * +"))?;
    let mut searcher = SearcherBuilder::new().line_number(true).binary_detection(BinaryDetection::quit(0)).before_context(ask.around.min(20)).after_context(ask.around.min(20)).build();
    let show = ask.show.as_deref().unwrap_or("lines");
    let most = ask.most.unwrap_or(200).min(1000);
    let mut out: Vec<String> = vec![];
    let mut files: Vec<(usize, SystemTime, String)> = vec![];
    for entry in walk(start, ask.glob.as_deref())?.sort_by_file_path(Path::cmp).build().flatten() {
        if stop.load(Ordering::Relaxed) {
            return Err("Stopped".into());
        }
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let name = shown(root, entry.path());
        let mut sink = Lines { out: &mut out, name: name.clone(), only: show != "lines", count: 0, most };
        let _ = searcher.search_path(&matcher, entry.path(), &mut sink);
        if sink.count > 0 {
            files.push((sink.count, entry.metadata().ok().and_then(|about| about.modified().ok()).unwrap_or(SystemTime::UNIX_EPOCH), name));
        }
        if out.len() >= most {
            break;
        }
    }
    if files.is_empty() {
        return Ok("Nothing found.".into());
    }
    Ok(match show {
        "files" => {
            files.sort_by_key(|file| std::cmp::Reverse(file.1));
            format!("{} files:\n{}", files.len(), files.iter().take(most).map(|file| file.2.as_str()).collect::<Vec<_>>().join("\n"))
        }
        "count" => files.iter().take(most).map(|(count, _, name)| format!("{name}: {count}")).collect::<Vec<_>>().join("\n"),
        _ => {
            let full = out.len() >= most;
            out.truncate(most);
            format!("{}{}", out.join("\n"), if full { format!("\n[Only the first {most} lines. Narrow it down with path or glob.]") } else { String::new() })
        }
    })
}

/// Files with names like this, the newest first.
pub fn glob(root: &Path, start: &Path, pattern: &str, stop: &AtomicBool) -> Outcome<String> {
    let mut found: Vec<(SystemTime, PathBuf)> = vec![];
    for entry in walk(start, Some(pattern))?.build().flatten() {
        if stop.load(Ordering::Relaxed) {
            return Err("Stopped".into());
        }
        if entry.file_type().is_some_and(|kind| kind.is_file()) {
            found.push((entry.metadata().ok().and_then(|about| about.modified().ok()).unwrap_or(SystemTime::UNIX_EPOCH), entry.into_path()));
        }
    }
    if found.is_empty() {
        return Ok("No file has a name like that.".into());
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let more = found.len().saturating_sub(200);
    let names: Vec<String> = found.iter().take(200).map(|(_, path)| shown(root, path)).collect();
    Ok(format!("{}{}", names.join("\n"), if more > 0 { format!("\n[and {more} more]") } else { String::new() }))
}

/// Files whose path has these letters in it, in this order. The closest first.
pub fn find(root: &Path, letters: &str, most: usize) -> Vec<String> {
    let wanted: Vec<char> = letters.to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    let Ok(walk) = walk(root, None) else { return vec![] };
    let mut found: Vec<(usize, String)> = vec![];
    for entry in walk.build().flatten().filter(|entry| entry.file_type().is_some_and(|kind| kind.is_file())).take(60_000) {
        let path = shown(root, entry.path());
        let low = path.to_lowercase();
        let name = low.rsplit('/').next().unwrap_or(&low);
        let text: String = wanted.iter().collect();
        let (mut at, mut fits) = (0, true);
        for letter in &wanted {
            match low[at..].find(*letter) { Some(next) => at += next + letter.len_utf8(), None => { fits = false; break } }
        }
        if fits {
            let far = if name.starts_with(&text) { 0 } else if name.contains(&text) { 1000 } else if low.contains(&text) { 2000 } else { 3000 };
            found.push((far + path.len(), path));
        }
    }
    found.sort();
    found.into_iter().take(most).map(|(_, path)| path).collect()
}

/// A short map of a project, for the start of a conversation.
pub fn map(root: &Path, most: usize) -> String {
    let mut lines = vec![];
    let mut count = 0;
    let mut walk = WalkBuilder::new(root);
    walk.hidden(true).require_git(false).max_depth(Some(3)).sort_by_file_name(|a, b| a.cmp(b)).filter_entry(|entry| !matches!(entry.file_name().to_str(), Some("node_modules" | "target" | "dist" | "__pycache__" | "vendor")));
    for entry in walk.build().flatten().filter(|entry| entry.depth() > 0) {
        count += 1;
        if lines.len() < most {
            lines.push(format!("{}{}{}", "  ".repeat(entry.depth() - 1), entry.file_name().to_string_lossy(), if entry.path().is_dir() { "/" } else { "" }));
        }
    }
    if count > most {
        lines.push(format!("[and {} more]", count - most));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_finds_what_belongs_to_the_project() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        for (path, text) in [("src/a.rs", "one\nfn main() {}\nthree\n"), ("src/b.ts", "function main() {}\n"), ("node_modules/x.js", "main"), ("out/c.rs", "fn main"), (".gitignore", "out\n"), (".env.example", "MAIN=1")] {
            std::fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
            std::fs::write(root.join(path), text).unwrap();
        }
        let go = AtomicBool::new(false);
        let ask = |ask: Grep| grep(root, root, &ask, &go).unwrap();
        assert_eq!(ask(Grep { pattern: r"fn main".into(), ..Default::default() }), "src/a.rs:2:fn main() {}");
        assert_eq!(ask(Grep { pattern: "main".into(), glob: Some("*.ts".into()), ..Default::default() }), "src/b.ts:1:function main() {}");
        assert_eq!(ask(Grep { pattern: "main".into(), glob: Some("src/**/*.{rs,ts}".into()), show: Some("files".into()), ..Default::default() }).lines().count(), 3);
        assert_eq!(ask(Grep { pattern: "MAIN\\(".into(), ignore_case: true, around: 1, path: None, glob: Some("*.rs".into()), ..Default::default() }), "src/a.rs-1-one\nsrc/a.rs:2:fn main() {}\nsrc/a.rs-3-three");
        assert_eq!(ask(Grep { pattern: "nope".into(), ..Default::default() }), "Nothing found.");
        assert!(grep(root, root, &Grep { pattern: "main(".into(), ..Default::default() }, &go).unwrap_err().contains("not right"));
        assert_eq!(glob(root, root, "*.rs", &go).unwrap(), "src/a.rs");
        assert_eq!(find(root, "b.t", 9), ["src/b.ts"]);
        assert_eq!(find(root, "sa", 9), ["src/a.rs"]);
        assert_eq!(glob(root, root, "src/*", &go).unwrap().lines().count(), 2);
        assert!(map(root, 50).contains("src/\n  a.rs\n  b.ts"));
    }
}
