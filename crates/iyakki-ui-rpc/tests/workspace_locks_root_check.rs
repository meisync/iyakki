//! Unit tests of the pure check the core's workspace-lock object makes on a folder before it touches a lock file (KI-1097 `workspace_locks`).
//! Written BEFORE the fix: they fail to compile until `iyakki_ui_rpc::served_workspace_locks::root_ok` exists. The check is pure
//! (no disk): the rights of the account (the write scope) are checked by the core's file rules, not here.

use std::path::Path;

use iyakki_ui_rpc::served_workspace_locks::{root_ok, session_ok};

#[test]
fn a_session_word_is_short_and_has_no_control_characters() {
    assert!(session_ok("s1").is_ok());
    assert!(session_ok(&"a".repeat(128)).is_ok());
    assert!(session_ok(&"a".repeat(129)).is_err());
    assert!(session_ok("").is_err());
    assert!(session_ok("a\nb").is_err());
    assert!(session_ok("a\0b").is_err());
    assert!(session_ok("a\u{7f}b").is_err());
}

#[test]
fn an_absolute_plain_folder_is_accepted() {
    assert!(root_ok(Path::new("/work/project")).is_ok());
}

#[test]
fn a_relative_folder_is_refused() {
    assert!(root_ok(Path::new("project")).is_err());
    assert!(root_ok(Path::new("./project")).is_err());
}

#[test]
fn a_folder_with_a_parent_step_is_refused() {
    assert!(root_ok(Path::new("/work/../etc")).is_err());
    assert!(root_ok(Path::new("/work/project/..")).is_err());
}

#[test]
fn an_empty_folder_and_a_folder_with_a_nul_are_refused() {
    assert!(root_ok(Path::new("")).is_err());
    assert!(root_ok(Path::new("/work/pro\0ject")).is_err());
}

#[test]
fn the_filesystem_root_is_refused() {
    assert!(root_ok(Path::new("/")).is_err());
}

#[test]
fn the_refusal_says_why_in_words() {
    let why = root_ok(Path::new("project")).unwrap_err();
    assert!(why.contains("absolute"), "{why}");
}
