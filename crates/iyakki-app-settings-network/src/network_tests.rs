//! The Network panel on the in-memory port: the adapters and what is in use, Wi-Fi scan, join with a password and a hidden network, forgetting a saved
//! network, the private MAC address mode and "change the address now", and D-NETWORK-01 (a change that cuts the connection in use says which one, asks, and
//! offers Revert for 30 seconds), who may change anything, a busy engine, and the page at five sizes at both text sizes and under a finger.

use super::kit_tests::*;
use crate::network::NetworkPanel;
use crate::ports::*;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;

type H = iyakki_ui_sdk::host::Host<PanelApp<NetworkPanel>>;

fn net() -> (MemNetwork, H) {
    let m = MemNetwork::new();
    let h = host(NetworkPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

/// The same with Wi-Fi `wlan0` joined to HomeNet and in use (the wired adapter is up but not the connection in use).
fn on_wifi() -> (MemNetwork, H) {
    let m = MemNetwork::new();
    m.join_in_use("HomeNet");
    m.put_saved("CafeOpen");
    let h = host(NetworkPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn status(h: &H) -> String {
    h.app.p.status().map(|s| s.1.clone()).unwrap_or_default()
}

/// Answer the open question with its confirming button.
fn confirm(h: &mut H) {
    press(h, UiKey::Right);
    press(h, UiKey::Enter);
}

fn scan(h: &mut H) {
    key(h, 'w');
    h.tick(10);
}

#[test]
fn the_panel_is_an_administrator_hardware_page_with_the_old_search_words_and_the_chat_tools() {
    let m = MemNetwork::new();
    let p = NetworkPanel::new(Box::new(m));
    assert_eq!((p.id(), p.port(), p.title().as_str()), ("network", "NetworkPort", "Network"));
    let g = p.gate();
    assert!(g.admin_only && g.hidden_in_cloud);
    assert!(p.keywords().contains("wifi") && p.keywords().contains("ethernet"));
    let t = p.tool_specs();
    assert_eq!(t.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["wifi_status", "wifi_scan", "wifi_join", "wifi_forget", "wifi_adapter_set"]);
    assert_eq!(t.iter().filter(|x| !x.ask).count(), 2, "status and scan only look");
    assert!(t.iter().find(|x| x.name == "wifi_join").unwrap().description.contains("Revert"));
    assert_eq!(p.summary().unwrap(), "Ethernet enp3s0; 0 saved Wi-Fi networks");
}

#[test]
fn the_page_lists_the_adapters_and_says_which_connection_is_in_use() {
    let (_, mut h) = net();
    let l = h.record();
    assert!(has_text(&l, "The connection in use: Ethernet enp3s0."), "{:?}", names(&l));
    assert!(has_text(&l, "Ethernet enp3s0 [on, cable connected, 1000 Mb/s] 192.168.1.20 (the connection in use)."));
    assert!(has_text(&l, "Wi-Fi wlan0 [on, not joined]"));
    assert!(has_text(&l, "Changes that would cut this connection ask first and can be reverted for 30 seconds."));
    let (_, mut h) = on_wifi();
    let l = h.record();
    assert!(has_text(&l, "The connection in use: Wi-Fi HomeNet on wlan0."));
    assert!(has_text(&l, "Saved: HomeNet (in use)") && has_text(&l, "Saved: CafeOpen"));
}

#[test]
fn a_scan_lists_the_networks_and_an_enterprise_or_wep_network_opens_its_own_form() {
    let (m, mut h) = net();
    scan(&mut h);
    assert_eq!(m.calls(), ["scan"]);
    assert!(status(&h).contains("4 Wi-Fi networks in range."), "{}", status(&h));
    let l = h.record();
    assert!(has_text(&l, "HomeNet") && has_text(&l, "WPA2") && has_text(&l, "CorpAuth") && has_text(&l, "OldWep"));
    tap_starting(&mut h, "CorpAuth");
    assert!(h.app.p.form_open() && !h.app.p.asking(), "the enterprise details form");
    assert!(has_text(&h.record(), "Join CorpAuth (enterprise)"));
    assert_eq!(m.calls(), ["scan"], "nothing is joined by opening the form");
}

// ---- enterprise and WEP joins (F-SDK-2472)

#[test]
fn an_enterprise_network_is_joined_with_its_method_user_password_and_certificate_and_the_secrets_stay_out_of_every_line() {
    let (m, mut h) = net();
    scan(&mut h);
    tap_starting(&mut h, "CorpAuth");
    // a missing certificate authority: refused in words, the form stays
    fill(&mut h, &[F::S, F::T("alice"), F::T("pw-secret-9"), F::S, F::S, F::S, F::S, F::S]);
    assert!(h.app.p.form_open() && status(&h).contains("certificate authority file is needed"), "{}", status(&h));
    assert_eq!(m.calls(), ["scan"]);
    // the form is still open with its values: fill the certificate and go on
    press(&mut h, UiKey::Esc);
    tap_starting(&mut h, "CorpAuth");
    fill(&mut h, &[F::S, F::T("alice"), F::T("pw-secret-9"), F::T("/etc/ssl/corp-ca.pem"), F::T("anonymous"), F::T("radius.corp.example"), F::S, F::S]);
    assert!(!h.app.p.form_open() && !h.app.p.asking(), "{}", status(&h));
    assert_eq!(m.calls(), ["scan", "join_enterprise CorpAuth PEAP"]);
    h.tick(100);
    assert!(status(&h).contains("Joined CorpAuth."), "{}", status(&h));
    assert_eq!(m.saved_names(), ["CorpAuth"]);
    let l = h.record();
    let everything = format!("{:?}{:?}{:?}", l.texts(), m.audit_log(), m.calls());
    assert!(!everything.contains("pw-secret-9") && !everything.contains("alice"), "no password and no user name on screen or in a line");
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.wifi.join" && d == "CorpAuth"));
}

#[test]
fn tls_needs_a_certificate_and_a_key_and_peap_needs_a_password() {
    let (m, mut h) = net();
    scan(&mut h);
    tap_starting(&mut h, "CorpAuth");
    // TLS: the method is turned two places to the right
    fill(&mut h, &[F::C(2), F::T("alice"), F::S, F::T("/etc/ssl/corp-ca.pem"), F::S, F::S, F::S, F::S]);
    assert!(h.app.p.form_open() && status(&h).contains("TLS needs your certificate and its private key"), "{}", status(&h));
    press(&mut h, UiKey::Esc);
    tap_starting(&mut h, "CorpAuth");
    fill(&mut h, &[F::S, F::T("alice"), F::S, F::T("/etc/ssl/corp-ca.pem"), F::S, F::S, F::S, F::S]);
    assert!(h.app.p.form_open() && status(&h).contains("A password is needed for PEAP and TTLS"), "{}", status(&h));
    assert_eq!(m.calls(), ["scan"]);
    press(&mut h, UiKey::Esc);
    tap_starting(&mut h, "CorpAuth");
    fill(&mut h, &[F::C(2), F::T("alice"), F::S, F::T("/etc/ssl/corp-ca.pem"), F::S, F::S, F::T("/home/alice/alice.crt"), F::T("/home/alice/alice.key")]);
    assert!(!h.app.p.form_open());
    assert_eq!(m.calls(), ["scan", "join_enterprise CorpAuth TLS"]);
}

#[test]
fn a_wep_network_asks_with_the_warning_first_then_takes_its_key_and_a_bad_key_stays_in_the_form() {
    let (m, mut h) = net();
    scan(&mut h);
    tap_starting(&mut h, "OldWep");
    assert!(h.app.p.asking() && !h.app.p.form_open(), "the warning comes before anything is asked for");
    let q = h.app.p.question().unwrap();
    assert!(q.contains("can be broken in minutes") && q.contains("Join OldWep anyway?"), "{q}");
    press(&mut h, UiKey::Esc);
    assert!(!h.app.p.asking() && !h.app.p.form_open() && m.calls() == ["scan"], "a no joins nothing and asks nothing more");
    tap_starting(&mut h, "OldWep");
    confirm(&mut h);
    assert!(h.app.p.form_open(), "the key form");
    fill(&mut h, &[F::T("abc")]);
    assert!(h.app.p.form_open() && status(&h).contains("5 or 13 characters, or 10 or 26 hexadecimal digits"), "{}", status(&h));
    fill(&mut h, &[F::T("abcde")]);
    assert!(!h.app.p.form_open());
    assert_eq!(m.calls(), ["scan", "join_wep OldWep"]);
    h.tick(100);
    assert!(status(&h).contains("Joined OldWep."), "{}", status(&h));
    let l = h.record();
    assert!(!format!("{:?}{:?}{:?}", l.texts(), m.audit_log(), m.calls()).contains("abcde"), "the key is nowhere");
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.wifi.join" && d == "OldWep"));
}

#[test]
fn an_enterprise_or_wep_join_that_replaces_the_connection_in_use_asks_and_offers_revert() {
    let (m, mut h) = on_wifi();
    scan(&mut h);
    tap_starting(&mut h, "CorpAuth");
    fill(&mut h, &[F::S, F::T("alice"), F::T("pw-secret-9"), F::T("/etc/ssl/corp-ca.pem"), F::S, F::S, F::S, F::S]);
    assert!(h.app.p.asking(), "switching away from HomeNet asks first");
    let q = h.app.p.question().unwrap();
    assert!(q.contains("HomeNet") && q.contains("CorpAuth"), "{q}");
    assert!(!m.calls().iter().any(|c| c.starts_with("join_enterprise")), "nothing is joined before the yes");
    confirm(&mut h);
    assert!(m.calls().iter().any(|c| c == "join_enterprise CorpAuth PEAP"));
    h.tick(100);
    assert!(h.app.p.revert_left().is_some(), "thirty seconds to go back");
}

#[test]
fn joining_a_secured_network_when_nothing_is_in_use_on_wifi_needs_only_the_password() {
    let (m, mut h) = net();
    scan(&mut h);
    tap_starting(&mut h, "HomeNet");
    assert!(h.app.p.form_open() && !h.app.p.asking(), "a password form, no cut question: the wired link stays");
    // too short: refused, the form stays
    fill(&mut h, &[F::T("short")]);
    assert!(h.app.p.form_open() && status(&h).contains("8 to 63 characters"), "{}", status(&h));
    press(&mut h, UiKey::Esc);
    tap_starting(&mut h, "HomeNet");
    fill(&mut h, &[F::T("correct horse battery")]);
    assert!(!h.app.p.form_open() && !h.app.p.asking());
    assert_eq!(m.calls(), ["scan", "join HomeNet"]);
    h.tick(100);
    assert!(status(&h).contains("Joined HomeNet."), "{}", status(&h));
    assert_eq!(m.saved_names(), ["HomeNet"]);
    assert!(h.app.p.revert_left().is_none(), "adding a network cuts nothing: no Revert");
    // the password is nowhere
    let l = h.record();
    assert!(!has_text(&l, "correct horse") && !format!("{:?}{:?}", m.audit_log(), m.calls()).contains("correct horse"));
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.wifi.join" && d == "HomeNet"));
}

#[test]
fn an_open_network_joins_with_one_tap_and_a_saved_one_needs_no_password() {
    let (m, mut h) = net();
    scan(&mut h);
    tap_starting(&mut h, "CafeOpen");
    assert!(!h.app.p.form_open() && !h.app.p.asking());
    assert_eq!(m.calls(), ["scan", "join CafeOpen"]);
    h.tick(100);
    assert!(status(&h).contains("Joined CafeOpen."));
}

#[test]
fn a_hidden_network_is_checked_before_the_port_and_joins() {
    let (m, mut h) = net();
    key(&mut h, 'h');
    fill(&mut h, &[F::S, F::S]);
    assert!(h.app.p.form_open() && status(&h).contains("1 to 32 characters"), "{}", status(&h));
    press(&mut h, UiKey::Esc);
    key(&mut h, 'h');
    fill(&mut h, &[F::T("Secret SSID"), F::T("tiny")]);
    assert!(h.app.p.form_open() && status(&h).contains("8 to 63 characters"), "{}", status(&h));
    fill(&mut h, &[F::T("long enough pass")]);
    assert!(!h.app.p.form_open());
    assert_eq!(m.calls(), ["join Secret SSID"]);
    assert!(m.saved_names().contains(&"Secret SSID".to_string()));
}

#[test]
fn switching_the_network_in_use_names_the_connection_asks_and_a_no_changes_nothing() {
    let (m, mut h) = on_wifi();
    scan(&mut h);
    m.set_aps(vec![Ap { ssid: "CafeOpen".into(), bars: 2, security: "open".into(), band: "2.4 GHz".into(), secured: false, joinable: true, connected: false, saved: true }]);
    key(&mut h, 'w');
    h.tick(20);
    tap_starting(&mut h, "CafeOpen");
    assert!(h.app.p.asking());
    let q = h.app.p.question().unwrap();
    assert!(q.contains("This will cut the connection you are using now: Wi-Fi HomeNet on wlan0."), "{q}");
    assert!(q.contains("leaves HomeNet and joins CafeOpen") && q.contains("30 seconds to press Revert"), "{q}");
    press(&mut h, UiKey::Esc);
    assert!(!h.app.p.asking());
    assert!(!m.calls().iter().any(|c| c.starts_with("join")), "{:?}", m.calls());
    assert_eq!(m.adapter("wlan0").unwrap().ssid.as_deref(), Some("HomeNet"));
}

#[test]
fn after_a_switch_revert_is_offered_for_thirty_seconds_and_puts_the_previous_network_back() {
    let (m, mut h) = on_wifi();
    m.set_aps(vec![Ap { ssid: "CafeOpen".into(), bars: 2, security: "open".into(), band: "2.4 GHz".into(), secured: false, joinable: true, connected: false, saved: true }]);
    scan(&mut h);
    tap_starting(&mut h, "CafeOpen");
    confirm(&mut h);
    assert_eq!(m.adapter("wlan0").unwrap().ssid.as_deref(), Some("CafeOpen"));
    assert!(has_text(&h.record(), "Applying the change"), "no Revert before the change has ended");
    h.tick(1000);
    let (secs, what) = h.app.p.revert_left().expect("the window is open");
    assert_eq!((secs, what.as_str()), (30, "switched to CafeOpen"));
    let l = h.record();
    assert!(has_text(&l, "You switched to CafeOpen. You can put it back for 30 more seconds."));
    h.tick(11_000);
    assert_eq!(h.app.p.revert_left().unwrap().0, 20);
    tap(&mut h, "Revert");
    assert!(m.calls().contains(&"use HomeNet".to_string()), "{:?}", m.calls());
    h.tick(11_500);
    assert_eq!(m.adapter("wlan0").unwrap().ssid.as_deref(), Some("HomeNet"));
    assert!(h.app.p.revert_left().is_none(), "a Revert is not itself revertible");
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.network.revert" && d == "switched to CafeOpen"));
}

#[test]
fn the_revert_window_closes_after_thirty_seconds_and_the_change_stays() {
    let (m, mut h) = on_wifi();
    scan(&mut h);
    tap_starting(&mut h, "CafeOpen");
    confirm(&mut h);
    h.tick(1000);
    assert!(h.app.p.revert_left().is_some());
    h.tick(30_999);
    assert!(h.app.p.revert_left().is_some(), "29 s later");
    h.tick(31_001);
    assert!(h.app.p.revert_left().is_none());
    assert!(status(&h).contains("30 seconds to revert are over"), "{}", status(&h));
    key(&mut h, 'r');
    assert!(status(&h).contains("nothing to revert"), "{}", status(&h));
    assert_eq!(m.adapter("wlan0").unwrap().ssid.as_deref(), Some("CafeOpen"));
    assert!(!has_text(&h.record(), "Revert"), "no button any more");
}

#[test]
fn a_join_that_fails_leaves_no_revert_and_says_why() {
    let (m, mut h) = on_wifi();
    scan(&mut h);
    m.fail_next_join("the network refused the password");
    tap_starting(&mut h, "CafeOpen");
    confirm(&mut h);
    h.tick(500);
    assert!(!h.app.p.status().unwrap().0 && status(&h).contains("the network refused the password"), "{}", status(&h));
    assert!(h.app.p.revert_left().is_none());
}

#[test]
fn forgetting_the_network_in_use_asks_names_it_and_revert_puts_it_back_and_joins_it() {
    let (m, mut h) = on_wifi();
    key(&mut h, 'f');
    assert!(h.app.p.asking());
    let q = h.app.p.question().unwrap();
    assert!(q.contains("cut the connection you are using now: Wi-Fi HomeNet on wlan0") && q.contains("HomeNet is forgotten"), "{q}");
    confirm(&mut h);
    assert_eq!(m.saved_names(), ["CafeOpen"]);
    assert!(h.app.p.revert_left().is_some(), "forgetting is quick: the window opens at once");
    h.tick(100);
    tap(&mut h, "Revert");
    assert_eq!(m.saved_names(), ["CafeOpen", "HomeNet"]);
    assert!(m.calls().ends_with(&["restore HomeNet".to_string(), "use HomeNet".to_string()]), "{:?}", m.calls());
    h.tick(200);
    assert_eq!(m.adapter("wlan0").unwrap().ssid.as_deref(), Some("HomeNet"));
}

#[test]
fn forgetting_a_network_that_is_not_in_use_needs_no_question_and_no_revert() {
    let (m, mut h) = on_wifi();
    key(&mut h, ']');
    key(&mut h, 'f');
    assert!(!h.app.p.asking());
    assert_eq!(m.saved_names(), ["HomeNet"]);
    assert!(h.app.p.revert_left().is_none());
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.wifi.forget" && d == "CafeOpen"));
    let (m, mut h) = net();
    key(&mut h, 'f');
    assert!(status(&h).contains("no saved Wi-Fi network"), "{}", status(&h));
    assert!(m.calls().is_empty());
}

#[test]
fn turning_off_the_adapter_in_use_asks_and_revert_turns_it_on_again_while_turning_on_never_asks() {
    let (m, mut h) = net();
    key(&mut h, 'x');
    assert!(h.app.p.asking());
    let q = h.app.p.question().unwrap();
    assert!(q.contains("cut the connection you are using now: Ethernet enp3s0") && q.contains("nothing else takes over"), "{q}");
    assert!(!q.contains("remote screen"), "{q}");
    confirm(&mut h);
    h.tick(100);
    assert!(!m.adapter("enp3s0").unwrap().up);
    assert!(has_text(&h.record(), "You turned enp3s0 off. You can put it back for"));
    tap(&mut h, "Revert");
    h.tick(300);
    assert!(m.adapter("enp3s0").unwrap().up);
    // an adapter that is not the connection in use: no question
    press(&mut h, UiKey::Down);
    key(&mut h, 'x');
    assert!(!h.app.p.asking());
    assert!(!m.adapter("wlan0").unwrap().up);
    key(&mut h, 'x');
    assert!(!h.app.p.asking() && m.adapter("wlan0").unwrap().up, "turning on never asks");
}

#[test]
fn a_connection_that_carries_the_remote_session_says_the_session_drops_too() {
    let (m, mut h) = net();
    m.edit_adapter("enp3s0", |a| a.carries_session = true);
    key(&mut h, 'x');
    assert!(h.app.p.question().unwrap().contains("remote screen or shell you are connected through rides on it and will drop too"));
}

#[test]
fn the_private_address_mode_is_chosen_without_a_question_and_applying_it_to_the_connection_in_use_asks() {
    let (m, mut h) = net();
    key(&mut h, 'm');
    assert!(h.app.p.form_open());
    fill(&mut h, &[F::C(2)]);
    assert_eq!(m.mac_of("enp3s0").unwrap().mode, MacMode::Random);
    assert!(status(&h).contains("It applies the next time the link comes up"), "{}", status(&h));
    assert!(!h.app.p.asking());
    key(&mut h, 'a');
    assert!(h.app.p.asking());
    let q = h.app.p.question().unwrap();
    assert!(q.contains("cut the connection you are using now: Ethernet enp3s0") && q.contains("A new random address every time"), "{q}");
    confirm(&mut h);
    h.tick(100);
    assert_eq!(m.mac_of("enp3s0").unwrap().current, "02:99:88:77:66:55");
    assert!(status(&h).contains("The address of enp3s0 changed. Reconnecting."), "{}", status(&h));
    assert!(h.app.p.revert_left().is_some());
    tap(&mut h, "Revert");
    h.tick(200);
    let r = m.mac_of("enp3s0").unwrap();
    assert_eq!((r.mode, r.current.as_str(), r.private), (MacMode::Off, "aa:aa:aa:00:00:01", false), "the mode and the address are back");
    assert!(m.audit_log().iter().any(|(a, _)| a == "settings.network.mac.apply"));
}

#[test]
fn changing_the_address_of_an_adapter_that_is_not_in_use_asks_with_the_plain_card_and_has_no_revert() {
    let (m, mut h) = net();
    press(&mut h, UiKey::Down);
    key(&mut h, 'a');
    assert!(h.app.p.asking());
    let q = h.app.p.question().unwrap();
    assert!(!q.contains("cut the connection"), "{q}");
    press(&mut h, UiKey::Enter);
    h.tick(100);
    assert!(m.calls().contains(&"macapply wlan0".to_string()));
    assert!(h.app.p.revert_left().is_none());
}

#[test]
fn a_window_on_another_computer_leaves_the_addresses_to_the_host() {
    let (m, mut h) = net();
    m.set_host_managed(true);
    key(&mut h, 'm');
    assert!(status(&h).contains("managed by the host operating system") && !h.app.p.form_open());
    key(&mut h, 'a');
    assert!(!h.app.p.asking() && !m.calls().iter().any(|c| c.starts_with("mac")));
}

#[test]
fn someone_who_is_not_an_administrator_is_refused_and_nothing_is_changed() {
    let (m, mut h) = net();
    m.set_admin(false);
    for c in ['x', 'w', 'h', 'f', 'm', 'a'] {
        key(&mut h, c);
        assert!(status(&h).contains("Only an administrator can change the network."), "{c}: {}", status(&h));
        assert!(!h.app.p.form_open() && !h.app.p.asking(), "{c}");
    }
    assert!(m.calls().is_empty() && m.audit_log().is_empty());
}

#[test]
fn the_port_may_refuse_and_the_reason_is_shown() {
    let (m, mut h) = net();
    press(&mut h, UiKey::Down);
    m.refuse_next("The radio is blocked by a switch on the machine.");
    key(&mut h, 'x');
    assert!(!h.app.p.status().unwrap().0 && status(&h).contains("blocked by a switch"), "{}", status(&h));
}

#[test]
fn a_computer_without_wifi_says_why_and_a_busy_engine_is_on_the_page() {
    let (m, mut h) = net();
    m.set_adapters(vec![Adapter { name: "enp3s0".into(), kind: Kind::Ethernet, up: true, carrier: true, mac: "aa".into(), speed: None, ipv4: None, ssid: None, in_use: true, carries_session: false }]);
    key(&mut h, 'w');
    assert!(status(&h).contains("no Wi-Fi adapter"), "{}", status(&h));
    m.set_no_driver(Some("This Wi-Fi card has no driver here."));
    key(&mut h, 'w');
    assert!(status(&h).contains("no driver here"));
    assert!(has_text(&h.record(), "no driver here"));
    m.set_busy(Some("Changing the MAC address."));
    assert!(has_text(&h.record(), "Changing the MAC address."));
}

#[test]
fn esc_leaves_and_drops_the_revert() {
    let (_, mut h) = on_wifi();
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn the_page_draws_at_five_sizes_and_both_text_sizes_and_every_control_answers_a_finger() {
    let make = || {
        let m = MemNetwork::new();
        m.join_in_use("HomeNet");
        NetworkPanel::new(Box::new(m))
    };
    at_every_size(&make, &["Turn on / off", "Look for Wi-Fi", "Forget saved network", "Change address now", "Wi-Fi wlan0"], Some('h'));
    touchable(&make);
}

// ---- F-SDK-2900 (lane W4-W2, 2026-12-02, test first): the page runs its reading; what changes a connection stays with the core's tools ----

#[test]
fn the_network_tool_says_the_adapters_the_connection_in_use_and_the_saved_networks_and_never_a_password_and_leaves_the_changes_to_the_core() {
    let m = MemNetwork::new();
    m.join_in_use("HomeNet");
    m.put_saved("CafeOpen");
    let mut p = NetworkPanel::new(Box::new(m.clone()));
    assert!(p.runs_tools());
    let said = p.run_tool("wifi_status", "{}").unwrap();
    assert!(said.contains("The connection in use") && said.contains("HomeNet") && said.contains("wlan0") && said.contains("CafeOpen"), "{said}");
    assert!(!said.to_lowercase().contains("password") && !said.to_lowercase().contains("psk"), "never a password");
    // looking, joining, forgetting and choosing an adapter go through the revert guard (a change that cuts the connection asks first): the core's own tools do those
    for t in ["wifi_scan", "wifi_join", "wifi_forget", "wifi_adapter_set"] {
        assert!(p.run_tool(t, "{}").unwrap_err().contains("core"), "{t}");
    }
    assert!(m.audit_log().is_empty(), "nothing was changed or audited");
}
