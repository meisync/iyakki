//! Touch (F-SDK-440): every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the demo flows.
use iyakki_app_flows::FlowsApp;
use iyakki_ui_sdk::flows::MemFlows;

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| FlowsApp::new(Box::new(MemFlows::demo()))) > 0);
}
