//! The Browser's request-header rules of one person: where the rule file is and how the values reach the person's vault (the apply step stays in the apps; moved with F-SDK-1483).
//! Kept in the trait crate so the core's served form (`CoreBrowserHeaders`, KI-1097) and the chat tools use the same file name and the same vault names.

use std::path::PathBuf;
use std::sync::Arc;

use crate::HeaderValues as Values;

struct Vault {
    vault: Arc<dyn crate::VaultRead>,
    user: String,
}

fn name(id: &str) -> String {
    format!("webhdr.{id}")
}

impl Values for Vault {
    fn get(&self, id: &str) -> Result<Option<String>, String> {
        match self.vault.user_get(&self.user, &name(id)) {
            Ok(v) => Ok(Some(v.to_string())),
            Err(iyakki_shared::vault::VaultError::NotFound(_)) => Ok(None),
            Err(_) => Err("Your personal vault is locked; sign in with your password.".into()),
        }
    }
    fn set(&self, id: &str, value: &str) -> Result<(), String> {
        self.vault.user_set(&self.user, &name(id), value).map_err(|_| "Your personal vault is locked; sign in with your password.".to_string())
    }
    fn delete(&self, id: &str) -> Result<(), String> {
        match self.vault.user_delete(&self.user, &name(id)) {
            Ok(()) | Err(iyakki_shared::vault::VaultError::NotFound(_)) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// The file of one person's rules (the Settings page and the assistant's tools read and write this one).
pub fn rules_path_for(dir: &std::path::Path, user: &str) -> PathBuf {
    let who: String = user.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')).collect();
    dir.join(format!("browser-headers-{who}.json"))
}

/// The values are in the person's personal vault.
pub fn vault_values(vault: Arc<dyn crate::VaultRead>, user: &str) -> Arc<dyn Values> {
    Arc::new(Vault { vault, user: user.to_string() })
}

