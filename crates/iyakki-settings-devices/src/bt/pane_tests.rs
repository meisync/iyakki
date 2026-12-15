//! The Bluetooth pane over the in-memory fake: the same behaviours the 57 tests of `iyakki-apps` (`settings_bt_tests.rs`) check through the
//! drawn Settings page, here without a screen: keys and clicks go in as the events the page registers, the fake machine answers, and what the
//! page says (status line, rows, popups, the system log, the screen-reader words) is read back. No sleeping: a scan ends when its thread
//! has answered, and the tests give it turns until then.

use std::sync::Arc;

use super::fake::{BtMachine, FakeBluetooth};
use super::model::{RowAct, ScanView, Switch};
use super::pane::*;
use super::types::*;
use super::BluetoothPane;
use iyakki_uikit::access::take_announcements;
use iyakki_uikit::ui::{Event, Key};

const PIXEL: &str = "AA:BB:CC:DD:FF:01";
const KEYS: &str = "AA:BB:CC:DD:EE:01";

struct Rig {
    p: BluetoothPane,
    f: FakeBluetooth,
    /// Every system-log line the page produced.
    log: Vec<String>,
}

impl Rig {
    fn new(f: FakeBluetooth) -> Rig {
        let mut r = Rig { p: BluetoothPane::new(Arc::new(f.clone())), f, log: vec![] };
        r.tick(3);
        r
    }

    fn working() -> Rig {
        Rig::new(FakeBluetooth::working())
    }

    fn with(edit: impl FnOnce(&mut BtMachine)) -> Rig {
        let f = FakeBluetooth::working();
        f.set(edit);
        Rig::new(f)
    }

    fn tick(&mut self, n: usize) {
        for _ in 0..n {
            let t = self.p.ticks + 1;
            self.log.extend(self.p.tick(t));
        }
    }

    /// Ticks until `done` holds, against a wall-clock budget (not a count of ticks: a tick takes microseconds, a scan or other helper thread may need
    /// milliseconds, or seconds on a busy machine). Panics with `what` when the budget is spent.
    fn tick_until(&mut self, what: &str, mut done: impl FnMut(&Rig) -> bool) {
        let t0 = std::time::Instant::now();
        while !done(self) {
            assert!(t0.elapsed() < std::time::Duration::from_secs(30), "timed out waiting for {what}");
            self.tick(1);
            std::thread::yield_now();
        }
    }

    fn key(&mut self, k: Key) {
        self.p.handle(&Event::Key(k));
    }

    fn ch(&mut self, c: char) {
        self.key(Key::Char(c));
    }

    fn type_str(&mut self, t: &str) {
        for c in t.chars() {
            self.ch(c);
        }
    }

    fn ev(&mut self, e: Event) {
        self.p.handle(&e);
    }

    /// The button of a row: the page registers `Sub(position in the focus list, letter)`.
    fn row_button(&mut self, fi: u8, letter: char) {
        self.ev(Event::Sub(fi, Key::Char(letter)));
    }

    fn status(&self) -> String {
        self.p.status().map(|s| s.0.to_string()).unwrap_or_default()
    }

    fn log_text(&self) -> String {
        self.log.join("\n")
    }

    fn calls(&self) -> Vec<String> {
        self.f.calls()
    }

    /// Give the scan thread turns (and the page its heartbeats) until the scan has ended and its result is in the list.
    fn wait_scan(&mut self) {
        for _ in 0..5_000_000u32 {
            self.tick(1);
            if self.p.model.scanning() == ScanView::Idle {
                return;
            }
            std::thread::yield_now();
        }
        panic!("the scan did not finish");
    }

    fn pair_found(&mut self, found: Vec<Found>, start: PairState) {
        self.f.set(|m| {
            m.scan = found;
            m.pair_on_start = start;
        });
        self.ch('s');
        self.wait_scan();
        self.ev(Event::Sub(0, Key::Enter));
        self.tick(2);
    }
}

fn found(name: &str, address: &str, rssi: i8, kind: Kind) -> Found {
    Found { address: address.into(), addr_type: 0, rssi, name: name.into(), class: None, appearance: None, services: vec![], kind }
}

fn keyboard() -> DeviceView {
    DeviceView { address: KEYS.into(), addr_type: 0, name: "K380".into(), kind: "keyboard".into(), state: LinkState::Disconnected }
}

fn phone() -> DeviceView {
    DeviceView { address: PIXEL.into(), addr_type: 0, name: "Pixel".into(), kind: "phone".into(), state: LinkState::Disconnected }
}

fn off() -> impl FnOnce(&mut BtMachine) {
    |m| {
        m.state.controller.as_mut().unwrap().powered = false;
        m.state.switches[0].soft = true;
    }
}

/// 22 devices around: 5 named pairable, 5 named others, 12 nothing useful.
fn crowd() -> Vec<Found> {
    let mut v = vec![
        found("Keyboard K2", "10:00:00:00:00:01", -40, Kind::Keyboard),
        found("MX Anywhere", "10:00:00:00:00:02", -50, Kind::Mouse),
        found("Pad X", "10:00:00:00:00:03", -62, Kind::Gamepad),
        found("Pixel 8", "10:00:00:00:00:04", -45, Kind::Phone),
        found("Old keys", "10:00:00:00:00:05", -85, Kind::Keyboard),
        found("Buds", "10:00:00:00:00:06", -55, Kind::Headphones),
        found("Living room TV", "10:00:00:00:00:07", -65, Kind::Other),
        found("Speaker", "10:00:00:00:00:08", -70, Kind::Speaker),
        found("Watch", "10:00:00:00:00:09", -72, Kind::Other),
        found("Beacon", "10:00:00:00:00:0A", -90, Kind::Other),
    ];
    for i in 0..12 {
        v.push(found("", &format!("20:00:00:00:00:{i:02X}"), -60 - i as i8, Kind::Other));
    }
    v
}

// ---------------------------------------------------------------------------------------------- the one switch

#[test]
fn the_single_switch_powers_the_controller_and_says_so_in_words_and_off_does_the_reverse() {
    let mut r = Rig::with(off());
    assert_eq!(r.p.model.view.switch, Switch::Off);
    r.ch('e');
    assert_eq!(r.calls(), vec!["switch on"]);
    assert_eq!(r.status(), "Bluetooth is on.");
    r.tick(100);
    assert_eq!(r.p.model.view.switch, Switch::On);
    r.ch('e');
    assert_eq!(r.calls().last().unwrap(), "switch off");
    assert_eq!(r.status(), "Bluetooth is off.");
    r.tick(2);
    assert!(r.log_text().contains("bluetooth switch on") && r.log_text().contains("bluetooth switch off"), "{}", r.log_text());
    // the whole top card is the switch too
    r.ev(Event::Sub(SUB_SWITCH, Key::Enter));
    assert_eq!(r.calls().last().unwrap(), "switch on");
}

