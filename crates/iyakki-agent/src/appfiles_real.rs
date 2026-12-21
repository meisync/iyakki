//! F-SDK-9904: the core's side of "an SDK app keeps its files in its own folder". WHAT: [`AppFilesBook`] keeps one [`AppFilesScope`] per person and app (its own root `<home>/.data/<app>/`, the
//! allowed part of the home as `Home`, the questions waiting) and answers the `app_*` methods of the core's `Files` facet with it. WHY: the UI program must not link the agent or touch the file
//! system, so the scoping, the grants (approvals, `iyakki_agent::app_home_grants`) and the audit live here, in the core; the UI holds only a thin client that names the app. HOW: the home route is a
//! [`HomeDirect`] over the same walk as the plain `Files` facet (no link, no hidden name, inside the home) with its own book of waiting changes; every ask and answer is an audit line by names.
//! HOW to remove: delete this file, its `mod` line, the `app_files` field and the `app_*` lines of `impl Files for AgentCore`; the methods then answer "no file browser" as their defaults do.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use iyakki_core_api::files::{check_change, ChangeAsk, ChangeBook, FileChange, FileEntry, Listing, BUILT_IN_FILE_APPS};
use iyakki_core_api::files::AppFilesState;
use iyakki_ui_sdk::files::{Ask, Change, DirListing, EntryInfo, FilesError, FilesPort};

use crate::app_files_scope::{AppFilesScope, HomeGrants};
use crate::app_home_grants::ApprovalHomeGrants;
use crate::approot_files::AppRootFiles;
use crate::services::Services;

/// The person's home through the core's plain file walk, as the `home` port of a scope: nothing hidden, no link, inside the home; changes ask and wait in this port's own book.
struct HomeDirect {
    home: PathBuf,
    trash: PathBuf,
    user: String,
    book: ChangeBook,
}

impl HomeDirect {
    fn to_core(c: &Change) -> FileChange {
        match c.clone() {
            Change::MakeDir { dir, name } => FileChange::MakeDir { dir, name },
            Change::Rename { path, new_name } => FileChange::Rename { path, new_name },
            Change::Trash { path } => FileChange::Trash { path },
            Change::Save { path, text } => FileChange::Save { path, text },
        }
    }
}

fn to_sdk(l: Listing) -> DirListing {
    DirListing { dir: l.dir, entries: l.entries.into_iter().map(|e| EntryInfo { name: e.name, is_dir: e.is_dir, size: e.size }).collect(), truncated: l.truncated }
}

fn to_core(l: DirListing) -> Listing {
    Listing { dir: l.dir, entries: l.entries.into_iter().map(|e| FileEntry { name: e.name, is_dir: e.is_dir, size: e.size, modified: None }).collect(), truncated: l.truncated }
}

impl FilesPort for HomeDirect {
    fn list(&mut self, dir: &str) -> Result<DirListing, FilesError> {
        iyakki_core_local::homebrowse::list(&self.home, dir).map(to_sdk).map_err(FilesError::Refused)
    }
    fn read_text(&mut self, path: &str, max: usize) -> Result<String, FilesError> {
        iyakki_core_local::homebrowse::read_text(&self.home, path, max).map_err(FilesError::Refused)
    }
    fn change(&mut self, c: &Change) -> Result<Ask, FilesError> {
        let fc = HomeDirect::to_core(c);
        check_change(&fc).map_err(FilesError::Refused)?;
        let a = self.book.ask(&self.user, &fc).map_err(FilesError::Refused)?;
        Ok(Ask { call: a.call, summary: a.summary })
    }
    fn decide(&mut self, call: &str, approve: bool) -> Result<String, FilesError> {
        let fc = self.book.take(&self.user, call).ok_or_else(|| FilesError::Refused("there is no such question waiting".into()))?;
        if !approve {
            return Ok("Not changed: you said no.".into());
        }
        check_change(&fc).and_then(|_| iyakki_core_local::homebrowse::apply(&self.home, &self.trash, &fc)).map_err(FilesError::Refused)
    }
}

