//! Touch (F-SDK-446, F-SDK-7486): every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the in-memory usage port. Added
//! with the touch helper; delete this file to take the check away (`app-check` then names the crate, rule `touch`).
use iyakki_app_usage::UsageApp;
use iyakki_ui_sdk::usage::{demo_calls, MemUsage};

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| UsageApp::new(Box::new(MemUsage::new("root", true, demo_calls("root"))))) > 0);
}
