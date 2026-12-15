//! Settings area `data` on the UI SDK (lane S6 of `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`): five panels, each a `SettingsPanel` over its own port in
//! [`ports`]: Backup and restore ([`backup::BackupPanel`], `tab:backup`, alias `restore`), Storage ([`storage::StoragePanel`], `tab:storage`), Install to disk
//! ([`install::InstallPanel`], `tab:install`, administrators), System update ([`updates::UpdatesPanel`], `tab:updates`, alias `update`) and Setup steps
//! ([`wizard::WizardPanel`], `tab:wizard`). The crate touches no machine: the real ports are the shell adapter's, [`ports::MemBackup`], [`ports::MemStorage`],
//! [`ports::MemInstall`], [`ports::MemUpdates`] and [`ports::MemWizard`] are the in-memory fakes the tests and the browser preview use. Work that takes time
//! (a backup, an installation, an update) is started with one port call and read with a polled call on every heartbeat: no thread, no sleep.
//!
//! [`panels`] returns the five panels over the fakes (the registry's frozen call takes no port); the shell adapter calls [`panels_with`] with the real ports.

use iyakki_settings_panel::SettingsPanel;

pub mod backup;
pub mod cards;
mod draw;
pub mod install;
pub mod kept;
mod page;
pub mod ports;
pub mod storage;
pub mod updates;
pub mod wizard;

use ports::{BackupPort, InstallPort, StoragePort, UpdatesPort, WizardPort};

/// The crate's area name (the registry lists panels by it).
pub const AREA: &str = "data";
/// The heading of the left list the pages sit under (one of the eight of the old screen; Backup sits under Account and people as it did).
pub const GROUP: &str = "System";
/// The pages of this area, by their deep-link name (`tab:<name>`).
pub const PAGES: &[&str] = &["backup", "storage", "install", "updates", "wizard", "kept"];
/// The words each page is found by in the search: `(page, words)` (the old `Tab::keywords`; the setup steps were part of System update).
pub const KEYWORDS: &[(&str, &str)] = &[("backup", backup::KEYWORDS), ("storage", storage::KEYWORDS), ("install", install::KEYWORDS), ("updates", updates::KEYWORDS), ("wizard", wizard::KEYWORDS), ("kept", kept::KEYWORDS)];

/// The panels of this area over the in-memory fakes.
pub fn panels() -> Vec<Box<dyn SettingsPanel>> {
    panels_with(Box::new(ports::MemBackup::new(true)), Box::new(ports::MemStorage::new(true)), Box::new(ports::MemInstall::new(true)), Box::new(ports::MemUpdates::new(true)), Box::new(ports::MemWizard::new()), Box::new(kept::MemKept::new(Vec::new(), true)))
}

/// The panels of this area over these ports (the shell adapter passes the real ones).
pub fn panels_with(backup: Box<dyn BackupPort>, storage: Box<dyn StoragePort>, install: Box<dyn InstallPort>, updates: Box<dyn UpdatesPort>, wizard: Box<dyn WizardPort>, kept: Box<dyn kept::KeptRootsPort>) -> Vec<Box<dyn SettingsPanel>> {
    vec![Box::new(backup::BackupPanel::new(backup)), Box::new(storage::StoragePanel::new(storage)), Box::new(install::InstallPanel::new(install)), Box::new(updates::UpdatesPanel::new(updates)), Box::new(wizard::WizardPanel::new(wizard)), Box::new(kept::KeptPanel::new(kept))]
}

#[cfg(test)]
mod backup_tests;
#[cfg(test)]
mod cards_tests;
#[cfg(test)]
mod install_tests;
#[cfg(test)]
mod kept_tests;
#[cfg(test)]
mod kit_tests;
#[cfg(test)]
mod pick_tests;
#[cfg(test)]
mod storage_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod updates_tests;
#[cfg(test)]
mod wizard_tests;