#[test]
fn the_switch_says_exactly_why_it_cannot_turn_on_and_changes_nothing() {
    // (machine, expected state, a word of the reason)
    let cases: Vec<(&str, FakeBluetooth, Switch, &str)> = vec![
        ("hard", FakeBluetooth::new({ let mut m = BtMachine::working(); m.state.switches[0].hard = true; m }), Switch::BlockedByHardware, "key or switch on the machine"),
        ("none", FakeBluetooth::none(), Switch::NoAdapter, "No Bluetooth adapter was found"),
        ("fw", FakeBluetooth::rom(), Switch::NeedsFirmware, "firmware file"),
        ("unset", FakeBluetooth::new({ let mut m = BtMachine::working(); m.state.controller.as_mut().unwrap().configured = false; m }), Switch::NotSetUp, "no valid address"),
    ];
    for (tag, fake, want, why) in cases {
        let mut r = Rig::new(fake);
        assert_eq!(r.p.model.view.switch, want, "{tag}");
        assert!(want.why().contains(why), "{tag}: {}", want.why());
        r.ch('e');
        assert!(r.status().contains(why), "{tag}: {}", r.status());
        assert!(r.calls().is_empty(), "{tag}: nothing was switched: {:?}", r.calls());
    }
    // a USB adapter without a driver
    let mut m = BtMachine::none();
    m.state.usb_present = true;
    assert_eq!(Rig::new(FakeBluetooth::new(m)).p.model.view.switch, Switch::NoDriver);
}

#[test]
fn a_refused_power_is_said_plainly_and_the_page_goes_on() {
    let mut r = Rig::with(|m| {
        off()(m);
        m.power_error = Some("the kernel will not power this controller: it has no valid address".into());
    });
    r.ch('e');
    assert!(r.status().contains("no valid address"), "{}", r.status());
    r.tick(1);
    assert!(r.log_text().contains("bluetooth switch on failed"), "{}", r.log_text());
}

#[test]
fn the_rom_state_controller_is_described_with_chip_address_power_and_the_reason() {
    let r = Rig::new(FakeBluetooth::rom());
    let v = &r.p.model.view;
    assert_eq!(v.headline.as_deref(), Some("Controller hci0: BCM4364 (ROM state, no firmware file)"));
    assert!(v.detail.as_deref().unwrap().starts_with("address 00:00:00:00:00:00 (not set) · cannot be powered"), "{:?}", v.detail);
    assert_eq!(v.switch, Switch::NeedsFirmware);
    assert!(Switch::NeedsFirmware.why().contains("never shipped"));
    assert!(Rig::new(FakeBluetooth::none()).p.model.view.headline.is_none());
}

#[test]
fn the_firmware_key_asks_for_store_setup_and_says_so_only_when_the_controller_needs_it() {
    let mut r = Rig::new(FakeBluetooth::rom());
    r.ch('f');
    assert_eq!(r.p.take_request(), Some(("quickinstall".to_string(), iyakki_shared::quickinstall::Item::MacFirmware.id().to_string())));
    assert!(r.status().contains("Opening Store, Setup, Hardware"), "{}", r.status());
    assert_eq!(r.p.take_request(), None);
    let mut w = Rig::working();
    w.ch('f');
    assert_eq!(w.status(), "Bluetooth does not need firmware on this machine.");
    assert_eq!(w.p.take_request(), None);
    // the button on the card does the same as the key
    let mut b = Rig::new(FakeBluetooth::rom());
    b.ev(Event::Sub(SUB_FIRMWARE, Key::Enter));
    assert!(b.p.take_request().is_some());
}

#[test]
fn load_anyway_gives_the_held_drivers_back_once_and_the_fix_goes_away() {
    let mut r = Rig::with(|m| m.state.held = true);
    assert!(r.p.model.view.state.held);
    r.ev(Event::Sub(SUB_DRIVER, Key::Enter));
    assert_eq!(r.calls(), vec!["load anyway"]);
    assert!(r.status().contains("given back"), "{}", r.status());
    r.tick(100);
    r.ch('l');
    assert!(r.status().contains("nothing to load"), "{}", r.status());
    assert_eq!(r.calls().len(), 1);
}

#[test]
fn advanced_switches_the_radio_and_the_controller_alone_and_looks_again() {
    let mut r = Rig::working();
    assert!(!r.p.advanced);
    r.ev(Event::Sub(SUB_ADVANCED, Key::Enter));
    assert!(r.p.advanced);
    r.ev(Event::Sub(SUB_ADV, Key::Char('c')));
    assert_eq!(r.calls(), vec!["power 0 false"]);
    assert!(r.status().contains("powered off"), "{}", r.status());
    r.ev(Event::Sub(SUB_ADV, Key::Char('r')));
    assert_eq!(r.calls().last().unwrap(), "radio false");
    assert!(r.status().contains("radio is off"), "{}", r.status());
    r.ev(Event::Sub(SUB_ADV, Key::Char('l')));
    assert!(r.status().contains("again"), "{}", r.status());
}

#[test]
fn a_blocked_radio_and_a_silent_kernel_are_explained_when_the_controller_is_powered_on_alone() {
    let mut r = Rig::with(|m| {
        off()(m);
        m.power_error = Some("could not switch the controller on: failed".into());
    });
    // the radio is blocked in software: the controller cannot be powered, and it says what to do
    r.ev(Event::Sub(SUB_ADV, Key::Char('c')));
    assert!(r.status().contains("radio is switched off"), "{}", r.status());
    r.ev(Event::Sub(SUB_ADV, Key::Char('r')));
    r.ev(Event::Sub(SUB_ADV, Key::Char('c')));
    assert!(r.status().contains("Controller") || r.status().contains("controller"), "{}", r.status());
}

// ---------------------------------------------------------------------------------------------- the paired devices

#[test]
fn a_paired_keyboard_is_listed_and_enter_connects_and_disconnects_it() {
    let mut r = Rig::working();
    r.key(Key::Down);
    r.key(Key::Enter);
    assert_eq!(r.calls(), vec![format!("connect {KEYS}")]);
    r.tick(2);
    assert_eq!(r.p.model.paired_rows()[0].chip, "Connected");
    r.key(Key::Enter);
    assert_eq!(r.calls().last().unwrap(), &format!("disconnect {KEYS}"));
    r.tick(2);
    assert_eq!(r.p.model.paired_rows()[0].chip, "Not connected");
}

