//! The `calendar` domain of the browser tile host (F-SDK-226): what the CALENDAR tile (`iyakki-app-calendar`, the wire is written in its `core_port.rs`) asks of the
//! core, answered over the app's own `CalendarPort`: the wall clock and the machine's zone, the person's events and alarms for a stretch of time, and the changes
//! (add or remove an event, add, remove or switch an alarm), each for the signed-in person only. The real port is [`services_calendar`]: the core's calendar facet over the same calendar store
//! the chat's `calendar_*` and `alarm_*` tools and the shell's CALENDAR tile use, in the machine's time zone. Since F-SDK-3804 the facet writes the audit line inside each
//! change (`calendar.add`, `calendar.delete`, `alarm.add`, `alarm.delete`, `alarm.enable`, `alarm.disable`); the domain's `audit` call writes nothing and still refuses any other action name.
//!
//! The tile needs more fuel than the host's default for one step (a month view measures text about 1700 times): the host gives it [`BUDGET_FUEL`] and
//! [`BUDGET_HOST_CALLS`] (`tiles.rs`, `budgets_for`).

use super::tiledomain::{args, clean, lock, num, text, TileDomain};
use iyakki_app_calendar::port::{Alarm, AlarmOccurrence, CalendarPort, Occurrence, Repeat};
use iyakki_clock::Zone;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

/// The audit actions the tile may write: the screen's own lines and no others.
const AUDIT_ACTIONS: [&str; 4] = ["calendar.add", "calendar.delete", "alarm.add", "alarm.delete"];

fn occ_json(o: &Occurrence) -> Value {
    json!({ "id": o.id, "title": o.title, "start": o.start, "end": o.end, "all_day": o.all_day, "repeat": o.repeat.label(), "notes": o.notes, "by": o.by, "remind": o.remind })
}

fn alarm_json(a: &Alarm) -> Value {
    json!({ "id": a.id, "label": a.label, "hour": a.hour, "minute": a.minute, "days": a.days, "enabled": a.enabled, "by": a.by })
}

fn alarm_occ_json(a: &AlarmOccurrence) -> Value {
    json!({ "id": a.id, "label": a.label, "at": a.at, "days": a.days, "enabled": a.enabled })
}

fn failed(e: String) -> String {
    json!({ "error": e }).to_string()
}

fn int(v: &Value, k: &str) -> i64 {
    v.get(k).and_then(Value::as_i64).unwrap_or(0)
}

/// Run one call of the tile on a port; the text is the JSON `CoreCalendar` decodes. A refusal is `{"error": "..."}`.
pub fn call_on(port: &mut dyn CalendarPort, method: &str, json: &str) -> Result<String, String> {
    let a = args(json)?;
    Ok(match method {
        "now" => json!(port.now_unix()).to_string(),
        "local" => {
            let l = port.local(int(&a, "t"));
            json!({ "year": l.year, "month": l.month, "day": l.day, "hour": l.hour, "minute": l.minute, "second": l.second, "weekday": l.weekday, "offset": l.offset, "abbrev": l.abbrev }).to_string()
        }
        "local_to_unix" => json!(port.local_to_unix(int(&a, "y"), int(&a, "m") as u32, int(&a, "d") as u32, int(&a, "hh") as u32, int(&a, "mm") as u32, int(&a, "ss") as u32)).to_string(),
        "events_in" => Value::Array(port.events_in(int(&a, "from"), int(&a, "to")).iter().map(occ_json).collect()).to_string(),
        "alarms_in" => Value::Array(port.alarms_in(int(&a, "from"), int(&a, "to")).iter().map(alarm_occ_json).collect()).to_string(),
        "add_event" => {
            let repeat = Repeat::ALL.iter().copied().find(|r| r.label() == text(&a, "repeat")).unwrap_or(Repeat::None);
            let remind = a.get("remind").and_then(Value::as_u64).map(|r| r as u32);
            match port.add_event(text(&a, "title"), int(&a, "start"), num(&a, "minutes") as u32, a.get("all_day").and_then(Value::as_bool).unwrap_or(false), repeat, text(&a, "notes"), remind) {
                Ok(e) => json!({ "title": e.title, "start": e.start }).to_string(),
                Err(e) => failed(e),
            }
        }
        "remove_event" => match port.remove_event(text(&a, "id")) {
            Ok(()) => json!({}).to_string(),
            Err(e) => failed(e),
        },
        "alarms" => Value::Array(port.alarms().iter().map(alarm_json).collect()).to_string(),
        "add_alarm" => match port.add_alarm(text(&a, "label"), num(&a, "hour") as u32, num(&a, "minute") as u32, num(&a, "days") as u8) {
            Ok(x) => alarm_json(&x).to_string(),
            Err(e) => failed(e),
        },
        "remove_alarm" => match port.remove_alarm(text(&a, "id")) {
            Ok(()) => json!({}).to_string(),
            Err(e) => failed(e),
        },
        "set_alarm_enabled" => match port.set_alarm_enabled(text(&a, "id"), a.get("on").and_then(Value::as_bool).unwrap_or(false)) {
            Ok(()) => json!({}).to_string(),
            Err(e) => failed(e),
        },
        "next_alarm" => port.next_alarm().map_or(Value::Null, |x| alarm_occ_json(&x)).to_string(),
        "audit" => {
            let action = clean(text(&a, "action"));
            if !AUDIT_ACTIONS.contains(&action.as_str()) {
                return Ok(failed("that is not a line the calendar writes".into()));
            }
            port.audit(&action, &clean(text(&a, "subject")));
            json!({}).to_string()
        }
        _ => return Err("unknown method".into()),
    })
}

