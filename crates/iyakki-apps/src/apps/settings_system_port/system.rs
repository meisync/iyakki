//! The part of `settings_system_port.rs` that belongs to the `system` area (wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md): its ports, their
//! real implementations and their fakes. Moved as it was; the parent re-exports it, so every old path still works.

use super::*;

impl StartupPort for AppCx {
    fn startup_rows(&self) -> Vec<Row> {
        startup::global().snapshot()
    }
    fn startup_summary(&self) -> Summary {
        startup::global().summary()
    }
    fn startup_poll(&self) {
        self.b3().startup_poll(startup::global(), iyakki_fw::service::alert());
    }
    fn startup_retry(&self, id: &'static str) {
        let (svc, user) = (self.services.clone(), self.session.user.clone());
        crate::tab::spawn(move || {
            let _ = svc.b3().startup_retry(id, &user);
        });
    }
}

// -------------------------------------------------------------------------------------------------- Session log (crash log)

/// The kept kernel logs and the person's home folder (where a copy goes).
pub(crate) trait CrashPort: PagePort {
    fn crashlog(&self) -> std::sync::Arc<dyn iyakki_core_api::crashlog::CrashLog>;
    /// The folder a copy of the log is written to (the person's home).
    fn home_for_writes(&self) -> std::path::PathBuf;
}

impl CrashPort for AppCx {
    fn crashlog(&self) -> std::sync::Arc<dyn iyakki_core_api::crashlog::CrashLog> {
        self.os.crashlog()
    }
    fn home_for_writes(&self) -> std::path::PathBuf {
        self.core.file_scope().home_root_for_writes(&self.session.user, self.data_dir())
    }
}

// --------------------------------------------------------------------------------------------------------------- Overview

/// What the Overview page asks about the rest of the system to say what needs attention.
pub(crate) trait OverviewPort: CrashPort {
    /// An AI model is chosen for the assistant.
    fn chat_chosen(&self) -> bool;
    /// How many setup wizards wait for this person.
    fn pending_wizard_count(&self) -> usize;
    /// The words about a system update that did not finish.
    fn update_interrupted_text(&self, data: &std::path::Path) -> Option<String>;
    /// The last update did not start and the saved version runs.
    fn update_fell_back(&self, data: &std::path::Path) -> bool;
    /// The words of the "updates available" badge, when the last check found some.
    fn update_badge(&self) -> Option<String>;
    /// The data folder lives in memory only.
    fn data_in_memory(&self, dir: &std::path::Path) -> bool;
    /// This account may open the DOCTOR app (Share diagnostics).
    fn allows_doctor(&self) -> bool;
}

impl OverviewPort for AppCx {
    fn chat_chosen(&self) -> bool {
        self.settings().lock().unwrap_or_else(std::sync::PoisonError::into_inner).get().chat.is_some()
    }
    fn pending_wizard_count(&self) -> usize {
        self.storeapi().pending_wizards(&self.session.user).len()
    }
    fn update_interrupted_text(&self, data: &std::path::Path) -> Option<String> {
        self.agent.devmode().update_interrupted_text(data)
    }
    fn update_fell_back(&self, data: &std::path::Path) -> bool {
        self.agent.devmode().update_fell_back(data)
    }
    fn update_badge(&self) -> Option<String> {
        self.storeapi().update_report().and_then(|r| r.badge())
    }
    fn data_in_memory(&self, dir: &std::path::Path) -> bool {
        self.os.memory().data_place(dir) == iyakki_core_api::memory::DataPlace::Memory
    }
    fn allows_doctor(&self) -> bool {
        self.session.policy.allows_app(iyakki_sec::policy::App::Doctor)
    }
}

// ------------------------------------------------------------------------------------------------------------ Time, Host name

