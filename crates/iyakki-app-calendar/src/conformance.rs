//! The conformance contract of the CALENDAR port (owner plan "test to beta", lever 2): ONE body of test that states what a person sees of events and alarms, run against
//! `MemCalendar` here and against the real calendar (the core's calendar facet over the shell's file-backed store) in `iyakki-apps`.
//! The harness and its rules are in `iyakki_ui_sdk::conformance`; the calendar contract is here because the calendar types are this crate's.
//! WHY not clock-dependent: every time in the contract is a fixed UTC date far from any daylight-saving change and the checks use windows of whole days, so the fake (UTC) and
//! the real port (the machine's zone) must agree on what the person sees. HOW to remove: delete this file, its `mod` line and the `conformance` feature.

use crate::port::{CalendarPort, Repeat};
use iyakki_ui_sdk::conformance::assert_sentence;

/// 2030-03-05 10:00:00 UTC.
const T0: i64 = 1_898_244_000;
const DAY: i64 = 86_400;

/// Events: added with what was typed, listed in the window they fall in (a repeat gives one occurrence a day or week), removed for good; a blank title or a
/// missing event is refused in words and changes nothing. Alarms: added, listed, switched off and on, the next one ignores a switched-off alarm, removed.
pub fn calendar_contract(p: &mut dyn CalendarPort) {
    let (from, to) = (T0 - 2 * DAY, T0 + 10 * DAY);
    assert!(p.events_in(from, to).is_empty() && p.alarms().is_empty(), "a fresh calendar is empty");

    // an event, as typed, found in its window and not outside it
    let added = p.add_event("Dentist", T0, 45, false, Repeat::None, "bring the form", Some(30)).expect("add an event");
    assert_eq!((added.title.as_str(), added.start), ("Dentist", T0), "add: the answer names the event");
    let found = p.events_in(from, to);
    assert_eq!(found.len(), 1, "add: one event in the window: {found:?}");
    let e = &found[0];
    assert_eq!((e.title.as_str(), e.start, e.end, e.all_day, e.repeat, e.notes.as_str(), e.remind), ("Dentist", T0, T0 + 45 * 60, false, Repeat::None, "bring the form", Some(30)), "add: the event is as typed");
    assert!(!e.id.is_empty(), "add: an event has an id");
    assert!(p.events_in(T0 + 3 * DAY, T0 + 5 * DAY).is_empty(), "an event is not shown on days it is not on");

    // blank title refused in words, nothing added
    assert_sentence("add an event with a blank title", &p.add_event("   ", T0, 30, false, Repeat::None, "", None).expect_err("blank title"));
    assert_eq!(p.events_in(from, to).len(), 1, "a refused add adds nothing");

    // a daily repeat: one occurrence a day in a window of five days from its start; a weekly one: one in that window
    p.add_event("Standup", T0, 15, false, Repeat::Daily, "", None).unwrap();
    p.add_event("Review", T0, 60, false, Repeat::Weekly, "", Some(10)).unwrap();
    let five = p.events_in(T0, T0 + 5 * DAY);
    let count = |t: &str| five.iter().filter(|o| o.title == t).count();
    assert_eq!((count("Standup"), count("Review"), count("Dentist")), (5, 1, 1), "repeats: a daily event five times in five days, a weekly one once: {five:?}");
    let starts: Vec<i64> = five.iter().filter(|o| o.title == "Standup").map(|o| o.start).collect();
    assert!(starts.iter().all(|s| (s - T0) % DAY == 0), "repeats: the same time of day each day: {starts:?}");

    // removing: the event is gone, others stay, and one that is not there is refused in words
    let dentist = found[0].id.clone();
    p.remove_event(&dentist).expect("remove");
    assert!(p.events_in(from, to).iter().all(|o| o.title != "Dentist"), "remove: the event is gone");
    assert!(p.events_in(T0, T0 + DAY).iter().any(|o| o.title == "Standup"), "remove: the others stay");
    assert_sentence("remove an event that is not there", &p.remove_event("no-such-event").expect_err("unknown event"));
    assert_sentence("remove an event twice", &p.remove_event(&dentist).expect_err("removed already"));

    // alarms
    let a = p.add_alarm("Wake up", 6, 30, 0b0111110).expect("add an alarm");
    assert_eq!((a.label.as_str(), a.hour, a.minute, a.days, a.enabled), ("Wake up", 6, 30, 0b0111110, true), "alarm: as typed, on");
    assert!(!a.id.is_empty(), "alarm: has an id");
    let list = p.alarms();
    assert_eq!(list.len(), 1, "alarm: listed once");
    assert_eq!((list[0].label.as_str(), list[0].enabled), ("Wake up", true), "alarm: the list shows it on");
    assert_eq!(p.next_alarm().map(|n| n.label), Some("Wake up".to_string()), "next alarm: the only one");
    p.set_alarm_enabled(&a.id, false).expect("switch off");
    assert_eq!(p.alarms()[0].enabled, false, "alarm: switched off in the list");
    assert!(p.next_alarm().is_none(), "next alarm: a switched-off alarm never rings");
    p.set_alarm_enabled(&a.id, true).unwrap();
    assert_eq!(p.next_alarm().map(|n| n.label), Some("Wake up".to_string()), "next alarm: on again");
    assert_sentence("switch an alarm that is not there", &p.set_alarm_enabled("no-such-alarm", true).expect_err("unknown alarm"));
    assert_eq!(p.alarms().len(), 1, "a refused switch changes nothing");
    p.remove_alarm(&a.id).expect("remove an alarm");
    assert!(p.alarms().is_empty() && p.next_alarm().is_none(), "alarm: removed for good");
    assert_sentence("remove an alarm that is not there", &p.remove_alarm("no-such-alarm").expect_err("unknown alarm"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::MemCalendar;

    /// The contract against the in-memory calendar (the real run is in `iyakki-apps`: `conformance_real`).
    #[test]
    fn the_calendar_contract_holds_for_the_in_memory_calendar() {
        calendar_contract(&mut MemCalendar::at(T0 - DAY));
    }
}
