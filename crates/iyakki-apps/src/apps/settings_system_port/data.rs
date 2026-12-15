//! The part of `settings_system_port.rs` that belongs to the `data` area (wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md): its ports, their
//! real implementations and their fakes. Moved as it was; the parent re-exports it, so every old path still works.

use super::*;

// ---------------------------------------------------------------------------------------------------------------- Storage

/// Whether this account may restart or power off the machine (Storage and Install offer a restart).
pub(crate) trait RestartPort: PagePort {
    fn allows_power(&self) -> bool;
}

impl RestartPort for AppCx {
    fn allows_power(&self) -> bool {
        self.session.policy.power
    }
}

/// The Storage page: the drive the system runs from, the person's drives, and who may open DISKS or restart.
pub(crate) trait StoragePort: RestartPort {
    /// This account may open the DISKS app.
    fn allows_disks(&self) -> bool;
    /// The person's home folder as text (where the drives open).
    fn home_root(&self, data_dir: &std::path::Path) -> String;
    /// The folder the person's drives open under.
    fn disks_media_dir(&self, home: &str) -> String;
    /// Drives are closed when the person signs out.
    fn disks_signout_pref(&self, home: &str) -> bool;
    fn disks_set_signout_pref(&self, home: &str, on: bool) -> Result<(), String>;
    /// How the boot drive is connected and whether it is healthy.
    fn usb_loss_snapshot(&self) -> iyakki_core_api::device_types::storage::loss::Snapshot;
    /// Switch the compatible USB mode (no UAS) for the next start; the plain words of the result.
    fn set_usb_compat(&self, on: bool, usb_id: &str) -> Result<String, String>;
}

impl StoragePort for AppCx {
    fn allows_disks(&self) -> bool {
        self.session.policy.allows_app(iyakki_sec::policy::App::Disks)
    }
    fn home_root(&self, data_dir: &std::path::Path) -> String {
        self.core.file_scope().home_root(&self.session.user, data_dir).display().to_string()
    }
    fn disks_media_dir(&self, home: &str) -> String {
        self.agent.disks_media_dir(home)
    }
    fn disks_signout_pref(&self, home: &str) -> bool {
        self.agent.disks_signout_pref(home)
    }
    fn disks_set_signout_pref(&self, home: &str, on: bool) -> Result<(), String> {
        self.agent.disks_set_signout_pref(home, on)
    }
    fn usb_loss_snapshot(&self) -> iyakki_core_api::device_types::storage::loss::Snapshot {
        iyakki_core_api::device_types::storage::loss::snapshot()
    }
    fn set_usb_compat(&self, on: bool, usb_id: &str) -> Result<String, String> {
        iyakki_core_api::device_types::storage::loss::set_compat(on, usb_id)
    }
}

// REAL

// -------------------------------------------------------------------------------------------------- Updates and setup wizards

/// The system updates page and the setup wizards: the store facets (update check, components, pending wizards), the update-check settings
/// (through the settings file), the person's name and policy, the compatibility lines and the wizard backend that writes to the audit log.
pub(crate) trait UpdatesPort: super::super::super::settings_port::SettingsDataPort {
    /// The signed-in person's name.
    fn user_name(&self) -> String;
    /// The signed-in person's policy (what the update check may do for them).
    fn policy(&self) -> iyakki_sec::policy::Policy;
    /// The store facets (the update check, the components, the wizards waiting for a person).
    fn store_api(&self) -> std::sync::Arc<dyn iyakki_agent_api::StoreFacets>;
    /// The compatibility lines the Updates page shows.
    fn compat_lines(&self) -> Vec<String>;
    /// The wizard backend of the person; its audit lines go to the audit log.
    fn wizard_backend(&self) -> std::sync::Arc<dyn iyakki_shared::wizardtools::Backend>;
}

