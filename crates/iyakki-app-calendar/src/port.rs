//! The port the Calendar app asks the machine through: the person's events and alarms, the wall clock and the machine's time zone. The app
//! never reads a clock or a store itself; the core's calendar answers (in the shell, `iyakki-apps` `calendar_sdk.rs`; in a WASM tile, the
//! tile's `call("calendar", ...)`; in a test or the browser preview, [`MemCalendar`]).
//!
//! The data shapes (`Occurrence`, `Alarm`, `Local`, ...) and the pure date helpers are the model of `iyakki-tile-api::calendar`, the same
//! ones the old CALENDAR tile uses, so the two screens cannot disagree about what a date or a repeat is.

pub use iyakki_tile_api::calendar::{civil, days_from_civil, parse_days, parse_hm, parse_local, Added, Alarm, AlarmOccurrence, CalendarSource, Local, Occurrence, Repeat};

/// What the Calendar app may ask. Every call is for the person the app was opened by; who made an entry (`user`) is the port's to say.
/// A refusal is a sentence the app shows.
pub trait CalendarPort {
    /// Unix time now (the wall clock; the app has no clock of its own).
    fn now_unix(&self) -> i64;
    /// Unix time to local calendar fields, in the machine's zone.
    fn local(&self, unix: i64) -> Local;
    /// Local calendar fields to unix time.
    fn local_to_unix(&self, y: i64, m: u32, d: u32, hh: u32, mm: u32, ss: u32) -> i64;
    fn events_in(&self, from: i64, to: i64) -> Vec<Occurrence>;
    fn alarms_in(&self, from: i64, to: i64) -> Vec<AlarmOccurrence>;
    #[allow(clippy::too_many_arguments)]
    fn add_event(&mut self, title: &str, start: i64, minutes: u32, all_day: bool, repeat: Repeat, notes: &str, remind: Option<u32>) -> Result<Added, String>;
    fn remove_event(&mut self, id: &str) -> Result<(), String>;
    fn alarms(&self) -> Vec<Alarm>;
    fn add_alarm(&mut self, label: &str, hour: u32, minute: u32, days: u8) -> Result<Alarm, String>;
    fn remove_alarm(&mut self, id: &str) -> Result<(), String>;
    fn set_alarm_enabled(&mut self, id: &str, on: bool) -> Result<(), String>;
    fn next_alarm(&self) -> Option<AlarmOccurrence>;
    /// One line for the core's audit log: what the person did here (`calendar.add`, `alarm.delete`, ...) and its title. Names only.
    fn audit(&mut self, action: &str, subject: &str);
}

/// The port as the date parser of the model wants it (it needs the zone only).
pub(crate) struct Zone<'a>(pub &'a dyn CalendarPort);

impl CalendarSource for Zone<'_> {
    fn local(&self, unix: i64) -> Local {
        self.0.local(unix)
    }
    fn local_to_unix(&self, y: i64, m: u32, d: u32, hh: u32, mm: u32, ss: u32) -> i64 {
        self.0.local_to_unix(y, m, d, hh, mm, ss)
    }
    fn events_in(&self, _: &str, _: i64, _: i64) -> Vec<Occurrence> {
        vec![]
    }
    fn alarms_in(&self, _: &str, _: i64, _: i64) -> Vec<AlarmOccurrence> {
        vec![]
    }
    fn add_event(&self, _: &str, _: &str, _: i64, _: u32, _: bool, _: Repeat, _: &str, _: &str, _: Option<u32>) -> Result<Added, String> {
        Err("the zone only converts dates".into())
    }
    fn remove_event(&self, _: &str, _: &str) -> Result<(), String> {
        Err("the zone only converts dates".into())
    }
    fn alarms(&self, _: &str) -> Vec<Alarm> {
        vec![]
    }
    fn add_alarm(&self, _: &str, _: &str, _: u32, _: u32, _: u8, _: i64, _: &str) -> Result<Alarm, String> {
        Err("the zone only converts dates".into())
    }
    fn remove_alarm(&self, _: &str, _: &str) -> Result<(), String> {
        Err("the zone only converts dates".into())
    }
    fn set_alarm_enabled(&self, _: &str, _: &str, _: bool, _: i64) -> Result<(), String> {
        Err("the zone only converts dates".into())
    }
    fn next_alarm(&self, _: &str, _: i64) -> Option<AlarmOccurrence> {
        None
    }
}

#[derive(Clone, Debug)]
pub struct StoredEvent {
    pub id: String,
    pub title: String,
    pub start: i64,
    pub minutes: u32,
    pub all_day: bool,
    pub repeat: Repeat,
    pub notes: String,
    pub by: String,
    pub remind: Option<u32>,
}

