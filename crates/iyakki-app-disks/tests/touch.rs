//! Touch: every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the made-up machine.
use iyakki_app_disks::DisksApp;
use iyakki_ui_sdk::disks::MemDisks;

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| DisksApp::new(Box::new(MemDisks::new()))) > 0);
}
