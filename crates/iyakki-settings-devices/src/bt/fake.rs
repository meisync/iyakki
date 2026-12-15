//! An in-memory Bluetooth machine behind [`BtPort`]: a controller that can be on, off, blocked or without firmware; a scan that answers a
//! scripted list or a scripted failure; a pairing that starts in a scripted state (a numeric comparison, a typed passkey, a PIN ...); paired
//! devices that connect, fail and disconnect as scripted; tethering and audio. Every call is kept in order ([`FakeBluetooth::calls`]); what a
//! person typed for a passkey or PIN is kept apart ([`FakeBluetooth::typed`]) and never appears in the calls.

use std::any::Any;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use super::port::BtPort;
use super::types::*;

/// What the made-up machine is and what it will do. Change it with [`FakeBluetooth::set`].
#[derive(Clone)]
pub struct BtMachine {
    pub state: BtState,
    /// A power request fails with this sentence.
    pub power_error: Option<String>,
    /// The scan answers this list (the first scan's error, when set, is used up first).
    pub scan: Vec<Found>,
    pub scan_error: Option<String>,
    /// The scan runs until it is stopped (a test stops it with the page's Stop or Close).
    pub scan_blocks: bool,
    pub devices: Vec<DeviceView>,
    pub pair: PairState,
    /// The state a pairing starts in.
    pub pair_on_start: PairState,
    /// Connecting a paired device is refused with this sentence.
    pub connect_error: Option<String>,
    pub tether: TetherView,
    /// The state a tether request starts in.
    pub tether_next: TetherState,
    pub tether_refusal: Option<String>,
    pub tether_ip: Option<String>,
    pub audio: AudioView,
    /// What "load the driver anyway" says.
    pub load_driver_says: String,
}

impl BtMachine {
    /// A PC with a working, powered controller and one paired keyboard.
    pub fn working() -> BtMachine {
        BtMachine {
            state: BtState {
                adapters: 1,
                usb_present: false,
                switches: vec![RadioSwitch { soft: false, hard: false }],
                controller: Some(Controller { index: 0, configured: true, address: "11:22:33:44:55:66".into(), powered: true, hci: "hci0".into() }),
                fw_file: false,
                held: false,
                needs_firmware: false,
                headline: Some("Controller hci0: Intel".into()),
                detail: Some("address 11:22:33:44:55:66 · powered on".into()),
                recovery: None,
            },
            power_error: None,
            scan: vec![],
            scan_error: None,
            scan_blocks: false,
            devices: vec![DeviceView { address: "AA:BB:CC:DD:EE:01".into(), addr_type: 0, name: "K380".into(), kind: "keyboard".into(), state: LinkState::Disconnected }],
            pair: PairState::Idle,
            pair_on_start: PairState::Confirm("MX Anywhere".into(), 123456),
            connect_error: None,
            tether: TetherView::idle(),
            tether_next: TetherState::Connecting,
            tether_refusal: None,
            tether_ip: None,
            audio: AudioView { ready: true, ..Default::default() },
            load_driver_says: "Bluetooth: 2 driver file(s) given back".into(),
        }
    }

    /// A Mac whose controller runs in its ROM state: no address, no firmware file, drivers set aside.
    pub fn rom() -> BtMachine {
        let mut m = BtMachine::working();
        m.state.needs_firmware = true;
        m.state.held = true;
        m.state.controller = Some(Controller { index: 0, configured: false, address: "00:00:00:00:00:00".into(), powered: false, hci: "hci0".into() });
        m.state.headline = Some("Controller hci0: BCM4364 (ROM state, no firmware file)".into());
        m.state.detail = Some("address 00:00:00:00:00:00 (not set) · cannot be powered until it has an address".into());
        m.devices.clear();
        m
    }

    /// No Bluetooth adapter at all.
    pub fn none() -> BtMachine {
        let mut m = BtMachine::working();
        m.state = BtState::default();
        m.devices.clear();
        m
    }
}

/// One fake machine behind the Bluetooth port. Cloning shares it.
#[derive(Clone)]
pub struct FakeBluetooth {
    m: Arc<Mutex<BtMachine>>,
    calls: Arc<Mutex<Vec<String>>>,
    sys: Arc<Mutex<Vec<String>>>,
    typed: Arc<Mutex<Option<Option<String>>>>,
    attached: Arc<Mutex<usize>>,
    unserved: Arc<Mutex<Option<String>>>,
}

impl FakeBluetooth {
    pub fn new(m: BtMachine) -> FakeBluetooth {
        FakeBluetooth { m: Arc::new(Mutex::new(m)), calls: Arc::default(), sys: Arc::default(), typed: Arc::default(), attached: Arc::default(), unserved: Arc::default() }
    }

