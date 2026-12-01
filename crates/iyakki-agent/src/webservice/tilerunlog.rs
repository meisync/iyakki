//! The `runlog` domain of the browser tile host (F-SDK-329): what the full RUNS tile (`iyakki-app-runlog`, the wire is written in its `core_port.rs`) asks of the core,
//! answered over the SDK's `RunLogPort`: the person's recorded runs, one run's record with the verdict of its hash chain, the delete of a run, and the detached jobs
//! with their log, Stop and Dismiss. Every call is for the signed-in person only, and the port writes the audit lines itself (`runs.tampered`, `runs.delete`,
//! `job.stop`). Events, runs and jobs travel as plain JSON objects (the model has no serde form of its own); the tile's `CoreRunLog` reads exactly this.
//!
//! There is no real port for this domain yet: the shell's is over the older adapter's bridge (`runs_port.rs` in `iyakki-apps`: the hash-chained run records, the task
//! links, the job engine and the shell's copy slot), and the agent's tile host has no handle on those stores. A machine without one refuses each call in words
//! (F-SDK-3801).

use super::tiledomain::{args, lock, num, text, TileDomain};
use iyakki_ui_sdk::runlog::{Integrity, Job, JobState, RunEvent, RunLog, RunLogPort, RunMeta};
use serde_json::{json, Value};
use std::sync::Mutex;

fn failed(e: String) -> String {
    json!({ "error": e }).to_string()
}

fn event_json(e: &RunEvent) -> Value {
    match e {
        RunEvent::Model { text, calls } => json!({ "kind": "model", "text": text, "calls": calls.iter().map(|c| json!({ "name": c.name, "args": c.args_text })).collect::<Vec<_>>() }),
        RunEvent::Approval { summary, detail } => json!({ "kind": "approval", "summary": summary, "detail": detail }),
        RunEvent::Decision { name, approved, by } => json!({ "kind": "decision", "name": name, "approved": approved, "by": by }),
        RunEvent::ToolResult { name, ok, text } => json!({ "kind": "tool_result", "name": name, "ok": ok, "text": text }),
        RunEvent::Usage { tokens, cost_cents, files, seconds } => json!({ "kind": "usage", "tokens": tokens, "cost_cents": cost_cents, "files": files, "seconds": seconds }),
        RunEvent::Note { text } => json!({ "kind": "note", "text": text }),
        RunEvent::Timing { first_token_ms, first_text_ms, total_ms, model_ms, tools_ms, overhead_ms, thinking_ms } => json!({
            "kind": "timing", "first_token_ms": first_token_ms, "first_text_ms": first_text_ms, "total_ms": total_ms, "model_ms": model_ms, "tools_ms": tools_ms, "overhead_ms": overhead_ms, "thinking_ms": thinking_ms
        }),
        RunEvent::Final { text } => json!({ "kind": "final", "text": text }),
        RunEvent::Failed { error } => json!({ "kind": "failed", "error": error }),
        RunEvent::Stopped { reason } => json!({ "kind": "stopped", "reason": reason }),
        RunEvent::Hidden => json!({ "kind": "hidden" }),
    }
}

fn meta_json(m: &RunMeta) -> Value {
    json!({ "id": m.id, "started": m.started, "prompt": m.prompt, "status": m.status, "tool_calls": m.tool_calls, "task_id": m.task_id, "row": m.row, "agent": m.agent })
}

fn log_json(l: &RunLog) -> Value {
    json!({ "id": l.id, "prompt": l.prompt, "events": l.events.iter().map(event_json).collect::<Vec<_>>() })
}

fn state_json(s: &JobState) -> Value {
    match s {
        JobState::Running => json!({ "kind": "running" }),
        JobState::Succeeded => json!({ "kind": "succeeded" }),
        JobState::Failed(c) => json!({ "kind": "failed", "code": c }),
        JobState::Stopped => json!({ "kind": "stopped" }),
        JobState::Lost => json!({ "kind": "lost" }),
    }
}

