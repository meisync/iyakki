//! The port of the full RUNS screen (the record of what the person's agents did, step by step, with its integrity check, delete and the detached
//! jobs): what the app `iyakki-app-runlog` may ask of the core. The app never reads the run store, the jobs or the copy slot itself (the core rule): it
//! is handed a [`RunLogPort`], and the port is the shell's (the person's own run store and jobs, the audit log, the shell's copy slot) or an in-memory
//! one ([`MemRunLog`]) in tests and in the browser preview. The port knows who is signed in and writes the audit lines itself, exactly the lines the
//! older tile (`iyakki-tile-runlog`) wrote: `runs.tampered` when a record is opened whose hash chain is broken, `runs.delete` after a delete,
//! `job.stop` when a stop is asked.
//!
//! The plain data are the older tile's own (`iyakki_tile_api::runs`, re-exported here): one model for the old screen and the new app. The words of a
//! record ([`timeline`], [`fmt_time`]) are written here once, with a [`LineKind`] instead of a colour, so the app takes the colour from the Look.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

pub use iyakki_tile_api::runs::{fmt_duration, Call, Integrity, Job, JobState, RunEvent, RunLog, RunMeta, TIMED_OUT_EXIT};

/// The most runs the list keeps.
pub const MAX_RUNS: usize = 200;
/// The most bytes of a job's log the view keeps (the tail).
pub const LOG_BYTES: usize = 256 * 1024;
/// A running job that has shown no sign of work for this many seconds is shown as quiet, not as busy.
pub const QUIET_AFTER_SECS: u64 = 20;

/// `YYYY-MM-DD HH:MM` (UTC) from unix seconds, without a date library.
pub fn fmt_time(secs: u64) -> String {
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", rem / 3600, rem % 3600 / 60)
}

/// One line, control characters as spaces, cut to `max` characters with an ellipsis.
pub fn one_line(s: &str, max: usize) -> String {
    let flat: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let t: String = flat.chars().take(max).collect();
    if flat.chars().count() > max { format!("{t}…") } else { t }
}

/// What a line of the record is, for its colour (the app maps each to a colour of the Look).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    /// What was said (the person, the assistant).
    Plain,
    /// A tool the model asked to use.
    Ask,
    /// A question that waited for the person, and notes.
    Wait,
    /// A line added in the exact change put in front of the person.
    Added,
    /// A line removed in that change; a denial; an error.
    Bad,
    /// An allowance, the answer.
    Good,
    /// Quiet detail: results, timing, usage.
    Quiet,
}

/// The timeline of one run as (text, kind) lines (the older tile's `timeline`, with kinds for colours).
pub fn timeline(log: &RunLog) -> Vec<(String, LineKind)> {
    let mut v: Vec<(String, LineKind)> = vec![(format!("You: {}", log.prompt), LineKind::Plain)];
    for e in &log.events {
        match e {
            RunEvent::Model { text, calls } => {
                // a turn without tool calls is the final answer, which is shown once, as "Answer"
                if !text.is_empty() && !calls.is_empty() {
                    v.push((format!("Assistant: {text}"), LineKind::Plain));
                }
                for c in calls {
                    v.push((format!("→ asks to use {}  {}", c.name, one_line(&c.args_text, 200)), LineKind::Ask));
                }
            }
            RunEvent::Approval { summary, detail } => {
                v.push((format!("? waiting for approval: {summary}"), LineKind::Wait));
                // the exact change that was put in front of the user
                for l in detail.lines().take(12) {
                    let kind = match l.chars().next() {
                        Some('+') => LineKind::Good,
                        Some('-') => LineKind::Bad,
                        _ => LineKind::Quiet,
                    };
                    v.push((format!("      {l}"), kind));
                }
            }
            RunEvent::Decision { name, approved, by } => {
                let who = match by.as_str() {
                    "auto" => "automatically (safe tool)",
                    "user" => "by you",
                    "always" => "automatically (you chose always allow)",
                    "grant" => "automatically (you allowed it for 5 minutes)",
                    _ => "by the system (no answer in time)",
                };
                v.push((format!("  {} {name} {who}", if *approved { "✓ allowed" } else { "✗ denied" }), if *approved { LineKind::Good } else { LineKind::Bad }));
            }
            RunEvent::ToolResult { name, ok, text } => v.push((format!("  {} {name}: {}", if *ok { "result" } else { "error" }, one_line(text, 400)), if *ok { LineKind::Quiet } else { LineKind::Bad })),
            RunEvent::Usage { .. } | RunEvent::Hidden => {}
            RunEvent::Note { text } => v.push((format!("  · {text}"), LineKind::Wait)),
            RunEvent::Timing { first_token_ms, first_text_ms, total_ms, model_ms, tools_ms, overhead_ms, thinking_ms } => {
                let s = |ms: &u64| format!("{:.1} s", *ms as f64 / 1000.0);
                let first = if *first_text_ms > 0 { first_text_ms } else { first_token_ms };
                v.push((format!("Time: first token {} · thinking {} · total {} · model {} · tools {} · IYAKKI {} ms", s(first), s(thinking_ms), s(total_ms), s(model_ms), s(tools_ms), overhead_ms), LineKind::Quiet));
            }
            RunEvent::Final { text } => v.push((format!("Answer: {text}"), LineKind::Good)),
            RunEvent::Failed { error } => v.push((format!("Failed: {error}"), LineKind::Bad)),
            RunEvent::Stopped { reason } => v.push((format!("Stopped: {reason}"), LineKind::Bad)),
        }
    }
    if let Some(RunEvent::Usage { tokens, cost_cents, files, seconds }) = log.events.iter().rev().find(|e| matches!(e, RunEvent::Usage { .. })) {
        v.push((format!("Used about {} tokens{} · {files} file{} written · {seconds} s", tokens, if *cost_cents > 0.0 { format!(" (~${:.2})", cost_cents / 100.0) } else { String::new() }, if *files == 1 { "" } else { "s" }), LineKind::Quiet));
    }
    v
}

