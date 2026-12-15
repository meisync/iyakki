//! The Settings, Developer mode page over the core's socket (F-SDK-720, D-SPLIT-10-DEVMODE-API): `DevModeApi` (pairing a computer, keys, scopes, trust,
//! the approval cards, the relay and the firewall, the activity log) as six small hand-written objects, one per concern. Before this the UI program answered
//! the page with the quiet defaults of the traits, so pairing a new computer needed one boot with `iyakki.ui=thread`.
//!
//! * `DevModeSwitch`: the state, switching on, extending, switching off.
//! * `DevModePairing`: the open pairing and its code, pairing, removing, the keys, "all diagnostic scopes".
//! * `DevModeScopes`: the scopes of a computer, of the open pairing, the web service and core contract scopes, the core contract switch.
//! * `DevModeTrust`: the trusted-computer switch, the approval cards (shell, restart), the automatic shell approvals.
//! * `DevModeRelay`: open sessions, the certificate, the relay, the firewall questions.
//! * `DevModeActivity`: the activity log.
//!
//! The rules (the same for all six, kept in one place):
//! * The `Policy` of every call that takes one is the core's reading of the account the call names (`served_auth::RULES`, `Claim::Policy`); the account
//!   must be the one signed in on the connection (`served_login`). What the program sends in the policy slot is never read. The engine (`DevMode`) then
//!   decides with that policy exactly as it does for the on-core page, so a plain person cannot pair, change a scope or answer a card.
//! * A read, and a change that carries no policy (`cancel_pairing`, `end_sessions_of`), is for the signed-in ADMINISTRATOR of the connection: the page is
//!   administrator-only today, and the answers hold the pairing code, the keys and the requests of the computers. `is_on` is the one answer anybody may
//!   have (the DEV sign and the IDE ask it; the shell's own facet answers it the same way).
//! * Every change, done or refused, is one core audit line (`devmode.ui.<call>`, the person, done or the reason). A pairing code, a key or a fingerprint
//!   is never in it. The engine's own activity log lines are written as before.
//! * A scope crosses as its id and is parsed in the core; an unknown id is refused.
//!
//! The UI's end ([`RemoteDevModeApi`]) keeps a read for [`KEEP`], because the page asks about a dozen of them on every frame; any change drops what it kept.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use iyakki_agent_api::{DevModeApi, DevPairing, DevRelay, DevTrust};
use iyakki_sec::policy::Policy;
use iyakki_shared::devmode::grants::ShellRequest;
use iyakki_shared::devmode::scopes::Scope;
use iyakki_shared::devmode_types::grants::{AutoShell, ShellGrant};
use iyakki_shared::devmode_types::pairings::Pairing as PairedComputer;
use iyakki_shared::devmode_types::restartgrant::RestartView;
use iyakki_shared::devmode_types::sessions::SessionInfo;
use iyakki_shared::devmode_types::trusted::{TrustFor, TrustLevel, TrustedView};
use iyakki_shared::devmode_types::{Activity, DevKey, FwWant, Pairing, State};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};

use crate::served::{Served, NOT_SERVED};
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

/// How long the UI keeps a read.
pub const KEEP: Duration = Duration::from_millis(500);

/// The six objects, in the order the core hands out their ids.
pub const IFACES: [&str; 6] = ["DevModeSwitch", "DevModePairing", "DevModeScopes", "DevModeTrust", "DevModeRelay", "DevModeActivity"];

