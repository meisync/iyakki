//! The Developer mode panel on the in-memory port: every change saves and is audited under the old action name, a person who is not an administrator is
//! refused before the port is asked, a refusal of the port is shown in words, a standing grant is switched off only after a question, and the page draws
//! at five sizes. The panel is driven through the real `Host` (recorded frames, the actions of the controls the frame holds).

use std::path::Path;

use super::kit_tests::*;
use crate::developer::{DeveloperPanel, View, HOURS};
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

/// The top edge of the first control or text whose name holds `part` in this frame (None: not drawn).
fn top_of(l: &iyakki_ui_sdk::list::DisplayList, part: &str) -> Option<f32> {
    l.ops.iter().find_map(|o| if let iyakki_ui_sdk::list::Op::Hit(r, h) = o { h.name.contains(part).then_some(r.y) } else { None })
}

fn served_glance() -> DevGlance {
    DevGlance { update: Some("IYAKKI 0.1.0 runs; nothing waits for a restart.".into()), previous: Some(Some("0.0.9".into())), last_restart: Some("today at 07:40, ended cleanly".into()) }
}

#[test]
fn a_short_summary_is_on_the_tiles_and_the_update_page() {
    let (m, mut h) = on_with_laptop(&["debug"]);
    m.set_glance(served_glance());
    m.pair("desktop", &["files"]);
    h.app.p.refresh(); // the page reads the port again (it does so by itself every second)
    let l = h.record();
    assert!(has_text(&l, "2 computers"), "the Paired tile says how many: {:?}", names(&l));
    tap(&mut h, "Update");
    let l = h.record();
    for t in ["Update: IYAKKI 0.1.0 runs; nothing waits for a restart.", "Previous version kept: IYAKKI 0.0.9", "Last restart: today at 07:40, ended cleanly"] {
        assert!(has_text(&l, t), "{t:?} in {:?}", names(&l));
    }
    assert!(action_of(&l, "Retry").is_none(), "everything was read: no Retry");
    // no computer paired: said in words
    let (m, mut h) = dev();
    m.set_glance(served_glance());
    assert!(has_text(&h.record(), "0 computers"));
}

/// F-SDK-7503 with the rule of F-SDK-7498: a fact the core did not serve says "cannot read this from the core" with a Retry, never
/// "none"; "none" is said only when the core answered that no previous version is kept.
#[test]
fn a_summary_fact_the_core_did_not_serve_is_said_with_a_retry_and_never_as_none() {
    let (m, mut h) = on_with_laptop(&["debug"]);
    h.app.p.open(View::Update);
    m.set_glance(DevGlance::default());
    h.app.p.refresh();
    let l = h.record();
    for t in ["Update: cannot read this from the core", "Previous version kept: cannot read this from the core", "Last restart: cannot read this from the core"] {
        assert!(has_text(&l, t), "{t:?} in {:?}", names(&l));
    }
    assert!(!has_text(&l, "Previous version kept: none"), "not served is not none");
    assert!(action_of(&l, "Retry").is_some(), "a Retry button");
    // the core answers again: Retry reads it at once
    m.set_glance(DevGlance { previous: Some(None), ..served_glance() });
    tap(&mut h, "Retry");
    let l = h.record();
    assert!(has_text(&l, "Previous version kept: none") && has_text(&l, "Update: IYAKKI 0.1.0 runs"));
    assert!(!has_text(&l, "cannot read this from the core") && action_of(&l, "Retry").is_none());
    assert!(m.calls().is_empty() && m.audit_lines().is_empty(), "Retry only reads: no change, no audit line");
}

/// F-SDK-7503: the summary on top is also a free chat tool, `devmode_summary`: the same four lines the page shows, a fact the core did
/// not serve said as "cannot read this from the core" (F-SDK-7498), never a change and never an audit line.
#[test]
fn the_summary_is_a_free_chat_tool_that_says_the_same_lines_and_never_changes_anything() {
    let (m, mut h) = on_with_laptop(&["debug"]);
    m.set_glance(served_glance());
    let spec = h.app.p.tool_specs().into_iter().find(|t| t.name == "devmode_summary").expect("the page has the summary tool");
    assert!(!spec.ask, "reading the summary asks nothing");
    let said = h.app.p.run_tool("devmode_summary", "{}").unwrap();
    for t in ["Paired computers: 1 (laptop)", "Update: IYAKKI 0.1.0 runs; nothing waits for a restart.", "Previous version kept: IYAKKI 0.0.9", "Last restart: today at 07:40, ended cleanly"] {
        assert!(said.contains(t), "{t:?} in {said:?}");
    }
    m.set_glance(DevGlance::default());
    let said = h.app.p.run_tool("devmode_summary", "{}").unwrap();
    assert!(said.contains("Previous version kept: cannot read this from the core") && !said.contains("kept: none"), "{said:?}");
    assert!(said.contains("Retry"), "the tool says the page has a Retry: {said:?}");
    assert!(m.calls().is_empty() && m.audit_lines().is_empty(), "the tool only reads");
}

