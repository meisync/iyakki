//! Settings, Connect a client, the second round (lane set-b, 2026-12-07, test first): a tile says whether the device is online now (F-SET-131); the key `x`
//! asks first as the tile's x does; the permissions the phone lanes added (the clipboard sync, the file transfer) are rows in plain words; and the page shows
//! what the discovery answer tells a phone, with a switch (F-SET-140). Everything runs over the in-memory port.

use super::kit_tests::*;
use crate::ports::*;
use crate::remote::{RemotePanel, Section, KEYWORDS_CONNECT};
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::event::UiKey;
use iyakki_ui_sdk::list::Op;
use std::rc::Rc;

type H = iyakki_ui_sdk::host::Host<PanelApp<RemotePanel>>;

fn dev(id: &str, name: &str, online: bool) -> Device {
    Device { id: id.into(), name: name.into(), by: "admin".into(), last_seen: "5 min ago".into(), active: true, online }
}

fn page(m: &MemRemote) -> H {
    let mut h = host(RemotePanel::new(Rc::new(m.clone()), "connect", "Connect a client", KEYWORDS_CONNECT, &[Section::Connect]), TALL);
    key(&mut h, 'k');
    h.record();
    h
}

fn status(h: &H) -> String {
    h.app.p.status().map(|s| s.1.clone()).unwrap_or_default()
}

#[test]
fn a_tile_says_online_now_or_offline_in_words_with_a_sign() {
    let m = MemRemote::new();
    m.put_device(dev("d1", "Maria's phone", true), &[("sound", false)]);
    m.put_device(dev("d2", "Tablet", false), &[("sound", false)]);
    let mut h = page(&m);
    let l = h.record();
    assert!(has_text(&l, "\u{25cf} Online now") && has_text(&l, "\u{25cb} Offline"), "{:?}", l.texts());
    assert!(has_text(&l, "last seen 5 min ago"), "the last seen time stays: {:?}", l.texts());
}

#[test]
fn the_key_x_asks_first_as_the_x_of_the_tile_does_and_a_no_changes_nothing() {
    let m = MemRemote::new();
    m.put_device(dev("d1", "Maria's phone", false), &[("sound", false)]);
    let mut h = page(&m);
    key(&mut h, 'x');
    assert!(h.app.p.asking(), "x asks");
    assert!(h.app.p.question().unwrap().contains("Remove Maria's phone? It will be cut off."), "{:?}", h.app.p.question());
    assert!(m.devices()[0].active);
    press(&mut h, UiKey::Esc);
    assert!(m.devices()[0].active && m.audit_log().iter().all(|(a, _)| a != "settings.client_revoke"));
    key(&mut h, 'x');
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert!(!m.devices()[0].active);
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.client_revoke" && d == "Maria's phone d1"));
}

#[test]
fn the_permissions_of_the_core_are_rows_in_plain_words_and_the_keys_reach_all_eight() {
    let m = MemRemote::new();
    m.put_device(dev("d1", "Maria's phone", false), &[("audio.out", false), ("clipboard.client", false), ("camera.view", false), ("client.camera.offer", false), ("client.microphone.offer", false), ("files.transfer", false), ("files.write", false), ("clipboard.sync", false)]);
    let mut h = page(&m);
    tap(&mut h, "Maria's phone");
    let l = h.record();
    for words in ["Hear this computer's sound", "Send text to this computer's clipboard", "Watch this computer's cameras", "Share the device's camera", "Share the device's microphone", "Browse and send files", "Save files from the device", "Sync the clipboard"] {
        assert!(l.a11y().iter().any(|n| n.name.contains(words)), "{words}: {:?}", names(&l));
    }
    assert!(!l.a11y().iter().any(|n| n.name.contains("clipboard.sync") || n.name.contains("files.transfer") || n.name.contains("files.write")), "no dotted core names on the page: {:?}", names(&l));
    key(&mut h, '8');
    assert!(m.permissions("d1")[7].on, "the eighth switch is reached by its key");
    key(&mut h, '6');
    assert!(m.permissions("d1")[5].on);
}

#[test]
fn the_page_says_what_the_discovery_answer_tells_a_phone_and_has_a_switch_that_is_audited() {
    let m = MemRemote::new();
    let mut h = page(&m);
    let l = h.record();
    let sw = l.ops.iter().find_map(|o| if let Op::Hit(_, x) = o { (x.name == "Find computers" && x.role == Role::Switch).then(|| x.value.clone()) } else { None });
    assert_eq!(sw.as_deref(), Some("on"), "on by default: {:?}", names(&l));
    for w in ["IYAKKI", "Desk", "0123456789ab"] {
        assert!(l.texts().iter().any(|t| t.contains(w)), "{w} is shown: {:?}", l.texts());
    }
    assert!(l.texts().join(" ").contains("no account, no address, no secret"), "{:?}", l.texts());
    tap(&mut h, "Find computers");
    assert!(!m.discovery().unwrap().on && status(&h).contains("no longer answers"), "{}", status(&h));
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.discovery" && d == "off"), "{:?}", m.audit_log());
    assert_eq!(h.record().ops.iter().find_map(|o| if let Op::Hit(_, x) = o { (x.name == "Find computers" && x.role == Role::Switch).then(|| x.value.clone()) } else { None }).as_deref(), Some("off"));
    m.set_admin(false);
    tap(&mut h, "Find computers");
    assert!(status(&h).contains("Only administrators can change this."));
    assert!(!m.discovery().unwrap().on, "a person who is not an administrator changed nothing");
}

#[test]
fn the_discovery_chat_tools_read_for_everyone_and_change_for_an_administrator_only() {
    let m = MemRemote::new();
    let mut p = RemotePanel::new(Rc::new(m.clone()), "connect", "Connect a client", KEYWORDS_CONNECT, &[Section::Connect]);
    let specs = p.tool_specs();
    let get = specs.iter().find(|t| t.name == "client_discovery").expect("a reading");
    let set = specs.iter().find(|t| t.name == "client_discovery_set").expect("a change");
    assert!(!get.ask && set.ask, "the change asks");
    let said = p.run_tool("client_discovery", "{}").unwrap();
    assert!(said.contains("on") && said.contains("IYAKKI") && said.contains("Desk"), "{said}");
    p.run_tool("client_discovery_set", r#"{"on":false}"#).unwrap();
    assert!(!m.discovery().unwrap().on);
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.discovery" && d == "off"));
    m.set_admin(false);
    assert!(p.run_tool("client_discovery_set", r#"{"on":true}"#).unwrap_err().contains("administrator"));
}

#[test]
fn the_new_group_and_the_tile_words_fit_at_three_sizes_and_text_1x_and_3x() {
    for size in [(360, 740), (800, 480), (1280, 720)] {
        for scale in [1.0, 3.0] {
            let m = MemRemote::new();
            m.put_device(dev("d1", "Maria's phone", true), &[("sound", false)]);
            let mut h = scaled(RemotePanel::new(Rc::new(m), "connect", "Connect a client", KEYWORDS_CONNECT, &[Section::Connect]), size, scale);
            key(&mut h, 'k');
            let l = h.record();
            assert!(big_enough(&l), "{size:?} {scale}x");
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
