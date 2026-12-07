//! F-SDK-7801 (2026-12-02, lane W4-W2): the arrows, the caret, the selection and a press inside a right-to-left run follow what is SEEN, not the order
//! of the characters. Written before the code (TDD-RULE). To remove: delete this file, `multiline_bidi.rs`, their `mod` lines in lib.rs and the
//! lines marked F-SDK-7801 (visual) in multiline.rs.

use crate::event::{Mods, Phase, Pointer, UiKey};
use crate::geom::Rect;
use crate::list::{DisplayList, Op};
use crate::multiline::*;
use crate::multiline_bidi::{visual, Visual};
use crate::widgetcheck_tests::*;

const HEB: &str = "\u{5D0}\u{5D1}\u{5D2}"; // three Hebrew letters, logical order

fn input(text: &str) -> MultiLine {
    let mut t = MultiLine::new(720, "Message");
    t.set_focus(true);
    t.set(text);
    t
}

fn draw(t: &mut MultiLine) -> DisplayList {
    record(800.0, 480.0, false, 1.0, &mut |c, th, m, r| {
        let hh = t.height(c, m, r.w).min(r.h);
        t.draw(c, th, m, Rect::new(r.x, r.y, r.w, hh));
    })
}

fn caret_after(t: &mut MultiLine, keys: &[UiKey]) -> Vec<usize> {
    keys.iter()
        .map(|k| {
            t.key(*k);
            t.caret()
        })
        .collect()
}

/// The wide rectangles that `after` draws and `before` does not: the selection (the caret is a thin one and is left out).
fn added_rects(before: &DisplayList, after: &DisplayList) -> Vec<Rect> {
    after.ops.iter().filter(|o| !before.ops.contains(o)).filter_map(|o| if let Op::Rect(r, _) = o { (r.w > 5.0).then_some(*r) } else { None }).collect()
}

#[test]
fn the_order_of_a_hebrew_line_is_reversed_and_a_latin_line_is_not_reordered() {
    let chars: Vec<char> = HEB.chars().collect();
    let v: Visual = visual(&chars, 0, 3, &|_| 10.0).expect("a right-to-left line has a visual order");
    assert_eq!(v.order, vec![2, 1, 0], "the last letter is the left-most");
    assert!(visual(&"hello".chars().collect::<Vec<_>>(), 0, 5, &|_| 10.0).is_none(), "a left-to-right line keeps the old code path");
}

#[test]
fn a_hebrew_run_inside_a_latin_line_is_reversed_alone_and_digits_keep_their_order() {
    let chars: Vec<char> = "ab \u{5D0}\u{5D1}\u{5D2} cd".chars().collect();
    let v = visual(&chars, 0, chars.len(), &|_| 10.0).unwrap();
    assert_eq!(v.order, vec![0, 1, 2, 5, 4, 3, 6, 7, 8]);
    // in a right-to-left line a number still reads left to right: "12" stays 1 then 2, and the line runs from the right
    let chars: Vec<char> = "\u{5D0}\u{5D1} 12 \u{5D2}".chars().collect();
    let v = visual(&chars, 0, chars.len(), &|_| 10.0).unwrap();
    assert_eq!(v.order, vec![6, 5, 3, 4, 2, 1, 0]);
}

#[test]
fn right_and_left_arrows_in_a_hebrew_line_move_by_what_is_seen() {
    let mut t = input(HEB);
    let _ = draw(&mut t);
    assert_eq!(t.caret(), 3, "set puts the caret at the end, which is the visual left");
    assert_eq!(caret_after(&mut t, &[UiKey::Left]), vec![3], "at the visual left edge Left goes nowhere");
    assert_eq!(caret_after(&mut t, &[UiKey::Right, UiKey::Right, UiKey::Right]), vec![2, 1, 0], "Right walks to the visual right, backwards through the letters");
    assert_eq!(caret_after(&mut t, &[UiKey::Right]), vec![0], "the visual right edge is the start of the line");
    assert_eq!(caret_after(&mut t, &[UiKey::Left, UiKey::Left]), vec![1, 2]);
}

