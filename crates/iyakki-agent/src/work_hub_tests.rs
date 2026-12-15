//! Tests of the core's hub of task managers (F-IDE-94), written before the hub: many workspaces at once, the computer's cap and the words of the
//! queue, turns between workspaces, sign-out with and without Keep, a restart of the core, the core's own runner, the facet's reads and the one
//! change. Real `git` in temporary folders, fake runs, the real ledger files; no sleeps.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use super::*;
use crate::tasks::Status;
use crate::work_bg_tests::kit::*;
use crate::work_facet::RealWork;
use iyakki_agent_api::{TaskMgr, WorkApi};

const BIG: fn() -> Option<u64> = || Some(64u64 << 30);

/// A person's handle on a workspace, with the fake runs as its runner.
fn open(svc: &Arc<Services>, user: &str, root: &Path, runs: &Arc<Runs>) -> Arc<dyn TaskMgr> {
    let m = svc.tasks_facet().open_for(user, root, &root.join("FEATURES.md")).unwrap();
    m.set_memory_source(Some(Arc::new(BIG)));
    m.set_runner(runs.runner());
    m
}

#[test]
fn two_workspaces_run_at_once_each_in_its_own_manager_and_only_their_person_sees_them() {
    let (svc, ra, rb, runs) = (svc("two"), repo("two-site"), repo("two-app"), Runs::new());
    let hub = for_data(svc.dir());
    let (a, b) = (open(&svc, "hub-ann", &ra, &runs), open(&svc, "hub-ann", &rb, &runs));
    let (ta, tb) = (a.spawn(nt("in site")).unwrap(), b.spawn(nt("in app")).unwrap());
    wait_status(&*a, &ta, Status::Running);
    wait_status(&*b, &tb, Status::Running);
    assert!(a.get(&tb).is_none() && b.get(&ta).is_none(), "each workspace has its own manager and its own tasks");
    let ws = hub.workspaces("hub-ann");
    assert_eq!(ws.len(), 2);
    assert!(ws.iter().all(|w| w.running == 1 && w.attached == 1 && w.held.is_empty()), "{ws:?}");
    assert_eq!(hub.running(), 2);
    assert!(hub.workspaces("hub-bob").is_empty(), "another person sees none of them");
    // one folder has ONE manager: another person who opens it while ann's work runs can look, not change (and nothing of ann's is interrupted)
    let bob = open(&svc, "hub-bob", &ra, &runs);
    assert_eq!(bob.get(&ta).map(|t| t.status), Some(Status::Running));
    let no = bob.spawn(nt("bob's")).unwrap_err();
    assert_eq!(no, "hub-ann runs this workspace's tasks on this computer now: you can see them, not change them");
    assert!(bob.stop(&ta).is_err() && bob.log(&ta).is_empty() && bob.approvals().is_empty());
    assert_eq!(on_disk(&ra, &ta).status, Status::Running);
    assert!(hub.workspaces("hub-bob").is_empty(), "it is not his workspace run");
    assert_eq!(hub.workspaces("hub-ann").iter().find(|w| w.folder == ra).unwrap().attached, 1, "a reader is not counted as ann's screen");
    drop(bob);
    // one IDE window closes: that workspace is in the background, its run goes on
    b.shutdown();
    let ws = hub.workspaces("hub-ann");
    let app = ws.iter().find(|w| w.folder == rb).unwrap();
    assert_eq!((app.attached, app.running), (0, 1), "{app:?}");
    runs.release(2);
    wait_status(&*a, &ta, Status::Done);
    let b2 = open(&svc, "hub-ann", &rb, &runs);
    wait_status(&*b2, &tb, Status::Done);
    // ann's work in the first folder is over and her IDE is closed: the folder passes to the person who works in it next
    drop(a);
    let bob = open(&svc, "hub-bob", &ra, &runs);
    let tbob = bob.spawn(nt("bob's own")).unwrap();
    wait_status(&*bob, &tbob, Status::Running);
    assert_eq!(hub.workspaces("hub-bob").len(), 1);
    assert_eq!(hub.workspaces("hub-ann").len(), 1, "ann keeps her other workspace");
    runs.release(1);
    wait_status(&*bob, &tbob, Status::Done);
}

