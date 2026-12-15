//! The Link panel on the in-memory port: the live look at the connection in use, the sign-in check and its page, the choice of the Wi-Fi adapter (which
//! changes no connection and so asks nothing), who may change anything, and the page at five sizes and under a finger.

use super::kit_tests::*;
use crate::link::LinkPanel;
use crate::ports::*;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;

type H = iyakki_ui_sdk::host::Host<PanelApp<LinkPanel>>;

fn link() -> (MemLink, H) {
    let m = MemLink::new();
    let h = host(LinkPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn status(h: &H) -> String {
    h.app.p.status().map(|s| s.1.clone()).unwrap_or_default()
}

#[test]
fn the_panel_is_an_administrator_hardware_page_with_its_words_and_tools() {
    let p = LinkPanel::new(Box::new(MemLink::new()));
    assert_eq!((p.id(), p.port(), p.title().as_str()), ("link", "LinkPort", "Link"));
    let g = p.gate();
    assert!(g.admin_only && g.hidden_in_cloud);
    assert!(p.keywords().contains("thunderbolt") && p.keywords().contains("sign in"));
    let t = p.tool_specs();
    assert_eq!(t.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["wifi_status", "wifi_adapter_set"]);
    assert_eq!(t.iter().map(|x| x.ask).collect::<Vec<_>>(), [false, true]);
    assert_eq!(p.summary().unwrap(), "HomeNet on wlan0");
}

#[test]
fn the_page_shows_the_connection_in_use_with_its_signal_address_and_gateway() {
    let (_, mut h) = link();
    let l = h.record();
    assert!(has_text(&l, "Wi-Fi HomeNet on wlan0"), "{:?}", names(&l));
    assert!(has_text(&l, "signal 80%, 72 Mb/s") && has_text(&l, "192.168.1.30") && has_text(&l, "192.168.1.1") && has_text(&l, "72 Mb/s"));
    assert!(has_text(&l, "The internet answers: nothing to sign in to."));
}

#[test]
fn a_computer_with_no_connection_says_so() {
    let (m, mut h) = link();
    m.set_facts(LinkFacts { adapter: None, kind: None, ssid: None, line: None, ipv4: None, gateway: None, speed: None, check: Check::Unknown, sign_in_url: None });
    assert!(has_text(&h.record(), "No connection is in use right now.") && has_text(&h.record(), "Not checked yet."));
}

#[test]
fn the_heartbeat_gives_the_port_the_seconds_since_the_page_opened() {
    let (m, mut h) = link();
    h.tick(5000);
    h.tick(7000);
    h.tick(12_000);
    assert_eq!(m.ticks(), [0, 2, 7]);
}

#[test]
fn a_network_that_asks_for_a_sign_in_opens_its_page_in_the_browser_and_only_an_http_address() {
    let (m, mut h) = link();
    key(&mut h, 'o');
    assert!(status(&h).contains("has not asked for a sign-in") && m.opened().is_empty());
    m.set_facts(LinkFacts { adapter: Some("wlan0".into()), kind: Some(Kind::Wifi), ssid: Some("HotelWifi".into()), line: None, ipv4: None, gateway: None, speed: None, check: Check::NeedsSignIn, sign_in_url: Some("http://portal.example/login".into()) });
    h.tick(10);
    assert!(has_text(&h.record(), "This network asks for a sign-in"));
    tap(&mut h, "Open the sign-in page");
    assert_eq!(m.opened(), ["http://portal.example/login"]);
    assert_eq!(h.app.p.take_open(), Some(iyakki_settings_panel::Open::App("browser".into(), "newtab:http://portal.example/login".into())), "the shell is asked to open the Browser on the address");
    assert_eq!(h.app.p.take_open(), None, "one request for one tap");
    assert!(status(&h).contains("Opening the network's sign-in page in the Browser."));
    m.set_facts(LinkFacts { adapter: Some("wlan0".into()), kind: Some(Kind::Wifi), ssid: None, line: None, ipv4: None, gateway: None, speed: None, check: Check::NeedsSignIn, sign_in_url: Some("javascript:alert(1)".into()) });
    h.tick(20);
    key(&mut h, 'o');
    assert_eq!(m.opened().len(), 1, "a script address is never opened");
    assert_eq!(h.app.p.take_open(), None, "and no Browser is asked for it");
}

#[test]
fn the_next_wifi_adapter_is_used_without_asking_and_one_adapter_has_nothing_to_switch() {
    let (m, mut h) = link();
    key(&mut h, 'v');
    assert!(h.app.p.status().unwrap().0 && status(&h).contains("Wi-Fi adapter wlan1 is in use now."), "{}", status(&h));
    key(&mut h, 'v');
    assert!(status(&h).contains("wlan0 is in use now."), "it wraps round");
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.network.wifi_adapter" && d == "wlan1"));
    m.set_adapters(&["wlan0"]);
    key(&mut h, 'v');
    assert!(!h.app.p.status().unwrap().0 && status(&h).contains("nothing to switch"), "{}", status(&h));
}

#[test]
fn someone_who_is_not_an_administrator_is_refused() {
    let (m, mut h) = link();
    m.set_admin(false);
    key(&mut h, 'v');
    assert!(status(&h).contains("Only an administrator can change the network."));
    assert_eq!(m.wifi_adapter(), Some("wlan0".to_string()));
}

#[test]
fn esc_leaves() {
    let (_, mut h) = link();
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn the_page_draws_at_five_sizes_and_both_text_sizes_and_every_control_answers_a_finger() {
    let make = || LinkPanel::new(Box::new(MemLink::new()));
    at_every_size(&make, &["Open the sign-in page", "Wi-Fi adapter", "Sign-in and adapter"], None);
    touchable(&make);
}

// ---- F-SDK-2900 (lane W4-W2, 2026-12-02, test first): the page runs its tools ----

#[test]
fn the_link_tools_say_the_connection_and_choose_the_wifi_adapter_by_name_with_the_pages_audit_line() {
    let m = MemLink::new();
    let mut p = LinkPanel::new(Box::new(m.clone()));
    assert!(p.runs_tools());
    let said = p.run_tool("wifi_status", "{}").unwrap();
    assert!(said.contains("HomeNet") && said.contains("wlan0") && said.contains("signal 80%") && said.contains("192.168.1.30") && said.contains("wlan1"), "{said}");
    assert!(!said.to_lowercase().contains("password"), "never a password");
    p.run_tool("wifi_adapter_set", r#"{"adapter":"wlan1"}"#).unwrap();
    assert_eq!(m.wifi_adapter().as_deref(), Some("wlan1"));
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.network.wifi_adapter" && d == "wlan1"), "{:?}", m.audit_log());
    let n = m.audit_log().len();
    assert!(p.run_tool("wifi_adapter_set", r#"{"adapter":"wlan1"}"#).unwrap().contains("already"), "the adapter it already has changes and audits nothing");
    assert_eq!(m.audit_log().len(), n);
    assert!(p.run_tool("wifi_adapter_set", r#"{"adapter":"wlan9"}"#).unwrap_err().contains("wlan0"), "the refusal names the adapters there are");
    assert!(p.run_tool("wifi_adapter_set", "{}").is_err());
    m.set_adapters(&["wlan0"]);
    assert!(p.run_tool("wifi_adapter_set", r#"{"adapter":"wlan0"}"#).unwrap_err().contains("nothing to switch"), "one adapter: the page's own words");
    m.set_admin(false);
    assert!(p.run_tool("wifi_adapter_set", r#"{"adapter":"wlan0"}"#).unwrap_err().contains("administrator"));
}

// ---- the rows style (docs/development/UX-SETTINGS-AUDIT-2026-12-03.md), lane set-b, test first 2026-12-06 ----

#[test]
fn the_connection_is_a_group_of_rows_one_fact_each_and_the_sign_in_check_is_one_row() {
    let (m, mut h) = link();
    m.set_adapters(&["wlan0"]);
    let l = h.record();
    assert!(has_text(&l, "The connection in use") && has_text(&l, "Wi-Fi HomeNet on wlan0"), "{:?}", l.texts());
    for row in ["Signal", "Address", "Gateway", "Speed"] {
        assert!(names(&l).iter().any(|n| n.starts_with(row)), "{row}: {:?}", names(&l));
    }
    assert!(has_text(&l, "192.168.1.30") && has_text(&l, "72 Mb/s"));
    assert!(!l.texts().iter().any(|t| t.contains("Address: 192.168.1.30")), "a fact is a row now, not a sentence with a label");
    assert!(names(&l).iter().any(|n| n == "Open the sign-in page") && has_text(&l, "The internet answers: nothing to sign in to."));
    assert!(!names(&l).iter().any(|n| n == "Wi-Fi adapter"), "one adapter: nothing to choose");
}

#[test]
fn two_wifi_adapters_are_one_choice_row_that_shows_the_adapter_in_use() {
    let (m, mut h) = link();
    m.set_adapters(&["wlan0", "wlan1"]);
    let l = h.record();
    assert!(names(&l).iter().any(|n| n == "Wi-Fi adapter"), "{:?}", names(&l));
    tap(&mut h, "Wi-Fi adapter");
    assert!(has_text(&h.record(), "wlan1") || status(&h).contains("wlan1"), "{}", status(&h));
}

#[test]
fn the_link_rows_fit_at_360_wide_and_at_three_times_the_text() {
    for size in [(360, 740), (800, 480), (1280, 720)] {
        for scale in [1.0, 3.0] {
            let mut h = scaled(LinkPanel::new(Box::new(MemLink::new())), size, scale);
            let l = h.record();
            assert!(big_enough(&l), "{size:?} {scale}x");
            for o in &l.ops {
                if let iyakki_ui_sdk::list::Op::Hit(r, x) = o {
                    if x.action != 0 {
                        assert!(r.x >= -0.5 && r.x + r.w <= size.0 as f32 + 0.5, "{size:?} {scale}x: {} runs off the side", x.name);
                    }
                }
            }
        }
    }
}
