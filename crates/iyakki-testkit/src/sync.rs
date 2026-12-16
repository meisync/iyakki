//! Waiting without sleeping (docs/development/TEST-FRAMEWORK.md, rule 2). A consumer parks on a condition variable and is woken by the
//! producer's change; nothing polls, nothing sleeps "long enough". Every wait has a name (what is waited for) and a budget (a bound in real
//! time that only a real failure reaches), is listed for the watchdog while it is parked, and is ended when its test is over.
//!
//! * [`Watch<T>`]: a value with a waiting room. `set`/`update` wake the waiters; `wait(what, budget, cond)` returns when `cond` holds.
//! * [`Signal`]: for conditions over state the kit does not own: the producer calls `notify()` after it changed something and the consumer
//!   waits with `wait_until(cond, what, budget)`; `cond` is looked at once per notification.
//! * [`Counter`]: counted events (`bump`, `wait_at_least`).
//! * [`OrderedMutex<T>`]: a mutex with a rank. Taking a lower or equal rank while a higher one is held panics at once (the order that would
//!   deadlock one day is refused the first time it is written), waiting for it has a budget and names the holder, and the watchdog lists it.

use crate::reg;
use std::cell::RefCell;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

struct St<T> {
    value: T,
    version: u64,
    waiters: usize,
    checks: u64,
}

struct Inner<T> {
    st: Mutex<St<T>>,
    cv: Condvar,
}

impl<T> Inner<T> {
    fn lock(&self) -> MutexGuard<'_, St<T>> {
        self.st.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// A value that can be waited on. Share it with `Arc<Watch<T>>`.
pub struct Watch<T> {
    inner: Arc<Inner<T>>,
}

impl<T: Clone + Send + 'static> Watch<T> {
    pub fn new(value: T) -> Watch<T> {
        Watch { inner: Arc::new(Inner { st: Mutex::new(St { value, version: 0, waiters: 0, checks: 0 }), cv: Condvar::new() }) }
    }

    /// Replaces the value and wakes every waiter.
    pub fn set(&self, value: T) {
        self.update(|v| *v = value);
    }

    /// Changes the value in place and wakes every waiter.
    pub fn update<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        let mut st = self.inner.lock();
        let r = f(&mut st.value);
        st.version += 1;
        drop(st);
        self.inner.cv.notify_all();
        r
    }

    /// The value now.
    pub fn get(&self) -> T {
        self.inner.lock().value.clone()
    }

    /// How often a waiter looked at its condition (one look per change, and one before the first wait): the proof that nothing polls.
    pub fn checks(&self) -> u64 {
        self.inner.lock().checks
    }

    /// How many threads are parked in [`Watch::wait`] now.
    pub fn waiters(&self) -> usize {
        self.inner.lock().waiters
    }

    /// Parks until `ok(value)` holds and returns the value. Panics after `budget` (naming `what`), or when the test this thread works for
    /// was ended by the watchdog.
    pub fn wait(&self, what: &str, budget: Duration, ok: impl Fn(&T) -> bool) -> T {
        match self.wait_inner(what, budget, &ok, true) {
            Ok(v) => v,
            Err(e) => panic!("{e}"),
        }
    }

    /// Like [`Watch::wait`], but a budget that runs out is `None` and not a panic (for the kit's own checks at the end of a test).
    pub fn wait_quiet(&self, budget: Duration, ok: impl Fn(&T) -> bool) -> Option<T> {
        self.wait_inner("(a quiet check)", budget, &ok, false).ok()
    }

    fn wait_inner(&self, what: &str, budget: Duration, ok: &dyn Fn(&T) -> bool, listed: bool) -> Result<T, String> {
        let test = reg::current_test();
        let deadline = Instant::now() + budget;
        let waker_inner = self.inner.clone();
        // listed for the watchdog while parked; the waker lets the watchdog end this wait
        let _token = listed.then(|| {
            reg::wait_begin(
                what,
                Some(Arc::new(move || {
                    let _st = waker_inner.lock();
                    waker_inner.cv.notify_all();
                })),
            )
        });
        let mut st = self.inner.lock();
        st.waiters += 1;
        self.inner.cv.notify_all(); // somebody may wait for "a waiter is parked"
        let mut seen: Option<u64> = None;
        let res = loop {
            // the condition is looked at only when the value changed: a wake-up without a change costs nothing and proves nothing
            if seen != Some(st.version) {
                seen = Some(st.version);
                st.checks += 1;
                if ok(&st.value) {
                    break Ok(st.value.clone());
                }
            }
            if listed && reg::is_cancelled(test) {
                break Err(format!("testkit: the wait for {what:?} was ended by the watchdog (its test is over or out of budget)"));
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break Err(format!("testkit wait: {what:?} did not happen within the budget of {budget:?} (the value changed {} time(s) while waiting)", st.version));
            }
            st = self.inner.cv.wait_timeout(st, left).unwrap_or_else(std::sync::PoisonError::into_inner).0;
        };
        st.waiters -= 1;
        drop(st);
        self.inner.cv.notify_all();
        res
    }

    /// Parks until `n` threads wait on this value (so a producer can start exactly when its consumer is parked: an order, not a delay).
    pub fn wait_for_waiters(&self, n: usize, what: &str, budget: Duration) {
        let deadline = Instant::now() + budget;
        let _token = reg::wait_begin(what, None);
        let mut st = self.inner.lock();
        while st.waiters < n {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "testkit wait: {what:?}: {} of {n} waiter(s) after the budget of {budget:?}", st.waiters);
            st = self.inner.cv.wait_timeout(st, left).unwrap_or_else(std::sync::PoisonError::into_inner).0;
        }
    }
}

