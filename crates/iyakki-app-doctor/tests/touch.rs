//! Touch (F-SDK-440): every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the demo machine.
use iyakki_app_doctor::DoctorApp;
use iyakki_ui_sdk::doctor::MemDoctor;

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| DoctorApp::new(Box::new(MemDoctor::demo()))) > 0);
}
