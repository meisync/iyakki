//! The calendar as the core serves it (F-SDK-3804, split off F-SDK-226): the person's events and alarms, the wall clock and the machine's zone, with the
//! audit lines written INSIDE each change, so no app can forget one.
//!
//! Why: the CALENDAR app used to call `port.audit(..)` itself after each change, which an app (or a browser tile) could leave out. Here the audit is part
//! of the change: [`AuditedCalendar`] is the only way an app reaches the store, and it writes one line per change that worked and none for a change that
//! failed. A line names the thing (the title or the label) and never the notes. What is NOT here (a later row): the served object in `iyakki-ui-rpc`
//! (`served_calendar.rs`), the program's `Remote` end and the real store behind [`CalendarStorage`]; this crate does no IO.
//!
//! How to remove: delete this module, its line in `lib.rs`, its lines in `docs/development/core-surface.txt` (as `removed` lines with a note).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

/// How often an event comes again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Repeat {
    #[default]
    None,
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

/// One event of a person's calendar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub id: String,
    pub title: String,
    /// The first start (Unix time; for an all-day event, local midnight of its date).
    pub start: i64,
    /// Length in minutes (0 for a point in time).
    pub minutes: u32,
    pub all_day: bool,
    pub repeat: Repeat,
    pub notes: String,
    /// Who made it: `user`, or `assistant` when the chat planned it.
    pub by: String,
    /// Remind this many minutes before it starts; none = no reminder.
    pub remind: Option<u32>,
}

/// What a person asks to add: the store gives it the id and the maker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewEvent {
    pub title: String,
    pub start: i64,
    pub minutes: u32,
    pub all_day: bool,
    pub repeat: Repeat,
    pub notes: String,
    pub remind: Option<u32>,
}

/// One alarm of a person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alarm {
    pub id: String,
    pub label: String,
    pub hour: u8,
    pub minute: u8,
    /// Weekdays it rings on, bit 0 = Sunday ... bit 6 = Saturday; 0 = once.
    pub days: u8,
    pub enabled: bool,
    pub by: String,
    /// For a one-time alarm (`days` = 0): the time it rings next, set by the store from its own clock (the app has none). None for a repeating one.
    #[serde(default)]
    pub once_at: Option<i64>,
}

/// One event on one day: a repeating event gives one per time it falls in the range asked for (the facet expands the repeats, the app does not).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Occurrence {
    pub id: String,
    pub title: String,
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    pub repeat: Repeat,
    pub notes: String,
    pub by: String,
    pub remind: Option<u32>,
}

/// One time an alarm rings (a switched-off alarm is listed too, marked).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlarmOccurrence {
    pub id: String,
    pub label: String,
    pub at: i64,
    /// The days in words (`once`, `weekdays`, `Mon Wed`).
    pub days: String,
    pub enabled: bool,
}

/// What a person asks to add as an alarm.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewAlarm {
    pub label: String,
    pub hour: u8,
    pub minute: u8,
    pub days: u8,
}

/// What the core's store keeps for every person, WITHOUT any audit (the real one lives with the core's other stores; [`MemCalendarStore`] is the fake).
/// An app never holds one: it holds the [`CalendarFacet`] made over it.
pub trait CalendarStorage: Send + Sync {
    /// Unix time now (the wall clock).
    fn now_unix(&self) -> i64;
    /// The machine's zone by name (`Europe/Berlin`).
    fn zone_name(&self) -> String;
    fn events(&self, user: &str) -> Vec<Event>;
    fn alarms(&self, user: &str) -> Vec<Alarm>;
    fn insert_event(&self, user: &str, e: NewEvent, by: &str) -> Result<Event, String>;
    fn delete_event(&self, user: &str, id: &str) -> Result<(), String>;
    fn insert_alarm(&self, user: &str, a: NewAlarm, by: &str) -> Result<Alarm, String>;
    fn delete_alarm(&self, user: &str, id: &str) -> Result<(), String>;
    fn enable_alarm(&self, user: &str, id: &str, on: bool) -> Result<(), String>;
    /// The events that are on during `[from, to)`, repeats expanded in the machine's zone, soonest first.
    fn events_in(&self, user: &str, from: i64, to: i64) -> Vec<Occurrence>;
    /// When the alarms ring during `[from, to)`, soonest first (switched-off ones included, marked).
    fn alarms_in(&self, user: &str, from: i64, to: i64) -> Vec<AlarmOccurrence>;
}

