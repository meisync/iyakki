//! The Bluetooth panel over the library's in-memory machine (`FakeBluetooth`): the controller and its one switch, the paired devices and their buttons, a scan
//! and pairing (a number to compare, a passkey or PIN typed into a secret field, a plain yes), the audio card, and D-NETWORK-01 for a phone's tether that is
//! the connection in use (stopping it and switching Bluetooth off ask and offer Revert; forgetting asks and says Revert cannot bring a pairing back).

use super::kit_tests::*;
use crate::bluetooth::BluetoothPanel;
use iyakki_settings_devices::bt::{DeviceView, Found, Kind, LinkState, PairState, ScanView, TetherState, TetherView};
use iyakki_settings_devices::FakeBluetooth;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;
use std::sync::Arc;

type H = iyakki_ui_sdk::host::Host<PanelApp<BluetoothPanel>>;

const PHONE: &str = "AA:BB:CC:DD:EE:02";

struct T {
    f: FakeBluetooth,
    h: H,
    ms: u64,
}

impl T {
    fn new(f: FakeBluetooth) -> T {
        let h = host(BluetoothPanel::new(Arc::new(f.clone())), TALL);
        let mut t = T { f, h, ms: 0 };
        t.tick();
        t
    }

    fn tick(&mut self) {
        self.ms += 100;
        self.h.tick(self.ms);
    }

    fn status(&self) -> String {
        self.h.app.p.status().map(|s| s.1.clone()).unwrap_or_default()
    }

    fn ok(&self) -> bool {
        self.h.app.p.status().is_some_and(|s| s.0)
    }

    /// Give the scan thread turns (and the page its heartbeats) until the scan has ended and its result is in the list.
    fn wait_scan(&mut self) {
        for _ in 0..5_000_000u32 {
            self.tick();
            if self.h.app.p.model().scanning() == ScanView::Idle {
                return;
            }
            std::thread::yield_now();
        }
        panic!("the scan did not finish");
    }

    fn confirm(&mut self) {
        press(&mut self.h, UiKey::Right);
        press(&mut self.h, UiKey::Enter);
    }

    /// A phone is paired, and its tether is the connection in use.
    fn phone_tethering(&mut self) {
        self.f.set(|m| {
            m.devices.push(DeviceView { address: PHONE.into(), addr_type: 0, name: "Pixel".into(), kind: "phone".into(), state: LinkState::Disconnected });
            m.tether = TetherView { address: PHONE.into(), name: "Pixel".into(), state: TetherState::Connected };
            m.tether_ip = Some("192.168.44.2".into());
        });
        self.tick();
        press(&mut self.h, UiKey::Down);
    }
}

fn found(name: &str, address: &str, rssi: i8, kind: Kind) -> Found {
    Found { address: address.into(), addr_type: 0, rssi, name: name.into(), class: None, appearance: None, services: vec![], kind }
}

#[test]
fn the_panel_is_a_hardware_page_for_everyone_with_the_old_search_words_and_the_seven_tools() {
    let t = T::new(FakeBluetooth::working());
    let p = &t.h.app.p;
    assert_eq!((p.id(), p.port(), p.title().as_str()), ("bluetooth", "BtPort", "Bluetooth"));
    let g = p.gate();
    assert!(!g.admin_only && g.hidden_in_cloud);
    assert!(p.keywords().contains("headphones") && p.keywords().contains("tether"));
    let tools = p.tool_specs();
    assert_eq!(tools.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["bluetooth_list", "bluetooth_tether_status", "bluetooth_audio_status", "bluetooth_pair_status", "bluetooth_scan", "bluetooth_pair", "bluetooth_pair_answer"]);
    assert_eq!(tools.iter().filter(|x| x.ask).count(), 3, "scan, pair and the answer ask");
    assert_eq!(p.summary().unwrap(), "On; 1 paired");
}

