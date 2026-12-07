//! F-SDK-9904: the person's yes of a home grant, kept as an approval (`files.read` + `files.write`, parameter the folder). WHAT: [`ApprovalHomeGrants`] is the [`HomeGrants`] of
//! [`crate::app_files_scope::AppFilesScope`] over the store's approvals file (`<data>/store/approvals.json`), one entry per person and app, `sdk/user/<person>/<app>`. WHY: Settings,
//! Apps access and the chat tools `apps_access_list`, `apps_access_revoke` and `apps_access_limit` already work on that file, so a grant of files is listed, limited in time and taken
//! back with the code that exists. HOW: [`HomeGrants::folders`] reads the file on EVERY call (a revoke or an end time works at the next call); a folder is held only while BOTH
//! capabilities are held now (taking either away closes it: the stricter choice). The whole home is the grant with no parameter. HOW to remove: delete this file and its `mod` line; an app is
//! then given the home port as before.

use std::path::{Path, PathBuf};

use iyakki_core_api::appcaps::{Approval, ApprovalBook, Grant};

use crate::app_files_scope::HomeGrants;

/// The two capabilities of a home grant.
pub const READ: &str = "files.read";
pub const WRITE: &str = "files.write";

/// The installation id of an app of a person: `sdk/user/<person>/<app>` (not a store tile, so a store app of the same name never shares it).
pub fn installation(user: &str, app: &str) -> Option<String> {
    let plain = |s: &str| !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.') && !s.starts_with('.');
    (plain(user) && plain(app)).then(|| format!("sdk/user/{user}/{app}"))
}

/// The grants of one app of one person, over the approvals file of `data`.
pub struct ApprovalHomeGrants {
    data: PathBuf,
    user: String,
    now: Box<dyn Fn() -> i64 + Send>,
}

impl ApprovalHomeGrants {
    pub fn new(data: &Path, user: &str) -> ApprovalHomeGrants {
        ApprovalHomeGrants { data: data.to_path_buf(), user: user.to_string(), now: Box::new(crate::clock::now_unix) }
    }

    /// The same with the clock given (tests).
    pub fn with_clock(mut self, now: Box<dyn Fn() -> i64 + Send>) -> ApprovalHomeGrants {
        self.now = now;
        self
    }
}

/// The store's approvals file as an [`ApprovalBook`] (read afresh at every call, written by the store's own safe save).
pub(crate) struct BookOf(pub(crate) crate::store::Store);

impl ApprovalBook for BookOf {
    fn get(&self, i: &str) -> Option<Approval> {
        crate::store::approvals::FileBook(&self.0).get(i)
    }
    fn put(&mut self, i: &str, a: Approval) {
        crate::store::approvals::FileBook(&self.0).put(i, a)
    }
    fn remove(&mut self, i: &str) {
        crate::store::approvals::FileBook(&self.0).remove(i)
    }
}

/// A folder name of a grant: `""` (all) or plain names, no `..`, nothing hidden.
fn plain_folder(f: &str) -> bool {
    f.is_empty() || f.split('/').all(|c| !c.is_empty() && c != "." && c != ".." && !c.starts_with('.') && !c.chars().any(char::is_control))
}

impl HomeGrants for ApprovalHomeGrants {
    fn folders(&self, app: &str) -> Vec<String> {
        let Some(inst) = installation(&self.user, app) else { return Vec::new() };
        let Some(a) = BookOf(crate::store::Store::open(&self.data)).get(&inst) else { return Vec::new() };
        let now = (self.now)();
        let mut out: Vec<String> = Vec::new();
        for g in a.grants.iter().filter(|g| g.name == READ) {
            let p = g.param.as_deref();
            // both capabilities must be held NOW for the same folder (a revoke or an end of either closes it)
            if a.holds_at(READ, p, now) && a.holds_at(WRITE, p, now) {
                let f = p.unwrap_or("").to_string();
                if !out.contains(&f) {
                    out.push(f);
                }
            }
        }
        out
    }

