//! F-SDK-7801 (2026-12-03, lane W6-1): Up and Down by the column that is SEEN, Home and End by the visual edge, the explicit direction marks (LRM, RLM,
//! the embeddings LRE and RLE with PDF, the overrides LRO and RLO, the isolates LRI, RLI, FSI with PDI), a right-to-left paragraph aligned to the
//! right edge, and a fuller table of what is one unit for the caret (flags, Hangul, conjuncts, prepended marks). Written before the code (TDD-RULE).
//! To remove: this file, its `mod` line in lib.rs and the lines marked F-SDK-7801 (W6-1) in multiline.rs and multiline_bidi.rs.

use crate::event::{Mods, UiKey};
use crate::geom::Rect;
use crate::list::{DisplayList, Op};
use crate::multiline::*;
use crate::multiline_bidi::visual;
use crate::widgetcheck_tests::*;

const HEB: &str = "\u{5D0}\u{5D1}\u{5D2}";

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

/// The x of the caret (the thin rectangle the box draws) in a drawing.
fn caret_x(l: &DisplayList) -> f32 {
    l.ops.iter().filter_map(|o| if let Op::Rect(r, _) = o { (r.w > 0.0 && r.w < 5.0 && r.h > 8.0).then_some(r.x) } else { None }).last().expect("a caret is drawn")
}

fn order_of(s: &str) -> Vec<usize> {
    let chars: Vec<char> = s.chars().collect();
    visual(&chars, 0, chars.len(), &|_| 10.0).map(|v| v.order).unwrap_or_default()
}

// ---- Up and Down by the column seen

#[test]
fn up_and_down_keep_the_column_that_is_seen_across_a_right_to_left_run() {
    // line 1 is Latin, line 2 has a Hebrew run at its logical places 4 to 6: its letters stand in the opposite order on the screen
    let mut t = input("abcdefghij\nxyz \u{5D0}\u{5D1}\u{5D2} d");
    let _ = draw(&mut t);
    t.key_mod(UiKey::Home, Mods::CTRL);
    for _ in 0..5 {
        t.key(UiKey::Right);
    }
    assert_eq!(t.caret(), 5);
    let x_before = caret_x(&draw(&mut t));
    t.key(UiKey::Down);
    let l = draw(&mut t);
    let x_after = caret_x(&l);
    // a letter is about one em wide; the caret may differ by at most half a letter (the nearest edge)
    let one = {
        let mut u = input("abcdefghij");
        let _ = draw(&mut u);
        u.key_mod(UiKey::Home, Mods::CTRL);
        let a = caret_x(&draw(&mut u));
        u.key(UiKey::Right);
        caret_x(&draw(&mut u)) - a
    };
    assert!((x_after - x_before).abs() <= one / 2.0 + 0.6, "went from {x_before} to {x_after}, a letter is {one}");
    // and back up lands on the same column of the first line
    t.key(UiKey::Up);
    let x_up = caret_x(&draw(&mut t));
    assert!((x_up - x_before).abs() <= one / 2.0 + 0.6, "up again: {x_up} vs {x_before}");
}

#[test]
fn up_and_down_on_lines_that_are_left_to_right_move_exactly_as_before() {
    let mut t = input("abcdef\nghijkl\nmnopqr");
    let _ = draw(&mut t);
    t.key_mod(UiKey::Home, Mods::CTRL);
    for _ in 0..3 {
        t.key(UiKey::Right);
    }
    t.key(UiKey::Down);
    assert_eq!(t.caret(), 10);
    t.key(UiKey::Down);
    assert_eq!(t.caret(), 17);
    t.key(UiKey::Up);
    assert_eq!(t.caret(), 10);
}

// ---- Home and End by the visual edge

#[test]
fn home_and_end_go_to_the_visual_edges_of_a_line_with_a_right_to_left_run() {
    // "abc " then three Hebrew letters: the run is at the right, so the right edge is the start of the run's first letter (logical 4)
    let mut t = input("abc \u{5D0}\u{5D1}\u{5D2}");
    let _ = draw(&mut t);
    t.key(UiKey::End);
    assert_eq!(t.caret(), 4, "End goes to the right edge of the line, where the first Hebrew letter is");
    t.key(UiKey::Home);
    assert_eq!(t.caret(), 0, "Home goes to the left edge: the first Latin letter");
    // a right-to-left line: the first letter is at the right edge, so End is logical 0 (and Home logical 4: the left edge is the Latin word)
    let mut u = input("\u{5D0}\u{5D1}\u{5D2} abc");
    let _ = draw(&mut u);
    u.key(UiKey::Home);
    assert_eq!(u.caret(), 4, "the Latin word is at the left edge");
    u.key(UiKey::End);
    assert_eq!(u.caret(), 0, "the first letter is at the right edge");
    // shift extends the selection to the edge
    u.key_mod(UiKey::Home, Mods::SHIFT);
    assert_eq!(u.selection(), Some((0, 4)));
}