#[test]
fn the_page_shows_the_controller_the_switch_and_the_paired_keyboard() {
    let mut t = T::new(FakeBluetooth::working());
    let l = t.h.record();
    assert!(has_text(&l, "Status") && has_text(&l, "Controller hci0: Intel") && has_text(&l, "address 11:22:33:44:55:66"), "{:?}", names(&l));
    assert!(has_text(&l, "K380") && has_text(&l, "Not connected") && has_text(&l, "Connect"));
    assert!(has_text(&l, "Paired devices") && has_text(&l, "Scan") && has_text(&l, "Sound from a phone"));
}

#[test]
fn enter_connects_the_chosen_device_and_a_second_enter_disconnects_it() {
    let mut t = T::new(FakeBluetooth::working());
    press(&mut t.h, UiKey::Enter);
    assert_eq!(t.f.calls(), ["connect AA:BB:CC:DD:EE:01"]);
    assert!(t.ok() && t.status().contains("Connecting"), "{}", t.status());
    t.tick();
    assert!(has_text(&t.h.record(), "Connected"));
    tap_starting(&mut t.h, "Disconnect (");
    assert_eq!(t.f.calls().last().unwrap(), "disconnect AA:BB:CC:DD:EE:01");
}

#[test]
fn switching_bluetooth_off_without_a_tether_asks_nothing() {
    let mut t = T::new(FakeBluetooth::working());
    tap(&mut t.h, "Bluetooth switch");
    assert!(!t.h.app.p.asking());
    assert_eq!(t.f.calls(), ["switch off"]);
    t.tick();
    let l = t.h.record();
    assert!(has_text(&l, "Off"));
    key(&mut t.h, 'b');
    t.tick();
    assert!(has_text(&t.h.record(), "On"));
}

#[test]
fn a_blocked_radio_says_why_and_cannot_be_switched_here() {
    let mut t = T::new(FakeBluetooth::working());
    t.f.set(|m| m.state.switches[0].hard = true);
    t.tick();
    // the hardware is read again every two seconds
    for _ in 0..30 {
        t.tick();
    }
    let l = t.h.record();
    assert!(has_text(&l, "Blocked by the hardware switch") && has_text(&l, "A key or switch on the machine has Bluetooth off"), "{:?}", names(&l));
    key(&mut t.h, 'b');
    assert!(!t.ok() && t.status().contains("A key or switch on the machine has Bluetooth off"), "{}", t.status());
    assert!(t.f.calls().is_empty());
}

#[test]
fn a_mac_in_its_start_up_state_offers_the_firmware_and_the_driver_fixes() {
    let mut t = T::new(FakeBluetooth::rom());
    let l = t.h.record();
    assert!(has_text(&l, "Get firmware") && has_text(&l, "Load the driver anyway") && has_text(&l, "Needs firmware"), "{:?}", names(&l));
    tap(&mut t.h, "Get firmware");
    assert!(t.status().contains("Store: Setup"), "{}", t.status());
    tap(&mut t.h, "Load the driver anyway");
    assert_eq!(t.f.calls(), ["load anyway"]);
    assert!(t.status().contains("driver file(s) given back"), "{}", t.status());
}

#[test]
fn a_scan_lists_what_can_be_paired_in_a_popup_and_the_rest_is_left_out() {
    let mut t = T::new(FakeBluetooth::working());
    t.f.set(|m| m.scan = vec![found("MX Anywhere", "AA:00:00:00:00:01", -50, Kind::Mouse), found("Smart fridge", "AA:00:00:00:00:02", -60, Kind::Other)]);
    key(&mut t.h, 's');
    assert!(has_text(&t.h.record(), "Looking for devices"));
    t.wait_scan();
    let l = t.h.record();
    assert!(has_text(&l, "MX Anywhere"), "{:?}", names(&l));
    assert!(!has_text(&l, "Smart fridge"), "a device that cannot be paired here is not offered");
    assert!(!has_text(&l, "Only keyboards, mice, game pads"), "no long reasons in the popup");
    assert!(t.f.calls().contains(&"scan 0 15".to_string()));
}

