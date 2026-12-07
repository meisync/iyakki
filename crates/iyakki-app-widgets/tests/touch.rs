//! Touch (F-SDK-446, F-SDK-7486): every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the in-memory reports. Added
//! with the touch helper; delete this file to take the check away (`app-check` then names the crate, rule `touch`).
use iyakki_app_widgets::{MemReports, WidgetsApp};

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| WidgetsApp::new(Box::new(MemReports::new()))) > 0);
}
