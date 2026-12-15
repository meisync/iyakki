//! The workspaces that work in the background, as the core serves them (F-IDE-162, owner 2026-12-10: several IDE workspaces run in PARALLEL, each with its
//! own folder, assistant session, running jobs, work ledger, approvals and budget, and one keeps going when the person looks at another).
//!
//! WHAT: [`Workspaces`] lists the workspaces of the signed-in person that have background work, each with its live state ([`WorkspaceState`]: running,
//! waiting for a card, paused, done, failed), one short line and its own counters; and pauses or stops one. A stop ends the runs of that workspace AND every
//! process the workspace started (its jobs); the processes of another workspace are never touched. Reading is free; pause and stop change work in progress
//! and are asked by the chat tools (`workspace_pause`, `workspace_stop`), so a caller of this facet that is not a person's own press must hold that approval.
//! The facet does no I/O itself: the real one is `iyakki_agent::workspaces`, the fake is `iyakki_core_fake::workspaces`, the SDK port is
//! `iyakki_ui_sdk::workspaces`.
//!
//! A workspace is named by its whole folder path or by its short name; a name that two workspaces share is refused in words (name the folder).
//!
//! How to remove: delete this module, its lines in `lib.rs` and `uicore.rs`, and its lines in `docs/development/core-surface.txt` (as `removed` lines).

use serde::{Deserialize, Serialize};

/// Where a workspace stands, the most urgent first: a card that waits for the person outranks running work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceState {
    /// An approval or a finished run's review waits for the person.
    Waiting,
    Running,
    /// Asked to pause: the run stopped where it was.
    Paused,
    Failed,
    Done,
}

impl WorkspaceState {
    pub fn word(self) -> &'static str {
        match self {
            WorkspaceState::Waiting => "waiting",
            WorkspaceState::Running => "running",
            WorkspaceState::Paused => "paused",
            WorkspaceState::Failed => "failed",
            WorkspaceState::Done => "done",
        }
    }
}

/// One workspace with background work. Names and numbers only: never the goal of a run, never a secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceInfo {
    /// The short name (the folder's last part).
    pub name: String,
    /// The whole folder path.
    pub folder: String,
    pub state: WorkspaceState,
    /// What it is doing, in one short line.
    pub line: String,
    /// Background runs of this workspace that are not over.
    pub running_runs: u32,
    /// Processes (jobs) this workspace started that still run.
    pub running_jobs: u32,
    /// What waits for the person (the card's line), when something does.
    pub waiting_for: Option<String>,
    /// Runs of this workspace that wait for the person: a card, a review or a block (F-IDE-163). They hold no slot and no thread.
    #[serde(default)]
    pub waiting_runs: u32,
    /// Of those, the runs that are blocked (the agent said it cannot go on).
    #[serde(default)]
    pub blocked_runs: u32,
    /// Why the first blocked run is blocked, `kind: reason`, when one is.
    #[serde(default)]
    pub blocked_reason: Option<String>,
    pub changed_files: u32,
    pub tokens: u64,
    pub cost_cents: u64,
}

/// The longest workspace name or path the facet takes.
pub const MAX_REF: usize = 512;

/// A workspace reference is a whole folder path or a short name: not empty, not long, no control characters. Shared by every implementation.
pub fn check_ref(w: &str) -> Result<(), String> {
    let t = w.trim();
    if t.is_empty() {
        return Err("say which workspace (its whole folder path or its name)".into());
    }
    if t.len() > MAX_REF || t.chars().any(char::is_control) {
        return Err(format!("a workspace is named by a folder path or a name of at most {MAX_REF} characters, without control characters"));
    }
    Ok(())
}

/// The sentence for a reference that fits more than one workspace.
pub fn ambiguous(name: &str, folders: &[String]) -> String {
    format!("“{name}” is the name of {} workspaces ({}): name the whole folder path", folders.len(), folders.join(", "))
}

/// The background workspaces of the core. Every call names the signed-in person; one person never sees or touches another person's workspaces.
pub trait Workspaces: Send + Sync {
    /// The person's workspaces that have background work, most urgent first. Free: nothing changes. Empty: none, or this core has no background workspaces.
    fn list(&self, _user: &str) -> Vec<WorkspaceInfo> {
        Vec::new()
    }
    /// Ask the workspace's runs to pause (they stop where they are; a plain run is stopped, an Autopilot run saves its place). Its jobs keep going. The
    /// words say how many runs were asked.
    fn pause(&self, _user: &str, _workspace: &str) -> Result<String, String> {
        Err("this core has no background workspaces".into())
    }
    /// End the workspace's runs and every process it started. The words say how many of each. Another workspace is never touched.
    fn stop(&self, _user: &str, _workspace: &str) -> Result<String, String> {
        Err("this core has no background workspaces".into())
    }
}

/// The default: no background workspaces.
pub struct NoWorkspaces;
impl Workspaces for NoWorkspaces {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_core_without_background_workspaces_lists_none_and_refuses_in_words() {
        assert!(NoWorkspaces.list("ann").is_empty());
        assert!(NoWorkspaces.pause("ann", "/w").unwrap_err().contains("no background workspaces"));
        assert!(NoWorkspaces.stop("ann", "/w").unwrap_err().contains("no background workspaces"));
    }

    #[test]
    fn a_reference_is_a_path_or_a_name_and_nothing_odd() {
        assert!(check_ref("/home/ann/shop").is_ok() && check_ref("shop").is_ok());
        assert!(check_ref("  ").unwrap_err().contains("which workspace"));
        assert!(check_ref("a\nb").is_err() && check_ref(&"x".repeat(MAX_REF + 1)).is_err());
    }

    #[test]
    fn the_most_urgent_state_sorts_first() {
        let mut v = vec![WorkspaceState::Done, WorkspaceState::Running, WorkspaceState::Waiting, WorkspaceState::Failed];
        v.sort();
        assert_eq!(v.iter().map(|s| s.word()).collect::<Vec<_>>(), ["waiting", "running", "failed", "done"]);
    }

    #[test]
    fn two_workspaces_with_one_name_are_named_in_the_refusal() {
        let s = ambiguous("shop", &["/a/shop".into(), "/b/shop".into()]);
        assert!(s.contains("2 workspaces") && s.contains("/a/shop") && s.contains("/b/shop") && s.contains("whole folder path"), "{s}");
    }
}
