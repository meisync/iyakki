//! Tests of the calendar facet (F-SDK-3804): the audit lines are written INSIDE each change by the core's wrapper, so no app can forget one, a change
//! that fails writes none, and a line names the thing (the title or the label) and never the notes. They run over the in-memory store only.

use super::*;
use std::sync::Mutex;

fn facet() -> (AuditedCalendar, Arc<MemCalendarStore>, Arc<Mutex<Vec<(String, String, String)>>>) {
    let store = Arc::new(MemCalendarStore::new(1_800_000_000, "Europe/Berlin"));
    let lines: Arc<Mutex<Vec<(String, String, String)>>> = Arc::default();
    let sink = lines.clone();
    let f = AuditedCalendar::new("amy", "user", store.clone(), Arc::new(move |who: &str, action: &str, subject: &str| sink.lock().unwrap().push((who.into(), action.into(), subject.into()))));
    (f, store, lines)
}

fn ev(title: &str) -> NewEvent {
    NewEvent { title: title.into(), start: 1_800_003_600, minutes: 30, all_day: false, repeat: Repeat::None, notes: "the private notes".into(), remind: Some(10) }
}

#[test]
fn the_clock_and_the_zone_come_from_the_store_and_the_app_has_no_clock_of_its_own() {
    let (f, _, _) = facet();
    assert_eq!(f.now_unix(), 1_800_000_000);
    assert_eq!(f.zone_name(), "Europe/Berlin");
}

#[test]
fn adding_and_removing_an_event_writes_one_audit_line_each_naming_the_title_and_never_the_notes() {
    let (f, _, lines) = facet();
    let e = f.add_event(ev("Dentist")).unwrap();
    assert_eq!(e.by, "user");
    assert_eq!(f.events().len(), 1);
    f.remove_event(&e.id).unwrap();
    assert!(f.events().is_empty());
    let l = lines.lock().unwrap().clone();
    assert_eq!(l, vec![("amy".to_string(), "calendar.add".to_string(), "Dentist".to_string()), ("amy".to_string(), "calendar.delete".to_string(), "Dentist".to_string())]);
    assert!(!format!("{l:?}").contains("private notes"), "names only");
}

#[test]
fn a_change_that_fails_writes_no_audit_line() {
    let (f, store, lines) = facet();
    assert!(f.add_event(ev("  ")).is_err(), "a blank title is refused");
    assert!(f.remove_event("no-such").is_err());
    assert!(f.remove_alarm("no-such").is_err());
    assert!(f.set_alarm_enabled("no-such", true).is_err());
    *store.refuse.lock().unwrap() = Some("The calendar is busy; try again.".into());
    assert_eq!(f.add_event(ev("Lunch")).unwrap_err(), "The calendar is busy; try again.");
    assert!(lines.lock().unwrap().is_empty(), "nothing changed, nothing audited: {:?}", lines.lock().unwrap());
}

#[test]
fn alarms_are_audited_when_added_switched_and_removed_and_the_switch_to_the_same_state_is_not() {
    let (f, _, lines) = facet();
    let a = f.add_alarm(NewAlarm { label: "Wake".into(), hour: 7, minute: 30, days: 0b0111110 }).unwrap();
    assert!(a.enabled && a.hour == 7 && a.minute == 30);
    f.set_alarm_enabled(&a.id, false).unwrap();
    f.set_alarm_enabled(&a.id, false).unwrap();
    f.set_alarm_enabled(&a.id, true).unwrap();
    f.remove_alarm(&a.id).unwrap();
    let actions: Vec<String> = lines.lock().unwrap().iter().map(|l| l.1.clone()).collect();
    assert_eq!(actions, vec!["alarm.add", "alarm.disable", "alarm.enable", "alarm.delete"]);
    assert!(lines.lock().unwrap().iter().all(|l| l.2 == "Wake" && l.0 == "amy"));
}

#[test]
fn an_alarm_with_a_bad_time_is_refused_and_a_person_sees_only_their_own_entries() {
    let (f, store, _) = facet();
    assert!(f.add_alarm(NewAlarm { label: "x".into(), hour: 24, minute: 0, days: 0 }).is_err());
    assert!(f.add_alarm(NewAlarm { label: "x".into(), hour: 6, minute: 60, days: 0 }).is_err());
    f.add_event(ev("Mine")).unwrap();
    let other = AuditedCalendar::new("bob", "user", store, Arc::new(|_: &str, _: &str, _: &str| {}));
    assert!(other.events().is_empty(), "another person's calendar is another person's");
    assert!(other.remove_event(&f.events()[0].id).is_err(), "and cannot remove from it");
}