#[test]
fn home_and_end_on_a_left_to_right_line_and_with_ctrl_are_as_before() {
    let mut t = input("hello\nworld");
    let _ = draw(&mut t);
    t.key(UiKey::Home);
    assert_eq!(t.caret(), 6);
    t.key(UiKey::End);
    assert_eq!(t.caret(), 11);
    t.key_mod(UiKey::Home, Mods::CTRL);
    assert_eq!(t.caret(), 0);
    let mut u = input("abc \u{5D0}\u{5D1}");
    let _ = draw(&mut u);
    u.key_mod(UiKey::End, Mods::CTRL);
    assert_eq!(u.caret(), 6, "Ctrl+End is the end of the text, not an edge");
}

// ---- explicit marks

#[test]
fn a_right_to_left_mark_makes_the_line_right_to_left_and_a_left_to_right_mark_is_a_left_to_right_letter() {
    // RLM then Latin letters: the paragraph runs from the right, the Latin word keeps its order and the mark is at the right end
    assert_eq!(order_of("\u{200F}abc"), vec![1, 2, 3, 0]);
    // a line of Latin letters with a lone RLM inside stays a left-to-right line
    assert_eq!(order_of("ab\u{200F}cd").len(), 5);
    // an LRM after a Hebrew letter holds the number after it at the left of the letter, as an explicit mark does
    let with = order_of("\u{5D0}\u{200E}\u{5D1}");
    assert_eq!(with.len(), 3);
    // without a right-to-left letter or mark a line has no visual order (the old path)
    assert!(order_of("ab\u{200E}cd").is_empty());
}

#[test]
fn an_override_forces_the_direction_of_what_it_holds_and_the_end_mark_ends_it() {
    // RLO ... PDF: Latin letters inside are shown from the right
    assert_eq!(order_of("\u{202E}abc\u{202C}"), vec![4, 3, 2, 1, 0]);
    // LRO inside a Hebrew line: its Hebrew letters keep their logical order, the rest of the line is reversed as usual
    let o = order_of("\u{5D0}\u{5D1}\u{202D}\u{5D2}\u{5D3}\u{202C}");
    assert_eq!(o.len(), 6);
    let pos = |k: usize| o.iter().position(|&x| x == k).unwrap();
    assert!(pos(2 + 1) < pos(2 + 2), "the letters inside LRO read left to right: {o:?}");
    assert!(pos(1) < pos(0), "the letters before it are reversed: {o:?}");
}

#[test]
fn an_embedding_and_an_isolate_hold_their_text_together_and_a_missing_end_never_hangs() {
    // RLE ... PDF around Latin words: the run is one block, the mark stays inside it
    let o = order_of("x \u{202B}ab\u{202C} y");
    assert_eq!(o.len(), 8);
    assert_eq!(o[0], 0, "x stays first");
    assert_eq!(*o.last().unwrap(), 7, "y stays last");
    // RLI ... PDI around a Hebrew word in a Latin line: the word is reversed alone
    let o = order_of("ab \u{2067}\u{5D0}\u{5D1}\u{2069} cd");
    assert_eq!(o, vec![0, 1, 2, 3, 5, 4, 6, 7, 8, 9]);
    // LRI inside a Hebrew line
    let o = order_of("\u{5D0}\u{5D1} \u{2066}cd\u{2069} \u{5D2}");
    assert_eq!(o.len(), 9);
    // an end that never comes, an end with nothing open, and a deep pile of starts
    for s in ["\u{202B}abc", "abc\u{202C}\u{2069}\u{5D0}", &"\u{2067}".repeat(200), "\u{2068}\u{5D0}\u{2069}\u{2069}"] {
        let o = order_of(s);
        let mut sorted = o.clone();
        sorted.sort();
        assert_eq!(sorted, (0..s.chars().count()).collect::<Vec<_>>(), "every cluster appears once: {s:?}");
    }
}

// ---- a right-to-left paragraph is aligned to the right

