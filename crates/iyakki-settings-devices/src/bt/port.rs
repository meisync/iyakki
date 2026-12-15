//! The port through which the Bluetooth page reaches the machine. One trait, plain values ([`super::types`]); the adapter in `iyakki-apps`
//! (`apps/settings_adapters/bluetooth.rs`) implements it over the management socket, pairing, A2DP and tethering code of the hardware
//! library, and [`super::fake::FakeBluetooth`] implements it in memory. Every call is a single step: the bookkeeping (one attempt at a time,
//! the last outcome of each device, the log lines) is the model's.

use std::any::Any;
use std::sync::atomic::AtomicBool;

use super::types::*;

pub trait BtPort: Send + Sync {
    /// Words when the device control did not answer at all (the empty lists below are then not "none"); `None` when it answered.
    fn unserved(&self) -> Option<String> {
        None
    }

    // ---- the adapter: state, power, radio, firmware
    /// Read the controller, the radio switches and the firmware state now.
    fn state(&self) -> BtState;
    /// The one Bluetooth switch, on: frees the radio and powers the controller. A hardware block is reported, never worked around.
    fn switch_on(&self) -> Result<String, String>;
    /// The one Bluetooth switch, off.
    fn switch_off(&self) -> Result<String, String>;
    /// Advanced: only the radio switch (rfkill).
    fn set_radio(&self, on: bool) -> Result<String, String>;
    /// Advanced: only the power of controller `index`. `blocked` is (soft, hard) as the page last saw it, for the words of a refusal.
    fn power_controller(&self, index: u16, on: bool, blocked: (bool, bool)) -> Result<(), String>;
    /// "Load the Bluetooth driver anyway".
    fn load_driver(&self) -> Result<String, String>;

    // ---- scan
    /// Scan with controller `index` for `secs` seconds, or until `stop` is set. Blocks; the model calls it on its own thread.
    fn scan_until(&self, index: u16, secs: u64, stop: &AtomicBool) -> Result<Vec<Found>, String>;

    // ---- pairing
    fn pair(&self, device: &Found) -> Result<(), String>;
    fn pair_state(&self) -> PairState;
    /// Answer the confirmation question; false when nothing was waiting.
    fn pair_answer(&self, yes: bool) -> bool;
    /// Hand the typed passkey or PIN over (`None`: the person gave up); `Ok(false)` when nothing was waiting.
    fn pair_type(&self, text: Option<String>) -> Result<bool, String>;

    // ---- paired devices
    fn devices(&self) -> Vec<DeviceView>;
    fn device_connect(&self, address: &str) -> Result<(), String>;
    fn device_disconnect(&self, address: &str) -> Result<(), String>;
    /// Remove a paired device.
    fn device_forget(&self, address: &str) -> Result<(), String>;

    // ---- tethering
    fn tether_view(&self) -> TetherView;
    fn tether_connect(&self, address: &str) -> Result<(), String>;
    fn tether_disconnect(&self) -> Result<(), String>;
    /// The IPv4 address of the tether link, when it has one.
    fn tether_address(&self) -> Option<String>;
    /// The name of the tether link (shown in the log line of a connection).
    fn tether_iface(&self) -> String;

    // ---- audio (A2DP)
    fn audio_view(&self) -> AudioView;
    fn audio_connect(&self, address: &str) -> Result<(), String>;
    fn audio_disconnect(&self) -> Result<(), String>;
    /// Let phones pair for audio for two minutes (`on`), or close that.
    fn audio_pairing(&self, on: bool) -> Result<(), String>;

    // ---- the system log
    /// One outcome line of the page (a switch, a scan, a pairing, a connection, a tether, audio, a forget: never a PIN or a passkey) for the system log
    /// (F-SDK-2474). A port that keeps no log leaves it; the page reads the lines of its model and hands them here.
    fn system_log(&self, _line: &str) {}

    /// An opaque handle the caller wants the adapter to use (the core's Bluetooth audio route). An adapter that has no use for it ignores it.
    fn attach(&self, _handle: Box<dyn Any + Send + Sync>) {}
}
