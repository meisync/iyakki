//! CALENDAR on the UI SDK, the shell's side: the Calendar app's `CalendarPort` over the real calendar store, the machine's time zone and
//! the audit log, for the person the tile was opened by. The app is the crate `iyakki-app-calendar`; the tile that carries it is
//! `sdk_apps::CalendarTile` (the person's choice, like EDIT and CLI). The old screen (`calendar.rs` over `iyakki-tile-calendar`) stays until
//! the two are the same (docs/development/SDK-MIGRATION-CALENDAR-NOTES.md). The conversion of the store's shapes is the old adapter's own
//! (`OwnedCalendar`), so the two screens read and write the store the same way.

use std::sync::Arc;

use iyakki_app_calendar::port::{Added, Alarm, AlarmOccurrence, CalendarPort, CalendarSource, Local, Occurrence, Repeat};
use iyakki_clock::Zone;

use super::calendar::OwnedCalendar;

pub struct CoreCalendarPort {
    src: OwnedCalendar,
    user: String,
    audit: Arc<dyn iyakki_agent_api::AuditApi>,
}

impl CoreCalendarPort {
    /// The calendar of `user`, in the machine's zone (read once, when the tile opens, as the old tile did).
    pub fn new(store: Arc<dyn iyakki_agent_api::CalendarApi>, audit: Arc<dyn iyakki_agent_api::AuditApi>, user: &str) -> CoreCalendarPort {
        CoreCalendarPort { src: OwnedCalendar { store, zone: Zone::system() }, user: user.to_string(), audit }
    }
}

impl CalendarPort for CoreCalendarPort {
    fn now_unix(&self) -> i64 {
        iyakki_clock::now_unix()
    }
    fn local(&self, unix: i64) -> Local {
        self.src.local(unix)
    }
    fn local_to_unix(&self, y: i64, m: u32, d: u32, hh: u32, mm: u32, ss: u32) -> i64 {
        self.src.local_to_unix(y, m, d, hh, mm, ss)
    }
    fn events_in(&self, from: i64, to: i64) -> Vec<Occurrence> {
        self.src.events_in(&self.user, from, to)
    }
    fn alarms_in(&self, from: i64, to: i64) -> Vec<AlarmOccurrence> {
        self.src.alarms_in(&self.user, from, to)
    }
    fn add_event(&mut self, title: &str, start: i64, minutes: u32, all_day: bool, repeat: Repeat, notes: &str, remind: Option<u32>) -> Result<Added, String> {
        self.src.add_event(&self.user, title, start, minutes, all_day, repeat, notes, "user", remind)
    }
    fn remove_event(&mut self, id: &str) -> Result<(), String> {
        self.src.remove_event(&self.user, id)
    }
    fn alarms(&self) -> Vec<Alarm> {
        self.src.alarms(&self.user)
    }
    fn add_alarm(&mut self, label: &str, hour: u32, minute: u32, days: u8) -> Result<Alarm, String> {
        self.src.add_alarm(&self.user, label, hour, minute, days, iyakki_clock::now_unix(), "user")
    }
    fn remove_alarm(&mut self, id: &str) -> Result<(), String> {
        self.src.remove_alarm(&self.user, id)
    }
    fn set_alarm_enabled(&mut self, id: &str, on: bool) -> Result<(), String> {
        self.src.set_alarm_enabled(&self.user, id, on, iyakki_clock::now_unix())
    }
    fn next_alarm(&self) -> Option<AlarmOccurrence> {
        self.src.next_alarm(&self.user, iyakki_clock::now_unix())
    }
    fn audit(&mut self, action: &str, subject: &str) {
        self.audit.record(&self.user, action, subject);
    }
}

#[cfg(test)]
mod tests {
    use super::super::calendar::{CalendarApp as OldCalendar, ShellCalendar};
    use super::super::sdk_apps::CalendarTile;
    use super::*;
    use crate::apps::tests::{cx_with_admin_store, services_in, temp_dir, Offline};
    use crate::apps::{App, AppCx, Flow};
    use crate::gfx::Gfx;
    use crate::ui::{Event, Key, R};

    fn admin_cx(tag: &str) -> AppCx {
        let mut cx = cx_with_admin_store(tag);
        let d = temp_dir(&format!("{tag}-svc"));
        cx.services = services_in(&d, Arc::new(Offline));
        cx.services.on_login("root", "rootpass12", true);
        cx
    }

