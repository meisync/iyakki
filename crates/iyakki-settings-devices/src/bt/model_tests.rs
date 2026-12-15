//! The Bluetooth view model over the in-memory fake: the one switch and its words, the classification of the radio and controller, the
//! nearby list (order, search, the hidden rest, why a device cannot pair), the paired rows per kind, the scan merge and the system log.
//! (Moved from `iyakki-apps` `btmodel_tests.rs`; the pairing notice, which reads the hardware's own pairing state, is tested there.)

use super::*;
use crate::bt::fake::FakeBluetooth;

fn model_with(devs: Vec<DeviceView>, pair: PairState) -> BtModel {
    let f = FakeBluetooth::none();
    f.set(|m| {
        m.devices = devs;
        m.pair = pair;
    });
    BtModel::new(Arc::new(f))
}

fn empty_model() -> BtModel {
    model_with(Vec::new(), PairState::Idle)
}

fn found(name: &str, address: &str, rssi: i8, kind: Kind, addr_type: u8) -> Found {
    Found { address: address.into(), addr_type, rssi, name: name.into(), class: None, appearance: None, services: vec![], kind }
}

fn dev(address: &str, kind: &str, name: &str, state: LinkState) -> DeviceView {
    DeviceView { address: address.into(), addr_type: 0, name: name.into(), kind: kind.into(), state }
}

fn state(adapters: usize, controller: Option<Controller>) -> BtState {
    BtState { adapters, controller, ..BtState::default() }
}

fn controller(configured: bool, powered: bool) -> Controller {
    Controller { index: 0, configured, address: "00:11:22:33:44:55".into(), powered, hci: "hci0".into() }
}

fn rfkill(soft: bool, hard: bool) -> RadioSwitch {
    RadioSwitch { soft, hard }
}

// ---------------------------------------------------------------------------------------------------- the switch

#[test]
fn each_switch_state_has_its_words_on_the_card() {
    assert_eq!(Switch::On.words(), "On");
    assert_eq!(Switch::Off.words(), "Off");
    assert_eq!(Switch::BlockedByHardware.words(), "Blocked by the hardware switch");
    assert_eq!(Switch::NoAdapter.words(), "No Bluetooth adapter");
    assert_eq!(Switch::NoDriver.words(), "Adapter found, waiting for its driver");
    assert_eq!(Switch::Held.words(), "Driver not loaded");
    assert_eq!(Switch::NeedsFirmware.words(), "Needs firmware: Install");
    assert_eq!(Switch::NotSetUp.words(), "Controller not set up");
    assert_eq!(Switch::NoAnswer.words(), "Controller not answering");
}

#[test]
fn only_on_and_off_can_be_pressed() {
    let all = [Switch::On, Switch::Off, Switch::BlockedByHardware, Switch::NoAdapter, Switch::NoDriver, Switch::Held, Switch::NeedsFirmware, Switch::NotSetUp, Switch::NoAnswer];
    let pressable: Vec<Switch> = all.iter().copied().filter(|s| s.can_toggle()).collect();
    assert_eq!(pressable, vec![Switch::On, Switch::Off]);
}

#[test]
fn on_and_off_have_no_reason_and_every_other_state_says_what_to_do() {
    assert_eq!(Switch::On.why(), "");
    assert_eq!(Switch::Off.why(), "");
    assert_eq!(Switch::NoAdapter.why(), "No Bluetooth adapter was found in this computer. A USB adapter works once it is plugged in.");
    assert_eq!(Switch::BlockedByHardware.why(), "A key or switch on the machine has Bluetooth off. Switch it on there; this page cannot undo it.");
    assert!(Switch::NoAnswer.why().ends_with("See TROUBLESHOOTING."));
}

#[test]
fn firmware_is_offered_when_the_controller_needs_it_and_the_driver_when_it_is_held() {
    let view = BtModel::view_of(BtState { needs_firmware: true, ..state(1, None) });
    assert_eq!(view.switch, Switch::NeedsFirmware);
    assert_eq!(view.fixes(), vec![Fix::Firmware]);

    let mut held = state(0, None);
    held.held = true;
    let view = BtModel::view_of(held);
    assert_eq!(view.switch, Switch::Held);
    assert_eq!(view.fixes(), vec![Fix::LoadDriver]);

    let view = BtModel::view_of(state(1, Some(controller(true, true))));
    assert_eq!(view.switch, Switch::On);
    assert!(view.fixes().is_empty());
}

// ---------------------------------------------------------------------------------------------------- classify

#[test]
fn a_configured_powered_controller_with_free_radio_is_on() {
    let s = state(1, Some(controller(true, true)));
    assert_eq!(classify(&s), Switch::On);
}

