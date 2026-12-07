//! The SDK files port over ONE app's own root folder (row F-SDK-9102, F-APPFS-01): an app that is handed [`AppRootFiles`] sees `<home>/.data/<app>/` as its whole file
//! system (`""` is the root, `document/a.txt` is below it) and nothing else of the person's home; it never learns where the root really is.
//!
//! WHAT: [`FilesPort::list`] and [`FilesPort::read_text`] over [`iyakki_approot::AppRoot`], which turns an app's path into a real one and refuses `..`, a NUL and any link that
//! points out of the root. On top of that this port hides names that start with a dot (like [`iyakki_ui_sdk::files::MemFiles`]), does not list a link that leads out, reads
//! text only (UTF-8, a size limit) and refuses a folder where a file is meant.
//!
//! WRITE SIDE (F-SDK-9102, lane Z 2026-12-02): `change` never changes anything; it checks the call and answers the question the person must decide ("<app> wants to save
//! document/a.txt (5 bytes) in its own folder"), and `decide(call, true)` does it through the root crate (`AppRoot::write`, so the app's size limits count; a made folder, a rename
//! and a delete stay inside the root). Stricter choice (the plan was silent about asking for an app's own private folder): EVERY change asks, a delete takes a file or an empty
//! folder only, and a change that would leave the root, touch a hidden name or write over a folder is refused before it is ever asked. WHY the agent: the port lives
//! where the SDK and the roots crate meet, so neither of them has to know the other. HOW to remove: delete this file and its `mod` line; an SDK app is then handed the person's
//! own home port as before.

use std::path::Path;

use iyakki_approot::{AppRoot, Roots};
use iyakki_ui_sdk::files::{join, Ask, Change, DirListing, EntryInfo, FilesError, FilesPort, MAX_ENTRIES};

/// Most changes that may wait for an answer at once (a program that asks and never waits cannot fill memory).
const MAX_WAITING: usize = 16;
/// The largest text one save writes.
const MAX_SAVE: usize = 1 << 20;

/// The files of one app: its root, nothing else.
pub struct AppRootFiles {
    root: AppRoot,
    app: String,
    /// Changes waiting for the person's answer, by call id.
    waiting: Vec<(String, Change)>,
    n: u32,
}

impl AppRootFiles {
    /// The files port of `app` for the person whose home is `home` (the root is made with its standard folders when it is not there yet).
    pub fn new(home: &Path, app: &str) -> Result<AppRootFiles, String> {
        Roots::new(home).ensure(app).map(|root| AppRootFiles { root, app: app.to_string(), waiting: Vec::new(), n: 0 }).map_err(|e| e.to_string())
    }

    /// A path of a change: a plain, non-empty path that the root accepts (nothing hidden, nothing that leaves the root).
    fn target(&self, path: &str) -> Result<String, FilesError> {
        let p = path.trim_start_matches('/');
        if p.is_empty() || !plain(p) || self.root.resolve(p).is_err() {
            return Err(FilesError::Refused("that path is not allowed".into()));
        }
        Ok(p.to_string())
    }

    /// Check a change and say what it will do, in plain words (nothing is touched).
    fn describe(&self, c: &Change) -> Result<String, FilesError> {
        let who = &self.app;
        match c {
            Change::Save { path, text } => {
                let p = self.target(path)?;
                if text.len() > MAX_SAVE {
                    return Err(FilesError::Refused(format!("that is over {} KB, which is as much as one save writes", MAX_SAVE / 1024)));
                }
                if self.root.resolve(&p).ok().is_some_and(|r| r.is_dir()) {
                    return Err(FilesError::Refused("that is a folder, not a file".into()));
                }
                Ok(format!("{who} wants to save \"{p}\" ({} bytes) in its own folder.", text.len()))
            }
            Change::MakeDir { dir, name } => {
                if !shown(name) || name.contains('/') {
                    return Err(FilesError::Refused("that is not a folder name".into()));
                }
                let p = self.target(&join(dir.trim_start_matches('/'), name))?;
                Ok(format!("{who} wants to make the folder \"{p}\" in its own folder."))
            }
            Change::Rename { path, new_name } => {
                let p = self.target(path)?;
                if !shown(new_name) || new_name.contains('/') {
                    return Err(FilesError::Refused("that is not a name".into()));
                }
                Ok(format!("{who} wants to rename \"{p}\" to \"{new_name}\" in its own folder."))
            }
            Change::Trash { path } => {
                let p = self.target(path)?;
                Ok(format!("{who} wants to delete \"{p}\" from its own folder."))
            }
        }
    }

