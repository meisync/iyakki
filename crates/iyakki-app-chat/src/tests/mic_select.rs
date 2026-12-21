//! Lane chatsel (owner, 2026-12-16; KI-31000, KI-31001): the microphone in the message box, drawn only where this window can dictate, and the pointer path
//! that selects the words of the conversation. Written before the code (TDD-RULE). To remove: delete this file and its `mod` line.

use super::*;
use iyakki_ui_sdk::chatdesk::SWITCH_DICTATE;
use iyakki_ui_sdk::dictation::MemDictation;

/// The mic in the field is a button of its own, named so that the switch of the top row ("Dictate") stays the only control with that name.
const MIC: &str = "Dictate by voice";

fn dictating_desk() -> (Host<ChatApp>, MemChatDesk, MemDictation) {
    let d = MemChatDesk::new();
    d.offer(&[SWITCH_DICTATE]);
    let m = MemDictation::demo();
    d.set_dictation(Some(m.clone()));
    (host_over(d.clone(), 1280, 720), d, m)
}

#[test]
fn the_message_box_has_a_mic_button_only_where_this_window_can_dictate() {
    let (mut h, _) = host();
    assert!(hit_of(&h.record(), MIC).is_none(), "no microphone: nothing to press: {:?}", names(&h.record()));
    let (mut o, _, _) = dictating_desk();
    let l = o.record();
    let (r, hit) = hit_of(&l, MIC).unwrap_or_else(|| panic!("no mic button: {:?}", names(&l)));
    assert_eq!(hit.role, Role::Button);
    let (field, _) = hit_of(&l, "Ask the assistant").expect("the message field");
    assert!(r.x >= field.x && r.right() <= field.right() + 0.5 && r.y >= field.y - 0.5 && r.bottom() <= field.bottom() + 0.5, "the mic sits inside the box: {r:?} in {field:?}");
}

#[test]
fn the_mic_button_starts_and_stops_dictation_into_the_box_through_the_same_path_as_the_switch() {
    let (mut h, _, m) = dictating_desk();
    type_in(&mut h, "hello");
    tap(&mut h, MIC);
    assert!(h.app.dictating() && m.listening(), "the mic opens the microphone through the core's port");
    assert!(hit_of(&h.record(), MIC).is_some_and(|(_, hit)| hit.state & Hit::CHECKED != 0), "the mic shows that it listens");
    assert!(checked_is(&mut h, "Dictate", true), "the switch of the top row says the same");
    m.hear("good");
    m.hear("morning");
    tick(&mut h);
    assert_eq!(h.app.chat().input, "hello good morning");
    tap(&mut h, MIC);
    assert!(!h.app.dictating() && !m.listening());
    assert!(hit_of(&h.record(), MIC).is_some_and(|(_, hit)| hit.state & Hit::CHECKED == 0));
}

#[test]
fn a_refused_microphone_says_why_and_the_mic_stays_off() {
    let (mut h, _, m) = dictating_desk();
    m.set_allowed(false);
    tap(&mut h, MIC);
    assert_eq!(h.app.error(), "You have not allowed the microphone for this account.");
    assert!(!h.app.dictating() && !m.listening());
}

#[test]
fn the_mic_is_reachable_by_chat_through_the_dictate_tool_which_asks_every_time() {
    assert!(tool_specs().iter().find(|t| t.name == "chat_dictate").is_some_and(|t| t.ask), "the one tool of the switch and of the mic");
    let (mut h, d, m) = dictating_desk();
    call_tool(&mut h, &d, "chat_dictate", "{\"on\":true}", true);
    assert!(h.app.dictating() && m.listening(), "the tool opens the same microphone as the mic button");
}

#[test]
fn the_mic_has_a_finger_sized_target_at_every_size_and_is_not_left_out_of_a_phone_screen() {
    for (w, hh) in SIZES {
        let (mut h, _, _) = dictating_desk();
        let l = size(&mut h, w, hh);
        let (r, _) = hit_of(&l, MIC).unwrap_or_else(|| panic!("no mic at {w}x{hh}: {:?}", names(&l)));
        assert!(r.w >= 24.0 && r.h >= 24.0, "{w}x{hh}: {r:?}");
        assert!(r.right() <= w as f32 + 0.5 && r.bottom() <= hh as f32 + 0.5, "{w}x{hh}: {r:?}");
    }
}

