//! The port of the Host name page (F-SDK-9961) and its in-memory fake. Re-exported by `ports`, so a caller names it as `ports::HostNamePort`.

use super::ports::{AreaPort, AuditLog};
use std::sync::{Arc, Mutex};

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The Host name page: the name the computer has, the name kept for the next starts, and how a new name is checked, kept and used. The real port is the
/// shell adapter's, over the same core calls the classic page used (the name rules, `system.conf`, the host's `set_hostname`).
pub trait HostNamePort: AreaPort {
    /// This page may change the machine (bare metal), not only look (a window on someone's computer).
    fn writable(&self) -> bool;
    /// The name the computer has now.
    fn now(&self) -> String;
    /// The name kept for the next starts, when there is one.
    fn kept(&self) -> Option<String>;
    /// The name a boot option fixes, when one does.
    fn locked_by(&self) -> Option<String>;
    /// The rule for a name, in words.
    fn hint(&self) -> String;
    /// A usable name (spaces around it dropped), else the sentence about what is wrong.
    fn check(&self, name: &str) -> Result<String, String>;
    /// Keep the name for the next starts.
    fn save(&self, name: &str) -> Result<(), String>;
    /// Use the name on the running system now (the core asks first on the real machine).
    fn apply(&self, name: &str) -> Result<(), String>;
}

/// The fake: a computer called `kitchen-mac` that keeps what it is told.
#[derive(Clone)]
pub struct MemHostName {
    inner: Arc<Mutex<Inner>>,
    pub audit: AuditLog,
    pub window: bool,
    admin: bool,
}

struct Inner {
    now: String,
    kept: Option<String>,
    locked: Option<String>,
    refuse_apply: Option<String>,
    /// `(name, used now)` of every name that was kept.
    done: Vec<(String, bool)>,
}

impl MemHostName {
    pub fn new(admin: bool) -> MemHostName {
        MemHostName { inner: Arc::new(Mutex::new(Inner { now: "kitchen-mac".into(), kept: Some("kitchen-mac".into()), locked: None, refuse_apply: None, done: Vec::new() })), audit: Default::default(), window: false, admin }
    }
    pub fn windowed(admin: bool) -> MemHostName {
        MemHostName { window: true, ..MemHostName::new(admin) }
    }
    /// The name is fixed by the boot option.
    pub fn lock_by(&self, name: &str) {
        lock(&self.inner).locked = Some(name.into());
    }
    /// The next `apply` is refused with this reason.
    pub fn refuse_apply(&self, why: &str) {
        lock(&self.inner).refuse_apply = Some(why.into());
    }
    /// Every name that was kept, and whether it was used at once too.
    pub fn applied(&self) -> Vec<(String, bool)> {
        lock(&self.inner).done.clone()
    }
    pub fn audited(&self) -> Vec<(String, String)> {
        lock(&self.audit).clone()
    }
}

impl AreaPort for MemHostName {
    fn is_admin(&self) -> bool {
        self.admin
    }
    fn audit(&self, a: &str, d: &str) {
        lock(&self.audit).push((a.into(), d.into()));
    }
}

impl HostNamePort for MemHostName {
    fn writable(&self) -> bool {
        !self.window
    }
    fn now(&self) -> String {
        lock(&self.inner).now.clone()
    }
    fn kept(&self) -> Option<String> {
        lock(&self.inner).kept.clone()
    }
    fn locked_by(&self) -> Option<String> {
        lock(&self.inner).locked.clone()
    }
    fn hint(&self) -> String {
        "Lower-case letters a-z, digits 0-9 and '-', up to 63 characters; it cannot start or end with '-'.".into()
    }
    fn check(&self, name: &str) -> Result<String, String> {
        let n = name.trim();
        if n.is_empty() {
            return Err("Type a name.".into());
        }
        if n.chars().any(|c| c.is_ascii_uppercase()) {
            return Err(format!("Use lower-case letters only (try \"{}\").", n.to_ascii_lowercase()));
        }
        if n.len() > 63 || n.starts_with('-') || n.ends_with('-') || !n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
            return Err(format!("Only letters a-z, digits and '-' are allowed. {}", self.hint()));
        }
        Ok(n.to_string())
    }
    fn save(&self, name: &str) -> Result<(), String> {
        let mut i = lock(&self.inner);
        i.kept = Some(name.into());
        i.done.push((name.into(), false));
        Ok(())
    }
    fn apply(&self, name: &str) -> Result<(), String> {
        let mut i = lock(&self.inner);
        if let Some(why) = i.refuse_apply.take() {
            return Err(why);
        }
        i.now = name.into();
        if let Some(last) = i.done.last_mut().filter(|l| l.0 == name) {
            last.1 = true;
        }
        Ok(())
    }
}
