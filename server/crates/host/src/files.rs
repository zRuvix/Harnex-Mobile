//! The files of the server, for the person. Here nothing is closed: it is their server.

use anyhow::{Context, Result, bail};
use base64::Engine;
use serde::Serialize;
use std::{
    io::{Read, Seek, SeekFrom, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

/// The most that is sent or taken at once.
pub const PIECE: u64 = 512 * 1024;

#[derive(Clone, Debug, Serialize)]
pub struct Entry {
    pub name: String,
    pub folder: bool,
    pub link: bool,
    pub size: u64,
    pub at: u64,
}

fn at(about: &std::fs::Metadata) -> u64 {
    about.modified().ok().and_then(|at| at.duration_since(UNIX_EPOCH).ok()).map_or(0, |at| at.as_millis() as u64)
}

pub fn list(folder: &Path) -> Result<Vec<Entry>> {
    let mut all: Vec<Entry> = std::fs::read_dir(folder)
        .with_context(|| format!("{} cannot be opened", folder.display()))?
        .flatten()
        .map(|entry| {
            let about = std::fs::metadata(entry.path()).or_else(|_| entry.metadata()).ok();
            Entry { name: entry.file_name().to_string_lossy().into(), folder: about.as_ref().is_some_and(std::fs::Metadata::is_dir), link: entry.file_type().is_ok_and(|kind| kind.is_symlink()), size: about.as_ref().map_or(0, std::fs::Metadata::len), at: about.as_ref().map_or(0, at) }
        })
        .collect();
    all.sort_by(|a, b| b.folder.cmp(&a.folder).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    all.truncate(5000);
    Ok(all)
}

#[derive(Clone, Debug, Serialize)]
pub struct Text {
    pub text: String,
    pub size: u64,
    /// To notice when somebody else changed it meanwhile.
    pub at: u64,
    /// Too long to be edited here.
    pub cut: bool,
}

/// `None` when it is not a text.
pub fn read(path: &Path) -> Result<Option<Text>> {
    let about = std::fs::metadata(path).with_context(|| format!("{} is not there", path.display()))?;
    if about.is_dir() {
        bail!("That is a folder");
    }
    let mut bytes = vec![];
    std::fs::File::open(path)?.take(1_500_000).read_to_end(&mut bytes)?;
    if bytes.iter().take(8000).any(|byte| *byte == 0) {
        return Ok(None);
    }
    Ok(Some(Text { cut: about.len() > bytes.len() as u64 || std::str::from_utf8(&bytes).is_err(), text: String::from_utf8_lossy(&bytes).into(), size: about.len(), at: at(&about) }))
}

/// Saves a text. `seen` is when it was last changed as far as the phone knows.
pub fn write(path: &Path, text: &str, seen: Option<u64>) -> Result<u64> {
    if let (Some(seen), Ok(about)) = (seen, std::fs::metadata(path)) && at(&about) != seen {
        bail!("It was changed by somebody else meanwhile. Open it again first");
    }
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    // Beside it first, then in its place, with the same rights as before.
    if let Ok(about) = std::fs::metadata(path) && path.symlink_metadata().is_ok_and(|about| !about.is_symlink()) && about.nlink() == 1 {
        let beside = path.with_file_name(format!(".{}.harnex", path.file_name().unwrap_or_default().to_string_lossy()));
        std::fs::write(&beside, text)?;
        std::fs::set_permissions(&beside, about.permissions())?;
        std::fs::rename(&beside, path)?;
    } else {
        std::fs::write(path, text)?;
    }
    Ok(at(&std::fs::metadata(path)?))
}

#[derive(Clone, Debug, Serialize)]
pub struct Piece {
    pub data: String,
    pub next: u64,
    pub size: u64,
}

pub fn piece(path: &Path, from: u64) -> Result<Piece> {
    let mut file = std::fs::File::open(path)?;
    let size = file.metadata()?.len();
    file.seek(SeekFrom::Start(from))?;
    let mut bytes = vec![];
    file.take(PIECE).read_to_end(&mut bytes)?;
    Ok(Piece { next: from + bytes.len() as u64, size, data: base64::engine::general_purpose::STANDARD.encode(bytes) })
}

/// Takes a file in pieces. It gets its real name only when all of it is there.
pub fn put(path: &Path, from: u64, data: &str, last: bool) -> Result<()> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(data)?;
    let part = path.with_file_name(format!(".{}.part", path.file_name().context("The file needs a name")?.to_string_lossy()));
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut file = std::fs::OpenOptions::new().create(true).write(true).truncate(from == 0).open(&part)?;
    if file.metadata()?.len() < from {
        // The last piece came before, and only the answer to it got lost on the way.
        if last && std::fs::metadata(path).is_ok_and(|there| there.len() == from + bytes.len() as u64) {
            let _ = std::fs::remove_file(&part);
            return Ok(());
        }
        bail!("A piece is missing. Send it again from the start");
    }
    file.seek(SeekFrom::Start(from))?;
    file.write_all(&bytes)?;
    file.set_len(from + bytes.len() as u64)?;
    if last {
        std::fs::rename(&part, path)?;
    }
    Ok(())
}

pub fn make_folder(path: &Path) -> Result<()> {
    if path.exists() {
        bail!("That is there already");
    }
    Ok(std::fs::create_dir_all(path)?)
}

pub fn rename(from: &Path, to: &Path) -> Result<()> {
    if to.symlink_metadata().is_ok() {
        bail!("{} is there already", to.display());
    }
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder)?;
    }
    Ok(std::fs::rename(from, to)?)
}

