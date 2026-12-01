//! Shared by the parity and picture tests: the older tile's `Source` (JSON calls into the `runs` domain) over the SDK's in-memory port, so the same
//! data and the same fake feed both, and what each asks of it is one record (`MemRuns::calls`).

use iyakki_tile_runs::Source;
use iyakki_ui_sdk::runs::{MemRuns, Pending, RunRow, RunView, RunsPort};
use serde_json::{json, Value};

pub struct OldOverMem(pub MemRuns);

impl Source for OldOverMem {
    fn call(&mut self, method: &str, j: &str) -> Result<String, String> {
        let a: Value = serde_json::from_str(j).unwrap_or(Value::Null);
        let s = |k: &str| a[k].as_str().unwrap_or("").to_string();
        match method {
            "list" => self.0.list().map(|rows| json!({"runs": rows.iter().map(|r| json!({"id": r.id, "status": r.status, "prompt": r.prompt})).collect::<Vec<_>>()}).to_string()).map_err(|e| e.0),
            "get" => self
                .0
                .get(&s("id"))
                .map(|v| json!({"id": v.id, "status": v.status, "lines": v.lines, "pending": v.pending.iter().map(|p| json!({"call": p.call, "tool": p.tool, "summary": p.summary})).collect::<Vec<_>>()}).to_string())
                .map_err(|e| e.0),
            "stop" => self.0.stop(&s("id")).map(|_| r#"{"ok":true}"#.to_string()).map_err(|e| e.0),
            "decide" => self.0.decide(&s("run"), &s("call"), s("verdict") == "approve").map(|_| r#"{"ok":true}"#.to_string()).map_err(|e| e.0),
            _ => Err("that is not a runs call".into()),
        }
    }
}

/// Four runs: one that goes on with two questions waiting, one done, one failed and one with nothing recorded.
pub fn seeded() -> MemRuns {
    let m = MemRuns::new();
    m.set_rows(vec![
        RunRow::new("r0", "running", "task number 0"),
        RunRow::new("r1", "done", "task number 1"),
        RunRow::new("r2", "failed", "task number 2"),
        RunRow::new("r3", "done", "task number 3"),
    ]);
    m.set_view(RunView::new("r0", "running", &["you: clean up", "assistant: looking", "tool list_files ok: 12 files"]).asking(vec![Pending::new("c9", "run_command", "delete the old files"), Pending::new("c10", "web_fetch", "fetch a page")]));
    m.set_view(RunView::new("r1", "done", &["you: hello", "answer: it is 4"]));
    m.set_view(RunView::new("r2", "failed", &["you: summarise", "failed: the file is too large"]));
    m
}
