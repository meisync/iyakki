//! The Radio's background reader (never block the UI thread, `docs/development/NEVER-BLOCK-THE-UI.md`).
//!
//! The Radio screen read its player eight times per heartbeat on the thread that draws, each read a round trip to the core (three with the
//! handle taken and given back). [`BgRadio`] asks for ONE snapshot (`RadioSnapshot`) on a worker thread at its own pace and keeps only the newest
//! in a mailbox; [`BgRadio::latest`] takes what is there with `try_lock` and returns at once, whatever the core is doing. The worker parks a
//! few seconds after the last ask (a hidden or closed app) and ends with the wrapper. What a person presses still goes straight to the port; the
//! app then calls [`BgRadio::invalidate`], so an answer that was read before the press is never shown after it.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub use iyakki_tile_api::radio::RadioSnapshot;

/// One read of the whole player state, callable from a worker thread (the core's own handle, kept for the worker's life).
pub type SnapshotReader = Box<dyn FnMut() -> RadioSnapshot + Send>;

/// The worker's pace between two reads.
pub const PACE: Duration = Duration::from_millis(50);
/// Reads in a row that nobody took: the worker parks until the next ask.
const IDLE_ROUNDS: u32 = 60;

struct Shared {
    /// `(epoch the read STARTED in, the answer)`: the newest only.
    latest: Mutex<Option<(u64, RadioSnapshot)>>,
    epoch: AtomicU64,
    asks: AtomicU64,
    reads: AtomicU64,
    stop: AtomicBool,
    parked: AtomicBool,
}

pub struct BgRadio {
    sh: Arc<Shared>,
    worker: Option<std::thread::Thread>,
}

impl BgRadio {
    /// Start the worker. `None` when no thread can be started here (a WASM tile): the app reads its port directly.
    pub fn start(reader: SnapshotReader) -> Option<BgRadio> {
        BgRadio::start_paced(reader, Box::new(|| std::thread::park_timeout(PACE)))
    }

    /// The same with the wait between two reads given by the caller (a test passes one that does not wait).
    pub fn start_paced(mut reader: SnapshotReader, mut pace: Box<dyn FnMut() + Send>) -> Option<BgRadio> {
        let sh = Arc::new(Shared { latest: Mutex::new(None), epoch: AtomicU64::new(0), asks: AtomicU64::new(0), reads: AtomicU64::new(0), stop: AtomicBool::new(false), parked: AtomicBool::new(false) });
        let s2 = sh.clone();
        let made = std::thread::Builder::new().name("iyakki-radio-read".into()).spawn(move || {
            let (mut seen_asks, mut idle) = (0u64, 0u32);
            while !s2.stop.load(Ordering::SeqCst) {
                let asks = s2.asks.load(Ordering::SeqCst);
                if asks == seen_asks {
                    idle += 1;
                } else {
                    (seen_asks, idle) = (asks, 0);
                }
                if idle > IDLE_ROUNDS {
                    // nobody looks: no reads until the next ask
                    s2.parked.store(true, Ordering::SeqCst);
                    while s2.asks.load(Ordering::SeqCst) == seen_asks && !s2.stop.load(Ordering::SeqCst) {
                        std::thread::park();
                    }
                    s2.parked.store(false, Ordering::SeqCst);
                    idle = 0;
                    continue;
                }
                let epoch = s2.epoch.load(Ordering::SeqCst);
                let snap = reader();
                s2.reads.fetch_add(1, Ordering::SeqCst);
                // the lock is held for the swap only, never across the read
                *s2.latest.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some((epoch, snap));
                pace();
            }
        });
        made.ok().map(|h| BgRadio { sh, worker: Some(h.thread().clone()) })
    }

    /// The newest answer, if there is one that was read after the last `invalidate`. Never waits: while the worker
    /// is swapping its mailbox the answer is `None` and the caller keeps what it drew last.
    pub fn latest(&self) -> Option<RadioSnapshot> {
        self.sh.asks.fetch_add(1, Ordering::SeqCst);
        if self.sh.parked.load(Ordering::SeqCst) {
            if let Some(w) = &self.worker {
                w.unpark();
            }
        }
        let g = self.sh.latest.try_lock().ok()?;
        let (epoch, snap) = g.as_ref()?;
        (*epoch == self.sh.epoch.load(Ordering::SeqCst)).then(|| snap.clone())
    }

