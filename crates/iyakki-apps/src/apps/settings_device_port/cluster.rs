//! The part of `settings_device_port.rs` that belongs to the `cluster` area (wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md): its ports, their
//! real implementations and their fakes. Moved as it was; the parent re-exports it, so every old path still works.

use super::*;

// ---- Dev cluster ---------------------------------------------------------------------------------------------------------------------

/// What the Dev cluster page asks: the managed k3s cluster, the vault, the download streamer, the person's role and read policy, whether a
/// program is on the path, the audit sink for the supervisor, and the two panels that are built from the real services (Platform
/// services and Clusters: the fake has none, and the page then says they are not available).
pub(crate) trait DevClusterPort: UserPort {
    fn k3sdev(&self) -> std::sync::Arc<dyn iyakki_agent_api::DevCluster>;
    fn vault(&self) -> std::sync::Arc<dyn iyakki_agent_api::VaultRead>;
    fn streamer(&self) -> Option<std::sync::Arc<dyn iyakki_proxy::Streamer>>;
    fn role(&self) -> iyakki_sec::policy::Role;
    /// The person's account may read this path.
    fn allows_read(&self, path: &str) -> bool;
    /// A program is found on the path (`podman`, `docker`).
    fn on_path(&self, program: &str) -> bool;
    fn b5(&self) -> std::sync::Arc<dyn iyakki_agent_api::ServicesFacetB5>;
    /// Where the supervisor writes its audit lines: (user, action, detail).
    fn audit_sink(&self) -> std::sync::Arc<dyn Fn(&str, &str, &str) + Send + Sync>;
    /// The platform services of this person, run through `run` against `env`, and the handles its panel needs.
    fn platform(&self, run: std::sync::Arc<dyn iyakki_shared::wsexec::Runner>, env: iyakki_shared::devcluster::Env) -> Option<(std::sync::Arc<dyn iyakki_agent_api::PlatformApi>, iyakki_agent_api::PlatformHandles)>;
    /// The registry of local and remote clusters.
    fn fleet(&self) -> Option<std::sync::Arc<dyn iyakki_agent_api::FleetApi>>;
}

impl DevClusterPort for AppCx {
    fn k3sdev(&self) -> std::sync::Arc<dyn iyakki_agent_api::DevCluster> {
        iyakki_chatrun::apps::RunCx::k3sdev(&self.0)
    }
    fn vault(&self) -> std::sync::Arc<dyn iyakki_agent_api::VaultRead> {
        iyakki_chatrun::apps::RunCx::vault(&self.0)
    }
    fn streamer(&self) -> Option<std::sync::Arc<dyn iyakki_proxy::Streamer>> {
        iyakki_chatrun::apps::RunCx::streamer(&self.0)
    }
    fn role(&self) -> iyakki_sec::policy::Role {
        self.session.role
    }
    fn allows_read(&self, path: &str) -> bool {
        self.session.policy.allows_read(&self.session.user, path)
    }
    fn on_path(&self, program: &str) -> bool {
        self.agent.wsexec_on_path(program)
    }
    fn b5(&self) -> std::sync::Arc<dyn iyakki_agent_api::ServicesFacetB5> {
        iyakki_chatrun::apps::RunCx::b5(&self.0)
    }
    fn audit_sink(&self) -> std::sync::Arc<dyn Fn(&str, &str, &str) + Send + Sync> {
        let audit = self.audit.clone();
        std::sync::Arc::new(move |u, a, d| audit.record(u, a, d))
    }
    fn platform(&self, run: std::sync::Arc<dyn iyakki_shared::wsexec::Runner>, env: iyakki_shared::devcluster::Env) -> Option<(std::sync::Arc<dyn iyakki_agent_api::PlatformApi>, iyakki_agent_api::PlatformHandles)> {
        Some((crate::apps::platform_services::platform_for(self, run, env), self.platform_handles()))
    }
    fn fleet(&self) -> Option<std::sync::Arc<dyn iyakki_agent_api::FleetApi>> {
        Some(self.services.fleet() as std::sync::Arc<dyn iyakki_agent_api::FleetApi>)
    }
}

