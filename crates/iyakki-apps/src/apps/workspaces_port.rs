//! The SDK's `WorkspacesPort` over the core's background workspaces (F-IDE-162): what an SDK app that shows the IDE workspaces is handed.
//!
//! WHAT: [`CoreWorkspacesPort`] maps `Core::workspaces()` (`iyakki_core_api::workspaces::Workspaces`) to the SDK's plain types for ONE signed-in person. The
//! port only maps; the core decides which workspaces exist for the person, what a stop ends (the runs and the processes of that one workspace) and
//! how a refusal is worded. Nothing is cached.
//!
//! HOW TO REMOVE: delete this file, its tests and its `pub mod` line in mod.rs.

use std::sync::Arc;

use iyakki_core_api::workspaces::{WorkspaceInfo as ApiInfo, WorkspaceState as ApiState};
use iyakki_core_api::Core;
use iyakki_ui_sdk::workspaces::{WorkspaceInfo, WorkspaceState, WorkspacesError, WorkspacesPort};

pub struct CoreWorkspacesPort {
    core: Arc<dyn Core>,
    user: String,
}

impl CoreWorkspacesPort {
    pub fn new(core: Arc<dyn Core>, user: &str) -> CoreWorkspacesPort {
        CoreWorkspacesPort { core, user: user.to_string() }
    }
}

fn state_of(s: ApiState) -> WorkspaceState {
    match s {
        ApiState::Waiting => WorkspaceState::Waiting,
        ApiState::Running => WorkspaceState::Running,
        ApiState::Paused => WorkspaceState::Paused,
        ApiState::Failed => WorkspaceState::Failed,
        ApiState::Done => WorkspaceState::Done,
    }
}

fn info_of(w: ApiInfo) -> WorkspaceInfo {
    WorkspaceInfo { name: w.name, folder: w.folder, state: state_of(w.state), line: w.line, running_runs: w.running_runs, running_jobs: w.running_jobs, waiting_for: w.waiting_for, waiting_runs: w.waiting_runs, blocked_runs: w.blocked_runs, blocked_reason: w.blocked_reason, changed_files: w.changed_files, tokens: w.tokens, cost_cents: w.cost_cents }
}

/// The sentence of a core with no background workspaces is the port's "unavailable".
fn err(e: String) -> WorkspacesError {
    if e.contains("no background workspaces") { WorkspacesError::Unavailable } else { WorkspacesError::Refused(e) }
}

impl WorkspacesPort for CoreWorkspacesPort {
    fn list(&mut self) -> Result<Vec<WorkspaceInfo>, WorkspacesError> {
        // a core that has none lists nothing; say "unavailable" only when a change is refused for that reason
        Ok(self.core.workspaces().list(&self.user).into_iter().map(info_of).collect())
    }
    fn pause(&mut self, workspace: &str) -> Result<String, WorkspacesError> {
        self.core.workspaces().pause(&self.user, workspace).map_err(err)
    }
    fn stop(&mut self, workspace: &str) -> Result<String, WorkspacesError> {
        self.core.workspaces().stop(&self.user, workspace).map_err(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_core_fake::{FakeCore, FakeWorkspaces};

    #[test]
    fn the_port_maps_the_cores_workspaces_for_one_person_and_the_core_decides_what_stops() {
        let core = Arc::new(FakeCore::default());
        core.workspaces_fake().add("ann", FakeWorkspaces::running("alpha", "/w/alpha", 1, 1));
        core.workspaces_fake().add("bob", FakeWorkspaces::running("alpha", "/b/alpha", 1, 0));
        let mut p = CoreWorkspacesPort::new(core.clone(), "ann");
        let l = p.list().unwrap();
        assert_eq!((l.len(), l[0].folder.as_str(), l[0].state), (1, "/w/alpha", WorkspaceState::Running), "only ann's own workspace");
        assert!(p.stop("alpha").unwrap().contains("Stopped 1 run and 1 process"));
        assert_eq!(p.list().unwrap()[0].state, WorkspaceState::Done);
        assert!(p.stop("alpha").unwrap_err().words().contains("nothing is running"));
        assert_eq!(core.workspaces_fake().audit(), vec!["stop alpha".to_string()], "one stop, the core's own line");
        assert_eq!(core.workspaces().list("bob")[0].running_runs, 1, "bob's workspace was not touched");
    }

    #[test]
    fn a_core_with_no_background_workspaces_lists_none_and_refuses_a_change_as_unavailable() {
        let none = iyakki_core_api::NoWorkspaces;
        assert!(iyakki_core_api::Workspaces::list(&none, "ann").is_empty());
        assert_eq!(err(iyakki_core_api::Workspaces::pause(&none, "ann", "a").unwrap_err()), WorkspacesError::Unavailable);
        assert_eq!(err("no workspace “x” with background work".into()), WorkspacesError::Refused("no workspace “x” with background work".into()));
    }
}
