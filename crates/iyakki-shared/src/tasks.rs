//! Types moved out of `iyakki_agent::tasks` (F-SPLIT-03, scripted by dist/split/move_types.py); the agent re-exports them.

use serde::Deserialize;
use serde::Serialize;

/// Never more than this many tasks run at once, whatever the setting says.
pub const HARD_CAP: usize = 6;

/// Tasks one `task_spawn` call may make.
pub const MAX_PER_CALL: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Queued,
    Running,
    /// An approval or a question waits for the person.
    NeedsYou,
    Paused,
    Failed,
    Done,
    Merged,
    Discarded,
    /// The window closed while it ran; Resume continues from the saved place.
    Interrupted,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::Queued => "queued",
            Status::Running => "running",
            Status::NeedsYou => "needs you",
            Status::Paused => "paused",
            Status::Failed => "failed",
            Status::Done => "done",
            Status::Merged => "merged",
            Status::Discarded => "discarded",
            Status::Interrupted => "interrupted",
        }
    }
    /// Takes a worker thread.
    pub fn active(self) -> bool {
        matches!(self, Status::Running | Status::NeedsYou)
    }
    /// Over for good: the rows are free and the tree is gone.
    pub fn finished(self) -> bool {
        matches!(self, Status::Merged | Status::Discarded)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Git,
    Copy,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Budgets {
    pub max_steps: usize,
    pub max_minutes: u64,
    /// 0: Autopilot's own default.
    pub max_tokens: u64,
    /// 0: not capped.
    pub max_cost_cents: u64,
}

impl Default for Budgets {
    fn default() -> Budgets {
        Budgets { max_steps: 40, max_minutes: 30, max_tokens: 0, max_cost_cents: 0 }
    }
}

/// What a task is made from.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct NewTask {
    pub title: String,
    pub goal: String,
    pub rows: Vec<String>,
    pub agent: String,
    pub model: String,
    pub budgets: Option<Budgets>,
    /// Start although the rows depend on rows that are not done (only the person says so, in the Tasks tab).
    pub override_deps: bool,
    /// Start from this commit when the workspace has it (a task sent by a fleet planner names the commit it was planned on); empty: the last commit.
    pub base_commit: String,
    /// The fleet member that sent the task (empty for a task of the person's own).
    pub from_member: String,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Approval {
    pub task: String,
    pub call_id: String,
    pub name: String,
    pub summary: String,
    pub detail: String,
}

/// The answer of the dry run before a merge.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MergeCheck {
    pub clean: bool,
    pub conflicts: Vec<String>,
    /// Files the task changed that have uncommitted changes in the main workspace.
    pub blocking: Vec<String>,
    pub files: usize,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ChatWho {
    /// The request given to the task (the goal, or a follow-up).
    You,
    /// What the agent said.
    Agent,
    /// A tool the agent called, with what it answered (one short line).
    Tool,
    /// The harness: an approval asked for or decided, a note, the end of the run.
    Note,
}

/// Moved to `iyakki-board-model` with the board; the old path stays.
pub use iyakki_board_model::AutoAssign;

// ---- moved from iyakki_agent::tasks (F-SPLIT-03) ----

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;


#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub goal: String,
    pub rows: Vec<String>,
    /// `builtin`, `claude-code`, `copilot`, or a custom agent's id.
    pub agent: String,
    pub model: String,
    pub status: Status,
    pub mode: Mode,
    pub branch: String,
    pub base: String,
    pub tree: PathBuf,
    pub session: String,
    pub namespace: String,
    pub port: u16,
    pub created: i64,
    pub started: i64,
    pub ended: i64,
    pub tokens: u64,
    pub cost_cents: f64,
    pub progress_done: usize,
    pub progress_total: usize,
    pub last: String,
    pub summary: String,
    pub error: String,
    pub note: String,
    pub budgets: Budgets,
    /// Every row of the task was verified in its tree.
    pub verified: bool,
    pub kept: bool,
    pub tests: String,
    /// What each row's status was before the task touched it (restored on discard).
    pub row_prev: BTreeMap<String, String>,
    /// Start again from the saved place (a resume) rather than from the goal.
    pub resume: bool,
    pub interjection: String,
    /// The person allowed this task to start although a row it takes waits for rows that are not done.
    pub override_deps: bool,
    /// The id of the run log of the task's latest run (`runs::RunLog`, listed in RUNS with the task's name); new at every start.
    pub run_id: String,
    /// The fleet member that sent this task (empty for the person's own tasks): the Tasks tab marks it.
    #[serde(default)]
    pub from_member: String,
    /// F-IDE-151: what a run handed to another model starts from besides the goal: the working copy's changes as a patch (or a line saying they stay in
    /// the working copy). The conversation of the old run is never in it. Empty for a run that was not handed on.
    #[serde(default)]
    pub handed: String,
}

impl Default for Task {
    fn default() -> Task {
        Task { id: String::new(), title: String::new(), goal: String::new(), rows: vec![], agent: "builtin".into(), model: String::new(), status: Status::Queued, mode: Mode::Git, branch: String::new(), base: String::new(), tree: PathBuf::new(), session: String::new(), namespace: String::new(), port: 0, created: 0, started: 0, ended: 0, tokens: 0, cost_cents: 0.0, progress_done: 0, progress_total: 0, last: String::new(), summary: String::new(), error: String::new(), note: String::new(), budgets: Budgets::default(), verified: false, kept: false, tests: String::new(), row_prev: BTreeMap::new(), resume: false, interjection: String::new(), override_deps: false, run_id: String::new(), from_member: String::new(), handed: String::new() }
    }
}

