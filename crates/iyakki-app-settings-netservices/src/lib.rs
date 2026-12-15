//! Settings area `netservices` on the UI SDK (lanes S5 of `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`): the pages SSH tunnels, VPN, Domains and the
//! Remote access set (Remote access, Connect a client, Machines for flows, SFTP file server) as `SettingsPanel`s, each over its own port in [`ports`]. The
//! crate touches no machine: the real ports are the shell adapter's, [`ports::MemTunnels`], [`ports::MemVpn`], [`ports::MemDomains`] and
//! [`ports::MemRemote`] are the in-memory fakes the tests and the browser preview use. The old threads and channels are the real ports' workers: a panel
//! starts the slow work with a call and reads its answer on every heartbeat.
//!
//! The registry calls [`panels`] with no arguments (frozen in wave 0), so it still returns no panel: the old screen in `iyakki-apps` shows these pages until
//! the host is given real ports. The shell adapter builds the panels with [`panels_with`].

use std::rc::Rc;

use iyakki_settings_panel::SettingsPanel;

/// F-SDK-6301: the connection log under a chosen tunnel or VPN profile (last lines, secrets masked).
pub mod cards;
mod connlog;
mod draw;
pub mod domains;
mod kit;
pub mod ports;
pub mod remote;
pub mod sshtunnels;
pub mod vpn;

/// The crate's area name (the registry lists panels by it).
pub const AREA: &str = "netservices";
/// The heading of the left list the pages sit under (one of the eight of the old screen).
pub const GROUP: &str = "Network & sharing";
/// The pages of this area, by their deep-link name (`tab:<name>`).
pub const PAGES: &[&str] = &["sshtunnels", "vpn", "domains", "remote", "connect", "machines", "sftp", "clientmode"];
/// The words each page is found by in the search: `(page, words)` (the old `Tab::keywords`; Connect, Machines and SFTP were sections of Remote access).
pub const KEYWORDS: &[(&str, &str)] = &[
    ("sshtunnels", sshtunnels::KEYWORDS),
    ("vpn", vpn::KEYWORDS),
    ("domains", domains::KEYWORDS),
    ("remote", remote::KEYWORDS),
    ("connect", remote::KEYWORDS_CONNECT),
    ("machines", remote::KEYWORDS_MACHINES),
    ("sftp", remote::KEYWORDS_SFTP),
    ("clientmode", remote::KEYWORDS_MODE),
];

/// The panels the registry lists today: none (see the crate doc). Use [`panels_with`].
pub fn panels() -> Vec<Box<dyn SettingsPanel>> {
    Vec::new()
}

/// The panels of this area over the in-memory fakes (the browser preview and the tests), in the order of [`PAGES`].
pub fn preview_panels() -> Vec<Box<dyn SettingsPanel>> {
    panels_with(Box::new(ports::MemTunnels::new()), Box::new(ports::MemVpn::new()), Box::new(ports::MemDomains::new()), Rc::new(ports::MemRemote::new()))
}

/// The panels of this area over these ports (the shell adapter passes the real ones), in the order of [`PAGES`].
pub fn panels_with(tunnels: Box<dyn ports::SshTunnelsPort>, vpn: Box<dyn ports::VpnPort>, domains: Box<dyn ports::DomainsPort>, remote: Rc<dyn ports::RemotePort>) -> Vec<Box<dyn SettingsPanel>> {
    let mut v: Vec<Box<dyn SettingsPanel>> = vec![Box::new(sshtunnels::SshTunnelsPanel::new(tunnels)), Box::new(vpn::VpnPanel::new(vpn)), Box::new(domains::DomainsPanel::new(domains))];
    v.extend(remote::set(remote));
    v
}

#[cfg(test)]
mod domains_cards_tests;
#[cfg(test)]
mod domains_tests;
// F-SDK-7498: the certificate list of the Domains form (a failed call is not "none"); its own file.
#[cfg(test)]
mod domains_certs_tests;
#[cfg(test)]
mod kit_tests;
#[cfg(test)]
mod pick_tests;
#[cfg(test)]
mod connect_more_tests;
#[cfg(test)]
mod connect_offer_tests;
#[cfg(test)]
mod connect_signout_tests;
#[cfg(test)]
mod connect_tiles_tests;
#[cfg(test)]
mod remote_rows_tests;
#[cfg(test)]
mod remote_tests;
#[cfg(test)]
mod sshtunnels_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod vpn_tests;
#[cfg(test)]
mod walk_tests;
