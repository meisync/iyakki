//! Settings, Remote access, Connect a client, the owner's request of 2026-12-06: the one-time link opens in a DIALOG (the code drawn large with whole pixel
//! modules and a quiet zone of four, the link with Copy, the minutes left, one line of what to do) that closes by itself when a device enrols or by Close and
//! Esc; every enrolled device is a TILE (a card) with a small x at its top right that asks first, and touching the tile opens that device's permissions and
//! role as rows with switches. Written before the code (red), then green; three sizes, text 1x and 3x, Esc closes the dialog first.

use super::kit_tests::*;
use crate::ports::*;
use crate::remote::{RemotePanel, Section, KEYWORDS_CONNECT};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::event::UiKey;
use iyakki_ui_sdk::list::{DisplayList, Op};
use std::rc::Rc;

type H = iyakki_ui_sdk::host::Host<PanelApp<RemotePanel>>;

fn phone() -> Device {
    Device { id: "d1".into(), name: "Maria's phone".into(), by: "admin".into(), last_seen: "5 min ago".into(), active: true, online: false }
}

fn connect_with_phone() -> (MemRemote, H) {
    let m = MemRemote::new();
    m.put_device(phone(), &[("sound", false), ("clipboard", true), ("cameras", false)]);
    let mut h = host(RemotePanel::new(Rc::new(m.clone()), "connect", "Connect a client", KEYWORDS_CONNECT, &[Section::Connect]), TALL);
    key(&mut h, 'k');
    h.record();
    (m, h)
}

fn status(h: &H) -> String {
    h.app.p.status().map(|s| s.1.clone()).unwrap_or_default()
}

fn rect_of(l: &DisplayList, name: &str) -> Option<iyakki_ui_sdk::geom::Rect> {
    l.ops.iter().find_map(|o| if let Op::Hit(r, x) = o { (x.name == name).then_some(*r) } else { None })
}

#[test]
fn new_one_time_link_opens_a_dialog_with_the_code_the_link_the_minutes_and_a_line_of_what_to_do() {
    let (m, mut h) = connect_with_phone();
    assert!(!h.app.p.link_dialog_open() && rect_of(&h.record(), "QR code of the one-time link").is_none());
    tap(&mut h, "New one-time link");
    assert!(h.app.p.link_dialog_open(), "a dialog, not a block on the page");
    let l = h.record();
    assert!(rect_of(&l, "QR code of the one-time link").is_some(), "{:?}", names(&l));
    // a long address is cut into lines that fit, so it is read from the lines put together
    assert!(l.texts().join("").contains("https://iyakki-30ed15.local:8443/c#one-time-token"), "{:?}", l.texts());
    for w in ["10 min left", "Share this link only with the device you want to add."] {
        assert!(l.texts().join(" ").contains(w), "{w}: {:?}", l.texts());
    }
    for b in ["Copy link", "Close"] {
        assert!(action_of(&l, b).is_some(), "{b}: {:?}", names(&l));
    }
    assert_eq!(m.audit_log().last().map(|(a, _)| a.as_str()), Some("settings.client_link"));
    assert!(!m.audit_log().iter().any(|(_, d)| d.contains("one-time-token") || d.contains("https://")), "the link is never in the audit");
}

#[test]
fn the_code_is_drawn_large_in_whole_pixel_modules_with_a_quiet_zone_of_four_modules() {
    let (_m, mut h) = connect_with_phone();
    tap(&mut h, "New one-time link");
    let l = h.record();
    let q = rect_of(&l, "QR code of the one-time link").expect("the code");
    let size = 3.0f32; // the fake's code is 3 modules a side
    let cells = size + 8.0;
    let module = q.w / cells;
    assert!((module - module.round()).abs() < 1e-3 && module >= 8.0, "whole pixels, and large: {module} px a module in a {} px square", q.w);
    // the first dark rectangle starts four modules in from the left of the square (the quiet zone), and no dark rectangle comes nearer the edge
    let dark_left = l.ops.iter().filter_map(|o| if let Op::Rect(r, c) = o { (r.x >= q.x - 0.01 && r.y >= q.y - 0.01 && r.right() <= q.right() + 0.5 && r.bottom() <= q.bottom() + 0.5 && r.w < q.w && *c != [0, 0, 0, 0]).then_some(r.x - q.x) } else { None }).fold(f32::MAX, f32::min);
    assert!(dark_left >= 4.0 * module - 0.01, "the quiet zone is at least four modules: {dark_left} against {}", 4.0 * module);
}

