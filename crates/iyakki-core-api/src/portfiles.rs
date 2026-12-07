//! What the ports of SDK apps ask of the core in place of the file system (F-SDK-1300, lane S10): a few reads, one listing, one removal and the
//! machine's own named config files, each for ONE person, held to the person's file rules by the core.
//!
//! * The program (the UI) never opens a file of its own. A port that needs the bytes of a file the person named (a PDF, a picture, a text a skill
//!   package carries) asks [`PortFiles::read`]; the core checks the person's file rules (`FileScope::check_read` over the account's policy, which the
//!   core reads from the accounts, never from the program), reads, and answers in plain words when it refuses.
//! * Names, not text, go to the audit log: a read says the file's name and its size, never what is in it.
//! * Sizes are bounded by the caller's `max` and by [`MAX_READ`].
//! * The machine's own config files (`mesh` today) are named in [`CONFIG_NAMES`]; the core owns the folder, reading is for every signed-in person,
//!   writing is for an administrator only.

use serde::{Deserialize, Serialize};

/// The biggest read one call may carry (a file bigger than this is refused whatever the caller's limit).
pub const MAX_READ: u64 = 64 << 20;
/// The most names a listing carries.
pub const MAX_LISTED: usize = 500;
/// The machine config files a port may read and an administrator may write, by name.
pub const CONFIG_NAMES: [&str; 1] = ["mesh"];
/// The sentence for a core that serves no such files.
pub const NO_PORT_FILES: &str = "this core serves no files to ports";

/// What the core knows of a path before a read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileStat {
    pub len: u64,
    pub is_file: bool,
    pub is_dir: bool,
}

/// The files of the person, as a port asks for them. Every call names the person (held to the one signed in over the socket).
pub trait PortFiles: Send + Sync {
    /// Size and kind of `path`, when the person may read it.
    fn stat(&self, _user: &str, _path: &str) -> Result<FileStat, String> {
        Err(NO_PORT_FILES.into())
    }
    /// The bytes of the file `path`, at most `max` (a bigger file is refused in words).
    fn read(&self, _user: &str, _path: &str, _max: u64) -> Result<Vec<u8>, String> {
        Err(NO_PORT_FILES.into())
    }
    /// The files directly in `dir` whose extension is `ext` (any case), as `(name, path)`, sorted, at most `max`; hidden names skipped.
    fn list_ext(&self, _user: &str, _dir: &str, _ext: &str, _max: usize) -> Result<Vec<(String, String)>, String> {
        Err(NO_PORT_FILES.into())
    }
    /// The folders directly in `dir` as `(name, path)`, sorted, at most `max`; hidden names skipped.
    fn list_dirs(&self, _user: &str, _dir: &str, _max: usize) -> Result<Vec<(String, String)>, String> {
        Err(NO_PORT_FILES.into())
    }
    /// Remove the plain file `rel` inside the folder `base` (a link out, a folder or a name that leaves `base` is refused). The person must be
    /// allowed to write there by the file rules, or `base` is the person's own documents folder (named after them) or the `shared` one (an
    /// administrator).
    fn remove_inside(&self, _user: &str, _base: &str, _rel: &str) -> Result<(), String> {
        Err(NO_PORT_FILES.into())
    }
    /// Write a NEW file next to `path` named `<stem> (<tag>).<ext>` (then `(<tag> 2)` and so on: a file that is there is never replaced), holding `bytes`
    /// (at most [`MAX_READ`]). The person must be allowed to write there by the file rules. Answers the new file's name (F-SDK-3600).
    fn write_copy_beside(&self, _user: &str, _path: &str, _tag: &str, _bytes: &[u8]) -> Result<String, String> {
        Err(NO_PORT_FILES.into())
    }
    /// The machine config file `name` (one of [`CONFIG_NAMES`]) as text; empty when it was never written.
    fn config_get(&self, _user: &str, _name: &str) -> Result<String, String> {
        Err(NO_PORT_FILES.into())
    }
    /// Replace the machine config file `name` (an administrator only); the core writes it whole or not at all.
    fn config_set(&self, _user: &str, _name: &str, _text: &str) -> Result<(), String> {
        Err(NO_PORT_FILES.into())
    }
}

