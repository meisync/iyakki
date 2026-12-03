//! The VPN panel on the in-memory port: import from a file and from the clipboard (the text never shown, the clipboard cleared by the port), enable and
//! disable with the reason when it cannot connect, mode and filters checked before they are saved, the OpenVPN login in a secret field, delete after
//! asking, the privileged helper, who may change anything, a busy engine, and the page at five sizes at both text sizes and under a finger.

use super::kit_tests::*;
use crate::ports::*;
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
    assert!(has_text(&l, "Office [disabled, WireGuard, FULL]"), "{:?}", names(&l));
    assert!(has_text(&l, "Kill switch off: if the tunnel drops, traffic goes out directly."));
    press(&mut h, UiKey::Down);
    let l = h.record();
    assert!(has_text(&l, "Lab [disabled, WireGuard, HYBRID]") && has_text(&l, "2 filter rules (1 match whole addresses"));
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
    assert!(has_text(&h.record(), "Office [connected now"));
    press(&mut h, UiKey::Enter);
    assert!(!m.profiles()[0].enabled && status(&h).contains("Office is disabled: it is disconnected"));
    m.set_connect_error(Some("the server did not answer"));
    tap(&mut h, "Enable / Disable");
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
    tap(&mut h, "VPN helper on / off");
    assert_eq!(m.helper_on(), Some(false));
    m.set_helper_present(None);
    key(&mut h, 'h');
    assert!(status(&h).contains("There is no privileged VPN helper on this system."));
    key(&mut h, 'd');
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert!(m.profiles().is_empty() && status(&h).contains("Deleted Office."));
    assert!(has_text(&h.record(), "No profiles yet. Press i to import one."));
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
    at_every_size(&make, &["Import file", "Enable / Disable", "Delete"], Some('i'));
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
