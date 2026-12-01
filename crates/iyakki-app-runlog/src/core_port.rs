//! The core-backed RUNS (full screen) port of the WASM tile (row F-SDK-329): the app's [`RunLogPort`] over the tile's one door, `call("runlog", method, json)`. The host
//! checks the manifest's capability (`runlog`) before a call reaches the core; the core answers only for the signed-in person's own recorded runs and detached jobs, checks
//! the hash chain of a record it opens (a broken one is audited as `runs.tampered`), deletes only the person's own run (audited as `runs.delete`), stops a job
//! (`job.stop`) and redacts the job's output. The copy slot is the `clipboard` domain of the same tile host (a second capability). A host that does not know the domain
//! refuses each call and the port says so in words.
//!
//! The wire, one JSON object each way (a refusal is `{"error": "..."}`; every event is an object with a `kind`):
//!
//! * `list` → `{"runs": [{"id", "started", "prompt", "status", "tool_calls", "task_id", "row", "agent"}]}` (the three last are strings or null);
//! * `load` `{"id"}` → `{"found": false}` or `{"found": true, "log": {"id", "prompt", "events": [Event]}, "integrity": {"ok": true} | {"tampered": "why"}}`; an event is
//!   `{"kind": "model", "text", "calls": [{"name", "args"}]}`, `approval {summary, detail}`, `decision {name, approved, by}`, `tool_result {name, ok, text}`,
//!   `usage {tokens, cost_cents, files, seconds}`, `note {text}`, `timing {first_token_ms, first_text_ms, total_ms, model_ms, tools_ms, overhead_ms, thinking_ms}`,
//!   `final {text}`, `failed {error}`, `stopped {reason}` or `hidden`;
//! * `delete` `{"id"}`; `jobs` → `{"jobs": [{"id", "label", "command", "state": {"kind": "running" | "succeeded" | "failed" | "stopped" | "lost", "code"}, "started_ms",
//!   "ended_ms", "progress": number | null, "last_line", "last_active_ms"}]}`; `job_log_len` `{"id"}` → `{"n"}`; `job_log` `{"id", "max"}` → `{"text"}`; `stop_job` `{"id"}`;
//!   `dismiss_job` `{"id"}`; `now_ms` → `{"t"}`.

use iyakki_sdk_tile::kit::Source;
use iyakki_sdk_tile::ports::Shared;
use iyakki_ui_sdk::runlog::{Call, Integrity, Job, JobState, RunEvent, RunLog, RunLogPort, RunMeta};
use serde_json::{json, Value};

/// The sentence when the door gave no reason.
const UNAVAILABLE: &str = "The runs are not available now.";

pub struct CoreRunLog<S: Source> {
    door: Shared<S>,
}

impl<S: Source> CoreRunLog<S> {
    pub fn new(door: Shared<S>) -> CoreRunLog<S> {
        CoreRunLog { door }
    }

    fn call(&mut self, method: &str, args: Value) -> Result<Value, String> {
        let v = self.door.call("runlog", method, &args).map_err(|e| if e.trim().is_empty() { UNAVAILABLE.to_string() } else { e })?;
        match v.get("error").and_then(Value::as_str) {
            Some(e) => Err(e.to_string()),
            None => Ok(v),
        }
    }
}

fn text(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn num(v: &Value, k: &str) -> u64 {
    v.get(k).and_then(Value::as_u64).unwrap_or(0)
}

fn opt(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::to_string)
}

fn event_of(e: &Value) -> RunEvent {
    match e.get("kind").and_then(Value::as_str).unwrap_or("") {
        "model" => RunEvent::Model {
            text: text(e, "text"),
            calls: e.get("calls").and_then(Value::as_array).map(|a| a.iter().map(|c| Call { name: text(c, "name"), args_text: text(c, "args") }).collect()).unwrap_or_default(),
        },
        "approval" => RunEvent::Approval { summary: text(e, "summary"), detail: text(e, "detail") },
        "decision" => RunEvent::Decision { name: text(e, "name"), approved: e.get("approved").and_then(Value::as_bool).unwrap_or(false), by: text(e, "by") },
        "tool_result" => RunEvent::ToolResult { name: text(e, "name"), ok: e.get("ok").and_then(Value::as_bool).unwrap_or(false), text: text(e, "text") },
        "usage" => RunEvent::Usage { tokens: num(e, "tokens"), cost_cents: e.get("cost_cents").and_then(Value::as_f64).unwrap_or(0.0), files: num(e, "files") as u32, seconds: num(e, "seconds") },
        "note" => RunEvent::Note { text: text(e, "text") },
        "timing" => RunEvent::Timing {
            first_token_ms: num(e, "first_token_ms"),
            first_text_ms: num(e, "first_text_ms"),
            total_ms: num(e, "total_ms"),
            model_ms: num(e, "model_ms"),
            tools_ms: num(e, "tools_ms"),
            overhead_ms: num(e, "overhead_ms"),
            thinking_ms: num(e, "thinking_ms"),
        },
        "final" => RunEvent::Final { text: text(e, "text") },
        "failed" => RunEvent::Failed { error: text(e, "error") },
        "stopped" => RunEvent::Stopped { reason: text(e, "reason") },
        _ => RunEvent::Hidden,
    }
}

