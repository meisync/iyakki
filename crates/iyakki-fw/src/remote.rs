//! The core's firewall as the UI program sees it (F-SPLIT-10, docs/development/UI-OS-SPLIT-PLAN.md).
//!
//! The firewall engine (the rules in the kernel, the settings file, the 60 s Keep, the timers) lives in the core, once. The UI program holds a MIRROR:
//! an [`crate::Engine`] with [`crate::Engine::set_remote`], which never touches the kernel or the file. A change it is asked for goes to the core through
//! [`FirewallApi`] and the core's answer is the new [`State`]; the pages read the mirror as they would read an engine of their own. A poll of the program
//! ([`crate::service::start_mirror`]) keeps the mirror and the blocked-connection log current between changes.
//!
//! [`LocalFirewall`] is the core's end: the trait over the core's own engine and log. The UI socket (`iyakki-ui-rpc`) serves it to the signed-in person
//! of one connection only (every change an administrator's, every one audited), and `RemoteFirewall` over there implements the same trait.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::blocked::{BlockLog, Blocked};
use crate::engine::Status;
use crate::model::{Config, Resolved};
use crate::ruleset::{Ctx, RuleCount};
use crate::service::Handle;

/// The version of [`State`]. Fields are only added (with a default); a core and a program that disagree say so in words and the page changes nothing.
pub const STATE_VERSION: u32 = 1;

/// Everything the pages read from the engine, as data.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct State {
    pub version: u32,
    pub cfg: Config,
    pub resolved: Resolved,
    pub warnings: BTreeMap<String, String>,
    /// A change waiting for Keep: when it is taken back (unix seconds) and the settings it will be taken back to.
    pub pending: Option<(i64, Config)>,
    pub installed: bool,
    pub status: Status,
    pub last_error: Option<String>,
    pub boot_off: bool,
    pub events: Vec<String>,
    pub ctx: Ctx,
    pub booted: bool,
}

/// What the program may ask of the core's firewall. A call that changes something names the person; the core holds the name to the account signed in
/// on the connection and answers for administrators only.
pub trait FirewallApi: Send + Sync {
    fn state(&self) -> Result<State, String>;
    fn propose(&self, who: &str, cfg: Config) -> Result<State, String>;
    fn keep(&self, who: &str) -> Result<State, String>;
    fn revert(&self, who: &str, why: &str) -> Result<State, String>;
    fn disable_now(&self, who: &str) -> Result<State, String>;
    fn refresh_dns(&self, who: &str) -> Result<(), String>;
    /// (packets, bytes) the rules blocked; `None` when the rules are not in force.
    fn counters(&self) -> Option<(u64, u64)>;
    fn rule_counts(&self) -> Vec<RuleCount>;
    /// The last blocked attempts, newest first.
    fn blocked(&self) -> Vec<Blocked>;
    fn clear_blocked(&self, who: &str) -> Result<(), String>;
}

/// The core's end: the trait over the core's own engine and blocked-connection log.
pub struct LocalFirewall {
    handle: Handle,
    log: Arc<BlockLog>,
}

impl LocalFirewall {
    pub fn new(handle: Handle, log: Arc<BlockLog>) -> LocalFirewall {
        LocalFirewall { handle, log }
    }

    /// The firewall of this process.
    pub fn global() -> LocalFirewall {
        LocalFirewall::new(Handle::Global, crate::service::block_log())
    }
}

impl FirewallApi for LocalFirewall {
    fn state(&self) -> Result<State, String> {
        Ok(self.handle.lock().state())
    }
    fn propose(&self, who: &str, cfg: Config) -> Result<State, String> {
        let mut e = self.handle.lock();
        e.propose(cfg, who)?;
        Ok(e.state())
    }
    fn keep(&self, who: &str) -> Result<State, String> {
        let mut e = self.handle.lock();
        e.keep(who)?;
        Ok(e.state())
    }
    fn revert(&self, who: &str, why: &str) -> Result<State, String> {
        let mut e = self.handle.lock();
        e.revert(&format!("{who}: {why}"))?;
        Ok(e.state())
    }
    fn disable_now(&self, who: &str) -> Result<State, String> {
        let mut e = self.handle.lock();
        e.disable_now(who)?;
        Ok(e.state())
    }
    fn refresh_dns(&self, _who: &str) -> Result<(), String> {
        self.handle.lock().request_dns_refresh();
        Ok(())
    }
    fn counters(&self) -> Option<(u64, u64)> {
        self.handle.lock().counters()
    }
    fn rule_counts(&self) -> Vec<RuleCount> {
        self.handle.lock().rule_counts()
    }
    fn blocked(&self) -> Vec<Blocked> {
        self.log.recent()
    }
    fn clear_blocked(&self, _who: &str) -> Result<(), String> {
        self.log.clear();
        Ok(())
    }
}