    fn grant(&mut self, app: &str, folder: &str) -> Result<(), String> {
        let inst = installation(&self.user, app).ok_or_else(|| "that app name cannot hold a permission".to_string())?;
        if !plain_folder(folder) {
            return Err("that is not a folder name".into());
        }
        let param = (!folder.is_empty()).then(|| folder.to_string());
        let mut book = BookOf(crate::store::Store::open(&self.data));
        let mut a = book.get(&inst).unwrap_or(Approval { who: self.user.clone(), app: app.to_string(), app_version: "sdk".into(), app_sha256: String::new(), at: (self.now)(), grants: Vec::new(), revoked: Vec::new(), extra: Default::default() });
        for cap in [READ, WRITE] {
            // the person's new yes lifts an earlier take-away of this capability (and its end time); the grant is added once
            // (stricter: a take-away covered every folder, so the older folders stay closed; only the folder of this yes opens)
            if a.revoked.iter().any(|g| g.name == cap) {
                a.grants.retain(|g| g.name != cap);
                a.revoked.retain(|g| g.name != cap);
            }
            a.set_end(cap, None, 0);
            if !a.grants.iter().any(|g| g.name == cap && g.param == param) {
                a.grants.push(Grant { name: cap.into(), param: param.clone() });
            }
        }
        book.put(&inst, a);
        if self.folders(app).contains(&folder.to_string()) { Ok(()) } else { Err("the permission could not be saved".into()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_shared::accessbroker as ab;
    use std::sync::atomic::{AtomicI64, Ordering};
    use std::sync::Arc;

    fn data(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("iyakki-homegrants-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// The store's approvals file as an `ApprovalBook`, to look at what was kept.
    struct Book(crate::store::Store);
    impl ApprovalBook for Book {
        fn get(&self, i: &str) -> Option<Approval> {
            crate::store::approvals::FileBook(&self.0).get(i)
        }
        fn put(&mut self, i: &str, a: Approval) {
            crate::store::approvals::FileBook(&self.0).put(i, a)
        }
        fn remove(&mut self, i: &str) {
            crate::store::approvals::FileBook(&self.0).remove(i)
        }
    }
    fn book(d: &Path) -> Book {
        Book(crate::store::Store::open(d))
    }

    /// F-SDK-9904 (test first): a yes is kept as an approval with both capabilities and the folder; the whole home is the grant with no folder; asking twice keeps one entry.
    #[test]
    fn a_yes_is_kept_as_an_approval_of_both_capabilities_and_read_back_on_every_call() {
        let d = data("keep");
        let mut g = ApprovalHomeGrants::new(&d, "amy");
        assert!(g.folders("notes").is_empty());
        g.grant("notes", "Documents").unwrap();
        g.grant("notes", "Documents").unwrap();
        g.grant("edit", "").unwrap();
        assert_eq!(g.folders("notes"), vec!["Documents".to_string()]);
        assert_eq!(g.folders("edit"), vec![String::new()], "the whole home is the empty folder");
        assert!(g.folders("other").is_empty(), "another app holds nothing");
        assert!(ApprovalHomeGrants::new(&d, "bob").folders("notes").is_empty(), "another person holds nothing");
        let a = book(&d).get("sdk/user/amy/notes").expect("the approval");
        assert_eq!(a.grants.len(), 2, "files.read and files.write once each: {:?}", a.grants);
        assert!(a.grants.iter().all(|x| x.param.as_deref() == Some("Documents")));
        assert!(a.grants.iter().any(|x| x.name == READ) && a.grants.iter().any(|x| x.name == WRITE));
        let whole = book(&d).get("sdk/user/amy/edit").unwrap();
        assert!(whole.grants.iter().all(|x| x.param.is_none()));
        // a second folder is added to the same entry
        g.grant("notes", "Pictures").unwrap();
        let mut f = g.folders("notes");
        f.sort();
        assert_eq!(f, vec!["Documents".to_string(), "Pictures".to_string()]);
    }

    /// F-SDK-9904: the revoke of Settings, Apps access (the code the page and the chat tool call) closes the folder at the next call; either capability closes it; a new yes opens it again.
    #[test]
    fn a_revoke_closes_the_folder_at_once_either_capability_does_and_a_new_yes_opens_it_again() {
        let d = data("revoke");
        let mut g = ApprovalHomeGrants::new(&d, "amy");
        g.grant("notes", "Documents").unwrap();
        assert_eq!(g.folders("notes").len(), 1);
        assert_eq!(crate::accessbroker_revoke::revoke(&d, "sdk/user/amy/notes", WRITE), Ok(true));
        assert!(g.folders("notes").is_empty(), "taking away files.write closes the folder (stricter than read only)");
        g.grant("notes", "Documents").unwrap();
        assert_eq!(g.folders("notes"), vec!["Documents".to_string()], "the person's new yes after a revoke opens it again");
        assert_eq!(crate::accessbroker_revoke::revoke(&d, "sdk/user/amy/notes", READ), Ok(true));
        assert!(g.folders("notes").is_empty());
    }

    /// F-SDK-9904: a time limit of Settings ends the grant; names that could climb out or collide are refused.
    #[test]
    fn a_time_limit_ends_the_grant_and_a_bad_name_is_refused() {
        let d = data("limit");
        let t = Arc::new(AtomicI64::new(1000));
        let t2 = t.clone();
        let mut g = ApprovalHomeGrants::new(&d, "amy").with_clock(Box::new(move || t2.load(Ordering::SeqCst)));
        g.grant("notes", "").unwrap();
        assert_eq!(crate::accessbroker_revoke::limit(&d, "sdk/user/amy/notes", READ, Some(1), 1000), Ok(true));
        assert_eq!(g.folders("notes").len(), 1);
        t.store(1000 + 3600, Ordering::SeqCst);
        assert!(g.folders("notes").is_empty(), "the end time passed");
        for bad in ["", "../x", "a/b", ".hidden"] {
            assert!(g.grant(bad, "").is_err(), "app {bad:?}");
        }
        assert!(g.grant("notes", "../etc").is_err() && g.grant("notes", ".ssh").is_err() && g.grant("notes", "a/../b").is_err());
        assert_eq!(installation("amy", "notes").as_deref(), Some("sdk/user/amy/notes"));
        assert_eq!(installation("a/b", "notes"), None);
        assert_eq!(installation("amy", "../x"), None);
    }

    /// F-SDK-9904: Settings shows words, not the raw parameter: the folder, or ALL your files; the list of held grants carries the line.
    #[test]
    fn settings_gets_a_readable_line_for_a_grant() {
        assert_eq!(ab::readable_grant(READ, Some("Documents")), "see your files in the folder Documents");
        assert_eq!(ab::readable_grant(WRITE, Some("Documents")), "change your files in the folder Documents (every change still asks)");
        assert_eq!(ab::readable_grant(READ, None), "see ALL your files");
        assert_eq!(ab::readable_grant(WRITE, None), "change ALL your files (every change still asks)");
        assert_eq!(ab::readable_grant("camera.view", None), "camera.view");
        let d = data("lines");
        let mut g = ApprovalHomeGrants::new(&d, "amy");
        g.grant("notes", "Documents").unwrap();
        let h = ab::held_list(&d).into_iter().find(|h| h.installation == "sdk/user/amy/notes").expect("listed beside the installed apps");
        assert_eq!(h.app, "notes");
        assert_eq!(h.lines.get(READ).map(String::as_str), Some("see your files in the folder Documents"));
        assert!(h.holds.contains(&READ.to_string()) && h.holds.contains(&WRITE.to_string()));
    }
}
