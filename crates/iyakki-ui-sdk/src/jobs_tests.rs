//! `jobs.rs`: work that never makes the UI thread wait (written first, 2026-12-20). A slow closure runs on a worker while `poll` returns at once,
//! the pool never grows past its size, the newest note wins, cancel is immediate and drops the late result, a panic is a failure and not a dead
//! worker, a lent port comes home (also after a cancel), the time is the given clock's, and the progress row is named, shows the seconds and has
//! a Cancel target. HOW TO REMOVE: with `jobs.rs`.
use crate::geom::Rect;
use crate::jobs::*;
use crate::widgetcheck_tests::{hit_named, hits, record};
use iyakki_testkit::sync::{Counter, Watch};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const BUDGET: Duration = Duration::from_secs(30);

fn wait_until(what: &str, mut f: impl FnMut() -> bool) {
    iyakki_testkit::wait::wait_for_state(BUDGET, || if f() { Ok(()) } else { Err(format!("still waiting for: {what}")) });
}

/// A gate a made-up slow piece of work parks at until the test opens it (an order, not a delay).
fn gate() -> Arc<Watch<bool>> {
    Arc::new(Watch::new(false))
}

/// What a closure that honours Cancel does between two steps of its work.
fn until_cancelled(ctl: &JobCtl) {
    while !ctl.cancelled() {
        std::thread::yield_now();
    }
}

fn job<T: Send + 'static>(clock: &Arc<ManualClock>) -> Job<T> {
    Job::with(clock.clone(), Pool::new(2))
}

#[test]
fn a_slow_job_never_makes_poll_wait_and_its_result_arrives() {
    let clock = ManualClock::new(1000);
    let mut j: Job<String> = job(&clock);
    assert_eq!(*j.state(), JobState::Idle);
    let slow = gate();
    let s2 = slow.clone();
    // no clock: the work is parked on the gate `slow`, opened only below, so a start that waited for it would hang until BUDGET and fail there
    j.start("Writing the story", move |_| {
        s2.wait("the test lets the slow work end", BUDGET, |open| *open);
        Ok("Once upon a time".to_string())
    });
    slow.wait_for_waiters(1, "the work is parked on its worker", BUDGET);
    let mut worst = Duration::ZERO;
    for n in 0..200 {
        let p = Instant::now();
        let running = matches!(j.poll(), JobState::Running { .. });
        worst = worst.max(p.elapsed());
        assert!(running, "poll {n} of a job whose work has not ended");
    }
    assert!(worst < Duration::from_millis(5), "a poll waited {worst:?} on a job whose work is parked");
    slow.set(true);
    wait_until("the result", || !matches!(j.poll(), JobState::Running { .. }));
    assert_eq!(*j.state(), JobState::Done("Once upon a time".to_string()));
    assert_eq!(j.take(), Some(Ok("Once upon a time".to_string())));
    assert_eq!(*j.state(), JobState::Idle);
    assert_eq!(j.take(), None);
}

#[test]
fn the_running_state_carries_the_start_the_newest_note_and_the_given_clock() {
    let clock = ManualClock::new(5000);
    let mut j: Job<u32> = job(&clock);
    let step = Arc::new(Watch::new(0u32));
    let g2 = step.clone();
    j.start("Reading the file", move |ctl| {
        ctl.progress(Some(0.1), "Reading the file");
        ctl.progress(Some(0.25), "Checking the file");
        ctl.progress(Some(7.0), "Almost there");
        g2.set(1);
        g2.wait("the test lets the job end", BUDGET, |s| *s == 2);
        Ok(7)
    });
    assert_eq!(*j.state(), JobState::Running { started_ms: 5000, progress: None, message: "Reading the file".into() });
    step.wait("the notes are written", BUDGET, |s| *s == 1);
    assert_eq!(*j.poll(), JobState::Running { started_ms: 5000, progress: Some(1.0), message: "Almost there".into() }, "only the newest note, clamped to 0..1");
    clock.advance(12_400);
    assert_eq!(j.elapsed_ms(), 12_400);
    let v = j.view().unwrap();
    assert_eq!(v.line(), "Almost there... 12 s");
    assert_eq!(v.name(), "In progress: Almost there, 12 seconds, 100 percent");
    step.set(2);
    wait_until("the job ends", || matches!(j.poll(), JobState::Done(7)));
    assert_eq!(j.elapsed_ms(), 0);
    assert!(j.view().is_none());
}

