//! Touch (F-SDK-440): every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the demo boards.
use iyakki_app_dash::DashApp;
use iyakki_ui_sdk::dash::MemDash;

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| DashApp::new(Box::new(MemDash::demo()))) > 0);
}
