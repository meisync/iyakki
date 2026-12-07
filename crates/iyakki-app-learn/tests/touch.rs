//! Touch (F-SDK-440): every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the demo plans and quizzes.
use iyakki_app_learn::LearnApp;
use iyakki_ui_sdk::learn::MemLearn;

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| LearnApp::new(Box::new(MemLearn::demo()))) > 0);
}