#[test]
fn a_failure_is_a_state_and_a_panic_is_a_failure_that_leaves_the_worker_alive() {
    let clock = ManualClock::new(0);
    let pool = Pool::new(1);
    let mut j: Job<u32> = Job::with(clock.clone(), pool.clone());
    j.start("Saving", |_| Err("The disk is full.".to_string()));
    wait_until("the failure", || !j.is_running() || !matches!(j.poll(), JobState::Running { .. }));
    assert_eq!(j.take(), Some(Err("The disk is full.".to_string())));
    j.start("Saving", |_| panic!("a bug in the closure"));
    wait_until("the panic is told", || !matches!(j.poll(), JobState::Running { .. }));
    assert_eq!(*j.state(), JobState::Failed(STOPPED_UNEXPECTEDLY.to_string()));
    // the one worker of the pool still works
    j.start("Saving", |_| Ok(3));
    wait_until("the next job", || matches!(j.poll(), JobState::Done(3)));
    assert_eq!(pool.threads(), 1);
}

#[test]
fn cancel_is_immediate_the_closure_is_told_and_a_late_result_is_dropped() {
    let clock = ManualClock::new(0);
    // one worker: a second job runs only when the first closure has returned and its late result was handed in
    let pool = Pool::new(1);
    let mut j: Job<u32> = Job::with(clock.clone(), pool.clone());
    let (began, saw) = (Arc::new(Counter::new()), Arc::new(Counter::new()));
    let (b2, s2) = (began.clone(), saw.clone());
    j.start("Building", move |ctl| {
        b2.bump();
        until_cancelled(ctl);
        s2.bump();
        Ok(99)
    });
    began.wait_at_least(1, "the closure runs", BUDGET);
    j.cancel(); // returns at once: the closure only ends when it sees the cancel, which `saw` below proves
    assert_eq!(*j.state(), JobState::Cancelled);
    saw.wait_at_least(1, "the closure saw the cancel", BUDGET);
    let mut after: Job<u32> = Job::with(clock.clone(), pool);
    after.start("After it", |_| Ok(5));
    wait_until("the worker is past the cancelled closure", || matches!(after.poll(), JobState::Done(5)));
    assert_eq!(*j.poll(), JobState::Cancelled, "the late result never shows");
    assert_eq!(j.take(), None);
    assert_eq!(*j.state(), JobState::Idle);
    // a new start while one runs cancels the old one; only the new result is seen
    j.start("Building", |ctl| {
        until_cancelled(ctl);
        Ok(1)
    });
    j.start("Building again", |_| Ok(2));
    wait_until("the second result", || matches!(j.poll(), JobState::Done(_)));
    assert_eq!(j.take(), Some(Ok(2)));
}

#[test]
fn dropping_the_job_tells_the_closure() {
    let clock = ManualClock::new(0);
    let mut j: Job<u32> = job(&clock);
    let saw = Arc::new(AtomicUsize::new(0));
    let s2 = saw.clone();
    j.start("Listing", move |ctl| {
        until_cancelled(ctl);
        s2.store(1, Ordering::SeqCst);
        Ok(0)
    });
    drop(j);
    wait_until("the closure of a dropped job ends", || saw.load(Ordering::SeqCst) == 1);
}

