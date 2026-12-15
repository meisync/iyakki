//! Tests of the Calendar app: the behaviour tests of the old tile ported onto `Host` and a port, the port's own rules, the rules every SDK
//! app follows (names, bounds, targets, no machine access), and the golden display lists at three sizes.

use super::port::{MemCalendar, SharedCalendar};
use super::*;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::Phase;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

/// 2026-11-26 10:15:30 UTC, a Thursday.
fn now() -> i64 {
    days_from_civil(2026, 11, 26) * 86_400 + 10 * 3600 + 15 * 60 + 30
}

fn host(w: u32, h: u32) -> (Host<CalendarApp>, SharedCalendar) {
    let cal = SharedCalendar::at(now());
    (host_over(cal.clone(), w, h), cal)
}

fn host_over(cal: SharedCalendar, w: u32, h: u32) -> Host<CalendarApp> {
    Host::new(CalendarApp::new(Box::new(cal)), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn key(h: &mut Host<CalendarApp>, k: UiKey) -> Flow {
    h.event(&UiEvent::Key(k))
}

fn ch(h: &mut Host<CalendarApp>, c: char) {
    key(h, UiKey::Char(c));
}

fn type_into(h: &mut Host<CalendarApp>, text: &str) {
    for c in text.chars() {
        ch(h, c);
    }
}

fn act(h: &mut Host<CalendarApp>, a: u32) {
    h.event(&UiEvent::Action(a));
}

fn size(h: &mut Host<CalendarApp>, w: u32, hh: u32) -> DisplayList {
    h.resize(w as f32, hh as f32);
    h.record()
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()))
}