    /// Do a change the person said yes to. Every path is checked again here: the answer may come long after the question.
    fn apply(&self, c: &Change) -> Result<String, FilesError> {
        let refuse = |e: String| FilesError::Refused(e);
        match c {
            Change::Save { path, text } => {
                let p = self.target(path)?;
                self.root.write(&p, text.as_bytes()).map_err(|e| refuse(e.to_string()))?;
                Ok(format!("Saved {p}."))
            }
            Change::MakeDir { dir, name } => {
                let p = self.target(&join(dir.trim_start_matches('/'), name))?;
                let real = self.root.resolve(&p).map_err(|e| refuse(e.to_string()))?;
                if real.exists() {
                    return Err(refuse("there is already something with that name".into()));
                }
                std::fs::create_dir_all(&real).map_err(|_| refuse("the folder could not be made".into()))?;
                Ok(format!("Made the folder {p}."))
            }
            Change::Rename { path, new_name } => {
                let p = self.target(path)?;
                let to = self.target(&join(&iyakki_ui_sdk::files::parent(&p), new_name))?;
                let (a, b) = (self.root.resolve(&p).map_err(|e| refuse(e.to_string()))?, self.root.resolve(&to).map_err(|e| refuse(e.to_string()))?);
                if b.exists() {
                    return Err(refuse("there is already something with that name".into()));
                }
                std::fs::rename(a, b).map_err(|_| refuse("it could not be renamed".into()))?;
                Ok(format!("Renamed {p} to {new_name}."))
            }
            Change::Trash { path } => {
                let p = self.target(path)?;
                let real = self.root.resolve(&p).map_err(|e| refuse(e.to_string()))?;
                let md = std::fs::symlink_metadata(&real).map_err(|_| not_there())?;
                // a file or an EMPTY folder only: a whole folder is never deleted in one step
                let done = if md.is_dir() { std::fs::remove_dir(&real) } else { std::fs::remove_file(&real) };
                done.map_err(|_| refuse("it could not be deleted (a folder must be empty first)".into()))?;
                Ok(format!("Deleted {p}."))
            }
        }
    }
}

/// A name an app may see: not hidden, no control character.
fn shown(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.chars().any(char::is_control)
}

/// A path as the app wrote it: every part a shown name (`""` is the root). `..`, `.` and hidden parts are never passed on to the root crate.
fn plain(path: &str) -> bool {
    path.trim_start_matches('/').is_empty() || path.trim_start_matches('/').split('/').all(shown)
}

fn not_there() -> FilesError {
    FilesError::Refused("that is not there".into())
}

impl FilesPort for AppRootFiles {
    fn list(&mut self, dir: &str) -> Result<DirListing, FilesError> {
        if !plain(dir) {
            return Err(not_there());
        }
        let real = self.root.resolve(dir).map_err(|_| not_there())?;
        let rd = std::fs::read_dir(&real).map_err(|_| not_there())?;
        let mut entries: Vec<EntryInfo> = Vec::new();
        for e in rd.flatten() {
            let Some(name) = e.file_name().to_str().map(str::to_string).filter(|n| shown(n)) else { continue };
            // the root crate decides what is inside: a link that leads out is not listed, so the app never learns it is there
            let Ok(inside) = self.root.resolve(&join(dir.trim_start_matches('/'), &name)) else { continue };
            let Ok(m) = std::fs::metadata(&inside) else { continue };
            entries.push(EntryInfo { name, is_dir: m.is_dir(), size: if m.is_dir() { 0 } else { m.len() } });
        }
        entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        let truncated = entries.len() > MAX_ENTRIES;
        entries.truncate(MAX_ENTRIES);
        Ok(DirListing { dir: dir.trim_start_matches('/').to_string(), entries, truncated })
    }

    fn read_text(&mut self, path: &str, max: usize) -> Result<String, FilesError> {
        if path.trim_start_matches('/').is_empty() || !plain(path) {
            return Err(not_there());
        }
        let real = self.root.resolve(path).map_err(|_| not_there())?;
        let m = std::fs::metadata(&real).map_err(|_| FilesError::Refused("that file cannot be read".into()))?;
        if m.is_dir() {
            return Err(FilesError::Refused("that is a folder, not a file".into()));
        }
        if m.len() as usize > max {
            return Err(FilesError::Refused(format!("that file is over {} KB, which is as much as can be shown", max / 1024)));
        }
        let bytes = std::fs::read(&real).map_err(|_| FilesError::Refused("that file cannot be read".into()))?;
        String::from_utf8(bytes).map_err(|_| FilesError::Refused("that file is not text".into()))
    }

