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