impl UpdatesPort for AppCx {
    fn user_name(&self) -> String {
        self.session.user.clone()
    }
    fn policy(&self) -> iyakki_sec::policy::Policy {
        self.session.policy.clone()
    }
    fn store_api(&self) -> std::sync::Arc<dyn iyakki_agent_api::StoreFacets> {
        self.storeapi()
    }
    fn compat_lines(&self) -> Vec<String> {
        crate::apps::doctor_facts::compat_lines(self)
    }
    fn wizard_backend(&self) -> std::sync::Arc<dyn iyakki_shared::wizardtools::Backend> {
        let (audit, user) = (self.audit.clone(), self.session.user.clone());
        self.b3().wizard_backend(&self.session.user, std::sync::Arc::new(move |a, d| audit.record(&user, a, d)))
    }
}

#[cfg(test)]
impl RestartPort for FakeSys {
    fn allows_power(&self) -> bool {
        self.power_allowed.load(std::sync::atomic::Ordering::SeqCst)
    }
}

#[cfg(test)]
impl StoragePort for FakeSys {
    fn allows_disks(&self) -> bool {
        self.disks_allowed.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn home_root(&self, _: &std::path::Path) -> String {
        "/home/fake".into()
    }
    fn disks_media_dir(&self, home: &str) -> String {
        format!("{home}/media")
    }
    fn disks_signout_pref(&self, _: &str) -> bool {
        self.signout_close.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn disks_set_signout_pref(&self, _: &str, on: bool) -> Result<(), String> {
        self.refuse.lock().unwrap().clone().map_or(Ok(()), Err)?;
        self.signout_close.store(on, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }
    fn usb_loss_snapshot(&self) -> iyakki_core_api::device_types::storage::loss::Snapshot {
        self.usb.lock().unwrap().clone()
    }
    fn set_usb_compat(&self, on: bool, usb_id: &str) -> Result<String, String> {
        self.refuse.lock().unwrap().clone().map_or(Ok(()), Err)?;
        self.usb.lock().unwrap().compat = on;
        Ok(format!("compat {on} for {usb_id}"))
    }
}

// FAKEIMPL

#[cfg(test)]
impl UpdatesPort for FakeSys {
    fn user_name(&self) -> String {
        "owner".into()
    }
    fn policy(&self) -> iyakki_sec::policy::Policy {
        if self.admin.load(std::sync::atomic::Ordering::SeqCst) {
            iyakki_sec::policy::Role::Admin.template()
        } else {
            iyakki_sec::policy::Role::User.template()
        }
    }
    fn store_api(&self) -> std::sync::Arc<dyn iyakki_agent_api::StoreFacets> {
        self.updates_store.clone()
    }
    fn compat_lines(&self) -> Vec<String> {
        vec!["This computer runs the current system.".into()]
    }
    fn wizard_backend(&self) -> std::sync::Arc<dyn iyakki_shared::wizardtools::Backend> {
        std::sync::Arc::new(NoWizards)
    }
}

/// A wizard backend with no wizards installed and nothing pending.
#[cfg(test)]
pub(crate) struct NoWizards;

#[cfg(test)]
impl iyakki_shared::wizardtools::Backend for NoWizards {
    fn installed(&self) -> Vec<(String, String, iyakki_core_api::wizard::WizardSpec)> {
        Vec::new()
    }
    fn pending(&self) -> Vec<(String, String, String, String)> {
        Vec::new()
    }
    fn clear_pending(&self, _app: &str, _wizard: &str) {}
    fn env(&self) -> std::sync::Arc<dyn iyakki_shared::wizardrun::Env> {
        std::sync::Arc::new(NoEnv)
    }
    fn run(&self) -> std::sync::Arc<std::sync::Mutex<Option<(String, iyakki_shared::wizardrun::Run)>>> {
        std::sync::Arc::new(std::sync::Mutex::new(None))
    }
    fn audit(&self, _what: &str, _detail: &str) {}
}

#[cfg(test)]
struct NoEnv;

#[cfg(test)]
impl iyakki_shared::wizardrun::Env for NoEnv {
    fn check(&self, _check: &str, _param: &str) -> Result<(), String> {
        Ok(())
    }
    fn migrate(&self, _reference: &str, _from: Option<&str>, _to: Option<&str>, _answers: &std::collections::BTreeMap<String, serde_json::Value>) -> Result<String, String> {
        Ok(String::new())
    }
}