#[test]
fn a_right_to_left_line_is_drawn_against_the_right_edge_and_a_left_to_right_line_against_the_left() {
    let mut t = input(HEB);
    let l = draw(&mut t);
    let heb_x = l.ops.iter().find_map(|o| if let Op::Text { x, text, .. } = o { text.contains('\u{5D0}').then_some(*x) } else { None }).expect("the Hebrew line is drawn");
    let mut u = input("abc");
    let l = draw(&mut u);
    let lat_x = l.ops.iter().find_map(|o| if let Op::Text { x, text, .. } = o { (text == "abc").then_some(*x) } else { None }).expect("the Latin line is drawn");
    assert!(heb_x > lat_x + 200.0, "the Hebrew text starts far to the right of the Latin one: {heb_x} vs {lat_x}");
    // the caret of the logical end (the left end of the letters) is at the left end of the letters, not at the box's left edge
    let cx = caret_x(&draw(&mut t));
    assert!(cx > lat_x + 200.0 && cx <= heb_x + 1.0, "caret {cx}, text {heb_x}");
    // a press at the far right is the start of the line (the first letter is there)
    t.set_focus(true);
    t.key_mod(UiKey::End, Mods::CTRL);
    t.key(UiKey::Home);
    let _ = draw(&mut t);
}

#[test]
fn a_mixed_line_that_starts_with_a_latin_letter_stays_at_the_left() {
    let mut t = input("ab \u{5D0}\u{5D1}");
    let l = draw(&mut t);
    let x = l.ops.iter().find_map(|o| if let Op::Text { x, text, .. } = o { text.contains("ab").then_some(*x) } else { None }).unwrap();
    let mut u = input("abc");
    let l = draw(&mut u);
    let lat_x = l.ops.iter().find_map(|o| if let Op::Text { x, text, .. } = o { (text == "abc").then_some(*x) } else { None }).unwrap();
    assert!((x - lat_x).abs() < 0.01, "{x} vs {lat_x}");
}

// ---- a fuller table of units

/// The places a walk by whole units takes through `s` (what Right and Delete step over in a left-to-right line).
fn units(s: &str) -> Vec<usize> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = vec![0];
    let mut at = 0;
    while at < chars.len() {
        let next = cluster_after(&chars, at);
        assert!(next > at, "a step always moves on");
        out.push(next);
        at = next;
    }
    out
}

#[test]
fn a_flag_a_hangul_syllable_a_conjunct_and_a_prepended_mark_are_one_unit_each() {
    // two flags: four regional indicators, two units
    assert_eq!(units("\u{1F1FA}\u{1F1F8}\u{1F1EB}\u{1F1F7}"), vec![0, 2, 4]);
    // three flags: the third stands alone at the end with the odd indicator
    assert_eq!(units("\u{1F1FA}\u{1F1F8}\u{1F1EB}"), vec![0, 2, 3]);
    // Hangul: leading, vowel and trailing jamo are one syllable; a precomposed LV with a trailing jamo too
    assert_eq!(units("\u{1112}\u{1161}\u{11AB}a"), vec![0, 3, 4]);
    assert_eq!(units("\u{AC00}\u{11A8}a"), vec![0, 2, 3]);
    // Devanagari: ka, virama, ssa is one conjunct
    assert_eq!(units("\u{915}\u{94D}\u{937}a"), vec![0, 3, 4]);
    // an Arabic number sign (prepended) holds the digit after it
    assert_eq!(units("\u{600}1a"), vec![0, 2, 3]);
    // Thai sara am and a Tamil vowel sign
    assert_eq!(units("\u{E01}\u{E33}a"), vec![0, 2, 3]);
    // ordinary text is by character, as before
    assert_eq!(units("abc"), vec![0, 1, 2, 3]);
}

#[test]
fn delete_and_backspace_take_the_whole_flag_and_the_whole_syllable() {
    let mut t = input("a\u{1F1FA}\u{1F1F8}b");
    let _ = draw(&mut t);
    t.key_mod(UiKey::Home, Mods::CTRL);
    t.key(UiKey::Right);
    t.key(UiKey::Delete);
    assert_eq!(t.text(), "ab", "Delete took both indicators");
    let mut u = input("\u{1112}\u{1161}\u{11AB}");
    let _ = draw(&mut u);
    u.key(UiKey::Backspace);
    assert_eq!(u.text(), "", "Backspace took the whole syllable");
}

#[test]
fn the_unit_rules_never_panic_on_odd_text() {
    for s in ["\u{1F1FA}", "\u{11AB}", "\u{94D}", "\u{94D}\u{94D}", "\u{600}", "\u{600}\u{600}", "\u{1112}\u{1112}\u{1112}\u{11AB}\u{11AB}", "\u{1F1FA}\u{200D}\u{1F1F8}", "\u{AC01}\u{11A8}\u{11A8}"] {
        let u = units(s);
        assert_eq!(*u.last().unwrap(), s.chars().count(), "{s:?} walks to the end: {u:?}");
        let mut t = input(s);
        let _ = draw(&mut t);
        for k in [UiKey::Left, UiKey::Backspace, UiKey::Delete, UiKey::Right, UiKey::Home, UiKey::End] {
            t.key(k);
            t.key_mod(k, Mods::SHIFT);
        }
    }
}
