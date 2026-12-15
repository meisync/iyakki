//! The core's firewall over the UI socket (F-SPLIT-10, D-SPLIT-10-FIREWALL): the object `CoreFirewall`, which hands the Firewall page, the Firewall tile and
//! the firewall question of Shared folders the state of the core's OWN engine and takes their changes. Before this the program held a stand-in that changed
//! nothing (KI-1088).
//!
//! The rules, kept in this one file:
//! * Nothing here builds an engine: the core's engine (the rules in the kernel, the settings file, the 60 s Keep, the timers) is the one served.
//! * A read (the state, the counters, the blocked list) is for the person signed in on the connection, any role: the page shows the firewall to everybody and
//!   only administrators change it. Nobody signed in: refused in words.
//! * A change (propose, keep, revert, emergency off, DNS refresh, clearing the blocked list) is for an ADMINISTRATOR only, the same as the page on the core.
//!   The call names the person; the rules of `served_auth` hold the name to the account signed in on the connection and this file asks again, in the core,
//!   whether that account may manage the settings (the policy is the core's reading of the account, never the program's word).
//! * Every change, done or refused, is one audit line of the core (`firewall.ui.<call>`: who, via the UI program, done or the reason). The engine's own
//!   lines (`firewall.apply`, `firewall.keep`, ...) are written as before and name the same person. A rule's text is not in the line.
//! * The state crosses as data with a version (`iyakki_fw::remote::STATE_VERSION`); a program and a core that disagree refuse in words and change nothing.

use std::sync::Arc;

use iyakki_fw::blocked::Blocked;
use iyakki_fw::model::Config;
use iyakki_fw::remote::{FirewallApi, State};
use iyakki_fw::ruleset::RuleCount;
use serde_json::{json, Value};

use crate::served::{Served, NOT_SERVED};
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreFirewall";

/// Every call of `FirewallApi`, by name: the golden guard in `served_firewall_tests.rs` compares this with the trait.
#[cfg(test)]
pub(crate) const SERVED: &[&str] = &["state", "propose", "keep", "revert", "disable_now", "refresh_dns", "counters", "rule_counts", "blocked", "clear_blocked"];

// ---------------------------------------------------------------------------------------------------------------- the core's end

/// The core's firewall as the object `CoreFirewall`.
pub fn serve_core_firewall(api: Arc<dyn FirewallApi>) -> Obj {
    Obj::Served(Arc::new(FwObj { api }))
}

pub(crate) fn serve_firewall_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_firewall" => crate::served::ServedParts::need(&root.parts.firewall, "firewall").and_then(|api| ser(&reg.add(serve_core_firewall(api)))),
        _ => return None,
    })
}

struct FwObj {
    api: Arc<dyn FirewallApi>,
}

/// The person signed in on this connection.
fn acting(reg: &Registry<'_>) -> Result<String, String> {
    reg.host.acting(reg.conn).ok_or_else(|| format!("{NOT_SERVED}: nobody is signed in on this connection"))
}

/// The person signed in on this connection, when that person may manage the settings (an administrator).
fn acting_admin(reg: &Registry<'_>) -> Result<String, String> {
    let who = acting(reg)?;
    if reg.admin_of(&who)? {
        Ok(who)
    } else {
        Err("Only administrators can change the firewall.".to_string())
    }
}

fn audit_line(reg: &Registry<'_>, call: &str, who: &str, outcome: &Result<(), String>) {
    if let Some(f) = reg.side().audit {
        let end = match outcome {
            Ok(()) => "done".to_string(),
            Err(e) => format!("refused: {e}"),
        };
        f(&format!("firewall.ui.{call}"), &format!("{who} via the UI program: {end}"));
    }
}

/// A change by `who` (the name the call carries): the connection's administrator, or a refusal; one audit line either way.
fn change<T: serde::Serialize>(reg: &Registry<'_>, call: &str, who: &str, run: impl FnOnce() -> Result<T, String>) -> Result<Value, String> {
    let checked = acting_admin(reg).and_then(|me| if me == who { Ok(()) } else { Err(format!("{me} is signed in on this connection and may not act as {who}")) });
    let r = checked.and_then(|()| run());
    audit_line(reg, call, who, &r.as_ref().map(|_| ()).map_err(Clone::clone));
    r.and_then(|v| ser(&v)).map(|v| if v.is_null() { json!(true) } else { v })
}