#[test]
fn a_failed_connection_shows_the_plain_reason_and_forget_removes_the_device_after_a_question() {
    let mut r = Rig::working();
    r.f.set(|m| m.devices = vec![DeviceView { state: LinkState::Failed("the keyboard did not answer; wake it".into()), ..keyboard() }]);
    r.tick(2);
    assert!(r.p.model.paired_rows()[0].detail.contains("the keyboard did not answer"));
    r.key(Key::Down);
    r.ch('u');
    assert!(r.p.has_dialog() && r.p.forget.is_some());
    r.key(Key::Esc);
    assert!(!r.p.has_dialog() && r.f.count("forget") == 0, "Esc leaves it");
    r.ch('u');
    r.ch('y');
    assert_eq!(r.calls(), vec![format!("forget {KEYS}")]);
    r.tick(2);
    assert!(r.p.model.paired_rows().is_empty());
    // u on the switch card says what to do
    r.ch('u');
    assert!(r.status().contains("Choose a paired device first"), "{}", r.status());
}

#[test]
fn a_paired_phone_connects_its_tether_then_disconnects_it() {
    let mut r = Rig::working();
    r.f.set(|m| {
        m.devices = vec![phone()];
        m.tether_next = TetherState::Connected;
        m.tether_ip = Some("192.168.44.5".into());
    });
    r.tick(2);
    r.row_button(1, 't');
    r.tick(3);
    let row = r.p.model.paired_rows().remove(0);
    assert_eq!(row.chip, "Tethering");
    assert_eq!(row.detail, "Tether connected 192.168.44.5");
    assert!(row.buttons.iter().any(|b| b.1 == "Stop tether"));
    r.row_button(1, 't');
    assert_eq!(r.calls().last().unwrap(), "tether off");
    r.tick(3);
    assert_eq!(r.p.model.paired_rows()[0].detail, "Tether disconnected");
}

#[test]
fn the_tether_key_finds_the_phone_whatever_row_is_chosen_and_failures_say_why() {
    let mut r = Rig::working();
    r.f.set(|m| {
        m.devices = vec![keyboard(), phone()];
        m.tether_refusal = Some("Bluetooth is off".into());
    });
    r.tick(2);
    r.key(Key::Down);
    r.ch('t');
    assert_eq!(r.calls(), vec![format!("tether {PIXEL}")]);
    assert_eq!(r.status(), "Bluetooth is off");
    let mut b = Rig::working();
    b.ch('t');
    assert!(b.status().contains("No phone is paired yet"), "{}", b.status());
}

#[test]
fn the_row_buttons_act_on_their_own_row_not_on_the_chosen_one() {
    let mut r = Rig::working();
    r.f.set(|m| m.devices = vec![keyboard(), phone()]);
    r.tick(2);
    // the choice rests on the switch card the whole time
    r.row_button(2, 'a');
    assert_eq!(r.calls().last().unwrap(), &format!("audio {PIXEL}"));
    r.row_button(2, 't');
    assert_eq!(r.calls().last().unwrap(), &format!("tether {PIXEL}"));
    r.row_button(1, 'c');
    assert_eq!(r.calls().last().unwrap(), &format!("connect {KEYS}"));
    assert!(r.calls().iter().all(|c| !c.starts_with("switch") && !c.starts_with("power")), "the switch was not touched");
}

#[test]
fn a_second_click_while_a_connection_is_starting_does_not_start_a_second_attempt() {
    let mut r = Rig::working();
    r.f.set(|m| {
        m.devices = vec![keyboard(), phone()];
        m.tether_next = TetherState::Connecting;
    });
    r.tick(2);
    r.row_button(2, 't');
    for _ in 0..3 {
        r.row_button(2, 't');
    }
    assert_eq!(r.f.count("tether"), 1, "{:?}", r.calls());
    assert!(r.status().contains("Still connecting"), "{}", r.status());
    assert_eq!(r.p.model.paired_rows()[1].chip, "Connecting...");
    r.row_button(2, 'a');
    r.row_button(2, 'a');
    assert_eq!(r.f.count("audio AA"), 1);
    // a connect that shows no result yet is not repeated either
    r.f.set(|m| m.devices[0].state = LinkState::Connecting);
    r.tick(2);
    r.row_button(1, 'c');
    assert_eq!(r.f.count("connect"), 0, "it is connecting already");
    // when the attempt fails, a new one is allowed
    r.f.set(|m| m.tether = TetherView { address: PIXEL.into(), name: "Pixel".into(), state: TetherState::Failed("tethering is off on the phone".into()) });
    r.tick(2);
    r.row_button(2, 't');
    assert_eq!(r.f.count("tether"), 2, "{:?}", r.calls());
}

#[test]
fn the_last_outcome_stays_on_the_row_and_goes_to_the_system_log() {
    let mut r = Rig::working();
    r.f.set(|m| {
        m.devices = vec![phone()];
        m.tether_next = TetherState::Connecting;
        m.tether_ip = Some("192.168.44.5".into());
    });
    r.tick(2);
    let state = |r: &Rig, state: TetherState| r.f.set(|m| m.tether = TetherView { address: PIXEL.into(), name: "Pixel".into(), state });
    r.row_button(1, 't');
    r.tick(2);
    state(&r, TetherState::Failed("tethering is off on the phone".into()));
    r.tick(2);
    assert_eq!(r.p.model.paired_rows()[0].detail, "Tether failed: tethering is off on the phone");
    r.row_button(1, 't');
    r.tick(2);
    state(&r, TetherState::Failed("the phone did not answer".into()));
    r.tick(2);
    assert_eq!(r.p.model.paired_rows()[0].detail, "Tether failed: the phone did not answer (attempt 2)", "a retry loop is visible on the row");
    r.row_button(1, 't');
    r.tick(2);
    state(&r, TetherState::Connected);
    r.tick(2);
    assert_eq!(r.p.model.paired_rows()[0].detail, "Tether connected 192.168.44.5");
    state(&r, TetherState::Idle);
    r.tick(2);
    let log = r.log_text();
    for w in [
        "bluetooth tether AA:BB:CC:DD:FF:01 connect attempt 1",
        "bluetooth tether AA:BB:CC:DD:FF:01 attempt 1 failed: tethering is off on the phone",
        "bluetooth tether AA:BB:CC:DD:FF:01 attempt 2 failed: the phone did not answer",
        "bluetooth tether AA:BB:CC:DD:FF:01 attempt 3 connected iyakbt0 192.168.44.5",
        "bluetooth tether AA:BB:CC:DD:FF:01 disconnected",
    ] {
        assert!(log.contains(w), "{w} in\n{log}");
    }
}

