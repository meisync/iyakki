//! F-SDK-624a: a link and a code Copy button in an answer (drawn by the SDK rich text) reach the person's copy slot; the app opens no address.
//! Written before the app took them (TDD-RULE). To remove: delete this file and its `mod` line in tests.rs.

use super::*;

#[test]
fn a_pressed_link_of_an_answer_is_copied_never_opened_and_a_code_copy_button_copies_the_code() {
    let (mut h, d) = host();
    d.script(vec![Turn::say("Read [the guide](https://example.org/guide) now.\n```\nrun --now\n```")]);
    type_in(&mut h, "help");
    enter(&mut h);
    tap(&mut h, "Copy code");
    assert_eq!(d.clipboard().as_deref(), Some("run --now"));
    let l = h.record();
    let a = l.ops.iter().find_map(|o| if let iyakki_ui_sdk::list::Op::Hit(_, hit) = o { (hit.role == iyakki_ui_sdk::canvas::Role::Link).then_some(hit.action) } else { None }).expect("a link region");
    h.event(&iyakki_ui_sdk::event::UiEvent::Action(a));
    assert_eq!(d.clipboard().as_deref(), Some("https://example.org/guide"));
}

#[test]
fn a_refused_copy_of_a_link_is_a_red_line_and_the_chat_goes_on() {
    let (mut h, d) = host();
    d.script(vec![Turn::say("See https://example.org/x")]);
    type_in(&mut h, "help");
    enter(&mut h);
    d.refuse_clipboard(Some("the clipboard is full"));
    let l = h.record();
    let a = l.ops.iter().find_map(|o| if let iyakki_ui_sdk::list::Op::Hit(_, hit) = o { (hit.role == iyakki_ui_sdk::canvas::Role::Link).then_some(hit.action) } else { None }).expect("a link region");
    h.event(&iyakki_ui_sdk::event::UiEvent::Action(a));
    assert_eq!(h.app.error(), "the clipboard is full");
}

fn link_rect(h: &mut impl HostRecord) -> iyakki_ui_sdk::geom::Rect {
    h.rec().ops.iter().find_map(|o| if let iyakki_ui_sdk::list::Op::Hit(r, hit) = o { (hit.role == iyakki_ui_sdk::canvas::Role::Link).then_some(*r) } else { None }).expect("a link region")
}

trait HostRecord {
    fn rec(&mut self) -> iyakki_ui_sdk::list::DisplayList;
}

impl<A: iyakki_ui_sdk::app::UiApp> HostRecord for iyakki_ui_sdk::host::Host<A> {
    fn rec(&mut self) -> iyakki_ui_sdk::list::DisplayList {
        self.record()
    }
}

#[test]
fn words_selected_in_an_answer_are_what_ctrl_c_copies_and_a_long_press_menu_copies_one_word() {
    use iyakki_ui_sdk::event::{Gesture, Mods, UiEvent, UiKey};
    let (mut h, d) = host();
    d.script(vec![Turn::say("Read [the guide](https://example.org/guide) now.")]);
    type_in(&mut h, "help");
    enter(&mut h);
    let r = link_rect(&mut h);
    h.event(&UiEvent::Gesture(Gesture::DragStart { x: r.x + 2.0, y: r.y + r.h / 2.0 }));
    h.event(&UiEvent::Gesture(Gesture::DragEnd { dx: r.w - 4.0, dy: 0.0 }));
    h.record();
    h.event(&UiEvent::KeyMod(UiKey::Char('c'), Mods { ctrl: true, ..Mods::NONE }));
    let got = d.clipboard().expect("the selected words are in the copy slot");
    assert!(got.contains("guide") && !got.contains("Read"), "{got:?}");
    // a long press selects the word under the finger and the menu's Copy copies it
    let r = link_rect(&mut h);
    h.event(&UiEvent::Gesture(Gesture::LongPress { x: r.x + 3.0, y: r.y + r.h / 2.0 }));
    // the menu is drawn last, so its Copy is the last one (the answer's own Copy chip is another control)
    let menu_copy = h.record().ops.iter().filter_map(|o| if let iyakki_ui_sdk::list::Op::Hit(_, hit) = o { (hit.name == "Copy").then_some(hit.action) } else { None }).last().expect("the menu's Copy");
    h.event(&UiEvent::Action(menu_copy));
    assert_eq!(d.clipboard().as_deref(), Some("the"));
}
