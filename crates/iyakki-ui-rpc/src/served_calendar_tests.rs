//! Tests of the real store behind the calendar facet (F-SDK-8700): `CoreCalendarStorage` keeps the person's events and alarms in the core's own
//! `iyakki_shared::calendar::CalendarStore` (a real folder, here a test one), and the facet over it writes one audit line per change.
//! The zone and the clock are the core's, given by the test as a fixed pair. How to remove: delete this file with `served_calendar.rs`.

use super::*;
use iyakki_core_api::calendar::{AuditedCalendar, CalendarFacet, CalendarStorage, NewAlarm, NewEvent, Repeat};
use std::sync::Mutex;

fn folder(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-cal-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn real(tag: &str) -> (Arc<CoreCalendarStorage>, Arc<CalendarStore>, std::path::PathBuf) {
    let d = folder(tag);
    let store = Arc::new(CalendarStore::new(&d));
    (Arc::new(CoreCalendarStorage::fixed(store.clone(), 1_800_000_000, "Europe/Berlin")), store, d)
}

fn new_event(title: &str) -> NewEvent {
    NewEvent { title: title.into(), start: 1_800_003_600, minutes: 30, all_day: false, repeat: Repeat::Weekly, notes: "private".into(), remind: Some(10) }
}

#[test]
fn an_event_added_through_the_storage_is_in_the_cores_own_calendar_file_and_comes_back_whole() {
    let (st, shared, d) = real("event");
    let made = st.insert_event("amy", new_event("Dentist"), "assistant").unwrap();
    assert_eq!(made.by, "assistant");
    assert_eq!(made.repeat, Repeat::Weekly);
    let on_disk = shared.events("amy");
    assert_eq!(on_disk.len(), 1, "the change did not reach the core's own store");
    assert_eq!(on_disk[0].title, "Dentist");
    assert_eq!(st.events("amy"), vec![made.clone()]);
    assert!(st.events("bob").is_empty(), "a person saw another person's calendar");
    st.delete_event("amy", &made.id).unwrap();
    assert!(shared.events("amy").is_empty());
    assert!(st.delete_event("amy", &made.id).is_err(), "removing twice is an error in words");
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn an_alarm_is_made_switched_and_removed_with_the_cores_clock_and_zone_and_a_bad_time_is_refused() {
    let (st, shared, d) = real("alarm");
    let a = st.insert_alarm("amy", NewAlarm { label: "Wake".into(), hour: 7, minute: 30, days: 0b0111110 }, "user").unwrap();
    assert!(a.enabled);
    assert_eq!(shared.alarms("amy").len(), 1);
    st.enable_alarm("amy", &a.id, false).unwrap();
    assert!(!st.alarms("amy")[0].enabled);
    // a one-time alarm is set from the core's clock (the app has no clock of its own): the next 07:30 after the fixed `now`
    let once = st.insert_alarm("amy", NewAlarm { label: "Once".into(), hour: 7, minute: 30, days: 0 }, "user").unwrap();
    let at = shared.alarms("amy").into_iter().find(|x| x.id == once.id).unwrap().once_at.expect("a one-time alarm has its time");
    assert!(at > 1_800_000_000 && at - 1_800_000_000 <= 86_400, "the one-time alarm is not within the next day of the core's clock: {at}");
    assert!(st.insert_alarm("amy", NewAlarm { label: "Bad".into(), hour: 25, minute: 0, days: 0 }, "user").is_err());
    st.delete_alarm("amy", &a.id).unwrap();
    assert_eq!(st.alarms("amy").len(), 1);
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn the_clock_and_the_zone_are_the_cores_and_the_facet_over_the_real_store_audits_each_change_by_name() {
    let (st, _shared, d) = real("facet");
    assert_eq!((st.now_unix(), st.zone_name()), (1_800_000_000, "Europe/Berlin".to_string()));
    let lines: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = lines.clone();
    let f = AuditedCalendar::new("amy", "user", st, Arc::new(move |who: &str, action: &str, subject: &str| sink.lock().unwrap().push(format!("{who} {action} {subject}"))));
    let e = f.add_event(new_event("Dentist")).unwrap();
    f.remove_event(&e.id).unwrap();
    assert_eq!(*lines.lock().unwrap(), vec!["amy calendar.add Dentist".to_string(), "amy calendar.delete Dentist".to_string()]);
    let _ = std::fs::remove_dir_all(d);
}

// ---- slice 2 (lane X2): the real store expands the repeats in the core's zone, and the facet reads the ranges ----

#[test]
fn the_real_store_expands_a_daily_event_in_the_cores_zone_and_lists_an_alarms_rings_and_the_next_one() {
    let (st, _shared, d) = real("range");
    let f = AuditedCalendar::new("amy", "user", st, Arc::new(|_: &str, _: &str, _: &str| {}));
    // 2027-01-15 09:00 Europe/Berlin is 08:00 UTC; the daily event is at 09:00 local on every day, also across no change of clock here
    let mut e = new_event("Standup");
    e.start = 1_800_000_000; // 09:00 Berlin (08:00 UTC)
    e.repeat = Repeat::Daily;
    f.add_event(e).unwrap();
    let days = f.events_in(1_800_000_000 - 3600, 1_800_000_000 - 3600 + 3 * 86_400);
    assert_eq!(days.iter().map(|o| o.start).collect::<Vec<_>>(), vec![1_800_000_000, 1_800_000_000 + 86_400, 1_800_000_000 + 2 * 86_400]);
    let wake = f.add_alarm(NewAlarm { label: "Wake".into(), hour: 7, minute: 0, days: 0x7f }).unwrap();
    // every day at 07:00 Berlin = 06:00 UTC: the next one after 08:00 UTC on the 15th is the 16th
    let next = f.next_alarm().expect("an alarm that is on");
    assert_eq!((next.label.as_str(), next.at), ("Wake", 1_800_000_000 - 2 * 3600 + 86_400));
    let once = f.add_alarm(NewAlarm { label: "Once".into(), hour: 10, minute: 0, days: 0 }).unwrap();
    assert!(once.once_at.is_some(), "the real store gave the one-time alarm its time");
    f.set_alarm_enabled(&wake.id, false).unwrap();
    assert_eq!(f.next_alarm().map(|a| a.label), Some("Once".into()));
    let _ = std::fs::remove_dir_all(d);
}