    pub fn working() -> FakeBluetooth {
        FakeBluetooth::new(BtMachine::working())
    }

    pub fn rom() -> FakeBluetooth {
        FakeBluetooth::new(BtMachine::rom())
    }

    pub fn none() -> FakeBluetooth {
        FakeBluetooth::new(BtMachine::none())
    }

    /// Change the made-up machine (a device walks away, the phone answers, the radio is blocked ...).
    pub fn set(&self, f: impl FnOnce(&mut BtMachine)) {
        f(&mut self.m.lock().unwrap());
    }

    /// Make the device control not answer (`Some(what)`) or answer again (`None`).
    pub fn set_unserved(&self, what: Option<&str>) {
        *self.unserved.lock().unwrap() = what.map(str::to_string);
    }

    pub fn read<T>(&self, f: impl FnOnce(&BtMachine) -> T) -> T {
        f(&self.m.lock().unwrap())
    }

    /// What was asked of the machine, in order (`power 0 true`, `scan 0 15`, `pair AA:..`, `connect AA:..` ...).
    /// The lines the page handed to the system log, in order.
    pub fn system_lines(&self) -> Vec<String> {
        self.sys.lock().unwrap().clone()
    }

    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    pub fn count(&self, what: &str) -> usize {
        self.calls().iter().filter(|c| c.starts_with(what)).count()
    }

    /// What the person typed for the last passkey or PIN prompt (`Some(None)`: they gave up). Never in [`calls`](Self::calls).
    pub fn typed(&self) -> Option<Option<String>> {
        self.typed.lock().unwrap().clone()
    }

    /// How many opaque handles were attached.
    pub fn attached(&self) -> usize {
        *self.attached.lock().unwrap()
    }

    fn log(&self, c: impl Into<String>) {
        self.calls.lock().unwrap().push(c.into());
    }

    fn set_power(&self, on: bool) {
        let mut m = self.m.lock().unwrap();
        if let Some(c) = m.state.controller.as_mut() {
            c.powered = on;
        }
    }
}

impl BtPort for FakeBluetooth {
    fn system_log(&self, line: &str) {
        self.sys.lock().unwrap().push(line.to_string());
    }
    fn unserved(&self) -> Option<String> {
        self.unserved.lock().unwrap().clone()
    }
    fn state(&self) -> BtState {
        self.m.lock().unwrap().state.clone()
    }

    fn switch_on(&self) -> Result<String, String> {
        self.log("switch on");
        let mut m = self.m.lock().unwrap();
        if m.state.hard_blocked() {
            return Err("Blocked by the hardware switch: switch Bluetooth on with the key or switch on the machine first.".into());
        }
        for k in m.state.switches.iter_mut() {
            k.soft = false;
        }
        if let Some(e) = &m.power_error {
            return Err(e.clone());
        }
        let has_switch = !m.state.switches.is_empty();
        match m.state.controller.as_mut() {
            Some(c) if c.configured => {
                c.powered = true;
                Ok("Bluetooth is on.".into())
            }
            Some(_) => Err("The controller is not set up: it has no address until its firmware is installed.".into()),
            None if has_switch => Ok("The Bluetooth radio is on.".into()),
            None => Err("There is no Bluetooth controller to switch on.".into()),
        }
    }

    fn switch_off(&self) -> Result<String, String> {
        self.log("switch off");
        let mut m = self.m.lock().unwrap();
        if let Some(c) = m.state.controller.as_mut().filter(|c| c.configured) {
            c.powered = false;
        }
        for k in m.state.switches.iter_mut().filter(|k| !k.hard) {
            k.soft = true;
        }
        Ok("Bluetooth is off.".into())
    }

    fn set_radio(&self, on: bool) -> Result<String, String> {
        self.log(format!("radio {on}"));
        let mut m = self.m.lock().unwrap();
        if m.state.hard_blocked() && on {
            return Err("Blocked by the hardware switch: switch Bluetooth on with the key or switch on the machine first.".into());
        }
        if m.state.switches.is_empty() {
            return Err("This adapter has no radio switch.".into());
        }
        for k in m.state.switches.iter_mut() {
            k.soft = !on;
        }
        Ok(format!("The Bluetooth radio is {}.", if on { "on" } else { "off" }))
    }

    fn power_controller(&self, index: u16, on: bool, blocked: (bool, bool)) -> Result<(), String> {
        self.log(format!("power {index} {on}"));
        if on && blocked.1 {
            return Err("Blocked by the hardware switch: switch Bluetooth on with the key or switch on the machine first.".into());
        }
        if on && blocked.0 {
            return Err("The radio is switched off: turn the radio on (Advanced) first.".into());
        }
        if let Some(e) = self.m.lock().unwrap().power_error.clone() {
            return Err(e);
        }
        self.set_power(on);
        Ok(())
    }

