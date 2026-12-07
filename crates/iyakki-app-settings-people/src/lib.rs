//! Settings area `people` on the UI SDK (lane S7 of `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`): five panels, each a `SettingsPanel` over its own port in
//! [`ports`]: Cloud mode ([`cloud::CloudPanel`], `tab:cloud`, administrators; it also holds the "Show all AI tools" switch of the AI hardware lines), Cloud access
//! ([`cloudroles::CloudRolesPanel`], `tab:cloudroles`, aliases `cloudaccess`, `roles`, administrators), Notifications ([`notifs::NotifsPanel`],
//! `tab:notifications`, alias `notifs`), Matrix account ([`matrix::MatrixPanel`], `tab:matrix`, item `matrix:add`; the account part of the old Notifications page) and
//! Announce this device ([`announce::AnnouncePanel`], `tab:announce`; the switch of the old Network page, administrators). The crate touches no machine: the real
//! ports are the shell adapter's, the `Mem*` types of [`ports`] are the in-memory fakes the tests and the browser preview use.
//!
//! A Matrix password or access token is typed only in the SDK's masked form field, travels only as a [`ports::Secret`] and is never an audit line, a status sentence
//! or part of a drawn frame. Work that takes time (signing in, a test message) is started with one port call and read with a polled call on the heartbeat.
//!
//! [`panels`] returns the five panels over the fakes (the registry's frozen call takes no port); the shell adapter calls [`panels_with`] with the real ports.

use iyakki_settings_panel::SettingsPanel;

pub mod announce;
pub mod cloud;
pub mod cloudroles;
pub mod cards;
mod draw;
pub mod matrix;
pub mod notifs;
mod page;
pub mod ports;
// the conformance contract of one port: run against its in-memory fake here and the real port in iyakki-apps (owner plan "test to beta", lever 2)
#[cfg(any(test, feature = "conformance"))]
pub mod conformance;

use ports::{AnnouncePort, CloudPort, CloudRolesPort, MatrixPort, NotifsPort};

/// The crate's area name (the registry lists panels by it).
pub const AREA: &str = "people";
/// The heading of the left list the pages sit under (one of the eight of the old screen).
pub const GROUP: &str = "Account & people";
/// The pages of this area, by their deep-link name (`tab:<name>`).
pub const PAGES: &[&str] = &["cloud", "cloudroles", "notifications", "matrix", "announce"];
/// The title of each page as the old screen named it (the host's list shows it for a page without a panel too).
pub const TITLES: &[(&str, &str)] = &[("cloud", "Cloud mode"), ("cloudroles", "Cloud access"), ("notifications", "Notifications"), ("matrix", "Matrix account"), ("announce", "Announce this device")];
/// The words each page is found by in the search: `(page, words)` (the old `Tab::keywords`; the Matrix and Announce pages were part of Notifications and Network).
pub const KEYWORDS: &[(&str, &str)] = &[("cloud", cloud::KEYWORDS), ("cloudroles", cloudroles::KEYWORDS), ("notifications", notifs::KEYWORDS), ("matrix", matrix::KEYWORDS), ("announce", announce::KEYWORDS)];

/// The panels of this area over the in-memory fakes.
pub fn panels() -> Vec<Box<dyn SettingsPanel>> {
    panels_with(Box::new(ports::MemCloud::new(true)), Box::new(ports::MemRoles::new(true)), Box::new(ports::MemNotifs::new(true)), Box::new(ports::MemMatrix::new(true)), Box::new(ports::MemAnnounce::new(true)))
}

/// The panels of this area over these ports (the shell adapter passes the real ones).
pub fn panels_with(cloud: Box<dyn CloudPort>, roles: Box<dyn CloudRolesPort>, notifs: Box<dyn NotifsPort>, matrix: Box<dyn MatrixPort>, announce: Box<dyn AnnouncePort>) -> Vec<Box<dyn SettingsPanel>> {
    vec![Box::new(cloud::CloudPanel::new(cloud)), Box::new(cloudroles::CloudRolesPanel::new(roles)), Box::new(notifs::NotifsPanel::new(notifs)), Box::new(matrix::MatrixPanel::new(matrix)), Box::new(announce::AnnouncePanel::new(announce))]
}

#[cfg(test)]
mod cards_tests;
#[cfg(test)]
mod kit_tests;
#[cfg(test)]
mod panel_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tool_tests;
