//! KI-24400 (lane chatselect, 2026-12-16): double and triple click, a held touch drag, styled spans and search marks in `SelectableText`. Written before the
//! code (TDD-RULE). To remove: delete this file and its `mod` line in lib.rs.
use crate::canvas::TextStyle;
use crate::event::{Gesture, Phase, Pointer, UiEvent};
use crate::list::ListCanvas;
use crate::look::Look;
use crate::selecttext::{SelEvent, SelectableText};
use crate::size::Metrics;

/// The width of one character at size 14 in the shared test measure.
const CH: f32 = 7.7;

fn lines(sel: &mut SelectableText, touch: bool) {
    let th = Look::default().theme;
    let mut l = ListCanvas::new(400.0, 200.0);
    let m = Metrics::new(400.0, 200.0, 1.0, 1.0, touch);
    sel.begin((10.0, 20.0), &m);
    // the second line wraps the first (soft); the third is a new paragraph
    sel.line_spans(&mut l, &th, (0.0, 0.0), 14.0, &[("hello ", TextStyle::Regular), ("brave", TextStyle::Bold), (" world", TextStyle::Regular)], false);
    sel.line_spans(&mut l, &th, (0.0, 20.0), 14.0, &[("and more words", TextStyle::Regular)], true);
    sel.line_spans(&mut l, &th, (0.0, 40.0), 14.0, &[("next paragraph", TextStyle::Regular)], false);
}

fn down(sel: &mut SelectableText, x: f32, y: f32, t_ms: u64) -> SelEvent {
    sel.event(&UiEvent::Pointer(Pointer { id: 0, x, y, phase: Phase::Down, t_ms }))
}

#[test]
fn spans_of_different_styles_are_one_line_for_hit_testing_and_copy() {
    let mut s = SelectableText::new();
    lines(&mut s, false);
    // a drag from inside "hello" to inside "world" crosses the bold span
    s.event(&UiEvent::Gesture(Gesture::DragStart { x: 10.0 + 2.0 * CH, y: 25.0 }));
    s.event(&UiEvent::Gesture(Gesture::DragEnd { dx: 13.0 * CH, dy: 0.0 }));
    let t = s.selected_text().unwrap();
    assert_eq!(t, "llo brave wor");
}

#[test]
fn a_double_click_selects_the_word_under_the_pointer_and_the_tap_that_follows_keeps_it() {
    let mut s = SelectableText::new();
    lines(&mut s, false);
    let (x, y) = (10.0 + 8.0 * CH, 25.0);
    assert_eq!(down(&mut s, x, y, 1000), SelEvent::None, "one press selects nothing");
    assert_eq!(down(&mut s, x + 1.0, y, 1200), SelEvent::Changed);
    assert_eq!(s.selected_text().as_deref(), Some("brave"));
    assert_eq!(s.event(&UiEvent::Gesture(Gesture::Tap { x, y })), SelEvent::None, "the tap of the second click does not clear it");
    assert_eq!(s.selected_text().as_deref(), Some("brave"));
    // a later single click and tap clears
    down(&mut s, x, y, 5000);
    assert_eq!(s.event(&UiEvent::Gesture(Gesture::Tap { x, y })), SelEvent::Changed);
    assert!(!s.has_selection());
}

#[test]
fn two_presses_too_far_apart_in_time_or_place_are_not_a_double_click() {
    let mut s = SelectableText::new();
    lines(&mut s, false);
    down(&mut s, 30.0, 25.0, 1000);
    assert_eq!(down(&mut s, 30.0, 25.0, 2000), SelEvent::None);
    down(&mut s, 30.0, 25.0, 3000);
    assert_eq!(down(&mut s, 120.0, 25.0, 3100), SelEvent::None);
}

