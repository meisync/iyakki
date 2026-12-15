//! A workspace's writes stay in its folder (F-IDE-162), written first. Real temp folders and a real symlink: workspace A holds a link that points into
//! workspace B, and the write through it is refused with B untouched. The tool below is a plain writer (like the agent's own `write_file`, which only
//! knows the account's scope), so what is proved is the wrapper.

use super::*;
use serde_json::json;

fn dir(tag: &str) -> PathBuf {
    crate::testdir::outside_project("iyakki-ws-confine", tag)
}

/// The tool under the wrapper: writes where it is told, as the agent's own tool does inside the account's scope.
struct Plain;
impl Tools for Plain {
    fn defs(&self) -> Vec<ToolDef> {
        vec![]
    }
    fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        if name == "write_file" {
            let p = args["path"].as_str().ok_or("no path")?;
            std::fs::write(p, args["content"].as_str().unwrap_or("")).map_err(|e| format!("{p}: {e}"))?;
        }
        Ok(format!("{name} done"))
    }
    fn describe(&self, name: &str, _args: &Value) -> String {
        name.to_string()
    }
}

fn two() -> (PathBuf, PathBuf, WorkspaceConfined) {
    let (a, b) = (dir("a"), dir("b"));
    std::fs::write(b.join("secret.txt"), "B's own\n").unwrap();
    (a.clone(), b, WorkspaceConfined::new(Arc::new(Plain), a))
}

#[test]
fn a_write_inside_the_workspace_goes_through_with_the_real_path() {
    let (a, _b, t) = two();
    let target = std::fs::canonicalize(&a).unwrap().join("notes.txt");
    t.call("write_file", &json!({"path": "notes.txt", "content": "mine"})).unwrap();
    assert_eq!(std::fs::read_to_string(target).unwrap(), "mine");
}

#[test]
fn workspace_a_never_writes_into_workspace_b_by_an_absolute_path_dots_or_a_symlink() {
    let (a, b, t) = two();
    // 1. the other folder by its whole path
    let e = t.call("write_file", &json!({"path": b.join("secret.txt").display().to_string(), "content": "HACKED"})).unwrap_err();
    assert!(e.contains("outside the workspace"), "{e}");
    // 2. dots out of the folder and into the sibling
    let sibling = format!("../{}/secret.txt", b.file_name().unwrap().to_string_lossy());
    let e = t.call("write_file", &json!({"path": sibling, "content": "HACKED"})).unwrap_err();
    assert!(e.contains("outside the workspace"), "{e}");
    // 3. a real symlink inside A that points at B, once to the folder and once to the file
    std::os::unix::fs::symlink(&b, a.join("door")).unwrap();
    std::os::unix::fs::symlink(b.join("secret.txt"), a.join("direct.txt")).unwrap();
    for p in ["door/secret.txt", "door/new.txt", "direct.txt"] {
        let e = t.call("write_file", &json!({"path": p, "content": "HACKED"})).unwrap_err();
        assert!(e.contains("outside the workspace"), "{p}: {e}");
    }
    assert_eq!(std::fs::read_to_string(b.join("secret.txt")).unwrap(), "B's own\n", "B is untouched");
    assert!(!b.join("new.txt").exists(), "nothing new in B");
}

#[test]
fn every_writing_tool_is_checked_and_a_reading_tool_is_not() {
    let (_a, b, t) = two();
    for name in WRITERS {
        let e = t.call(name, &json!({"path": b.join("x").display().to_string(), "file_path": b.join("x").display().to_string(), "content": "z"})).unwrap_err();
        assert!(e.contains("outside the workspace"), "{name}: {e}");
    }
    assert_eq!(t.call("read_file", &json!({"path": b.join("secret.txt").display().to_string()})).unwrap(), "read_file done", "reads are the account's scope, not this wrapper's");
    assert!(t.inner_tools().is_some());
}
