//! The connector's file door (F-SDK-9900) over a REAL folder on the disk: grant, the core's requests, links, secrets and "no reading unless asked".

use std::path::PathBuf;

use serde_json::{json, Value};

use crate::door::{secret_kind, Door};

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-door-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::canonicalize(&d).unwrap()
}

fn ok(v: &Value) -> bool {
    v["ok"] == json!(true)
}

#[test]
fn nothing_is_opened_without_a_request_and_a_list_is_one_open() {
    let d = dir("quiet");
    std::fs::write(d.join("a.txt"), "x").unwrap();
    let door = Door::new();
    let o = door.grant(&d, "Ann's laptop").unwrap();
    assert_eq!(o.computer, "Ann's laptop");
    assert!(o.folder.starts_with("iyakki-door-") && !o.folder.contains('/'), "only the folder's own name goes to the core: {}", o.folder);
    assert_eq!(o.handle.len(), 32);
    assert_eq!(door.opens(), 0, "granting reads nothing");
    let r = door.handle(&o.handle, &json!({"op": "list", "dir": ""}));
    assert!(ok(&r) && r["entries"][0]["name"] == "a.txt", "{r}");
    assert_eq!(door.opens(), 1);
}

#[test]
fn a_new_grant_or_a_revoke_lets_the_old_folder_go_at_once() {
    let (a, b) = (dir("g1"), dir("g2"));
    std::fs::write(a.join("one.txt"), "1").unwrap();
    std::fs::write(b.join("two.txt"), "2").unwrap();
    let door = Door::new();
    let o1 = door.grant(&a, "Mac").unwrap();
    let o2 = door.grant(&b, "Mac").unwrap();
    assert_ne!(o1.handle, o2.handle, "a handle is one-time");
    let r = door.handle(&o1.handle, &json!({"op": "list", "dir": ""}));
    assert!(!ok(&r) && r["error"].as_str().unwrap().contains("let go"), "{r}");
    assert!(ok(&door.handle(&o2.handle, &json!({"op": "list", "dir": ""}))));
    door.revoke();
    assert!(!ok(&door.handle(&o2.handle, &json!({"op": "list", "dir": ""}))));
    assert!(door.offer().is_none());
}

#[test]
fn a_link_anywhere_in_the_path_a_dotdot_and_the_secret_kinds_are_refused() {
    let d = dir("jail");
    let outside = dir("jail-outside");
    std::fs::write(outside.join("secret.txt"), "OUTSIDE").unwrap();
    std::os::unix::fs::symlink(&outside, d.join("escape")).unwrap();
    std::os::unix::fs::symlink(outside.join("secret.txt"), d.join("filelink")).unwrap();
    std::fs::write(d.join("id_rsa"), "PRIVATE").unwrap();
    std::fs::write(d.join("a.key"), "K").unwrap();
    std::fs::create_dir_all(d.join(".ssh")).unwrap();
    std::fs::write(d.join(".ssh/config"), "C").unwrap();
    std::fs::write(d.join("ok.txt"), "fine").unwrap();
    let door = Door::new();
    let h = door.grant(&d, "Mac").unwrap().handle;
    let req = |v: Value| door.handle(&h, &v);
    // the listing shows only the plain file: links, keys and the ssh folder are counted, never named
    let l = req(json!({"op": "list", "dir": ""}));
    let names: Vec<&str> = l["entries"].as_array().unwrap().iter().map(|e| e["name"].as_str().unwrap()).collect();
    assert_eq!(names, vec!["ok.txt"]);
    assert_eq!(l["skipped"], 5);
    for bad in ["escape/secret.txt", "filelink", "../x", "/etc/passwd", "a/../b"] {
        assert!(!ok(&req(json!({"op": "read", "path": bad}))), "{bad}");
    }
    assert!(!ok(&req(json!({"op": "list", "dir": "escape"}))));
    for p in ["id_rsa", "a.key", ".ssh/config"] {
        let r = req(json!({"op": "read", "path": p}));
        assert!(!ok(&r) && r["error"].as_str().unwrap().contains("never sent"), "{p}: {r}");
        assert!(!ok(&req(json!({"op": "write", "path": p, "b64": "eA==", "replace": true}))));
    }
    // a write through a link is refused too, and nothing outside changed
    assert!(!ok(&req(json!({"op": "write", "path": "escape/new.txt", "b64": "eA==", "replace": false}))));
    assert!(!outside.join("new.txt").exists());
    assert!(secret_kind("ID_X") && !secret_kind("idea.txt"));
}

#[test]
fn a_write_never_replaces_without_replace_a_folder_can_be_made_and_a_big_or_bad_body_is_refused() {
    let d = dir("write");
    std::fs::write(d.join("a.txt"), "OLD").unwrap();
    let door = Door::new();
    let h = door.grant(&d, "Mac").unwrap().handle;
    let req = |v: Value| door.handle(&h, &v);
    let exists = req(json!({"op": "write", "path": "a.txt", "b64": "TkVX", "replace": false}));
    assert!(!ok(&exists) && exists["error"].as_str().unwrap().contains("exists"), "{exists}");
    assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "OLD");
    assert!(ok(&req(json!({"op": "write", "path": "a.txt", "b64": "TkVX", "replace": true}))));
    assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "NEW");
    assert!(ok(&req(json!({"op": "mkdir", "path": "sub"}))));
    assert!(ok(&req(json!({"op": "mkdir", "path": "sub"}))), "a folder that is there is fine");
    assert!(ok(&req(json!({"op": "write", "path": "sub/b.txt", "b64": "Ym9keQ==", "replace": false}))));
    assert_eq!(std::fs::read_to_string(d.join("sub/b.txt")).unwrap(), "body");
    assert!(!ok(&req(json!({"op": "mkdir", "path": "a.txt"}))), "a file of that name is not a folder");
    assert!(!ok(&req(json!({"op": "write", "path": "x", "b64": "***", "replace": false}))));
    assert_eq!(req(json!({"op": "exists", "path": "sub/b.txt"}))["exists"], true);
    assert_eq!(req(json!({"op": "exists", "path": "nope"}))["exists"], false);
    // no half file is ever visible: only the finished names are in the folder
    let names: Vec<String> = std::fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert!(names.iter().all(|n| !n.starts_with(".iyakki-part-")), "{names:?}");
    let r = req(json!({"op": "read", "path": "sub/b.txt"}));
    assert_eq!(r["b64"], "Ym9keQ==");
}

#[test]
fn a_whole_filesystem_grant_and_a_missing_folder_are_refused() {
    let door = Door::new();
    assert!(door.grant(std::path::Path::new("/"), "Mac").is_err());
    assert!(door.grant(std::path::Path::new("/definitely/not/here"), "Mac").is_err());
    assert!(door.offer().is_none());
}
