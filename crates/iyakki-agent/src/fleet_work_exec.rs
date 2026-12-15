//! The executor of fleet work on this computer (F-FLEET-25): leases of the kind `agent_task` run through the task machinery of `fleet_work.rs`.
//!
//! A lease becomes an accepted inbox item (`Hub::work_inbox_add`); the existing worker starts it as a task of this computer's manager under
//! this computer's own approvals, budgets and allow-lists, follows it, and hands the branch back as a Git bundle. This executor only maps the
//! item's states back to what the host agent reports: `running` with a line of words is progress, `handed_back` is done (the result names the
//! hand-back by a digest of what the hand-back says), `failed` is a failure. The master cannot add an approval or a capability: nothing here
//! carries one, and the task's own questions stay on this computer.
//!
//! A `command` item runs through a [`CommandRunner`]; a `job` item through a [`JobRunner`] (F-FLEET-18: the fake one in tests, the real one is
//! F-FLEET-31), under this computer's own quota; both are given back in words when this computer has no runner. Other kinds are refused in words.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, Weak};

use iyakki_work_model::command::bound_output;
use iyakki_work_model::{Command, Fence, ResultRef, WorkId, WorkKind, WorkSpec};

use crate::fleet_hub::{AssignBody, ExecEvent, Hub, WorkExecutor};
use crate::fleet_job::{JobResult, JobRunner, JobSpec, Quota, RunState};
use crate::ocipush::sha256_hex;

/// The inbox id of a work item (an assignment's id is 32 hex digits).
pub fn inbox_id(work: &str) -> String {
    sha256_hex(work.as_bytes())[..32].to_string()
}

/// What runs one typed command on this computer (F-FLEET-28). The host has already checked its own allow-list and, for a shell line,
/// the card; the runner only runs it. It returns what the command printed (the executor bounds and scrubs it) or the reason it could not.
pub trait CommandRunner: Send + Sync {
    fn run(&self, cmd: &Command) -> Result<String, String>;
}

/// Where the test command of the open workspace comes from, asked each time.
pub type TestCommand = Arc<dyn Fn() -> Option<(std::path::PathBuf, String, Vec<String>)> + Send + Sync>;

/// Where the build command of the open workspace comes from for a named target, asked each time (F-FLEET-28): its folder, the program and the arguments,
/// the target as the last one.
pub type BuildCommand = Arc<dyn Fn(&str) -> Option<(std::path::PathBuf, String, Vec<String>)> + Send + Sync>;

/// The last lines of this computer's own log as `collect_logs` reads them: the number asked for, oldest first.
pub type LogLines = Arc<dyn Fn(u32) -> Vec<String> + Send + Sync>;

/// The real runner: no shell is ever involved for a typed command (arguments go as a list); a shell line runs as `sh -c` after its card.
/// `layer_versions` answers from the layer record in force; `build` and `collect_logs` run the setups the caller gives; a command without its setup says so.
pub struct ProcessRunner {
    pub cwd: std::path::PathBuf,
    /// The open workspace's own test command: its folder, the program and its arguments (`None` in the closure: no project is open; no closure: this
    /// computer has no test setup, F-FLEET-28).
    pub tests: Option<TestCommand>,
    /// The open workspace's build command for a target (`None`: this computer has no build setup; `None` in the closure: no project is open).
    pub build: Option<BuildCommand>,
    /// The reader of this computer's own log for `collect_logs` (`None`: it has none to read).
    pub logs: Option<LogLines>,
    /// The layer words (`layer=version`) of this system as `layer_versions` reads them (F-FLEET-28); `None` where the caller has no record to read.
    pub layers: Option<Arc<dyn Fn() -> Vec<String> + Send + Sync>>,
}

impl ProcessRunner {
    /// R-9 (D-SECR-9): `git_fetch` reaches a remote this workspace already has (`git remote`) or a folder under the workspace, never an address the master
    /// names, and the branch is a plain name (no `:`, so no refspec that makes a ref of another name).
    fn check_fetch(&self, remote: &str, branch: &str) -> Result<(), String> {
        if branch.is_empty() || branch.starts_with(['-', '+']) || branch.chars().any(|c| c.is_whitespace() || c.is_control() || ":?*[\\^~".contains(c)) || branch.contains("..") {
            return Err("the fetch is refused: the branch must be a plain branch name".into());
        }
        use std::process::Command as Proc;
        let known = Proc::new("git").arg("-C").arg(&self.cwd).arg("remote").output().map(|o| String::from_utf8_lossy(&o.stdout).lines().any(|l| l == remote)).unwrap_or(false);
        let under = || -> bool {
            let (Ok(base), Ok(path)) = (self.cwd.canonicalize(), self.cwd.join(remote).canonicalize()) else { return false };
            !remote.contains("://") && path != base && path.starts_with(&base)
        };
        if known || under() {
            Ok(())
        } else {
            Err("the fetch is refused: the remote must be one this workspace already has, or a folder inside the workspace".into())
        }
    }
}