#[test]
fn audio_and_input_sessions_write_their_outcomes_to_the_system_log_and_a_device_that_drops_says_so() {
    let mut r = Rig::working();
    r.f.set(|m| m.devices = vec![keyboard(), phone()]);
    r.tick(2);
    let dev = |state, error: Option<&str>| AudioDevice { address: PIXEL.into(), name: "Pixel".into(), state, codec: "SBC 44.1 kHz joint stereo".into(), error: error.map(|e| e.to_string()), packets: 0, lost: 0 };
    let audio = |r: &Rig, d: Option<AudioDevice>| r.f.set(|m| m.audio.device = d);
    audio(&r, Some(dev(AudioState::Connected, None)));
    r.tick(2);
    audio(&r, Some(dev(AudioState::Playing, None)));
    r.tick(2);
    assert_eq!(r.p.model.paired_rows()[1].chip, "Playing");
    audio(&r, Some(dev(AudioState::Connected, None)));
    r.tick(2);
    audio(&r, Some(dev(AudioState::Connected, Some("the speaker could not be opened"))));
    r.tick(2);
    audio(&r, None);
    r.tick(2);
    r.f.set(|m| m.devices[0].state = LinkState::Connected);
    r.tick(2);
    // the device goes away on its own: a disconnect the person did not ask for
    r.f.set(|m| m.devices[0].state = LinkState::Disconnected);
    r.tick(2);
    r.f.set(|m| m.devices[0].state = LinkState::Failed("out of range".into()));
    r.tick(2);
    let log = r.log_text();
    for w in [
        "bluetooth audio AA:BB:CC:DD:FF:01 connected SBC 44.1 kHz joint stereo",
        "bluetooth audio AA:BB:CC:DD:FF:01 playing from Pixel",
        "bluetooth audio AA:BB:CC:DD:FF:01 stopped playing",
        "bluetooth audio AA:BB:CC:DD:FF:01 failed: the speaker could not be opened",
        "bluetooth audio AA:BB:CC:DD:FF:01 disconnected",
        "bluetooth hid AA:BB:CC:DD:EE:01 session started",
        "bluetooth hid AA:BB:CC:DD:EE:01 session stopped",
        "bluetooth hid AA:BB:CC:DD:EE:01 failed: out of range",
    ] {
        assert!(log.contains(w), "{w} in\n{log}");
    }
}

#[test]
fn an_audio_connect_nobody_answers_is_logged_as_failed_and_can_be_tried_again() {
    let mut r = Rig::working();
    r.f.set(|m| m.devices = vec![phone()]);
    r.tick(2);
    r.row_button(1, 'a');
    assert_eq!(r.f.count("audio AA"), 1);
    // 25 seconds later (750 ticks) the phone never connected
    r.p.ticks += 800;
    r.tick(4);
    assert!(r.log_text().contains("bluetooth audio AA:BB:CC:DD:FF:01 failed: the phone did not connect for audio in time"), "{}", r.log_text());
    assert!(r.p.model.paired_rows()[0].detail.starts_with("Audio failed"));
    r.row_button(1, 'a');
    assert_eq!(r.f.count("audio AA"), 2);
}

#[test]
fn the_audio_card_lets_a_phone_pair_and_disconnects_who_is_playing() {
    let mut r = Rig::working();
    r.ev(Event::Sub(SUB_AUDIO, Key::Enter));
    assert_eq!(r.calls(), vec!["audio pairing true"]);
    assert!(r.status().contains("two minutes"));
    r.tick(2);
    r.ev(Event::Sub(SUB_AUDIO, Key::Enter));
    assert_eq!(r.calls().last().unwrap(), "audio pairing false");
    r.f.set(|m| m.audio.device = Some(AudioDevice { address: PIXEL.into(), name: "Pixel".into(), state: AudioState::Playing, codec: "SBC".into(), error: None, packets: 5, lost: 0 }));
    r.tick(2);
    r.ev(Event::Sub(SUB_AUDIO, Key::Enter));
    assert_eq!(r.calls().last().unwrap(), "audio off");
    assert!(r.status().contains("Disconnecting the phone's audio"));
}

#[test]
fn the_controller_state_is_logged_when_the_page_opens() {
    let r = Rig::working();
    assert!(r.log_text().contains("bluetooth controller hci0 address 11:22:33:44:55:66 powered on radio on firmware not needed"), "{}", r.log_text());
    let rom = Rig::new(FakeBluetooth::rom());
    assert!(rom.log_text().contains("bluetooth controller hci0 address 00:00:00:00:00:00 powered off radio on firmware needed"), "{}", rom.log_text());
}

// ---------------------------------------------------------------------------------------------- nearby devices and the scan popup

#[test]
fn a_scan_opens_the_popup_at_once_shows_progress_and_stop_ends_it_with_what_it_found() {
    let mut r = Rig::working();
    r.f.set(|m| {
        m.scan_blocks = true;
        m.scan = vec![found("K", "30:00:00:00:00:02", -50, Kind::Keyboard)];
    });
    r.ev(Event::Sub(SUB_SCAN, Key::Enter));
    assert!(r.p.scan_popup_open() && r.p.has_dialog(), "the popup opens at once");
    assert!(matches!(r.p.model.scanning(), ScanView::Running(0)));
    assert!(take_announcements().join(" | ").contains("Scanning"));
    r.tick(190);
    assert!(matches!(r.p.model.scanning(), ScanView::Running(6)), "{:?}", r.p.model.scanning());
    // the popup's Stop
    r.ev(Event::Sub(SUB_SCAN, Key::Enter));
    r.wait_scan();
    assert!(r.calls().contains(&"scan stopped".to_string()) && r.calls().contains(&"scan 0 15".to_string()), "{:?}", r.calls());
    assert_eq!(r.p.model.nearby("", false).rows.len(), 1, "what it found is listed");
    assert!(r.p.scan_popup_open());
}

#[test]
fn esc_closes_the_scan_popup_stops_the_scan_and_says_nothing_on_the_page() {
    let mut r = Rig::working();
    r.f.set(|m| {
        m.scan_blocks = true;
        m.devices = vec![keyboard(), phone()];
        m.scan = crowd();
    });
    r.tick(2);
    r.ch('s');
    assert!(r.p.scan_popup_open());
    // the page behind cannot be reached: keys go to the popup
    r.ch('t');
    assert_eq!(r.f.count("tether"), 0);
    r.key(Key::Esc);
    assert!(!r.p.scan_popup_open() && !r.p.has_dialog());
    r.wait_scan();
    assert!(r.calls().contains(&"scan stopped".to_string()), "{:?}", r.calls());
    r.tick(3);
    assert_eq!(r.status(), "");
    assert_eq!(r.p.model.paired_rows().len(), 2, "the page kept its paired devices");
}

