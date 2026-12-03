//! Tests of the time words and the flowing layout of the FLOWS drawing. Only the numbers and the words are checked; nothing is drawn.

use super::*;

#[test]
fn ago_text_counts_seconds_then_minutes_then_hours_then_days() {
    assert_eq!(ago_text(2000), "2s ago");
    assert_eq!(ago_text(59_999), "59s ago");
    assert_eq!(ago_text(60_000), "1m ago");
    assert_eq!(ago_text(3_599_999), "59m ago");
    assert_eq!(ago_text(3_600_000), "1h ago");
    assert_eq!(ago_text(7_200_000), "2h ago");
    assert_eq!(ago_text(86_400_000), "1d ago");
    assert_eq!(ago_text(90_000_000), "1d ago");
}

#[test]
fn dur_text_shows_milliseconds_then_seconds_with_one_decimal() {
    assert_eq!(dur_text(0), "0 ms");
    assert_eq!(dur_text(999), "999 ms");
    assert_eq!(dur_text(1000), "1.0 s");
    assert_eq!(dur_text(1500), "1.5 s");
    assert_eq!(dur_text(59_999), "60.0 s");
}

#[test]
fn dur_text_shows_minutes_and_hours_and_never_a_negative_time() {
    assert_eq!(dur_text(-3), "0 ms");
    assert_eq!(dur_text(60_000), "1m 0s");
    assert_eq!(dur_text(61_500), "1m 1s");
    assert_eq!(dur_text(3_600_000), "1h 0m");
    assert_eq!(dur_text(3_723_000), "1h 2m");
}

#[test]
fn when_text_counts_down_to_a_future_time_in_seconds_minutes_or_hours() {
    assert_eq!(when_text(45_000, 0), "in 45s");
    assert_eq!(when_text(180_000, 0), "in 3m");
    assert_eq!(when_text(3_700_000, 0), "in 1h 1m");
}

#[test]
fn flowing_places_items_left_to_right_with_the_gap_between_them() {
    let mut f = Flowing::new(R::new(10.0, 20.0, 100.0, 30.0), 16.0, 4.0);
    assert_eq!(f.place(40.0), (10.0, 20.0));
    assert_eq!(f.place(40.0), (54.0, 20.0));
}

#[test]
fn flowing_wraps_to_a_new_line_when_an_item_would_pass_the_right_edge() {
    let mut f = Flowing::new(R::new(10.0, 20.0, 100.0, 30.0), 16.0, 4.0);
    f.place(40.0);
    f.place(40.0);
    // 98 + 40 = 138 is past the edge at 110, so the third item starts the next line at the left edge
    assert_eq!(f.place(40.0), (10.0, 40.0));
    assert_eq!(f.bottom(), 56.0);
}

