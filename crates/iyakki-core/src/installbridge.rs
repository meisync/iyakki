//! Install and startup bridge, step 1 (F-INST-35, F-INST-36): the job model, the queue and the dependency-tree resolver.
//! Pure logic: no network, no process spawning. The real work of a step is done by a [`StepRunner`] the caller supplies
//! (tests use a fake). Every change of state is returned as a [`JobEvent`] so a progress strip can follow later.
//! Plan: docs/development/INSTALL-BRIDGE-PLAN.md.

use std::fmt;

/// At most this many install (download) jobs run side by side.
pub const MAX_PARALLEL_DOWNLOADS: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobKind {
    Install,
    Start,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobState {
    Queued,
    Running,
    Done,
    Failed(String),
    Cancelled,
    Blocked(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallJob {
    pub id: String,
    pub title: String,
    pub kind: JobKind,
    pub steps: Vec<String>,
    pub state: JobState,
    pub percent: u8,
    pub needs: Vec<String>,
    pub step_index: usize,
    pub cancel_requested: bool,
}

impl InstallJob {
    pub fn new(id: &str, title: &str, kind: JobKind, steps: Vec<String>, needs: &[&str]) -> Self {
        InstallJob {
            id: id.into(),
            title: title.into(),
            kind,
            steps,
            state: JobState::Queued,
            percent: 0,
            needs: needs.iter().map(|s| s.to_string()).collect(),
            step_index: 0,
            cancel_requested: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepOutcome {
    Done,
    Failed(String),
}

pub trait StepRunner {
    fn run_step(&mut self, job: &InstallJob, step: usize) -> StepOutcome;
}

/// A closure is a runner too (tests and small callers need no type of their own).
impl<F: FnMut(&InstallJob, usize) -> StepOutcome> StepRunner for F {
    fn run_step(&mut self, job: &InstallJob, step: usize) -> StepOutcome {
        self(job, step)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventKind {
    Started,
    Step { done: usize, of: usize, percent: u8 },
    Finished,
    Failed(String),
    Blocked(String),
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobEvent {
    pub job: String,
    pub kind: EventKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BridgeError {
    Cycle(Vec<String>),
    MissingNeed { job: String, need: String },
    Duplicate(String),
    Unknown(String),
    AlreadyFinished(String),
}

impl fmt::Display for BridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BridgeError::Cycle(path) => write!(
                f,
                "These jobs wait for each other, so none of them can start: {}. Remove one of the needs to break the circle.",
                path.join(" -> ")
            ),
            BridgeError::MissingNeed { job, need } => {
                write!(f, "Job {job} needs {need}, but {need} is not in the queue. Add {need} first or remove the need.")
            }
            BridgeError::Duplicate(id) => write!(f, "A job named {id} is already in the queue."),
            BridgeError::Unknown(id) => write!(f, "There is no job named {id} in the queue."),
            BridgeError::AlreadyFinished(id) => write!(f, "Job {id} has already finished, so it cannot be cancelled."),
        }
    }
}

impl std::error::Error for BridgeError {}

fn ev(job: &str, kind: EventKind) -> JobEvent {
    JobEvent { job: job.to_string(), kind }
}

/// One queue of install and start jobs. A [`tick`](InstallQueue::tick) is one round: blocked jobs are marked, ready jobs
/// start (downloads limited to [`MAX_PARALLEL_DOWNLOADS`]), and every running job does one step.
#[derive(Debug, Default)]
pub struct InstallQueue {
    jobs: Vec<InstallJob>,
}

impl InstallQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, job: InstallJob) -> Result<(), BridgeError> {
        if self.get(&job.id).is_some() {
            return Err(BridgeError::Duplicate(job.id));
        }
        self.jobs.push(job);
        Ok(())
    }

    pub fn jobs(&self) -> &[InstallJob] {
        &self.jobs
    }

    pub fn get(&self, id: &str) -> Option<&InstallJob> {
        self.jobs.iter().find(|j| j.id == id)
    }

    fn index(&self, id: &str) -> Option<usize> {
        self.jobs.iter().position(|j| j.id == id)
    }

    /// Dependencies first. Refuses a missing need or a cycle in words, before anything runs.
    pub fn order(&self) -> Result<Vec<String>, BridgeError> {
        // 0 = not seen, 1 = on the current path, 2 = done
        let mut mark = vec![0u8; self.jobs.len()];
        let mut out = Vec::with_capacity(self.jobs.len());
        let mut path: Vec<usize> = Vec::new();
        for start in 0..self.jobs.len() {
            self.visit(start, &mut mark, &mut path, &mut out)?;
        }
        Ok(out)
    }

    fn visit(&self, i: usize, mark: &mut Vec<u8>, path: &mut Vec<usize>, out: &mut Vec<String>) -> Result<(), BridgeError> {
        match mark[i] {
            2 => return Ok(()),
            1 => {
                let from = path.iter().position(|&p| p == i).unwrap_or(0);
                let mut names: Vec<String> = path[from..].iter().map(|&p| self.jobs[p].id.clone()).collect();
                names.push(self.jobs[i].id.clone());
                return Err(BridgeError::Cycle(names));
            }
            _ => {}
        }
        mark[i] = 1;
        path.push(i);
        for need in &self.jobs[i].needs {
            match self.index(need) {
                Some(n) => self.visit(n, mark, path, out)?,
                None => return Err(BridgeError::MissingNeed { job: self.jobs[i].id.clone(), need: need.clone() }),
            }
        }
        path.pop();
        mark[i] = 2;
        out.push(self.jobs[i].id.clone());
        Ok(())
    }

    /// Cancel a job. A queued job is cancelled at once; a running job stops before its next step.
    pub fn cancel(&mut self, id: &str) -> Result<Vec<JobEvent>, BridgeError> {
        let i = self.index(id).ok_or_else(|| BridgeError::Unknown(id.to_string()))?;
        match self.jobs[i].state {
            JobState::Queued => {
                self.jobs[i].state = JobState::Cancelled;
                Ok(vec![ev(id, EventKind::Cancelled)])
            }
            JobState::Running => {
                self.jobs[i].cancel_requested = true;
                Ok(Vec::new())
            }
            _ => Err(BridgeError::AlreadyFinished(id.to_string())),
        }
    }

    fn running_downloads(&self) -> usize {
        self.jobs.iter().filter(|j| j.kind == JobKind::Install && j.state == JobState::Running).count()
    }

    /// One round; returns the events of that round in the order they happened.
    pub fn tick(&mut self, runner: &mut dyn StepRunner) -> Result<Vec<JobEvent>, BridgeError> {
        let order = self.order()?;
        let mut events = Vec::new();

        // 1. Queued jobs whose need failed, was cancelled or is itself blocked are stopped, in dependency order.
        for id in &order {
            let i = self.index(id).expect("ordered id exists");
            if self.jobs[i].state != JobState::Queued {
                continue;
            }
            let bad = self.jobs[i].needs.iter().find_map(|n| match self.get(n).map(|j| &j.state) {
                Some(JobState::Failed(_)) | Some(JobState::Blocked(_)) => Some(format!("blocked: needs {n} failed")),
                Some(JobState::Cancelled) => Some(format!("blocked: needs {n} cancelled")),
                _ => None,
            });
            if let Some(why) = bad {
                self.jobs[i].state = JobState::Blocked(why.clone());
                events.push(ev(id, EventKind::Blocked(why)));
            }
        }

        // 2. Start ready jobs, dependencies first, within the download limit.
        for id in &order {
            let i = self.index(id).expect("ordered id exists");
            if self.jobs[i].state != JobState::Queued {
                continue;
            }
            let ready = self.jobs[i].needs.iter().all(|n| self.get(n).map(|j| j.state == JobState::Done).unwrap_or(false));
            if !ready {
                continue;
            }
            if self.jobs[i].kind == JobKind::Install && self.running_downloads() >= MAX_PARALLEL_DOWNLOADS {
                continue;
            }
            self.jobs[i].state = JobState::Running;
            events.push(ev(id, EventKind::Started));
        }

        // 3. Every running job does one step (or stops, when cancelled).
        for id in &order {
            let i = self.index(id).expect("ordered id exists");
            if self.jobs[i].state != JobState::Running {
                continue;
            }
            if self.jobs[i].cancel_requested {
                self.jobs[i].state = JobState::Cancelled;
                events.push(ev(id, EventKind::Cancelled));
                continue;
            }
            let of = self.jobs[i].steps.len();
            if self.jobs[i].step_index >= of {
                self.jobs[i].percent = 100;
                self.jobs[i].state = JobState::Done;
                events.push(ev(id, EventKind::Finished));
                continue;
            }
            let step = self.jobs[i].step_index;
            match runner.run_step(&self.jobs[i], step) {
                StepOutcome::Done => {
                    let done = step + 1;
                    let percent = (done * 100 / of) as u8;
                    self.jobs[i].step_index = done;
                    self.jobs[i].percent = percent;
                    events.push(ev(id, EventKind::Step { done, of, percent }));
                    if done == of {
                        self.jobs[i].state = JobState::Done;
                        events.push(ev(id, EventKind::Finished));
                    }
                }
                StepOutcome::Failed(why) => {
                    self.jobs[i].state = JobState::Failed(why.clone());
                    events.push(ev(id, EventKind::Failed(why)));
                }
            }
        }
        Ok(events)
    }

    /// Run rounds until nothing changes any more. Refuses a cycle or a missing need before any step runs.
    pub fn run(&mut self, runner: &mut dyn StepRunner) -> Result<Vec<JobEvent>, BridgeError> {
        self.order()?;
        let mut all = Vec::new();
        loop {
            let round = self.tick(runner)?;
            if round.is_empty() {
                return Ok(all);
            }
            all.extend(round);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn job(id: &str, kind: JobKind, steps: usize, needs: &[&str]) -> InstallJob {
        InstallJob::new(id, &format!("Job {id}"), kind, (1..=steps).map(|n| format!("step {n}")).collect(), needs)
    }

    type Calls = std::cell::RefCell<Vec<(String, usize)>>;

    /// A runner that records every call in `calls`; a job listed in `fail` fails at its first step.
    fn recorder<'a>(calls: &'a Calls, fail: &'a HashMap<String, String>) -> impl FnMut(&InstallJob, usize) -> StepOutcome + 'a {
        move |job, step| {
            calls.borrow_mut().push((job.id.clone(), step));
            match fail.get(&job.id) {
                Some(why) => StepOutcome::Failed(why.clone()),
                None => StepOutcome::Done,
            }
        }
    }

    fn all_done(_: &InstallJob, _: usize) -> StepOutcome {
        StepOutcome::Done
    }

    fn finished_order(events: &[JobEvent]) -> Vec<String> {
        events.iter().filter(|e| e.kind == EventKind::Finished).map(|e| e.job.clone()).collect()
    }

    #[test]
    fn dependencies_run_before_their_dependents() {
        let mut q = InstallQueue::new();
        q.add(job("app", JobKind::Install, 2, &["lib"])).unwrap();
        q.add(job("lib", JobKind::Install, 1, &["base"])).unwrap();
        q.add(job("base", JobKind::Install, 1, &[])).unwrap();
        let order = q.order().unwrap();
        assert_eq!(order, vec!["base", "lib", "app"]);
        let events = q.run(&mut all_done).unwrap();
        assert_eq!(finished_order(&events), vec!["base", "lib", "app"]);
    }

    #[test]
    fn a_diamond_dependency_runs_the_shared_need_once_and_first() {
        let mut q = InstallQueue::new();
        q.add(job("top", JobKind::Start, 1, &["left", "right"])).unwrap();
        q.add(job("left", JobKind::Install, 1, &["root"])).unwrap();
        q.add(job("right", JobKind::Install, 1, &["root"])).unwrap();
        q.add(job("root", JobKind::Install, 1, &[])).unwrap();
        let (calls, no_fail) = (Calls::default(), HashMap::new());
        let mut fake = recorder(&calls, &no_fail);
        let events = q.run(&mut fake).unwrap();
        let done = finished_order(&events);
        assert_eq!(done.len(), 4);
        assert_eq!(done[0], "root");
        assert_eq!(done[3], "top");
        assert_eq!(calls.borrow().iter().filter(|(j, _)| j == "root").count(), 1);
    }

    #[test]
    fn a_cycle_is_refused_in_words_naming_it() {
        let mut q = InstallQueue::new();
        q.add(job("a", JobKind::Install, 1, &["b"])).unwrap();
        q.add(job("b", JobKind::Install, 1, &["c"])).unwrap();
        q.add(job("c", JobKind::Install, 1, &["a"])).unwrap();
        let err = q.order().unwrap_err();
        assert!(matches!(err, BridgeError::Cycle(_)));
        let words = err.to_string();
        assert!(words.contains("a -> b -> c -> a"), "{words}");
        let (calls, no_fail) = (Calls::default(), HashMap::new());
        let mut fake = recorder(&calls, &no_fail);
        assert!(q.run(&mut fake).is_err());
        assert!(calls.borrow().is_empty(), "nothing may run when the tree has a cycle");
    }

    #[test]
    fn a_missing_need_is_refused_in_words() {
        let mut q = InstallQueue::new();
        q.add(job("app", JobKind::Install, 1, &["ghost"])).unwrap();
        let err = q.order().unwrap_err();
        assert_eq!(err, BridgeError::MissingNeed { job: "app".into(), need: "ghost".into() });
        let words = err.to_string();
        assert!(words.contains("app") && words.contains("ghost") && words.contains("not in the queue"), "{words}");
        assert!(q.run(&mut all_done).is_err());
    }

    #[test]
    fn a_failed_dependency_stops_its_dependents_but_not_unrelated_jobs() {
        let mut q = InstallQueue::new();
        q.add(job("lib", JobKind::Install, 2, &[])).unwrap();
        q.add(job("app", JobKind::Install, 1, &["lib"])).unwrap();
        q.add(job("tool", JobKind::Install, 1, &["app"])).unwrap();
        q.add(job("other", JobKind::Install, 1, &[])).unwrap();
        let calls = Calls::default();
        let fail = HashMap::from([("lib".to_string(), "download refused".to_string())]);
        let mut fake = recorder(&calls, &fail);
        let events = q.run(&mut fake).unwrap();
        assert_eq!(q.get("lib").unwrap().state, JobState::Failed("download refused".into()));
        assert_eq!(q.get("app").unwrap().state, JobState::Blocked("blocked: needs lib failed".into()));
        assert_eq!(q.get("tool").unwrap().state, JobState::Blocked("blocked: needs app failed".into()));
        assert_eq!(q.get("other").unwrap().state, JobState::Done);
        assert!(!calls.borrow().iter().any(|(j, _)| j == "app" || j == "tool"), "dependents must not run");
        assert!(events.iter().any(|e| e.job == "app" && e.kind == EventKind::Blocked("blocked: needs lib failed".into())));
    }

    #[test]
    fn cancel_stops_a_queued_job_and_blocks_its_dependents() {
        let mut q = InstallQueue::new();
        q.add(job("lib", JobKind::Install, 1, &[])).unwrap();
        q.add(job("app", JobKind::Install, 1, &["lib"])).unwrap();
        let ev = q.cancel("lib").unwrap();
        assert_eq!(ev, vec![JobEvent { job: "lib".into(), kind: EventKind::Cancelled }]);
        let (calls, no_fail) = (Calls::default(), HashMap::new());
        let mut fake = recorder(&calls, &no_fail);
        q.run(&mut fake).unwrap();
        assert_eq!(q.get("lib").unwrap().state, JobState::Cancelled);
        assert_eq!(q.get("app").unwrap().state, JobState::Blocked("blocked: needs lib cancelled".into()));
        assert!(calls.borrow().is_empty());
        // a finished job cannot be cancelled, and an unknown one is named
        let mut q2 = InstallQueue::new();
        q2.add(job("x", JobKind::Install, 1, &[])).unwrap();
        q2.run(&mut all_done).unwrap();
        assert!(q2.cancel("x").unwrap_err().to_string().contains("already finished"));
        assert!(q2.cancel("nope").unwrap_err().to_string().contains("nope"));
    }

    #[test]
    fn cancel_of_a_running_job_stops_after_the_current_step() {
        let mut q = InstallQueue::new();
        q.add(job("big", JobKind::Install, 3, &[])).unwrap();
        let (calls, no_fail) = (Calls::default(), HashMap::new());
        let mut fake = recorder(&calls, &no_fail);
        q.tick(&mut fake).unwrap();
        assert_eq!(q.get("big").unwrap().state, JobState::Running);
        q.cancel("big").unwrap();
        q.run(&mut fake).unwrap();
        assert_eq!(q.get("big").unwrap().state, JobState::Cancelled);
        assert_eq!(calls.borrow().len(), 1);
    }

    #[test]
    fn at_most_two_downloads_run_at_once() {
        let mut q = InstallQueue::new();
        for n in 0..5 {
            q.add(job(&format!("d{n}"), JobKind::Install, 2, &[])).unwrap();
        }
        q.add(job("svc", JobKind::Start, 2, &[])).unwrap();
        let events = q.run(&mut all_done).unwrap();
        let mut running = 0i32;
        let mut peak = 0i32;
        for e in &events {
            let is_dl = e.job.starts_with('d');
            match e.kind {
                EventKind::Started if is_dl => {
                    running += 1;
                    peak = peak.max(running);
                }
                EventKind::Finished | EventKind::Failed(_) | EventKind::Cancelled if is_dl => running -= 1,
                _ => {}
            }
        }
        assert_eq!(peak, 2, "two downloads side by side, never three");
        assert_eq!(finished_order(&events).len(), 6);
        assert!(q.jobs().iter().all(|j| j.state == JobState::Done));
    }

    #[test]
    fn events_come_in_the_order_things_happened() {
        let mut q = InstallQueue::new();
        q.add(job("b", JobKind::Install, 2, &["a"])).unwrap();
        q.add(job("a", JobKind::Install, 1, &[])).unwrap();
        let events = q.run(&mut all_done).unwrap();
        let seq: Vec<(String, EventKind)> = events.into_iter().map(|e| (e.job, e.kind)).collect();
        let want = vec![
            ("a".to_string(), EventKind::Started),
            ("a".to_string(), EventKind::Step { done: 1, of: 1, percent: 100 }),
            ("a".to_string(), EventKind::Finished),
            ("b".to_string(), EventKind::Started),
            ("b".to_string(), EventKind::Step { done: 1, of: 2, percent: 50 }),
            ("b".to_string(), EventKind::Step { done: 2, of: 2, percent: 100 }),
            ("b".to_string(), EventKind::Finished),
        ];
        assert_eq!(seq, want);
        assert_eq!(q.get("b").unwrap().percent, 100);
    }

    #[test]
    fn a_duplicate_id_is_refused() {
        let mut q = InstallQueue::new();
        q.add(job("a", JobKind::Install, 1, &[])).unwrap();
        assert!(q.add(job("a", JobKind::Install, 1, &[])).unwrap_err().to_string().contains("already"));
    }
}