/// An in-memory calendar in UTC with a clock you set: events (once, daily, weekly, monthly, yearly) and alarms. For tests, the browser
/// preview and a first run of the WASM tile. `refuse` makes every change answer with that sentence (a port that says no).
#[derive(Default)]
pub struct MemCalendar {
    pub now: i64,
    pub events: Vec<StoredEvent>,
    pub alarm_list: Vec<Alarm>,
    pub log: Vec<String>,
    pub refuse: Option<String>,
    n: u32,
}

impl MemCalendar {
    pub fn at(now: i64) -> MemCalendar {
        MemCalendar { now, ..Default::default() }
    }

    fn next_id(&mut self) -> String {
        self.n += 1;
        format!("id{}", self.n)
    }

    /// Put an event in with the author given (the assistant plans too).
    #[allow(clippy::too_many_arguments)]
    pub fn put_event(&mut self, title: &str, start: i64, minutes: u32, all_day: bool, repeat: Repeat, notes: &str, by: &str, remind: Option<u32>) {
        let id = self.next_id();
        self.events.push(StoredEvent { id, title: title.into(), start, minutes, all_day, repeat, notes: notes.into(), by: by.into(), remind });
    }

    pub fn put_alarm(&mut self, label: &str, hour: u8, minute: u8, days: u8, by: &str) {
        let id = self.next_id();
        self.alarm_list.push(Alarm { id, label: label.into(), hour, minute, days, enabled: true, by: by.into() });
    }

    fn alarm_times(a: &Alarm, from: i64, to: i64) -> Vec<i64> {
        let mut out = vec![];
        for day in from.div_euclid(86_400)..=to.div_euclid(86_400) {
            let wd = (day + 4).rem_euclid(7) as u32;
            let t = day * 86_400 + a.hour as i64 * 3600 + a.minute as i64 * 60;
            if (a.days == 0 || a.days & (1 << wd) != 0) && t >= from && t < to {
                out.push(t);
            }
        }
        out
    }

    fn falls_on(e: &StoredEvent, day: i64) -> bool {
        let first = e.start.div_euclid(86_400);
        if day < first {
            return false;
        }
        let (ey, em, ed) = civil(first);
        let (y, m, d) = civil(day);
        match e.repeat {
            Repeat::None => day == first,
            Repeat::Daily => true,
            Repeat::Weekly => (day - first) % 7 == 0,
            Repeat::Monthly => d == ed,
            Repeat::Yearly => d == ed && m == em && y >= ey,
        }
    }

    fn deny(&self) -> Result<(), String> {
        match &self.refuse {
            Some(s) => Err(s.clone()),
            None => Ok(()),
        }
    }
}

