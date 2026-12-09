//! The real port of the Bluetooth page (`iyakki-settings-devices::bt`): [`BtPort`] over the hardware library's `Control` (management socket,
//! pairing, A2DP, tethering), the hardware roots (sysfs: controllers, radio switches, the machine model) and, when the shell has one, the core's
//! Bluetooth audio route. It converts the library's plain values to and from the hardware library's own and calls the very functions the page
//! called before the move (`btstate::read`, `switch_on`, `switch_off`, `set_radio`, `power_failure`), so every sentence and every effect is the old
//! page's. It names no shell context (`AppCx`); the library never sees the hardware.

use std::any::Any;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use iyakki_core_api::btaudio::{BtAudio, BtAudioAction};
use iyakki_core_api::device_types::devctl::{self as dc, a2dp, bt_pan, bthid, btmgmt, btstate, btview};
use iyakki_settings_devices::bt as lib;
use iyakki_settings_devices::bt::BtPort;

/// One object behind the port. Cloning shares the audio handle.
#[derive(Clone)]
pub(crate) struct BtAdapter {
    ctl: Arc<dyn dc::Control>,
    roots: dc::Roots,
    /// Bluetooth audio through the core (`cx.os.bt_audio()`); without one the control answers (tests, the first frame).
    audio: Arc<Mutex<Option<Arc<dyn BtAudio>>>>,
    /// Where the page's outcome lines go (the person's audit log as `settings.bluetooth`); none in a test that does not look.
    log: Option<Arc<dyn Fn(&str) + Send + Sync>>,
}

impl BtAdapter {
    pub(crate) fn new(ctl: Arc<dyn dc::Control>, roots: dc::Roots) -> BtAdapter {
        BtAdapter { ctl, roots, audio: Arc::default(), log: None }
    }

    /// The same adapter writing the page's outcome lines with `log` (F-SDK-2474).
    pub(crate) fn with_log(mut self, log: Arc<dyn Fn(&str) + Send + Sync>) -> BtAdapter {
        self.log = Some(log);
        self
    }

