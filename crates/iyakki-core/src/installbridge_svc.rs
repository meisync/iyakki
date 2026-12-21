//! Install and startup bridge, step 2a (F-INST-35): the core-owned service around [`InstallQueue`](crate::installbridge::InstallQueue).
//! A cheap-to-clone, thread-safe handle: add a job (with its needs), list the jobs and the tree, cancel, and take the events since a
//! cursor. Every job and every step change leaves an audit line naming who asked. No real installer is connected to it yet: the
//! caller drives the rounds with a [`StepRunner`](crate::installbridge::StepRunner) (tests use a fake).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::installbridge::{BridgeError, EventKind, InstallJob, InstallQueue, JobEvent, JobKind, JobState, StepRunner};

/// `(user, event, detail)`: the core's audit line. [`audit_to_log`] adapts the core's `AuditLog`.
pub type AuditSink = Arc<dyn Fn(&str, &str, &str) + Send + Sync>;

/// At most this many events are kept for readers that come back later; older ones are dropped and the cursor says so.
pub const MAX_EVENTS_KEPT: usize = 1000;

/// The core connects its bridge to the assistant's chat tools (`install_status`, `install_tree`, `install_start`, `install_cancel`) once, at start.
/// No real installer is attached: a started job waits in the queue until a runner drives it.
#[cfg(feature = "headless")]
pub fn connect_chat_tools(audit: AuditSink) -> InstallBridge {
    let bridge = InstallBridge::new(audit);
    iyakki_agent::installbridgetools::connect(Arc::new(AgentBackend(bridge.clone())));
    bridge
}

#[cfg(feature = "headless")]
struct AgentBackend(InstallBridge);

#[cfg(feature = "headless")]
impl iyakki_agent::installbridgetools::Backend for AgentBackend {
    fn status(&self) -> String {
        self.0.status_text()
    }
    fn tree(&self) -> String {
        self.0.tree_text()
    }
    fn start(&self, who: &str, r: &iyakki_agent::installbridgetools::StartRequest) -> Result<String, String> {
        let needs: Vec<&str> = r.needs.iter().map(String::as_str).collect();
        let kind = if r.start { JobKind::Start } else { JobKind::Install };
        self.0.add_job(who, &r.id, &r.title, kind, r.steps.clone(), &needs).map_err(|e| e.to_string())?;
        Ok(format!("Queued {} ({} step{}). No installer is connected to the bridge yet, so it waits in the queue.", r.id, r.steps.len(), if r.steps.len() == 1 { "" } else { "s" }))
    }
    fn cancel(&self, who: &str, id: &str) -> Result<String, String> {
        self.0.cancel(who, id).map_err(|e| e.to_string())?;
        Ok(format!("Cancelled {id}; the jobs that need it are stopped when the queue next runs."))
    }
}

pub fn audit_to_log(log: Arc<iyakki_accounts::AuditLog>) -> AuditSink {
    Arc::new(move |user, event, detail| log.record(user, event, detail))
}

struct State {
    queue: InstallQueue,
    asked_by: HashMap<String, String>,
    events: Vec<JobEvent>,
    /// Number of events dropped from the front of `events`; the cursor of `events[0]`.
    base: u64,
}

#[derive(Clone)]
pub struct InstallBridge {
    state: Arc<Mutex<State>>,
    audit: AuditSink,
}