/// F-DEV-44: the "Trusted dev computer" switch of this device as the scope sees it (developer mode's own files under the data folder; read at every ask).
pub(crate) struct DevTrusted(pub(crate) PathBuf);

impl crate::app_files_scope::TrustedDev for DevTrusted {
    fn computer(&self) -> Option<String> {
        let dm = crate::devmode::DevMode::open(&self.0);
        dm.trusted_list().into_iter().find(|t| t.level == crate::devmode::trusted::TrustLevel::Everything).map(|t| t.computer)
    }
    fn note(&self, computer: &str, app: &str) {
        crate::devmode::DevMode::open(&self.0).trusted_note_use(computer, app, &format!("{app} app: ALL your files, read and write"));
    }
}

/// A plain id of a person or an app: letters, digits and `-_.`, not starting with a dot, at most 64 characters.
fn plain_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && !s.starts_with('.') && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// One scope per (person, app), made on first use.
pub struct AppFilesBook {
    services: Arc<Services>,
    scopes: Mutex<HashMap<(String, String), AppFilesScope>>,
}

impl AppFilesBook {
    pub fn new(services: Arc<Services>) -> AppFilesBook {
        AppFilesBook { services, scopes: Mutex::new(HashMap::new()) }
    }

    fn make(&self, user: &str, app: &str) -> Result<AppFilesScope, String> {
        if !plain_id(user) || !plain_id(app) {
            return Err("that app cannot keep files".into());
        }
        let data = self.services.dir().to_path_buf();
        let home = crate::scope::home_root_for_writes(user, &data);
        let trash = data.join("trash").join(user);
        let own = AppRootFiles::new(&home, app)?;
        let direct = HomeDirect { home, trash, user: user.to_string(), book: ChangeBook::default() };
        let (svc, who, id) = (self.services.clone(), user.to_string(), app.to_string());
        // names only: never the text of a file
        let audit = move |line: &str| svc.browser.audit(&who, "app.files", &format!("{id}: {line}"));
        let scope = AppFilesScope::new(app, own, Box::new(direct), Box::new(ApprovalHomeGrants::new(&data, user)), Box::new(audit)).with_trusted_dev(Box::new(DevTrusted(data.clone())));
        Ok(if BUILT_IN_FILE_APPS.contains(&app) { scope.built_in_file_app() } else { scope })
    }

    fn with<T>(&self, user: &str, app: &str, f: impl FnOnce(&mut AppFilesScope) -> Result<T, FilesError>) -> Result<T, String> {
        let mut g = self.scopes.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let key = (user.to_string(), app.to_string());
        if !g.contains_key(&key) {
            let s = self.make(user, app)?;
            g.insert(key.clone(), s);
        }
        let scope = g.get_mut(&key).ok_or("no scope")?;
        f(scope).map_err(|e| e.sentence())
    }

