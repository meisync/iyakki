//! The Calendar port over a tile's one door, `call("calendar", method, json)` (feature `tile`). The host checks that the manifest names the
//! `calendar` capability before anything is forwarded; the core would answer from the person's own calendar and write the audit line. The
//! core has no `calendar` namespace yet (docs/development/SDK-MIGRATION-CALENDAR-NOTES.md): a host that does not know the domain refuses,
//! and the port then says so in a sentence (changes) or shows an empty calendar (reads).
//!
//! Methods and their JSON: `now` -> number; `local {t}` -> `{year, month, day, hour, minute, second, weekday, offset, abbrev}`;
//! `local_to_unix {y, m, d, hh, mm, ss}` -> number; `events_in {from, to}` -> `[{id, title, start, end, all_day, repeat, notes, by, remind}]`;
//! `alarms_in {from, to}` -> `[{id, label, at, days, enabled}]`; `add_event {title, start, minutes, all_day, repeat, notes, remind}` ->
//! `{title, start}`; `remove_event {id}`; `alarms` -> `[{id, label, hour, minute, days, enabled, by}]`; `add_alarm {label, hour, minute, days}`
//! -> an alarm; `remove_alarm {id}`; `set_alarm_enabled {id, on}`; `next_alarm` -> null or an alarm occurrence; `audit {action, subject}`.

use crate::port::{Added, Alarm, AlarmOccurrence, CalendarPort, Local, Occurrence, Repeat};
use iyakki_sdk_tile::kit::Source;
use iyakki_sdk_tile::ports::Shared;
use serde_json::{json, Value};

pub struct CoreCalendar<S: Source> {
    door: Shared<S>,
}

impl<S: Source> CoreCalendar<S> {
    pub fn new(door: Shared<S>) -> CoreCalendar<S> {
        CoreCalendar { door }
    }

    fn ask(&self, method: &str, args: Value) -> Result<Value, String> {
        let v = self.door.call("calendar", method, &args).map_err(|e| if e.is_empty() { "The calendar did not answer.".to_string() } else { e })?;
        // a refusal of the core is `{"error": "sentence"}` (the browser tile host's `calendar` domain): it is the sentence the person reads
        match v.get("error").and_then(Value::as_str) {
            Some(e) => Err(e.to_string()),
            None => Ok(v),
        }
    }
}

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_string()
}

fn n(v: &Value, k: &str) -> i64 {
    v[k].as_i64().unwrap_or(0)
}

fn repeat_of(label: &str) -> Repeat {
    Repeat::ALL.iter().copied().find(|r| r.label() == label).unwrap_or(Repeat::None)
}

fn alarm_of(v: &Value) -> Alarm {
    Alarm { id: s(v, "id"), label: s(v, "label"), hour: n(v, "hour") as u8, minute: n(v, "minute") as u8, days: n(v, "days") as u8, enabled: v["enabled"].as_bool().unwrap_or(true), by: s(v, "by") }
}

fn alarm_occ_of(v: &Value) -> AlarmOccurrence {
    AlarmOccurrence { id: s(v, "id"), label: s(v, "label"), at: n(v, "at"), days: s(v, "days"), enabled: v["enabled"].as_bool().unwrap_or(true) }
}

impl<S: Source> CalendarPort for CoreCalendar<S> {
    fn now_unix(&self) -> i64 {
        self.ask("now", json!({})).ok().and_then(|v| v.as_i64()).unwrap_or(0)
    }
    fn local(&self, unix: i64) -> Local {
        let v = self.ask("local", json!({ "t": unix })).unwrap_or(Value::Null);
        Local { year: n(&v, "year"), month: n(&v, "month") as u32, day: n(&v, "day") as u32, hour: n(&v, "hour") as u32, minute: n(&v, "minute") as u32, second: n(&v, "second") as u32, weekday: n(&v, "weekday") as u32, offset: n(&v, "offset") as i32, abbrev: s(&v, "abbrev") }
    }
    fn local_to_unix(&self, y: i64, m: u32, d: u32, hh: u32, mm: u32, ss: u32) -> i64 {
        self.ask("local_to_unix", json!({ "y": y, "m": m, "d": d, "hh": hh, "mm": mm, "ss": ss })).ok().and_then(|v| v.as_i64()).unwrap_or(0)
    }
    fn events_in(&self, from: i64, to: i64) -> Vec<Occurrence> {
        let v = self.ask("events_in", json!({ "from": from, "to": to })).unwrap_or(Value::Null);
        v.as_array()
            .map(|a| {
                a.iter()
                    .map(|o| Occurrence { id: s(o, "id"), title: s(o, "title"), start: n(o, "start"), end: n(o, "end"), all_day: o["all_day"].as_bool().unwrap_or(false), repeat: repeat_of(&s(o, "repeat")), notes: s(o, "notes"), by: s(o, "by"), remind: o["remind"].as_u64().map(|r| r as u32) })
                    .collect()
            })
            .unwrap_or_default()
    }
    fn alarms_in(&self, from: i64, to: i64) -> Vec<AlarmOccurrence> {
        let v = self.ask("alarms_in", json!({ "from": from, "to": to })).unwrap_or(Value::Null);
        v.as_array().map(|a| a.iter().map(alarm_occ_of).collect()).unwrap_or_default()
    }
    fn add_event(&mut self, title: &str, start: i64, minutes: u32, all_day: bool, repeat: Repeat, notes: &str, remind: Option<u32>) -> Result<Added, String> {
        let v = self.ask("add_event", json!({ "title": title, "start": start, "minutes": minutes, "all_day": all_day, "repeat": repeat.label(), "notes": notes, "remind": remind }))?;
        Ok(Added { title: if s(&v, "title").is_empty() { title.to_string() } else { s(&v, "title") }, start: v["start"].as_i64().unwrap_or(start) })
    }
    fn remove_event(&mut self, id: &str) -> Result<(), String> {
        self.ask("remove_event", json!({ "id": id })).map(|_| ())
    }
    fn alarms(&self) -> Vec<Alarm> {
        let v = self.ask("alarms", json!({})).unwrap_or(Value::Null);
        v.as_array().map(|a| a.iter().map(alarm_of).collect()).unwrap_or_default()
    }
    fn add_alarm(&mut self, label: &str, hour: u32, minute: u32, days: u8) -> Result<Alarm, String> {
        self.ask("add_alarm", json!({ "label": label, "hour": hour, "minute": minute, "days": days })).map(|v| alarm_of(&v))
    }
    fn remove_alarm(&mut self, id: &str) -> Result<(), String> {
        self.ask("remove_alarm", json!({ "id": id })).map(|_| ())
    }
    fn set_alarm_enabled(&mut self, id: &str, on: bool) -> Result<(), String> {
        self.ask("set_alarm_enabled", json!({ "id": id, "on": on })).map(|_| ())
    }
    fn next_alarm(&self) -> Option<AlarmOccurrence> {
        let v = self.ask("next_alarm", json!({})).ok()?;
        if v.is_null() {
            None
        } else {
            Some(alarm_occ_of(&v))
        }
    }
    fn audit(&mut self, action: &str, subject: &str) {
        let _ = self.ask("audit", json!({ "action": action, "subject": subject }));
    }
}
