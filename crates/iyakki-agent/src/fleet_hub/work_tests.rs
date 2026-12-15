//! Unit tests for the fleet work helpers: which task states are final, and the hex length check.

use super::*;

#[test]
fn the_answered_and_stopped_states_are_final() {
    for s in ["returned", "question", "requeued", "declined", "lost"] {
        assert!(is_final(s), "{s} should be final");
    }
}

#[test]
fn a_running_or_accepted_task_is_not_final() {
    assert!(!is_final("running"));
    assert!(!is_final("accepted"));
    assert!(!is_final("waiting"));
}

#[test]
fn any_failed_state_is_final() {
    assert!(is_final("failed"));
    assert!(is_final("failed: disk full"));
}

#[test]
fn hexish_needs_an_allowed_length_and_only_hex_digits() {
    assert!(hexish("abcd", &[4]));
    assert!(hexish("ABCD", &[2, 4]));
    assert!(!hexish("abcd", &[8]));
    assert!(!hexish("abcg", &[4]));
}
