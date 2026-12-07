//! The client devices' permissions over the UI socket (KI-1097): the cameras, connect and net-services pages of the UI program read which permissions a
//! device holds, its role and the red sign, and change them. Before this the program's facade answered the quiet default (nothing held, "custom",
//! no switch took), so the page showed the devices and a change did nothing. Object: `CoreClientMedia`, one per connection.
//!
//! The rules, kept in this one file:
//! * Who: every call acts for the account signed in on the connection (nobody signed in: refused). A change (`set_permission`, `set_device_role`)
//!   needs an administrator, the rule the chat tools state ("only an administrator may"). Reads need only a signed-in account.
//! * What: the data folder and the clock are the core's own; the screen never names a folder or a time. A device is named by its id word, a
//!   permission by its name from the core's table (`DEVICE_PERMISSIONS`), a role by its name from `DEVICE_ROLES`; anything else is refused.
//! * Audit: each change is one line of the core (`clientmedia.ui.<call>`: who, the device id and the name or role, done or the reason). Reads are not
//!   audited.
//! * Not served here: `audio_routes` (the live sound routes of a device). It keeps its trait default (an empty set) in the UI program and is the
//!   next step of KI-1097.

use std::path::Path;
use std::sync::Arc;

use iyakki_agent_api::ClientMediaFacet;
use iyakki_shared::clientmedia::{Indicator, DEVICE_PERMISSIONS};
use serde_json::{json, Value};

use crate::served::{Served, NOT_SERVED};
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreClientMedia";
const NOT_ADMIN: &str = "Only an administrator can change what a client device may do. Ask an administrator.";

/// The core's root accessor: the object for the connection, with the core's own data folder.
pub(crate) fn serve_client_media_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_client_media" => crate::served::ServedParts::need(&root.parts.client_media, "client devices").and_then(|facet| {
            let data = root.svc.dir().to_path_buf();
            ser(&reg.add(Obj::Served(Arc::new(ClientMediaObj { facet, data }))))
        }),
        _ => return None,
    })
}

struct ClientMediaObj {
    facet: Arc<dyn ClientMediaFacet>,
    data: std::path::PathBuf,
}

fn now_unix() -> i64 {
    iyakki_clock::now_unix()
}

/// A device id is a short word: letters, digits and `-_.:`, at most 128 characters, never a path (no slash, no `..`). The core's own store checks
/// that the device is enrolled; this only keeps a screen's word from carrying anything else into the store's key.
fn device_word(id: &str) -> Result<&str, String> {
    if !id.is_empty() && id.len() <= 128 && !id.contains("..") && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':')) {
        Ok(id)
    } else {
        Err("that is not a device of this computer".into())
    }
}

fn audit_line(reg: &Registry<'_>, call: &str, who: &str, what: &str, outcome: &Result<(), String>) {
    if let Some(f) = reg.side().audit {
        let end = match outcome {
            Ok(()) => "done".to_string(),
            Err(e) => format!("refused: {e}"),
        };
        f(&format!("clientmedia.ui.{call}"), &format!("{who} via the UI program: {what} {end}"));
    }
}