fn job_json(j: &Job) -> Value {
    json!({
        "id": j.id, "label": j.label, "command": j.command, "state": state_json(&j.state), "started_ms": j.started_ms, "ended_ms": j.ended_ms,
        "progress": j.progress, "last_line": j.last_line, "last_active_ms": j.last_active_ms
    })
}

/// Run one call of the tile on a port; the text is the JSON `CoreRunLog` decodes. A refusal is `{"error": "..."}`.
pub fn call_on(port: &mut dyn RunLogPort, method: &str, json: &str) -> Result<String, String> {
    let a = args(json)?;
    Ok(match method {
        "list" => match port.list() {
            Ok(r) => json!({ "runs": r.iter().map(meta_json).collect::<Vec<_>>() }).to_string(),
            Err(e) => failed(e),
        },
        "load" => match port.load(text(&a, "id")) {
            Some((log, integrity)) => json!({
                "found": true,
                "log": log_json(&log),
                "integrity": match integrity { Integrity::Verified => json!({ "ok": true }), Integrity::Tampered(why) => json!({ "tampered": why }) },
            })
            .to_string(),
            None => json!({ "found": false }).to_string(),
        },
        "delete" => match port.delete(text(&a, "id")) {
            Ok(()) => json!({}).to_string(),
            Err(e) => failed(e),
        },
        "jobs" => match port.jobs() {
            Ok(j) => json!({ "jobs": j.iter().map(job_json).collect::<Vec<_>>() }).to_string(),
            Err(e) => failed(e),
        },
        "job_log_len" => json!({ "n": port.job_log_len(text(&a, "id")) }).to_string(),
        "job_log" => match port.job_log(text(&a, "id"), (num(&a, "max") as usize).min(iyakki_ui_sdk::runlog::LOG_BYTES)) {
            Ok(t) => json!({ "text": t }).to_string(),
            Err(e) => failed(e),
        },
        "stop_job" => match port.stop_job(text(&a, "id")) {
            Ok(()) => json!({}).to_string(),
            Err(e) => failed(e),
        },
        "dismiss_job" => match port.dismiss_job(text(&a, "id")) {
            Ok(()) => json!({}).to_string(),
            Err(e) => failed(e),
        },
        "now_ms" => json!({ "t": port.now_ms() }).to_string(),
        _ => return Err("unknown method".into()),
    })
}

/// One person's full-RUNS domain over a port. Not made by `real.rs` until the real port exists (F-SDK-3801).
#[allow(dead_code)]
pub struct RunLogDomain(Mutex<Box<dyn RunLogPort + Send>>);

#[allow(dead_code)]
impl RunLogDomain {
    pub fn new(port: Box<dyn RunLogPort + Send>) -> RunLogDomain {
        RunLogDomain(Mutex::new(port))
    }
}

