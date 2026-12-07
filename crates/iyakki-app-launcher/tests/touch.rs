//! Touch (F-MOB-23): every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the demo Home.
use iyakki_app_launcher::{HomeData, LauncherApp};

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| LauncherApp::new(HomeData::demo())) > 0);
}
