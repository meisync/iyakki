//! The Developer mode panel on the in-memory port: every change saves and is audited under the old action name, a person who is not an administrator is
//! refused before the port is asked, a refusal of the port is shown in words, a standing grant is switched off only after a question, and the page draws
//! at five sizes. The panel is driven through the real `Host` (recorded frames, the actions of the controls the frame holds).

use std::path::Path;

use super::kit_tests::*;
use crate::developer::{DeveloperPanel, HOURS};
use crate::ports::*;
use iyakki_settings_panel::{Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};

type H = iyakki_ui_sdk::host::Host<PanelApp<DeveloperPanel>>;

fn dev() -> (MemDeveloper, H) {
    let m = MemDeveloper::new();
    let h = host(DeveloperPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

/// Developer mode on, with a computer called laptop that holds these scopes.
fn on_with_laptop(scopes: &[&str]) -> (MemDeveloper, H) {
    let m = MemDeveloper::new();
    m.edit(|s| {
        s.on = true;
        s.status_text = "on (port 7700)".into();
        s.relay_summary = String::new();
    });
    m.pair("laptop", scopes);
    let h = host(DeveloperPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn audit(m: &MemDeveloper) -> Vec<(String, String)> {
    m.audit_lines()
}

fn line(a: &str, d: &str) -> (String, String) {
    (a.to_string(), d.to_string())
}

/// Answer the open question with its confirming button (the keyboard starts on Cancel).
fn confirm(h: &mut H) {
    press(h, UiKey::Right);
    press(h, UiKey::Enter);
}

#[test]
fn the_panel_is_for_administrators_keeps_its_port_name_and_offers_a_chat_tool_that_asks_for_every_change() {
    let p = DeveloperPanel::new(Box::new(MemDeveloper::new()));
    assert_eq!((p.id(), p.title().as_str(), p.port(), p.area(), p.group()), ("developer", "Developer mode", "DeveloperPort", "developer", "Developer"));
    assert!(p.gate().admin_only);
    assert!(p.summary().unwrap().contains("off"));
    let tools = p.tool_specs();
    let ask = |n: &str| tools.iter().find(|t| t.name == n).unwrap_or_else(|| panic!("no tool {n}")).ask;
    for n in ["devmode_api_scope_set", "core_contract_switch", "core_contract_scope_set", "relay_switch", "ui_socket_set", "wasm_tiles_set", "session_resume_set"] {
        assert!(ask(n), "{n} changes something, so the person is asked");
    }
    for n in ["devmode_api_scopes", "core_contract_status", "relay_status", "ui_socket_status", "wasm_tiles_status", "session_resume_status"] {
        assert!(!ask(n), "{n} only reads");
    }
}

#[test]
fn switching_on_and_off_saves_audits_and_says_what_happened() {
    let (m, mut h) = dev();
    tap(&mut h, "Switch on");
    assert_eq!(m.calls(), vec![DevAction::Enable { hours: 4 }]);
    assert_eq!(audit(&m), vec![line("devmode.on", "after 4 h")]);
    assert!(m.state().on && h.app.p.status().unwrap().0);
    assert!(has_text(&h.record(), "Developer mode: on"));
    tap(&mut h, "Switch off");
    assert_eq!(m.calls().last(), Some(&DevAction::Disable));
    assert_eq!(audit(&m).last(), Some(&line("devmode.off", "switched off in Settings")));
    assert!(has_text(&h.record(), "Off: nothing listens"));
}

#[test]
fn the_switch_off_time_cycles_and_applies_to_a_running_session_at_once() {
    let (m, mut h) = dev();
    assert_eq!(h.app.p.hours(), 4);
    key(&mut h, 'h');
    assert_eq!(h.app.p.hours(), HOURS[1]);
    assert!(h.app.p.status().unwrap().1.contains("after 1 h") && m.calls().is_empty(), "off: only said, nothing asked of the port");
    key(&mut h, 'e');
    assert_eq!(m.calls(), vec![DevAction::Enable { hours: 1 }]);
    key(&mut h, 'h');
    assert_eq!(m.calls().last(), Some(&DevAction::Enable { hours: 8 }), "on: the new time starts now");
    assert_eq!(audit(&m).last(), Some(&line("devmode.on", "after 8 h")));
    key(&mut h, 't');
    assert_eq!(m.calls().last(), Some(&DevAction::Extend { hours: 4 }));
    assert_eq!(audit(&m).last(), Some(&line("devmode.extend", "4 h")));
}

#[test]
fn switching_off_while_grants_stand_asks_first_and_cancel_changes_nothing() {
    let (m, mut h) = on_with_laptop(&["power"]);
    m.edit(|s| s.computers[0].restart = Some(RestartGrant { persist: false, text: "until developer mode is switched off".into() }));
    h.app.p.refresh();
    let before = m.calls().len();
    key(&mut h, 'e');
    assert!(h.app.p.modal_open() && m.calls().len() == before, "a question, no change yet");
    assert!(has_text(&h.record(), "grants"));
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay, "Esc closes the question, it does not leave the page");
    assert!(!h.app.p.modal_open() && m.calls().len() == before && m.state().on);
    key(&mut h, 'e');
    confirm(&mut h);
    assert_eq!(m.calls().last(), Some(&DevAction::Disable));
    assert_eq!(audit(&m).last(), Some(&line("devmode.off", "switched off in Settings")));
    assert!(!m.state().on && m.state().computers[0].restart.is_none(), "the grants end with developer mode");
}

#[test]
fn pairing_shows_a_code_copies_it_cancels_it_and_a_scope_line_changes_what_the_new_computer_gets() {
    let (m, mut h) = dev();
    tap(&mut h, "Switch on");
    tap(&mut h, "Pair a computer");
    assert_eq!(m.calls().last(), Some(&DevAction::StartPairing));
    assert_eq!(audit(&m).last(), Some(&line("devmode.pair.open", "pairing code shown")));
    let l = h.record();
    assert!(has_text(&l, "123456") && has_text(&l, "AB:CD:EF:01:23:45") && has_text(&l, "iyakki dev pair"));
    tap(&mut h, "Copy code");
    assert_eq!(m.copied(), vec!["123456".to_string()]);
    assert!(h.app.p.status().unwrap().1.contains("copied"));
    tap(&mut h, "[x] debug  look at the screen and logs");
    assert_eq!(m.calls().last(), Some(&DevAction::SetPairingScope { scope: "debug".into(), on: false }));
    assert!(m.state().pairing.unwrap().scopes.is_empty());
    tap(&mut h, "Cancel code");
    assert_eq!(m.calls().last(), Some(&DevAction::CancelPairing));
    assert!(m.state().pairing.is_none());
    key(&mut h, 'C');
    assert!(!h.app.p.status().unwrap().0, "no code is showing, so nothing is copied");
    assert_eq!(m.copied().len(), 1);
    assert_eq!(audit(&m).len(), 2, "switch on and the code shown; cancelling and the scope line are not audited (as before)");
}

#[test]
fn a_person_who_is_not_an_administrator_is_refused_before_the_port_is_asked() {
    let (m, mut h) = on_with_laptop(&["power"]);
    h.record();
    m.set_admin(false);
    let l = h.record();
    assert!(has_text(&l, "Only an administrator can change developer mode"));
    for c in ['e', 'h', 'p', 'c', 't', 'G'] {
        key(&mut h, c);
    }
    tap(&mut h, "Switch off");
    tap(&mut h, "WASM tiles (experimental)");
    tap(&mut h, "[ ] debug  look at the screen and logs");
    tap(&mut h, "Disconnect");
    assert!(m.calls().is_empty(), "the port was never asked: {:?}", m.calls());
    assert!(audit(&m).is_empty());
    assert!(!h.app.p.status().unwrap().0 && h.app.p.status().unwrap().1.contains("administrator"));
    assert!(m.state().on && !m.state().wasm_tiles, "nothing changed");
}

#[test]
fn a_refusal_of_the_port_is_shown_as_it_is_and_nothing_is_audited() {
    let (m, mut h) = dev();
    m.refuse_with(Some("The policy of this account does not allow developer mode."));
    tap(&mut h, "Switch on");
    assert_eq!(h.app.p.status(), Some(&(false, "The policy of this account does not allow developer mode.".to_string())));
    assert!(audit(&m).is_empty() && !m.state().on);
    assert!(has_text(&h.record(), "does not allow developer mode"));
    m.refuse_with(None);
    tap(&mut h, "Switch on");
    assert!(h.app.p.status().unwrap().0 && m.state().on, "the next try works and the old refusal is gone");
}

#[test]
fn a_scope_line_grants_and_takes_back_one_scope_of_the_chosen_computer_and_is_audited() {
    let (m, mut h) = on_with_laptop(&["debug"]);
    tap(&mut h, "[ ] files  read and write files");
    assert_eq!(m.calls().last(), Some(&DevAction::SetScope { computer: "laptop".into(), scope: "files".into(), on: true }));
    assert_eq!(audit(&m).last(), Some(&line("devmode.scope.grant", "laptop files")));
    assert!(m.state().computers[0].scopes.contains(&"files".to_string()));
    tap(&mut h, "[x] files  read and write files");
    assert_eq!(audit(&m).last(), Some(&line("devmode.scope.revoke", "laptop files")));
    tap(&mut h, "Grant all diagnostic scopes");
    assert_eq!(m.calls().last(), Some(&DevAction::GrantDiagnostic("laptop".into())));
    assert_eq!(audit(&m).last(), Some(&line("devmode.scope.grant", "laptop diagnostic scopes")));
    let held = m.state().computers[0].scopes.clone();
    assert!(["debug", "files", "shell"].iter().all(|s| held.contains(&s.to_string())) && !held.contains(&"power".to_string()), "never the power scope: {held:?}");
}

#[test]
fn the_web_service_scope_goes_from_nothing_to_reading_to_all_to_nothing_and_each_step_is_audited() {
    let (m, mut h) = on_with_laptop(&["debug"]);
    tap(&mut h, "[  ] api:flows  flows");
    assert_eq!(m.calls().last(), Some(&DevAction::SetApiScope { computer: "laptop".into(), scope: "api:flows:read".into(), on: true }));
    tap(&mut h, "[r ] api:flows  flows");
    assert_eq!(m.calls().last(), Some(&DevAction::SetApiScope { computer: "laptop".into(), scope: "api:flows".into(), on: true }));
    tap(&mut h, "[x ] api:flows  flows");
    assert_eq!(m.calls().last(), Some(&DevAction::SetApiScope { computer: "laptop".into(), scope: "api:flows".into(), on: false }));
    let lines = audit(&m);
    assert_eq!(lines.len(), 3);
    assert!(lines.iter().all(|(a, _)| a == "devmode.api.set"));
    assert_eq!(lines[0].1, "laptop api:flows:read");
    assert!(!has_text(&h.record(), "api:admin"), "the admin family is never offered");
}

#[test]
fn a_core_contract_scope_is_granted_and_taken_back_and_audited_as_a_developer_setting() {
    let (m, mut h) = on_with_laptop(&["debug"]);
    tap(&mut h, "[ ] settings:read");
    assert_eq!(audit(&m).last(), Some(&line("settings.developer", "core scope settings:read granted for laptop")));
    tap(&mut h, "[x] settings:read");
    assert_eq!(audit(&m).last(), Some(&line("settings.developer", "core scope settings:read taken back for laptop")));
    assert_eq!(m.state().computers[0].core.len(), 0);
}

#[test]
fn a_request_to_run_commands_is_answered_by_buttons_and_a_root_request_cannot_be_approved_for_good() {
    let (m, mut h) = on_with_laptop(&["shell"]);
    m.edit(|s| s.pending = vec![ShellRequest { computer: "laptop".into(), account: "admin".into(), as_root: false, why: "install a tile".into() }]);
    h.app.p.refresh();
    let l = h.record();
    assert!(has_text(&l, "laptop asks to RUN COMMANDS on this device as admin") && has_text(&l, "install a tile"));
    for name in ["10 minutes", "4 hours", "8 hours", "12 hours", "One session", "Yes, and stop asking for 8 h", "Refuse"] {
        assert!(action_of(&l, name).is_some(), "{name}");
    }
    tap(&mut h, "4 hours");
    assert_eq!(m.calls().last(), Some(&DevAction::ShellApprove { computer: "laptop".into(), minutes: 240 }));
    assert_eq!(audit(&m).last().unwrap().0, "devmode.shell");
    assert!(m.state().pending.is_empty());
    m.edit(|s| s.pending = vec![ShellRequest { computer: "laptop".into(), account: "root".into(), as_root: true, why: String::new() }]);
    h.app.p.refresh();
    let l = h.record();
    assert!(has_text(&l, "(as root)") && action_of(&l, "Yes, and stop asking for 8 h").is_none(), "a request to run as root is asked every time");
    tap(&mut h, "Refuse");
    assert_eq!(m.calls().last(), Some(&DevAction::ShellDeny("laptop".into())));
    m.edit(|s| s.auto_shell = vec!["laptop runs commands without asking until tomorrow (never as root).".into()]);
    h.app.p.refresh();
    tap_starting(&mut h, "laptop runs commands without asking");
    assert_eq!(m.calls().last(), Some(&DevAction::ShellAutoOff));
    assert_eq!(audit(&m).last().unwrap().0, "devmode.shell.auto_off");
}

#[test]
fn the_restart_box_is_drawn_only_where_it_applies_and_switching_it_off_asks_first() {
    let (m, mut h) = on_with_laptop(&["debug"]);
    assert!(!has_text(&h.record(), "Allow restarts from this computer"), "no power scope, no restart box");
    m.edit(|s| {
        s.computers[0].scopes.push("power".into());
        s.computers[0].may_restart = true;
    });
    h.app.p.refresh();
    tap_starting(&mut h, "[ ] Allow restarts from this computer without asking");
    assert_eq!(m.calls().last(), Some(&DevAction::RestartGrant { computer: "laptop".into(), on: true }));
    assert_eq!(audit(&m).last(), Some(&line("devmode.restart.grant_on", "laptop")));
    tap_starting(&mut h, "[x] Allow restarts from this computer without asking");
    let n = m.calls().len();
    assert!(h.app.p.modal_open());
    press(&mut h, UiKey::Esc);
    assert!(m.calls().len() == n && m.state().computers[0].restart.is_some(), "Esc keeps the grant");
    tap_starting(&mut h, "[x] Allow restarts from this computer without asking");
    confirm(&mut h);
    assert_eq!(m.calls().last(), Some(&DevAction::RestartGrant { computer: "laptop".into(), on: false }));
    assert_eq!(audit(&m).last(), Some(&line("devmode.restart.grant_off", "laptop")));
    tap_starting(&mut h, "[ ] Keep until I switch it off");
    assert_eq!(m.calls().last(), Some(&DevAction::RestartKeep { computer: "laptop".into(), on: true }));
    assert_eq!(audit(&m).last(), Some(&line("devmode.restart.grant_persist", "laptop")));
    tap_starting(&mut h, "[x] Keep until I switch it off");
    assert_eq!(audit(&m).last(), Some(&line("devmode.restart.grant_on", "laptop")));
}

#[test]
fn patches_and_the_trusted_dev_computer_switch_on_with_a_tap_and_off_only_after_a_question() {
    let (m, mut h) = on_with_laptop(&["debug"]);
    tap(&mut h, "Trusted 4 h");
    assert_eq!(m.calls().last(), Some(&DevAction::Trust { computer: "laptop".into(), level: TrustLevel::Everything, hours: Some(4) }));
    assert_eq!(audit(&m).last(), Some(&line("devmode.trusted.on", "laptop")));
    assert!(has_text(&h.record(), "TRUSTED DEV COMPUTER") && has_text(&h.record(), "passwords, the vault and root are never covered"));
    let n = m.calls().len();
    tap_starting(&mut h, "[x] TRUSTED DEV COMPUTER");
    assert!(h.app.p.modal_open());
    press(&mut h, UiKey::Esc);
    assert!(m.calls().len() == n && m.state().computers[0].trust.is_some());
    tap_starting(&mut h, "[x] TRUSTED DEV COMPUTER");
    confirm(&mut h);
    assert_eq!(m.calls().last(), Some(&DevAction::TrustOff("laptop".into())));
    assert_eq!(audit(&m).last(), Some(&line("devmode.trusted.off", "laptop")));
    tap_starting(&mut h, "[ ] Patches without asking");
    assert_eq!(m.calls().last(), Some(&DevAction::Trust { computer: "laptop".into(), level: TrustLevel::Patches, hours: None }));
    tap(&mut h, "Trusted until I switch it off");
    assert_eq!(m.calls().last(), Some(&DevAction::Trust { computer: "laptop".into(), level: TrustLevel::Everything, hours: None }));
}

#[test]
fn removing_a_computer_asks_with_what_goes_and_only_the_confirmation_removes_it() {
    let (m, mut h) = on_with_laptop(&["debug"]);
    key(&mut h, 'x');
    assert!(h.app.p.modal_open() && has_text(&h.record(), "laptop must be paired again"));
    press(&mut h, UiKey::Esc);
    assert!(m.calls().is_empty() && m.state().computers.len() == 1);
    tap(&mut h, "Remove this computer");
    assert!(h.app.p.modal_open());
    confirm(&mut h);
    assert_eq!(m.calls(), vec![DevAction::RemovePairing("laptop".into())]);
    assert_eq!(audit(&m), vec![line("devmode.revoke", "laptop")]);
    assert!(m.state().computers.is_empty() && has_text(&h.record(), "None yet"));
    key(&mut h, 'x');
    assert!(!h.app.p.status().unwrap().0 && !h.app.p.modal_open(), "nothing to remove");
}

#[test]
fn the_five_experimental_switches_save_are_audited_and_the_relay_needs_an_address_first() {
    let (m, mut h) = dev();
    for (label, call, detail, action) in [
        ("WASM tiles (experimental)", DevAction::SetWasmTiles(true), "on", "settings.wasm_tiles"),
        ("Core contract channel", DevAction::SetCoreContract(true), "core contract on", "settings.developer"),
        ("UI socket (a UI program on this machine)", DevAction::SetUiSocket(true), "ui socket on", "settings.developer"),
        ("Resume after a restart (developer machines)", DevAction::SetResume(true), "resume after restart on", "settings.developer"),
    ] {
        tap(&mut h, label);
        assert_eq!(m.calls().last(), Some(&call), "{label}");
        assert_eq!(audit(&m).last(), Some(&line(action, detail)), "{label}");
        assert!(h.app.p.status().unwrap().0);
    }
    let s = m.state();
    assert!(s.wasm_tiles && s.core_contract && s.ui_socket && s.resume);
    tap(&mut h, "WASM tiles (experimental)");
    assert_eq!(audit(&m).last(), Some(&line("settings.wasm_tiles", "off")), "a second tap switches it off");
    let n = audit(&m).len();
    tap(&mut h, "Relay");
    assert!(!h.app.p.status().unwrap().0 && h.app.p.status().unwrap().1.contains("address first") && !m.state().relay);
    assert_eq!(audit(&m).len(), n, "a refused switch is not audited");
    m.edit(|s| s.relay_summary = "Relay at wss://relay.example".into());
    h.app.p.refresh();
    tap(&mut h, "Relay");
    assert!(m.state().relay);
    assert_eq!(audit(&m).last(), Some(&line("settings.developer", "relay on")));
}

#[test]
fn the_relay_certificate_fingerprint_is_typed_in_a_form_kept_audited_and_taken_away_with_an_empty_box() {
    let (m, mut h) = dev();
    tap_starting(&mut h, "Relay certificate fingerprint:");
    assert!(h.app.p.modal_open());
    press(&mut h, UiKey::Esc);
    assert!(!h.app.p.modal_open() && m.calls().is_empty(), "Esc changes nothing");
    tap_starting(&mut h, "Relay certificate fingerprint:");
    type_text(&mut h, "ab:cd:ef");
    press(&mut h, UiKey::Enter);
    assert_eq!(m.calls(), vec![DevAction::SetRelayPin("ab:cd:ef".into())]);
    assert_eq!(audit(&m), vec![line("settings.developer", "relay certificate fingerprint set")]);
    assert!(has_text(&h.record(), "Relay certificate fingerprint: ab:cd:ef"));
    tap_starting(&mut h, "Relay certificate fingerprint:");
    for _ in 0.."ab:cd:ef".len() {
        press(&mut h, UiKey::Backspace);
    }
    press(&mut h, UiKey::Enter);
    assert_eq!(audit(&m).last(), Some(&line("settings.developer", "relay certificate fingerprint removed")));
    assert!(m.state().relay_pin.is_empty() && has_text(&h.record(), "none (an https relay is not used)"));
    m.set_admin(false);
    tap_starting(&mut h, "Relay certificate fingerprint:");
    type_text(&mut h, "11");
    press(&mut h, UiKey::Enter);
    assert_eq!(m.calls().len(), 2, "not an administrator: the port is not asked");
    assert!(!h.app.p.status().unwrap().0);
}

#[test]
fn the_usb_c_button_and_the_u_key_ask_the_host_for_the_usb_c_page_once() {
    let (_m, mut h) = dev();
    tap(&mut h, "Connect over USB-C");
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("usbc".into())));
    assert_eq!(h.app.p.take_open(), None);
    key(&mut h, 'u');
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("usbc".into())));
}