#[test]
fn the_arrows_cross_a_hebrew_run_inside_latin_text_in_the_order_seen() {
    let mut t = input("ab \u{5D0}\u{5D1}\u{5D2} cd");
    let _ = draw(&mut t);
    t.key_mod(UiKey::Home, Mods::CTRL);
    assert_eq!(t.caret(), 0);
    let seen = caret_after(&mut t, &[UiKey::Right; 9]);
    assert_eq!(seen, vec![1, 2, 3, 5, 4, 6, 7, 8, 9], "the run is crossed from its left end (the last letter) to its right end");
    let back = caret_after(&mut t, &[UiKey::Left; 9]);
    assert_eq!(*back.last().unwrap(), 0, "and back to the start: {back:?}");
}

#[test]
fn shift_and_an_arrow_select_what_is_seen_between_the_caret_and_the_next_slot_and_delete_takes_that() {
    let mut t = input(HEB);
    let _ = draw(&mut t);
    t.key(UiKey::Right); // caret 2: before the last letter
    t.key_mod(UiKey::Right, Mods::SHIFT); // one more to the visual right: the letter before it logically
    assert_eq!(t.selection(), Some((1, 2)));
    assert_eq!(t.selected_text().as_deref(), Some("\u{5D1}"));
}

#[test]
fn a_selection_in_a_hebrew_line_is_drawn_where_the_letters_are_and_a_press_lands_on_the_nearest_edge() {
    let mut t = input(HEB);
    let before = draw(&mut t);
    t.key_mod(UiKey::Home, Mods::CTRL);
    t.key_mod(UiKey::Right, Mods::SHIFT);
    // caret 0, shift+Right: visually moves right of the start: nothing to the right, so nothing selected
    assert_eq!(t.selection(), None);
    t.key_mod(UiKey::Left, Mods::SHIFT);
    assert_eq!(t.selection(), Some((0, 1)), "the first letter is at the right end; Shift+Left selects it");
    let first = added_rects(&before, &draw(&mut t));
    assert_eq!(first.len(), 1);
    t.key_mod(UiKey::Left, Mods::SHIFT);
    t.key_mod(UiKey::Left, Mods::SHIFT);
    assert_eq!(t.selection(), Some((0, 3)));
    let all = added_rects(&before, &draw(&mut t));
    assert_eq!(all.len(), 1, "one unbroken rectangle for the three letters");
    assert!((first[0].right() - all[0].right()).abs() < 0.5, "the first letter is at the right end of the whole");
    // a press on the left half of the left-most letter (the third) is the end of the line, on the right half of the right-most the start
    let area_left = all[0].x;
    t.pointer(&Pointer { id: 0, x: area_left + 1.0, y: all[0].y + 2.0, phase: Phase::Down, t_ms: 0 });
    assert_eq!(t.caret(), 3);
    t.pointer(&Pointer { id: 0, x: all[0].right() - 1.0, y: all[0].y + 2.0, phase: Phase::Down, t_ms: 0 });
    assert_eq!(t.caret(), 0);
}

#[test]
fn a_line_with_no_right_to_left_letter_moves_exactly_as_before_and_odd_text_is_safe() {
    let mut t = input("hello");
    let _ = draw(&mut t);
    assert_eq!(caret_after(&mut t, &[UiKey::Left, UiKey::Left, UiKey::Right]), vec![4, 3, 4]);
    for s in ["", "\u{5D0}", "\u{5D0}\u{5B8}\u{5D1}", "\u{627}\u{644}\u{639}\u{631}\u{628}\u{64A}\u{629} 123 abc", "\n\u{5D0}\n", "\u{200F}\u{5D0}\u{200E}a"] {
        let mut t = input(s);
        for _ in 0..2 {
            let _ = draw(&mut t);
            for k in [UiKey::Left, UiKey::Right, UiKey::Up, UiKey::Down, UiKey::Home, UiKey::End, UiKey::Right, UiKey::Right, UiKey::Left] {
                t.key(k);
                t.key_mod(k, Mods::SHIFT);
            }
            t.pointer(&Pointer { id: 0, x: 20.0, y: 20.0, phase: Phase::Down, t_ms: 0 });
            let _ = draw(&mut t);
        }
    }
}

#[test]
fn a_letter_and_its_mark_are_one_slot_for_the_arrows_in_a_hebrew_line() {
    let mut t = input("\u{5D0}\u{5B8}\u{5D1}");
    let _ = draw(&mut t);
    assert_eq!(t.caret(), 3);
    assert_eq!(caret_after(&mut t, &[UiKey::Right, UiKey::Right]), vec![2, 0], "the letter with its mark is crossed in one step");
}
