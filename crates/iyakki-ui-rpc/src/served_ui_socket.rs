//! The switch of the UI socket itself, served over that socket (F-SDK-723, D-SPLIT-FACET-UISOCKET, owner decision 2026-11-29: option 1): the `Core`
//! facet `ui_socket` as the object `CoreUiSocket`.
//!
//! * `enabled` and `status` are READ. The Developer mode page of the program shows the core's own answer, so it tells the truth instead of a made-up
//!   "off". `enabled` is for any signed-in person (harmless); `status` names the scopes and the account of the program, so it is for administrators.
//! * `set_enabled` is never carried out from here. Switching the socket off cuts the program from the core, so it is refused in words ("switch it
//!   on the machine itself, or with a chat tool"), whoever asks and whatever the call carries, and every refusal is a line of the audit log
//!   (`uisocket.switch`). The way to change it stays the machine's own seat and the chat tool `ui_socket_set` of the core's own assistant (a hard ask).
//! * The program never says who it is: the person is the account signed in on the connection (`served_login`).

use std::sync::Arc;

use iyakki_core_api::{Core, UiSocket};
use iyakki_shared::gitkeys::AuditFn;
use serde_json::{json, Value};

use crate::served::{Served, NOT_SERVED};
use crate::served_ui_state::Link;
use crate::{ser, Obj, Registry, Rpc};

/// The words of the refusal (the page shows them, a test looks for them).
pub const SWITCH_REFUSED: &str = "the UI socket is not switched from the program that uses it, it would cut the screen off from the core: switch it on the machine itself, or with a chat tool (ui_socket_set in the core's own assistant)";

/// The core's UI socket switch as the object `CoreUiSocket`; `audit` gets a line for each switch that was asked for.
pub fn serve_core_ui_socket(core: Arc<dyn Core>, audit: AuditFn) -> Obj {
    Obj::Served(Arc::new(UiSocketObj { core, audit }))
}

struct UiSocketObj {
    core: Arc<dyn Core>,
    audit: AuditFn,
}

impl Served for UiSocketObj {
    fn iface(&self) -> &'static str {
        "CoreUiSocket"
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let who = crate::served_login::bound(reg);
        let s = self.core.ui_socket();
        match method {
            "enabled" => {
                who?;
                ser(&s.enabled())
            }
            "status" => {
                if let Some(w) = who? {
                    if !reg.admin_of(&w)? {
                        return Err(format!("{NOT_SERVED}: only an administrator reads the scopes and the account of the UI program"));
                    }
                }
                ser(&s.status())
            }
            "set_enabled" => {
                // whatever the call carries (a made-up name, scopes): only the person signed in on the connection is named, and nothing is changed
                let on = a.get(0).and_then(Value::as_bool);
                let by = match &who {
                    Ok(Some(w)) => w.clone(),
                    _ => "nobody".to_string(),
                };
                let ask = match on {
                    Some(true) => "switch it on",
                    Some(false) => "switch it off",
                    None => "change it",
                };
                (self.audit)("uisocket.switch", &format!("{by} asked to {ask} via the UI program: refused"));
                who?;
                Err(format!("{NOT_SERVED}: {SWITCH_REFUSED}"))
            }
            other => Err(format!("CoreUiSocket has no call {other}")),
        }
    }
}

/// `UiSocket` over the connection. A core that does not answer says the quiet thing the trait's default says (off, nothing to switch).
pub struct RemoteUiSocket(Link);

/// The UI's end of a served `CoreUiSocket`.
pub fn remote_ui_socket(rpc: &Rpc, obj: u64) -> Arc<RemoteUiSocket> {
    Arc::new(RemoteUiSocket(Link { rpc: rpc.clone(), obj }))
}

impl UiSocket for RemoteUiSocket {
    fn status(&self) -> String {
        self.0.ask::<String>("CoreUiSocket", "status", json!([])).unwrap_or_else(|e| format!("The UI socket status is not shown to this account ({}).", e.trim()))
    }
    fn enabled(&self) -> bool {
        self.0.ask::<bool>("CoreUiSocket", "enabled", json!([])).unwrap_or(false)
    }
    fn set_enabled(&self, on: bool) -> Result<String, String> {
        // the core refuses and writes the line; its words come back as they are
        match self.0.ask::<String>("CoreUiSocket", "set_enabled", json!([on])) {
            Ok(s) => Ok(s),
            Err(e) => Err(e.trim_start_matches(NOT_SERVED).trim_start_matches(':').trim().to_string()),
        }
    }
    /// The program talks over this very socket: it cannot cut itself off.
    fn switchable_here(&self) -> bool {
        false
    }
}