    /// The person did something (play, pause, stop, volume): answers read before now are not shown.
    pub fn invalidate(&self) {
        self.sh.epoch.fetch_add(1, Ordering::SeqCst);
    }

    /// How many reads the worker has made (for tests and the slow-tick log).
    pub fn reads(&self) -> u64 {
        self.sh.reads.load(Ordering::SeqCst)
    }

    pub fn is_parked(&self) -> bool {
        self.sh.parked.load(Ordering::SeqCst)
    }
}

impl Drop for BgRadio {
    fn drop(&mut self) {
        self.sh.stop.store(true, Ordering::SeqCst);
        if let Some(w) = &self.worker {
            w.unpark();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_testkit::sync::Counter;
    use iyakki_testkit::wait::{wait_until, BUDGET};
    use std::time::Instant;

    /// A core that answers only when the test lets it (`go`), with the number of the read as the volume.
    fn gated() -> (Arc<Counter>, Arc<Counter>, BgRadio) {
        let (go, done) = (Arc::new(Counter::new()), Arc::new(Counter::new()));
        let (g, d) = (go.clone(), done.clone());
        let mut n = 0u64;
        let reader: SnapshotReader = Box::new(move || {
            n += 1;
            g.wait_at_least(n, "the test lets a read through", BUDGET);
            d.bump();
            RadioSnapshot { served: true, volume: n as u8, ..RadioSnapshot::default() }
        });
        let bg = BgRadio::start_paced(reader, Box::new(|| {})).expect("a thread");
        (go, done, bg)
    }

    #[test]
    fn a_stalled_core_never_makes_the_tick_wait_and_the_newest_answer_wins() {
        let (go, done, bg) = gated();
        let mut worst = Duration::ZERO;
        for _ in 0..200 {
            let t = Instant::now();
            assert_eq!(bg.latest(), None, "the core has not answered yet");
            worst = worst.max(t.elapsed());
        }
        assert!(worst < Duration::from_millis(20), "a tick waited {worst:?} on a core that is stuck");
        go.bump();
        go.bump();
        done.wait_at_least(2, "two reads made", BUDGET);
        let mut got = None;
        wait_until(BUDGET, || {
            got = bg.latest();
            got.as_ref().is_some_and(|s| s.volume == 2)
        });
        assert_eq!(got.unwrap().volume, 2, "the older answer was dropped for the newer");
        for _ in 0..500 {
            go.bump();
        }
    }

    #[test]
    fn an_answer_read_before_a_press_is_not_shown_after_it() {
        let (go, done, bg) = gated();
        go.bump();
        done.wait_at_least(1, "one read", BUDGET);
        wait_until(BUDGET, || bg.latest().is_some());
        // the person presses Stop: the app reads its port directly and tells the reader
        bg.invalidate();
        assert_eq!(bg.latest(), None, "the answer from before the press is gone");
        // the read that was already under way when the press came (read 2 started in the old epoch) is dropped too
        go.bump();
        done.wait_at_least(2, "the read under way finished", BUDGET);
        go.bump();
        done.wait_at_least(3, "a read from after the press", BUDGET);
        let mut got = None;
        wait_until(BUDGET, || {
            got = bg.latest();
            got.is_some()
        });
        assert!(got.unwrap().volume >= 3, "only a read that started after the press is shown");
        for _ in 0..500 {
            go.bump();
        }
    }

    #[test]
    fn the_worker_parks_when_nobody_asks_and_reads_again_at_the_next_ask() {
        let reads = Arc::new(AtomicU64::new(0));
        let r = reads.clone();
        let bg = BgRadio::start_paced(Box::new(move || {
            r.fetch_add(1, Ordering::SeqCst);
            RadioSnapshot { served: true, ..RadioSnapshot::default() }
        }), Box::new(|| {})).expect("a thread");
        wait_until(BUDGET, || bg.is_parked());
        let at_rest = reads.load(Ordering::SeqCst);
        assert!(at_rest <= IDLE_ROUNDS as u64 + 2, "{at_rest} reads with nobody asking");
        assert_eq!(reads.load(Ordering::SeqCst), at_rest, "a parked worker reads nothing");
        assert!(bg.latest().is_some());
        wait_until(BUDGET, || reads.load(Ordering::SeqCst) > at_rest);
    }
}
