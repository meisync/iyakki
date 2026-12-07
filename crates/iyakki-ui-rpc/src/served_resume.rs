//! Putting the person back after the UI program restarted (F-SHELL-65, F-LIFE-16) over the core's socket (F-SPLIT-03, D-SPLIT-10-RESUME): the
//! `SessionResume` facet of the core's own `Core` handle as the object `CoreSession`. Before this the program answered the quiet default of the trait
//! (nothing remembered, nobody to put back), so a kill of the program, or a crash, ended at the sign-in screen with every app lost even on a developer
//! machine with the switch on.
//!
//! What the core keeps stays the core's: the ticket (who, which apps, what each holds: ids and plain text, never a password or a key) is written
//! in the core's data folder under the core's rules (developer mode on AND the Settings switch on, 90 s of freshness, this boot only). The program
//! only says "this person is signed in" (`remember`, the account must be the one signed in on the connection: `served_auth::RULES`), "these apps are open"
//! and "sign-out" (`forget`), and asks at its start who to put back. The Settings switch is changed by `set_switch` and every change is an audit line
//! of the core.

use std::sync::Arc;

use iyakki_core_api::{Core, SessionResume};
use serde_json::{json, Value};

use crate::served::Served;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

// ---------------------------------------------------------------------------------------------------------------- the core's end

/// The core's session-resume facet as the root `CoreSession`; `audit` gets a line for each change of the switch.
pub fn serve_core_session(core: Arc<dyn Core>, audit: iyakki_shared::gitkeys::AuditFn) -> Obj {
    Obj::Served(Arc::new(SessionObj { core, audit }))
}

struct SessionObj {
    core: Arc<dyn Core>,
    audit: iyakki_shared::gitkeys::AuditFn,
}

impl Served for SessionObj {
    fn iface(&self) -> &'static str {
        "CoreSession"
    }
    fn serve(&self, _reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let r = self.core.session_resume();
        match method {
            "allowed" => ser(&r.allowed()),
            "switch_on" => ser(&r.switch_on()),
            "set_switch" => de::<(bool,)>(a).and_then(|(on,)| {
                let done = r.set_switch(on);
                (self.audit)("session.resume.switch", &format!("{} via the UI program: {}", if on { "on" } else { "off" }, if done.is_ok() { "done" } else { "refused" }));
                done.and_then(|()| ser(&true))
            }),
            // (user): the account must be the one signed in on this connection (served_auth::RULES)
            "remember" => de::<(String,)>(a).and_then(|(user,)| {
                r.remember(&user);
                ser(&true)
            }),
            "who" => ser(&r.who()),
            "forget" => {
                r.forget();
                ser(&true)
            }
            "remember_apps" => de::<(Vec<String>,)>(a).and_then(|(apps,)| {
                r.remember_apps(&apps);
                ser(&true)
            }),
            "apps" => ser(&r.apps()),
            "remember_items" => de::<(Vec<(String, String)>,)>(a).and_then(|(items,)| {
                r.remember_items(&items);
                ser(&true)
            }),
            "items" => ser(&r.items()),
            // (user, ...): a connector or web session keeps its own person's apps (F-SDK-9943); the account is held to the one signed in on the connection (served_auth::RULES)
            "remember_apps_for" => de::<(String, Vec<String>)>(a).and_then(|(user, apps)| {
                r.remember_apps_for(&user, &apps);
                ser(&true)
            }),
            "remember_items_for" => de::<(String, Vec<(String, String)>)>(a).and_then(|(user, items)| {
                r.remember_items_for(&user, &items);
                ser(&true)
            }),
            "take_unexpected_end" => ser(&r.take_unexpected_end()),
            // (user): a person of a live restart's hand-over list, put back without a password; every call, done or refused, is an audit line of the core (F-SDK-9100)
            "switch_to" => de::<(String,)>(a).and_then(|(user,)| {
                let done = r.switch_to(&user);
                (self.audit)("session.resume.switch_to", &format!("{user} via the UI program: {}", if done.is_ok() { "done" } else { "refused" }));
                done.and_then(|()| ser(&true))
            }),
            // (user): the same list, the ticket by account: nothing moves, so a second screen of another person never takes the first one's ticket (F-SDK-9100); audited like `switch_to`
            "ticket_for" => de::<(String,)>(a).and_then(|(user,)| {
                let done = r.ticket_for(&user);
                (self.audit)("session.resume.ticket_for", &format!("{user} via the UI program: {}", if done.is_ok() { "done" } else { "refused" }));
                done.and_then(|()| ser(&true))
            }),
            other => Err(format!("CoreSession has no call {other}")),
        }
    }
}

