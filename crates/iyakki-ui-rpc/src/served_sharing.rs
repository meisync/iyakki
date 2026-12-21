//! Internet sharing over the UI socket (KI-45001). Settings > Network > Share internet of the UI program called `host_probe().sharing_backend(..)`, which
//! answered nothing, so the page said "Sharing is not served over the UI socket yet.", could not cycle the policy and listed no uplink. The object is
//! `CoreSharing`, one per connection; the backend behind it is the core's own (its data folder, its `/sys`, its service files). The folder the screen names is dropped.
//! WHAT: this file. WHY: KI-45001. HOW TO REMOVE: delete the file, its `mod`/`pub use` lines in lib.rs, the `sharing` field and `sharing_backend` of `RemoteHostProbe`
//! (agent_api.rs) and the line in `served_person.rs`.
//!
//! Rules (the screen's own words are not trusted):
//! * Every call acts for the account signed in on the connection; nobody signed in reads nothing and changes nothing.
//! * A request is stamped with that account and with whether the core's accounts say it is an administrator (`by`, `by_admin`): the service checks the policy again with them.
//! * The sharing policy is changed by the signed-in account, and only if the core says it is an administrator.
//! * The hotspot's name and password are read and changed by administrators only.

use std::sync::Arc;

use iyakki_shared::sharing::control::Backend;
use iyakki_shared::sharing::policy::Policy;
use iyakki_shared::sharing::wire::IfaceWire;
use iyakki_shared::sharing::{IfaceInfo, Request, Status};
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreSharing";
const NOT_ADMIN: &str = "Only an administrator can change internet sharing settings.";

/// The core's end: the real backend as the root object `CoreSharing`.
pub(crate) fn serve_sharing_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_sharing" => ServedParts::need(&root.parts.sharing, "internet sharing").and_then(|backend| ser(&reg.add(Obj::Served(Arc::new(SharingObj { backend }))))),
        _ => return None,
    })
}

struct SharingObj {
    backend: Arc<dyn Backend>,
}

impl Served for SharingObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let me = acting(reg)?;
        let b = &self.backend;
        let admin = || reg.admin_of(&me);
        match method {
            "interfaces" => ser(&b.interfaces().iter().map(IfaceWire::from).collect::<Vec<_>>()),
            "wifi_ap" => ser(&b.wifi_ap()),
            "wifi_ap_why" => ser(&b.wifi_ap_why()),
            "nap_why" => ser(&b.nap_why()),
            "status" => ser(&b.status()),
            "request" => ser(&b.request()),
            "policy" => ser(&b.policy()),
            "hotspot_band" => ser(&b.hotspot_band()),
            "hotspot_country" => ser(&b.hotspot_country()),
            "hotspot_security" => ser(&b.hotspot_security()),
            // the name and the password of the hotspot: administrators only
            "hotspot" => ser(&if admin()? { b.hotspot() } else { None }),
            "submit" => {
                let (mut r,): (Request,) = de(a)?;
                // the service checks the policy again with these two: they are the core's word, never the program's
                r.by = me.clone();
                r.by_admin = admin()?;
                ser(&b.submit(&r))
            }
            "set_policy" => {
                let (p,): (Policy,) = de(a)?;
                let is_admin = admin()?;
                ser(&b.set_policy(&p, &me, is_admin))
            }
            "set_hotspot" | "set_hotspot_band" | "set_hotspot_country" | "set_hotspot_security" => {
                if !admin()? {
                    return ser(&Err::<(), String>(NOT_ADMIN.into()));
                }
                match method {
                    "set_hotspot" => {
                        let (ssid, pass): (String, String) = de(a)?;
                        ser(&b.set_hotspot(&ssid, &pass))
                    }
                    "set_hotspot_band" => de::<(String,)>(a).and_then(|(v,)| ser(&b.set_hotspot_band(&v))),
                    "set_hotspot_country" => de::<(String,)>(a).and_then(|(v,)| ser(&b.set_hotspot_country(&v))),
                    _ => de::<(String,)>(a).and_then(|(v,)| ser(&b.set_hotspot_security(&v))),
                }
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

/// The program's end: the core's sharing as a `Backend`.
pub struct RemoteSharing {
    rpc: Rpc,
    obj: u64,
}

impl RemoteSharing {
    /// Ask the core for its object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteSharing>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_sharing", json!([]))?;
        Ok(Arc::new(RemoteSharing { rpc: rpc.clone(), obj }))
    }
    fn ask<T: serde::de::DeserializeOwned + Default>(&self, method: &str, a: Value) -> T {
        self.rpc.call::<T>(IFACE, self.obj, method, a).unwrap_or_default()
    }
    fn tell(&self, method: &str, a: Value) -> Result<(), String> {
        self.rpc.call::<Result<(), String>>(IFACE, self.obj, method, a)?
    }
}

impl Backend for RemoteSharing {
    fn interfaces(&self) -> Vec<IfaceInfo> {
        self.ask::<Vec<IfaceWire>>("interfaces", json!([])).into_iter().map(IfaceInfo::from).collect()
    }
    fn wifi_ap(&self) -> bool {
        self.ask("wifi_ap", json!([]))
    }
    fn wifi_ap_why(&self) -> Option<String> {
        self.ask("wifi_ap_why", json!([]))
    }
    fn nap_why(&self) -> Option<String> {
        self.rpc.call::<Option<String>>(IFACE, self.obj, "nap_why", json!([])).unwrap_or_else(|_| Some("not available here".into()))
    }
    fn status(&self) -> Status {
        self.ask("status", json!([]))
    }
    fn request(&self) -> Request {
        self.ask("request", json!([]))
    }
    fn submit(&self, r: &Request) -> Result<(), String> {
        self.tell("submit", json!([r]))
    }
    fn policy(&self) -> Policy {
        self.ask("policy", json!([]))
    }
    fn hotspot(&self) -> Option<(String, String)> {
        self.ask("hotspot", json!([]))
    }
    fn set_hotspot(&self, ssid: &str, passphrase: &str) -> Result<(), String> {
        self.tell("set_hotspot", json!([ssid, passphrase]))
    }
    fn hotspot_band(&self) -> String {
        self.rpc.call::<String>(IFACE, self.obj, "hotspot_band", json!([])).unwrap_or_else(|_| "auto".into())
    }
    fn set_hotspot_band(&self, band: &str) -> Result<(), String> {
        self.tell("set_hotspot_band", json!([band]))
    }
    fn hotspot_country(&self) -> String {
        self.ask("hotspot_country", json!([]))
    }
    fn set_hotspot_country(&self, country: &str) -> Result<(), String> {
        self.tell("set_hotspot_country", json!([country]))
    }
    fn hotspot_security(&self) -> String {
        self.rpc.call::<String>(IFACE, self.obj, "hotspot_security", json!([])).unwrap_or_else(|_| "wpa2".into())
    }
    fn set_hotspot_security(&self, security: &str) -> Result<(), String> {
        self.tell("set_hotspot_security", json!([security]))
    }
    fn set_policy(&self, p: &Policy, _by: &str, _is_admin: bool) -> Result<String, String> {
        self.rpc.call::<Result<String, String>>(IFACE, self.obj, "set_policy", json!([p]))?
    }
}

impl Drop for RemoteSharing {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

#[cfg(test)]
#[path = "served_sharing_tests.rs"]
mod tests;
