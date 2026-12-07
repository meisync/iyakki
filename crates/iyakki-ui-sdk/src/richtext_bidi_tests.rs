//! F-SDK-7802 (2026-12-03, lane W6-1): the words of one line of rich text are put in their visual order when the line mixes left-to-right and
//! right-to-left words (a Hebrew phrase in an English line, an English phrase in a Hebrew line, numbers in a Hebrew line). Written before the code
//! (TDD-RULE). To remove: this file, its `mod` line in lib.rs, `word_order` and its call in `wrap_tokens` (richtext.rs) and `order_of_levels` (multiline_bidi.rs).

use crate::list::{DisplayList, Op};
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

#[test]
fn two_hebrew_words_in_an_english_line_are_shown_in_the_order_a_reader_sees() {
    let mut t = text(&format!("ab {A} {B} cd"));
    let d = draw_all(&mut t, 600.0);
    assert!(x_of(&d, "ab") < x_of(&d, B), "ab first");
    assert!(x_of(&d, B) < x_of(&d, A), "the second Hebrew word stands left of the first: a right-to-left run is read from its right");
    assert!(x_of(&d, A) < x_of(&d, "cd"), "cd last");
}

#[test]
fn an_english_phrase_in_a_hebrew_line_keeps_its_own_order() {
    let mut t = text(&format!("{A} hello world {B}"));
    let d = draw_all(&mut t, 600.0);
    let (a, h, w, b) = (x_of(&d, A), x_of(&d, "hello"), x_of(&d, "world"), x_of(&d, B));
    assert!(b < h && h < w && w < a, "left to right on the screen: {B} hello world {A}, got {b} {h} {w} {a}");
}

#[test]
fn numbers_in_a_hebrew_line_read_left_to_right_and_a_dash_between_words_takes_the_paragraph() {
    let mut t = text(&format!("{A} 12 34 {B}"));
    let d = draw_all(&mut t, 600.0);
    assert!(x_of(&d, B) < x_of(&d, "12") && x_of(&d, "12") < x_of(&d, "34") && x_of(&d, "34") < x_of(&d, A));
    // a lone dash between an English word and a Hebrew one takes the direction of the paragraph (left to right here)
    let mut u = text(&format!("ab - {A}"));
    let d = draw_all(&mut u, 600.0);
    assert!(x_of(&d, "ab") < x_of(&d, "-") && x_of(&d, "-") < x_of(&d, A));
}

#[test]
fn pure_lines_are_laid_out_exactly_as_before() {
    // right to left only: the first word is the right-most, as the earlier tests of this widget say
    let mut t = text(&format!("{A} {B} {A}"));
    let d = draw_all(&mut t, 400.0);
    let xs: Vec<f32> = d.ops.iter().filter_map(|o| if let Op::Text { text, x, .. } = o { (text.contains('\u{5D0}') || text.contains('\u{5D2}')).then_some(*x) } else { None }).collect();
    assert_eq!(xs.len(), 3);
    assert!(xs[0] > xs[1] && xs[1] > xs[2], "{xs:?}");
    // left to right only: words from the left edge
    let mut u = text("one two three");
    let d = draw_all(&mut u, 400.0);
    assert!(x_of(&d, "one") < 1.0 && x_of(&d, "one") < x_of(&d, "two") && x_of(&d, "two") < x_of(&d, "three"));
}

#[test]
fn selection_and_copy_stay_in_the_order_of_the_text_and_every_word_stays_inside_the_width() {
    let mut t = text(&format!("ab {A} {B} cd"));
    for w in [60.0, 150.0, 600.0] {
        let _ = draw_all(&mut t, w);
        for (_, r) in t.word_rects() {
            assert!(r.x >= -0.5 && r.right() <= w + 0.5, "{r:?} inside {w}");
        }
    }
    t.select_all();
    assert_eq!(t.selected_text().as_deref(), Some(format!("ab {A} {B} cd").as_str()), "copied as written, not as shown");
}

#[test]
fn odd_mixed_words_never_panic_or_leave_the_width() {
    let pieces = ["ab", "cd", A, B, "12", "-", "(", ")", "\u{200F}", "\u{200E}", "\u{5B8}", "\u{627}\u{644}", "x\u{5D0}y", " ", " ", "\n", "**", "`"];
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    for round in 0..60 {
        let mut s = String::new();
        for _ in 0..(8 + round * 2) {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            s.push_str(pieces[(seed >> 33) as usize % pieces.len()]);
            s.push(' ');
        }
        let mut t = text(&s);
        for w in [120.0, 200.0, 800.0] {
            let _ = draw_all(&mut t, w);
            for (_, r) in t.word_rects() {
                assert!(r.x >= -0.5 && r.right() <= w + 0.5, "{r:?} inside {w} for {s:?}");
            }
        }
        t.select_all();
        let _ = t.selected_text();
    }
}