#[test]
fn the_dialog_closes_by_close_and_by_esc_before_the_page_and_the_copy_puts_the_link_on_the_clipboard() {
    let (m, mut h) = connect_with_phone();
    tap(&mut h, "New one-time link");
    tap(&mut h, "Copy link");
    assert_eq!(m.clipboard().last().map(String::as_str), Some("https://iyakki-30ed15.local:8443/c#one-time-token"));
    assert!(h.app.p.link_dialog_open(), "copying leaves the dialog open");
    assert!(!m.audit_log().iter().any(|(_, d)| d.contains("one-time-token")), "the audit never holds the link");
    tap(&mut h, "Close");
    assert!(!h.app.p.link_dialog_open());
    tap(&mut h, "New one-time link");
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay, "Esc closes the dialog first");
    assert!(!h.app.p.link_dialog_open());
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back, "the next Esc leaves the page");
}

#[test]
fn the_dialog_closes_by_itself_with_a_connected_note_when_a_device_enrols() {
    let (m, mut h) = connect_with_phone();
    tap(&mut h, "New one-time link");
    h.tick(10);
    assert!(h.app.p.link_dialog_open(), "nothing enrolled yet");
    m.put_device(Device { id: "d2".into(), name: "Tablet".into(), by: "admin".into(), last_seen: "now".into(), active: true, online: false }, &[("sound", false)]);
    h.tick(20);
    assert!(!h.app.p.link_dialog_open(), "a new device closed it");
    assert!(status(&h).contains("Connected: Tablet"), "{}", status(&h));
}

#[test]
fn an_enrolled_device_is_a_tile_with_an_x_that_asks_first_and_the_old_revoke_and_audit_stay() {
    let (m, mut h) = connect_with_phone();
    let l = h.record();
    let n = names(&l);
    assert!(n.iter().any(|x| x == "Maria's phone") && n.iter().any(|x| x == "Remove (Maria's phone)"), "{n:?}");
    for gone in ["Revoke the chosen device", "Device permissions"] {
        assert!(!n.iter().any(|x| x == gone), "{gone} is on the tile now: {n:?}");
    }
    assert!(has_text(&l, "last seen 5 min ago"), "{:?}", l.texts());
    tap(&mut h, "Remove (Maria's phone)");
    assert!(h.app.p.asking(), "the x asks first");
    assert!(h.app.p.question().unwrap().contains("Remove Maria's phone? It will be cut off."), "{:?}", h.app.p.question());
    assert!(m.devices()[0].active, "nothing is cut off before the answer");
    press(&mut h, UiKey::Esc);
    assert!(!h.app.p.asking() && m.devices()[0].active, "a no changes nothing");
    tap(&mut h, "Remove (Maria's phone)");
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert!(!m.devices()[0].active && status(&h).contains("Maria's phone is revoked"), "{}", status(&h));
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.client_revoke" && d == "Maria's phone d1"), "{:?}", m.audit_log());
}

#[test]
fn touching_a_tile_opens_its_permissions_and_role_as_rows_with_switches_and_touching_it_again_closes_them() {
    let (m, mut h) = connect_with_phone();
    assert!(h.app.p.permissions_of().is_none());
    tap(&mut h, "Maria's phone");
    assert_eq!(h.app.p.permissions_of(), Some("d1"));
    let l = h.record();
    assert!(has_text(&l, "Permissions of Maria's phone") && has_text(&l, "Role of Maria's phone: viewer, it only watches."), "{:?}", l.texts());
    let sw = l.ops.iter().find_map(|o| if let Op::Hit(_, x) = o { (x.name == "1. sound: off" && x.role == Role::Switch).then(|| x.action) } else { None });
    assert!(sw.is_some(), "a permission is a switch row: {:?}", names(&l));
    tap(&mut h, "1. sound: off");
    assert!(m.permissions("d1")[0].on);
    tap(&mut h, "Maria's phone");
    assert!(h.app.p.permissions_of().is_none(), "touching the tile again closes them");
}

