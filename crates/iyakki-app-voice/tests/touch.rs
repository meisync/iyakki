//! Touch (F-SDK-440): every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the demo voices.
use iyakki_app_voice::VoiceApp;
use iyakki_ui_sdk::voice::MemVoice;

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| VoiceApp::new(Box::new(MemVoice::demo()))) > 0);
}