#[test]
fn nearby_is_short_sorted_and_hides_nameless_devices_behind_show_more() {
    let mut r = Rig::working();
    r.f.set(|m| m.scan = crowd());
    r.ch('s');
    r.wait_scan();
    let n = r.p.model.nearby("", false);
    assert_eq!(n.total, 22);
    assert_eq!(n.rows.len(), 8, "at most 8 rows");
    assert_eq!(n.more, 14);
    let names: Vec<&str> = n.rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(&names[..5], ["Keyboard K2", "Pixel 8", "MX Anywhere", "Buds", "Pad X"]);
    assert_eq!(&names[5..], ["Speaker", "Old keys", "Living room TV"]);
    assert!(n.rows.iter().all(|r| r.named));
    // headphones and speakers can be paired for sound; a TV cannot
    assert!(n.rows.iter().find(|r| r.name == "Speaker").unwrap().pairable);
    assert!(!n.rows.iter().find(|r| r.name == "Living room TV").unwrap().pairable);
    // the popup's "Show 14 more devices" button
    r.ev(Event::Sub(SUB_MORE, Key::Enter));
    assert!(r.p.all);
    assert_eq!(r.p.model.nearby("", r.p.all).rows.len(), 22);
    r.ev(Event::Sub(SUB_MORE, Key::Enter));
    assert!(!r.p.all);
}

#[test]
fn the_search_field_filters_by_address_and_name_and_esc_clears_it_before_it_closes_the_popup() {
    let mut r = Rig::working();
    r.f.set(|m| m.scan = crowd());
    r.ch('s');
    r.wait_scan();
    r.ch('/');
    assert!(r.p.search_focus && r.p.all);
    r.type_str("20:00:00:00:00:0B");
    let n = r.p.model.nearby(r.p.search_text(), true);
    assert_eq!(n.rows.len(), 1);
    assert_eq!(n.rows[0].address, "20:00:00:00:00:0B");
    assert_eq!(r.p.model.nearby("pixel", true).rows.len(), 1);
    r.key(Key::Esc);
    assert_eq!(r.p.search_text(), "");
    r.key(Key::Esc);
    assert!(!r.p.has_dialog());
}

#[test]
fn a_name_seen_once_is_kept_in_later_scans() {
    let mut r = Rig::working();
    r.f.set(|m| m.scan = vec![found("Phone of a friend", "30:00:00:00:00:01", -50, Kind::Phone)]);
    r.ch('s');
    r.wait_scan();
    r.f.set(|m| m.scan = vec![found("", "30:00:00:00:00:01", -52, Kind::Other)]);
    r.ch('s');
    r.wait_scan();
    let n = r.p.model.nearby("", false);
    assert_eq!(n.rows.len(), 1);
    assert_eq!(n.rows[0].name, "Phone of a friend");
    assert!(n.rows[0].pairable, "its kind is kept too");
    assert_eq!(n.rows[0].rssi, -52, "the signal is the new one");
}

#[test]
fn a_scan_offers_pairing_for_classic_and_low_energy_input_devices_and_says_why_for_the_rest() {
    let le = Found { addr_type: 1, ..found("LE pad", "40:00:00:00:00:01", -60, Kind::Gamepad) };
    let le_other = Found { addr_type: 1, ..found("LE thing", "40:00:00:00:00:02", -61, Kind::Other) };
    let mut r = Rig::working();
    r.f.set(|m| m.scan = vec![found("Mouse", "40:00:00:00:00:03", -40, Kind::Mouse), le, found("Buds", "40:00:00:00:00:04", -50, Kind::Headphones), found("Laptop", "40:00:00:00:00:06", -70, Kind::Computer), le_other, found("Pixel", "40:00:00:00:00:05", -45, Kind::Phone)]);
    r.ch('s');
    r.wait_scan();
    let n = r.p.model.nearby("", true);
    let by = |name: &str| n.rows.iter().find(|r| r.name == name).unwrap().clone();
    assert!(by("Mouse").pairable && by("LE pad").pairable && by("Pixel").pairable && by("Buds").pairable);
    assert!(!by("Laptop").pairable && by("Laptop").note.contains("headphones and speakers"));
    assert!(!by("LE thing").pairable && by("LE thing").note.contains("low-energy"));
    // choosing one that cannot be paired explains and opens nothing
    let idx = n.rows.iter().position(|r| r.name == "LE thing").unwrap();
    r.ev(Event::Sub(idx as u8, Key::Enter));
    assert!(r.p.popup_message().contains("low-energy"), "{}", r.p.popup_message());
    assert_eq!(r.p.pairing_name(), None, "no pairing popup");
    assert!(r.p.scan_popup_open(), "the scan popup stays open");
}

#[test]
fn a_scan_error_is_shown_in_the_popup_and_the_retry_clears_it_and_old_rows_are_gone_after_scan_again() {
    let mut r = Rig::working();
    r.f.set(|m| {
        m.scan_error = Some("the scan did not work: busy".into());
        m.scan = vec![found("MX Anywhere", "10:00:00:00:00:02", -50, Kind::Mouse)];
    });
    r.ch('s');
    r.wait_scan();
    assert!(r.p.scan_popup_open(), "the popup stays open on an error");
    assert_eq!(r.p.model.scan_error(), Some("the scan did not work: busy"));
    assert!(take_announcements().join(" | ").contains("busy"));
    assert_eq!(r.status(), "", "the error is in the popup, not on the page");
    // no rows: Enter is on the Try again button at once
    r.key(Key::Enter);
    assert_eq!(r.p.model.scan_error(), None, "the old error is gone at once");
    r.wait_scan();
    assert_eq!(r.p.model.nearby("", true).rows[0].name, "MX Anywhere");
    // scan again by s: the old list is cleared by the key itself, a new one arrives
    r.f.set(|m| m.scan = vec![found("New keys", "10:00:00:00:00:03", -40, Kind::Keyboard)]);
    r.ch('s');
    assert_eq!(r.p.model.nearby("", true).total, 0, "the old list is cleared at once");
    r.wait_scan();
    let n = r.p.model.nearby("", true);
    assert_eq!(n.rows.len(), 1);
    assert_eq!(n.rows[0].name, "New keys");
    assert_eq!(r.f.count("scan 0"), 3);
    // the button of the popup does the same
    r.ev(Event::Sub(SUB_AGAIN, Key::Enter));
    r.wait_scan();
    assert_eq!(r.f.count("scan 0"), 4);
    assert!(r.p.scan_popup_open(), "all in the same popup");
}

#[test]
fn s_while_a_scan_runs_does_not_start_a_second_scan() {
    let mut r = Rig::working();
    r.f.set(|m| m.scan_blocks = true);
    r.ch('s');
    r.ch('s');
    r.key(Key::Esc);
    r.wait_scan();
    assert_eq!(r.f.count("scan 0"), 1);
}

