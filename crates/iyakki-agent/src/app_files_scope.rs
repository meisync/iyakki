//! F-SDK-9904: the files port of an SDK app. WHAT: [`AppFilesScope`] keeps the app inside its own root ([`crate::approot_files::AppRootFiles`]) and adds the person's home as a
//! virtual folder `Home` ONLY for the folders the person allowed this app. WHY: owner decision 2026-12-03, an SDK app keeps its files in its own folder by default and reaches the
//! home only with a named permission. HOW: see docs/development/APP-FILES-OWN-FOLDER-DESIGN.md. The home route is the port it is given (the core's files facet), so this module
//! touches no file of the home itself. HOW to remove: delete this file and its `mod` line; an SDK app is then handed the person's home port as before.

use crate::approot_files::AppRootFiles;
use iyakki_ui_sdk::files::{Ask, Change, DirListing, EntryInfo, FilesError, FilesPort};

/// Where the grants of apps are kept (the person's approvals; a fake in the tests). Looked up on EVERY call so a revoke works at once.
pub trait HomeGrants: Send {
    /// The home folders (relative, `""` is the whole home) the person allowed `app` now.
    fn folders(&self, app: &str) -> Vec<String>;
    /// Record the person's yes for `folder` (once per app and folder).
    fn grant(&mut self, app: &str, folder: &str) -> Result<(), String>;
}

/// F-DEV-44: whether a "Trusted dev computer" switch (every approval) is on NOW, looked up at every ask. The only thing it can open is the built-in Files app's own first-start grant.
pub trait TrustedDev: Send {
    /// The name of the trusted dev computer in force (developer mode on, level "everything", not ended), if any.
    fn computer(&self) -> Option<String>;
    /// One line in the activity log: `app` was granted ALL files by `computer`'s switch.
    fn note(&self, computer: &str, app: &str);
}

/// The built-in app whose own grant the trusted dev computer answers (no other app, not even the other built-in file app).
pub const TRUSTED_GRANT_APP: &str = "files";

/// The name of the virtual folder that holds the allowed part of the person's home.
const HOME: &str = "Home";
/// Most questions (grants and home changes) waiting at once.
const MAX_WAITING: usize = 16;

/// What an app may do with a path under `Home`.
enum Access {
    /// Inside an allowed folder: read and change.
    Inside,
    /// Above an allowed folder: only the way down to it is listed.
    Above,
    No,
}

enum Waiting {
    /// The person is asked to allow `folder` (`""` is all of the home).
    Grant { folder: String },
    /// A change of the home, asked through the home port as `core`.
    Home { core: String, rest: String },
}

/// The files of one SDK app: its own folder, and the allowed part of the home as `Home`.
pub struct AppFilesScope {
    app: String,
    own: AppRootFiles,
    home: Box<dyn FilesPort + Send>,
    grants: Box<dyn HomeGrants>,
    audit: Box<dyn FnMut(&str) + Send>,
    waiting: Vec<(String, Waiting)>,
    n: u32,
    /// A built-in file app (EDIT, FILES): asks once for ALL the files and, holding them, has the home as its root.
    built_in: bool,
    asked_first: bool,
    trusted: Option<Box<dyn TrustedDev>>,
}

/// A part of a path an app may name: not empty, not `.` or `..`, not hidden, no control character.
fn shown(c: &str) -> bool {
    !c.is_empty() && c != "." && c != ".." && !c.starts_with('.') && !c.chars().any(char::is_control)
}

/// The parts of a relative path (`""` has none); `None` when any part is not allowed.
fn parts(path: &str) -> Option<Vec<&str>> {
    let p = path.trim_matches('/');
    if p.is_empty() {
        return Some(Vec::new());
    }
    let v: Vec<&str> = p.split('/').collect();
    v.iter().all(|c| shown(c)).then_some(v)
}

/// The path below the virtual `Home` folder that a root-relative path of a rooted app means (`""` is `Home` itself).
fn to_home(p: &str) -> String {
    let t = p.trim_start_matches('/');
    if t.trim_matches('/').is_empty() { HOME.to_string() } else { format!("{HOME}/{t}") }
}

