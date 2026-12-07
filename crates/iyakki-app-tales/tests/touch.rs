//! Touch (F-SDK-440): every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the demo library.
use iyakki_app_tales::TalesApp;
use iyakki_ui_sdk::tales::MemTales;

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| TalesApp::new(Box::new(MemTales::demo()))) > 0);
}
