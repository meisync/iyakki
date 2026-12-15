//! Touch (F-SDK-440): every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the in-memory calendar.
use iyakki_app_calendar::port::{days_from_civil, MemCalendar, Repeat};
use iyakki_app_calendar::CalendarApp;

#[test]
fn every_control_answers_a_finger() {
    let day = days_from_civil(2026, 11, 26) * 86_400;
    let make = || {
        let mut cal = MemCalendar::at(day + 10 * 3600);
        cal.put_event("Standup", day + 9 * 3600 + 1800, 15, false, Repeat::Daily, "", "user", Some(5));
        CalendarApp::new(Box::new(cal))
    };
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&make) > 0);
}
