//! The patch format some models were trained to write. One call can change several files.
//!
//! ```text
//! *** Begin Patch
//! *** Update File: src/a.rs
//! @@ fn main
//!  context
//! -old
//! +new
//! *** Add File: b.txt
//! +hello
//! *** Delete File: c.txt
//! *** End Patch
//! ```

use crate::{Outcome, edit};

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Add { path: String, text: String },
    Delete { path: String },
    Update { path: String, to: Option<String>, parts: Vec<Part> },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    /// A line further up that says where to look.
    pub under: String,
    pub old: Vec<String>,
    pub new: Vec<String>,
}

impl Step {
    pub fn path(&self) -> &str {
        match self {
            Step::Add { path, .. } | Step::Delete { path } | Step::Update { path, .. } => path,
        }
    }
}

pub fn read(text: &str) -> Outcome<Vec<Step>> {
    let mut steps: Vec<Step> = vec![];
    for line in text.trim().lines() {
        if line.starts_with("*** Begin Patch") || line.starts_with("*** End Patch") || line.starts_with("*** End of File") {
            continue;
        } else if let Some(path) = line.strip_prefix("*** Add File: ") {
            steps.push(Step::Add { path: path.trim().into(), text: String::new() });
        } else if let Some(path) = line.strip_prefix("*** Delete File: ") {
            steps.push(Step::Delete { path: path.trim().into() });
        } else if let Some(path) = line.strip_prefix("*** Update File: ") {
            steps.push(Step::Update { path: path.trim().into(), to: None, parts: vec![] });
        } else if let Some(path) = line.strip_prefix("*** Move to: ") {
            if let Some(Step::Update { to, .. }) = steps.last_mut() {
                *to = Some(path.trim().into());
            }
        } else {
            match steps.last_mut() {
                Some(Step::Add { text, .. }) => {
                    text.push_str(line.strip_prefix('+').ok_or_else(|| format!("In a new file every line starts with +. This one does not: {line}"))?);
                    text.push('\n');
                }
                Some(Step::Update { parts, .. }) => {
                    if let Some(under) = line.strip_prefix("@@") {
                        parts.push(Part { under: under.trim().into(), ..Part::default() });
                        continue;
                    }
                    if parts.is_empty() {
                        parts.push(Part::default());
                    }
                    let part = parts.last_mut().unwrap();
                    match line.chars().next() {
                        Some('-') => part.old.push(line[1..].into()),
                        Some('+') => part.new.push(line[1..].into()),
                        Some(' ') => { part.old.push(line[1..].into()); part.new.push(line[1..].into()) }
                        None => { part.old.push(String::new()); part.new.push(String::new()) }
                        _ => return Err(format!("A line of a change starts with a space, + or -. This one does not: {line}")),
                    }
                }
                _ => return Err(format!("The patch does not start with a file: {line}")),
            }
        }
    }
    if steps.is_empty() { Err("The patch is empty. It starts with *** Begin Patch, then *** Update File: and a path.".into()) } else { Ok(steps) }
}

/// The text of a file after its changes.
pub fn apply(text: &str, parts: &[Part]) -> Outcome<String> {
    let mut now = text.to_string();
    for (i, part) in parts.iter().enumerate() {
        let done = if part.old.is_empty() {
            // Only additions: under the line that was named, or at the end.
            let mut lines: Vec<String> = now.split('\n').map(str::to_string).collect();
            let at = lines.iter().position(|line| !part.under.is_empty() && line.contains(&part.under)).map_or_else(|| if now.ends_with('\n') { lines.len() - 1 } else { lines.len() }, |at| at + 1);
            lines.splice(at..at, part.new.iter().cloned());
            Ok(lines.join("\n"))
        } else {
            // With a line that says where to look, only what comes after it counts.
            let from = if part.under.is_empty() { 0 } else { now.find(&part.under).unwrap_or(0) };
            let change = [edit::Edit { old: part.old.join("\n"), new: part.new.join("\n"), all: false }];
            edit::apply(&now[from..], &change).map(|after| format!("{}{after}", &now[..from])).or_else(|why| if from > 0 { edit::apply(&now, &change) } else { Err(why) })
        };
        now = done.map_err(|why| format!("Change {} of {}: {why}", i + 1, parts.len()))?;
    }
    Ok(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_patch_with_everything() {
        let steps = read("*** Begin Patch\n*** Update File: a.rs\n*** Move to: b.rs\n@@ fn two\n x\n-old\n+new\n*** Add File: c\n+1\n+2\n*** Delete File: d\n*** End Patch").unwrap();
        assert_eq!(steps[1], Step::Add { path: "c".into(), text: "1\n2\n".into() });
        assert_eq!(steps[2], Step::Delete { path: "d".into() });
        let Step::Update { to, parts, .. } = &steps[0] else { panic!() };
        assert_eq!(to.as_deref(), Some("b.rs"));
        // The same lines are there twice. The heading says which.
        assert_eq!(apply("fn one\nx\nold\nfn two\nx\nold\n", parts).unwrap(), "fn one\nx\nold\nfn two\nx\nnew\n");
    }

    #[test]
    fn nonsense_is_explained() {
        assert!(read("hello").unwrap_err().contains("does not start with a file"));
        assert!(read("*** Begin Patch\n*** End Patch").is_err());
        assert!(read("*** Add File: a\nx").unwrap_err().contains("starts with +"));
    }
}
