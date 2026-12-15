//! The panels of the area on their in-memory ports: what each page draws from its port, what a key or a tap changes, what is audited (and what is not), what a
//! person who is not an administrator is told, and what a refusal or a job that is still running looks like on the page.

use super::kit_tests::*;
use super::ports::*;
use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::{UiEvent, UiKey};

fn say<P: SettingsPanel>(h: &mut H<P>, part: &str) -> bool {
    has_text(&h.record(), part)
}

/// Press the main button of the open question (Tab to it, Enter).
fn yes<P: SettingsPanel>(h: &mut H<P>) {
    press(h, UiKey::Tab);
    press(h, UiKey::Enter);
}

fn audited(a: &[(String, String)], action: &str, detail: &str) -> bool {
    a.iter().any(|(x, d)| x == action && d == detail)
}

// ---- Time ---------------------------------------------------------------------------------------------------------------------------------

use crate::time::TimePanel;

fn tm(admin: bool) -> (MemTime, H<TimePanel>) {
    let m = MemTime::new(admin);
    let h = host(TimePanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

#[test]
fn time_draws_the_rows_of_the_port_and_a_person_who_is_no_administrator_changes_only_their_own_clock() {
    let (m, mut h) = tm(false);
    assert!(say(&mut h, "Europe/Berlin") && say(&mut h, "Network time") && say(&mut h, "24-hour"));
    key(&mut h, 'z');
    assert!(say(&mut h, "Only administrators can change this."));
    assert!(audited(&m.audited(), "settings.denied", "Time"), "the refusal is audited");
    assert!(!h.app.p.modal_open());
    key(&mut h, 'h');
    assert!(say(&mut h, "12-hour clock with AM and PM."));
    assert_eq!(m.clock_face(), (true, false), "the person's own clock face changed");
    key(&mut h, 's');
    assert_eq!(m.clock_face(), (true, true));
    assert!(say(&mut h, "12-hour, with seconds"));
    assert!(!m.audited().iter().any(|(a, _)| a == "settings.time"), "the own clock face is not a machine change");
}

#[test]
fn choose_zone_opens_a_list_with_a_search_box_regions_offsets_and_a_check_on_the_current_zone() {
    let (m, mut h) = tm(true);
    let l = h.record();
    assert!(names(&l).iter().any(|n| n == "Choose zone"), "the row is Choose zone: {:?}", names(&l));
    assert!(!has_text(&l, "Type a name or part of one"), "the text-only way is gone");
    tap(&mut h, "Choose zone");
    assert!(h.app.p.modal_open());
    let rows = h.app.p.pick_rows();
    // grouped by region: a heading before each region's zones
    assert_eq!(rows.iter().filter(|r| r.starts_with('#')).cloned().collect::<Vec<_>>(), vec!["#Africa", "#America", "#Asia", "#Europe", "#UTC"]);
    let at = |id: &str| rows.iter().position(|r| r == id).unwrap();
    assert!(at("#Europe") < at("Europe/Berlin") && at("Europe/Berlin") < at("#UTC"));
    let l = h.record();
    assert!(has_text(&l, "UTC+01:00") && has_text(&l, "UTC+09:00"), "each zone shows its offset now");
    assert!(has_text(&l, "\u{2713}"), "the current zone has a check mark");
    // typing is the search box
    h.event(&UiEvent::Text("tok".into()));
    assert_eq!(h.app.p.pick_rows(), vec!["Asia/Tokyo"], "a search hides the headings and what does not fit");
    press(&mut h, UiKey::Enter);
    assert!(!h.app.p.modal_open());
    assert_eq!(m.zone(), "Asia/Tokyo");
    assert!(audited(&m.audited(), "settings.time", "zone=Asia/Tokyo"), "the same audited call as before");
    assert!(say(&mut h, "Time zone: Asia/Tokyo (fixed)."));
}

#[test]
fn a_heading_of_the_zone_list_changes_nothing_and_cancel_keeps_the_zone() {
    let (m, mut h) = tm(true);
    tap(&mut h, "Choose zone");
    // the list opens on the current zone; the row above it is its region's heading: choosing that keeps the list open
    press(&mut h, UiKey::Up);
    press(&mut h, UiKey::Enter);
    assert!(h.app.p.modal_open() && m.zone() == "Europe/Berlin");
    press(&mut h, UiKey::Esc);
    assert!(!h.app.p.modal_open() && m.zone() == "Europe/Berlin");
}

#[test]
fn the_zone_key_for_a_person_who_is_no_administrator_says_no_and_opens_no_list() {
    let (m, mut h) = tm(false);
    key(&mut h, 'z');
    assert!(!h.app.p.modal_open() && m.audited().iter().any(|(a, _)| a == "settings.denied"));
}

#[test]
fn detect_now_shows_a_busy_row_at_once_then_one_short_result_line_with_the_zone_and_the_source() {
    let (m, mut h) = tm(true);
    key(&mut h, 'a');
    assert_eq!(m.detects(), 1, "switching it on looks the zone up");
    assert!(audited(&m.audited(), "settings.time", "zone=auto") && audited(&m.audited(), "settings.time.detect", ""));
    let l = h.record();
    assert!(has_text(&l, "Looking up"), "busy row text at once: {:?}", names(&l));
    assert!(action_of(&l, "Detect now").is_none(), "the button waits while the lookup runs");
    key(&mut h, 'd');
    assert_eq!(m.detects(), 1, "no second lookup while one runs");
    m.finish_detect(Ok(("Europe/Paris".into(), "ipinfo.io".into())));
    h.event(&UiEvent::Tick);
    let l = h.record();
    assert!(has_text(&l, "Time zone set to Europe/Paris (from ipinfo.io)"), "{:?}", l.texts());
    assert!(!has_text(&l, "Looking up") && action_of(&l, "Detect now").is_some(), "the button is back");
}

#[test]
fn detect_now_that_fails_ends_in_one_short_line_that_tells_the_person_to_pick_a_zone() {
    let (m, mut h) = tm(true);
    key(&mut h, 'a');
    m.finish_detect(Err("Could not detect: the lookup services are busy. Pick your zone from the list.".into()));
    h.event(&UiEvent::Tick);
    let l = h.record();
    assert!(has_text(&l, "Could not detect: the lookup services are busy. Pick your zone from the list."));
    assert!(!has_text(&l, "Connection reset") && !has_text(&l, "HTTP 429"), "no long error text");
    // the next press runs a new lookup and shows the busy state again, the old line is replaced
    key(&mut h, 'd');
    assert_eq!(m.detects(), 2);
    assert!(say(&mut h, "Looking up") && !say(&mut h, "the lookup services are busy"));
}

#[test]
fn the_chat_tool_timezone_detect_asks_looks_up_and_is_refused_for_a_person_who_is_no_administrator() {
    let (m, mut h) = tm(true);
    let spec = h.app.p.tool_specs().into_iter().find(|t| t.name == "timezone_detect").expect("the tool is offered");
    assert!(spec.ask, "it asks first");
    let said = h.app.p.run_tool("timezone_detect", "{}").unwrap();
    assert!(said.contains("Looking up"), "{said}");
    assert_eq!(m.detects(), 1);
    assert!(audited(&m.audited(), "settings.time.detect", ""));
    assert!(h.app.p.run_tool("timezone_detect", "{}").unwrap().contains("already running"));
    assert_eq!(m.detects(), 1);
    let (m2, mut h2) = tm(false);
    assert!(h2.app.p.run_tool("timezone_detect", "{}").unwrap_err().contains("administrators"));
    assert_eq!(m2.detects(), 0);
}

#[test]
fn time_automatic_zone_detects_now_only_when_it_is_on_and_each_step_is_audited() {
    let (m, mut h) = tm(true);
    key(&mut h, 'd');
    assert!(say(&mut h, "Switch on Detect automatically first"));
    assert_eq!(m.detects(), 0);
    key(&mut h, 'a');
    assert_eq!(m.detects(), 1, "switching it on looks the zone up");
    m.finish_detect(Ok(("Europe/Paris".into(), "ipapi.co".into())));
    h.event(&UiEvent::Tick);
    assert!(say(&mut h, "Time zone set to Europe/Paris (from ipapi.co)"));
    key(&mut h, 'd');
    assert_eq!(m.detects(), 2);
    m.finish_detect(Ok(("Europe/Paris".into(), "ipapi.co".into())));
    h.event(&UiEvent::Tick);
    key(&mut h, 'a');
    assert!(audited(&m.audited(), "settings.time", "zone=fixed") && say(&mut h, "The time zone stays as it is now"));
    key(&mut h, 'u');
    assert_eq!(m.zone(), "");
    assert!(audited(&m.audited(), "settings.time", "zone=default"));
}

#[test]
fn time_network_time_and_the_server_are_changed_checked_and_audited() {
    let (m, mut h) = tm(true);
    key(&mut h, 'n');
    assert!(m.no_ntp() && audited(&m.audited(), "settings.time", "ntp=off") && say(&mut h, "no longer set from the network"));
    key(&mut h, 'n');
    assert!(!m.no_ntp() && audited(&m.audited(), "settings.time", "ntp=on"));
    key(&mut h, 'c');
    fill(&mut h, &[Some("bad host!")]);
    assert!(h.app.p.modal_open() && say(&mut h, "letters, digits, '.' and '-'"));
    fill_again(&mut h, &[Some("ntp.example.org")]);
    assert_eq!(m.ntp_server(), "ntp.example.org");
    assert!(audited(&m.audited(), "settings.time", "ntp server") && say(&mut h, "Time server: ntp.example.org."));
    key(&mut h, 'c');
    fill(&mut h, &[Some("")]);
    assert_eq!(m.ntp_server(), "");
    assert!(say(&mut h, "Using the usual time servers."));
}

#[test]
fn time_asking_the_server_runs_in_the_background_shows_it_and_reads_the_answer_on_the_heartbeat() {
    let (m, mut h) = tm(true);
    key(&mut h, 'y');
    assert_eq!(m.syncs(), vec![false]);
    assert!(audited(&m.audited(), "settings.time.sync", ""));
    assert!(say(&mut h, "Asking the time server..."));
    key(&mut h, 'b');
    assert!(say(&mut h, "Wait until"), "a second question is refused while the first runs");
    m.finish_sync();
    h.event(&UiEvent::Tick);
    assert!(say(&mut h, "The clock was set from time.fake.test."));
    key(&mut h, 'b');
    assert_eq!(m.syncs(), vec![false, true], "the second one may put the clock back");
    assert!(audited(&m.audited(), "settings.time.sync", "allow back"));
    *m.sync_says.lock().unwrap() = Err("Could not reach any time server.".into());
    m.finish_sync();
    h.event(&UiEvent::Tick);
    assert!(say(&mut h, "Could not reach any time server."));
}

#[test]
fn time_a_window_on_another_computer_only_looks_and_a_refusal_of_the_port_is_shown_without_an_audit_line() {
    let m = MemTime::windowed(true);
    let mut h = host(TimePanel::new(Box::new(m.clone())), TALL);
    assert!(say(&mut h, "This window follows the clock and time zone of the computer it runs on."));
    key(&mut h, 'z');
    assert!(!h.app.p.modal_open() && say(&mut h, "They are changed on the IYAKKI system itself."));
    let (m, mut h) = tm(true);
    *m.refuse.lock().unwrap() = Some("The settings are busy; try again.".into());
    key(&mut h, 'n');
    assert!(say(&mut h, "The settings are busy; try again."));
    assert!(!m.audited().iter().any(|(a, _)| a == "settings.time"), "a change that did not go through is not audited as done");
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

// ---- Battery ------------------------------------------------------------------------------------------------------------------------------

use crate::battery::BatteryPanel;

fn bt(admin: bool) -> (MemBattery, H<BatteryPanel>) {
    let m = MemBattery::new(admin);
    let h = host(BatteryPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

#[test]
fn battery_shows_the_charge_and_the_facts_and_a_computer_without_a_battery_says_so() {
    let (_m, mut h) = bt(true);
    assert!(say(&mut h, "83% · Discharging") && say(&mut h, "Health") && say(&mut h, "92% of the design capacity"));
    let m = MemBattery::without_battery(true);
    let mut h = host(BatteryPanel::new(Box::new(m)), TALL);
    assert!(say(&mut h, "This computer has no battery."));
    assert!(!names(&h.record()).iter().any(|n| n.starts_with("Low battery warnings")), "no switch without a battery");
}

#[test]
fn battery_switches_save_and_are_audited_and_the_shutdown_switch_is_for_administrators() {
    let (m, mut h) = bt(false);
    key(&mut h, 'p');
    assert!(!m.now().show_percent && audited(&m.audited(), "settings.battery", "hide_percent=true") && say(&mut h, "Saved."));
    key(&mut h, 'w');
    assert!(!m.now().warnings && audited(&m.audited(), "settings.battery", "no_warnings=true"));
    key(&mut h, 's');
    assert!(m.now().shutdown, "unchanged");
    assert!(say(&mut h, "Only administrators can change this.") && audited(&m.audited(), "settings.denied", "Battery"));
    let (m, mut h) = bt(true);
    tap(&mut h, "Shut down at the critical level");
    assert!(!m.now().shutdown && audited(&m.audited(), "settings.battery", "no_shutdown=true"));
    *m.refuse.lock().unwrap() = Some("The settings are busy; try again.".into());
    key(&mut h, 'p');
    assert!(say(&mut h, "The settings are busy; try again.") && m.now().show_percent);
}

// ---- Power --------------------------------------------------------------------------------------------------------------------------------

use crate::power::PowerPanel;

fn pw(m: &MemPower) -> H<PowerPanel> {
    host(PowerPanel::new(Box::new(m.clone())), TALL)
}

/// KI-12403: the chosen profile and the line under the cards agree, or the page says why they do not.
#[test]
fn a_processor_that_reports_another_profile_than_the_chosen_one_is_explained() {
    let m = MemPower::new(true);
    let mut h = pw(&m);
    assert!(say(&mut h, "The processor is in the Balanced profile now."), "they agree: the plain line");
    m.set_now("Performance");
    let l = h.record();
    assert!(has_text(&l, "Balanced is chosen") && has_text(&l, "Performance profile now"), "{:?}", l.texts());
    assert!(!has_text(&l, "The processor is in the Performance profile now."), "{:?}", l.texts());
}

#[test]
fn power_profile_sleep_lid_button_and_fan_change_through_the_port_and_each_is_audited() {
    let m = MemPower::new(true);
    let mut h = pw(&m);
    assert!(say(&mut h, "The processor is in the Balanced profile now.") && say(&mut h, "This computer cannot hibernate."));
    key(&mut h, 'e');
    assert_eq!(m.profile(), 0);
    assert!(audited(&m.audited(), "settings.power", "profile=Performance") && say(&mut h, "Power profile: Performance."));
    key(&mut h, 's');
    assert_eq!(m.sleep_after(), 15);
    assert!(audited(&m.audited(), "settings.power", "sleep_after_min=15") && say(&mut h, "Sleep when idle"));
    key(&mut h, 'l');
    assert!(audited(&m.audited(), "settings.power", "lid=sleep"));
    key(&mut h, 'p');
    assert!(audited(&m.audited(), "settings.power", "button=sleep"));
    key(&mut h, 'w');
    assert!(audited(&m.audited(), "settings.power", "sleep_when_busy=true"));
    key(&mut h, 'f');
    assert!(audited(&m.audited(), "settings.fan", "on") && say(&mut h, "Fan control"));
}

#[test]
fn power_is_read_only_for_a_user_and_says_what_this_computer_cannot_do() {
    let m = MemPower::new(false);
    let mut h = pw(&m);
    assert!(say(&mut h, "Only administrators change these."));
    key(&mut h, 'e');
    assert_eq!(m.profile(), 1, "unchanged");
    assert!(say(&mut h, "Only administrators can change this.") && audited(&m.audited(), "settings.denied", "Power"));
    let m = MemPower::plain(true);
    let mut h = pw(&m);
    key(&mut h, 's');
    assert!(say(&mut h, "This computer cannot sleep, so there is nothing to set."));
    key(&mut h, 'l');
    assert!(say(&mut h, "no lid switch") || say(&mut h, "Only administrators"), "the lid card is not on a computer without one");
    assert!(!names(&h.record()).iter().any(|n| n.starts_with("Closing the lid")));
    key(&mut h, 'f');
    assert!(say(&mut h, "no fan the system can run"));
    assert!(m.audited().is_empty(), "nothing was changed, nothing is audited");
}

#[test]
fn power_a_refusal_of_the_machine_is_shown_and_the_t2_card_exists_only_on_a_t2_mac() {
    let m = MemPower::new(true);
    let mut h = pw(&m);
    *m.refuse.lock().unwrap() = Some("The processor refused the profile.".into());
    key(&mut h, 'v');
    assert!(say(&mut h, "The processor refused the profile.") && m.profile() == 1 && m.audited().is_empty());
    assert!(!names(&h.record()).iter().any(|n| n.starts_with("Try sleep")));
    let m = MemPower::t2(true);
    let mut h = pw(&m);
    assert!(say(&mut h, "Try sleep on this Mac (experimental)") && say(&mut h, "It may not wake on T2 Macs."));
    assert!(say(&mut h, "Tap to change: nothing, lock or sleep.") && say(&mut h, "Tap to change: power menu, lock, sleep or nothing."), "the lid and power button lines use the new words");
    key(&mut h, 'x');
    assert!(audited(&m.audited(), "settings.power", "sleep_experimental=true"));
}

// ---- This computer ------------------------------------------------------------------------------------------------------------------------

use crate::computer::{date, ComputerPanel};

fn cp(m: &MemComputer) -> H<ComputerPanel> {
    host(ComputerPanel::new(Box::new(m.clone())), TALL)
}

#[test]
fn computer_names_this_computer_the_ones_it_has_seen_and_the_dates() {
    let m = MemComputer::new(true);
    let mut h = cp(&m);
    assert!(say(&mut h, "Kitchen laptop") && say(&mut h, "Started 3 times on it") && say(&mut h, "Office mini") && say(&mut h, "last seen 2026-05-28"));
    assert_eq!(date(0), "unknown");
    assert_eq!(date(86_400 * 365), "1971-01-01");
    assert!(say(&mut h, "Sound") && say(&mut h, "per computer") && say(&mut h, "IYAKKI is second in the firmware's boot order."));
    
}

#[test]
fn computer_a_kind_is_switched_between_per_computer_and_shared_and_audited() {
    let m = MemComputer::new(true);
    let mut h = cp(&m);
    key(&mut h, 's');
    assert_eq!(m.calls(), vec!["sharing sound=true".to_string()]);
    assert!(audited(&m.audited(), "settings.computer.sharing", "sound=true"));
    assert!(say(&mut h, "shared by all computers"));
    key(&mut h, 's');
    assert!(audited(&m.audited(), "settings.computer.sharing", "sound=false"));
    let m = MemComputer::new(false);
    let mut h = cp(&m);
    key(&mut h, 'g');
    assert!(m.calls().is_empty() && say(&mut h, "Only administrators can change this.") && audited(&m.audited(), "settings.denied", "This computer"));
}

#[test]
fn computer_reset_copy_and_forget_ask_first_and_a_no_changes_nothing() {
    let m = MemComputer::new(true);
    let mut h = cp(&m);
    key(&mut h, 'r');
    assert!(say(&mut h, "Put the sound, display, keyboard, microphone, GPU and power settings of Kitchen laptop back to automatic?"));
    press(&mut h, UiKey::Esc);
    assert!(m.calls().is_empty() && say(&mut h, "Nothing was changed."));
    key(&mut h, 'r');
    yes(&mut h);
    assert_eq!(m.calls(), vec!["reset".to_string()]);
    assert!(audited(&m.audited(), "settings.computer", "reset"));
    key(&mut h, 'c');
    assert!(say(&mut h, "Office mini (bbbb)"));
    press(&mut h, UiKey::Enter);
    assert!(say(&mut h, "Replace the sound, display, keyboard, microphone, GPU and power settings of Kitchen laptop with those of Office mini?"));
    yes(&mut h);
    assert!(m.calls().contains(&"copy bbbb".to_string()) && audited(&m.audited(), "settings.computer", "copy bbbb"));
    key(&mut h, 'f');
    press(&mut h, UiKey::Enter);
    yes(&mut h);
    assert!(m.calls().contains(&"forget bbbb".to_string()) && audited(&m.audited(), "settings.computer", "forget bbbb"));
}

#[test]
fn computer_the_startup_disk_changes_ask_first_and_work_without_a_profile_folder() {
    let m = MemComputer::without_profile(true);
    let mut h = cp(&m);
    assert!(say(&mut h, "No per-computer settings are kept here"));
    key(&mut h, 's');
    assert!(say(&mut h, "This install keeps no per-computer settings here."));
    key(&mut h, 'b');
    assert!(say(&mut h, "Make IYAKKI start first on this computer?"));
    yes(&mut h);
    assert_eq!(m.calls(), vec!["startup First".to_string()]);
    assert!(audited(&m.audited(), "settings.computer", "startup disk: first"));
    key(&mut h, 'w');
    assert!(say(&mut h, "Switch on \"Restart into IYAKKI\"?"));
    yes(&mut h);
    assert!(say(&mut h, "now start IYAKKI once") && audited(&m.audited(), "settings.computer", "startup disk: restart into IYAKKI on"));
    *m.refuse.lock().unwrap() = Some("The firmware refused.".into());
    key(&mut h, 'v');
    yes(&mut h);
    assert!(say(&mut h, "The firmware refused."));
}

// F-SDK-7502: after "first" the page shows the boot order before and after in words, and one line for "restart into IYAKKI".
#[test]
fn computer_start_first_shows_the_boot_order_before_and_after_in_words() {
    let m = MemComputer::new(true);
    let mut h = cp(&m);
    key(&mut h, 'b');
    yes(&mut h);
    assert!(say(&mut h, "Before: Windows, then IYAKKI, then Ubuntu."));
    assert!(say(&mut h, "Now: IYAKKI, then Windows, then Ubuntu."));
    key(&mut h, 'v');
    yes(&mut h);
    assert!(say(&mut h, "Now: Windows, then IYAKKI, then Ubuntu."));
}

#[test]
fn computer_restart_into_iyakki_leaves_a_one_line_result_and_a_refusal_leaves_no_order_line() {
    let m = MemComputer::new(true);
    let mut h = cp(&m);
    key(&mut h, 'w');
    yes(&mut h);
    assert!(say(&mut h, "Restart into IYAKKI: on. A restart through `iyakki dev reboot` starts IYAKKI once."));
    *m.refuse.lock().unwrap() = Some("The firmware refused.".into());
    key(&mut h, 'b');
    yes(&mut h);
    assert!(say(&mut h, "The firmware refused.") && !say(&mut h, "Now: IYAKKI, then Windows"));
}

#[test]
fn computer_with_no_other_computer_there_is_nothing_to_copy_or_forget() {
    let m = MemComputer::alone(true);
    let mut h = cp(&m);
    key(&mut h, 'c');
    assert!(!h.app.p.modal_open() && say(&mut h, "No other computer has used this install yet."));
    key(&mut h, 'f');
    assert!(!h.app.p.modal_open() && m.calls().is_empty() && m.audited().is_empty());
}

// ---- Last session log ---------------------------------------------------------------------------------------------------------------------

use crate::crashlog::CrashPanel;

fn cr(m: &MemCrash) -> H<CrashPanel> {
    host(CrashPanel::new(Box::new(m.clone())), TALL)
}

#[test]
fn session_log_shows_the_note_and_the_last_lines_and_a_clean_machine_says_so() {
    let m = MemCrash::new(true);
    let mut h = cr(&m);
    assert!(say(&mut h, "The session that started 2026-11-26 09:12 ended unexpectedly.") && say(&mut h, "Last kernel line: usb 1-2: reset"));
    assert!(say(&mut h, "last 40 lines of kmsg-crash-1.log") && say(&mut h, "kernel line 39"));
    let m = MemCrash::clean(true);
    let mut h = cr(&m);
    assert!(say(&mut h, "No session ended unexpectedly since you last cleared the note.") && say(&mut h, "no kernel log is kept for it"));
}

/// F-SDK-7498: a kept log whose lines could not be read is not "last 0 lines": the page says it could not read it, and says "last N lines" only for lines it has.
#[test]
fn a_kept_log_that_gave_no_lines_is_said_as_not_readable_and_never_as_zero_lines() {
    let m = MemCrash::new(true);
    m.set_lines(Vec::new());
    let mut h = cr(&m);
    assert!(say(&mut h, "kmsg-crash-1.log is kept, but no lines could be read from it now"), "the page names the file and says it could not read it");
    assert!(!say(&mut h, "last 0 lines"), "not zero lines");
    m.set_lines(vec!["one line".into()]);
    key(&mut h, 'r'); // Read again
    assert!(say(&mut h, "last 1 lines of kmsg-crash-1.log") && say(&mut h, "one line"));
}

#[test]
fn session_log_seen_clears_the_note_once_and_is_audited_and_the_other_boot_changes_the_log() {
    let m = MemCrash::new(true);
    let mut h = cr(&m);
    key(&mut h, 'p');
    assert!(say(&mut h, "Showing the boot before this one") && say(&mut h, "kmsg-which-1.log"));
    key(&mut h, 'p');
    assert!(say(&mut h, "Showing this boot"));
    key(&mut h, 'y');
    assert!(say(&mut h, "Cleared. The log file is kept") && !say(&mut h, "ended unexpectedly."));
    assert!(audited(&m.audited(), "system.unclean-shutdown.seen", "the note about the session that ended unexpectedly was cleared"));
    key(&mut h, 'y');
    assert!(say(&mut h, "There is no note to clear.") && m.audited().len() == 1, "nothing audited the second time");
}

#[test]
fn session_log_copy_goes_to_the_home_for_an_administrator_only_and_a_failure_is_said() {
    let m = MemCrash::new(true);
    let mut h = cr(&m);
    key(&mut h, 'c');
    assert_eq!(m.copies(), vec![0]);
    assert!(say(&mut h, "Copied to /home/amy/session-log-1.txt (private to you).") && audited(&m.audited(), "system.unclean-shutdown.copy", "the kept kernel log kmsg-crash-1.log was copied to a file in the home folder"));
    *m.refuse.lock().unwrap() = Some("The disk is full.".into());
    key(&mut h, 'c');
    assert!(say(&mut h, "Could not copy the log: The disk is full."));
    let m = MemCrash::new(false);
    let mut h = cr(&m);
    key(&mut h, 'c');
    assert!(m.copies().is_empty() && say(&mut h, "Only an administrator can copy the log."));
    let m = MemCrash::clean(true);
    let mut h = cr(&m);
    key(&mut h, 'c');
    assert!(say(&mut h, "There is no kept log to copy for this choice."));
}

#[test]
fn session_log_is_for_administrators_with_the_old_name_as_an_alias() {
    let p = CrashPanel::new(Box::new(MemCrash::new(true)));
    assert_eq!(p.gate(), Gate::ADMIN);
    assert_eq!((p.id(), p.aliases()), ("sessionlog", &["crashlog"][..]));
    assert!(p.summary().unwrap().contains("ended unexpectedly"));
}

// ---- Startup ------------------------------------------------------------------------------------------------------------------------------

use crate::startup::StartupPanel;

fn su(m: &MemStartup) -> H<StartupPanel> {
    host(StartupPanel::new(Box::new(m.clone())), TALL)
}

#[test]
fn startup_lists_every_service_with_its_word_and_step_and_counts_the_ones_not_ready() {
    let m = MemStartup::new(true);
    let mut h = su(&m);
    assert!(say(&mut h, "2 of 4 services are not ready yet."));
    assert!(say(&mut h, "Network") && say(&mut h, "the model folder is missing") && say(&mut h, "starting · 7 s. pulling images") && say(&mut h, "Firewall"));
}

#[test]
fn startup_retry_works_on_a_failed_service_only_and_is_audited_and_the_page_goes_to_the_service() {
    let m = MemStartup::new(true);
    let mut h = su(&m);
    key(&mut h, 'e');
    assert!(say(&mut h, "Network is not waiting for a retry.") && m.log().is_empty());
    press(&mut h, UiKey::Down);
    assert_eq!(h.app.p.selected(), 1);
    key(&mut h, 'e');
    assert_eq!(m.log(), vec!["retry models".to_string()]);
    assert!(audited(&m.audited(), "startup.retry", "models") && say(&mut h, "Starting Models again."));
    key(&mut h, 'o');
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("models".into())));
    press(&mut h, UiKey::Down);
    key(&mut h, 'o');
    assert!(say(&mut h, "Cluster has no page of its own.") && h.app.p.take_open().is_none());
    key(&mut h, 'r');
    assert_eq!(m.log().last().map(|s| s.as_str()), Some("poll"));
    tap(&mut h, "Firewall");
    assert_eq!(h.app.p.selected(), 3, "a tap chooses the row");
}

#[test]
fn startup_a_person_who_is_no_administrator_cannot_retry_and_does_not_see_the_reason() {
    let m = MemStartup::new(false);
    let mut h = su(&m);
    press(&mut h, UiKey::Down);
    key(&mut h, 'e');
    assert!(m.log().is_empty() && say(&mut h, "Only an administrator can do that."));
    assert!(say(&mut h, "did not start") && !say(&mut h, "model folder is missing"));
    assert_eq!(StartupPanel::new(Box::new(m)).gate(), Gate::ADMIN);
}

// ---- Memory -------------------------------------------------------------------------------------------------------------------------------

use crate::memory::MemoryPanel;

fn mm(m: &MemMemory) -> H<MemoryPanel> {
    host(MemoryPanel::new(Box::new(m.clone())), TALL)
}

#[test]
fn memory_shows_the_settings_and_the_figures_and_an_edit_is_kept_here_until_it_is_saved() {
    let m = MemMemory::new(true);
    let mut h = mm(&m);
    assert!(say(&mut h, "Same as the saved settings.") && say(&mut h, "RAM        8.0 GiB total"));
    key(&mut h, 'z');
    fill(&mut h, &[Some("bogus")]);
    assert!(h.app.p.modal_open() && say(&mut h, "enter auto, off, a size like 4G, or a percentage like 50%"));
    fill_again(&mut h, &[Some("50%")]);
    assert!(say(&mut h, "Changed here only. Press Preview, then Apply now and/or Save for next boots."));
    assert_eq!(m.zram(), "50%");
    assert_eq!(m.saved_zram(), "auto");
    assert!(say(&mut h, "Changed here, not applied or saved yet."));
    key(&mut h, 'p');
    assert!(say(&mut h, "Preview below. Nothing has changed yet.") && say(&mut h, "If applied:") && say(&mut h, "zram: 50%"));
    key(&mut h, 'v');
    assert_eq!(m.saved_zram(), "50%");
    assert!(audited(&m.audited(), "memory.save", "zram=50% swappiness=100 zswap=false") && say(&mut h, "Saved. These settings are used from the next boot."));
}

#[test]
fn memory_apply_asks_first_runs_in_the_background_and_reads_the_answer_on_the_heartbeat() {
    let m = MemMemory::new(true);
    let mut h = mm(&m);
    key(&mut h, 'y');
    assert!(say(&mut h, "Apply to the running system now?") && say(&mut h, "zram: auto"));
    press(&mut h, UiKey::Esc);
    assert_eq!(m.applied(), 0);
    key(&mut h, 'y');
    yes(&mut h);
    assert!(audited(&m.audited(), "memory.apply", "zram=auto") && say(&mut h, "Applying..."));
    key(&mut h, 'y');
    yes(&mut h);
    assert!(say(&mut h, "Wait until"), "a second apply is refused while the first runs");
    m.finish_apply();
    h.event(&UiEvent::Tick);
    assert!(say(&mut h, "Applied: zram set up again") && m.applied() == 1);
}

#[test]
fn memory_a_setting_a_boot_option_fixes_is_locked_and_what_the_machine_refuses_is_said() {
    let m = MemMemory::locked(true);
    let mut h = mm(&m);
    assert!(say(&mut h, "locked by boot option iyakki.swappiness"));
    key(&mut h, 'w');
    assert!(!h.app.p.modal_open() && say(&mut h, "Locked by the boot option iyakki.swappiness. Edit the boot entry to change it."));
    *m.refuse_apply.lock().unwrap() = Some("zram holds 3 GiB and only 1 GiB is free.".into());
    key(&mut h, 'y');
    assert!(!h.app.p.modal_open() && say(&mut h, "zram holds 3 GiB and only 1 GiB is free."));
    *m.refuse.lock().unwrap() = Some("disk full".into());
    key(&mut h, 'v');
    assert!(say(&mut h, "Could not save: disk full") && m.audited().is_empty());
}

#[test]
fn memory_a_person_who_is_no_administrator_and_a_window_on_another_computer_only_look() {
    let m = MemMemory::new(false);
    let mut h = mm(&m);
    key(&mut h, 'x');
    assert!(say(&mut h, "Only administrators can change this.") && audited(&m.audited(), "settings.denied", "Memory"));
    key(&mut h, 'r');
    assert!(say(&mut h, "Memory figures read again."), "reading again is for everyone who sees the page");
    let m = MemMemory::windowed(true);
    let mut h = mm(&m);
    key(&mut h, 'x');
    assert!(say(&mut h, "Memory settings can only be changed on the IYAKKI computer itself."));
    assert!(m.audited().is_empty());
    assert_eq!(MemoryPanel::new(Box::new(m)).gate(), Gate::ADMIN);
}

// ---- Radio --------------------------------------------------------------------------------------------------------------------------------

use crate::radio::RadioPanel;

fn rd(admin: bool) -> (MemRadio, H<RadioPanel>) {
    let m = MemRadio::new(admin);
    let h = host(RadioPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

#[test]
fn radio_tries_go_up_down_and_round_and_the_next_station_switch_is_saved_and_audited() {
    let (m, mut h) = rd(true);
    assert!(say(&mut h, "Reconnect tries") && say(&mut h, "2 times") && say(&mut h, "Go on to the next station") && say(&mut h, "If a live station drops, try it again"));
    key(&mut h, '+');
    assert_eq!(m.now().retries, 3);
    assert!(audited(&m.audited(), "settings.radio", "retries=3") && say(&mut h, "Saved."));
    for _ in 0..4 {
        key(&mut h, '+');
    }
    assert_eq!(m.now().retries, 5, "no more than the limit");
    key(&mut h, 'r');
    assert_eq!(m.now().retries, 0, "the cycle key goes round to none");
    key(&mut h, '-');
    assert_eq!(m.now().retries, 0);
    key(&mut h, 'a');
    assert!(!m.now().auto_switch && audited(&m.audited(), "settings.radio", "auto_switch=false"));
    tap(&mut h, "Go on to the next station");
    assert!(m.now().auto_switch);
}

#[test]
fn radio_is_read_only_for_a_user_and_a_refusal_is_shown() {
    let (m, mut h) = rd(false);
    key(&mut h, '+');
    assert!(say(&mut h, "Only administrators change these.") && m.now().retries == 2 && m.audited().is_empty());
    let (m, mut h) = rd(true);
    *m.refuse.lock().unwrap() = Some("The settings are busy; try again.".into());
    key(&mut h, '+');
    assert!(say(&mut h, "The settings are busy; try again.") && m.audited().is_empty());
    assert_eq!(RadioPanel::new(Box::new(m)).gate(), Gate::EVERYONE);
}

// ---- Five sizes ---------------------------------------------------------------------------------------------------------------------------

#[test]
fn the_long_pages_draw_inside_five_sizes_with_a_form_or_a_question_open() {
    for size in SIZES {
        let mut h = host(MemoryPanel::new(Box::new(MemMemory::new(true))), size);
        h.record();
        key(&mut h, 'z');
        assert!(big_enough(&h.record()), "{size:?}: memory form");
        let mut h = host(ComputerPanel::new(Box::new(MemComputer::new(true))), size);
        h.record();
        key(&mut h, 'r');
        assert!(big_enough(&h.record()), "{size:?}: computer question");
        let mut h = host(CrashPanel::new(Box::new(MemCrash::new(true))), size);
        assert!(big_enough(&h.record()), "{size:?}: the log page");
    }
}

#[test]
fn an_answer_to_a_change_does_not_move_the_buttons() {
    let (_m, mut h) = tm(true);
    let top = |h: &mut H<TimePanel>, name: &str| -> f32 {
        h.record().ops.iter().find_map(|o| if let iyakki_ui_sdk::list::Op::Hit(r, hit) = o { (hit.name == name).then_some(r.y) } else { None }).unwrap_or_else(|| panic!("no control named {name:?}"))
    };
    let before = top(&mut h, "12/24 hour");
    key(&mut h, 'h');
    assert!(say(&mut h, "12-hour clock with AM and PM."), "an answer is shown");
    assert_eq!(top(&mut h, "12/24 hour"), before, "the button stays where it was when the answer arrived");
}

// ---- Check-ups (F-SDK-7504) ---------------------------------------------------------------------------------------------------------------

use crate::checkups::CheckupsPanel;

#[test]
fn checkups_lists_the_last_doctor_run_of_each_computer_with_its_result_and_the_widget_evidence_run() {
    let m = MemCheckups::new();
    let mut h = host(CheckupsPanel::new(Box::new(m.clone())), TALL);
    assert!(say(&mut h, "Kitchen laptop (this computer) · 2026-11-30 08:15") && say(&mut h, "Passed"));
    assert!(say(&mut h, "Office mini · 2026-11-29 18:02") && say(&mut h, "Could not run: the dev cluster is not reachable"));
    assert!(say(&mut h, "Garage box · 2026-11-20 07:40") && say(&mut h, "Failed: the disk is 96% full"));
    assert!(say(&mut h, "2026-12-01 21:30 · 24 widgets checked"));
    m.set_evidence(Some(EvidenceRun { when: "2026-12-02 09:00".into(), checked: 1, state: CheckState::Fail("the clock widget draws no text".into()) }));
    tap(&mut h, "Read again");
    assert!(say(&mut h, "1 widget checked") && say(&mut h, "Failed: the clock widget draws no text"));
}

#[test]
fn checkups_without_a_run_says_so_and_the_summary_counts_the_computers_that_need_a_look() {
    let m = MemCheckups::empty();
    let mut h = host(CheckupsPanel::new(Box::new(m.clone())), TALL);
    assert!(say(&mut h, "The check-up has not run on any computer of this install yet.") && say(&mut h, "The widget check has not been run yet."));
    assert_eq!(h.app.p.summary().as_deref(), Some("The check-up has not run yet"));
    assert_eq!(CheckupsPanel::new(Box::new(MemCheckups::new())).summary().as_deref(), Some("Check-up: 2 of 3 computers need a look"));
    m.set_runs(vec![Run { computer: "Kitchen laptop".into(), this: true, when: "2026-11-30 08:15".into(), state: CheckState::Pass }]);
    assert_eq!(CheckupsPanel::new(Box::new(m)).summary().as_deref(), Some("Check-up passed on 1 computer"));
    assert!(!CheckupsPanel::new(Box::new(NoCheckups)).gate().admin_only);
}

// ---- Overview -----------------------------------------------------------------------------------------------------------------------------

use crate::overview::OverviewPanel;

fn ov(admin: bool) -> (MemOverview, H<OverviewPanel>) {
    let m = MemOverview::new(admin);
    let h = host(OverviewPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

#[test]
fn overview_says_everything_looks_fine_when_nothing_needs_attention_and_offers_the_usual_places() {
    let (_m, mut h) = ov(true);
    assert!(say(&mut h, "Everything looks fine.") && say(&mut h, "Common things"));
    for (label, _) in crate::overview::COMMON {
        assert!(action_of(&h.record(), label).is_some(), "{label} is a button");
    }
    assert_eq!(h.app.p.summary().as_deref(), Some("Everything looks fine."));
}

#[test]
fn overview_lists_what_needs_attention_each_with_a_button_that_asks_the_host_for_the_page_that_fixes_it() {
    let (m, mut h) = ov(true);
    m.set_attention(&[("firewall", "The firewall is open", "Nothing coming in is blocked."), ("time", "The clock looks wrong", "Ask the time server now.")]);
    assert!(say(&mut h, "Needs attention (2)") && say(&mut h, "The firewall is open") && say(&mut h, "Ask the time server now."));
    assert_eq!(h.app.p.take_open(), None, "nothing is asked before a tap");
    tap(&mut h, "Fix it (The clock looks wrong)");
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("time".into())));
    assert_eq!(h.app.p.take_open(), None, "asked once");
    // the keys: Down chooses the second line, Enter fixes the chosen line
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("time".into())));
    press(&mut h, UiKey::Up);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("firewall".into())));
    let s = h.app.p.summary().unwrap();
    assert!(s.starts_with("2 need attention:") && s.contains("The firewall is open") && s.contains("The clock looks wrong"), "{s}");
}

#[test]
fn overview_the_common_buttons_open_their_pages_and_share_diagnostics_opens_the_doctor_app_when_the_account_may() {
    let (m, mut h) = ov(false);
    tap(&mut h, "Bigger text");
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("display".into())));
    tap(&mut h, "Firewall");
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("firewall".into())));
    tap(&mut h, "Share diagnostics");
    assert_eq!(h.app.p.take_open(), Some(Open::App("doctor".into(), "share".into())));
    assert!(audited(&m.audited(), "settings.overview.diagnostics", ""));
    m.allow_doctor(false);
    assert!(action_of(&h.record(), "Share diagnostics").is_none(), "an account that may not open DOCTOR has no button");
    key(&mut h, 's');
    assert_eq!(h.app.p.take_open(), None);
}