impl CommandRunner for ProcessRunner {
    fn run(&self, cmd: &Command) -> Result<String, String> {
        use std::process::Command as Proc;
        let out = match cmd {
            Command::GitFetch { remote, branch } => {
                self.check_fetch(remote, branch)?;
                Proc::new("git").arg("-C").arg(&self.cwd).args(["fetch", "--", remote, branch]).output()
            }
            Command::Shell { line } => Proc::new("sh").arg("-c").arg(line).current_dir(&self.cwd).output(),
            Command::RunTests { profile } if self.tests.is_some() => {
                if !profile.is_empty() {
                    return Err(format!("the workspace has one test command and no profiles, so the profile {profile} cannot be run: ask for run_tests without a profile"));
                }
                let Some((root, program, args)) = self.tests.as_ref().and_then(|t| t()) else { return Err("no project is open on this computer, so there is no test command to run".into()) };
                Proc::new(program).args(args).current_dir(root).output()
            }
            Command::Build { target } if self.build.is_some() => {
                let Some((root, program, args)) = self.build.as_ref().and_then(|b| b(target)) else { return Err("no project is open on this computer, so there is no build command to run".into()) };
                Proc::new(program).args(args).current_dir(root).output()
            }
            Command::CollectLogs { lines } if self.logs.is_some() => {
                let got = self.logs.as_ref().map(|f| f(*lines)).unwrap_or_default();
                let from = got.len().saturating_sub(*lines as usize);
                return if got.is_empty() { Err("this computer has no log lines to give yet".into()) } else { Ok(got[from..].join("\n")) };
            }
            Command::LayerVersions => {
                let words = self.layers.as_ref().map(|f| f()).unwrap_or_default();
                return if words.is_empty() { Err("this computer keeps no record of its layer versions".into()) } else { Ok(words.join("\n")) };
            }
            other => return Err(format!("this computer has no setup for the command {} yet", other.name())),
        }
        .map_err(|e| format!("could not start it: {e}"))?;
        let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
        text.push_str(&String::from_utf8_lossy(&out.stderr));
        if out.status.success() {
            Ok(text)
        } else {
            Err(format!("it ended with {}: {}", out.status, bound_output(&text, 6, 300)))
        }
    }
}

pub struct InboxExecutor {
    hub: Weak<Hub>,
    fleet: String,
    master: String,
    seen: Mutex<BTreeMap<WorkId, String>>,
    runner: Option<Arc<dyn CommandRunner>>,
    /// What finished commands reported, until the host polls.
    finished: Arc<Mutex<Vec<ExecEvent>>>,
    /// The runner of job items and this computer's quota for them.
    jobs: Option<(Arc<dyn JobRunner>, Quota)>,
    /// Jobs started here: the run's handle and whether `running` was reported.
    running: Mutex<BTreeMap<WorkId, (String, bool)>>,
    /// Logs of finished jobs the master has not got yet (F-FLEET-39): at most [`KEPT_LOGS`], each at most `MAX_LOG_BYTES`; never one that looks like a credential.
    logs: crate::fleet_host_logs::HostLogs,
}

impl InboxExecutor {
    pub fn new(hub: &Arc<Hub>, fleet: &str, master_member: &str) -> InboxExecutor {
        InboxExecutor { hub: Arc::downgrade(hub), fleet: fleet.into(), master: master_member.into(), seen: Mutex::new(BTreeMap::new()), runner: None, finished: Arc::new(Mutex::new(vec![])), jobs: None, running: Mutex::new(BTreeMap::new()), logs: crate::fleet_host_logs::HostLogs::in_memory() }
    }

    /// The runner of job items and the quota this computer gives them (without one, a job item is given back in words).
    pub fn with_jobs(mut self, r: Arc<dyn JobRunner>, q: Quota) -> InboxExecutor {
        self.jobs = Some((r, q));
        self
    }

    /// Keep the copies of finished job logs in this folder (one per account), so a restart of the host between the result and the last chunk does not lose
    /// the log (F-FLEET-43). Without it they live in memory.
    pub fn with_log_dir(mut self, dir: &std::path::Path) -> InboxExecutor {
        self.logs = crate::fleet_host_logs::HostLogs::on_disk(dir);
        self
    }

    /// The copies of finished job logs this executor keeps (a test reads them).
    pub fn kept_logs(&self) -> &crate::fleet_host_logs::HostLogs {
        &self.logs
    }