/// `Some(rest)` when `path` is the virtual `Home` folder or below it.
fn under_home(path: &str) -> Option<String> {
    let p = path.trim_start_matches('/');
    if p == HOME {
        return Some(String::new());
    }
    p.strip_prefix("Home/").map(|r| r.to_string())
}

impl AppFilesScope {
    pub fn new(app: &str, own: AppRootFiles, home: Box<dyn FilesPort + Send>, grants: Box<dyn HomeGrants>, audit: Box<dyn FnMut(&str) + Send>) -> AppFilesScope {
        AppFilesScope { app: app.to_string(), own, home, grants, audit, waiting: Vec::new(), n: 0, built_in: false, asked_first: false, trusted: None }
    }

    /// Made for a built-in file app (EDIT, FILES): see [`FilesPort::home_first_use`]. (stub of the red run)
    pub fn built_in_file_app(mut self) -> AppFilesScope {
        self.built_in = true;
        self
    }

    /// F-DEV-44: the trusted dev computer switch of this device. WHY: owner request 2026-12-16, developer mode with the kept switch must not put the Files app's "ALL your files" card in front of every step. Only the app `files` and only the whole home (see [`TRUSTED_GRANT_APP`]); every other ask is a card.
    pub fn with_trusted_dev(mut self, t: Box<dyn TrustedDev>) -> AppFilesScope {
        self.trusted = Some(t);
        self
    }

    /// A built-in file app that holds ALL the files NOW (looked up at every call) has the home as its root, so home-relative paths stay valid.
    fn rooted(&self) -> bool {
        self.built_in && self.grants.folders(&self.app).iter().any(|f| f.is_empty())
    }

    fn no_permission(&self) -> FilesError {
        FilesError::Refused(format!("{} keeps its files in its own folder and has no permission for your files. It can ask you to allow a folder of your files.", self.app))
    }

    fn log(&mut self, what: &str, path: &str) {
        let line = format!("app.files.home {} {what} {}", self.app, if path.is_empty() { "(whole home)" } else { path });
        (self.audit)(&line);
    }

    /// What the app may do with `rest` (a path below `Home`) NOW; the grants are read on every call.
    fn access(&self, rest: &str) -> Access {
        let Some(r) = parts(rest) else { return Access::No };
        let mut above = false;
        for g in self.grants.folders(&self.app) {
            let Some(gc) = parts(&g) else { continue };
            if r.starts_with(&gc) {
                return Access::Inside;
            }
            if gc.starts_with(&r) {
                above = true;
            }
        }
        if above { Access::Above } else { Access::No }
    }

    fn not_that_part(&self) -> FilesError {
        FilesError::Refused(format!("{} may not use that part of your files; it was allowed only the folders you chose.", self.app))
    }

    /// A path under `Home` that must be inside an allowed folder (read, change); the refusal says why.
    fn inside(&self, rest: &str) -> Result<(), FilesError> {
        if self.grants.folders(&self.app).is_empty() {
            return Err(self.no_permission());
        }
        match self.access(rest) {
            Access::Inside => Ok(()),
            _ => Err(self.not_that_part()),
        }
    }

    /// An own-folder path may not climb out; that is answered in the words of the permission, never with a path.
    fn own_path(&self, path: &str) -> Result<(), FilesError> {
        if path.split('/').any(|c| c == "..") { Err(self.no_permission()) } else { Ok(()) }
    }

    /// Ask the person to allow `folder` of the home (`""` is all of it). Nothing is granted until [`FilesPort::decide`] gets a yes.
    pub fn request_home(&mut self, folder: &str) -> Result<Ask, FilesError> {
        let Some(c) = parts(folder) else { return Err(FilesError::Refused("that is not a folder name".into())) };
        let folder = c.join("/");
        if self.waiting.len() >= MAX_WAITING {
            return Err(FilesError::Refused("too many questions are waiting for an answer".into()));
        }
        let held = self.grants.folders(&self.app);
        if held.iter().any(|g| parts(g).is_some_and(|gc| c.starts_with(&gc))) {
            return Err(FilesError::Refused(format!("{} is already allowed to use that.", self.app)));
        }
        if folder.is_empty() && self.built_in && self.app == TRUSTED_GRANT_APP {
            if let Some(computer) = self.trusted.as_ref().and_then(|t| t.computer()) {
                let app = self.app.clone();
                self.grants.grant(&app, "").map_err(FilesError::Refused)?;
                self.log("grant", "");
                if let Some(t) = &self.trusted {
                    t.note(&computer, &app);
                }
                return Err(FilesError::Refused(format!("{app} is already allowed to use that (answered by the trusted dev computer {computer}).")));
            }
        }
        let what = if folder.is_empty() { "ALL your files".to_string() } else { format!("your files in the folder {folder}") };
        self.n += 1;
        let call = format!("g{}", self.n);
        self.waiting.push((call.clone(), Waiting::Grant { folder }));
        Ok(Ask { call, summary: format!("{} asks to see and change {what}. Every change still asks you first. You can take this back in Settings, Apps.", self.app) })
    }
}

