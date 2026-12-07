//! The calendar over the UI socket (F-SDK-8700, split off F-SDK-3804): the core serves the calendar facet as one object, `CoreCalendar`, made by the root
//! call `core_calendar` (the pattern of `served_ntp.rs`, rules of docs/development/IDE-HANDOFF-SPLIT.md).
//!
//! The rules, kept in this one file:
//! * Who: every call acts for the account signed in on the connection (`acting(reg)?` first); nobody signed in is refused. The screen never names a
//!   person: the calendar it reaches is the signed-in person's own, so no person can read or change another person's calendar.
//! * The clock and the zone are the core's: the screen sends no time of its own for an alarm (the core sets a one-time alarm from its own clock).
//! * Who made an entry: always `user` here (the chat's own entries go through the chat's tools, not through this object).
//! * Audit: the facet writes its line INSIDE each change (`iyakki_core_api::calendar::AuditedCalendar`): `calendar.add`, `calendar.delete`, `alarm.add`,
//!   `alarm.delete`, `alarm.enable`, `alarm.disable`, with the account and the title or the label, never the notes.
//!
//! The real store is the core's own `iyakki_shared::calendar::CalendarStore` ([`CoreCalendarStorage`]); `iyakki-core-api` does no IO.
//! How to remove: delete this file, its `mod` and `pub use` lines in `lib.rs`, the `calendar_store` field of `ServedParts`, the root chain lines in
//! `served_person.rs`, the wiring in `iyakki-compose/src/rpc.rs`, the line in `dist/split/rpc-manual.txt` and `remote_calendar_real.rs`.

use std::sync::Arc;

use iyakki_core_api::calendar::{Alarm, AlarmOccurrence, AuditedCalendar, Occurrence, CalendarFacet, CalendarStorage, Event, NewAlarm, NewEvent, Repeat};
use iyakki_shared::calendar::CalendarStore;
use serde_json::{json, Value};

use crate::served::{Served, ServedParts, NOT_SERVED};
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreCalendar";

/// The core's end: the real store as the root object `CoreCalendar`, made by the root call `core_calendar`.
pub(crate) fn serve_calendar_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_calendar" => ServedParts::need(&root.parts.calendar_store, "calendar").and_then(|store| ser(&reg.add(Obj::Served(Arc::new(CalendarObj { store }))))),
        _ => return None,
    })
}

fn acting(reg: &Registry<'_>) -> Result<String, String> {
    reg.host.acting(reg.conn).ok_or_else(|| format!("{NOT_SERVED}: nobody is signed in on this connection: sign in first"))
}

/// The object the program holds: every call is the facet of the account of the connection, over the core's store.
struct CalendarObj {
    store: Arc<dyn CalendarStorage>,
}

impl CalendarObj {
    /// Run one call of the facet for the signed-in person. The facet's audit lines are collected during the call and written to the core's audit log
    /// after it (the sink of the facet must be `'static`, the log's hook lives as long as this call only): names only, the title or the label.
    fn with_facet<T>(&self, reg: &Registry<'_>, call: impl FnOnce(&AuditedCalendar) -> T) -> Result<T, String> {
        let me = acting(reg)?;
        let lines: Arc<std::sync::Mutex<Vec<(String, String, String)>>> = Arc::default();
        let sink = lines.clone();
        let facet = AuditedCalendar::new(&me, "user", self.store.clone(), Arc::new(move |who: &str, action: &str, subject: &str| {
            if let Ok(mut l) = sink.lock() {
                l.push((who.to_string(), action.to_string(), subject.to_string()));
            }
        }));
        let out = call(&facet);
        if let Some(f) = reg.side().audit {
            for (who, action, subject) in lines.lock().map(|l| l.clone()).unwrap_or_default() {
                f(&action, &format!("{who} via the UI program: {subject}"));
            }
        }
        Ok(out)
    }
}

