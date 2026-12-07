//! Workspace runs in the background (F-IDE-94), written first (docs/development/TDD-RULE.md) against the API that existed before the core owned the
//! task managers, so each test FAILS on the code before: a UI reconnect over the same folder (KI-4060), closing the AI IDE, the verdict of a card
//! (KI-4061), and two workspaces whose items are stopped through their own managers.
//!
//! Real `git` in temporary folders, a fake runner (no model), the real ledger files. No sleeps: a fake run blocks on a condition, a test waits
//! with `iyakki_testkit::wait_until`.

// the boundary scan reads a file's code up to its first #[cfg(test)]: this whole file is test code (it runs real `git` in temp folders)
#[cfg(test)]
/// What these tests and `work_hub_tests.rs` share.
pub(crate) mod kit {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::channel;
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::Duration;

    use crate::agent::{RunEvent, RunHandle};
    use crate::services::Services;
    use crate::tasks::{NewTask, RunSpec, Runner, Status};
    use iyakki_agent_api::TaskMgr;

    pub const BUDGET: Duration = Duration::from_secs(60);

    struct Dead;
    impl iyakki_proxy::Upstream for Dead {
        fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
            Err("offline".into())
        }
    }

    /// The services of a core over a fresh data folder.
    pub fn svc(tag: &str) -> Arc<Services> {
        let d = crate::testdir::outside_project("iyakki-bg-svc", tag);
        Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap()
    }

    fn g(dir: &Path, args: &[&str]) {
        let o = std::process::Command::new("git").current_dir(dir).args(["-c", "user.name=T", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
        assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    }

    /// A workspace: a git repository with one file and a board, in a folder of its own.
    pub fn repo(tag: &str) -> PathBuf {
        let d = crate::testdir::outside_project("iyakki-bg-ws", tag);
        g(&d, &["init", "-q", "-b", "main"]);
        std::fs::write(d.join("a.txt"), "one\n").unwrap();
        std::fs::write(d.join("FEATURES.md"), "# Feature board\n\n| ID | Feature | Status | Tests | Started | Finished | Notes |\n|---|---|---|---|---|---|---|\n").unwrap();
        std::fs::write(d.join(".gitignore"), "target\n.iyakki/\n").unwrap();
        g(&d, &["add", "-A"]);
        g(&d, &["commit", "-q", "-m", "init"]);
        std::fs::canonicalize(&d).unwrap()
    }

    /// Fake runs that work until the test lets them end. Each run takes ONE permit; a cancelled or paused run stops at once.
    #[derive(Default)]
    pub struct Runs {
        permits: Mutex<usize>,
        cv: Condvar,
        /// The titles of the tasks, in the order their runs started.
        pub started: Mutex<Vec<String>>,
    }

    impl Runs {
        pub fn new() -> Arc<Runs> {
            Arc::new(Runs::default())
        }

        /// Let `n` runs end.
        pub fn release(&self, n: usize) {
            *self.permits.lock().unwrap() += n;
            self.cv.notify_all();
        }

        pub fn count(&self) -> usize {
            self.started.lock().unwrap().len()
        }

        pub fn order(&self) -> Vec<String> {
            self.started.lock().unwrap().clone()
        }

        /// true: a permit was taken (end well); false: the run was cancelled.
        fn hold(&self, cancel: &AtomicBool) -> bool {
            let mut p = self.permits.lock().unwrap();
            loop {
                if cancel.load(Ordering::SeqCst) {
                    return false;
                }
                if *p > 0 {
                    *p -= 1;
                    return true;
                }
                p = self.cv.wait_timeout(p, Duration::from_millis(10)).unwrap().0;
            }
        }

        /// The body of a fake run: note the start, work until let go (it ends well) or cancelled (it says stopped).
        pub fn work(&self, title: &str, cancel: &AtomicBool, etx: &std::sync::mpsc::Sender<RunEvent>) {
            self.started.lock().unwrap().push(title.to_string());
            if self.hold(cancel) {
                let _ = etx.send(RunEvent::Final { text: "ok".into() });
            } else {
                let _ = etx.send(RunEvent::Stopped { reason: "stopped".into() });
            }
        }

        pub fn runner(self: &Arc<Self>) -> Runner {
            let me = self.clone();
            Arc::new(move |spec: RunSpec| {
                let (etx, erx) = channel();
                let (dtx, _drx) = channel();
                let h = RunHandle::from_parts(erx, dtx);
                let cancel = h.cancel_flag();
                let me = me.clone();
                std::thread::spawn(move || me.work(&spec.task.title, &cancel, &etx));
                h
            })
        }
    }

    pub fn nt(title: &str) -> NewTask {
        NewTask { title: title.into(), goal: format!("do {title}"), ..Default::default() }
    }

    pub fn status(m: &dyn TaskMgr, id: &str) -> Status {
        m.get(id).map(|t| t.status).unwrap_or(Status::Discarded)
    }

    /// Wait until the task is in `want`; the panic names what it is instead.
    pub fn wait_status(m: &dyn TaskMgr, id: &str, want: Status) {
        iyakki_testkit::wait_for_state(BUDGET, || {
            let s = status(m, id);
            if s == want {
                Ok(())
            } else {
                Err(format!("task {id} is {} (wanted {}): {}", s.label(), want.label(), m.get(id).map(|t| t.last).unwrap_or_default()))
            }
        });
    }

    /// The task's record as it is on disk.
    pub fn on_disk(root: &Path, id: &str) -> crate::tasks::Task {
        serde_json::from_str(&std::fs::read_to_string(root.join(".iyakki/tasks").join(id).join("task.json")).unwrap()).unwrap()
    }
}

use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};

