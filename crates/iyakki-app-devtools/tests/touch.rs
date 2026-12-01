//! Touch (F-SDK-440): every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the demo machine.
use iyakki_app_devtools::DevToolsApp;
use iyakki_ui_sdk::devtools::MemDevTools;

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| DevToolsApp::new(Box::new(MemDevTools::demo()))) > 0);
}