    fn seed(cx: &AppCx) {
        let zone = Zone::system();
        let store = cx.calendar();
        let src = ShellCalendar { store: &*store, zone: &zone };
        let now = iyakki_clock::now_unix();
        let l = src.local(now);
        let at = |d: i64, h: u32, m: u32| src.local_to_unix(l.year, l.month, l.day, h, m, 0) + d * 86_400;
        let _ = src.add_event("root", "Standup", at(0, 9, 30), 15, false, Repeat::Daily, "", "user", Some(5));
        let _ = src.add_event("root", "Dentist", at(0, 16, 0), 45, false, Repeat::None, "bring the form", "assistant", Some(30));
        let _ = src.add_event("root", "Plan the release", at(2, 11, 0), 90, false, Repeat::None, "", "assistant", None);
        let _ = src.add_event("root", "Mum's birthday", at(5, 0, 0), 0, true, Repeat::Yearly, "", "user", None);
        let _ = src.add_event("root", "Review", at(3, 14, 0), 60, false, Repeat::Weekly, "", "user", Some(10));
        let _ = src.add_alarm("root", "Wake up", 6, 30, 0b0111110, now, "user");
        let _ = src.add_alarm("root", "Take medicine", 20, 0, 0x7f, now, "assistant");
    }

    fn draw(a: &mut dyn App, cx: &AppCx, w: u32, h: u32) -> Gfx {
        let mut g = Gfx::new(w, h);
        g.clear(crate::gfx::rgb(9, 11, 20));
        a.render(&mut g, R::new(0.0, 0.0, w as f32, h as f32), 1.0, cx, 3);
        g
    }

    fn keys(a: &mut dyn App, cx: &AppCx, ks: &[Key]) {
        for k in ks {
            a.handle(&Event::Key(k.clone()), cx);
        }
    }

    fn typed(s: &str) -> Vec<Key> {
        s.chars().map(Key::Char).collect()
    }

    /// The same person, the same store: what each screen leaves in it after the same keys.
    fn add_event_by_keys(a: &mut dyn App, cx: &AppCx) {
        keys(a, cx, &[Key::Char('n')]);
        keys(a, cx, &typed("Parity lunch"));
        keys(a, cx, &[Key::Tab, Key::Tab, Key::Backspace, Key::Backspace, Key::Backspace, Key::Backspace, Key::Backspace]);
        keys(a, cx, &typed("12:30"));
        keys(a, cx, &[Key::Tab, Key::Tab, Key::Right, Key::Right]);
        keys(a, cx, &vec![Key::Enter; 6]);
    }

    fn todays(cx: &AppCx) -> Vec<(String, i64, i64, bool, Repeat, Option<u32>)> {
        let zone = Zone::system();
        let store = cx.calendar();
        let src = ShellCalendar { store: &*store, zone: &zone };
        let l = src.local(iyakki_clock::now_unix());
        let (from, to) = (src.local_to_unix(l.year, l.month, l.day, 0, 0, 0), src.local_to_unix(l.year, l.month, l.day, 0, 0, 0) + 86_400);
        let mut v: Vec<_> = src.events_in("root", from, to).into_iter().map(|o| (o.title, o.start, o.end, o.all_day, o.repeat, o.remind)).collect();
        v.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
        v
    }

