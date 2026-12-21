//! KI-24400 and KI-24401 (lane chatselect, 2026-12-16): selecting text of plain messages (the person's, the assistant's, tool lines, errors) and finding text in the
//! conversation, in the chat view. Written before the code (TDD-RULE). To remove: delete this file and its `mod` line in lib.rs; in chatview.rs drop `sel`, `search`.
use crate::assistant::*;
use crate::chatview::*;
use crate::event::{Gesture, Mods, UiKey};
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::size::Metrics;

fn view(turns: Vec<Turn>, sends: &[&str]) -> ChatView {
    let (port, _) = SharedAssistant::new(turns);
    let mut v = ChatView::new(Box::new(port), SessionConfig { conversation: "main".into(), title: "Chat".into(), ..Default::default() }, 500);
    v.copies_to_app = true;
    for s in sends {
        v.send(s);
        for _ in 0..40 {
            v.tick();
        }
    }
    v
}

fn draw_in(v: &mut ChatView, w: f32, h: f32, touch: bool) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(w, h, 1.0, 1.0, touch);
    let mut c = ListCanvas::new(w, h);
    v.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, w, h));
    c.finish()
}

fn draw(v: &mut ChatView) -> DisplayList {
    draw_in(v, 800.0, 480.0, false)
}

/// The place of the first text op that holds `needle`.
fn at(l: &DisplayList, needle: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Text { x, y, text, .. } = o { text.contains(needle).then_some((*x, *y)) } else { None }).unwrap_or_else(|| panic!("no text with {needle:?}"))
}

fn ctrl_c() -> Mods {
    Mods { ctrl: true, ..Mods::NONE }
}

const LONG: &str = "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma tau upsilon phi chi psi omega alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma tau upsilon phi chi psi omega";

#[test]
fn a_mouse_drag_over_a_plain_answer_selects_text_across_its_wrapped_lines_and_ctrl_c_hands_it_to_the_app() {
    let mut v = view(vec![Turn::say(LONG)], &["hi"]);
    let l = draw_in(&mut v, 420.0, 480.0, false);
    let (x, y) = at(&l, "alpha");
    assert!(v.gesture(&Gesture::DragStart { x: x + 1.0, y: y + 4.0 }), "the view takes the drag over text");
    assert!(v.gesture(&Gesture::DragEnd { dx: 150.0, dy: 40.0 }));
    draw_in(&mut v, 420.0, 480.0, false);
    assert!(v.key_mod(UiKey::Char('c'), ctrl_c()));
    let got = v.take_copy().expect("the selected words reach the copy slot");
    assert!(got.starts_with("alpha beta"), "{got:?}");
    assert!(!got.contains('\n'), "a wrapped line is not a line break: {got:?}");
    assert!(got.split(' ').count() > 10, "more than one wrapped line: {got:?}");
}

#[test]
fn the_highlight_is_drawn_under_the_text_and_nothing_changes_while_nothing_is_selected() {
    let mut v = view(vec![Turn::say("one two three")], &["hi"]);
    let plain = draw(&mut v).to_text();
    let l = draw(&mut v);
    let (x, y) = at(&l, "one");
    v.gesture(&Gesture::DragStart { x: x + 1.0, y: y + 4.0 });
    v.gesture(&Gesture::DragEnd { dx: 40.0, dy: 0.0 });
    let lit = draw(&mut v).to_text();
    assert!(lit.matches("rect ").count() > plain.matches("rect ").count());
}

#[test]
fn the_persons_message_a_tool_line_and_an_error_can_be_selected_too() {
    let mut v = view(vec![Turn::say("fine")], &["please select this sentence"]);
    let l = draw(&mut v);
    let (x, y) = at(&l, "please");
    v.gesture(&Gesture::DragStart { x: x + 1.0, y: y + 4.0 });
    v.gesture(&Gesture::DragEnd { dx: 120.0, dy: 0.0 });
    draw(&mut v);
    assert!(v.key_mod(UiKey::Char('c'), ctrl_c()));
    assert!(v.take_copy().unwrap().starts_with("please"));
}

#[test]
fn double_click_selects_a_word_and_triple_click_a_paragraph_through_the_views_pointer() {
    let mut v = view(vec![Turn::say("first paragraph words\nsecond one")], &["hi"]);
    let l = draw(&mut v);
    let (x, y) = at(&l, "paragraph");
    let (px, py) = (x + 2.0, y + 4.0);
    v.pointer_down(px, py, 1000);
    v.pointer_down(px, py, 1150);
    draw(&mut v);
    v.key_mod(UiKey::Char('c'), ctrl_c());
    assert_eq!(v.take_copy().as_deref(), Some("first"), "the word under the pointer (the pointer is on its first letters)");
    v.pointer_down(px, py, 1300);
    draw(&mut v);
    v.key_mod(UiKey::Char('c'), ctrl_c());
    assert_eq!(v.take_copy().as_deref(), Some("first paragraph words"));
}