#[test]
fn the_computers_cap_holds_tasks_of_every_workspace_and_the_queue_says_why_in_work_status() {
    let (svc, ra, rb, runs) = (svc("cap"), repo("cap-a"), repo("cap-b"), Runs::new());
    let hub = for_data(svc.dir());
    assert_eq!(hub.cap(), COMPUTER_CAP_DEFAULT);
    hub.set_cap(2).unwrap();
    let (a, b) = (open(&svc, "hub-ann", &ra, &runs), open(&svc, "hub-ann", &rb, &runs));
    let (a1, a2) = (a.spawn(nt("a1")).unwrap(), a.spawn(nt("a2")).unwrap());
    wait_status(&*a, &a1, Status::Running);
    wait_status(&*a, &a2, Status::Running);
    // the computer is full: a task of ANOTHER workspace waits, although that workspace's own cap (3) has room
    let b1 = b.spawn(nt("b1")).unwrap();
    assert_eq!(status(&*b, &b1), Status::Queued);
    let why = b.get(&b1).unwrap().last;
    assert_eq!(why, "waiting for a free place on this computer: 2 agents run in all workspaces (the limit is 2)");
    assert_eq!(hub.running(), 2, "never more than the cap");
    // the same words are the reason `work_status` gives
    let facet = RealWork::new(svc.dir());
    let st = facet.status("hub-ann", &format!("task-{b1}")).unwrap();
    assert_eq!((st.state.as_str(), st.reason.as_str()), ("queued", why.as_str()));
    assert_eq!(facet.digest("hub-ann", "").unwrap().count("queued"), 1);
    // a place frees in workspace A: the task of workspace B starts by itself
    runs.release(1);
    wait_status(&*b, &b1, Status::Running);
    assert!(hub.running() <= 2);
    assert_eq!(facet.status("hub-ann", &format!("task-{b1}")).unwrap().reason, "", "a running item waits for nothing");
    // raising the cap lets waiting work start at once
    let b2 = b.spawn(nt("b2")).unwrap();
    assert_eq!(status(&*b, &b2), Status::Queued);
    hub.set_cap(3).unwrap();
    wait_status(&*b, &b2, Status::Running);
    runs.release(3);
    for (m, id) in [(&a, &a1), (&a, &a2), (&b, &b1), (&b, &b2)] {
        wait_status(&**m, id, Status::Done);
    }
}

#[test]
fn a_freed_place_goes_to_the_workspace_that_waits_and_not_back_to_the_busy_one() {
    let (svc, ra, rb, runs) = (svc("turn"), repo("turn-a"), repo("turn-b"), Runs::new());
    let hub = for_data(svc.dir());
    hub.set_cap(1).unwrap();
    let (a, b) = (open(&svc, "hub-ann", &ra, &runs), open(&svc, "hub-ann", &rb, &runs));
    let a1 = a.spawn(nt("a1")).unwrap();
    wait_status(&*a, &a1, Status::Running);
    let a2 = a.spawn(nt("a2")).unwrap();
    let b1 = b.spawn(nt("b1")).unwrap();
    assert_eq!((status(&*a, &a2), status(&*b, &b1)), (Status::Queued, Status::Queued));
    // a1 ends: workspace A has a2 ready, but workspace B was refused a place and goes first
    runs.release(1);
    wait_status(&*b, &b1, Status::Running);
    assert_eq!(status(&*a, &a2), Status::Queued, "the busy workspace waits its turn");
    runs.release(1);
    wait_status(&*a, &a2, Status::Running);
    runs.release(1);
    wait_status(&*a, &a2, Status::Done);
    assert_eq!(runs.order(), vec!["a1".to_string(), "b1".to_string(), "a2".to_string()]);
}