#[test]
fn an_unpowered_or_soft_blocked_controller_is_off() {
    assert_eq!(classify(&state(1, Some(controller(true, false)))), Switch::Off);
    let mut soft = state(1, Some(controller(true, true)));
    soft.switches = vec![rfkill(true, false)];
    assert_eq!(classify(&soft), Switch::Off);
}

#[test]
fn a_hard_blocked_radio_says_blocked_by_the_hardware() {
    let mut s = state(1, Some(controller(true, true)));
    s.switches = vec![rfkill(false, true)];
    assert_eq!(classify(&s), Switch::BlockedByHardware);
}

#[test]
fn a_controller_that_is_listed_but_not_configured_is_not_set_up() {
    assert_eq!(classify(&state(1, Some(controller(false, false)))), Switch::NotSetUp);
}

#[test]
fn needing_firmware_wins_over_a_hard_blocked_radio() {
    let mut s = state(1, Some(controller(true, true)));
    s.needs_firmware = true;
    s.switches = vec![rfkill(false, true)];
    assert_eq!(classify(&s), Switch::NeedsFirmware);
}

#[test]
fn held_drivers_with_no_adapter_are_held() {
    let mut s = state(0, None);
    s.held = true;
    assert_eq!(classify(&s), Switch::Held);
}

#[test]
fn an_adapter_the_kernel_made_that_never_answers_is_not_answering() {
    assert_eq!(classify(&state(1, None)), Switch::NoAnswer);
}

#[test]
fn a_plugged_in_usb_adapter_without_a_driver_is_no_driver() {
    let mut s = state(0, None);
    s.usb_present = true;
    assert_eq!(classify(&s), Switch::NoDriver);
}

#[test]
fn radio_switches_without_a_controller_use_their_software_state() {
    let mut on = state(0, None);
    on.switches = vec![rfkill(false, false)];
    assert_eq!(classify(&on), Switch::On);
    let mut off = state(0, None);
    off.switches = vec![rfkill(true, false)];
    assert_eq!(classify(&off), Switch::Off);
}

#[test]
fn nothing_at_all_is_no_adapter() {
    assert_eq!(classify(&state(0, None)), Switch::NoAdapter);
    assert_eq!(classify(&state(0, None)), Switch::NoAdapter);
}

// ---------------------------------------------------------------------------------------------------- rows

#[test]
fn icons_come_from_the_kind_label_and_speakers_are_headphones() {
    assert_eq!(Icon::of_label("speaker"), Icon::Headphones);
    assert_eq!(Icon::of_label("headphones"), Icon::Headphones);
    assert_eq!(Icon::of_label("game pad"), Icon::GamePad);
    assert_eq!(Icon::of_label("computer"), Icon::Other);
    assert_eq!(Icon::of_kind(Kind::Phone), Icon::Phone);
    assert_eq!(Icon::of_kind(Kind::Mouse), Icon::Mouse);
}

#[test]
fn signal_words_change_at_minus_sixty_and_minus_seventy_five() {
    assert_eq!(signal_word(-60), "strong signal");
    assert_eq!(signal_word(-61), "good signal");
    assert_eq!(signal_word(-75), "good signal");
    assert_eq!(signal_word(-76), "weak signal");
}

#[test]
fn only_classic_keyboards_mice_pads_phones_and_audio_or_low_energy_hid_can_pair() {
    assert!(pairable(&found("K380", "AA:00:00:00:00:01", -50, Kind::Keyboard, ADDR_BREDR)));
    // a low-energy keyboard is an input device: it can pair
    assert!(pairable(&found("K380", "AA:00:00:00:00:02", -50, Kind::Keyboard, ADDR_LE_PUBLIC)));
    // headphones must use the classic way
    assert!(pairable(&found("Headset", "AA:00:00:00:00:03", -50, Kind::Headphones, ADDR_BREDR)));
    assert!(!pairable(&found("Headset", "AA:00:00:00:00:04", -50, Kind::Headphones, ADDR_LE_RANDOM)));
    // a computer is never paired here
    assert!(!pairable(&found("Laptop", "AA:00:00:00:00:05", -50, Kind::Computer, ADDR_BREDR)));
    // a low-energy phone is not a classic phone
    assert!(!pairable(&found("Phone", "AA:00:00:00:00:06", -50, Kind::Phone, ADDR_LE_PUBLIC)));
}

