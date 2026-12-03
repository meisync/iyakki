//! The Browse button of a path field in the Backup forms (F-SDK-501): with the person's files given by the host it opens the SDK's file chooser (a folder
//! chooser for a field that names a folder) and the chosen folder lands in the field as a full path.

use super::kit_tests::*;
use crate::backup::BackupPanel;
use crate::ports::*;
use iyakki_settings_panel::pick::{set_files_source, FilesSource};
use iyakki_ui_sdk::files::MemFiles;
use std::rc::Rc;

const BROWSE: &str = "Browse for Folder or stick to write to";

fn give_files() {
    set_files_source(Some(Rc::new(|| {
        let mut f = MemFiles::new();
        f.put("stick/readme.txt", "r");
        Some(FilesSource { port: Box::new(f), home: "/home/test/".to_string() })
    })));
}

#[test]
fn browse_opens_a_folder_chooser_and_the_chosen_folder_is_a_full_path_in_the_field() {
    give_files();
    let m = MemBackup::new(true);
    let mut h = host(BackupPanel::new(Box::new(m.clone())), TALL);
    key(&mut h, 'b');
    tap(&mut h, BROWSE);
    let l = h.record();
    assert!(has_text(&l, "Select") && has_text(&l, "stick"), "the chooser lists the home: {:?}", names(&l));
    // go into the folder, then take the folder shown
    let a = action_starting(&l, "stick").unwrap_or_else(|| panic!("no stick row: {:?}", names(&l)));
    h.event(&iyakki_ui_sdk::event::UiEvent::Action(a));
    h.event(&iyakki_ui_sdk::event::UiEvent::Action(a));
    tap(&mut h, "Select");
    let l = h.record();
    assert!(!has_text(&l, "Select"), "the chooser closed: {:?}", names(&l));
    assert!(has_text(&l, "/home/test/stick"), "the field holds the full path: {:?}", l.texts());
    set_files_source(None);
}

#[test]
fn escape_in_the_folder_chooser_closes_it_and_the_field_keeps_its_path() {
    give_files();
    let m = MemBackup::new(true);
    let mut h = host(BackupPanel::new(Box::new(m.clone())), TALL);
    key(&mut h, 'b');
    tap(&mut h, BROWSE);
    assert!(has_text(&h.record(), "Select"));
    h.event(&iyakki_ui_sdk::event::UiEvent::Key(iyakki_ui_sdk::event::UiKey::Esc));
    let l = h.record();
    assert!(!has_text(&l, "Select") && !has_text(&l, "/home/test/stick"), "the chooser closed and nothing was chosen: {:?}", l.texts());
    set_files_source(None);
}

#[test]
fn without_the_persons_files_browse_opens_nothing_and_the_path_is_typed() {
    set_files_source(None);
    let m = MemBackup::new(true);
    let mut h = host(BackupPanel::new(Box::new(m.clone())), TALL);
    key(&mut h, 'b');
    tap(&mut h, BROWSE);
    let l = h.record();
    assert!(!has_text(&l, "Select") && has_text(&l, "Back up your data"));
}
