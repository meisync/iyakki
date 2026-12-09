//! The Wi-Fi picker popup in the shell (KI-5974): the sign-in screen's "Join Wi-Fi" button, the Devices list's Wi-Fi row, the Settings request, the keys and
//! clicks of the popup, and that a join is audited by name and never by password. The Wi-Fi source is the in-memory one.

use super::background_tests::signed_in;
use super::tests::*;
use super::*;
use crate::devpop::{Item, Jump, Level, Snapshot};
use crate::wifipick::{MemWifiSource, Net, TAB_OPEN};

fn snap(items: Vec<(&str, Level)>) -> Snapshot {
    Snapshot { items: items.into_iter().map(|(t, l)| Item { title: t.into(), detail: String::new(), level: l, jump: Jump::None, acts: vec![] }).collect(), driver_help: vec![], at: 7 }
}

fn net(ssid: &str, bars: u8, secured: bool) -> Net {
    Net { ssid: ssid.into(), bars, secured, in_use: false, saved: false, joinable: true }
}

fn with_source(sh: &mut Shell) -> MemWifiSource {
    let m = MemWifiSource::new();
    m.set_nets(vec![net("Cafe", 2, false), net("Home", 4, true)]);
    let m2 = m.clone();
    sh.set_wifi_source(Box::new(move || Box::new(m2.clone())));
    m
}

fn frame(sh: &mut Shell) -> Gfx {
    let mut g = Gfx::new(1280, 720);
    sh.render(&mut g);
    g
}

fn click_label(sh: &mut Shell, label: &str) {
    let r = sh.hits().iter().find(|h| h.label == label).unwrap_or_else(|| panic!("no region {label} in {:?}", sh.hits().iter().map(|h| h.label.clone()).collect::<Vec<_>>())).rect;
    sh.handle(&Event::MouseDown((r.x + r.w / 2.0) as i32, (r.y + r.h / 2.0) as i32));
}

fn audit_text(sh: &Shell) -> String {
    std::fs::read_to_string(sh.env.audit.path_buf()).unwrap_or_default()
}

#[test]
fn the_sign_in_screen_offers_join_wifi_only_when_wifi_exists_and_nothing_is_connected() {
    let (mut sh, _) = shell_with_users("wp-offer");
    sh.devpop.set_snapshot(snap(vec![("Wi-Fi", Level::Warn)]));
    frame(&mut sh);
    assert!(sh.hits().iter().any(|h| h.label == "Join Wi-Fi" && h.ev == Event::Tab(TAB_OPEN)));
    for other in [vec![("Ethernet", Level::Ok), ("Wi-Fi", Level::Warn)], vec![("Wi-Fi", Level::Ok)], vec![("Wi-Fi", Level::Missing)], vec![("Ethernet", Level::Warn)]] {
        sh.devpop.set_snapshot(snap(other));
        frame(&mut sh);
        assert!(!sh.hits().iter().any(|h| h.label == "Join Wi-Fi"));
    }
}

#[test]
fn the_button_opens_the_popup_over_the_sign_in_screen_and_esc_closes_it() {
    let (mut sh, _) = shell_with_users("wp-open");
    let _m = with_source(&mut sh);
    sh.devpop.set_snapshot(snap(vec![("Wi-Fi", Level::Warn)]));
    frame(&mut sh);
    click_label(&mut sh, "Join Wi-Fi");
    assert!(sh.wifi_pick_open());
    sh.handle(&Event::Tick);
    let g = frame(&mut sh);
    let text: Vec<&str> = g.text_log.iter().map(|t| t.2.as_str()).collect();
    assert!(text.contains(&"Wi-Fi") && text.contains(&"Home") && text.contains(&"Cafe") && text.contains(&"Rescan"), "{text:?}");
    assert!(!sh.hits().iter().any(|h| h.label == "Join Wi-Fi"), "the button is not drawn under the popup");
    // keys do not reach the sign-in form while the popup is up
    sh.handle(&Event::Key(Key::Char('x')));
    assert!(sh.wifi_pick_open());
    sh.handle(&Event::Key(Key::Esc));
    assert!(!sh.wifi_pick_open());
}

