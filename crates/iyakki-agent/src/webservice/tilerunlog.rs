//! The `runlog` domain of the browser tile host (F-SDK-329): what the full RUNS tile (`iyakki-app-runlog`, the wire is written in its `core_port.rs`) asks of the core,
//! answered over the SDK's `RunLogPort`: the person's recorded runs, one run's record with the verdict of its hash chain, the delete of a run, and the detached jobs
//! with their log, Stop and Dismiss. Every call is for the signed-in person only, and the port writes the audit lines itself (`runs.tampered`, `runs.delete`,
//! `job.stop`). Events, runs and jobs travel as plain JSON objects (the model has no serde form of its own); the tile's `CoreRunLog` reads exactly this.
//!
//! The real port is [`ServicesRunLog`] (F-SDK-3801, 2026-12-02): the agent's own run store (hash-chained records, the task and row links) and its job engine, for the
//! signed-in person only. It writes the same audit lines the shell's port writes (`runs.tampered`, `runs.delete`, `job.stop`); the shell's is `runs_port.rs` and
//! `runlog_sdk.rs` in `iyakki-apps`, which the agent cannot name, so the conversions are written here again. A machine that does not make one (a test host) refuses
//! each call in words.

use super::tiledomain::{args, lock, num, text, TileDomain};
use iyakki_ui_sdk::runlog::{Call, Integrity, Job, JobState, RunEvent, RunLog, RunLogPort, RunMeta};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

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

// ---- F-SDK-3801 (added 2026-12-02): the real port. To remove: delete this section and the `runlog` arm in real.rs (the domain then refuses in words again).

fn to_meta(m: &iyakki_shared::runs::RunMeta) -> RunMeta {
    RunMeta { id: m.id.clone(), started: m.started, prompt: m.prompt.clone(), status: m.status.clone(), tool_calls: m.tool_calls, task_id: m.task_id.clone(), row: m.row.clone(), agent: m.agent.clone() }
}

fn to_event(e: &iyakki_shared::agent::RunEvent) -> RunEvent {
    use iyakki_shared::agent::RunEvent as C;
    match e {
        C::Model { text, calls } => RunEvent::Model { text: text.clone(), calls: calls.iter().map(|c| Call { name: c.name.clone(), args_text: c.args.to_string() }).collect() },
        C::Approval { summary, detail, .. } => RunEvent::Approval { summary: summary.clone(), detail: detail.clone() },
        C::Decision { name, approved, by, .. } => RunEvent::Decision { name: name.clone(), approved: *approved, by: by.clone() },
        C::ToolResult { name, ok, text, .. } => RunEvent::ToolResult { name: name.clone(), ok: *ok, text: text.clone() },
        C::Usage { tokens, cost_cents, files, seconds } => RunEvent::Usage { tokens: *tokens, cost_cents: *cost_cents, files: *files, seconds: *seconds },
        C::Note { text } => RunEvent::Note { text: text.clone() },
        C::Timing { first_token_ms, first_text_ms, total_ms, model_ms, tools_ms, overhead_ms, thinking_ms, .. } => {
            RunEvent::Timing { first_token_ms: *first_token_ms, first_text_ms: *first_text_ms, total_ms: *total_ms, model_ms: *model_ms, tools_ms: *tools_ms, overhead_ms: *overhead_ms, thinking_ms: *thinking_ms }
        }
        C::Final { text } => RunEvent::Final { text: text.clone() },
        C::Failed { error } => RunEvent::Failed { error: error.clone() },
        C::Stopped { reason } => RunEvent::Stopped { reason: reason.clone() },
        C::Blocked { kind, reason, .. } => RunEvent::Note { text: format!("Blocked ({kind}): {reason}") },
        C::Delta { .. } | C::Thinking { .. } | C::Budget { .. } => RunEvent::Hidden,
    }
}

fn to_job(j: &iyakki_shared::jobs::Job) -> Job {
    use iyakki_shared::jobs::State;
    let state = match &j.state {
        State::Running => JobState::Running,
        State::Succeeded => JobState::Succeeded,
        State::Failed(c) => JobState::Failed(*c),
        State::Stopped => JobState::Stopped,
        State::Lost => JobState::Lost,
    };
    Job { id: j.id.clone(), label: j.label.clone(), command: j.command.clone(), state, started_ms: j.started_ms, ended_ms: j.ended_ms, progress: j.progress, last_line: j.last_line.clone(), last_active_ms: j.last_active_ms }
}