#[test]
fn after_a_sign_out_a_workspace_without_keep_is_stopped_and_held_in_words_and_one_with_keep_goes_on() {
    let (svc, rs, rk, runs) = (svc("signout"), repo("signout-stop"), repo("signout-keep"), Runs::new());
    let hub = for_data(svc.dir());
    let (s, k) = (open(&svc, "hub-ann", &rs, &runs), open(&svc, "hub-ann", &rk, &runs));
    s.set_concurrency(1);
    k.set_concurrency(1);
    let ledger = crate::work_ledger::for_user(svc.dir(), "hub-ann").unwrap();
    let keep_session = hub.workspaces("hub-ann").into_iter().find(|w| w.folder == rk).unwrap().session;
    ledger.set_keep(&keep_session, true).unwrap();
    let (s1, s2) = (s.spawn(nt("s1")).unwrap(), s.spawn(nt("s2")).unwrap());
    let (k1, k2) = (k.spawn(nt("k1")).unwrap(), k.spawn(nt("k2")).unwrap());
    wait_status(&*s, &s1, Status::Running);
    wait_status(&*k, &k1, Status::Running);
    s.list();
    k.list();
    // the person closes the IDE and signs out (what the `work-ledger` session-end hook does, in its order)
    drop(s);
    drop(k);
    assert_eq!(end_session(svc.dir(), "hub-ann", false).len(), 1, "one workspace is held");
    let rep = crate::work_ledger::end_session(svc.dir(), "hub-ann", false);
    assert_eq!(rep.stopped.len(), 1, "{rep:?}");
    assert_eq!(rep.continued.len(), 1, "{rep:?}");
    let (s, k) = (open(&svc, "hub-ann", &rs, &runs), open(&svc, "hub-ann", &rk, &runs));
    // not Keep: the running task is stopped in words, and the queued one does NOT take the freed place
    wait_status(&*s, &s1, Status::Paused);
    assert_eq!(status(&*s, &s2), Status::Queued);
    iyakki_testkit::wait_until(BUDGET, || s.get(&s2).unwrap().last == "waiting for a free place: you signed out and this session is not marked Keep");
    let held = hub.workspaces("hub-ann").into_iter().find(|w| w.folder == rs).unwrap().held;
    assert_eq!(held, "you signed out and this session is not marked Keep");
    // Keep: the run goes on, and when it ends the next queued task of that workspace starts with nobody signed in
    assert_eq!(status(&*k, &k1), Status::Running);
    runs.release(1);
    wait_status(&*k, &k1, Status::Done);
    wait_status(&*k, &k2, Status::Running);
    assert_eq!(status(&*s, &s2), Status::Queued, "the held workspace still starts nothing");
    // the next sign-in: the hold ends, what was stopped goes on from its saved place, the queue moves
    begin_session(svc.dir(), "hub-ann");
    crate::work_ledger::sign_in_if_any(svc.dir(), "hub-ann");
    assert!(hub.workspaces("hub-ann").iter().all(|w| w.held.is_empty()));
    runs.release(3);
    for (m, id) in [(&s, &s1), (&s, &s2), (&k, &k2)] {
        // (the words of a wait that does not end name the runs that started: a task started twice shows here, as it did in gate c021ac36)
        iyakki_testkit::wait_for_state(BUDGET, || match m.get(id) {
            Some(t) if t.status == Status::Done => Ok(()),
            t => Err(format!("task {id} is {} (wanted done): {}; runs started, in order: {:?}", t.as_ref().map_or("gone", |t| t.status.label()), t.as_ref().map(|t| t.last.clone()).unwrap_or_default(), runs.order())),
        });
    }
    // every task ran once; the one the sign-out stopped ran once more after the sign-in
    let mut ran = runs.order();
    ran.sort();
    assert_eq!(ran, ["k1", "k2", "s1", "s1", "s2"], "no task is started twice at the same time");
}

#[test]
fn a_locked_home_holds_every_workspace_even_one_marked_keep() {
    let (svc, root, runs) = (svc("locked"), repo("locked"), Runs::new());
    let hub = for_data(svc.dir());
    let m = open(&svc, "hub-ann", &root, &runs);
    let session = hub.workspaces("hub-ann")[0].session.clone();
    crate::work_ledger::for_user(svc.dir(), "hub-ann").unwrap().set_keep(&session, true).unwrap();
    assert_eq!(end_session(svc.dir(), "hub-ann", true), vec![session]);
    let id = m.spawn(nt("later")).unwrap();
    assert_eq!(status(&*m, &id), Status::Queued);
    assert_eq!(m.get(&id).unwrap().last, "waiting for a free place: home is locked");
    assert_eq!(runs.count(), 0, "nothing started");
    begin_session(svc.dir(), "hub-ann");
    wait_status(&*m, &id, Status::Running);
    runs.release(1);
    wait_status(&*m, &id, Status::Done);
}

