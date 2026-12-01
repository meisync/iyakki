//! Touch: every control of the first frame answers a finger, at five sizes and text 1x and 3x, over the made-up Downloads folder.
use iyakki_app_pdf::PdfApp;
use iyakki_ui_sdk::pdf::MemPdf;

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| PdfApp::new(Box::new(MemPdf::new()))) > 0);
}
