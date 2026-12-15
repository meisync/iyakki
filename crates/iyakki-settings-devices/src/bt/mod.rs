//! The Bluetooth page as a library: plain value types, one port trait, the view model, the pane (state machine and keys), and an
//! in-memory fake. `iyakki-apps` draws the pane with the toolkit and implements the port over the hardware library.

pub mod fake;
pub mod model;
pub mod pane;
pub mod port;
pub mod types;

pub use fake::FakeBluetooth;
pub use model::*;
pub use pane::BluetoothPane;
pub use port::BtPort;
pub use types::*;

#[cfg(test)]
mod pane_tests;
