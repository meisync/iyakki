//! A manual clock: the test moves time, nothing waits. Code that takes a time source (a closure or a trait) is given `clock.reader()`;
//! the test calls [`ManualClock::advance`] instead of sleeping.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// Milliseconds since an arbitrary start, shared between clones.
#[derive(Clone, Debug, Default)]
pub struct ManualClock(Arc<AtomicU64>);

impl ManualClock {
    /// A clock at `start_ms`.
    pub fn new(start_ms: u64) -> ManualClock {
        ManualClock(Arc::new(AtomicU64::new(start_ms)))
    }
    /// Now, in milliseconds.
    pub fn now_ms(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
    /// Now, in whole seconds.
    pub fn now_secs(&self) -> u64 {
        self.now_ms() / 1000
    }
    /// Moves the clock forward.
    pub fn advance(&self, by: Duration) {
        self.0.fetch_add(by.as_millis() as u64, Ordering::SeqCst);
    }
    /// Sets the clock.
    pub fn set_ms(&self, ms: u64) {
        self.0.store(ms, Ordering::SeqCst);
    }
    /// A closure for code that takes `Fn() -> u64` (milliseconds).
    pub fn reader(&self) -> impl Fn() -> u64 + Send + Sync + 'static {
        let c = self.clone();
        move || c.now_ms()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_moves_only_when_told_and_clones_share_it() {
        let c = ManualClock::new(5_000);
        let r = c.reader();
        c.advance(Duration::from_millis(2_500));
        assert_eq!((r(), c.now_secs()), (7_500, 7));
        let d = c.clone();
        d.set_ms(1);
        assert_eq!(c.now_ms(), 1);
    }
}

/// CPU time used so far by the calling thread. A test that asserts "this call is cheap on the UI thread" measures THIS, not the wall
/// clock: a loaded machine makes the wall time of a call huge, but not the CPU time the thread itself spent.
#[cfg(unix)]
pub fn thread_cpu_time() -> std::time::Duration {
    #[repr(C)]
    struct Timespec {
        tv_sec: i64,
        tv_nsec: i64,
    }
    extern "C" {
        fn clock_gettime(clock: i32, ts: *mut Timespec) -> i32;
    }
    // CLOCK_THREAD_CPUTIME_ID is 16 on macOS and 3 on Linux
    const ID: i32 = if cfg!(target_os = "macos") { 16 } else { 3 };
    let mut ts = Timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `ts` is a valid, writable timespec of the layout the C library expects (64-bit targets)
    let ok = unsafe { clock_gettime(ID, &mut ts) };
    assert_eq!(ok, 0, "the thread CPU clock is not available");
    std::time::Duration::new(ts.tv_sec as u64, ts.tv_nsec as u32)
}

/// Virtual time for a whole test (docs/development/TEST-FRAMEWORK.md, rule 2). The test owns the clock: code under test reads it
/// (`now_ms`, `now_unix`, or a closure from `reader_*`) and code that must "wait five seconds" parks in [`TestClock::sleep`] until the test
/// moves the clock past that point. Nothing sleeps real time. Clones share the clock.
///
/// A crate with its own clock trait implements it for `TestClock` in its tests (three lines; the trait is the crate's own, so the rule
/// about foreign traits allows it); the kit does not depend on product crates.
#[derive(Clone)]
pub struct TestClock(Arc<crate::sync::Watch<(u64, usize)>>);

impl Default for TestClock {
    fn default() -> TestClock {
        TestClock::new(TestClock::START_MS)
    }
}

impl std::fmt::Debug for TestClock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "TestClock({} ms)", self.now_ms())
    }
}

impl TestClock {
    /// Where the clock of a kit test starts: 2026-01-01 00:00:00 UTC, in milliseconds since 1970 (a plausible date, so code that refuses
    /// "the clock looks wrong" works, and the same in every run).
    pub const START_MS: u64 = 1_767_225_600_000;

    /// A clock at `start_ms`.
    pub fn new(start_ms: u64) -> TestClock {
        TestClock(Arc::new(crate::sync::Watch::new((start_ms, 0))))
    }
    /// Now, in milliseconds.
    pub fn now_ms(&self) -> u64 {
        self.0.get().0
    }
    /// Now, in whole seconds (a Unix time when the clock started at one).
    pub fn now_unix(&self) -> u64 {
        self.now_ms() / 1000
    }
    /// Moves the clock forward and wakes the sleepers whose time has come.
    pub fn advance(&self, by: Duration) {
        self.0.update(|s| s.0 += by.as_millis() as u64);
    }
    /// Sets the clock (also backwards: for tests of "the clock went back").
    pub fn set_ms(&self, ms: u64) {
        self.0.update(|s| s.0 = ms);
    }
    /// How many threads are parked in [`TestClock::sleep`] now.
    pub fn sleepers(&self) -> usize {
        self.0.get().1
    }
    /// Parks until the clock has moved `by` further (virtual time). `budget` bounds the REAL time: a test that forgets to move the clock
    /// fails with `what` in the message instead of hanging.
    pub fn sleep(&self, by: Duration, what: &str, budget: Duration) {
        let until = self.0.update(|s| {
            s.1 += 1;
            s.0 + by.as_millis() as u64
        });
        struct Leave<'a>(&'a crate::sync::Watch<(u64, usize)>);
        impl Drop for Leave<'_> {
            fn drop(&mut self) {
                self.0.update(|s| s.1 = s.1.saturating_sub(1));
            }
        }
        let _leave = Leave(&self.0);
        self.0.wait(what, budget, |s| s.0 >= until);
    }
    /// Parks until `n` threads sleep on this clock (the test then knows they are parked and may move the clock: an order, not a delay).
    pub fn wait_for_sleepers(&self, n: usize, what: &str, budget: Duration) {
        self.0.wait(what, budget, |s| s.1 >= n);
    }
    /// A closure for code that takes `Fn() -> u64` in milliseconds.
    pub fn reader_ms(&self) -> impl Fn() -> u64 + Send + Sync + 'static {
        let c = self.clone();
        move || c.now_ms()
    }
    /// A closure for code that takes `Fn() -> u64` in seconds.
    pub fn reader_secs(&self) -> impl Fn() -> u64 + Send + Sync + 'static {
        let c = self.clone();
        move || c.now_unix()
    }
}

/// Real time has passed where a test cannot own the clock (a device on the network, a real child process): the one place a pause is real.
/// The scenario layer and the polling waits take a `Pace`, so their own tests run on a [`TestClock`] and wait for nothing.
pub trait Pace: Send + Sync {
    /// Let `by` pass.
    fn pause(&self, by: Duration);
    /// Milliseconds on this pace's clock.
    fn now_ms(&self) -> u64;
}

/// The real clock: `pause` really waits. Used only at the true edge (see TEST-FRAMEWORK.md, "Where a pause is real").
pub struct RealPace(std::time::Instant);

impl Default for RealPace {
    fn default() -> RealPace {
        RealPace(std::time::Instant::now())
    }
}

impl Pace for RealPace {
    fn pause(&self, by: Duration) {
        std::thread::sleep(by);
    }
    fn now_ms(&self) -> u64 {
        self.0.elapsed().as_millis() as u64
    }
}

impl Pace for TestClock {
    fn pause(&self, by: Duration) {
        self.advance(by);
    }
    fn now_ms(&self) -> u64 {
        TestClock::now_ms(self)
    }
}
