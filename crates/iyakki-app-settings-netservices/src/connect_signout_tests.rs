//! Settings, Remote access, Connect a client, D-CONN-1 "Keep this device signed in": a device that is kept signed in shows "Signed in until DATE" on its tile
//! with a button "Sign out this device" that asks first; the chat tool `client_device_signout` (one device or all of them) asks the person too and an
//! administrator only; every sign-out is audited by device name and id, never a secret. Written before the code (red), then green.

use super::kit_tests::*;
use crate::ports::*;
use crate::remote::{RemotePanel, Section, KEYWORDS_CONNECT};
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::event::UiKey;
use std::rc::Rc;

type H = iyakki_ui_sdk::host::Host<PanelApp<RemotePanel>>;

fn device(id: &str, name: &str) -> Device {
    Device { id: id.into(), name: name.into(), by: "admin".into(), last_seen: "5 min ago".into(), active: true, online: false }
}

fn rig() -> (MemRemote, H) {
    let m = MemRemote::new();
    m.put_device(device("d1", "Maria's phone"), &[("sound", false)]);
    m.put_device(device("d2", "Tablet"), &[("sound", false)]);
    m.put_kept("d1", "20 Dec 2026");
    let mut h = host(RemotePanel::new(Rc::new(m.clone()), "connect", "Connect a client", KEYWORDS_CONNECT, &[Section::Connect]), TALL);
    key(&mut h, 'k');
    h.record();
    (m, h)
}

#[test]
fn a_device_kept_signed_in_says_until_when_and_has_a_sign_out_button_and_one_that_is_not_has_neither() {
    let (_m, mut h) = rig();
    let l = h.record();
    assert!(has_text(&l, "Signed in until 20 Dec 2026"), "{:?}", l.texts());
    assert_eq!(names(&l).iter().filter(|n| n.starts_with("Sign out this device")).count(), 1, "only the kept device has the button: {:?}", names(&l));
    assert_eq!(l.texts().iter().filter(|t| t.contains("Signed in until")).count(), 1);
}

#[test]
fn the_sign_out_button_asks_first_and_a_no_changes_nothing_and_a_yes_ends_it_and_is_audited_by_name_and_id() {
    let (m, mut h) = rig();
    tap_starting(&mut h, "Sign out this device");
    assert!(h.app.p.asking(), "asks first");
    assert!(h.app.p.question().unwrap().contains("Sign out Maria's phone"), "{:?}", h.app.p.question());
    assert!(m.signed_in_until("d1").is_some(), "nothing ends before the answer");
    press(&mut h, UiKey::Esc);
    assert!(!h.app.p.asking() && m.signed_in_until("d1").is_some());
    tap_starting(&mut h, "Sign out this device");
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert!(m.signed_in_until("d1").is_none(), "its kept sign-in ended");
    assert!(m.devices().iter().all(|d| d.active), "the device stays added: it signs in with the password");
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.client_signout" && d == "Maria's phone d1"), "{:?}", m.audit_log());
    let l = h.record();
    assert!(!has_text(&l, "Signed in until"), "{:?}", l.texts());
}