    fn change(&mut self, c: &Change) -> Result<Ask, FilesError> {
        if self.waiting.len() >= MAX_WAITING {
            return Err(FilesError::Refused("too many changes are waiting for an answer".into()));
        }
        let summary = self.describe(c)?;
        self.n += 1;
        let call = format!("c{}", self.n);
        self.waiting.push((call.clone(), c.clone()));
        Ok(Ask { call, summary })
    }

    fn decide(&mut self, call: &str, approve: bool) -> Result<String, FilesError> {
        let i = self.waiting.iter().position(|(id, _)| id == call).ok_or_else(|| FilesError::Refused("that question is not waiting".into()))?;
        let (_, c) = self.waiting.remove(i);
        if !approve {
            return Ok("Nothing was changed.".into());
        }
        self.apply(&c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("iyakki-approot-files-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn names(l: &DirListing) -> Vec<String> {
        l.entries.iter().map(|e| e.name.clone()).collect()
    }

    /// F-SDK-9102 (test first): an app sees its own root as the whole file system: the standard folders at the top, its own files below, and never another app's root or the
    /// person's home. To remove: delete this test with the module.
    #[test]
    fn an_app_sees_its_own_root_as_everything_and_not_another_apps_or_the_homes() {
        let h = home("own");
        Roots::new(&h).ensure("mail").unwrap().write("document/other.txt", b"not yours").unwrap();
        std::fs::write(h.join("secret.txt"), b"the home").unwrap();
        Roots::new(&h).ensure("notes").unwrap().write("document/a.txt", b"hello").unwrap();
        let mut f = AppRootFiles::new(&h, "notes").unwrap();
        let top = f.list("").unwrap();
        assert_eq!(names(&top), vec!["audio", "cache", "document", "download", "photo", "settings", "temp", "video"], "the standard folders, folders first and sorted");
        assert!(top.entries.iter().all(|e| e.is_dir));
        let docs = f.list("document").unwrap();
        assert_eq!((names(&docs), docs.entries[0].size), (vec!["a.txt".to_string()], 5));
        assert_eq!(f.read_text("document/a.txt", 100).unwrap(), "hello");
        assert_eq!(f.read_text("/document/a.txt", 100).unwrap(), "hello", "a leading slash is the root");
        for bad in ["../mail/document/other.txt", "document/../../secret.txt", "../secret.txt", ".data/mail/document/other.txt", "/etc/passwd"] {
            assert!(f.read_text(bad, 100).is_err(), "{bad} must not be readable");
        }
        assert!(f.list("..").is_err() && f.list("../mail").is_err(), "the folder above is not there for the app");
        let _ = std::fs::remove_dir_all(&h);
    }

    /// F-SDK-9102 (test first): a link inside the root that points out of it is neither listed nor read, hidden names are not listed, and text only is read. To remove: delete this
    /// test with the module.
    #[test]
    fn a_link_that_leaves_the_root_a_hidden_name_a_folder_a_big_file_and_a_binary_file_are_refused_or_left_out() {
        let h = home("links");
        let root = Roots::new(&h).ensure("notes").unwrap();
        root.write("document/ok.txt", b"fine").unwrap();
        root.write("document/.hidden", b"x").unwrap();
        root.write("document/big.txt", &vec![b'x'; 5000]).unwrap();
        root.write("document/bin.dat", &[0xff, 0xfe, 0x00]).unwrap();
        std::fs::write(h.join("outside.txt"), b"outside").unwrap();
        std::os::unix::fs::symlink(h.join("outside.txt"), root.dir().join("document/leak.txt")).unwrap();
        std::os::unix::fs::symlink(&h, root.dir().join("document/home")).unwrap();
        let mut f = AppRootFiles::new(&h, "notes").unwrap();
        let docs = names(&f.list("document").unwrap());
        assert_eq!(docs, vec!["big.txt", "bin.dat", "ok.txt"], "no hidden name, no link that leads out: {docs:?}");
        assert!(f.read_text("document/leak.txt", 100).is_err(), "a link out is not read");
        assert!(f.list("document/home").is_err(), "a link to the home is not entered");
        assert!(f.read_text("document", 100).unwrap_err().sentence().contains("folder"));
        assert!(f.read_text("document/big.txt", 100).unwrap_err().sentence().contains("over"));
        assert!(f.read_text("document/bin.dat", 100).unwrap_err().sentence().contains("text"));
        assert!(f.read_text("document/.hidden", 100).is_err());
        assert!(f.read_text("document/none.txt", 100).is_err());
        let ask = f.change(&Change::Trash { path: "document/ok.txt".into() }).unwrap();
        assert!(root.dir().join("document/ok.txt").exists(), "asking changes nothing");
        assert_eq!(f.decide(&ask.call, false).unwrap(), "Nothing was changed.");
        assert!(root.dir().join("document/ok.txt").exists(), "a no changes nothing");
        assert!(AppRootFiles::new(&h, "../x").is_err(), "an app name is a plain name");
        let _ = std::fs::remove_dir_all(&h);
    }

    /// F-SDK-9102 (lane Z, write side): every change asks first and changes nothing until the person says yes; a yes goes through the root (the size limit counts); a path that
    /// leaves the root, a hidden name and a whole folder to delete are refused. To remove: delete this test with the write side.
    #[test]
    fn every_change_of_an_apps_own_folder_asks_first_and_stays_inside_the_root_and_its_size_limit() {
        use iyakki_approot::Quota;
        let h = home("write");
        let roots = Roots::new(&h);
        let root = roots.ensure("notes").unwrap();
        roots.set_quota("notes", &Quota { total: Some(10), folders: vec![] }).unwrap();
        let mut f = AppRootFiles::new(&h, "notes").unwrap();
        let ask = f.change(&Change::Save { path: "document/a.txt".into(), text: "hello".into() }).unwrap();
        assert!(ask.summary.contains("notes") && ask.summary.contains("document/a.txt") && ask.summary.contains("5 bytes"), "{}", ask.summary);
        assert!(!root.dir().join("document/a.txt").exists(), "nothing is written before the answer");
        assert_eq!(f.decide(&ask.call, true).unwrap(), "Saved document/a.txt.");
        assert_eq!(f.read_text("document/a.txt", 100).unwrap(), "hello");
        assert!(f.decide(&ask.call, true).is_err(), "an answer is used once");
        // the app's own limit (10 bytes) refuses the second save when the person says yes
        let big = f.change(&Change::Save { path: "document/b.txt".into(), text: "123456789".into() }).unwrap();
        assert!(f.decide(&big.call, true).is_err() && !root.dir().join("document/b.txt").exists(), "over the app's limit nothing is written");
        // folder, rename, delete
        let mk = f.change(&Change::MakeDir { dir: "document".into(), name: "trips".into() }).unwrap();
        f.decide(&mk.call, true).unwrap();
        assert!(root.dir().join("document/trips").is_dir());
        let rn = f.change(&Change::Rename { path: "document/a.txt".into(), new_name: "b.txt".into() }).unwrap();
        f.decide(&rn.call, true).unwrap();
        assert!(root.dir().join("document/b.txt").exists() && !root.dir().join("document/a.txt").exists());
        std::fs::write(root.dir().join("document/trips/x"), b"1").unwrap();
        let del = f.change(&Change::Trash { path: "document/trips".into() }).unwrap();
        assert!(f.decide(&del.call, true).is_err() && root.dir().join("document/trips/x").exists(), "a folder with something in it is not deleted in one step");
        // refused before it is ever asked
        for bad in ["../x.txt", "document/../../x.txt", ".data/x", "document/.hidden", ""] {
            assert!(f.change(&Change::Save { path: bad.into(), text: "x".into() }).is_err(), "{bad:?} must be refused");
        }
        assert!(f.change(&Change::Save { path: "document".into(), text: "x".into() }).is_err(), "writing over a folder is refused");
        assert!(f.change(&Change::MakeDir { dir: "document".into(), name: "a/b".into() }).is_err());
        assert!(f.change(&Change::Rename { path: "document/b.txt".into(), new_name: "../c".into() }).is_err());
        assert!(!h.join("x.txt").exists() && !h.join("x").exists(), "nothing leaked out of the root");
        let _ = std::fs::remove_dir_all(&h);
    }

    /// The conformance harness (owner plan "test to beta", lever 2): the files contract of `iyakki_ui_sdk::conformance`, the very body the in-memory home passes, run against a
    /// real app root over a temporary folder. The seeds are written round the port with `std::fs` into the root's `document` folder. To remove: delete this test.
    #[test]
    fn the_files_contract_holds_for_the_real_app_root_over_a_temporary_folder() {
        let h = home("conform");
        let root = Roots::new(&h).ensure("notes").unwrap();
        let dir = root.dir().to_path_buf();
        let mut f = AppRootFiles::new(&h, "notes").unwrap();
        iyakki_ui_sdk::conformance::files_contract(&mut f, "document", &mut |_, path, text| {
            let real = dir.join(path);
            std::fs::create_dir_all(real.parent().unwrap()).unwrap();
            std::fs::write(real, text).unwrap();
        });
        let _ = std::fs::remove_dir_all(&h);
    }
}