#[test]
fn switching_on_and_off_saves_audits_and_says_what_happened() {
    let (m, mut h) = dev();
    h.app.p.open(View::Config);
    tap(&mut h, "Developer mode");
    assert_eq!(m.calls(), vec![DevAction::Enable { hours: 4 }]);
    assert_eq!(audit(&m), vec![line("devmode.on", "after 4 h")]);
    assert!(m.state().on && h.app.p.status().unwrap().0);
    assert!(has_text(&h.record(), "on (port 7700)"));
    tap(&mut h, "Developer mode");
    assert_eq!(m.calls().last(), Some(&DevAction::Disable));
    assert_eq!(audit(&m).last(), Some(&line("devmode.off", "switched off in Settings")));
    assert!(has_text(&h.record(), "off: nothing listens"));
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
    h.app.p.open(View::Config);
    tap(&mut h, "Developer mode");
    h.app.p.open(View::Paired);
    tap(&mut h, "ADD");
    // APP DEV is ticked at the start; the dev fake knows debug, files, shell and power (install is always there)
    assert_eq!(m.calls().last(), Some(&DevAction::StartPairingWith { scopes: vec!["install".into(), "debug".into(), "files".into()] }));
    assert_eq!(audit(&m).last(), Some(&line("devmode.pair.open", "pairing code shown, scopes: install, debug, files")));
    let l = h.record();
    assert!(has_text(&l, "123456") && has_text(&l, "AB:CD:EF:01:23:45") && has_text(&l, "iyakki dev pair"));
    tap_starting(&mut h, "Copy code");
    assert_eq!(m.copied(), vec!["123456".to_string()]);
    assert!(h.app.p.status().unwrap().1.contains("copied"));
    tap(&mut h, "Look at the screen and logs");
    assert_eq!(m.calls().last(), Some(&DevAction::SetPairingScope { scope: "debug".into(), on: false }));
    assert!(!m.state().pairing.unwrap().scopes.contains(&"debug".to_string()));
    tap_starting(&mut h, "Cancel code");
    assert_eq!(m.calls().last(), Some(&DevAction::CancelPairing));
    assert!(m.state().pairing.is_none());
    key(&mut h, 'C');
    assert!(!h.app.p.status().unwrap().0, "no code is showing, so nothing is copied");
    assert!(h.app.p.status().unwrap().1.contains("No pairing code is showing. Choose Pair a computer first."), "{}", h.app.p.status().unwrap().1);
    assert_eq!(m.copied().len(), 1);
    assert_eq!(audit(&m).len(), 2, "switch on and the code shown; cancelling and the scope line are not audited (as before)");
}

/// F-SDK-390 (lane U2, 2026-12-02): the rest of the old page's one-letter keys (f firewall, n whole network, w ask again, K core contract, Y relay, U UI socket,
/// R resume, F relay certificate) do what their buttons do, only while developer mode is on where the old page offered them only then, and are audited alike.
#[test]
fn the_remaining_letter_keys_of_the_old_page_do_what_their_buttons_do_and_only_when_developer_mode_is_on() {
    let (m, mut h) = dev();
    for c in ['f', 'n'] {
        key(&mut h, c);
        assert!(!h.app.p.status().unwrap().0 && h.app.p.status().unwrap().1.contains("Switch developer mode on first"), "{c}");
    }
    assert!(m.calls().is_empty(), "developer mode is off: f and n do not reach the port; the page says so");
    key(&mut h, 'w');
    assert!(m.calls().is_empty() && h.app.p.status().unwrap().1.contains("No computer"), "w with no computer that runs commands unasked says so");
    let (m, mut h) = on_with_laptop(&["power"]);
    key(&mut h, 'f');
    assert_eq!(m.calls().last(), Some(&DevAction::AllowPairingThroughFirewall));
    assert_eq!(audit(&m).last(), Some(&line("devmode.firewall.request", "pairing (one time)")));
    key(&mut h, 'n');
    assert_eq!(m.calls().last(), Some(&DevAction::NetworkWide(true)));
    key(&mut h, 'n');
    assert_eq!(m.calls().last(), Some(&DevAction::NetworkWide(false)), "the key is a switch");
    key(&mut h, 'K');
    assert_eq!(m.calls().last(), Some(&DevAction::SetCoreContract(true)));
    key(&mut h, 'U');
    assert_eq!(m.calls().last(), Some(&DevAction::SetUiSocket(true)));
    key(&mut h, 'R');
    assert_eq!(m.calls().last(), Some(&DevAction::SetResume(true)));
    assert_eq!(audit(&m).last(), Some(&line("settings.developer", "resume after restart on")));
    m.edit(|s| s.auto_shell = vec!["laptop until 12:00".into()]);
    h.app.p.refresh();
    key(&mut h, 'w');
    assert_eq!(m.calls().last(), Some(&DevAction::ShellAutoOff));
    // the relay needs an address first (the port says so as the button does); its certificate fingerprint opens the form
    key(&mut h, 'Y');
    assert!(matches!(m.calls().last(), Some(DevAction::SetRelay(_))));
    key(&mut h, 'F');
    assert!(h.app.p.modal_open(), "F opens the relay certificate form");
    press(&mut h, UiKey::Esc);
    assert!(!h.app.p.modal_open());
}