use crate::agent::{RunEvent, RunHandle, Verdict};
use crate::tasks::{Hooks, Manager, RunSpec, Runner, Status};
use crate::work_ledger::{system_clock, WorkLedger};
use iyakki_work_model::{EventKind, ItemState, Reason};
use kit::*;

// KI-4060: a UI reconnect opened a second task manager over the same workspace folder while the first one's worker still ran, and marked the first
// one's tasks interrupted.
#[test]
fn a_ui_reconnect_over_the_same_folder_attaches_to_the_running_manager_and_interrupts_nothing() {
    let (svc, root, runs) = (svc("reconnect"), repo("reconnect"), Runs::new());
    let facet = svc.tasks_facet();
    let first = facet.open_for("bg-ann", &root, &root.join("FEATURES.md")).unwrap();
    first.set_runner(runs.runner());
    first.set_memory_source(Some(Arc::new(|| Some(64u64 << 30))));
    let id = first.spawn(nt("long job")).unwrap();
    wait_status(&*first, &id, Status::Running);
    // the UI program reconnects: a second open over the same folder while the first connection's task still runs
    let second = facet.open_for("bg-ann", &root, &root.join("FEATURES.md")).unwrap();
    assert_eq!(status(&*second, &id), Status::Running, "the second handle is on the running manager: the task is not interrupted");
    assert_eq!(on_disk(&root, &id).status, Status::Running, "nothing was written over the running task's record");
    assert_eq!(status(&*first, &id), Status::Running);
    // the first connection goes away; the run is the same one and ends once
    drop(first);
    runs.release(1);
    wait_status(&*second, &id, Status::Done);
    assert_eq!(runs.count(), 1, "one run of the task, not a second one from a second manager");
}

#[test]
fn closing_the_ide_detaches_and_the_runs_go_on_and_queued_tasks_still_start() {
    let (svc, root, runs) = (svc("close"), repo("close"), Runs::new());
    let facet = svc.tasks_facet();
    let ide = facet.open_for("bg-ann", &root, &root.join("FEATURES.md")).unwrap();
    ide.set_runner(runs.runner());
    ide.set_memory_source(Some(Arc::new(|| Some(64u64 << 30))));
    ide.set_concurrency(1);
    let one = ide.spawn(nt("first")).unwrap();
    let two = ide.spawn(nt("second")).unwrap();
    wait_status(&*ide, &one, Status::Running);
    assert_eq!(status(&*ide, &two), Status::Queued);
    // the person closes the AI IDE: what the IDE calls when its window goes away, then the handle is dropped
    ide.shutdown();
    drop(ide);
    assert_eq!(on_disk(&root, &one).status, Status::Running, "closing the IDE does not stop the run");
    // with nobody attached the first run ends and the queued task starts and ends: the core owns the manager
    runs.release(2);
    let again = facet.open_for("bg-ann", &root, &root.join("FEATURES.md")).unwrap();
    wait_status(&*again, &one, Status::Done);
    wait_status(&*again, &two, Status::Done);
    assert_eq!(runs.order(), vec!["first".to_string(), "second".to_string()]);
}

/// A run that raises one card (`c1`), waits for the answer, reports the decision and then works until it is let go.
fn asking_runner(runs: Arc<Runs>) -> Runner {
    Arc::new(move |spec: RunSpec| {
        let (etx, erx) = channel();
        let (dtx, drx) = channel::<(String, Verdict)>();
        let h = RunHandle::from_parts(erx, dtx);
        let cancel = h.cancel_flag();
        let runs = runs.clone();
        std::thread::spawn(move || {
            let _ = etx.send(RunEvent::Approval { id: "c1".into(), name: "write_file".into(), summary: format!("write for {}", spec.task.title), detail: String::new() });
            let Ok((cid, v)) = drx.recv() else { return };
            let _ = etx.send(RunEvent::Decision { id: cid, name: "write_file".into(), approved: v != Verdict::Deny, by: "user".into() });
            // the agent goes on after the answer, yes or no (a refused call is the tool's result)
            runs.work(&spec.task.title, &cancel, &etx);
        });
        h
    })
}

fn trail(w: &WorkLedger, work: &str) -> Vec<(ItemState, Reason)> {
    w.watch(0, 500).events.into_iter().filter(|e| e.work.as_str() == work).filter_map(|e| match e.what { EventKind::State { state, reason, .. } => Some((state, reason)), _ => None }).collect()
}

