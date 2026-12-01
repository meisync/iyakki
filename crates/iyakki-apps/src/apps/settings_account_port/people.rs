//! The part of `settings_account_port.rs` that belongs to the `people` area (wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md): its ports, their
//! real implementations and their fakes. Moved as it was; the parent re-exports it, so every old path still works.

use super::*;

// ---------------------------------------------------------------------------------------------------------------- Cloud access

/// The roles lists of this machine's cloud tenant, their audit trail, the shared-vault setting and the signed-in person's name.
pub(crate) trait CloudRolesPort: PagePort {
    /// The signed-in person's name.
    fn user(&self) -> String;
    /// The roles lists (None when the machine has none yet).
    fn roles_load(&self) -> Result<Option<iyakki_shared::cloudroles::Roles>, String>;
    /// Save the roles lists.
    fn roles_save(&self, r: &iyakki_shared::cloudroles::Roles) -> Result<(), String>;
    /// Append one line to the roles audit trail.
    fn roles_trail_append(&self, now: u64, c: &iyakki_shared::cloudroles::Change) -> Result<(), String>;
    /// The audit trail as text (empty when there is none).
    fn roles_trail_text(&self) -> String;
    /// One line about which cryptography keeps the shared vault.
    fn sharedvault_line(&self) -> String;
    /// Save a checked shared-vault setting, made by `actor`.
    fn shared_vault_save(&self, s: &iyakki_shared::sharedvault::Setting, actor: &str) -> Result<(), String>;
}

impl CloudRolesPort for AppCx {
    fn user(&self) -> String {
        self.session.user.clone()
    }
    fn roles_load(&self) -> Result<Option<iyakki_shared::cloudroles::Roles>, String> {
        iyakki_shared::cloudroles::load(&iyakki_shared::cloudroles::path(self.data_dir()))
    }
    fn roles_save(&self, r: &iyakki_shared::cloudroles::Roles) -> Result<(), String> {
        iyakki_shared::cloudroles::save(&iyakki_shared::cloudroles::path(self.data_dir()), r)
    }
    fn roles_trail_append(&self, now: u64, c: &iyakki_shared::cloudroles::Change) -> Result<(), String> {
        iyakki_shared::cloudroles::append_audit(&iyakki_shared::cloudroles::audit_path(self.data_dir()), now, c)
    }
    fn roles_trail_text(&self) -> String {
        std::fs::read_to_string(iyakki_shared::cloudroles::audit_path(self.data_dir())).unwrap_or_default()
    }
    fn sharedvault_line(&self) -> String {
        self.agent.sharedvault_page_line(self.data_dir())
    }
    fn shared_vault_save(&self, s: &iyakki_shared::sharedvault::Setting, actor: &str) -> Result<(), String> {
        s.save(self.data_dir(), actor)
    }
}

#[cfg(test)]
impl CloudRolesPort for FakeAcct {
    fn user(&self) -> String {
        self.user_name.clone()
    }
    fn roles_load(&self) -> Result<Option<iyakki_shared::cloudroles::Roles>, String> {
        self.roles_in_memory.lock().unwrap().clone()
    }
    fn roles_save(&self, r: &iyakki_shared::cloudroles::Roles) -> Result<(), String> {
        self.refused()?;
        *self.roles_in_memory.lock().unwrap() = Ok(Some(r.clone()));
        Ok(())
    }
    fn roles_trail_append(&self, now: u64, c: &iyakki_shared::cloudroles::Change) -> Result<(), String> {
        self.trail.lock().unwrap().push(format!("{now} {}", c.0));
        Ok(())
    }
    fn roles_trail_text(&self) -> String {
        self.trail.lock().unwrap().join("\n")
    }
    fn sharedvault_line(&self) -> String {
        "The shared vault is kept by the built-in cryptography (not externally reviewed).".into()
    }
    fn shared_vault_save(&self, s: &iyakki_shared::sharedvault::Setting, actor: &str) -> Result<(), String> {
        self.refused()?;
        self.shared_saved.lock().unwrap().push(format!("{actor}: {}", s.provider.word()));
        Ok(())
    }
}