/// The transcript as one text (what Copy puts in the copy slot).
pub fn transcript(log: &RunLog) -> String {
    timeline(log).into_iter().map(|(t, _)| t).collect::<Vec<_>>().join("\n")
}

/// How a finished job's end reads (`succeeded`, `timed out`, `failed (exit 3)`, `stopped`, `lost`).
pub fn state_word(s: &JobState) -> String {
    s.label()
}

/// What the full RUNS screen asks of the core. The port knows who is signed in and writes the audit lines itself.
pub trait RunLogPort {
    /// The recorded runs of the signed-in person, newest first.
    fn list(&mut self) -> Result<Vec<RunMeta>, String>;
    /// One run's record and whether its hash chain is intact (a broken chain is audited as `runs.tampered`); `None` when there is no such run.
    fn load(&mut self, id: &str) -> Option<(RunLog, Integrity)>;
    /// Delete one of the person's runs (the app asks the person first; audited as `runs.delete` when it worked).
    fn delete(&mut self, id: &str) -> Result<(), String>;
    /// The detached jobs of the person (every workspace), as the engine lists them.
    fn jobs(&mut self) -> Result<Vec<Job>, String>;
    /// How long the job's log is, in bytes.
    fn job_log_len(&mut self, id: &str) -> u64;
    /// The tail of the job's log (at most `max` bytes).
    fn job_log(&mut self, id: &str, max: usize) -> Result<String, String>;
    /// Ask a running job to stop (TERM, a pause, KILL: the port does the slow part off the drawing thread; audited as `job.stop`).
    fn stop_job(&mut self, id: &str) -> Result<(), String>;
    /// Remove a finished job from the list.
    fn dismiss_job(&mut self, id: &str) -> Result<(), String>;
    /// The wall clock in milliseconds (how long a job has run).
    fn now_ms(&mut self) -> u64;
    /// Put text in the person's copy slot.
    fn copy(&mut self, text: &str);
}

#[derive(Clone)]
struct Entry {
    meta: RunMeta,
    log: RunLog,
    integrity: Integrity,
}

#[derive(Default)]
struct Mem {
    runs: Vec<Entry>,
    jobs: Vec<Job>,
    job_log: String,
    now: u64,
    clipboard: Option<String>,
    refuse_delete: Option<String>,
    errors: VecDeque<String>,
    calls: Vec<(String, String)>,
    audit: Vec<(String, String)>,
    stops: Vec<String>,
}

/// An in-memory port: runs, jobs and a job log you set, errors you queue (each is the answer of the next `list` or `jobs`), a record of every call
/// and every audit line. Clones share state, so a test keeps a handle while the app owns the other.
#[derive(Clone, Default)]
pub struct MemRunLog(Rc<RefCell<Mem>>);

