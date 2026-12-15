//! Real-component runs for rows of the APPS area (lane test-b, 2026-12-09): the shell's own answer to an app's request, over the REAL core (files, scope, audit) and a REAL
//! home folder on disk. To remove: delete this file and its `mod` line in `mod.rs`.

use std::sync::Arc;

use super::tests::cx_with_admin_store as cx;

/// What the real core's folder of the person is: the same folder the core's files read from.
fn home_of(cx: &super::AppCx) -> std::path::PathBuf {
    let services = iyakki_agent::services::Services::from_handle(&cx.services);
    iyakki_agent::scope::home_root_for_writes(&cx.session.user, services.dir())
}

fn put(home: &std::path::Path, path: &str, text: &str) {
    let f = home.join(path);
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(f, text).unwrap();
}

/// F-SDK-7417 (real part): the shell answers the Chat's `open:PATH` request over the REAL core's files rules and a real folder: a text file of the person's own home may be
/// opened, and a link, a folder, a hidden file, a missing file and a path that climbs out are each one sentence; the audit line names the path of an answer and never of a refusal.
/// Not covered: the editor window itself opening, a file larger than the preview size.
#[test]
fn the_chat_open_request_is_answered_over_the_real_files_rules_and_a_real_home_folder() {
    let cx = cx("real-b-edit-request");
    let home = home_of(&cx);
    put(&home, "notes/a.txt", "buy milk");
    put(&home, "notes/.hidden.txt", "hidden");
    std::os::unix::fs::symlink(home.join("notes/a.txt"), home.join("notes/link.txt")).unwrap();
    assert!(super::edit_request::offered(&cx));
    assert_eq!(super::edit_request::refusal(&cx, "open:notes/a.txt"), None, "a plain text file of the person's own home opens");
    for item in ["open:notes/link.txt", "open:notes", "open:notes/.hidden.txt", "open:notes/missing.txt", "open:../other/secret.txt", "open:/etc/passwd", "open:"] {
        let why = super::edit_request::refusal(&cx, item).unwrap_or_else(|| panic!("{item:?} must be refused"));
        assert!(!why.is_empty() && why.ends_with('.'), "{item:?}: {why}");
    }
    let lines = cx.audit.recent(50);
    assert!(lines.iter().any(|l| l.contains("edit.open-from-chat") && l.contains("notes/a.txt")), "{lines:?}");
    assert_eq!(lines.iter().filter(|l| l.contains("edit.open-from-chat")).count(), 8, "{lines:?}");
    assert!(!lines.iter().any(|l| l.contains("buy milk") || l.contains("passwd") || l.contains("secret")), "never the text, never a refused path: {lines:?}");
    let _ = Arc::strong_count(&cx.audit);
}
