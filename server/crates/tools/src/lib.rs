//! What an agent can do with its hands.
//!
//! Every tool here is plain: it takes what it needs, does one thing, and either gives back text for
//! the model or an error that says what to do better. Who may use what is decided in `harness`.

pub mod edit;
pub mod html;
pub mod patch;
pub mod read;
pub mod safety;
pub mod search;
pub mod shell;
pub mod web;

use std::path::{Component, Path, PathBuf};

/// Something the model can act on.
pub type Outcome<T> = Result<T, String>;

/// Where a path from the model leads. Relative ones start at the folder it works in.
pub fn place(root: &Path, path: &str) -> PathBuf {
    let path = path.trim();
    let path = match path.strip_prefix("~/") {
        Some(rest) => std::env::var_os("HOME").map_or_else(|| root.join(rest), |home| PathBuf::from(home).join(rest)),
        None => root.join(path),
    };
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => { out.pop(); }
            Component::CurDir => {}
            part => out.push(part),
        }
    }
    out
}

/// Whether a path is really inside a folder, links followed. The file itself does not have to exist yet.
pub fn is_inside(folder: &Path, path: &Path) -> bool {
    let Ok(folder) = folder.canonicalize() else { return false };
    if let Ok(real) = path.canonicalize() {
        return real.starts_with(&folder);
    }
    // A link that leads nowhere would be followed when it is written.
    if path.is_symlink() {
        return false;
    }
    path.ancestors().skip(1).find(|each| each.exists()).and_then(|each| each.canonicalize().ok()).is_some_and(|each| each.starts_with(&folder))
}

/// How a path is shown: short when it is in the project.
pub fn shown(root: &Path, path: &Path) -> String {
    path.strip_prefix(root).ok().filter(|short| !short.as_os_str().is_empty()).unwrap_or(path).display().to_string()
}

/// The first and the last part of a long text. What matters in an output is mostly at one of its ends.
pub fn both_ends(text: &str, most: usize) -> String {
    if text.len() <= most {
        return text.into();
    }
    let mut head = most * 2 / 5;
    while !text.is_char_boundary(head) {
        head -= 1;
    }
    let mut tail = text.len() - most * 3 / 5;
    while !text.is_char_boundary(tail) {
        tail += 1;
    }
    // Whole lines, where there are any.
    let head = text[..head].rfind('\n').map_or(head, |at| at + 1);
    let tail = text[tail..].find('\n').map_or(tail, |at| tail + at + 1);
    let left_out = &text[head..tail];
    format!("{}\n[… {} lines, {} characters left out …]\n\n{}", &text[..head], left_out.lines().count(), left_out.len(), &text[tail..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_where_they_say() {
        let root = tempfile::tempdir().unwrap();
        let project = root.path().join("p");
        std::fs::create_dir_all(project.join("src")).unwrap();
        std::fs::write(root.path().join("out"), "").unwrap();
        std::os::unix::fs::symlink(root.path(), project.join("link")).unwrap();
        std::os::unix::fs::symlink(root.path().join("nowhere"), project.join("dead")).unwrap();
        for (path, inside) in [("src/new.rs", true), ("a/b/c.rs", true), ("../out", false), ("src/../../out", false), ("link/out", false), ("link/new", false), ("dead", false), ("/etc/passwd", false)] {
            assert_eq!(is_inside(&project, &place(&project, path)), inside, "{path}");
        }
    }

    #[test]
    fn long_texts_keep_both_ends() {
        let text: String = (0..1000).map(|i| format!("line {i}\n")).collect();
        let short = both_ends(&text, 1000);
        assert!(short.starts_with("line 0\n") && short.ends_with("line 999\n") && short.contains("left out") && short.len() < 1100);
        assert_eq!(both_ends("short", 100), "short");
        both_ends(&"é".repeat(1000), 501);
    }
}