impl Served for FwObj {
    fn iface(&self) -> &'static str {
        "CoreFirewall"
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let f = &*self.api;
        match method {
            "state" => acting(reg).and_then(|_| f.state()).and_then(|s| ser(&s)),
            "counters" => acting(reg).and_then(|_| ser(&f.counters())),
            "rule_counts" => acting(reg).and_then(|_| ser(&f.rule_counts())),
            "blocked" => acting(reg).and_then(|_| ser(&f.blocked())),
            "propose" => de::<(String, Config)>(a).and_then(|(who, cfg)| change(reg, "propose", &who, || f.propose(&who, cfg))),
            "keep" => de::<(String,)>(a).and_then(|(who,)| change(reg, "keep", &who, || f.keep(&who))),
            "revert" => de::<(String, String)>(a).and_then(|(who, why)| change(reg, "revert", &who, || f.revert(&who, &why))),
            "disable_now" => de::<(String,)>(a).and_then(|(who,)| change(reg, "disable_now", &who, || f.disable_now(&who))),
            "refresh_dns" => de::<(String,)>(a).and_then(|(who,)| change(reg, "refresh_dns", &who, || f.refresh_dns(&who))),
            "clear_blocked" => de::<(String,)>(a).and_then(|(who,)| change(reg, "clear_blocked", &who, || f.clear_blocked(&who))),
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the UI's end

/// `FirewallApi` over the connection: the UI program's mirror engine (`iyakki_fw::service::set_engine_remote`) sends its changes through this.
pub struct RemoteFirewall {
    rpc: Rpc,
    obj: u64,
}

impl Drop for RemoteFirewall {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

impl RemoteFirewall {
    /// Ask the core for its firewall object; `None` when it serves none (an older core, or one built without it): the program then keeps its stand-in
    /// and the pages say so.
    pub fn connect(rpc: &Rpc) -> Option<Arc<RemoteFirewall>> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_firewall", json!([])).ok()?;
        Some(Arc::new(RemoteFirewall { rpc: rpc.clone(), obj }))
    }

    /// The UI's end of an object the core handed out (`obj`).
    pub fn from_object(rpc: &Rpc, obj: u64) -> Arc<RemoteFirewall> {
        Arc::new(RemoteFirewall { rpc: rpc.clone(), obj })
    }

    fn ask<T: serde::de::DeserializeOwned>(&self, method: &str, args: Value) -> Result<T, String> {
        self.rpc.call::<T>(IFACE, self.obj, method, args)
    }
}

impl FirewallApi for RemoteFirewall {
    fn state(&self) -> Result<State, String> {
        self.ask("state", json!([]))
    }
    fn propose(&self, who: &str, cfg: Config) -> Result<State, String> {
        self.ask("propose", json!([who, cfg]))
    }
    fn keep(&self, who: &str) -> Result<State, String> {
        self.ask("keep", json!([who]))
    }
    fn revert(&self, who: &str, why: &str) -> Result<State, String> {
        self.ask("revert", json!([who, why]))
    }
    fn disable_now(&self, who: &str) -> Result<State, String> {
        self.ask("disable_now", json!([who]))
    }
    fn refresh_dns(&self, who: &str) -> Result<(), String> {
        self.ask::<bool>("refresh_dns", json!([who])).map(|_| ())
    }
    fn counters(&self) -> Option<(u64, u64)> {
        self.ask::<Option<(u64, u64)>>("counters", json!([])).unwrap_or(None)
    }
    fn rule_counts(&self) -> Vec<RuleCount> {
        self.ask::<Vec<RuleCount>>("rule_counts", json!([])).unwrap_or_default()
    }
    fn blocked(&self) -> Vec<Blocked> {
        self.ask::<Vec<Blocked>>("blocked", json!([])).unwrap_or_default()
    }
    fn clear_blocked(&self, who: &str) -> Result<(), String> {
        self.ask::<bool>("clear_blocked", json!([who])).map(|_| ())
    }
}

#[cfg(test)]
pub(crate) use guard::trait_methods as guard_methods;

#[cfg(test)]
mod guard {
    /// The methods of `trait`, in source order, from the text of the file that declares it.
    pub(crate) fn trait_methods(text: &str, name: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut inside = false;
        for l in text.lines() {
            if let Some(rest) = l.strip_prefix("pub trait ") {
                inside = rest.starts_with(name);
                continue;
            }
            if l == "}" {
                inside = false;
            }
            if inside {
                if let Some(rest) = l.strip_prefix("    fn ") {
                    if let Some((n, _)) = rest.split_once('(') {
                        out.push(n.to_string());
                    }
                }
            }
        }
        out
    }

    #[test]
    fn every_call_of_the_firewall_api_is_served_by_the_object_and_the_object_has_no_other() {
        let methods = trait_methods(include_str!("../../iyakki-fw/src/remote.rs"), "FirewallApi");
        assert!(methods.len() >= 10, "{methods:?}");
        let mut served: Vec<&str> = super::SERVED.to_vec();
        let mut want: Vec<&str> = methods.iter().map(String::as_str).collect();
        served.sort_unstable();
        want.sort_unstable();
        assert_eq!(served, want, "a call of the trait that the object does not serve would fall back to nothing at all");
        // and each one has an arm in the object and an override in the UI's end
        let this = include_str!("served_firewall.rs");
        for m in &methods {
            assert!(this.contains(&format!("\"{m}\" =>")), "{m} has no arm in the core's object");
            assert!(this.contains(&format!("fn {m}(&self")), "{m} has no override in the UI's end");
        }
    }

    #[test]
    fn every_change_of_the_object_has_a_rule_that_holds_the_name_to_the_account_signed_in() {
        for m in ["propose", "keep", "revert", "disable_now", "refresh_dns", "clear_blocked"] {
            assert!(crate::served_auth::RULES.iter().any(|r| r.iface == "CoreFirewall" && r.method == m && r.user == Some(0)), "CoreFirewall::{m} has no rule");
        }
    }
}