#[test]
fn a_scan_that_cannot_start_says_why_on_the_page() {
    let mut r = Rig::with(off());
    // the Scan row is not on the page while Bluetooth is off: the key asks for power first
    r.ch('s');
    assert!(r.status().contains("Turn Bluetooth on first"), "{}", r.status());
    assert!(!r.p.scan_popup_open());
}

// ---------------------------------------------------------------------------------------------- the pairing popup

#[test]
fn pairing_is_a_popup_with_yes_and_no_that_traps_the_keys_and_never_logs_the_number() {
    let mut r = Rig::working();
    r.pair_found(vec![found("MX Anywhere", "10:00:00:00:00:02", -50, Kind::Mouse)], PairState::Confirm("MX Anywhere".into(), 123456));
    assert_eq!(r.calls().last().unwrap(), "pair 10:00:00:00:00:02");
    assert!(r.p.has_dialog() && r.p.pairing_name() == Some("MX Anywhere"));
    let spoken = take_announcements().join(" | ");
    assert!(spoken.contains("Confirm this number on both devices: 1 2 3 4 5 6"), "{spoken}");
    // typing does not leak to the page behind
    r.ch('s');
    assert_eq!(r.f.count("scan"), 1);
    r.ch('y');
    assert_eq!(r.calls().last().unwrap(), "answer true");
    r.tick(2);
    assert!(r.log_text().contains("bluetooth pairing answer yes"));
    assert!(!r.log_text().contains("123456"), "the number is never logged");
}

#[test]
fn no_and_esc_cancel_the_pairing_and_a_later_question_is_answered_no_by_itself() {
    let confirm = PairState::Confirm("MX Anywhere".into(), 123456);
    let mx = || vec![found("MX Anywhere", "10:00:00:00:00:02", -50, Kind::Mouse)];
    let mut a = Rig::working();
    a.pair_found(mx(), confirm.clone());
    a.ch('n');
    assert_eq!(a.calls().last().unwrap(), "answer false");
    assert!(!a.p.has_dialog());
    assert_eq!(a.status(), "Pairing cancelled.");
    let mut b = Rig::working();
    b.pair_found(mx(), confirm.clone());
    b.key(Key::Esc);
    assert_eq!(b.calls().last().unwrap(), "answer false");
    assert!(!b.p.has_dialog());
    // Esc while it is still connecting closes the popup; a question that comes later is refused without asking
    let mut c = Rig::working();
    c.pair_found(mx(), PairState::Running("MX Anywhere".into()));
    assert!(c.p.has_dialog());
    c.key(Key::Esc);
    assert!(!c.p.has_dialog());
    c.f.set(|m| m.pair = PairState::Confirm("MX Anywhere".into(), 654321));
    c.tick(3);
    assert!(!c.p.has_dialog(), "no popup comes back for a pairing the person cancelled");
    assert_eq!(c.calls().last().unwrap(), "answer false");
}

#[test]
fn a_pin_and_a_passkey_are_spoken_and_never_logged_and_a_failure_says_why_without_the_code() {
    let mut a = Rig::working();
    a.pair_found(vec![found("Keys", "10:00:00:00:00:02", -50, Kind::Keyboard)], PairState::ShowPin("Keys".into(), "4821".into()));
    assert!(take_announcements().join(" | ").contains("Type this PIN on Keys: 4 8 2 1"));
    a.key(Key::Esc);
    assert!(!a.p.has_dialog());
    let mut b = Rig::working();
    b.pair_found(vec![found("Keys", "10:00:00:00:00:02", -50, Kind::Keyboard)], PairState::ShowPasskey("Keys".into(), 987654));
    assert!(take_announcements().join(" | ").contains("Type this passkey on Keys: 9 8 7 6 5 4"));
    for r in [&a, &b] {
        assert!(!r.log_text().contains("4821") && !r.log_text().contains("987654"), "{}", r.log_text());
    }
    b.f.set(|m| m.pair = PairState::Done(Err("pairing failed: timed out".into())));
    b.tick(2);
    assert!(b.log_text().contains("bluetooth pairing 10:00:00:00:00:02 failed: pairing failed: timed out"), "{}", b.log_text());
}

#[test]
fn a_phone_that_shows_no_number_is_accepted_or_refused_and_enter_defaults_by_who_started_it() {
    let mut a = Rig::working();
    a.pair_found(vec![found("Pixel", "10:00:00:00:00:02", -50, Kind::Phone)], PairState::ConfirmNoNumber("Pixel".into()));
    let spoken = take_announcements().join(" | ");
    assert!(spoken.contains("Accept pairing with Pixel") && spoken.contains("will not send audio or files"), "{spoken}");
    a.key(Key::Enter);
    assert_eq!(a.calls().last().unwrap(), "answer true", "we started it: Enter says yes");
    // the other device started it: Enter is No
    let mut b = Rig::working();
    b.f.set(|m| m.pair = PairState::ConfirmNoNumber("Stranger".into()));
    b.tick(2);
    assert!(b.p.has_dialog());
    b.key(Key::Enter);
    assert_eq!(b.calls().last().unwrap(), "answer false", "an incoming request is refused by the default key");
}

#[test]
fn success_offers_connect_now_and_failure_offers_try_again() {
    let mx = || vec![found("MX Anywhere", "10:00:00:00:00:02", -50, Kind::Mouse)];
    let mut a = Rig::working();
    a.pair_found(mx(), PairState::Running("MX Anywhere".into()));
    a.f.set(|m| {
        m.pair = PairState::Done(Ok("MX Anywhere is paired.".into()));
        m.devices.push(DeviceView { address: "10:00:00:00:00:02".into(), addr_type: 0, name: "MX Anywhere".into(), kind: "mouse".into(), state: LinkState::Disconnected });
    });
    a.tick(2);
    assert!(a.log_text().contains("bluetooth pairing 10:00:00:00:00:02 paired"));
    a.key(Key::Enter);
    assert_eq!(a.calls().last().unwrap(), "connect 10:00:00:00:00:02");
    assert!(!a.p.has_dialog());
    // failure: a plain reason and Try again
    let mut b = Rig::working();
    b.pair_found(mx(), PairState::Running("MX Anywhere".into()));
    b.f.set(|m| m.pair = PairState::Done(Err("the device refused: put it in pairing mode".into())));
    b.tick(2);
    assert!(take_announcements().join(" | ").contains("put it in pairing mode"));
    b.key(Key::Enter);
    assert_eq!(b.f.count("pair 10:00:00:00:00:02"), 2, "Try again pairs again");
    assert!(b.p.has_dialog());
    b.f.set(|m| m.pair = PairState::Done(Err("again".into())));
    b.tick(2);
    b.key(Key::Esc);
    assert!(!b.p.has_dialog());
    // a paired phone: Connect now starts its tethering
    let mut c = Rig::working();
    c.f.set(|m| m.devices.clear());
    c.pair_found(vec![found("Pixel", PIXEL, -40, Kind::Phone)], PairState::Running("Pixel".into()));
    c.f.set(|m| {
        m.devices.push(phone());
        m.pair = PairState::Done(Ok("Pixel is paired.".into()));
    });
    c.tick(2);
    c.key(Key::Enter);
    assert_eq!(c.calls().last().unwrap(), &format!("tether {PIXEL}"));
}

