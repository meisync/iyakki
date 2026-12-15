//! What an SDK app keeps, the person's desktop choices and the screen brightness, served over the core's socket (F-SDK-723, F-SPLIT-03,
//! D-SPLIT-10-FACETS): the `Core` facets `app_data`, `desktop` and `monitors` as the objects `CoreAppData`, `CoreDesktop` and `CoreMonitors`.
//!
//! * The acting person is the account signed in on the connection: every call names it as argument 0 and the gate of `served_login` refuses any
//!   other name (`served_auth::RULES`). The program never chooses whose data it reads.
//! * The core's own handle does the work and judges the limits (key length, 64 KB a value, 256 KB an app, plain names for the dock and wallpaper).
//! * Every change is a line of the core's audit log by names and sizes (never a value). A read is not logged.
//! * The screen calls name no account (the screen belongs to the machine): they need somebody signed in, and a change is audited with that name.

use std::sync::Arc;

use iyakki_core_api::{AppData, Core, Desktop, MonitorInfo, Monitors};
use iyakki_shared::gitkeys::AuditFn;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::served::Served;
use crate::{de, ser, Obj, Registry, Rpc};

/// One object of the core as the program holds it: the connection and the id; released when dropped.
pub(crate) struct Link {
    pub(crate) rpc: Rpc,
    pub(crate) obj: u64,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

impl Link {
    pub(crate) fn ask<T: serde::de::DeserializeOwned>(&self, iface: &str, method: &str, args: Value) -> Result<T, String> {
        self.rpc.call::<T>(iface, self.obj, method, args)
    }
}

// ---------------------------------------------------------------------------------------------------------------- app data

/// The core's app data as the object `CoreAppData`; `audit` gets a line for each change.
pub fn serve_core_app_data(core: Arc<dyn Core>, audit: AuditFn) -> Obj {
    Obj::Served(Arc::new(AppDataObj { core, audit }))
}

struct AppDataObj {
    core: Arc<dyn Core>,
    audit: AuditFn,
}

impl Served for AppDataObj {
    fn iface(&self) -> &'static str {
        "CoreAppData"
    }
    fn serve(&self, _reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let d = self.core.app_data();
        match method {
            "get" => de::<(String, String, String)>(a).and_then(|(user, app, key)| ser(&d.get(&user, &app, &key))),
            "set" => de::<(String, String, String, String)>(a).and_then(|(user, app, key, value)| {
                let r = d.set(&user, &app, &key, &value);
                (self.audit)("appdata.set", &format!("{user} {app} {key} {} bytes via the UI program: {}", value.len(), if r.is_ok() { "done" } else { "refused" }));
                ser(&r)
            }),
            "remove" => de::<(String, String, String)>(a).and_then(|(user, app, key)| {
                let r = d.remove(&user, &app, &key);
                (self.audit)("appdata.remove", &format!("{user} {app} {key} via the UI program: {}", if r.is_ok() { "done" } else { "refused" }));
                ser(&r)
            }),
            "keys" => de::<(String, String)>(a).and_then(|(user, app)| ser(&d.keys(&user, &app))),
            other => Err(format!("CoreAppData has no call {other}")),
        }
    }
}

/// `AppData` over the connection. A core that does not answer keeps nothing: a read finds nothing, a write is refused with the reason.
pub struct RemoteAppData(Link);

/// The UI's end of a served `CoreAppData`.
pub fn remote_app_data(rpc: &Rpc, obj: u64) -> Arc<RemoteAppData> {
    Arc::new(RemoteAppData(Link { rpc: rpc.clone(), obj }))
}

impl AppData for RemoteAppData {
    fn get(&self, user: &str, app: &str, key: &str) -> Option<String> {
        self.0.ask::<Option<String>>("CoreAppData", "get", json!([user, app, key])).unwrap_or(None)
    }
    fn set(&self, user: &str, app: &str, key: &str, value: &str) -> Result<(), String> {
        self.0.ask::<Result<(), String>>("CoreAppData", "set", json!([user, app, key, value]))?
    }
    fn remove(&self, user: &str, app: &str, key: &str) -> Result<(), String> {
        self.0.ask::<Result<(), String>>("CoreAppData", "remove", json!([user, app, key]))?
    }
    fn keys(&self, user: &str, app: &str) -> Vec<String> {
        self.0.ask::<Vec<String>>("CoreAppData", "keys", json!([user, app])).unwrap_or_default()
    }
}