/// The Time page: the machine's time settings, the person's clock face, network time and the zone lookup.
pub(crate) trait TimePort: PagePort {
    fn time_settings(&self) -> iyakki_shared::settings::TimeSettings;
    /// Change the time settings with `f` (checked and saved like any other change).
    fn time_update(&self, f: &mut dyn FnMut(&mut iyakki_shared::settings::TimeSettings)) -> Result<(), String>;
    /// One setting through the core contract (`settings.get`); `None` when refused.
    fn contract_setting(&self, key: &str) -> Option<iyakki_core_api::contract::SettingValue>;
    /// The person's own clock face: (12-hour, seconds).
    fn clock_face(&self) -> (bool, bool);
    fn set_clock_face(&self, hour12: bool, seconds: bool);
    /// The servers to ask for the time, the person's own first.
    fn ntp_servers_for(&self, custom: &str) -> Vec<String>;
    fn ntp_valid_server(&self, s: &str) -> bool;
    fn ntp_status(&self) -> iyakki_shared::ntp::Status;
    /// A job that asks the servers once and sets the clock with `setter`; the answer is its status words.
    fn ntp_sync_job(&self, servers: Vec<String>, allow_back: bool, setter: super::super::time::ClockSetter) -> Box<dyn FnOnce() -> String + Send>;
    /// Look the zone up in the background; `false` when a lookup already runs.
    fn zone_lookup_in_background(&self, on_change: std::sync::Arc<dyn Fn(&str) + Send + Sync>) -> bool;
}

impl TimePort for AppCx {
    fn time_settings(&self) -> iyakki_shared::settings::TimeSettings {
        self.settings().lock().map(|s| s.get().time.clone()).unwrap_or_default()
    }
    fn time_update(&self, f: &mut dyn FnMut(&mut iyakki_shared::settings::TimeSettings)) -> Result<(), String> {
        self.settings().lock().unwrap_or_else(std::sync::PoisonError::into_inner).update(|s| f(&mut s.time)).map_err(|e| e.to_string())
    }
    fn contract_setting(&self, key: &str) -> Option<iyakki_core_api::contract::SettingValue> {
        use iyakki_core_api::contract::CallContext;
        let ctx = CallContext::local(&self.session.user, self.session.policy.manage_settings);
        self.services.contract_local().settings().and_then(|s| s.get(&ctx, key).ok())
    }
    fn clock_face(&self) -> (bool, bool) {
        crate::uisize::load_clock(self.data_dir(), &self.session.user)
    }
    fn set_clock_face(&self, hour12: bool, seconds: bool) {
        crate::uisize::save_clock(self.data_dir(), &self.session.user, hour12, seconds);
    }
    fn ntp_servers_for(&self, custom: &str) -> Vec<String> {
        self.agent.ntp_servers_for(custom)
    }
    fn ntp_valid_server(&self, s: &str) -> bool {
        self.agent.ntp_valid_server(s)
    }
    fn ntp_status(&self) -> iyakki_shared::ntp::Status {
        self.agent.ntp().status()
    }
    fn ntp_sync_job(&self, servers: Vec<String>, allow_back: bool, setter: super::super::time::ClockSetter) -> Box<dyn FnOnce() -> String + Send> {
        let agent = self.agent.clone();
        Box::new(move || agent.ntp().sync_once(&servers, allow_back, std::time::Duration::from_secs(4), &*setter).message)
    }
    fn zone_lookup_in_background(&self, on_change: std::sync::Arc<dyn Fn(&str) + Send + Sync>) -> bool {
        self.b0().tz_refresh_in_background(true, on_change)
    }
}

/// The Host name page: where the name is kept and how it is applied.
pub(crate) trait HostNamePort: PagePort {
    /// The file that keeps the name for the next boots (`system.conf`).
    fn hostname_conf_path(&self) -> std::path::PathBuf;
    /// Apply the name to the running system (the core asks first).
    fn set_hostname(&self, name: &str, etc_hostname: &std::path::Path) -> Result<(), String>;
}

impl HostNamePort for AppCx {
    fn hostname_conf_path(&self) -> std::path::PathBuf {
        self.os.memory().conf_path()
    }
    fn set_hostname(&self, name: &str, etc_hostname: &std::path::Path) -> Result<(), String> {
        self.os.hardware().set_hostname(name, etc_hostname)
    }
}

// ------------------------------------------------------------------------------------------------------------------- Power