/// What an app (or a browser tile, or the shell's port) may ask of the calendar, for the person it was opened by. Every change audits itself.
/// A refusal is a sentence for the person.
pub trait CalendarFacet: Send + Sync {
    fn now_unix(&self) -> i64;
    fn zone_name(&self) -> String;
    fn events(&self) -> Vec<Event>;
    fn alarms(&self) -> Vec<Alarm>;
    fn add_event(&self, e: NewEvent) -> Result<Event, String>;
    fn remove_event(&self, id: &str) -> Result<(), String>;
    fn add_alarm(&self, a: NewAlarm) -> Result<Alarm, String>;
    fn remove_alarm(&self, id: &str) -> Result<(), String>;
    fn set_alarm_enabled(&self, id: &str, on: bool) -> Result<(), String>;
    /// The events on during `[from, to)` with their repeats expanded (the screens draw days and weeks from this; no app expands a repeat itself).
    fn events_in(&self, from: i64, to: i64) -> Vec<Occurrence>;
    /// When the alarms ring during `[from, to)`, switched-off ones included and marked.
    fn alarms_in(&self, from: i64, to: i64) -> Vec<AlarmOccurrence>;
    /// The next time an alarm that is switched on rings after now (looks a week ahead).
    fn next_alarm(&self) -> Option<AlarmOccurrence>;
}

/// The audit sink: who (the account), the action (`calendar.add`, `alarm.disable`, ...) and the subject (a title or a label, names only).
pub type AuditSink = Arc<dyn Fn(&str, &str, &str) + Send + Sync>;

/// The facet for one person over a store: checks the request, makes the change and writes its audit line in the same call.
pub struct AuditedCalendar {
    user: String,
    by: String,
    store: Arc<dyn CalendarStorage>,
    audit: AuditSink,
}

impl AuditedCalendar {
    /// `user` is the account whose calendar this is; `by` says who makes the entries (`user` for the person, `assistant` for the chat).
    pub fn new(user: &str, by: &str, store: Arc<dyn CalendarStorage>, audit: AuditSink) -> AuditedCalendar {
        AuditedCalendar { user: user.into(), by: by.into(), store, audit }
    }

    fn line(&self, action: &str, subject: &str) {
        (self.audit)(&self.user, action, subject);
    }
}

impl CalendarFacet for AuditedCalendar {
    fn now_unix(&self) -> i64 {
        self.store.now_unix()
    }
    fn zone_name(&self) -> String {
        self.store.zone_name()
    }
    fn events(&self) -> Vec<Event> {
        self.store.events(&self.user)
    }
    fn alarms(&self) -> Vec<Alarm> {
        self.store.alarms(&self.user)
    }
    fn add_event(&self, e: NewEvent) -> Result<Event, String> {
        if e.title.trim().is_empty() {
            return Err("Give the event a title.".into());
        }
        let made = self.store.insert_event(&self.user, e, &self.by)?;
        self.line("calendar.add", &made.title);
        Ok(made)
    }
    fn remove_event(&self, id: &str) -> Result<(), String> {
        let title = self.store.events(&self.user).into_iter().find(|e| e.id == id).map(|e| e.title).ok_or("There is no such event.")?;
        self.store.delete_event(&self.user, id)?;
        self.line("calendar.delete", &title);
        Ok(())
    }
    fn add_alarm(&self, a: NewAlarm) -> Result<Alarm, String> {
        if a.hour > 23 || a.minute > 59 {
            return Err("An alarm is set between 00:00 and 23:59.".into());
        }
        let made = self.store.insert_alarm(&self.user, a, &self.by)?;
        self.line("alarm.add", &made.label);
        Ok(made)
    }
    fn remove_alarm(&self, id: &str) -> Result<(), String> {
        let label = self.store.alarms(&self.user).into_iter().find(|a| a.id == id).map(|a| a.label).ok_or("There is no such alarm.")?;
        self.store.delete_alarm(&self.user, id)?;
        self.line("alarm.delete", &label);
        Ok(())
    }
    fn events_in(&self, from: i64, to: i64) -> Vec<Occurrence> {
        self.store.events_in(&self.user, from, to)
    }
    fn alarms_in(&self, from: i64, to: i64) -> Vec<AlarmOccurrence> {
        self.store.alarms_in(&self.user, from, to)
    }
    fn next_alarm(&self) -> Option<AlarmOccurrence> {
        let now = self.store.now_unix();
        self.store.alarms_in(&self.user, now + 1, now + 8 * 86_400).into_iter().find(|a| a.enabled)
    }
    fn set_alarm_enabled(&self, id: &str, on: bool) -> Result<(), String> {
        let a = self.store.alarms(&self.user).into_iter().find(|a| a.id == id).ok_or("There is no such alarm.")?;
        if a.enabled == on {
            return Ok(()); // already so: nothing changes, nothing is written
        }
        self.store.enable_alarm(&self.user, id, on)?;
        self.line(if on { "alarm.enable" } else { "alarm.disable" }, &a.label);
        Ok(())
    }
}

