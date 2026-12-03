//! Unit tests of the driver's text helper that shortens a line for a card or a notice.

use super::*;

#[test]
fn a_long_line_is_cut_at_a_word_boundary_with_an_ellipsis() {
    assert_eq!(clip_words("alpha beta gamma delta", 12), "alpha beta\u{2026}");
}

#[test]
fn a_long_word_with_no_space_is_cut_hard() {
    assert_eq!(clip_words("abcdefgh", 4), "abcd\u{2026}");
}