impl Served for CalendarObj {
    fn iface(&self) -> &'static str {
        IFACE
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "now_unix" => {
                acting(reg)?;
                ser(&self.store.now_unix())
            }
            "zone_name" => {
                acting(reg)?;
                ser(&self.store.zone_name())
            }
            "events" => ser(&self.with_facet(reg, |f| f.events())?),
            "alarms" => ser(&self.with_facet(reg, |f| f.alarms())?),
            "events_in" => {
                let (from, to): (i64, i64) = de(a)?;
                ser(&self.with_facet(reg, |f| f.events_in(from, to))?)
            }
            "alarms_in" => {
                let (from, to): (i64, i64) = de(a)?;
                ser(&self.with_facet(reg, |f| f.alarms_in(from, to))?)
            }
            "next_alarm" => ser(&self.with_facet(reg, |f| f.next_alarm())?),
            "add_event" => {
                let (e,): (NewEvent,) = de(a)?;
                ser(&self.with_facet(reg, |f| f.add_event(e))?)
            }
            "remove_event" => {
                let (id,): (String,) = de(a)?;
                ser(&self.with_facet(reg, |f| f.remove_event(&id))?)
            }
            "add_alarm" => {
                let (al,): (NewAlarm,) = de(a)?;
                ser(&self.with_facet(reg, |f| f.add_alarm(al))?)
            }
            "remove_alarm" => {
                let (id,): (String,) = de(a)?;
                ser(&self.with_facet(reg, |f| f.remove_alarm(&id))?)
            }
            "set_alarm_enabled" => {
                let (id, on): (String, bool) = de(a)?;
                ser(&self.with_facet(reg, |f| f.set_alarm_enabled(&id, on))?)
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the real store

/// The core's calendar store behind [`CalendarStorage`]: the events and alarms are the files of `iyakki_shared::calendar::CalendarStore`; the clock and the
/// zone are the core's own (`iyakki_clock`), or a fixed pair for a test ([`CoreCalendarStorage::fixed`]). No audit here: the facet over it writes the lines.
pub struct CoreCalendarStorage {
    store: Arc<CalendarStore>,
    /// The clock and the zone name; the zone itself is read again by name for each change that needs one.
    clock: Box<dyn Fn() -> (i64, String) + Send + Sync>,
}

impl CoreCalendarStorage {
    /// The machine's wall clock and the zone the person chose in Settings -> Time (else the system one, else UTC).
    pub fn real(store: Arc<CalendarStore>) -> CoreCalendarStorage {
        CoreCalendarStorage { store, clock: Box::new(|| (iyakki_clock::now_unix(), iyakki_clock::chosen_zone_name().unwrap_or_else(|| "UTC".into()))) }
    }

    /// A fixed clock and zone (tests; `zone` is a name `iyakki_clock::Zone::named` knows).
    pub fn fixed(store: Arc<CalendarStore>, now: i64, zone: &str) -> CoreCalendarStorage {
        let zone = zone.to_string();
        CoreCalendarStorage { store, clock: Box::new(move || (now, zone.clone())) }
    }

    fn zone(&self) -> iyakki_clock::Zone {
        let (_, name) = (self.clock)();
        iyakki_clock::Zone::named(&name).unwrap_or_else(iyakki_clock::Zone::system)
    }
}

fn repeat_to(r: Repeat) -> iyakki_shared::calendar::Repeat {
    match r {
        Repeat::None => iyakki_shared::calendar::Repeat::None,
        Repeat::Daily => iyakki_shared::calendar::Repeat::Daily,
        Repeat::Weekly => iyakki_shared::calendar::Repeat::Weekly,
        Repeat::Monthly => iyakki_shared::calendar::Repeat::Monthly,
        Repeat::Yearly => iyakki_shared::calendar::Repeat::Yearly,
    }
}

fn repeat_from(r: iyakki_shared::calendar::Repeat) -> Repeat {
    match r {
        iyakki_shared::calendar::Repeat::None => Repeat::None,
        iyakki_shared::calendar::Repeat::Daily => Repeat::Daily,
        iyakki_shared::calendar::Repeat::Weekly => Repeat::Weekly,
        iyakki_shared::calendar::Repeat::Monthly => Repeat::Monthly,
        iyakki_shared::calendar::Repeat::Yearly => Repeat::Yearly,
    }
}

fn event_from(e: iyakki_shared::calendar::Event) -> Event {
    Event { id: e.id, title: e.title, start: e.start, minutes: e.minutes, all_day: e.all_day, repeat: repeat_from(e.repeat), notes: e.notes, by: e.by, remind: e.remind }
}

fn alarm_from(a: iyakki_shared::calendar::Alarm) -> Alarm {
    Alarm { id: a.id, label: a.label, hour: a.hour, minute: a.minute, days: a.days, enabled: a.enabled, by: a.by, once_at: a.once_at }
}

impl CalendarStorage for CoreCalendarStorage {
    fn now_unix(&self) -> i64 {
        (self.clock)().0
    }
    fn zone_name(&self) -> String {
        (self.clock)().1
    }
    fn events(&self, user: &str) -> Vec<Event> {
        self.store.events(user).into_iter().map(event_from).collect()
    }
    fn alarms(&self, user: &str) -> Vec<Alarm> {
        self.store.alarms(user).into_iter().map(alarm_from).collect()
    }
    fn events_in(&self, user: &str, from: i64, to: i64) -> Vec<Occurrence> {
        let zone = self.zone();
        self.store
            .events_in(user, from, to, &zone)
            .into_iter()
            .map(|o| Occurrence { id: o.id, title: o.title, start: o.start, end: o.end, all_day: o.all_day, repeat: repeat_from(o.repeat), notes: o.notes, by: o.by, remind: o.remind })
            .collect()
    }
    fn alarms_in(&self, user: &str, from: i64, to: i64) -> Vec<AlarmOccurrence> {
        let zone = self.zone();
        self.store.alarms_in(user, from, to, &zone).into_iter().map(|o| AlarmOccurrence { id: o.id, label: o.label, at: o.at, days: o.days, enabled: o.enabled }).collect()
    }
    fn insert_event(&self, user: &str, e: NewEvent, by: &str) -> Result<Event, String> {
        self.store.add_event(user, &e.title, e.start, e.minutes, e.all_day, repeat_to(e.repeat), &e.notes, by, e.remind).map(event_from)
    }
    fn delete_event(&self, user: &str, id: &str) -> Result<(), String> {
        self.store.remove_event(user, id)
    }
    fn insert_alarm(&self, user: &str, a: NewAlarm, by: &str) -> Result<Alarm, String> {
        self.store.add_alarm(user, &a.label, a.hour as u32, a.minute as u32, a.days, self.now_unix(), &self.zone(), by).map(alarm_from)
    }
    fn delete_alarm(&self, user: &str, id: &str) -> Result<(), String> {
        self.store.remove_alarm(user, id)
    }
    fn enable_alarm(&self, user: &str, id: &str, on: bool) -> Result<(), String> {
        self.store.set_alarm_enabled(user, id, on, self.now_unix(), &self.zone())
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The calendar as the UI program has it: every call goes to the core, which holds it to the signed-in person.
pub struct RemoteCalendar {
    rpc: Rpc,
    obj: u64,
}

impl RemoteCalendar {
    /// Ask the core for its calendar object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteCalendar>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_calendar", json!([]))?;
        Ok(Arc::new(RemoteCalendar { rpc: rpc.clone(), obj }))
    }

    fn ask<T: serde::de::DeserializeOwned>(&self, method: &str, args: Value) -> Result<T, String> {
        self.rpc.call::<T>(IFACE, self.obj, method, args)
    }
}

impl Drop for RemoteCalendar {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

impl CalendarFacet for RemoteCalendar {
    fn now_unix(&self) -> i64 {
        self.ask("now_unix", json!([])).unwrap_or(0)
    }
    fn zone_name(&self) -> String {
        self.ask("zone_name", json!([])).unwrap_or_else(|_| "UTC".into())
    }
    fn events(&self) -> Vec<Event> {
        self.ask("events", json!([])).unwrap_or_default()
    }
    fn events_in(&self, from: i64, to: i64) -> Vec<Occurrence> {
        self.ask("events_in", json!([from, to])).unwrap_or_default()
    }
    fn alarms_in(&self, from: i64, to: i64) -> Vec<AlarmOccurrence> {
        self.ask("alarms_in", json!([from, to])).unwrap_or_default()
    }
    fn next_alarm(&self) -> Option<AlarmOccurrence> {
        self.ask("next_alarm", json!([])).unwrap_or_default()
    }
    fn alarms(&self) -> Vec<Alarm> {
        self.ask("alarms", json!([])).unwrap_or_default()
    }
    fn add_event(&self, e: NewEvent) -> Result<Event, String> {
        self.ask::<Result<Event, String>>("add_event", json!([e])).unwrap_or_else(Err)
    }
    fn remove_event(&self, id: &str) -> Result<(), String> {
        self.ask::<Result<(), String>>("remove_event", json!([id])).unwrap_or_else(Err)
    }
    fn add_alarm(&self, a: NewAlarm) -> Result<Alarm, String> {
        self.ask::<Result<Alarm, String>>("add_alarm", json!([a])).unwrap_or_else(Err)
    }
    fn remove_alarm(&self, id: &str) -> Result<(), String> {
        self.ask::<Result<(), String>>("remove_alarm", json!([id])).unwrap_or_else(Err)
    }
    fn set_alarm_enabled(&self, id: &str, on: bool) -> Result<(), String> {
        self.ask::<Result<(), String>>("set_alarm_enabled", json!([id, on])).unwrap_or_else(Err)
    }
}

/// What the program has when the core serves no calendar: every change says why, in words; the lists are empty (never a quiet success).
pub struct RefusingCalendar(pub String);

impl CalendarFacet for RefusingCalendar {
    fn now_unix(&self) -> i64 {
        0
    }
    fn zone_name(&self) -> String {
        "UTC".into()
    }
    fn events(&self) -> Vec<Event> {
        Vec::new()
    }
    fn events_in(&self, _from: i64, _to: i64) -> Vec<Occurrence> {
        Vec::new()
    }
    fn alarms_in(&self, _from: i64, _to: i64) -> Vec<AlarmOccurrence> {
        Vec::new()
    }
    fn next_alarm(&self) -> Option<AlarmOccurrence> {
        None
    }
    fn alarms(&self) -> Vec<Alarm> {
        Vec::new()
    }
    fn add_event(&self, _e: NewEvent) -> Result<Event, String> {
        Err(self.0.clone())
    }
    fn remove_event(&self, _id: &str) -> Result<(), String> {
        Err(self.0.clone())
    }
    fn add_alarm(&self, _a: NewAlarm) -> Result<Alarm, String> {
        Err(self.0.clone())
    }
    fn remove_alarm(&self, _id: &str) -> Result<(), String> {
        Err(self.0.clone())
    }
    fn set_alarm_enabled(&self, _id: &str, _on: bool) -> Result<(), String> {
        Err(self.0.clone())
    }
}

#[cfg(test)]
#[path = "served_calendar_tests.rs"]
mod tests;
