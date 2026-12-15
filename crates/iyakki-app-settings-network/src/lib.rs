//! Settings area `network` on the UI SDK (row F-SDK-2468, lane H of alpha.11; wave 0 of `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`): the pages
//! Network, Link, Share internet and Bluetooth as `SettingsPanel`s, each over its own port. The crate touches no machine: the real ports are the shell
//! adapter's, [`ports::MemNetwork`], [`ports::MemLink`] and [`shareports::MemShare`] are the in-memory fakes the tests and the browser preview use, and the
//! Bluetooth page takes the library's `BtPort` with its `FakeBluetooth`. The old threads are the real ports' workers: a panel starts the slow work with a
//! call and reads its end on every heartbeat.
//!
//! D-NETWORK-01 (see [`guard`]): a change that can cut the connection in use says in words which connection it will cut, asks, and offers Revert for 30
//! seconds after it is applied.
//!
//! The registry calls [`panels`] with no arguments (frozen in wave 0), so it still returns no panel; the shell adapter builds the panels with
//! [`panels_with`].

use std::sync::Arc;

use iyakki_settings_panel::SettingsPanel;

pub mod bluetooth;
mod cards;
mod draw;
pub mod guard;
mod kit;
pub mod link;
pub mod network;
pub mod ports;
pub mod share;
pub mod shareports;

/// The crate's area name (the registry lists panels by it).
pub const AREA: &str = "network";
/// The heading of the left list the pages sit under (one of the eight of the old screen).
pub const GROUP: &str = "Network & sharing";
/// The pages of this area, by their deep-link name (`tab:<name>`).
pub const PAGES: &[&str] = &["network", "link", "internetshare", "bluetooth"];
/// The words each page is found by in the search: `(page, words)`.
pub const KEYWORDS: &[(&str, &str)] = &[
    ("network", network::KEYWORDS),
    ("link", link::KEYWORDS),
    ("internetshare", share::KEYWORDS),
    ("bluetooth", bluetooth::KEYWORDS),
];
/// The title of each page as the old screen named it.
pub const TITLES: &[(&str, &str)] = &[("network", "Network"), ("link", "Link"), ("internetshare", "Share internet"), ("bluetooth", "Bluetooth")];

/// The panels the registry lists today: none (see the crate doc). Use [`panels_with`].
pub fn panels() -> Vec<Box<dyn SettingsPanel>> {
    Vec::new()
}

/// The panels of this area over the in-memory fakes (the browser preview and the tests), in the order of [`PAGES`].
pub fn preview_panels() -> Vec<Box<dyn SettingsPanel>> {
    panels_with(Box::new(ports::MemNetwork::new()), Box::new(ports::MemLink::new()), Box::new(shareports::MemShare::new()), Arc::new(iyakki_settings_devices::FakeBluetooth::working()))
}

/// Like [`panels_with`], and the Network page's "Look for Wi-Fi" opens the shell's Wi-Fi picker popup instead of the inline list (KI-5974).
pub fn panels_with_popup(network: Box<dyn ports::NetworkPort>, link: Box<dyn ports::LinkPort>, share: Box<dyn shareports::SharePort>, bluetooth: Arc<dyn iyakki_settings_devices::BtPort>) -> Vec<Box<dyn SettingsPanel>> {
    vec![Box::new(network::NetworkPanel::new(network).with_wifi_popup()), Box::new(link::LinkPanel::new(link)), Box::new(share::SharePanel::new(share)), Box::new(bluetooth::BluetoothPanel::new(bluetooth))]
}

/// Like [`panels_with_popup`], and the Bluetooth page has the phone's messages, calls and allowed numbers over this port (F-NET-36).
pub fn panels_with_popup_phone(network: Box<dyn ports::NetworkPort>, link: Box<dyn ports::LinkPort>, share: Box<dyn shareports::SharePort>, bluetooth: Arc<dyn iyakki_settings_devices::BtPort>, phone: Box<dyn iyakki_ui_sdk::phone::PhonePort>) -> Vec<Box<dyn SettingsPanel>> {
    vec![Box::new(network::NetworkPanel::new(network).with_wifi_popup()), Box::new(link::LinkPanel::new(link)), Box::new(share::SharePanel::new(share)), Box::new(bluetooth::BluetoothPanel::new(bluetooth).with_phone(phone))]
}

/// The panels of this area over these ports (the shell adapter passes the real ones), in the order of [`PAGES`].
pub fn panels_with(network: Box<dyn ports::NetworkPort>, link: Box<dyn ports::LinkPort>, share: Box<dyn shareports::SharePort>, bluetooth: Arc<dyn iyakki_settings_devices::BtPort>) -> Vec<Box<dyn SettingsPanel>> {
    vec![Box::new(network::NetworkPanel::new(network)), Box::new(link::LinkPanel::new(link)), Box::new(share::SharePanel::new(share)), Box::new(bluetooth::BluetoothPanel::new(bluetooth))]
}

#[cfg(test)]
mod bluetooth_tests;
#[cfg(test)]
mod bluetooth_phone_tests;
#[cfg(test)]
mod guard_tests;
#[cfg(test)]
mod kit_tests;
#[cfg(test)]
mod link_tests;
#[cfg(test)]
mod network_tests;
#[cfg(test)]
mod share_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod walk_tests;
