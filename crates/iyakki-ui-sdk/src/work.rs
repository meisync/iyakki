//! `WorkPort`: the AI IDE's Background line reads the core's work ledger through this port (F-IDE-93, slice 1 of the Fleet work design,
//! docs/development/FLEET-WORK-DESIGN.md). The port gives one small summary of the person's background work and the one switch of this slice,
//! "keep working after I sign out" for a session. The full Work pane is a later slice (F-SDK-9995, parked).
//!
//! The SDK has no file, socket or device access: the shell adapter turns this port into calls on the core's work facet (`host_probe().work(..)`),
//! which acts for the signed-in person only. [`MemWork`] follows the core's rules (a change asks first; a refusal is a sentence), so an app test
//! is faithful. HOW TO REMOVE: delete this file and `workview.rs` and their lines in lib.rs.

use std::collections::BTreeSet;

/// What a port call can answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkError {
    /// This core serves no work ledger.
    Unavailable,
    /// The core said no, in words.
    Refused(String),
}

impl WorkError {
    /// The sentence the screen shows.
    pub fn words(&self) -> String {
        match self {
            WorkError::Unavailable => "This core keeps no background work.".to_string(),
            WorkError::Refused(w) => w.clone(),
        }
    }
}

/// The summary of the person's background work: counts and the cost. Names and numbers; never a goal or a progress text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkLine {
    pub running: u32,
    pub queued: u32,
    /// Items that wait for the person's answer (a card).
    pub waiting: u32,
    pub blocked: u32,
    pub failed: u32,
    pub cost_cents: u64,
    /// The sessions (workspaces) that keep working after sign-out.
    pub kept: Vec<String>,
    pub killed: bool,
}

impl WorkLine {
    /// Is there anything to say? (Finished work is not news.)
    pub fn busy(&self) -> bool {
        self.running + self.queued + self.waiting + self.blocked + self.failed > 0
    }

    /// The compact line: `Background: 2 running, 1 waiting for you, 0.12 spent`. Empty when there is nothing to say.
    pub fn text(&self) -> String {
        if !self.busy() {
            return String::new();
        }
        let mut parts = vec![];
        for (n, w) in [(self.running, "running"), (self.queued, "queued"), (self.waiting, "waiting for you"), (self.blocked, "blocked"), (self.failed, "failed")] {
            if n > 0 {
                parts.push(format!("{n} {w}"));
            }
        }
        if self.cost_cents > 0 {
            parts.push(format!("{}.{:02} spent", self.cost_cents / 100, self.cost_cents % 100));
        }
        format!("Background: {}", parts.join(", "))
    }
}

/// One workspace of the person that has work in the core (F-IDE-94): the core owns the run, so it goes on when the AI IDE is closed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceRun {
    /// The session name (what Keep is set for).
    pub session: String,
    pub running: u32,
    pub queued: u32,
    /// Tasks that wait for the person's answer.
    pub waiting: u32,
    /// Open in an AI IDE window now (false: it runs in the background).
    pub open: bool,
    pub keep: bool,
    /// Why nothing new starts there (empty when it is not held).
    pub held: String,
    /// The workspace's folder (the core's own word for it; the host opens it in the AI IDE, F-IDE-101). Empty: the core did not say.
    pub folder: String,
}

impl WorkspaceRun {
    /// The words of its chip in the picker: `site · 2 running`, `app · 1 waiting for you`, `docs · idle`.
    pub fn chip(&self) -> String {
        let mut parts = vec![];
        if self.running > 0 {
            parts.push(format!("{} running", self.running));
        }
        if self.waiting > 0 {
            parts.push(format!("{} waiting for you", self.waiting));
        }
        if self.running + self.waiting == 0 && self.queued > 0 {
            parts.push(format!("{} queued", self.queued));
        }
        if parts.is_empty() {
            parts.push("idle".into());
        }
        format!("{} · {}", self.session, parts.join(", "))
    }
}

/// One run of a workspace as the Board tab lists it, read only (F-IDE-104): a task or a detached job of the core's ledger. Names and numbers only.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkRun {
    /// The work id (`task-...`, `job-...`).
    pub id: String,
    /// The session (workspace) it belongs to.
    pub workspace: String,
    pub title: String,
    /// `running`, `queued`, `needs approval`, `succeeded`, `failed`, ...
    pub state: String,
    /// What it waits for or why it ended, in words; empty when nothing holds it.
    pub waits_for: String,
    pub pct: u8,
    pub paused: bool,
}

