//! Touch (F-SDK-446, F-SDK-7486): every control of the first frame answers a finger, at five sizes and text 1x and 3x, over a short made-up document. Added
//! with the touch helper; delete this file to take the check away (`app-check` then names the crate, rule `touch`).
use iyakki_app_markdown::MarkdownApp;

#[test]
fn every_control_answers_a_finger() {
    let text = "# Title\n\nSome words and a [link](https://example.org/a).\n\n- one\n- two\n";
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| MarkdownApp::new("notes.md", text)) > 0);
}
