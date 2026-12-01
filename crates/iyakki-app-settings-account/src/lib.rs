//! Settings area `account` on the UI SDK (lane S6 of `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`): five panels, each a `SettingsPanel` over its own port in
//! [`ports`]: Account ([`account::AccountPanel`], `tab:account`), Vault ([`vault::VaultPanel`], `tab:vault`), Vault state ([`vault::VaultStatePanel`],
//! `tab:vaultstate`), Secret providers ([`providers::SecretProvidersPanel`], `tab:secretproviders`) and Encrypted home ([`enchome::EncHomePanel`], `tab:enchome`, aliases
//! `encryptedhome`, `encrypted`, `encryption`). The crate touches no machine: the real ports are the shell adapter's, [`ports::MemAccount`], [`ports::MemVault`],
//! [`ports::MemProviders`] and [`ports::MemEncHome`] are the in-memory fakes the tests and the browser preview use.
//!
//! Secrets (a password, a vault value, an access token, a recovery key) are typed only in the SDK's masked form field, travel only as a [`ports::Secret`] (stars in
//! `Debug`, overwritten when dropped), and are never a plain event, an audit line, a status sentence or part of a drawn frame. The recovery key is shown once, in the
//! form that asks for it back. Work that takes time (the encrypted home, a provider test) is started with one port call and read with a polled call.
//!
//! [`panels`] returns the five panels over the fakes (the registry's frozen call takes no port); the shell adapter calls [`panels_with`] with the real ports.

use iyakki_settings_panel::SettingsPanel;

pub mod account;
mod draw;
pub mod enchome;
mod page;
pub mod ports;
pub mod providers;
pub mod vault;

use ports::{AccountPort, EncHomePort, SecretProvidersPort, VaultPort};

/// The crate's area name (the registry lists panels by it).
pub const AREA: &str = "account";
/// The heading of the left list the pages sit under (one of the eight of the old screen).
pub const GROUP: &str = "Account & people";
/// The pages of this area, by their deep-link name (`tab:<name>`).
pub const PAGES: &[&str] = &["account", "vault", "secretproviders", "enchome", "vaultstate"];
/// The words each page is found by in the search: `(page, words)` (the old `Tab::keywords`; Vault state was the status text of the Vault page).
pub const KEYWORDS: &[(&str, &str)] = &[("account", account::KEYWORDS), ("vault", vault::KEYWORDS), ("secretproviders", providers::KEYWORDS), ("enchome", enchome::KEYWORDS), ("vaultstate", vault::STATE_KEYWORDS)];

/// The panels of this area over the in-memory fakes.
pub fn panels() -> Vec<Box<dyn SettingsPanel>> {
    panels_with(Box::new(ports::MemAccount::new(true)), Box::new(ports::MemVault::new(true)), Box::new(ports::MemVault::new(true)), Box::new(ports::MemProviders::new(true)), Box::new(ports::MemEncHome::new()))
}

/// The panels of this area over these ports (the shell adapter passes the real ones; the Vault and Vault state pages each get their own handle on the vault).
pub fn panels_with(account: Box<dyn AccountPort>, vault: Box<dyn VaultPort>, vault_state: Box<dyn VaultPort>, providers: Box<dyn SecretProvidersPort>, enchome: Box<dyn EncHomePort>) -> Vec<Box<dyn SettingsPanel>> {
    vec![Box::new(account::AccountPanel::new(account)), Box::new(vault::VaultPanel::new(vault)), Box::new(providers::SecretProvidersPanel::new(providers)), Box::new(enchome::EncHomePanel::new(enchome)), Box::new(vault::VaultStatePanel::new(vault_state))]
}

#[cfg(test)]
mod account_tests;
#[cfg(test)]
mod enchome_tests;
#[cfg(test)]
mod kit_tests;
#[cfg(test)]
mod pick_tests;
#[cfg(test)]
mod providers_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod vault_tests;
