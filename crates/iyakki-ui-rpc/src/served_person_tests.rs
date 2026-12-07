use super::*;

#[test]
fn the_hidden_marker_is_a_single_star() {
    assert_eq!(HIDDEN, "*");
}

#[test]
fn the_inline_limit_for_big_replies_is_forty_thousand_bytes() {
    assert_eq!(INLINE_MAX, 40_000);
}
