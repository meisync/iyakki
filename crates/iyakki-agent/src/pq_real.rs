//! The core's post-quantum key exchange status and switch (F-PQ-03) and the audit of accepted connections (F-PQ-04). The counters and the switch live in
//! the shared crate `iyakki-tlsprov`; this adds who may change it and the audit. The status covers the endpoints of THIS program (the core: web service,
//! remote access, domain listener, developer mode, connector and the clients named below); a connection made by another program of the machine is that
//! program's own.
//!
//! * `status`: anybody signed in; names, on/off, counters and group names only.
//! * `set`: administrators only (the account's policy `manage_settings`); one audit line per change (`pq_set <endpoint> on|off`) and one per refusal
//!   (`pq_set_refused`, the account's name as the user and nothing else); an unknown endpoint is refused and never created.
//! * `install_audit_sink`: every accepted connection becomes one audit line `tls.group endpoint=<name> group=<name> hybrid=yes|no [downgrade=yes]` by the user
//!   `system`. Never an address, a certificate, a key or a peer name.
//! * To remove: delete this file, `AgentCore::with_pq` and the line in `corehandle.rs`; the endpoints keep offering the hybrid (the default).

use std::sync::Arc;

use iyakki_core_api::pqsec::{label_of, PqEndpoint, PqSecurity};
use iyakki_core_api::AuditSink;

/// The endpoints of the core program, listed in the status before their first connection.
pub const KNOWN: &[&str] = &["webservice", "remote", "link", "audiolink", "cloudlisten", "cloudlisten-pod", "devmode", "gitnet", "notifyhub", "geminilive", "proxy", "netscan"];

type PolicyOf = Arc<dyn Fn(&str) -> Option<iyakki_sec::policy::Policy> + Send + Sync>;

pub struct AgentPq {
    policy_of: Option<PolicyOf>,
    audit: Arc<dyn AuditSink>,
}

impl AgentPq {
    pub fn new(policy_of: Option<PolicyOf>, audit: Arc<dyn AuditSink>) -> AgentPq {
        for k in KNOWN {
            iyakki_tlsprov::register_endpoint(k);
        }
        AgentPq { policy_of, audit }
    }

    /// Send every accepted connection's record to the audit log (one sink per process; a later call replaces it).
    pub fn install_audit_sink(&self) {
        let audit = self.audit.clone();
        iyakki_tlsprov::set_audit_sink(Box::new(move |line: &str| audit.record("system", "tls.group", line.strip_prefix("tls.group ").unwrap_or(line))));
    }

    fn is_admin(&self, user: &str) -> bool {
        self.policy_of.as_ref().and_then(|f| f(user)).is_some_and(|p| p.manage_settings)
    }
}

impl PqSecurity for AgentPq {
    fn status(&self, _user: &str) -> Result<Vec<PqEndpoint>, String> {
        Ok(iyakki_tlsprov::stats()
            .into_iter()
            .map(|s| PqEndpoint { label: label_of(&s.endpoint), endpoint: s.endpoint, hybrid_offer: s.hybrid_offer, accepted: s.accepted, hybrid: s.hybrid, classical: s.classical, downgrades: s.downgrades, last_group: s.last_group })
            .collect())
    }

    fn set(&self, user: &str, endpoint: &str, on: bool) -> Result<(), String> {
        if !self.is_admin(user) {
            self.audit.record(user, "pq_set_refused", "not an administrator");
            return Err("only an administrator can switch the post-quantum key exchange".into());
        }
        if iyakki_tlsprov::stat(endpoint).is_none() {
            self.audit.record(user, "pq_set_refused", "unknown endpoint");
            return Err(format!("no endpoint is called {endpoint}"));
        }
        iyakki_tlsprov::set_hybrid(endpoint, on);
        self.audit.record(user, "pq_set", &format!("{endpoint} {}", if on { "on" } else { "off" }));
        Ok(())
    }
}

#[cfg(test)]
#[path = "pq_real_tests.rs"]
mod tests;