#[test]
fn a_triple_click_selects_the_whole_paragraph_with_its_wrapped_lines_and_ctrl_c_copies_it() {
    let mut s = SelectableText::new();
    lines(&mut s, false);
    let (x, y) = (10.0 + 3.0 * CH, 47.0); // the wrapped second line
    down(&mut s, x, y, 100);
    down(&mut s, x, y, 250);
    assert_eq!(down(&mut s, x, y, 400), SelEvent::Changed);
    assert_eq!(s.selected_text().as_deref(), Some("hello brave world and more words"));
    let e = s.event(&UiEvent::KeyMod(crate::event::UiKey::Char('c'), crate::event::Mods::CTRL));
    assert_eq!(e, SelEvent::Copy("hello brave world and more words".into()));
    // a triple click on the last paragraph takes only it
    let mut t = SelectableText::new();
    lines(&mut t, false);
    for ms in [100, 250, 400] {
        down(&mut t, 12.0, 65.0, ms);
    }
    assert_eq!(t.selected_text().as_deref(), Some("next paragraph"));
}

#[test]
fn on_a_touch_screen_a_long_press_selects_a_word_and_a_held_drag_extends_it_with_a_copy_menu_where_the_finger_lifts() {
    let mut s = SelectableText::new();
    lines(&mut s, true);
    let (x, y) = (10.0 + 8.0 * CH, 25.0);
    assert!(matches!(s.event(&UiEvent::Gesture(Gesture::LongPress { x, y })), SelEvent::Selected { .. }));
    assert_eq!(s.selected_text().as_deref(), Some("brave"));
    // the finger moves on, still held: the selection grows to the word under it, on the next line too
    assert_eq!(s.event(&UiEvent::Gesture(Gesture::HeldDrag { dx: 0.0, dy: 20.0 })), SelEvent::Changed);
    let t = s.selected_text().unwrap();
    assert!(t.starts_with("brave world and"), "{t:?}");
    let e = s.event(&UiEvent::Gesture(Gesture::HeldDragEnd { dx: 0.0, dy: 20.0 }));
    assert!(matches!(e, SelEvent::Selected { .. }), "the copy menu opens where the finger lifted: {e:?}");
    // dragging back up over the start extends to the left instead
    let mut u = SelectableText::new();
    lines(&mut u, true);
    u.event(&UiEvent::Gesture(Gesture::LongPress { x: 10.0 + 5.0 * CH, y: 45.0 }));
    u.event(&UiEvent::Gesture(Gesture::HeldDrag { dx: -30.0, dy: -40.0 }));
    assert!(u.selected_text().unwrap().starts_with("hello"), "{:?}", u.selected_text());
}

#[test]
fn a_finger_drag_still_scrolls_and_never_selects_on_a_touch_screen() {
    let mut s = SelectableText::new();
    lines(&mut s, true);
    assert_eq!(s.event(&UiEvent::Gesture(Gesture::DragStart { x: 20.0, y: 25.0 })), SelEvent::None);
    assert_eq!(s.event(&UiEvent::Gesture(Gesture::Drag { dx: 0.0, dy: 30.0 })), SelEvent::None);
    assert!(!s.has_selection());
}

#[test]
fn search_marks_light_the_matches_under_the_text_and_the_current_one_stronger() {
    let th = Look::default().theme;
    let mut s = SelectableText::new();
    let m = Metrics::new(400.0, 200.0, 1.0, 1.0, false);
    let draw = |s: &mut SelectableText| {
        let mut l = ListCanvas::new(400.0, 200.0);
        s.begin((0.0, 0.0), &m);
        s.line_spans(&mut l, &th, (0.0, 0.0), 14.0, &[("one two one", TextStyle::Regular)], false);
        l.finish().to_text()
    };
    let plain = draw(&mut s);
    s.set_marks(vec![(0, 0, 3), (0, 8, 3)], Some(1));
    let lit = draw(&mut s);
    assert_eq!(lit.matches("rect ").count() - plain.matches("rect ").count(), 2, "{lit}");
    s.set_marks(Vec::new(), None);
    assert_eq!(draw(&mut s), plain);
}