#[test]
fn after_a_restart_of_the_core_the_hub_opens_the_workspaces_that_have_open_work_again() {
    let (svc, busy, idle, runs) = (svc("restart"), repo("restart-busy"), repo("restart-idle"), Runs::new());
    let (b, i) = (open(&svc, "hub-ann", &busy, &runs), open(&svc, "hub-ann", &idle, &runs));
    let (tb, ti) = (b.spawn(nt("paused work")).unwrap(), i.spawn(nt("finished work")).unwrap());
    wait_status(&*b, &tb, Status::Running);
    wait_status(&*i, &ti, Status::Running);
    b.pause(&tb).unwrap();
    wait_status(&*b, &tb, Status::Paused);
    runs.release(1);
    wait_status(&*i, &ti, Status::Done);
    // the restart below reads the records from the disk: the worker that ended a run says so in memory first and saves the record a moment later (after the
    // ledger line and, for a finished run, the commit), so a "restart" in that moment found `running` on the disk and called the task interrupted (seen under
    // load, 1 of 30). A real restart in that moment may say interrupted; this test is about a task that WAS paused, so it waits for the saved records.
    iyakki_testkit::wait_for_state(BUDGET, || match (on_disk(&busy, &tb).status, on_disk(&idle, &ti).status) {
        (Status::Paused, Status::Done) => Ok(()),
        (p, d) => Err(format!("the saved records say {} and {} (wanted paused and done)", p.label(), d.label())),
    });
    b.list();
    i.list();
    let session = for_data(svc.dir()).workspaces("hub-ann").into_iter().find(|w| w.folder == busy).unwrap().session;
    drop(b);
    drop(i);
    // the core restarts: the process forgets its managers and its copy of the ledger; the files stay
    forget(svc.dir());
    crate::work_ledger::forget_user(svc.dir(), "hub-ann");
    let hub = for_data(svc.dir());
    assert!(hub.workspaces("hub-ann").is_empty());
    assert!(hub.restore("hub-ann").is_empty(), "without the core's services nothing is opened");
    hub.set_services(&svc);
    // the workspace with open work is opened again, with nobody attached; the one whose work is over is not
    assert_eq!(hub.restore("hub-ann"), vec![session.clone()]);
    let ws = hub.workspaces("hub-ann");
    assert_eq!(ws.len(), 1);
    assert_eq!((ws[0].session.as_str(), ws[0].folder.as_path(), ws[0].attached), (session.as_str(), busy.as_path(), 0));
    assert!(hub.restore("hub-ann").is_empty(), "a second call opens nothing twice");
    // the IDE opens the workspace later: it attaches to that manager, and the task is as it was left
    let b = open(&svc, "hub-ann", &busy, &runs);
    assert_eq!(hub.workspaces("hub-ann")[0].attached, 1);
    assert_eq!(status(&*b, &tb), Status::Paused);
    b.resume(&tb, "").unwrap();
    wait_status(&*b, &tb, Status::Running);
    runs.release(1);
    wait_status(&*b, &tb, Status::Done);
}

struct FakeCore {
    runs: Arc<Runs>,
    made: AtomicUsize,
}
impl CoreRuns for FakeCore {
    fn runner(&self, user: &str, _root: &Path) -> Option<Runner> {
        self.made.fetch_add(1, Ordering::SeqCst);
        (user != "hub-nobody").then(|| self.runs.runner())
    }
}

#[test]
fn the_cores_own_runner_starts_tasks_and_a_screens_runner_is_not_used_when_the_core_has_one() {
    let (svc, root, core_runs, screen_runs) = (svc("corerun"), repo("corerun"), Runs::new(), Runs::new());
    let hub = for_data(svc.dir());
    let core = Arc::new(FakeCore { runs: core_runs.clone(), made: AtomicUsize::new(0) });
    hub.set_core_runs(core.clone());
    // the split image: the screen cannot hand a runner over the socket, so it sets none at all
    let m = svc.tasks_facet().open_for("hub-ann", &root, &root.join("FEATURES.md")).unwrap();
    m.set_memory_source(Some(Arc::new(BIG)));
    let one = m.spawn(nt("one")).unwrap();
    wait_status(&*m, &one, Status::Running);
    assert_eq!(core_runs.order(), vec!["one".to_string()], "the task started with the core's runner");
    // a screen in the same process hands in its own: the core's stays
    m.set_runner(screen_runs.runner());
    let before = core.made.load(Ordering::SeqCst);
    let two = m.spawn(nt("two")).unwrap();
    wait_status(&*m, &two, Status::Running);
    assert!(core.made.load(Ordering::SeqCst) > before, "the runner is made again before a start (the model and policy of that moment)");
    assert_eq!(screen_runs.count(), 0);
    core_runs.release(2);
    wait_status(&*m, &one, Status::Done);
    wait_status(&*m, &two, Status::Done);
}

