//! Touch (F-SDK-440): every control of the first frame answers a finger, at five sizes and text 1x and 3x, over in-memory files.
use iyakki_app_edit::EditApp;
use iyakki_ui_sdk::files::MemFiles;

#[test]
fn every_control_answers_a_finger() {
    let make = || {
        let mut f = MemFiles::new();
        f.put("notes/todo.md", "# Todo\nbuy milk\n");
        f.put("readme.txt", "hello\n");
        EditApp::new(Box::new(f))
    };
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&make) > 0);
}