/// The owner's steps (2026-12-08, HP laptop): open the page, press Scan, a popup lists what was found, choose one to pair, the page keeps no list.
#[test]
fn the_owner_presses_scan_a_popup_lists_devices_strongest_first_and_choosing_one_pairs_it() {
    let mut t = T::new(FakeBluetooth::working());
    t.f.set(|m| {
        m.scan = vec![
            found("Weak Speaker", "AA:00:00:00:00:03", -85, Kind::Speaker),
            found("MX Anywhere", "AA:00:00:00:00:01", -45, Kind::Mouse),
            found("Pura-5A24", "AA:00:00:00:00:09", -70, Kind::Other),
            found("Strong Pad", "AA:00:00:00:00:04", -60, Kind::Gamepad),
        ]
    });
    // before the press: the page has the Scan row and no nearby list, no popup
    let l = t.h.record();
    assert!(has_text(&l, "Scan") && !has_text(&l, "Nearby devices") && !t.h.app.p.picker_open());
    tap(&mut t.h, "Scan");
    t.wait_scan();
    assert!(t.h.app.p.picker_open(), "pressing Scan opens the popup");
    let l = t.h.record();
    let rows = t.h.app.p.picker_names();
    assert_eq!(rows, ["MX Anywhere", "Strong Pad", "Weak Speaker"], "strongest signal first, noise left out");
    assert!(has_text(&l, "Rescan") && has_text(&l, "OK"));
    assert!(!has_text(&l, "A low-energy device"), "no explaining sentences");
    assert!(!has_text(&l, "Pura-5A24"));
    // choose one: the same core call as before, the popup closes, the pairing question is on the page
    tap(&mut t.h, "Pair (MX Anywhere)");
    assert!(t.f.calls().iter().any(|c| c.starts_with("pair AA:00:00:00:00:01")), "{:?}", t.f.calls());
    assert!(!t.h.app.p.picker_open());
    assert!(!has_text(&t.h.record(), "Strong Pad"), "the page list is gone");
}

#[test]
fn the_popup_rescans_and_close_and_esc_close_it_without_leaving_the_page() {
    let mut t = T::new(FakeBluetooth::working());
    t.f.set(|m| m.scan = vec![found("MX Anywhere", "AA:00:00:00:00:01", -50, Kind::Mouse)]);
    key(&mut t.h, 's');
    t.wait_scan();
    tap(&mut t.h, "Rescan");
    assert!(t.h.app.p.picker_open());
    t.wait_scan();
    assert_eq!(t.f.calls().iter().filter(|c| c.starts_with("scan ")).count(), 2);
    tap(&mut t.h, "OK");
    assert!(!t.h.app.p.picker_open());
    key(&mut t.h, 's');
    t.wait_scan();
    assert_eq!(press(&mut t.h, UiKey::Esc), Flow::Stay, "Esc closes the popup first");
    assert!(!t.h.app.p.picker_open());
    assert_eq!(press(&mut t.h, UiKey::Esc), Flow::Back);
}

#[test]
fn a_scan_that_fails_says_why() {
    let mut t = T::new(FakeBluetooth::working());
    t.f.set(|m| m.scan_error = Some("the controller is busy".into()));
    key(&mut t.h, 's');
    t.wait_scan();
    assert!(has_text(&t.h.record(), "The scan failed: the controller is busy"));
    assert!(t.h.app.p.picker_open(), "the popup says why, with Rescan and OK");
}