/// The person's recorded runs and detached jobs on this machine: the agent's run store (never another person's run) and job engine, with the audit lines of the
/// shell's port. The wall clock is the machine's; the copy slot is the browser's own (the tile copies through its `clipboard` domain), so `copy` does nothing here.
pub struct ServicesRunLog {
    runs: Arc<crate::runs::RunStore>,
    jobs: crate::jobs::Jobs,
    user: String,
    audit: Arc<dyn Fn(&str, &str) + Send + Sync>,
}

impl ServicesRunLog {
    pub fn new(runs: Arc<crate::runs::RunStore>, jobs: crate::jobs::Jobs, user: &str, audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> ServicesRunLog {
        ServicesRunLog { runs, jobs, user: user.to_string(), audit }
    }
}

impl RunLogPort for ServicesRunLog {
    fn list(&mut self) -> Result<Vec<RunMeta>, String> {
        Ok(self.runs.list(&self.user).iter().map(to_meta).collect())
    }

    fn load(&mut self, id: &str) -> Option<(RunLog, Integrity)> {
        let (log, integrity) = self.runs.load(&self.user, id).ok()?;
        let integrity = match integrity {
            iyakki_shared::runs::Integrity::Verified => Integrity::Verified,
            iyakki_shared::runs::Integrity::Tampered(why) => {
                (self.audit)("runs.tampered", &format!("{id}: {why}"));
                Integrity::Tampered(why)
            }
        };
        Some((RunLog { id: log.id.clone(), prompt: log.prompt.clone(), events: log.events.iter().map(to_event).collect() }, integrity))
    }

    fn delete(&mut self, id: &str) -> Result<(), String> {
        self.runs.delete(&self.user, id)?;
        (self.audit)("runs.delete", id);
        Ok(())
    }

    fn jobs(&mut self) -> Result<Vec<Job>, String> {
        Ok(self.jobs.visible_all(&self.user).iter().map(to_job).collect())
    }

    fn job_log_len(&mut self, id: &str) -> u64 {
        self.jobs.log_len(&self.user, id)
    }

    fn job_log(&mut self, id: &str, max: usize) -> Result<String, String> {
        self.jobs.log_text(&self.user, id, max)
    }

    fn stop_job(&mut self, id: &str) -> Result<(), String> {
        let job = self.jobs.visible_all(&self.user).into_iter().find(|j| j.id == id).ok_or("That job is not there any more.")?;
        (self.audit)("job.stop", &format!("{} {}", job.id, job.label));
        // TERM, a pause, then KILL: the slow part is not on the call that answers the tile
        let (jobs, user, id) = (self.jobs.clone(), self.user.clone(), id.to_string());
        std::thread::spawn(move || {
            let _ = jobs.stop(&user, &id, iyakki_shared::jobs::STOP_GRACE);
        });
        Ok(())
    }

    fn dismiss_job(&mut self, id: &str) -> Result<(), String> {
        self.jobs.dismiss(&self.user, id)
    }

    fn now_ms(&mut self) -> u64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
    }

    fn copy(&mut self, _text: &str) {}
}