impl Served for ClientMediaObj {
    fn iface(&self) -> &'static str {
        IFACE
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let me = reg.host.acting(reg.conn).ok_or_else(|| format!("{NOT_SERVED}: nobody is signed in on this connection: sign in first"))?;
        let data: &Path = &self.data;
        match method {
            "device_holds" => {
                let (id,): (String,) = de(a)?;
                let id = device_word(&id)?;
                ser(&self.facet.device_holds(data, id))
            }
            "device_role" => {
                let (id,): (String,) = de(a)?;
                let id = device_word(&id)?;
                ser(&self.facet.device_role(data, id))
            }
            "indicator" => ser(&self.facet.indicator()),
            // the Mobile view's scopes of a device (F-MOB-53, ADDITIVE): the core's own table judges the words; only an administrator changes them
            "mobile_scopes" => {
                let (id,): (String,) = de(a)?;
                let id = device_word(&id)?;
                ser(&self.facet.mobile_scopes(data, id))
            }
            "set_mobile_scopes" => {
                let (id, scopes): (String, Vec<String>) = de(a)?;
                let id = device_word(&id)?.to_string();
                let r = if scopes.len() > 8 { Err("too many scope words".to_string()) } else if reg.admin_of(&me)? { self.facet.set_mobile_scopes(data, &id, &scopes, &me, now_unix()) } else { Err(NOT_ADMIN.to_string()) };
                audit_line(reg, "set_mobile_scopes", &me, &format!("device {id}, Mobile view {}", if scopes.is_empty() { "off".to_string() } else { scopes.iter().filter(|w| iyakki_shared::clientmedia::mobile_capability(w).is_some()).cloned().collect::<Vec<_>>().join(",") }), &r);
                ser(&r)
            }
            "set_permission" => {
                let (id, name, on): (String, String, bool) = de(a)?;
                let id = device_word(&id)?.to_string();
                // the core's own table judges the name (a name it does not know is refused by it, in words)
                let r = if reg.admin_of(&me)? { self.facet.set_permission(data, &id, &name, on, &me, now_unix()).map(|cap| cap.to_string()) } else { Err(NOT_ADMIN.to_string()) };
                audit_line(reg, "set_permission", &me, &format!("device {id}, {name} {}", if on { "on" } else { "off" }), &r.as_ref().map(|_| ()).map_err(Clone::clone));
                ser(&r)
            }
            "set_device_role" => {
                let (id, role): (String, String) = de(a)?;
                let id = device_word(&id)?.to_string();
                let r = if reg.admin_of(&me)? { self.facet.set_device_role(data, &id, &role, &me, now_unix()) } else { Err(NOT_ADMIN.to_string()) };
                audit_line(reg, "set_device_role", &me, &format!("device {id}, role {role}"), &r);
                ser(&r)
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

/// `ClientMediaFacet` over the connection. A read the core did not answer is empty (nothing held, no red sign) and logged once; a change that was
/// not made is an `Err` with the core's reason, never a silent success.
pub struct RemoteClientMedia {
    rpc: Rpc,
    obj: u64,
}

impl Drop for RemoteClientMedia {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

impl RemoteClientMedia {
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteClientMedia>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_client_media", json!([]))?;
        Ok(Arc::new(RemoteClientMedia { rpc: rpc.clone(), obj }))
    }

    fn ask<T: serde::de::DeserializeOwned>(&self, method: &str, args: Value) -> Result<T, String> {
        self.rpc.call::<T>(IFACE, self.obj, method, args).map_err(|e| {
            eprintln!("iyakki-ui: client devices {method}: the core did not answer: {e}");
            e
        })
    }
}

impl ClientMediaFacet for RemoteClientMedia {
    fn device_holds(&self, _data: &Path, device_id: &str) -> Vec<String> {
        self.ask::<Vec<String>>("device_holds", json!([device_id])).unwrap_or_default()
    }
    fn set_permission(&self, _data: &Path, device_id: &str, name: &str, on: bool, _by: &str, _now: i64) -> Result<&'static str, String> {
        // the capability the core changed, named by its one static entry in the table (no name is made up here)
        let cap = self.ask::<Result<String, String>>("set_permission", json!([device_id, name, on])).unwrap_or_else(Err)?;
        DEVICE_PERMISSIONS.iter().find(|(_, c, _)| *c == cap).map(|(_, c, _)| *c).ok_or_else(|| "the core changed a permission this program does not know".to_string())
    }
    fn device_role(&self, _data: &Path, device_id: &str) -> String {
        self.ask::<String>("device_role", json!([device_id])).unwrap_or_else(|_| "custom".into())
    }
    fn set_device_role(&self, _data: &Path, device_id: &str, role: &str, _by: &str, _now: i64) -> Result<(), String> {
        self.ask::<Result<(), String>>("set_device_role", json!([device_id, role])).unwrap_or_else(Err)
    }
    fn mobile_scopes(&self, _data: &Path, device_id: &str) -> Vec<String> {
        self.ask::<Vec<String>>("mobile_scopes", json!([device_id])).unwrap_or_default()
    }
    fn set_mobile_scopes(&self, _data: &Path, device_id: &str, scopes: &[String], _by: &str, _now: i64) -> Result<(), String> {
        self.ask::<Result<(), String>>("set_mobile_scopes", json!([device_id, scopes])).unwrap_or_else(Err)
    }
    fn indicator(&self) -> Indicator {
        self.ask::<Indicator>("indicator", json!([])).unwrap_or_default()
    }
}

/// What the program holds when the core gives no object: nothing is held, and every change is refused with the reason.
pub struct RefusingClientMedia(pub String);

impl ClientMediaFacet for RefusingClientMedia {
    fn set_permission(&self, _data: &Path, _device_id: &str, _name: &str, _on: bool, _by: &str, _now: i64) -> Result<&'static str, String> {
        Err(self.0.clone())
    }
    fn set_device_role(&self, _data: &Path, _device_id: &str, _role: &str, _by: &str, _now: i64) -> Result<(), String> {
        Err(self.0.clone())
    }
    fn set_mobile_scopes(&self, _data: &Path, _device_id: &str, _scopes: &[String], _by: &str, _now: i64) -> Result<(), String> {
        Err(self.0.clone())
    }
}
