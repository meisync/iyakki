//! The part of `settings_account_port.rs` that belongs to the `account` area (wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md): its ports, their
//! real implementations and their fakes. Moved as it was; the parent re-exports it, so every old path still works.

use super::*;

impl VaultPort for AppCx {
    fn vault_names(&self, system: bool) -> Result<Vec<String>, VaultError> {
        if system {
            self.vault().system_names()
        } else {
            self.vault().user_names(&self.session.user)
        }
    }
    fn system_vault_state(&self) -> (bool, bool) {
        self.services.system_vault_state()
    }
    fn system_slots(&self) -> Vec<String> {
        self.services.system_slots()
    }
    fn lock_system_vault(&self) {
        self.services.lock_system();
    }
    fn user_vault_unlocked(&self) -> bool {
        use iyakki_core_api::contract::CallContext;
        let ctx = CallContext::local(&self.session.user, self.session.policy.manage_settings);
        self.services.contract_local().vault().and_then(|v| v.status(&ctx).ok()).map(|v| !v.locked).unwrap_or_else(|| self.services.user_vault_unlocked(&self.session.user))
    }
    fn vault_waiting_line(&self, unlocked: bool) -> Option<String> {
        super::super::vaultstate_page::waiting_line(self.data_dir(), &self.session.user, unlocked)
    }
    fn vault_waiting_items(&self, unlocked: bool) -> Vec<String> {
        super::super::vaultstate_page::waiting_items(self.data_dir(), &self.session.user, unlocked)
    }
}

// ------------------------------------------------------------------------------------------------- External secret providers

/// The list of external secret providers (HashiCorp / OpenBao, 1Password Connect), and what saving or testing one does.
pub(crate) trait SecretProvidersPort: VaultPort {
    fn secret_providers(&self) -> Vec<(String, SecretProvider)>;
    /// The settings would still be valid with this provider added (checked before the token is stored).
    fn check_provider(&self, alias: &str, cfg: &SecretProvider) -> Result<(), String>;
    /// Store the provider's access token in the system vault (audited as `vault.system.set`).
    fn store_system_secret(&self, name: &str, value: &str) -> Result<(), String>;
    /// Save the provider in the settings and tell the secrets service.
    fn save_provider(&self, alias: &str, cfg: SecretProvider) -> Result<(), String>;
    /// A job that asks the provider whether it is reachable and takes the token (run it on a worker).
    fn provider_test_job(&self, alias: &str) -> Box<dyn FnOnce() -> Result<(), String> + Send>;
}

impl SecretProvidersPort for AppCx {
    fn secret_providers(&self) -> Vec<(String, SecretProvider)> {
        self.settings().lock().unwrap_or_else(std::sync::PoisonError::into_inner).get().secret_providers.clone().into_iter().collect()
    }
    fn check_provider(&self, alias: &str, cfg: &SecretProvider) -> Result<(), String> {
        let mut probe = self.settings().lock().unwrap_or_else(std::sync::PoisonError::into_inner).get().clone();
        probe.secret_providers.insert(alias.to_string(), cfg.clone());
        probe.validate().map_err(|e| e.to_string())
    }
    fn store_system_secret(&self, name: &str, value: &str) -> Result<(), String> {
        self.vault().system_set(name, value).map_err(|e| match e {
            VaultError::Locked => "The system vault is locked. Sign in as an administrator who has access to it.".to_string(),
            other => other.to_string(),
        })?;
        self.audit.record(&self.session.user, "vault.system.set", name);
        Ok(())
    }
    fn save_provider(&self, alias: &str, cfg: SecretProvider) -> Result<(), String> {
        self.settings().lock().unwrap_or_else(std::sync::PoisonError::into_inner).upsert_secret_provider(alias, cfg).map_err(|e| e.to_string())?;
        self.services.refresh_secret_providers();
        Ok(())
    }
    fn provider_test_job(&self, alias: &str) -> Box<dyn FnOnce() -> Result<(), String> + Send> {
        let (svc, alias) = (self.services.clone(), alias.to_string());
        Box::new(move || svc.secrets_api().test_provider(&alias).map_err(|e| e.to_string()))
    }
}

// ------------------------------------------------------------------------------------------------------- Encrypted home

/// The encrypted home: the person's name and the sign-in check (the same password the sign-in uses).
pub(crate) trait EncHomePort: PagePort {
    /// The signed-in person's name.
    fn user_name(&self) -> String;
    /// Is `pass` this person's sign-in password (the store is read; nothing is changed).
    fn verify_sign_in(&self, user: &str, pass: &str) -> bool;
    /// The same check as a value for a background job (it outlives the page).
    fn verifier(&self) -> std::sync::Arc<dyn Fn(&str, &str) -> bool + Send + Sync>;
}

