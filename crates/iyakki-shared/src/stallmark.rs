//! UI stall diagnostic (KI-37990): the draw loop of the shell times each of its rounds; a round of 500 ms or more writes ONE line (log and audit) that names the
//! cause: the port calls that ran on the draw thread during the round and took 100 ms or more, each marked with a [`scope`]. A round with no marked slow call says so
//! ("unlabelled"), which itself tells the next run that the time went into drawing, the screen write or an app's own work. Nothing here sends or reads anything:
//! it only measures time. The line is read from `dev logs --system` (the log) and the audit log (`ui.stall`).

use std::sync::{Arc, Mutex, OnceLock};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

/// A round of the draw loop at least this long is a stall.
pub const STALL_MS: u64 = 500;
/// A marked call at least this long is named in the stall line.
pub const SLOW_CALL_MS: u64 = 100;
const KEEP: usize = 32;

type Slow = Vec<(ThreadId, String, u64)>;

fn slow() -> &'static Mutex<Slow> {
    static S: OnceLock<Mutex<Slow>> = OnceLock::new();
    S.get_or_init(Default::default)
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Marks a port call on the draw thread; when it ends and took at least the minimum, it is remembered for the stall line of the round it ran in.
pub struct Scope<'a> {
    label: &'a str,
    /// A second part of the name (the method of a call), joined with a dot; empty for a plain label.
    method: &'a str,
    start: Instant,
    min: Duration,
}

/// Mark the call `label` (a short dotted name such as `lab.catalogue`) until the returned guard is dropped.
pub fn scope(label: &'static str) -> Scope<'static> {
    scope_min(label, Duration::from_millis(SLOW_CALL_MS))
}

/// [`scope`] with another minimum (tests).
pub fn scope_min(label: &'static str, min: Duration) -> Scope<'static> {
    Scope { label, method: "", start: Instant::now(), min }
}

/// KI-45901: marks one call of the connection to the core, named `rpc.<Interface>.<method>`, so a stall that waited for the core (or for the
/// connection another call held) names the call and not "unlabelled".
pub fn rpc_scope<'a>(iface: &'a str, method: &'a str) -> Scope<'a> {
    Scope { label: iface, method, start: Instant::now(), min: Duration::from_millis(SLOW_CALL_MS) }
}

impl Drop for Scope<'_> {
    fn drop(&mut self) {
        let took = self.start.elapsed();
        if took >= self.min {
            let mut s = lock(slow());
            if s.len() >= KEEP {
                s.remove(0);
            }
            let name = if self.method.is_empty() { self.label.to_string() } else { format!("rpc.{}.{}", self.label, self.method) };
            s.push((std::thread::current().id(), name, took.as_millis() as u64));
        }
    }
}

/// The words of a stall: the round's length and what took the time.
pub fn stall_line<S: AsRef<str>>(total_ms: u64, calls: &[(S, u64)]) -> String {
    if calls.is_empty() {
        return format!("ui stall {total_ms} ms; cause: unlabelled (no marked port call took {SLOW_CALL_MS} ms; the time went into drawing, the screen write or an app's own work)");
    }
    let list: Vec<String> = calls.iter().map(|(l, ms)| format!("{} {ms} ms", l.as_ref())).collect();
    format!("ui stall {total_ms} ms; cause: {}", list.join(", "))
}

type Sink = Arc<dyn Fn(&str) + Send + Sync>;

fn sink() -> &'static Mutex<Option<Sink>> {
    static S: OnceLock<Mutex<Option<Sink>>> = OnceLock::new();
    S.get_or_init(Default::default)
}

/// Where a stall line goes besides the log (the shell sets the audit log here).
pub fn set_sink(f: Option<Sink>) {
    *lock(sink()) = f;
}

/// One round of the draw loop. Dropping it ends the round: a stall writes its line.
pub struct LoopWatch {
    start: Instant,
    limit: Duration,
    me: ThreadId,
}

impl LoopWatch {
    pub fn begin() -> LoopWatch {
        LoopWatch::begin_with(Duration::from_millis(STALL_MS))
    }