/// Deletes for good. Folders everything depends on are left alone, whoever asks.
pub fn delete(path: &Path, own: &Path) -> Result<()> {
    let real = path.parent().and_then(|folder| folder.canonicalize().ok()).map(|folder| folder.join(path.file_name().unwrap_or_default())).context("That is not there")?;
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let close = real.components().count() <= 2 || home.starts_with(&real) || own.starts_with(&real) || real.starts_with(own) || real == home.join(".ssh") || ["/etc", "/usr", "/bin", "/sbin", "/lib", "/lib64", "/boot", "/proc", "/sys", "/dev"].iter().any(|closed| real == Path::new(closed));
    if close {
        bail!("The server needs {}. If you really want that, use the terminal", real.display());
    }
    if real.symlink_metadata()?.is_dir() { std::fs::remove_dir_all(real)? } else { std::fs::remove_file(real)? }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_come_and_go() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("a/b.txt");
        let at = write(&path, "one", None).unwrap();
        assert_eq!(read(&path).unwrap().unwrap().text, "one");
        std::thread::sleep(std::time::Duration::from_millis(20));
        let newer = write(&path, "two", Some(at)).unwrap();
        assert!(write(&path, "three", Some(at)).unwrap_err().to_string().contains("somebody else"));
        write(&path, "three", Some(newer)).unwrap();
        assert_eq!(list(&root.path().join("a")).unwrap().len(), 1);
        rename(&path, &root.path().join("c.txt")).unwrap();
        delete(&root.path().join("c.txt"), Path::new("/nowhere")).unwrap();
        assert!(list(root.path()).unwrap().iter().all(|entry| entry.folder));
    }

    #[test]
    fn large_files_travel_in_pieces() {
        let root = tempfile::tempdir().unwrap();
        let (from, to) = (root.path().join("from"), root.path().join("to"));
        std::fs::write(&from, vec![7u8; 1_300_000]).unwrap();
        let mut at = 0;
        loop {
            let piece = piece(&from, at).unwrap();
            put(&to, at, &piece.data, piece.next == piece.size).unwrap();
            at = piece.next;
            if at == piece.size { break }
            assert!(!to.exists());
        }
        assert_eq!(std::fs::read(&to).unwrap(), std::fs::read(&from).unwrap());
        assert!(put(&root.path().join("x"), 10, "", true).is_err());
    }

    #[test]
    fn what_the_server_needs_stays() {
        let own = tempfile::tempdir().unwrap();
        std::fs::create_dir(own.path().join("data")).unwrap();
        // These names are only checked. The guard answers before anything is touched.
        assert!(delete(&own.path().join("data"), own.path()).is_err());
        assert!(own.path().join("data").exists());
    }
}