impl EncHomePort for AppCx {
    fn user_name(&self) -> String {
        self.session.user.clone()
    }
    fn verify_sign_in(&self, user: &str, pass: &str) -> bool {
        self.store.lock().map(|mut s| s.authenticate(user, pass).is_ok()).unwrap_or(false)
    }
    fn verifier(&self) -> std::sync::Arc<dyn Fn(&str, &str) -> bool + Send + Sync> {
        let store = self.store.clone();
        std::sync::Arc::new(move |user: &str, pass: &str| store.lock().map(|mut s| s.authenticate(user, pass).is_ok()).unwrap_or(false))
    }
}

// --------------------------------------------------------------------------------------------------------------------- Account

/// What the person's own limits are (shown on the Account page): the role, the file quota, the memory limit and the apps allowed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AccountFacts {
    pub role: String,
    pub vfs_quota_mb: u64,
    pub max_memory_mb: u64,
    pub apps: Vec<String>,
}

/// The Account page: who is signed in and what the person may use. The text size, theme and wallpaper cards take the device port's
/// `UserPort`, which this trait extends.
pub(crate) trait AccountPort: super::super::super::settings_device_port::UserPort {
    fn account_facts(&self) -> AccountFacts;
}

impl AccountPort for AppCx {
    fn account_facts(&self) -> AccountFacts {
        let p = &self.session.policy;
        AccountFacts {
            role: self.session.role.name().to_string(),
            vfs_quota_mb: p.vfs_quota_mb as u64,
            max_memory_mb: p.max_memory_mb as u64,
            apps: p.apps.iter().map(|x| x.id().to_string()).collect(),
        }
    }
}

#[cfg(test)]
impl EncHomePort for FakeAcct {
    fn user_name(&self) -> String {
        self.enc_user.clone()
    }
    fn verify_sign_in(&self, user: &str, pass: &str) -> bool {
        user == self.enc_user && *self.sign_in_password.lock().unwrap() == pass
    }
    fn verifier(&self) -> std::sync::Arc<dyn Fn(&str, &str) -> bool + Send + Sync> {
        let want = self.sign_in_password.lock().unwrap().clone();
        let who = self.enc_user.clone();
        std::sync::Arc::new(move |user: &str, pass: &str| user == who && pass == want)
    }
}

#[cfg(test)]
impl VaultPort for FakeAcct {
    fn vault_names(&self, system: bool) -> Result<Vec<String>, VaultError> {
        if !self.vault_state.lock().unwrap().1 && system {
            return Err(VaultError::Locked);
        }
        Ok(if system { self.system_secrets.lock().unwrap().clone() } else { self.user_secrets.lock().unwrap().clone() })
    }
    fn system_vault_state(&self) -> (bool, bool) {
        *self.vault_state.lock().unwrap()
    }
    fn system_slots(&self) -> Vec<String> {
        self.slots.lock().unwrap().clone()
    }
    fn lock_system_vault(&self) {
        self.locked_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.vault_state.lock().unwrap().1 = false;
    }
    fn user_vault_unlocked(&self) -> bool {
        self.user_unlocked.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn vault_waiting_line(&self, unlocked: bool) -> Option<String> {
        if unlocked {
            None
        } else {
            self.waiting.lock().unwrap().clone()
        }
    }
    fn vault_waiting_items(&self, unlocked: bool) -> Vec<String> {
        if unlocked {
            Vec::new()
        } else {
            self.waiting_items.lock().unwrap().clone()
        }
    }
}

#[cfg(test)]
impl SecretProvidersPort for FakeAcct {
    fn secret_providers(&self) -> Vec<(String, SecretProvider)> {
        self.providers.lock().unwrap().clone().into_iter().collect()
    }
    fn check_provider(&self, alias: &str, cfg: &SecretProvider) -> Result<(), String> {
        let mut probe = iyakki_shared::settings::Settings::default();
        probe.secret_providers = self.providers.lock().unwrap().clone().into_iter().collect();
        probe.secret_providers.insert(alias.to_string(), cfg.clone());
        probe.validate().map_err(|e| e.to_string())
    }
    fn store_system_secret(&self, name: &str, _value: &str) -> Result<(), String> {
        self.refused()?;
        self.system_secrets.lock().unwrap().push(name.to_string());
        self.audit("vault.system.set", name);
        Ok(())
    }
    fn save_provider(&self, alias: &str, cfg: SecretProvider) -> Result<(), String> {
        self.refused()?;
        self.providers.lock().unwrap().insert(alias.to_string(), cfg);
        Ok(())
    }
    fn provider_test_job(&self, alias: &str) -> Box<dyn FnOnce() -> Result<(), String> + Send> {
        let (tested, alias, refuse) = (self.tested.clone(), alias.to_string(), self.refuse.lock().unwrap().clone());
        Box::new(move || {
            tested.lock().unwrap().push(alias);
            refuse.map_or(Ok(()), Err)
        })
    }
}

#[cfg(test)]
impl AccountPort for FakeAcct {
    fn account_facts(&self) -> AccountFacts {
        AccountFacts {
            role: if self.admin.load(std::sync::atomic::Ordering::SeqCst) { "Administrator".into() } else { "User".into() },
            vfs_quota_mb: 512,
            max_memory_mb: 1024,
            apps: vec!["files".into(), "notes".into()],
        }
    }
}
