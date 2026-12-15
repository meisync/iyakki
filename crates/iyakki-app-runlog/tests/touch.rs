//! Touch (F-SDK-440): every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the demo run log.
use iyakki_app_runlog::RunLogApp;
use iyakki_ui_sdk::runlog::MemRunLog;

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| RunLogApp::new(Box::new(MemRunLog::demo()))) > 0);
}
