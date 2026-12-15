//! F-SDK-9980 + F-SDK-8911 (D-CAM-CONSENT-ALL-1212): the person's kept yes to the live view of ANY app. WHAT: [`Remembered`] keeps, reads and ends the
//! yes answers that outlive an app's window, one approval per person and app, `sdk/user/<person>/<app>`, in the core's approvals file
//! (`<data>/store/approvals.json`, the store the own-folder grants of `app_home_grants` use): "this session" is the capability `cameras.view` (ended
//! at sign-out) and "always" is `cameras.always` (kept until taken back), each with one parameter per camera id it names. WHY: Settings, Apps access
//! and the chat tools `apps_access_list` / `apps_access_revoke` / `apps_access_limit` already work on that file, so a grant is listed in words, limited
//! in time and taken back with code that exists; no app can read the file (apps reach cameras only through the core, which calls [`Remembered::covers`]
//! at EVERY `open`). HOW: the file is read afresh at every call; a take-back (Settings, the chat tool) or an end time closes the skip at the next open;
//! a sign-out removes the session entries ([`Remembered::forget`]). "While this app is open" and "just this once" are never written here (the core keeps
//! the first in memory and ends it when the app closes). Only the live view is covered: snapshot, recording, pan/tilt/zoom still ask. A grant with no
//! camera parameter (written by an earlier release for the Cameras app) covers every camera, as before. HOW to remove: delete this file and its `mod`
//! line; `embedcameras` then asks at every open again.

use std::path::{Path, PathBuf};

use iyakki_core_api::appcaps::{Approval, ApprovalBook, Grant};

use crate::app_home_grants::BookOf;

/// The Cameras app's id (the id the shell binds for it, `iyakki_app_cameras::ID`; the id comes from the shell's code, not from the app's own words).
pub const APP: &str = "cameras";
/// "This session": see live pictures of the named cameras until the person signs out or takes it back.
pub const CAP: &str = "cameras.view";
/// "Always": see live pictures of the named cameras until the person takes it back.
pub const ALWAYS_CAP: &str = "cameras.always";

/// One person's kept yes answers, over the approvals file of `data`.
pub struct Remembered {
    data: PathBuf,
    user: String,
    now: Box<dyn Fn() -> i64 + Send + Sync>,
}

/// Drop the end time of `cap` from an approval's `ends` map (a limit set in Settings belongs to the yes it limited).
fn clear_end(a: &mut Approval, cap: &str) {
    let mut ends = a.extra.get("ends").and_then(|v| v.as_object()).cloned().unwrap_or_default();
    if ends.remove(cap).is_some() {
        if ends.is_empty() {
            a.extra.remove("ends");
        } else {
            a.extra.insert("ends".into(), serde_json::Value::Object(ends));
        }
    }
}

/// One kept yes as the Settings and the camera API list it: the app, whether it is the session or the always kind, and the camera ids it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub app: String,
    pub always: bool,
    pub cameras: Vec<String>,
}

impl Remembered {
    pub fn new(data: &Path, user: &str) -> Remembered {
        Remembered { data: data.to_path_buf(), user: user.to_string(), now: Box::new(crate::clock::now_unix) }
    }

    /// The installation id (named like the own-folder grants; `None` for a person or app name that cannot name one).
    fn installation(&self, app: &str) -> Option<String> {
        crate::app_home_grants::installation(&self.user, app)
    }

    fn book(&self) -> BookOf {
        BookOf(crate::store::Store::open(&self.data))
    }

    /// Whether `a` holds `cap` NOW for every one of `cams` (granted, not taken back, not past its end).
    fn holds_all(&self, a: &Approval, cap: &str, cams: &[String]) -> bool {
        let now = (self.now)();
        if cams.is_empty() {
            return false;
        }
        cams.iter().all(|c| a.holds_at(cap, Some(c), now))
    }