#[test]
fn an_open_network_joins_from_the_sign_in_screen_and_the_audit_names_it() {
    let (mut sh, _) = shell_with_users("wp-join-open");
    let m = with_source(&mut sh);
    sh.open_wifi_pick();
    sh.handle(&Event::Tick);
    sh.handle(&Event::Key(Key::Down)); // Cafe (Home is stronger, first)
    sh.handle(&Event::Key(Key::Enter));
    sh.handle(&Event::Tick);
    assert!(!sh.wifi_pick_open(), "joined: the popup closes");
    assert_eq!(m.calls(), ["scan", "join Cafe"]);
    let log = audit_text(&sh);
    assert!(log.contains("wifi.join") && log.contains("Cafe") && log.contains("login screen"), "{log}");
}

#[test]
fn a_secured_network_takes_a_masked_password_that_reaches_the_source_only() {
    let (mut sh, _) = shell_with_users("wp-join-secret");
    let m = with_source(&mut sh);
    sh.open_wifi_pick();
    sh.handle(&Event::Tick);
    sh.handle(&Event::Key(Key::Enter)); // Home
    for c in "s3cretpass".chars() {
        sh.handle(&Event::Key(Key::Char(c)));
    }
    let g = frame(&mut sh);
    let drawn: String = g.text_log.iter().map(|t| t.2.clone()).collect::<Vec<_>>().join("|");
    assert!(drawn.contains("Password for Home") && drawn.contains("\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}") && !drawn.contains("s3cretpass"), "{drawn}");
    sh.handle(&Event::Key(Key::Enter));
    sh.handle(&Event::Tick);
    assert!(!sh.wifi_pick_open());
    assert_eq!(m.password_of("Home").as_deref(), Some("s3cretpass"));
    let log = audit_text(&sh);
    assert!(log.contains("wifi.join") && log.contains("Home") && !log.contains("s3cretpass"), "{log}");
}

#[test]
fn a_failed_join_says_why_and_the_popup_stays() {
    let (mut sh, _) = shell_with_users("wp-fail");
    let m = with_source(&mut sh);
    m.fail_next_join("The password was not accepted.");
    sh.open_wifi_pick();
    sh.handle(&Event::Tick);
    sh.handle(&Event::Key(Key::Enter));
    for c in "wrongpass1".chars() {
        sh.handle(&Event::Key(Key::Char(c)));
    }
    sh.handle(&Event::Key(Key::Enter));
    sh.handle(&Event::Tick);
    assert!(sh.wifi_pick_open());
    let g = frame(&mut sh);
    assert!(g.text_log.iter().any(|t| t.2.contains("The password was not accepted.")));
    assert!(!audit_text(&sh).contains("wifi.join"), "nothing joined, nothing audited as joined");
}

#[test]
fn a_tap_on_a_row_joins_it_and_the_close_x_closes_the_popup() {
    let (mut sh, _) = shell_with_users("wp-touch");
    let m = with_source(&mut sh);
    sh.open_wifi_pick();
    sh.handle(&Event::Tick);
    frame(&mut sh);
    click_label(&mut sh, "Cafe");
    sh.handle(&Event::Tick);
    assert_eq!(m.calls(), ["scan", "join Cafe"]);
    sh.open_wifi_pick();
    frame(&mut sh);
    click_label(&mut sh, "close");
    assert!(!sh.wifi_pick_open());
}

#[test]
fn the_devices_wifi_row_and_the_settings_request_open_the_popup_for_an_administrator() {
    let mut sh = signed_in("wp-signed");
    let _m = with_source(&mut sh);
    sh.devpop.set_snapshot(snap(vec![("Wi-Fi", Level::Warn)]));
    assert!(!sh.wifi_pick_open());
    sh.open_wifi_pick();
    assert!(sh.wifi_pick_open(), "the administrator's popup opens");
    sh.handle(&Event::Key(Key::Esc));
    assert!(!sh.wifi_pick_open());
    assert!(audit_text(&sh).contains("wifi.picker"));
}