/// Every call of `DevPairing`, `DevTrust` and `DevRelay` that is served, by object (the golden guard of this file walks it against the traits).
#[cfg(test)]
pub const SERVED: &[(&str, &[&str])] = &[
    ("DevModeSwitch", &["state", "enable", "extend", "disable", "is_on", "now", "status_text"]),
    ("DevModePairing", &["pairing", "start_pairing", "cancel_pairing", "remove_pairing", "paired_computer", "keys", "grant_diagnostic", "set_pairing_os_dev", "set_pairing_lifetime"]),
    ("DevModeScopes", &["set_scope", "set_pairing_scope", "api_scopes", "set_api_scope", "core_scopes", "set_core_scope", "core_enabled", "set_core_enabled", "dev_image", "secret_class_on", "set_secret_class"]),
    ("DevModeTrust", &["trusted_list", "trusted_on", "trusted_off", "shell_pending", "shell_approve", "shell_deny", "shell_end", "shell_auto_list", "shell_auto_on", "shell_auto_off", "restart_grant_list", "restart_grant_on", "restart_grant_persist", "restart_grant_off", "restart_grant_active"]),
    ("DevModeRelay", &["sessions", "end_sessions_of", "cert_fingerprint", "relay_enabled", "set_relay_enabled", "relay_url", "relay_summary", "relay_pin", "set_relay_pin", "network_wide", "set_network_wide", "fw_want", "allow_peer", "allow_pairing_through_firewall"]),
    ("DevModeActivity", &["activity"]),
];

/// Calls of the three traits that are on purpose NOT served over the socket (each with the reason). Empty: every call of `DevModeApi` is served.
#[cfg(test)]
pub const CORE_ONLY: &[(&str, &str)] = &[];

// ---------------------------------------------------------------------------------------------------------------- the core's end

/// The person who is signed in on this connection, when that person is an administrator.
fn acting_admin(reg: &Registry<'_>) -> Result<String, String> {
    let who = reg.host.acting(reg.conn).ok_or_else(|| format!("{NOT_SERVED}: nobody is signed in on this connection"))?;
    if reg.admin_of(&who)? {
        Ok(who)
    } else {
        Err(format!("{NOT_SERVED}: developer mode is for administrators"))
    }
}

fn audit_line(reg: &Registry<'_>, call: &str, who: &str, outcome: &Result<(), String>) {
    if let Some(f) = reg.side().audit {
        let end = match outcome {
            Ok(()) => "done".to_string(),
            Err(e) => format!("refused: {e}"),
        };
        f(&format!("devmode.ui.{call}"), &format!("{who} via the UI program: {end}"));
    }
}

/// A change by the account `user` (bound to the connection by the rules): one audit line, then the answer.
fn change<T: Serialize>(reg: &Registry<'_>, call: &str, user: &str, r: Result<T, String>) -> Result<Value, String> {
    audit_line(reg, call, user, &r.as_ref().map(|_| ()).map_err(Clone::clone));
    r.and_then(|v| ser(&v)).map(|v| if v.is_null() { json!(true) } else { v })
}

/// A change that carries no policy: the administrator of the connection, or a refusal (audited as well).
fn change_admin<T: Serialize>(reg: &Registry<'_>, call: &str, run: impl FnOnce() -> T) -> Result<Value, String> {
    let who = reg.host.acting(reg.conn).unwrap_or_else(|| "nobody".to_string());
    match acting_admin(reg) {
        Ok(_) => {
            audit_line(reg, call, &who, &Ok(()));
            ser(&run()).map(|v| if v.is_null() { json!(true) } else { v })
        }
        Err(e) => {
            audit_line(reg, call, &who, &Err(e.clone()));
            Err(e)
        }
    }
}

/// A read for the administrator of the connection.
fn read<T: Serialize>(reg: &Registry<'_>, run: impl FnOnce() -> T) -> Result<Value, String> {
    acting_admin(reg)?;
    ser(&run())
}

fn scope_of(id: &str) -> Result<Scope, String> {
    Scope::parse(id).ok_or_else(|| format!("{id:?} is not a developer-mode scope"))
}

macro_rules! object {
    ($name:ident) => {
        struct $name {
            api: Arc<dyn DevModeApi>,
        }
    };
}

object!(SwitchObj);
object!(PairingObj);
object!(ScopesObj);
object!(TrustObj);
object!(RelayObj);
object!(ActivityObj);