impl MemRunLog {
    pub fn new() -> MemRunLog {
        MemRunLog::default()
    }

    /// A made-up account for the preview: three runs (one is a task's, one has a broken record), two jobs.
    pub fn demo() -> MemRunLog {
        let m = MemRunLog::new();
        m.set_now(1_000_000);
        let log = |id: &str, prompt: &str, extra: Vec<RunEvent>| {
            let mut events = vec![
                RunEvent::Model { text: "Reading.".into(), calls: vec![Call { name: "read_file".into(), args_text: "{\"path\":\"notes.txt\"}".into() }] },
                RunEvent::Decision { name: "read_file".into(), approved: true, by: "auto".into() },
                RunEvent::ToolResult { name: "read_file".into(), ok: true, text: "line one\nline two".into() },
            ];
            events.extend(extra);
            RunLog { id: id.into(), prompt: prompt.into(), events }
        };
        m.add_run(1_791_335_444, "completed", Some(("t7", "Agent 1", "F-APP-01")), log("r1", "Tidy the notes folder", vec![RunEvent::Final { text: "I left the files alone.".into() }]), Integrity::Verified);
        m.add_run(1_791_335_000, "failed", None, log("r2", "Summarise the quarterly report", vec![RunEvent::Failed { error: "the file is too large".into() }]), Integrity::Verified);
        m.add_run(1_791_334_000, "completed", None, log("r3", "What is on my calendar this week", vec![RunEvent::Final { text: "Three meetings.".into() }]), Integrity::Tampered("line 3 does not follow line 2".into()));
        m.set_jobs(vec![
            Job { id: "j1".into(), label: "Build the docs".into(), command: "make docs".into(), state: JobState::Running, started_ms: 940_000, ended_ms: 0, progress: Some(40.0), last_line: "page 12 of 30".into(), last_active_ms: 999_000 },
            Job { id: "j2".into(), label: "Download the model".into(), command: "fetch model".into(), state: JobState::Succeeded, started_ms: 900_000, ended_ms: 960_000, progress: None, last_line: "done".into(), last_active_ms: 0 },
        ]);
        m.set_job_log("page 1 of 30\npage 2 of 30\npage 12 of 30");
        m
    }

    /// Add a run (`task` is (task id, agent, row) for a run that belongs to a task of the board).
    pub fn add_run(&self, started: u64, status: &str, task: Option<(&str, &str, &str)>, log: RunLog, integrity: Integrity) {
        let meta = RunMeta {
            id: log.id.clone(),
            started,
            prompt: log.prompt.clone(),
            status: status.into(),
            tool_calls: log.events.iter().map(|e| if let RunEvent::Model { calls, .. } = e { calls.len() } else { 0 }).sum(),
            task_id: task.map(|t| t.0.to_string()),
            agent: task.map(|t| t.1.to_string()),
            row: task.map(|t| t.2.to_string()),
        };
        self.0.borrow_mut().runs.push(Entry { meta, log, integrity });
    }
    pub fn set_jobs(&self, jobs: Vec<Job>) {
        self.0.borrow_mut().jobs = jobs;
    }
    pub fn set_job_log(&self, text: &str) {
        self.0.borrow_mut().job_log = text.into();
    }
    pub fn set_now(&self, ms: u64) {
        self.0.borrow_mut().now = ms;
    }
    /// Deletes are refused with this sentence from now on.
    pub fn refuse_delete(&self, why: &str) {
        self.0.borrow_mut().refuse_delete = Some(why.into());
    }
    /// The next `list` or `jobs` call (whichever comes first) fails with this sentence.
    pub fn fail_next(&self, sentence: &str) {
        self.0.borrow_mut().errors.push_back(sentence.into());
    }
    /// Every call so far: (method, argument) for `list`, `load`, `delete`, `jobs`, `job_log_len`, `job_log`, `stop_job`, `dismiss_job`, `copy`.
    pub fn calls(&self) -> Vec<(String, String)> {
        self.0.borrow().calls.clone()
    }
    /// The audit lines so far: (action, subject).
    pub fn audit(&self) -> Vec<(String, String)> {
        self.0.borrow().audit.clone()
    }
    /// The ids of the jobs a stop was asked for, in order.
    pub fn stops(&self) -> Vec<String> {
        self.0.borrow().stops.clone()
    }
    /// What the copy slot holds.
    pub fn clipboard(&self) -> Option<String> {
        self.0.borrow().clipboard.clone()
    }
    pub fn run_ids(&self) -> Vec<String> {
        self.0.borrow().runs.iter().map(|e| e.meta.id.clone()).collect()
    }
    fn note(&self, method: &str, arg: &str) {
        self.0.borrow_mut().calls.push((method.into(), arg.into()));
    }
}

