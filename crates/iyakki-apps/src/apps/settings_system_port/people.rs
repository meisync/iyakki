//! The part of `settings_system_port.rs` that belongs to the `people` area (wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md): its ports, their
//! real implementations and their fakes. Moved as it was; the parent re-exports it, so every old path still works.

use super::*;

// ----------------------------------------------------------------------------------------------------------------- Cloud

/// The Cloud mode page: the mode setting, "show all AI tools" and what this machine is.
pub(crate) trait CloudPort: PagePort {
    fn cloud_setting(&self) -> iyakki_cloudmode::Setting;
    fn set_cloud_setting(&self, v: iyakki_cloudmode::Setting) -> Result<(), String>;
    fn show_all_ai(&self) -> bool;
    fn set_show_all_ai(&self, v: bool) -> Result<(), String>;
    /// One line about this machine's AI hardware.
    fn ai_machine_summary(&self) -> String;
}

impl CloudPort for AppCx {
    fn cloud_setting(&self) -> iyakki_cloudmode::Setting {
        self.services.cloud_setting()
    }
    fn set_cloud_setting(&self, v: iyakki_cloudmode::Setting) -> Result<(), String> {
        self.services.set_cloud_setting(v)
    }
    fn show_all_ai(&self) -> bool {
        self.services.show_all_ai()
    }
    fn set_show_all_ai(&self, v: bool) -> Result<(), String> {
        self.services.set_show_all_ai(v)
    }
    fn ai_machine_summary(&self) -> String {
        self.agent.ai_profile().machine(self.data_dir()).summary()
    }
}

// ------------------------------------------------------------------------------------------------ Notifications and Matrix

/// The Matrix account (where to reach me) and the network policy for its server.
pub(crate) trait MatrixPort: PagePort {
    /// The person's Matrix connector (its own changes are audited by the service through the person's log).
    fn matrix(&self) -> std::sync::Arc<dyn iyakki_agent_api::MatrixService>;
    /// Check a homeserver address and give it in its clean form.
    fn matrix_check_homeserver(&self, addr: &str) -> Result<String, String>;
    /// The host name inside an address.
    fn host_of(&self, url: &str) -> String;
    /// The person's network policy lets them reach `host`.
    fn allows_host(&self, host: &str) -> bool;
}

impl MatrixPort for AppCx {
    fn matrix(&self) -> std::sync::Arc<dyn iyakki_agent_api::MatrixService> {
        let audit = self.audit.clone();
        let user = self.session.user.clone();
        let log: iyakki_shared::gitkeys::AuditFn = std::sync::Arc::new(move |a, d| audit.record(&user, a, d));
        self.services.matrix(&self.session.user, log)
    }
    fn matrix_check_homeserver(&self, addr: &str) -> Result<String, String> {
        self.agent.matrix_check_homeserver(addr)
    }
    fn host_of(&self, url: &str) -> String {
        self.agent.gitconn_host_of(url)
    }
    fn allows_host(&self, host: &str) -> bool {
        self.session.policy.allows_host(host)
    }
}

/// The notification levels of the person's inbox and the camera description switch.
pub(crate) trait NotifsPort: MatrixPort {
    /// (source, label) of everything that leaves notes in the inbox.
    fn notif_sources(&self) -> Vec<(String, String)>;
    fn notif_levels(&self) -> std::collections::BTreeMap<String, iyakki_shared::inbox::Level>;
    fn notif_level(&self, source: &str) -> iyakki_shared::inbox::Level;
    fn notif_set_level(&self, source: &str, level: iyakki_shared::inbox::Level) -> Result<(), String>;
    /// Camera alerts are described by the chat model.
    fn camvision_on(&self) -> bool;
    fn camvision_set(&self, on: bool) -> Result<(), String>;
}

impl NotifsPort for AppCx {
    fn notif_sources(&self) -> Vec<(String, String)> {
        self.inbox().sources(&self.session.user)
    }
    fn notif_levels(&self) -> std::collections::BTreeMap<String, iyakki_shared::inbox::Level> {
        self.inbox().levels(&self.session.user)
    }
    fn notif_level(&self, source: &str) -> iyakki_shared::inbox::Level {
        self.inbox().level(&self.session.user, source)
    }
    fn notif_set_level(&self, source: &str, level: iyakki_shared::inbox::Level) -> Result<(), String> {
        self.inbox().set_level(&self.session.user, source, level)
    }
    fn camvision_on(&self) -> bool {
        iyakki_shared::camvision::Setting::load(self.data_dir(), &self.session.user).on
    }
    fn camvision_set(&self, on: bool) -> Result<(), String> {
        (iyakki_shared::camvision::Setting { on }).save(self.data_dir(), &self.session.user)
    }
}

