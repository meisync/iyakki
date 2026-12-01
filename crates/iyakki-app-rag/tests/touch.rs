//! Touch (F-SDK-440): every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the demo knowledge base.
use iyakki_app_rag::RagApp;
use iyakki_ui_sdk::rag::MemRag;

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| RagApp::new(Box::new(MemRag::demo()))) > 0);
}