impl CalendarPort for MemCalendar {
    fn now_unix(&self) -> i64 {
        self.now
    }
    fn local(&self, unix: i64) -> Local {
        let days = unix.div_euclid(86_400);
        let secs = unix.rem_euclid(86_400) as u32;
        let (year, month, day) = civil(days);
        Local { year, month, day, hour: secs / 3600, minute: secs % 3600 / 60, second: secs % 60, weekday: (days + 4).rem_euclid(7) as u32, offset: 0, abbrev: "UTC".into() }
    }
    fn local_to_unix(&self, y: i64, m: u32, d: u32, hh: u32, mm: u32, ss: u32) -> i64 {
        days_from_civil(y, m, d) * 86_400 + (hh * 3600 + mm * 60 + ss) as i64
    }
    fn events_in(&self, from: i64, to: i64) -> Vec<Occurrence> {
        let mut out = vec![];
        for e in &self.events {
            let tod = e.start.rem_euclid(86_400);
            for day in from.div_euclid(86_400)..=to.div_euclid(86_400) {
                let t = day * 86_400 + tod;
                if t >= from && t < to && Self::falls_on(e, day) {
                    out.push(Occurrence { id: e.id.clone(), title: e.title.clone(), start: t, end: t + e.minutes as i64 * 60, all_day: e.all_day, repeat: e.repeat, notes: e.notes.clone(), by: e.by.clone(), remind: e.remind });
                }
            }
        }
        out
    }
    fn alarms_in(&self, from: i64, to: i64) -> Vec<AlarmOccurrence> {
        let mut out = vec![];
        for a in &self.alarm_list {
            for t in Self::alarm_times(a, from, to) {
                out.push(AlarmOccurrence { id: a.id.clone(), label: a.label.clone(), at: t, days: a.days_label(), enabled: a.enabled });
            }
        }
        out
    }
    fn add_event(&mut self, title: &str, start: i64, minutes: u32, all_day: bool, repeat: Repeat, notes: &str, remind: Option<u32>) -> Result<Added, String> {
        self.deny()?;
        if title.trim().is_empty() {
            return Err("An event needs a title".into());
        }
        self.put_event(title, start, minutes, all_day, repeat, notes, "user", remind);
        Ok(Added { title: title.into(), start })
    }
    fn remove_event(&mut self, id: &str) -> Result<(), String> {
        self.deny()?;
        let n = self.events.len();
        self.events.retain(|e| e.id != id);
        if self.events.len() == n {
            Err("no such event".into())
        } else {
            Ok(())
        }
    }
    fn alarms(&self) -> Vec<Alarm> {
        self.alarm_list.clone()
    }
    fn add_alarm(&mut self, label: &str, hour: u32, minute: u32, days: u8) -> Result<Alarm, String> {
        self.deny()?;
        self.put_alarm(label, hour as u8, minute as u8, days, "user");
        Ok(self.alarm_list.last().cloned().unwrap_or_else(|| Alarm { id: String::new(), label: label.into(), hour: hour as u8, minute: minute as u8, days, enabled: true, by: "user".into() }))
    }
    fn remove_alarm(&mut self, id: &str) -> Result<(), String> {
        self.deny()?;
        // found by the conformance harness (2026-12-03): the real calendar refuses an alarm that is not there, as `remove_event` does; the fake said yes to nothing
        let n = self.alarm_list.len();
        self.alarm_list.retain(|a| a.id != id);
        if self.alarm_list.len() == n {
            return Err("no such alarm".into());
        }
        Ok(())
    }
    fn set_alarm_enabled(&mut self, id: &str, on: bool) -> Result<(), String> {
        self.deny()?;
        match self.alarm_list.iter_mut().find(|a| a.id == id) {
            Some(a) => {
                a.enabled = on;
                Ok(())
            }
            None => Err("no such alarm".into()),
        }
    }
    fn next_alarm(&self) -> Option<AlarmOccurrence> {
        self.alarms_in(self.now, self.now + 8 * 86_400).into_iter().filter(|a| a.enabled).min_by_key(|a| a.at)
    }
    fn audit(&mut self, action: &str, subject: &str) {
        self.log.push(format!("{action} {subject}"));
    }
}

/// A [`MemCalendar`] a test (or the preview) keeps a handle on while the app owns the port.
#[derive(Clone, Default)]
pub struct SharedCalendar(pub std::rc::Rc<std::cell::RefCell<MemCalendar>>);

impl SharedCalendar {
    pub fn at(now: i64) -> SharedCalendar {
        SharedCalendar(std::rc::Rc::new(std::cell::RefCell::new(MemCalendar::at(now))))
    }
    pub fn mem(&self) -> std::cell::RefMut<'_, MemCalendar> {
        self.0.borrow_mut()
    }
}

impl CalendarPort for SharedCalendar {
    fn now_unix(&self) -> i64 {
        self.0.borrow().now_unix()
    }
    fn local(&self, unix: i64) -> Local {
        self.0.borrow().local(unix)
    }
    fn local_to_unix(&self, y: i64, m: u32, d: u32, hh: u32, mm: u32, ss: u32) -> i64 {
        self.0.borrow().local_to_unix(y, m, d, hh, mm, ss)
    }
    fn events_in(&self, from: i64, to: i64) -> Vec<Occurrence> {
        self.0.borrow().events_in(from, to)
    }
    fn alarms_in(&self, from: i64, to: i64) -> Vec<AlarmOccurrence> {
        self.0.borrow().alarms_in(from, to)
    }
    fn add_event(&mut self, title: &str, start: i64, minutes: u32, all_day: bool, repeat: Repeat, notes: &str, remind: Option<u32>) -> Result<Added, String> {
        self.0.borrow_mut().add_event(title, start, minutes, all_day, repeat, notes, remind)
    }
    fn remove_event(&mut self, id: &str) -> Result<(), String> {
        self.0.borrow_mut().remove_event(id)
    }
    fn alarms(&self) -> Vec<Alarm> {
        self.0.borrow().alarms()
    }
    fn add_alarm(&mut self, label: &str, hour: u32, minute: u32, days: u8) -> Result<Alarm, String> {
        self.0.borrow_mut().add_alarm(label, hour, minute, days)
    }
    fn remove_alarm(&mut self, id: &str) -> Result<(), String> {
        self.0.borrow_mut().remove_alarm(id)
    }
    fn set_alarm_enabled(&mut self, id: &str, on: bool) -> Result<(), String> {
        self.0.borrow_mut().set_alarm_enabled(id, on)
    }
    fn next_alarm(&self) -> Option<AlarmOccurrence> {
        self.0.borrow().next_alarm()
    }
    fn audit(&mut self, action: &str, subject: &str) {
        self.0.borrow_mut().audit(action, subject)
    }
}
