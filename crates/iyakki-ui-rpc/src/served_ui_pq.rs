//! The post-quantum status and switch over the core's socket (F-PQ-03, D-PQ-4): the `Core` facet `pq_security` as the object `CorePqSecurity`.
//!
//! * Who: argument 0 is the account, held to the one signed in on the connection (`served_auth::RULES`). Anybody signed in may read the status (endpoint
//!   names, on/off, counters and group names: nothing secret); the switch is for administrators and the core checks that itself and audits it by endpoint
//!   name, so this layer adds no audit line.
//! * To remove: delete this file, the line in `served_ui.rs` and `lib.rs`, and `Core::pq_security`.

use std::sync::Arc;

use iyakki_core_api::pqsec::{PqEndpoint, PqSecurity};
use iyakki_core_api::Core;
use serde_json::{json, Value};

use crate::served::Served;
use crate::served_ui_state::Link;
use crate::{de, ser, Obj, Registry, Rpc};

/// The core's post-quantum facet as the object `CorePqSecurity`.
pub fn serve_core_pq_security(core: Arc<dyn Core>) -> Obj {
    Obj::Served(Arc::new(PqObj { core }))
}

struct PqObj {
    core: Arc<dyn Core>,
}

impl Served for PqObj {
    fn iface(&self) -> &'static str {
        "CorePqSecurity"
    }
    fn serve(&self, _reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let t = self.core.pq_security();
        match method {
            "status" => de::<(String,)>(a).and_then(|(user,)| ser(&t.status(&user))),
            "set" => de::<(String, String, bool)>(a).and_then(|(user, endpoint, on)| ser(&t.set(&user, &endpoint, on))),
            other => Err(format!("CorePqSecurity has no call {other}")),
        }
    }
}

/// `PqSecurity` over the connection. A core that does not answer reports nothing (the trait's own sentence).
pub struct RemotePqSecurity(Link);

/// The UI's end of a served `CorePqSecurity`.
pub fn remote_pq_security(rpc: &Rpc, obj: u64) -> Arc<RemotePqSecurity> {
    Arc::new(RemotePqSecurity(Link { rpc: rpc.clone(), obj }))
}

impl PqSecurity for RemotePqSecurity {
    fn status(&self, user: &str) -> Result<Vec<PqEndpoint>, String> {
        self.0.ask::<Result<Vec<PqEndpoint>, String>>("CorePqSecurity", "status", json!([user]))?
    }
    fn set(&self, user: &str, endpoint: &str, on: bool) -> Result<(), String> {
        self.0.ask::<Result<(), String>>("CorePqSecurity", "set", json!([user, endpoint, on]))?
    }
}
