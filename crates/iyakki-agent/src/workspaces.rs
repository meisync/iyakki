//! The real [`Workspaces`] facet (F-IDE-162): the signed-in person's workspaces that have background work, with live state, and pause and stop.
//!
//! WHAT: a view over the background runs of the core ([`BgRuns`], F-IDE-161) and the jobs ([`Jobs`]) grouped by workspace folder. A workspace is the
//! folder a run was started in (its real path); its state is the most urgent of its runs (a card that waits, running, then the latest end), its counters
//! are the sums of its own runs. A run belongs to the core, so a workspace keeps running when the person looks at another: the list is just where they see it.
//! ISOLATION: a start can never claim another running workspace's folder (`BgRuns::start`), a run's file writes stay inside its folder
//! (`bgconfine::WorkspaceConfined`), and a stop ends the runs and the jobs of ONE workspace only: a job counts as the workspace's when its working folder
//! is inside the workspace folder or it was started under the workspace's name.
//!
//! LIMITS (honest): a pause of a plain run stops it (its changes stay, it is started again with the same goal); an Autopilot run saves its place but is not
//! resumed from here yet. The processes a run's agent started in the toolbox pod end with the pod's own deadline; the jobs this facet stops are the core's.
//!
//! HOW TO REMOVE: delete this file, `workspaces_tests.rs`, the `mod` line, the `devmode/wstools*.rs` chat tools and the `workspaces()` line in `corehandle.rs`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use iyakki_core_api::workspaces::{ambiguous, check_ref, WorkspaceInfo, WorkspaceState, Workspaces};

use crate::bgruns::{BgRuns, BgView};
use crate::jobs::{Job, Jobs};

pub struct AgentWorkspaces {
    data: PathBuf,
}

impl AgentWorkspaces {
    pub fn new(data: &Path) -> Arc<AgentWorkspaces> {
        Arc::new(AgentWorkspaces { data: data.to_path_buf() })
    }

    fn jobs(&self) -> Jobs {
        Jobs::new(&self.data.join("jobs"))
    }
}

/// One workspace as it is found: its runs and the jobs that are its own.
struct Group {
    name: String,
    folder: PathBuf,
    runs: Vec<BgView>,
}

