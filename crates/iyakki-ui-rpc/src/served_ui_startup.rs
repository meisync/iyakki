//! The start-up state of the machine's services, served to the UI program (in the split the sign-in strip read the program's own, empty
//! registry and said "Starting 0 of 6 ready" for ever): the `Core` facet `startup` as the object `CoreStartup`.
//!
//! * `rows` is READ only and has no sign-in rule: the sign-in screen needs it before anybody is signed in. What it carries is what the registry
//!   holds (a step text, or the reason of a failure); the program's own screens still show reasons to administrators only (`Summary::lines`).
//! * The program mirrors the rows into its own registry (`iyakki_shared::startup::spawn_mirror`), so every reader of that registry is unchanged.

use std::sync::Arc;

use iyakki_core_api::{Core, StartupFacts, StartupRow};
use serde_json::{json, Value};

use crate::served::Served;
use crate::served_ui_state::Link;
use crate::{ser, Obj, Registry, Rpc};

/// The core's start-up rows as the object `CoreStartup`.
pub fn serve_core_startup(core: Arc<dyn Core>) -> Obj {
    Obj::Served(Arc::new(StartupObj { core }))
}

struct StartupObj {
    core: Arc<dyn Core>,
}

impl Served for StartupObj {
    fn iface(&self) -> &'static str {
        "CoreStartup"
    }
    fn serve(&self, _reg: &Registry<'_>, method: &str, _a: Value) -> Result<Value, String> {
        match method {
            "rows" => ser(&self.core.startup().rows()),
            other => Err(format!("CoreStartup has no call {other}")),
        }
    }
}

/// The start-up facts of a program that may connect while the core is still starting: the core's object is looked for when the rows are first asked and again
/// after every empty answer, so one early connection does not leave the program blind for good (cold start of a computer, 2026-12-01).
pub struct LazyStartup {
    rpc: Rpc,
    inner: std::sync::Mutex<Option<Arc<RemoteStartup>>>,
}

impl LazyStartup {
    pub fn new(rpc: &Rpc) -> Arc<LazyStartup> {
        Arc::new(LazyStartup { rpc: rpc.clone(), inner: std::sync::Mutex::new(None) })
    }
}

impl StartupFacts for LazyStartup {
    fn rows(&self) -> Vec<StartupRow> {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.is_none() {
            if let Ok(obj) = self.rpc.call::<u64>("ServicesHandle", 0, "core_startup", json!([])) {
                *g = Some(remote_startup(&self.rpc, obj));
            }
        }
        let rows = g.as_ref().map(|s| s.rows()).unwrap_or_default();
        if rows.is_empty() {
            *g = None;
        }
        rows
    }
}

/// `StartupFacts` over the connection. A core that does not answer says nothing (no rows): the mirror then keeps the last state.
pub struct RemoteStartup(Link);

/// The UI's end of a served `CoreStartup`.
pub fn remote_startup(rpc: &Rpc, obj: u64) -> Arc<RemoteStartup> {
    Arc::new(RemoteStartup(Link { rpc: rpc.clone(), obj }))
}

impl StartupFacts for RemoteStartup {
    fn rows(&self) -> Vec<StartupRow> {
        self.0.ask::<Vec<StartupRow>>("CoreStartup", "rows", json!([])).unwrap_or_default()
    }
}