pub(crate) fn serve_session_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_session" => crate::served::ServedParts::need(&root.parts.core, "core handle").and_then(|c| ser(&reg.add(serve_core_session(c, root.audit.clone())))),
        _ => return None,
    })
}

// ---------------------------------------------------------------------------------------------------------------- the UI's end

/// `SessionResume` over the connection. A core that does not answer remembers nobody and puts nobody back (the quiet defaults of the trait).
pub struct RemoteSessionResume {
    rpc: Rpc,
    obj: u64,
}

impl Drop for RemoteSessionResume {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

/// The UI's end of a served `CoreSession` (`obj` from `ServicesHandle::core_session`).
pub fn remote_session_resume(rpc: &Rpc, obj: u64) -> Arc<RemoteSessionResume> {
    Arc::new(RemoteSessionResume { rpc: rpc.clone(), obj })
}

impl RemoteSessionResume {
    /// Ask the core for its session-resume object; `None` when it does not serve one.
    pub fn connect(rpc: &Rpc) -> Option<Arc<RemoteSessionResume>> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_session", json!([])).ok()?;
        Some(remote_session_resume(rpc, obj))
    }

    fn ask<T: serde::de::DeserializeOwned>(&self, method: &str, args: Value) -> Result<T, String> {
        self.rpc.call::<T>("CoreSession", self.obj, method, args)
    }
}

impl SessionResume for RemoteSessionResume {
    fn allowed(&self) -> bool {
        self.ask::<bool>("allowed", json!([])).unwrap_or(false)
    }
    fn switch_on(&self) -> bool {
        self.ask::<bool>("switch_on", json!([])).unwrap_or(false)
    }
    fn set_switch(&self, on: bool) -> Result<(), String> {
        self.ask::<bool>("set_switch", json!([on])).map(|_| ())
    }
    fn remember(&self, user: &str) {
        let _ = self.ask::<bool>("remember", json!([user]));
    }
    fn who(&self) -> Option<String> {
        self.ask::<Option<String>>("who", json!([])).unwrap_or(None)
    }
    fn forget(&self) {
        let _ = self.ask::<bool>("forget", json!([]));
    }
    fn remember_apps(&self, apps: &[String]) {
        let _ = self.ask::<bool>("remember_apps", json!([apps]));
    }
    fn apps(&self) -> Vec<String> {
        self.ask::<Vec<String>>("apps", json!([])).unwrap_or_default()
    }
    fn remember_items(&self, items: &[(String, String)]) {
        let _ = self.ask::<bool>("remember_items", json!([items]));
    }
    fn items(&self) -> Vec<(String, String)> {
        self.ask::<Vec<(String, String)>>("items", json!([])).unwrap_or_default()
    }
    fn remember_apps_for(&self, user: &str, apps: &[String]) {
        let _ = self.ask::<bool>("remember_apps_for", json!([user, apps]));
    }
    fn remember_items_for(&self, user: &str, items: &[(String, String)]) {
        let _ = self.ask::<bool>("remember_items_for", json!([user, items]));
    }
    fn take_unexpected_end(&self) -> bool {
        self.ask::<bool>("take_unexpected_end", json!([])).unwrap_or(false)
    }
    fn switch_to(&self, user: &str) -> Result<(), String> {
        self.ask::<bool>("switch_to", json!([user])).map(|_| ())
    }
    fn ticket_for(&self, user: &str) -> Result<(), String> {
        self.ask::<bool>("ticket_for", json!([user])).map(|_| ())
    }
}