/// The Power page: the choices live in the settings file; the processor, sleep and fan are read and changed through the host probe.
pub(crate) trait PowerPort: super::super::super::settings_port::SettingsDataPort {
    fn power_caps(&self, env: &iyakki_shared::power::PowerEnv) -> iyakki_shared::power::Caps;
    fn power_current(&self, env: &iyakki_shared::power::PowerEnv) -> Option<iyakki_shared::power::Profile>;
    /// Write the profile to the processor; how many policies took it.
    fn power_set_profile(&self, env: &iyakki_shared::power::PowerEnv, p: iyakki_shared::power::Profile) -> Result<usize, String>;
    /// The fan card, only on a computer with a fan the system can run.
    fn power_fan_card(&self, env: &iyakki_shared::power::PowerEnv) -> Option<iyakki_shared::power::FanCard>;
    /// Switch fan control; the new state.
    fn power_fan_toggle(&self, env: &iyakki_shared::power::PowerEnv) -> Result<bool, String>;
}

impl PowerPort for AppCx {
    fn power_caps(&self, env: &iyakki_shared::power::PowerEnv) -> iyakki_shared::power::Caps {
        crate::agent().host_probe().power_caps(env)
    }
    fn power_current(&self, env: &iyakki_shared::power::PowerEnv) -> Option<iyakki_shared::power::Profile> {
        crate::agent().host_probe().power_current(env)
    }
    fn power_set_profile(&self, env: &iyakki_shared::power::PowerEnv, p: iyakki_shared::power::Profile) -> Result<usize, String> {
        crate::agent().host_probe().power_set_profile(env, p)
    }
    fn power_fan_card(&self, env: &iyakki_shared::power::PowerEnv) -> Option<iyakki_shared::power::FanCard> {
        crate::agent().host_probe().power_fan_card(env, self.data_dir())
    }
    fn power_fan_toggle(&self, env: &iyakki_shared::power::PowerEnv) -> Result<bool, String> {
        crate::agent().host_probe().power_fan_toggle(env, self.data_dir())
    }
}

// ------------------------------------------------------------------------------------------------------------------ Computer

/// The This computer page: the per-computer profile, the firmware's startup disk and the restart-into-IYAKKI switch.
pub(crate) trait ComputerPort: PagePort {
    /// What the page shows; `None` when this install keeps no per-computer settings.
    fn computer_page(&self) -> Option<iyakki_agent_api::ComputerPage>;
    fn computer_set_sharing(&self, cat: iyakki_shared::hwprofile::Category, shared: bool) -> Result<String, String>;
    fn computer_copy_from(&self, id: &str) -> Result<String, String>;
    fn computer_reset(&self) -> Result<String, String>;
    fn computer_forget(&self, id: &str) -> Result<String, String>;
    /// "Restart through `iyakki dev reboot` starts IYAKKI once" is on.
    fn reboot_into_iyakki(&self) -> bool;
    fn set_reboot_into_iyakki(&self, on: bool) -> Result<(), String>;
    /// One line about the firmware's boot entries.
    fn startup_status_line(&self) -> String;
    /// The firmware's boot order as entry names, first to last (empty without firmware variables).
    fn startup_order(&self) -> Vec<String>;
    /// Change the firmware's boot entries (the core asks the capability again).
    fn startup_apply(&self, a: iyakki_core_api::startupdisk::StartupAction) -> Result<String, String>;
}

impl ComputerPort for AppCx {
    fn computer_page(&self) -> Option<iyakki_agent_api::ComputerPage> {
        self.b3().computer_page()
    }
    fn computer_set_sharing(&self, cat: iyakki_shared::hwprofile::Category, shared: bool) -> Result<String, String> {
        self.b3().computer_set_sharing(cat, shared)
    }
    fn computer_copy_from(&self, id: &str) -> Result<String, String> {
        self.b3().computer_copy_from(id)
    }
    fn computer_reset(&self) -> Result<String, String> {
        self.b3().computer_reset()
    }
    fn computer_forget(&self, id: &str) -> Result<String, String> {
        self.b3().computer_forget(id)
    }
    fn reboot_into_iyakki(&self) -> bool {
        self.services.startup_reboot_into_iyakki()
    }
    fn set_reboot_into_iyakki(&self, on: bool) -> Result<(), String> {
        self.services.set_startup_reboot_into_iyakki(on)
    }
    fn startup_status_line(&self) -> String {
        self.os.startup_disk().status_line(self.services.startup_reboot_into_iyakki())
    }
    fn startup_order(&self) -> Vec<String> {
        self.os.startup_disk().boot_order()
    }
    fn startup_apply(&self, a: iyakki_core_api::startupdisk::StartupAction) -> Result<String, String> {
        self.os.startup_disk().apply(a, true)
    }
}