#[test]
fn a_phone_seen_only_over_low_energy_says_how_to_make_it_pairable_not_a_wrong_reason() {
    // HP, 2026-12-12: pairing from the laptop never worked; a phone that advertises only over low energy was listed with the note about
    // keyboards, mice and game pads. Pairing needs the phone's classic side, which it shows only while its Bluetooth screen is open.
    let mut m = model_with(vec![], PairState::Idle);
    m.found = vec![found("Pixel", "AA:00:00:00:00:06", -50, Kind::Phone, ADDR_LE_RANDOM)];
    let n = m.nearby("", true);
    assert!(!n.rows[0].pairable);
    assert!(n.rows[0].note.contains("Bluetooth settings on the phone") && !n.rows[0].note.contains("keyboard, mouse"), "{}", n.rows[0].note);
}

#[test]
fn the_sort_rank_puts_named_pairable_devices_first_and_unnamed_useless_ones_last() {
    assert_eq!(rank(&found("K380", "AA:00:00:00:00:01", -50, Kind::Keyboard, ADDR_BREDR), true), 0);
    assert_eq!(rank(&found("", "AA:00:00:00:00:01", -50, Kind::Keyboard, ADDR_BREDR), false), 1);
    assert_eq!(rank(&found("Laptop", "AA:00:00:00:00:05", -50, Kind::Computer, ADDR_BREDR), true), 2);
    assert_eq!(rank(&found("", "AA:00:00:00:00:05", -50, Kind::Computer, ADDR_BREDR), false), 3);
}

// ---------------------------------------------------------------------------------------------------- nearby

fn three_nearby() -> Vec<Found> {
    vec![
        found("", "AA:00:00:00:00:30", -40, Kind::Other, ADDR_BREDR),
        found("Speaker", "AA:00:00:00:00:20", -80, Kind::Speaker, ADDR_BREDR),
        found("K380", "AA:00:00:00:00:10", -50, Kind::Keyboard, ADDR_BREDR),
    ]
}

#[test]
fn nearby_puts_named_pairable_first_then_by_strength_and_hides_the_useless_rest() {
    let mut m = empty_model();
    m.found = three_nearby();
    let n = m.nearby("", true);
    let names: Vec<&str> = n.rows.iter().map(|r| r.name.as_str()).collect();
    // K380 (rank 0, -50), Speaker (rank 0, -80), then the unnamed computer-like device (rank 3, shown with its address)
    assert_eq!(names, ["K380", "Speaker", "AA:00:00:00:00:30"]);
    assert!(n.rows[0].named && n.rows[0].pairable);
    assert!(!n.rows[2].named && !n.rows[2].pairable);
    assert_eq!(n.more, 0);
    assert_eq!(n.total, 3);
}

#[test]
fn nearby_without_a_search_leaves_out_the_useless_devices_and_counts_them_as_more() {
    let mut m = empty_model();
    m.found = three_nearby();
    let n = m.nearby("", false);
    assert_eq!(n.rows.len(), 2);
    assert_eq!(n.more, 1);
    assert_eq!(n.total, 3);
}

#[test]
fn nearby_shows_at_most_eight_devices_and_counts_the_rest() {
    let mut m = empty_model();
    m.found = (0..10).map(|i| found(&format!("Key {i}"), &format!("AA:00:00:00:01:{i:02X}"), -50, Kind::Keyboard, ADDR_BREDR)).collect();
    let n = m.nearby("", false);
    assert_eq!(n.rows.len(), NEARBY_SHOWN);
    assert_eq!(NEARBY_SHOWN, 8);
    assert_eq!(n.more, 2);
    assert_eq!(n.total, 10);
}

#[test]
fn a_search_matches_the_name_or_the_address_in_any_case_and_says_nothing_more_is_hidden() {
    let mut m = empty_model();
    m.found = three_nearby();
    let by_name = m.nearby("  k380 ", false);
    assert_eq!(by_name.rows.len(), 1);
    assert_eq!(by_name.rows[0].name, "K380");
    assert_eq!(by_name.more, 0);
    assert_eq!(by_name.total, 3);
    let by_address = m.nearby("aa:00:00:00:00:30", false);
    assert_eq!(by_address.rows.len(), 1);
    assert_eq!(by_address.rows[0].address, "AA:00:00:00:00:30");
}

#[test]
fn devices_already_paired_are_not_in_the_nearby_list_whatever_the_case_of_the_address() {
    let mut m = empty_model();
    m.found = three_nearby();
    m.devices = vec![dev("aa:00:00:00:00:10", "keyboard", "K380", LinkState::Disconnected)];
    let n = m.nearby("", true);
    assert_eq!(n.total, 2);
    assert!(n.rows.iter().all(|r| r.name != "K380"));
}