const DAY: i64 = 86_400;

/// The next `hour:minute` UTC strictly after `now` (the in-memory store's zone is UTC).
fn next_time_of_day(now: i64, hour: u8, minute: u8) -> i64 {
    let today = now.div_euclid(DAY) * DAY + hour as i64 * 3600 + minute as i64 * 60;
    if today > now { today } else { today + DAY }
}

/// The days of an alarm in words, as the screens show them.
fn days_label(days: u8) -> String {
    const N: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    match days {
        0 => "once".into(),
        0x7f => "every day".into(),
        0b0111110 => "weekdays".into(),
        0b1000001 => "weekends".into(),
        m => (0..7).filter(|i| m & (1 << i) != 0).map(|i| N[i]).collect::<Vec<_>>().join(" "),
    }
}

/// Days since 1970-01-01 of a civil date (proleptic Gregorian), and back.
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) as i64 + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}
fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + if m <= 2 { 1 } else { 0 }, m, d)
}
fn days_in_month(y: i64, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        _ => 28,
    }
}

/// Starts of an event that fall in `[from, to)`, repeats expanded, in UTC (the in-memory store only: the real store expands in the machine's zone).
fn starts_in_utc(e: &Event, from: i64, to: i64) -> Vec<i64> {
    if to <= from {
        return vec![];
    }
    if e.repeat == Repeat::None {
        return if e.start >= from && e.start < to { vec![e.start] } else { vec![] };
    }
    let (by, bm, bd) = civil(e.start.div_euclid(DAY));
    let tod = e.start.rem_euclid(DAY);
    let mut out = Vec::new();
    match e.repeat {
        Repeat::Daily | Repeat::Weekly => {
            let step = if e.repeat == Repeat::Daily { 1 } else { 7 };
            let base = e.start.div_euclid(DAY);
            let k0 = ((from.div_euclid(DAY) - base).div_euclid(step) - 1).max(0);
            for k in k0..k0 + 20_000 {
                let t = (base + k * step) * DAY + tod;
                if t >= to {
                    break;
                }
                if t >= from {
                    out.push(t);
                }
            }
        }
        Repeat::Monthly | Repeat::Yearly => {
            let (months, per) = if e.repeat == Repeat::Monthly { (1200, 1) } else { (200, 12) };
            for k in 0..months {
                let idx = bm as i64 - 1 + k * per;
                let (y, m) = (by + idx.div_euclid(12), (idx.rem_euclid(12) + 1) as u32);
                if bd > days_in_month(y, m) {
                    continue; // no such day this month: skipped, as the real store does
                }
                let t = days_from_civil(y, m, bd) * DAY + tod;
                if t >= to {
                    break;
                }
                if t >= from && t >= e.start {
                    out.push(t);
                }
            }
        }
        Repeat::None => {}
    }
    out
}

/// The in-memory store for tests and the browser preview: a fixed clock and zone, entries per person, and a switch that makes the next change fail.
pub struct MemCalendarStore {
    now: i64,
    zone: String,
    events: Mutex<BTreeMap<String, Vec<Event>>>,
    alarms: Mutex<BTreeMap<String, Vec<Alarm>>>,
    next: Mutex<u64>,
    /// When set, every change is refused with this sentence (a store that is busy or full).
    pub refuse: Mutex<Option<String>>,
}

impl MemCalendarStore {
    pub fn new(now: i64, zone: &str) -> MemCalendarStore {
        MemCalendarStore { now, zone: zone.into(), events: Mutex::default(), alarms: Mutex::default(), next: Mutex::new(1), refuse: Mutex::default() }
    }

    fn id(&self, kind: &str) -> String {
        let mut n = self.next.lock().unwrap_or_else(|p| p.into_inner());
        *n += 1;
        format!("{kind}{}", *n - 1)
    }

    fn refused(&self) -> Result<(), String> {
        match self.refuse.lock().unwrap_or_else(|p| p.into_inner()).clone() {
            Some(why) => Err(why),
            None => Ok(()),
        }
    }
}

