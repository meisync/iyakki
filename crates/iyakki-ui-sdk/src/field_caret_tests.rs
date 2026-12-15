//! Owner, on the real machines (2026-12-03): "missing cursor on filter textbox". An EMPTY text field that has the focus showed no caret (only a field
//! with text did), so the person could not tell the filter and search boxes were waiting for typing. The caret is drawn at the start of an empty
//! focused field, and only then.
//! HOW TO REMOVE: delete this file and its `mod` line in `lib.rs`.

use crate::geom::Rect;
use crate::widgetcheck_tests::record;
use crate::widgets::field;

fn ops(focused: bool, value: &str) -> usize {
    record(800.0, 480.0, false, 1.0, &mut |c, th, m, _r| {
        field(c, th, m, Rect::new(10.0, 10.0, 300.0, 40.0), "Filter chats", value, focused, 5);
    })
    .ops
    .len()
}

#[test]
fn an_empty_focused_field_shows_a_caret_and_an_unfocused_one_does_not() {
    assert!(ops(true, "") > ops(false, ""), "the focused empty field draws one more mark: the caret");
}

#[test]
fn a_focused_field_with_text_still_shows_its_caret() {
    assert!(ops(true, "abc") > ops(false, "abc"));
}