/// One person's CALENDAR domain over a port.
pub struct CalendarDomain(Mutex<Box<dyn CalendarPort + Send>>);

impl CalendarDomain {
    pub fn new(port: Box<dyn CalendarPort + Send>) -> CalendarDomain {
        CalendarDomain(Mutex::new(port))
    }
}

impl TileDomain for CalendarDomain {
    fn call(&self, method: &str, json: &str, _audit: &dyn Fn(&str, &str)) -> Result<String, String> {
        call_on(&mut **lock(&self.0), method, json)
    }
}

/// The fuel and the host calls one step of the calendar tile may use (the month view measures text for every cell; the default of 5 million instructions and 256
/// calls stops it).
pub const BUDGET_FUEL: u64 = 400_000_000;
pub const BUDGET_HOST_CALLS: u32 = 8_000;

/// The person's calendar for the browser tile host: the agent's store behind the core's CALENDAR FACET (F-SDK-3804, lane K4), in the machine's time zone. The facet writes
/// the audit line inside each change that worked (`calendar.add`, `calendar.delete`, `alarm.add`, `alarm.delete`, and now `alarm.enable` and `alarm.disable`), so the
/// port's own `audit` call writes nothing (a second line would be a duplicate); the domain still refuses an action name that is not the calendar's. `audit` is the
/// signed-in person's sink: it gets the action and the subject, names only. Before this function the host had a port of its own over the same store
/// (`ServicesCalendar`, with its own repeat and alarm conversions) and wrote the lines the tile asked for.
pub fn services_calendar(store: Arc<dyn iyakki_agent_api::CalendarApi>, user: &str, audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> iyakki_calendar_port::FacetCalendarPort {
    let zone = Zone::system();
    let storage = Arc::new(iyakki_agent_api::ApiCalendarStorage::new(store, Zone::system()));
    let sink: iyakki_core_api::calendar::AuditSink = Arc::new(move |_who: &str, action: &str, subject: &str| audit(action, subject));
    iyakki_calendar_port::FacetCalendarPort::with_zone(Arc::new(iyakki_core_api::calendar::AuditedCalendar::new(user, "user", storage, sink)), zone)
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_app_calendar::port::{days_from_civil, MemCalendar};

    fn j(r: Result<String, String>) -> Value {
        serde_json::from_str(&r.unwrap()).unwrap()
    }

    fn day(h: i64, m: i64) -> i64 {
        days_from_civil(2026, 11, 26) * 86_400 + h * 3600 + m * 60
    }

    fn mem() -> MemCalendar {
        let mut c = MemCalendar::at(day(10, 15));
        c.put_event("Standup", day(9, 30), 15, false, Repeat::Daily, "", "user", Some(5));
        c.put_event("Dentist", day(16, 0), 45, false, Repeat::None, "bring the form", "assistant", None);
        c.put_alarm("Take medicine", 20, 0, 0x7f, "assistant");
        c
    }

    #[test]
    fn the_clock_the_zone_and_the_days_events_leave_in_the_wire_the_tile_reads() {
        let mut m = mem();
        assert_eq!(j(call_on(&mut m, "now", "{}")), json!(day(10, 15)));
        let l = j(call_on(&mut m, "local", &json!({ "t": day(10, 15) }).to_string()));
        assert_eq!((l["year"].as_i64(), l["month"].as_i64(), l["day"].as_i64(), l["hour"].as_i64(), l["minute"].as_i64()), (Some(2026), Some(11), Some(26), Some(10), Some(15)));
        assert_eq!(j(call_on(&mut m, "local_to_unix", r#"{"y":2026,"m":11,"d":26,"hh":10,"mm":15,"ss":0}"#)), json!(day(10, 15)));
        let ev = j(call_on(&mut m, "events_in", &json!({ "from": day(0, 0), "to": day(24, 0) }).to_string()));
        let titles: Vec<&str> = ev.as_array().unwrap().iter().map(|e| e["title"].as_str().unwrap()).collect();
        assert_eq!(titles, vec!["Standup", "Dentist"]);
        assert_eq!((ev[0]["repeat"].as_str(), ev[0]["remind"].as_u64(), ev[1]["by"].as_str(), ev[1]["notes"].as_str()), (Some("daily"), Some(5), Some("assistant"), Some("bring the form")));
        let al = j(call_on(&mut m, "alarms", "{}"));
        assert_eq!((al[0]["label"].as_str(), al[0]["hour"].as_i64(), al[0]["days"].as_i64()), (Some("Take medicine"), Some(20), Some(127)));
        assert_eq!(j(call_on(&mut m, "next_alarm", "{}"))["label"], "Take medicine");
    }

    #[test]
    fn an_event_and_an_alarm_are_added_switched_and_removed_through_the_port_and_a_refusal_is_the_sentence() {
        let mut m = mem();
        let added = j(call_on(&mut m, "add_event", &json!({ "title": "Tile lunch", "start": day(12, 0), "minutes": 30, "all_day": false, "repeat": "weekly", "notes": "", "remind": 10 }).to_string()));
        assert_eq!(added["title"], "Tile lunch");
        let id = m.events.iter().find(|e| e.title == "Tile lunch").map(|e| e.id.clone()).expect("the event reached the port");
        assert_eq!(j(call_on(&mut m, "remove_event", &json!({ "id": id }).to_string())), json!({}));
        assert!(m.events.iter().all(|e| e.title != "Tile lunch"));
        let al = j(call_on(&mut m, "add_alarm", r#"{"label":"Wake up","hour":6,"minute":30,"days":62}"#));
        assert_eq!((al["label"].as_str(), al["by"].as_str().is_some()), (Some("Wake up"), true));
        let aid = al["id"].as_str().unwrap().to_string();
        assert_eq!(j(call_on(&mut m, "set_alarm_enabled", &json!({ "id": aid, "on": false }).to_string())), json!({}));
        assert!(!m.alarm_list.iter().find(|a| a.id == aid).unwrap().enabled);
        assert_eq!(j(call_on(&mut m, "remove_alarm", &json!({ "id": aid }).to_string())), json!({}));
        m.refuse = Some("The calendar is read-only.".into());
        assert_eq!(j(call_on(&mut m, "add_event", r#"{"title":"x","start":1,"minutes":5}"#))["error"], "The calendar is read-only.");
        assert_eq!(j(call_on(&mut m, "remove_alarm", r#"{"id":"nope"}"#))["error"], "The calendar is read-only.");
    }

    #[test]
    fn the_tile_may_write_only_the_screens_own_audit_lines_cleaned_and_a_bad_call_is_refused() {
        let mut m = mem();
        assert_eq!(j(call_on(&mut m, "audit", r#"{"action":"calendar.add","subject":"Tile lunch\nforged"}"#)), json!({}));
        assert!(m.log.iter().any(|l| l.contains("calendar.add") && !l.contains('\n')), "{:?}", m.log);
        let before = m.log.len();
        assert!(j(call_on(&mut m, "audit", r#"{"action":"login.ok","subject":"root"}"#))["error"].is_string(), "an action that is not the calendar's");
        assert_eq!(m.log.len(), before, "nothing was written");
        assert!(call_on(&mut m, "nope", "{}").is_err());
        assert!(call_on(&mut m, "now", "not json").is_err());
    }

    // ---- F-SDK-3804 (lane K4): the browser host's port is the core's calendar facet over the real store ----

    fn facet_port(tag: &str, user: &str, lines: Arc<Mutex<Vec<String>>>) -> (iyakki_calendar_port::FacetCalendarPort, std::path::PathBuf) {
        let d = std::env::temp_dir().join(format!("iyakki-tilecal-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let store: Arc<dyn iyakki_agent_api::CalendarApi> = Arc::new(iyakki_shared::calendar::CalendarStore::new(&d));
        let port = services_calendar(store, user, Arc::new(move |action: &str, subject: &str| lines.lock().unwrap().push(format!("{action} {subject}"))));
        (port, d)
    }

    #[test]
    fn the_browser_hosts_changes_go_through_the_cores_facet_which_writes_each_line_once_and_the_tiles_own_audit_call_writes_nothing() {
        let lines: Arc<Mutex<Vec<String>>> = Arc::default();
        let (mut port, d) = facet_port("once", "amy", lines.clone());
        let now = port.now_unix();
        let added = j(call_on(&mut port, "add_event", &json!({ "title": "Tile lunch", "start": now + 3600, "minutes": 30, "all_day": false, "repeat": "weekly", "notes": "private", "remind": 10 }).to_string()));
        assert_eq!(added["title"], "Tile lunch");
        // what the tile does after a change: its own audit call. The facet already wrote the line; this must not make a second one
        assert_eq!(j(call_on(&mut port, "audit", r#"{"action":"calendar.add","subject":"Tile lunch"}"#)), json!({}));
        assert_eq!(*lines.lock().unwrap(), vec!["calendar.add Tile lunch".to_string()], "one line, written inside the change");
        // the repeats are expanded by the facet over the store, in the machine's zone
        let ev = j(call_on(&mut port, "events_in", &json!({ "from": now, "to": now + 15 * 86_400 }).to_string()));
        assert!(ev.as_array().unwrap().len() >= 2, "a weekly event shows more than once in 15 days: {ev}");
        assert_eq!(ev[0]["notes"], "private");
        // alarms: added, switched off (a line the old port never wrote) and removed
        let al = j(call_on(&mut port, "add_alarm", r#"{"label":"Wake","hour":6,"minute":30,"days":62}"#));
        let id = al["id"].as_str().unwrap().to_string();
        assert_eq!(j(call_on(&mut port, "set_alarm_enabled", &json!({ "id": id, "on": false }).to_string())), json!({}));
        assert_eq!(j(call_on(&mut port, "remove_alarm", &json!({ "id": id }).to_string())), json!({}));
        assert_eq!(lines.lock().unwrap()[1..], ["alarm.add Wake", "alarm.disable Wake", "alarm.delete Wake"]);
        // a change that fails writes no line and the sentence comes back
        let before = lines.lock().unwrap().len();
        assert!(j(call_on(&mut port, "add_alarm", r#"{"label":"Bad","hour":25,"minute":0,"days":0}"#))["error"].is_string());
        assert!(j(call_on(&mut port, "remove_event", r#"{"id":"nope"}"#))["error"].is_string());
        assert_eq!(lines.lock().unwrap().len(), before);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_person_of_the_browser_host_sees_only_their_own_calendar_through_the_facet() {
        let lines: Arc<Mutex<Vec<String>>> = Arc::default();
        let (mut amy, d) = facet_port("own", "amy", lines.clone());
        let store: Arc<dyn iyakki_agent_api::CalendarApi> = Arc::new(iyakki_shared::calendar::CalendarStore::new(&d));
        let mut ben = services_calendar(store, "ben", Arc::new(|_: &str, _: &str| {}));
        let now = amy.now_unix();
        call_on(&mut amy, "add_event", &json!({ "title": "Private", "start": now + 600, "minutes": 10 }).to_string()).unwrap();
        let seen = j(call_on(&mut ben, "events_in", &json!({ "from": now, "to": now + 86_400 }).to_string()));
        assert!(seen.as_array().unwrap().is_empty(), "{seen}");
        assert_eq!(j(call_on(&mut amy, "events_in", &json!({ "from": now, "to": now + 86_400 }).to_string())).as_array().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(d);
    }
}