// ---------------------------------------------------------------------------------------------------------------- desktop

/// The core's desktop choices as the object `CoreDesktop`.
pub fn serve_core_desktop(core: Arc<dyn Core>, audit: AuditFn) -> Obj {
    Obj::Served(Arc::new(DesktopObj { core, audit }))
}

struct DesktopObj {
    core: Arc<dyn Core>,
    audit: AuditFn,
}

impl DesktopObj {
    fn changed(&self, what: &str, user: &str, detail: &str, r: &Result<(), String>) -> Result<Value, String> {
        (self.audit)(what, &format!("{user} {detail} via the UI program: {}", if r.is_ok() { "done" } else { "refused" }));
        ser(r)
    }
}

impl Served for DesktopObj {
    fn iface(&self) -> &'static str {
        "CoreDesktop"
    }
    fn serve(&self, _reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let d = self.core.desktop();
        match method {
            "dock" => de::<(String,)>(a).and_then(|(user,)| ser(&d.dock(&user))),
            "set_dock" => de::<(String, Vec<String>)>(a).and_then(|(user, items)| self.changed("desktop.dock", &user, &format!("{} apps", items.len()), &d.set_dock(&user, &items))),
            "wallpaper" => de::<(String,)>(a).and_then(|(user,)| ser(&d.wallpaper(&user))),
            "set_wallpaper" => de::<(String, String)>(a).and_then(|(user, key)| self.changed("desktop.wallpaper", &user, &key, &d.set_wallpaper(&user, &key))),
            "screen_wallpaper" => de::<(String, u32)>(a).and_then(|(user, screen)| ser(&d.screen_wallpaper(&user, screen))),
            "set_screen_wallpaper" => de::<(String, u32, String)>(a).and_then(|(user, screen, key)| self.changed("desktop.wallpaper", &user, &format!("screen {screen} {key}"), &d.set_screen_wallpaper(&user, screen, &key))),
            "screen_dock" => de::<(String, u32)>(a).and_then(|(user, screen)| ser(&d.screen_dock(&user, screen))),
            "set_screen_dock" => de::<(String, u32, String)>(a).and_then(|(user, screen, position)| self.changed("desktop.dock", &user, &format!("screen {screen} {position}"), &d.set_screen_dock(&user, screen, &position))),
            other => Err(format!("CoreDesktop has no call {other}")),
        }
    }
}

/// `Desktop` over the connection. A core that does not answer has no choices of the person's and refuses a change with the reason.
pub struct RemoteDesktop(Link);

/// The UI's end of a served `CoreDesktop`.
pub fn remote_desktop(rpc: &Rpc, obj: u64) -> Arc<RemoteDesktop> {
    Arc::new(RemoteDesktop(Link { rpc: rpc.clone(), obj }))
}

impl RemoteDesktop {
    fn opt(&self, m: &str, args: Value) -> Option<String> {
        self.0.ask::<Option<String>>("CoreDesktop", m, args).unwrap_or(None)
    }
    fn change(&self, m: &str, args: Value) -> Result<(), String> {
        self.0.ask::<Result<(), String>>("CoreDesktop", m, args)?
    }
}

impl Desktop for RemoteDesktop {
    fn dock(&self, user: &str) -> Option<Vec<String>> {
        self.0.ask::<Option<Vec<String>>>("CoreDesktop", "dock", json!([user])).unwrap_or(None)
    }
    fn set_dock(&self, user: &str, items: &[String]) -> Result<(), String> {
        self.change("set_dock", json!([user, items]))
    }
    fn wallpaper(&self, user: &str) -> Option<String> {
        self.opt("wallpaper", json!([user]))
    }
    fn set_wallpaper(&self, user: &str, key: &str) -> Result<(), String> {
        self.change("set_wallpaper", json!([user, key]))
    }
    fn screen_wallpaper(&self, user: &str, screen: u32) -> Option<String> {
        self.opt("screen_wallpaper", json!([user, screen]))
    }
    fn set_screen_wallpaper(&self, user: &str, screen: u32, key: &str) -> Result<(), String> {
        self.change("set_screen_wallpaper", json!([user, screen, key]))
    }
    fn screen_dock(&self, user: &str, screen: u32) -> Option<String> {
        self.opt("screen_dock", json!([user, screen]))
    }
    fn set_screen_dock(&self, user: &str, screen: u32, position: &str) -> Result<(), String> {
        self.change("set_screen_dock", json!([user, screen, position]))
    }
}

