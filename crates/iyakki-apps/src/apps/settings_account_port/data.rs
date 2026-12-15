//! The part of `settings_account_port.rs` that belongs to the `data` area (wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md): its ports, their
//! real implementations and their fakes. Moved as it was; the parent re-exports it, so every old path still works.

use super::*;

// REAL

// ---------------------------------------------------------------------------------------------------------------------- Backup

/// The backup pages: who backs up, the person's home folder, and whether this account may touch the machine's own settings and keys.
pub(crate) trait BackupPort: PagePort {
    /// The signed-in person's name.
    fn backup_user(&self) -> String;
    /// The person's home folder (what a personal backup reads).
    fn backup_home(&self) -> std::path::PathBuf;
    /// This account may back up or restore the machine's own settings and keys.
    fn may_manage_settings(&self) -> bool;
}

impl BackupPort for AppCx {
    fn backup_user(&self) -> String {
        self.session.user.clone()
    }
    fn backup_home(&self) -> std::path::PathBuf {
        let data = self.data_dir().to_path_buf();
        self.core.file_scope().home_root(&self.session.user, &data)
    }
    fn may_manage_settings(&self) -> bool {
        self.session.policy.manage_settings
    }
}

#[cfg(test)]
impl BackupPort for FakeAcct {
    fn backup_user(&self) -> String {
        self.enc_user.clone()
    }
    fn backup_home(&self) -> std::path::PathBuf {
        self.dir.join("home")
    }
    fn may_manage_settings(&self) -> bool {
        self.admin.load(std::sync::atomic::Ordering::SeqCst)
    }
}