#[test]
fn a_person_who_is_not_an_administrator_is_refused_before_the_port_is_asked() {
    let (m, mut h) = on_with_laptop(&["power"]);
    h.app.p.open(View::Config);
    h.record();
    m.set_admin(false);
    let l = h.record();
    assert!(has_text(&l, "Only an administrator can change developer mode"));
    for c in ['e', 'h', 'p', 'c', 't', 'G'] {
        key(&mut h, c);
    }
    tap(&mut h, "Developer mode");
    tap(&mut h, "WASM tiles (experimental)");
    h.app.p.open(View::Computer("laptop".into()));
    tap(&mut h, "Look at the screen and logs");
    tap(&mut h, "Disconnect");
    assert!(m.calls().is_empty(), "the port was never asked: {:?}", m.calls());
    assert!(audit(&m).is_empty());
    assert!(!h.app.p.status().unwrap().0 && h.app.p.status().unwrap().1.contains("administrator"));
    assert!(m.state().on && !m.state().wasm_tiles, "nothing changed");
}

#[test]
fn a_refusal_of_the_port_is_shown_as_it_is_and_nothing_is_audited() {
    let (m, mut h) = dev();
    h.app.p.open(View::Config);
    m.refuse_with(Some("The policy of this account does not allow developer mode."));
    tap(&mut h, "Developer mode");
    assert_eq!(h.app.p.status(), Some(&(false, "The policy of this account does not allow developer mode.".to_string())));
    assert!(audit(&m).is_empty() && !m.state().on);
    assert!(has_text(&h.record(), "does not allow developer mode"));
    m.refuse_with(None);
    tap(&mut h, "Developer mode");
    assert!(h.app.p.status().unwrap().0 && m.state().on, "the next try works and the old refusal is gone");
}

#[test]
fn a_scope_line_grants_and_takes_back_one_scope_of_the_chosen_computer_and_is_audited() {
    let (m, mut h) = on_with_laptop(&["debug"]);
    h.app.p.open(View::Computer("laptop".into()));
    tap(&mut h, "Read and write files");
    assert_eq!(m.calls().last(), Some(&DevAction::SetScope { computer: "laptop".into(), scope: "files".into(), on: true }));
    assert_eq!(audit(&m).last(), Some(&line("devmode.scope.grant", "laptop files")));
    assert!(m.state().computers[0].scopes.contains(&"files".to_string()));
    tap(&mut h, "Read and write files");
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
    h.app.p.open(View::Computer("laptop".into()));
    tap(&mut h, "api:flows");
    assert_eq!(m.calls().last(), Some(&DevAction::SetApiScope { computer: "laptop".into(), scope: "api:flows:read".into(), on: true }));
    tap(&mut h, "api:flows");
    assert_eq!(m.calls().last(), Some(&DevAction::SetApiScope { computer: "laptop".into(), scope: "api:flows".into(), on: true }));
    tap(&mut h, "api:flows");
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
    h.app.p.open(View::Computer("laptop".into()));
    tap(&mut h, "settings:read");
    assert_eq!(audit(&m).last(), Some(&line("settings.developer", "core scope settings:read granted for laptop")));
    tap(&mut h, "settings:read");
    assert_eq!(audit(&m).last(), Some(&line("settings.developer", "core scope settings:read taken back for laptop")));
    assert_eq!(m.state().computers[0].core.len(), 0);
}

#[test]
fn a_request_to_run_commands_is_answered_by_buttons_and_a_root_request_cannot_be_approved_for_good() {
    let (m, mut h) = on_with_laptop(&["shell"]);
    m.edit(|s| s.pending = vec![ShellRequest { kind: "shell".into(), computer: "laptop".into(), account: "admin".into(), as_root: false, why: "install a tile".into() }]);
    h.app.p.refresh();
    let l = h.record();
    assert!(has_text(&l, "laptop asks to RUN COMMANDS on this device as admin") && has_text(&l, "install a tile"));
    for name in ["10 minutes", "4 hours", "8 hours", "12 hours", "One session", "Yes, and stop asking for 8 h", "Refuse"] {
        assert!(action_starting(&l, name).is_some(), "{name}");
    }
    tap_starting(&mut h, "4 hours");
    assert_eq!(m.calls().last(), Some(&DevAction::ShellApprove { computer: "laptop".into(), minutes: 240 }));
    assert_eq!(audit(&m).last().unwrap().0, "devmode.shell");
    assert!(m.state().pending.is_empty());
    m.edit(|s| s.pending = vec![ShellRequest { kind: "shell".into(), computer: "laptop".into(), account: "root".into(), as_root: true, why: String::new() }]);
    h.app.p.refresh();
    let l = h.record();
    assert!(has_text(&l, "(as root)") && action_of(&l, "Yes, and stop asking for 8 h").is_none(), "a request to run as root is asked every time");
    tap_starting(&mut h, "Refuse");
    assert_eq!(m.calls().last(), Some(&DevAction::ShellDeny("laptop".into())));
    m.edit(|s| s.auto_shell = vec!["laptop runs commands without asking until tomorrow (never as root).".into()]);
    h.app.p.refresh();
    h.app.p.open(View::Config);
    tap_starting(&mut h, "laptop runs commands without asking");
    assert_eq!(m.calls().last(), Some(&DevAction::ShellAutoOff));
    assert_eq!(audit(&m).last().unwrap().0, "devmode.shell.auto_off");
}

