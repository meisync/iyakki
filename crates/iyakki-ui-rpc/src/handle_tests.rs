//! Unit tests for the interning of the borrowed texts the remote handle keeps.

use super::*;

#[test]
fn the_same_text_is_interned_once() {
    let a = intern("iyakki-test-handle-a".to_string());
    let b = intern("iyakki-test-handle-a".to_string());
    assert!(std::ptr::eq(a, b));
    assert_eq!(a, "iyakki-test-handle-a");
}

#[test]
fn different_texts_are_kept_apart() {
    let a = intern("iyakki-test-handle-a".to_string());
    let c = intern("iyakki-test-handle-c".to_string());
    assert!(!std::ptr::eq(a, c));
    assert_eq!(c, "iyakki-test-handle-c");
}
