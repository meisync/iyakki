//! Settings, VPN and Settings, SSH tunnels over the UI socket (KI-3971).
//!
//! The two managers (`ServicesFacetB3::vpn_manager`, `ServicesFacetB4::ssh_tunnels`) take the person's name and an audit callback, and so were
//! not served: the proxy kept the trait's default and every call of the panels answered `unavailable: this core does not serve this call`
//! (Import file, Add, Save). Here the UI sends only the person's NAME; the core hands out its own shared manager of that person with its own
//! audit line, and the object it serves is wrapped by a guard:
//!
//! * a call that changes something (import, settings, switch, remove, trust, save, test, retry, helper, login) is refused unless the core's own
//!   accounts say the person may manage the settings (the UI's word is never used; the check is made at every call, so a changed role counts);
//! * `import_file` (the VPN panel's Import file) is judged by the person's file rules in the core and the core opens the file itself: the UI sends
//!   a path, never bytes it read, and the manager refuses a path outside the person's own folder, a file over 256 KB and anything that is not a
//!   regular file. A WireGuard file that carries `PostUp`, `PreUp`, `PostDown` or `PreDown` (a script that would run as the system) is refused by
//!   the parser, in words that quote no value of the file;
//! * private keys never cross: the manager keeps them in the person's vault and answers only public lines and fingerprints.

#![allow(non_snake_case)] // the generator names the hand-written entry points c_<Trait>_<method> and s_<Trait>_<method>
use std::path::Path;
use std::sync::Arc;

use iyakki_agent_api::facets_b3::{AuditLine, VpnManager};
use iyakki_agent_api::facets_b4::{AuditLineB4, SshTunnels};
use iyakki_agent_api::AccountsApi;
use iyakki_shared::vpn_mgr::{Imported as VpnImported, Row as VpnRow, Status as VpnStatus, Summary as VpnSummary};
use iyakki_vpn::profile::{Profile, Settings as VpnSettings};
use serde_json::{json, Value};

use crate::served::NOT_SERVED;
use crate::{de, ser, Obj, Registry, RemoteSshTunnels, RemoteVpnManager};

/// What a person who may not manage the settings is told.
const ADMINS_ONLY: &str = "Only administrators can change this.";

// ---------------------------------------------------------------------------------------------------------------- the UI's end

pub(crate) fn c_ServicesFacetB3_vpn_manager(s: &crate::RemoteServicesFacetB3, user: &str, _audit: AuditLine) -> Arc<dyn VpnManager> {
    match s.rpc.call::<u64>("ServicesFacetB3", s.obj, "vpn_manager", json!([user])) {
        Ok(id) => Arc::new(RemoteVpnManager::new(s.rpc.clone(), id)),
        Err(_) => Arc::new(RemoteVpnManager::new(s.rpc.clone(), u64::MAX)),
    }
}

pub(crate) fn c_ServicesFacetB4_ssh_tunnels(s: &crate::RemoteServicesFacetB4, user: &str, _audit: AuditLineB4) -> Arc<dyn SshTunnels> {
    match s.rpc.call::<u64>("ServicesFacetB4", s.obj, "ssh_tunnels", json!([user])) {
        Ok(id) => Arc::new(RemoteSshTunnels::new(s.rpc.clone(), id)),
        Err(_) => Arc::new(RemoteSshTunnels::new(s.rpc.clone(), u64::MAX)),
    }
}

// ---------------------------------------------------------------------------------------------------------------- the core's end

/// The core's audit line, or a line that goes nowhere when this host was given none.
fn audit_of(reg: &Registry<'_>) -> Arc<dyn Fn(&str, &str) + Send + Sync> {
    match reg.side().audit {
        Some(a) => a,
        None => Arc::new(|_: &str, _: &str| {}),
    }
}

pub(crate) fn s_ServicesFacetB3_vpn_manager(t: &Arc<dyn iyakki_agent_api::ServicesFacetB3>, reg: &Registry<'_>, a: Value) -> Result<Value, String> {
    let (user,): (String,) = de(a)?;
    let accounts = reg.side().accounts.ok_or_else(|| Registry::missing("accounts"))?;
    let inner = t.vpn_manager(&user, audit_of(reg));
    let guard = VpnGuard { inner, user, accounts, scope: reg.side().file_scope };
    ser(&reg.add(Obj::VpnManager(Arc::new(guard))))
}

pub(crate) fn s_ServicesFacetB4_ssh_tunnels(t: &Arc<dyn iyakki_agent_api::ServicesFacetB4>, reg: &Registry<'_>, a: Value) -> Result<Value, String> {
    let (user,): (String,) = de(a)?;
    let accounts = reg.side().accounts.ok_or_else(|| Registry::missing("accounts"))?;
    let inner = t.ssh_tunnels(&user, audit_of(reg));
    ser(&reg.add(Obj::SshTunnels(Arc::new(SshGuard { inner, user, accounts }))))
}

/// Whether the core's own accounts let `user` manage the settings (read again at every call).
fn may_manage(accounts: &Arc<dyn AccountsApi>, user: &str) -> bool {
    accounts.get_public(user).is_some_and(|r| r.policy().manage_settings)
}

/// The VPN manager of one person as the UI may use it.
pub(crate) struct VpnGuard {
    pub(crate) inner: Arc<dyn VpnManager>,
    pub(crate) user: String,
    pub(crate) accounts: Arc<dyn AccountsApi>,
    pub(crate) scope: Option<Arc<dyn iyakki_core_api::FileScope>>,
}

impl VpnGuard {
    fn admin(&self) -> Result<(), String> {
        if may_manage(&self.accounts, &self.user) {
            Ok(())
        } else {
            Err(ADMINS_ONLY.into())
        }
    }
}