#[test]
fn the_chat_asks_the_shell_for_the_mouse_press_and_the_finger_so_the_words_can_be_selected() {
    let (h, _) = host();
    assert!(iyakki_ui_sdk::app::UiApp::wants_text_select(&h.app), "KI-31000: the shell sends the press, the drag and the lift of the mouse over the text");
    assert!(h.app.wants_touch(), "a long press of a finger selects a word");
}

#[test]
fn a_mouse_drag_over_an_answer_through_the_hosts_pointer_selects_words_and_ctrl_c_copies_them() {
    let (mut h, d) = host();
    d.script(vec![Turn::say("alpha beta gamma delta epsilon")]);
    type_in(&mut h, "hi");
    enter(&mut h);
    settle(&mut h);
    let l = h.record();
    let (x, y) = l.ops.iter().find_map(|o| if let Op::Text { x, y, text, .. } = o { text.contains("alpha").then_some((*x, *y)) } else { None }).expect("the answer is drawn");
    h.mouse(x + 1.0, y + 4.0, Phase::Down, 0);
    h.mouse(x + 60.0, y + 4.0, Phase::Move, 40);
    h.mouse(x + 140.0, y + 4.0, Phase::Move, 80);
    h.mouse(x + 140.0, y + 4.0, Phase::Up, 120);
    h.record();
    h.key(UiKey::Char('c'), Mods::CTRL);
    let got = d.clipboard().unwrap_or_default();
    assert!(got.starts_with("alpha"), "{got:?}");
}

fn answered_host() -> (Host<ChatApp>, MemChatDesk, (f32, f32)) {
    let (mut h, d) = host();
    d.script(vec![Turn::say("alpha beta gamma delta epsilon")]);
    type_in(&mut h, "hi");
    enter(&mut h);
    settle(&mut h);
    let l = h.record();
    let at = l.ops.iter().find_map(|o| if let Op::Text { x, y, text, .. } = o { text.contains("alpha").then_some((*x, *y)) } else { None }).expect("the answer is drawn");
    (h, d, at)
}

fn right_click(h: &mut Host<ChatApp>, x: f32, y: f32) {
    use iyakki_ui_sdk::event::{Pointer, SECONDARY};
    h.event(&UiEvent::Pointer(Pointer { id: SECONDARY, x, y, phase: Phase::Down, t_ms: 200 }));
    h.event(&UiEvent::Pointer(Pointer { id: SECONDARY, x, y, phase: Phase::Up, t_ms: 240 }));
}

#[test]
fn a_right_click_over_the_conversation_opens_a_menu_with_select_all_and_copy_that_copies_through_the_shell_clipboard() {
    let (mut h, d, (x, y)) = answered_host();
    assert!(iyakki_ui_sdk::app::UiApp::wants_secondary(&h.app), "the shell sends the right button to the chat");
    assert!(hit_of(&h.record(), "Select all").is_none(), "no menu before the click");
    right_click(&mut h, x + 5.0, y + 4.0);
    assert!(hit_of(&h.record(), "Select all").is_some(), "the menu is open: {:?}", names(&h.record()));
    tap(&mut h, "Select all");
    h.record();
    h.key(UiKey::Char('c'), Mods::CTRL);
    let got = d.clipboard().unwrap_or_default();
    assert!(got.contains("alpha beta gamma delta epsilon"), "{got:?}");
}

#[test]
fn the_menu_of_a_right_click_over_a_selection_has_copy_and_the_find_marks_do_not_break_the_selection() {
    let (mut h, d, _) = answered_host();
    // Find lights the words; a drag over them still selects, and the copy still hands over the selection
    h.key(UiKey::Char('f'), Mods::CTRL);
    type_in(&mut h, "beta");
    let l = h.record();
    let (x, y) = l.ops.iter().find_map(|o| if let Op::Text { x, y, text, .. } = o { text.contains("alpha").then_some((*x, *y)) } else { None }).expect("the answer is drawn under the bar");
    h.mouse(x + 1.0, y + 4.0, Phase::Down, 0);
    h.mouse(x + 90.0, y + 4.0, Phase::Move, 40);
    h.mouse(x + 90.0, y + 4.0, Phase::Up, 80);
    h.record();
    right_click(&mut h, x + 20.0, y + 4.0);
    let l = h.record();
    assert!(hit_of(&l, "Select all").is_some(), "the menu is open over the selection: {:?}", names(&l));
    h.key(UiKey::Char('c'), Mods::CTRL);
    let got = d.clipboard().unwrap_or_default();
    assert!(got.starts_with("alpha"), "the selection was copied: {got:?}");
    assert!(h.app.chat().search_label().contains("1 of 1"), "Find still counts: {:?}", h.app.chat().search_label());
}