/// A made-up cluster supervisor: it keeps the installed state in memory and records what was asked of it.
#[cfg(test)]
pub(crate) struct FakeCluster {
    layout: iyakki_shared::k3sdev::Layout,
    pub installed: std::sync::Mutex<Option<iyakki_shared::k3sdev::State>>,
    pub autostart: std::sync::atomic::AtomicBool,
    pub fixed_ip: std::sync::atomic::AtomicBool,
    pub offline: std::sync::atomic::AtomicBool,
    pub calls: std::sync::Mutex<Vec<String>>,
    pub refuse: std::sync::Mutex<Option<String>>,
    pub log: std::sync::Mutex<String>,
    /// The plan `upgrade_plan` finds (none: the cluster already runs the latest release).
    pub upgrade_to: std::sync::Mutex<Option<iyakki_shared::k3sdev::Plan>>,
}

/// A transport that has no network: it only says so. Handed out by the fake when a test turns downloads on.
#[cfg(test)]
pub(crate) struct NoNet;
#[cfg(test)]
impl iyakki_proxy::Streamer for NoNet {
    fn open(&self, _url: &str, _headers: &[(String, String)]) -> Result<iyakki_proxy::StreamHead, String> {
        Err("no network in a test".into())
    }
}

/// The services of the fake, with one answer for the setup lookup (what the vendor's release says).
#[cfg(test)]
pub(crate) struct LookupB5(pub Option<iyakki_shared::k3sdev::Plan>);
#[cfg(test)]
impl iyakki_agent_api::ServicesFacetB5 for LookupB5 {
    fn k3s_lookup(&self, _st: &dyn iyakki_proxy::Streamer, _layout: &iyakki_shared::k3sdev::Layout, _backend: iyakki_shared::k3sdev::Backend, _registry: &str, _inst: Option<&iyakki_shared::k3sdev::Instance>) -> Result<iyakki_shared::k3sdev::Plan, String> {
        self.0.clone().ok_or_else(|| "The k3s release could not be looked up.".to_string())
    }
}