impl Served for SwitchObj {
    fn iface(&self) -> &'static str {
        "DevModeSwitch"
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let f = &*self.api;
        match method {
            "state" => read(reg, || f.state()),
            "enable" => de::<(String, Policy, u32)>(a).and_then(|(user, policy, hours)| change(reg, "enable", &user, f.enable(&policy, &user, hours))),
            "extend" => de::<(String, Policy, u32)>(a).and_then(|(user, policy, hours)| change(reg, "extend", &user, f.extend(&policy, &user, hours))),
            "disable" => de::<(String, Policy)>(a).and_then(|(user, policy)| change(reg, "disable", &user, f.disable(&policy, &user))),
            "is_on" => ser(&f.is_on()),
            "now" => read(reg, || f.now()),
            "status_text" => read(reg, || f.status_text()),
            other => Err(format!("DevModeSwitch has no call {other}")),
        }
    }
}

impl Served for PairingObj {
    fn iface(&self) -> &'static str {
        "DevModePairing"
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let f = &*self.api;
        match method {
            "pairing" => read(reg, || f.pairing()),
            "start_pairing" => de::<(String, Policy)>(a).and_then(|(user, policy)| change(reg, "start_pairing", &user, f.start_pairing(&policy, &user))),
            "cancel_pairing" => change_admin(reg, "cancel_pairing", || f.cancel_pairing()),
            "remove_pairing" => de::<(String, Policy, String)>(a).and_then(|(user, policy, name)| change(reg, "remove_pairing", &user, f.remove_pairing(&policy, &user, &name))),
            "paired_computer" => de::<(String,)>(a).and_then(|(name,)| read(reg, || f.paired_computer(&name))),
            "keys" => read(reg, || f.keys()),
            "set_pairing_os_dev" => de::<(String, Policy, bool)>(a).and_then(|(user, policy, on)| change(reg, "set_pairing_os_dev", &user, f.set_pairing_os_dev(&policy, &user, on))),
            "set_pairing_lifetime" => de::<(String, Policy, String)>(a).and_then(|(user, policy, l)| change(reg, "set_pairing_lifetime", &user, f.set_pairing_lifetime(&policy, &user, &l))),
            "grant_diagnostic" => de::<(String, Policy, String)>(a).and_then(|(user, policy, computer)| change(reg, "grant_diagnostic", &user, f.grant_diagnostic(&policy, &user, &computer))),
            other => Err(format!("DevModePairing has no call {other}")),
        }
    }
}

impl Served for ScopesObj {
    fn iface(&self) -> &'static str {
        "DevModeScopes"
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let f = &*self.api;
        match method {
            "set_scope" => de::<(String, Policy, String, String, bool)>(a).and_then(|(user, policy, computer, scope, on)| change(reg, "set_scope", &user, scope_of(&scope).and_then(|s| f.set_scope(&policy, &user, &computer, s, on)))),
            "set_pairing_scope" => de::<(String, Policy, String, bool)>(a).and_then(|(user, policy, scope, on)| change(reg, "set_pairing_scope", &user, scope_of(&scope).and_then(|s| f.set_pairing_scope(&policy, &user, s, on)))),
            "api_scopes" => de::<(String,)>(a).and_then(|(computer,)| read(reg, || f.api_scopes(&computer))),
            "set_api_scope" => de::<(String, Policy, String, String, bool)>(a).and_then(|(user, policy, computer, scope, on)| change(reg, "set_api_scope", &user, f.set_api_scope(&policy, &user, &computer, &scope, on))),
            "core_scopes" => de::<(String,)>(a).and_then(|(computer,)| read(reg, || f.core_scopes(&computer))),
            "set_core_scope" => de::<(String, Policy, String, String, bool)>(a).and_then(|(user, policy, computer, scope, on)| change(reg, "set_core_scope", &user, f.set_core_scope(&policy, &user, &computer, &scope, on))),
            "core_enabled" => read(reg, || f.core_enabled()),
            "dev_image" => read(reg, || f.dev_image()),
            "secret_class_on" => read(reg, || f.secret_class_on()),
            "set_secret_class" => de::<(String, Policy, bool)>(a).and_then(|(user, policy, on)| change(reg, "set_secret_class", &user, f.set_secret_class(&policy, &user, on))),
            "set_core_enabled" => de::<(String, Policy, bool)>(a).and_then(|(user, policy, on)| change(reg, "set_core_enabled", &user, f.set_core_enabled(&policy, &user, on))),
            other => Err(format!("DevModeScopes has no call {other}")),
        }
    }
}

