//! The Browse button of a path field in a form of this area (F-SDK-486): with the person's files given by the host it opens the SDK's file chooser and
//! the chosen file lands in the field as a full path; with none it says to type the path, as before.

use super::kit_tests::*;
use crate::ports::*;
use crate::vpn::VpnPanel;
use iyakki_settings_panel::pick::{set_files_source, FilesSource};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::files::MemFiles;
use std::rc::Rc;

type H = iyakki_ui_sdk::host::Host<PanelApp<VpnPanel>>;

const BROWSE: &str = "Browse for Profile file (.conf or .ovpn)";

fn vpn() -> (MemVpn, H) {
    let m = MemVpn::new();
    let h = host(VpnPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn give_files() {
    set_files_source(Some(Rc::new(|| {
        let mut f = MemFiles::new();
        f.put("docs/office.conf", "[Interface]");
        f.put("readme.txt", "r");
        Some(FilesSource { port: Box::new(f), home: "/home/test".to_string() })
    })));
}

#[test]
fn without_the_persons_files_browse_says_to_type_the_path() {
    set_files_source(None);
    let (_m, mut h) = vpn();
    key(&mut h, 'i');
    fill(&mut h, &[F::T("Office 2")]);
    tap(&mut h, BROWSE);
    let l = h.record();
    assert!(!has_text(&l, "Choose"), "no chooser without files: {:?}", names(&l));
    assert!(h.app.p.status().is_some_and(|s| !s.0 && s.1.contains("no file picker")));
}

#[test]
fn browse_opens_the_chooser_and_the_chosen_file_is_the_full_path_in_the_field() {
    give_files();
    let (m, mut h) = vpn();
    key(&mut h, 'i');
    fill(&mut h, &[F::T("Office 2")]);
    tap(&mut h, BROWSE);
    let l = h.record();
    assert!(has_text(&l, "Choose") && has_text(&l, "Cancel"), "the chooser is open: {:?}", names(&l));
    // open the folder, then choose the file with a tap and Select
    let a = action_starting(&l, "docs").unwrap_or_else(|| panic!("no docs row: {:?}", names(&l)));
    h.event(&UiEvent::Action(a));
    let l = h.record();
    let a = action_starting(&l, "office.conf").unwrap_or_else(|| panic!("no office.conf row: {:?}", names(&l)));
    h.event(&UiEvent::Action(a));
    let l = h.record();
    assert!(!has_text(&l, "Choose"), "the chooser closed");
    assert!(h.app.p.form_open(), "the form is still open with the path in it");
    press(&mut h, UiKey::Enter);
    assert!(!h.app.p.form_open(), "{:?}", h.app.p.status());
    assert_eq!(m.imported(), vec![("Office 2".to_string(), VpnSource::File("/home/test/docs/office.conf".to_string()))]);
    set_files_source(None);
}

/// 2026-12-04 (owner photo of the Lenovo): the folders of the home are listed, a folder opens, only the profile files show (.conf, .ovpn) until
/// Show all files is on, and a tap on a file chooses it and fills the Profile file field.
#[test]
fn the_vpn_chooser_lists_folders_filters_softly_and_a_tap_on_a_file_fills_the_field() {
    give_files();
    let (m, mut h) = vpn();
    key(&mut h, 'i');
    fill(&mut h, &[F::T("Office 3")]);
    tap(&mut h, BROWSE);
    let l = h.record();
    assert!(action_starting(&l, "docs").is_some(), "the folder is listed: {:?}", names(&l));
    assert!(action_starting(&l, "readme.txt").is_none(), "a text file is not a profile: hidden by the soft filter");
    tap(&mut h, "Show all files");
    let l = h.record();
    assert!(action_starting(&l, "readme.txt").is_some(), "Show all files lists it: {:?}", names(&l));
    let a = action_starting(&l, "docs").unwrap();
    h.event(&UiEvent::Action(a));
    let l = h.record();
    let a = action_starting(&l, "office.conf").unwrap_or_else(|| panic!("no office.conf row: {:?}", names(&l)));
    h.event(&UiEvent::Action(a));
    assert!(!has_text(&h.record(), "Choose"), "one tap chose the file and closed the chooser");
    press(&mut h, UiKey::Enter);
    assert_eq!(m.imported(), vec![("Office 3".to_string(), VpnSource::File("/home/test/docs/office.conf".to_string()))]);
    set_files_source(None);
}

#[test]
fn cancel_closes_the_chooser_and_changes_nothing() {
    give_files();
    let (m, mut h) = vpn();
    key(&mut h, 'i');
    fill(&mut h, &[F::T("Office 2")]);
    tap(&mut h, BROWSE);
    // Esc goes to the chooser, not to the form under it (the form has a Cancel of its own)
    press(&mut h, UiKey::Esc);
    let l = h.record();
    assert!(!has_text(&l, "Choose") && h.app.p.form_open());
    assert!(m.imported().is_empty());
    set_files_source(None);
}

/// F-SDK-870 (kit): a long form in a short pane moves under a finger's drag (the Settings host gives the finger to the page). Before the kit routed
/// `Gesture` to an open form, the drag was dropped and the form stayed where it was.
#[test]
fn a_long_form_moves_under_a_finger_drag() {
    use iyakki_ui_sdk::event::Gesture;
    let mut h = host(VpnPanel::new(Box::new(MemVpn::new())), (360, 220));
    key(&mut h, 'i');
    let before = h.record();
    assert!(h.app.p.form_open(), "i opens the import form");
    h.event(&UiEvent::Gesture(Gesture::DragStart { x: 180.0, y: 110.0 }));
    h.event(&UiEvent::Gesture(Gesture::Drag { dx: 0.0, dy: -90.0 }));
    assert_ne!(before.to_text(), h.record().to_text(), "the finger moved the form's body");
}
