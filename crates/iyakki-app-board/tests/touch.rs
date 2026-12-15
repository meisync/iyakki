//! Touch (F-SDK-440): every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the demo rows.
use iyakki_app_board::BoardApp;
use iyakki_ui_sdk::board::MemBoard;

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| BoardApp::new(Box::new(MemBoard::demo()))) > 0);
}
