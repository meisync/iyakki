//! The VPN panel on the in-memory port: import from a file and from the clipboard (the text never shown, the clipboard cleared by the port), enable and
//! disable with the reason when it cannot connect, mode and filters checked before they are saved, the OpenVPN login in a secret field, delete after
//! asking, the privileged helper, who may change anything, a busy engine, and the page at five sizes at both text sizes and under a finger.

use super::kit_tests::*;
use crate::ports::*;
use crate::cards::{control_name, menu_name, switch_name};
use crate::vpn::VpnPanel;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;

type H = iyakki_ui_sdk::host::Host<PanelApp<VpnPanel>>;

fn vpn() -> (MemVpn, H) {
    let m = MemVpn::new();
    m.put(MemVpn::office());
    let h = host(VpnPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn status(h: &H) -> String {
    h.app.p.status().map(|s| s.1.clone()).unwrap_or_default()
}

/// F-SDK-6301: the chosen VPN profile's connection log: the last 20 lines, a key or a password in a line is masked on the screen and in
/// the copy (a WireGuard `PrivateKey =` line and a `token:` value).
#[test]
fn the_chosen_profiles_last_log_lines_are_shown_copyable_and_never_a_secret() {
    let (m, mut h) = vpn();
    let id = m.profiles()[0].id.clone();
    let mut lines: Vec<String> = (1..=25).map(|n| format!("handshake {n} ok")).collect();
    lines.push("PrivateKey = yAnz5TF+lXXJte14tji3zlMNq+hd2rYUIgJBgB3fBmk=".into());
    lines.push("token: abc.def.ghi".into());
    m.set_log(&id, Some(lines));
    assert!(!has_text(&h.record(), "Connection log"), "the log is not permanently shown under the page");
    tap(&mut h, "Logs");
    let l = h.record();
    assert!(has_text(&l, "Connection log (the last 20 lines)"), "{:?}", names(&l));
    assert!(!has_text(&l, "handshake 7 ok") && has_text(&l, "handshake 8 ok") && has_text(&l, "handshake 25 ok"), "only the last 20 lines");
    assert!(!has_text(&l, "yAnz5TF") && !has_text(&l, "abc.def.ghi"), "no secret is drawn");
    tap(&mut h, "Copy log");
    let copied = m.clipboard().last().cloned().unwrap_or_default();
    assert!(copied.contains("handshake 25 ok") && !copied.contains("yAnz5TF") && !copied.contains("abc.def.ghi"), "{copied}");
}

/// F-SDK-6301 with the rule of F-SDK-7498: a VPN log the core did not serve says so, never "no lines".
#[test]
fn a_vpn_log_the_core_did_not_serve_is_said_and_can_be_read_again() {
    let (m, mut h) = vpn();
    let id = m.profiles()[0].id.clone();
    m.set_log(&id, None);
    tap(&mut h, "Logs");
    let l = h.record();
    assert!(has_text(&l, "Cannot read this log from the core") && !has_text(&l, "No log lines yet"));
    m.set_log(&id, Some(vec!["tunnel came up at 10:02".into()]));
    tap(&mut h, "Read the log again");
    assert!(status(&h).contains("The log is read again"), "{}", status(&h));
    assert!(has_text(&h.record(), "tunnel came up at 10:02"));
}

#[test]
fn the_panel_is_an_administrator_page_with_the_eight_tools_of_the_old_page() {
    let m = MemVpn::new();
    let p = VpnPanel::new(Box::new(m.clone()));
    assert_eq!((p.id(), p.port(), p.title().as_str()), ("vpn", "VpnPort", "VPN"));
    assert!(p.gate().admin_only);
    assert!(p.keywords().contains("wireguard") && p.keywords().contains("kill switch"));
    let t = p.tool_specs();
    assert_eq!(t.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["vpn_list", "vpn_status", "vpn_helper_status", "vpn_add", "vpn_enable", "vpn_disable", "vpn_delete", "vpn_helper_set"]);
    assert_eq!(t.iter().filter(|x| !x.ask).count(), 3, "three only look");
    assert_eq!(p.summary().unwrap(), "0 profiles, 0 connected");
}

#[test]
fn a_profile_is_listed_with_its_mode_and_never_a_key() {
    let (m, mut h) = vpn();
    let mut r = MemVpn::office();
    r.id = "v2".into();
    r.name = "Lab".into();
    r.hybrid = true;
    r.filters = "*.lab.example.org, 10.1.0.0/16".into();
    r.filter_count = 2;
    r.ignored_filters = 1;
    r.warnings = vec!["the profile also routes 0.0.0.0/0".into()];
    m.put(r);
    let l = h.record();
    assert!(has_text(&l, "Office") && has_text(&l, "WireGuard") && has_text(&l, "FULL") && has_text(&l, "disabled"), "{:?}", names(&l));
    assert!(!has_text(&l, "Kill switch off: if the tunnel drops"), "the details are folded until the card is opened");
    tap(&mut h, "Office");
    let l = h.record();
    assert!(has_text(&l, "Kill switch off: if the tunnel drops, traffic goes out directly."));
    assert!(has_text(&l, "Full sends all traffic through the VPN") && has_text(&l, "import the profile your provider gave you"), "the help uses the new words");
    tap(&mut h, "Lab");
    let l = h.record();
    assert!(has_text(&l, "HYBRID") && has_text(&l, "2 filter rules (1 match whole addresses"));
    assert!(has_text(&l, "Fail closed is off") && has_text(&l, "Note: the profile also routes 0.0.0.0/0."));
    assert!(!l.texts().iter().any(|t| t.contains("PrivateKey")), "no key on the page");
}

#[test]
fn importing_the_clipboard_names_the_profile_reads_the_text_unseen_and_clears_it() {
    let (m, mut h) = vpn();
    key(&mut h, 'p');
    assert!(!h.app.p.form_open(), "no text copied yet");
    assert!(status(&h).contains("Copy the profile text first"));
    m.set_clip(Some("[Interface]\nPrivateKey = secret\n"));
    key(&mut h, 'p');
    assert!(h.app.p.form_open());
    assert!(!has_text(&h.record(), "secret"), "the copied text is never on the screen");
    fill(&mut h, &[F::T("Home")]);
    assert_eq!(m.profiles().len(), 2);
    assert_eq!(m.profiles()[1].name, "Home");
    assert!(status(&h).contains("Imported \u{201c}Home\u{201d}") && status(&h).contains("removed from the clipboard history"));
    assert_eq!(m.imported(), vec![("Home".to_string(), VpnSource::Clipboard)]);
    assert!(!m.can_paste(), "the port cleared the clipboard");
}

#[test]
fn importing_a_file_checks_the_name_and_the_path_before_and_after_the_port() {
    let (m, mut h) = vpn();
    key(&mut h, 'i');
    fill(&mut h, &[F::T("Office 2"), F::S]);
    assert!(h.app.p.form_open() && status(&h).contains("Choose the profile file"), "{}", status(&h));
    // the form is still open: type the path
    fill(&mut h, &[F::S, F::T("/media/stick/office.txt")]);
    assert!(h.app.p.form_open() && status(&h).contains("not a profile file"), "{}", status(&h));
    assert_eq!(m.profiles().len(), 1);
    press(&mut h, UiKey::Esc);
    key(&mut h, 'i');
    fill(&mut h, &[F::T("Office 2"), F::T("/media/stick/office.conf")]);
    assert!(!h.app.p.form_open());
    assert_eq!(m.imported(), vec![("Office 2".to_string(), VpnSource::File("/media/stick/office.conf".to_string()))]);
    assert!(status(&h).contains("Imported \u{201c}Office 2\u{201d}"));
}

#[test]
fn enable_and_disable_say_what_happens_and_a_failure_to_connect_is_said_in_words() {
    let (m, mut h) = vpn();
    key(&mut h, 'x');
    assert!(m.profiles()[0].enabled && h.app.p.status().unwrap().0);
    assert!(status(&h).contains("Office is enabled: it connects now"));
    assert!(has_text(&h.record(), "connected now"));
    press(&mut h, UiKey::Enter);
    assert!(!m.profiles()[0].enabled && status(&h).contains("Office is disabled: it is disconnected"));
    m.set_connect_error(Some("the server did not answer"));
    tap(&mut h, &switch_name("Office"));
    assert!(!h.app.p.status().unwrap().0 && status(&h).contains("Office is enabled but not connected: the server did not answer"), "{}", status(&h));
    assert!(has_text(&h.record(), "the server did not answer"), "the reason is on the page");
    let log: Vec<String> = m.audit_log().into_iter().map(|(a, _)| a).collect();
    assert_eq!(log, ["vpn.enable", "vpn.disable", "vpn.enable"]);
}

#[test]
fn mode_and_filters_are_validated_and_saved() {
    let (m, mut h) = vpn();
    // FULL with filters is refused and the form stays
    key(&mut h, 'm');
    fill(&mut h, &[F::S, F::S, F::S, F::T("*.corp.example.com")]);
    assert!(h.app.p.form_open() && status(&h).contains("Filters belong to HYBRID mode"), "{}", status(&h));
    // HYBRID with filters
    press(&mut h, UiKey::Esc);
    key(&mut h, 'm');
    fill(&mut h, &[F::C(1), F::S, F::S, F::T("*.corp.example.com, 203.0.113.0/24")]);
    let p = &m.profiles()[0];
    assert!(p.hybrid && p.filter_count == 2 && p.fail_closed, "fail closed is the default answer (On)");
    assert!(status(&h).contains("Office: HYBRID. It takes effect when you enable it."));
    key(&mut h, 'm');
    assert_eq!(h.app.p.form().unwrap().value(3), "*.corp.example.com, 203.0.113.0/24", "the form starts from what is saved");
}

#[test]
fn an_openvpn_login_is_typed_into_a_secret_field_and_only_its_length_reaches_the_port() {
    let (m, mut h) = vpn();
    key(&mut h, 'l');
    assert!(!h.app.p.form_open() && status(&h).contains("does not ask for a user name and password"));
    let mut r = MemVpn::office();
    r.id = "v9".into();
    r.name = "Client".into();
    r.kind = "OpenVPN".into();
    r.needs_login = true;
    m.put(r);
    press(&mut h, UiKey::Down);
    key(&mut h, 'l');
    assert!(h.app.p.form_open());
    press(&mut h, UiKey::Esc);
    tap(&mut h, &control_name("Login", "Client"));
    assert!(h.app.p.form_open(), "the card's own Login button");
    fill(&mut h, &[F::T("maria"), F::T("hunter2hunter2")]);
    assert!(!h.app.p.form_open());
    assert_eq!(m.logins(), vec![("v9".to_string(), "maria:14 chars".to_string())]);
    assert!(status(&h).contains("The login is kept in your vault."));
    assert!(!has_text(&h.record(), "hunter2"), "the password is nowhere on the page");
}

#[test]
fn delete_asks_first_and_retry_and_the_helper_work() {
    let (m, mut h) = vpn();
    key(&mut h, 'd');
    assert!(h.app.p.asking() && h.app.p.question().unwrap().contains("the profile and its keys in your vault are removed"));
    press(&mut h, UiKey::Esc);
    assert_eq!(m.profiles().len(), 1);
    key(&mut h, 'r');
    assert_eq!(m.retries(), vec!["v1".to_string()]);
    key(&mut h, 'h');
    assert_eq!(m.helper_on(), Some(true));
    assert!(status(&h).contains("The privileged VPN helper is on") && status(&h).contains("adds no protection yet"));
    tap(&mut h, "Privileged VPN helper");
    assert_eq!(m.helper_on(), Some(false));
    m.set_helper_present(None);
    key(&mut h, 'h');
    assert!(status(&h).contains("There is no privileged VPN helper on this system."));
    key(&mut h, 'd');
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert!(m.profiles().is_empty() && status(&h).contains("Deleted Office."));
    assert!(has_text(&h.record(), "No VPN profiles yet. Press + Add to import one."));
}

#[test]
fn someone_who_is_not_an_administrator_is_refused_and_nothing_is_changed() {
    let (m, mut h) = vpn();
    m.set_admin(false);
    m.set_clip(Some("x"));
    for c in ['i', 'p', 'x', 'm', 'd', 'l', 'r', 'h'] {
        key(&mut h, c);
        assert!(status(&h).contains("Only an administrator can change the VPN."), "{c}: {}", status(&h));
        assert!(!h.app.p.form_open() && !h.app.p.asking(), "{c}");
    }
    assert!(!m.profiles()[0].enabled && m.audit_log().is_empty() && m.retries().is_empty() && m.helper_on() == Some(false));
}

#[test]
fn a_busy_engine_is_said_in_the_reply_and_on_the_page() {
    let (m, mut h) = vpn();
    m.set_busy(Some("The VPN manager is busy: try again in a moment."));
    assert!(has_text(&h.record(), "The VPN manager is busy"));
    key(&mut h, 'x');
    assert!(!h.app.p.status().unwrap().0 && status(&h).contains("The VPN manager is busy"));
    assert!(!m.profiles()[0].enabled);
}

#[test]
fn the_profiles_are_looked_at_every_two_seconds_and_esc_leaves() {
    let (m, mut h) = vpn();
    h.tick(10);
    h.tick(1900);
    assert_eq!(m.ticks(), 1);
    h.tick(2100);
    assert_eq!(m.ticks(), 2);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn the_page_draws_at_five_sizes_and_both_text_sizes_and_every_control_answers_a_finger() {
    let make = || {
        let m = MemVpn::new();
        m.put(MemVpn::office());
        VpnPanel::new(Box::new(m))
    };
    at_every_size(&make, &["+ Add", "Logs", "Office", "VPN settings"], Some('i'));
    touchable(&make);
}

#[test]
fn the_login_password_travels_as_a_secret_that_is_never_shown_and_is_empty_when_nothing_was_typed() {
    let s = crate::ports::Secret::new("hunter2");
    assert_eq!(format!("{s:?}"), "Secret(****)", "a Debug text never holds the password");
    assert_eq!((s.chars(), s.is_empty(), s.expose()), (7, false, "hunter2"));
    assert!(crate::ports::Secret::new("").is_empty());
}

// ---- F-SDK-2900 (lane W4-W2, 2026-12-02, test first): the page runs its own tools ----

#[test]
fn the_vpn_tools_list_the_profiles_say_the_state_and_switch_or_remove_one_through_the_port_that_audits() {
    let (m, mut h) = vpn();
    let p = &mut h.app.p;
    assert!(p.runs_tools());
    let said = p.run_tool("vpn_list", "{}").unwrap();
    assert!(said.contains("Office") && said.contains("WireGuard") && said.contains("disabled") && said.contains("vpn.example.org:51820"), "{said}");
    assert!(!said.to_lowercase().contains("privatekey"), "never a key");
    assert!(p.run_tool("vpn_status", "{}").unwrap().contains("No VPN is connected"));
    assert!(p.run_tool("vpn_helper_status", "{}").unwrap().contains("off"));
    p.run_tool("vpn_enable", r#"{"id":"v1"}"#).unwrap();
    assert!(m.profiles()[0].enabled);
    assert!(m.audit_log().contains(&("vpn.enable".to_string(), "Office".to_string())), "the port audits it, as for the key: {:?}", m.audit_log());
    assert!(p.run_tool("vpn_status", "{}").unwrap().contains("Connected: Office"));
    assert!(p.run_tool("vpn_enable", r#"{"id":"v1"}"#).unwrap().contains("already"), "the state it already has changes nothing");
    p.run_tool("vpn_disable", r#"{"id":"v1"}"#).unwrap();
    assert!(!m.profiles()[0].enabled);
    m.set_connect_error(Some("no route to the server"));
    assert!(p.run_tool("vpn_enable", r#"{"id":"v1"}"#).unwrap_err().contains("no route to the server"), "an enabled profile that cannot connect says why, as an error");
    m.set_connect_error(None);
    assert!(p.run_tool("vpn_enable", r#"{"id":"nope"}"#).unwrap_err().contains("gone"));
    assert!(p.run_tool("vpn_enable", "{}").is_err());
    p.run_tool("vpn_helper_set", r#"{"on":true}"#).unwrap();
    assert!(p.run_tool("vpn_helper_status", "{}").unwrap().contains("on"));
    p.run_tool("vpn_add", r#"{"name":"Home","path":"/home/x/home.conf"}"#).unwrap();
    assert_eq!(m.profiles().len(), 2);
    assert!(p.run_tool("vpn_add", r#"{"name":"Bad","path":"/home/x/notes.txt"}"#).is_err());
    assert!(p.run_tool("vpn_delete", r#"{"id":"v2"}"#).unwrap().contains("Home"));
    assert_eq!(m.profiles().len(), 1);
    m.set_admin(false);
    assert!(p.run_tool("vpn_enable", r#"{"id":"v1"}"#).unwrap_err().contains("administrator"));
    assert!(p.run_tool("vpn_list", "{}").is_ok(), "a reading is for everyone the page is for");
}


// ---- the card page (owner request 2026-12-05): the controls sit on the card of the profile they act on ----

fn two() -> (MemVpn, H) {
    let (m, h) = vpn();
    let mut r = MemVpn::office();
    r.id = "v2".into();
    r.name = "Lab".into();
    r.kind = "OpenVPN".into();
    r.needs_login = true;
    m.put(r);
    (m, h)
}

#[test]
fn the_page_has_add_at_the_left_logs_at_the_right_and_one_card_per_profile_with_no_global_toolbar() {
    let (_m, mut h) = two();
    let l = h.record();
    let rect = |name: &str| l.ops.iter().find_map(|o| if let iyakki_ui_sdk::list::Op::Hit(r, x) = o { (x.name == name).then_some(*r) } else { None }).unwrap_or_else(|| panic!("no {name}: {:?}", names(&l)));
    assert!(rect("+ Add").x < rect("Logs").x, "Add at the left, Logs at the right");
    assert!(rect("Office").y < rect("Lab").y, "one card under the other");
    for old in ["Enable / Disable", "Import file", "Import clipboard", "Delete", "Retry", "Mode and filters", "Login"] {
        assert!(action_of(&l, old).is_none(), "{old} is not a loose button any more");
    }
    assert!(action_of(&l, &switch_name("Office")).is_some() && action_of(&l, &switch_name("Lab")).is_some(), "a switch on each card");
    assert!(action_of(&l, &control_name("Mode and filters", "Lab")).is_some() && action_of(&l, &control_name("Login", "Lab")).is_some());
    assert!(action_of(&l, &control_name("Login", "Office")).is_none(), "Login only on a card that needs one");
    assert!(action_of(&l, &menu_name("Office")).is_some());
}

#[test]
fn every_switch_acts_on_its_own_card_two_profiles_at_once() {
    let (m, mut h) = two();
    // the focus is on the first card, the tap is on the second: the second changes
    tap(&mut h, &switch_name("Lab"));
    let rows = m.profiles();
    assert!(!rows[0].enabled && rows[1].enabled, "{:?}", rows.iter().map(|r| r.enabled).collect::<Vec<_>>());
    tap(&mut h, &switch_name("Office"));
    assert!(m.profiles()[0].enabled && m.profiles()[1].enabled, "both on at once");
    tap(&mut h, &switch_name("Lab"));
    assert!(m.profiles()[0].enabled && !m.profiles()[1].enabled);
    let log: Vec<(String, String)> = m.audit_log();
    assert_eq!(log.iter().map(|(a, d)| format!("{a}:{d}")).collect::<Vec<_>>(), ["vpn.enable:Lab", "vpn.enable:Office", "vpn.disable:Lab"]);
}

#[test]
fn the_cards_own_buttons_act_on_that_card_retry_mode_and_login() {
    let (m, mut h) = two();
    m.set_connect_error(Some("the server did not answer"));
    tap(&mut h, &switch_name("Lab"));
    tap(&mut h, &control_name("Retry", "Lab"));
    assert_eq!(m.retries(), vec!["v2".to_string()], "retry went to Lab, not to the focused Office");
    tap(&mut h, &control_name("Mode and filters", "Lab"));
    assert!(h.app.p.form_open() && h.app.p.form().unwrap().title.contains("Lab"));
    press(&mut h, UiKey::Esc);
    tap(&mut h, &control_name("Login", "Lab"));
    fill(&mut h, &[F::T("maria"), F::T("pw-pw-pw")]);
    assert_eq!(m.logins()[0].0, "v2");
    assert!(action_of(&h.record(), &control_name("Retry", "Office")).is_none(), "a disabled profile has no Retry");
}

#[test]
fn the_menu_holds_delete_and_copy_log_and_acts_on_its_own_card() {
    let (m, mut h) = two();
    let id = m.profiles()[1].id.clone();
    m.set_log(&id, Some(vec!["lab line 1".into()]));
    assert!(action_of(&h.record(), &control_name("Delete", "Lab")).is_none(), "closed menu shows nothing");
    tap(&mut h, &menu_name("Lab"));
    assert!(action_of(&h.record(), &control_name("Delete", "Office")).is_none(), "only Lab's menu is open");
    tap(&mut h, &control_name("Copy log", "Lab"));
    assert!(m.clipboard().last().is_some_and(|c| c.contains("lab line 1")), "{:?}", m.clipboard());
    tap(&mut h, &menu_name("Lab"));
    tap(&mut h, &control_name("Delete", "Lab"));
    assert!(h.app.p.asking() && h.app.p.question().unwrap().contains("Lab") && h.app.p.question().unwrap().contains("the profile and its keys in your vault are removed"));
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert_eq!(m.profiles().iter().map(|r| r.name.clone()).collect::<Vec<_>>(), ["Office"]);
}

#[test]
fn touching_a_card_opens_and_closes_its_details_and_the_keys_do_the_same() {
    let (_m, mut h) = two();
    assert!(!has_text(&h.record(), "Kill switch off"));
    tap(&mut h, "Lab");
    assert!(has_text(&h.record(), "Kill switch off") && has_text(&h.record(), "WireGuard, server vpn.example.org"));
    tap(&mut h, "Lab");
    assert!(!has_text(&h.record(), "Kill switch off"));
    press(&mut h, UiKey::Right);
    assert!(has_text(&h.record(), "Kill switch off"));
    press(&mut h, UiKey::Left);
    assert!(!has_text(&h.record(), "Kill switch off"));
}

#[test]
fn the_keys_move_between_cards_and_space_or_enter_switch_the_focused_one() {
    let (m, mut h) = two();
    press(&mut h, UiKey::Down);
    assert_eq!(h.app.p.selected(), 1);
    press(&mut h, UiKey::Char(' '));
    assert!(!m.profiles()[0].enabled && m.profiles()[1].enabled);
    press(&mut h, UiKey::Up);
    press(&mut h, UiKey::Enter);
    assert!(m.profiles()[0].enabled);
}

#[test]
fn add_opens_a_choice_logs_a_pane_and_esc_closes_them_before_it_leaves() {
    let (m, mut h) = two();
    assert!(action_of(&h.record(), "Import file").is_none());
    tap(&mut h, "+ Add");
    assert!(action_of(&h.record(), "Import clipboard").is_some());
    tap(&mut h, "Import file");
    assert!(h.app.p.form_open());
    press(&mut h, UiKey::Esc);
    m.set_clip(Some("[Interface]\nPrivateKey = secret\n"));
    tap(&mut h, "+ Add");
    tap(&mut h, "Import clipboard");
    assert!(h.app.p.form_open() && !has_text(&h.record(), "secret"));
    press(&mut h, UiKey::Esc);
    assert!(action_of(&h.record(), "Import file").is_none(), "the choice closed after a pick");
    // the logs of all the profiles, each under its name
    let ids: Vec<String> = m.profiles().iter().map(|r| r.id.clone()).collect();
    m.set_log(&ids[0], Some(vec!["office says hi".into()]));
    m.set_log(&ids[1], Some(vec!["lab says hi".into()]));
    tap(&mut h, "Logs");
    let l = h.record();
    assert!(has_text(&l, "office says hi") && has_text(&l, "lab says hi") && action_of(&l, &switch_name("Office")).is_none());
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay, "Esc closes the logs first");
    assert!(action_of(&h.record(), &switch_name("Office")).is_some());
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn the_helper_and_the_kill_switch_words_live_in_a_vpn_settings_area_at_the_bottom() {
    let (m, mut h) = two();
    let l = h.record();
    assert!(has_text(&l, "VPN settings") && has_text(&l, "Privileged VPN helper") && has_text(&l, "Set the kill switch per profile under Mode and filters"));
    let y = |t: &str| l.ops.iter().find_map(|o| if let iyakki_ui_sdk::list::Op::Hit(r, x) = o { x.name.contains(t).then_some(r.y) } else { None }).unwrap();
    assert!(y("VPN settings") > y("Lab"), "below the cards");
    tap(&mut h, "Privileged VPN helper");
    assert_eq!(m.helper_on(), Some(true));
}

#[test]
fn the_state_is_words_with_a_sign_and_the_empty_page_says_what_to_press() {
    let (m, mut h) = two();
    tap(&mut h, &switch_name("Office"));
    let l = h.record();
    assert!(l.texts().iter().any(|t| t.contains('\u{25cf}') || t.contains('\u{25d0}')) && l.texts().iter().any(|t| t.contains('\u{25cb}')), "a sign before the words, not colour alone: {:?}", l.texts());
    m.set_connect_error(Some("the server did not answer"));
    tap(&mut h, &switch_name("Lab"));
    assert!(has_text(&h.record(), "the server did not answer"), "the reason is on the card without opening it");
}

#[test]
fn the_cards_fit_at_360_wide_and_at_three_times_the_text_and_every_control_is_a_finger_target() {
    let make = || {
        let m = MemVpn::new();
        m.put(MemVpn::office());
        let mut r = MemVpn::office();
        r.id = "v2".into();
        r.name = "A fairly long profile name for a phone".into();
        r.needs_login = true;
        r.state = LinkState::Connected("46 s".into());
        r.status_line = "connected 46 s".into();
        r.traffic = Some("received 1.2 MB, sent 300 KB".into());
        m.put(r);
        VpnPanel::new(Box::new(m))
    };
    for size in [(360, 740), (800, 480), (1280, 720)] {
        for scale in [1.0, 3.0] {
            let mut h = scaled(make(), size, scale);
            let l = h.record();
            assert!(has_text(&l, "A fairly long profile name") && big_enough(&l), "{size:?} {scale}x");
            tap(&mut h, &menu_name("Office"));
            tap(&mut h, "A fairly long profile name for a phone");
            let l = h.record();
            assert!(big_enough(&l) && has_text(&l, "received 1.2 MB"), "{size:?} {scale}x expanded with the menu open");
            for o in &l.ops {
                if let iyakki_ui_sdk::list::Op::Hit(r, x) = o {
                    if x.action != 0 {
                        assert!(r.x >= -0.5 && r.x + r.w <= size.0 as f32 + 0.5, "{size:?} {scale}x: {} runs off the side", x.name);
                    }
                }
            }
        }
    }
    touchable(&make);
}

// ---- the rows style (docs/development/UX-SETTINGS-AUDIT-2026-12-03.md): lane set-b, test first 2026-12-06 ----

#[test]
fn the_vpn_settings_are_one_group_of_rows_with_the_helper_as_a_switch_and_no_long_paragraph() {
    let (m, mut h) = two();
    let l = h.record();
    assert!(names(&l).iter().any(|n| n == "Privileged VPN helper"), "{:?}", names(&l));
    assert!(!names(&l).iter().any(|n| n == "VPN helper on / off"), "no loose button");
    assert!(!has_text(&l, "OpenVPN files are saved, but you must download its program to connect"), "the long paragraph is gone");
    assert!(!has_text(&l, "Keys and passwords stay in this computer's vault; nothing is sent anywhere. Full:"), "{:?}", l.texts());
    tap(&mut h, "Privileged VPN helper");
    assert_eq!(m.helper_on(), Some(true));
}