/// The person's work ledger as the Background line needs it.
pub trait WorkPort {
    /// How is the background work going?
    fn background(&mut self) -> Result<WorkLine, WorkError>;
    /// Is this session marked "keep working after I sign out"?
    fn keep(&mut self, _session: &str) -> Result<bool, WorkError> {
        Err(WorkError::Unavailable)
    }
    /// Mark or unmark a session. The VIEW has asked the person already (it draws the question); the core's own card is the second lock.
    /// The answer says what happened.
    fn set_keep(&mut self, _session: &str, _on: bool) -> Result<String, WorkError> {
        Err(WorkError::Unavailable)
    }
    /// The person's workspaces that have work in the core (F-IDE-94). A port that cannot say has none.
    fn workspaces(&mut self) -> Result<Vec<WorkspaceRun>, WorkError> {
        Ok(vec![])
    }
    /// The runs of the person's workspaces as a list, read only (F-IDE-104); `session` empty: all of them. A port that cannot say has none.
    fn runs(&mut self, _session: &str) -> Result<Vec<WorkRun>, WorkError> {
        Ok(vec![])
    }
    /// How the work of ONE workspace is going (the picker's choice). A port that cannot tell them apart answers for all.
    fn background_of(&mut self, _session: &str) -> Result<WorkLine, WorkError> {
        self.background()
    }
}

/// An in-memory ledger: `set_line` what the core would say; `Keep` marks are remembered. A port with no ledger is [`MemWork::unavailable`].
#[derive(Default)]
pub struct MemWork {
    line: WorkLine,
    spaces: Vec<(WorkspaceRun, WorkLine)>,
    runs: Vec<WorkRun>,
    kept: BTreeSet<String>,
    off: bool,
    /// What the person asked for, as sentences (`keep iyakki-src on`), so a test can read it.
    pub log: Vec<String>,
    /// How many times `background` was read.
    pub reads: u32,
}

impl MemWork {
    pub fn new() -> MemWork {
        MemWork::default()
    }

    /// A core that serves no work ledger.
    pub fn unavailable() -> MemWork {
        MemWork { off: true, ..MemWork::default() }
    }

    pub fn set_line(&mut self, l: WorkLine) {
        self.line = l;
    }

    /// The runs the core would list.
    pub fn set_runs(&mut self, r: Vec<WorkRun>) {
        self.runs = r;
    }

    /// The workspaces the core would list, each with its own line.
    pub fn set_workspaces(&mut self, w: Vec<(WorkspaceRun, WorkLine)>) {
        self.spaces = w;
    }
}

impl WorkPort for MemWork {
    fn background(&mut self) -> Result<WorkLine, WorkError> {
        if self.off {
            return Err(WorkError::Unavailable);
        }
        self.reads += 1;
        let mut l = self.line.clone();
        l.kept = self.kept.iter().cloned().collect();
        Ok(l)
    }
    fn keep(&mut self, session: &str) -> Result<bool, WorkError> {
        if self.off {
            return Err(WorkError::Unavailable);
        }
        Ok(self.kept.contains(session))
    }
    fn workspaces(&mut self) -> Result<Vec<WorkspaceRun>, WorkError> {
        if self.off {
            return Err(WorkError::Unavailable);
        }
        Ok(self.spaces.iter().map(|(w, _)| WorkspaceRun { keep: self.kept.contains(&w.session), ..w.clone() }).collect())
    }
    fn runs(&mut self, session: &str) -> Result<Vec<WorkRun>, WorkError> {
        if self.off {
            return Err(WorkError::Unavailable);
        }
        Ok(self.runs.iter().filter(|r| session.is_empty() || r.workspace == session).cloned().collect())
    }
    fn background_of(&mut self, session: &str) -> Result<WorkLine, WorkError> {
        if self.off {
            return Err(WorkError::Unavailable);
        }
        self.reads += 1;
        let mut l = self.spaces.iter().find(|(w, _)| w.session == session).map(|(_, l)| l.clone()).unwrap_or_default();
        l.kept = self.kept.iter().cloned().collect();
        Ok(l)
    }
    fn set_keep(&mut self, session: &str, on: bool) -> Result<String, WorkError> {
        if self.off {
            return Err(WorkError::Unavailable);
        }
        if session.trim().is_empty() {
            return Err(WorkError::Refused("name the session to keep".into()));
        }
        self.log.push(format!("keep {session} {}", if on { "on" } else { "off" }));
        if on {
            self.kept.insert(session.to_string());
            Ok(format!("{session} keeps working after you sign out."))
        } else {
            self.kept.remove(session);
            Ok(format!("{session} stops when you sign out."))
        }
    }
}
