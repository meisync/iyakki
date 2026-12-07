//! What the system pages of Settings (lane ST-A: Startup, Cloud, Overview, Time, Memory, Install, Computer, Power, Session log, Updates, ...)
//! ask of the rest of the system. One small trait per page; the real implementation is `impl X for AppCx` here, the one place that reads the
//! session, the services and the core for those pages. Each page names its own trait (a `p` parameter, never `cx`); the fake is
//! [`FakeSys`], with an administrator switch, an audit list, a manual clock and in-memory state for each page.
//! docs/development/SETTINGS-EXTRACTION-PLAN.md section 2.

use super::super::settings_port::PagePort;
use super::super::AppCx;
use iyakki_shared::startup::{self, Row, Summary};

// ---------------------------------------------------------------------------------------------------------------- Startup

/// The startup registry and its Retry.
pub(crate) trait StartupPort: PagePort {
    /// Every service with where its start stands.
    fn startup_rows(&self) -> Vec<Row>;
    /// The one-line summary of the registry.
    fn startup_summary(&self) -> Summary;
    /// Look at the services again now.
    fn startup_poll(&self);
    /// Start the service again (in the background); the audit line is the caller's.
    fn startup_retry(&self, id: &'static str);
}


























// ------------------------------------------------------------------------------------------------------------------- Fake

/// The fake system port: an administrator switch, an audit list, a manual clock, and in-memory state for each page.
#[cfg(test)]
pub(crate) struct FakeSys {
    pub admin: std::sync::atomic::AtomicBool,
    pub audit_lines: std::sync::Mutex<Vec<(String, String)>>,
    pub clock: iyakki_testkit::ManualClock,
    pub dir: std::path::PathBuf,
    pub startup: std::sync::Arc<startup::Registry>,
    pub polled: std::sync::atomic::AtomicUsize,
    pub retried: std::sync::Mutex<Vec<&'static str>>,
    /// Every fake call that can be refused answers this while it is set.
    pub refuse: std::sync::Mutex<Option<String>>,
    pub cloud: std::sync::Mutex<iyakki_cloudmode::Setting>,
    pub show_ai: std::sync::atomic::AtomicBool,
    pub crash: std::sync::Arc<iyakki_core_fake::FakeCrashLog>,
    pub chat_chosen: std::sync::atomic::AtomicBool,
    pub wizards: std::sync::atomic::AtomicUsize,
    pub interrupted: std::sync::Mutex<Option<String>>,
    pub fell_back: std::sync::atomic::AtomicBool,
    pub badge: std::sync::Mutex<Option<String>>,
    pub in_memory: std::sync::atomic::AtomicBool,
    pub doctor: std::sync::atomic::AtomicBool,
    pub matrix: std::sync::Arc<FakeMatrix>,
    pub blocked_hosts: std::sync::Mutex<Vec<String>>,
    pub sources: std::sync::Mutex<Vec<(String, String)>>,
    pub levels: std::sync::Mutex<std::collections::BTreeMap<String, iyakki_shared::inbox::Level>>,
    pub camvision: std::sync::atomic::AtomicBool,
    pub disks_allowed: std::sync::atomic::AtomicBool,
    pub power_allowed: std::sync::atomic::AtomicBool,
    pub signout_close: std::sync::atomic::AtomicBool,
    pub usb: std::sync::Mutex<iyakki_core_api::device_types::storage::loss::Snapshot>,
    pub time: std::sync::Mutex<iyakki_shared::settings::TimeSettings>,
    pub face: std::sync::Mutex<(bool, bool)>,
    pub ntp: std::sync::Mutex<iyakki_shared::ntp::Status>,
    pub ntp_answer: std::sync::Mutex<String>,
    pub sync_log: std::sync::Arc<std::sync::Mutex<Vec<(Vec<String>, bool)>>>,
    pub lookups: std::sync::atomic::AtomicUsize,
    pub lookup_busy: std::sync::atomic::AtomicBool,
    pub hostname_conf: std::path::PathBuf,
    pub hostnames: std::sync::Mutex<Vec<String>>,
    pub settings: std::sync::Mutex<iyakki_shared::settings::Settings>,
    /// Holds the settings busy (every change answers `Busy`) while set.
    pub busy: std::sync::atomic::AtomicBool,
    pub caps: std::sync::Mutex<iyakki_shared::power::Caps>,
    pub profile: std::sync::Mutex<Option<iyakki_shared::power::Profile>>,
    /// The fan card: `None` when there is no fan, else whether the system runs it.
    pub fan: std::sync::Mutex<Option<bool>>,
    pub computer: std::sync::Mutex<Option<iyakki_agent_api::ComputerPage>>,
    pub comp_calls: std::sync::Mutex<Vec<String>>,
    pub reboot_into: std::sync::atomic::AtomicBool,
    pub updates_store: std::sync::Arc<iyakki_agent_api::FakeStoreFacets>,
    // FIELDS
}

#[cfg(test)]
impl FakeSys {
    pub(crate) fn new(admin: bool) -> FakeSys {
        FakeSys {
            admin: admin.into(),
            audit_lines: Default::default(),
            clock: iyakki_testkit::ManualClock::new(1_000_000),
            dir: std::path::PathBuf::from("fake-data"),
            startup: std::sync::Arc::new(startup::Registry::new(|| 0)),
            polled: 0.into(),
            retried: Default::default(),
            refuse: Default::default(),
            cloud: std::sync::Mutex::new(iyakki_cloudmode::Setting::Auto),
            show_ai: false.into(),
            crash: Default::default(),
            chat_chosen: true.into(),
            wizards: 0.into(),
            interrupted: Default::default(),
            fell_back: false.into(),
            badge: Default::default(),
            in_memory: false.into(),
            doctor: true.into(),
            matrix: Default::default(),
            blocked_hosts: Default::default(),
            sources: std::sync::Mutex::new(vec![("jobs".into(), "Finished jobs".into()), ("devices".into(), "New devices".into())]),
            levels: Default::default(),
            camvision: false.into(),
            disks_allowed: true.into(),
            power_allowed: true.into(),
            signout_close: false.into(),
            usb: Default::default(),
            time: Default::default(),
            face: Default::default(),
            ntp: Default::default(),
            ntp_answer: std::sync::Mutex::new("Set the clock.".into()),
            sync_log: Default::default(),
            lookups: 0.into(),
            lookup_busy: false.into(),
            hostname_conf: std::path::PathBuf::from("fake-data/system.conf"),
            hostnames: Default::default(),
            settings: Default::default(),
            busy: false.into(),
            caps: Default::default(),
            profile: Default::default(),
            fan: Default::default(),
            computer: Default::default(),
            comp_calls: Default::default(),
            reboot_into: false.into(),
            updates_store: Default::default(),
            // INIT
        }
    }
    pub(crate) fn audited(&self) -> Vec<(String, String)> {
        self.audit_lines.lock().unwrap().clone()
    }
}

#[cfg(test)]
impl PagePort for FakeSys {
    fn is_admin(&self) -> bool {
        self.admin.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn audit(&self, action: &str, subject: &str) {
        self.audit_lines.lock().unwrap().push((action.to_string(), subject.to_string()));
    }
    fn data_dir(&self) -> std::path::PathBuf {
        self.dir.clone()
    }
    fn now_secs(&self) -> u64 {
        self.clock.now_secs()
    }
}














#[cfg(test)]
impl super::super::settings_port::SettingsDataPort for FakeSys {
    fn settings_get(&self) -> iyakki_shared::settings::Settings {
        self.settings.lock().unwrap().clone()
    }
    fn settings_update(&self, f: &mut dyn FnMut(&mut iyakki_shared::settings::Settings)) -> Result<(), super::super::settings_port::SettingsWriteError> {
        use super::super::settings_port::SettingsWriteError;
        if self.busy.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(SettingsWriteError::Busy);
        }
        let mut cur = self.settings.lock().unwrap();
        let mut next = cur.clone();
        f(&mut next);
        next.validate().map_err(|e| SettingsWriteError::Refused(e.to_string()))?;
        *cur = next;
        Ok(())
    }
}

// ---- the areas' parts (one file each; the old paths still work through these re-exports)
#[path = "settings_system_port/system.rs"]
mod system;
pub(crate) use system::*;
#[path = "settings_system_port/people.rs"]
mod people;
pub(crate) use people::*;
#[path = "settings_system_port/data.rs"]
mod data;
pub(crate) use data::*;