impl Served for TrustObj {
    fn iface(&self) -> &'static str {
        "DevModeTrust"
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let f = &*self.api;
        match method {
            "trusted_list" => read(reg, || f.trusted_list()),
            "trusted_on" => de::<(String, Policy, String, TrustLevel, TrustFor)>(a).and_then(|(user, policy, computer, level, choice)| change(reg, "trusted_on", &user, f.trusted_on(&policy, &user, &computer, level, choice))),
            "trusted_off" => de::<(String, Policy, String)>(a).and_then(|(user, policy, computer)| change(reg, "trusted_off", &user, f.trusted_off(&policy, &user, &computer))),
            "shell_pending" => read(reg, || f.shell_pending()),
            "shell_approve" => de::<(String, Policy, String, u32)>(a).and_then(|(user, policy, computer, minutes)| change(reg, "shell_approve", &user, f.shell_approve(&policy, &user, &computer, minutes))),
            "shell_deny" => de::<(String, Policy, String)>(a).and_then(|(user, policy, computer)| change(reg, "shell_deny", &user, f.shell_deny(&policy, &user, &computer))),
            "shell_end" => de::<(String, Policy, String)>(a).and_then(|(user, policy, computer)| change(reg, "shell_end", &user, f.shell_end(&policy, &user, &computer))),
            "shell_auto_list" => read(reg, || f.shell_auto_list()),
            "shell_auto_on" => de::<(String, Policy, String, u32)>(a).and_then(|(user, policy, computer, hours)| change(reg, "shell_auto_on", &user, f.shell_auto_on(&policy, &user, &computer, hours))),
            "shell_auto_off" => de::<(String, Policy, String)>(a).and_then(|(user, policy, computer)| change(reg, "shell_auto_off", &user, f.shell_auto_off(&policy, &user, &computer))),
            "restart_grant_list" => read(reg, || f.restart_grant_list()),
            "restart_grant_on" => de::<(String, Policy, String)>(a).and_then(|(user, policy, computer)| change(reg, "restart_grant_on", &user, f.restart_grant_on(&policy, &user, &computer))),
            "restart_grant_persist" => de::<(String, Policy, String)>(a).and_then(|(user, policy, computer)| change(reg, "restart_grant_persist", &user, f.restart_grant_persist(&policy, &user, &computer))),
            "restart_grant_off" => de::<(String, Policy, String)>(a).and_then(|(user, policy, computer)| change(reg, "restart_grant_off", &user, f.restart_grant_off(&policy, &user, &computer))),
            "restart_grant_active" => de::<(String,)>(a).and_then(|(computer,)| read(reg, || f.restart_grant_active(&computer))),
            other => Err(format!("DevModeTrust has no call {other}")),
        }
    }
}