#[test]
fn the_restart_box_is_drawn_only_where_it_applies_and_switching_it_off_asks_first() {
    let (m, mut h) = on_with_laptop(&["debug"]);
    h.app.p.open(View::Computer("laptop".into()));
    assert!(!has_text(&h.record(), "Allow restarts from this computer"), "no power scope, no restart box");
    m.edit(|s| {
        s.computers[0].scopes.push("power".into());
        s.computers[0].may_restart = true;
    });
    h.app.p.refresh();
    tap_starting(&mut h, "Allow restarts from this computer without asking");
    assert_eq!(m.calls().last(), Some(&DevAction::RestartGrant { computer: "laptop".into(), on: true }));
    assert_eq!(audit(&m).last(), Some(&line("devmode.restart.grant_on", "laptop")));
    tap_starting(&mut h, "Allow restarts from this computer without asking");
    let n = m.calls().len();
    assert!(h.app.p.modal_open());
    press(&mut h, UiKey::Esc);
    assert!(m.calls().len() == n && m.state().computers[0].restart.is_some(), "Esc keeps the grant");
    tap_starting(&mut h, "Allow restarts from this computer without asking");
    confirm(&mut h);
    assert_eq!(m.calls().last(), Some(&DevAction::RestartGrant { computer: "laptop".into(), on: false }));
    assert_eq!(audit(&m).last(), Some(&line("devmode.restart.grant_off", "laptop")));
    tap_starting(&mut h, "Keep until I switch it off");
    assert_eq!(m.calls().last(), Some(&DevAction::RestartKeep { computer: "laptop".into(), on: true }));
    assert_eq!(audit(&m).last(), Some(&line("devmode.restart.grant_persist", "laptop")));
    tap_starting(&mut h, "Keep until I switch it off");
    assert_eq!(audit(&m).last(), Some(&line("devmode.restart.grant_on", "laptop")));
}

#[test]
fn patches_and_the_trusted_dev_computer_switch_on_with_a_tap_and_off_only_after_a_question() {
    let (m, mut h) = on_with_laptop(&["debug"]);
    h.app.p.open(View::Computer("laptop".into()));
    tap(&mut h, "Trusted 4 h");
    confirm(&mut h); // the warning card first (D-DEV-TRUST-1)
    assert_eq!(m.calls().last(), Some(&DevAction::Trust { computer: "laptop".into(), level: TrustLevel::Everything, hours: Some(4) }));
    assert_eq!(audit(&m).last(), Some(&line("devmode.trusted.on", "laptop")));
    assert!(has_text(&h.record(), "Trusted dev computer") && has_text(&h.record(), "passwords, the vault and root are never covered"));
    let n = m.calls().len();
    tap_starting(&mut h, "Trusted dev computer");
    assert!(h.app.p.modal_open());
    press(&mut h, UiKey::Esc);
    assert!(m.calls().len() == n && m.state().computers[0].trust.is_some());
    tap_starting(&mut h, "Trusted dev computer");
    confirm(&mut h);
    assert_eq!(m.calls().last(), Some(&DevAction::TrustOff("laptop".into())));
    assert_eq!(audit(&m).last(), Some(&line("devmode.trusted.off", "laptop")));
    tap_starting(&mut h, "Patches without asking");
    assert_eq!(m.calls().last(), Some(&DevAction::Trust { computer: "laptop".into(), level: TrustLevel::Patches, hours: None }));
    tap(&mut h, "Trusted until I switch it off");
    confirm(&mut h);
    assert_eq!(m.calls().last(), Some(&DevAction::Trust { computer: "laptop".into(), level: TrustLevel::Everything, hours: None }));
}

fn trust_calls(m: &MemDeveloper) -> usize {
    m.calls().iter().filter(|c| matches!(c, DevAction::Trust { level: TrustLevel::Everything, .. })).count()
}

#[test]
fn full_trust_shows_a_warning_card_and_is_not_on_until_the_person_presses_turn_on_full_trust() {
    let (m, mut h) = on_with_laptop(&["debug"]);
    h.app.p.open(View::Computer("laptop".into()));
    tap(&mut h, "Trusted until I switch it off");
    assert!(h.app.p.modal_open(), "the card is up");
    let rec = h.record();
    for w in ["Turn on full trust?", "dedicated", "sensitive", "personal", "audit log", "Keep it off", "Turn on full trust"] {
        assert!(has_text(&rec, w), "{w}");
    }
    assert_eq!(trust_calls(&m), 0, "asking switches nothing on");
    assert!(m.state().computers[0].trust.is_none());
}

#[test]
fn keep_it_off_escape_and_the_default_key_leave_full_trust_off() {
    let (m, mut h) = on_with_laptop(&["debug"]);
    h.app.p.open(View::Computer("laptop".into()));
    tap(&mut h, "Trusted 4 h");
    press(&mut h, UiKey::Enter); // the keyboard starts on "Keep it off"
    assert!(!h.app.p.modal_open() && trust_calls(&m) == 0 && m.state().computers[0].trust.is_none());
    tap(&mut h, "Trusted 12 h");
    press(&mut h, UiKey::Esc);
    assert!(trust_calls(&m) == 0 && m.state().computers[0].trust.is_none());
}