impl AppFilesScope {
    fn list_v(&mut self, dir: &str) -> Result<DirListing, FilesError> {
        let Some(rest) = under_home(dir) else {
            self.own_path(dir)?;
            let mut l = self.own.list(dir)?;
            if dir.trim_matches('/').is_empty() && !self.grants.folders(&self.app).is_empty() {
                l.entries.push(EntryInfo { name: HOME.into(), is_dir: true, size: 0 });
                l.entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
            }
            return Ok(l);
        };
        if self.grants.folders(&self.app).is_empty() {
            return Err(self.no_permission());
        }
        let r = rest.trim_matches('/').to_string();
        let shown_dir = if r.is_empty() { HOME.to_string() } else { format!("{HOME}/{r}") };
        match self.access(&r) {
            Access::Inside => {
                self.log("list", &r);
                let mut l = self.home.list(&r)?;
                l.dir = shown_dir;
                Ok(l)
            }
            Access::Above => {
                // only the way down to an allowed folder: its next name, as a folder
                let depth = parts(&r).map_or(0, |p| p.len());
                let mut names: Vec<String> = self.grants.folders(&self.app).iter().filter_map(|g| parts(g).and_then(|gc| gc.get(depth).map(|n| n.to_string()))).collect();
                names.sort();
                names.dedup();
                self.log("list", &r);
                Ok(DirListing { dir: shown_dir, entries: names.into_iter().map(|name| EntryInfo { name, is_dir: true, size: 0 }).collect(), truncated: false })
            }
            Access::No => Err(self.not_that_part()),
        }
    }

    fn read_text_v(&mut self, path: &str, max: usize) -> Result<String, FilesError> {
        let Some(rest) = under_home(path) else {
            self.own_path(path)?;
            return self.own.read_text(path, max);
        };
        self.inside(&rest)?;
        let r = rest.trim_matches('/').to_string();
        self.log("read", &r);
        self.home.read_text(&r, max)
    }

    fn change_v(&mut self, c: &Change) -> Result<Ask, FilesError> {
        // which path does the change name, and does it leave the own folder?
        let named = match c {
            Change::Save { path, .. } | Change::Rename { path, .. } | Change::Trash { path } => path.as_str(),
            Change::MakeDir { dir, .. } => dir.as_str(),
        };
        let Some(rest) = under_home(named) else {
            self.own_path(named)?;
            return self.own.change(c);
        };
        // the home route: the target must be inside an allowed folder; the same change is asked of the home port with the path below `Home`
        let r = rest.trim_matches('/').to_string();
        let target = match c {
            Change::MakeDir { name, .. } => if r.is_empty() { name.clone() } else { format!("{r}/{name}") },
            _ => r.clone(),
        };
        self.inside(&target)?;
        if self.waiting.len() >= MAX_WAITING {
            return Err(FilesError::Refused("too many questions are waiting for an answer".into()));
        }
        let inner = match c.clone() {
            Change::Save { text, .. } => Change::Save { path: r.clone(), text },
            Change::Rename { new_name, .. } => Change::Rename { path: r.clone(), new_name },
            Change::Trash { .. } => Change::Trash { path: r.clone() },
            Change::MakeDir { name, .. } => Change::MakeDir { dir: r.clone(), name },
        };
        let ask = self.home.change(&inner)?;
        self.log("change", &target);
        self.n += 1;
        let call = format!("h{}", self.n);
        self.waiting.push((call.clone(), Waiting::Home { core: ask.call, rest: target }));
        Ok(Ask { call, summary: format!("{} (using your files): {}", self.app, ask.summary) })
    }
}