#[test]
fn an_incoming_request_opens_the_popup_on_the_page_with_its_words() {
    let mut r = Rig::working();
    assert!(!r.p.has_dialog());
    r.f.set(|m| m.pair = PairState::Confirm("Pixel".into(), 246810));
    r.tick(2);
    assert!(r.p.has_dialog(), "a pairing the other device started opens the popup");
    assert_eq!(r.p.pairing_name(), Some("Pixel"));
    assert!(take_announcements().join(" | ").contains("Pair with Pixel. Confirm this number on both devices: 2 4 6 8 1 0"));
}

#[test]
fn pairing_from_the_scan_popup_by_keyboard_replaces_it_with_the_pairing_popup() {
    let mut r = Rig::working();
    r.f.set(|m| {
        m.scan = crowd();
        m.pair_on_start = PairState::Confirm("Pixel 8".into(), 123456);
    });
    r.ch('s');
    r.wait_scan();
    r.key(Key::Down);
    r.key(Key::Enter);
    r.tick(2);
    assert!(r.calls().iter().any(|c| c == "pair 10:00:00:00:00:04"), "{:?}", r.calls());
    assert!(!r.p.scan_popup_open(), "the scan popup is replaced");
    assert_eq!(r.p.pairing_name(), Some("Pixel 8"));
    r.key(Key::Esc);
    assert!(!r.p.has_dialog());
}

// ---------------------------------------------------------------------------------------------- typing a passkey or PIN

#[test]
fn a_passkey_shown_on_the_other_device_is_typed_here_and_sent_with_the_right_value() {
    let mut r = Rig::working();
    r.pair_found(vec![found("Pixel", "10:00:00:00:00:02", -50, Kind::Phone)], PairState::TypePasskey("Pixel".into()));
    assert!(r.p.has_dialog());
    let spoken = take_announcements().join(" | ");
    assert!(spoken.contains("Type the passkey shown on Pixel") && spoken.contains("Passkey, edit text, 6 digits"), "{spoken}");
    // the keys behind the popup do not reach the page; letters are refused with a plain message; paste keeps digits only
    r.ch('s');
    assert_eq!(r.f.count("scan"), 1);
    r.type_str("12");
    r.ch('x');
    assert_eq!(r.p.dialog.as_ref().unwrap().msg, "A passkey has digits only.");
    r.ev(Event::Paste("3 4-5\n6789".into()));
    assert_eq!(r.p.dialog.as_ref().unwrap().entry, "123456", "cut at six digits");
    r.key(Key::Backspace);
    r.ch('6');
    r.key(Key::Enter);
    assert_eq!(r.f.typed(), Some(Some("123456".to_string())), "the reply carries what was typed");
    assert_eq!(r.calls().last().unwrap(), "type sent");
    r.tick(2);
    assert!(r.log_text().contains("bluetooth pairing entry sent"), "{}", r.log_text());
    assert!(!r.log_text().contains("123456") && !r.log_text().contains("1 2 3"), "no digits in the log: {}", r.log_text());
    assert!(!r.calls().join(" ").contains("123456"), "and not in the calls either");
    assert!(!take_announcements().join(" ").contains("123456"));
}

#[test]
fn a_wrong_length_passkey_is_refused_in_plain_words_and_nothing_is_sent() {
    let mut r = Rig::working();
    r.pair_found(vec![found("Pixel", "10:00:00:00:00:02", -50, Kind::Phone)], PairState::TypePasskey("Pixel".into()));
    r.type_str("12345");
    r.key(Key::Enter);
    assert!(r.f.typed().is_none(), "nothing sent");
    let spoken = take_announcements().join(" | ");
    assert!(spoken.contains("exactly 6 digits"), "{spoken}");
    assert!(r.p.has_dialog(), "the popup stays open for a second try");
    assert!(!spoken.contains("12345"), "{spoken}");
    r.ch('6');
    r.key(Key::Enter);
    assert_eq!(r.f.typed(), Some(Some("123456".to_string())), "the typing was kept, the sixth digit made it right");
    // nothing typed at all
    let mut b = Rig::working();
    b.pair_found(vec![found("Pixel", "10:00:00:00:00:02", -50, Kind::Phone)], PairState::TypePasskey("Pixel".into()));
    b.key(Key::Enter);
    assert!(b.f.typed().is_none());
    assert!(take_announcements().join(" | ").contains("Type the 6 digits"));
    assert!(!b.log_text().contains("entry"));
}

#[test]
fn cancel_gives_the_negative_reply_wipes_the_entry_and_a_prompt_that_comes_back_is_not_shown_again() {
    let mut a = Rig::working();
    a.pair_found(vec![found("Pixel", "10:00:00:00:00:02", -50, Kind::Phone)], PairState::TypePasskey("Pixel".into()));
    a.type_str("1234");
    a.key(Key::Esc);
    assert_eq!(a.f.typed(), Some(None), "the person gave up: a negative reply");
    assert!(!a.p.has_dialog());
    a.tick(2);
    assert!(a.log_text().contains("bluetooth pairing entry cancelled"));
    let mut b = Rig::working();
    b.pair_found(vec![found("Mouse", "10:00:00:00:00:03", -50, Kind::Mouse)], PairState::TypePin("Mouse".into(), true));
    b.type_str("99");
    b.key(Key::Esc);
    assert_eq!(b.f.typed(), Some(None));
    assert!(!b.p.has_dialog());
    b.f.set(|m| m.pair = PairState::TypePin("Mouse".into(), true));
    b.tick(3);
    assert!(!b.p.has_dialog());
}