impl TileDomain for RunLogDomain {
    fn call(&self, method: &str, json: &str, _audit: &dyn Fn(&str, &str)) -> Result<String, String> {
        call_on(&mut **lock(&self.0), method, json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_ui_sdk::runlog::MemRunLog;

    fn j(r: Result<String, String>) -> Value {
        serde_json::from_str(&r.unwrap()).unwrap()
    }

    #[test]
    fn the_runs_and_one_record_leave_in_the_wire_the_tile_reads_with_the_verdict_of_the_chain() {
        let mut m = MemRunLog::demo();
        let list = j(call_on(&mut m, "list", "{}"));
        let runs = list["runs"].as_array().unwrap();
        assert_eq!(runs.len(), 3);
        assert_eq!((runs[0]["id"].as_str(), runs[0]["prompt"].as_str(), runs[0]["task_id"].as_str(), runs[1]["task_id"].is_null()), (Some("r1"), Some("Tidy the notes folder"), Some("t7"), true));
        let one = j(call_on(&mut m, "load", r#"{"id":"r1"}"#));
        assert_eq!((one["found"].as_bool(), one["integrity"]["ok"].as_bool(), one["log"]["prompt"].as_str()), (Some(true), Some(true), Some("Tidy the notes folder")));
        assert_eq!(one["log"]["events"][0]["kind"], "model", "the demo's first event is the model's turn");
        assert!(one["log"]["events"].as_array().unwrap().iter().any(|e| e["kind"] == "final" && e["text"] == "I left the files alone."));
        let bad = j(call_on(&mut m, "load", r#"{"id":"r3"}"#));
        assert_eq!(bad["integrity"]["tampered"], "line 3 does not follow line 2");
        assert!(m.audit().iter().any(|(a, _)| a == "runs.tampered"), "the port audited the broken chain: {:?}", m.audit());
        assert_eq!(j(call_on(&mut m, "load", r#"{"id":"nope"}"#)), json!({ "found": false }));
    }

    #[test]
    fn every_event_kind_has_its_object() {
        let all = vec![
            RunEvent::Model { text: "t".into(), calls: vec![iyakki_ui_sdk::runlog::Call { name: "read_file".into(), args_text: "{}".into() }] },
            RunEvent::Approval { summary: "s".into(), detail: "d".into() },
            RunEvent::Decision { name: "n".into(), approved: true, by: "user".into() },
            RunEvent::ToolResult { name: "n".into(), ok: false, text: "x".into() },
            RunEvent::Usage { tokens: 5, cost_cents: 1.5, files: 2, seconds: 3 },
            RunEvent::Note { text: "n".into() },
            RunEvent::Timing { first_token_ms: 1, first_text_ms: 2, total_ms: 3, model_ms: 4, tools_ms: 5, overhead_ms: 6, thinking_ms: 7 },
            RunEvent::Final { text: "f".into() },
            RunEvent::Failed { error: "e".into() },
            RunEvent::Stopped { reason: "r".into() },
            RunEvent::Hidden,
        ];
        let kinds: Vec<String> = all.iter().map(|e| event_json(e)["kind"].as_str().unwrap().to_string()).collect();
        assert_eq!(kinds, ["model", "approval", "decision", "tool_result", "usage", "note", "timing", "final", "failed", "stopped", "hidden"]);
        assert_eq!(event_json(&all[6])["thinking_ms"], 7);
        assert_eq!(event_json(&all[0])["calls"][0]["args"], "{}");
    }

    #[test]
    fn a_run_is_deleted_a_refusal_is_the_sentence_and_the_jobs_their_log_stop_and_dismiss_go_through_the_port() {
        let mut m = MemRunLog::demo();
        assert_eq!(j(call_on(&mut m, "delete", r#"{"id":"r2"}"#)), json!({}));
        assert!(!m.run_ids().contains(&"r2".to_string()));
        assert!(m.audit().iter().any(|(a, s)| a == "runs.delete" && s == "r2"));
        m.refuse_delete("That run belongs to a task.");
        assert_eq!(j(call_on(&mut m, "delete", r#"{"id":"r1"}"#))["error"], "That run belongs to a task.");
        let jobs = j(call_on(&mut m, "jobs", "{}"));
        let first = &jobs["jobs"][0];
        let id = first["id"].as_str().unwrap().to_string();
        assert_eq!(first["state"]["kind"], "running");
        assert!(j(call_on(&mut m, "job_log_len", &json!({ "id": id }).to_string()))["n"].as_u64().unwrap() > 0);
        assert!(j(call_on(&mut m, "job_log", &json!({ "id": id, "max": 100 }).to_string()))["text"].as_str().unwrap().contains("page 1 of 30"));
        assert_eq!(j(call_on(&mut m, "stop_job", &json!({ "id": id }).to_string())), json!({}));
        assert_eq!(m.stops(), vec![id.clone()]);
        assert_eq!(j(call_on(&mut m, "now_ms", "{}")), json!({ "t": 1_000_000 }));
        m.fail_next("The jobs are not available now.");
        assert_eq!(j(call_on(&mut m, "jobs", "{}"))["error"], "The jobs are not available now.");
        assert!(call_on(&mut m, "nope", "{}").is_err());
        assert!(call_on(&mut m, "list", "not json").is_err());
    }
}
