//! Settings area `firewall-shares` on the UI SDK (lane S4 of `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`): the pages Firewall (with its simple
//! view) and Shared folders as `SettingsPanel`s. Each takes everything from its own port ([`ports::FirewallSettingsPort`], [`ports::SharesPort`]) and
//! never touches the machine. The Firewall panel embeds the SDK app `iyakki-app-firewall` for its Status view. "Share internet" is not here: it stays
//! in the network area.
//!
//! The registry calls [`panels`] with no arguments (frozen in wave 0), so it still returns no panel: the old screen in `iyakki-apps` shows these
//! two pages until the host is given real ports. The host builds the panels with [`panels_with`], handing over the shell's ports.

use iyakki_settings_panel::SettingsPanel;

pub mod firewall;
pub mod ports;
pub mod shares;
mod ui;

pub use ui::Ink;

/// The crate's area name (the registry lists panels by it).
pub const AREA: &str = "firewall-shares";
/// The heading of the left list the pages sit under (one of the eight of the old screen).
pub const GROUP: &str = "Network & sharing";
/// The pages of this area, by their deep-link name (`tab:<name>`).
pub const PAGES: &[&str] = &["firewall", "shares"];
/// The words each page is found by in the search: `(page, words)`, the old `Tab::keywords`.
pub const KEYWORDS: &[(&str, &str)] = &[
    ("firewall", "firewall block incoming connections allow dns hostname ip range cidr port ssh ping nftables nft netfilter lockout revert keep blocked security network"),
    ("shares", "share shared folder web http website serve publish download upload lan network qr link token password files local network phone preview site"),
];

/// The search words of a page of this area (empty for a name it does not own).
pub fn keywords_of(page: &str) -> &'static str {
    KEYWORDS.iter().find(|(p, _)| *p == page).map_or("", |(_, w)| w)
}

/// The panels the registry lists today: none (see the crate doc). Use [`panels_with`].
pub fn panels() -> Vec<Box<dyn SettingsPanel>> {
    Vec::new()
}

/// The two panels over the given ports (the shell's, or the in-memory fakes of [`ports`] in a test or the browser preview), in the order of [`PAGES`].
pub fn panels_with(firewall: Box<dyn ports::FirewallSettingsPort>, shares: Box<dyn ports::SharesPort>) -> Vec<Box<dyn SettingsPanel>> {
    vec![Box::new(firewall::FirewallPanel::new(firewall)), Box::new(shares::SharesPanel::new(shares))]
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod walk_tests;
#[cfg(test)]
mod firewall_tests;
#[cfg(test)]
mod casting_tests;
#[cfg(test)]
mod outgoing_tests;
#[cfg(test)]
mod shares_tests;