impl Served for RelayObj {
    fn iface(&self) -> &'static str {
        "DevModeRelay"
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let f = &*self.api;
        match method {
            "sessions" => read(reg, || f.sessions()),
            "end_sessions_of" => de::<(String,)>(a).and_then(|(computer,)| change_admin(reg, "end_sessions_of", || f.end_sessions_of(&computer))),
            "cert_fingerprint" => read(reg, || f.cert_fingerprint()),
            "relay_enabled" => read(reg, || f.relay_enabled()),
            "set_relay_enabled" => de::<(String, Policy, bool)>(a).and_then(|(user, policy, on)| change(reg, "set_relay_enabled", &user, f.set_relay_enabled(&policy, &user, on))),
            "relay_url" => read(reg, || f.relay_url()),
            "relay_summary" => read(reg, || f.relay_summary()),
            "relay_pin" => read(reg, || f.relay_pin()),
            "set_relay_pin" => de::<(String, Policy, String)>(a).and_then(|(user, policy, pin)| change(reg, "set_relay_pin", &user, f.set_relay_pin(&policy, &user, &pin))),
            "network_wide" => read(reg, || f.network_wide()),
            "set_network_wide" => de::<(String, Policy, bool)>(a).and_then(|(user, policy, on)| change(reg, "set_network_wide", &user, f.set_network_wide(&policy, &user, on))),
            "fw_want" => read(reg, || f.fw_want()),
            "allow_peer" => de::<(String, Policy, String)>(a).and_then(|(user, policy, addr)| change(reg, "allow_peer", &user, f.allow_peer(&policy, &user, &addr))),
            "allow_pairing_through_firewall" => de::<(String, Policy)>(a).and_then(|(user, policy)| change(reg, "allow_pairing_through_firewall", &user, f.allow_pairing_through_firewall(&policy, &user))),
            other => Err(format!("DevModeRelay has no call {other}")),
        }
    }
}

impl Served for ActivityObj {
    fn iface(&self) -> &'static str {
        "DevModeActivity"
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let f = &*self.api;
        match method {
            "activity" => de::<(usize,)>(a).and_then(|(n,)| read(reg, || f.activity(n.min(500)))),
            other => Err(format!("DevModeActivity has no call {other}")),
        }
    }
}

/// The six objects over one developer mode, in the order of [`IFACES`].
pub fn serve_devmode_api(api: Arc<dyn DevModeApi>) -> [Obj; 6] {
    [
        Obj::Served(Arc::new(SwitchObj { api: api.clone() })),
        Obj::Served(Arc::new(PairingObj { api: api.clone() })),
        Obj::Served(Arc::new(ScopesObj { api: api.clone() })),
        Obj::Served(Arc::new(TrustObj { api: api.clone() })),
        Obj::Served(Arc::new(RelayObj { api: api.clone() })),
        Obj::Served(Arc::new(ActivityObj { api })),
    ]
}

pub(crate) fn serve_devmode_api_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "dev_mode_api" => crate::served::ServedParts::need(&root.parts.devmode_api, "developer mode").and_then(|api| {
            let ids: Vec<u64> = serve_devmode_api(api).into_iter().map(|o| reg.add(o)).collect();
            ser(&ids)
        }),
        _ => return None,
    })
}

// ---------------------------------------------------------------------------------------------------------------- the UI's end

/// `DevModeApi` over the connection: six remote objects behind the three traits. A core that does not answer is a core with developer mode off: the quiet
/// values of the traits, and every change refused with the core's words.
pub struct RemoteDevModeApi {
    rpc: Rpc,
    objs: [u64; 6],
    keep: Duration,
    kept: Mutex<HashMap<(usize, &'static str, String), (Instant, Value)>>,
}

impl Drop for RemoteDevModeApi {
    fn drop(&mut self) {
        for o in self.objs {
            self.rpc.release(o);
        }
    }
}

impl RemoteDevModeApi {
    /// Ask the core for its developer-mode objects; `None` when it serves none (an older core, or one without developer mode).
    pub fn connect(rpc: &Rpc) -> Option<Arc<RemoteDevModeApi>> {
        let ids = rpc.call::<Vec<u64>>("ServicesHandle", 0, "dev_mode_api", json!([])).ok()?;
        let objs: [u64; 6] = ids.try_into().ok()?;
        Some(Arc::new(RemoteDevModeApi { rpc: rpc.clone(), objs, keep: KEEP, kept: Mutex::new(HashMap::new()) }))
    }

