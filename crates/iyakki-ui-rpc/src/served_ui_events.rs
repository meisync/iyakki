//! What apps may do when an event arrives and the events delivered to them, over the core's socket (F-SDK-723, F-SPLIT-03, D-SPLIT-10-FACETS):
//! the `Core` facets `app_actions` and `app_events` as the objects `CoreAppActions` and `CoreAppEvents`.
//!
//! * Who: argument 0 is the account, held to the one signed in on the connection (`served_auth::RULES`). An app of another person is unreachable.
//! * Rights that a call could only claim are the core's reading: `set_permission` and `permissions_changed` carry no `by` on the wire (the core
//!   writes `person` for the signed-in account's own apps, `administrator` when an administrator acts on another person's app, and refuses anybody
//!   else), and `emit` reports only for the signed-in account (`None`, everybody, is refused).
//! * `request_tool` only asks (the core puts it in the person's waiting list); nothing runs. Every change is a line of the core's audit log by names
//!   and numbers (never an argument, a payload or a note).
//! * `CoreAppTools` (F-SDK-2480, D-APPTOOLS-01): the program tells the core which chat tools its open SDK apps offer, polls for the calls the assistant made
//!   and answers them. Argument 0 is the account, held to the one signed in, so a program only ever serves and answers for the person who is signed in. The
//!   core merges the list into the assistant's, asks on its own card and audits; a call's arguments and an answer never reach the log.
//! * Intentionally quiet in the program (core-internal: the program has no business with them): `AppEvents::listeners`, `wanted`, `set_flag`,
//!   `fire_wakes`, `has_wakes`, `audit` and `AppActions::audit` (they list every person's apps).

use std::sync::{Arc, Mutex};

use iyakki_core_api::appactions::{AppActions, PendingAction};
use iyakki_core_api::apptools::{AppTools, ProgramTool, ToolCall};
use iyakki_core_api::appevents::{AppEvent, AppEvents, EventInfo, Payload, RegInfo};
use iyakki_core_api::Core;
use iyakki_shared::gitkeys::AuditFn;
use serde_json::{json, Value};

use crate::served::Served;
use crate::served_ui_state::Link;
use crate::{de, ser, Obj, Registry, Rpc};

fn word(r: &Result<impl Sized, String>) -> &'static str {
    if r.is_ok() { "done" } else { "refused" }
}

// ---------------------------------------------------------------------------------------------------------------- actions, the core's end

/// The core's app actions as the object `CoreAppActions`.
pub fn serve_core_app_actions(core: Arc<dyn Core>, audit: AuditFn) -> Obj {
    Obj::Served(Arc::new(ActionsObj { core, audit }))
}

struct ActionsObj {
    core: Arc<dyn Core>,
    audit: AuditFn,
}

