//! `WorkspacesPort`: what an SDK app is handed to see the IDE workspaces that work in the background and to pause or stop one (F-IDE-162). Like the other
//! ports it carries no device access: the host gives the app a port bound to one person and the port is the core's (`Core::workspaces()`). The types below
//! are the SDK's own copies of the core's (`iyakki_core_api::workspaces`), so this crate depends on no other IYAKKI crate; the host maps them.
//!
//! The host-side meaning: reading is free; a pause or a stop changes work in progress, so the VIEW that offers the button asks the person first (and the
//! chat tools of the same facet ask on a card); a stop ends the runs and every process of that one workspace and never another's. [`MemWorkspaces`] is
//! the in-memory port for tests and the browser preview, with the same rules.
//!
//! HOW TO REMOVE: delete this file and its line in `lib.rs`.

use std::cell::RefCell;
use std::rc::Rc;

/// The sentence for a host with no background workspaces.
pub const UNAVAILABLE: &str = "Background workspaces are not available here.";

/// Where a workspace stands, the most urgent first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum WorkspaceState {
    Waiting,
    Running,
    Paused,
    Failed,
    Done,
}

impl WorkspaceState {
    pub fn word(self) -> &'static str {
        match self {
            WorkspaceState::Waiting => "waiting for you",
            WorkspaceState::Running => "running",
            WorkspaceState::Paused => "paused",
            WorkspaceState::Failed => "failed",
            WorkspaceState::Done => "done",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceInfo {
    pub name: String,
    pub folder: String,
    pub state: WorkspaceState,
    pub line: String,
    pub running_runs: u32,
    pub running_jobs: u32,
    pub waiting_for: Option<String>,
    /// Runs that wait for the person (a card, a review or a block) and, of those, the blocked ones with the first one's reason (F-IDE-163).
    pub waiting_runs: u32,
    pub blocked_runs: u32,
    pub blocked_reason: Option<String>,
    pub changed_files: u32,
    pub tokens: u64,
    pub cost_cents: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkspacesError {
    Unavailable,
    Refused(String),
}

impl WorkspacesError {
    pub fn words(&self) -> String {
        match self {
            WorkspacesError::Unavailable => UNAVAILABLE.to_string(),
            WorkspacesError::Refused(w) => w.clone(),
        }
    }
}

pub trait WorkspacesPort {
    /// The person's workspaces with background work, most urgent first. Free.
    fn list(&mut self) -> Result<Vec<WorkspaceInfo>, WorkspacesError>;
    /// Ask the workspace's runs to pause. The VIEW has asked the person first.
    fn pause(&mut self, _workspace: &str) -> Result<String, WorkspacesError> {
        Err(WorkspacesError::Unavailable)
    }
    /// End the workspace's runs and every process it started. The VIEW has asked the person first.
    fn stop(&mut self, _workspace: &str) -> Result<String, WorkspacesError> {
        Err(WorkspacesError::Unavailable)
    }
}

#[derive(Default)]
struct Mem {
    list: Vec<WorkspaceInfo>,
    off: bool,
    log: Vec<String>,
}

/// The in-memory port: scripted workspaces, the core's rules (a name or a folder, a shared name is refused, pause needs a running run, stop ends the runs
/// and processes of that one workspace). Clone it: one clone goes to the app, the other stays with the test.
#[derive(Clone, Default)]
pub struct MemWorkspaces {
    st: Rc<RefCell<Mem>>,
}

impl MemWorkspaces {
    pub fn new() -> MemWorkspaces {
        MemWorkspaces::default()
    }

    /// A host that serves no background workspaces.
    pub fn unavailable() -> MemWorkspaces {
        let m = MemWorkspaces::default();
        m.st.borrow_mut().off = true;
        m
    }

    pub fn add(&self, w: WorkspaceInfo) {
        self.st.borrow_mut().list.push(w);
    }

    /// What the person asked for, as sentences (`pause alpha`, `stop alpha`).
    pub fn log(&self) -> Vec<String> {
        self.st.borrow().log.clone()
    }

    fn find(m: &Mem, which: &str) -> Result<usize, WorkspacesError> {
        let which = which.trim();
        if which.is_empty() {
            return Err(WorkspacesError::Refused("say which workspace (its whole folder path or its name)".into()));
        }
        let hits: Vec<usize> = (0..m.list.len()).filter(|i| m.list[*i].folder == which || m.list[*i].name == which).collect();
        match hits.len() {
            0 => Err(WorkspacesError::Refused(format!("no workspace “{which}” with background work in your workspaces"))),
            1 => Ok(hits[0]),
            n => Err(WorkspacesError::Refused(format!("“{which}” is the name of {n} workspaces: name the whole folder path"))),
        }
    }
}

impl WorkspacesPort for MemWorkspaces {
    fn list(&mut self) -> Result<Vec<WorkspaceInfo>, WorkspacesError> {
        let m = self.st.borrow();
        if m.off {
            return Err(WorkspacesError::Unavailable);
        }
        let mut v = m.list.clone();
        v.sort_by(|a, b| (a.state, &a.name, &a.folder).cmp(&(b.state, &b.name, &b.folder)));
        Ok(v)
    }

    fn pause(&mut self, workspace: &str) -> Result<String, WorkspacesError> {
        let mut m = self.st.borrow_mut();
        if m.off {
            return Err(WorkspacesError::Unavailable);
        }
        let i = Self::find(&m, workspace)?;
        if m.list[i].running_runs == 0 {
            return Err(WorkspacesError::Refused(format!("no run of {} is running, so there is nothing to pause", m.list[i].name)));
        }
        let name = m.list[i].name.clone();
        m.list[i].running_runs = 0;
        m.list[i].state = WorkspaceState::Paused;
        m.log.push(format!("pause {name}"));
        Ok(format!("Asked the runs of {name} to pause."))
    }

    fn stop(&mut self, workspace: &str) -> Result<String, WorkspacesError> {
        let mut m = self.st.borrow_mut();
        if m.off {
            return Err(WorkspacesError::Unavailable);
        }
        let i = Self::find(&m, workspace)?;
        if m.list[i].running_runs == 0 && m.list[i].running_jobs == 0 {
            return Err(WorkspacesError::Refused(format!("nothing is running in {}", m.list[i].name)));
        }
        let name = m.list[i].name.clone();
        m.list[i].running_runs = 0;
        m.list[i].running_jobs = 0;
        m.list[i].state = WorkspaceState::Done;
        m.log.push(format!("stop {name}"));
        Ok(format!("Stopped the runs and processes of {name}."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(name: &str, folder: &str, runs: u32, jobs: u32, state: WorkspaceState) -> WorkspaceInfo {
        WorkspaceInfo { name: name.into(), folder: folder.into(), state, line: String::new(), running_runs: runs, running_jobs: jobs, waiting_for: None, waiting_runs: 0, blocked_runs: 0, blocked_reason: None, changed_files: 0, tokens: 0, cost_cents: 0 }
    }

    #[test]
    fn the_memory_port_lists_urgent_first_and_pauses_and_stops_one_workspace_only() {
        let m = MemWorkspaces::new();
        m.add(w("alpha", "/w/alpha", 1, 2, WorkspaceState::Running));
        m.add(w("bravo", "/w/bravo", 1, 0, WorkspaceState::Waiting));
        let mut p = m.clone();
        assert_eq!(p.list().unwrap().iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["bravo", "alpha"]);
        p.stop("alpha").unwrap();
        let l = p.list().unwrap();
        assert_eq!((l[0].state, l[0].running_runs), (WorkspaceState::Waiting, 1), "bravo is untouched");
        assert_eq!((l[1].state, l[1].running_jobs), (WorkspaceState::Done, 0));
        assert!(p.pause("alpha").unwrap_err().words().contains("nothing to pause"));
        assert!(p.stop("alpha").unwrap_err().words().contains("nothing is running"));
        assert_eq!(m.log(), vec!["stop alpha".to_string()]);
    }

    #[test]
    fn a_shared_name_an_unknown_name_and_a_host_without_workspaces_are_all_sentences() {
        let m = MemWorkspaces::new();
        m.add(w("shop", "/a/shop", 1, 0, WorkspaceState::Running));
        m.add(w("shop", "/b/shop", 1, 0, WorkspaceState::Running));
        let mut p = m.clone();
        assert!(p.pause("shop").unwrap_err().words().contains("2 workspaces"));
        assert!(p.pause("/b/shop").is_ok());
        assert!(p.stop("nowhere").unwrap_err().words().contains("no workspace"));
        assert!(p.stop("").is_err());
        assert_eq!(MemWorkspaces::unavailable().list().unwrap_err().words(), UNAVAILABLE);
        assert_eq!(MemWorkspaces::unavailable().stop("a").unwrap_err(), WorkspacesError::Unavailable);
    }
}
