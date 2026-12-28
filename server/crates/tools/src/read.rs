//! Shows a file, with line numbers.

use crate::Outcome;
use base64::Engine;
use std::path::Path;

pub const MOST_LINES: usize = 2000;
const MOST_CHARS: usize = 60_000;
const LONGEST_LINE: usize = 1500;

pub enum Shown {
    Text { text: String, lines: usize },
    Picture { mime: &'static str, data: String },
}

pub fn read(path: &Path, from: usize, count: Option<usize>) -> Outcome<Shown> {
    let about = std::fs::metadata(path).map_err(|why| missing(path, &why))?;
    if about.is_dir() {
        return Ok(Shown::Text { text: folder(path)?, lines: 0 });
    }
    if let Some(mime) = picture(path) {
        if about.len() > 5_000_000 {
            return Err("The picture is larger than 5 MB. Make a smaller copy first.".into());
        }
        let bytes = std::fs::read(path).map_err(|why| why.to_string())?;
        return Ok(Shown::Picture { mime, data: base64::engine::general_purpose::STANDARD.encode(bytes) });
    }
    if about.len() > 30_000_000 {
        return Err(format!("The file has {} MB. Look for what you need with grep, or cut a part out with a command.", about.len() / 1_000_000));
    }
    let bytes = std::fs::read(path).map_err(|why| why.to_string())?;
    if bytes.iter().take(8000).any(|byte| *byte == 0) {
        return Err(format!("This is not a text, it has {} bytes. A command can tell more about it.", bytes.len()));
    }
    let text = String::from_utf8_lossy(&bytes);
    let all: Vec<&str> = text.lines().collect();
    if all.is_empty() {
        return Ok(Shown::Text { text: "(The file is empty.)".into(), lines: 0 });
    }
    let start = from.max(1) - 1;
    if start >= all.len() {
        return Err(format!("The file has only {} lines.", all.len()));
    }
    let mut out = String::new();
    let mut end = start;
    for line in all.iter().skip(start).take(count.unwrap_or(MOST_LINES).min(MOST_LINES)) {
        if out.len() > MOST_CHARS {
            break;
        }
        end += 1;
        let cut: String = line.chars().take(LONGEST_LINE).collect();
        out.push_str(&format!("{end}\t{cut}{}\n", if cut.len() < line.len() { " […]" } else { "" }));
    }
    if end < all.len() {
        out.push_str(&format!("\n[Lines {} to {end} of {}. Go on with from: {}]", start + 1, all.len(), end + 1));
    }
    Ok(Shown::Text { text: out, lines: all.len() })
}

pub fn picture(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()?.to_lowercase().as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        _ => None,
    }
}

fn folder(path: &Path) -> Outcome<String> {
    let mut names: Vec<String> = std::fs::read_dir(path).map_err(|why| why.to_string())?.flatten().map(|entry| format!("{}{}", entry.file_name().to_string_lossy(), if entry.path().is_dir() { "/" } else { "" })).collect();
    names.sort();
    let more = names.len().saturating_sub(300);
    names.truncate(300);
    Ok(format!("This is a folder with:\n{}{}", names.join("\n"), if more > 0 { format!("\n[and {more} more]") } else { String::new() }))
}

fn missing(path: &Path, why: &std::io::Error) -> String {
    if why.kind() != std::io::ErrorKind::NotFound {
        return format!("{} cannot be read: {why}", path.display());
    }
    // Often it is only a small mistake.
    let name = path.file_stem().map(|name| name.to_string_lossy().to_lowercase()).unwrap_or_default();
    let near: Vec<String> = path.parent().and_then(|folder| std::fs::read_dir(folder).ok()).into_iter().flatten().flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).filter(|each| { let each = each.to_lowercase(); !name.is_empty() && (each.contains(&name) || name.contains(each.split('.').next().unwrap_or("?")) && each.len() > 3) }).take(5).collect();
    format!("{} does not exist.{}", path.display(), if near.is_empty() { String::new() } else { format!(" Beside it there is: {}", near.join(", ")) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_in_pieces() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("long.txt");
        std::fs::write(&path, (1..=3000).map(|i| format!("row {i}\n")).collect::<String>()).unwrap();
        let Shown::Text { text, lines } = read(&path, 10, Some(2)).unwrap() else { panic!() };
        assert!(text.starts_with("10\trow 10\n11\trow 11\n") && text.contains("from: 12") && lines == 3000);
        let Shown::Text { text, .. } = read(&path, 1, None).unwrap() else { panic!() };
        assert!(text.contains("2000\trow 2000") && text.contains("from: 2001"));
        assert!(read(&path, 9999, None).is_err());
        assert!(matches!(read(&folder.path().join("lon.txt"), 1, None), Err(why) if why.contains("long.txt")));
        std::fs::write(folder.path().join("b"), [1, 0, 2]).unwrap();
        assert!(read(&folder.path().join("b"), 1, None).is_err());
    }
}