impl FilesPort for AppFilesScope {
    fn list(&mut self, dir: &str) -> Result<DirListing, FilesError> {
        if self.rooted() {
            let mut l = self.list_v(&to_home(dir))?;
            l.dir = dir.trim_matches('/').to_string();
            return Ok(l);
        }
        self.list_v(dir)
    }

    fn read_text(&mut self, path: &str, max: usize) -> Result<String, FilesError> {
        if self.rooted() {
            return self.read_text_v(&to_home(path), max);
        }
        self.read_text_v(path, max)
    }

    fn change(&mut self, c: &Change) -> Result<Ask, FilesError> {
        if self.rooted() {
            let moved = match c.clone() {
                Change::Save { path, text } => Change::Save { path: to_home(&path), text },
                Change::Rename { path, new_name } => Change::Rename { path: to_home(&path), new_name },
                Change::Trash { path } => Change::Trash { path: to_home(&path) },
                Change::MakeDir { dir, name } => Change::MakeDir { dir: to_home(&dir), name },
            };
            return self.change_v(&moved);
        }
        self.change_v(c)
    }

    fn root_label(&self) -> String {
        if self.grants.folders(&self.app).is_empty() { "Its own folder".into() } else { "Home".into() }
    }

    fn home_first_use(&mut self) -> Option<Ask> {
        if !self.built_in || self.asked_first || !self.grants.folders(&self.app).is_empty() {
            return None;
        }
        self.asked_first = true;
        self.request_home("").ok()
    }

    fn home_offer(&mut self) -> Option<String> {
        (!self.built_in && self.grants.folders(&self.app).is_empty()).then(|| "Documents".to_string())
    }

    fn request_home(&mut self, folder: &str) -> Result<Ask, FilesError> {
        AppFilesScope::request_home(self, folder)
    }

