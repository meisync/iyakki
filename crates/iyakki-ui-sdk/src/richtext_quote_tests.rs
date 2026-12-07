//! F-SDK-624 (lane LE, 2026-12-03): the quote line and the rule line of the rich text, checked where the earlier tests did not reach: the copy of a
//! selection keeps the words without the quote marker, a quote of right-to-left words keeps their order and puts its bar at the right, a rule in a
//! right-to-left text is still a line across the text, and two pictures of the text (a left-to-right and a right-to-left one) are golden files in
//! `tests/golden/richtext`. Written before the code (TDD-RULE). To remove: this file and its `mod` line in lib.rs.

use crate::list::{DisplayList, ListCanvas, Op};
use crate::richtext::*;
use crate::widgetcheck_tests::*;

const A: &str = "\u{5D0}\u{5D1}"; // two Hebrew letters
const B: &str = "\u{5D2}\u{5D3}";

fn text(s: &str) -> RichText {
    let mut t = RichText::new(500);
    t.set_text(s);
    t
}

fn draw_all(t: &mut RichText, w: f32) -> DisplayList {
    record(w, 100_000.0, false, 1.0, &mut |c, th, m, r| {
        t.draw(c, th, m, r);
    })
}

fn x_of(d: &DisplayList, word: &str) -> f32 {
    d.ops.iter().find_map(|o| if let Op::Text { text, x, .. } = o { (text == word).then_some(*x) } else { None }).unwrap_or_else(|| panic!("{word} not drawn"))
}

fn y_of(d: &DisplayList, word: &str) -> f32 {
    d.ops.iter().find_map(|o| if let Op::Text { text, y, .. } = o { (text == word).then_some(*y) } else { None }).unwrap_or_else(|| panic!("{word} not drawn"))
}

/// A golden file in `tests/golden/richtext`: written (and the test fails, to be read) when missing; compared exactly otherwise.
fn golden(name: &str, got: &DisplayList) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/richtext").join(format!("{name}.txt"));
    let text = got.to_text();
    match std::fs::read_to_string(&path) {
        Ok(want) => assert_eq!(want, text, "{name}: the picture changed; read the difference, then delete {} to write it again", path.display()),
        Err(_) => {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &text).unwrap();
            panic!("{name}: no golden file; wrote {}, read it and run again", path.display());
        }
    }
}

#[test]
fn selecting_a_quote_copies_its_words_without_the_marker_or_the_bar() {
    let mut t = text("> alpha beta\nafter");
    let _ = draw_all(&mut t, 800.0);
    assert_eq!(t.plain(), "alpha beta\nafter");
    t.select_all();
    let copied = t.selected_text().expect("a selection");
    assert_eq!(copied, "alpha beta\nafter", "the copy is the text as it reads");
    assert!(!copied.contains('>'), "the quote marker is not copied");
}

#[test]
fn a_quote_of_right_to_left_words_keeps_their_order_and_its_bar_stands_at_the_right() {
    let mut t = text(&format!("> {A} {B}"));
    let d = draw_all(&mut t, 600.0);
    assert!(x_of(&d, A) > x_of(&d, B), "the first Hebrew word is the right-most, as in a line without a quote");
    let (ax, ay) = (x_of(&d, A), y_of(&d, A));
    let bar = d.ops.iter().find_map(|o| if let Op::Rect(r, _) = o { (r.w > 0.5 && r.w < 8.0 && r.h > 8.0 && r.y <= ay + 1.0 && r.bottom() >= ay + 4.0 && r.x > ax).then_some(*r) } else { None });
    assert!(bar.is_some(), "the quote's bar stands at the right of its words");
}

#[test]
fn a_rule_under_right_to_left_text_is_still_a_line_across_the_text() {
    let mut t = text(&format!("{A} {B}\n---\n{A}"));
    let d = draw_all(&mut t, 600.0);
    let ya = y_of(&d, A);
    let line = d.ops.iter().find_map(|o| if let Op::Rect(r, _) = o { (r.w >= 599.0 && r.h <= 3.0 && r.y > ya).then_some(*r) } else { None });
    assert!(line.is_some(), "a thin line the width of the text under the first paragraph");
}

#[test]
fn a_left_to_right_quote_and_rule_are_drawn_as_a_golden_frame() {
    let mut t = text("Intro words\n> quoted words that are here\n---\nend");
    let d = draw_all(&mut t, 480.0);
    golden("quote-rule-ltr-480", &d);
}

#[test]
fn a_right_to_left_quote_and_rule_are_drawn_as_a_golden_frame() {
    let mut t = text(&format!("> {A} {B}\n---\n{A} {B}"));
    let mut c = ListCanvas::new(480.0, 400.0);
    let th = crate::look::Look::default().theme;
    let m = crate::size::Metrics::new(480.0, 400.0, 1.0, 1.0, false);
    t.draw(&mut c, &th, &m, crate::geom::Rect::new(0.0, 0.0, 480.0, 400.0));
    golden("quote-rule-rtl-480", &c.finish());
}
