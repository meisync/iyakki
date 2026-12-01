//! D-NETWORK-01, the shared part: the words of the question and the clock of the 30-second Revert window.

use crate::guard::*;

#[test]
fn the_question_names_the_connection_says_what_else_drops_and_promises_the_revert() {
    let q = cut_words("Wi-Fi HomeNet on wlan0", false, "The adapter is switched off.");
    assert!(q.starts_with("This will cut the connection you are using now: Wi-Fi HomeNet on wlan0."), "{q}");
    assert!(q.contains("The adapter is switched off.") && q.contains("you have 30 seconds to press Revert"), "{q}");
    assert!(!q.contains("remote screen"));
    let r = cut_words("Ethernet enp3s0", true, "");
    assert!(r.contains("remote screen or shell you are connected through rides on it and will drop too"), "{r}");
    assert!(!r.contains("  "), "no double space when there is no tail: {r}");
}

#[test]
fn the_window_is_thirty_seconds_and_opens_only_when_the_change_ended_well() {
    assert_eq!((REVERT_WINDOW_MS, REVERT_WINDOW_SECS), (30_000, 30));
    let mut g: Guard<u8> = Guard::new();
    assert!(g.left(0).is_none() && !g.applying());
    g.begin("switched to Cafe", 7);
    assert!(g.applying() && g.left(0).is_none(), "no Revert while it is still being applied");
    g.finished(true, 1_000);
    assert!(!g.applying());
    assert_eq!(g.left(1_000), Some((30, "switched to Cafe")));
    assert_eq!(g.left(1_001).unwrap().0, 30, "rounded up: a started second counts");
    assert_eq!(g.left(30_999).unwrap().0, 1);
    assert!(g.left(31_000).is_none(), "closed at exactly 30 s");
    g.begin("x", 1);
    g.finished(false, 0);
    assert!(g.left(0).is_none() && g.take(0).is_none(), "a failed change has nothing to revert");
}

#[test]
fn taking_the_undo_closes_the_window_and_only_the_last_change_can_be_reverted() {
    let mut g: Guard<&str> = Guard::new();
    g.begin("first", "undo first");
    g.finished(true, 0);
    g.begin("second", "undo second");
    assert!(g.left(1).is_none(), "a new change closes the old window until it ends");
    g.finished(true, 10);
    assert_eq!(g.take(20), Some(("second".to_string(), "undo second")));
    assert!(g.take(21).is_none(), "taken once");
}

#[test]
fn an_undo_taken_too_late_is_refused_and_expire_reports_the_closing_once() {
    let mut g: Guard<u8> = Guard::new();
    g.begin("c", 1);
    g.finished(true, 0);
    assert!(!g.expire(29_999));
    assert!(g.expire(30_000));
    assert!(!g.expire(30_001), "told once");
    g.begin("c", 1);
    g.finished(true, 0);
    assert!(g.take(30_001).is_none());
    g.begin("d", 2);
    g.clear();
    g.finished(true, 5);
    assert!(g.left(5).is_none(), "leaving the page forgets the change");
}
