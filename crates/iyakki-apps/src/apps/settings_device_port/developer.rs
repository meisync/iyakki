//! The part of `settings_device_port.rs` that belongs to the `developer` area (wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md): its ports, their
//! real implementations and their fakes. Moved as it was; the parent re-exports it, so every old path still works.

use super::*;

// ---- USB-C direct link ---------------------------------------------------------------------------------------------------------------

/// What the USB-C page asks: the direct-link engine (words in, the outputs of the check list out; `None` when this core has none). The page never holds the
/// machine (`Env`): the sockets, the Thunderbolt key store and the pairing are the core's (KI-1097).
pub(crate) trait UsbcPort: UserPort {
    fn direct_link_engine(&self) -> Option<std::sync::Arc<dyn iyakki_shared::directlink::engine::LinkEngine>>;
}

impl UsbcPort for AppCx {
    fn direct_link_engine(&self) -> Option<std::sync::Arc<dyn iyakki_shared::directlink::engine::LinkEngine>> {
        let home = AppCx::data_dir(self).join("devmode").join("client").join(&self.session.user);
        crate::agent().direct_link_b8().engine(AppCx::data_dir(self), &home)
    }
}

// ---- Developer mode ------------------------------------------------------------------------------------------------------------------

/// What the Developer page asks: the person's policy (every developer-mode call names it), the developer-mode service, the WASM tile
/// switch, the UI socket and resume switches of the core, and the machine's addresses. The WASM switch is kept in the settings file.
pub(crate) trait DeveloperPort: UsbcPort + SettingsDataPort {
    fn policy(&self) -> iyakki_sec::policy::Policy;
    fn devmode(&self) -> std::sync::Arc<dyn iyakki_agent_api::DevModeApi>;
    fn wasm_tiles_enabled(&self) -> bool;
    fn ui_socket_enabled(&self) -> bool;
    fn set_ui_socket(&self, on: bool) -> Result<String, String>;
    /// Whether this page can switch the socket at all: the page of the UI program cannot (it talks over the socket), and says so.
    fn ui_socket_switchable(&self) -> bool {
        true
    }
    fn resume_switch_on(&self) -> bool;
    fn set_resume_switch(&self, on: bool) -> Result<(), String>;
    /// (interface, address) of the machine.
    fn ipv4_addresses(&self) -> Vec<(String, String)>;
}

impl DeveloperPort for AppCx {
    fn policy(&self) -> iyakki_sec::policy::Policy {
        self.session.policy.clone()
    }
    fn devmode(&self) -> std::sync::Arc<dyn iyakki_agent_api::DevModeApi> {
        crate::agent().host_probe().devmode(AppCx::data_dir(self))
    }
    fn wasm_tiles_enabled(&self) -> bool {
        self.storeapi().wasm_tiles_enabled()
    }
    fn ui_socket_enabled(&self) -> bool {
        self.core.ui_socket().enabled()
    }
    fn set_ui_socket(&self, on: bool) -> Result<String, String> {
        self.core.ui_socket().set_enabled(on)
    }
    fn ui_socket_switchable(&self) -> bool {
        self.core.ui_socket().switchable_here()
    }
    fn resume_switch_on(&self) -> bool {
        self.core.session_resume().switch_on()
    }
    fn set_resume_switch(&self, on: bool) -> Result<(), String> {
        self.core.session_resume().set_switch(on)
    }
    fn ipv4_addresses(&self) -> Vec<(String, String)> {
        self.os.net().ipv4_addresses().unwrap_or_default()
    }
}

// ---- Git and SSH keys ----------------------------------------------------------------------------------------------------------------

/// What the Git page asks: the person's keys and connections (`GitKeys` on their vault), what their account may read and reach, the
/// environment of the connection wizard, and the Gitea quick install. It also opens the Platform services page (a dev-cluster call).
pub(crate) trait GitPort: DevClusterPort {
    /// This person's key store, connections and known hosts.
    fn git_keys(&self) -> iyakki_shared::gitkeys::GitKeys;
    /// The person's account may read this file.
    fn may_read(&self, path: &str) -> bool;
    /// The person's account may reach this host (the network policy).
    fn may_reach(&self, host: &str) -> bool;
    /// What the connection wizard works with (`http` is a test's own answer for the host's API).
    fn wizard_env(&self, keys: std::sync::Arc<iyakki_shared::gitkeys::GitKeys>, http: Option<std::sync::Arc<dyn iyakki_shared::gitconn::GitHttp>>) -> crate::apps::git_wizard::WizEnv;
    /// Start the Quick install of Gitea (administrators); the sentence to show.
    fn quick_install_gitea(&self) -> Result<String, String>;
}

impl GitPort for AppCx {
    fn git_keys(&self) -> iyakki_shared::gitkeys::GitKeys {
        let audit = self.audit.clone();
        let user = self.session.user.clone();
        self.services.git_keys(&self.session.user, std::sync::Arc::new(move |a, d| audit.record(&user, a, d)), iyakki_shared::gitkeys::shared_session())
    }
    fn may_read(&self, path: &str) -> bool {
        self.session.policy.allows_read(&self.session.user, path)
    }
    fn may_reach(&self, host: &str) -> bool {
        self.session.policy.allows_host(host)
    }
    fn wizard_env(&self, keys: std::sync::Arc<iyakki_shared::gitkeys::GitKeys>, http: Option<std::sync::Arc<dyn iyakki_shared::gitconn::GitHttp>>) -> crate::apps::git_wizard::WizEnv {
        crate::apps::git_wizard::WizEnv::real(self, keys, http)
    }
    fn quick_install_gitea(&self) -> Result<String, String> {
        crate::apps::git_wizard::start_quick_install_gitea(self)
    }
}