#[cfg(test)]
impl StartupPort for FakeSys {
    fn startup_rows(&self) -> Vec<Row> {
        self.startup.snapshot()
    }
    fn startup_summary(&self) -> Summary {
        self.startup.summary()
    }
    fn startup_poll(&self) {
        self.polled.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    fn startup_retry(&self, id: &'static str) {
        self.retried.lock().unwrap().push(id);
    }
}

#[cfg(test)]
impl CrashPort for FakeSys {
    fn crashlog(&self) -> std::sync::Arc<dyn iyakki_core_api::crashlog::CrashLog> {
        self.crash.clone()
    }
    fn home_for_writes(&self) -> std::path::PathBuf {
        std::path::PathBuf::from("fake-home")
    }
}

#[cfg(test)]
impl OverviewPort for FakeSys {
    fn chat_chosen(&self) -> bool {
        self.chat_chosen.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn pending_wizard_count(&self) -> usize {
        self.wizards.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn update_interrupted_text(&self, _: &std::path::Path) -> Option<String> {
        self.interrupted.lock().unwrap().clone()
    }
    fn update_fell_back(&self, _: &std::path::Path) -> bool {
        self.fell_back.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn update_badge(&self) -> Option<String> {
        self.badge.lock().unwrap().clone()
    }
    fn data_in_memory(&self, _: &std::path::Path) -> bool {
        self.in_memory.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn allows_doctor(&self) -> bool {
        self.doctor.load(std::sync::atomic::Ordering::SeqCst)
    }
}

#[cfg(test)]
impl TimePort for FakeSys {
    fn time_settings(&self) -> iyakki_shared::settings::TimeSettings {
        self.time.lock().unwrap().clone()
    }
    fn time_update(&self, f: &mut dyn FnMut(&mut iyakki_shared::settings::TimeSettings)) -> Result<(), String> {
        self.refuse.lock().unwrap().clone().map_or(Ok(()), Err)?;
        f(&mut self.time.lock().unwrap());
        Ok(())
    }
    fn contract_setting(&self, _: &str) -> Option<iyakki_core_api::contract::SettingValue> {
        None
    }
    fn clock_face(&self) -> (bool, bool) {
        *self.face.lock().unwrap()
    }
    fn set_clock_face(&self, hour12: bool, seconds: bool) {
        *self.face.lock().unwrap() = (hour12, seconds);
    }
    fn ntp_servers_for(&self, custom: &str) -> Vec<String> {
        if custom.is_empty() { vec!["time.fake.test".into()] } else { vec![custom.into()] }
    }
    fn ntp_valid_server(&self, s: &str) -> bool {
        !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    }
    fn ntp_status(&self) -> iyakki_shared::ntp::Status {
        self.ntp.lock().unwrap().clone()
    }
    fn ntp_sync_job(&self, servers: Vec<String>, allow_back: bool, setter: super::super::time::ClockSetter) -> Box<dyn FnOnce() -> String + Send> {
        let answer = self.ntp_answer.lock().unwrap().clone();
        let log = self.sync_log.clone();
        Box::new(move || {
            log.lock().unwrap().push((servers, allow_back));
            let _ = setter(1_800_000_000.0);
            answer
        })
    }
    fn zone_lookup_in_background(&self, on_change: std::sync::Arc<dyn Fn(&str) + Send + Sync>) -> bool {
        self.lookups.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if self.lookup_busy.load(std::sync::atomic::Ordering::SeqCst) {
            return false;
        }
        on_change("Europe/Fake");
        true
    }
}

#[cfg(test)]
impl HostNamePort for FakeSys {
    fn hostname_conf_path(&self) -> std::path::PathBuf {
        self.hostname_conf.clone()
    }
    fn set_hostname(&self, name: &str, _: &std::path::Path) -> Result<(), String> {
        self.refuse.lock().unwrap().clone().map_or(Ok(()), Err)?;
        self.hostnames.lock().unwrap().push(name.to_string());
        Ok(())
    }
}

#[cfg(test)]
impl PowerPort for FakeSys {
    fn power_caps(&self, _: &iyakki_shared::power::PowerEnv) -> iyakki_shared::power::Caps {
        self.caps.lock().unwrap().clone()
    }
    fn power_current(&self, _: &iyakki_shared::power::PowerEnv) -> Option<iyakki_shared::power::Profile> {
        *self.profile.lock().unwrap()
    }
    fn power_set_profile(&self, _: &iyakki_shared::power::PowerEnv, p: iyakki_shared::power::Profile) -> Result<usize, String> {
        self.refuse.lock().unwrap().clone().map_or(Ok(()), Err)?;
        *self.profile.lock().unwrap() = Some(p);
        Ok(1)
    }
    fn power_fan_card(&self, _: &iyakki_shared::power::PowerEnv) -> Option<iyakki_shared::power::FanCard> {
        self.fan.lock().unwrap().map(|enabled| iyakki_shared::power::FanCard { enabled, line: "fake fans".into() })
    }
    fn power_fan_toggle(&self, _: &iyakki_shared::power::PowerEnv) -> Result<bool, String> {
        self.refuse.lock().unwrap().clone().map_or(Ok(()), Err)?;
        let mut f = self.fan.lock().unwrap();
        let on = !f.unwrap_or(false);
        *f = Some(on);
        Ok(on)
    }
}

#[cfg(test)]
impl ComputerPort for FakeSys {
    fn computer_page(&self) -> Option<iyakki_agent_api::ComputerPage> {
        self.computer.lock().unwrap().clone()
    }
    fn computer_set_sharing(&self, cat: iyakki_shared::hwprofile::Category, shared: bool) -> Result<String, String> {
        self.refuse.lock().unwrap().clone().map_or(Ok(()), Err)?;
        self.comp_calls.lock().unwrap().push(format!("sharing {}={shared}", cat.key()));
        Ok("Changed.".into())
    }
    fn computer_copy_from(&self, id: &str) -> Result<String, String> {
        self.refuse.lock().unwrap().clone().map_or(Ok(()), Err)?;
        self.comp_calls.lock().unwrap().push(format!("copy {id}"));
        Ok(format!("Copied from {id}."))
    }
    fn computer_reset(&self) -> Result<String, String> {
        self.refuse.lock().unwrap().clone().map_or(Ok(()), Err)?;
        self.comp_calls.lock().unwrap().push("reset".into());
        Ok("Reset.".into())
    }
    fn computer_forget(&self, id: &str) -> Result<String, String> {
        self.refuse.lock().unwrap().clone().map_or(Ok(()), Err)?;
        self.comp_calls.lock().unwrap().push(format!("forget {id}"));
        Ok(format!("Forgot {id}."))
    }
    fn reboot_into_iyakki(&self) -> bool {
        self.reboot_into.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn set_reboot_into_iyakki(&self, on: bool) -> Result<(), String> {
        self.refuse.lock().unwrap().clone().map_or(Ok(()), Err)?;
        self.reboot_into.store(on, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }
    fn startup_status_line(&self) -> String {
        "fake firmware order".into()
    }
    fn startup_order(&self) -> Vec<String> {
        let mut v: Vec<String> = ["Windows", "IYAKKI", "Ubuntu"].map(String::from).to_vec();
        if self.comp_calls.lock().unwrap().iter().any(|c| c == "startup First") {
            v.sort_by_key(|e| e != "IYAKKI");
        }
        v
    }
    fn startup_apply(&self, a: iyakki_core_api::startupdisk::StartupAction) -> Result<String, String> {
        self.refuse.lock().unwrap().clone().map_or(Ok(()), Err)?;
        self.comp_calls.lock().unwrap().push(format!("startup {a:?}"));
        Ok("Done.".into())
    }
}