fn tap(h: &mut Host<CalendarApp>, name: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn at(cal: &SharedCalendar, d: i64, hh: u32, mm: u32) -> i64 {
    cal.local_to_unix(2026, 11, 26, hh, mm, 0) + d * 86_400
}

/// The data of the picture the old tile test draws, on the fixed day.
fn seed(cal: &SharedCalendar) {
    let mut c = cal.mem();
    let t = |d: i64, hh: u32, mm: u32| c.local_to_unix(2026, 11, 26, hh, mm, 0) + d * 86_400;
    let (a, b, d, e, f) = (t(0, 9, 30), t(0, 16, 0), t(2, 11, 0), t(5, 0, 0), t(3, 14, 0));
    c.put_event("Standup", a, 15, false, Repeat::Daily, "", "user", Some(5));
    c.put_event("Dentist", b, 45, false, Repeat::None, "bring the form", "assistant", Some(30));
    c.put_event("Plan the release", d, 90, false, Repeat::None, "", "assistant", None);
    c.put_event("Mum's birthday", e, 0, true, Repeat::Yearly, "", "user", None);
    c.put_event("Review", f, 60, false, Repeat::Weekly, "", "user", Some(10));
    c.put_alarm("Wake up", 6, 30, 0b0111110, "user");
    c.put_alarm("Take medicine", 20, 0, 0x7f, "assistant");
}

// ---- the old tile's behaviour tests, ported -----------------------------------------------------------------------------------------

#[test]
fn moving_around_the_month_selects_days_and_changes_months_correctly() {
    let (mut h, _cal) = host(1280, 720);
    h.app.go_to(2026, 1, 31);
    act(&mut h, A_NEXT_MONTH);
    assert_eq!(h.app.selected_date(), (2026, 2, 28), "31 January + a month is the end of February");
    act(&mut h, A_PREV_MONTH);
    act(&mut h, A_PREV_MONTH);
    assert_eq!(h.app.selected_date(), (2025, 12, 28));
    key(&mut h, UiKey::Right);
    key(&mut h, UiKey::Down);
    assert_eq!(h.app.selected_date(), (2026, 1, 5));
    key(&mut h, UiKey::Left);
    key(&mut h, UiKey::Up);
    assert_eq!(h.app.selected_date(), (2025, 12, 28));
    // clicking a day on the grid selects it (the grid starts on the Monday on or before the 1st)
    h.app.go_to(2026, 10, 15);
    act(&mut h, A_DAY);
    assert_eq!(h.app.selected_date(), (2026, 9, 28), "1 October 2026 is a Thursday, so the grid starts on Monday 28 September");
    h.app.go_to(2026, 10, 15);
    act(&mut h, A_DAY + 13);
    assert_eq!(h.app.selected_date(), (2026, 10, 11));
    ch(&mut h, 't');
    assert_eq!(h.app.selected_date(), (2026, 11, 26), "T goes to today of the port's clock");
    // every window size draws
    for (w, hh) in [(1280u32, 720u32), (700, 500), (400, 400), (1920, 1080)] {
        size(&mut h, w, hh);
    }
}

#[test]
fn a_tap_on_a_day_and_on_the_month_buttons_does_what_the_keys_do() {
    let (mut h, _cal) = host(1280, 720);
    h.record();
    tap(&mut h, "1 December");
    assert_eq!(h.app.selected_date(), (2026, 12, 1));
    tap(&mut h, "‹");
    assert_eq!(h.app.selected_date(), (2026, 11, 1));
    tap(&mut h, "›");
    tap(&mut h, "Today");
    assert_eq!(h.app.selected_date(), (2026, 11, 26));
}


// F-SDK-2494: the pointer over a day of the month lights that day, as the older tile did. Why: the SDK app had no hover on a day (the
// host sends moves only to an app that says `wants_hover`). To remove: delete this test, `wants_hover` and the hover fill in `draw_calendar`.
#[test]
fn the_pointer_over_a_day_lights_that_day_and_leaving_puts_it_back() {
    let (mut h, _cal) = host(1280, 720);
    assert!(h.wants_hover(), "the app asks the host for pointer moves");
    let before = h.record();
    let (x, y) = center_of(&before, "1 December");
    h.mouse(x, y, Phase::Move, 10);
    let over = h.record();
    assert_ne!(before, over, "the day under the pointer is drawn differently");
    // the day that is selected keeps its own fill: the pointer over it changes nothing but the outline it already has
    let (sx, sy) = center_of(&before, "26 November");
    h.mouse(sx, sy, Phase::Move, 20);
    let on_selected = h.record();
    assert_eq!(before, on_selected, "the selected day is not lit a second time");
    h.mouse(1.0, 1.0, Phase::Move, 30);
    assert_eq!(h.record(), before, "with the pointer away the month is as it was");
}
// F-SDK-2494, test-phase 2026-12-04 (lane test-sdk3): the hover has no trail from one day to the next, shows at the phone size too, and the
// pointer over the month while a form is open lights nothing behind it. To remove: delete these tests with the hover fill.
#[test]
fn the_hover_follows_the_pointer_from_day_to_day_with_no_trail_at_every_size() {
    for (w, hh) in [(360, 740), (800, 480), (1280, 720)] {
        let (mut h, _cal) = host(w, hh);
        let away = h.record();
        let (ax, ay) = center_of(&away, "1 December");
        let (bx, by) = center_of(&away, "2 December");
        // straight onto the second day
        h.mouse(bx, by, Phase::Move, 10);
        let direct = h.record();
        assert_ne!(away, direct, "{w}x{hh}: the day under the pointer is lit");
        // via the first day: the frame at the second day is the same, the first day is let go
        h.mouse(1.0, 1.0, Phase::Move, 20);
        h.mouse(ax, ay, Phase::Move, 30);
        let first = h.record();
        assert_ne!(first, direct, "{w}x{hh}: another day is lit");
        h.mouse(bx, by, Phase::Move, 40);
        assert_eq!(h.record(), direct, "{w}x{hh}: moving from one day to the next leaves no trail on the first");
    }
}

#[test]
fn with_a_form_open_the_pointer_over_the_months_days_lights_nothing_and_the_month_is_back_after_it_closes() {
    let (mut h, _cal) = host(1280, 720);
    let month = h.record();
    let (x, y) = center_of(&month, "1 December");
    ch(&mut h, 'n');
    assert_eq!(h.app.mode_name(), "event");
    let form = h.record();
    h.mouse(x, y, Phase::Move, 10);
    assert_eq!(h.record(), form, "the form is drawn the same whether the pointer is over where a day was");
    key(&mut h, UiKey::Esc);
    assert_eq!(h.app.mode_name(), "browse");
    h.mouse(1.0, 1.0, Phase::Move, 20);
    assert_eq!(h.record(), month, "closing the form puts the plain month back");
}

#[test]
fn an_event_is_added_with_the_form_shows_in_the_plan_repeats_and_is_deleted_after_asking() {
    let (mut h, cal) = host(1280, 720);
    h.app.go_to(2030, 6, 3);
    ch(&mut h, 'n');
    assert_eq!(h.app.mode_name(), "event");
    assert!(h.app.wants_keyboard(), "a text field has the focus: the keyboard shows");
    h.record();
    type_into(&mut h, "Team lunch");
    // tab through: date (kept), start (09:00 -> 12:30), minutes, repeat weekly, remind, notes
    key(&mut h, UiKey::Tab);
    key(&mut h, UiKey::Tab);
    for _ in 0..5 {
        key(&mut h, UiKey::Backspace);
    }
    type_into(&mut h, "12:30");
    key(&mut h, UiKey::Tab);
    key(&mut h, UiKey::Tab);
    key(&mut h, UiKey::Right);
    key(&mut h, UiKey::Right);
    key(&mut h, UiKey::Enter);
    // Enter on the last field submits
    for _ in 0..4 {
        if h.app.mode_name() != "browse" {
            key(&mut h, UiKey::Enter);
        }
    }
    assert_eq!(h.app.mode_name(), "browse", "{:?}", h.app.status_text());
    let ev = cal.mem().events.clone();
    assert_eq!(ev.len(), 1, "{:?}", h.app.status_text());
    assert_eq!((ev[0].title.as_str(), ev[0].by.as_str(), ev[0].remind), ("Team lunch", "user", Some(10)));
    assert_eq!(ev[0].repeat, Repeat::Weekly);
    let l = cal.local(ev[0].start);
    assert_eq!((l.year, l.month, l.day, l.hour, l.minute), (2030, 6, 3, 12, 30));
    // it shows on its day and a week later, not the day after
    assert_eq!(h.app.items(days_from_civil(2030, 6, 3)).len(), 1);
    assert_eq!(h.app.items(days_from_civil(2030, 6, 10)).len(), 1);
    assert!(h.app.items(days_from_civil(2030, 6, 4)).is_empty());
    let it = &h.app.items(days_from_civil(2030, 6, 3))[0];
    assert!(it.sub.contains("repeats weekly") && it.sub.contains("reminder 10 min before"), "{it:?}");
    size(&mut h, 1280, 720);
    // delete asks first
    h.app.go_to(2030, 6, 3);
    ch(&mut h, 'd');
    assert_eq!(h.app.mode_name(), "confirm");
    size(&mut h, 1280, 720);
    ch(&mut h, 'x');
    assert_eq!(cal.mem().events.len(), 1, "anything but y keeps it");
    ch(&mut h, 'd');
    ch(&mut h, 'y');
    assert!(cal.mem().events.is_empty());
    let log = cal.mem().log.join("\n");
    assert!(log.contains("calendar.add Team lunch") && log.contains("calendar.delete Team lunch"), "{log}");
    // a bad date stays in the form with the reason
    ch(&mut h, 'n');
    type_into(&mut h, "x");
    key(&mut h, UiKey::Tab);
    for _ in 0..10 {
        key(&mut h, UiKey::Backspace);
    }
    type_into(&mut h, "2030-02-31");
    for _ in 0..8 {
        if h.app.mode_name() == "event" {
            key(&mut h, UiKey::Enter);
        }
    }
    assert_eq!(h.app.mode_name(), "event", "the form should still be open");
    assert!(h.app.form_error().unwrap_or("").contains("is not a date"), "{:?}", h.app.form_error());
}

#[test]
fn the_calendar_can_show_or_hide_the_alarm_schedule_and_alarms_are_set_switched_and_deleted_on_the_clock_tab() {
    let (mut h, cal) = host(1280, 720);
    cal.mem().put_alarm("Stand up", 10, 0, 0x7f, "assistant");
    let today = days_from_civil(2026, 11, 26);
    // a daily alarm shows on every day's plan while alarms are shown
    let day = h.app.items(today + 3);
    assert_eq!(day.len(), 1);
    assert!(day[0].alarm && day[0].title == "Stand up" && day[0].when == "10:00");
    let l = size(&mut h, 1280, 720);
    assert!(l.a11y().iter().any(|n| n.name == "Stand up"));
    ch(&mut h, 'a');
    assert!(!h.app.alarms_shown());
    assert!(h.app.items(today + 3).is_empty(), "hidden alarms leave the calendar");
    size(&mut h, 1280, 720);
    act(&mut h, A_TOGGLE_ALARMS);
    assert!(h.app.alarms_shown());
    // the clock tab
    key(&mut h, UiKey::Tab);
    assert_eq!(h.app.tab(), Tab::Clock);
    let l = size(&mut h, 1280, 720);
    assert!(l.a11y().iter().any(|n| n.name.ends_with("alarm switch")), "each alarm has a switch");
    act(&mut h, A_SWITCH);
    assert!(!cal.alarms()[0].enabled, "the switch turned it off");
    assert!(h.app.items(today + 3)[0].off);
    ch(&mut h, ' ');
    assert!(cal.alarms()[0].enabled);
    // a new alarm from the form: 06:45 on weekdays
    ch(&mut h, 'n');
    assert_eq!(h.app.mode_name(), "alarm");
    for _ in 0..5 {
        key(&mut h, UiKey::Backspace);
    }
    type_into(&mut h, "6:45");
    key(&mut h, UiKey::Tab);
    type_into(&mut h, "Work");
    key(&mut h, UiKey::Tab);
    key(&mut h, UiKey::Right);
    key(&mut h, UiKey::Right);
    for _ in 0..4 {
        if h.app.mode_name() != "browse" {
            key(&mut h, UiKey::Enter);
        }
    }
    let all = cal.alarms();
    let work = all.iter().find(|x| x.label == "Work").expect("the alarm was created");
    assert_eq!((work.hour, work.minute, work.days, work.by.as_str()), (6, 45, 0b0111110, "user"));
    size(&mut h, 1280, 720);
    // delete the chosen one after asking
    act(&mut h, A_ALARM_ROW);
    ch(&mut h, 'd');
    assert_eq!(h.app.mode_name(), "confirm");
    ch(&mut h, 'y');
    assert_eq!(cal.alarms().len(), 1);
    for (w, hh) in [(1280u32, 720u32), (700, 500), (400, 400)] {
        size(&mut h, w, hh);
    }
    let log = cal.mem().log.join("\n");
    assert!(log.contains("alarm.add Work") && log.contains("alarm.delete Stand up"), "{log}");
}

// ---- what the SDK version adds or changes: buttons for the keys that have none -------------------------------------------------------------

#[test]
fn the_form_and_the_question_have_buttons_so_a_touch_screen_needs_no_key() {
    let (mut h, cal) = host(360, 740);
    h.record();
    tap(&mut h, "+ Event (n)");
    assert_eq!(h.app.mode_name(), "event");
    h.record();
    tap(&mut h, "Title");
    type_into(&mut h, "Call");
    h.event(&UiEvent::Text(" Ana".into()));
    tap(&mut h, "Save");
    assert_eq!(h.app.mode_name(), "browse");
    assert_eq!(cal.mem().events[0].title, "Call Ana");
    h.record();
    tap(&mut h, "+ Event (n)");
    tap(&mut h, "Cancel");
    assert_eq!(h.app.mode_name(), "browse");
    // a choice field steps with its two halves
    tap(&mut h, "+ Event (n)");
    h.record();
    tap(&mut h, "Next Repeat");
    key(&mut h, UiKey::Esc);
    assert_eq!(h.app.mode_name(), "browse", "Esc closes the form and does not leave the app");
    // the question
    ch(&mut h, 'd');
    assert_eq!(h.app.mode_name(), "confirm");
    h.record();
    tap(&mut h, "Cancel");
    assert_eq!(cal.mem().events.len(), 1);
    ch(&mut h, 'd');
    tap(&mut h, "Delete");
    assert!(cal.mem().events.is_empty());
}

#[test]
fn esc_leaves_only_from_the_calendar_and_the_clock_and_a_form_takes_text_with_a_caret() {
    let (mut h, _cal) = host(800, 480);
    ch(&mut h, 'n');
    assert_eq!(key(&mut h, UiKey::Esc), Flow::Stay);
    ch(&mut h, 'n');
    type_into(&mut h, "abcd");
    key(&mut h, UiKey::Left);
    key(&mut h, UiKey::Left);
    ch(&mut h, 'X');
    key(&mut h, UiKey::Delete);
    key(&mut h, UiKey::Backspace);
    assert_eq!(h.app.form_value(0).as_deref(), Some("abd"), "the caret edits in the middle");
    key(&mut h, UiKey::Esc);
    assert_eq!(key(&mut h, UiKey::Esc), Flow::Back);
}

// ---- the port: what it shows, what it refuses --------------------------------------------------------------------------------------

#[test]
fn the_fake_port_repeats_daily_weekly_monthly_and_yearly_and_marks_the_assistants_entries() {
    let (mut h, cal) = host(1280, 720);
    seed(&cal);
    let today = days_from_civil(2026, 11, 26);
    assert_eq!(h.app.items(today).len(), 4, "two events and the two alarms of today");
    let titles: Vec<String> = h.app.items(today).iter().map(|i| i.title.clone()).collect();
    assert_eq!(titles, ["Wake up", "Standup", "Dentist", "Take medicine"], "soonest first");
    // yearly: the birthday comes back a year later, monthly keeps the day of the month
    let rent = at(&cal, 1, 8, 0);
    cal.mem().put_event("Rent", rent, 0, false, Repeat::Monthly, "", "user", None);
    assert_eq!(h.app.items(days_from_civil(2027, 1, 27)).iter().filter(|i| i.title == "Rent").count(), 1);
    assert_eq!(h.app.items(days_from_civil(2027, 1, 28)).iter().filter(|i| i.title == "Rent").count(), 0);
    assert_eq!(h.app.items(days_from_civil(2027, 12, 1)).iter().filter(|i| i.title == "Mum's birthday").count(), 1);
    let l = size(&mut h, 1280, 720);
    assert!(l.texts().iter().any(|t| t.contains("planned by the assistant")), "the assistant's entry is marked");
    key(&mut h, UiKey::Tab);
    let l = size(&mut h, 1280, 720);
    assert!(l.texts().iter().any(|t| t.contains("set by the assistant")));
    assert!(l.texts().iter().any(|t| t.starts_with("Next: ")), "the next alarm is told: {:?}", l.texts());
    assert!(l.texts().contains(&"10:15:30") && l.texts().iter().any(|t| t.contains("Thursday, 26 November 2026")) && l.texts().iter().any(|t| t.contains("UTC (UTC+00:00)")));
}

#[test]
fn a_port_that_says_no_is_told_to_the_person_and_nothing_is_lost() {
    let (mut h, cal) = host(1280, 720);
    seed(&cal);
    cal.mem().refuse = Some("The calendar is locked.".into());
    ch(&mut h, 'n');
    type_into(&mut h, "Lunch");
    for _ in 0..8 {
        if h.app.mode_name() == "event" {
            key(&mut h, UiKey::Enter);
        }
    }
    assert_eq!(h.app.mode_name(), "event", "the form stays open with what was typed");
    assert_eq!(h.app.form_error(), Some("The calendar is locked."));
    let l = size(&mut h, 1280, 720);
    assert!(l.texts().contains(&"The calendar is locked."));
    key(&mut h, UiKey::Esc);
    // a delete that is refused says so, in the status line
    ch(&mut h, 'd');
    ch(&mut h, 'y');
    assert_eq!(h.app.status_text(), Some("The calendar is locked."));
    assert_eq!(cal.mem().events.len(), 5);
    // an alarm that cannot be switched says so
    key(&mut h, UiKey::Tab);
    act(&mut h, A_SWITCH);
    assert_eq!(h.app.status_text(), Some("The calendar is locked."));
    assert!(cal.mem().log.is_empty(), "nothing was logged for what did not happen");
}

#[test]
fn an_empty_title_is_refused_by_the_port_with_a_sentence() {
    let (mut h, cal) = host(800, 480);
    ch(&mut h, 'n');
    for _ in 0..8 {
        if h.app.mode_name() == "event" {
            key(&mut h, UiKey::Enter);
        }
    }
    assert_eq!(h.app.form_error(), Some("An event needs a title"));
    assert!(cal.mem().events.is_empty());
}

#[test]
fn the_clock_tab_without_alarms_says_how_to_set_one() {
    let (mut h, _cal) = host(1280, 720);
    key(&mut h, UiKey::Tab);
    let l = size(&mut h, 1280, 720);
    assert!(l.texts().contains(&"No alarm is set."));
    assert!(l.texts().iter().any(|t| t.starts_with("Press N to set one")));
    h.app.tab = Tab::Calendar;
    let l = size(&mut h, 1280, 720);
    assert!(l.texts().contains(&"Nothing planned"));
}

// ---- the rules every SDK app follows -----------------------------------------------------------------------------------------------

mod more;

const SIZES: [(u32, u32); 3] = [(360, 740), (800, 480), (1280, 720)];

fn screens(cal: &SharedCalendar) -> Vec<(String, Host<CalendarApp>)> {
    let mut out = vec![];
    for (name, keys) in [("calendar", ""), ("clock", "\t"), ("event form", "n"), ("alarm form", "\tn"), ("confirm", "d")] {
        let mut x = host_over(cal.clone(), 360, 740);
        for c in keys.chars() {
            key(&mut x, if c == '\t' { UiKey::Tab } else { UiKey::Char(c) });
        }
        out.push((name.to_string(), x));
    }
    out
}

#[test]
fn every_screen_names_every_control_and_keeps_it_inside_the_pane_at_three_sizes() {
    let (_h, cal) = host(1280, 720);
    seed(&cal);
    for (name, mut s) in screens(&cal) {
        for (w, hh) in SIZES {
            let l = size(&mut s, w, hh);
            assert!(!l.a11y().is_empty(), "{name} {w}x{hh} has controls");
            // a field of a long form scrolled out of the window of its dialog is not in view; the ones in view are checked
            for (rect, hit) in l.unclipped_hits() {
                assert!(!hit.name.trim().is_empty(), "{name} {w}x{hh}: a control without a name at {rect:?}");
                let inside = rect.x >= -0.5 && rect.y >= -0.5 && rect.x + rect.w <= w as f32 + 0.5 && rect.y + rect.h <= hh as f32 + 0.5;
                assert!(inside, "{name} {w}x{hh}: {:?} leaves the pane: {rect:?}", hit.name);
            }
        }
    }
}

#[test]
fn on_touch_every_control_is_at_least_a_finger_high_and_text_three_times_larger_still_draws() {
    let (_h, cal) = host(1280, 720);
    seed(&cal);
    for (name, mut s) in screens(&cal) {
        s.touch = true;
        for (w, hh) in SIZES {
            let l = size(&mut s, w, hh);
            for n in l.a11y() {
                if n.name == "Dialog backdrop" {
                    continue;
                }
                assert!(n.rect.h >= 43.9, "{name} {w}x{hh}: {} is {} high", n.name, n.rect.h);
            }
        }
        s.touch = false;
        s.text_scale = 3.0;
        for (w, hh) in SIZES {
            let l = size(&mut s, w, hh);
            assert!(!l.a11y().is_empty(), "{name} at 3x {w}x{hh}");
        }
    }
}

#[test]
fn the_compact_and_the_expanded_layouts_differ_and_the_plan_goes_away_when_there_is_no_room() {
    let (mut h, cal) = host(1280, 720);
    seed(&cal);
    let wide = size(&mut h, 1280, 720);
    let narrow = size(&mut h, 360, 740);
    assert!(wide.texts().contains(&"Thursday 26 November"), "the plan has a heading when there is room: {:?}", wide.texts());
    assert!(!narrow.texts().contains(&"Thursday 26 November"), "the month takes the whole width when the plan has no room");
    assert_ne!(wide.to_text(), narrow.to_text());
}

#[test]
fn the_app_has_no_styling_numbers_of_its_own() {
    let bad = iyakki_ui_sdk::lint::style_literals(include_str!("lib.rs"));
    assert!(bad.is_empty(), "use m.gap, m.size, m.radius, m.line or a named proportion:\n{}", bad.join("\n"));
}

#[test]
fn the_app_reads_no_clock_no_file_no_socket_and_names_no_toolkit_colour() {
    for (file, src) in [("lib.rs", include_str!("lib.rs")), ("port.rs", include_str!("port.rs"))] {
        let body = src.split("#[cfg(test)]").next().unwrap_or(src);
        for bad in ["std::fs", "std::net", "std::process", "SystemTime", "Instant::now", "iyakki_uikit", "iyakki_agent", "rgb("] {
            let hits: Vec<&str> = body.lines().filter(|l| !l.trim_start().starts_with("//") && l.contains(bad) && !l.contains("self.port.now_unix()") && !l.contains("fn now_unix")).collect();
            assert!(hits.is_empty(), "{file} names {bad}: {hits:?}");
        }
    }
}

#[test]
fn the_manifest_names_the_sdk_and_the_calendar_model_and_nothing_else() {
    let m = include_str!("../Cargo.toml");
    let deps: Vec<&str> = m.split("[dev-dependencies]").next().unwrap_or("").lines().filter(|l| l.trim_start().starts_with("iyakki-")).map(|l| l.split(['=', ' ']).next().unwrap_or("")).collect();
    assert_eq!(deps, vec!["iyakki-ui-sdk", "iyakki-tile-api", "iyakki-sdk-tile"]);
}

#[test]
fn the_app_is_the_calendar_of_the_dock_and_says_so() {
    let (h, _cal) = host(800, 480);
    assert_eq!((h.app.id(), h.app.title().as_str()), ("calendar", "Calendar"));
}

// ---- golden display lists at three sizes -------------------------------------------------------------------------------------------

fn golden(name: &str, text: &str) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(name);
    match std::fs::read_to_string(&path) {
        Ok(old) if std::env::var("IYAKKI_BLESS").is_err() => assert_eq!(old, text, "{name} changed: read the difference, then IYAKKI_BLESS=1 to keep it"),
        _ => {
            std::fs::write(&path, text).expect("the golden file is written");
            eprintln!("golden written: {name}");
        }
    }
}

