//! The core's calendar facet over the agent's calendar store (F-SDK-3804, F-SDK-8700): [`ApiCalendarStorage`] is an `iyakki_core_api::calendar::CalendarStorage` made
//! of the agent's `CalendarApi` (the person's events and alarms in the core's own store), the machine's zone and the wall clock. No audit here: the facet
//! (`AuditedCalendar`) over it writes one line inside each change that worked.
//!
//! It lives here so both screens that run in the core's process (the shell's CALENDAR tile in `iyakki-apps` and the browser tile host in `iyakki-agent`) share one
//! storage; the program that talks to the core over the socket uses the served `RemoteCalendar` instead. How to remove: delete this file with its `mod` line.

use std::sync::Arc;

use iyakki_clock::Zone;
use iyakki_core_api::calendar as cal;
use iyakki_shared::calendar as shared;

use crate::CalendarApi;

/// The agent's store as the facet's storage, cutting days in `zone`.
pub struct ApiCalendarStorage {
    store: Arc<dyn CalendarApi>,
    zone: Zone,
}

impl ApiCalendarStorage {
    pub fn new(store: Arc<dyn CalendarApi>, zone: Zone) -> ApiCalendarStorage {
        ApiCalendarStorage { store, zone }
    }
}

fn repeat_from_shared(r: shared::Repeat) -> cal::Repeat {
    match r {
        shared::Repeat::None => cal::Repeat::None,
        shared::Repeat::Daily => cal::Repeat::Daily,
        shared::Repeat::Weekly => cal::Repeat::Weekly,
        shared::Repeat::Monthly => cal::Repeat::Monthly,
        shared::Repeat::Yearly => cal::Repeat::Yearly,
    }
}

fn repeat_to_shared(r: cal::Repeat) -> shared::Repeat {
    match r {
        cal::Repeat::None => shared::Repeat::None,
        cal::Repeat::Daily => shared::Repeat::Daily,
        cal::Repeat::Weekly => shared::Repeat::Weekly,
        cal::Repeat::Monthly => shared::Repeat::Monthly,
        cal::Repeat::Yearly => shared::Repeat::Yearly,
    }
}

fn event_from_shared(e: shared::Event) -> cal::Event {
    cal::Event { id: e.id, title: e.title, start: e.start, minutes: e.minutes, all_day: e.all_day, repeat: repeat_from_shared(e.repeat), notes: e.notes, by: e.by, remind: e.remind }
}

fn alarm_from_shared(a: shared::Alarm) -> cal::Alarm {
    cal::Alarm { id: a.id, label: a.label, hour: a.hour, minute: a.minute, days: a.days, enabled: a.enabled, by: a.by, once_at: a.once_at }
}

impl cal::CalendarStorage for ApiCalendarStorage {
    fn now_unix(&self) -> i64 {
        iyakki_clock::now_unix()
    }
    fn zone_name(&self) -> String {
        iyakki_clock::chosen_zone_name().unwrap_or_else(|| "UTC".into())
    }
    fn events(&self, user: &str) -> Vec<cal::Event> {
        self.store.events(user).into_iter().map(event_from_shared).collect()
    }
    fn alarms(&self, user: &str) -> Vec<cal::Alarm> {
        self.store.alarms(user).into_iter().map(alarm_from_shared).collect()
    }
    fn insert_event(&self, user: &str, e: cal::NewEvent, by: &str) -> Result<cal::Event, String> {
        self.store.add_event(user, &e.title, e.start, e.minutes, e.all_day, repeat_to_shared(e.repeat), &e.notes, by, e.remind).map(event_from_shared)
    }
    fn delete_event(&self, user: &str, id: &str) -> Result<(), String> {
        self.store.remove_event(user, id)
    }
    fn insert_alarm(&self, user: &str, a: cal::NewAlarm, by: &str) -> Result<cal::Alarm, String> {
        self.store.add_alarm(user, &a.label, a.hour as u32, a.minute as u32, a.days, iyakki_clock::now_unix(), &self.zone, by).map(alarm_from_shared)
    }
    fn delete_alarm(&self, user: &str, id: &str) -> Result<(), String> {
        self.store.remove_alarm(user, id)
    }
    fn enable_alarm(&self, user: &str, id: &str, on: bool) -> Result<(), String> {
        self.store.set_alarm_enabled(user, id, on, iyakki_clock::now_unix(), &self.zone)
    }
    fn events_in(&self, user: &str, from: i64, to: i64) -> Vec<cal::Occurrence> {
        self.store
            .events_in(user, from, to, &self.zone)
            .into_iter()
            .map(|o| cal::Occurrence { id: o.id, title: o.title, start: o.start, end: o.end, all_day: o.all_day, repeat: repeat_from_shared(o.repeat), notes: o.notes, by: o.by, remind: o.remind })
            .collect()
    }
    fn alarms_in(&self, user: &str, from: i64, to: i64) -> Vec<cal::AlarmOccurrence> {
        self.store.alarms_in(user, from, to, &self.zone).into_iter().map(|o| cal::AlarmOccurrence { id: o.id, label: o.label, at: o.at, days: o.days, enabled: o.enabled }).collect()
    }
}