// KI-4061: the ledger mirrored a card answered in the manager as "answered yes" because it could not see the verdict.
#[test]
fn the_verdict_of_a_card_reaches_the_ledger_a_no_is_a_no_and_a_yes_is_a_yes() {
    let (root, runs) = (repo("verdict"), Runs::new());
    let ledger = WorkLedger::open(&crate::testdir::outside_project("iyakki-bg-led", "verdict"), system_clock()).unwrap();
    let m = Manager::open(&root, &root.join("FEATURES.md"));
    let audit = Arc::new(Mutex::new(Vec::<String>::new()));
    let a2 = audit.clone();
    m.set_hooks(Hooks { audit: Some(Arc::new(move |k, d| a2.lock().unwrap().push(format!("{k} {d}")))), ..Hooks::default() });
    m.set_memory_source(Some(Arc::new(|| Some(64u64 << 30))));
    m.set_runner(asking_runner(runs.clone()));
    m.set_work(ledger.clone(), "ws");
    let (no, yes) = (m.spawn(nt("refused")).unwrap(), m.spawn(nt("allowed")).unwrap());
    let (wno, wyes) = (format!("task-{no}"), format!("task-{yes}"));
    iyakki_testkit::wait_until(BUDGET, || m.approvals().len() == 2);
    m.list();
    assert_eq!(ledger.status(&wno).unwrap().state, ItemState::NeedsApproval);
    assert_eq!(ledger.status(&wyes).unwrap().state, ItemState::NeedsApproval);

    m.answer(&no, "c1", Verdict::Deny).unwrap();
    m.answer(&yes, "c1", Verdict::Approve).unwrap();
    // the verdicts are in the ledger as they were given, at once (not guessed later from the card having gone)
    let lines = audit.lock().unwrap().clone();
    assert!(lines.contains(&format!("work.approval {wno} c1 no by the person")), "{lines:?}");
    assert!(lines.contains(&format!("work.approval {wyes} c1 yes by the person")), "{lines:?}");
    let t_no = trail(&ledger, &wno);
    assert!(t_no.contains(&(ItemState::Failed, Reason::Denied)), "the no is recorded as the model's own denial: {t_no:?}");
    assert!(!trail(&ledger, &wyes).iter().any(|(s, _)| *s == ItemState::Failed), "a yes never reads as a denial");
    // the agent goes on after a refused call, so the item is running again (never shown as failed to a reader)
    assert_eq!(ledger.status(&wno).unwrap().state, ItemState::Running);
    assert_eq!(ledger.status(&wyes).unwrap().state, ItemState::Running);
    wait_status(&m, &no, Status::Running);
    wait_status(&m, &yes, Status::Running);
    m.list();
    assert_eq!(ledger.status(&wno).unwrap().state, ItemState::Running);
    runs.release(2);
    wait_status(&m, &no, Status::Done);
    wait_status(&m, &yes, Status::Done);
    m.list();
    assert_eq!(ledger.status(&wno).unwrap().state, ItemState::Succeeded);
    assert_eq!(ledger.status(&wyes).unwrap().state, ItemState::Succeeded);
}

// F-IDE-94: the ledger had ONE executor per person, so with two workspaces the manager opened last was asked to stop the other one's items.
#[test]
fn with_two_workspaces_a_sign_out_stops_each_item_through_its_own_manager() {
    let (ra, rb, runs) = (repo("route-a"), repo("route-b"), Runs::new());
    let ledger = WorkLedger::open(&crate::testdir::outside_project("iyakki-bg-led", "route"), system_clock()).unwrap();
    let open = |root: &std::path::Path, session: &str| {
        let m = Manager::open(root, &root.join("FEATURES.md"));
        m.set_memory_source(Some(Arc::new(|| Some(64u64 << 30))));
        m.set_runner(runs.runner());
        m.set_work(ledger.clone(), session);
        m
    };
    let (a, b) = (open(&ra, "ws-a"), open(&rb, "ws-b"));
    let (ta, tb) = (a.spawn(nt("in a")).unwrap(), b.spawn(nt("in b")).unwrap());
    wait_status(&a, &ta, Status::Running);
    wait_status(&b, &tb, Status::Running);
    a.list();
    b.list();
    // neither session is marked Keep: both items are stopped in words, each by the manager that runs it
    let rep = ledger.sign_out(false).unwrap();
    assert_eq!(rep.stopped.len(), 2, "{rep:?}");
    wait_status(&a, &ta, Status::Paused);
    wait_status(&b, &tb, Status::Paused);
    // the next sign-in asks each manager to go on with its own task
    ledger.sign_in().unwrap();
    wait_status(&a, &ta, Status::Running);
    wait_status(&b, &tb, Status::Running);
    runs.release(2);
    wait_status(&a, &ta, Status::Done);
    wait_status(&b, &tb, Status::Done);
}