impl Task {
    /// What the person (and the assistant's footer) reads: "running · 2/5 rows".
    pub fn progress_text(&self) -> String {
        if self.progress_total > 0 {
            format!("{}/{} rows", self.progress_done, self.progress_total)
        } else {
            "no plan yet".into()
        }
    }

    /// The seconds it has been (or was) working.
    pub fn elapsed(&self, now: i64) -> i64 {
        if self.started == 0 {
            return 0;
        }
        let end = if self.status.active() || self.ended == 0 { now } else { self.ended };
        (end - self.started).max(0)
    }

    pub fn dir_of(root: &Path, id: &str) -> PathBuf {
        root.join(".iyakki/tasks").join(id)
    }
}

/// What the runner needs to start (or resume) a task's run.
#[derive(Clone, Debug)]
pub struct RunSpec {
    pub task: Task,
    pub root: PathBuf,
    pub tree: PathBuf,
    pub dir: PathBuf,
    /// The task's own board (outside the tree).
    pub features: PathBuf,
    pub state_path: PathBuf,
    /// The goal text of the first step, with the rows, the port and the rules of a task.
    pub prompt: String,
    pub resume: bool,
    pub interjection: Option<String>,
    /// The agent's display name (`Agent 2`): the key of its entry in the agent registry is the task id.
    pub agent_name: String,
    /// The task's live approval mode (Autopilot at every start; the person may switch it while the task runs).
    pub live: Option<Arc<crate::livemode::LiveMode>>,
}

/// One line of a task's embedded chat.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ChatLine {
    pub who: ChatWho,
    pub text: String,
}


/// What a task's run looked like so far, for the run log.
#[derive(Clone, Debug)]
pub struct RunRecord {
    pub run_id: String,
    pub task: Task,
    /// `Agent 2`
    pub agent: String,
    pub events: Vec<crate::agent::RunEvent>,
    /// `running`, `completed`, `failed` or `stopped`.
    pub status: String,
    pub started: i64,
}

/// Runs one task: the spec in, the events out.
pub type Runner = Arc<dyn Fn(RunSpec) -> crate::agent::RunHandle + Send + Sync>;

/// What a BACKGROUND run asks of the core's runner beyond a task's (F-IDE-160, KI-5958, KI-5959): the long wait for a card (no 10-minute timer answering
/// for the person) and a wrapper over the run's tools (the agent's command lines go to the workspace's toolbox, never to the host).
#[derive(Clone)]
pub struct BackgroundPlan {
    pub approval_wait: std::time::Duration,
    pub wrap: Arc<dyn Fn(Arc<dyn crate::agent::Tools>) -> Arc<dyn crate::agent::Tools> + Send + Sync>,
}

impl BackgroundPlan {
    /// The loop's limits with the card wait of this plan.
    pub fn limits(&self, mut l: crate::agent::RunLimits) -> crate::agent::RunLimits {
        l.approval_timeout = self.approval_wait;
        l
    }
}

// ---- moved from iyakki-agent (F-SPLIT-03) ----

/// The question to ask before the IDE closes, or `None` when nothing is going on.
pub fn close_question(tasks: &[Task]) -> Option<String> {
    let running: Vec<&Task> = tasks.iter().filter(|t| t.status.active()).collect();
    if running.is_empty() {
        return None;
    }
    let names = running.iter().map(|t| format!("{} ({})", t.title, t.status.label())).collect::<Vec<_>>().join(", ");
    Some(format!("{} task(s) are still working: {names}. They keep running in the background, kept by the core; open the IDE again to see them or answer a card. Close?", running.len()))
}

#[cfg(test)]
mod close_question_tests {
    use super::*;

    /// KI-4892: the core owns the managers (F-IDE-94): closing the IDE detaches and the runs go on, so the question must not say
    /// that closing stops them or that they come back interrupted (seen on the Mac mini 2018, 2026-12-06: the work went on).
    #[test]
    fn the_close_question_says_the_work_goes_on_in_the_background_not_that_it_stops() {
        let t = Task { title: "Fix login".into(), status: Status::Running, ..Default::default() };
        let q = close_question(&[t]).unwrap();
        assert!(q.contains("Fix login") && q.contains("1 task(s)"), "names the work: {q}");
        assert!(q.contains("keep running in the background"), "says the work goes on: {q}");
        assert!(!q.contains("Closing stops") && !q.contains("interrupted"), "no false promise that closing stops it: {q}");
    }
}

#[cfg(test)]
mod background_plan_tests {
    use super::*;

    /// F-IDE-160 (written first): the plan of a background run changes the loop's limits (a card waits with no timer) and wraps the tools.
    #[test]
    fn a_background_plan_gives_the_loop_the_long_wait_and_wraps_the_tools() {
        let plan = BackgroundPlan { approval_wait: std::time::Duration::from_secs(99_000), wrap: Arc::new(|t| t) };
        let l = plan.limits(crate::agent::RunLimits::default());
        assert_eq!(l.approval_timeout, std::time::Duration::from_secs(99_000));
        assert_eq!(l.max_steps, crate::agent::RunLimits::default().max_steps, "nothing else of the limits changes");
    }
}