impl CalendarStorage for MemCalendarStore {
    fn now_unix(&self) -> i64 {
        self.now
    }
    fn zone_name(&self) -> String {
        self.zone.clone()
    }
    fn events(&self, user: &str) -> Vec<Event> {
        self.events.lock().unwrap_or_else(|p| p.into_inner()).get(user).cloned().unwrap_or_default()
    }
    fn alarms(&self, user: &str) -> Vec<Alarm> {
        self.alarms.lock().unwrap_or_else(|p| p.into_inner()).get(user).cloned().unwrap_or_default()
    }
    fn insert_event(&self, user: &str, e: NewEvent, by: &str) -> Result<Event, String> {
        self.refused()?;
        let made = Event { id: self.id("e"), title: e.title.trim().into(), start: e.start, minutes: e.minutes, all_day: e.all_day, repeat: e.repeat, notes: e.notes, by: by.into(), remind: e.remind };
        self.events.lock().unwrap_or_else(|p| p.into_inner()).entry(user.into()).or_default().push(made.clone());
        Ok(made)
    }
    fn delete_event(&self, user: &str, id: &str) -> Result<(), String> {
        self.refused()?;
        let mut all = self.events.lock().unwrap_or_else(|p| p.into_inner());
        let list = all.entry(user.into()).or_default();
        let before = list.len();
        list.retain(|e| e.id != id);
        if list.len() == before { Err("There is no such event.".into()) } else { Ok(()) }
    }
    fn insert_alarm(&self, user: &str, a: NewAlarm, by: &str) -> Result<Alarm, String> {
        self.refused()?;
        let once_at = if a.days == 0 { Some(next_time_of_day(self.now, a.hour, a.minute)) } else { None };
        let made = Alarm { id: self.id("a"), label: a.label.trim().into(), hour: a.hour, minute: a.minute, days: a.days, enabled: true, by: by.into(), once_at };
        self.alarms.lock().unwrap_or_else(|p| p.into_inner()).entry(user.into()).or_default().push(made.clone());
        Ok(made)
    }
    fn delete_alarm(&self, user: &str, id: &str) -> Result<(), String> {
        self.refused()?;
        let mut all = self.alarms.lock().unwrap_or_else(|p| p.into_inner());
        let list = all.entry(user.into()).or_default();
        let before = list.len();
        list.retain(|a| a.id != id);
        if list.len() == before { Err("There is no such alarm.".into()) } else { Ok(()) }
    }
    fn events_in(&self, user: &str, from: i64, to: i64) -> Vec<Occurrence> {
        let mut out = Vec::new();
        for e in self.events(user) {
            let len = if e.all_day { DAY } else { e.minutes as i64 * 60 };
            for s in starts_in_utc(&e, from - len, to) {
                let end = s + len;
                if end > from || (len == 0 && s >= from) {
                    out.push(Occurrence { id: e.id.clone(), title: e.title.clone(), start: s, end, all_day: e.all_day, repeat: e.repeat, notes: e.notes.clone(), by: e.by.clone(), remind: e.remind });
                }
            }
        }
        out.sort_by(|a, b| a.start.cmp(&b.start).then(a.title.cmp(&b.title)));
        out
    }
    fn alarms_in(&self, user: &str, from: i64, to: i64) -> Vec<AlarmOccurrence> {
        let mut out = Vec::new();
        for a in self.alarms(user) {
            let times: Vec<i64> = if a.days == 0 {
                a.once_at.filter(|t| *t >= from && *t < to).into_iter().collect()
            } else {
                (from.div_euclid(DAY)..=to.div_euclid(DAY))
                    .filter(|d| a.days & (1 << (d + 4).rem_euclid(7)) != 0)
                    .map(|d| d * DAY + a.hour as i64 * 3600 + a.minute as i64 * 60)
                    .filter(|t| *t >= from && *t < to)
                    .collect()
            };
            for at in times {
                out.push(AlarmOccurrence { id: a.id.clone(), label: a.label.clone(), at, days: days_label(a.days), enabled: a.enabled });
            }
        }
        out.sort_by_key(|a| a.at);
        out
    }
    fn enable_alarm(&self, user: &str, id: &str, on: bool) -> Result<(), String> {
        self.refused()?;
        let mut all = self.alarms.lock().unwrap_or_else(|p| p.into_inner());
        match all.entry(user.into()).or_default().iter_mut().find(|a| a.id == id) {
            Some(a) => {
                a.enabled = on;
                if on && a.days == 0 {
                    a.once_at = Some(next_time_of_day(self.now, a.hour, a.minute)); // switched on again: it rings at its next hour:minute
                }
                Ok(())
            }
            None => Err("There is no such alarm.".into()),
        }
    }
}

#[cfg(test)]
#[path = "calendar_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "calendar_range_tests.rs"]
mod range_tests;
