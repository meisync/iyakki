//! The Runs screen's port: what the RUNS app may ask the core for. An SDK app never reads the run store itself (the core rule): it is handed a
//! [`RunsPort`], and the port is the shell's (the person's own run store, their waiting questions and the stop of a run that goes on) or, in a
//! browser tile, the host's `runs` domain. The port knows who is signed in; a run, a question or a stop of anyone else's is refused.
//!
//! The plain data ([`RunRow`], [`Pending`], [`RunView`]) are the words the older RUNS web tile (`iyakki-tile-runs`) read as JSON. The limits the older
//! tile put on what it read (40 runs, 60 lines of a run, 5 questions, 200 characters of a question) are constants here so the app and the real
//! port cut the same way. [`MemRuns`] is the in-memory port for tests and the preview: clones share state, so a test keeps a handle while the app
//! owns the other.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

/// The most runs the list shows.
pub const MAX_RUNS: usize = 40;
/// The most lines of one run (the last ones when there are more).
pub const MAX_LINES: usize = 60;
/// The most waiting questions of one run the screen keeps.
pub const MAX_PENDING: usize = 5;
/// The most characters of a question's summary.
pub const MAX_SUMMARY: usize = 200;

/// One row of the list of the person's runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunRow {
    pub id: String,
    /// `running`, `completed`, `failed`, `stopped` ...
    pub status: String,
    /// The start of what was asked.
    pub prompt: String,
}

impl RunRow {
    pub fn new(id: &str, status: &str, prompt: &str) -> RunRow {
        RunRow { id: id.into(), status: status.into(), prompt: prompt.into() }
    }
}

/// A question of an open run that waits for the person: (call id, tool, what it will do).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub call: String,
    pub tool: String,
    pub summary: String,
}

impl Pending {
    pub fn new(call: &str, tool: &str, summary: &str) -> Pending {
        Pending { call: call.into(), tool: tool.into(), summary: summary.into() }
    }
}

/// One run opened: its status, its lines (what was said, what the tools answered) and the questions that wait.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunView {
    pub id: String,
    pub status: String,
    pub lines: Vec<String>,
    pub pending: Vec<Pending>,
}

impl RunView {
    pub fn new(id: &str, status: &str, lines: &[&str]) -> RunView {
        RunView { id: id.into(), status: status.into(), lines: lines.iter().map(|s| s.to_string()).collect(), pending: Vec::new() }
    }
    pub fn asking(mut self, p: Vec<Pending>) -> RunView {
        self.pending = p;
        self
    }
}

/// How a run's status reads on the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunState {
    Failed,
    Running,
    Done,
}

/// `failed` and `error` statuses are bad news, `running` goes on, anything else is over (the older tile's own rule).
pub fn state_of(status: &str) -> RunState {
    if status.contains("fail") || status.contains("error") {
        RunState::Failed
    } else if status == "running" {
        RunState::Running
    } else {
        RunState::Done
    }
}

/// Why a call failed, as one sentence for the person ("no such run", "your account may not use the chat"); the app shows it and never swallows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunsError(pub String);

impl RunsError {
    pub fn new(sentence: &str) -> RunsError {
        RunsError(sentence.into())
    }
    pub fn sentence(&self) -> &str {
        &self.0
    }
}

/// What the app may ask of the core. The port knows who is signed in and writes the audit lines itself.
pub trait RunsPort {
    /// The person's runs, newest first.
    fn list(&mut self) -> Result<Vec<RunRow>, RunsError>;
    /// One of the person's runs: its status, lines and waiting questions.
    fn get(&mut self, id: &str) -> Result<RunView, RunsError>;
    /// Ask one of the person's own runs that goes on to stop (the person's own tap on Stop; the app asks nothing else).
    fn stop(&mut self, id: &str) -> Result<(), RunsError>;
    /// Answer one waiting question of one of the person's own runs, once (the person's own tap on Approve or Deny).
    fn decide(&mut self, run: &str, call: &str, approve: bool) -> Result<(), RunsError>;
    /// Put the selected words of an open run in the person's copy slot (KI-36000). The default does nothing (a host without a copy slot).
    fn copy(&mut self, _text: &str) {}
}

#[derive(Default)]
struct Mem {
    rows: Vec<RunRow>,
    views: Vec<RunView>,
    calls: Vec<(String, String)>,
    errors: VecDeque<String>,
    audit: Vec<(String, String)>,
    clipboard: Option<String>,
}

/// An in-memory port: runs and views you set, errors you queue (each is the answer of the next call), and a record of every call and audit line.
/// Clones share state.
#[derive(Clone, Default)]
pub struct MemRuns(Rc<RefCell<Mem>>);