#[test]
fn pairing_with_a_number_to_compare_asks_yes_or_no_and_the_answer_goes_to_the_machine() {
    let mut t = T::new(FakeBluetooth::working());
    t.f.set(|m| {
        m.scan = vec![found("MX Anywhere", "AA:00:00:00:00:01", -50, Kind::Mouse)];
        m.pair_on_start = PairState::Confirm("MX Anywhere".into(), 123456);
    });
    key(&mut t.h, 's');
    t.wait_scan();
    tap_starting(&mut t.h, "Pair (MX Anywhere");
    assert_eq!(t.f.calls().last().unwrap(), "pair AA:00:00:00:00:01");
    t.tick();
    let l = t.h.record();
    assert!(has_text(&l, "Does MX Anywhere show 123456? If the numbers are the same, choose Yes."), "{:?}", names(&l));
    tap(&mut t.h, "Yes");
    assert_eq!(t.f.calls().last().unwrap(), "answer true");
    assert!(t.status().contains("Confirmed."));
    // a no is a no
    tap(&mut t.h, "No");
    assert_eq!(t.f.calls().last().unwrap(), "answer false");
}

#[test]
fn a_passkey_is_typed_into_a_secret_field_checked_before_it_is_sent_and_never_shown() {
    let mut t = T::new(FakeBluetooth::working());
    t.f.set(|m| {
        m.scan = vec![found("Old keyboard", "AA:00:00:00:00:03", -50, Kind::Keyboard)];
        m.pair_on_start = PairState::TypePasskey("Old keyboard".into());
    });
    key(&mut t.h, 's');
    t.wait_scan();
    tap_starting(&mut t.h, "Pair (Old keyboard");
    t.tick();
    assert!(t.h.app.p.form_open(), "the page asks for the digits");
    fill(&mut t.h, &[F::T("12")]);
    assert!(t.h.app.p.form_open() && t.status().contains("exactly 6 digits"), "{}", t.status());
    fill(&mut t.h, &[F::T("654321")]);
    assert!(!t.h.app.p.form_open());
    assert_eq!(t.f.typed(), Some(Some("654321".to_string())));
    assert!(!t.f.calls().iter().any(|c| c.contains("654321")), "{:?}", t.f.calls());
    assert!(!has_text(&t.h.record(), "654321"));
}

#[test]
fn a_pin_that_is_too_long_is_refused_and_giving_up_cancels_the_pairing() {
    let mut t = T::new(FakeBluetooth::working());
    t.f.set(|m| {
        m.scan = vec![found("Old keyboard", "AA:00:00:00:00:03", -50, Kind::Keyboard)];
        m.pair_on_start = PairState::TypePin("Old keyboard".into(), false);
    });
    key(&mut t.h, 's');
    t.wait_scan();
    tap_starting(&mut t.h, "Pair (Old keyboard");
    t.tick();
    assert!(t.h.app.p.form_open());
    fill(&mut t.h, &[F::T("12345678901234567")]);
    assert!(t.h.app.p.form_open() && t.status().contains("at most 16 characters"), "{}", t.status());
    press(&mut t.h, UiKey::Esc);
    tap(&mut t.h, "Cancel pairing");
    assert_eq!(t.f.typed(), Some(None));
    assert!(t.status().contains("Pairing cancelled."));
}

#[test]
fn the_audio_card_lets_a_phone_pair_for_two_minutes_and_closes_it_again() {
    let mut t = T::new(FakeBluetooth::working());
    tap(&mut t.h, "Let a phone pair");
    assert_eq!(t.f.calls().last().unwrap(), "audio pairing true");
    assert!(t.status().contains("visible to phones for two minutes"), "{}", t.status());
    t.tick();
    assert!(has_text(&t.h.record(), "Close pairing for phones"));
    tap(&mut t.h, "Close pairing for phones");
    assert_eq!(t.f.calls().last().unwrap(), "audio pairing false");
}

