//! The port of the Security page (F-PQ-03) and its in-memory fake. Re-exported by `ports`, so a caller names it as `ports::SecurityPort`.

use super::ports::{AreaPort, AuditLog};
use std::sync::{Arc, Mutex};

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// One endpoint as the page shows it: its name, the name a person reads, whether it offers the hybrid, and the counters (names and numbers only).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PqRow {
    pub endpoint: String,
    pub label: String,
    pub on: bool,
    pub accepted: u64,
    pub hybrid: u64,
    pub classical: u64,
    /// Connections whose other side offered the hybrid and that ended on another group.
    pub downgrades: u64,
    pub last_group: Option<String>,
}

/// The Security page: the post-quantum key exchange of each endpoint. The real port is the shell adapter's, over the core's `pq_security` facet (which checks
/// the administrator and writes the audit line of a change itself).
pub trait SecurityPort: AreaPort {
    /// Every endpoint, sorted by name.
    fn rows(&self) -> Result<Vec<PqRow>, String>;
    /// Turn the hybrid offer of one endpoint on or off.
    fn set(&self, endpoint: &str, on: bool) -> Result<(), String>;
}

/// The fake: three endpoints (a relay, remote access and the connector), all on, that keep what they are told.
#[derive(Clone)]
pub struct MemSecurity {
    inner: Arc<Mutex<Vec<PqRow>>>,
    pub audit: AuditLog,
    admin: bool,
}

impl MemSecurity {
    pub fn new(admin: bool) -> MemSecurity {
        let row = |e: &str, l: &str| PqRow { endpoint: e.into(), label: l.into(), on: true, accepted: 0, hybrid: 0, classical: 0, downgrades: 0, last_group: None };
        MemSecurity { inner: Arc::new(Mutex::new(vec![row("link", "Connector"), row("relay", "Relay"), row("remote", "Remote access")])), audit: Default::default(), admin }
    }
    /// Give one endpoint counters: accepted, on the hybrid, on a classical group, downgrades and the last group name.
    pub fn set_counts(&self, endpoint: &str, accepted: u64, hybrid: u64, classical: u64, downgrades: u64, last: &str) {
        if let Some(r) = lock(&self.inner).iter_mut().find(|r| r.endpoint == endpoint) {
            (r.accepted, r.hybrid, r.classical, r.downgrades, r.last_group) = (accepted, hybrid, classical, downgrades, Some(last.into()));
        }
    }
    pub fn audited(&self) -> Vec<(String, String)> {
        lock(&self.audit).clone()
    }
}

impl AreaPort for MemSecurity {
    fn is_admin(&self) -> bool {
        self.admin
    }
    fn audit(&self, a: &str, d: &str) {
        lock(&self.audit).push((a.into(), d.into()));
    }
}

impl SecurityPort for MemSecurity {
    fn rows(&self) -> Result<Vec<PqRow>, String> {
        Ok(lock(&self.inner).clone())
    }
    fn set(&self, endpoint: &str, on: bool) -> Result<(), String> {
        if !self.admin {
            return Err("only an administrator can switch the post-quantum key exchange".into());
        }
        let mut rows = lock(&self.inner);
        let r = rows.iter_mut().find(|r| r.endpoint == endpoint).ok_or_else(|| format!("no endpoint is called {endpoint}"))?;
        r.on = on;
        Ok(())
    }
}
