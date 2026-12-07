//! F-SDK-9980: the person's remembered yes to the live view of the Cameras app (owner decision 2026-12-03 night). WHAT: [`Remembered`] keeps, reads
//! and ends one approval per person, `sdk/user/<person>/cameras`, capability `cameras.view`, in the core's approvals file
//! (`<data>/store/approvals.json`, the store the own-folder grants of `app_home_grants` use). WHY: Settings, Apps access and the chat tools
//! `apps_access_list` / `apps_access_revoke` / `apps_access_limit` already work on that file, so the grant is listed in words, limited in time and taken
//! back with code that exists; no app can read the file (apps reach cameras only through the core, which calls [`Remembered::held`] at EVERY `open`).
//! HOW: the file is read afresh at every call; a take-back (Settings, the chat tool) or an end time closes the skip at the next open; a sign-out
//! removes the entry ([`Remembered::forget`]). Only the live view is covered: snapshot, recording, pan/tilt/zoom and any other app or person still
//! ask. HOW to remove: delete this file and its `mod` line; `embedcameras` then asks at every open again.

use std::path::{Path, PathBuf};

use iyakki_core_api::appcaps::{Approval, ApprovalBook, Grant};

use crate::app_home_grants::BookOf;

/// The one app whose live view can be remembered (the id the shell binds for the Cameras app, `iyakki_app_cameras::ID`; the id comes from the shell's
/// code, not from the app's own words).
pub const APP: &str = "cameras";
/// The capability kept: see live pictures of the person's cameras until they sign out or take it back.
pub const CAP: &str = "cameras.view";

/// One person's remembered yes, over the approvals file of `data`.
pub struct Remembered {
    data: PathBuf,
    user: String,
    now: Box<dyn Fn() -> i64 + Send + Sync>,
}

/// Drop the end time of [`CAP`] from an approval's `ends` map (a limit set in Settings belongs to the yes it limited).
fn clear_end(a: &mut Approval) {
    let mut ends = a.extra.get("ends").and_then(|v| v.as_object()).cloned().unwrap_or_default();
    if ends.remove(CAP).is_some() {
        if ends.is_empty() {
            a.extra.remove("ends");
        } else {
            a.extra.insert("ends".into(), serde_json::Value::Object(ends));
        }
    }
}

impl Remembered {
    pub fn new(data: &Path, user: &str) -> Remembered {
        Remembered { data: data.to_path_buf(), user: user.to_string(), now: Box::new(crate::clock::now_unix) }
    }

    /// The installation id (named like the own-folder grants; `None` for a person name that cannot name one).
    fn installation(&self) -> Option<String> {
        crate::app_home_grants::installation(&self.user, APP)
    }

    fn book(&self) -> BookOf {
        BookOf(crate::store::Store::open(&self.data))
    }

    /// Whether the person holds the yes NOW (granted, not taken back, not past its end). Read from the file at every call.
    pub fn held(&self) -> bool {
        let Some(inst) = self.installation() else { return false };
        self.book().get(&inst).is_some_and(|a| a.holds_at(CAP, None, (self.now)()))
    }

    /// Keep the yes. A new yes after a take-back lifts the take-back and the end time of this capability (the person's newest word wins).
    pub fn grant(&self) -> Result<(), String> {
        let inst = self.installation().ok_or_else(|| "that person name cannot hold a permission".to_string())?;
        let mut book = self.book();
        let mut a = book.get(&inst).unwrap_or(Approval { who: self.user.clone(), app: APP.to_string(), app_version: "sdk".into(), app_sha256: String::new(), at: (self.now)(), grants: Vec::new(), revoked: Vec::new(), extra: Default::default() });
        a.grants.retain(|g| g.name != CAP);
        a.revoked.retain(|g| g.name != CAP);
        clear_end(&mut a);
        a.grants.push(Grant { name: CAP.into(), param: None });
        book.put(&inst, a);
        if self.held() { Ok(()) } else { Err("the permission could not be saved".into()) }
    }

    /// End the yes by removing it (a sign-out). `true` when the person held it just before (so the caller writes the audit line). The entry goes whole
    /// when nothing else is in it, so the Settings list carries no dead row after a sign-out.
    pub fn forget(&self) -> bool {
        let Some(inst) = self.installation() else { return false };
        let mut book = self.book();
        let Some(mut a) = book.get(&inst) else { return false };
        let was = a.holds_at(CAP, None, (self.now)());
        a.grants.retain(|g| g.name != CAP);
        a.revoked.retain(|g| g.name != CAP);
        clear_end(&mut a);
        if a.grants.is_empty() {
            book.remove(&inst);
        } else {
            book.put(&inst, a);
        }
        was
    }
}