#[test]
fn the_pool_never_has_more_threads_than_its_size_and_the_rest_waits_in_line() {
    let pool = Pool::new(3);
    let clock = ManualClock::new(0);
    let running = Arc::new(AtomicUsize::new(0));
    let most = Arc::new(AtomicUsize::new(0));
    let mut jobs: Vec<Job<usize>> = Vec::new();
    let busy = gate();
    for i in 0..24 {
        let mut j = Job::with(clock.clone(), pool.clone());
        let (r, m, b) = (running.clone(), most.clone(), busy.clone());
        j.start("Working", move |_| {
            let now = r.fetch_add(1, Ordering::SeqCst) + 1;
            m.fetch_max(now, Ordering::SeqCst);
            b.wait("the test lets the work end", BUDGET, |open| *open);
            r.fetch_sub(1, Ordering::SeqCst);
            Ok(i)
        });
        assert!(pool.threads() <= 3, "{} threads", pool.threads());
        jobs.push(j);
    }
    // every worker is parked in a job and the other 21 wait in line: no fourth thread is made for them
    busy.wait_for_waiters(3, "three jobs run at once", BUDGET);
    assert_eq!((pool.threads(), pool.waiting(), running.load(Ordering::SeqCst)), (3, 21, 3));
    busy.set(true);
    wait_until("all 24 jobs end", || jobs.iter_mut().all(|j| matches!(j.poll(), JobState::Done(_))));
    assert!(most.load(Ordering::SeqCst) <= 3, "{} ran at once", most.load(Ordering::SeqCst));
    assert_eq!(pool.threads(), 3);
    assert_eq!(pool.waiting(), 0);
    for (i, j) in jobs.iter_mut().enumerate() {
        assert_eq!(j.take(), Some(Ok(i)));
    }
}

#[test]
fn the_mailbox_keeps_only_the_newest() {
    let m: Latest<u32> = Latest::default();
    assert_eq!(m.take(), None);
    m.put(1);
    m.put(2);
    assert_eq!(m.take(), Some(2));
    assert_eq!(m.take(), None);
}

trait Slowly {
    /// `slow`: the answer comes only when the test opens the port's gate.
    fn ask(&mut self, slow: bool) -> u32;
}
struct Port(u32, Arc<Watch<bool>>);
impl Slowly for Port {
    fn ask(&mut self, slow: bool) -> u32 {
        if slow {
            self.1.wait("the test lets the port answer", BUDGET, |open| *open);
        }
        self.0 += 1;
        self.0
    }
}

#[test]
fn a_lent_port_is_away_while_the_job_runs_and_comes_home_with_the_result() {
    let clock = ManualClock::new(0);
    let answer = gate();
    let mut l: Lender<dyn Slowly + Send, u32> = Lender::with(Box::new(Port(0, answer.clone())), job(&clock));
    assert_eq!(l.home().map(|p| p.ask(false)), Some(1));
    assert!(l.lend("Asking", |p, _| Ok(p.ask(true))));
    assert!(l.is_away() && l.home().is_none());
    assert!(!l.lend("Asking twice", |p, _| Ok(p.ask(false))), "a port that is away cannot be lent again");
    answer.wait_for_waiters(1, "the worker is inside the port's slow call", BUDGET);
    let mut worst = Duration::ZERO;
    for _ in 0..200 {
        let t = Instant::now();
        assert!(matches!(l.poll(), JobState::Running { .. }));
        worst = worst.max(t.elapsed());
    }
    assert!(worst < Duration::from_millis(5), "{worst:?}");
    answer.set(true);
    wait_until("the port is home", || !matches!(l.poll(), JobState::Running { .. }));
    assert_eq!(l.job.take(), Some(Ok(2)));
    assert_eq!(l.home().map(|p| p.ask(false)), Some(3), "the same port, home again");
}

#[test]
fn a_cancelled_loan_still_brings_the_port_home_and_never_its_result() {
    let clock = ManualClock::new(0);
    let answer = gate();
    let mut l: Lender<dyn Slowly + Send, u32> = Lender::with(Box::new(Port(10, answer.clone())), job(&clock));
    l.lend("Asking", |p, _| Ok(p.ask(true)));
    l.job.cancel();
    assert_eq!(*l.poll(), JobState::Cancelled);
    assert!(l.is_away(), "the worker still has the port");
    answer.set(true);
    wait_until("the port is home", || {
        l.poll();
        !l.is_away()
    });
    assert_eq!(*l.poll(), JobState::Cancelled);
    assert_eq!(l.job.take(), None);
    assert_eq!(l.home().map(|p| p.ask(false)), Some(12));
}

