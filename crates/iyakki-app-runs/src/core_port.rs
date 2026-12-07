//! The core-backed RUNS port of the WASM tile (row F-SDK-283): the app's [`RunsPort`] over the tile's one door, `call("runs", method, json)`. The host checks the
//! manifest's capability (`runs`) before a call reaches the core; the core answers only for the signed-in person's own runs, cuts the lists as the app does, and
//! writes the audit lines. A refusal is the sentence the person reads (`Err` of the door), never swallowed.
//!
//! The wire (the browser tile host's `runs` domain, the same the older RUNS tile reads), one JSON object each way:
//!
//! * `list` `{}` → `{"runs": [{"id", "status", "prompt", "started"}]}`, newest first;
//! * `get` `{"id"}` → `{"id", "status", "done", "lines": ["..."], "pending": [{"call", "tool", "summary"}]}`;
//! * `stop` `{"id"}` → `{"ok": true}`; `decide` `{"run", "call", "verdict": "approve" | "deny"}` → `{"ok": true}`.

use iyakki_sdk_tile::kit::Source;
use iyakki_sdk_tile::ports::Shared;
use iyakki_ui_sdk::runs::{Pending, RunRow, RunView, RunsError, RunsPort};
use serde_json::{json, Value};

/// The sentence when the door gave no reason.
const UNAVAILABLE: &str = "The runs are not available now.";

pub struct CoreRuns<S: Source> {
    door: Shared<S>,
}

impl<S: Source> CoreRuns<S> {
    pub fn new(door: Shared<S>) -> CoreRuns<S> {
        CoreRuns { door }
    }

    fn call(&mut self, method: &str, args: Value) -> Result<Value, RunsError> {
        let v = self.door.call("runs", method, &args).map_err(|e| RunsError(if e.trim().is_empty() { UNAVAILABLE.to_string() } else { e }))?;
        match v.get("error").and_then(Value::as_str) {
            Some(e) => Err(RunsError(e.to_string())),
            None => Ok(v),
        }
    }
}

fn text(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or_default().to_string()
}

impl<S: Source> RunsPort for CoreRuns<S> {
    fn list(&mut self) -> Result<Vec<RunRow>, RunsError> {
        let v = self.call("list", json!({}))?;
        Ok(v.get("runs").and_then(Value::as_array).map(|a| a.iter().map(|r| RunRow { id: text(r, "id"), status: text(r, "status"), prompt: text(r, "prompt") }).collect()).unwrap_or_default())
    }

    fn get(&mut self, id: &str) -> Result<RunView, RunsError> {
        let v = self.call("get", json!({ "id": id }))?;
        Ok(RunView {
            id: text(&v, "id"),
            status: text(&v, "status"),
            lines: v.get("lines").and_then(Value::as_array).map(|a| a.iter().filter_map(|l| l.as_str().map(str::to_string)).collect()).unwrap_or_default(),
            pending: v.get("pending").and_then(Value::as_array).map(|a| a.iter().map(|p| Pending { call: text(p, "call"), tool: text(p, "tool"), summary: text(p, "summary") }).collect()).unwrap_or_default(),
        })
    }

    fn stop(&mut self, id: &str) -> Result<(), RunsError> {
        self.call("stop", json!({ "id": id })).map(|_| ())
    }

    fn decide(&mut self, run: &str, call: &str, approve: bool) -> Result<(), RunsError> {
        self.call("decide", json!({ "run": run, "call": call, "verdict": if approve { "approve" } else { "deny" } })).map(|_| ())
    }
}
