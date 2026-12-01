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
fn time_zone_is_chosen_by_name_or_part_of_it_and_a_wrong_name_keeps_the_form_with_a_reason() {
    let (m, mut h) = tm(true);
    key(&mut h, 'z');
    fill(&mut h, &[Some("nowhere")]);
    assert!(h.app.p.modal_open() && say(&mut h, "No time zone has that name"));
    fill_again(&mut h, &[Some("europe")]);
    assert!(say(&mut h, "Which one? Europe/Berlin, Europe/London, Europe/Paris"));
    fill_again(&mut h, &[Some("europe/paris")]);
    assert!(!h.app.p.modal_open());
    assert_eq!(m.zone(), "Europe/Paris");
    assert!(audited(&m.audited(), "settings.time", "zone=Europe/Paris"));
    assert!(say(&mut h, "Time zone: Europe/Paris (fixed)."));
}

#[test]
fn time_automatic_zone_detects_now_only_when_it_is_on_and_each_step_is_audited() {
    let (m, mut h) = tm(true);
    key(&mut h, 'd');
    assert!(say(&mut h, "Switch on Detect automatically first"));
    assert_eq!(m.detects(), 0);
    key(&mut h, 'a');
    assert_eq!(m.detects(), 1, "switching it on looks the zone up");
    assert!(audited(&m.audited(), "settings.time", "zone=auto") && audited(&m.audited(), "settings.time.detect", ""));
    assert!(say(&mut h, "Time zone detected: Europe/Paris"));
    key(&mut h, 'd');
    assert_eq!(m.detects(), 2);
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
    assert!(say(&mut h, "follows the clock and time zone of the computer it runs on"));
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
    tap(&mut h, "Shut down at the critical level. At 3% on battery the computer counts down 30 seconds and shuts down cleanly. Plugging in cancels it.");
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
    assert!(audited(&m.audited(), "settings.power", "sleep_after_min=15") && say(&mut h, "Sleep when idle: after 15 minutes"));
    key(&mut h, 'l');
    assert!(audited(&m.audited(), "settings.power", "lid=sleep"));
    key(&mut h, 'p');
    assert!(audited(&m.audited(), "settings.power", "button=sleep"));
    key(&mut h, 'w');
    assert!(audited(&m.audited(), "settings.power", "sleep_when_busy=true"));
    key(&mut h, 'f');
    assert!(audited(&m.audited(), "settings.fan", "on") && say(&mut h, "Fan control: IYAKKI runs the fans"));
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
    assert!(!names(&h.record()).iter().any(|n| n.starts_with("Try real sleep")));
    let m = MemPower::t2(true);
    let mut h = pw(&m);
    assert!(say(&mut h, "Try real sleep on this Mac (experimental)"));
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
    assert!(say(&mut h, "Kitchen laptop") && say(&mut h, "Started 3 times on it") && say(&mut h, "Office mini · last seen 2026-05-28"));
    assert_eq!(date(0), "unknown");
    assert_eq!(date(86_400 * 365), "1971-01-01");
    assert!(say(&mut h, "Sound: per computer") && say(&mut h, "IYAKKI is second in the firmware's boot order."));
}

#[test]
fn computer_a_kind_is_switched_between_per_computer_and_shared_and_audited() {
    let m = MemComputer::new(true);
    let mut h = cp(&m);
    key(&mut h, 's');
    assert_eq!(m.calls(), vec!["sharing sound=true".to_string()]);
    assert!(audited(&m.audited(), "settings.computer.sharing", "sound=true"));
    assert!(say(&mut h, "Sound: shared by all"));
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
    assert!(say(&mut h, "Network: ready") && say(&mut h, "Models: failed. the model folder is missing") && say(&mut h, "Cluster: starting · 7 s. pulling images") && say(&mut h, "Firewall: stopped"));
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
    tap(&mut h, "Firewall: stopped. stopped (by choice or because nothing needs it)");
    assert_eq!(h.app.p.selected(), 3, "a tap chooses the row");
}

#[test]
fn startup_a_person_who_is_no_administrator_cannot_retry_and_does_not_see_the_reason() {
    let m = MemStartup::new(false);
    let mut h = su(&m);
    press(&mut h, UiKey::Down);
    key(&mut h, 'e');
    assert!(m.log().is_empty() && say(&mut h, "Only an administrator can do that."));
    assert!(say(&mut h, "Models: failed. did not start") && !say(&mut h, "model folder is missing"));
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
    assert!(say(&mut h, "This window shows the memory of the computer it runs on and changes nothing there."));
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
    assert!(say(&mut h, "Reconnect tries: 2") && say(&mut h, "Go on to the next station"));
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
    tap(&mut h, "Go on to the next station. When the tries fail, switch to the next station of your list (it wraps at the end and stops after one full pass, saying so). Off: the radio stops and tells you.");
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
    tap(&mut h, "Fix it: The clock looks wrong");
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
