//! Touch (F-SDK-440): every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the demo inbox.
use iyakki_app_inbox::InboxApp;
use iyakki_ui_sdk::inbox::MemInbox;

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| InboxApp::new(Box::new(MemInbox::demo()))) > 0);
}