#[test]
fn a_device_that_cannot_pair_says_why_in_its_note() {
    let mut m = empty_model();
    m.found = vec![
        found("Headset", "AA:00:00:00:00:40", -70, Kind::Headphones, ADDR_LE_RANDOM),
        found("Thing", "AA:00:00:00:00:41", -70, Kind::Mouse, ADDR_LE_PUBLIC),
        found("Box", "AA:00:00:00:00:42", -70, Kind::Computer, ADDR_BREDR),
    ];
    let n = m.nearby("", true);
    let by_addr = |a: &str| n.rows.iter().find(|r| r.address == a).unwrap();
    assert_eq!(by_addr("AA:00:00:00:00:40").note, "Only headphones and speakers that pair the classic way can get this computer's sound.");
    assert_eq!(by_addr("AA:00:00:00:00:41").note, "");
    assert_eq!(by_addr("AA:00:00:00:00:42").note, "Only keyboards, mice, game pads, phones, headphones and speakers can be paired here.");
    assert_eq!(by_addr("AA:00:00:00:00:42").signal, "good signal");
}

// ---------------------------------------------------------------------------------------------------- paired rows

#[test]
fn a_paired_input_device_shows_its_link_state_and_the_one_button_it_needs() {
    let mut m = empty_model();
    m.devices = vec![
        dev("AA:00:00:00:00:01", "keyboard", "K380", LinkState::Disconnected),
        dev("AA:00:00:00:00:02", "mouse", "", LinkState::Connected),
        dev("AA:00:00:00:00:03", "game pad", "Pad", LinkState::Failed("timed out".into())),
    ];
    let rows = m.paired_rows();
    assert_eq!(rows[0].name, "K380");
    assert_eq!(rows[0].chip, "Not connected");
    assert_eq!(rows[0].tone, Tone::Quiet);
    assert_eq!(rows[0].buttons, vec![(RowAct::Connect, "Connect".to_string()), (RowAct::Forget, "Forget".to_string())]);
    assert_eq!(rows[0].detail, "Keyboard · AA:00:00:00:00:01");

    // no name: the title is the address
    assert_eq!(rows[1].name, "AA:00:00:00:00:02");
    assert_eq!(rows[1].chip, "Connected");
    assert_eq!(rows[1].tone, Tone::Good);
    assert_eq!(rows[1].buttons[0], (RowAct::Connect, "Disconnect".to_string()));

    assert_eq!(rows[2].chip, "Not connected");
    assert_eq!(rows[2].tone, Tone::Warn);
    assert_eq!(rows[2].detail, "Connection failed: timed out");
    assert_eq!(rows[2].icon, Icon::GamePad);
}

#[test]
fn a_paired_phone_that_is_not_tethered_says_how_to_start_it() {
    let mut m = empty_model();
    m.devices = vec![dev("AA:00:00:00:00:09", "phone", "Test Phone", LinkState::Disconnected)];
    let rows = m.paired_rows();
    assert_eq!(rows[0].chip, "Not connected");
    assert_eq!(rows[0].detail, "Paired phone. Turn Bluetooth tethering on in the phone, then choose Tether.");
    let labels: Vec<&str> = rows[0].buttons.iter().map(|(_, l)| l.as_str()).collect();
    assert_eq!(labels, ["Tether", "Audio", "Forget"]);
}

#[test]
fn a_paired_phone_shows_its_last_outcome_instead_of_the_hint() {
    let mut m = empty_model();
    m.devices = vec![dev("AA:00:00:00:00:09", "phone", "Test Phone", LinkState::Disconnected)];
    m.set_last("aa:00:00:00:00:09", "Tether failed: tethering is off on the phone".into());
    assert_eq!(m.paired_rows()[0].detail, "Tether failed: tethering is off on the phone");
    assert_eq!(m.last_outcome("AA:00:00:00:00:09"), Some("Tether failed: tethering is off on the phone"));
}

#[test]
fn a_phone_tethering_through_this_model_shows_stop_tether_and_is_tethering() {
    let mut m = empty_model();
    m.devices = vec![dev("AA:00:00:00:00:09", "phone", "Test Phone", LinkState::Disconnected)];
    m.tether.address = "aa:00:00:00:00:09".into();
    m.tether.state = TetherState::Connected;
    let rows = m.paired_rows();
    let row = &rows[0];
    assert_eq!(row.chip, "Tethering");
    assert_eq!(row.tone, Tone::Good);
    assert_eq!(row.buttons[0], (RowAct::Tether, "Stop tether".to_string()));
}

// ---------------------------------------------------------------------------------------------------- names, scans, notices

