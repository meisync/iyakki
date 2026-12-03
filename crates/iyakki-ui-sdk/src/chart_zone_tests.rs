//! F-SDK-2107 (added 2026-12-02, lane A2): the time axis of a chart in the person's time zone (a fixed offset in minutes east of UTC), not always UTC. To remove the
//! feature: delete this file, its `mod` line in lib.rs, `clock_label_in`, `draw_in`, `tip_in` and the `zone` arguments marked F-SDK-2107 in chart.rs.
//! Written first and seen to fail before the code existed (TDD-RULE.md).

use crate::chart::{clock_label, clock_label_in};

#[test]
fn a_clock_label_is_shifted_by_the_offset_and_wraps_over_midnight_both_ways() {
    assert_eq!(clock_label_in(0, 0), "00:00");
    assert_eq!(clock_label_in(0, 330), "05:30", "India");
    assert_eq!(clock_label_in(0, -90), "22:30", "west of UTC, into the day before");
    assert_eq!(clock_label_in(23 * 3600_000 + 30 * 60_000, 120), "01:30", "past midnight");
    assert_eq!(clock_label_in(-60_000, 60), "00:59", "before the epoch");
}

#[test]
fn without_an_offset_the_label_is_the_old_utc_one_and_a_junk_offset_is_clamped_to_a_day() {
    for ms in [0, 13 * 3600_000 + 5 * 60_000, 1_700_000_000_000, -1] {
        assert_eq!(clock_label(ms), clock_label_in(ms, 0));
    }
    assert_eq!(clock_label_in(0, 100_000), clock_label_in(0, 24 * 60 - 1), "an offset is under a day either way");
}