    /// The same with another keeping time (a test keeps nothing).
    pub fn with_keep(self: Arc<Self>, keep: Duration) -> Arc<RemoteDevModeApi> {
        match Arc::try_unwrap(self) {
            Ok(mut me) => {
                me.keep = keep;
                Arc::new(me)
            }
            Err(shared) => shared,
        }
    }

    fn name(o: usize) -> &'static str {
        IFACES[o]
    }

    /// A read: kept for `keep`; `None` when the core refuses or does not answer.
    fn get<T: DeserializeOwned>(&self, o: usize, method: &'static str, args: Value) -> Option<T> {
        let key = (o, method, args.to_string());
        let now = Instant::now();
        if !self.keep.is_zero() {
            let g = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some((at, v)) = g.get(&key) {
                if now.saturating_duration_since(*at) < self.keep {
                    return serde_json::from_value(v.clone()).ok();
                }
            }
        }
        let v = self.rpc.call::<Value>(Self::name(o), self.objs[o], method, args).ok()?;
        if !self.keep.is_zero() {
            self.kept.lock().unwrap_or_else(PoisonError::into_inner).insert(key, (now, v.clone()));
        }
        serde_json::from_value(v).ok()
    }

    /// A change: whatever was kept is dropped, whether it worked or not.
    fn put<T: DeserializeOwned>(&self, o: usize, method: &'static str, args: Value) -> Result<T, String> {
        let r = self.rpc.call::<T>(Self::name(o), self.objs[o], method, args);
        self.kept.lock().unwrap_or_else(PoisonError::into_inner).clear();
        r
    }
}

