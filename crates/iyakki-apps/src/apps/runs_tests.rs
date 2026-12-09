//! The RUNS records in the shell: the conversion of the core's run records and jobs to the plain types of the tile API, and the run port the SDK RUNS reads
//! through. F-SDK-330: the older RUNS screen (`runs.rs` over `iyakki-tile-runlog`) is deleted; the screen tests are the SDK app's (`runlog_sdk.rs`, the
//! crate `iyakki-app-runlog`).

use iyakki_agent::agent::CallInfo;
use iyakki_shared::agent::RunEvent;
use iyakki_shared::runs::{Integrity, RunLog, RunMeta};
use serde_json::json;

use super::runs_port::{to_log, Bridge, RunsPort};

fn log(user: &str, id: &str, started: u64) -> RunLog {
    RunLog {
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
            RunEvent::Model { text: "Reading.".into(), calls: vec![CallInfo { id: "c1".into(), name: "read_file".into(), args: json!({"path": "n.txt"}) }] },
            RunEvent::Decision { id: "c1".into(), name: "read_file".into(), approved: true, by: "auto".into() },
            RunEvent::ToolResult { id: "c1".into(), name: "read_file".into(), ok: true, text: "line one\nline two".into() },
            RunEvent::Approval { id: "c2".into(), name: "write_file".into(), summary: "write 3 characters to /home/amy/n.txt".into(), detail: "@@ line 1 @@\n-old\n+new".into() },
            RunEvent::Decision { id: "c2".into(), name: "write_file".into(), approved: false, by: "user".into() },
            RunEvent::Final { text: "I left the file alone.".into() },
        ],
    }
}

fn task_log(user: &str, id: &str, started: u64, task: &str, agent: &str, row: &str) -> RunLog {
    RunLog { task_id: Some(task.into()), agent: Some(agent.into()), row: Some(row.into()), ..log(user, id, started) }
}


/// A run store in memory: the fake port of the tile.
struct FakePort {
    logs: std::cell::RefCell<Vec<(RunLog, Integrity)>>,
    audit: std::cell::RefCell<Vec<(String, String)>>,
    refuse_delete: bool,
}

impl FakePort {
    fn new(logs: Vec<(RunLog, Integrity)>) -> FakePort {
        FakePort { logs: std::cell::RefCell::new(logs), audit: Default::default(), refuse_delete: false }
    }
    fn meta(l: &RunLog) -> RunMeta {
        RunMeta { id: l.id.clone(), started: l.started, prompt: l.prompt.clone(), status: l.status.clone(), tool_calls: 1, model_ms: 0, tools_ms: 0, overhead_ms: 0, first_token_ms: 0, total_ms: 0, task_id: l.task_id.clone(), row: l.row.clone(), agent: l.agent.clone(), origin: None }
    }
}

impl RunsPort for FakePort {
    fn list(&self) -> Vec<RunMeta> {
        let mut v: Vec<RunMeta> = self.logs.borrow().iter().map(|(l, _)| FakePort::meta(l)).collect();
        v.sort_by(|a, b| b.started.cmp(&a.started));
        v
    }
    fn load(&self, id: &str) -> Option<(RunLog, Integrity)> {
        self.logs.borrow().iter().find(|(l, _)| l.id == id).cloned()
    }
    fn delete(&self, id: &str) -> Result<(), String> {
        if self.refuse_delete {
            return Err("The record is read-only.".into());
        }
        self.logs.borrow_mut().retain(|(l, _)| l.id != id);
        Ok(())
    }
    fn audit(&self, action: &str, subject: &str) {
        self.audit.borrow_mut().push((action.into(), subject.into()));
    }
}



// ---- the mirror of the tile crate: the plain records keep what the screens read -----------------------------------------------------------