impl InstallBridge {
    pub fn new(audit: AuditSink) -> InstallBridge {
        InstallBridge { state: Arc::new(Mutex::new(State { queue: InstallQueue::new(), asked_by: HashMap::new(), events: Vec::new(), base: 0 })), audit }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Add a job for `who`. A need that is not in the queue (or the job itself) is refused in words, nothing is added.
    pub fn add_job(&self, who: &str, id: &str, title: &str, kind: JobKind, steps: Vec<String>, needs: &[&str]) -> Result<(), BridgeError> {
        let mut st = self.lock();
        if st.queue.get(id).is_some() {
            return Err(BridgeError::Duplicate(id.to_string()));
        }
        if needs.contains(&id) {
            return Err(BridgeError::Cycle(vec![id.to_string(), id.to_string()]));
        }
        if let Some(n) = needs.iter().find(|n| st.queue.get(n).is_none()) {
            return Err(BridgeError::MissingNeed { job: id.to_string(), need: n.to_string() });
        }
        st.queue.add(InstallJob::new(id, title, kind, steps, needs))?;
        st.asked_by.insert(id.to_string(), who.to_string());
        let kind_word = if kind == JobKind::Install { "install" } else { "start" };
        let needs_part = if needs.is_empty() { String::new() } else { format!(" needs {}", needs.join(",")) };
        (self.audit)(who, "install.job.add", &format!("{id} {title} {kind_word}{needs_part}"));
        Ok(())
    }

    pub fn jobs(&self) -> Vec<InstallJob> {
        self.lock().queue.jobs().to_vec()
    }

    /// The tree as text: every job nobody else needs is a root; what it needs is indented below it.
    pub fn tree_text(&self) -> String {
        let st = self.lock();
        let jobs = st.queue.jobs();
        if jobs.is_empty() {
            return "No install or start jobs.".into();
        }
        fn word(j: &InstallJob) -> String {
            match &j.state {
                JobState::Queued => "queued".into(),
                JobState::Running => format!("running {}%", j.percent),
                JobState::Done => "done".into(),
                JobState::Failed(w) => format!("failed: {w}"),
                JobState::Cancelled => "cancelled".into(),
                JobState::Blocked(w) => w.clone(),
            }
        }
        fn walk(q: &InstallQueue, id: &str, depth: usize, out: &mut Vec<String>) {
            if let Some(j) = q.get(id) {
                out.push(format!("{}{} ({}) {}", "  ".repeat(depth), j.id, j.title, word(j)));
                for n in &j.needs {
                    walk(q, n, depth + 1, out);
                }
            }
        }
        let mut lines = Vec::new();
        for j in jobs.iter().filter(|j| !jobs.iter().any(|o| o.needs.contains(&j.id))) {
            walk(&st.queue, &j.id, 0, &mut lines);
        }
        lines.join("\n")
    }

    pub fn cancel(&self, who: &str, id: &str) -> Result<(), BridgeError> {
        let mut st = self.lock();
        let events = st.queue.cancel(id)?;
        (self.audit)(who, "install.job.cancel", id);
        self.record(&mut st, events);
        Ok(())
    }

    /// The events with a cursor at or after `cursor`, and the cursor to ask with next time.
    pub fn events_since(&self, cursor: u64) -> (Vec<JobEvent>, u64) {
        let st = self.lock();
        let next = st.base + st.events.len() as u64;
        let from = cursor.saturating_sub(st.base).min(st.events.len() as u64) as usize;
        (st.events[from..].to_vec(), next)
    }

    /// One round of the queue with the caller's runner (the lock is held for the round, so a step must be short).
    /// Returns how many events the round made; 0 means nothing is left to do.
    pub fn tick(&self, runner: &mut dyn StepRunner) -> Result<usize, BridgeError> {
        let mut st = self.lock();
        let events = st.queue.tick(runner)?;
        let n = events.len();
        self.record(&mut st, events);
        Ok(n)
    }

    /// One line per job (`id (title): state`, with step n of m and percent while it runs) and a count; what `install_status` says.
    pub fn status_text(&self) -> String {
        let jobs = self.jobs();
        if jobs.is_empty() {
            return "No install or start jobs.".into();
        }
        let mut out = vec![format!("{} job{}", jobs.len(), if jobs.len() == 1 { "" } else { "s" })];
        for j in &jobs {
            let state = match &j.state {
                JobState::Queued => "queued".to_string(),
                JobState::Running => format!("running, step {} of {}, {}%", j.step_index, j.steps.len(), j.percent),
                JobState::Done => "done".into(),
                JobState::Failed(w) => format!("failed: {w}"),
                JobState::Cancelled => "cancelled".into(),
                JobState::Blocked(w) => w.clone(),
            };
            out.push(format!("{} ({}): {state}", j.id, j.title));
        }
        out.join("\n")
    }

    fn record(&self, st: &mut State, events: Vec<JobEvent>) {
        for e in events {
            let who = st.asked_by.get(&e.job).cloned().unwrap_or_else(|| "system".into());
            let (action, detail) = match &e.kind {
                EventKind::Started => ("install.job.started", e.job.clone()),
                EventKind::Step { done, of, percent } => ("install.job.step", format!("{} {done} of {of} {percent}%", e.job)),
                EventKind::Finished => ("install.job.finished", e.job.clone()),
                EventKind::Failed(why) => ("install.job.failed", format!("{} {why}", e.job)),
                EventKind::Blocked(why) => ("install.job.blocked", format!("{} {why}", e.job)),
                EventKind::Cancelled => ("install.job.cancelled", e.job.clone()),
            };
            (self.audit)(&who, action, &detail);
            st.events.push(e);
        }
        if st.events.len() > MAX_EVENTS_KEPT {
            let drop = st.events.len() - MAX_EVENTS_KEPT;
            st.events.drain(..drop);
            st.base += drop as u64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::installbridge::StepOutcome;

    type Lines = Arc<Mutex<Vec<String>>>;

    fn bridge() -> (InstallBridge, Lines) {
        let lines: Lines = Default::default();
        let l2 = lines.clone();
        (InstallBridge::new(Arc::new(move |u, e, d| l2.lock().unwrap().push(format!("{u}|{e}|{d}")))), lines)
    }

    fn steps(n: usize) -> Vec<String> {
        (1..=n).map(|i| format!("step {i}")).collect()
    }

    struct Ok1;
    impl StepRunner for Ok1 {
        fn run_step(&mut self, _: &InstallJob, _: usize) -> StepOutcome {
            StepOutcome::Done
        }
    }
    struct FailLib;
    impl StepRunner for FailLib {
        fn run_step(&mut self, j: &InstallJob, _: usize) -> StepOutcome {
            if j.id == "lib" { StepOutcome::Failed("download refused".into()) } else { StepOutcome::Done }
        }
    }

    fn run_all(b: &InstallBridge, r: &mut dyn StepRunner) {
        while b.tick(r).unwrap() > 0 {}
    }

    #[test]
    fn a_job_is_added_with_its_needs_and_listed() {
        let (b, _) = bridge();
        b.add_job("alice", "lib", "Library", JobKind::Install, steps(2), &[]).unwrap();
        b.add_job("alice", "app", "App", JobKind::Install, steps(1), &["lib"]).unwrap();
        let jobs = b.jobs();
        assert_eq!(jobs.iter().map(|j| j.id.as_str()).collect::<Vec<_>>(), vec!["lib", "app"]);
        assert_eq!(jobs[1].needs, vec!["lib".to_string()]);
        assert_eq!(jobs[0].state, JobState::Queued);
    }

    #[test]
    fn a_missing_need_a_self_need_and_a_duplicate_are_refused_and_add_nothing() {
        let (b, lines) = bridge();
        let e = b.add_job("alice", "app", "App", JobKind::Install, steps(1), &["ghost"]).unwrap_err();
        assert!(e.to_string().contains("ghost") && e.to_string().contains("not in the queue"), "{e}");
        let e = b.add_job("alice", "me", "Me", JobKind::Install, steps(1), &["me"]).unwrap_err();
        assert!(matches!(e, BridgeError::Cycle(_)), "{e}");
        assert!(b.jobs().is_empty());
        b.add_job("alice", "x", "X", JobKind::Install, steps(1), &[]).unwrap();
        assert!(b.add_job("bob", "x", "X", JobKind::Install, steps(1), &[]).unwrap_err().to_string().contains("already"));
        assert_eq!(b.jobs().len(), 1);
        assert_eq!(lines.lock().unwrap().iter().filter(|l| l.contains("install.job.add")).count(), 1, "a refused job leaves no add line");
    }

    #[test]
    fn the_tree_shows_roots_with_their_needs_indented() {
        let (b, _) = bridge();
        b.add_job("a", "base", "Base", JobKind::Install, steps(1), &[]).unwrap();
        b.add_job("a", "lib", "Library", JobKind::Install, steps(1), &["base"]).unwrap();
        b.add_job("a", "app", "App", JobKind::Install, steps(1), &["lib"]).unwrap();
        b.add_job("a", "solo", "Solo", JobKind::Start, steps(1), &[]).unwrap();
        let t = b.tree_text();
        let want = "app (App) queued\n  lib (Library) queued\n    base (Base) queued\nsolo (Solo) queued";
        assert_eq!(t, want);
        assert_eq!(InstallBridge::new(Arc::new(|_, _, _| {})).tree_text(), "No install or start jobs.");
    }

    #[test]
    fn rounds_run_in_dependency_order_and_events_come_by_cursor() {
        let (b, _) = bridge();
        b.add_job("a", "app", "App", JobKind::Install, steps(1), &["lib"]).unwrap_err();
        b.add_job("a", "lib", "Library", JobKind::Install, steps(1), &[]).unwrap();
        b.add_job("a", "app", "App", JobKind::Install, steps(2), &["lib"]).unwrap();
        run_all(&b, &mut Ok1);
        assert!(b.jobs().iter().all(|j| j.state == JobState::Done));
        let (first, cur) = b.events_since(0);
        assert!(first.len() >= 6);
        assert_eq!(first[0], JobEvent { job: "lib".into(), kind: EventKind::Started });
        assert_eq!(b.events_since(cur), (vec![], cur), "nothing new after the cursor");
        let (tail, _) = b.events_since(cur - 1);
        assert_eq!(tail.len(), 1);
        assert_eq!(tail[0].kind, EventKind::Finished);
    }

    #[test]
    fn the_event_log_is_bounded_and_a_stale_cursor_gets_what_is_left() {
        let (b, _) = bridge();
        for n in 0..(MAX_EVENTS_KEPT / 2 + 50) {
            b.add_job("a", &format!("j{n}"), "J", JobKind::Start, steps(1), &[]).unwrap();
        }
        run_all(&b, &mut Ok1);
        let (all, cur) = b.events_since(0);
        assert_eq!(all.len(), MAX_EVENTS_KEPT);
        assert!(cur > MAX_EVENTS_KEPT as u64, "the cursor counts the dropped events too");
    }

    #[test]
    fn a_failed_need_blocks_its_dependent_and_both_are_audited_with_who_asked() {
        let (b, lines) = bridge();
        b.add_job("alice", "lib", "Library", JobKind::Install, steps(2), &[]).unwrap();
        b.add_job("bob", "app", "App", JobKind::Install, steps(1), &["lib"]).unwrap();
        run_all(&b, &mut FailLib);
        let l = lines.lock().unwrap().clone();
        assert!(l.contains(&"alice|install.job.add|lib Library install".to_string()), "{l:?}");
        assert!(l.contains(&"bob|install.job.add|app App install needs lib".to_string()), "{l:?}");
        assert!(l.contains(&"alice|install.job.failed|lib download refused".to_string()), "{l:?}");
        assert!(l.iter().any(|x| x.starts_with("bob|install.job.blocked|app blocked: needs lib failed")), "{l:?}");
        assert!(l.iter().any(|x| x.starts_with("alice|install.job.started|lib")), "{l:?}");
    }

    #[test]
    fn step_changes_are_audited_and_cancel_is_audited_with_who_cancelled() {
        let (b, lines) = bridge();
        b.add_job("alice", "big", "Big", JobKind::Install, steps(2), &[]).unwrap();
        b.add_job("alice", "wait", "Wait", JobKind::Install, steps(1), &["big"]).unwrap();
        b.tick(&mut Ok1).unwrap();
        assert!(lines.lock().unwrap().iter().any(|x| x == "alice|install.job.step|big 1 of 2 50%"), "{:?}", lines.lock().unwrap());
        b.cancel("carol", "wait").unwrap();
        assert!(lines.lock().unwrap().iter().any(|x| x == "carol|install.job.cancel|wait"), "{:?}", lines.lock().unwrap());
        assert!(b.cancel("carol", "ghost").unwrap_err().to_string().contains("ghost"));
        run_all(&b, &mut Ok1);
        assert_eq!(b.jobs()[1].state, JobState::Cancelled);
        assert!(lines.lock().unwrap().iter().any(|x| x == "alice|install.job.cancelled|wait"), "the cancelled line names the job's owner");
    }

    #[test]
    fn the_status_text_counts_the_jobs_and_names_step_and_percent() {
        let (b, _) = bridge();
        assert_eq!(b.status_text(), "No install or start jobs.");
        b.add_job("a", "big", "Big", JobKind::Install, steps(2), &[]).unwrap();
        b.add_job("a", "next", "Next", JobKind::Start, steps(1), &["big"]).unwrap();
        b.tick(&mut Ok1).unwrap();
        assert_eq!(b.status_text(), "2 jobs\nbig (Big): running, step 1 of 2, 50%\nnext (Next): queued");
        run_all(&b, &mut FailLib);
        assert_eq!(b.status_text(), "2 jobs\nbig (Big): done\nnext (Next): done");
    }

    #[cfg(feature = "headless")]
    #[test]
    fn the_chat_tools_reach_the_bridge_once_the_core_connects_it() {
        use iyakki_agent::installbridgetools::{Backend, SlotBackend, StartRequest};
        let lines: Lines = Default::default();
        let l2 = lines.clone();
        let bridge = connect_chat_tools(Arc::new(move |u, e, d| l2.lock().unwrap().push(format!("{u}|{e}|{d}"))));
        let req = |id: &str, needs: &[&str]| StartRequest { id: id.into(), title: id.to_uppercase(), start: false, steps: vec!["a".into(), "b".into()], needs: needs.iter().map(|s| s.to_string()).collect() };
        let slot = SlotBackend;
        assert!(slot.start("alice", &req("app", &["lib"])).unwrap_err().contains("lib"), "a missing need is said in words");
        assert!(slot.start("alice", &req("lib", &[])).unwrap().contains("lib"));
        slot.start("alice", &req("app", &["lib"])).unwrap();
        assert_eq!(bridge.jobs().len(), 2, "the tool and the core's handle see one queue");
        assert!(slot.tree().starts_with("app (APP) queued\n  lib (LIB) queued"));
        assert!(slot.status().starts_with("2 jobs"));
        assert!(slot.cancel("bob", "app").unwrap().contains("app"));
        assert!(slot.cancel("bob", "ghost").unwrap_err().contains("ghost"));
        assert!(lines.lock().unwrap().iter().any(|l| l == "bob|install.job.cancel|app"));
    }

    #[test]
    fn the_handle_is_shared_between_threads() {
        let (b, _) = bridge();
        let hs: Vec<_> = (0..4)
            .map(|n| {
                let b = b.clone();
                std::thread::spawn(move || b.add_job("t", &format!("t{n}"), "T", JobKind::Start, vec!["s".into()], &[]).unwrap())
            })
            .collect();
        for h in hs {
            h.join().unwrap();
        }
        assert_eq!(b.jobs().len(), 4);
    }
}