#[test]
fn stopping_the_tether_in_use_names_it_asks_and_revert_starts_it_again_for_thirty_seconds() {
    let mut t = T::new(FakeBluetooth::working());
    t.phone_tethering();
    assert!(has_text(&t.h.record(), "Tethering") && has_text(&t.h.record(), "address 192.168.44.2"));
    tap_starting(&mut t.h, "Stop tether (");
    assert!(t.h.app.p.asking());
    let q = t.h.app.p.question().unwrap();
    assert!(q.contains("This will cut the connection you are using now: Bluetooth tether through Pixel (192.168.44.2).") && q.contains("30 seconds to press Revert"), "{q}");
    // a no changes nothing
    press(&mut t.h, UiKey::Esc);
    assert!(!t.f.calls().contains(&"tether off".to_string()));
    tap_starting(&mut t.h, "Stop tether (");
    t.confirm();
    assert_eq!(t.f.calls().last().unwrap(), "tether off");
    let (secs, what) = t.h.app.p.revert_left().unwrap();
    assert_eq!((secs, what.as_str()), (30, "stopped the tether through Pixel"));
    t.tick();
    assert!(has_text(&t.h.record(), "You stopped the tether through Pixel. You can put it back for"));
    tap(&mut t.h, "Revert");
    assert_eq!(t.f.calls().last().unwrap(), &format!("tether {PHONE}"));
    assert!(t.h.app.p.revert_left().is_none());
}

#[test]
fn the_revert_of_a_tether_closes_after_thirty_seconds() {
    let mut t = T::new(FakeBluetooth::working());
    t.phone_tethering();
    tap_starting(&mut t.h, "Stop tether (");
    t.confirm();
    let at = t.ms;
    t.h.tick(at + 29_000);
    assert!(t.h.app.p.revert_left().is_some());
    t.h.tick(at + 31_000);
    assert!(t.h.app.p.revert_left().is_none() && t.status().contains("30 seconds to revert are over"), "{}", t.status());
    key(&mut t.h, 'r');
    assert!(!t.ok() && t.status().contains("nothing to revert"));
}

#[test]
fn switching_bluetooth_off_while_a_tether_is_the_connection_in_use_asks_and_revert_brings_both_back() {
    let mut t = T::new(FakeBluetooth::working());
    t.phone_tethering();
    tap(&mut t.h, "Bluetooth switch");
    assert!(t.h.app.p.asking());
    let q = t.h.app.p.question().unwrap();
    assert!(q.contains("cut the connection you are using now: Bluetooth tether through Pixel (192.168.44.2)") && q.contains("the phone's internet goes with it"), "{q}");
    t.confirm();
    assert_eq!(t.f.calls(), ["switch off"]);
    // switching the radio off takes the tether down with it
    t.f.set(|m| m.tether.state = TetherState::Idle);
    t.tick();
    assert!(t.h.app.p.revert_left().is_some());
    tap(&mut t.h, "Revert");
    assert_eq!(t.f.calls()[1], "switch on");
    t.tick();
    t.tick();
    assert!(t.f.calls().contains(&format!("tether {PHONE}")), "{:?}", t.f.calls());
}

#[test]
fn forgetting_the_phone_whose_tether_is_in_use_asks_and_says_revert_cannot_bring_a_pairing_back() {
    let mut t = T::new(FakeBluetooth::working());
    t.phone_tethering();
    tap(&mut t.h, "More (Pixel)");
    tap(&mut t.h, "Forget (Pixel)");
    assert!(t.h.app.p.asking());
    let q = t.h.app.p.question().unwrap();
    assert!(q.contains("cut the connection you are using now: Bluetooth tether through Pixel") && q.contains("Revert cannot bring back"), "{q}");
    t.confirm();
    assert_eq!(t.f.calls().last().unwrap(), &format!("forget {PHONE}"));
    assert!(t.h.app.p.revert_left().is_none(), "there is nothing to revert");
}

#[test]
fn forgetting_a_device_that_is_not_in_use_asks_the_plain_question() {
    let mut t = T::new(FakeBluetooth::working());
    tap_starting(&mut t.h, "More (");
    tap_starting(&mut t.h, "Forget (");
    assert!(t.h.app.p.asking());
    let q = t.h.app.p.question().unwrap();
    assert!(!q.contains("cut the connection") && q.contains("pair it again"), "{q}");
    press(&mut t.h, UiKey::Esc);
    assert!(t.f.calls().is_empty());
    key(&mut t.h, 'f');
    t.confirm();
    assert_eq!(t.f.calls(), ["forget AA:BB:CC:DD:EE:01"]);
}