#[test]
fn a_scan_that_does_not_know_a_name_keeps_the_name_and_kind_of_an_earlier_scan() {
    let mut m = empty_model();
    m.merge(vec![found("K380", "AA:00:00:00:00:10", -50, Kind::Keyboard, ADDR_BREDR)]);
    m.merge(vec![found("", "aa:00:00:00:00:10", -55, Kind::Other, ADDR_BREDR)]);
    assert_eq!(m.found.len(), 1);
    assert_eq!(m.found[0].name, "K380");
    assert_eq!(m.found[0].kind, Kind::Keyboard);
    assert_eq!(m.found[0].rssi, -55);
}

#[test]
fn a_scan_keeps_at_most_one_hundred_and_twenty_devices() {
    let mut m = empty_model();
    let many: Vec<Found> = (0..150u32).map(|i| found(&format!("Dev {i}"), &format!("AA:00:00:00:02:{:02X}", i % 256), -60, Kind::Other, ADDR_BREDR)).collect();
    m.merge(many);
    assert_eq!(m.found.len(), 120);
    assert_eq!(m.found[0].name, "Dev 0");
}

#[test]
fn the_system_log_keeps_two_hundred_lines_and_a_take_empties_it() {
    let mut m = empty_model();
    for i in 0..205 {
        m.say(format!("line {i}"));
    }
    let lines = m.take_log();
    assert_eq!(lines.len(), 200);
    assert_eq!(lines[0], "line 0");
    assert_eq!(lines[199], "line 199");
    assert!(m.take_log().is_empty());
}

#[test]
fn the_first_poll_logs_the_controller_line_once_for_a_machine_with_no_bluetooth() {
    let mut m = empty_model();
    m.poll(0);
    assert_eq!(m.take_log(), vec!["bluetooth controller none address none powered off radio on firmware not needed".to_string()]);
    m.poll(1);
    assert!(m.take_log().is_empty());
    assert_eq!(m.tick(), 1);
}

#[test]
fn after_a_poll_the_model_knows_its_paired_devices_by_name_and_address() {
    let mut m = model_with(vec![dev("AA:00:00:00:00:01", "keyboard", "K380", LinkState::Disconnected), dev("AA:00:00:00:00:02", "mouse", "", LinkState::Disconnected)], PairState::Idle);
    m.poll(0);
    assert_eq!(m.devices.len(), 2);
    assert_eq!(m.paired_name("aa:00:00:00:00:01").as_deref(), Some("K380"));
    assert_eq!(m.paired_name("AA:00:00:00:00:02").as_deref(), Some("AA:00:00:00:00:02"));
    assert_eq!(m.paired_name("AA:00:00:00:00:99"), None);
    assert_eq!(m.paired_by_name("K380").map(|d| d.address.as_str()), Some("AA:00:00:00:00:01"));
    assert!(m.paired_by_name("Nobody").is_none());
}

#[test]
fn the_model_keeps_the_ports_unserved_words_and_clears_them_when_the_port_answers() {
    let f = FakeBluetooth::working();
    let mut m = BtModel::new(Arc::new(f.clone()));
    m.poll(1);
    assert_eq!(m.unserved(), None);
    f.set_unserved(Some("the device control"));
    m.poll(2);
    assert_eq!(m.unserved(), Some("the device control"));
    assert!(m.paired_rows().is_empty(), "a list that was not read is not shown as current");
    f.set_unserved(None);
    m.poll(3);
    assert_eq!(m.unserved(), None);
    assert_eq!(m.paired_rows().len(), 1);
}

#[test]
fn the_not_answering_text_carries_the_cold_boot_advice_and_what_the_core_tried() {
    assert!(Switch::NoAnswer.why().contains("switch the computer fully off for 10 seconds and on again, a restart cannot reset this controller"));
    let tried = "Tried: unbind and bind, reload the driver. Still no answer: switch the computer fully off for 10 seconds and on again, a restart cannot reset this controller.";
    let v = BtModel::view_of(BtState { recovery: Some(tried.into()), ..state(1, None) });
    assert_eq!(v.switch, Switch::NoAnswer);
    assert!(v.why_text().starts_with(Switch::NoAnswer.why()) && v.why_text().ends_with(tried), "{}", v.why_text());
    let plain = BtModel::view_of(state(1, None));
    assert_eq!(plain.why_text(), Switch::NoAnswer.why());
    // another state never shows a recovery line, even if one is left over
    let on = BtModel::view_of(BtState { recovery: Some(tried.into()), controller: Some(Controller { index: 0, configured: true, address: "11:22:33:44:55:66".into(), powered: true, hci: "hci0".into() }), ..state(1, None) });
    assert_eq!(on.why_text(), "");
}
