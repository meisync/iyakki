//! The post-quantum key exchange of the endpoints this machine runs, as the core reports it (F-PQ-03, D-PQ-4; plan docs/development/POST-QUANTUM-PLAN.md).
//!
//! One line per endpoint ("Relay", "Remote access", "Connector", ...): does it offer the hybrid X25519MLKEM768, how many connections ended on it, how many on a
//! classical group, how many of those were a downgrade (the other side offered the hybrid and the endpoint chose another group), and the group name of the
//! last connection. NAMES AND COUNTERS ONLY: never an address, a certificate or a key. The Settings page and the chat tools `security_pq_status` (read only,
//! free) and `security_pq_set` (asks, one card) read and change it through [`PqSecurity`]; the switch is for administrators and is audited by endpoint name.
//!
//! To remove: delete this module, `Core::pq_security`, the Settings line and the two chat tools; the endpoints keep offering the hybrid (the switch default).

use serde::{Deserialize, Serialize};
use std::sync::Mutex;

/// The version of this facet (additive changes only).
pub const PQ_FACET_VERSION: u32 = 1;
/// What a core that does not report says.
pub const NO_PQ: &str = "this core does not report the key exchange of its endpoints";

/// One endpoint as the status shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PqEndpoint {
    /// The short name the switch takes (`relay`, `remote`, `link`, ...).
    pub endpoint: String,
    /// The name a person reads ("Relay", "Remote access", ...).
    pub label: String,
    /// The endpoint offers the hybrid (the switch is on; the default).
    pub hybrid_offer: bool,
    pub accepted: u64,
    pub hybrid: u64,
    pub classical: u64,
    /// Connections whose peer offered the hybrid and that ended on another group.
    pub downgrades: u64,
    /// The group name of the last connection ("X25519MLKEM768", "X25519"), none yet.
    pub last_group: Option<String>,
}

impl PqEndpoint {
    /// The Settings line: `Relay: Post-quantum key exchange: on`, with the count of fallbacks when there were any.
    pub fn line(&self) -> String {
        let mut s = format!("{}: Post-quantum key exchange: {}", self.label, if self.hybrid_offer { "on" } else { "off" });
        if self.downgrades > 0 {
            s.push_str(&format!(" (the other side did not offer it on {} connection{})", self.downgrades, if self.downgrades == 1 { "" } else { "s" }));
        }
        s
    }
}

/// The plain name of a known endpoint; an unknown one keeps its own name.
pub fn label_of(endpoint: &str) -> String {
    match endpoint {
        "relay" => "Relay",
        "remote" => "Remote access",
        "link" => "Connector",
        "audiolink" => "Audio link",
        "proxy" => "Web proxy",
        "netscan" => "Network scan",
        "webservice" => "Web service",
        "cloudlisten" => "Domains and cloud routes",
        "cloudlisten-pod" => "Cloud route pods",
        "devmode" => "Developer mode and fleet",
        "gitnet" => "Git over HTTPS",
        "notifyhub" => "Notifications",
        "geminilive" => "Voice assistant",
        other => other,
    }
    .to_string()
}

pub trait PqSecurity: Send + Sync {
    /// Every endpoint, sorted by name. Names and counters only.
    fn status(&self, _user: &str) -> Result<Vec<PqEndpoint>, String> {
        Err(NO_PQ.into())
    }
    /// Switch the hybrid offer of one endpoint on or off. Administrators only; audited by endpoint name. Takes effect for connections made after the call.
    fn set(&self, _user: &str, _endpoint: &str, _on: bool) -> Result<(), String> {
        Err(NO_PQ.into())
    }
}

/// The core that reports nothing (the quiet default of `Core::pq_security`).
#[derive(Default)]
pub struct NoPq;
impl PqSecurity for NoPq {}

/// An in-memory core for tests and the browser preview: the named endpoints, all on; the user "admin" is the only administrator (see [`FakePq::with_admins`]).
pub struct FakePq {
    admins: Vec<String>,
    eps: Mutex<Vec<PqEndpoint>>,
    audit: Mutex<Vec<String>>,
}

impl Default for FakePq {
    /// The three endpoints the Settings page is tried with (a relay, remote access, the connector).
    fn default() -> FakePq {
        FakePq::new(&["link", "relay", "remote"])
    }
}

impl FakePq {
    pub fn new(names: &[&str]) -> FakePq {
        let mut eps: Vec<PqEndpoint> = names.iter().map(|n| PqEndpoint { endpoint: n.to_string(), label: label_of(n), hybrid_offer: true, accepted: 0, hybrid: 0, classical: 0, downgrades: 0, last_group: None }).collect();
        eps.sort_by(|a, b| a.endpoint.cmp(&b.endpoint));
        FakePq { admins: vec!["admin".into()], eps: Mutex::new(eps), audit: Mutex::new(Vec::new()) }
    }

    /// The same with other administrators.
    pub fn with_admins(mut self, admins: &[&str]) -> FakePq {
        self.admins = admins.iter().map(|a| a.to_string()).collect();
        self
    }

    /// The audit lines so far (what the real core writes, by endpoint name only).
    pub fn audit(&self) -> Vec<String> {
        self.audit.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }
}

impl PqSecurity for FakePq {
    fn status(&self, _user: &str) -> Result<Vec<PqEndpoint>, String> {
        Ok(self.eps.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone())
    }

    fn set(&self, user: &str, endpoint: &str, on: bool) -> Result<(), String> {
        let mut audit = self.audit.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !self.admins.iter().any(|a| a == user) {
            audit.push(format!("pq_set_refused {user}"));
            return Err("only an administrator can switch the post-quantum key exchange".into());
        }
        let mut eps = self.eps.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let e = eps.iter_mut().find(|e| e.endpoint == endpoint).ok_or_else(|| format!("no endpoint is called {endpoint}"))?;
        e.hybrid_offer = on;
        audit.push(format!("pq_set {endpoint} {}", if on { "on" } else { "off" }));
        Ok(())
    }
}

#[cfg(test)]
#[path = "pqsec_tests.rs"]
mod tests;
