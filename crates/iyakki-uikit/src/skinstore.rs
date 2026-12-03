//! The folder side of the person's skin text (F-SDK-3900): one file `<data>/themes/<person>/<file name>` read, written and removed with no
//! other rule than "a plain file, small, in the person's own folder". The text format and every other check live in the SDK
//! (`iyakki_ui_sdk::skinfile`), which has no file access of its own and reaches this through its `SkinStore` port.
//!
//! Stricter choices where the plan was silent: a symbolic link or any other non-plain file is refused for reading, writing and removing;
//! the write goes to a temporary file and is renamed over the old one (a power cut never leaves half a text); the file is private to the person
//! (mode 0600); a file bigger than [`MAX_BYTES`] is refused, not cut; a person or file name that could make a path is refused.
//!
//! To remove: this file, its line in lib.rs and the `impl SkinStore for DirStore` in `iyakki-ui-sdk/src/skinfile.rs`.

use std::path::{Path, PathBuf};

/// The biggest skin text read or written (the SDK stylesheet limit, 8192, with room for a trailing newline).
pub const MAX_BYTES: u64 = 9000;

/// The person's skin folder: the themes folder of the data directory.
#[derive(Clone, Debug)]
pub struct DirStore {
    data: PathBuf,
}

/// A name that is one path component made of letters, digits, `-`, `_` and `.` (not `.` or `..`).
fn plain(name: &str) -> bool {
    !name.is_empty() && name.len() <= 96 && name != "." && name != ".." && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

impl DirStore {
    pub fn new(data: &Path) -> DirStore {
        DirStore { data: data.to_path_buf() }
    }

    fn path(&self, person: &str, name: &str) -> Result<PathBuf, String> {
        if !plain(person) || !plain(name) {
            return Err("the person's name or the file name is not one a file may carry".into());
        }
        Ok(self.data.join("themes").join(person).join(name))
    }

    /// The text of the file, None when there is none (or it is not a plain file, or it is too big to be one of ours).
    pub fn read(&self, person: &str, name: &str) -> Option<String> {
        use std::io::Read;
        let p = self.path(person, name).ok()?;
        let meta = std::fs::symlink_metadata(&p).ok()?;
        if !meta.is_file() || meta.len() > MAX_BYTES {
            return None;
        }
        let mut s = String::new();
        std::fs::File::open(&p).ok()?.take(MAX_BYTES + 1).read_to_string(&mut s).ok()?;
        Some(s)
    }

    /// Write the text (replacing the old file whole).
    pub fn write(&self, person: &str, name: &str, text: &str) -> Result<(), String> {
        let p = self.path(person, name)?;
        if text.len() as u64 > MAX_BYTES {
            return Err(format!("the text is {} bytes; the most is {MAX_BYTES}", text.len()));
        }
        if let Ok(m) = std::fs::symlink_metadata(&p) {
            if !m.is_file() {
                return Err("the skin file is not a plain file; it was left alone".into());
            }
        }
        let dir = p.parent().ok_or("no folder")?;
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let tmp = p.with_extension("tmp");
        write_private(&tmp, text.as_bytes()).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &p).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            e.to_string()
        })
    }

    /// Take the file away (no file is not an error).
    pub fn delete(&self, person: &str, name: &str) -> Result<(), String> {
        let p = self.path(person, name)?;
        match std::fs::symlink_metadata(&p) {
            Err(_) => Ok(()),
            Ok(m) if m.is_file() => std::fs::remove_file(&p).map_err(|e| e.to_string()),
            Ok(_) => Err("the skin file is not a plain file; it was left alone".into()),
        }
    }
}

#[cfg(unix)]
fn write_private(p: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(p)?;
    f.write_all(bytes)
}

#[cfg(not(unix))]
fn write_private(p: &Path, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::write(p, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("iyakki-skinstore-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_text_is_kept_read_back_and_taken_away() {
        let d = tmp("round");
        let s = DirStore::new(&d);
        assert_eq!(s.read("ana", "skin-ana.css"), None);
        s.write("ana", "skin-ana.css", "skin { glow: 1; }").unwrap();
        assert_eq!(s.read("ana", "skin-ana.css").as_deref(), Some("skin { glow: 1; }"));
        assert_eq!(s.read("bob", "skin-ana.css"), None, "one folder per person");
        s.delete("ana", "skin-ana.css").unwrap();
        assert_eq!(s.read("ana", "skin-ana.css"), None);
        s.delete("ana", "skin-ana.css").unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_name_that_makes_a_path_and_a_big_text_are_refused() {
        let d = tmp("names");
        let s = DirStore::new(&d);
        assert!(s.write("../x", "a.css", "x").is_err());
        assert!(s.write("ana", "../a.css", "x").is_err());
        assert!(s.write("ana", "..", "x").is_err());
        assert!(s.write("ana", "a.css", &"x".repeat(9001)).is_err());
        assert_eq!(s.read("ana", "a/b"), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_never_followed_and_the_file_is_private() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let d = tmp("link");
        let s = DirStore::new(&d);
        s.write("ana", "skin-ana.css", "a").unwrap();
        let mode = std::fs::metadata(d.join("themes/ana/skin-ana.css")).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let target = d.join("secret.txt");
        std::fs::write(&target, "top secret").unwrap();
        std::fs::remove_file(d.join("themes/ana/skin-ana.css")).unwrap();
        symlink(&target, d.join("themes/ana/skin-ana.css")).unwrap();
        assert_eq!(s.read("ana", "skin-ana.css"), None);
        assert!(s.write("ana", "skin-ana.css", "x").is_err());
        assert!(s.delete("ana", "skin-ana.css").is_err());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "top secret", "the target was not touched");
        let _ = std::fs::remove_dir_all(&d);
    }
}