    /// The runner of command items (without one, a command item is given back in words).
    pub fn with_runner(mut self, r: Arc<dyn CommandRunner>) -> InboxExecutor {
        self.runner = Some(r);
        self
    }
}

/// The assignment the existing worker understands, made from a work item.
pub fn assign_body(spec: &WorkSpec) -> AssignBody {
    AssignBody {
        id: inbox_id(&spec.id.0),
        title: spec.title.clone(),
        goal: if spec.goal.trim().is_empty() { spec.title.clone() } else { spec.goal.clone() },
        base_branch: spec.inputs.branch.clone(),
        base_commit: spec.inputs.base_commit.clone(),
        rows: spec.inputs.rows.clone(),
        context_digest: spec.inputs.context_digest.clone(),
        budget_tokens: spec.budget.max_tokens,
        model_class: spec.requires.models.first().cloned().unwrap_or_default(),
        after: vec![],
    }
}

/// The job spec of the existing fleet jobs, made from the parameters of a work item (the id is the item's, 32 hex digits of its hash).
fn job_spec(spec: &WorkSpec) -> Result<JobSpec, String> {
    let p = spec.job.as_ref().ok_or("this job item names nothing to run")?;
    let j = JobSpec { id: inbox_id(&spec.id.0), title: spec.title.clone(), kind: p.kind.clone(), image: p.image.clone(), command: p.command.clone(), cpu_m: p.cpu_m, mem_mb: p.mem_mb, gpu: p.gpu, timeout_s: p.timeout_s, source: p.source.clone(), source_sha256: p.source_sha256.clone() };
    j.check()?;
    Ok(j)
}

/// One line for the master: how the run ended, with the size of the log, and why the log did not travel if it did not.
fn job_summary(r: &JobResult) -> String {
    let code = r.exit.map(|c| format!("exit {c}")).unwrap_or_else(|| "no exit code".into());
    let mut s = format!("{} ({code}, log {} bytes)", r.state, r.log_len);
    if let Some(w) = &r.withheld {
        s.push_str(&format!("; log withheld: {w}"));
    }
    bound_output(&s, 2, 380)
}

impl InboxExecutor {
    fn run_job(&self, work: &WorkId, spec: &WorkSpec, fence: Fence) -> Result<(), String> {
        let Some((runner, quota)) = &self.jobs else {
            return Err("this computer has no job runner yet (the real one is the row F-FLEET-31), so it cannot take a job from the fleet".into());
        };
        let job = job_spec(spec)?;
        let hub = self.hub.upgrade().ok_or("the fleet is not running")?;
        let mut running = self.running.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match crate::fleet_job::judge(&job, quota, running.len(), hub.status().accept, true) {
            crate::fleet_job::Verdict::Refuse(why) => return Err(why),
            crate::fleet_job::Verdict::Card => {}
        }
        // the runner knows the job by its id; the lease it runs under is what the master checks before it sends the source (F-FLEET-47)
        if !job.source_sha256.is_empty() {
            hub.note_source_lease(&job.id, work, fence);
        }
        let handle = runner.start(&job, &iyakki_shared::fleetview::fingerprint(&self.master)).inspect_err(|_| hub.forget_source_lease(&job.id))?;
        hub.audit_line("fleet.job.start", &format!("job={} namespace=work", &job.id[..8]));
        running.insert(work.clone(), (handle, false));
        Ok(())
    }

    fn stop_job(&self, work: &WorkId) {
        let gone = self.running.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(work);
        if let Some(h) = self.hub.upgrade() {
            h.forget_source_lease(&inbox_id(&work.0));
        }
        if let (Some((handle, _)), Some((runner, _))) = (gone, &self.jobs) {
            runner.stop(&handle);
        }
    }

    fn poll_jobs(&self) -> Vec<ExecEvent> {
        let Some((runner, _)) = &self.jobs else { return vec![] };
        let mut out = vec![];
        let mut running = self.running.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut ended = vec![];
        for (work, (handle, said)) in running.iter_mut() {
            match runner.poll(handle) {
                RunState::Running => {
                    if !*said {
                        *said = true;
                        out.push(ExecEvent::Progress { work: work.clone(), text: "the job is running".into(), pct: 0, cost_cents: 0, tokens: 0 });
                    }
                }
                RunState::Exited(code) => {
                    let state = if code == 0 { "done" } else { "failed" };
                    let text = runner.log(handle);
                    let r = JobResult::from_run(state, Some(code), &text);
                    // the whole log follows the result to the master, unless it holds a credential or is too big (F-FLEET-39)
                    if code == 0 && r.withheld.is_none() && (text.len() as u64) <= iyakki_work_model::MAX_LOG_BYTES {
                        self.logs.keep(work, &text);
                    }
                    ended.push(work.clone());
                    out.push(if code == 0 {
                        ExecEvent::Done { work: work.clone(), result: ResultRef { digest: iyakki_work_model::Digest(format!("sha256:{}", r.log_sha256)), size: r.log_len, summary: job_summary(&r) } }
                    } else {
                        ExecEvent::Failed { work: work.clone(), words: format!("the job ended with exit {code} (log {} bytes)", r.log_len), retryable: false }
                    });
                }
                RunState::Failed(why) => {
                    ended.push(work.clone());
                    out.push(ExecEvent::Failed { work: work.clone(), words: bound_output(&why, 4, 300), retryable: true });
                }
            }
        }
        for w in ended {
            running.remove(&w);
            if let Some(h) = self.hub.upgrade() {
                h.forget_source_lease(&inbox_id(&w.0));
            }
        }
        out
    }
}