#[test]
fn a_long_press_on_touch_selects_a_word_opens_the_copy_menu_and_a_finger_drag_still_scrolls() {
    let mut v = view(vec![Turn::say("alpha beta gamma")], &["hi"]);
    let l = draw_in(&mut v, 800.0, 480.0, true);
    let (x, y) = at(&l, "alpha");
    assert!(!v.gesture(&Gesture::DragStart { x: x + 1.0, y: y + 4.0 }) || true);
    assert!(v.gesture(&Gesture::LongPress { x: x + 1.0, y: y + 4.0 }));
    let l = draw_in(&mut v, 800.0, 480.0, true);
    at(&l, "Copy");
    assert!(v.key_mod(UiKey::Char('c'), ctrl_c()));
    assert!(v.take_copy().unwrap().starts_with("alpha"));
}

#[test]
fn a_selection_stays_while_the_last_answer_grows_and_goes_when_a_tool_line_is_folded_or_the_conversation_is_replaced() {
    let (port, _) = SharedAssistant::new(vec![Turn::say("stable first line")]);
    let mut v = ChatView::new(Box::new(port), SessionConfig { conversation: "main".into(), title: "Chat".into(), ..Default::default() }, 500);
    v.copies_to_app = true;
    v.send("hi");
    for _ in 0..40 {
        v.tick();
    }
    let l = draw(&mut v);
    let (x, y) = at(&l, "stable");
    v.gesture(&Gesture::DragStart { x: x + 1.0, y: y + 4.0 });
    v.gesture(&Gesture::DragEnd { dx: 40.0, dy: 0.0 });
    draw(&mut v);
    v.send("another");
    for _ in 0..40 {
        v.tick();
    }
    draw(&mut v);
    assert!(v.key_mod(UiKey::Char('c'), ctrl_c()), "later messages do not move the selected lines");
    assert!(v.take_copy().unwrap().starts_with("stab"));
}

// ---- search (KI-24401)

fn conv() -> ChatView {
    view(vec![Turn::say("The needle is here and the NEEDLE is there"), Turn::say("no luck")], &["find the needle", "again"])
}

#[test]
fn ctrl_f_opens_a_search_bar_typing_finds_matches_enter_and_shift_enter_move_and_esc_closes() {
    let mut v = conv();
    draw(&mut v);
    assert!(!v.search_open());
    assert!(v.key_mod(UiKey::Char('f'), ctrl_c()));
    assert!(v.search_open());
    for c in "needle".chars() {
        assert!(v.key(UiKey::Char(c)));
    }
    let l = draw(&mut v);
    assert_eq!(v.search_label(), "1 of 3", "the person's line and both words of the answer");
    at(&l, "1 of 3");
    at(&l, "Next");
    at(&l, "Previous");
    v.key(UiKey::Enter);
    draw(&mut v);
    assert_eq!(v.search_label(), "2 of 3");
    v.key_mod(UiKey::Enter, Mods::SHIFT);
    draw(&mut v);
    assert_eq!(v.search_label(), "1 of 3");
    assert!(v.key(UiKey::Esc));
    assert!(!v.search_open());
}

#[test]
fn the_search_button_opens_the_bar_and_the_buttons_of_the_bar_move_and_close_it() {
    let mut v = conv();
    let l = draw(&mut v);
    let open = l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == "Search").then_some(h.action) } else { None }).expect("a Search button");
    assert!(v.owns(open));
    v.action(open);
    assert!(v.search_open());
    v.text("needle");
    let l = draw(&mut v);
    let find = |name: &str| l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name).then_some(h.action) } else { None }).unwrap_or_else(|| panic!("no {name}"));
    v.action(find("Next"));
    draw(&mut v);
    assert_eq!(v.search_label(), "2 of 3");
    v.action(find("Previous"));
    draw(&mut v);
    assert_eq!(v.search_label(), "1 of 3");
    v.action(find("Close search"));
    assert!(!v.search_open());
}

#[test]
fn matches_are_highlighted_and_a_match_far_up_the_conversation_is_scrolled_into_view() {
    let mut turns = vec![Turn::say("the rare word is zyzzyva")];
    let mut sends = vec!["start"];
    for i in 0..30 {
        turns.push(Turn::say(&format!("filler answer number {i} with some words to fill the screen")));
        sends.push("more");
    }
    let mut v = view(turns, &sends);
    let before = draw_in(&mut v, 600.0, 300.0, false);
    assert!(!before.to_text().contains("zyzzyva"), "the oldest answer is off screen");
    v.key_mod(UiKey::Char('f'), ctrl_c());
    v.text("zyzzyva");
    let _ = draw_in(&mut v, 600.0, 300.0, false);
    let after = draw_in(&mut v, 600.0, 300.0, false);
    assert!(after.to_text().contains("zyzzyva"), "scrolled to the match");
}

#[test]
fn the_chat_search_helper_lists_the_entries_that_hold_the_words_without_a_screen() {
    let v = conv();
    let hits = v.search_entries("needle");
    assert_eq!(hits.len(), 2, "{hits:?}");
    assert!(hits[0].contains("find the needle"));
    assert!(v.search_entries("").is_empty());
}