impl MemRuns {
    pub fn new() -> MemRuns {
        MemRuns::default()
    }
    /// A made-up account: three runs (the first goes on and waits for a question) for the preview.
    pub fn demo() -> MemRuns {
        let m = MemRuns::new();
        m.set_rows(vec![
            RunRow::new("r1", "running", "Tidy the notes folder and delete the old drafts"),
            RunRow::new("r2", "completed", "What is on my calendar this week"),
            RunRow::new("r3", "failed", "Summarise the quarterly report"),
        ]);
        m.set_view(RunView::new("r1", "running", &["you: tidy my notes", "assistant: Reading the folder.", "tool list_files ok: 12 files"]).asking(vec![Pending::new("c9", "run_command", "delete the old drafts (4 files)")]));
        m.set_view(RunView::new("r2", "completed", &["you: what is on my calendar", "answer: three meetings"]));
        m.set_view(RunView::new("r3", "failed", &["you: summarise the report", "failed: the file is too large"]));
        m
    }
    pub fn set_rows(&self, rows: Vec<RunRow>) {
        self.0.borrow_mut().rows = rows;
    }
    /// The view `get` answers for this run (replaces the one with the same id).
    pub fn set_view(&self, v: RunView) {
        let mut m = self.0.borrow_mut();
        m.views.retain(|x| x.id != v.id);
        m.views.push(v);
    }
    /// What the app put in the copy slot last.
    pub fn clipboard(&self) -> Option<String> {
        self.0.borrow().clipboard.clone()
    }
    /// The next call (whatever it is) fails with this sentence; several are used one after the other.
    pub fn fail_next(&self, sentence: &str) {
        self.0.borrow_mut().errors.push_back(sentence.into());
    }
    /// Every call so far: (method, argument) as `list`/``, `get`/id, `stop`/id, `decide`/`run call approve|deny`.
    pub fn calls(&self) -> Vec<(String, String)> {
        self.0.borrow().calls.clone()
    }
    /// The audit lines so far: (action, subject).
    pub fn audit(&self) -> Vec<(String, String)> {
        self.0.borrow().audit.clone()
    }
    fn begin(&self, method: &str, arg: &str) -> Result<(), RunsError> {
        let mut m = self.0.borrow_mut();
        m.calls.push((method.into(), arg.into()));
        match m.errors.pop_front() {
            Some(e) => Err(RunsError(e)),
            None => Ok(()),
        }
    }
}

impl RunsPort for MemRuns {
    fn list(&mut self) -> Result<Vec<RunRow>, RunsError> {
        self.begin("list", "")?;
        Ok(self.0.borrow().rows.clone())
    }
    fn get(&mut self, id: &str) -> Result<RunView, RunsError> {
        self.begin("get", id)?;
        self.0.borrow().views.iter().find(|v| v.id == id).cloned().ok_or_else(|| RunsError::new("no such run"))
    }
    fn stop(&mut self, id: &str) -> Result<(), RunsError> {
        self.begin("stop", id)?;
        let mut m = self.0.borrow_mut();
        let v = m.views.iter_mut().find(|v| v.id == id).ok_or_else(|| RunsError::new("no such run"))?;
        v.status = "stopped".into();
        v.lines.push("stopped: you stopped it".into());
        v.pending.clear();
        for r in m.rows.iter_mut().filter(|r| r.id == id) {
            r.status = "stopped".into();
        }
        m.audit.push(("runs.tile.stop".into(), id.into()));
        Ok(())
    }
    fn decide(&mut self, run: &str, call: &str, approve: bool) -> Result<(), RunsError> {
        self.begin("decide", &format!("{run} {call} {}", if approve { "approve" } else { "deny" }))?;
        let mut m = self.0.borrow_mut();
        let v = m.views.iter_mut().find(|v| v.id == run).ok_or_else(|| RunsError::new("no such waiting question"))?;
        let n = v.pending.len();
        v.pending.retain(|p| p.call != call);
        if v.pending.len() == n {
            return Err(RunsError::new("no such waiting question"));
        }
        m.audit.push(("runs.tile.decide".into(), format!("run={run} call={call} verdict={}", if approve { "approve" } else { "deny" })));
        Ok(())
    }
    fn copy(&mut self, text: &str) {
        self.0.borrow_mut().clipboard = Some(text.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_reads_as_failed_running_or_done() {
        assert_eq!(state_of("failed"), RunState::Failed);
        assert_eq!(state_of("tool error"), RunState::Failed);
        assert_eq!(state_of("running"), RunState::Running);
        for s in ["completed", "stopped", "done", ""] {
            assert_eq!(state_of(s), RunState::Done, "{s}");
        }
    }

    #[test]
    fn the_memory_port_answers_records_and_fails_on_request() {
        let mut p = MemRuns::demo();
        assert_eq!(p.list().unwrap().len(), 3);
        assert_eq!(p.get("r1").unwrap().pending.len(), 1);
        assert_eq!(p.get("zz").unwrap_err().sentence(), "no such run");
        p.fail_next("down");
        assert_eq!(p.list().unwrap_err().sentence(), "down");
        assert!(p.list().is_ok(), "one failure is used once");
        p.decide("r1", "c9", false).unwrap();
        assert!(p.get("r1").unwrap().pending.is_empty());
        assert!(p.decide("r1", "c9", false).is_err(), "a question is answered once");
        p.stop("r1").unwrap();
        assert_eq!(p.get("r1").unwrap().status, "stopped");
        let c = p.calls();
        assert_eq!(c[0], ("list".to_string(), String::new()));
        assert!(c.contains(&("decide".to_string(), "r1 c9 deny".to_string())));
        assert_eq!(p.audit().len(), 2);
    }
}
