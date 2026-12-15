//! F-SDK-1544 (added 2026-12-02, lane A2), the part written so far: add and take away a setting key of a step, and the history and the roll back of a flow from its editor.
//! To remove the feature: delete this file, its `mod` line in lib.rs and the code marked F-SDK-1544 in editor.rs and lib.rs. Written first and seen to fail before the
//! code existed (TDD-RULE.md).

use iyakki_ui_sdk::event::UiKey;
use iyakki_ui_sdk::flows::{MemFlows, PropKind};
use iyakki_ui_sdk::host::Host;

use super::slice_tests::{calls_of, has_control, has_text, host, key, press, tap, tap_last, typed};
use super::FlowsApp;

/// The demo account with the first flow's editor open (the first step chosen).
fn editor(mem: &MemFlows) -> Host<FlowsApp> {
    let mut h = host(mem, 1280, 720);
    key(&mut h, 'e');
    h
}

#[test]
fn a_setting_is_added_to_the_chosen_step_with_its_kind_found_from_its_value_and_saved_with_the_draft() {
    let mem = MemFlows::demo();
    let mut h = editor(&mem);
    assert!(has_control(&h.record(), "Add setting"));
    tap(&mut h, "Add setting");
    typed(&mut h, "retries");
    press(&mut h, UiKey::Tab);
    typed(&mut h, "3");
    tap(&mut h, "Add");
    assert!(h.app.edit_dirty() && h.app.edit_error().is_empty(), "{}", h.app.edit_error());
    assert!(has_text(&h.record(), "retries"), "{:?}", h.record().texts());
    // a switch and a text are told from a number by their value
    tap(&mut h, "Add setting");
    typed(&mut h, "verbose");
    press(&mut h, UiKey::Tab);
    typed(&mut h, "true");
    tap(&mut h, "Add");
    tap(&mut h, "Add setting");
    typed(&mut h, "note");
    press(&mut h, UiKey::Tab);
    typed(&mut h, "hello there");
    tap(&mut h, "Add");
    key(&mut h, 's');
    let props = mem.saved_draft("f1").unwrap().steps[0].props.clone();
    let of = |k: &str| props.iter().find(|p| p.key == k).map(|p| (p.value.clone(), p.kind));
    assert_eq!(of("retries"), Some(("3".to_string(), PropKind::Number)));
    assert_eq!(of("verbose"), Some(("true".to_string(), PropKind::Bool)));
    assert_eq!(of("note"), Some(("hello there".to_string(), PropKind::Text)));
    assert_eq!(props.len(), 5, "the two it had stay: {props:?}");
}

#[test]
fn a_setting_with_no_name_a_bad_name_or_a_name_the_step_has_is_refused_in_words_and_changes_nothing() {
    let mem = MemFlows::demo();
    let mut h = editor(&mem);
    for (name, why) in [("", "needs a name"), ("two words", "letters, digits and _"), ("url", "already has a setting called url")] {
        tap(&mut h, "Add setting");
        typed(&mut h, name);
        press(&mut h, UiKey::Tab);
        typed(&mut h, "x");
        tap(&mut h, "Add");
        let shown = h.record().texts().join(" ");
        let said = format!("{} {shown}", h.app.edit_error());
        assert!(said.contains(why), "{name}: {said}");
        assert!(!h.app.edit_dirty(), "{name}: nothing changed");
    }
}

#[test]
fn a_setting_is_taken_away_after_asking_the_name_row_cannot_be_and_undo_brings_it_back() {
    let mem = MemFlows::demo();
    let mut h = editor(&mem);
    assert!(!has_control(&h.record(), "Remove setting"), "no setting is chosen yet");
    press(&mut h, UiKey::Right);
    assert!(!has_control(&h.record(), "Remove setting"), "the Name row stays");
    press(&mut h, UiKey::Down); // url
    tap(&mut h, "Remove setting");
    assert!(h.app.asking() && has_text(&h.record(), "url"), "{:?}", h.record().texts());
    assert!(!h.app.edit_dirty(), "nothing goes before the yes");
    tap_last(&mut h, "Remove");
    assert!(h.app.edit_dirty());
    key(&mut h, 's');
    assert!(!mem.saved_draft("f1").unwrap().steps[0].props.iter().any(|p| p.key == "url"));
    key(&mut h, 'u');
    key(&mut h, 's');
    assert!(mem.saved_draft("f1").unwrap().steps[0].props.iter().any(|p| p.key == "url"), "undo brought it back");
}

#[test]
fn the_history_of_the_flow_opens_from_the_editor_when_nothing_is_unsaved_and_back_returns_to_the_editor() {
    let mem = MemFlows::demo();
    let mut h = editor(&mem);
    key(&mut h, 'd'); // deletes the chosen step: the draft has a change not saved
    tap(&mut h, "History");
    assert!(h.app.edit_error().contains("Save or leave your changes first"), "{}", h.app.edit_error());
    assert_eq!(h.app.page_kind(), None);
    key(&mut h, 'u'); // undo: the draft is as saved
    tap(&mut h, "History");
    assert_eq!(h.app.page_kind(), Some("history"));
    assert!(has_text(&h.record(), "Version 3 (running now)"), "{:?}", h.record().texts());
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.editing(), Some("f1"), "back is the editor again");
    assert_eq!(calls_of(&mem, "history"), vec!["f1".to_string()]);
}

#[test]
fn rolling_back_from_the_history_of_the_editor_brings_the_old_steps_into_the_editor_after_asking() {
    let mem = MemFlows::demo();
    let mut h = editor(&mem);
    tap(&mut h, "History");
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Down); // version 1
    tap(&mut h, "Go back to this version");
    tap_last(&mut h, "Go back");
    assert!(h.app.page_notice().contains("Published again as version 4"), "{}", h.app.page_notice());
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.editing(), Some("f1"));
    assert!(!has_text(&h.record(), "Send the mail"), "version 1 has one step: the editor read the draft again");
}
