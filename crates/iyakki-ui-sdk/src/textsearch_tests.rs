//! KI-24401 (lane chatselect, 2026-12-16): the shared find-in-text state (`textsearch::TextSearch`). Written before the code (TDD-RULE).
//! To remove: delete this file and its `mod` line in lib.rs.
use crate::event::UiKey;
use crate::textsearch::{Match, TextSearch};

fn text() -> Vec<String> {
    vec!["Hello world".into(), "the World is wide".into(), "nothing".into(), "world world".into()]
}

#[test]
fn matches_are_found_without_regard_to_case_in_reading_order_with_their_line_and_character_place() {
    let mut s = TextSearch::new();
    s.open();
    for c in "world".chars() {
        assert!(s.key(UiKey::Char(c), false));
    }
    s.find(&text());
    assert_eq!(s.count(), 4);
    assert_eq!(s.matches()[0], Match { line: 0, col: 6, len: 5 });
    assert_eq!(s.matches()[1], Match { line: 1, col: 4, len: 5 });
    assert_eq!(s.matches()[3], Match { line: 3, col: 6, len: 5 });
    assert_eq!(s.label(), "1 of 4");
}

#[test]
fn next_and_previous_wrap_round_enter_is_next_and_shift_enter_previous_and_each_asks_the_view_to_scroll() {
    let mut s = TextSearch::new();
    s.open();
    s.set_query("world");
    s.find(&text());
    assert_eq!(s.take_jump(), Some(Match { line: 0, col: 6, len: 5 }), "a new query jumps to its first match");
    assert_eq!(s.take_jump(), None, "once");
    s.key(UiKey::Enter, false);
    assert_eq!(s.label(), "2 of 4");
    assert_eq!(s.take_jump().map(|m| m.line), Some(1));
    s.key(UiKey::Enter, true);
    s.key(UiKey::Enter, true);
    assert_eq!(s.label(), "4 of 4", "before the first is the last");
    s.next();
    assert_eq!(s.label(), "1 of 4");
}

#[test]
fn an_empty_query_has_no_matches_no_text_matches_says_so_and_the_count_follows_a_changed_text() {
    let mut s = TextSearch::new();
    s.open();
    s.find(&text());
    assert_eq!(s.count(), 0);
    assert_eq!(s.label(), "");
    s.set_query("zebra");
    s.find(&text());
    assert_eq!(s.label(), "No matches");
    s.set_query("o");
    s.find(&text());
    let n = s.count();
    s.next();
    s.next();
    let mut grown = text();
    grown.push("one more o".into());
    s.find(&grown);
    assert!(s.count() > n);
    assert_eq!(s.position(), Some(3), "the place is kept while the text grows (an answer streaming in)");
}

#[test]
fn backspace_edits_the_query_esc_closes_and_a_closed_search_uses_no_key() {
    let mut s = TextSearch::new();
    assert!(!s.key(UiKey::Char('a'), false), "closed: not the search's");
    s.open();
    s.key(UiKey::Char('w'), false);
    s.key(UiKey::Char('x'), false);
    s.key(UiKey::Backspace, false);
    assert_eq!(s.query(), "w");
    assert!(s.key(UiKey::Esc, false));
    assert!(!s.is_open());
    assert_eq!(s.count(), 0, "closing forgets the matches");
    s.open();
    assert_eq!(s.query(), "w", "the words are kept for the next time");
}