/// "Something changed, look again": for a condition over state the kit does not own. The producer calls [`Signal::notify`] after each
/// change; the consumer's condition is looked at once before it parks and once per notification.
pub struct Signal(Watch<u64>);

impl Default for Signal {
    fn default() -> Signal {
        Signal::new()
    }
}

impl Signal {
    pub fn new() -> Signal {
        Signal(Watch::new(0))
    }
    /// The producer changed something.
    pub fn notify(&self) {
        self.0.update(|n| *n += 1);
    }
    /// How many notifications so far.
    pub fn count(&self) -> u64 {
        self.0.get()
    }
    /// Parks until `cond()` holds; `cond` is evaluated only when the producer notified. Panics after `budget`, naming `what`.
    pub fn wait_until(&self, cond: impl Fn() -> bool, what: &str, budget: Duration) {
        self.0.wait(what, budget, |_| cond());
    }
    /// How often a waiter looked at its condition.
    pub fn checks(&self) -> u64 {
        self.0.checks()
    }
}

/// Counted events: the producer bumps, the consumer waits for a count.
pub struct Counter(Watch<u64>);

impl Default for Counter {
    fn default() -> Counter {
        Counter::new()
    }
}

impl Counter {
    pub fn new() -> Counter {
        Counter(Watch::new(0))
    }
    /// One more event; returns the new count.
    pub fn bump(&self) -> u64 {
        self.0.update(|n| {
            *n += 1;
            *n
        })
    }
    pub fn get(&self) -> u64 {
        self.0.get()
    }
    /// Parks until the count is at least `n`; returns the count.
    pub fn wait_at_least(&self, n: u64, what: &str, budget: Duration) -> u64 {
        self.0.wait(what, budget, |c| *c >= n)
    }
}

thread_local! { static RANKS: RefCell<Vec<(u32, &'static str)>> = const { RefCell::new(Vec::new()) }; }

/// How long a thread waits for an [`OrderedMutex`] before it panics with the holder's name.
pub const LOCK_BUDGET: Duration = Duration::from_secs(60);

/// A mutex with a place in an order. Locks are taken in rising rank only; the first code path that takes them the other way round panics
/// with both names (no need to hit the unlucky timing). A wait for the lock is bounded and names the holder.
pub struct OrderedMutex<T> {
    rank: u32,
    name: &'static str,
    gate: Mutex<Option<String>>,
    freed: Condvar,
    value: Mutex<T>,
}

/// The held lock; released when dropped.
pub struct OrderedGuard<'a, T> {
    owner: &'a OrderedMutex<T>,
    value: Option<MutexGuard<'a, T>>,
    _listed: reg::Token,
}

impl<T> OrderedMutex<T> {
    pub fn new(rank: u32, name: &'static str, value: T) -> OrderedMutex<T> {
        OrderedMutex { rank, name, gate: Mutex::new(None), freed: Condvar::new(), value: Mutex::new(value) }
    }

    /// Takes the lock (waits up to [`LOCK_BUDGET`]).
    pub fn lock(&self) -> OrderedGuard<'_, T> {
        self.lock_within(LOCK_BUDGET)
    }

    /// Takes the lock, waiting at most `budget`. Panics when the order is broken, or when the budget ends (naming the holder).
    pub fn lock_within(&self, budget: Duration) -> OrderedGuard<'_, T> {
        RANKS.with(|r| {
            if let Some((rank, name)) = r.borrow().iter().find(|(rank, _)| *rank >= self.rank) {
                panic!("testkit lock order: {:?} (rank {}) is taken while {name:?} (rank {rank}) is held by this thread; locks are taken in rising rank only, or two threads will one day wait for each other", self.name, self.rank);
            }
        });
        let me = {
            let t = std::thread::current();
            t.name().map(str::to_string).unwrap_or_else(|| format!("{:?}", t.id()))
        };
        let deadline = Instant::now() + budget;
        let waiting = reg::wait_begin(&format!("the lock {:?}", self.name), None);
        let mut gate = self.gate.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        while let Some(holder) = gate.as_ref() {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "testkit lock {:?} not free after {budget:?}; held by thread {holder:?}", self.name);
            gate = self.freed.wait_timeout(gate, left).unwrap_or_else(std::sync::PoisonError::into_inner).0;
        }
        *gate = Some(me);
        drop(gate);
        drop(waiting);
        RANKS.with(|r| r.borrow_mut().push((self.rank, self.name)));
        // the gate made this thread the only one here: the inner lock is free (a holder that panicked may have poisoned it)
        OrderedGuard { owner: self, value: Some(self.value.lock().unwrap_or_else(std::sync::PoisonError::into_inner)), _listed: reg::lock_held(self.name, self.rank) }
    }
}

