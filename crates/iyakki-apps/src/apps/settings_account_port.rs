//! What the account and secret pages of Settings (lane ST-A: Vault, External secret providers, Account, Backup, Encrypted home, Cloud access)
//! ask of the rest of the system. One small trait per page; the real implementation is `impl X for AppCx` here, the one place that reads the
//! session, the vault and the services for those pages. A page names its trait (a `p` parameter, never `cx`); the fake is [`FakeAcct`].
//! docs/development/SETTINGS-EXTRACTION-PLAN.md section 2.

use super::super::settings_port::PagePort;
use super::super::AppCx;
use iyakki_shared::vault::{ProviderConfig as SecretProvider, VaultError};

// ------------------------------------------------------------------------------------------------------------------ Vault

/// The system vault and the person's own vault: lock state, names, lock, and what waits for a locked vault.
pub(crate) trait VaultPort: PagePort {
    /// The names of the secrets of the system vault (`system`) or of the person's own vault.
    fn vault_names(&self, system: bool) -> Result<Vec<String>, VaultError>;
    /// (exists, unlocked) of the system vault.
    fn system_vault_state(&self) -> (bool, bool);
    /// Who holds a key to the system vault.
    fn system_slots(&self) -> Vec<String>;
    /// Lock the system vault until an administrator with access signs in again.
    fn lock_system_vault(&self);
    /// The person's own vault is open (the core's `vault.status`, else the vault itself).
    fn user_vault_unlocked(&self) -> bool;
    /// One sentence naming what waits for the person's locked vault, or none.
    fn vault_waiting_line(&self, unlocked: bool) -> Option<String>;
    /// What waits for the locked vault, one line each (none while it is open).
    fn vault_waiting_items(&self, unlocked: bool) -> Vec<String>;
}














// ------------------------------------------------------------------------------------------------------------------- Fake

/// The fake account port: an administrator switch, an audit list, a manual clock and in-memory state for each page.
#[cfg(test)]
pub(crate) struct FakeAcct {
    pub admin: std::sync::atomic::AtomicBool,
    pub audit_lines: std::sync::Mutex<Vec<(String, String)>>,
    pub clock: iyakki_testkit::ManualClock,
    pub dir: std::path::PathBuf,
    /// Every fake call that can be refused answers this while it is set.
    pub refuse: std::sync::Mutex<Option<String>>,
    pub system_secrets: std::sync::Mutex<Vec<String>>,
    pub user_secrets: std::sync::Mutex<Vec<String>>,
    pub vault_state: std::sync::Mutex<(bool, bool)>,
    pub user_unlocked: std::sync::atomic::AtomicBool,
    pub slots: std::sync::Mutex<Vec<String>>,
    pub waiting: std::sync::Mutex<Option<String>>,
    pub waiting_items: std::sync::Mutex<Vec<String>>,
    pub locked_calls: std::sync::atomic::AtomicUsize,
    pub providers: std::sync::Mutex<std::collections::BTreeMap<String, SecretProvider>>,
    pub tested: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    pub user_name: String,
    pub roles_in_memory: std::sync::Mutex<Result<Option<iyakki_shared::cloudroles::Roles>, String>>,
    pub trail: std::sync::Mutex<Vec<String>>,
    pub shared_saved: std::sync::Mutex<Vec<String>>,
    pub sign_in_password: std::sync::Mutex<String>,
    pub enc_user: String,
    // FIELDS
}

#[cfg(test)]
impl FakeAcct {
    pub(crate) fn new(admin: bool) -> FakeAcct {
        FakeAcct {
            admin: admin.into(),
            audit_lines: Default::default(),
            clock: iyakki_testkit::ManualClock::new(1_000_000),
            dir: std::path::PathBuf::from("fake-data"),
            refuse: Default::default(),
            system_secrets: Default::default(),
            user_secrets: Default::default(),
            vault_state: std::sync::Mutex::new((true, true)),
            user_unlocked: true.into(),
            slots: Default::default(),
            waiting: Default::default(),
            waiting_items: Default::default(),
            locked_calls: 0.into(),
            providers: Default::default(),
            tested: Default::default(),
            user_name: "owner".into(),
            roles_in_memory: std::sync::Mutex::new(Ok(None)),
            trail: Default::default(),
            shared_saved: Default::default(),
            sign_in_password: std::sync::Mutex::new("correct horse".into()),
            enc_user: "owner".into(),
            // INIT
        }
    }
    pub(crate) fn audited(&self) -> Vec<(String, String)> {
        self.audit_lines.lock().unwrap().clone()
    }
    fn refused(&self) -> Result<(), String> {
        self.refuse.lock().unwrap().clone().map_or(Ok(()), Err)
    }
}

#[cfg(test)]
impl PagePort for FakeAcct {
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






// FAKEIMPL

#[cfg(test)]
impl super::super::settings_device_port::UserPort for FakeAcct {
    fn user(&self) -> String {
        self.user_name.clone()
    }
}

// ---- the areas' parts (one file each; the old paths still work through these re-exports)
#[path = "settings_account_port/account.rs"]
mod account;
pub(crate) use account::*;
#[path = "settings_account_port/data.rs"]
mod data;
pub(crate) use data::*;
#[path = "settings_account_port/people.rs"]
mod people;
pub(crate) use people::*;
