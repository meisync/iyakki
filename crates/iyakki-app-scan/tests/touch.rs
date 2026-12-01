//! Touch: every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the made-up network.
use iyakki_app_scan::ScanApp;
use iyakki_ui_sdk::scan::MemScan;

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| ScanApp::new(Box::new(MemScan::new()))) > 0);
}