#[test]
fn the_progress_row_is_named_shows_the_seconds_and_has_a_cancel_target_at_every_size() {
    for (w, h, touch, scale) in [(360.0, 740.0, true, 1.0), (800.0, 480.0, true, 3.0), (1280.0, 720.0, false, 1.0)] {
        let v = JobView { message: "Writing the story".into(), progress: None, elapsed_ms: 12_300 };
        let d = record(w, h, touch, scale, &mut |c, th, m, _r| {
            let r = progress_row(c, th, m, Rect::new(10.0, 20.0, w - 20.0, 0.0), &v, Some(77));
            assert!((r.h - progress_row_height(m, true)).abs() < 0.01 && r.h + 0.5 >= m.min_target());
        });
        assert!(d.texts().iter().any(|t| *t == "Writing the story... 12 s"), "{:?}", d.texts());
        let (r, hit) = hit_named(&d, "In progress: Writing the story, 12 seconds");
        assert!(r.x >= 10.0 && r.x + r.w <= w - 10.0 + 0.5);
        assert_eq!(hit.role, crate::canvas::Role::Text);
        let (c, cancel) = hit_named(&d, "Cancel");
        assert_eq!(cancel.action, 77);
        assert!(c.x + c.w <= w - 10.0 + 0.5 && c.x >= r.x + r.w - 0.5, "Cancel sits after the text, inside the row: {c:?} {r:?}");
        assert_eq!(hits(&d).len(), 2);
    }
    // with a known share the bar is filled that far; without a Cancel there is one region
    let v = JobView { message: "Copying.".into(), progress: Some(0.5), elapsed_ms: 1000 };
    let d = record(800.0, 480.0, false, 1.0, &mut |c, th, m, _r| {
        progress_row(c, th, m, Rect::new(0.0, 0.0, 400.0, 0.0), &v, None);
    });
    assert_eq!(hits(&d).len(), 1);
    let (_, hit) = hit_named(&d, "In progress: Copying, 1 second, 50 percent");
    assert_eq!(hit.action, 0);
    let bars: Vec<Rect> = d.ops.iter().filter_map(|o| if let crate::list::Op::RoundRect(r, _, _) = o { Some(*r) } else { None }).collect();
    assert!(bars.iter().any(|b| (b.w - 400.0).abs() < 0.5) && bars.iter().any(|b| (b.w - 200.0).abs() < 0.5), "a track and a half-filled bar: {bars:?}");
}

/// F-SDK-8999 (real run, 2026-12-20): the SHARED pool and the machine's own clock (`Job::new`), a closure that reads a real file of 8 MB from a real
/// folder and sums it, and a heartbeat that polls while the read goes on. Nothing is made up but the work's size: the state starts with the
/// machine's steady clock, no poll waits on the read, and the sum that arrives is the sum of the bytes that were written.
/// To remove: delete this test; the tests above keep the rules on a manual clock.
#[test]
fn a_real_file_read_on_the_shared_pool_with_the_machines_clock_never_makes_poll_wait_and_gives_the_right_sum() {
    iyakki_testkit::run("jobs-real-file", |cx| {
        let path = cx.root().path().join("big.bin");
        let bytes: Vec<u8> = (0..8 * 1024 * 1024u32).map(|i| (i % 251) as u8).collect();
        let expected: u64 = bytes.iter().map(|b| *b as u64).sum();
        std::fs::write(&path, &bytes).unwrap();
        let mut j: Job<u64> = Job::new();
        j.start("Reading the file", move |ctl| {
            let data = std::fs::read(&path).map_err(|e| e.to_string())?;
            ctl.progress(Some(0.5), "Half way");
            Ok(data.iter().map(|b| *b as u64).sum())
        });
        // the machine's steady clock: what the job recorded is not after "now", and "now" is within the test budget of it
        let now = SystemClock.now_ms();
        match j.state() {
            JobState::Running { started_ms, .. } => assert!(*started_ms <= now && now - *started_ms < BUDGET.as_millis() as u64, "started_ms {started_ms} vs now {now}"),
            other => panic!("not running after start: {other:?}"),
        }
        let mut worst = Duration::ZERO;
        wait_until("the real read ends", || {
            let p = Instant::now();
            let running = j.poll_is_running();
            worst = worst.max(p.elapsed());
            !running
        });
        assert!(worst < Duration::from_millis(20), "a poll waited {worst:?} on a real file read");
        assert_eq!(j.take(), Some(Ok(expected)), "the sum of the bytes that were written");
    });
}
