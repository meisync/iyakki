//! [`AccountSwitch`] over the vault facet: the on/off flag of an entry of the system vault or of one person's vault, read and written through
//! `VaultRead` (so a feature that keeps several credentials under one folder, for example Google Drive service accounts under
//! `cloud/google-drive/service-account/`, uses the same flag the Settings Vault page and the chat tools set). Names and flags only, never a value.

use std::sync::Arc;

use iyakki_shared::vault::VaultError;
use iyakki_shared::vaulttree::AccountSwitch;

use crate::VaultRead;

/// The flag of the entries of the system vault (`user` is `None`) or of one person's vault.
pub struct FacetSwitch {
    vault: Arc<dyn VaultRead>,
    user: Option<String>,
}

impl FacetSwitch {
    pub fn system(vault: Arc<dyn VaultRead>) -> FacetSwitch {
        FacetSwitch { vault, user: None }
    }

    pub fn user(vault: Arc<dyn VaultRead>, user: &str) -> FacetSwitch {
        FacetSwitch { vault, user: Some(user.to_string()) }
    }

    /// The names under a folder with their flag (`cloud/google-drive/service-account/`), for a feature that reads its accounts there.
    pub fn list(&self, prefix: &str) -> Result<Vec<iyakki_shared::vaulttree::EntryInfo>, VaultError> {
        let all = match &self.user {
            None => self.vault.system_entries()?,
            Some(u) => self.vault.user_entries(u)?,
        };
        Ok(iyakki_shared::vaulttree::Tree::new(all).list_prefix(prefix))
    }
}

impl AccountSwitch for FacetSwitch {
    fn enabled(&self, name: &str) -> bool {
        self.list("").map(|l| l.iter().any(|e| e.name == name && e.enabled)).unwrap_or(false)
    }
    fn set_enabled(&mut self, name: &str, on: bool) -> Result<(), VaultError> {
        match &self.user {
            None => self.vault.system_set_enabled(name, on),
            Some(u) => self.vault.user_set_enabled(u, name, on),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_shared::vaulttree::EntryInfo;
    use std::sync::Mutex;

    /// A vault that keeps names and flags in memory.
    struct Mem(Mutex<Vec<EntryInfo>>);

    impl VaultRead for Mem {
        fn system_names(&self) -> Result<Vec<String>, VaultError> {
            Ok(self.0.lock().unwrap().iter().map(|e| e.name.clone()).collect())
        }
        fn system_set(&self, _: &str, _: &str) -> Result<(), VaultError> {
            Ok(())
        }
        fn system_delete(&self, _: &str) -> Result<(), VaultError> {
            Ok(())
        }
        fn user_names(&self, _: &str) -> Result<Vec<String>, VaultError> {
            Err(VaultError::Locked)
        }
        fn user_set(&self, _: &str, _: &str, _: &str) -> Result<(), VaultError> {
            Ok(())
        }
        fn user_get(&self, _: &str, _: &str) -> Result<zeroize::Zeroizing<String>, VaultError> {
            Err(VaultError::Locked)
        }
        fn user_delete(&self, _: &str, _: &str) -> Result<(), VaultError> {
            Ok(())
        }
        fn system_entries(&self) -> Result<Vec<EntryInfo>, VaultError> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn system_set_enabled(&self, name: &str, on: bool) -> Result<(), VaultError> {
            let mut l = self.0.lock().unwrap();
            l.iter_mut().find(|e| e.name == name).map(|e| e.enabled = on).ok_or_else(|| VaultError::NotFound(name.into()))
        }
        fn user_vault_unlocked(&self, _: &str) -> bool {
            false
        }
        fn reset_user_vault(&self, _: &str) -> Result<(), String> {
            Ok(())
        }
        fn answer_secret_request(&self, _: &str, _: &str, _: &str, _: &str) -> Result<String, String> {
            Err("no".into())
        }
        fn cancel_secret_request(&self, _: &str, _: &str) -> Result<(), String> {
            Ok(())
        }
    }

    fn mem() -> Arc<Mem> {
        Arc::new(Mem(Mutex::new(vec![EntryInfo { name: "cloud/google-drive/service-account/a".into(), enabled: true }, EntryInfo { name: "cloud/google-drive/service-account/b".into(), enabled: false }, EntryInfo { name: "other".into(), enabled: true }])))
    }

    #[test]
    fn the_switch_reads_and_writes_the_facet_flag() {
        let mut s = FacetSwitch::system(mem());
        assert!(s.enabled("cloud/google-drive/service-account/a") && !s.enabled("cloud/google-drive/service-account/b") && !s.enabled("nothing"));
        s.set_enabled("cloud/google-drive/service-account/b", true).unwrap();
        assert!(s.enabled("cloud/google-drive/service-account/b"));
        assert_eq!(s.set_enabled("nothing", true), Err(VaultError::NotFound("nothing".into())), "a missing entry is refused, not ignored");
    }

    #[test]
    fn list_gives_the_accounts_under_a_folder_with_their_flag() {
        let s = FacetSwitch::system(mem());
        let l = s.list("cloud/google-drive/service-account/").unwrap();
        assert_eq!(l.iter().map(|e| (e.name.rsplit('/').next().unwrap(), e.enabled)).collect::<Vec<_>>(), vec![("a", true), ("b", false)]);
    }

    #[test]
    fn a_locked_vault_enables_nothing_and_says_so_when_set() {
        let mut s = FacetSwitch::user(mem(), "amy");
        assert!(!s.enabled("other"));
        assert_eq!(s.set_enabled("other", true), Err(VaultError::Storage("this vault cannot turn entries on or off".into())), "the default says it in words");
    }
}