// ---------------------------------------------------------------------------------------------------------------- monitors

/// One screen as it crosses (the brightness read, or the reason it cannot be).
#[derive(Serialize, Deserialize)]
struct WireMonitor {
    id: Option<String>,
    label: String,
    connector: String,
    percent: Option<u8>,
    reason: Option<String>,
    chosen: bool,
}

impl From<MonitorInfo> for WireMonitor {
    fn from(m: MonitorInfo) -> Self {
        let (percent, reason) = match m.percent {
            Ok(p) => (Some(p), None),
            Err(e) => (None, Some(e)),
        };
        WireMonitor { id: m.id, label: m.label, connector: m.connector, percent, reason, chosen: m.chosen }
    }
}

impl From<WireMonitor> for MonitorInfo {
    fn from(w: WireMonitor) -> Self {
        MonitorInfo { id: w.id, label: w.label, connector: w.connector, percent: match w.percent {
            Some(p) => Ok(p),
            None => Err(w.reason.unwrap_or_else(|| "the screen did not answer".into())),
        }, chosen: w.chosen }
    }
}

/// The core's screens as the object `CoreMonitors`: somebody must be signed in on the connection, and a change is audited with that name.
pub fn serve_core_monitors(core: Arc<dyn Core>, audit: AuditFn) -> Obj {
    Obj::Served(Arc::new(MonitorsObj { core, audit }))
}

struct MonitorsObj {
    core: Arc<dyn Core>,
    audit: AuditFn,
}

impl Served for MonitorsObj {
    fn iface(&self) -> &'static str {
        "CoreMonitors"
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let who = crate::served_login::bound(reg)?.unwrap_or_default();
        let m = self.core.monitors();
        match method {
            "list" => ser(&m.list().into_iter().map(WireMonitor::from).collect::<Vec<_>>()),
            // F-SDK-7498 (D-1202-9): whether this core serves the facet; a read, no audit line
            "served" => ser(&m.served()),
            "choose" => de::<(Option<String>,)>(a).and_then(|(id,)| {
                let r = m.choose(id.as_deref());
                (self.audit)("monitors.choose", &format!("{who} {} via the UI program: {}", id.as_deref().unwrap_or("none"), if r.is_ok() { "done" } else { "refused" }));
                ser(&r)
            }),
            "set_brightness" => de::<(u8,)>(a).and_then(|(p,)| {
                let r = m.set_brightness(p);
                (self.audit)("monitors.brightness", &format!("{who} {p} percent via the UI program: {}", if r.is_ok() { "done" } else { "refused" }));
                ser(&r)
            }),
            other => Err(format!("CoreMonitors has no call {other}")),
        }
    }
}

/// `Monitors` over the connection. A core that does not answer has no screens.
pub struct RemoteMonitors(Link);

/// The UI's end of a served `CoreMonitors`.
pub fn remote_monitors(rpc: &Rpc, obj: u64) -> Arc<RemoteMonitors> {
    Arc::new(RemoteMonitors(Link { rpc: rpc.clone(), obj }))
}

impl Monitors for RemoteMonitors {
    fn list(&self) -> Vec<MonitorInfo> {
        self.0.ask::<Vec<WireMonitor>>("CoreMonitors", "list", json!([])).unwrap_or_default().into_iter().map(MonitorInfo::from).collect()
    }
    fn choose(&self, id: Option<&str>) -> Result<(), String> {
        self.0.ask::<Result<(), String>>("CoreMonitors", "choose", json!([id]))?
    }
    /// F-SDK-7498: a core that does not answer the question (nobody signed in, an older core without the call, a lost link) is a core that did not serve it.
    fn served(&self) -> bool {
        self.0.ask::<bool>("CoreMonitors", "served", json!([])).unwrap_or(false)
    }
    fn set_brightness(&self, percent: u8) -> Result<u8, String> {
        self.0.ask::<Result<u8, String>>("CoreMonitors", "set_brightness", json!([percent]))?
    }
}
