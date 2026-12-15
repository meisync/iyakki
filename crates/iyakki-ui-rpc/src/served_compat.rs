//! The compatibility report of Doctor with the list of peers, for administrators in the UI program (F-SDK-722, D-SPLIT-10-COMPAT).
//!
//! The list of peers (the paired computers and the versions they speak) is read from the core's own keys and clock, so only the core can build it.
//! One versioned call, `DevModeFacet.compat_lines_admin_v1`, carries no argument at all: the core takes the account signed in on the connection
//! (`served_login`), refuses the call unless that account may manage the settings, asks its engine for the report WITH peers, and writes one audit
//! line (`devmode.ui.compat_lines`, the person, done or the reason). What the program says about who it is, or about being an administrator, is never
//! read. The older call `compat_lines` stays the report without peers.
//!
//! The UI's end ([`ask_with_peers`]) asks for the peers only when the program believes the person is an administrator. A refusal falls back to the
//! report without peers (the person is not one: nothing is missing). Any other failure (an older core without the call, a closed socket) also falls
//! back, and the report then says in one line that the peers could not be read ([`peers_missing_line`]), so an administrator is never left to think
//! there are none.

use std::path::Path;
use std::sync::Arc;

use iyakki_agent_api::DevModeFacet;
use serde_json::{json, Value};

use crate::served::NOT_SERVED;
use crate::{ser, Registry, Rpc};

/// The versioned wire name; a core that changes the answer adds `_v2` and keeps this one.
pub const CALL: &str = "compat_lines_admin_v1";

/// The text of a refusal, which the UI's end tells from a failure.
const REFUSED: &str = "only administrators may list the peers";

/// What an administrator reads when the core could not give the list of peers.
pub fn peers_missing_line(reason: &str) -> String {
    format!("Peers: the list of peers could not be read from the core ({reason}).")
}

/// The core's end: the report with peers for the administrator signed in on this connection.
pub(crate) fn serve(reg: &Registry<'_>, facet: &Arc<dyn DevModeFacet>, data: &Path) -> Result<Value, String> {
    let who = reg.host.acting(reg.conn);
    let outcome = match &who {
        None => Err(format!("{NOT_SERVED}: nobody is signed in on this connection")),
        Some(w) => match reg.admin_of(w) {
            Ok(true) => Ok(()),
            Ok(false) => Err(REFUSED.to_string()),
            Err(e) => Err(e),
        },
    };
    if let Some(f) = reg.side().audit {
        let end = match &outcome {
            Ok(()) => "done".to_string(),
            Err(e) => format!("refused: {e}"),
        };
        f("devmode.ui.compat_lines", &format!("{} via the UI program: {end}", who.as_deref().unwrap_or("nobody")));
    }
    outcome?;
    ser(&facet.compat_lines(data, true))
}

/// The UI's end: the report, with the peers when the person is an administrator and the core says so.
pub(crate) fn ask_with_peers(rpc: &Rpc, obj: u64, iface: &str, admin: bool) -> Vec<String> {
    let plain = || rpc.call::<Vec<String>>(iface, obj, "compat_lines", json!([])).unwrap_or_default();
    if !admin {
        return plain();
    }
    match rpc.call::<Vec<String>>(iface, obj, CALL, json!([])) {
        Ok(lines) => lines,
        Err(e) if e.contains(REFUSED) => plain(),
        Err(e) => {
            let mut l = plain();
            l.push(peers_missing_line(e.trim()));
            l
        }
    }
}