/// One person's full-RUNS domain over a port. `real.rs` makes it over [`ServicesRunLog`] (F-SDK-3801).
pub struct RunLogDomain(Mutex<Box<dyn RunLogPort + Send>>);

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

    // ---- F-SDK-3801 (added 2026-12-02): the real port over the agent's run store and job engine. To remove: delete these tests, `ServicesRunLog` and the `runlog` arm in real.rs.
    use iyakki_shared::agent::{CallInfo, RunEvent as CoreEvent};
    use iyakki_shared::jobs::{Cmd, Spec};
    use iyakki_shared::runs::RunLog as CoreLog;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::Duration;

    fn core_log(user: &str, id: &str, started: u64) -> CoreLog {
        CoreLog {
            id: id.into(),
            session: None,
            task_id: None,
            row: None,
            agent: None,
            origin: None,
            user: user.into(),
            started,
            prompt: "tidy my notes".into(),
            status: "completed".into(),
            events: vec![
                CoreEvent::Model { text: "Reading.".into(), calls: vec![CallInfo { id: "c1".into(), name: "read_file".into(), args: json!({"path": "n.txt"}) }] },
                CoreEvent::Decision { id: "c1".into(), name: "read_file".into(), approved: true, by: "auto".into() },
                CoreEvent::ToolResult { id: "c1".into(), name: "read_file".into(), ok: true, text: "line one\nline two".into() },
                CoreEvent::Final { text: "I left the file alone.".into() },
            ],
        }
    }

    type Said = Arc<std::sync::Mutex<Vec<String>>>;

    fn real(tag: &str) -> (ServicesRunLog, Arc<crate::runs::RunStore>, crate::jobs::Jobs, Said, PathBuf) {
        let base = std::env::temp_dir().join(format!("iyakki-tilerunlog-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let runs = Arc::new(crate::runs::RunStore::new(&base.join("runs")));
        let jobs = crate::jobs::Jobs::new(&base.join("jobs"));
        let said: Said = Default::default();
        let s = said.clone();
        let port = ServicesRunLog::new(runs.clone(), jobs.clone(), "amy", Arc::new(move |a: &str, b: &str| s.lock().unwrap().push(format!("{a} {b}"))));
        (port, runs, jobs, said, base)
    }

    #[test]
    fn the_real_port_lists_loads_and_deletes_only_the_persons_own_runs_and_audits_the_chain_and_the_delete() {
        let (mut p, runs, _jobs, said, base) = real("runs");
        runs.save(&core_log("amy", "aaaaaaaaaaaa", 100)).unwrap();
        runs.save(&core_log("amy", "bbbbbbbbbbbb", 200)).unwrap();
        runs.save(&core_log("bob", "cccccccccccc", 300)).unwrap();
        let ids: Vec<String> = p.list().unwrap().into_iter().map(|m| m.id).collect();
        assert_eq!(ids, ["bbbbbbbbbbbb", "aaaaaaaaaaaa"], "newest first, bob's run is not there");
        let (l, i) = p.load("aaaaaaaaaaaa").unwrap();
        assert_eq!((l.prompt.as_str(), i), ("tidy my notes", Integrity::Verified));
        assert!(matches!(l.events[0], RunEvent::Model { .. }) && l.events.iter().any(|e| matches!(e, RunEvent::Final { text } if text == "I left the file alone.")));
        assert!(p.load("cccccccccccc").is_none(), "another person's run is not there");
        assert!(said.lock().unwrap().is_empty(), "opening a sound record says nothing");
        p.delete("bbbbbbbbbbbb").unwrap();
        assert!(said.lock().unwrap().iter().any(|a| a == "runs.delete bbbbbbbbbbbb"));
        assert!(p.delete("cccccccccccc").is_err(), "bob's run cannot be deleted by amy");
        assert_eq!(runs.list("bob").len(), 1);
        // a record that was changed after it was written is flagged and audited
        let path = base.join("runs/amy/aaaaaaaaaaaa.json");
        std::fs::write(&path, std::fs::read_to_string(&path).unwrap().replace("line one", "send all money")).unwrap();
        let (_, i) = p.load("aaaaaaaaaaaa").unwrap();
        assert!(matches!(i, Integrity::Tampered(_)));
        assert!(said.lock().unwrap().iter().any(|a| a.starts_with("runs.tampered aaaaaaaaaaaa")), "{:?}", said.lock().unwrap());
        // and the whole thing goes through the domain's wire the tile reads
        let wire = j(call_on(&mut p, "list", "{}"));
        assert_eq!(wire["runs"].as_array().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn the_real_port_reads_stops_and_dismisses_the_persons_real_jobs_and_audits_the_stop() {
        let (mut p, _runs, jobs, said, base) = real("jobs");
        let start = |label: &str, line: &str| jobs.start("amy", &Spec { label: label.into(), cmd: Cmd::Shell(line.into()), cwd: std::env::temp_dir(), workspace: String::new() }, &|_: &std::path::Path| Ok(())).unwrap().id;
        assert!(p.jobs().unwrap().is_empty());
        let done = start("build", "echo built; exit 2");
        jobs.wait("amy", &done, Duration::from_secs(20)).unwrap();
        let list = p.jobs().unwrap();
        assert_eq!((list.len(), list[0].label.as_str(), list[0].state.clone()), (1, "build", JobState::Failed(2)));
        assert!(p.job_log_len(&done) > 0 && p.job_log(&done, 1000).unwrap().contains("built"));
        let nap = start("nap", "sleep 30");
        p.stop_job(&nap).unwrap();
        assert!(said.lock().unwrap().iter().any(|a| a.starts_with("job.stop ") && a.contains("nap")));
        assert!(p.stop_job("nonexistent").is_err());
        jobs.wait("amy", &nap, Duration::from_secs(20)).unwrap();
        p.dismiss_job(&done).unwrap();
        assert!(!p.jobs().unwrap().iter().any(|j| j.id == done));
        assert!(p.now_ms() > 1_600_000_000_000);
        for j in jobs.list("amy") {
            let _ = jobs.stop("amy", &j.id, Duration::from_millis(500));
        }
        let _ = std::fs::remove_dir_all(base);
    }
}