    fn load_driver(&self) -> Result<String, String> {
        self.log("load anyway");
        let mut m = self.m.lock().unwrap();
        m.state.held = false;
        Ok(m.load_driver_says.clone())
    }

    fn scan_until(&self, index: u16, secs: u64, stop: &AtomicBool) -> Result<Vec<Found>, String> {
        let blocks = self.m.lock().unwrap().scan_blocks;
        if blocks {
            // runs until stopped; yields instead of sleeping, and gives up after a very long time so a test that forgot to stop cannot hang
            for _ in 0..50_000_000u32 {
                if stop.load(Ordering::Relaxed) {
                    self.log("scan stopped");
                    break;
                }
                std::thread::yield_now();
            }
        }
        self.log(format!("scan {index} {secs}"));
        let mut m = self.m.lock().unwrap();
        match m.scan_error.take() {
            Some(e) => Err(e),
            None => Ok(m.scan.clone()),
        }
    }

    fn pair(&self, device: &Found) -> Result<(), String> {
        self.log(format!("pair {}", device.address));
        let mut m = self.m.lock().unwrap();
        m.pair = m.pair_on_start.clone();
        Ok(())
    }

    fn pair_state(&self) -> PairState {
        self.m.lock().unwrap().pair.clone()
    }

    fn pair_answer(&self, yes: bool) -> bool {
        self.log(format!("answer {yes}"));
        true
    }

    fn pair_type(&self, text: Option<String>) -> Result<bool, String> {
        self.log(format!("type {}", if text.is_some() { "sent" } else { "cancelled" }));
        if !matches!(self.m.lock().unwrap().pair, PairState::TypePasskey(_) | PairState::TypePin(..)) {
            return Ok(false);
        }
        *self.typed.lock().unwrap() = Some(text);
        Ok(true)
    }

    fn devices(&self) -> Vec<DeviceView> {
        self.m.lock().unwrap().devices.clone()
    }

    fn device_connect(&self, address: &str) -> Result<(), String> {
        self.log(format!("connect {address}"));
        let mut m = self.m.lock().unwrap();
        if let Some(e) = &m.connect_error {
            return Err(e.clone());
        }
        m.devices.iter_mut().filter(|d| d.address == address).for_each(|d| d.state = LinkState::Connected);
        Ok(())
    }

    fn device_disconnect(&self, address: &str) -> Result<(), String> {
        self.log(format!("disconnect {address}"));
        self.m.lock().unwrap().devices.iter_mut().filter(|d| d.address == address).for_each(|d| d.state = LinkState::Disconnected);
        Ok(())
    }

    fn device_forget(&self, address: &str) -> Result<(), String> {
        self.log(format!("forget {address}"));
        self.m.lock().unwrap().devices.retain(|d| d.address != address);
        Ok(())
    }

    fn tether_view(&self) -> TetherView {
        self.m.lock().unwrap().tether.clone()
    }

    fn tether_connect(&self, address: &str) -> Result<(), String> {
        self.log(format!("tether {address}"));
        let mut m = self.m.lock().unwrap();
        if let Some(e) = &m.tether_refusal {
            return Err(e.clone());
        }
        m.tether = TetherView { address: address.into(), name: "Pixel".into(), state: m.tether_next.clone() };
        Ok(())
    }

    fn tether_disconnect(&self) -> Result<(), String> {
        self.log("tether off");
        self.m.lock().unwrap().tether.state = TetherState::Idle;
        Ok(())
    }

    fn tether_address(&self) -> Option<String> {
        self.m.lock().unwrap().tether_ip.clone()
    }

    fn tether_iface(&self) -> String {
        "iyakbt0".into()
    }

    fn audio_view(&self) -> AudioView {
        self.m.lock().unwrap().audio.clone()
    }

    fn audio_connect(&self, address: &str) -> Result<(), String> {
        self.log(format!("audio {address}"));
        Ok(())
    }

    fn audio_disconnect(&self) -> Result<(), String> {
        self.log("audio off");
        self.m.lock().unwrap().audio.device = None;
        Ok(())
    }

    fn audio_pairing(&self, on: bool) -> Result<(), String> {
        self.log(format!("audio pairing {on}"));
        self.m.lock().unwrap().audio.pairing_open = on;
        Ok(())
    }

    fn attach(&self, _handle: Box<dyn Any + Send + Sync>) {
        *self.attached.lock().unwrap() += 1;
    }
}
