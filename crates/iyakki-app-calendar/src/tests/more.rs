//! The deferred start of the WASM tile (F-SDK-226) and the chat tools reaching the shell through the app contract.

use super::*;

#[test]
fn a_deferred_app_does_not_ask_for_today_until_its_first_heartbeat_and_then_selects_the_ports_day() {
    let cal = SharedCalendar::at(now());
    let mut h = Host::new(CalendarApp::deferred(Box::new(cal.clone())), Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    assert_eq!(h.app.selected_date(), (1970, 1, 1), "nothing was asked of the port while the app was made");
    h.tick(100);
    assert_eq!(h.app.selected_date(), (2026, 11, 26), "the first heartbeat asked for today");
    // a later heartbeat does not move the day the person chose
    h.event(&UiEvent::Key(UiKey::Right));
    let chosen = h.app.selected_date();
    h.tick(200);
    assert_eq!(h.app.selected_date(), chosen);
}

#[test]
fn the_apps_tools_are_offered_through_the_app_contract_so_the_assistant_can_reach_them() {
    use iyakki_ui_sdk::app::UiApp;
    let cal = SharedCalendar::at(now());
    let mut app = CalendarApp::new(Box::new(cal));
    let names: Vec<String> = UiApp::tool_specs(&app).into_iter().map(|t| t.name).collect();
    assert_eq!(names, vec!["calendar_day", "calendar_view_set", "calendar_alarm_switch"]);
    let said = UiApp::run_tool(&mut app, "calendar_day", "{\"date\":\"2026-11-26\"}").unwrap();
    assert!(said.contains("2026-11-26"), "{said}");
}

// ---- F-SDK-7904: the radial glow behind the clock and the icon of the empty day (what the older tile drew; the SDK canvas now has `radial_glow`)

fn paths(l: &DisplayList) -> usize {
    l.ops.iter().filter(|o| matches!(o, Op::Path { .. })).count()
}

#[test]
fn the_clock_has_a_radial_glow_behind_its_face_a_stack_of_circles_about_one_centre() {
    let (mut h, _cal) = host(800, 480);
    key(&mut h, UiKey::Tab);
    let l = h.record();
    // every round rectangle that is a circle, grouped by its centre (to the pixel)
    let mut centres: std::collections::HashMap<(i32, i32), usize> = Default::default();
    for o in &l.ops {
        if let Op::RoundRect(r, rad, _) = o {
            if (r.w - r.h).abs() < 0.01 && (rad - r.w / 2.0).abs() < 0.01 {
                *centres.entry(((r.x + r.w / 2.0).round() as i32, (r.y + r.h / 2.0).round() as i32)).or_default() += 1;
            }
        }
    }
    let most = centres.values().copied().max().unwrap_or(0);
    assert!(most >= 12, "the face is drawn with a glow of rings about one centre, the most circles about one point is {most}");
}

#[test]
fn a_day_with_nothing_planned_shows_the_calendar_icon_and_a_day_with_an_event_does_not() {
    let (mut empty, _c1) = host(800, 480);
    let (mut busy, c2) = host(800, 480);
    let at_nine = c2.mem().local_to_unix(2026, 11, 26, 9, 30, 0);
    c2.mem().put_event("Standup", at_nine, 15, false, Repeat::None, "", "user", None);
    let (e, b) = (paths(&empty.record()), paths(&busy.record()));
    assert!(e > b, "the empty day draws an icon (paths {e}) the busy one does not (paths {b})");
}

/// F-SDK-227: the on/off switch of an alarm is read as a switch, not a button (the screen reader says "switch").
/// Written test first (red: `Role::Switch` did not exist, so the crate did not compile).
#[test]
fn the_alarm_switch_is_read_as_a_switch() {
    let (mut h, cal) = host(1280, 720);
    cal.mem().put_alarm("Stand up", 10, 0, 0x7f, "assistant");
    act(&mut h, A_TOGGLE_ALARMS);
    key(&mut h, UiKey::Tab);
    let l = size(&mut h, 1280, 720);
    let sw = l.ops.iter().find_map(|o| match o {
        Op::Hit(_, hit) if hit.name.ends_with("alarm switch") => Some(hit.clone()),
        _ => None,
    });
    assert_eq!(sw.expect("each alarm has a switch").role, Role::Switch);
}