impl RunLogPort for MemRunLog {
    fn list(&mut self) -> Result<Vec<RunMeta>, String> {
        self.note("list", "");
        if let Some(e) = self.0.borrow_mut().errors.pop_front() {
            return Err(e);
        }
        let mut v: Vec<RunMeta> = self.0.borrow().runs.iter().map(|e| e.meta.clone()).collect();
        v.sort_by(|a, b| b.started.cmp(&a.started));
        Ok(v)
    }
    fn load(&mut self, id: &str) -> Option<(RunLog, Integrity)> {
        self.note("load", id);
        let e = self.0.borrow().runs.iter().find(|e| e.meta.id == id).cloned()?;
        if let Integrity::Tampered(why) = &e.integrity {
            self.0.borrow_mut().audit.push(("runs.tampered".into(), format!("{id}: {why}")));
        }
        Some((e.log, e.integrity))
    }
    fn delete(&mut self, id: &str) -> Result<(), String> {
        self.note("delete", id);
        if let Some(why) = self.0.borrow().refuse_delete.clone() {
            return Err(why);
        }
        let mut m = self.0.borrow_mut();
        // found by the conformance harness (2026-12-03): the real store refuses a run that is not there and audits nothing; the fake said yes and audited
        if !m.runs.iter().any(|e| e.meta.id == id) {
            return Err("That run is not there any more.".into());
        }
        m.runs.retain(|e| e.meta.id != id);
        m.audit.push(("runs.delete".into(), id.into()));
        Ok(())
    }
    fn jobs(&mut self) -> Result<Vec<Job>, String> {
        self.note("jobs", "");
        if let Some(e) = self.0.borrow_mut().errors.pop_front() {
            return Err(e);
        }
        Ok(self.0.borrow().jobs.clone())
    }
    fn job_log_len(&mut self, id: &str) -> u64 {
        self.note("job_log_len", id);
        self.0.borrow().job_log.len() as u64
    }
    fn job_log(&mut self, id: &str, _max: usize) -> Result<String, String> {
        self.note("job_log", id);
        Ok(self.0.borrow().job_log.clone())
    }
    fn stop_job(&mut self, id: &str) -> Result<(), String> {
        self.note("stop_job", id);
        let mut m = self.0.borrow_mut();
        let label = m.jobs.iter().find(|j| j.id == id).map(|j| j.label.clone()).ok_or("no such job")?;
        m.audit.push(("job.stop".into(), format!("{id} {label}")));
        m.stops.push(id.into());
        Ok(())
    }
    fn dismiss_job(&mut self, id: &str) -> Result<(), String> {
        self.note("dismiss_job", id);
        self.0.borrow_mut().jobs.retain(|j| j.id != id);
        Ok(())
    }
    fn now_ms(&mut self) -> u64 {
        self.0.borrow().now
    }
    fn copy(&mut self, text: &str) {
        self.note("copy", text);
        self.0.borrow_mut().clipboard = Some(text.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log() -> RunLog {
        RunLog {
            id: "aaaaaaaaaaaa".into(),
            prompt: "tidy my notes".into(),
            events: vec![
                RunEvent::Model { text: "Reading.".into(), calls: vec![Call { name: "read_file".into(), args_text: "{\"path\":\"n.txt\"}".into() }] },
                RunEvent::Decision { name: "read_file".into(), approved: true, by: "auto".into() },
                RunEvent::ToolResult { name: "read_file".into(), ok: true, text: "line one\nline two".into() },
                RunEvent::Approval { summary: "write 3 characters to /home/amy/n.txt".into(), detail: "@@ line 1 @@\n-old\n+new".into() },
                RunEvent::Decision { name: "write_file".into(), approved: false, by: "user".into() },
                RunEvent::Hidden,
                RunEvent::Final { text: "I left the file alone.".into() },
            ],
        }
    }

    #[test]
    fn formats_dates() {
        assert_eq!(fmt_time(0), "1970-01-01 00:00");
        assert_eq!(fmt_time(1_000_000_000), "2001-09-09 01:46");
        assert_eq!(fmt_time(1_791_335_444), "2026-10-07 01:10");
        assert_eq!(fmt_time(951_782_400 + 86_400 * 59 + 3600 * 13 + 60 * 7), "2000-04-28 13:07", "leap year handled (2000-02-29 exists)");
    }

    #[test]
    fn the_timeline_is_readable_and_honest_about_decisions() {
        let t: Vec<String> = timeline(&log()).into_iter().map(|(t, _)| t).collect();
        assert_eq!(t[0], "You: tidy my notes");
        assert!(t.iter().any(|l| l.starts_with("→ asks to use read_file")));
        assert!(t.contains(&"  ✓ allowed read_file automatically (safe tool)".to_string()));
        assert!(t.contains(&"  ✗ denied write_file by you".to_string()));
        assert!(t.iter().any(|l| l.contains("waiting for approval: write 3 characters to /home/amy/n.txt")));
        assert!(t.iter().any(|l| l.contains("result read_file: line one line two")), "{t:?}");
        assert_eq!(t.last().unwrap(), "Answer: I left the file alone.", "a hidden event adds no line");
    }

    #[test]
    fn the_kinds_follow_the_old_colours() {
        let k: Vec<(String, LineKind)> = timeline(&log());
        let kind = |start: &str| k.iter().find(|(t, _)| t.contains(start)).unwrap().1;
        assert_eq!(kind("You:"), LineKind::Plain);
        assert_eq!(kind("asks to use"), LineKind::Ask);
        assert_eq!(kind("waiting for approval"), LineKind::Wait);
        assert_eq!(kind("+new"), LineKind::Good);
        assert_eq!(kind("-old"), LineKind::Bad);
        assert_eq!(kind("@@ line 1"), LineKind::Quiet);
        assert_eq!(kind("✓ allowed"), LineKind::Good);
        assert_eq!(kind("✗ denied"), LineKind::Bad);
        assert_eq!(kind("Answer:"), LineKind::Good);
    }

    #[test]
    fn a_usage_and_a_timing_line_close_the_timeline_in_words() {
        let mut l = log();
        l.events.insert(0, RunEvent::Timing { first_token_ms: 1500, first_text_ms: 0, total_ms: 9000, model_ms: 6000, tools_ms: 2000, overhead_ms: 40, thinking_ms: 500 });
        l.events.push(RunEvent::Usage { tokens: 1200, cost_cents: 150.0, files: 1, seconds: 9 });
        l.events.push(RunEvent::Failed { error: "boom".into() });
        let t: Vec<String> = timeline(&l).into_iter().map(|(t, _)| t).collect();
        assert!(t.iter().any(|x| x == "Time: first token 1.5 s · thinking 0.5 s · total 9.0 s · model 6.0 s · tools 2.0 s · IYAKKI 40 ms"), "{t:?}");
        assert!(t.iter().any(|x| x == "Failed: boom"));
        assert_eq!(t.last().unwrap(), "Used about 1200 tokens (~$1.50) · 1 file written · 9 s");
    }

    #[test]
    fn the_memory_port_answers_audits_like_the_real_one_and_records_every_call() {
        let m = MemRunLog::new();
        m.add_run(100, "completed", None, RunLog { id: "a".into(), prompt: "x".into(), events: vec![] }, Integrity::Tampered("bad".into()));
        m.add_run(200, "completed", Some(("t1", "Agent 1", "F-1")), RunLog { id: "b".into(), prompt: "y".into(), events: vec![] }, Integrity::Verified);
        let mut p = m.clone();
        assert_eq!(p.list().unwrap().iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["b", "a"], "newest first");
        assert!(p.load("b").is_some() && m.audit().is_empty(), "a good record says nothing");
        assert!(p.load("a").is_some());
        assert_eq!(m.audit(), [("runs.tampered".to_string(), "a: bad".to_string())]);
        assert!(p.load("zz").is_none());
        m.refuse_delete("read-only");
        assert_eq!(p.delete("a"), Err("read-only".to_string()));
        assert_eq!(m.run_ids().len(), 2);
        m.fail_next("down");
        assert_eq!(p.list(), Err("down".to_string()));
        assert!(p.list().is_ok(), "one failure is used once");
        p.copy("hello");
        assert_eq!(m.clipboard().as_deref(), Some("hello"));
    }
}
