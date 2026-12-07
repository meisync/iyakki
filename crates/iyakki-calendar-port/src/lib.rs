//! The calendar port over the CORE'S CALENDAR FACET (F-SDK-3804, F-SDK-8700): the events, the alarms, the repeats of a range, the clock and the zone all come from
//! [`iyakki_core_api::calendar::CalendarFacet`]; the facet writes the audit line inside each change, so this port holds no store and makes no `audit` call of its own
//! (the app's `port.audit(..)` is a no-op here, otherwise every change would be written twice).
//!
//! One port for both screens that run in the core's process: the shell's CALENDAR tile (`iyakki-apps`) and the browser tile host (`iyakki-agent`'s `tilecalendar`, the
//! `calendar` domain). Before this file the browser host had its own port over the agent's store and wrote the audit lines the tile asked for; now both go through the facet
//! and no screen can forget a line. How to remove: put the two older ports back (`OwnedCalendar`,
//! `ServicesCalendar` over the agent's store).

use std::sync::Arc;

use iyakki_clock::Zone;
use iyakki_core_api::calendar as cal;

use iyakki_app_calendar::port::{Added, Alarm, AlarmOccurrence, CalendarPort, Local, Occurrence, Repeat};

/// The calendar port of one person over the core's facet. The zone cuts the days (the machine's, or the facet's by name).
pub struct FacetCalendarPort {
    facet: Arc<dyn cal::CalendarFacet>,
    zone: Zone,
}

fn repeat_to_app(r: cal::Repeat) -> Repeat {
    match r {
        cal::Repeat::None => Repeat::None,
        cal::Repeat::Daily => Repeat::Daily,
        cal::Repeat::Weekly => Repeat::Weekly,
        cal::Repeat::Monthly => Repeat::Monthly,
        cal::Repeat::Yearly => Repeat::Yearly,
    }
}

fn repeat_to_facet(r: Repeat) -> cal::Repeat {
    match r {
        Repeat::None => cal::Repeat::None,
        Repeat::Daily => cal::Repeat::Daily,
        Repeat::Weekly => cal::Repeat::Weekly,
        Repeat::Monthly => cal::Repeat::Monthly,
        Repeat::Yearly => cal::Repeat::Yearly,
    }
}

fn alarm_to_app(a: cal::Alarm) -> Alarm {
    Alarm { id: a.id, label: a.label, hour: a.hour, minute: a.minute, days: a.days, enabled: a.enabled, by: a.by }
}

fn alarm_at_to_app(a: cal::AlarmOccurrence) -> AlarmOccurrence {
    AlarmOccurrence { id: a.id, label: a.label, at: a.at, days: a.days, enabled: a.enabled }
}

impl FacetCalendarPort {
    /// The calendar of the person the facet was made for. The zone is the one the facet names (else the system's).
    pub fn over(facet: Arc<dyn cal::CalendarFacet>) -> FacetCalendarPort {
        let zone = Zone::named(&facet.zone_name()).unwrap_or_else(Zone::system);
        FacetCalendarPort { facet, zone }
    }

    /// The same with the zone given: the storage under the facet cuts its days in the machine's zone, which may have no name, so the port must use that same zone.
    pub fn with_zone(facet: Arc<dyn cal::CalendarFacet>, zone: Zone) -> FacetCalendarPort {
        FacetCalendarPort { facet, zone }
    }
}

impl CalendarPort for FacetCalendarPort {
    fn now_unix(&self) -> i64 {
        self.facet.now_unix()
    }
    fn local(&self, unix: i64) -> Local {
        let l = self.zone.local(unix);
        Local { year: l.year, month: l.month, day: l.day, hour: l.hour, minute: l.minute, second: l.second, weekday: l.weekday, offset: l.offset, abbrev: l.abbrev }
    }
    fn local_to_unix(&self, y: i64, m: u32, d: u32, hh: u32, mm: u32, ss: u32) -> i64 {
        self.zone.local_to_unix(y, m, d, hh, mm, ss)
    }
    fn events_in(&self, from: i64, to: i64) -> Vec<Occurrence> {
        self.facet
            .events_in(from, to)
            .into_iter()
            .map(|o| Occurrence { id: o.id, title: o.title, start: o.start, end: o.end, all_day: o.all_day, repeat: repeat_to_app(o.repeat), notes: o.notes, by: o.by, remind: o.remind })
            .collect()
    }
    fn alarms_in(&self, from: i64, to: i64) -> Vec<AlarmOccurrence> {
        self.facet.alarms_in(from, to).into_iter().map(alarm_at_to_app).collect()
    }
    fn add_event(&mut self, title: &str, start: i64, minutes: u32, all_day: bool, repeat: Repeat, notes: &str, remind: Option<u32>) -> Result<Added, String> {
        let e = cal::NewEvent { title: title.into(), start, minutes, all_day, repeat: repeat_to_facet(repeat), notes: notes.into(), remind };
        self.facet.add_event(e).map(|e| Added { title: e.title, start: e.start })
    }
    fn remove_event(&mut self, id: &str) -> Result<(), String> {
        self.facet.remove_event(id)
    }
    fn alarms(&self) -> Vec<Alarm> {
        self.facet.alarms().into_iter().map(alarm_to_app).collect()
    }
    fn add_alarm(&mut self, label: &str, hour: u32, minute: u32, days: u8) -> Result<Alarm, String> {
        if hour > 255 || minute > 255 {
            return Err("An alarm is set between 00:00 and 23:59.".into());
        }
        self.facet.add_alarm(cal::NewAlarm { label: label.into(), hour: hour as u8, minute: minute as u8, days }).map(alarm_to_app)
    }
    fn remove_alarm(&mut self, id: &str) -> Result<(), String> {
        self.facet.remove_alarm(id)
    }
    fn set_alarm_enabled(&mut self, id: &str, on: bool) -> Result<(), String> {
        self.facet.set_alarm_enabled(id, on)
    }
    fn next_alarm(&self) -> Option<AlarmOccurrence> {
        self.facet.next_alarm().map(alarm_at_to_app)
    }
    fn audit(&mut self, _action: &str, _subject: &str) {
        // The facet wrote the line inside the change; a second one here would be a duplicate.
    }
}