#[test]
fn the_chat_tool_asks_and_signs_out_one_device_or_all_and_only_for_an_administrator() {
    let (m, h) = rig();
    let mut p = h.app.p;
    let specs = p.tool_specs();
    let spec = specs.iter().find(|t| t.name == "client_device_signout").expect("the chat tool exists");
    assert!(spec.ask, "it asks the person first");
    assert!(p.run_tool("client_devices", "{}").unwrap().contains("signed in until 20 Dec 2026"), "the list says who is kept");
    assert!(p.run_tool("client_device_signout", r#"{"id":"Tablet"}"#).unwrap().contains("was not kept signed in"), "nothing to end is said, not an error");
    assert!(m.audit_log().iter().all(|(a, _)| a != "settings.client_signout"), "nothing changed, nothing audited");
    assert!(p.run_tool("client_device_signout", r#"{"id":"nobody"}"#).is_err());
    assert!(p.run_tool("client_device_signout", "{}").is_err(), "it needs a device or all");
    let said = p.run_tool("client_device_signout", r#"{"id":"d1"}"#).unwrap();
    assert!(said.contains("Maria's phone") && said.contains("signed out"), "{said}");
    assert!(m.signed_in_until("d1").is_none());
    m.put_kept("d1", "21 Dec 2026");
    m.put_kept("d2", "22 Dec 2026");
    let all = p.run_tool("client_device_signout", r#"{"all":true}"#).unwrap();
    assert!(all.contains("Every device"), "{all}");
    assert!(m.signed_in_until("d1").is_none() && m.signed_in_until("d2").is_none());
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.client_signout" && d == "everywhere"), "{:?}", m.audit_log());
    m.put_kept("d1", "23 Dec 2026");
    m.set_admin(false);
    assert!(p.run_tool("client_device_signout", r#"{"id":"d1"}"#).is_err());
    assert!(m.signed_in_until("d1").is_some(), "a person who is not an administrator changes nothing");
}

// F-CLIENT-14 (D-CONN-2): how long a kept sign-in lasts is a choice on the Connect a client page (Off, 1, 7, 14, 30 days) for administrators, and a chat tool.

fn tap_choice(h: &mut H, name: &str) {
    tap(h, name);
}

#[test]
fn the_page_offers_off_1_7_14_and_30_days_with_the_current_one_marked_and_an_administrator_changes_it_and_it_is_audited() {
    let (m, mut h) = rig();
    let l = h.record();
    assert!(has_text(&l, "Keep signed in for"), "{:?}", l.texts());
    for w in ["Off", "1 day", "7 days", "14 days", "30 days"] {
        assert!(names(&l).iter().any(|n| n.starts_with(w)), "{w}: {:?}", names(&l));
    }
    assert!(names(&l).iter().any(|n| n == "14 days: on"), "the default is marked: {:?}", names(&l));
    tap_choice(&mut h, "7 days: off");
    assert_eq!(m.keep_days(), Some(7));
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.client_keep_days" && d == "7 days"), "{:?}", m.audit_log());
    tap_choice(&mut h, "Off: off");
    assert_eq!(m.keep_days(), Some(0));
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.client_keep_days" && d == "off"));
    m.set_admin(false);
    tap_choice(&mut h, "30 days: off");
    assert_eq!(m.keep_days(), Some(0), "a person who is not an administrator changes nothing");
}

#[test]
fn the_chat_tools_read_the_choice_free_and_change_it_asking_with_the_choices_named_and_only_for_an_administrator() {
    let (m, h) = rig();
    let mut p = h.app.p;
    let specs = p.tool_specs();
    assert!(!specs.iter().find(|t| t.name == "client_keep_days").expect("the read tool").ask);
    assert!(specs.iter().find(|t| t.name == "client_keep_days_set").expect("the change tool").ask);
    assert!(p.run_tool("client_keep_days", "{}").unwrap().contains("14 days"));
    assert!(p.run_tool("client_keep_days_set", r#"{"days":5}"#).unwrap_err().contains("0, 1, 7, 14 or 30"));
    assert!(p.run_tool("client_keep_days_set", "{}").is_err());
    assert!(p.run_tool("client_keep_days_set", r#"{"days":7}"#).unwrap().contains("7 days"));
    assert_eq!(m.keep_days(), Some(7));
    assert!(p.run_tool("client_keep_days_set", r#"{"days":0}"#).unwrap().contains("off"));
    assert!(p.run_tool("client_keep_days", "{}").unwrap().contains("off"));
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.client_keep_days" && d == "off"), "{:?}", m.audit_log());
    m.set_admin(false);
    assert!(p.run_tool("client_keep_days_set", r#"{"days":30}"#).is_err());
    assert_eq!(m.keep_days(), Some(0));
}

// Owner bug #38: the same device name enrolled four times is ONE row; one sign-out (after the card) ends every enrolment of that name.

fn many() -> (MemRemote, H) {
    let m = MemRemote::new();
    for (i, until) in [("e1", "22 Dec 2026"), ("e2", "21 Dec 2026"), ("e3", "22 Dec 2026"), ("e4", "22 Dec 2026")] {
        m.put_device(device(i, "IYAKKI app on SM-E156B"), &[("sound", false)]);
        m.put_kept(i, until);
    }
    m.put_device(device("t1", "Tablet"), &[("sound", false)]);
    let mut h = host(RemotePanel::new(Rc::new(m.clone()), "connect", "Connect a client", KEYWORDS_CONNECT, &[Section::Connect]), TALL);
    key(&mut h, 'k');
    h.record();
    (m, h)
}

#[test]
fn four_enrolments_of_one_name_are_one_row_with_a_count_and_one_sign_out_that_asks_first_and_ends_all_four() {
    let (m, mut h) = many();
    let l = h.record();
    let phone_rows = l.texts().iter().filter(|t| t.contains("SM-E156B") && !t.contains("Sign out")).count();
    assert_eq!(phone_rows, 1, "one row for the name: {:?}", l.texts());
    assert!(has_text(&l, "4 sign-ins"), "{:?}", l.texts());
    assert_eq!(names(&l).iter().filter(|n| n.starts_with("Sign out this device")).count(), 1, "one action: {:?}", names(&l));
    assert!(names(&l).iter().any(|n| n.starts_with("Sign out this device") && n.contains("SM-E156B")));
    tap_starting(&mut h, "Sign out this device");
    assert!(h.app.p.asking());
    assert!(m.signed_in_until("e1").is_some(), "nothing ends before the answer");
    press(&mut h, UiKey::Esc);
    assert!(["e1", "e2", "e3", "e4"].iter().all(|i| m.signed_in_until(i).is_some()));
    tap_starting(&mut h, "Sign out this device");
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert!(["e1", "e2", "e3", "e4"].iter().all(|i| m.signed_in_until(i).is_none()), "all four ended");
    assert!(m.devices().iter().all(|d| d.active), "they stay added");
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.client_signout" && d.starts_with("IYAKKI app on SM-E156B ") && d.contains("e4")), "{:?}", m.audit_log());
}