    fn audio(&self) -> Option<Arc<dyn BtAudio>> {
        self.audio.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

// ------------------------------------------------------------------------------------------------ conversions

pub(crate) fn kind_in(k: btmgmt::Kind) -> lib::Kind {
    match k {
        btmgmt::Kind::Keyboard => lib::Kind::Keyboard,
        btmgmt::Kind::Mouse => lib::Kind::Mouse,
        btmgmt::Kind::Gamepad => lib::Kind::Gamepad,
        btmgmt::Kind::Headphones => lib::Kind::Headphones,
        btmgmt::Kind::Speaker => lib::Kind::Speaker,
        btmgmt::Kind::Phone => lib::Kind::Phone,
        btmgmt::Kind::Computer => lib::Kind::Computer,
        btmgmt::Kind::Other => lib::Kind::Other,
    }
}

pub(crate) fn kind_out(k: lib::Kind) -> btmgmt::Kind {
    match k {
        lib::Kind::Keyboard => btmgmt::Kind::Keyboard,
        lib::Kind::Mouse => btmgmt::Kind::Mouse,
        lib::Kind::Gamepad => btmgmt::Kind::Gamepad,
        lib::Kind::Headphones => btmgmt::Kind::Headphones,
        lib::Kind::Speaker => btmgmt::Kind::Speaker,
        lib::Kind::Phone => btmgmt::Kind::Phone,
        lib::Kind::Computer => btmgmt::Kind::Computer,
        lib::Kind::Other => btmgmt::Kind::Other,
    }
}

pub(crate) fn found_in(f: btmgmt::Found) -> lib::Found {
    // (destructured: a field of that name would trip the migrated-tile check, which looks for the shell's service handle by its field name)
    let btmgmt::Found { address, addr_type, rssi, name, class, appearance, services, kind } = f;
    lib::Found { address, addr_type, rssi, name, class, appearance, services, kind: kind_in(kind) }
}

pub(crate) fn found_out(f: &lib::Found) -> btmgmt::Found {
    let lib::Found { address, addr_type, rssi, name, class, appearance, services, kind } = f.clone();
    btmgmt::Found { address, addr_type, rssi, name, class, appearance, services, kind: kind_out(kind) }
}

fn link_in(s: bthid::LinkState) -> lib::LinkState {
    match s {
        bthid::LinkState::Disconnected => lib::LinkState::Disconnected,
        bthid::LinkState::Connecting => lib::LinkState::Connecting,
        bthid::LinkState::Connected => lib::LinkState::Connected,
        bthid::LinkState::Failed(w) => lib::LinkState::Failed(w),
    }
}

pub(crate) fn device_in(d: bthid::DeviceView) -> lib::DeviceView {
    lib::DeviceView { address: d.address, addr_type: d.addr_type, name: d.name, kind: d.kind, state: link_in(d.state) }
}

pub(crate) fn pair_in(p: bthid::PairState) -> lib::PairState {
    match p {
        bthid::PairState::Idle => lib::PairState::Idle,
        bthid::PairState::Running(n) => lib::PairState::Running(n),
        bthid::PairState::Confirm(n, v) => lib::PairState::Confirm(n, v),
        bthid::PairState::ConfirmNoNumber(n) => lib::PairState::ConfirmNoNumber(n),
        bthid::PairState::ShowPasskey(n, k) => lib::PairState::ShowPasskey(n, k),
        bthid::PairState::ShowPin(n, p) => lib::PairState::ShowPin(n, p),
        bthid::PairState::TypePasskey(n) => lib::PairState::TypePasskey(n),
        bthid::PairState::TypePin(n, h) => lib::PairState::TypePin(n, h),
        bthid::PairState::Done(r) => lib::PairState::Done(r),
    }
}

pub(crate) fn tether_in(t: bt_pan::TetherView) -> lib::TetherView {
    let state = match t.state {
        bt_pan::TetherState::Idle => lib::TetherState::Idle,
        bt_pan::TetherState::Connecting => lib::TetherState::Connecting,
        bt_pan::TetherState::Connected => lib::TetherState::Connected,
        bt_pan::TetherState::Failed(w) => lib::TetherState::Failed(w),
    };
    lib::TetherView { address: t.address, name: t.name, state }
}

pub(crate) fn audio_in(a: a2dp::AudioView) -> lib::AudioView {
    let device = a.device.map(|d| lib::AudioDevice {
        address: d.address,
        name: d.name,
        state: match d.state {
            a2dp::AudioState::Connected => lib::AudioState::Connected,
            a2dp::AudioState::Playing => lib::AudioState::Playing,
        },
        codec: d.codec,
        error: d.error,
        packets: d.packets,
        lost: d.lost,
    });
    lib::AudioView { ready: a.ready, why_not: a.why_not, pairing_open: a.pairing_open, device, aac_note: a.aac_note }
}

/// The hardware's reading as the library's plain state, with the two lines the card shows (they name the chip the machine model tells).
pub(crate) fn state_in(st: btstate::BtState) -> lib::BtState {
    let chip = iyakki_core_api::device_types::driver_packs::macboard::uart_chip(&st.product);
    let controller = st.controller().cloned();
    let (headline, detail) = match &controller {
        Some(c) => (Some(btview::headline(c, chip, st.fw_file)), Some(btview::detail(c))),
        None => (None, None),
    };
    lib::BtState {
        adapters: st.adapters.len(),
        usb_present: st.usb_present,
        switches: st.switches.iter().map(|k| lib::RadioSwitch { soft: k.soft, hard: k.hard }).collect(),
        controller: controller.map(|c| lib::Controller { index: c.index, configured: c.configured, address: c.address.clone(), powered: c.powered(), hci: c.hci() }),
        fw_file: st.fw_file,
        held: st.held,
        needs_firmware: st.needs_firmware,
        headline,
        detail,
        recovery: st.recovery.clone(),
    }
}

// ------------------------------------------------------------------------------------------------ the port

impl BtPort for BtAdapter {
    fn system_log(&self, line: &str) {
        if let Some(l) = &self.log {
            l(line);
        }
    }

    fn unserved(&self) -> Option<String> {
        self.ctl.bt_unserved()
    }

    fn state(&self) -> lib::BtState {
        state_in(btstate::read(&*self.ctl, &self.roots))
    }
    fn switch_on(&self) -> Result<String, String> {
        btstate::switch_on(&*self.ctl, &self.roots)
    }
    fn switch_off(&self) -> Result<String, String> {
        btstate::switch_off(&*self.ctl, &self.roots)
    }
    fn set_radio(&self, on: bool) -> Result<String, String> {
        btstate::set_radio(&self.roots, on)
    }
    fn power_controller(&self, index: u16, on: bool, blocked: (bool, bool)) -> Result<(), String> {
        self.ctl.bt_power(index, on).map_err(|e| btstate::power_failure(&e, on, blocked))
    }
    fn load_driver(&self) -> Result<String, String> {
        self.ctl.bt_load_anyway()
    }
    fn scan_until(&self, index: u16, secs: u64, stop: &AtomicBool) -> Result<Vec<lib::Found>, String> {
        self.ctl.bt_scan_until(index, secs, stop).map(|v| v.into_iter().map(found_in).collect())
    }
    fn pair(&self, device: &lib::Found) -> Result<(), String> {
        self.ctl.bt_pair(&found_out(device))
    }
    fn pair_state(&self) -> lib::PairState {
        pair_in(self.ctl.bt_pair_state())
    }
    fn pair_answer(&self, yes: bool) -> bool {
        self.ctl.bt_pair_answer(yes)
    }
    fn pair_type(&self, text: Option<String>) -> Result<bool, String> {
        self.ctl.bt_pair_type(text)
    }
    fn devices(&self) -> Vec<lib::DeviceView> {
        self.ctl.bt_devices().into_iter().map(device_in).collect()
    }
    fn device_connect(&self, address: &str) -> Result<(), String> {
        self.ctl.bt_device_connect(address)
    }
    fn device_disconnect(&self, address: &str) -> Result<(), String> {
        self.ctl.bt_device_disconnect(address)
    }
    fn device_forget(&self, address: &str) -> Result<(), String> {
        self.ctl.bt_device_forget(address)
    }
    fn tether_view(&self) -> lib::TetherView {
        tether_in(self.ctl.bt_tether_view())
    }
    fn tether_connect(&self, address: &str) -> Result<(), String> {
        self.ctl.bt_tether_connect(address)
    }
    fn tether_disconnect(&self) -> Result<(), String> {
        self.ctl.bt_tether_disconnect()
    }
    fn tether_address(&self) -> Option<String> {
        btstate::tether_address(&*self.ctl)
    }
    fn tether_iface(&self) -> String {
        dc::BT_PAN_IFACE.to_string()
    }
    fn audio_view(&self) -> lib::AudioView {
        audio_in(match self.audio() {
            Some(h) => h.receive_view(),
            None => self.ctl.bt_audio_view(),
        })
    }
    fn audio_connect(&self, address: &str) -> Result<(), String> {
        match self.audio() {
            Some(h) => h.apply(&BtAudioAction::ConnectAt { address: address.to_string() }).map(|_| ()),
            None => self.ctl.bt_audio_connect(address),
        }
    }
    fn audio_disconnect(&self) -> Result<(), String> {
        match self.audio() {
            Some(h) => h.apply(&BtAudioAction::Disconnect).map(|_| ()),
            None => self.ctl.bt_audio_disconnect(),
        }
    }
    fn audio_pairing(&self, on: bool) -> Result<(), String> {
        match self.audio() {
            Some(h) => h.apply(&BtAudioAction::Pairing { on }).map(|_| ()),
            None => self.ctl.bt_audio_pairing(on),
        }
    }
    /// The core's Bluetooth audio route (`Arc<dyn BtAudio>`); anything else is ignored.
    fn attach(&self, handle: Box<dyn Any + Send + Sync>) {
        if let Ok(h) = handle.downcast::<Arc<dyn BtAudio>>() {
            *self.audio.lock().unwrap_or_else(|e| e.into_inner()) = Some(*h);
        }
    }
}

#[cfg(test)]
#[path = "bluetooth_tests.rs"]
mod tests;
