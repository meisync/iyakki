//! The task manager's link to the core's work ledger (F-IDE-92): migration step 1 of docs/development/FLEET-WORK-DESIGN.md section 8. Every task of the
//! manager is mirrored as a work item, so the person (and later the master) can ask "how is it going?" and the ledger survives a restart of the screen
//! program or the core.
//!
//! WHAT: [`WorkLink`] holds the ledger and the session (the workspace's folder name); [`Manager::set_work`] attaches it; `work_sync` (called from `pump` and
//! `list`) turns the tasks into snapshots; [`ManagerExec`] is the executor the ledger asks to resume a task after a restart or a sign-in, or to stop
//! it at a sign-out. A ledger failure is audited and NEVER stops or fails a task (the same rule as the feature ledger's hook).
//!
//! WHO OWNS THE MANAGER (F-IDE-94): the core's hub (`work_hub.rs`), one manager per person and workspace folder, alive as long as the core; a screen
//! attaches to it and detaches. Each manager is the executor of its own session's items (`WorkLedger::set_executor_for`), and it tells the ledger the
//! verdict of a card (`work_verdict`, KI-4061). Still a mirror for the start of work: the manager starts a task and the ledger mirrors it; `assign`
//! from the ledger's side comes with the fleet rows.
//!
//! HOW TO REMOVE: delete this file, `work` in `tasks.rs` (`Inner`, `pump`, `list`) and the attach in `tasks_facet.rs`.

use std::sync::Arc;

use iyakki_shared::tasks::{Status, Task};

use crate::tasks::Manager;
use crate::work_ledger::{SnapState, TaskSnap, WorkExecutor, WorkLedger};

/// The ledger and the session a manager reports to.
#[derive(Clone)]
pub struct WorkLink {
    pub ledger: Arc<WorkLedger>,
    /// The workspace's folder name (what `Keep` is set for).
    pub session: String,
}

/// The work id of a task.
pub fn work_id(task: &str) -> String {
    format!("task-{task}")
}

/// The task id of a work id made by [`work_id`].
pub fn task_of(work: &str) -> Option<&str> {
    work.strip_prefix("task-")
}

/// The session name of a workspace folder.
pub fn session_name(root: &std::path::Path) -> String {
    root.file_name().map(|n| n.to_string_lossy().into_owned()).filter(|n| !n.is_empty()).unwrap_or_else(|| "workspace".into())
}

fn snap_state(s: Status) -> SnapState {
    match s {
        Status::Queued => SnapState::Queued,
        Status::Running => SnapState::Running,
        Status::NeedsYou => SnapState::NeedsYou,
        Status::Paused => SnapState::Paused,
        Status::Failed => SnapState::Failed,
        Status::Done => SnapState::Done,
        Status::Merged => SnapState::Merged,
        Status::Discarded => SnapState::Discarded,
        Status::Interrupted => SnapState::Interrupted,
    }
}

/// One task as the ledger mirrors it. Names and numbers: the goal never goes.
pub fn snap_of(t: &Task, session: &str, card: Option<(String, String)>) -> TaskSnap {
    let pct = if t.progress_total > 0 { ((t.progress_done * 100) / t.progress_total).min(100) as u8 } else { 0 };
    let text = if !t.error.is_empty() && matches!(t.status, Status::Failed) { t.error.clone() } else { t.last.clone() };
    TaskSnap { id: work_id(&t.id), title: t.title.clone(), workspace: session.to_string(), rows: t.rows.clone(), branch: t.branch.clone(), state: snap_state(t.status), text, pct, cost_cents: t.cost_cents.max(0.0).round() as u64, tokens: t.tokens, card, needs_secret: false }
}

/// What the ledger asks of the manager: resume a task by its saved place, stop one at a sign-out. The card cannot be raised again by the manager
/// (it lived in memory), so `ask` only says so.
pub struct ManagerExec(pub Manager);

impl WorkExecutor for ManagerExec {
    fn resume(&self, work: &str) {
        if let Some(id) = task_of(work) {
            if let Err(e) = self.0.resume(id, "") {
                self.0.audit_pub("work.error", &format!("resume of {work}: {e}"));
            } else {
                self.0.audit_pub("work.resume", &format!("{work} resumed from its saved place"));
            }
        }
    }
    fn halt(&self, work: &str) {
        if let Some(id) = task_of(work) {
            // a task that is not running cannot be paused: that is not an error here
            if self.0.pause(id).is_ok() {
                self.0.audit_pub("work.halt", &format!("{work} stopped: the person signed out or the home is locked"));
            }
        }
    }
    fn ask(&self, work: &str, _card: &iyakki_work_model::Card) {
        self.0.audit_pub("work.card", &format!("the approval card of {work} is shown again from the ledger"));
    }
}

impl Manager {
    /// Report this manager's tasks to the core's work ledger from now on, and let the ledger resume or stop them.
    pub fn set_work(&self, ledger: Arc<WorkLedger>, session: &str) {
        *self.inner_work().lock().unwrap_or_else(|e| e.into_inner()) = Some(WorkLink { ledger: ledger.clone(), session: session.to_string() });
        // one executor per session (workspace): with several workspaces each manager is asked about its own items only
        ledger.set_executor_for(session, Arc::new(ManagerExec(self.clone())));
        self.work_sync();
    }

    /// The person answered a card of this task (KI-4061): the ledger records the verdict itself instead of guessing it from the card being gone.
    /// A ledger failure is audited, never raised.
    pub(crate) fn work_verdict(&self, task: &str, call_id: &str, approved: bool) {
        let Some(link) = self.inner_work().lock().unwrap_or_else(|e| e.into_inner()).clone() else { return };
        match link.ledger.card_answered(&work_id(task), call_id, approved) {
            Ok(true) => self.audit_pub("work.approval", &format!("{} {} {} by the person", work_id(task), crate::work_ledger::name_of(call_id, 128), if approved { "yes" } else { "no" })),
            Ok(false) => {}
            Err(e) => self.audit_pub("work.error", &format!("the verdict of {task}: {e}")),
        }
    }

    /// Mirror every task now (the manager calls this from `pump`).
    pub(crate) fn work_sync(&self) {
        let all = self.list_quiet();
        self.work_sync_tasks(&all);
    }

    /// Mirror these tasks. A ledger failure is audited, never raised.
    pub(crate) fn work_sync_tasks(&self, all: &[Task]) {
        let Some(link) = self.inner_work().lock().unwrap_or_else(|e| e.into_inner()).clone() else { return };
        let approvals = self.approvals();
        for t in all {
            let card = approvals.iter().find(|a| a.task == t.id).map(|a| (a.call_id.clone(), a.summary.clone()));
            if let Err(e) = link.ledger.observe(&snap_of(t, &link.session, card)) {
                self.audit_pub("work.error", &format!("mirroring {}: {e}", t.id));
            }
        }
    }
}
