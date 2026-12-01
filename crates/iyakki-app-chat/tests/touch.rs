//! Touch (F-SDK-440): every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the in-memory chat desk.
use iyakki_app_chat::ChatApp;
use iyakki_ui_sdk::chatdesk::MemChatDesk;

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| ChatApp::new(Box::new(MemChatDesk::new()))) > 0);
}