#[test]
fn the_facet_lists_the_persons_workspaces_and_changes_the_computers_cap_only_after_a_yes() {
    let (svc, root, runs) = (svc("facet"), repo("facet"), Runs::new());
    let facet = RealWork::new(svc.dir());
    let m = open(&svc, "hub-ann", &root, &runs);
    let id = m.spawn(nt("listed")).unwrap();
    wait_status(&*m, &id, Status::Running);
    let ws = facet.workspaces("hub-ann").unwrap();
    assert_eq!(ws.len(), 1);
    assert_eq!((ws[0].running, ws[0].queued, ws[0].waiting, ws[0].open, ws[0].keep), (1, 0, 0, true, false));
    assert_eq!(ws[0].folder, root.display().to_string());
    assert_eq!(ws[0].line(), format!("{}: 1 running", ws[0].session));
    assert!(facet.workspaces("hub-bob").unwrap().is_empty());
    assert!(facet.workspaces("../evil").is_err());
    // the digest is right although no screen asked the manager for its list (the facet brings the ledger up to date itself)
    assert_eq!(facet.digest("hub-ann", "").unwrap().count("running"), 1);
    // limits: a read, then a change that asks first
    let l = facet.limits("hub-ann").unwrap();
    assert_eq!((l.computer, l.computer_max, l.running, l.workspace_default, l.workspace_max), (COMPUTER_CAP_DEFAULT as u32, COMPUTER_CAP_MAX as u32, 1, 3, 6));
    let q = facet.set_limits("hub-ann", 2, false).unwrap();
    assert!(!q.done && q.text.contains("at most 2 agents"), "{q:?}");
    assert_eq!(facet.limits("hub-ann").unwrap().computer, COMPUTER_CAP_DEFAULT as u32, "the question changes nothing");
    let r = facet.set_limits("hub-ann", 2, true).unwrap();
    assert!(r.done, "{r:?}");
    assert_eq!(facet.limits("hub-ann").unwrap().computer, 2);
    assert!(facet.set_limits("hub-ann", 0, true).is_err() && facet.set_limits("hub-ann", 17, true).is_err());
    assert!(facet.limits("../evil").is_err() && facet.set_limits("../evil", 2, true).is_err());
    // the choice is the computer's and is kept: a restarted core reads it
    forget(svc.dir());
    assert_eq!(for_data(svc.dir()).cap(), 2);
    runs.release(1);
    wait_status(&*m, &id, Status::Done);
}

#[test]
fn two_folders_with_the_same_name_are_two_sessions_and_the_name_is_kept() {
    let (svc, runs) = (svc("names"), Runs::new());
    let base = crate::testdir::outside_project("iyakki-bg-names", "x");
    let (one, two) = (base.join("one/site"), base.join("two/site"));
    for d in [&one, &two] {
        std::fs::create_dir_all(d).unwrap();
        std::fs::write(d.join("FEATURES.md"), "# Feature board\n").unwrap();
    }
    let (_a, _b) = (open(&svc, "hub-ann", &one, &runs), open(&svc, "hub-ann", &two, &runs));
    let hub = for_data(svc.dir());
    let ws = hub.workspaces("hub-ann");
    assert_eq!(ws.len(), 2);
    assert_ne!(ws[0].session, ws[1].session, "{ws:?}");
    assert!(ws.iter().any(|w| w.session == "site") && ws.iter().all(|w| w.session.starts_with("site")), "{ws:?}");
    // after a restart the same folder has the same session name (Keep is set by name)
    let before: Vec<(String, std::path::PathBuf)> = ws.iter().map(|w| (w.session.clone(), w.folder.clone())).collect();
    drop((_a, _b));
    forget(svc.dir());
    let (_b, _a) = (open(&svc, "hub-ann", &two, &runs), open(&svc, "hub-ann", &one, &runs));
    let after: Vec<(String, std::path::PathBuf)> = for_data(svc.dir()).workspaces("hub-ann").iter().map(|w| (w.session.clone(), w.folder.clone())).collect();
    assert_eq!(before, after);
}

/// A gate that keeps the door shut until the test opens it, then holds the first start until a SECOND pump of the same manager is asking too
/// (before the cure both had picked the same queued task) or a short while has passed (with the cure the second pump waits its turn outside).
struct Meet {
    open: std::sync::atomic::AtomicBool,
    asking: std::sync::Mutex<usize>,
    cv: std::sync::Condvar,
}

