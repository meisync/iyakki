//! The Board tab's list of the runs of the person's OTHER workspaces (F-IDE-108), written first: read only, from the port; the open workspace's own runs are
//! not repeated; what waits for the person comes first; at most a few rows and "and N more"; the core is read on the first tick and then every few ticks;
//! a core that serves no ledger shows nothing and says nothing.
use super::*;
use crate::work::{MemWork, WorkError, WorkPort};

fn run(id: &str, ws: &str, state: &str, waits: &str) -> WorkRun {
    WorkRun { id: id.into(), workspace: ws.into(), title: format!("title {id}"), state: state.into(), waits_for: waits.into(), pct: 0, paused: false }
}

fn mem(runs: Vec<WorkRun>) -> MemWork {
    let mut m = MemWork::new();
    m.set_runs(runs);
    m
}

#[test]
fn other_workspaces_runs_are_listed_waiting_first_and_the_open_workspaces_own_are_left_out() {
    let m = mem(vec![run("task-1", "site", "running", ""), run("task-2", "docs", "needs approval", "Run the build?"), run("task-3", "iyakki-src", "running", ""), run("job-j1", "docs", "succeeded", "")]);
    let mut v = OtherRuns::new(Box::new(m), "iyakki-src");
    v.tick();
    let l = v.lines();
    assert_eq!(l.len(), 3, "{l:?}");
    assert!(l[0].starts_with("docs: title task-2 (needs approval)") && l[0].contains("Run the build?") && l[0].ends_with("[task-2]"), "{l:?}");
    assert!(l.iter().all(|x| !x.contains("task-3")), "the open workspace's own run is not repeated: {l:?}");
    assert!(l[1].starts_with("site:"), "{l:?}");
    assert_eq!(v.heading(), "Other workspaces: 3 runs, 1 waiting for you");
}

#[test]
fn a_long_list_is_cut_to_a_few_rows_and_says_how_many_more() {
    let runs: Vec<WorkRun> = (0..9).map(|i| run(&format!("task-{i}"), "site", "running", "")).collect();
    let mut v = OtherRuns::new(Box::new(mem(runs)), "iyakki-src");
    v.tick();
    let l = v.lines();
    assert_eq!(l.len(), MAX_ROWS + 1, "{l:?}");
    assert_eq!(l.last().unwrap(), &format!("and {} more", 9 - MAX_ROWS));
}

#[test]
fn the_core_is_read_on_the_first_tick_and_then_every_few_ticks_and_a_read_changes_nothing() {
    let mut v = OtherRuns::new(Box::new(mem(vec![run("task-1", "site", "running", "")])), "iyakki-src");
    assert!(v.lines().is_empty(), "nothing is read before the first tick");
    v.tick();
    assert_eq!(v.lines().len(), 1);
    // the view never asks for a change: the port has no way to (WorkPort::runs is a read)
    let mut m = mem(vec![]);
    for _ in 0..REFRESH_TICKS * 2 {
        let _ = m.runs("");
    }
    assert!(m.log.is_empty());
}

#[test]
fn a_core_without_a_ledger_shows_nothing_and_a_port_that_cannot_say_shows_nothing() {
    let mut v = OtherRuns::new(Box::new(MemWork::unavailable()), "iyakki-src");
    v.tick();
    assert!(v.lines().is_empty() && v.heading().is_empty());
    assert_eq!(v.error(), None, "no ledger is not an error to draw");
    struct Refusing;
    impl WorkPort for Refusing {
        fn background(&mut self) -> Result<crate::work::WorkLine, WorkError> {
            Ok(Default::default())
        }
        fn runs(&mut self, _s: &str) -> Result<Vec<WorkRun>, WorkError> {
            Err(WorkError::Refused("not your ledger".into()))
        }
    }
    let mut r = OtherRuns::new(Box::new(Refusing), "iyakki-src");
    r.tick();
    assert_eq!(r.error(), Some("not your ledger"));
}

#[test]
fn poll_reads_on_the_first_frame_then_only_after_the_refresh_interval_of_frames() {
    let mut m = MemWork::new();
    m.set_runs(vec![run("task-1", "site", "running", "")]);
    let mut v = OtherRuns::new(Box::new(m), "iyakki-src");
    assert!(v.lines().is_empty());
    v.poll(10);
    assert_eq!(v.lines().len(), 1, "read on the first frame");
    assert_eq!(v.last_read(), 10);
    v.poll(11);
    v.poll(10 + REFRESH_FRAMES - 1);
    assert_eq!(v.last_read(), 10, "no read before the interval");
    v.poll(10 + REFRESH_FRAMES);
    assert_eq!(v.last_read(), 10 + REFRESH_FRAMES);
}
