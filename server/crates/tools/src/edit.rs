//! Changes a part of a file by saying what is there and what should be there instead.
//!
//! The old text has to be found exactly once. When a model gets the spaces slightly wrong there is
//! only one place it can mean, so that place is taken and the new text gets the spaces of the file.
//! Anything less certain is an error that shows what is really there.

use crate::Outcome;

#[derive(Clone, Debug, serde::Deserialize)]
pub struct Edit {
    #[serde(alias = "old_string", alias = "oldText")]
    pub old: String,
    #[serde(alias = "new_string", alias = "newText")]
    pub new: String,
    #[serde(default, alias = "replace_all")]
    pub all: bool,
}

/// Does all edits or none.
pub fn apply(text: &str, edits: &[Edit]) -> Outcome<String> {
    // Files with Windows line ends stay that way, and the model never has to know.
    let windows = text.contains("\r\n");
    let mut now = if windows { text.replace("\r\n", "\n") } else { text.to_string() };
    for (i, edit) in edits.iter().enumerate() {
        let which = if edits.len() > 1 { format!("Edit {} of {}: ", i + 1, edits.len()) } else { String::new() };
        now = one(&now, &edit.old.replace("\r\n", "\n"), &edit.new.replace("\r\n", "\n"), edit.all).map_err(|why| format!("{which}{why} No edit was made."))?;
    }
    Ok(if windows { now.replace('\n', "\r\n") } else { now })
}

fn one(text: &str, old: &str, new: &str, all: bool) -> Outcome<String> {
    if old.is_empty() {
        return if text.trim().is_empty() { Ok(new.into()) } else { Err("The old text is empty. To add something, give a line that is there as old, and the same line with the addition as new. To replace the whole file, use write.".into()) };
    }
    if old == new {
        return Err("Old and new are the same.".into());
    }
    match text.matches(old).count() {
        0 => {}
        1 => return Ok(text.replacen(old, new, 1)),
        _ if all => return Ok(text.replace(old, new)),
        count => {
            let lines: Vec<String> = text.match_indices(old).take(8).map(|(at, _)| (text[..at].matches('\n').count() + 1).to_string()).collect();
            return Err(format!("The old text is there {count} times, at lines {}. Give more of what is around the right one, or set all to true.", lines.join(", ")));
        }
    }
    // Line numbers copied from what `read` showed.
    if let (Some(old), Some(new)) = (without_numbers(old), Some(without_numbers(new).unwrap_or_else(|| new.into())))
        && let Ok(done) = one(text, &old, &new, all) {
            return Ok(done);
        }
    let lines: Vec<&str> = text.split('\n').collect();
    let wanted: Vec<&str> = old.trim_matches('\n').split('\n').collect();
    // From strict to loose. The first way that finds exactly one place wins.
    let ways: [fn(&str) -> String; 3] = [
        |line| line.trim_end().into(),
        |line| line.trim().into(),
        |line| plain(line).split_whitespace().collect::<Vec<_>>().join(" "),
    ];
    for way in ways {
        let pattern: Vec<String> = wanted.iter().map(|line| way(line)).collect();
        if pattern.iter().all(String::is_empty) {
            break;
        }
        let have: Vec<String> = lines.iter().map(|line| way(line)).collect();
        let found: Vec<usize> = (0..(have.len() + 1).saturating_sub(pattern.len())).filter(|at| have[*at..*at + pattern.len()] == pattern[..]).collect();
        if found.is_empty() || (found.len() > 1 && !all) {
            if found.len() > 1 {
                return Err(format!("Something like the old text is there {} times, at lines {}. Give more of what is around the right one.", found.len(), found.iter().take(8).map(|at| (at + 1).to_string()).collect::<Vec<_>>().join(", ")));
            }
            continue;
        }
        let mut out: Vec<String> = vec![];
        let mut at = 0;
        for start in found {
            if start < at {
                continue;
            }
            out.extend(lines[at..start].iter().map(|line| line.to_string()));
            let there = &lines[start..start + wanted.len()];
            if !(new.is_empty() || new == "\n") {
                out.extend(indented_like(there, &wanted, new.trim_matches('\n')));
            }
            at = start + wanted.len();
        }
        out.extend(lines[at..].iter().map(|line| line.to_string()));
        return Ok(out.join("\n"));
    }
    Err(format!("The old text is not in the file. {}", closest(&lines, &wanted)))
}

/// Typographic quotes and dashes, which models like to straighten.
fn plain(line: &str) -> String {
    line.chars().map(|c| match c { '‘' | '’' => '\'', '“' | '”' => '"', '–' | '—' => '-', '\u{a0}' => ' ', c => c }).collect()
}

fn without_numbers(text: &str) -> Option<String> {
    let strip = |line: &str| -> Option<String> {
        if line.trim().is_empty() {
            return Some(line.into());
        }
        let rest = line.trim_start().trim_start_matches(|c: char| c.is_ascii_digit());
        (rest.len() < line.trim_start().len()).then(|| rest.strip_prefix(['\t', '|', '→']).map(str::to_string)).flatten()
    };
    text.split('\n').map(strip).collect::<Option<Vec<_>>>().map(|lines| lines.join("\n"))
}

