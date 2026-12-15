//! Touch (F-SDK-440): every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the in-memory sandbox.
use iyakki_app_linuxwin::LinuxWinApp;
use iyakki_ui_sdk::linuxwin::MemLinuxWin;

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| LinuxWinApp::new(Box::new(MemLinuxWin::new()))) > 0);
}