#[test]
fn golden_pictures_of_the_calendar_and_the_clock_at_three_sizes() {
    for (w, hh) in SIZES {
        let (mut h, cal) = host(w, hh);
        seed(&cal);
        golden(&format!("calendar-{w}x{hh}.txt"), &h.record().to_text());
        key(&mut h, UiKey::Tab);
        golden(&format!("clock-{w}x{hh}.txt"), &h.record().to_text());
        ch(&mut h, 'n');
        golden(&format!("alarm-form-{w}x{hh}.txt"), &h.record().to_text());
        key(&mut h, UiKey::Esc);
        key(&mut h, UiKey::Tab);
        ch(&mut h, 'n');
        golden(&format!("event-form-{w}x{hh}.txt"), &h.record().to_text());
    }
}

#[test]
fn a_recorded_frame_replays_to_the_same_text_and_the_display_list_reads_back() {
    let (mut h, cal) = host(800, 480);
    seed(&cal);
    let l = h.record();
    assert_eq!(DisplayList::parse(&l.to_text()).map(|p| p.to_text()), Ok(l.to_text()));
}

#[test]
fn a_shared_calendar_port_is_the_same_calendar_for_the_test_and_the_app() {
    let c = SharedCalendar::at(now());
    let mut p = c.clone();
    let m = MemCalendar::at(5);
    assert_eq!(m.now_unix(), 5);
    p.add_alarm("A", 7, 0, 0).unwrap();
    assert_eq!(c.alarms().len(), 1);
}

