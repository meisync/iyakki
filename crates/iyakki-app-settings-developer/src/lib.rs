//! Settings area `developer` on the UI SDK (lane S2 of `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`): four panels, each a `SettingsPanel` over its own
//! port in [`ports`]: Developer mode ([`developer::DeveloperPanel`], `tab:developer`, administrators), Git and SSH keys ([`git::GitPanel`], `tab:git`, also
//! `tab:gitkeys`, item `git:add`) and Connect over USB-C ([`usbc::UsbcPanel`], `tab:usbc`, administrators) and Hands-off ([`handsoff::HandsOffPanel`], `tab:handsoff`, administrators; F-IDE-105). The crate touches no machine: the real ports are
//! the shell adapter's (over the developer-mode service, the git key store and the direct-link engine), [`ports::MemDeveloper`], [`ports::MemGitKeys`] and
//! [`ports::MemUsbc`] are the in-memory fakes the tests and the browser preview use.
//!
//! [`panels`] returns the three panels over the fakes (the registry's frozen call takes no port); the shell adapter calls [`panels_with`] with the real ports.

use iyakki_settings_panel::SettingsPanel;

pub mod developer;
mod draw;
pub mod git;
pub mod handsoff;
pub mod ports;
pub mod presets;
pub mod usbc;

use ports::{DeveloperPort, GitKeysPort, HandsOffPagePort, UsbcPort};

/// The crate's area name (the registry lists panels by it).
pub const AREA: &str = "developer";
/// The heading of the left list the pages sit under (one of the eight of the old screen).
pub const GROUP: &str = "Developer";
/// The pages of this area, by their deep-link name (`tab:<name>`).
pub const PAGES: &[&str] = &["developer", "gitkeys", "usbc", "handsoff"];
/// The words each page is found by in the search: `(page, words)` (the old `Tab::keywords`; the USB-C page was inside Developer mode).
pub const KEYWORDS: &[(&str, &str)] = &[("developer", developer::KEYWORDS), ("gitkeys", git::KEYWORDS), ("usbc", usbc::KEYWORDS), ("handsoff", handsoff::KEYWORDS)];

/// The panels of this area over the in-memory fakes.
pub fn panels() -> Vec<Box<dyn SettingsPanel>> {
    panels_with(Box::new(ports::MemDeveloper::new()), Box::new(ports::MemGitKeys::new()), Box::new(ports::MemUsbc::new()), Box::new(ports::MemHandsOffPage::new(true, true, &[])))
}

/// The panels of this area over these ports (the shell adapter passes the real ones).
pub fn panels_with(dev: Box<dyn DeveloperPort>, git: Box<dyn GitKeysPort>, usbc: Box<dyn UsbcPort>, handsoff: Box<dyn HandsOffPagePort>) -> Vec<Box<dyn SettingsPanel>> {
    vec![Box::new(developer::DeveloperPanel::new(dev)), Box::new(git::GitPanel::new(git)), Box::new(usbc::UsbcPanel::new(usbc)), Box::new(handsoff::HandsOffPanel::new(handsoff))]
}

#[cfg(test)]
mod kit_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod developer_tests;
#[cfg(test)]
mod git_tests;
// F-SDK-391 second slice: the QR code of a key's public half (lane C 2026-12-02)
#[cfg(test)]
mod git_qr_tests;
#[cfg(test)]
mod usbc_tests;
// F-IDE-105: the Hands-off page (2026-12-06)
#[cfg(test)]
mod handsoff_tests;
#[cfg(test)]
mod touch_tests;
// D-DEVMODE-UX-1: the owner's sketch of the Developer mode page (2026-12-08)
#[cfg(test)]
mod devmode_ux_tests;