#[cfg(test)]
impl CloudPort for FakeSys {
    fn cloud_setting(&self) -> iyakki_cloudmode::Setting {
        *self.cloud.lock().unwrap()
    }
    fn set_cloud_setting(&self, v: iyakki_cloudmode::Setting) -> Result<(), String> {
        if let Some(e) = self.refuse.lock().unwrap().clone() {
            return Err(e);
        }
        *self.cloud.lock().unwrap() = v;
        Ok(())
    }
    fn show_all_ai(&self) -> bool {
        self.show_ai.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn set_show_all_ai(&self, v: bool) -> Result<(), String> {
        if let Some(e) = self.refuse.lock().unwrap().clone() {
            return Err(e);
        }
        self.show_ai.store(v, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }
    fn ai_machine_summary(&self) -> String {
        "fake machine".into()
    }
}

/// A Matrix connector in memory: one account at most, its rooms, the copy switch, and the calls it was given.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct FakeMatrix {
    pub accounts: std::sync::Mutex<Vec<iyakki_agent_api::MatrixAccount>>,
    pub rooms: std::sync::Mutex<Vec<iyakki_agent_api::MatrixRoom>>,
    pub mirror: std::sync::atomic::AtomicBool,
    pub unread: std::sync::Mutex<Vec<(String, usize)>>,
    /// Every call that can fail answers this while it is set.
    pub fail: std::sync::Mutex<Option<String>>,
    pub calls: std::sync::Mutex<Vec<String>>,
}

#[cfg(test)]
impl FakeMatrix {
    pub(crate) fn with_account() -> std::sync::Arc<FakeMatrix> {
        let m = FakeMatrix::default();
        m.accounts.lock().unwrap().push(iyakki_agent_api::MatrixAccount { id: "m1".into(), label: "Home".into(), user_id: "@alice:fake.test".into(), homeserver: "https://fake.test".into() });
        m.rooms.lock().unwrap().push(iyakki_agent_api::MatrixRoom { name: "main".into(), mirror: true });
        std::sync::Arc::new(m)
    }
    fn err(&self) -> Result<(), String> {
        self.fail.lock().unwrap().clone().map_or(Ok(()), Err)
    }
    pub(crate) fn called(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

#[cfg(test)]
impl iyakki_agent_api::MatrixService for FakeMatrix {
    fn accounts(&self) -> Vec<iyakki_agent_api::MatrixAccount> {
        self.accounts.lock().unwrap().clone()
    }
    fn rooms(&self, _account: &str) -> Vec<iyakki_agent_api::MatrixRoom> {
        self.rooms.lock().unwrap().clone()
    }
    fn mirror_on(&self, _account: &str) -> bool {
        self.mirror.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn set_mirror(&self, _account: &str, on: bool) -> Result<(), String> {
        self.err()?;
        self.mirror.store(on, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }
    fn set_room_mirror(&self, _account: &str, room: &str, on: bool) -> Result<iyakki_agent_api::MatrixRoom, String> {
        self.err()?;
        let mut rooms = self.rooms.lock().unwrap();
        let r = rooms.iter_mut().find(|r| r.name == room).ok_or("no such room")?;
        r.mirror = on;
        Ok(r.clone())
    }
    fn unread_by_room(&self, _account: &str) -> Vec<(String, usize)> {
        self.unread.lock().unwrap().clone()
    }
    fn add(&self, label: &str, homeserver: &str, auth: iyakki_agent_api::MatrixAuth, room_id: &str) -> Result<iyakki_agent_api::MatrixAccount, String> {
        self.err()?;
        let who = match auth {
            iyakki_agent_api::MatrixAuth::Password { user, .. } => user,
            iyakki_agent_api::MatrixAuth::Token(_) => "token".to_string(),
        };
        self.calls.lock().unwrap().push(format!("add {label} {homeserver} {who} {room_id}"));
        let a = iyakki_agent_api::MatrixAccount { id: "m1".into(), label: label.into(), user_id: format!("@{who}:fake.test"), homeserver: homeserver.into() };
        self.accounts.lock().unwrap().push(a.clone());
        if !room_id.is_empty() {
            self.rooms.lock().unwrap().push(iyakki_agent_api::MatrixRoom { name: room_id.into(), mirror: true });
        }
        Ok(a)
    }
    fn test_send(&self, account: &str) -> Result<String, String> {
        self.err()?;
        self.calls.lock().unwrap().push(format!("test_send {account}"));
        Ok("sent".into())
    }
    fn remove(&self, account: &str) -> Result<(), String> {
        self.err()?;
        self.calls.lock().unwrap().push(format!("remove {account}"));
        self.accounts.lock().unwrap().retain(|a| a.id != account);
        Ok(())
    }
}

#[cfg(test)]
impl MatrixPort for FakeSys {
    fn matrix(&self) -> std::sync::Arc<dyn iyakki_agent_api::MatrixService> {
        self.matrix.clone()
    }
    fn matrix_check_homeserver(&self, addr: &str) -> Result<String, String> {
        if addr.trim().is_empty() {
            return Err("Enter the address of the homeserver.".into());
        }
        Ok(addr.trim().to_string())
    }
    fn host_of(&self, url: &str) -> String {
        url.trim_start_matches("https://").trim_start_matches("http://").split('/').next().unwrap_or("").to_string()
    }
    fn allows_host(&self, host: &str) -> bool {
        !self.blocked_hosts.lock().unwrap().iter().any(|h| h == host)
    }
}

#[cfg(test)]
impl NotifsPort for FakeSys {
    fn notif_sources(&self) -> Vec<(String, String)> {
        self.sources.lock().unwrap().clone()
    }
    fn notif_levels(&self) -> std::collections::BTreeMap<String, iyakki_shared::inbox::Level> {
        self.levels.lock().unwrap().clone()
    }
    fn notif_level(&self, source: &str) -> iyakki_shared::inbox::Level {
        self.levels.lock().unwrap().get(source).copied().unwrap_or(iyakki_shared::inbox::Level::Show)
    }
    fn notif_set_level(&self, source: &str, level: iyakki_shared::inbox::Level) -> Result<(), String> {
        self.refuse.lock().unwrap().clone().map_or(Ok(()), Err)?;
        self.levels.lock().unwrap().insert(source.to_string(), level);
        Ok(())
    }
    fn camvision_on(&self) -> bool {
        self.camvision.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn camvision_set(&self, on: bool) -> Result<(), String> {
        self.refuse.lock().unwrap().clone().map_or(Ok(()), Err)?;
        self.camvision.store(on, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }
}