/// A core with no such files: everything refused in words.
pub struct NoPortFiles;
impl PortFiles for NoPortFiles {}

/// The name of a machine config: one of [`CONFIG_NAMES`]. Err is the sentence.
pub fn check_config_name(name: &str) -> Result<(), String> {
    if CONFIG_NAMES.contains(&name) {
        Ok(())
    } else {
        Err(format!("there is no machine config called {name:?}"))
    }
}

/// A relative path of plain names (no `..`, no `.`, no leading `/`, no empty name, no control characters).
pub fn check_plain_rel(rel: &str) -> Result<(), String> {
    if rel.is_empty() || rel.len() > crate::files::MAX_PATH || rel.chars().any(char::is_control) || rel.starts_with('/') || rel.split('/').any(|n| n.is_empty() || n == "." || n == "..") {
        return Err("that is not a plain path inside the folder".into());
    }
    Ok(())
}

/// The folder and the name of the `n`th copy (1 is the first) of the file `path` with `tag`: `name (tag).ext`, `name (tag 2).ext`. The tag is a short word.
pub fn beside_name(path: &str, tag: &str, n: u32) -> Result<(String, String), String> {
    if tag.is_empty() || tag.len() > 24 || !tag.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return Err("the copy's tag must be a short word".into());
    }
    if !path.starts_with('/') || path.chars().any(char::is_control) {
        return Err(format!("{path} is not a full path"));
    }
    let (dir, file) = path.rsplit_once('/').ok_or("not a path")?;
    if file.is_empty() || file == "." || file == ".." {
        return Err(format!("{path} names no file"));
    }
    let (stem, ext) = match file.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (file, String::new()),
    };
    let num = if n <= 1 { String::new() } else { format!(" {n}") };
    Ok((dir.to_string(), format!("{stem} ({tag}{num}){ext}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_core_without_the_facet_refuses_every_call_in_words() {
        let n = NoPortFiles;
        assert_eq!(n.read("ann", "/x", 1).unwrap_err(), NO_PORT_FILES);
        assert!(n.stat("ann", "/x").is_err() && n.list_ext("ann", "/", "pdf", 5).is_err() && n.list_dirs("ann", "/", 5).is_err());
        assert!(n.write_copy_beside("ann", "/a/b.pdf", "filled", b"x").is_err());
        assert!(n.remove_inside("ann", "/a", "b").is_err() && n.config_get("ann", "mesh").is_err() && n.config_set("ann", "mesh", "{}").is_err());
    }

    #[test]
    fn a_copy_is_named_beside_its_file_with_a_tag_and_a_number_and_the_tag_is_a_word() {
        assert_eq!(beside_name("/home/ann/Downloads/form.pdf", "filled", 1).unwrap(), ("/home/ann/Downloads".to_string(), "form (filled).pdf".to_string()));
        assert_eq!(beside_name("/d/form.PDF", "filled", 3).unwrap().1, "form (filled 3).PDF");
        assert_eq!(beside_name("/d/noext", "filled", 2).unwrap().1, "noext (filled 2)");
        for bad in ["", "../x", "a/b", "a)b", "\u{7}"] {
            assert!(beside_name("/d/form.pdf", bad, 1).is_err(), "{bad:?}");
        }
        assert!(beside_name("form.pdf", "filled", 1).is_err(), "a full path is needed");
        assert!(beside_name("/d/", "filled", 1).is_err());
    }

    #[test]
    fn config_names_and_relative_paths_are_checked() {
        assert!(check_config_name("mesh").is_ok());
        assert!(check_config_name("../mesh").is_err() && check_config_name("passwd").is_err());
        assert!(check_plain_rel("a/b.txt").is_ok());
        for bad in ["", "/a", "a//b", "../a", "a/./b", "a/\u{7}b"] {
            assert!(check_plain_rel(bad).is_err(), "{bad:?}");
        }
    }
}