impl Served for ActionsObj {
    fn iface(&self) -> &'static str {
        "CoreAppActions"
    }
    fn serve(&self, _reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let t = self.core.app_actions();
        match method {
            "notify" => de::<(String, String, String)>(a).and_then(|(user, app, text)| {
                let r = t.notify(&user, &app, &text);
                (self.audit)("appactions.notify", &format!("{user} {app} {} characters via the UI program: {}", text.chars().count(), word(&r)));
                ser(&r)
            }),
            "start_flow" => de::<(String, String, String)>(a).and_then(|(user, app, name)| {
                let r = t.start_flow(&user, &app, &name);
                (self.audit)("appactions.start_flow", &format!("{user} {app} {name} via the UI program: {}", word(&r)));
                ser(&r)
            }),
            "request_tool" => de::<(String, String, String, String)>(a).and_then(|(user, app, tool, args)| {
                let r = t.request_tool(&user, &app, &tool, &args);
                (self.audit)("appactions.request_tool", &format!("{user} {app} {tool} via the UI program: {}", word(&r)));
                ser(&r)
            }),
            "pending" => de::<(String,)>(a).and_then(|(user,)| ser(&t.pending(&user))),
            "take" => de::<(String, String)>(a).and_then(|(user, id)| {
                let r = t.take(&user, &id);
                (self.audit)("appactions.take", &format!("{user} {id} via the UI program: {}", if r.is_some() { "done" } else { "nothing waiting" }));
                ser(&r)
            }),
            other => Err(format!("CoreAppActions has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- actions, the UI's end

/// `AppActions` over the connection. A core that does not answer lets apps do nothing (the trait's own sentence).
pub struct RemoteAppActions(Link);

/// The UI's end of a served `CoreAppActions`.
pub fn remote_app_actions(rpc: &Rpc, obj: u64) -> Arc<RemoteAppActions> {
    Arc::new(RemoteAppActions(Link { rpc: rpc.clone(), obj }))
}

impl RemoteAppActions {
    fn ask<T: serde::de::DeserializeOwned>(&self, m: &str, args: Value) -> Result<T, String> {
        self.0.ask::<Result<T, String>>("CoreAppActions", m, args)?
    }
}

impl AppActions for RemoteAppActions {
    fn notify(&self, user: &str, app: &str, text: &str) -> Result<(), String> {
        self.ask("notify", json!([user, app, text]))
    }
    fn start_flow(&self, user: &str, app: &str, name: &str) -> Result<String, String> {
        self.ask("start_flow", json!([user, app, name]))
    }
    fn request_tool(&self, user: &str, app: &str, tool: &str, args: &str) -> Result<String, String> {
        self.ask("request_tool", json!([user, app, tool, args]))
    }
    fn pending(&self, user: &str) -> Vec<PendingAction> {
        self.0.ask::<Vec<PendingAction>>("CoreAppActions", "pending", json!([user])).unwrap_or_default()
    }
    fn take(&self, user: &str, id: &str) -> Option<PendingAction> {
        self.0.ask::<Option<PendingAction>>("CoreAppActions", "take", json!([user, id])).unwrap_or(None)
    }
}

// ---------------------------------------------------------------------------------------------------------------- events, the core's end

/// The core's app events as the object `CoreAppEvents`.
pub fn serve_core_app_events(core: Arc<dyn Core>, audit: AuditFn) -> Obj {
    Obj::Served(Arc::new(EventsObj { core, audit }))
}

struct EventsObj {
    core: Arc<dyn Core>,
    audit: AuditFn,
}

impl EventsObj {
    fn said<T: serde::Serialize>(&self, what: &str, detail: String, r: Result<T, String>) -> Result<Value, String> {
        (self.audit)(what, &format!("{detail} via the UI program: {}", word(&r)));
        ser(&r)
    }
}

impl Served for EventsObj {
    fn iface(&self) -> &'static str {
        "CoreAppEvents"
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let t = self.core.app_events();
        match method {
            "catalogue" => ser(&t.catalogue()),
            "list" => de::<(String, String)>(a).and_then(|(user, app)| ser(&t.list(&user, &app))),
            "apps" => de::<(String,)>(a).and_then(|(user,)| ser(&t.apps(&user))),
            "register" => de::<(String, String, String, String)>(a).and_then(|(user, app, event, filter)| self.said("appevents.register", format!("{user} {app} {event}"), t.register(&user, &app, &event, &filter))),
            "unregister" => de::<(String, String, String, String)>(a).and_then(|(user, app, event, filter)| self.said("appevents.unregister", format!("{user} {app} {event}"), t.unregister(&user, &app, &event, &filter))),
            "set_enabled" => de::<(String, String, String, String, bool)>(a).and_then(|(user, app, event, filter, on)| self.said("appevents.set_enabled", format!("{user} {app} {event} {}", if on { "on" } else { "off" }), t.set_enabled(&user, &app, &event, &filter, on))),
            "start" => de::<(String, String)>(a).and_then(|(user, app)| ser(&t.start(&user, &app))),
            "stop" => de::<(String, String)>(a).and_then(|(user, app)| {
                t.stop(&user, &app);
                ser(&true)
            }),
            "poll" => de::<(String, String, usize)>(a).and_then(|(user, app, max)| ser(&t.poll(&user, &app, max))),
            "replay" => de::<(String, String, u64)>(a).and_then(|(user, app, after)| ser(&t.replay(&user, &app, after))),
            "requeue" => de::<(String, String, u64)>(a).and_then(|(user, app, after)| self.said("appevents.requeue", format!("{user} {app} after {after}"), t.requeue(&user, &app, after))),
            // (user, app, granted, revoked, restart): `by` is the core's reading, never the program's word
            "permissions_changed" => de::<(String, String, Vec<String>, Vec<String>, bool)>(a).and_then(|(owner, app, granted, revoked, restart)| {
                let me = crate::served_login::bound(reg)?.unwrap_or_else(|| owner.clone());
                let by = if me == owner {
                    "person"
                } else if reg.admin_of(&me)? {
                    "administrator"
                } else {
                    return Err(format!("{}: {me} may not change the permissions of {owner}", crate::served::NOT_SERVED));
                };
                self.said("appevents.permissions_changed", format!("{me} for {owner} {app} by {by}"), t.permissions_changed(&owner, &app, &granted, &revoked, by, restart))
            }),
            "set_permission" => de::<(String, String, String, bool)>(a).and_then(|(user, app, scope, allow)| self.said("appevents.set_permission", format!("{user} {app} {scope} {}", if allow { "allow" } else { "take away" }), t.set_permission(&user, &app, &scope, allow, "person"))),
            "permissions" => de::<(String, String)>(a).and_then(|(user, app)| ser(&t.permissions(&user, &app))),
            "known_apps" => de::<(String,)>(a).and_then(|(user,)| ser(&t.known_apps(&user))),
            "publish" => de::<(String, String, String, Payload)>(a).and_then(|(user, app, name, payload)| self.said("appevents.publish", format!("{user} {app} {name}"), t.publish(&user, &app, &name, payload))),
            // (name, user, payload): a report is only about the signed-in account; "everybody" is the core's own to say
            "emit" => de::<(String, Option<String>, Payload)>(a).and_then(|(name, user, payload)| {
                let me = crate::served_login::bound(reg)?;
                let user = match (user, me) {
                    (Some(u), Some(m)) if u == m => u,
                    (Some(u), None) => u,
                    (Some(u), Some(m)) => return Err(format!("{}: {m} is signed in on this connection and may not report for {u}", crate::served::NOT_SERVED)),
                    (None, _) => return Err(format!("{}: a report for everybody is the core's own", crate::served::NOT_SERVED)),
                };
                self.said("appevents.emit", format!("{user} {name}"), t.emit(&name, Some(&user), payload))
            }),
            "wake_at" => de::<(String, String, u64, String)>(a).and_then(|(user, app, at_ms, tag)| self.said("appevents.wake_at", format!("{user} {app} {tag}"), t.wake_at(&user, &app, at_ms, &tag))),
            "wake_cancel" => de::<(String, String, String)>(a).and_then(|(user, app, tag)| {
                let r = t.wake_cancel(&user, &app, &tag);
                (self.audit)("appevents.wake_cancel", &format!("{user} {app} {tag} via the UI program: {}", if r { "done" } else { "none waiting" }));
                ser(&r)
            }),
            "wakes" => de::<(String, String)>(a).and_then(|(user, app)| ser(&t.wakes(&user, &app))),
            other => Err(format!("CoreAppEvents has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- events, the UI's end

/// `AppEvents` over the connection. A core that does not answer delivers nothing and refuses a registration with the trait's own sentence.
pub struct RemoteAppEvents(Link);

/// The UI's end of a served `CoreAppEvents`.
pub fn remote_app_events(rpc: &Rpc, obj: u64) -> Arc<RemoteAppEvents> {
    Arc::new(RemoteAppEvents(Link { rpc: rpc.clone(), obj }))
}

impl RemoteAppEvents {
    fn ask<T: serde::de::DeserializeOwned>(&self, m: &str, args: Value) -> Result<T, String> {
        self.0.ask::<Result<T, String>>("CoreAppEvents", m, args)?
    }
    fn quiet<T: serde::de::DeserializeOwned + Default>(&self, m: &str, args: Value) -> T {
        self.0.ask::<T>("CoreAppEvents", m, args).unwrap_or_default()
    }
}

impl AppEvents for RemoteAppEvents {
    fn catalogue(&self) -> Vec<EventInfo> {
        self.quiet("catalogue", json!([]))
    }
    fn list(&self, user: &str, app: &str) -> Vec<RegInfo> {
        self.quiet("list", json!([user, app]))
    }
    fn apps(&self, user: &str) -> Vec<(String, Vec<RegInfo>)> {
        self.quiet("apps", json!([user]))
    }
    fn register(&self, user: &str, app: &str, event: &str, filter: &str) -> Result<(), String> {
        self.ask("register", json!([user, app, event, filter]))
    }
    fn unregister(&self, user: &str, app: &str, event: &str, filter: &str) -> Result<(), String> {
        self.ask("unregister", json!([user, app, event, filter]))
    }
    fn set_enabled(&self, user: &str, app: &str, event: &str, filter: &str, on: bool) -> Result<(), String> {
        self.ask("set_enabled", json!([user, app, event, filter, on]))
    }
    fn start(&self, user: &str, app: &str) -> Vec<AppEvent> {
        self.quiet("start", json!([user, app]))
    }
    fn stop(&self, user: &str, app: &str) {
        let _ = self.0.ask::<bool>("CoreAppEvents", "stop", json!([user, app]));
    }
    fn poll(&self, user: &str, app: &str, max: usize) -> Vec<AppEvent> {
        self.quiet("poll", json!([user, app, max]))
    }
    fn replay(&self, user: &str, app: &str, after_seq: u64) -> Vec<AppEvent> {
        self.quiet("replay", json!([user, app, after_seq]))
    }
    fn requeue(&self, user: &str, app: &str, after_seq: u64) -> Result<usize, String> {
        self.ask("requeue", json!([user, app, after_seq]))
    }
    fn permissions_changed(&self, user: &str, app: &str, granted: &[String], revoked: &[String], _by: &str, restart: bool) -> Result<usize, String> {
        self.ask("permissions_changed", json!([user, app, granted, revoked, restart]))
    }
    fn set_permission(&self, user: &str, app: &str, scope: &str, allow: bool, _by: &str) -> Result<usize, String> {
        self.ask("set_permission", json!([user, app, scope, allow]))
    }
    fn permissions(&self, user: &str, app: &str) -> (Vec<String>, Option<String>) {
        self.0.ask::<(Vec<String>, Option<String>)>("CoreAppEvents", "permissions", json!([user, app])).unwrap_or_default()
    }
    fn known_apps(&self, user: &str) -> Vec<String> {
        self.quiet("known_apps", json!([user]))
    }
    fn publish(&self, user: &str, app: &str, name: &str, payload: Payload) -> Result<usize, String> {
        self.ask("publish", json!([user, app, name, payload]))
    }
    fn emit(&self, name: &str, user: Option<&str>, payload: Payload) -> Result<usize, String> {
        self.ask("emit", json!([name, user, payload]))
    }
    fn wake_at(&self, user: &str, app: &str, at_ms: u64, tag: &str) -> Result<(), String> {
        self.ask("wake_at", json!([user, app, at_ms, tag]))
    }
    fn wake_cancel(&self, user: &str, app: &str, tag: &str) -> bool {
        self.0.ask::<bool>("CoreAppEvents", "wake_cancel", json!([user, app, tag])).unwrap_or(false)
    }
    fn wakes(&self, user: &str, app: &str) -> Vec<(u64, String)> {
        self.quiet("wakes", json!([user, app]))
    }
}

// ---------------------------------------------------------------------------------------------------------------- app tools, the core's end

/// The core's tools-of-open-apps facet as the object `CoreAppTools`.
pub fn serve_core_app_tools(core: Arc<dyn Core>, audit: AuditFn) -> Obj {
    Obj::Served(Arc::new(ToolsObj { core, audit, told: Mutex::new(std::collections::HashMap::new()) }))
}

struct ToolsObj {
    core: Arc<dyn Core>,
    audit: AuditFn,
    /// F-PERF-06: for each person, what the last audited publish said. The program publishes every few seconds; the same list again is not audited again (an audit line is a
    /// hash-chained disk append, a write on an idle machine). To remove: this field and the `told` lines in `publish`.
    told: Mutex<std::collections::HashMap<String, String>>,
}

impl Served for ToolsObj {
    fn iface(&self) -> &'static str {
        "CoreAppTools"
    }
    fn serve(&self, _reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let t = self.core.app_tools();
        match method {
            "publish" => de::<(String, Vec<ProgramTool>)>(a).and_then(|(user, tools)| {
                let r = t.publish(&user, &tools);
                let said = match &r {
                    Ok(n) if *n == tools.len() => format!("{n} tools"),
                    Ok(n) => {
                        let left = iyakki_core_api::apptools::select(&tools).dropped;
                        format!("{n} of {} tools taken, the rest do not fit (left out: {})", tools.len(), iyakki_core_api::apptools::words(&left))
                    }
                    Err(_) => "refused".to_string(),
                };
                let sig = format!("{said}|{}", serde_json::to_string(&tools).unwrap_or_default());
                let same = self.told.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(user.clone(), sig.clone()).is_some_and(|old| old == sig);
                if !same {
                    (self.audit)("apptools.publish", &format!("{user} {said} via the UI program"));
                }
                ser(&r)
            }),
            "next_call" => de::<(String,)>(a).and_then(|(user,)| ser(&t.next_call(&user))),
            "answer" => de::<(String, String, Result<String, String>)>(a).and_then(|(user, id, result)| {
                let r = t.answer(&user, &id, result);
                (self.audit)("apptools.answer", &format!("{user} {id} via the UI program: {}", word(&r)));
                ser(&r)
            }),
            other => Err(format!("CoreAppTools has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- app tools, the UI's end

/// `AppTools` over the connection. A core that does not answer takes no tools and hands out no calls.
pub struct RemoteAppTools(Link);

/// The UI's end of a served `CoreAppTools`.
pub fn remote_app_tools(rpc: &Rpc, obj: u64) -> Arc<RemoteAppTools> {
    Arc::new(RemoteAppTools(Link { rpc: rpc.clone(), obj }))
}

impl AppTools for RemoteAppTools {
    fn publish(&self, user: &str, tools: &[ProgramTool]) -> Result<usize, String> {
        self.0.ask::<Result<usize, String>>("CoreAppTools", "publish", json!([user, tools]))?
    }
    fn next_call(&self, user: &str) -> Option<ToolCall> {
        self.0.ask::<Option<ToolCall>>("CoreAppTools", "next_call", json!([user])).unwrap_or(None)
    }
    fn answer(&self, user: &str, id: &str, result: Result<String, String>) -> Result<(), String> {
        self.0.ask::<Result<(), String>>("CoreAppTools", "answer", json!([user, id, result]))?
    }
}

// ---------------------------------------------------------------------------------------------------------------- open address (F-SDK-3904)

/// The core's open-address facet as the object `CoreOpenAddress`: argument 0 is the account, held to the one signed in on the connection. The core
/// keeps the audit (app and host only), so the served layer adds no line of its own.
pub fn serve_core_open_address(core: Arc<dyn Core>) -> Obj {
    Obj::Served(Arc::new(OpenAddressObj { core }))
}

struct OpenAddressObj {
    core: Arc<dyn Core>,
}

impl Served for OpenAddressObj {
    fn iface(&self) -> &'static str {
        "CoreOpenAddress"
    }
    fn serve(&self, _reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let t = self.core.open_address();
        match method {
            "ask" => de::<(String, String, String)>(a).and_then(|(user, app, address)| ser(&t.ask(&user, &app, &address))),
            "answer" => de::<(String, String, bool)>(a).and_then(|(user, id, allow)| ser(&t.answer(&user, &id, allow))),
            other => Err(format!("CoreOpenAddress has no call {other}")),
        }
    }
}

/// `OpenAddress` over the connection. A core that does not answer opens nothing (the trait's own sentence).
pub struct RemoteOpenAddress(Link);

/// The UI's end of a served `CoreOpenAddress`.
pub fn remote_open_address(rpc: &Rpc, obj: u64) -> Arc<RemoteOpenAddress> {
    Arc::new(RemoteOpenAddress(Link { rpc: rpc.clone(), obj }))
}

impl iyakki_core_api::openaddr::OpenAddress for RemoteOpenAddress {
    fn ask(&self, user: &str, app: &str, address: &str) -> Result<iyakki_core_api::openaddr::AddressCard, String> {
        self.0.ask::<Result<iyakki_core_api::openaddr::AddressCard, String>>("CoreOpenAddress", "ask", json!([user, app, address]))?
    }
    fn answer(&self, user: &str, id: &str, allow: bool) -> Result<Option<String>, String> {
        self.0.ask::<Result<Option<String>, String>>("CoreOpenAddress", "answer", json!([user, id, allow]))?
    }
}