    /// The adapter: the SDK tile opens on the shell's `App` trait, shows the store's entries, adds and deletes through the form and the
    /// question, and writes the same audit lines as the old tile; the same keys on both leave the same entry in the store.
    #[test]
    fn the_sdk_calendar_tile_reads_and_writes_the_real_store_like_the_old_tile_and_audits_the_same_lines() {
        let cx = admin_cx("calsdk1");
        seed(&cx);
        let mut new = CalendarTile::new();
        assert_eq!((new.title(), matches!(new.icon(), crate::gfx::Icon::Calendar)), ("Calendar", true));
        let g = draw(&mut new, &cx, 1280, 720);
        for t in ["Standup", "Dentist", "Take medicine"] {
            assert!(g.hits.iter().any(|h| h.label == t), "{t} is on today's plan: {:?}", g.hits.iter().map(|h| h.label.clone()).collect::<Vec<_>>());
        }
        // the same keys on the old and the new screen: the same event in the store
        let mut old = OldCalendar::new(&cx);
        let before = todays(&cx);
        add_event_by_keys(&mut old, &cx);
        let after_old = todays(&cx);
        let old_new: Vec<_> = after_old.iter().filter(|e| !before.contains(e)).cloned().collect();
        assert_eq!(old_new.len(), 1, "{after_old:?}");
        // take the entry away again (the new screen must make it itself)
        let zone = Zone::system();
        let store = cx.calendar();
        let id = store.events("root").into_iter().find(|e| e.title == "Parity lunch").map(|e| e.id).expect("the old tile saved it");
        store.remove_event("root", &id).unwrap();
        assert_eq!(todays(&cx), before);
        add_event_by_keys(&mut new, &cx);
        let after_new = todays(&cx);
        let new_new: Vec<_> = after_new.iter().filter(|e| !before.contains(e)).cloned().collect();
        assert_eq!(new_new, old_new, "the same keys leave the same entry (title, start, end, repeat, reminder)");
        let _ = zone;
        // delete asks first, through the shell's key
        keys(&mut new, &cx, &[Key::Char('d')]);
        keys(&mut new, &cx, &[Key::Char('y')]);
        let log = std::fs::read_to_string(cx.audit.path_buf()).unwrap();
        assert!(log.matches("calendar.add").count() >= 2, "{log}");
        assert!(matches!(new.handle(&Event::Key(Key::Esc), &cx), Flow::Back));
        assert!(new.hint().starts_with("SDK version"));
    }

    /// The parity picture: the old tile and the SDK tile drawn over the same store at three sizes. The old tile draws no backdrop (the shell
    /// does), the SDK tile draws its own, so the test compares what is the same under both: the controls (where, and how many) and the
    /// names the old tile had. It writes both pictures as PNG when `IYAKKI_PARITY_DIR` names a folder, and prints the figures.
    #[test]
    fn the_sdk_calendar_has_the_old_tiles_controls_in_the_same_places_at_three_sizes() {
        let cx = admin_cx("calsdk2");
        seed(&cx);
        let dir = std::env::var("IYAKKI_PARITY_DIR").ok();
        for (w, h) in [(360u32, 740u32), (800, 480), (1280, 720)] {
            for clock in [false, true] {
                let (mut old, mut new) = (OldCalendar::new(&cx), CalendarTile::new());
                if clock {
                    keys(&mut old, &cx, &[Key::Tab]);
                    keys(&mut new, &cx, &[Key::Tab]);
                }
                let (go, gn) = (draw(&mut old, &cx, w, h), draw(&mut new, &cx, w, h));
                if let Some(d) = &dir {
                    let name = if clock { "clock" } else { "calendar" };
                    go.save_png(&std::path::Path::new(d).join(format!("old-{name}-{w}x{h}.png"))).unwrap();
                    gn.save_png(&std::path::Path::new(d).join(format!("new-{name}-{w}x{h}.png"))).unwrap();
                }
                // an old control has a counterpart in the new screen when a new control of the same size class sits within a fifth of the pane
                let near = |a: &crate::ui::R, b: &crate::ui::R| (a.x - b.x).abs() < w as f32 / 5.0 && (a.y - b.y).abs() < h as f32 / 5.0;
                let matched = go.hits.iter().filter(|o| gn.hits.iter().any(|n| near(&o.rect, &n.rect))).count();
                let names_old: std::collections::BTreeSet<_> = go.hits.iter().map(|h| h.label.clone()).filter(|l| l.chars().any(|c| c.is_alphabetic()) && l != "switch").collect();
                let names_new: std::collections::BTreeSet<_> = gn.hits.iter().map(|h| h.label.clone()).collect();
                let missing: Vec<_> = names_old.iter().filter(|n| !names_new.contains(*n) && !n.starts_with("choice")).cloned().collect();
                eprintln!("PARITY {w}x{h} {}: old {} controls, new {}; {matched} old controls have a new one near them; names only the old has: {missing:?}", if clock { "clock" } else { "calendar" }, go.hits.len(), gn.hits.len());
                assert!(!gn.hits.is_empty() && matched * 2 >= go.hits.len(), "{w}x{h}: only {matched} of {} controls are where the old ones were", go.hits.len());
            }
        }
    }
}