// ---- F-SDK-870: the shared scroll harness over the day's plan and the alarms

#[test]
fn the_days_plan_and_the_alarms_scroll_by_wheel_trackpad_and_keys() {
    use iyakki_ui_sdk::scrolltest::{area_of_prefix, check, Probe};
    let (mut h, cal) = host(800, 300);
    {
        let mut c = cal.mem();
        let start = c.local_to_unix(2026, 11, 26, 6, 0, 0);
        for i in 0..30 {
            c.put_event(&format!("Plan {i:02}"), start + i * 600, 10, false, Repeat::None, "", "user", None);
            c.put_alarm(&format!("Alarm {i:02}"), 6, i as u8, 0, "user");
        }
    }
    let l = h.record();
    let rows = area_of_prefix(&l, "Plan ").expect("the day has a plan");
    // the plan's rows are the box of "Plan " controls only: the alarms of the day sort first, so one plan row shows and the box is one row
    // tall, and a finger's drag over it is less than a row. The probe covers the whole plan column below its top instead.
    let l = h.record();
    let column = iyakki_ui_sdk::geom::Rect::new(0.0, rows.y, l.width, l.height - rows.y);
    let s = check(&mut h, &Probe::new("the day's plan", column)).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
    act(&mut h, A_TAB_CLOCK);
    let l = h.record();
    let rows = area_of_prefix(&l, "Alarm ").expect("the alarms are listed");
    let s = check(&mut h, &Probe::new("the alarms", rows).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

// ---- F-SDK-740 (lane LD): a finger drags the day's plan and the alarms, and the last row can be reached

#[test]
fn a_finger_drag_scrolls_the_days_plan_and_the_last_row_can_be_reached() {
    use iyakki_ui_sdk::scrolltest::{area_of_prefix, check, finger_to_end, Probe, Touch};
    let (mut h, cal) = host(800, 300);
    {
        let mut c = cal.mem();
        let start = c.local_to_unix(2026, 11, 26, 6, 0, 0);
        for i in 0..30 {
            c.put_event(&format!("Plan {i:02}"), start + i * 600, 10, false, Repeat::None, "", "user", None);
        }
    }
    let l = h.record();
    let rows = area_of_prefix(&l, "Plan ").expect("the day has a plan");
    let s = check(&mut h, &Probe::new("the day's plan", rows)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(s.touch, Touch::Dragged, "the calendar takes the finger's drags");
    let l = h.record();
    let rows = area_of_prefix(&l, "Plan ").expect("the day has a plan");
    let n = finger_to_end(&mut h, &Probe::new("the day's plan", rows), "Plan 29").unwrap_or_else(|e| panic!("{e}"));
    assert!(n > 1, "the finger moved the plan {n} times");
}

// ---- the older tile's keys (F-SDK-223): Page Up, Page Down, Ctrl+S and Shift+Tab

#[test]
fn page_up_and_page_down_change_the_month_and_the_app_asks_for_the_keys_it_was_not_given_before() {
    use iyakki_ui_sdk::event::Mods;
    let (mut h, _cal) = host(800, 480);
    assert!(h.wants_all_keys());
    assert_eq!(h.app.selected_date().1, 11);
    h.key(UiKey::PageDown, Mods::NONE);
    assert_eq!(h.app.selected_date(), (2026, 12, 26));
    h.key(UiKey::PageUp, Mods::NONE);
    h.key(UiKey::PageUp, Mods::NONE);
    assert_eq!(h.app.selected_date(), (2026, 10, 26));
    // a key the app does not use changes nothing
    h.key(UiKey::Home, Mods::NONE);
    h.key(UiKey::F(5), Mods::NONE);
    assert_eq!(h.app.selected_date(), (2026, 10, 26));
}

#[test]
fn ctrl_s_saves_a_form_and_shift_tab_goes_back_a_field() {
    use iyakki_ui_sdk::event::Mods;
    let (mut h, cal) = host(800, 480);
    ch(&mut h, 'n');
    type_into(&mut h, "Call");
    h.key(UiKey::Tab, Mods::NONE);
    h.key(UiKey::Tab, Mods::SHIFT);
    type_into(&mut h, " Ana");
    h.key(UiKey::Char('s'), Mods::CTRL);
    assert_eq!(h.app.mode_name(), "browse");
    assert_eq!(cal.mem().events[0].title, "Call Ana", "Shift+Tab came back to the title field");
    // Ctrl+S outside a form does nothing
    h.key(UiKey::Char('s'), Mods::CTRL);
    assert_eq!(h.app.mode_name(), "browse");
}

// ---- the chat tools of the screen (F-SDK-2490)

fn tool(h: &mut Host<CalendarApp>, name: &str, args: &str) -> Result<String, String> {
    h.app.run_tool(name, args)
}

#[test]
fn every_calendar_tool_that_changes_the_screen_asks_and_the_read_does_not() {
    let specs = tool_specs();
    assert_eq!(specs.len(), 3);
    for t in &specs {
        assert_eq!(t.ask, t.name != "calendar_day", "{}", t.name);
    }
}

#[test]
fn the_day_tool_says_what_the_screen_shows_for_a_day_with_the_alarms_when_they_are_shown() {
    let (mut h, cal) = host(1280, 720);
    seed(&cal);
    let today = tool(&mut h, "calendar_day", "{}").unwrap();
    assert!(today.starts_with("2026-11-26:") && today.contains("Standup") && today.contains("Dentist (made by the assistant)") && today.contains("alarm Take medicine"), "{today}");
    assert!(tool(&mut h, "calendar_day", "{\"date\":\"2026-12-31\"}").unwrap().contains("Standup"), "the daily event repeats");
    tool(&mut h, "calendar_view_set", "{\"alarms\":false}").unwrap();
    assert_eq!(tool(&mut h, "calendar_day", "{\"date\":\"2025-01-01\"}").unwrap(), "2025-01-01: nothing planned.", "before the first of them, and alarms hidden");
    assert!(!tool(&mut h, "calendar_day", "{}").unwrap().contains("alarm "), "a hidden alarm is not listed, as on the screen");
    for bad in ["2026-02-30", "2026-13-01", "26-1-1", "tomorrow", "2026-11"] {
        assert_eq!(tool(&mut h, "calendar_day", &format!("{{\"date\":\"{bad}\"}}")).unwrap_err(), "Write the date as YYYY-MM-DD.", "{bad}");
    }
    assert!(tool(&mut h, "calendar_day", "nonsense").is_err() && tool(&mut h, "nothing", "{}").is_err());
}

#[test]
fn the_view_tool_sets_the_page_the_day_and_the_alarms_as_the_controls_do() {
    let (mut h, _cal) = host(1280, 720);
    assert_eq!(tool(&mut h, "calendar_view_set", "{\"page\":\"clock\",\"date\":\"2027-02-03\"}").unwrap(), "The screen shows the clock on 2027-02-03, alarms shown.");
    assert_eq!(h.app.tab(), Tab::Clock);
    assert_eq!(h.app.selected_date(), (2027, 2, 3));
    tool(&mut h, "calendar_view_set", "{\"page\":\"Calendar\",\"alarms\":false}").unwrap();
    assert_eq!(h.app.tab(), Tab::Calendar);
    assert!(!h.app.alarms_shown());
    assert_eq!(tool(&mut h, "calendar_view_set", "{\"page\":\"week\"}").unwrap_err(), "The page is calendar or clock.");
    assert_eq!(h.app.selected_date(), (2027, 2, 3), "a refused call changes nothing");
}

#[test]
fn the_alarm_tool_switches_one_alarm_like_its_switch_and_says_why_it_cannot() {
    let (mut h, cal) = host(1280, 720);
    seed(&cal);
    let id = cal.mem().alarms().iter().find(|a| a.label == "Wake up").unwrap().id.clone();
    assert_eq!(tool(&mut h, "calendar_alarm_switch", &format!("{{\"id\":\"{id}\",\"on\":false}}")).unwrap(), "The alarm is off.");
    assert!(!cal.mem().alarms().iter().find(|a| a.id == id).unwrap().enabled);
    assert_eq!(tool(&mut h, "calendar_alarm_switch", &format!("{{\"id\":\"{id}\",\"on\":false}}")).unwrap(), "The alarm is already off.");
    assert_eq!(tool(&mut h, "calendar_alarm_switch", &format!("{{\"id\":\"{id}\",\"on\":true}}")).unwrap(), "The alarm is on.");
    assert_eq!(tool(&mut h, "calendar_alarm_switch", "{\"id\":\"nope\",\"on\":true}").unwrap_err(), "There is no alarm nope.");
    assert!(tool(&mut h, "calendar_alarm_switch", &format!("{{\"id\":\"{id}\"}}")).is_err(), "on is needed");
    cal.mem().refuse = Some("The calendar is locked.".into());
    assert_eq!(tool(&mut h, "calendar_alarm_switch", &format!("{{\"id\":\"{id}\",\"on\":false}}")).unwrap_err(), "The calendar is locked.");
}

// ---- F-SDK-227 (lane I3, 2026-12-03): the forms are the SDK's `ModalForm` in a dialog, the app carries no form of its own

#[test]
fn the_forms_are_the_sdks_modal_form_and_the_app_has_no_form_module() {
    let src = include_str!("lib.rs");
    let body = src.split("#[cfg(test)]").next().unwrap_or(src);
    assert!(!body.contains("pub mod form;") && !body.contains("use form::"), "the app's own form.rs is gone: the dialog holds the SDK's ModalForm");
    let (mut h, _cal) = host(800, 480);
    ch(&mut h, 'n');
    assert_eq!(h.app.form_value(0).as_deref(), Some(""), "the title starts empty");
    assert_eq!(h.app.form_value(2).as_deref(), Some("09:00"), "the start time starts at nine");
    assert_eq!(h.app.form_len(), 7, "title, date, start, minutes, repeat, remind, notes");
    key(&mut h, UiKey::Esc);
    assert_eq!(h.app.form_value(0), None, "no form is open after Esc");
    key(&mut h, UiKey::Tab);
    ch(&mut h, 'n');
    assert_eq!(h.app.form_len(), 4, "the alarm form: time, label, rings, days");
}


/// F-SDK-7495: the second keyboard-walk key (F6, Ctrl+Tab) reaches every button and tab of the first frame, Shift goes back, Enter uses the one the ring
/// is on and Esc takes it away (that the app is never told the key is the SDK host test `second_walk_tests`).
#[test]
fn the_second_walk_key_reaches_every_button_and_esc_takes_the_ring_away() {
    iyakki_ui_sdk::walktest::assert_second_key_walk(&mut host(1280, 720).0);
}

/// F-SDK-811: the new-event form grows in once the host's clock runs; the host asks for frames while it does; with no clock it is whole.
#[test]
fn the_new_event_form_grows_in_from_the_hosts_clock_and_is_whole_with_no_clock() {
    let (mut h, _cal) = host(1280, 720);
    act(&mut h, A_NEW_EVENT);
    let l = h.record();
    assert!(l.a11y().iter().any(|n| n.name == "Title"), "no clock: whole at once {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>());
    assert!(!h.wants_frames());
    h.tick(7000);
    let first = h.record();
    assert!(!first.a11y().iter().any(|n| n.name == "Title"), "the first frame of the entry has no field to tap yet");
    assert!(h.wants_frames());
    h.tick(7600);
    let done = h.record();
    assert!(done.a11y().iter().any(|n| n.name == "Title"));
    assert!(!h.wants_frames());
}

// F-SDK-9979: the app hands its own state (the day chosen and the page shown) to the core through `resume_item` and gets it back through `open_item`.
#[test]
fn the_calendar_hands_its_day_and_page_over_and_comes_back_on_them() {
    let (mut h, _) = host(1280, 720);
    h.app.go_to(2027, 3, 14);
    let item = h.app.resume_item().expect("a calendar that has a day holds it");
    assert_eq!(item, "state:day=2027-03-14;page=calendar");
    assert!(item.len() <= 512 && !item.chars().any(char::is_control), "short plain text, never typed text");
    key(&mut h, UiKey::Tab);
    assert_eq!(h.app.resume_item().unwrap(), "state:day=2027-03-14;page=clock");
    // a new program, a new app: it comes back on the same day and page
    let (mut h2, _) = host(1280, 720);
    h2.app.open_item(&h.app.resume_item().unwrap());
    assert_eq!((h2.app.selected_date(), h2.app.tab()), ((2027, 3, 14), Tab::Clock));
}

#[test]
fn a_calendar_that_was_never_looked_at_holds_nothing_and_a_wrong_item_changes_nothing() {
    let cal = SharedCalendar::at(now());
    let lazy = CalendarApp::deferred(Box::new(cal.clone()));
    assert_eq!(lazy.resume_item(), None, "a deferred calendar has not asked for today yet: nothing to hand over");
    let (mut h, _) = host(1280, 720);
    let before = (h.app.selected_date(), h.app.tab());
    for bad in ["", "state:", "state:day=2027-13-40;page=calendar", "state:day=2027-02-30", "state:day=x;page=y", "tab:clock", "state:page=bogus", "day=2027-03-14", "state:day=2027-03-14;page=calendar;extra=1\u{7}"] {
        h.app.open_item(bad);
        assert_eq!((h.app.selected_date(), h.app.tab()), before, "{bad:?}");
    }
    // a deferred calendar that is handed a day keeps it at its first look instead of going to today
    let mut lazy = CalendarApp::deferred(Box::new(cal));
    lazy.open_item("state:day=2027-03-14;page=calendar");
    assert_eq!(lazy.selected_date(), (2027, 3, 14));
    let mut host = Host::new(lazy, Look::default(), Arrangement::single(1280, 720), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    host.event(&UiEvent::Tick);
    assert_eq!(host.app.selected_date(), (2027, 3, 14), "the first look does not undo it");
}

#[test]
fn at_three_times_the_text_the_tabs_and_buttons_wrap_instead_of_leaving_the_pane_or_overlapping() {
    let (_h, cal) = host(1280, 720);
    seed(&cal);
    for (name, mut s) in screens(&cal) {
        if name != "calendar" && name != "clock" {
            continue;
        }
        s.text_scale = 3.0;
        for (w, hh) in SIZES {
            let l = size(&mut s, w, hh);
            let head: Vec<_> = l.unclipped_hits().into_iter().filter(|(_, hit)| matches!(hit.role, Role::Tab) || (matches!(hit.role, Role::Button) && (hit.name.starts_with('+') || hit.name.starts_with("Alarms")))).collect();
            assert!(head.len() >= 3, "{name} {w}x{hh}: the header controls are drawn");
            for (rect, hit) in &head {
                assert!(rect.x >= -0.5 && rect.x + rect.w <= w as f32 + 0.5, "{name} {w}x{hh} at 3x: {:?} leaves the pane sideways: {rect:?}", hit.name);
            }
            for (i, (a, an)) in head.iter().enumerate() {
                for (b, bn) in &head[i + 1..] {
                    let overlap = a.x < b.x + b.w - 0.5 && b.x < a.x + a.w - 0.5 && a.y < b.y + b.h - 0.5 && b.y < a.y + a.h - 0.5;
                    assert!(!overlap, "{name} {w}x{hh} at 3x: {:?} and {:?} overlap: {a:?} {b:?}", an.name, bn.name);
                }
            }
        }
    }
}