impl DevPairing for RemoteDevModeApi {
    fn pairing(&self) -> Option<Pairing> {
        self.get::<Option<Pairing>>(1, "pairing", json!([])).unwrap_or(None)
    }
    fn start_pairing(&self, policy: &Policy, user: &str) -> Result<Pairing, String> {
        self.put(1, "start_pairing", json!([user, policy]))
    }
    fn cancel_pairing(&self) {
        let _ = self.put::<bool>(1, "cancel_pairing", json!([]));
    }
    fn remove_pairing(&self, policy: &Policy, user: &str, name: &str) -> Result<String, String> {
        self.put(1, "remove_pairing", json!([user, policy, name]))
    }
    fn paired_computer(&self, name: &str) -> Option<PairedComputer> {
        self.get::<Option<PairedComputer>>(1, "paired_computer", json!([name])).unwrap_or(None)
    }
    fn keys(&self) -> Vec<DevKey> {
        self.get(1, "keys", json!([])).unwrap_or_default()
    }
    fn set_scope(&self, policy: &Policy, user: &str, computer: &str, s: Scope, on: bool) -> Result<DevKey, String> {
        self.put(2, "set_scope", json!([user, policy, computer, s.id(), on]))
    }
    fn set_pairing_scope(&self, policy: &Policy, user: &str, s: Scope, on: bool) -> Result<Vec<String>, String> {
        self.put(2, "set_pairing_scope", json!([user, policy, s.id(), on]))
    }
    fn set_pairing_os_dev(&self, policy: &Policy, user: &str, on: bool) -> Result<bool, String> {
        self.put(1, "set_pairing_os_dev", json!([user, policy, on]))
    }
    fn set_pairing_lifetime(&self, policy: &Policy, user: &str, lifetime: &str) -> Result<String, String> {
        self.put(1, "set_pairing_lifetime", json!([user, policy, lifetime]))
    }
    fn grant_diagnostic(&self, policy: &Policy, user: &str, computer: &str) -> Result<DevKey, String> {
        self.put(1, "grant_diagnostic", json!([user, policy, computer]))
    }
    fn api_scopes(&self, computer: &str) -> Vec<String> {
        self.get(2, "api_scopes", json!([computer])).unwrap_or_default()
    }
    fn set_api_scope(&self, policy: &Policy, user: &str, computer: &str, scope: &str, on: bool) -> Result<Vec<String>, String> {
        self.put(2, "set_api_scope", json!([user, policy, computer, scope, on]))
    }
    fn core_scopes(&self, computer: &str) -> Vec<String> {
        self.get(2, "core_scopes", json!([computer])).unwrap_or_default()
    }
    fn set_core_scope(&self, policy: &Policy, user: &str, computer: &str, scope: &str, on: bool) -> Result<Vec<String>, String> {
        self.put(2, "set_core_scope", json!([user, policy, computer, scope, on]))
    }
    fn core_enabled(&self) -> bool {
        self.get(2, "core_enabled", json!([])).unwrap_or(false)
    }
    fn dev_image(&self) -> bool {
        self.get(2, "dev_image", json!([])).unwrap_or(false)
    }
    fn secret_class_on(&self) -> bool {
        self.get(2, "secret_class_on", json!([])).unwrap_or(false)
    }
    fn set_secret_class(&self, policy: &Policy, user: &str, on: bool) -> Result<bool, String> {
        self.put(2, "set_secret_class", json!([user, policy, on]))
    }
    fn set_core_enabled(&self, policy: &Policy, user: &str, on: bool) -> Result<(), String> {
        self.put::<bool>(2, "set_core_enabled", json!([user, policy, on])).map(|_| ())
    }
    fn state(&self) -> State {
        self.get(0, "state", json!([])).unwrap_or_default()
    }
    fn enable(&self, policy: &Policy, user: &str, hours: u32) -> Result<State, String> {
        self.put(0, "enable", json!([user, policy, hours]))
    }
    fn extend(&self, policy: &Policy, user: &str, hours: u32) -> Result<State, String> {
        self.put(0, "extend", json!([user, policy, hours]))
    }
    fn disable(&self, policy: &Policy, user: &str) -> Result<(), String> {
        self.put::<bool>(0, "disable", json!([user, policy])).map(|_| ())
    }
    fn is_on(&self) -> bool {
        self.get(0, "is_on", json!([])).unwrap_or(false)
    }
    fn now(&self) -> i64 {
        self.get(0, "now", json!([])).unwrap_or(0)
    }
    fn status_text(&self) -> String {
        self.get(0, "status_text", json!([])).unwrap_or_default()
    }
    fn activity(&self, n: usize) -> Vec<Activity> {
        self.get(5, "activity", json!([n])).unwrap_or_default()
    }
}

impl DevTrust for RemoteDevModeApi {
    fn trusted_list(&self) -> Vec<TrustedView> {
        self.get(3, "trusted_list", json!([])).unwrap_or_default()
    }
    fn trusted_on(&self, policy: &Policy, user: &str, computer: &str, level: TrustLevel, choice: TrustFor) -> Result<TrustedView, String> {
        self.put(3, "trusted_on", json!([user, policy, computer, level, choice]))
    }
    fn trusted_off(&self, policy: &Policy, user: &str, computer: &str) -> Result<(), String> {
        self.put::<bool>(3, "trusted_off", json!([user, policy, computer])).map(|_| ())
    }
    fn shell_pending(&self) -> Vec<ShellRequest> {
        self.get(3, "shell_pending", json!([])).unwrap_or_default()
    }
    fn shell_approve(&self, policy: &Policy, user: &str, computer: &str, minutes: u32) -> Result<ShellGrant, String> {
        self.put(3, "shell_approve", json!([user, policy, computer, minutes]))
    }
    fn shell_deny(&self, policy: &Policy, user: &str, computer: &str) -> Result<(), String> {
        self.put::<bool>(3, "shell_deny", json!([user, policy, computer])).map(|_| ())
    }
    fn shell_end(&self, policy: &Policy, user: &str, computer: &str) -> Result<(), String> {
        self.put::<bool>(3, "shell_end", json!([user, policy, computer])).map(|_| ())
    }
    fn shell_auto_list(&self) -> Vec<AutoShell> {
        self.get(3, "shell_auto_list", json!([])).unwrap_or_default()
    }
    fn shell_auto_on(&self, policy: &Policy, user: &str, computer: &str, hours: u32) -> Result<AutoShell, String> {
        self.put(3, "shell_auto_on", json!([user, policy, computer, hours]))
    }
    fn shell_auto_off(&self, policy: &Policy, user: &str, computer: &str) -> Result<(), String> {
        self.put::<bool>(3, "shell_auto_off", json!([user, policy, computer])).map(|_| ())
    }
    fn restart_grant_list(&self) -> Vec<RestartView> {
        self.get(3, "restart_grant_list", json!([])).unwrap_or_default()
    }
    fn restart_grant_on(&self, policy: &Policy, user: &str, computer: &str) -> Result<RestartView, String> {
        self.put(3, "restart_grant_on", json!([user, policy, computer]))
    }
    fn restart_grant_persist(&self, policy: &Policy, user: &str, computer: &str) -> Result<RestartView, String> {
        self.put(3, "restart_grant_persist", json!([user, policy, computer]))
    }
    fn restart_grant_off(&self, policy: &Policy, user: &str, computer: &str) -> Result<(), String> {
        self.put::<bool>(3, "restart_grant_off", json!([user, policy, computer])).map(|_| ())
    }
    fn restart_grant_active(&self, computer: &str) -> bool {
        self.get(3, "restart_grant_active", json!([computer])).unwrap_or(false)
    }
}

