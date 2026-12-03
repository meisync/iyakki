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
    assert!(!has_text(&l, "Select"), "no chooser without files: {:?}", names(&l));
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
    assert!(has_text(&l, "Select") && has_text(&l, "Cancel"), "the chooser is open: {:?}", names(&l));
    // open the folder, then choose the file with a tap and Select
    let a = action_starting(&l, "docs").unwrap_or_else(|| panic!("no docs row: {:?}", names(&l)));
    h.event(&UiEvent::Action(a));
    let l = h.record();
    let a = action_starting(&l, "office.conf").unwrap_or_else(|| panic!("no office.conf row: {:?}", names(&l)));
    h.event(&UiEvent::Action(a));
    tap(&mut h, "Select");
    let l = h.record();
    assert!(!has_text(&l, "Select"), "the chooser closed");
    assert!(h.app.p.form_open(), "the form is still open with the path in it");
    press(&mut h, UiKey::Enter);
    assert!(!h.app.p.form_open(), "{:?}", h.app.p.status());
    assert_eq!(m.imported(), vec![("Office 2".to_string(), VpnSource::File("/home/test/docs/office.conf".to_string()))]);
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
    assert!(!has_text(&l, "Select") && h.app.p.form_open());
    assert!(m.imported().is_empty());
    set_files_source(None);
}
