//! Skills: folders with a `SKILL.md` that says how to do a certain kind of job. The agent sees only
//! the name and one line about each, and opens one when it fits.

use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize)]
pub struct Skill {
    pub name: String,
    pub about: String,
    pub path: PathBuf,
    /// It belongs to the project and not to the person.
    pub project: bool,
}

/// Where skills are looked for. The same places other agents use, so what is there already works.
const PLACES: &[&str] = &[".harnex/skills", ".agents/skills", ".claude/skills"];

pub fn find(project: Option<&Path>, own: &Path) -> Vec<Skill> {
    let mut out: Vec<Skill> = vec![];
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let mut places: Vec<(PathBuf, bool)> = project.into_iter().flat_map(|project| PLACES.iter().map(|place| (project.join(place), true))).collect();
    places.push((own.into(), false));
    places.extend([".agents/skills", ".claude/skills"].iter().map(|place| (home.join(place), false)));
    for (place, project) in places {
        let mut folders: Vec<PathBuf> = std::fs::read_dir(place).into_iter().flatten().flatten().map(|entry| entry.path()).collect();
        folders.sort();
        for path in folders.into_iter().map(|folder| folder.join("SKILL.md")).filter(|path| path.is_file()) {
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            let folder = path.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy().into_owned();
            let name = field(&text, "name").unwrap_or(folder);
            if !out.iter().any(|skill| skill.name == name) {
                out.push(Skill { about: field(&text, "description").unwrap_or_default(), name, path, project });
            }
        }
    }
    out
}

/// One line of what stands between the `---` at the top.
fn field(text: &str, name: &str) -> Option<String> {
    let head = text.strip_prefix("---")?.split("\n---").next()?;
    let mut lines = head.lines().skip_while(|line| !line.starts_with(&format!("{name}:")));
    let first = lines.next()?.split_once(':')?.1.trim().trim_matches(['"', '\'']).to_string();
    if !matches!(first.as_str(), "" | ">" | "|" | ">-" | "|-") {
        return Some(first);
    }
    let more: Vec<&str> = lines.take_while(|line| line.starts_with([' ', '\t'])).map(str::trim).collect();
    (!more.is_empty()).then(|| more.join(" "))
}

/// Reads one, with where its other files are.
pub fn open(skill: &Skill) -> Result<String, String> {
    let text = std::fs::read_to_string(&skill.path).map_err(|why| why.to_string())?;
    let body = text.strip_prefix("---").and_then(|rest| rest.split_once("\n---")).map_or(text.as_str(), |(_, body)| body);
    Ok(format!("Files of this skill are in {}\n\n{}", skill.path.parent().unwrap_or(Path::new("/")).display(), body.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skills_are_found() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join(".claude/skills/pdf");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("SKILL.md"), "---\nname: pdf-tools\ndescription: >\n  Reads\n  PDFs\n---\n# Do it\n").unwrap();
        let all = find(Some(root.path()), Path::new("/nowhere"));
        let skill = all.iter().find(|skill| skill.project).unwrap();
        assert_eq!((skill.name.as_str(), skill.about.as_str()), ("pdf-tools", "Reads PDFs"));
        assert!(open(skill).unwrap().ends_with("# Do it"));
    }
}