    /// [`LoopWatch::begin`] with another limit (tests).
    pub fn begin_with(limit: Duration) -> LoopWatch {
        let me = std::thread::current().id();
        lock(slow()).retain(|(t, _, _)| *t != me);
        LoopWatch { start: Instant::now(), limit, me }
    }
}

impl Drop for LoopWatch {
    fn drop(&mut self) {
        let took = self.start.elapsed();
        let mine: Vec<(String, u64)> = {
            let mut s = lock(slow());
            let m = s.iter().filter(|(t, _, _)| *t == self.me).map(|(_, l, ms)| (l.clone(), *ms)).collect();
            s.retain(|(t, _, _)| *t != self.me);
            m
        };
        if took < self.limit {
            return;
        }
        let line = stall_line(took.as_millis() as u64, &mine);
        log::warn!("shell: {line}");
        let f = lock(sink()).clone();
        if let Some(f) = f {
            f(&line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sink is global: the tests that set it run one after the other.
    fn serial() -> std::sync::MutexGuard<'static, ()> {
        static L: Mutex<()> = Mutex::new(());
        L.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn collect() -> Arc<Mutex<Vec<String>>> {
        let got: Arc<Mutex<Vec<String>>> = Default::default();
        let g = got.clone();
        set_sink(Some(Arc::new(move |l| lock(&g).push(l.to_string()))));
        got
    }

    #[test]
    fn a_slow_round_names_the_port_call_that_was_in_flight() {
        let _s = serial();
        let got = collect();
        {
            let _round = LoopWatch::begin_with(Duration::from_millis(30));
            let _call = scope_min("lab.refresh_models", Duration::from_millis(10));
            std::thread::sleep(Duration::from_millis(60)); // flaky-ok: the slow round is what the watch measures, so the round itself must take that long (no wait for another thread)
        }
        set_sink(None);
        let lines = lock(&got).clone();
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].starts_with("ui stall ") && lines[0].contains("cause: lab.refresh_models "), "{}", lines[0]);
    }

    #[test]
    fn a_slow_round_with_no_marked_call_says_unlabelled_and_a_fast_round_writes_nothing() {
        let _s = serial();
        let got = collect();
        {
            let _round = LoopWatch::begin_with(Duration::from_millis(30));
            std::thread::sleep(Duration::from_millis(50)); // flaky-ok: the slow round is what the watch measures, so the round itself must take that long (no wait for another thread)
        }
        {
            let _round = LoopWatch::begin_with(Duration::from_millis(500));
            let _quick = scope_min("lab.catalogue", Duration::from_millis(1));
        }
        set_sink(None);
        let lines = lock(&got).clone();
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].contains("cause: unlabelled"), "{}", lines[0]);
    }

    #[test]
    fn calls_of_another_thread_and_of_an_earlier_round_are_not_blamed() {
        let _s = serial();
        let got = collect();
        std::thread::spawn(|| {
            let _w = scope_min("worker.call", Duration::from_millis(0));
        })
        .join()
        .unwrap();
        {
            let _earlier = scope_min("old.call", Duration::from_millis(0));
        }
        {
            let _round = LoopWatch::begin_with(Duration::from_millis(20));
            std::thread::sleep(Duration::from_millis(40)); // flaky-ok: the slow round is what the watch measures, so the round itself must take that long (no wait for another thread)
        }
        set_sink(None);
        let lines = lock(&got).clone();
        assert_eq!(lines.len(), 1);
        assert!(!lines[0].contains("worker.call") && !lines[0].contains("old.call"), "{}", lines[0]);
    }

    #[test]
    fn a_slow_call_of_the_core_is_named_with_its_interface_and_method() {
        let _s = serial();
        let got = collect();
        {
            let _round = LoopWatch::begin_with(Duration::ZERO);
            let mut c = rpc_scope("LessonHost", "write_lesson");
            c.min = Duration::ZERO;
        }
        set_sink(None);
        let lines = lock(&got).clone();
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].contains("cause: rpc.LessonHost.write_lesson "), "{}", lines[0]);
    }

    #[test]
    fn the_line_lists_every_slow_call_in_order() {
        assert_eq!(stall_line(812, &[("a.b", 600), ("c.d", 150)]), "ui stall 812 ms; cause: a.b 600 ms, c.d 150 ms");
    }
}
