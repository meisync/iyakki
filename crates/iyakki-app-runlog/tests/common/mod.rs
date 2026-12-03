//! Shared by the parity and picture tests: the older tile's two ports (`RunsPort`, `JobsPort` of `iyakki-tile-api`) over the SDK's in-memory port, so the
//! same data feeds both and what each does is one record (`MemRunLog::calls`, `audit`, `stops`).
//!
//! The older tile writes its own audit lines through `audit` (the SDK's port writes them itself), so the older side keeps its own record of them in
//! `audit_lines`; the `MemRunLog` under it also writes the SDK port's lines, which the test ignores for the older side.

#![allow(dead_code)]

use std::cell::RefCell;

use iyakki_tile_api::runs::{Integrity, Job, JobsPort, RunLog, RunMeta, RunsPort};
use iyakki_ui_sdk::runlog::{self, MemRunLog, RunLogPort};

pub struct OldOverMem {
    pub mem: MemRunLog,
    pub audit_lines: RefCell<Vec<(String, String)>>,
    pub stops: RefCell<Vec<String>>,
}

impl OldOverMem {
    pub fn new(mem: MemRunLog) -> OldOverMem {
        OldOverMem { mem, audit_lines: Default::default(), stops: Default::default() }
    }
}

impl RunsPort for OldOverMem {
    fn list(&self) -> Vec<RunMeta> {
        self.mem.clone().list().unwrap_or_default()
    }
    fn load(&self, id: &str) -> Option<(RunLog, Integrity)> {
        self.mem.clone().load(id)
    }
    fn delete(&self, id: &str) -> Result<(), String> {
        self.mem.clone().delete(id)
    }
    fn audit(&self, action: &str, subject: &str) {
        self.audit_lines.borrow_mut().push((action.into(), subject.into()));
    }
}

impl JobsPort for OldOverMem {
    fn visible(&self, _ws: Option<&str>) -> Vec<Job> {
        self.mem.clone().jobs().unwrap_or_default()
    }
    fn take_finished(&self, _ws: &str) -> Vec<String> {
        Vec::new()
    }
    fn log_len(&self, id: &str) -> u64 {
        self.mem.clone().job_log_len(id)
    }
    fn log_text(&self, id: &str, max: usize) -> Result<String, String> {
        self.mem.clone().job_log(id, max)
    }
    fn stop_job(&self, id: &str) -> Box<dyn FnOnce() + Send> {
        self.stops.borrow_mut().push(id.to_string());
        Box::new(|| {})
    }
    fn dismiss(&self, id: &str) -> Result<(), String> {
        self.mem.clone().dismiss_job(id)
    }
    fn audit(&self, action: &str, subject: &str) {
        self.audit_lines.borrow_mut().push((action.into(), subject.into()));
    }
}

fn log(id: &str, prompt: &str) -> RunLog {
    use runlog::{Call, RunEvent};
    RunLog {
        id: id.into(),
        prompt: prompt.into(),
        events: vec![
            RunEvent::Timing { first_token_ms: 1500, first_text_ms: 0, total_ms: 9000, model_ms: 6000, tools_ms: 2000, overhead_ms: 40, thinking_ms: 500 },
            RunEvent::Model { text: "Reading.".into(), calls: vec![Call { name: "read_file".into(), args_text: "{\"path\":\"n.txt\"}".into() }] },
            RunEvent::Decision { name: "read_file".into(), approved: true, by: "auto".into() },
            RunEvent::ToolResult { name: "read_file".into(), ok: true, text: "line one\nline two".into() },
            RunEvent::Approval { summary: "write 3 characters to /home/amy/n.txt".into(), detail: "@@ line 1 @@\n-old\n+new".into() },
            RunEvent::Decision { name: "write_file".into(), approved: false, by: "user".into() },
            RunEvent::Hidden,
            RunEvent::Final { text: "I left the file alone.".into() },
            RunEvent::Usage { tokens: 1200, cost_cents: 150.0, files: 1, seconds: 9 },
        ],
    }
}

/// Six runs: two belong to the same agent's tasks, one to another agent's, one has a broken record, one goes on, one has a very long prompt.
pub fn seed_runs(m: &MemRunLog) {
    use runlog::Integrity::{Tampered, Verified};
    m.add_run(100, "completed", None, log("a0000000000a", "tidy my notes"), Verified);
    m.add_run(200, "completed", Some(("t1", "Agent 1", "F-APP-01")), log("b0000000000b", "build the docs"), Verified);
    m.add_run(300, "failed", Some(("t2", "Agent 2", "F-APP-02")), log("c0000000000c", "summarise the quarterly report"), Tampered("line 3 does not follow line 2".into()));
    m.add_run(400, "completed", None, log("d0000000000d", "what is on my calendar"), Verified);
    m.add_run(500, "running", Some(("t1", "Agent 1", "F-APP-03")), log("e0000000000e", "check the firewall"), Verified);
    m.add_run(600, "completed", None, log("f0000000000f", "a request with a very long prompt that has to be cut to fit the row of the list and never leave it"), Verified);
}

pub fn seeded_runs() -> MemRunLog {
    let m = MemRunLog::new();
    seed_runs(&m);
    m
}

/// Four jobs: two run, one ended well, one failed; a log of 60 lines.
pub fn seeded_jobs(m: &MemRunLog) {
    use runlog::JobState;
    let base = |id: &str, label: &str, state: JobState| Job { id: id.into(), label: label.into(), command: "make".into(), state, started_ms: 930_000, ended_ms: 0, progress: None, last_line: "working".into(), last_active_ms: 999_000 };
    let mut j2 = base("j2", "download the model", JobState::Running);
    j2.progress = Some(42.0);
    let mut j3 = base("j3", "unpack", JobState::Succeeded);
    j3.ended_ms = 950_000;
    j3.last_active_ms = 0;
    let mut j4 = base("j4", "lint", JobState::Failed(2));
    j4.ended_ms = 940_000;
    j4.last_active_ms = 0;
    m.set_jobs(vec![base("j1", "build the docs", JobState::Running), j2, j3, j4]);
    m.set_job_log(&(1..=60).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n"));
    m.set_now(1_000_000);
}
