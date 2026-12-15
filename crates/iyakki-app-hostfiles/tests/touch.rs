//! Touch: every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the made-up computer.
use iyakki_app_hostfiles::HostFilesApp;
use iyakki_ui_sdk::hostfiles::MemHostFiles;

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| HostFilesApp::new(Box::new(MemHostFiles::example()))) > 0);
}
