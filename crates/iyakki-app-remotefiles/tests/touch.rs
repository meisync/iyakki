//! Touch: every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the made-up server.
use iyakki_app_remotefiles::RemoteFilesApp;
use iyakki_ui_sdk::remotefiles::MemRemote;

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| RemoteFilesApp::new(Box::new(MemRemote::new().with_saved()))) > 0);
}
