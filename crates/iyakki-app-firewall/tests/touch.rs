//! Touch (F-SDK-440): every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the in-memory firewall.
use iyakki_app_firewall::FirewallApp;
use iyakki_ui_sdk::firewall::MemFirewall;

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| FirewallApp::new(Box::new(MemFirewall::down()))) > 0);
}
