//! The core's side of the agent logins kept in the person's vault (KI-3938; design: docs/development/AGENT-LOGINS-VAULT.md): the person's vault as a
//! [`CredVault`], where the private run folders live, and the start of a Claude Code run from the vault.
//! To remove: delete this file and its callers in `facet.rs`, `cli.rs` and `services.rs`.
use std::path::PathBuf;
use std::sync::Arc;

use iyakki_extagentx::vaultlogin::{CredVault, RunFolder, VaultErr};
use zeroize::Zeroizing;

use crate::services::Services;
use crate::vault::VaultError;

/// Where the private folders of Claude Code runs are made: a memory-backed folder on the device (`/run` is a tmpfs there), so the credential is not
/// written to the disk at all while a run is going. The tests use a folder of their own in the temporary folder.
pub fn run_root() -> PathBuf {
    #[cfg(test)]
    {
        std::env::temp_dir().join(format!("iyakki-agent-logins-{}", std::process::id()))
    }
    #[cfg(not(test))]
    {
        // F-SDK-9573: a test that runs the core in its own process (the UI socket tests) names a private folder; a device has none set and uses the memory-backed one
        std::env::var_os("IYAKKI_AGENT_LOGIN_RUN").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/run/iyakki/agent-logins"))
    }
}

/// One person's vault, reached through the core's services.
pub struct SvcVault {
    pub svc: Arc<Services>,
    pub user: String,
}

fn map(e: VaultError) -> VaultErr {
    match e {
        VaultError::Locked => VaultErr::Locked,
        VaultError::NotFound(_) => VaultErr::Missing,
        // the wording of the vault's own errors names no value; it is still not passed on
        _ => VaultErr::Failed("the vault could not be used".into()),
    }
}

impl CredVault for SvcVault {
    fn get(&self, name: &str) -> Result<Zeroizing<String>, VaultErr> {
        self.svc.user_get(&self.user, name).map_err(map)
    }
    fn set(&self, name: &str, value: &str) -> Result<(), VaultErr> {
        self.svc.user_set(&self.user, name, value).map_err(map)
    }
    fn delete(&self, name: &str) -> Result<(), VaultErr> {
        self.svc.user_delete(&self.user, name).map_err(map)
    }
}

/// The private folder for one Claude Code run of `user`, when the vault holds the login (see [`iyakki_extagentx::vaultlogin::for_run`]).
pub fn claude_run_folder(svc: &Arc<Services>, user: &str) -> Result<Option<RunFolder>, String> {
    if user.is_empty() {
        return Ok(None);
    }
    let home = super::login::login_home(user, svc.dir());
    iyakki_extagentx::vaultlogin::for_run(Arc::new(SvcVault { svc: svc.clone(), user: user.to_string() }), &home, &run_root())
}

/// F-SDK-9955a: the private folder for one Claude Code run of an ACCOUNT (its own home and its own vault entry `entry`).
pub fn claude_account_run_folder(svc: &Arc<Services>, user: &str, home: &std::path::Path, entry: &str) -> Result<Option<RunFolder>, String> {
    let vault = Arc::new(iyakki_extagentx::agentaccounts::EntryAlias::new(Arc::new(SvcVault { svc: svc.clone(), user: user.to_string() }), iyakki_extagentx::vaultlogin::CLAUDE_VAULT, entry));
    iyakki_extagentx::vaultlogin::for_run(vault, home, &run_root())
}