/// The new lines, moved in or out by as much as the old ones were off.
fn indented_like(there: &[&str], wanted: &[&str], new: &str) -> Vec<String> {
    let lead = |line: &str| line[..line.len() - line.trim_start().len()].to_string();
    let first = there.iter().zip(wanted).find(|(_, wanted)| !wanted.trim().is_empty());
    let Some((real, said)) = first.map(|(real, said)| (lead(real), lead(said))) else { return new.split('\n').map(str::to_string).collect() };
    new.split('\n')
        .map(|line| {
            if line.trim().is_empty() || real == said {
                line.to_string()
            } else if let Some(rest) = line.strip_prefix(&said) {
                format!("{real}{rest}")
            } else {
                line.to_string()
            }
        })
        .collect()
}

/// Shows the part of the file that looks most like what was meant.
fn closest(lines: &[&str], wanted: &[&str]) -> String {
    let Some(first) = wanted.iter().map(|line| line.trim()).find(|line| line.len() > 3) else { return "Read it again first.".into() };
    let words: Vec<&str> = first.split(|c: char| !c.is_alphanumeric()).filter(|word| word.len() > 2).collect();
    let score = |line: &str| words.iter().filter(|word| line.contains(**word)).count();
    let best = lines.iter().enumerate().map(|(i, line)| (score(line), i)).max_by_key(|(score, i)| (*score, usize::MAX - i));
    match best {
        Some((score, at)) if score * 2 > words.len() && score > 0 => {
            let from = at.saturating_sub(2);
            let to = (at + wanted.len() + 2).min(lines.len()).min(from + 40);
            format!("The closest part is this:\n{}\n", lines[from..to].iter().enumerate().map(|(i, line)| format!("{}\t{line}", from + i + 1)).collect::<Vec<_>>().join("\n"))
        }
        _ => "Nothing in it looks similar. Read it again first.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(old: &str, new: &str) -> Vec<Edit> {
        vec![Edit { old: old.into(), new: new.into(), all: false }]
    }
    const FILE: &str = "fn a() {\n    let x = 1;\n    let y = 2;\n}\n\nfn b() {\n    let x = 1;\n}\n";

    #[test]
    fn exact_text_is_replaced() {
        assert_eq!(apply(FILE, &edit("let y = 2;", "let y = 3;")).unwrap(), FILE.replace("y = 2", "y = 3"));
        assert_eq!(apply("", &edit("", "new\n")).unwrap(), "new\n");
        let all = [Edit { old: "x = 1".into(), new: "x = 9".into(), all: true }];
        assert_eq!(apply(FILE, &all).unwrap().matches("x = 9").count(), 2);
    }

    #[test]
    fn what_is_not_certain_is_an_error() {
        let why = apply(FILE, &edit("let x = 1;", "let x = 2;")).unwrap_err();
        assert!(why.contains("2 times") && why.contains("lines 2, 7"), "{why}");
        let why = apply(FILE, &edit("    let y = 5;\n    done();", "z")).unwrap_err();
        assert!(why.contains("3\t    let y = 2;"), "{why}");
        assert!(apply(FILE, &edit("nothing_like_it();", "z")).unwrap_err().contains("Read it again"));
        // The second one fails, so the first one is not done either.
        let two = [edit("y = 2", "y = 3"), edit("nope", "x")].concat();
        assert!(apply(FILE, &two).unwrap_err().starts_with("Edit 2 of 2"));
    }

    #[test]
    fn spaces_that_are_off_are_put_right() {
        let done = apply(FILE, &edit("let x = 1;\nlet y = 2;", "let x = 1;\nif x {\n    let y = 3;\n}")).unwrap();
        assert!(done.contains("    let x = 1;\n    if x {\n        let y = 3;\n    }\n}"), "{done}");
        assert_eq!(apply("a  = “b”\nc\n", &edit("a = \"b\"", "a = 1")).unwrap(), "a = 1\nc\n");
        assert_eq!(apply("one   \ntwo\n", &edit("one\ntwo", "1\n2")).unwrap(), "1\n2\n");
    }

    #[test]
    fn copied_line_numbers_do_not_matter() {
        assert_eq!(apply(FILE, &edit("3\t    let y = 2;", "3\t    let y = 7;")).unwrap(), FILE.replace("y = 2", "y = 7"));
    }

    #[test]
    fn windows_files_stay_windows_files() {
        assert_eq!(apply("a\r\nb\r\nc\r\n", &edit("a\nb", "a\nx")).unwrap(), "a\r\nx\r\nc\r\n");
    }

    #[test]
    fn lines_can_be_taken_out() {
        assert_eq!(apply(FILE, &edit("    let y = 2;\n", "")).unwrap(), FILE.replace("    let y = 2;\n", ""));
        assert_eq!(apply(FILE, &edit("let y = 2; ", "")).unwrap(), FILE.replace("    let y = 2;\n", ""));
    }
}