#[test]
fn app_development_trusted_has_a_one_line_note_and_no_warning_card() {
    let (m, mut h) = on_with_laptop(&["debug"]);
    h.app.p.open(View::Computer("laptop".into()));
    assert!(has_text(&h.record(), "lets a connected computer manage the apps it installs"));
    tap_starting(&mut h, "App development trusted");
    assert!(!h.app.p.modal_open(), "no card for the app level");
    assert_eq!(m.calls().last(), Some(&DevAction::Trust { computer: "laptop".into(), level: TrustLevel::App, hours: None }));
    assert!(m.state().computers[0].trust.as_ref().is_some_and(|t| t.app));
}

#[test]
fn while_full_trust_is_on_the_reminder_line_stays_under_the_switch() {
    let (_m, mut h) = on_with_laptop(&["debug"]);
    h.app.p.open(View::Computer("laptop".into()));
    tap(&mut h, "Trusted 4 h");
    confirm(&mut h);
    assert!(has_text(&h.record(), "full trust: dedicated machine only, no valuable, sensitive or personal data"));
}

#[test]
fn removing_a_computer_asks_with_what_goes_and_only_the_confirmation_removes_it() {
    let (m, mut h) = on_with_laptop(&["debug"]);
    key(&mut h, 'x');
    assert!(h.app.p.modal_open() && has_text(&h.record(), "laptop must be paired again"));
    press(&mut h, UiKey::Esc);
    assert!(m.calls().is_empty() && m.state().computers.len() == 1);
    h.app.p.open(View::Computer("laptop".into()));
    tap(&mut h, "Revoke");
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
    h.app.p.open(View::Config);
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
    h.app.p.open(View::Config);
    tap_starting(&mut h, "Relay certificate fingerprint");
    assert!(h.app.p.modal_open());
    press(&mut h, UiKey::Esc);
    assert!(!h.app.p.modal_open() && m.calls().is_empty(), "Esc changes nothing");
    tap_starting(&mut h, "Relay certificate fingerprint");
    type_text(&mut h, "ab:cd:ef");
    press(&mut h, UiKey::Enter);
    assert_eq!(m.calls(), vec![DevAction::SetRelayPin("ab:cd:ef".into())]);
    assert_eq!(audit(&m), vec![line("settings.developer", "relay certificate fingerprint set")]);
    assert!(has_text(&h.record(), "ab:cd:ef"));
    assert!(has_text(&h.record(), "The relay is used only with this certificate."), "the relay line says what it is for in plain words");
    tap_starting(&mut h, "Relay certificate fingerprint");
    for _ in 0.."ab:cd:ef".len() {
        press(&mut h, UiKey::Backspace);
    }
    press(&mut h, UiKey::Enter);
    assert_eq!(audit(&m).last(), Some(&line("settings.developer", "relay certificate fingerprint removed")));
    assert!(m.state().relay_pin.is_empty() && has_text(&h.record(), "none"));
    m.set_admin(false);
    tap_starting(&mut h, "Relay certificate fingerprint");
    type_text(&mut h, "11");
    press(&mut h, UiKey::Enter);
    assert_eq!(m.calls().len(), 2, "not an administrator: the port is not asked");
    assert!(!h.app.p.status().unwrap().0);
}

#[test]
fn the_usb_c_button_and_the_u_key_ask_the_host_for_the_usb_c_page_once() {
    let (_m, mut h) = dev();
    h.app.p.open(View::Config);
    tap(&mut h, "Connect over USB-C");
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("usbc".into())));
    assert_eq!(h.app.p.take_open(), None);
    key(&mut h, 'u');
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("usbc".into())));
}

#[test]
fn the_activity_log_is_its_own_page_with_failures_marked_and_an_empty_log_says_so() {
    let (m, mut h) = on_with_laptop(&["debug"]);
    assert!(!has_text(&h.record(), "Activity log (newest first)"));
    tap(&mut h, "Activity log");
    assert!(has_text(&h.record(), "Nothing yet."));
    m.edit(|s| s.activity = vec![(true, "12:00 laptop paired".into()), (false, "12:01 laptop refused: shell".into())]);
    h.app.p.refresh();
    let l = h.record();
    assert!(has_text(&l, "Activity log (newest first)") && has_text(&l, "12:01 laptop refused: shell") && has_text(&l, "12:00 laptop paired"));
    assert!(!has_text(&l, "Switches (all off by default)"), "the other pages are not drawn");
    key(&mut h, 'l');
    assert!(action_of(&h.record(), "Config").is_some(), "l goes back to the tiles");
}

