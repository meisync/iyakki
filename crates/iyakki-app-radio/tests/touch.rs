//! Touch (F-SDK-440): every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the in-memory radio.
use iyakki_app_radio::RadioApp;
use iyakki_ui_sdk::radio::MemRadio;

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| RadioApp::new(Box::new(MemRadio::new()))) > 0);
}
