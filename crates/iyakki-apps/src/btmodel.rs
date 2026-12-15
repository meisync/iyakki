//! The view model of Settings -> Bluetooth, as the rest of `iyakki-apps` and the shell know it.
//!
//! The model itself (the single switch with its reason, the paired devices, the nearby list, one attempt at a time, the outcomes, the log lines)
//! moved into the library `iyakki-settings-devices` (`bt::BtModel`, over the `BtPort` trait). What stays here is what touches the hardware:
//! [`BtModel::new`] makes the library model over the real port (`apps/settings_adapters/bluetooth.rs`: the `Control` of the hardware library and
//! its roots), and [`pairing_notice`] reads the machine's own pairing state for the shell when Settings is not open. The model's types are the
//! library's.

use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Mutex};

pub use iyakki_core_api::device_types::devctl::{Control, Roots};
pub use iyakki_settings_devices::bt::{
    AudioDevice, AudioState, AudioView, BtState, BtView, Controller, DeviceView, Fix, Found, Icon, Kind, LinkState, Nearby, NearbyRow, PairState, PairedRow, RadioSwitch, RowAct, ScanView, Switch, TetherState, TetherView, Tone, NEARBY_SHOWN, SCAN_SECS, TICKS_PER_SEC,
};
use iyakki_core_api::device_types::devctl::bthid;
use iyakki_settings_devices::bt as lib;

use crate::apps::settings_adapters::bluetooth::BtAdapter;

/// The library's view model over the real port of this machine (or of a fake `Control`, in tests). Every method of the library model is reached
/// through `Deref`.
pub struct BtModel {
    inner: lib::BtModel,
}

impl BtModel {
    pub fn new(ctl: Arc<dyn Control>, roots: Roots) -> BtModel {
        BtModel { inner: lib::BtModel::new(Arc::new(BtAdapter::new(ctl, roots))) }
    }

    /// Bluetooth audio goes through this handle (the core's, guarded); without one the control answers (tests, the first frame). The library
    /// model hands the handle to the port as an opaque value; this typed method is the one the callers use (a concrete handle coerces here).
    pub fn set_bt_audio(&mut self, h: Arc<dyn iyakki_core_api::btaudio::BtAudio>) {
        self.inner.set_bt_audio(h);
    }
}

impl Deref for BtModel {
    type Target = lib::BtModel;
    fn deref(&self) -> &lib::BtModel {
        &self.inner
    }
}

impl DerefMut for BtModel {
    fn deref_mut(&mut self) -> &mut lib::BtModel {
        &mut self.inner
    }
}

/// The text the shell shows when a pairing needs the person while Settings is not open (an incoming request), if any.
pub fn pairing_notice(ctl: &dyn Control) -> Option<String> {
    match ctl.bt_pair_state() {
        bthid::PairState::Confirm(n, _) | bthid::PairState::ConfirmNoNumber(n) => Some(format!("{n} wants to pair. Open Settings, Bluetooth to answer.")),
        bthid::PairState::ShowPasskey(n, _) | bthid::PairState::ShowPin(n, _) => Some(format!("{n} is pairing: Settings, Bluetooth shows what to type.")),
        bthid::PairState::TypePasskey(n) | bthid::PairState::TypePin(n, _) => Some(format!("{n} is pairing: Settings, Bluetooth asks for the number it shows.")),
        _ => None,
    }
}

static LAST_NOTICE: Mutex<String> = Mutex::new(String::new());

/// [`pairing_notice`] once per request (the shell calls it every second or so and must not repeat itself).
pub fn next_pairing_notice(ctl: &dyn Control) -> Option<String> {
    let now = pairing_notice(ctl);
    let mut last = LAST_NOTICE.lock().unwrap_or_else(|e| e.into_inner());
    match now {
        Some(n) if *last != n => {
            *last = n.clone();
            Some(n)
        }
        Some(_) => None,
        None => {
            last.clear();
            None
        }
    }
}

#[cfg(test)]
#[path = "btmodel_tests.rs"]
mod tests;
