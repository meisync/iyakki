//! F-SDK-4902 (written test first; red: `supervise_adopting` and `Reconciler::adopt` did not exist). A helper of the OLD core, still running as a child of this
//! process after a live restart, is taken over by the new supervisor: the same pid keeps running (no stop, no second start). Real `sh` children, no network.

use super::*;

fn sh(name: &str, script: &str) -> Spec {
    Spec { name: name.into(), program: "sh".into(), args: vec!["-c".into(), script.into()] }
}

fn fast() -> Policy {
    Policy { first_pause: Duration::from_millis(20), max_pause: Duration::from_millis(80), healthy_after: Duration::from_secs(30), max_rapid: 4, grace: Duration::from_millis(300) }
}

fn recorder() -> (Audit, Arc<Mutex<Vec<String>>>) {
    let log = Arc::new(Mutex::new(Vec::new()));
    let l = log.clone();
    (Arc::new(move |e, d| l.lock().unwrap().push(format!("{e}|{d}"))), log)
}

fn wait(mut f: impl FnMut() -> bool) -> bool {
    let began = std::time::Instant::now();
    while began.elapsed() < Duration::from_secs(30) {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

fn count(log: &Mutex<Vec<String>>, what: &str) -> usize {
    log.lock().unwrap().iter().filter(|l| l.starts_with(what)).count()
}

/// The process is gone (the supervisor reaped it, so `Child::try_wait` would only say ECHILD).
fn gone(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).map(|t| t.rsplit(')').next().is_some_and(|r| r.trim_start().starts_with('Z'))).unwrap_or(true)
}

/// A real child of this process that the supervisor did not start, and the record of it the new core would have.
fn old_helper() -> (std::process::Child, crate::liverestart::ChildRec) {
    let old = std::process::Command::new("sh").args(["-c", "exec sleep 600"]).spawn().unwrap();
    let rec = crate::liverestart::children_of(std::path::Path::new("/proc"), std::process::id()).into_iter().find(|c| c.pid == old.id()).unwrap();
    (old, rec)
}

#[test]
fn a_helper_the_old_core_started_is_adopted_not_restarted_and_stopped_with_the_supervisor() {
    let (audit, log) = recorder();
    let (mut old, rec) = old_helper();
    // the program of the spec does not exist: if the supervisor started its own copy the audit would say "service.start-failed"
    let spec = Spec { name: "old".into(), program: "/nonexistent/iyakki-helper".into(), args: vec!["x".into()] };
    let h = supervise_adopting(spec, fast(), audit, rec);
    assert!(wait(|| matches!(h.state(), State::Running { pid, starts: 1 } if pid == old.id())), "{:?}", h.state());
    // the state is set first and the audit line follows it: once both are there the supervisor is watching the adopted helper and has not reached its own start
    assert!(wait(|| count(&log, "service.adopted") == 1), "{:?}", log.lock().unwrap());
    assert_eq!(count(&log, "service.start-failed"), 0, "no second copy was started");
    assert!(!gone(old.id()), "the helper kept running");
    // stopping the supervisor ends the adopted helper (SIGTERM, grace, kill) like one it started itself
    let end = h.stop();
    assert!(matches!(end, State::Stopped { .. }), "{end:?}");
    assert!(gone(old.id()), "the adopted helper was ended");
    assert_eq!(count(&log, "service.stop"), 1);
}

/// When the adopted helper dies the supervisor starts it again by its own rule; a record whose start tick no longer matches (a reused pid) is never adopted.
#[test]
fn an_adopted_helper_that_dies_is_started_again_and_a_reused_pid_is_not_adopted() {
    let (audit, log) = recorder();
    let (mut old, rec) = old_helper();
    let h = supervise_adopting(sh("again", "exec sleep 600"), fast(), audit, rec);
    assert!(wait(|| matches!(h.state(), State::Running { pid, starts: 1 } if pid == old.id())));
    old.kill().unwrap();
    let _ = old.wait();
    assert!(wait(|| matches!(h.state(), State::Running { pid, starts: 2 } if pid != old.id())), "{:?}", h.state());
    assert_eq!(count(&log, "service.exit"), 1);
    h.stop();
    // a pid that started at another tick is somebody else's process: not adopted, the supervisor starts its own
    let (audit2, log2) = recorder();
    let (mut other, mut wrong) = old_helper();
    wrong.start_ticks += 1;
    let h2 = supervise_adopting(sh("reused", "exec sleep 600"), fast(), audit2, wrong);
    assert!(wait(|| matches!(h2.state(), State::Running { pid, starts: 1 } if pid != other.id())), "{:?}", h2.state());
    assert_eq!(count(&log2, "service.adopted"), 0);
    h2.stop();
    assert!(!gone(other.id()), "the stranger's process was not touched");
    let _ = other.kill();
    let _ = other.wait();
}

/// The reconciler takes an adopted helper into its list like one it started, keeps it while it is wanted, and stops it when it is not.
#[test]
fn the_reconciler_keeps_an_adopted_helper_while_it_is_wanted_and_stops_it_when_it_is_not() {
    let (audit, log) = recorder();
    let (mut old, rec) = old_helper();
    let spec = sh("a", "exec sleep 600");
    let mut r = Reconciler::new(fast(), audit);
    r.adopt(spec.clone(), rec);
    assert!(wait(|| matches!(r.states().first().map(|s| s.1.clone()), Some(State::Running { .. }))));
    r.tick(vec![spec.clone()]);
    assert!(matches!(r.states()[0].1, State::Running { pid, starts: 1 } if pid == old.id()), "{:?}", r.states());
    assert_eq!(count(&log, "service.start|"), 0, "nothing new was started");
    r.tick(vec![]);
    assert!(r.states().is_empty());
    assert!(gone(old.id()), "no longer wanted: ended");
}