impl WorkExecutor for InboxExecutor {
    fn log_of(&self, work: &WorkId) -> Option<String> {
        self.logs.get(work)
    }

    fn log_sent(&self, work: &WorkId) {
        self.logs.forget(work);
    }

    fn log_fence(&self, work: &WorkId, fence: Fence) {
        self.logs.note_fence(work, fence);
    }

    fn log_offers(&self) -> Vec<(WorkId, Fence)> {
        self.logs.offers()
    }

    fn run(&self, work: &WorkId, spec: &WorkSpec, fence: Fence, _resume: bool) -> Result<(), String> {
        if spec.kind == WorkKind::Command {
            let (Some(cmd), Some(runner)) = (spec.command.clone(), self.runner.clone()) else {
                return Err("this computer has no runner for commands from the fleet".into());
            };
            let (work, done) = (work.clone(), self.finished.clone());
            std::thread::spawn(move || {
                let ev = match runner.run(&cmd) {
                    Ok(out) => {
                        let digest = format!("sha256:{}", sha256_hex(format!("command:{}:{out}", work.0).as_bytes()));
                        ExecEvent::Done { work, result: ResultRef { digest: iyakki_work_model::Digest(digest), size: out.len() as u64, summary: bound_output(&out, 8, 380) } }
                    }
                    Err(why) => ExecEvent::Failed { work, words: bound_output(&why, 6, 380), retryable: false },
                };
                done.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(ev);
            });
            return Ok(());
        }
        if spec.kind == WorkKind::Job {
            return self.run_job(work, spec, fence);
        }
        if spec.kind != WorkKind::AgentTask {
            return Err(format!("this computer runs only agent tasks and commands from the fleet so far (this item is a {:?})", spec.kind));
        }
        let hub = self.hub.upgrade().ok_or("the fleet is not running")?;
        hub.work_inbox_add(&self.fleet, &self.master, assign_body(spec))?;
        self.seen.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(work.clone(), String::new());
        Ok(())
    }

    fn halt(&self, work: &WorkId, _fence: Fence) {
        self.stop_job(work);
    }

    fn forget(&self, work: &WorkId, _fence: Fence) {
        self.stop_job(work);
        self.seen.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(work);
    }

    fn advice(&self, _work: &WorkId, _text: &str) {}

    fn poll(&self) -> Vec<ExecEvent> {
        let mut out = std::mem::take(&mut *self.finished.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        out.extend(self.poll_jobs());
        let Some(hub) = self.hub.upgrade() else { return out };
        let mut seen = self.seen.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        for (work, last) in seen.iter_mut() {
            let Some((state, detail, task)) = hub.work_inbox_view(&inbox_id(&work.0)) else { continue };
            let (pct, cost_cents, tokens) = hub.work_inbox_progress_of(&inbox_id(&work.0));
            let key = format!("{state}|{detail}|{pct}|{cost_cents}|{tokens}");
            if *last == key {
                continue;
            }
            *last = key;
            match state.as_str() {
                "running" => out.push(ExecEvent::Progress { work: work.clone(), text: if detail.is_empty() { format!("running as task {task}") } else { detail }, pct, cost_cents, tokens }),
                "handed_back" => {
                    let digest = format!("sha256:{}", sha256_hex(format!("handback:{}:{task}", work.0).as_bytes()));
                    out.push(ExecEvent::Done { work: work.clone(), result: ResultRef { digest: iyakki_work_model::Digest(digest), size: 0, summary: format!("handed back as task {task}") } });
                }
                s if s.starts_with("failed") => out.push(ExecEvent::Failed { work: work.clone(), words: if detail.is_empty() { "the task failed on that computer".into() } else { detail }, retryable: true }),
                "declined" => out.push(ExecEvent::Failed { work: work.clone(), words: "the person on that computer declined the task".into(), retryable: false }),
                _ => {}
            }
        }
        out
    }
}

#[cfg(test)]
#[path = "fleet_work_exec_tests.rs"]
mod tests;
