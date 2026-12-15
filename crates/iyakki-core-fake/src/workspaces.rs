//! The fake background workspaces (F-IDE-162): scripted workspaces per person, no run, no process. It follows the same rules as the real facet (a name or a
//! whole folder path, a name two workspaces share is refused, another person's workspace is not found, pause needs a running run, stop ends the runs and
//! the processes of that one workspace only) so a test of an SDK app against it means the same thing as against the device. It records what was asked
//! (`audit`) and never touches a file or a process.

use iyakki_core_api::workspaces::{ambiguous, check_ref, WorkspaceInfo, WorkspaceState, Workspaces};
use std::sync::Mutex;

#[derive(Default)]
pub struct FakeWorkspaces {
    st: Mutex<State>,
}

#[derive(Default)]
struct State {
    list: Vec<(String, WorkspaceInfo)>,
    audit: Vec<String>,
}

fn lock(m: &Mutex<State>) -> std::sync::MutexGuard<'_, State> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl FakeWorkspaces {
    pub fn new() -> FakeWorkspaces {
        FakeWorkspaces::default()
    }

    /// A workspace of `user` the test adds.
    pub fn add(&self, user: &str, w: WorkspaceInfo) {
        lock(&self.st).list.push((user.to_string(), w));
    }

    /// A running workspace with `runs` runs and `jobs` processes, for a short test.
    pub fn running(name: &str, folder: &str, runs: u32, jobs: u32) -> WorkspaceInfo {
        WorkspaceInfo { name: name.into(), folder: folder.into(), state: WorkspaceState::Running, line: "working".into(), running_runs: runs, running_jobs: jobs, waiting_for: None, waiting_runs: 0, blocked_runs: 0, blocked_reason: None, changed_files: 0, tokens: 0, cost_cents: 0 }
    }

    /// What was asked, in order (`pause NAME`, `stop NAME`).
    pub fn audit(&self) -> Vec<String> {
        lock(&self.st).audit.clone()
    }

    fn find(&self, s: &State, user: &str, which: &str) -> Result<usize, String> {
        check_ref(which)?;
        let which = which.trim();
        let hits: Vec<usize> = (0..s.list.len()).filter(|i| s.list[*i].0 == user && (s.list[*i].1.folder == which || s.list[*i].1.name == which)).collect();
        match hits.len() {
            0 => Err(format!("no workspace “{}” with background work in your workspaces (workspace_list shows them)", which.chars().take(80).collect::<String>())),
            1 => Ok(hits[0]),
            _ => Err(ambiguous(which, &hits.iter().map(|i| s.list[*i].1.folder.clone()).collect::<Vec<_>>())),
        }
    }
}

impl Workspaces for FakeWorkspaces {
    fn list(&self, user: &str) -> Vec<WorkspaceInfo> {
        let mut v: Vec<WorkspaceInfo> = lock(&self.st).list.iter().filter(|(u, _)| u == user).map(|(_, w)| w.clone()).collect();
        v.sort_by(|a, b| (a.state, &a.name, &a.folder).cmp(&(b.state, &b.name, &b.folder)));
        v
    }

    fn pause(&self, user: &str, workspace: &str) -> Result<String, String> {
        let mut s = lock(&self.st);
        let i = self.find(&s, user, workspace)?;
        let w = &mut s.list[i].1;
        if w.running_runs == 0 {
            return Err(format!("no run of {} is running, so there is nothing to pause (workspace_stop ends its processes)", w.name));
        }
        let (n, name) = (w.running_runs, w.name.clone());
        w.running_runs = 0;
        w.state = WorkspaceState::Paused;
        w.waiting_for = None;
        s.audit.push(format!("pause {name}"));
        Ok(format!("Asked {n} run{} of {name} to pause; they stop where they are and keep what they did. The processes keep going (workspace_stop ends them).", if n == 1 { "" } else { "s" }))
    }

    fn stop(&self, user: &str, workspace: &str) -> Result<String, String> {
        let mut s = lock(&self.st);
        let i = self.find(&s, user, workspace)?;
        let w = &mut s.list[i].1;
        if w.running_runs == 0 && w.running_jobs == 0 {
            return Err(format!("nothing is running in {}: no run and no process", w.name));
        }
        let (r, j, name) = (w.running_runs, w.running_jobs, w.name.clone());
        w.running_runs = 0;
        w.running_jobs = 0;
        w.state = WorkspaceState::Done;
        w.waiting_for = None;
        s.audit.push(format!("stop {name}"));
        Ok(format!("Stopped {r} run{} and {j} process{} of {name}; what they did stays.", if r == 1 { "" } else { "s" }, if j == 1 { "" } else { "es" }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fake_lists_only_the_persons_own_most_urgent_first_and_follows_the_real_rules() {
        let f = FakeWorkspaces::new();
        let mut waits = FakeWorkspaces::running("zed", "/w/zed", 1, 0);
        waits.state = WorkspaceState::Waiting;
        f.add("ann", FakeWorkspaces::running("alpha", "/w/alpha", 1, 2));
        f.add("ann", waits);
        f.add("bob", FakeWorkspaces::running("alpha", "/b/alpha", 1, 0));
        assert_eq!(f.list("ann").iter().map(|w| w.name.as_str()).collect::<Vec<_>>(), ["zed", "alpha"]);
        assert!(f.stop("bob", "/w/alpha").unwrap_err().contains("no workspace"), "another person's workspace is not found");
        let said = f.stop("ann", "alpha").unwrap();
        assert!(said.contains("1 run") && said.contains("2 processes"), "{said}");
        assert_eq!(f.list("bob")[0].running_runs, 1, "bob's is untouched");
        assert!(f.stop("ann", "alpha").unwrap_err().contains("nothing is running"));
        assert!(f.pause("ann", "alpha").unwrap_err().contains("nothing to pause"));
        assert_eq!(f.audit(), vec!["stop alpha".to_string()]);
    }

    #[test]
    fn a_shared_name_is_refused_and_the_folder_names_one() {
        let f = FakeWorkspaces::new();
        f.add("ann", FakeWorkspaces::running("shop", "/a/shop", 1, 0));
        f.add("ann", FakeWorkspaces::running("shop", "/b/shop", 1, 0));
        assert!(f.pause("ann", "shop").unwrap_err().contains("2 workspaces"));
        assert!(f.pause("ann", "/b/shop").unwrap().contains("pause"));
        assert_eq!(f.list("ann").iter().filter(|w| w.state == WorkspaceState::Paused).count(), 1);
        assert!(f.pause("ann", " ").is_err());
    }
}
