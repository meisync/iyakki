//! Detached jobs as work items of the core's ledger (F-IDE-103; design docs/development/IDE-BACKGROUND-CORE-DESIGN.md).
//!
//! WHAT: a job (`jobs.rs`: a long command that runs on its own, its files under `<data>/jobs/<person>/<id>/`) is mirrored into the person's work ledger as
//! the item `job-<id>`, the way `work_mirror.rs` mirrors a board task as `task-<id>`: queued tasks and jobs, running ones and finished ones all show in
//! `work_digest`, `work_status` and `work_watch`, in the session (workspace) the job belongs to (`chat` for a job started outside the IDE). The job keeps its
//! own files and its own tools (`job_*`); the ledger only mirrors. [`sync`] is called wherever the ledger is read ([`crate::work_hub::Hub::sync`]), so a read is right
//! with no screen open. A job that was already over when the ledger first saw it is not entered (history is the job list's). A job that left the list while
//! the ledger still held it as running (a finished job the person removed before the ledger looked) ends its item as cancelled, in words.
//!
//! THROUGH THE LEDGER: `cancel` stops the job (TERM to its group, KILL after the grace), `forget` removes a FINISHED job from the list; a job is a plain
//! command, so `pause` is refused in words. The caller has asked the person (`WorkApi::cancel` asks first); a person reaches only their own jobs.
//!
//! NOT HERE: the workspace chat's own agent run as an item (F-IDE-107). HOW TO REMOVE: delete this file and `work_jobs_tests.rs`, their `mod` lines, and
//! the `work_jobs::` calls in `work_hub.rs` (`sync`, `cancel`, `pause`, `forget`).

use std::path::Path;

use crate::jobs::{Job, Jobs};
use crate::work_ledger::{for_user, name_of, SnapState, TaskSnap, WorkLedger};
use iyakki_shared::jobs::{State, STOP_GRACE};

/// The prefix of the work id of a job.
pub const PREFIX: &str = "job-";

/// The work id of a job.
pub fn work_id(job: &str) -> String {
    format!("{PREFIX}{job}")
}

/// The job id of a work id made by [`work_id`].
pub fn job_of(work: &str) -> Option<&str> {
    work.strip_prefix(PREFIX).filter(|j| !j.is_empty())
}

/// The session a job's item belongs to: its workspace, or `chat` for a job the chat started outside the IDE.
fn session_of(j: &Job) -> String {
    if j.workspace.is_empty() { "chat".to_string() } else { j.workspace.clone() }
}

/// One job as the ledger mirrors it: names and numbers (the command line never goes, only its label and the redacted last line).
pub fn snap_of(j: &Job) -> TaskSnap {
    let (state, text) = match &j.state {
        State::Running => (SnapState::Running, j.last_line.clone()),
        State::Succeeded => (SnapState::Done, if j.last_line.is_empty() { "succeeded".to_string() } else { format!("succeeded: {}", j.last_line) }),
        State::Failed(_) => (SnapState::Failed, format!("{}{}", j.state.label(), if j.last_line.is_empty() { String::new() } else { format!(": {}", j.last_line) })),
        State::Stopped => (SnapState::Discarded, "stopped".to_string()),
        State::Lost => (SnapState::Interrupted, "lost: the machine was restarted or the job was killed from outside".to_string()),
    };
    let pct = j.progress.map_or(0, |p| p.clamp(0.0, 100.0).round() as u8);
    TaskSnap { id: work_id(&j.id), title: name_of(&j.label, 80), workspace: session_of(j), rows: vec![], branch: String::new(), state, text, pct, cost_cents: 0, tokens: 0, card: None, needs_secret: false }
}

fn jobs_of(data: &Path) -> Jobs {
    Jobs::new(&data.join("jobs"))
}

/// Bring the person's ledger up to date with their jobs (cheap: a job that did not change writes nothing). A ledger failure is logged, never raised.
pub fn sync(data: &Path, user: &str) {
    let Ok(ledger) = for_user(data, user) else { return };
    sync_into(&jobs_of(data), user, &ledger);
}

/// [`sync`] over a given job store and ledger.
pub fn sync_into(jobs: &Jobs, user: &str, ledger: &WorkLedger) {
    let listed = jobs.visible_all(user);
    for j in &listed {
        if let Err(e) = ledger.observe(&snap_of(j)) {
            log::warn!("work ledger: mirroring job {}: {e}", j.id);
        }
    }
    // an item the ledger still holds as open whose job left the list (dismissed or aged out before the ledger saw it end)
    for work in ledger.open_items() {
        let Some(id) = job_of(&work) else { continue };
        if listed.iter().any(|j| j.id == id) {
            continue;
        }
        let gone = TaskSnap { id: work.clone(), title: "a job".into(), workspace: "chat".into(), rows: vec![], branch: String::new(), state: SnapState::Discarded, text: "the job left the list".into(), pct: 0, cost_cents: 0, tokens: 0, card: None, needs_secret: false };
        if let Err(e) = ledger.observe(&gone) {
            log::warn!("work ledger: ending the item of job {id}: {e}");
        }
    }
}

/// The job behind a work id, for this person only.
fn mine(data: &Path, user: &str, work: &str) -> Result<(Jobs, Job), String> {
    let id = job_of(work).ok_or_else(|| format!("no job behind {work}"))?;
    let jobs = jobs_of(data);
    let job = jobs.get(user, id).map_err(|_| format!("no job behind {work} in your jobs"))?;
    Ok((jobs, job))
}

/// `cancel` for a job item: stop the job (it keeps its log).
pub fn stop(data: &Path, user: &str, work: &str) -> Result<(), String> {
    let (jobs, job) = mine(data, user, work)?;
    jobs.stop(user, &job.id, STOP_GRACE)?;
    sync(data, user);
    Ok(())
}

/// `pause` for a job item: a job is a plain command and cannot be paused.
pub fn pause(data: &Path, user: &str, work: &str) -> Result<(), String> {
    mine(data, user, work)?;
    Err(format!("{work} is a job, a plain command that cannot be paused: stop it (workspace_task_stop) and start it again later"))
}

/// `forget` for a job item: a finished job leaves the list; a running one must be stopped first.
pub fn forget(data: &Path, user: &str, work: &str) -> Result<(), String> {
    let (jobs, job) = mine(data, user, work)?;
    if job.running() {
        return Err(format!("{work} still runs: stop it first (workspace_task_stop), then forget it"));
    }
    jobs.dismiss(user, &job.id)?;
    sync(data, user);
    Ok(())
}

#[cfg(test)]
#[path = "work_jobs_tests.rs"]
mod tests;