#[cfg(test)]
impl FakeCluster {
    pub(crate) fn new(dir: &std::path::Path) -> FakeCluster {
        FakeCluster {
            layout: iyakki_shared::k3sdev::Layout::new(dir),
            installed: Default::default(),
            autostart: false.into(),
            fixed_ip: false.into(),
            offline: false.into(),
            calls: Default::default(),
            refuse: Default::default(),
            log: Default::default(),
            upgrade_to: Default::default(),
        }
    }
    fn note(&self, what: &str) -> Result<(), String> {
        self.calls.lock().unwrap().push(what.to_string());
        match self.refuse.lock().unwrap().clone() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
    pub(crate) fn called(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

#[cfg(test)]
impl iyakki_agent_api::DevCluster for FakeCluster {
    fn layout(&self) -> &iyakki_shared::k3sdev::Layout {
        &self.layout
    }
    fn installed(&self) -> Option<iyakki_shared::k3sdev::State> {
        self.installed.lock().unwrap().clone()
    }
    fn state(&self) -> iyakki_shared::k3sdev::Svc {
        iyakki_shared::k3sdev::Svc::Stopped
    }
    fn health(&self) -> iyakki_shared::k3sdev::Health {
        iyakki_shared::k3sdev::Health::default()
    }
    fn install(&self, _plan: &iyakki_shared::k3sdev::Plan, _st: &dyn iyakki_proxy::Streamer, _user: &str) -> Result<(), String> {
        self.note("install")
    }
    fn uninstall(&self, _typed: &str, _user: &str) -> Result<(), String> {
        self.note("uninstall")
    }
    fn stop(&self, _user: &str) -> Result<(), String> {
        self.note("stop")
    }
    fn start(self: std::sync::Arc<Self>, _user: &str) -> Result<(), String> {
        self.note("start")
    }
    fn restart(self: std::sync::Arc<Self>, _user: &str) -> Result<(), String> {
        self.note("restart")
    }
    fn upgrade(self: std::sync::Arc<Self>, _plan: &iyakki_shared::k3sdev::Plan, _st: &dyn iyakki_proxy::Streamer, _user: &str) -> Result<(), String> {
        self.note("upgrade")
    }
    fn upgrade_plan(&self, _st: &dyn iyakki_proxy::Streamer) -> Result<Option<iyakki_shared::k3sdev::Plan>, String> {
        Ok(self.upgrade_to.lock().unwrap().clone())
    }
    fn reset(&self, _typed: &str, _user: &str) -> Result<(), String> {
        self.note("reset")
    }
    fn refresh_health(&self) -> iyakki_shared::k3sdev::Health {
        iyakki_shared::k3sdev::Health::default()
    }
    fn situation(&self) -> iyakki_shared::k3sdev::Situation {
        iyakki_shared::k3sdev::Situation::Free { problems: Vec::new() }
    }
    fn describe(&self, _plan: &iyakki_shared::k3sdev::Plan) -> String {
        "a made-up plan".into()
    }
    fn log_tail(&self, _lines: usize) -> String {
        self.log.lock().unwrap().clone()
    }
    fn take_alerts(&self) -> Vec<iyakki_shared::k3sdev::Alert> {
        Vec::new()
    }
    fn set_audit(&self, _f: std::sync::Arc<dyn Fn(&str, &str, &str) + Send + Sync>) {}
    fn set_fixed_node_ip(&self, on: bool, _user: &str) -> Result<(), String> {
        self.note(&format!("fixed ip {on}"))?;
        self.fixed_ip.store(on, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }
    fn fixed_node_ip_enabled(&self) -> bool {
        self.fixed_ip.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn set_autostart(&self, on: bool, _user: &str) -> Result<(), String> {
        self.note(&format!("autostart {on}"))?;
        self.autostart.store(on, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }
    fn set_offline_on_purpose(&self, on: bool, _user: &str) -> Result<(), String> {
        self.note(&format!("offline {on}"))?;
        self.offline.store(on, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }
    fn offline_on_purpose(&self) -> bool {
        self.offline.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn kubectl(&self, _args: &[&str]) -> iyakki_shared::wsexec::Out {
        iyakki_shared::wsexec::Out::default()
    }
    fn modelhost_kube(self: std::sync::Arc<Self>) -> std::sync::Arc<dyn iyakki_shared::modelhost::Kube + Send + Sync> {
        self
    }
    fn kubectl_reader(self: std::sync::Arc<Self>) -> std::sync::Arc<dyn iyakki_shared::kubectl::Kubectl> {
        self
    }
    fn kubectl_cap(&self, _args: &[&str], _cap: usize) -> iyakki_shared::wsexec::Out {
        iyakki_shared::wsexec::Out::default()
    }
}

#[cfg(test)]
impl iyakki_shared::kubectl::Kubectl for FakeCluster {
    fn kubectl(&self, _args: &[&str]) -> Result<String, String> {
        Ok(String::new())
    }
}

#[cfg(test)]
impl iyakki_shared::modelhost::Kube for FakeCluster {
    fn kubectl(&self, _args: &[&str]) -> iyakki_shared::wsexec::Out {
        iyakki_shared::wsexec::Out::default()
    }
}

/// A made-up vault: the names of the system and per-person entries, in memory.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct FakeVault {
    pub system: std::sync::Mutex<Vec<String>>,
    pub user: std::sync::Mutex<Vec<(String, String)>>,
}

#[cfg(test)]
impl iyakki_agent_api::VaultRead for FakeVault {
    fn system_names(&self) -> Result<Vec<String>, iyakki_shared::vault::VaultError> {
        Ok(self.system.lock().unwrap().clone())
    }
    fn system_set(&self, name: &str, _value: &str) -> Result<(), iyakki_shared::vault::VaultError> {
        self.system.lock().unwrap().push(name.to_string());
        Ok(())
    }
    fn system_delete(&self, name: &str) -> Result<(), iyakki_shared::vault::VaultError> {
        self.system.lock().unwrap().retain(|n| n != name);
        Ok(())
    }
    fn user_names(&self, user: &str) -> Result<Vec<String>, iyakki_shared::vault::VaultError> {
        Ok(self.user.lock().unwrap().iter().filter(|(u, _)| u == user).map(|(_, n)| n.clone()).collect())
    }
    fn user_set(&self, user: &str, name: &str, _value: &str) -> Result<(), iyakki_shared::vault::VaultError> {
        self.user.lock().unwrap().push((user.to_string(), name.to_string()));
        Ok(())
    }
    fn user_get(&self, _user: &str, _name: &str) -> Result<zeroize::Zeroizing<String>, iyakki_shared::vault::VaultError> {
        Ok(zeroize::Zeroizing::new(String::new()))
    }
    fn user_delete(&self, user: &str, name: &str) -> Result<(), iyakki_shared::vault::VaultError> {
        self.user.lock().unwrap().retain(|(u, n)| !(u == user && n == name));
        Ok(())
    }
    fn user_vault_unlocked(&self, _user: &str) -> bool {
        true
    }
    fn reset_user_vault(&self, _user: &str) -> Result<(), String> {
        Ok(())
    }
    fn answer_secret_request(&self, _user: &str, _id: &str, _name: &str, _value: &str) -> Result<String, String> {
        Ok(String::new())
    }
    fn cancel_secret_request(&self, _user: &str, _id: &str) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(test)]
impl DevClusterPort for FakeDevicePort {
    fn k3sdev(&self) -> std::sync::Arc<dyn iyakki_agent_api::DevCluster> {
        self.cluster.clone()
    }
    fn vault(&self) -> std::sync::Arc<dyn iyakki_agent_api::VaultRead> {
        self.vault_names.clone()
    }
    fn streamer(&self) -> Option<std::sync::Arc<dyn iyakki_proxy::Streamer>> {
        if self.net_on.load(std::sync::atomic::Ordering::SeqCst) { Some(std::sync::Arc::new(NoNet)) } else { None }
    }
    fn role(&self) -> iyakki_sec::policy::Role {
        if self.is_admin() { iyakki_sec::policy::Role::Admin } else { iyakki_sec::policy::Role::User }
    }
    fn allows_read(&self, _path: &str) -> bool {
        true
    }
    fn on_path(&self, program: &str) -> bool {
        self.programs.lock().unwrap().iter().any(|p| p == program)
    }
    fn b5(&self) -> std::sync::Arc<dyn iyakki_agent_api::ServicesFacetB5> {
        // the fake has no services but the setup lookup, which answers what a test put in `lookup`
        std::sync::Arc::new(LookupB5(self.lookup.lock().unwrap().clone()))
    }
    fn audit_sink(&self) -> std::sync::Arc<dyn Fn(&str, &str, &str) + Send + Sync> {
        std::sync::Arc::new(|_, _, _| {})
    }
    fn platform(&self, _run: std::sync::Arc<dyn iyakki_shared::wsexec::Runner>, _env: iyakki_shared::devcluster::Env) -> Option<(std::sync::Arc<dyn iyakki_agent_api::PlatformApi>, iyakki_agent_api::PlatformHandles)> {
        None
    }
    fn fleet(&self) -> Option<std::sync::Arc<dyn iyakki_agent_api::FleetApi>> {
        None
    }
}
