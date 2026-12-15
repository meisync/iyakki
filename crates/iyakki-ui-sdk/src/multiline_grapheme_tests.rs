//! F-SDK-9948 (lane plan-b, 2026-12-06): more of the Unicode grapheme-cluster table (kana voiced marks, halfwidth kana marks, Cyrillic and Tifinagh
//! combining signs, Philippine, Buginese and Tai Tham signs, Brahmi, Kharoshthi, Chakma, Sharada and Kaithi signs, musical combining marks, Adlam
//! marks, the variation selector supplement) and the caret spot after Up or Down on the exact visual boundary of a right-to-left run.
//! Written before the table rows and before `Visual::nearest_boundary`. To remove: this file, its `mod` line in lib.rs, the added ranges of
//! `joins` in multiline.rs and the `vertical` lines marked F-SDK-9948.

use crate::event::{Mods, UiKey};
use crate::geom::Rect;
use crate::list::{DisplayList, Op};
use crate::multiline::*;
use crate::widgetcheck_tests::*;

fn input(text: &str) -> MultiLine {
    let mut t = MultiLine::new(948, "Message");
    t.set_focus(true);
    t.set(text);
    t
}

/// A letter followed by its mark is one unit for Backspace (from the end) and Delete (from the start).
fn one_unit(text: &str, name: &str) {
    let mut t = input(text);
    t.key_mod(UiKey::End, Mods::CTRL);
    assert_eq!(t.caret(), text.chars().count(), "{name}: end");
    t.key(UiKey::Backspace);
    assert_eq!(t.text(), "", "{name}: Backspace takes the letter with its mark");
    t.set(text);
    t.key_mod(UiKey::Home, Mods::CTRL);
    t.key(UiKey::Delete);
    assert_eq!(t.text(), "", "{name}: Delete takes the letter with its mark");
}

#[test]
fn kana_voiced_marks_and_the_halfwidth_kana_marks_stay_with_their_letter() {
    one_unit("\u{304B}\u{3099}", "kana voiced mark");
    one_unit("\u{30CF}\u{309A}", "kana semi-voiced mark");
    one_unit("\u{FF8A}\u{FF9E}", "halfwidth kana voiced mark");
    one_unit("\u{0436}\u{2DE0}", "Cyrillic combining letter");
    one_unit("\u{2D4F}\u{2D7F}", "Tifinagh consonant joiner");
}

#[test]
fn philippine_buginese_tai_tham_and_mongolian_signs_stay_with_their_letter() {
    one_unit("\u{1703}\u{1712}", "Tagalog");
    one_unit("\u{1723}\u{1732}", "Hanunoo");
    one_unit("\u{1A00}\u{1A17}", "Buginese");
    one_unit("\u{1A20}\u{1A55}", "Tai Tham");
    one_unit("\u{1820}\u{180F}", "Mongolian variation selector four");
}

#[test]
fn brahmi_kharoshthi_chakma_sharada_and_kaithi_signs_stay_with_their_letter() {
    one_unit("\u{11013}\u{11038}", "Brahmi");
    one_unit("\u{10A00}\u{10A01}", "Kharoshthi");
    one_unit("\u{11103}\u{11127}", "Chakma");
    one_unit("\u{11183}\u{111B3}", "Sharada");
    one_unit("\u{1108D}\u{110B0}", "Kaithi");
}

#[test]
fn musical_marks_adlam_marks_and_the_variation_selector_supplement_stay_with_their_base() {
    one_unit("\u{1D157}\u{1D165}", "musical combining stem");
    one_unit("\u{1E922}\u{1E944}", "Adlam");
    one_unit("\u{6C49}\u{E0100}", "ideographic variation selector");
}

#[test]
fn a_plain_letter_after_a_kana_with_its_mark_is_still_its_own_unit() {
    let mut t = input("\u{304B}\u{3099}\u{304D}");
    t.key_mod(UiKey::End, Mods::CTRL);
    t.key(UiKey::Backspace);
    assert_eq!(t.text(), "\u{304B}\u{3099}");
}

// ---- the caret spot after Up or Down on the exact visual boundary

fn draw(t: &mut MultiLine) -> DisplayList {
    record(800.0, 480.0, false, 1.0, &mut |c, th, m, r| {
        let hh = t.height(c, m, r.w).min(r.h);
        t.draw(c, th, m, Rect::new(r.x, r.y, r.w, hh));
    })
}

fn caret_x(l: &DisplayList) -> f32 {
    l.ops.iter().filter_map(|o| if let Op::Rect(r, _) = o { (r.w > 0.0 && r.w < 5.0 && r.h > 8.0).then_some(r.x) } else { None }).last().expect("a caret is drawn")
}

/// Latin on the first line; on the second the same three letters, then a Hebrew run, then Latin: on screen `abc` stands first, then the run
/// reversed, so the edge after `abc` is the edge of the run that holds its LAST letter, and the logical place 3 stands on the other edge.
const TOP: &str = "abcdefghijkl";
const LOW: &str = "abc\u{5D0}\u{5D1}\u{5D2}def";

#[test]
fn down_from_the_edge_after_the_third_letter_lands_on_that_same_edge_of_the_line_below() {
    let mut t = input(&format!("{TOP}\n{LOW}"));
    let _ = draw(&mut t);
    t.key_mod(UiKey::Home, Mods::CTRL);
    for _ in 0..3 {
        t.key(UiKey::Right);
    }
    let x_before = caret_x(&draw(&mut t));
    t.key(UiKey::Down);
    let x_after = caret_x(&draw(&mut t));
    assert!((x_after - x_before).abs() < 0.6, "the caret was drawn at {x_before} and after Down at {x_after}: it must stand on the same edge");
}

#[test]
fn after_down_onto_that_edge_left_goes_one_letter_to_the_left_of_where_it_stands() {
    let mut t = input(&format!("{TOP}\n{LOW}"));
    let _ = draw(&mut t);
    t.key_mod(UiKey::Home, Mods::CTRL);
    for _ in 0..3 {
        t.key(UiKey::Right);
    }
    t.key(UiKey::Down);
    let x0 = caret_x(&draw(&mut t));
    t.key(UiKey::Left);
    let x1 = caret_x(&draw(&mut t));
    assert!(x1 < x0 - 2.0 && x0 - x1 < 30.0, "Left moved the caret from {x0} to {x1}: one letter to the left was meant");
}

#[test]
fn a_line_with_no_right_to_left_letter_keeps_its_column_as_before() {
    let mut t = input("abcdefghijkl\nabcdefgh");
    let _ = draw(&mut t);
    t.key_mod(UiKey::Home, Mods::CTRL);
    for _ in 0..3 {
        t.key(UiKey::Right);
    }
    t.key(UiKey::Down);
    assert_eq!(t.caret(), 12 + 1 + 3);
}