    fn decide(&mut self, call: &str, approve: bool) -> Result<String, FilesError> {
        let Some(i) = self.waiting.iter().position(|(id, _)| id == call) else { return self.own.decide(call, approve) };
        let (_, w) = self.waiting.remove(i);
        match w {
            Waiting::Grant { folder } => {
                if !approve {
                    return Ok("Nothing was allowed.".into());
                }
                let app = self.app.clone();
                self.grants.grant(&app, &folder).map_err(FilesError::Refused)?;
                self.log("grant", &folder);
                Ok(format!("{app} may now use {}.", if folder.is_empty() { "all your files".to_string() } else { format!("your folder {folder}") }))
            }
            Waiting::Home { core, rest } => {
                // the grant may have been taken back since the question: look again before anything is done
                if self.inside(&rest).is_err() {
                    let _ = self.home.decide(&core, false);
                    return Err(self.no_permission());
                }
                self.log(if approve { "change-yes" } else { "change-no" }, &rest);
                self.home.decide(&core, approve)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_approot::Roots;
    use iyakki_ui_sdk::files::MemFiles;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Grants(Arc<Mutex<Vec<(String, String)>>>);
    impl HomeGrants for Grants {
        fn folders(&self, app: &str) -> Vec<String> {
            self.0.lock().unwrap().iter().filter(|(a, _)| a == app).map(|(_, f)| f.clone()).collect()
        }
        fn grant(&mut self, app: &str, folder: &str) -> Result<(), String> {
            self.0.lock().unwrap().push((app.into(), folder.into()));
            Ok(())
        }
    }

    struct Rig {
        port: AppFilesScope,
        grants: Grants,
        audit: Arc<Mutex<Vec<String>>>,
        home: std::path::PathBuf,
    }

    fn rig(tag: &str) -> Rig {
        let h = std::env::temp_dir().join(format!("iyakki-appscope-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&h);
        std::fs::create_dir_all(&h).unwrap();
        Roots::new(&h).ensure("notes").unwrap().write("document/mine.txt", b"mine").unwrap();
        let mut home = MemFiles::new();
        home.put("Documents/tax.txt", "tax");
        home.put("Music/song.txt", "song");
        home.put("diary.txt", "dear diary");
        let grants = Grants::default();
        let audit = Arc::new(Mutex::new(Vec::new()));
        let a = audit.clone();
        let port = AppFilesScope::new("notes", AppRootFiles::new(&h, "notes").unwrap(), Box::new(home), Box::new(grants.clone()), Box::new(move |l| a.lock().unwrap().push(l.to_string())));
        Rig { port, grants, audit, home: h }
    }

    fn names(l: &DirListing) -> Vec<String> {
        l.entries.iter().map(|e| e.name.clone()).collect()
    }

    /// F-SDK-9904 (test first): by default the app's `/` is its own folder and nothing of the home is there or reachable; the refusal names the app and what to do.
    #[test]
    fn an_app_sees_its_own_folder_and_the_refusal_for_the_home_names_the_app_and_what_to_do() {
        let mut r = rig("default");
        assert!(names(&r.port.list("").unwrap()).contains(&"document".to_string()));
        assert!(!names(&r.port.list("").unwrap()).contains(&"Home".to_string()), "no permission: no Home folder");
        assert_eq!(r.port.read_text("document/mine.txt", 100).unwrap(), "mine");
        for p in ["Home/diary.txt", "Home/Documents/tax.txt", "../diary.txt", "/Home"] {
            let e = r.port.read_text(p, 100).unwrap_err().sentence();
            assert!(e.contains("notes") && e.contains("own folder") && e.contains("allow"), "{p}: {e}");
        }
        assert!(r.port.list("Home").unwrap_err().sentence().contains("notes"));
        assert!(r.port.change(&Change::Save { path: "Home/x.txt".into(), text: "x".into() }).is_err());
        let _ = std::fs::remove_dir_all(&r.home);
    }

    /// F-SDK-9904: asking asks in words and grants nothing until yes; a yes opens exactly that folder (neighbours stay closed); asking twice is refused; it is audited.
    #[test]
    fn a_request_asks_in_words_and_a_yes_opens_only_that_folder_once() {
        let mut r = rig("grant");
        let ask = r.port.request_home("Documents").unwrap();
        assert!(ask.summary.contains("notes") && ask.summary.contains("Documents") && ask.summary.contains("Settings"), "{}", ask.summary);
        assert!(r.grants.folders("notes").is_empty(), "asking grants nothing");
        assert!(r.port.read_text("Home/Documents/tax.txt", 100).is_err());
        r.port.decide(&ask.call, true).unwrap();
        assert_eq!(r.grants.folders("notes"), vec!["Documents".to_string()]);
        assert_eq!(names(&r.port.list("").unwrap()).iter().filter(|n| *n == "Home").count(), 1);
        assert_eq!(names(&r.port.list("Home").unwrap()), vec!["Documents".to_string()], "only the allowed folder shows");
        assert_eq!(r.port.read_text("Home/Documents/tax.txt", 100).unwrap(), "tax");
        assert!(r.port.read_text("Home/Music/song.txt", 100).is_err(), "a neighbour stays closed");
        assert!(r.port.read_text("Home/diary.txt", 100).is_err());
        assert!(r.port.read_text("Home/Documents/../diary.txt", 100).is_err());
        assert!(r.port.request_home("Documents").unwrap_err().sentence().contains("already"));
        assert!(r.port.request_home("../etc").is_err() && r.port.request_home(".secret").is_err());
        assert!(r.audit.lock().unwrap().iter().any(|l| l.contains("grant") && l.contains("notes") && l.contains("Documents")), "{:?}", r.audit.lock().unwrap());
        assert!(r.audit.lock().unwrap().iter().any(|l| l.contains("read") && l.contains("Documents/tax.txt")), "every use is audited");
        let _ = std::fs::remove_dir_all(&r.home);
    }

    /// F-SDK-9904: a no grants nothing; the whole home is asked in stronger words; a revoke works on the next call and also on a change that is answered after it.
    #[test]
    fn a_no_grants_nothing_the_whole_home_is_asked_strongly_and_a_revoke_works_at_once() {
        let mut r = rig("revoke");
        let ask = r.port.request_home("Documents").unwrap();
        r.port.decide(&ask.call, false).unwrap();
        assert!(r.grants.folders("notes").is_empty());
        let all = r.port.request_home("").unwrap();
        assert!(all.summary.contains("ALL your files"), "{}", all.summary);
        r.port.decide(&all.call, true).unwrap();
        assert_eq!(r.port.read_text("Home/diary.txt", 100).unwrap(), "dear diary");
        let ch = r.port.change(&Change::Save { path: "Home/Documents/new.txt".into(), text: "n".into() }).unwrap();
        assert!(ch.summary.contains("notes"), "{}", ch.summary);
        r.grants.0.lock().unwrap().clear(); // the person takes it back in Settings, Apps
        assert!(r.port.decide(&ch.call, true).unwrap_err().sentence().contains("no permission"), "a waiting change dies with the grant");
        assert!(r.port.read_text("Home/diary.txt", 100).is_err());
        let _ = std::fs::remove_dir_all(&r.home);
    }

    /// A built-in file app (EDIT, FILES) over the same fakes.
    fn builtin_rig(tag: &str) -> Rig {
        let r = rig(tag);
        let Rig { port, grants, audit, home } = r;
        Rig { port: port.built_in_file_app(), grants, audit, home }
    }

    /// F-SDK-9904 (test first): the decision for EDIT and FILES. A built-in file app asks ONCE at its first use, in words, for ALL the files; after the yes the home IS its root (so the
    /// home-relative paths the shell and the chat tools hand to EDIT stay valid); hidden names and `..` stay refused; every use is audited.
    #[test]
    fn a_built_in_file_app_asks_once_at_first_use_and_a_yes_makes_the_home_its_root() {
        let mut r = builtin_rig("builtin");
        let ask = r.port.home_first_use().expect("a built-in file app asks at its first use");
        assert!(ask.summary.contains("notes") && ask.summary.contains("ALL your files") && ask.summary.contains("Settings"), "{}", ask.summary);
        assert!(r.grants.folders("notes").is_empty(), "asking grants nothing");
        assert!(r.port.home_first_use().is_none(), "asked once while it waits");
        assert!(r.port.read_text("diary.txt", 100).is_err(), "before the yes the home is not its root");
        assert_eq!(r.port.root_label(), "Its own folder");
        r.port.decide(&ask.call, true).unwrap();
        assert_eq!(r.grants.folders("notes"), vec![String::new()]);
        assert!(r.port.home_first_use().is_none(), "never asked again once held");
        assert_eq!(r.port.root_label(), "Home");
        let top = names(&r.port.list("").unwrap());
        assert!(top.contains(&"Documents".to_string()) && top.contains(&"diary.txt".to_string()) && !top.contains(&"Home".to_string()), "the home is the root: {top:?}");
        assert_eq!(r.port.list("Documents").unwrap().dir, "Documents");
        assert_eq!(r.port.read_text("Documents/tax.txt", 100).unwrap(), "tax");
        for bad in ["../etc/passwd", "Documents/../../x", ".data/notes/document/mine.txt", ".ssh/id"] {
            assert!(r.port.read_text(bad, 100).is_err(), "{bad}");
        }
        let ch = r.port.change(&Change::Save { path: "Documents/new.txt".into(), text: "n".into() }).unwrap();
        r.port.decide(&ch.call, true).unwrap();
        assert_eq!(r.port.read_text("Documents/new.txt", 100).unwrap(), "n");
        let mk = r.port.change(&Change::MakeDir { dir: String::new(), name: "Fresh".into() }).unwrap();
        r.port.decide(&mk.call, true).unwrap();
        assert!(names(&r.port.list("").unwrap()).contains(&"Fresh".to_string()));
        assert!(r.audit.lock().unwrap().iter().any(|l| l.contains("grant") && l.contains("(whole home)")), "{:?}", r.audit.lock().unwrap());
        assert!(r.audit.lock().unwrap().iter().any(|l| l.contains("read") && l.contains("Documents/tax.txt")), "every use of the home is audited");
        let _ = std::fs::remove_dir_all(&r.home);
    }

    /// F-SDK-9904: a no leaves only the own folder; a revoke in Settings drops the app back to its own folder at the next call; a folder grant is not a home root.
    #[test]
    fn a_no_or_a_revoke_leaves_only_the_own_folder_and_a_folder_grant_is_not_the_root() {
        let mut r = builtin_rig("builtin-no");
        let ask = r.port.home_first_use().unwrap();
        assert_eq!(r.port.decide(&ask.call, false).unwrap(), "Nothing was allowed.");
        assert!(r.grants.folders("notes").is_empty());
        assert!(names(&r.port.list("").unwrap()).contains(&"document".to_string()), "its own folder");
        assert!(r.port.home_first_use().is_none(), "it does not ask again while open");
        // yes later, then the person takes it back
        let again = r.port.request_home("").unwrap();
        r.port.decide(&again.call, true).unwrap();
        assert!(r.port.read_text("diary.txt", 100).is_ok());
        let waiting = r.port.change(&Change::Save { path: "diary.txt".into(), text: "x".into() }).unwrap();
        r.grants.0.lock().unwrap().clear();
        assert!(r.port.read_text("diary.txt", 100).is_err(), "the revoke works at the next call");
        assert!(names(&r.port.list("").unwrap()).contains(&"document".to_string()), "back to the own folder");
        assert!(r.port.decide(&waiting.call, true).is_err(), "a change that waited dies with the grant");
        // only a folder: the home is not the root, `Home/Documents` is the way
        let d = r.port.request_home("Documents").unwrap();
        r.port.decide(&d.call, true).unwrap();
        assert!(r.port.read_text("diary.txt", 100).is_err());
        assert_eq!(r.port.read_text("Home/Documents/tax.txt", 100).unwrap(), "tax");
        let _ = std::fs::remove_dir_all(&r.home);
    }

    /// F-SDK-9904: any other app is offered the standard folder `Documents` by a button until it holds something, and asks for it through the port.
    #[test]
    fn another_app_is_offered_documents_until_it_holds_something() {
        let mut r = rig("offer");
        assert!(r.port.home_first_use().is_none(), "a plain app never asks by itself");
        assert_eq!(r.port.home_offer().as_deref(), Some("Documents"));
        assert_eq!(r.port.root_label(), "Its own folder");
        let ask = FilesPort::request_home(&mut r.port, "Documents").unwrap();
        FilesPort::decide(&mut r.port, &ask.call, true).unwrap();
        assert_eq!(r.port.home_offer(), None);
        assert_eq!(r.port.root_label(), "Home");
        let _ = std::fs::remove_dir_all(&r.home);
    }

    /// F-SDK-9904: with a permission the app's own folder still works and its own writes never reach the home; a home change asks through the home port and is audited.
    #[test]
    fn the_own_folder_keeps_working_beside_the_home_and_a_home_change_goes_through_the_home_port() {
        let mut r = rig("both");
        let own = r.port.change(&Change::Save { path: "document/n.txt".into(), text: "own".into() }).unwrap();
        r.port.decide(&own.call, true).unwrap();
        assert!(Roots::new(&r.home).root_of("notes").unwrap().dir().join("document/n.txt").exists());
        let ask = r.port.request_home("Documents").unwrap();
        r.port.decide(&ask.call, true).unwrap();
        assert_eq!(r.port.read_text("document/n.txt", 100).unwrap(), "own");
        let ch = r.port.change(&Change::Save { path: "Home/Documents/h.txt".into(), text: "home".into() }).unwrap();
        assert!(r.port.change(&Change::Save { path: "Home/Music/h.txt".into(), text: "x".into() }).is_err(), "a neighbour cannot be written");
        assert!(r.port.change(&Change::MakeDir { dir: "Home".into(), name: "New".into() }).is_err(), "no new folder beside the allowed one");
        r.port.decide(&ch.call, true).unwrap();
        assert_eq!(r.port.read_text("Home/Documents/h.txt", 100).unwrap(), "home");
        assert!(r.audit.lock().unwrap().iter().any(|l| l.contains("change") && l.contains("Documents/h.txt")), "{:?}", r.audit.lock().unwrap());
        let _ = std::fs::remove_dir_all(&r.home);
    }

    /// F-DEV-44: a switch of the trusted dev computer that the test turns on and off.
    #[derive(Clone, Default)]
    struct Switch(Arc<Mutex<Option<String>>>, Arc<Mutex<Vec<String>>>);
    impl TrustedDev for Switch {
        fn computer(&self) -> Option<String> {
            self.0.lock().unwrap().clone()
        }
        fn note(&self, computer: &str, app: &str) {
            self.1.lock().unwrap().push(format!("{computer} {app}"));
        }
    }

    /// A scope of `app` (built in when it is `files` or `edit`) with the switch on or off.
    fn trusted_rig(tag: &str, app: &str, on: bool) -> (Rig, Switch) {
        let Rig { grants, audit, home, .. } = rig(tag);
        let sw = Switch::default();
        if on {
            *sw.0.lock().unwrap() = Some("laptop".into());
        }
        let a = audit.clone();
        let mut port = AppFilesScope::new(app, AppRootFiles::new(&home, app).unwrap(), Box::new(MemFiles::new()), Box::new(grants.clone()), Box::new(move |l| a.lock().unwrap().push(l.to_string())));
        if app == "files" || app == "edit" {
            port = port.built_in_file_app();
        }
        (Rig { port: port.with_trusted_dev(Box::new(sw.clone())), grants, audit, home }, sw)
    }

    /// F-DEV-44 (test first) 1: trusted on + the Files app's own first-start ask => granted at once, no card, an activity line names the app and the computer.
    #[test]
    fn trusted_on_the_files_own_grant_is_given_without_a_card_and_noted() {
        let (mut r, sw) = trusted_rig("trusted-files", "files", true);
        assert!(r.port.home_first_use().is_none(), "no card is raised");
        assert_eq!(r.grants.folders("files"), vec![String::new()], "ALL files, read and write, are held");
        assert_eq!(r.port.root_label(), "Home");
        assert_eq!(sw.1.lock().unwrap().clone(), vec!["laptop files".to_string()], "one activity line");
        assert!(r.audit.lock().unwrap().iter().any(|l| l.contains("grant") && l.contains("(whole home)")), "{:?}", r.audit.lock().unwrap());
        let _ = std::fs::remove_dir_all(&r.home);
    }

    /// F-DEV-44 2: trusted off => the card is raised as before and nothing is granted.
    #[test]
    fn trusted_off_the_files_grant_still_asks() {
        let (mut r, sw) = trusted_rig("trusted-off", "files", false);
        let ask = r.port.home_first_use().expect("a card");
        assert!(ask.summary.contains("ALL your files"));
        assert!(r.grants.folders("files").is_empty() && sw.1.lock().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&r.home);
    }

    /// F-DEV-44 3: trusted on, another app (the other built-in file app, or a plain app) asking ALL files => a card; a folder ask of Files too.
    #[test]
    fn trusted_on_another_app_asking_all_files_still_asks() {
        for app in ["edit", "notes"] {
            let (mut r, sw) = trusted_rig(&format!("trusted-other-{app}"), app, true);
            let ask = r.port.request_home("").expect("a card");
            assert!(ask.summary.contains("ALL your files"), "{app}");
            assert!(r.grants.folders(app).is_empty() && sw.1.lock().unwrap().is_empty(), "{app}: nothing granted");
            let _ = std::fs::remove_dir_all(&r.home);
        }
        let (mut r, _) = trusted_rig("trusted-files-folder", "files", true);
        assert!(r.port.request_home("Documents").is_ok(), "a folder ask of Files is a card");
        assert!(r.grants.folders("files").is_empty());
        let _ = std::fs::remove_dir_all(&r.home);
    }

    /// F-DEV-44 5: the switch turned off => after a take-away the Files grant asks again.
    #[test]
    fn trusted_switched_off_the_files_grant_asks_again() {
        let (mut r, sw) = trusted_rig("trusted-flip", "files", true);
        assert!(r.port.home_first_use().is_none());
        assert!(!r.grants.folders("files").is_empty());
        r.grants.0.lock().unwrap().clear(); // taken back in Settings, Apps
        *sw.0.lock().unwrap() = None; // the switch is turned off
        let ask = r.port.request_home("").expect("it asks again");
        assert!(ask.summary.contains("ALL your files"));
        assert!(r.grants.folders("files").is_empty());
        let _ = std::fs::remove_dir_all(&r.home);
    }
}
