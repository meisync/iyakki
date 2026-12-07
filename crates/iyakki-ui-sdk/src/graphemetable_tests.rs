//! F-SDK-9948a: the grapheme-cluster rules of UAX 29 over the tables generated from the Unicode data files, run against the whole of
//! `GraphemeBreakTest.txt` (every line of it), plus the box using the table (the check that the generated file is what the data files give is `tests/grapheme_fresh.rs`).
//! Written before the generator. To remove: this file, its `mod` line in lib.rs, graphemetable.rs, dist/sdk/gen-grapheme-table.py and the data folder.

use crate::graphemetable::*;

const TEST_FILE: &str = include_str!("../data/unicode-16.0.0/GraphemeBreakTest.txt");

/// One line of the Unicode test file: the characters and, for each place between two characters, whether the file says "break" (÷).
fn parse(line: &str) -> Option<(Vec<char>, Vec<bool>)> {
    let body = line.split('#').next()?.trim();
    if body.is_empty() {
        return None;
    }
    let mut chars = Vec::new();
    let mut breaks = Vec::new();
    for tok in body.split_whitespace() {
        match tok {
            "÷" => breaks.push(true),
            "×" => breaks.push(false),
            hex => chars.push(char::from_u32(u32::from_str_radix(hex, 16).expect("hex")).expect("char")),
        }
    }
    Some((chars, breaks))
}

#[test]
fn every_line_of_the_unicode_grapheme_break_test_file_gives_the_same_breaks() {
    let mut lines = 0;
    let mut bad = Vec::new();
    for line in TEST_FILE.lines() {
        let Some((chars, breaks)) = parse(line) else { continue };
        lines += 1;
        assert_eq!(breaks.len(), chars.len() + 1, "line shape: {line}");
        for i in 1..chars.len() {
            if is_boundary(&chars, i) != breaks[i] {
                bad.push(format!("{} at {i}", line.split('#').next().unwrap_or("").trim()));
            }
        }
    }
    assert!(lines > 700, "the test file was read: {lines} lines");
    assert!(bad.is_empty(), "{} places differ, first: {:?}", bad.len(), bad.iter().take(5).collect::<Vec<_>>());
}

#[test]
fn the_classes_of_a_few_known_characters_come_from_the_data() {
    assert_eq!(gcb('\u{0301}'), Gcb::Extend);
    assert_eq!(gcb('\u{200D}'), Gcb::Zwj);
    assert_eq!(gcb('\u{1F1E6}'), Gcb::RegionalIndicator);
    assert_eq!(gcb('\u{0600}'), Gcb::Prepend);
    assert_eq!(gcb('a'), Gcb::Other);
    assert!(is_extended_pictographic('\u{1F468}'));
    assert!(!is_extended_pictographic('a'));
    assert_eq!(incb('\u{094D}'), Incb::Linker);
    assert_eq!(incb('\u{0915}'), Incb::Consonant);
    assert_eq!(UNICODE_VERSION, "16.0.0");
}

#[test]
fn the_box_keeps_emoji_family_flags_and_conjuncts_as_one_unit() {
    use crate::event::{Mods, UiKey};
    use crate::multiline::MultiLine;
    for (text, name) in [
        ("\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}", "family"),
        ("\u{1F3F3}\u{FE0F}\u{200D}\u{1F308}", "rainbow flag"),
        ("\u{1F1EE}\u{1F1F3}", "flag of a country"),
        ("\u{0915}\u{094D}\u{0937}", "Devanagari conjunct"),
        ("\u{0915}\u{094D}\u{200D}\u{0937}", "conjunct with a joiner"),
        ("\u{1F44D}\u{1F3FD}", "thumb with a skin tone"),
    ] {
        let mut t = MultiLine::new(9948, "Message");
        t.set_focus(true);
        t.set(text);
        t.key_mod(UiKey::End, Mods::CTRL);
        t.key(UiKey::Backspace);
        assert_eq!(t.text(), "", "{name}: one Backspace takes the whole unit");
    }
}