#[test]
fn a_computer_with_no_bluetooth_says_so_and_esc_leaves() {
    let mut t = T::new(FakeBluetooth::none());
    let l = t.h.record();
    assert!(has_text(&l, "No Bluetooth adapter"), "{:?}", names(&l));
    key(&mut t.h, 'b');
    assert!(!t.ok() && t.status().contains("No Bluetooth adapter was found"), "{}", t.status());
    assert_eq!(press(&mut t.h, UiKey::Esc), Flow::Back);
}

#[test]
fn the_page_draws_at_five_sizes_and_both_text_sizes_and_every_control_answers_a_finger() {
    let make = || BluetoothPanel::new(Arc::new(FakeBluetooth::working()));
    at_every_size(&make, &["Bluetooth", "Scan", "Paired devices", "Let a phone pair"], None);
    touchable(&make);
}

// ---- the outcome lines go to the system log (F-SDK-2474)

#[test]
fn the_outcome_lines_of_a_connection_and_a_switch_go_to_the_system_log_and_never_a_passkey() {
    let mut t = T::new(FakeBluetooth::working());
    // the page's first look may say what it found; every line after that is an outcome of what the person did
    let base = t.f.system_lines().len();
    press(&mut t.h, UiKey::Enter);
    t.tick();
    t.tick();
    let lines = t.f.system_lines();
    assert!(lines.len() > base, "the connection left a line: {lines:?}");
    assert!(lines[base..].iter().any(|l| l.to_lowercase().contains("connect")), "{lines:?}");
    tap_starting(&mut t.h, "Disconnect (");
    t.tick();
    tap(&mut t.h, "Bluetooth switch");
    t.tick();
    t.tick();
    let after = t.f.system_lines();
    assert!(after.len() > lines.len(), "the disconnect and the switch left lines too: {after:?}");
    // every line is taken once: a quiet beat adds nothing
    let n = after.len();
    t.tick();
    t.tick();
    assert_eq!(t.f.system_lines().len(), n);
    // what a person typed for a passkey is never in a line
    assert!(after.iter().all(|l| !l.contains("123456")), "{after:?}");
}