#[test]
fn the_activity_log_is_its_own_tab_with_failures_marked_and_an_empty_log_says_so() {
    let (m, mut h) = on_with_laptop(&["debug"]);
    assert!(!has_text(&h.record(), "Activity log (newest first)"));
    tap(&mut h, "Activity log");
    assert!(has_text(&h.record(), "Nothing yet."));
    m.edit(|s| s.activity = vec![(true, "12:00 laptop paired".into()), (false, "12:01 laptop refused: shell".into())]);
    h.app.p.refresh();
    let l = h.record();
    assert!(has_text(&l, "Activity log (newest first)") && has_text(&l, "12:01 laptop refused: shell") && has_text(&l, "12:00 laptop paired"));
    assert!(!has_text(&l, "Paired computers"), "the other tab is not drawn");
    key(&mut h, 'l');
    assert!(has_text(&h.record(), "Paired computers (tap one to choose it)"), "l goes back");
}

#[test]
fn up_and_down_choose_a_computer_the_detail_follows_and_esc_leaves_the_page() {
    let (m, mut h) = on_with_laptop(&["debug"]);
    m.pair("desk", &["files"]);
    h.app.p.refresh();
    assert_eq!(h.app.p.selected().unwrap().name, "laptop");
    assert!(has_text(&h.record(), "What laptop may do"));
    press(&mut h, UiKey::Down);
    assert_eq!(h.app.p.selected().unwrap().name, "desk");
    assert!(has_text(&h.record(), "What desk may do") && !has_text(&h.record(), "What laptop may do"));
    press(&mut h, UiKey::Down);
    assert_eq!(h.app.p.selected().unwrap().name, "desk", "stops at the last");
    key(&mut h, 'G');
    assert_eq!(m.calls().last(), Some(&DevAction::GrantDiagnostic("desk".into())), "a key acts on the chosen computer");
    tap(&mut h, "laptop");
    assert_eq!(h.app.p.selected().unwrap().name, "laptop");
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn the_firewall_hint_is_a_button_that_lets_the_named_address_or_the_pairing_through_and_is_audited() {
    let (m, mut h) = on_with_laptop(&["debug"]);
    m.edit(|s| s.fw_hint = Some("the firewall blocks the developer port from 192.168.1.9: Allow".into()));
    h.app.p.refresh();
    tap_starting(&mut h, "the firewall blocks the developer port");
    assert_eq!(m.calls().last(), Some(&DevAction::AllowPeer("192.168.1.9".into())));
    assert_eq!(audit(&m).last(), Some(&line("devmode.firewall.request", "192.168.1.9 while developer mode is on")));
    tap(&mut h, "Pair a computer");
    tap_starting(&mut h, "the firewall blocks the developer port");
    assert_eq!(m.calls().last(), Some(&DevAction::AllowPairingThroughFirewall));
    assert_eq!(audit(&m).last(), Some(&line("devmode.firewall.request", "pairing (one time)")));
    tap(&mut h, "Whole network on/off");
    assert_eq!(m.calls().last(), Some(&DevAction::NetworkWide(true)));
    assert!(m.state().network_wide && has_text(&h.record(), "paired computers are allowed from their whole network"));
}

#[test]
fn a_change_made_behind_the_pages_back_shows_at_the_next_heartbeat_after_a_second() {
    let (m, mut h) = dev();
    assert!(has_text(&h.record(), "Off: nothing listens"));
    m.edit(|s| {
        s.on = true;
        s.status_text = "on (port 7700)".into();
    });
    h.tick(300);
    assert!(has_text(&h.record(), "Off: nothing listens"), "not read again before a second has passed");
    h.tick(2000);
    assert!(has_text(&h.record(), "Developer mode: on (port 7700)"));
}

#[test]
fn a_real_tap_on_a_button_reaches_the_port() {
    let (m, mut h) = dev();
    let l = h.record();
    let (x, y) = l.ops.iter().find_map(|o| if let iyakki_ui_sdk::list::Op::Hit(r, hit) = o { (hit.name == "Switch on").then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap();
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
    assert_eq!(m.calls(), vec![DevAction::Enable { hours: 4 }]);
}

/// Everything the page can show at once.
fn busy() -> (MemDeveloper, H, DevSnapshot) {
    let m = MemDeveloper::new();
    m.pair("laptop", &["debug", "power", "shell"]);
    m.pair("desk", &["files"]);
    m.edit(|s| {
        s.on = true;
        s.status_text = "on (port 7700), switches off after 4 h".into();
        s.pairing = Some(PairingInfo { code: "123456".into(), fingerprint: "AB:CD:EF:01:23:45".into(), instructions: "On the computer: iyakki dev pair 192.168.1.5:7700 - then type this code. It will act as admin (4:59 left).".into(), scopes: vec!["debug".into()] });
        s.fw_hint = Some("the firewall blocks the developer port from 192.168.1.9: Allow".into());
        s.pending = vec![ShellRequest { computer: "laptop".into(), account: "admin".into(), as_root: false, why: "install a tile".into() }];
        s.auto_shell = vec!["desk runs commands without asking until tomorrow (never as root).".into()];
        s.sessions = vec!["laptop (admin) . debug . open 3 min".into()];
        s.activity = vec![(true, "12:00 laptop paired".into()), (false, "12:01 desk refused: shell".into())];
        s.relay_summary = "Relay at wss://relay.example".into();
        s.computers[0].restart = Some(RestartGrant { persist: false, text: "until developer mode is switched off".into() });
        s.computers[0].trust = Some(Trust { patches: false, text: "until you switch it off".into() });
    });
    let h = host(DeveloperPanel::new(Box::new(m.clone())), (800, 480));
    let snap = m.state();
    (m, h, snap)
}

#[test]
fn the_busiest_page_draws_at_five_sizes_scrolls_to_its_end_and_every_pressed_part_is_big_enough() {
    for size in SIZES {
        let (_m, mut h, _) = busy();
        h.resize(size.0 as f32, size.1 as f32);
        let l = h.record();
        assert!(l.ops.len() > 20, "{size:?}");
        assert!(has_text(&l, "Developer mode") && has_text(&l, "Pair a computer"), "{size:?}");
        assert!(big_enough(&l), "{size:?}: a control smaller than a finger");
        for _ in 0..60 {
            h.event(&UiEvent::Wheel(-3));
        }
        let end = h.record();
        assert!(has_text(&end, "Remove this computer"), "{size:?}: the last control is reachable by scrolling");
        assert!(big_enough(&end), "{size:?}");
        for _ in 0..60 {
            h.event(&UiEvent::Wheel(3));
        }
        assert!(has_text(&h.record(), "Install and run apps from your own computer"), "{size:?}: back at the top");
    }
}

#[test]
fn a_dialog_and_the_form_draw_inside_a_small_pane_and_take_the_keys() {
    for size in SIZES {
        let (_m, mut h, _) = busy();
        h.resize(size.0 as f32, size.1 as f32);
        key(&mut h, 'x');
        let l = h.record();
        assert!(has_text(&l, "Remove this") && has_text(&l, "Cancel"), "{size:?}");
        assert!(big_enough(&l), "{size:?}");
        press(&mut h, UiKey::Esc);
        assert!(!h.app.p.modal_open());
    }
}

#[test]
fn the_first_frame_matches_its_golden_file() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let (_m, mut h, _) = busy();
    let got = h.record().to_text();
    let file = dir.join("developer_800x480.txt");
    if std::env::var("IYAKKI_GOLDEN_WRITE").is_ok_and(|v| v == "1") {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&file, &got).unwrap();
        return;
    }
    let Ok(want) = std::fs::read_to_string(&file) else {
        // the first run makes the golden file; read it and commit it (a later run compares against it)
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&file, &got).unwrap();
        eprintln!("wrote {}: read it and commit it", file.display());
        return;
    };
    assert_eq!(got, want, "the Developer frame changed; if you meant it, delete tests/golden and run the tests once, then read the diff");
}