#[cfg(test)]
impl UsbcPort for FakeDevicePort {
    fn direct_link_engine(&self) -> Option<std::sync::Arc<dyn iyakki_shared::directlink::engine::LinkEngine>> {
        self.usb_env.lock().unwrap().clone().map(|e| std::sync::Arc::new(iyakki_shared::directlink::engine::EnvEngine::new(e)) as std::sync::Arc<dyn iyakki_shared::directlink::engine::LinkEngine>)
    }
}

/// A made-up developer mode: it keeps the on/off state, the switches and the paired computers in memory, records what was called, and
/// answers every other call with the trait's own "unavailable" default.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct FakeDevMode {
    pub on: std::sync::atomic::AtomicBool,
    pub core_on: std::sync::atomic::AtomicBool,
    pub relay_on: std::sync::atomic::AtomicBool,
    pub relay_address: std::sync::Mutex<String>,
    pub keys: std::sync::Mutex<Vec<iyakki_shared::devmode_types::DevKey>>,
    pub calls: std::sync::Mutex<Vec<String>>,
    pub refuse: std::sync::Mutex<Option<String>>,
}

#[cfg(test)]
impl FakeDevMode {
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
impl iyakki_agent_api::DevPairing for FakeDevMode {
    fn keys(&self) -> Vec<iyakki_shared::devmode_types::DevKey> {
        self.keys.lock().unwrap().clone()
    }
    fn is_on(&self) -> bool {
        self.on.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn core_enabled(&self) -> bool {
        self.core_on.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn set_core_enabled(&self, _policy: &iyakki_sec::policy::Policy, _user: &str, on: bool) -> Result<(), String> {
        self.note(&format!("core {on}"))?;
        self.core_on.store(on, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }
    fn disable(&self, _policy: &iyakki_sec::policy::Policy, _user: &str) -> Result<(), String> {
        self.note("disable")?;
        self.on.store(false, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }
}

#[cfg(test)]
impl iyakki_agent_api::DevTrust for FakeDevMode {}

#[cfg(test)]
impl iyakki_agent_api::DevRelay for FakeDevMode {
    fn relay_enabled(&self) -> bool {
        self.relay_on.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn set_relay_enabled(&self, _policy: &iyakki_sec::policy::Policy, _user: &str, on: bool) -> Result<(), String> {
        self.note(&format!("relay {on}"))?;
        self.relay_on.store(on, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }
    fn relay_url(&self) -> String {
        self.relay_address.lock().unwrap().clone()
    }
}

#[cfg(test)]
impl DeveloperPort for FakeDevicePort {
    fn policy(&self) -> iyakki_sec::policy::Policy {
        if self.is_admin() { iyakki_sec::policy::Role::Admin.template() } else { iyakki_sec::policy::Role::User.template() }
    }
    fn devmode(&self) -> std::sync::Arc<dyn iyakki_agent_api::DevModeApi> {
        self.dev.clone()
    }
    fn wasm_tiles_enabled(&self) -> bool {
        self.settings.lock().unwrap().wasm_tiles
    }
    fn ui_socket_enabled(&self) -> bool {
        self.ui_socket.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn set_ui_socket(&self, on: bool) -> Result<String, String> {
        self.ui_socket.store(on, std::sync::atomic::Ordering::SeqCst);
        Ok(if on { "on".into() } else { "off".into() })
    }
    fn resume_switch_on(&self) -> bool {
        self.resume_switch.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn set_resume_switch(&self, on: bool) -> Result<(), String> {
        self.resume_switch.store(on, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }
    fn ipv4_addresses(&self) -> Vec<(String, String)> {
        self.addresses.lock().unwrap().clone()
    }
}

#[cfg(test)]
impl GitPort for FakeDevicePort {
    fn git_keys(&self) -> iyakki_shared::gitkeys::GitKeys {
        let lines = self.audit_lines.clone();
        let user = self.user_name.clone();
        let _ = user;
        iyakki_shared::gitkeys::GitKeys::new(&self.dir.join("ssh").join(&self.user_name), self.git_store.clone(), std::sync::Arc::new(move |a, d| lines.lock().unwrap().push((a.to_string(), d.to_string()))), self.git_session.clone())
    }
    fn may_read(&self, path: &str) -> bool {
        path.starts_with(self.dir.to_str().unwrap_or("/nonexistent"))
    }
    fn may_reach(&self, _host: &str) -> bool {
        !self.hosts_blocked.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn wizard_env(&self, keys: std::sync::Arc<iyakki_shared::gitkeys::GitKeys>, http: Option<std::sync::Arc<dyn iyakki_shared::gitconn::GitHttp>>) -> crate::apps::git_wizard::WizEnv {
        let blocked = self.hosts_blocked.load(std::sync::atomic::Ordering::SeqCst);
        crate::apps::git_wizard::WizEnv {
            keys,
            http: http.unwrap_or_else(|| self.git_http.clone()),
            dir: self.dir.clone(),
            user: self.user_name.clone(),
            egress: std::sync::Arc::new(move |h| if blocked { Err(format!("Your account may not reach {h}.")) } else { Ok(()) }),
            kube: std::sync::Arc::new(|_| iyakki_shared::pvcguard::KOut::default()),
        }
    }
    fn quick_install_gitea(&self) -> Result<String, String> {
        self.gitea_install.lock().unwrap().clone()
    }
}
