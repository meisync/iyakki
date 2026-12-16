//! What every thread of a test is doing right now: the waits it is parked in, the kit locks it holds, the threads the test started and the
//! last things that happened. Nothing here decides anything; it exists so that the watchdog can SAY what a stuck test was waiting for
//! (docs/development/TEST-FRAMEWORK.md, rule 1) and so that a wait can be ended when its test is over.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

/// Wakes one parked wait (it then sees that its test was cancelled).
pub(crate) type Waker = Arc<dyn Fn() + Send + Sync>;

struct WaitRec {
    test: u64,
    thread: String,
    what: String,
    since: Instant,
    waker: Option<Waker>,
}

struct LockRec {
    test: u64,
    thread: String,
    name: String,
    rank: u32,
    since: Instant,
}

struct ThreadRec {
    test: u64,
    name: String,
    since: Instant,
}

#[derive(Default)]
struct Reg {
    next: u64,
    waits: BTreeMap<u64, WaitRec>,
    locks: BTreeMap<u64, LockRec>,
    threads: BTreeMap<u64, ThreadRec>,
    events: VecDeque<(Instant, u64, String, String)>,
    cancelled: BTreeSet<u64>,
}

static REG: Mutex<Option<Reg>> = Mutex::new(None);

fn reg() -> MutexGuard<'static, Option<Reg>> {
    let mut g = REG.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if g.is_none() {
        *g = Some(Reg { next: 1, ..Default::default() });
    }
    g
}

fn with<R>(f: impl FnOnce(&mut Reg) -> R) -> R {
    let mut g = reg();
    f(g.as_mut().expect("made above"))
}

thread_local! { static CURRENT: Cell<u64> = const { Cell::new(0) }; }

/// The test this thread works for (0: none; a thread the product code started by itself).
pub fn current_test() -> u64 {
    CURRENT.with(Cell::get)
}

/// Says which test this thread works for (the kit does it for the threads it starts).
pub fn set_current_test(id: u64) {
    CURRENT.with(|c| c.set(id));
}

/// A fresh test id.
pub fn new_test_id() -> u64 {
    with(|r| {
        r.next += 1;
        r.next
    })
}

fn thread_name() -> String {
    let t = std::thread::current();
    t.name().map(str::to_string).unwrap_or_else(|| format!("{:?}", t.id()))
}

/// Keeps a line for the report ("last events"): what just happened, in a few words. Cheap; the last 200 of the process are kept.
pub fn note(event: &str) {
    let (test, thread) = (current_test(), thread_name());
    with(|r| {
        if r.events.len() >= 200 {
            r.events.pop_front();
        }
        r.events.push_back((Instant::now(), test, thread, event.chars().take(300).collect()));
    });
}

/// A registered entry (a wait, a held lock, a running thread); it leaves the registry when dropped.
pub(crate) struct Token {
    kind: u8,
    id: u64,
}

impl Drop for Token {
    fn drop(&mut self) {
        with(|r| match self.kind {
            0 => drop(r.waits.remove(&self.id)),
            1 => drop(r.locks.remove(&self.id)),
            _ => drop(r.threads.remove(&self.id)),
        });
    }
}

pub(crate) fn wait_begin(what: &str, waker: Option<Waker>) -> Token {
    let (test, thread) = (current_test(), thread_name());
    with(|r| {
        r.next += 1;
        let id = r.next;
        r.waits.insert(id, WaitRec { test, thread, what: what.to_string(), since: Instant::now(), waker });
        Token { kind: 0, id }
    })
}

pub(crate) fn lock_held(name: &str, rank: u32) -> Token {
    let (test, thread) = (current_test(), thread_name());
    with(|r| {
        r.next += 1;
        let id = r.next;
        r.locks.insert(id, LockRec { test, thread, name: name.to_string(), rank, since: Instant::now() });
        Token { kind: 1, id }
    })
}

pub(crate) fn thread_begin(test: u64, name: &str) -> Token {
    with(|r| {
        r.next += 1;
        let id = r.next;
        r.threads.insert(id, ThreadRec { test, name: name.to_string(), since: Instant::now() });
        Token { kind: 2, id }
    })
}

/// Was this test ended (its budget ran out, or it is over and a thread of it still waits)? A parked kit wait then panics instead of waiting on.
pub fn is_cancelled(test: u64) -> bool {
    test != 0 && with(|r| r.cancelled.contains(&test))
}

/// Ends every kit wait of the test: each parked thread is woken and panics with "ended by the watchdog", so it unwinds and is not left behind.
pub fn cancel(test: u64) {
    if test == 0 {
        return;
    }
    // the wakers are called after the registry is let go: a waker takes the lock of its own wait
    let wakers: Vec<Waker> = with(|r| {
        r.cancelled.insert(test);
        r.waits.values().filter(|w| w.test == test).filter_map(|w| w.waker.clone()).collect()
    });
    for w in wakers {
        w();
    }
}

/// The report: every wait, held kit lock and kit thread of the test (and of threads that belong to no test), and the last events.
pub fn report(test: u64) -> String {
    let now = Instant::now();
    with(|r| {
        let mine = |t: u64| t == test || t == 0;
        let mut out = vec![String::from("what each thread was waiting for:")];
        let waits: Vec<String> = r.waits.values().filter(|w| mine(w.test)).map(|w| format!("  thread {:?} has waited {:?} for: {}{}", w.thread, now.duration_since(w.since), w.what, if w.test == 0 { " (a thread of no test)" } else { "" })).collect();
        out.extend(if waits.is_empty() { vec![String::from("  no thread is parked in a kit wait (the stuck code waits on something the kit does not own: give that wait a budget and a name)")] } else { waits });
        out.push(String::from("kit locks held:"));
        let locks: Vec<String> = r.locks.values().filter(|l| mine(l.test)).map(|l| format!("  {:?} (rank {}) held by thread {:?} for {:?}", l.name, l.rank, l.thread, now.duration_since(l.since))).collect();
        out.extend(if locks.is_empty() { vec![String::from("  none")] } else { locks });
        out.push(String::from("threads the test started through the kit and that still run:"));
        let threads: Vec<String> = r.threads.values().filter(|t| t.test == test).map(|t| format!("  {:?}, running for {:?}", t.name, now.duration_since(t.since))).collect();
        out.extend(if threads.is_empty() { vec![String::from("  none")] } else { threads });
        out.push(String::from("last events (newest last):"));
        let all: Vec<&(Instant, u64, String, String)> = r.events.iter().filter(|e| mine(e.1)).collect();
        let ev: Vec<String> = all.iter().skip(all.len().saturating_sub(20)).map(|e| format!("  {:?} ago, thread {:?}: {}", now.duration_since(e.0), e.2, e.3)).collect();
        out.extend(if ev.is_empty() { vec![String::from("  none (iyakki_testkit::note(\"...\") records one)")] } else { ev });
        out.join("\n")
    })
}
