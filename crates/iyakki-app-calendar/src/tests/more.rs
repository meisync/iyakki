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