#[test]
fn up_and_down_choose_a_computer_a_tap_opens_its_page_and_esc_steps_back_one_page_at_a_time() {
    let (m, mut h) = on_with_laptop(&["debug"]);
    m.pair("desk", &["files"]);
    h.app.p.refresh();
    h.app.p.open(View::Paired);
    assert_eq!(h.app.p.selected().unwrap().name, "laptop");
    press(&mut h, UiKey::Down);
    assert_eq!(h.app.p.selected().unwrap().name, "desk");
    press(&mut h, UiKey::Down);
    assert_eq!(h.app.p.selected().unwrap().name, "desk", "stops at the last");
    key(&mut h, 'G');
    assert_eq!(m.calls().last(), Some(&DevAction::GrantDiagnostic("desk".into())), "a key acts on the chosen computer");
    tap(&mut h, "laptop");
    assert_eq!(h.app.p.selected().unwrap().name, "laptop");
    assert_eq!(h.app.p.view_open(), &View::Computer("laptop".into()));
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert_eq!(h.app.p.view_open(), &View::Paired);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn the_firewall_hint_is_a_button_that_lets_the_named_address_or_the_pairing_through_and_is_audited() {
    let (m, mut h) = on_with_laptop(&["debug"]);
    m.edit(|s| s.fw_hint = Some("the firewall blocks the developer port from 192.168.1.9: Allow".into()));
    h.app.p.refresh();
    tap(&mut h, "Allow");
    assert_eq!(m.calls().last(), Some(&DevAction::AllowPeer("192.168.1.9".into())));
    assert_eq!(audit(&m).last(), Some(&line("devmode.firewall.request", "192.168.1.9 while developer mode is on")));
    h.app.p.open(View::Paired);
    tap(&mut h, "ADD");
    tap(&mut h, "Allow");
    assert_eq!(m.calls().last(), Some(&DevAction::AllowPairingThroughFirewall));
    assert_eq!(audit(&m).last(), Some(&line("devmode.firewall.request", "pairing (one time)")));
    h.app.p.open(View::Config);
    tap(&mut h, "Allow the whole network of paired computers");
    assert_eq!(m.calls().last(), Some(&DevAction::NetworkWide(true)));
    assert!(m.state().network_wide);
}

#[test]
fn a_change_made_behind_the_pages_back_shows_at_the_next_heartbeat_after_a_second() {
    let (m, mut h) = dev();
    h.app.p.open(View::Config);
    assert!(has_text(&h.record(), "off: nothing listens"));
    m.edit(|s| {
        s.on = true;
        s.status_text = "on (port 7700)".into();
    });
    h.tick(300);
    assert!(has_text(&h.record(), "off: nothing listens"), "not read again before a second has passed");
    h.tick(2000);
    assert!(has_text(&h.record(), "on (port 7700)"));
}

#[test]
fn a_real_tap_on_a_button_reaches_the_port() {
    let (m, mut h) = dev();
    h.app.p.open(View::Config);
    let l = h.record();
    let (x, y) = l.ops.iter().find_map(|o| if let iyakki_ui_sdk::list::Op::Hit(r, hit) = o { (hit.name == "Developer mode" && hit.action != 0).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap();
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
        s.pending = vec![ShellRequest { kind: "shell".into(), computer: "laptop".into(), account: "admin".into(), as_root: false, why: "install a tile".into() }];
        s.auto_shell = vec!["desk runs commands without asking until tomorrow (never as root).".into()];
        s.sessions = vec!["laptop (admin) . debug . open 3 min".into()];
        s.activity = vec![(true, "12:00 laptop paired".into()), (false, "12:01 desk refused: shell".into())];
        s.relay_summary = "Relay at wss://relay.example".into();
        s.computers[0].restart = Some(RestartGrant { persist: false, text: "until developer mode is switched off".into() });
        s.computers[0].trust = Some(Trust { patches: false, app: false, text: "until you switch it off".into() });
    });
    let h = host(DeveloperPanel::new(Box::new(m.clone())), (800, 480));
    let snap = m.state();
    (m, h, snap)
}

#[test]
fn the_busiest_pages_draw_at_five_sizes_scroll_to_their_end_and_every_pressed_part_is_big_enough() {
    for size in SIZES {
        for v in [View::Home, View::Paired, View::Computer("laptop".into()), View::Pair, View::Config, View::Log, View::Update] {
            let (_m, mut h, _) = busy();
            h.app.p.open(v.clone());
            h.resize(size.0 as f32, size.1 as f32);
            let l = h.record();
            assert!(l.ops.len() > 5, "{size:?} {v:?}");
            assert!(big_enough(&l), "{size:?} {v:?}: a control smaller than a finger");
            for _ in 0..60 {
                h.event(&UiEvent::Wheel(-3));
            }
            let end = h.record();
            if v == View::Computer("laptop".into()) {
                assert!(has_text(&end, "Restarts and patches for laptop"), "{size:?}: the last control is reachable by scrolling");
            }
            assert!(big_enough(&end), "{size:?} {v:?}");
            for _ in 0..60 {
                h.event(&UiEvent::Wheel(3));
            }
            assert!(has_text(&h.record(), "Back") || v == View::Home, "{size:?} {v:?}: back at the top");
        }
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

// ---- F-SDK-2900 (lane W4-W2, 2026-12-02, test first): the Developer mode page runs its tools ----

#[test]
fn developer_tools_say_each_switch_and_the_scopes_and_set_a_switch_or_a_scope_by_value_with_the_pages_audit_line() {
    let (m, mut h) = on_with_laptop(&["debug"]);
    let p = &mut h.app.p;
    assert!(p.runs_tools());
    for t in ["wasm_tiles_status", "session_resume_status", "ui_socket_status", "relay_status", "core_contract_status"] {
        let said = p.run_tool(t, "{}").unwrap();
        assert!(said.contains("off"), "{t}: {said}");
    }
    let said = p.run_tool("core_contract_status", "{}").unwrap();
    assert!(said.contains("settings:read") && said.contains("chat") && said.contains("laptop"), "{said}");
    let said = p.run_tool("devmode_api_scopes", "{}").unwrap();
    assert!(said.contains("api:flows") && said.contains("api:files") && said.contains("laptop"), "{said}");
    p.run_tool("wasm_tiles_set", r#"{"on":true}"#).unwrap();
    p.run_tool("session_resume_set", r#"{"on":true}"#).unwrap();
    p.run_tool("ui_socket_set", r#"{"on":true}"#).unwrap();
    p.run_tool("core_contract_switch", r#"{"on":true}"#).unwrap();
    assert_eq!(m.calls(), vec![DevAction::SetWasmTiles(true), DevAction::SetResume(true), DevAction::SetUiSocket(true), DevAction::SetCoreContract(true)]);
    let lines = m.audit_lines();
    assert!(lines.contains(&("settings.wasm_tiles".to_string(), "on".to_string())) && lines.contains(&("settings.developer".to_string(), "ui socket on".to_string())), "the page's own audit lines: {lines:?}");
    assert!(p.run_tool("wasm_tiles_status", "{}").unwrap().contains("on"));
    let n = m.calls().len();
    assert!(p.run_tool("wasm_tiles_set", r#"{"on":true}"#).unwrap().contains("already"), "the state it already has changes nothing");
    assert_eq!(m.calls().len(), n);
    p.run_tool("devmode_api_scope_set", r#"{"computer":"laptop","scope":"api:flows","on":true}"#).unwrap();
    p.run_tool("core_contract_scope_set", r#"{"computer":"laptop","scope":"chat","on":true}"#).unwrap();
    assert!(m.calls().contains(&DevAction::SetApiScope { computer: "laptop".into(), scope: "api:flows".into(), on: true }) && m.calls().contains(&DevAction::SetCoreScope { computer: "laptop".into(), scope: "chat".into(), on: true }));
    assert!(p.run_tool("devmode_api_scope_set", r#"{"computer":"nobody","scope":"api:flows","on":true}"#).unwrap_err().contains("laptop"), "the refusal names the paired computers");
    assert!(p.run_tool("core_contract_scope_set", r#"{"computer":"laptop","scope":"nope","on":true}"#).unwrap_err().contains("chat"), "and the scopes there are");
    assert!(p.run_tool("relay_switch", r#"{"on":true}"#).is_err(), "the fake relay needs an address first, as the page does: the reason comes back as an error");
    assert!(p.run_tool("wasm_tiles_set", "{}").is_err());
    m.set_admin(false);
    assert!(p.run_tool("wasm_tiles_set", r#"{"on":false}"#).unwrap_err().contains("administrator"));
}

/// F-SDK-390 (test first): the last letters of the old page, `j` (the next core contract scope) and `z` (that scope on or off for the chosen computer).
#[test]
fn j_steps_the_core_contract_scope_and_z_grants_or_takes_it_back_for_the_chosen_computer() {
    let (m, mut h) = on_with_laptop(&["power"]);
    // two scopes in the fake: settings:read and chat; the cursor starts on the first
    key(&mut h, 'z');
    assert_eq!(m.calls().last(), Some(&DevAction::SetCoreScope { computer: "laptop".into(), scope: "settings:read".into(), on: true }));
    key(&mut h, 'z');
    assert_eq!(m.calls().last(), Some(&DevAction::SetCoreScope { computer: "laptop".into(), scope: "settings:read".into(), on: false }), "z is a switch");
    key(&mut h, 'j');
    key(&mut h, 'z');
    assert_eq!(m.calls().last(), Some(&DevAction::SetCoreScope { computer: "laptop".into(), scope: "chat".into(), on: true }));
    key(&mut h, 'j');
    key(&mut h, 'z');
    assert_eq!(m.calls().last(), Some(&DevAction::SetCoreScope { computer: "laptop".into(), scope: "settings:read".into(), on: true }), "j goes round");
    // the scope z switches is said after j
    key(&mut h, 'j');
    assert_eq!(h.app.p.status().map(|s| s.1.clone()), Some("z switches the core contract scope chat.".to_string()));
}

#[test]
fn z_with_no_computer_paired_says_so_and_asks_nothing() {
    let (m, mut h) = dev();
    key(&mut h, 'z');
    assert!(m.calls().is_empty() && h.app.p.status().unwrap().1.contains("No computer"), "{:?}", h.app.p.status());
}

#[test]
fn the_developer_page_words_are_plain_and_have_no_key_letters() {
    let (_m, mut h) = dev();
    h.app.p.open(View::Config);
    let l = h.record();
    assert!(has_text(&l, "off: nothing listens"), "the off state says so in words");
    assert!(!has_text(&l, "Developer mode: Off:"), "no capital O after the colon");
    let (_m, mut h) = on_with_laptop(&["debug"]);
    h.app.p.open(View::Computer("laptop".into()));
    let l = h.record();
    assert!(has_text(&l, "Look at the screen and logs"), "a scope is a checkbox");
    assert!(!has_text(&l, "[x] debug"), "no checkbox drawn as text");
    h.app.p.open(View::Config);
    let l = h.record();
    assert!(has_text(&l, "Port 7700 (secure)."), "the port line has no key letter and no TLS");
    assert!(has_text(&l, "Only each paired computer's own address gets in."), "the firewall line is short and plain");
}

#[test]
fn a_cluster_card_in_settings_is_said_in_its_own_words_and_answered_once_with_no_shell_choices() {
    let (m, mut h) = on_with_laptop(&["kube:write"]);
    m.edit(|s| s.pending = vec![ShellRequest { kind: "kube.reveal".into(), computer: "laptop".into(), account: String::new(), as_root: false, why: "laptop wants to READ the values of the Secret tok in dev-laptop".into() }]);
    h.app.p.refresh();
    let l = h.record();
    assert!(has_text(&l, "laptop asks to READ the values of a Secret") && has_text(&l, "the Secret tok"), "the words name the request");
    assert!(!has_text(&l, "RUN COMMANDS"), "a cluster card never says it runs commands");
    for name in ["10 minutes", "4 hours", "8 hours", "12 hours", "One session", "Yes, and stop asking for 8 h"] {
        assert!(action_starting(&l, name).is_none(), "{name} is for a shell, not a cluster card");
    }
    tap_starting(&mut h, "Approve once");
    assert_eq!(m.calls().last(), Some(&DevAction::ShellApprove { computer: "laptop".into(), minutes: 0 }));
    m.edit(|s| s.pending = vec![ShellRequest { kind: "kube.delete".into(), computer: "laptop".into(), account: String::new(), as_root: false, why: "laptop was unpaired".into() }]);
    h.app.p.refresh();
    assert!(has_text(&h.record(), "have the cluster namespace of the unpaired computer deleted"));
    tap_starting(&mut h, "Refuse");
    assert_eq!(m.calls().last(), Some(&DevAction::ShellDeny("laptop".into())));
}

// ---- rows and cards (owner request 2026-12-06): one sentence, groups of rows with one control each, a card per paired computer and per request ---------

#[test]
fn the_pages_are_tiles_groups_of_rows_and_checkboxes_with_no_key_letters_in_the_words() {
    let (_m, mut h) = on_with_laptop(&["debug"]);
    let l = h.record();
    for t in ["Paired", "Activity log", "Update", "Config"] {
        assert!(action_of(&l, t).is_some(), "{t}");
    }
    h.app.p.open(View::Config);
    let l = h.record();
    for g in ["Developer mode", "Switches (all off by default)"] {
        assert!(has_text(&l, g), "{g}");
    }
    // the heading of the group carries the switch, one control per row, no tap instruction and no checkbox drawn as text
    assert!(l.ops.iter().any(|o| matches!(o, iyakki_ui_sdk::list::Op::Hit(_, hh) if hh.name == "Developer mode" && hh.role == iyakki_ui_sdk::canvas::Role::Switch)));
    for n in names(&l) {
        assert!(!n.contains("Tap to") && !n.contains("(tap") && !n.starts_with("[x]") && !n.starts_with("[ ]"), "{n}");
    }
    h.app.p.open(View::Computer("laptop".into()));
    let l = h.record();
    assert!(action_of(&l, "Revoke").is_some() && action_of(&l, "Disconnect").is_some());
    assert!(action_of(&l, "Remove this computer").is_none(), "Revoke is the one removing button");
}

#[test]
fn the_page_does_not_overlap_or_leave_the_screen_at_three_sizes_and_text_1x_and_3x() {
    for size in [(1280u32, 720u32), (800, 480), (360, 740)] {
        for scale in [1.0f32, 3.0] {
            let m = MemDeveloper::new();
            m.edit(|s| {
                s.on = true;
                s.status_text = "on (port 7700)".into();
            });
            m.pair("laptop", &["debug", "files"]);
            let mut h = host(DeveloperPanel::new(Box::new(m)), size);
            h.text_scale = scale;
            h.resize(size.0 as f32, size.1 as f32);
            for v in [View::Home, View::Paired, View::Computer("laptop".into()), View::Config, View::Log, View::Update] {
                h.app.p.open(v);
                let l = h.record();
                iyakki_settings_panel::cardcheck::assert_laid_out(&l, size, "developer", 100);
            }
        }
    }
}

#[test]
fn tab_and_f6_walk_the_buttons_in_the_order_they_are_drawn() {
    let m = MemDeveloper::new();
    m.edit(|s| {
        s.on = true;
        s.status_text = "on (port 7700)".into();
    });
    m.pair("laptop", &["debug"]);
    m.pair("desk", &["files"]);
    let mut p = DeveloperPanel::new(Box::new(m));
    p.open(View::Paired);
    let order = iyakki_settings_panel::cardcheck::walk_order(p);
    let pos = |n: &str| order.iter().position(|x| x == n).unwrap_or_else(|| panic!("{n} not in the walk {order:?}"));
    assert!(pos("ADD") < pos("laptop") && pos("laptop") < pos("desk"), "{order:?}");
}