#[test]
fn the_plain_run_events_of_the_tile_api_mirror_the_shared_ones() {
    use super::runs_port::{to_event, to_integrity, to_meta};
    use iyakki_tile_api::runs as api;
    let l = log("amy", "aaaaaaaaaaaa", 1);
    let mirrored = to_log(&l);
    assert_eq!((mirrored.id.as_str(), mirrored.prompt.as_str()), ("aaaaaaaaaaaa", "tidy my notes"));
    assert_eq!(mirrored.events.len(), l.events.len());
    match &mirrored.events[0] {
        api::RunEvent::Model { text, calls } => {
            assert_eq!(text, "Reading.");
            assert_eq!(calls, &[api::Call { name: "read_file".into(), args_text: "{\"path\":\"n.txt\"}".into() }]);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(mirrored.events[1], api::RunEvent::Decision { name: "read_file".into(), approved: true, by: "auto".into() });
    assert_eq!(mirrored.events[3], api::RunEvent::Approval { summary: "write 3 characters to /home/amy/n.txt".into(), detail: "@@ line 1 @@\n-old\n+new".into() });
    assert_eq!(mirrored.events[5], api::RunEvent::Final { text: "I left the file alone.".into() });
    // the events the record screen never draws become one hidden event; the others keep their numbers
    assert_eq!(to_event(&RunEvent::Delta { text: "x".into() }), api::RunEvent::Hidden);
    assert_eq!(to_event(&RunEvent::Thinking { text: "x".into(), secs: 2 }), api::RunEvent::Hidden);
    assert_eq!(to_event(&RunEvent::Usage { tokens: 5, cost_cents: 1.5, files: 2, seconds: 3 }), api::RunEvent::Usage { tokens: 5, cost_cents: 1.5, files: 2, seconds: 3 });
    assert_eq!(to_event(&RunEvent::Note { text: "retry".into() }), api::RunEvent::Note { text: "retry".into() });
    assert_eq!(to_event(&RunEvent::Failed { error: "e".into() }), api::RunEvent::Failed { error: "e".into() });
    assert_eq!(to_event(&RunEvent::Stopped { reason: "r".into() }), api::RunEvent::Stopped { reason: "r".into() });
    let timing = RunEvent::Timing { first_token_ms: 1, first_text_ms: 2, total_ms: 3, model_ms: 4, tools_ms: 5, overhead_ms: 6, pre_request_ms: 7, prepare_ms: 8, thinking_ms: 9, rounds: 10 };
    assert_eq!(to_event(&timing), api::RunEvent::Timing { first_token_ms: 1, first_text_ms: 2, total_ms: 3, model_ms: 4, tools_ms: 5, overhead_ms: 6, thinking_ms: 9 });
    assert_eq!(to_integrity(&Integrity::Verified), api::Integrity::Verified);
    assert_eq!(to_integrity(&Integrity::Tampered("why".into())), api::Integrity::Tampered("why".into()));
    // the meta keeps the task label
    let m = FakePortMeta::of(&task_log("amy", "bbbbbbbbbbbb", 2, "t1", "Agent 1", "F-APP-01"));
    assert_eq!(to_meta(&m).task_label(), m.task_label());
    assert_eq!(m.task_label(), "Task t1 · Agent 1 · F-APP-01");
}

struct FakePortMeta;
impl FakePortMeta {
    fn of(l: &RunLog) -> RunMeta {
        RunMeta { id: l.id.clone(), started: l.started, prompt: l.prompt.clone(), status: l.status.clone(), tool_calls: 1, model_ms: 0, tools_ms: 0, overhead_ms: 0, first_token_ms: 0, total_ms: 0, task_id: l.task_id.clone(), row: l.row.clone(), agent: l.agent.clone(), origin: None }
    }
}

#[test]
fn the_shell_bridge_without_a_context_has_no_jobs_and_an_unknown_job_is_refused() {
    use iyakki_tile_api::runs::{JobsPort, RunsPort as _};
    let port = FakePort::new(vec![]);
    let b = Bridge::runs_only(&port);
    assert!(b.visible(None).is_empty() && b.take_finished("w").is_empty());
    assert_eq!(b.log_len("j1"), 0);
    assert!(b.log_text("j1", 10).is_err() && b.dismiss("j1").is_err());
    b.stop_job("j1")();
    iyakki_tile_api::runs::RunsPort::audit(&b, "x", "y");
    assert_eq!(port.audit.borrow().as_slice(), [("x".to_string(), "y".to_string())]);
    assert!(b.list().is_empty());
}

#[test]
fn the_plain_job_of_the_tile_api_mirrors_the_shared_job_and_its_states() {
    use super::jobs_ui::{to_job, to_state};
    use iyakki_shared::jobs::{Job, State};
    use iyakki_tile_api::runs::{self as api, JobState};
    let pairs = [(State::Running, JobState::Running), (State::Succeeded, JobState::Succeeded), (State::Failed(2), JobState::Failed(2)), (State::Stopped, JobState::Stopped), (State::Lost, JobState::Lost)];
    for (a, b) in &pairs {
        assert_eq!(&to_state(a), b);
        assert_eq!(a.label(), b.label(), "the words of a state are the same on both sides");
    }
    assert_eq!(State::Failed(iyakki_shared::jobs::TIMED_OUT_EXIT).label(), JobState::Failed(api::TIMED_OUT_EXIT).label());
    assert_eq!(iyakki_shared::jobs::TIMED_OUT_EXIT, api::TIMED_OUT_EXIT);
    assert_eq!(iyakki_shared::jobs::STOP_GRACE, api::STOP_GRACE);
    let j = Job { id: "j1".into(), label: "build".into(), command: "iyakki quick-install registry".into(), cwd: "/".into(), owner: "amy".into(), workspace: "w".into(), pid: 7, state: State::Running, started_ms: 1_000, ended_ms: 0, progress: Some(40.0), last_line: "40%".into(), last_active_ms: 5_000, dismissed: false };
    let m = to_job(&j);
    assert_eq!((m.id.as_str(), m.label.as_str(), m.command.as_str(), m.progress, m.last_line.as_str()), ("j1", "build", "iyakki quick-install registry", Some(40.0), "40%"));
    // the same arithmetic on both sides
    for now in [1_000u64, 6_000, 90_000, 4_000_000] {
        assert_eq!((m.elapsed_secs(now), m.quiet_secs(now)), (j.elapsed_secs(now), j.quiet_secs(now)));
    }
    for s in [0u64, 59, 60, 3599, 3600, 90_000] {
        assert_eq!(api::fmt_duration(s), iyakki_shared::jobs::fmt_duration(s));
    }
    let done = Job { state: State::Failed(3), ended_ms: 9_000, ..j.clone() };
    assert_eq!(api::finish_line(&to_job(&done), 9_000), iyakki_shared::jobs::finish_line(&done).replace(&format!("after {}", iyakki_shared::jobs::fmt_duration(done.elapsed_secs(iyakki_shared::jobs::now_ms()))), "after 8s"));
    // the command the shell tells an install job by
    assert_eq!(iyakki_shared::quickinstall::item_of_command(&m.command), iyakki_shared::quickinstall::item_of(&j));
}