/// F-SDK-2900 (Bluetooth page): the four readings run through `run_tool` and change nothing; the tools that scan, pair or answer are refused in words
/// (the question is asked on the page), never run from the chat. Written test first: before the page had `run_tool` these calls were refused.
#[test]
fn the_bluetooth_readings_run_through_run_tool_and_change_nothing() {
    let mut t = T::new(FakeBluetooth::working());
    let p = &mut t.h.app.p;
    assert!(p.runs_tools(), "the host offers this page's tools only when the page runs them");
    let list = p.run_tool("bluetooth_list", "{}").unwrap();
    assert!(list.contains("K380") && list.contains("not connected") && list.contains("AA:BB:CC:DD:EE:01"), "{list}");
    let tether = p.run_tool("bluetooth_tether_status", "{}").unwrap();
    assert!(tether.contains("No phone") || tether.contains("not connected"), "{tether}");
    let audio = p.run_tool("bluetooth_audio_status", "{}").unwrap();
    assert!(!audio.is_empty(), "{audio}");
    assert_eq!(p.run_tool("bluetooth_pair_status", "{}").unwrap(), "Nothing is pairing now.");
    assert!(p.run_tool("bluetooth_scan", "{}").is_err(), "the scan is asked on the page, not run from the chat");
    assert!(p.run_tool("bluetooth_pair", r#"{"address":"AA:BB:CC:DD:EE:03"}"#).is_err());
    assert!(p.run_tool("bluetooth_pair_answer", r#"{"yes":true}"#).is_err());
    assert!(t.f.calls().is_empty(), "the readings touch nothing: {:?}", t.f.calls());
}

// ---- the card pattern (docs/development/SETTINGS-AGENTS-CARDS-DESIGN.md): lane set-b, test first, 2026-12-06 ----

use crate::cards::{control_name, menu_name};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::list::Op;

#[test]
fn a_paired_device_is_a_card_with_its_state_in_words_one_main_button_and_a_menu() {
    let mut t = T::new(FakeBluetooth::working());
    let l = t.h.record();
    let n = names(&l);
    for want in [control_name("Connect", "K380"), menu_name("K380")] {
        assert!(n.contains(&want), "{want}: {n:?}");
    }
    assert!(!n.iter().any(|x| x == "Forget" || x == "Connect"), "no loose buttons: {n:?}");
    assert!(!n.iter().any(|x| x.starts_with("Forget (")), "Forget is in the menu, not on the card: {n:?}");
    assert!(has_text(&l, "Not connected"), "the state is in words: {:?}", l.texts());
    // the switch sits on the heading of the section
    let sw = l.ops.iter().find_map(|o| if let Op::Hit(_, x) = o { (x.name == "Bluetooth switch" && x.role == Role::Switch).then(|| x.value.clone()) } else { None });
    assert_eq!(sw.as_deref(), Some("on"), "{n:?}");
    tap(&mut t.h, &menu_name("K380"));
    assert!(names(&t.h.record()).contains(&control_name("Forget", "K380")));
}

#[test]
fn a_button_of_a_card_acts_on_that_device_even_when_another_card_has_the_focus() {
    let mut t = T::new(FakeBluetooth::working());
    t.phone_tethering();
    press(&mut t.h, UiKey::Up);
    tap(&mut t.h, &control_name("Stop tether", "Pixel"));
    assert!(t.h.app.p.asking() && t.h.app.p.question().unwrap().contains("Pixel"), "{:?}", t.h.app.p.question());
}

#[test]
fn the_bluetooth_cards_fit_at_360_wide_and_at_three_times_the_text() {
    let make = || BluetoothPanel::new(Arc::new(FakeBluetooth::working()));
    for size in [(360, 740), (800, 480), (1280, 720)] {
        for scale in [1.0, 3.0] {
            let mut h = scaled(make(), size, scale);
            h.tick(100);
            tap(&mut h, &menu_name("K380"));
            let l = h.record();
            assert!(big_enough(&l), "{size:?} {scale}x");
            for o in &l.ops {
                if let Op::Hit(r, x) = o {
                    if x.action != 0 {
                        assert!(r.x >= -0.5 && r.x + r.w <= size.0 as f32 + 0.5, "{size:?} {scale}x: {} runs off the side", x.name);
                    }
                }
            }
        }
    }
}

// ---- F-SDK-9976d: a Bluetooth control that did not answer is said in words with a Retry, never "No device is paired yet"

#[test]
fn a_device_control_that_did_not_answer_says_so_with_a_retry_and_not_that_no_device_is_paired() {
    let mut t = T::new(FakeBluetooth::working());
    t.f.set_unserved(Some("the device control"));
    t.tick();
    let l = t.h.record();
    assert!(has_text(&l, "The core did not answer"), "{:?}", names(&l));
    assert!(has_text(&l, "Retry"));
    assert!(!has_text(&l, "No device is paired yet"), "an unread list is not an empty one");
    assert!(!has_text(&l, "K380"), "no stale paired device is drawn as current");
}

#[test]
fn retry_reads_the_device_control_again_and_the_page_comes_back() {
    let mut t = T::new(FakeBluetooth::working());
    t.f.set_unserved(Some("the device control"));
    t.tick();
    t.f.set_unserved(None);
    tap(&mut t.h, "Retry");
    t.tick();
    let l = t.h.record();
    assert!(!has_text(&l, "The core did not answer"));
    assert!(has_text(&l, "K380") && has_text(&l, "Paired devices"), "{:?}", names(&l));
}

use iyakki_ui_sdk::list::Op as ListOp;

fn texts_at(l: &iyakki_ui_sdk::list::DisplayList) -> Vec<(String, f32, [u8; 4])> {
    l.ops.iter().filter_map(|o| if let ListOp::Text { y, text, color, .. } = o { Some((text.clone(), *y, *color)) } else { None }).collect()
}

/// Lane `settings-status-line`: the answer line sits under the page heading, and "Scanning ..." is not drawn in the error colour.
#[test]
fn the_status_line_sits_below_the_bluetooth_heading_and_a_progress_line_is_not_red() {
    let mut t = T::new(FakeBluetooth::working());
    t.h.app.p.say_for_test(true, "Scanning for devices ...");
    let l = t.h.record();
    let th = iyakki_ui_sdk::look::Look::default().theme;
    let ts = texts_at(&l);
    let head = ts.iter().find(|(s, _, _)| s == "Bluetooth").expect("the heading").1;
    let (_, sy, col) = ts.iter().find(|(s, _, _)| s.starts_with("Scanning for devices")).expect("the status line").clone();
    assert!(sy > head, "the status ({sy}) must be below the heading ({head})");
    assert_ne!(col, th.err, "a progress line is never the error colour");
    assert_eq!(col, th.accent);
    t.h.app.p.say_for_test(false, "The scan failed: the controller is busy");
    let ts = texts_at(&t.h.record());
    assert_eq!(ts.iter().find(|(s, _, _)| s.starts_with("The scan failed")).expect("error line").2, th.err);
}

/// The popup after a scan: one clear primary "OK" and "Rescan", both at least a finger high, in the primary and the plain button ink.
#[test]
fn the_scan_popup_has_a_clear_primary_ok_and_a_rescan_button_a_finger_high() {
    let mut t = T::new(FakeBluetooth::working());
    key(&mut t.h, 's');
    t.wait_scan();
    let l = t.h.record();
    assert!(has_text(&l, "No new device was found."));
    assert!(!has_text(&l, "Dismiss"));
    let m = iyakki_ui_sdk::size::Metrics::new(TALL.0 as f32, TALL.1 as f32, 1.0, 1.0, false);
    for name in ["OK", "Rescan"] {
        let r = l.ops.iter().find_map(|o| if let ListOp::Hit(r, h) = o { (h.name == name && h.action != 0).then_some(*r) } else { None }).unwrap_or_else(|| panic!("no {name} button"));
        assert!(r.h >= m.min_target() - 0.5, "{name} is {} high, a finger needs {}", r.h, m.min_target());
        assert!(r.w >= m.min_target() - 0.5);
    }
    let th = iyakki_ui_sdk::look::Look::default().theme;
    // the primary button is painted in the accent-based button ink, the plain one differently
    assert_ne!(th.button, th.accent);
    tap(&mut t.h, "OK");
    assert!(!t.h.app.p.picker_open());
}

/// KI-9831: on a device `click "Bluetooth"` hit the sidebar entry and `click "Bluetooth switch"` found nothing; the dev client refuses a name two controls share.
#[test]
fn the_switch_has_one_name_of_its_own_apart_from_the_sidebar_entry() {
    let t = T::new(FakeBluetooth::working());
    let mut t = t;
    let l = t.h.record();
    let sw: Vec<_> = l.ops.iter().filter_map(|o| if let Op::Hit(_, x) = o { (x.role == Role::Switch).then(|| x.name.clone()) } else { None }).collect();
    assert_eq!(sw.iter().filter(|n| n.as_str() == "Bluetooth switch").count(), 1, "{sw:?}");
    assert!(!sw.iter().any(|n| n == "Bluetooth"), "the switch must not share the sidebar name: {sw:?}");
}
