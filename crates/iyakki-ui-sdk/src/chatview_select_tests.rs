//! F-SDK-624a (2026-12-08, lane sdkC): selection and copy in a rich answer of the chat view, and the menu on a long press. Written before the code
//! (TDD-RULE). A plain answer keeps the chat's own lines and has none of this (open in the row's Notes). To remove: delete this file and its `mod` line
//! in lib.rs; in chatview.rs drop `key_mod`, the rich part of `gesture`, `menu` and `selected_in_answer`.
use crate::assistant::*;
use crate::canvas::Role;
use crate::chatview::*;
use crate::event::{Gesture, Mods, UiKey};
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::size::Metrics;

fn view(answer: &str) -> ChatView {
    let (port, _) = SharedAssistant::new(vec![Turn::say(answer)]);
    let mut v = ChatView::new(Box::new(port), SessionConfig { conversation: "main".into(), title: "Chat".into(), ..Default::default() }, 500);
    v.copies_to_app = true;
    v.send("hi");
    v
}

fn draw(v: &mut ChatView) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(800.0, 480.0, 1.0, 1.0, false);
    let mut c = ListCanvas::new(800.0, 480.0);
    v.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, 800.0, 480.0));
    c.finish()
}

fn link_rect(l: &DisplayList) -> Rect {
    l.ops.iter().find_map(|o| if let Op::Hit(r, h) = o { (h.role == Role::Link).then_some(*r) } else { None }).expect("a link region")
}

fn ctrl() -> Mods {
    Mods { ctrl: true, ..Mods::NONE }
}

const ANSWER: &str = "Read [the guide](https://example.org/guide) first.";

#[test]
fn a_mouse_drag_over_an_answer_selects_words_and_ctrl_c_hands_them_to_the_app() {
    let mut v = view(ANSWER);
    let r = link_rect(&draw(&mut v));
    let (y, x0) = (r.y + r.h / 2.0, r.x + 2.0);
    assert!(v.gesture(&Gesture::DragStart { x: x0, y }));
    assert!(v.gesture(&Gesture::DragEnd { dx: r.w - 4.0, dy: 0.0 }));
    draw(&mut v);
    assert!(v.key_mod(UiKey::Char('c'), ctrl()));
    let got = v.take_copy().expect("the words reach the app's copy slot");
    assert!(got.contains("guide"), "{got:?}");
    assert!(v.take_copy().is_none(), "handed once");
}

#[test]
fn ctrl_c_with_nothing_selected_is_not_the_views_and_a_window_that_cannot_copy_says_so() {
    let mut v = view(ANSWER);
    draw(&mut v);
    assert!(!v.key_mod(UiKey::Char('c'), ctrl()), "nothing selected: the key is the app's");
    let mut w = view(ANSWER);
    w.copies_to_app = false;
    let r = link_rect(&draw(&mut w));
    w.gesture(&Gesture::DragStart { x: r.x + 2.0, y: r.y + r.h / 2.0 });
    w.gesture(&Gesture::DragEnd { dx: r.w - 4.0, dy: 0.0 });
    draw(&mut w);
    assert!(w.key_mod(UiKey::Char('c'), ctrl()));
    assert!(w.take_copy().is_none());
    assert!(w.toasts().iter().any(|t| t.contains("cannot copy")), "{:?}", w.toasts());
}

#[test]
fn a_long_press_on_a_word_selects_it_and_opens_a_menu_whose_copy_hands_the_word_to_the_app() {
    let mut v = view(ANSWER);
    let r = link_rect(&draw(&mut v));
    let (x, y) = (r.x + 3.0, r.y + r.h / 2.0);
    assert!(v.gesture(&Gesture::LongPress { x, y }));
    let l = draw(&mut v);
    let copy = l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == "Copy").then_some(h.action) } else { None }).expect("a Copy item");
    assert!(v.owns(copy));
    assert!(v.action(copy));
    assert_eq!(v.take_copy().as_deref(), Some("the"));
    let l = draw(&mut v);
    assert!(!l.ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name == "Copy")), "the menu closed");
}

#[test]
fn esc_closes_the_menu_and_a_long_press_outside_any_answer_opens_none() {
    let mut v = view(ANSWER);
    let r = link_rect(&draw(&mut v));
    v.gesture(&Gesture::LongPress { x: r.x + 3.0, y: r.y + r.h / 2.0 });
    draw(&mut v);
    assert!(v.key(UiKey::Esc), "Esc is the menu's while it is open");
    let l = draw(&mut v);
    assert!(!l.ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name == "Copy")));
    assert!(!v.gesture(&Gesture::LongPress { x: 2.0, y: 2.0 }), "outside an answer nothing opens");
}