impl DevRelay for RemoteDevModeApi {
    fn sessions(&self) -> Vec<SessionInfo> {
        self.get(4, "sessions", json!([])).unwrap_or_default()
    }
    fn end_sessions_of(&self, computer: &str) -> usize {
        self.put::<usize>(4, "end_sessions_of", json!([computer])).unwrap_or(0)
    }
    fn cert_fingerprint(&self) -> Option<String> {
        self.get::<Option<String>>(4, "cert_fingerprint", json!([])).unwrap_or(None)
    }
    fn relay_enabled(&self) -> bool {
        self.get(4, "relay_enabled", json!([])).unwrap_or(false)
    }
    fn set_relay_enabled(&self, policy: &Policy, user: &str, on: bool) -> Result<(), String> {
        self.put::<bool>(4, "set_relay_enabled", json!([user, policy, on])).map(|_| ())
    }
    fn relay_url(&self) -> String {
        self.get(4, "relay_url", json!([])).unwrap_or_default()
    }
    fn relay_summary(&self) -> String {
        self.get(4, "relay_summary", json!([])).unwrap_or_default()
    }
    fn relay_pin(&self) -> String {
        self.get(4, "relay_pin", json!([])).unwrap_or_default()
    }
    fn set_relay_pin(&self, policy: &Policy, user: &str, pin: &str) -> Result<(), String> {
        self.put::<bool>(4, "set_relay_pin", json!([user, policy, pin])).map(|_| ())
    }
    fn network_wide(&self) -> bool {
        self.get(4, "network_wide", json!([])).unwrap_or(false)
    }
    fn set_network_wide(&self, policy: &Policy, user: &str, on: bool) -> Result<(), String> {
        self.put::<bool>(4, "set_network_wide", json!([user, policy, on])).map(|_| ())
    }
    fn fw_want(&self) -> FwWant {
        self.get(4, "fw_want", json!([])).unwrap_or_default()
    }
    fn allow_peer(&self, policy: &Policy, user: &str, addr: &str) -> Result<(), String> {
        self.put::<bool>(4, "allow_peer", json!([user, policy, addr])).map(|_| ())
    }
    fn allow_pairing_through_firewall(&self, policy: &Policy, user: &str) -> Result<i64, String> {
        self.put(4, "allow_pairing_through_firewall", json!([user, policy]))
    }
}

#[cfg(test)]
#[path = "served_devmode_api_tests.rs"]
mod tests;
