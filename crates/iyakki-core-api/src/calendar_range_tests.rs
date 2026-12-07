//! Tests of the calendar facet's second slice (F-SDK-3804 / F-SDK-8700, lane X2): a one-time alarm carries the time it rings (`once_at`), and the facet
//! expands the repeats of the events and the alarms of a range, so the CALENDAR tile and the shell's port need no store of their own.
//! The in-memory store's clock is Fri 2027-01-15 08:00:00 UTC (1_800_000_000) and its expansion is in UTC; the real store expands in the machine's zone.
//! How to remove: delete this file and its `mod` line in `calendar.rs`.

use super::*;
use std::sync::Mutex;

const NOW: i64 = 1_800_000_000;
const JAN_1: i64 = 1_798_761_600;
const JUL_1: i64 = 1_814_400_000;

type Lines = Arc<Mutex<Vec<(String, String, String)>>>;

fn facet() -> (AuditedCalendar, Lines) {
    let store = Arc::new(MemCalendarStore::new(NOW, "UTC"));
    let lines: Lines = Arc::default();
    let sink = lines.clone();
    let f = AuditedCalendar::new("amy", "user", store, Arc::new(move |who: &str, action: &str, subject: &str| sink.lock().unwrap().push((who.into(), action.into(), subject.into()))));
    (f, lines)
}

fn nine_oclock(repeat: Repeat) -> NewEvent {
    // 09:00 UTC on 2027-01-15
    NewEvent { title: "Standup".into(), start: NOW + 3600, minutes: 15, all_day: false, repeat, notes: String::new(), remind: None }
}

#[test]
fn a_one_time_alarm_carries_the_time_it_rings_set_from_the_stores_clock_and_a_repeating_one_carries_none() {
    let (f, _) = facet();
    let past = f.add_alarm(NewAlarm { label: "Tea".into(), hour: 6, minute: 30, days: 0 }).unwrap();
    assert_eq!(past.once_at, Some(1_800_081_000), "06:30 has passed today, so tomorrow");
    let soon = f.add_alarm(NewAlarm { label: "Call".into(), hour: 9, minute: 0, days: 0 }).unwrap();
    assert_eq!(soon.once_at, Some(NOW + 3600), "09:00 is still to come today");
    let weekdays = f.add_alarm(NewAlarm { label: "Wake".into(), hour: 7, minute: 0, days: 0b0111110 }).unwrap();
    assert_eq!(weekdays.once_at, None);
}

#[test]
fn the_facet_expands_a_daily_and_a_weekly_event_over_a_range_and_a_single_one_only_when_it_falls_in_it() {
    let (f, _) = facet();
    f.add_event(nine_oclock(Repeat::Daily)).unwrap();
    let days = f.events_in(NOW - 8 * 3600, NOW - 8 * 3600 + 3 * 86_400);
    assert_eq!(days.iter().map(|o| o.start).collect::<Vec<_>>(), vec![NOW + 3600, NOW + 3600 + 86_400, NOW + 3600 + 2 * 86_400]);
    assert!(days.iter().all(|o| o.title == "Standup" && o.end == o.start + 15 * 60), "{days:?}");
    let (g, _) = facet();
    g.add_event(nine_oclock(Repeat::Weekly)).unwrap();
    assert_eq!(g.events_in(NOW, NOW + 15 * 86_400).len(), 3, "the 15th, 22nd and 29th");
    let (h, _) = facet();
    h.add_event(nine_oclock(Repeat::None)).unwrap();
    assert_eq!(h.events_in(NOW, NOW + 86_400).len(), 1);
    assert!(h.events_in(NOW + 2 * 86_400, NOW + 9 * 86_400).is_empty(), "a single event is not repeated");
    assert!(h.events_in(NOW + 86_400, NOW).is_empty(), "a range that runs backwards is empty");
}

#[test]
fn a_monthly_event_on_the_31st_skips_the_months_without_one_and_a_yearly_one_comes_once_a_year() {
    let (f, _) = facet();
    let mut e = nine_oclock(Repeat::Monthly);
    e.start = 1_801_386_000; // 2027-01-31 09:00 UTC
    f.add_event(e).unwrap();
    assert_eq!(f.events_in(JAN_1, JUL_1).len(), 3, "January, March and May have a 31st");
    let (g, _) = facet();
    g.add_event(nine_oclock(Repeat::Yearly)).unwrap();
    assert_eq!(g.events_in(NOW, NOW + 800 * 86_400).len(), 3, "2027, 2028 and 2029");
}

#[test]
fn the_facet_lists_when_alarms_ring_in_a_range_and_names_the_next_one_that_is_switched_on() {
    let (f, _) = facet();
    let once = f.add_alarm(NewAlarm { label: "Call".into(), hour: 9, minute: 0, days: 0 }).unwrap();
    let wake = f.add_alarm(NewAlarm { label: "Wake".into(), hour: 7, minute: 0, days: 0b0111110 }).unwrap();
    // Fri 15th 09:00 (once); Sat and Sun are not weekdays, so "Wake" does not ring in the first two days; Mon 18th 07:00 joins at three
    let rings = f.alarms_in(NOW, NOW + 2 * 86_400);
    assert_eq!(rings.iter().map(|r| (r.label.as_str(), r.at)).collect::<Vec<_>>(), vec![("Call", NOW + 3600)]);
    assert_eq!(f.alarms_in(NOW, NOW + 3 * 86_400).len(), 2);
    assert_eq!(f.next_alarm().map(|r| r.label), Some("Call".to_string()));
    f.set_alarm_enabled(&once.id, false).unwrap();
    assert_eq!(f.next_alarm().map(|r| (r.label, r.at)), Some(("Wake".to_string(), NOW + 3 * 86_400 - 3600)), "a switched-off alarm is not next");
    f.set_alarm_enabled(&wake.id, false).unwrap();
    assert!(f.next_alarm().is_none());
    assert!(f.alarms_in(NOW, NOW + 3 * 86_400).iter().all(|r| !r.enabled), "listed, but marked off");
}

#[test]
fn reading_the_ranges_writes_no_audit_line() {
    let (f, lines) = facet();
    f.add_event(nine_oclock(Repeat::Daily)).unwrap();
    let before = lines.lock().unwrap().len();
    let _ = (f.events_in(NOW, NOW + 86_400), f.alarms_in(NOW, NOW + 86_400), f.next_alarm());
    assert_eq!(lines.lock().unwrap().len(), before);
}