impl VpnManager for VpnGuard {
    fn profiles(&self) -> Vec<Profile> {
        self.inner.profiles()
    }
    fn get(&self, id: &str) -> Option<Profile> {
        self.inner.get(id)
    }
    fn is_enabled(&self, id: &str) -> bool {
        self.inner.is_enabled(id)
    }
    fn rows(&self) -> Vec<VpnRow> {
        self.inner.rows()
    }
    fn summary(&self) -> Option<VpnSummary> {
        self.inner.summary()
    }
    fn guard_line(&self) -> Option<String> {
        self.inner.guard_line()
    }
    fn status(&self, id: &str) -> VpnStatus {
        self.inner.status(id)
    }
    fn import(&self, name: &str, input: &[u8]) -> Result<VpnImported, String> {
        self.admin()?;
        self.inner.import(name, input)
    }
    fn import_file(&self, name: &str, path: &str) -> Result<VpnImported, String> {
        self.admin()?;
        // the person's file rules of the core come first; the manager then opens the file itself, inside the person's folder only
        if let Some(scope) = &self.scope {
            let policy = self.accounts.get_public(&self.user).map(|r| r.policy()).ok_or_else(|| format!("{NOT_SERVED}: there is no account {}", self.user))?;
            scope.check_read(&policy, &self.user, Path::new(path.trim())).map_err(|_| "That file is not one this account may read.".to_string())?;
        }
        self.inner.import_file(name, path)
    }
    fn set_settings(&self, id: &str, settings: VpnSettings, now: u64) -> Result<Profile, String> {
        self.admin()?;
        self.inner.set_settings(id, settings, now)
    }
    fn set_enabled(&self, id: &str, on: bool, now: u64) -> Result<Profile, String> {
        self.admin()?;
        self.inner.set_enabled(id, on, now)
    }
    fn remove(&self, id: &str) -> Result<Vec<String>, String> {
        self.admin()?;
        self.inner.remove(id)
    }
    fn retry(&self, id: &str, now: u64) {
        if self.admin().is_ok() {
            self.inner.retry(id, now)
        }
    }
    fn tick(&self, now: u64) {
        if self.admin().is_ok() {
            self.inner.tick(now)
        }
    }
    fn ensure_supervised(&self) {
        if self.admin().is_ok() {
            self.inner.ensure_supervised()
        }
    }
    fn helper_on(&self) -> Option<bool> {
        self.inner.helper_on()
    }
    fn set_credentials(&self, id: &str, user: &str, pass: &str) -> Result<(), String> {
        self.admin()?;
        self.inner.set_credentials(id, user, pass)
    }
    fn has_credentials(&self, id: &str) -> bool {
        self.inner.has_credentials(id)
    }
    fn set_helper(&self, on: bool) -> Result<(), String> {
        self.admin()?;
        self.inner.set_helper(on)
    }
    fn log(&self, id: &str) -> Vec<String> {
        self.inner.log(id)
    }
}

/// The SSH tunnels of one person as the UI may use them.
pub(crate) struct SshGuard {
    pub(crate) inner: Arc<dyn SshTunnels>,
    pub(crate) user: String,
    pub(crate) accounts: Arc<dyn AccountsApi>,
}

impl SshGuard {
    fn admin(&self) -> Result<(), String> {
        if may_manage(&self.accounts, &self.user) {
            Ok(())
        } else {
            Err(ADMINS_ONLY.into())
        }
    }
}

impl SshTunnels for SshGuard {
    fn tunnels(&self) -> Vec<iyakki_shared::sshtunnel::Tunnel> {
        self.inner.tunnels()
    }
    fn get(&self, id: &str) -> Option<iyakki_shared::sshtunnel::Tunnel> {
        self.inner.get(id)
    }
    fn rows(&self) -> Vec<iyakki_shared::sshtunnel_mgr::Row> {
        self.inner.rows()
    }
    fn save(&self, t: iyakki_shared::sshtunnel::Tunnel, new_key: bool) -> Result<iyakki_shared::sshtunnel::Tunnel, String> {
        self.admin()?;
        self.inner.save(t, new_key)
    }
    fn set_enabled(&self, id: &str, on: bool) -> Result<iyakki_shared::sshtunnel::Tunnel, String> {
        self.admin()?;
        self.inner.set_enabled(id, on)
    }
    fn retry(&self, id: &str) {
        if self.admin().is_ok() {
            self.inner.retry(id)
        }
    }
    fn remove(&self, id: &str) -> Result<Vec<String>, String> {
        self.admin()?;
        self.inner.remove(id)
    }
    fn trust(&self, host: &str, port: u16, fingerprint: &str) -> Result<String, String> {
        self.admin()?;
        self.inner.trust(host, port, fingerprint)
    }
    fn tick(&self, now: u64) {
        if self.admin().is_ok() {
            self.inner.tick(now)
        }
    }
    fn ensure_supervised(&self) {
        if self.admin().is_ok() {
            self.inner.ensure_supervised()
        }
    }
    fn test(&self, id: &str, now: u64) -> iyakki_shared::sshtunnel_mgr::TestReport {
        match self.admin() {
            Ok(()) => self.inner.test(id, now),
            Err(e) => iyakki_shared::sshtunnel_mgr::TestReport { ok: false, lines: vec![e], untrusted: Vec::new() },
        }
    }
    fn key_info(&self, id: &str) -> Option<iyakki_shared::gitkeys::KeyInfo> {
        self.inner.key_info(id)
    }
    fn key_ids(&self) -> Vec<String> {
        self.inner.key_ids()
    }
    fn log(&self, id: &str) -> Vec<String> {
        self.inner.log(id)
    }
}