    /// Whether the person holds a kept yes for `app` that names every camera of `cams` NOW. `Some(true)` is the always kind (it wins when both hold),
    /// `Some(false)` the session kind. Read from the file at every call.
    pub fn covers(&self, app: &str, cams: &[String]) -> Option<bool> {
        let inst = self.installation(app)?;
        let a = self.book().get(&inst)?;
        if self.holds_all(&a, ALWAYS_CAP, cams) {
            Some(true)
        } else if self.holds_all(&a, CAP, cams) {
            Some(false)
        } else {
            None
        }
    }

    /// Keep the yes (`always` or the session kind) for `app` and these cameras. A new yes after a take-back lifts the take-back and the end time of this
    /// capability (the person's newest word wins).
    pub fn grant(&self, app: &str, always: bool, cams: &[String]) -> Result<(), String> {
        let cap = if always { ALWAYS_CAP } else { CAP };
        let inst = self.installation(app).ok_or_else(|| "that app or person name cannot hold a permission".to_string())?;
        let mut book = self.book();
        let mut a = book.get(&inst).unwrap_or(Approval { who: self.user.clone(), app: app.to_string(), app_version: "sdk".into(), app_sha256: String::new(), at: (self.now)(), grants: Vec::new(), revoked: Vec::new(), extra: Default::default() });
        a.revoked.retain(|g| g.name != cap);
        clear_end(&mut a, cap);
        for c in cams {
            if !a.grants.iter().any(|g| g.name == cap && g.param.as_deref() == Some(c.as_str())) {
                a.grants.push(Grant { name: cap.into(), param: Some(c.clone()) });
            }
        }
        book.put(&inst, a);
        if self.covers(app, cams).is_some() { Ok(()) } else { Err("the permission could not be saved".into()) }
    }

    /// Every kept yes of the person, one entry per app and kind (the approvals file is read once).
    pub fn list(&self) -> Vec<Kept> {
        let prefix = format!("sdk/user/{}/", self.user);
        let now = (self.now)();
        let mut out = Vec::new();
        for (inst, a) in iyakki_shared::store_approvals::read_map(&self.data.join("store").join("approvals.json")) {
            let Some(app) = inst.strip_prefix(&prefix) else { continue };
            for (cap, always) in [(CAP, false), (ALWAYS_CAP, true)] {
                let ids: Vec<String> = a.grants.iter().filter(|g| g.name == cap && a.holds_at(cap, g.param.as_deref(), now)).filter_map(|g| g.param.clone()).collect();
                let any = a.grants.iter().any(|g| g.name == cap && a.holds_at(cap, g.param.as_deref(), now));
                if any {
                    out.push(Kept { app: app.to_string(), always, cameras: ids });
                }
            }
        }
        out
    }

    /// Remove the entries of `caps` from the approval of `app`; the entry goes whole when nothing else is in it, so the Settings list carries no dead
    /// row. `true` when the person held any of them just before.
    fn drop_caps(&self, inst: &str, caps: &[&str]) -> bool {
        let mut book = self.book();
        let Some(mut a) = book.get(inst) else { return false };
        let now = (self.now)();
        let was = caps.iter().any(|c| a.grants.iter().any(|g| g.name == *c && a.holds_at(c, g.param.as_deref(), now)));
        for c in caps {
            a.grants.retain(|g| g.name != *c);
            a.revoked.retain(|g| g.name != *c);
            clear_end(&mut a, c);
        }
        if a.grants.is_empty() {
            book.remove(inst);
        } else {
            book.put(inst, a);
        }
        was
    }

    /// End the person's session yes of every app (a sign-out). `true` when they held any just before (so the caller writes the audit line).
    pub fn forget(&self) -> bool {
        let prefix = format!("sdk/user/{}/", self.user);
        let all = iyakki_shared::store_approvals::read_map(&self.data.join("store").join("approvals.json"));
        let mut was = false;
        for inst in all.keys().filter(|k| k.starts_with(&prefix)) {
            was |= self.drop_caps(inst, &[CAP]);
        }
        was
    }

    /// Take back every kept yes of `app` (both kinds). `true` when there was one.
    pub fn revoke_app(&self, app: &str) -> bool {
        let Some(inst) = self.installation(app) else { return false };
        self.drop_caps(&inst, &[CAP, ALWAYS_CAP])
    }
}