#[test]
fn the_dialog_and_the_tiles_fit_at_three_sizes_and_text_1x_and_3x_and_every_control_is_a_finger() {
    for size in [(360, 740), (800, 480), (1280, 720)] {
        for scale in [1.0, 3.0] {
            let m = MemRemote::new();
            m.put_device(phone(), &[("sound", false), ("clipboard", true)]);
            let mut h = scaled(RemotePanel::new(Rc::new(m), "connect", "Connect a client", KEYWORDS_CONNECT, &[Section::Connect]), size, scale);
            key(&mut h, 'k');
            h.record();
            tap(&mut h, "Maria's phone");
            let l = h.record();
            assert!(big_enough(&l), "tiles {size:?} {scale}x");
            tap(&mut h, "New one-time link");
            let l = h.record();
            assert!(big_enough(&l), "dialog {size:?} {scale}x");
            for o in &l.ops {
                if let Op::Hit(r, x) = o {
                    if x.action != 0 {
                        assert!(r.x >= -0.5 && r.x + r.w <= size.0 as f32 + 0.5, "{size:?} {scale}x: {} runs off the side", x.name);
                    }
                }
            }
        }
    }
}

fn full_motion_link_dialog() -> (MemRemote, H) {
    let (m, mut h) = connect_with_phone();
    h.set_look(iyakki_ui_sdk::look::Look { motion: iyakki_ui_sdk::look::Motion::Full, ..iyakki_ui_sdk::look::Look::default() });
    h.tick(1000);
    tap(&mut h, "New one-time link");
    h.tick(1050);
    h.record();
    h.tick(4000);
    assert!(h.record().texts().join(" ").contains("Share this link only"));
    (m, h)
}

fn dialog_drawn(h: &mut H) -> bool {
    h.record().texts().join(" ").contains("Share this link only")
}

/// F-SDK-811b: Close and Esc keep the dialog drawn until its exit is over.
#[test]
fn a_closed_link_dialog_fades_out_and_is_dropped_when_closed() {
    let (_m, mut h) = full_motion_link_dialog();
    tap(&mut h, "Close");
    h.tick(4010);
    assert!(!h.app.p.link_dialog_open());
    assert!(dialog_drawn(&mut h), "the dialog vanished at the answer: no exit was seen");
    h.tick(12000);
    assert!(!dialog_drawn(&mut h), "the dialog stayed after its exit");
}

#[test]
fn a_link_dialog_closed_by_a_device_that_enrols_fades_out_and_says_so() {
    let (m, mut h) = full_motion_link_dialog();
    m.put_device(Device { id: "d2".into(), name: "Tablet".into(), by: "admin".into(), last_seen: "now".into(), active: true, online: false }, &[("sound", false)]);
    h.tick(4020);
    assert!(!h.app.p.link_dialog_open());
    assert!(status(&h).contains("Connected: Tablet"), "{}", status(&h));
    assert!(dialog_drawn(&mut h), "the dialog vanished when the device enrolled: no exit was seen");
    h.tick(12000);
    assert!(!dialog_drawn(&mut h));
}

#[test]
fn a_link_dialog_that_ran_out_fades_out_too() {
    let (_m, mut h) = full_motion_link_dialog();
    // ten minutes later the link has run out
    h.tick(4000 + 11 * 60_000);
    assert!(!h.app.p.link_dialog_open());
    assert!(status(&h).contains("ran out"), "{}", status(&h));
    h.tick(4000 + 11 * 60_000 + 20);
    assert!(dialog_drawn(&mut h), "the dialog vanished when the link ran out: no exit was seen");
    h.tick(4000 + 12 * 60_000 + 20_000);
    assert!(!dialog_drawn(&mut h));
}