fn real(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

fn live(state: &str) -> bool {
    matches!(state, "running" | "needs_approval" | "blocked")
}

fn waits(r: &BgView) -> bool {
    r.card.is_some() && matches!(r.state.as_str(), "needs_approval" | "blocked" | "review")
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

impl AgentWorkspaces {
    fn groups(&self, user: &str) -> Vec<Group> {
        let bg = BgRuns::open(&self.data);
        bg.sync(user);
        let mut out: Vec<Group> = Vec::new();
        for r in bg.list(user).into_iter().filter(|r| r.host.is_empty() || r.host == "local") {
            let folder = real(&r.folder);
            match out.iter_mut().find(|g| g.folder == folder) {
                Some(g) => g.runs.push(r),
                None => out.push(Group { name: r.workspace.clone(), folder, runs: vec![r] }),
            }
        }
        out
    }

    /// The jobs of the person that still run and belong to this workspace: working inside its folder, or started under its name from a folder that
    /// is no other workspace's (two workspaces may share a name; the folder decides).
    fn jobs_of(&self, user: &str, g: &Group, all: &[Group]) -> Vec<Job> {
        let in_other = |cwd: &Path| all.iter().any(|o| o.folder != g.folder && cwd.starts_with(&o.folder));
        self.jobs()
            .list(user)
            .into_iter()
            .filter(|j| {
                let cwd = real(Path::new(&j.cwd));
                j.running() && (cwd.starts_with(&g.folder) || (j.workspace == g.name && !in_other(&cwd)))
            })
            .collect()
    }

    fn info(&self, user: &str, g: &Group, all: &[Group]) -> WorkspaceInfo {
        let jobs = self.jobs_of(user, g, all).len();
        let running_runs = g.runs.iter().filter(|r| live(&r.state)).count();
        let waiting = g.runs.iter().find(|r| waits(r));
        let blocked: Vec<&BgView> = g.runs.iter().filter(|r| r.state == "blocked").collect();
        let newest = |f: &dyn Fn(&BgView) -> bool| g.runs.iter().filter(|r| f(r)).max_by_key(|r| (r.started, r.id.clone()));
        let last_over = newest(&|r| !live(&r.state));
        let (state, line) = if let Some(w) = waiting {
            (WorkspaceState::Waiting, w.line.clone())
        } else if let Some(r) = newest(&|r| live(&r.state)) {
            (WorkspaceState::Running, r.line.clone())
        } else if last_over.is_some_and(|r| r.state == "paused") {
            (WorkspaceState::Paused, last_over.map(|r| r.line.clone()).unwrap_or_default())
        } else if jobs > 0 {
            (WorkspaceState::Running, format!("{} running", plural(jobs, "process", "processes")))
        } else {
            match last_over {
                Some(r) if matches!(r.state.as_str(), "failed" | "interrupted") => (WorkspaceState::Failed, r.line.clone()),
                Some(r) => (WorkspaceState::Done, r.line.clone()),
                None => (WorkspaceState::Done, String::new()),
            }
        };
        WorkspaceInfo {
            name: g.name.clone(),
            folder: g.folder.to_string_lossy().into_owned(),
            state,
            line,
            running_runs: running_runs as u32,
            running_jobs: jobs as u32,
            waiting_for: waiting.and_then(|r| r.card.as_ref().map(|c| c.summary.clone())),
            waiting_runs: g.runs.iter().filter(|r| waits(r)).count() as u32,
            blocked_runs: blocked.len() as u32,
            blocked_reason: blocked.first().and_then(|r| r.blocked.as_ref()).map(|b| format!("{}: {}", b.kind, b.reason)),
            changed_files: g.runs.iter().map(|r| r.changed).sum(),
            tokens: g.runs.iter().map(|r| r.tokens).sum(),
            cost_cents: g.runs.iter().map(|r| r.cost_cents).sum(),
        }
    }

    /// The one workspace a name or a folder path means (and the other workspaces, which decide whose a job is), or the sentence why not.
    fn find(&self, user: &str, which: &str) -> Result<(Group, Vec<Group>), String> {
        check_ref(which)?;
        let which = which.trim();
        let by_path = real(Path::new(which));
        let all = self.groups(user);
        let hit: Vec<usize> = (0..all.len()).filter(|i| all[*i].folder == by_path || all[*i].name == which).collect();
        match hit.len() {
            0 => Err(format!("no workspace “{}” with background work in your workspaces (workspace_list shows them)", which.chars().take(80).collect::<String>())),
            1 => {
                let mut all = all;
                let g = all.remove(hit[0]);
                Ok((g, all))
            }
            _ => Err(ambiguous(which, &hit.iter().map(|i| all[*i].folder.to_string_lossy().into_owned()).collect::<Vec<_>>())),
        }
    }
}

impl Workspaces for AgentWorkspaces {
    fn list(&self, user: &str) -> Vec<WorkspaceInfo> {
        let all = self.groups(user);
        let mut v: Vec<WorkspaceInfo> = all.iter().map(|g| self.info(user, g, &all)).collect();
        v.sort_by(|a, b| (a.state, &a.name, &a.folder).cmp(&(b.state, &b.name, &b.folder)));
        v
    }

    fn pause(&self, user: &str, workspace: &str) -> Result<String, String> {
        let (g, _others) = self.find(user, workspace)?;
        let bg = BgRuns::open(&self.data);
        let live: Vec<&BgView> = g.runs.iter().filter(|r| live(&r.state)).collect();
        if live.is_empty() {
            return Err(format!("no run of {} is running, so there is nothing to pause (workspace_stop ends its processes)", g.name));
        }
        let mut failed = Vec::new();
        for r in &live {
            if let Err(e) = bg.pause(user, &r.id) {
                failed.push(format!("{}: {e}", r.id));
            }
        }
        if !failed.is_empty() {
            return Err(format!("could not pause every run of {}: {}", g.name, failed.join("; ")));
        }
        log::info!("workspace.pause: {} ({} asked)", g.name, live.len());
        Ok(format!("Asked {} of {} to pause; they stop where they are and keep what they did. The processes keep going (workspace_stop ends them).", plural(live.len(), "run", "runs"), g.name))
    }

    fn stop(&self, user: &str, workspace: &str) -> Result<String, String> {
        let (g, others) = self.find(user, workspace)?;
        let bg = BgRuns::open(&self.data);
        let runs: Vec<&BgView> = g.runs.iter().filter(|r| live(&r.state)).collect();
        let jobs = self.jobs_of(user, &g, &others);
        if runs.is_empty() && jobs.is_empty() {
            return Err(format!("nothing is running in {}: no run and no process", g.name));
        }
        let mut failed = Vec::new();
        for r in &runs {
            if let Err(e) = bg.stop(user, &r.id) {
                failed.push(format!("run {}: {e}", r.id));
            }
        }
        let table = self.jobs();
        for j in &jobs {
            if let Err(e) = table.stop(user, &j.id, Duration::from_millis(500)) {
                failed.push(format!("process {}: {e}", j.id));
            }
        }
        if !failed.is_empty() {
            return Err(format!("{} did not stop completely: {}", g.name, failed.join("; ")));
        }
        log::info!("workspace.stop: {} ({} runs, {} processes)", g.name, runs.len(), jobs.len());
        Ok(format!("Stopped {} and {} of {}; what they did stays.", plural(runs.len(), "run", "runs"), plural(jobs.len(), "process", "processes"), g.name))
    }
}

#[cfg(test)]
#[path = "workspaces_tests.rs"]
mod tests;
