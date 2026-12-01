//! Touch (F-SDK-440): every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the demo runs.
use iyakki_app_runs::RunsApp;
use iyakki_ui_sdk::runs::MemRuns;

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| RunsApp::new(Box::new(MemRuns::demo()))) > 0);
}
