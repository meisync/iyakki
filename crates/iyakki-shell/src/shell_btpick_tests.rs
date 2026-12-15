//! The Bluetooth picker popup in the shell: the Devices list's Bluetooth row opens it, a pairing and a forget are audited by name, and "Bluetooth
//! settings" closes it and opens the Bluetooth page of Settings. The source is the in-memory one.

use super::background_tests::signed_in;
use super::tests::*;
use super::*;
use crate::btpick::{MemBtSource, Near, PairView, Paired};

fn with_source(sh: &mut Shell) -> MemBtSource {
    let m = MemBtSource::new();
    m.set_paired(vec![Paired { address: "AA:00:00:00:00:01".into(), name: "Keychron".into(), kind: "keyboard".into(), connected: false }]);
    m.set_near(vec![Near { address: "BB:00:00:00:00:02".into(), name: "Pixel".into(), bars: 3, pairable: true, note: String::new() }]);
    let m2 = m.clone();
    sh.set_bt_source(Box::new(move || Box::new(m2.clone())));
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
fn the_bluetooth_row_of_the_devices_list_opens_the_popup_and_esc_closes_it() {
    let mut sh = signed_in("bp-open");
    let _m = with_source(&mut sh);
    sh.open_bt_pick();
    assert!(sh.bt_pick_open());
    sh.handle(&Event::Tick);
    let g = frame(&mut sh);
    let text: Vec<&str> = g.text_log.iter().map(|t| t.2.as_str()).collect();
    assert!(text.contains(&"Bluetooth") && text.contains(&"Keychron") && text.contains(&"Pixel") && text.contains(&"Scan"), "{text:?}");
    sh.handle(&Event::Key(Key::Esc));
    assert!(!sh.bt_pick_open());
}

#[test]
fn forgetting_a_paired_device_asks_then_is_audited_and_the_popup_stays() {
    let mut sh = signed_in("bp-forget");
    let m = with_source(&mut sh);
    sh.open_bt_pick();
    sh.handle(&Event::Tick);
    frame(&mut sh);
    click_label(&mut sh, "Forget");
    frame(&mut sh);
    assert!(m.calls().iter().all(|c| !c.starts_with("forget")), "the first tap only asks");
    click_label(&mut sh, "Yes, forget it");
    assert!(sh.bt_pick_open());
    assert!(m.calls().contains(&"forget AA:00:00:00:00:01".to_string()));
    let log = audit_text(&sh);
    assert!(log.contains("bluetooth.forget") && log.contains("Keychron"), "{log}");
}

#[test]
fn a_pairing_through_the_popup_is_audited_by_name_and_never_by_number() {
    let mut sh = signed_in("bp-pair");
    let m = with_source(&mut sh);
    m.set_pair_script(vec![PairView::Compare("Pixel".into(), Some(424242)), PairView::Done(Ok("Pixel is paired.".into()))]);
    sh.open_bt_pick();
    sh.handle(&Event::Tick);
    frame(&mut sh);
    click_label(&mut sh, "Pixel");
    sh.handle(&Event::Tick);
    frame(&mut sh);
    click_label(&mut sh, "Yes");
    sh.handle(&Event::Tick);
    let log = audit_text(&sh);
    assert!(log.contains("bluetooth.pair") && log.contains("Pixel") && !log.contains("424242"), "{log}");
}

#[test]
fn bluetooth_settings_closes_the_popup_and_opens_the_bluetooth_page() {
    let mut sh = signed_in("bp-settings");
    let _m = with_source(&mut sh);
    sh.open_bt_pick();
    sh.handle(&Event::Tick);
    frame(&mut sh);
    click_label(&mut sh, "Bluetooth settings");
    assert!(!sh.bt_pick_open());
    assert_eq!(sh.screen_name(), "app:settings");
    let g = frame(&mut sh);
    let text = g.text_log.iter().map(|t| t.2.to_lowercase()).collect::<Vec<_>>().join("|");
    assert!(text.contains("bluetooth"), "{text}");
}

#[test]
fn the_popup_does_not_open_on_the_sign_in_screen() {
    let (mut sh, _) = shell_with_users("bp-signin");
    let _m = with_source(&mut sh);
    sh.open_bt_pick();
    assert!(!sh.bt_pick_open());
}