    pub fn list(&self, user: &str, app: &str, dir: &str) -> Result<Listing, String> {
        self.with(user, app, |s| s.list(dir)).map(to_core)
    }
    pub fn read_text(&self, user: &str, app: &str, path: &str, max: usize) -> Result<String, String> {
        self.with(user, app, |s| s.read_text(path, max.min(iyakki_core_api::files::MAX_READ)))
    }
    pub fn change(&self, user: &str, app: &str, c: &FileChange) -> Result<ChangeAsk, String> {
        let sc = match c.clone() {
            FileChange::MakeDir { dir, name } => Change::MakeDir { dir, name },
            FileChange::Rename { path, new_name } => Change::Rename { path, new_name },
            FileChange::Trash { path } => Change::Trash { path },
            FileChange::Save { path, text } => Change::Save { path, text },
            FileChange::SaveBytes { .. } => return Err("an app saves text only".into()),
        };
        let ask = self.with(user, app, |s| s.change(&sc))?;
        // names only: the text of a save is never in the log
        self.services.browser.audit(user, "app.files.asked", &format!("{app}: {}", iyakki_core_api::files::describe(c)));
        Ok(ChangeAsk { call: ask.call, summary: ask.summary })
    }
    pub fn decide(&self, user: &str, app: &str, call: &str, approve: bool) -> Result<String, String> {
        let r = self.with(user, app, |s| s.decide(call, approve));
        self.services.browser.audit(user, "app.files.answered", &format!("{app} {call} {}: {}", if approve { "yes" } else { "no" }, if r.is_ok() { "done" } else { "refused" }));
        r
    }
    pub fn state(&self, user: &str, app: &str) -> Result<AppFilesState, String> {
        if !plain_id(user) || !plain_id(app) {
            return Err("that app cannot keep files".into());
        }
        let g = ApprovalHomeGrants::new(self.services.dir(), user);
        Ok(AppFilesState { folders: g.folders(app), built_in: BUILT_IN_FILE_APPS.contains(&app) })
    }
    pub fn home_ask(&self, user: &str, app: &str, folder: &str) -> Result<ChangeAsk, String> {
        let ask = self.with(user, app, |s| s.request_home(folder))?;
        Ok(ChangeAsk { call: ask.call, summary: ask.summary })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_core_api::Files;
    use iyakki_proxy::{Upstream, UpstreamResponse};
    use iyakki_shared::accessbroker as ab;

    struct Dead;
    impl Upstream for Dead {
        fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<UpstreamResponse, String> {
            Err("offline".into())
        }
    }

    fn core(tag: &str) -> (crate::corehandle::AgentCore, PathBuf, PathBuf) {
        let d = std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("iyakki-appfiles-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let svc = Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
        let data = svc.dir().to_path_buf();
        let home = crate::scope::home_root_for_writes("amy", &data);
        std::fs::create_dir_all(home.join("Documents")).unwrap();
        std::fs::write(home.join("Documents/a.txt"), "doc").unwrap();
        std::fs::write(home.join("todo.txt"), "buy bread").unwrap();
        (crate::corehandle::AgentCore::new(svc), data, home)
    }

    fn names(l: &Listing) -> Vec<String> {
        l.entries.iter().map(|e| e.name.clone()).collect()
    }

    /// F-SDK-9904 (test first): through the core's `Files` facet an SDK app sees its own folder only; a request is a card in words and grants nothing; a yes opens only that folder; the grant is an approval
    /// Settings lists in words; a take-away closes it at the next call.
    #[test]
    fn an_sdk_app_sees_its_own_folder_and_the_home_only_after_a_yes_and_a_revoke_closes_it() {
        let (c, data, _home) = core("scope");
        let top = names(&c.app_list("amy", "notes", "").unwrap());
        assert!(top.contains(&"document".to_string()) && !top.contains(&"todo.txt".to_string()) && !top.contains(&"Home".to_string()), "{top:?}");
        let e = c.app_read_text("amy", "notes", "Home/Documents/a.txt", 100).unwrap_err();
        assert!(e.contains("notes") && e.contains("own folder"), "{e}");
        assert_eq!(c.app_files_state("amy", "notes").unwrap(), AppFilesState { folders: vec![], built_in: false });
        let ask = c.app_home_ask("amy", "notes", "Documents").unwrap();
        assert!(ask.summary.contains("notes") && ask.summary.contains("Documents") && ask.summary.contains("Settings"), "{}", ask.summary);
        assert!(c.app_files_state("amy", "notes").unwrap().folders.is_empty(), "asking grants nothing");
        assert!(c.app_decide("bob", "notes", &ask.call, true).is_err(), "another person cannot answer");
        assert!(c.app_decide("amy", "other", &ask.call, true).is_err(), "another app cannot answer");
        c.app_decide("amy", "notes", &ask.call, true).unwrap();
        assert_eq!(c.app_files_state("amy", "notes").unwrap().folders, vec!["Documents".to_string()]);
        assert_eq!(c.app_read_text("amy", "notes", "Home/Documents/a.txt", 100).unwrap(), "doc");
        assert!(c.app_read_text("amy", "notes", "Home/todo.txt", 100).is_err(), "a neighbour stays closed");
        let h = ab::held_list(&data).into_iter().find(|h| h.installation == "sdk/user/amy/notes").expect("an approval Settings lists");
        assert_eq!(h.lines.get("files.read").map(String::as_str), Some("see your files in the folder Documents"));
        assert_eq!(crate::accessbroker_revoke::revoke(&data, "sdk/user/amy/notes", "files.read"), Ok(true));
        assert!(c.app_read_text("amy", "notes", "Home/Documents/a.txt", 100).is_err(), "the revoke works at the next call");
        assert!(c.app_files_state("amy", "notes").unwrap().folders.is_empty());
    }

    /// F-SDK-9904: EDIT and FILES are the built-in file apps (the core decides by id): after the person's one yes for ALL the files the home is their root, a change asks and lands in the home, and every ask and answer is an audit line by names.
    #[test]
    fn a_built_in_file_app_has_the_home_as_its_root_after_one_yes_and_a_change_asks_and_lands() {
        let (c, _data, home) = core("builtin");
        assert!(c.app_files_state("amy", "edit").unwrap().built_in && c.app_files_state("amy", "files").unwrap().built_in && !c.app_files_state("amy", "notes").unwrap().built_in);
        let top = names(&c.app_list("amy", "edit", "").unwrap());
        assert!(!top.contains(&"todo.txt".to_string()), "before the yes: its own folder, {top:?}");
        let ask = c.app_home_ask("amy", "edit", "").unwrap();
        assert!(ask.summary.contains("ALL your files"), "{}", ask.summary);
        c.app_decide("amy", "edit", &ask.call, true).unwrap();
        let top = names(&c.app_list("amy", "edit", "").unwrap());
        assert!(top.contains(&"todo.txt".to_string()) && top.contains(&"Documents".to_string()), "{top:?}");
        assert_eq!(c.app_read_text("amy", "edit", "todo.txt", 100).unwrap(), "buy bread");
        for bad in ["../x", ".data/notes/document/x", ".ssh/id"] {
            assert!(c.app_read_text("amy", "edit", bad, 100).is_err(), "{bad}");
        }
        let ch = c.app_change("amy", "edit", &FileChange::Save { path: "Documents/new.txt".into(), text: "n".into() }).unwrap();
        assert!(!home.join("Documents/new.txt").exists(), "asking changes nothing");
        assert!(c.app_decide("amy", "edit", &ch.call, false).unwrap().contains("Not changed"));
        assert!(!home.join("Documents/new.txt").exists());
        let ch = c.app_change("amy", "edit", &FileChange::Save { path: "Documents/new.txt".into(), text: "n".into() }).unwrap();
        c.app_decide("amy", "edit", &ch.call, true).unwrap();
        assert_eq!(std::fs::read_to_string(home.join("Documents/new.txt")).unwrap(), "n");
        assert!(c.app_change("amy", "edit", &FileChange::SaveBytes { path: "x".into(), bytes: vec![1] }).is_err(), "an app saves text only");
    }

    /// F-SDK-9904: an app's own folder is its own: it is written under `.data/<app>/`, another app never sees it, and an app id that could climb out is refused.
    #[test]
    fn an_apps_own_folder_is_its_own_and_a_bad_app_id_is_refused() {
        let (c, _data, home) = core("own");
        let ch = c.app_change("amy", "notes", &FileChange::Save { path: "document/n.txt".into(), text: "own".into() }).unwrap();
        c.app_decide("amy", "notes", &ch.call, true).unwrap();
        assert_eq!(std::fs::read_to_string(home.join(".data/notes/document/n.txt")).unwrap(), "own");
        assert!(c.app_read_text("amy", "other", "document/n.txt", 100).is_err(), "another app's folder is not this one");
        assert_eq!(c.app_read_text("amy", "notes", "document/n.txt", 100).unwrap(), "own");
        for bad in ["../x", "a/b", "", ".hidden"] {
            assert!(c.app_list("amy", bad, "").is_err(), "{bad:?}");
        }
        assert!(c.app_list("../amy", "notes", "").is_err());
    }
}