#[test]
fn overview_draws_inside_the_pane_at_every_size_with_a_long_list() {
    draw_at_all_sizes(&|| {
        let m = MemOverview::new(true);
        m.set_attention(&[("firewall", "The firewall is open", "Nothing coming in from the network is blocked. Choose Standard."), ("models", "No AI model is chosen", "The assistant needs one to answer."), ("updates", "A system update did not finish", "Open System update to see what happened and what to do.")]);
        OverviewPanel::new(Box::new(m))
    });
}

// ---- Panel tools (F-SDK-2900): `run_tool` on the panel trait ------------------------------------------------------------------------------

#[test]
fn radio_tool_status_says_the_two_choices_and_set_changes_them_through_the_same_checks_as_the_keys() {
    let (m, mut h) = rd(true);
    let said = h.app.p.run_tool("radio_settings_status", "{}").unwrap();
    assert!(said.contains("2 time") && said.contains("next station"), "{said}");
    let said = h.app.p.run_tool("radio_settings_set", r#"{"retries":4,"auto_switch":false}"#).unwrap();
    assert!(said.contains("Saved"), "{said}");
    assert_eq!((m.now().retries, m.now().auto_switch), (4, false));
    assert!(audited(&m.audited(), "settings.radio", "retries=4") && audited(&m.audited(), "settings.radio", "auto_switch=false"));
    assert!(h.app.p.run_tool("radio_settings_set", r#"{"retries":9}"#).is_err(), "above the limit is refused and nothing changes");
    assert_eq!(m.now().retries, 4);
    assert!(h.app.p.run_tool("radio_settings_set", "{}").is_err(), "a call that names nothing to change is refused");
    let (m, mut h) = rd(false);
    assert!(h.app.p.run_tool("radio_settings_set", r#"{"retries":1}"#).unwrap_err().contains("administrators"));
    assert!(m.now().retries == 2 && m.audited().is_empty());
    assert!(h.app.p.run_tool("nope", "{}").is_err());
}

#[test]
fn battery_tool_status_says_the_switches_and_set_keeps_the_shutdown_switch_for_administrators() {
    let (m, mut h) = bt(false);
    let said = h.app.p.run_tool("battery_settings_status", "{}").unwrap();
    assert!(said.contains("83%") && said.contains("warnings on"), "{said}");
    h.app.p.run_tool("battery_settings_set", r#"{"show_percent":false}"#).unwrap();
    assert!(!m.now().show_percent && audited(&m.audited(), "settings.battery", "hide_percent=true"));
    assert!(h.app.p.run_tool("battery_settings_set", r#"{"shutdown":false}"#).unwrap_err().contains("administrators"));
    assert!(m.now().shutdown && audited(&m.audited(), "settings.denied", "Battery"));
    let (m, mut h) = bt(true);
    h.app.p.run_tool("battery_settings_set", r#"{"shutdown":false,"warnings":false}"#).unwrap();
    assert!(!m.now().shutdown && !m.now().warnings);
    // asking for the state it already has changes and audits nothing
    let n = m.audited().len();
    h.app.p.run_tool("battery_settings_set", r#"{"shutdown":false}"#).unwrap();
    assert_eq!(m.audited().len(), n);
}

#[test]
fn session_log_tool_status_never_gives_the_log_text_and_copy_is_for_administrators() {
    let m = MemCrash::new(true);
    let mut h = cr(&m);
    let said = h.app.p.run_tool("last_session_status", "{}").unwrap();
    assert!(said.contains("2026-11-26 09:12") && said.contains("usb 1-2: reset") && !said.contains("kernel line 39"), "{said}");
    assert!(h.app.p.run_tool("last_session_log_copy", "{}").unwrap().contains("Copied"));
    assert_eq!(m.copies(), vec![0]);
    assert!(audited(&m.audited(), "system.unclean-shutdown.copy", "the kept kernel log kmsg-crash-1.log was copied to a file in the home folder"));
    let m = MemCrash::clean(true);
    let mut h = cr(&m);
    assert!(h.app.p.run_tool("last_session_status", "{}").unwrap().contains("No session ended unexpectedly"));
    let m = MemCrash::new(false);
    let mut h = cr(&m);
    assert!(h.app.p.run_tool("last_session_log_copy", "{}").is_err() && m.copies().is_empty());
}

// ---- Panel tools, second batch (F-SDK-2900): Startup, Time and Power run their tools; written before the code, run red first ----------------

#[test]
fn startup_tool_lists_every_service_with_its_word_and_changes_nothing() {
    let m = MemStartup::new(true);
    let mut h = su(&m);
    assert!(h.app.p.runs_tools(), "the host may offer this page's tool");
    let said = h.app.p.run_tool("startup_status", "{}").unwrap();
    assert!(said.contains("Network: ready") && said.contains("Models: failed") && said.contains("the model folder is missing") && said.contains("Firewall: stopped"), "{said}");
    assert!(m.audited().is_empty() && m.log().is_empty(), "a status call changes and audits nothing");
    assert!(h.app.p.run_tool("startup_retry", "{}").is_err(), "a name the page does not have is refused");
}

#[test]
fn time_tools_say_the_state_and_change_it_through_the_same_checks_as_the_keys() {
    let (m, mut h) = tm(true);
    assert!(h.app.p.runs_tools());
    let said = h.app.p.run_tool("time_status", "{}").unwrap();
    assert!(said.contains("Europe/Berlin") && said.contains("Network time"), "{said}");
    // a zone by part of its name that fits many is asked again, never guessed
    let e = h.app.p.run_tool("time_set", r#"{"zone":"europe"}"#).unwrap_err();
    assert!(e.contains("Which one?"), "{e}");
    h.app.p.run_tool("time_set", r#"{"zone":"europe/paris"}"#).unwrap();
    assert!(audited(&m.audited(), "settings.time", "zone=Europe/Paris"));
    h.app.p.run_tool("time_set", r#"{"no_ntp":true,"ntp_server":"ntp.example.org"}"#).unwrap();
    assert!(audited(&m.audited(), "settings.time", "ntp=off") && audited(&m.audited(), "settings.time", "ntp server"));
    assert!(h.app.p.run_tool("time_set", r#"{"ntp_server":"bad host!"}"#).is_err(), "a server that is not a host name is refused");
    assert!(h.app.p.run_tool("time_set", "{}").is_err(), "a call that names nothing to change is refused");
}

#[test]
fn time_tools_keep_the_machine_for_administrators_and_the_clock_face_for_everyone() {
    let (m, mut h) = tm(false);
    let e = h.app.p.run_tool("time_set", r#"{"zone":"europe/paris"}"#).unwrap_err();
    assert!(e.contains("administrators"), "{e}");
    assert!(audited(&m.audited(), "settings.denied", "Time"), "the refusal is audited");
    h.app.p.run_tool("clock_face_set", r#"{"hour12":true,"seconds":true}"#).unwrap();
    assert_eq!(m.clock_face(), (true, true), "the person's own clock face changed");
    assert!(!m.audited().iter().any(|(a, _)| a == "settings.time"), "the own clock face is not a machine change");
    assert!(h.app.p.run_tool("clock_face_set", "{}").is_err(), "a call that names nothing is refused");
}

#[test]
fn power_tools_say_the_state_and_change_profile_and_fan_for_administrators_only() {
    let m = MemPower::new(true);
    let mut h = pw(&m);
    assert!(h.app.p.runs_tools());
    let said = h.app.p.run_tool("power_settings_status", "{}").unwrap();
    assert!(said.contains("Balanced") && said.contains("cannot hibernate"), "{said}");
    h.app.p.run_tool("power_settings_set", r#"{"profile":"performance"}"#).unwrap();
    assert_eq!(m.profile(), 0);
    assert!(audited(&m.audited(), "settings.power", "profile=Performance"));
    assert!(h.app.p.run_tool("power_settings_set", r#"{"profile":"turbo"}"#).is_err(), "an unknown profile is refused and nothing changes");
    assert_eq!(m.profile(), 0);
    let said = h.app.p.run_tool("fan_control_status", "{}").unwrap();
    assert!(said.contains("firmware"), "{said}");
    h.app.p.run_tool("fan_control_set", r#"{"on":true}"#).unwrap();
    assert!(audited(&m.audited(), "settings.fan", "on"));
    // asking for the state it already has changes and audits nothing more
    let n = m.audited().len();
    h.app.p.run_tool("fan_control_set", r#"{"on":true}"#).unwrap();
    assert_eq!(m.audited().len(), n);
    let m = MemPower::new(false);
    let mut h = pw(&m);
    assert!(h.app.p.run_tool("power_settings_set", r#"{"profile":"performance"}"#).unwrap_err().contains("administrators"));
    assert!(m.profile() == 1 && audited(&m.audited(), "settings.denied", "Power"));
}

// ---- Panel tools, fourth batch (F-SDK-2900, lane W4-W2, test first 2026-12-02) ---------------------------------------------------------------

#[test]
fn checkups_tool_says_every_last_run_and_the_evidence_run_and_changes_nothing() {
    let mut h = host(crate::checkups::CheckupsPanel::new(Box::new(MemCheckups::new())), TALL);
    assert!(h.app.p.runs_tools());
    let said = h.app.p.run_tool("checkups_status", "{}").unwrap();
    assert!(said.contains("Kitchen laptop (this computer)") && said.contains("Passed"), "{said}");
    assert!(said.contains("Could not run: the dev cluster is not reachable") && said.contains("Failed: the disk is 96% full"), "{said}");
    assert!(said.contains("24 widgets") && said.contains("2026-12-01 21:30"), "{said}");
    let mut h = host(crate::checkups::CheckupsPanel::new(Box::new(MemCheckups::empty())), TALL);
    let said = h.app.p.run_tool("checkups_status", "{}").unwrap();
    assert!(said.contains("has not run") && said.contains("widget check has not been run"), "{said}");
    assert!(h.app.p.run_tool("nope", "{}").is_err());
}

#[test]
fn overview_tool_lists_what_needs_attention_with_the_page_that_fixes_each() {
    let (m, mut h) = ov(false);
    m.set_attention(&[("firewall", "Firewall is open", "No rule blocks anything."), ("models", "No AI model", "Chat cannot answer.")]);
    assert!(h.app.p.runs_tools());
    let said = h.app.p.run_tool("settings_attention_status", "{}").unwrap();
    assert!(said.contains("2 things") && said.contains("Firewall is open") && said.contains("page firewall") && said.contains("No AI model") && said.contains("page models"), "{said}");
    m.set_attention(&[]);
    let said = h.app.p.run_tool("settings_attention_status", "{}").unwrap();
    assert!(said.contains("Nothing needs attention"), "{said}");
    assert!(m.audited().is_empty(), "reading is not audited");
}

#[test]
fn memory_tools_say_the_settings_and_set_the_edits_here_only_for_administrators_who_may_write() {
    let m = MemMemory::new(true);
    let mut h = mm(&m);
    assert!(h.app.p.runs_tools());
    let said = h.app.p.run_tool("memory_settings_status", "{}").unwrap();
    assert!(said.contains("Compressed memory: auto") && said.contains("Swappiness: 100") && said.contains("zswap: off") && said.contains("8.0 GiB total"), "{said}");
    let said = h.app.p.run_tool("memory_settings_set", r#"{"zram":"50%","swappiness":60,"zswap":true}"#).unwrap();
    assert!(said.contains("not applied") || said.contains("here only"), "{said}");
    assert_eq!(m.zram(), "50%");
    let said = h.app.p.run_tool("memory_settings_status", "{}").unwrap();
    assert!(said.contains("Swappiness: 60") && said.contains("zswap: on") && said.contains("not applied or saved"), "{said}");
    assert_eq!(m.saved_zram(), "auto", "the tool never saves: that is the page's own Save, with its own audit line");
    assert!(h.app.p.run_tool("memory_settings_set", r#"{"zram":"bogus"}"#).is_err(), "a value the page would refuse is refused");
    assert_eq!(m.zram(), "50%");
    assert!(h.app.p.run_tool("memory_settings_set", "{}").is_err(), "a call that names nothing is refused");
    // asking for the state zswap already has flips nothing
    h.app.p.run_tool("memory_settings_set", r#"{"zswap":true}"#).unwrap();
    assert!(h.app.p.run_tool("memory_settings_status", "{}").unwrap().contains("zswap: on"));
    // the switches whose state this page does not read back are left to the core's own tools, in words
    for t in ["compressed_memory_set", "boot_speed_set"] {
        assert!(h.app.p.run_tool(t, r#"{"on":true}"#).unwrap_err().contains("core"), "{t}");
    }
    let m = MemMemory::new(false);
    let mut h = mm(&m);
    assert!(h.app.p.run_tool("memory_settings_set", r#"{"zram":"off"}"#).unwrap_err().contains("administrators"));
    assert!(m.zram() == "auto" && audited(&m.audited(), "settings.denied", "Memory"));
    let m = MemMemory::windowed(true);
    let mut h = mm(&m);
    assert!(h.app.p.run_tool("memory_settings_set", r#"{"zram":"off"}"#).unwrap_err().contains("can only be changed on the IYAKKI computer itself"));
}

#[test]
fn computer_tools_say_who_this_is_and_set_a_kind_per_computer_or_shared_and_leave_the_questions_to_the_page() {
    let m = MemComputer::new(true);
    let mut h = cp(&m);
    assert!(h.app.p.runs_tools());
    let said = h.app.p.run_tool("this_computer_status", "{}").unwrap();
    assert!(said.contains("Kitchen laptop") && said.contains("Sound: per computer") && said.contains("Office mini"), "{said}");
    let said = h.app.p.run_tool("startup_disk_status", "{}").unwrap();
    assert!(said.contains("IYAKKI is second in the firmware's boot order."), "{said}");
    h.app.p.run_tool("this_computer_set_sharing", r#"{"kind":"sound","shared":true}"#).unwrap();
    assert_eq!(m.calls(), vec!["sharing sound=true".to_string()]);
    assert!(audited(&m.audited(), "settings.computer.sharing", "sound=true"));
    // the state it already has changes nothing
    h.app.p.run_tool("this_computer_set_sharing", r#"{"kind":"sound","shared":true}"#).unwrap();
    assert_eq!(m.calls().len(), 1);
    assert!(h.app.p.run_tool("this_computer_set_sharing", r#"{"kind":"nope","shared":true}"#).is_err());
    // copy, reset, forget and the boot-menu changes ask on the page (a list of computers or a question): the tool does not run them
    for (t, a) in [("this_computer_reset", "{}"), ("this_computer_copy_from", r#"{"id":"x"}"#), ("startup_disk_register", "{}"), ("startup_disk_set", r#"{"action":"first"}"#)] {
        assert!(h.app.p.run_tool(t, a).unwrap_err().contains("page"), "{t}");
    }
    assert_eq!(m.calls().len(), 1, "nothing was run");
    let m = MemComputer::new(false);
    let mut h = cp(&m);
    assert!(h.app.p.run_tool("this_computer_set_sharing", r#"{"kind":"sound","shared":true}"#).unwrap_err().contains("administrators"));
    assert!(m.calls().is_empty() && audited(&m.audited(), "settings.denied", "This computer"));
}

// F-SDK-7502, test-phase 2026-12-04 (lane test-sdk3): a firmware that shows no boot order, a question that is turned down, and the status tool's words.
#[test]
fn computer_with_no_boot_order_to_show_makes_iyakki_first_and_says_no_before_and_now_line() {
    let m = MemComputer::without_order(true);
    let mut h = cp(&m);
    key(&mut h, 'b');
    yes(&mut h);
    assert_eq!(m.calls(), vec!["startup First".to_string()], "the change itself still runs");
    assert!(audited(&m.audited(), "settings.computer", "startup disk: first"));
    assert!(!say(&mut h, "Before:") && !say(&mut h, "Now: "), "no order known, so no order line is invented");
    let said = h.app.p.run_tool("startup_disk_status", "{}").unwrap();
    assert!(!said.contains("Boot order:") && said.contains("Restart into IYAKKI is off"), "{said}");
}

#[test]
fn computer_turning_down_the_start_first_question_changes_nothing_and_leaves_no_order_line() {
    let m = MemComputer::new(true);
    let mut h = cp(&m);
    key(&mut h, 'b');
    assert!(say(&mut h, "Make IYAKKI start first on this computer?"));
    press(&mut h, UiKey::Esc);
    assert!(!h.app.p.modal_open(), "the question is closed");
    assert!(m.calls().is_empty() && m.audited().is_empty(), "nothing ran and nothing was audited");
    assert!(!say(&mut h, "Before:"), "no order line after a refused question");
}

#[test]
fn computer_the_status_tool_names_the_order_and_the_restart_switch_and_the_order_words_follow_a_revert() {
    let m = MemComputer::new(true);
    let mut h = cp(&m);
    let said = h.app.p.run_tool("startup_disk_status", "{}").unwrap();
    assert!(said.contains("Boot order: Windows, then IYAKKI, then Ubuntu.") && said.contains("Restart into IYAKKI is off"), "{said}");
    key(&mut h, 'b');
    yes(&mut h);
    let said = h.app.p.run_tool("startup_disk_status", "{}").unwrap();
    assert!(said.contains("Boot order: IYAKKI, then Windows, then Ubuntu."), "{said}");
    key(&mut h, 'w');
    yes(&mut h);
    assert!(h.app.p.run_tool("startup_disk_status", "{}").unwrap().contains("Restart into IYAKKI is on"));
}

// ---- UX audit item 17, lane set-b, test first 2026-12-06: the check-up page says "check-up", not DOCTOR, and "widget check", not "widget evidence"

#[test]
fn checkups_speak_plain_words_not_doctor_and_widget_evidence() {
    let m = MemCheckups::empty();
    let mut h = host(CheckupsPanel::new(Box::new(m.clone())), TALL);
    let l = h.record();
    assert!(has_text(&l, "Last check-up") && has_text(&l, "The check-up has not run on any computer of this install yet.") && has_text(&l, "The widget check has not been run yet."), "{:?}", l.texts());
    assert!(!has_text(&l, "DOCTOR") && !has_text(&l, "evidence"), "{:?}", l.texts());
    assert_eq!(h.app.p.summary().as_deref(), Some("The check-up has not run yet"));
    assert_eq!(CheckupsPanel::new(Box::new(MemCheckups::new())).summary().as_deref(), Some("Check-up: 2 of 3 computers need a look"));
}
