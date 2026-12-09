//! The commands of a background run go through the toolbox (KI-5958, F-IDE-160), written first (docs/development/TDD-RULE.md). The runner is a fake that
//! records what it was asked; the tools under the wrapper are a fake that records what reached them.
#[cfg(test)]
use super::*;
use crate::devmode::toolboxmap::{RunOut, Runner};
use iyakki_shared::agent::{Risk, ToolDef};
use iyakki_shared::chat::ToolSpec;
use serde_json::json;
use std::sync::Mutex;

#[derive(Default)]
struct Under {
    calls: Mutex<Vec<String>>,
}
impl Tools for Under {
    fn defs(&self) -> Vec<ToolDef> {
        ["run_command", "read_file"].iter().map(|n| ToolDef { spec: ToolSpec { name: n.to_string(), description: "d".into(), schema: json!({"type": "object"}) }, risk: Risk::Ask, untrusted: false }).collect()
    }
    fn call(&self, name: &str, _: &Value) -> Result<String, String> {
        self.calls.lock().unwrap().push(name.into());
        Ok(format!("host {name}"))
    }
    fn describe(&self, name: &str, _: &Value) -> String {
        format!("host would {name}")
    }
}

struct FakeBox {
    asked: Mutex<Vec<(PathBuf, String)>>,
    answer: Mutex<Result<RunOut, String>>,
}
impl FakeBox {
    fn new(a: Result<RunOut, String>) -> Arc<FakeBox> {
        Arc::new(FakeBox { asked: Mutex::new(vec![]), answer: Mutex::new(a) })
    }
}
impl Runner for FakeBox {
    fn run(&self, w: &Path, _ns: &str, line: &str) -> Result<RunOut, String> {
        self.asked.lock().unwrap().push((w.to_path_buf(), line.into()));
        self.answer.lock().unwrap().as_ref().map(|o| RunOut { output: o.output.clone(), exit: o.exit }).map_err(Clone::clone)
    }
}

fn wrap(b: &Arc<FakeBox>) -> (Arc<Under>, ToolboxCommands) {
    let u = Arc::new(Under::default());
    (u.clone(), ToolboxCommands::new(u, b.clone(), PathBuf::from("/ws/proj")))
}

#[test]
fn a_command_goes_to_the_toolbox_with_the_workspace_and_never_reaches_the_host_tools() {
    let b = FakeBox::new(Ok(RunOut { output: "built\n".into(), exit: 0 }));
    let (under, t) = wrap(&b);
    let out = t.call("run_command", &json!({"program": "cargo", "args": ["test", "my crate"]})).unwrap();
    assert_eq!(out, "built\n");
    assert_eq!(b.asked.lock().unwrap().clone(), vec![(PathBuf::from("/ws/proj"), "cargo test 'my crate'".to_string())]);
    assert!(under.calls.lock().unwrap().is_empty(), "the host's run_command was not called");
}

#[test]
fn a_failed_command_and_a_toolbox_that_is_not_there_both_say_so_in_words_and_nothing_runs_on_the_host() {
    let b = FakeBox::new(Ok(RunOut { output: "boom\n".into(), exit: 2 }));
    let (under, t) = wrap(&b);
    let e = t.call("run_command", &json!({"program": "make"})).unwrap_err();
    assert!(e.contains("boom") && e.contains("exit code 2"), "{e}");
    *b.answer.lock().unwrap() = Err("no developer cluster is installed".into());
    let e = t.call("run_command", &json!({"program": "make"})).unwrap_err();
    assert!(e.contains("no developer cluster") && e.contains("not run on this computer"), "{e}");
    assert!(under.calls.lock().unwrap().is_empty());
    let e = t.call("run_command", &json!({"args": []})).unwrap_err();
    assert!(e.contains("program"), "{e}");
}

#[test]
fn every_other_tool_is_the_hosts_own_and_the_card_says_where_the_command_runs() {
    let b = FakeBox::new(Ok(RunOut { output: String::new(), exit: 0 }));
    let (under, t) = wrap(&b);
    assert_eq!(t.call("read_file", &json!({})).unwrap(), "host read_file");
    assert_eq!(under.calls.lock().unwrap().clone(), vec!["read_file".to_string()]);
    assert!(b.asked.lock().unwrap().is_empty());
    assert_eq!(t.defs().len(), 2);
    let d = t.describe("run_command", &json!({"program": "ls", "args": ["-l"]}));
    assert!(d.contains("ls -l") && d.contains("toolbox"), "{d}");
    assert_eq!(t.describe("read_file", &json!({})), "host would read_file");
    assert!(t.inner_tools().is_some());
}
