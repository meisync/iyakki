//! The shared Devices pane library of Settings (`docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`, section 2.5): the `DevicesPane` that the
//! Network, Display, Sound, Storage, Updates and Overview pages read their rows through. Each area makes its own instance.
//!
//! The pane reaches the machine only through six small ports ([`ports`]): network, private MAC address, display, sound, Bluetooth and the
//! device broker. They answer plain values ([`types`]); the sentences that need the machine are made by the adapter. `iyakki-apps`
//! (`apps/settings_adapters/devices.rs`) implements the ports over the objects and functions the classic pages use, and
//! `iyakki_apps::apps::devices` re-exports this crate so the classic Settings, the Bluetooth page and the shell compile unchanged.
//! [`fakes::FakeDevices`] is a whole made-up machine for tests.
//!
//! The Bluetooth page lives here too ([`bt`]): `BluetoothPane` (state machine, rows to choose, keys, popups) over the `BtPort` trait with plain
//! value types and the in-memory `FakeBluetooth`. The page's drawing stays in `iyakki-apps` (`bluetooth_page.rs`, the toolkit's `Gfx`), and the
//! real port (management socket, pairing, A2DP, tethering through the hardware library) is `settings_adapters/bluetooth.rs` there.

pub mod bt;
pub mod fakes;
pub mod pane;
pub mod ports;
mod rows;
pub mod types;

pub use bt::{BluetoothPane, BtPort, FakeBluetooth};
pub use pane::DevicesPane;
pub use ports::{BluetoothPort, BrokerPort, DisplayPort, MacPort, NetworkPort, Ports, SoundPort};
pub use rows::{card_row, mic_rows, screen_in_use, BT_SOUND_TITLE, MIXER_HELP, MIXER_TITLE, T2_MIC_HELP, T2_MIC_TITLE, WEB_MIX_HELP, WEB_MIX_TITLE};
pub use types::*;

/// The Settings pages that read rows through a Devices pane (each makes its own instance).
pub const USERS: [&str; 6] = ["network", "display", "sound", "storage", "updates", "overview"];

#[cfg(test)]
mod tests;