impl<T> std::ops::Deref for OrderedGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.value.as_ref().expect("held until drop")
    }
}

impl<T> std::ops::DerefMut for OrderedGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        self.value.as_mut().expect("held until drop")
    }
}

impl<T> Drop for OrderedGuard<'_, T> {
    fn drop(&mut self) {
        self.value = None;
        RANKS.with(|r| {
            let mut r = r.borrow_mut();
            if let Some(i) = r.iter().rposition(|(rank, _)| *rank == self.owner.rank) {
                r.remove(i);
            }
        });
        *self.owner.gate.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        self.owner.freed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signal_wait_looks_at_its_condition_once_per_notification() {
        let (sig, flag) = (Arc::new(Signal::new()), Arc::new(std::sync::atomic::AtomicU32::new(0)));
        let (s2, f2) = (sig.clone(), flag.clone());
        let t = std::thread::spawn(move || {
            for i in 1..=3 {
                s2.0.wait_for_waiters(1, "the consumer", crate::BUDGET);
                f2.store(i, std::sync::atomic::Ordering::SeqCst);
                s2.notify();
            }
        });
        sig.wait_until(|| flag.load(std::sync::atomic::Ordering::SeqCst) == 3, "the third change", crate::BUDGET);
        t.join().unwrap();
        assert!(sig.checks() <= 4, "at most one look before the wait and one per notification: {}", sig.checks());
        let c = Counter::new();
        assert_eq!((c.bump(), c.bump(), c.wait_at_least(2, "two events", crate::BUDGET)), (1, 2, 2));
    }

    #[test]
    fn a_wait_that_cannot_end_names_what_it_waited_for_and_its_budget() {
        let w = Watch::new(1u8);
        let e = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| w.wait("the value 2", Duration::from_millis(40), |v| *v == 2))).unwrap_err();
        let e = e.downcast_ref::<String>().cloned().unwrap_or_default();
        assert!(e.contains("the value 2") && e.contains("40ms"), "{e}");
        assert_eq!(w.wait_quiet(Duration::from_millis(10), |v| *v == 2), None);
        assert_eq!(w.waiters(), 0, "a failed wait leaves the waiting room");
    }

    #[test]
    fn locks_taken_against_their_order_panic_at_once_and_a_held_lock_names_its_holder() {
        let (low, high) = (OrderedMutex::new(10, "the-store", 1u32), OrderedMutex::new(20, "the-index", 2u32));
        {
            let a = low.lock();
            let mut b = high.lock();
            *b += *a;
        }
        assert_eq!(*high.lock(), 3);
        let e = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _b = high.lock();
            let _a = low.lock();
        }))
        .unwrap_err();
        let e = e.downcast_ref::<String>().cloned().unwrap_or_default();
        assert!(e.contains("lock order") && e.contains("the-store") && e.contains("the-index"), "{e}");
        // the failed attempt left nothing held: the right order still works
        let a = low.lock();
        // another thread waits for a held lock only as long as its budget and then names the holder
        let e = std::thread::scope(|s| s.spawn(|| std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(low.lock_within(Duration::from_millis(40))))).map_err(|e| e.downcast_ref::<String>().cloned().unwrap_or_default())).join().unwrap()).unwrap_err();
        assert!(e.contains("the-store") && e.contains("held by thread"), "{e}");
        drop(a);
        assert_eq!(*low.lock_within(Duration::from_secs(5)), 1);
    }
}
