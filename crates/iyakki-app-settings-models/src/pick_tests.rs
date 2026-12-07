//! 2026-12-04 (lane file-picker): the Browse button of a path field on the Models pages opens the shared SDK chooser (it did nothing before) and the chosen
//! file lands in the field.

use super::kit_tests::*;
use crate::ports::*;
use crate::skills;
use iyakki_settings_panel::pick::{set_files_source, FilesSource};
use iyakki_ui_sdk::files::MemFiles;
use iyakki_ui_sdk::event::UiEvent;
use std::rc::Rc;

#[test]
fn browse_on_the_skill_import_form_opens_the_shared_chooser_and_a_tap_on_a_file_fills_the_field() {
    set_files_source(Some(Rc::new(|| {
        let mut f = MemFiles::new();
        f.put("skills/fox.md", "---\nname: fox\n---\nx");
        Some(FilesSource { port: Box::new(f), home: "/home/test".to_string() })
    })));
    let mut h = host(skills::panel(Box::new(MemSkills::new(true))), TALL);
    key(&mut h, 'i');
    tap(&mut h, "Browse for File path");
    let l = h.record();
    assert!(has_text(&l, "Choose") && has_text(&l, "Cancel"), "the chooser is open: {:?}", names(&l));
    let a = action_part(&l, "skills").unwrap_or_else(|| panic!("no skills folder row: {:?}", names(&l)));
    h.event(&UiEvent::Action(a));
    let l = h.record();
    let a = action_part(&l, "fox.md").unwrap_or_else(|| panic!("no fox.md row: {:?}", names(&l)));
    h.event(&UiEvent::Action(a));
    let l = h.record();
    assert!(!has_text(&l, "Choose"), "one tap chose the file");
    assert!(has_text(&l, "/home/test/skills/fox.md"), "the field holds the whole path: {:?}", l.texts());
    set_files_source(None);
}
