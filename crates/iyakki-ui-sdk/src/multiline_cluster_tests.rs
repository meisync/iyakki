//! F-SDK-7801 (lane sdk-text, 2026-12-05): more scripts in the unit table (Syriac, Thaana, N'Ko, Arabic extended marks, Balinese,
//! Javanese, Kayah Li, the Arabic Pashto marks and a few more Indic signs). Written before the table rows. To remove: this file, its
//! `mod` line in lib.rs and the added ranges of `is_extender` in multiline.rs.

use crate::event::{Mods, UiKey};
use crate::multiline::*;

fn input() -> MultiLine {
    let mut t = MultiLine::new(711, "Message");
    t.set_focus(true);
    t
}

/// A letter followed by a mark of the script is one unit for Backspace and Delete (these go by the logical order, so the right-to-left scripts
/// test the same way; the arrows of a right-to-left line go by what is seen and have their own tests).
fn one_unit(text: &str, name: &str) {
    let mut t = input();
    t.set(text);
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
fn syriac_thaana_nko_and_arabic_extended_marks_stay_with_their_letter() {
    one_unit("\u{0710}\u{0730}", "Syriac");
    one_unit("\u{0780}\u{07A6}", "Thaana");
    one_unit("\u{07CA}\u{07EB}", "N'Ko");
    one_unit("\u{0628}\u{08E3}", "Arabic extended-A");
    one_unit("\u{0628}\u{0653}", "Arabic maddah");
}

#[test]
fn balinese_javanese_and_other_south_east_asian_signs_stay_with_their_letter() {
    one_unit("\u{1B13}\u{1B34}", "Balinese");
    one_unit("\u{A98F}\u{A9B4}", "Javanese");
    one_unit("\u{A90A}\u{A926}", "Kayah Li");
    one_unit("\u{1000}\u{103B}", "Myanmar medial");
    one_unit("\u{1780}\u{17C6}", "Khmer");
}

#[test]
fn a_plain_letter_after_these_scripts_is_still_its_own_unit() {
    let mut t = input();
    t.set("\u{0710}\u{0730}\u{0710}");
    t.key_mod(UiKey::End, Mods::CTRL);
    t.key(UiKey::Backspace);
    assert_eq!(t.text(), "\u{0710}\u{0730}", "a second letter is not glued to the first");
}