#[test]
fn the_entry_is_wiped_when_the_popup_closes_for_any_reason_and_a_late_send_is_refused() {
    let mut r = Rig::working();
    r.pair_found(vec![found("Pixel", "10:00:00:00:00:02", -50, Kind::Phone)], PairState::TypePasskey("Pixel".into()));
    r.type_str("1234");
    r.f.set(|m| m.pair = PairState::Done(Err("pairing failed: timed out".into())));
    r.tick(2);
    assert!(take_announcements().join(" | ").contains("timed out"));
    assert!(r.log_text().contains("failed: pairing failed: timed out") && !r.log_text().contains("1234"), "{}", r.log_text());
    // nothing waits any more: sending is refused plainly
    assert!(r.p.model.pair_type(Some("123456".into())).is_err());
    // the typed text is overwritten and emptied by a wipe
    let mut d = Dialog::new("Pixel".into(), true);
    d.entry.push_str("123456");
    d.wipe();
    assert!(d.entry.is_empty());
}

#[test]
fn a_pin_is_typed_here_and_the_common_pins_are_a_hint_only_for_devices_without_one() {
    let phone_scan = || vec![found("Pixel", "10:00:00:00:00:02", -50, Kind::Phone)];
    // a phone shows its PIN: no hint
    let mut a = Rig::working();
    a.pair_found(phone_scan(), PairState::TypePin("Pixel".into(), false));
    let spoken = take_announcements().join(" | ");
    assert!(spoken.contains("Type the PIN shown on Pixel") && !spoken.contains("0000"), "{spoken}");
    a.type_str("ab 9!");
    a.key(Key::Enter);
    assert_eq!(a.f.typed(), Some(Some("ab 9!".to_string())));
    // 17 characters are cut at 16
    let mut b = Rig::working();
    b.pair_found(phone_scan(), PairState::TypePin("Pixel".into(), false));
    b.type_str("12345678901234567");
    b.key(Key::Enter);
    assert_eq!(b.f.typed().unwrap().unwrap().len(), 16);
    // empty is refused
    let mut c = Rig::working();
    c.pair_found(phone_scan(), PairState::TypePin("Pixel".into(), false));
    c.key(Key::Enter);
    assert!(c.f.typed().is_none());
    assert!(take_announcements().join(" | ").contains("Type the PIN"));
    // a mouse that has none printed: the two common PINs are offered and fill the entry
    let mut d = Rig::working();
    d.pair_found(vec![found("Mouse", "10:00:00:00:00:03", -50, Kind::Mouse)], PairState::TypePin("Mouse".into(), true));
    assert!(take_announcements().join(" | ").contains("0000 or 1234"));
    d.ev(Event::Paste("1234".into()));
    d.key(Key::Enter);
    assert_eq!(d.f.typed(), Some(Some("1234".to_string())));
    for r in [&a, &b, &c, &d] {
        assert!(!r.log_text().contains("ab 9") && !r.log_text().contains("1234") && !r.log_text().contains("0000"), "{}", r.log_text());
    }
}

// ---------------------------------------------------------------------------------------------- words, the fake, and the choice of rows

#[test]
fn the_screen_reader_words_name_every_pairing_stage_and_never_ask_for_a_number_it_does_not_have() {
    assert_eq!(dialog_words("Pixel", &PairState::Running("Pixel".into())), "Pair with Pixel. Connecting.");
    assert_eq!(dialog_words("Pixel", &PairState::Confirm("Pixel".into(), 42)), "Pair with Pixel. Confirm this number on both devices: 0 0 0 0 4 2. Yes or No.");
    assert_eq!(dialog_words("Pixel", &PairState::TypePin("Pixel".into(), true)), "Pair with Pixel. Type the PIN shown on Pixel. PIN, edit text, 1 to 16 characters. If it shows none, many use 0000 or 1234. Enter to send, Escape to cancel.");
    assert_eq!(dialog_words("Pixel", &PairState::Done(Ok("x".into()))), "Pair with Pixel. Paired. Connect now?");
    assert_eq!(dialog_words("Pixel", &PairState::Done(Err("no".into()))), "Pair with Pixel. Pairing did not work. no");
    assert_eq!(state_name(&PairState::Confirm("A".into(), 1)), Some("A"));
    assert_eq!(state_name(&PairState::Confirm(String::new(), 1)), None);
}

#[test]
fn up_and_down_choose_switch_paired_devices_scan_and_advanced_and_scan_leaves_when_bluetooth_is_off() {
    let mut r = Rig::working();
    r.f.set(|m| m.devices = vec![keyboard(), phone()]);
    r.tick(2);
    let l = r.p.focus_list();
    assert_eq!(l, vec![Focus::Switch, Focus::Paired(KEYS.into()), Focus::Paired(PIXEL.into()), Focus::Scan, Focus::Advanced]);
    r.key(Key::Down);
    r.key(Key::Down);
    r.key(Key::Down);
    r.key(Key::Enter);
    assert!(r.p.scan_popup_open(), "Enter on the Scan row opens the popup");
    r.key(Key::Esc);
    r.f.set(off());
    // the popup's scan ends on its own thread (Esc asked it to stop): the row leaves when that thread has finished, which takes as long as the
    // machine lets it, so wait for the row to go (a fixed number of ticks raced the thread)
    r.tick_until("the Scan row to leave once Bluetooth is off and the scan has ended", |r| !r.p.focus_list().contains(&Focus::Scan));
    let mut rows = r.p.model.paired_rows();
    assert_eq!(rows.remove(0).buttons[0].0, RowAct::Connect);
}

#[test]
fn a_scripted_fake_machine_runs_a_whole_pairing_a_failure_and_a_disconnect() {
    // the made-up machine: scan finds a mouse, the pairing compares a number, the person says yes, the device connects, then walks away
    let mut r = Rig::working();
    r.f.set(|m| {
        m.devices.clear();
        m.scan = vec![found("MX Anywhere", "10:00:00:00:00:02", -50, Kind::Mouse)];
        m.pair_on_start = PairState::Confirm("MX Anywhere".into(), 424242);
    });
    r.ch('s');
    r.wait_scan();
    r.key(Key::Enter);
    r.tick(2);
    r.ch('y');
    r.f.set(|m| {
        m.pair = PairState::Done(Ok("MX Anywhere is paired.".into()));
        m.devices.push(DeviceView { address: "10:00:00:00:00:02".into(), addr_type: 0, name: "MX Anywhere".into(), kind: "mouse".into(), state: LinkState::Disconnected });
    });
    r.tick(2);
    r.key(Key::Enter);
    r.tick(2);
    assert_eq!(r.p.model.paired_rows()[0].chip, "Connected");
    r.f.set(|m| m.devices[0].state = LinkState::Disconnected);
    r.tick(2);
    assert_eq!(r.p.model.paired_rows()[0].chip, "Not connected");
    assert_eq!(r.p.model.paired_rows()[0].detail, "Disconnected");
    assert!(r.log_text().contains("bluetooth hid 10:00:00:00:00:02 session stopped"));
    // a handle given to the model goes to the port, once
    r.p.model.set_bt_audio(5u32);
    assert_eq!(r.f.attached(), 1);
}
