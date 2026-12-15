//! The vault as a tree (owner 2026-12-04: "cloud drive -> google drive -> an array of credentials ... with enable, disable, delete").
//!
//! A vault entry name is a folder path: `/` separates the folders from the entry (`cloud/google-drive/service-account/team-a`). Old flat names
//! are entries at the top level. This module is pure (no files, no secrets, no OS): the name rule, the listing by prefix, the tree rows a page draws
//! (folders with counts, entries with their on/off flag), the folder suggestions for a path being typed and the [`AccountSwitch`] trait other
//! features use to read and set the per-entry flag. It lives in the shared crate so the desktop page and the browser front end show the same tree.
//! Nothing here ever holds a secret value.

//! The vault as a tree: the pure model lives in `iyakki-vault-model` (so the Settings page and the browser front end share it) and is re-exported
//! here; this module adds [`AccountSwitch`], the on/off switch other features read and write over the real vault flag.

use crate::vault::{LocalVault, VaultError};

pub use iyakki_vault_model::*;

/// The on/off switch of named accounts, for the features that keep several credentials under one folder (Google Drive service accounts under
/// `cloud/google-drive/service-account/`): they ask `enabled` before using one and the person turns accounts on and off in Settings -> Vault.
/// `enabled` is false for an entry that does not exist, is off, or whose vault is locked. `set_enabled` refuses (in words) an entry that does not
/// exist and a locked vault instead of ignoring the call.
pub trait AccountSwitch {
    fn enabled(&self, name: &str) -> bool;
    fn set_enabled(&mut self, name: &str, on: bool) -> Result<(), VaultError>;
}

/// [`AccountSwitch`] over the real vault flag.
pub struct VaultSwitch<'a> {
    vault: &'a mut LocalVault,
}

impl<'a> VaultSwitch<'a> {
    pub fn new(vault: &'a mut LocalVault) -> VaultSwitch<'a> {
        VaultSwitch { vault }
    }
}

impl AccountSwitch for VaultSwitch<'_> {
    fn enabled(&self, name: &str) -> bool {
        self.vault.is_enabled(name).unwrap_or(false)
    }
    fn set_enabled(&mut self, name: &str, on: bool) -> Result<(), VaultError> {
        self.vault.set_enabled(name, on)
    }
}