fn state_of(s: &Value) -> JobState {
    match s.get("kind").and_then(Value::as_str).unwrap_or("") {
        "running" => JobState::Running,
        "succeeded" => JobState::Succeeded,
        "failed" => JobState::Failed(s.get("code").and_then(Value::as_i64).unwrap_or(1) as i32),
        "stopped" => JobState::Stopped,
        _ => JobState::Lost,
    }
}

impl<S: Source> RunLogPort for CoreRunLog<S> {
    fn list(&mut self) -> Result<Vec<RunMeta>, String> {
        let v = self.call("list", json!({}))?;
        Ok(v.get("runs")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|r| RunMeta { id: text(r, "id"), started: num(r, "started"), prompt: text(r, "prompt"), status: text(r, "status"), tool_calls: num(r, "tool_calls") as usize, task_id: opt(r, "task_id"), row: opt(r, "row"), agent: opt(r, "agent") })
                    .collect()
            })
            .unwrap_or_default())
    }

    fn load(&mut self, id: &str) -> Option<(RunLog, Integrity)> {
        let v = self.call("load", json!({ "id": id })).ok()?;
        if v.get("found").and_then(Value::as_bool) != Some(true) {
            return None;
        }
        let log = v.get("log")?;
        let events = log.get("events").and_then(Value::as_array).map(|a| a.iter().map(event_of).collect()).unwrap_or_default();
        let integrity = match v.get("integrity").and_then(|i| i.get("tampered")).and_then(Value::as_str) {
            Some(why) => Integrity::Tampered(why.to_string()),
            None => Integrity::Verified,
        };
        Some((RunLog { id: text(log, "id"), prompt: text(log, "prompt"), events }, integrity))
    }

    fn delete(&mut self, id: &str) -> Result<(), String> {
        self.call("delete", json!({ "id": id })).map(|_| ())
    }

    fn jobs(&mut self) -> Result<Vec<Job>, String> {
        let v = self.call("jobs", json!({}))?;
        Ok(v.get("jobs")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|j| Job {
                        id: text(j, "id"),
                        label: text(j, "label"),
                        command: text(j, "command"),
                        state: state_of(j.get("state").unwrap_or(&Value::Null)),
                        started_ms: num(j, "started_ms"),
                        ended_ms: num(j, "ended_ms"),
                        progress: j.get("progress").and_then(Value::as_f64).map(|p| p as f32),
                        last_line: text(j, "last_line"),
                        last_active_ms: num(j, "last_active_ms"),
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    fn job_log_len(&mut self, id: &str) -> u64 {
        self.call("job_log_len", json!({ "id": id })).map(|v| num(&v, "n")).unwrap_or(0)
    }

    fn job_log(&mut self, id: &str, max: usize) -> Result<String, String> {
        self.call("job_log", json!({ "id": id, "max": max })).map(|v| text(&v, "text"))
    }

    fn stop_job(&mut self, id: &str) -> Result<(), String> {
        self.call("stop_job", json!({ "id": id })).map(|_| ())
    }

    fn dismiss_job(&mut self, id: &str) -> Result<(), String> {
        self.call("dismiss_job", json!({ "id": id })).map(|_| ())
    }

    fn now_ms(&mut self) -> u64 {
        self.call("now_ms", json!({})).map(|v| num(&v, "t")).unwrap_or(0)
    }

    fn copy(&mut self, text: &str) {
        // the person's copy slot is the clipboard domain of the tile host (its own capability, `clipboard`)
        let _ = self.door.call("clipboard", "copy", &json!({ "text": text }));
    }
}