impl StartGate for Meet {
    fn admit(&self, start: &mut dyn FnMut()) -> Result<(), String> {
        if !self.open.load(Ordering::SeqCst) {
            return Err("waiting for a free place: the test holds the door".into());
        }
        let mut n = self.asking.lock().unwrap();
        *n += 1;
        self.cv.notify_all();
        let (n, _) = self.cv.wait_timeout_while(n, std::time::Duration::from_secs(2), |n| *n < 2).unwrap();
        drop(n);
        start();
        Ok(())
    }
    fn released(&self) {}
}

// The load flake of gate c021ac36 (`after_a_sign_out...`: "task is running (wanted done): starting" for 60 s) was this, in the product: two threads
// that pump ONE manager at the same moment (the worker of a run that just ended nudges every workspace through the hub, the person's sign-in nudges
// them too) both picked the same queued task and both started it. The second start threw the first run's channel away and ran the task a second
// time on the same working copy (in the test: the extra run took a permit, so another task never ended).
#[test]
fn two_pumps_of_one_manager_at_the_same_moment_start_a_queued_task_once() {
    let (root, runs) = (repo("pump-once"), Runs::new());
    let m = Manager::open(&root, &root.join("FEATURES.md"));
    m.set_memory_source(Some(Arc::new(BIG)));
    m.set_runner(runs.runner());
    let starts = Arc::new(AtomicUsize::new(0));
    let s2 = starts.clone();
    m.set_hooks(crate::tasks::Hooks {
        audit: Some(Arc::new(move |kind: &str, _: &str| {
            if kind == "task.start" {
                s2.fetch_add(1, Ordering::SeqCst);
            }
        })),
        ..Default::default()
    });
    let gate = Arc::new(Meet { open: std::sync::atomic::AtomicBool::new(false), asking: std::sync::Mutex::new(0), cv: std::sync::Condvar::new() });
    m.set_gate(Some(gate.clone()));
    let id = m.spawn(nt("once")).unwrap();
    assert_eq!(m.get(&id).map(|t| t.status), Some(Status::Queued), "the door is shut: it waits");
    gate.open.store(true, Ordering::SeqCst);
    let go = Arc::new(std::sync::Barrier::new(2));
    let pumps: Vec<_> = (0..2)
        .map(|_| {
            let (m, go) = (m.clone(), go.clone());
            std::thread::spawn(move || {
                go.wait();
                m.pump();
            })
        })
        .collect();
    for p in pumps {
        p.join().unwrap();
    }
    assert_eq!(starts.load(Ordering::SeqCst), 1, "one start of the one queued task");
    runs.release(2);
    iyakki_testkit::wait_until(BUDGET, || m.get(&id).is_some_and(|t| t.status == Status::Done));
    assert_eq!(runs.count(), 1, "one run");
}

// A task the person stopped while it waited must not start: the stop can land between a pump's pick and its start (the gate is asked in between).
#[test]
fn a_queued_task_that_is_stopped_while_the_gate_is_asked_does_not_start() {
    struct StopFirst(Mutex<Option<Box<dyn FnOnce() + Send>>>, std::sync::atomic::AtomicBool);
    impl StartGate for StopFirst {
        fn admit(&self, start: &mut dyn FnMut()) -> Result<(), String> {
            if !self.1.load(Ordering::SeqCst) {
                return Err("waiting for a free place: the test holds the door".into());
            }
            if let Some(f) = self.0.lock().unwrap().take() {
                f();
            }
            start();
            Ok(())
        }
        fn released(&self) {}
    }
    let (root, runs) = (repo("pump-stopped"), Runs::new());
    let m = Manager::open(&root, &root.join("FEATURES.md"));
    m.set_memory_source(Some(Arc::new(BIG)));
    m.set_runner(runs.runner());
    let gate = Arc::new(StopFirst(Mutex::new(None), std::sync::atomic::AtomicBool::new(false)));
    m.set_gate(Some(gate.clone()));
    let id = m.spawn(nt("never")).unwrap();
    let (m2, id2) = (m.clone(), id.clone());
    *gate.0.lock().unwrap() = Some(Box::new(move || m2.stop(&id2).unwrap()));
    gate.1.store(true, Ordering::SeqCst);
    m.pump();
    let t = m.get(&id).unwrap();
    assert_eq!((t.status, t.error.as_str()), (Status::Failed, "stopped by you"), "{}", t.last);
    assert_eq!(runs.count(), 0, "nothing ran");
}
