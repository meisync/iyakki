//! The host times every event the app is given: the longest heartbeat of each app is kept (the owner reads it to see the stalls are gone) and a
//! slow one is written to the log with the app's name (written first, 2026-12-20).
use crate::app::{Flow, UiApp};
use crate::canvas::Canvas;
use crate::cx::UiCx;
use crate::desktop::{Arrangement, MemDock, MemWallpaper};
use crate::event::UiEvent;
use crate::host::{longest_event_ms, Host};
use crate::look::Look;

struct Napper(u64);
impl UiApp for Napper {
    fn id(&self) -> &'static str {
        "slowtick-napper"
    }
    fn title(&self) -> String {
        "Napper".into()
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if matches!(ev, UiEvent::Tick) {
            // busy for that long: a heartbeat that does real work (no sleeping)
            let t = std::time::Instant::now();
            while t.elapsed() < std::time::Duration::from_millis(self.0) {
                std::hint::spin_loop();
            }
        }
        Flow::Stay
    }
    fn view(&mut self, _c: &mut dyn Canvas, _cx: &UiCx) {}
}

#[test]
fn the_longest_heartbeat_of_an_app_is_kept_by_the_host() {
    let mut h = Host::new(Napper(1), Look::default(), Arrangement::single(400, 300), Box::new(MemDock::knowing(&["slowtick-napper"])), Box::new(MemWallpaper::default()));
    assert_eq!(longest_event_ms("slowtick-napper", true), 0.0);
    h.tick(10);
    let quick = longest_event_ms("slowtick-napper", true);
    assert!((1.0..40.0).contains(&quick), "{quick}");
    h.app.0 = 80;
    h.tick(20);
    let slow = longest_event_ms("slowtick-napper", true);
    assert!(slow >= 80.0, "{slow}");
    h.app.0 = 1;
    h.tick(30);
    assert!(longest_event_ms("slowtick-napper", true) >= 80.0, "the longest stays");
}

/// An app whose heartbeat "takes" memory: the made-up probe below grows by `GROW_KB` each time it is read inside the beat.
struct Grower;
static FAKE_RSS_KB: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(200 * 1024); // flaky-ok: read and grown by the one test that installs this probe
fn fake_rss() -> u64 {
    FAKE_RSS_KB.load(std::sync::atomic::Ordering::SeqCst)
}
impl UiApp for Grower {
    fn id(&self) -> &'static str {
        "slowtick-grower"
    }
    fn title(&self) -> String {
        "Grower".into()
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if matches!(ev, UiEvent::Tick) {
            FAKE_RSS_KB.fetch_add(9 * 1024, std::sync::atomic::Ordering::SeqCst);
        }
        Flow::Stay
    }
    fn view(&mut self, _c: &mut dyn Canvas, _cx: &UiCx) {}
}

#[test]
fn the_memory_that_grows_during_an_apps_heartbeats_is_counted_for_that_app() {
    crate::host::set_memory_probe(fake_rss);
    let mut g = Host::new(Grower, Look::default(), Arrangement::single(400, 300), Box::new(MemDock::knowing(&["slowtick-grower"])), Box::new(MemWallpaper::default()));
    assert_eq!(crate::host::memory_grown_kb("slowtick-grower"), 0);
    g.tick(10);
    g.tick(20);
    g.tick(30);
    assert_eq!(crate::host::memory_grown_kb("slowtick-grower"), 27 * 1024, "three heartbeats of 9 MB each");
    // an event that is no heartbeat is not measured
    g.event(&UiEvent::Action(1));
    assert_eq!(crate::host::memory_grown_kb("slowtick-grower"), 27 * 1024);
}

#[test]
fn the_slow_line_names_the_app_the_time_the_memory_and_what_was_kept_back() {
    let l = crate::host::slow_line("tales", true, 812, 0, None);
    assert!(l.starts_with("iyakki-ui: slow tick in tales: 812 ms") && !l.contains("memory") && !l.contains("more slow"), "{l}");
    let l = crate::host::slow_line("tales", false, 60, 7, Some((412 * 1024, 38 * 1024)));
    assert!(l.starts_with("iyakki-ui: slow event in tales: 60 ms"), "{l}");
    assert!(l.ends_with("; 7 more slow ones since the last line; memory 412 MB, +38 MB during this app's heartbeats"), "{l}");
}

// F-PERF-04: the host keeps a histogram of the event times of each app, so the owner can read the p95 and the maximum of what the mouse felt,
// not only the longest one (docs/development/PERFORMANCE.md). The times are put in directly (microseconds): no spinning, no sleeping.
use crate::host::{event_stat, record_event_us, stats_line};

#[test]
fn p95_is_the_time_most_events_stayed_under_and_max_is_the_longest() {
    for _ in 0..99 {
        record_event_us("perf-p95", false, 900);
    }
    record_event_us("perf-p95", false, 120_000);
    let s = event_stat("perf-p95", false).expect("the app has events");
    assert_eq!(s.count, 100);
    assert!(s.p95_ms <= 2.0, "99 of 100 events took under 1 ms, so the p95 stays small: {}", s.p95_ms);
    assert!(s.max_ms >= 120.0, "{}", s.max_ms);
    assert!(s.p50_ms <= s.p95_ms && s.p95_ms <= s.max_ms, "{s:?}");
}

#[test]
fn a_slow_tenth_of_events_moves_the_p95_up() {
    for _ in 0..90 {
        record_event_us("perf-p95-slow", false, 1_000);
    }
    for _ in 0..10 {
        record_event_us("perf-p95-slow", false, 70_000);
    }
    let s = event_stat("perf-p95-slow", false).unwrap();
    assert!(s.p95_ms >= 64.0, "ten in a hundred events took 70 ms: {}", s.p95_ms);
    assert!(s.p95_ms <= s.max_ms + 0.001, "the p95 never goes over the longest: {s:?}");
}

#[test]
fn heartbeats_and_events_are_counted_apart_and_an_unknown_app_has_no_stat() {
    record_event_us("perf-kinds", true, 5_000);
    assert_eq!(event_stat("perf-kinds", true).unwrap().count, 1);
    assert!(event_stat("perf-kinds", false).is_none());
    assert!(event_stat("perf-nobody", false).is_none());
}

#[test]
fn the_stats_line_is_the_one_the_measurement_script_reads() {
    record_event_us("perf-line", false, 3_000);
    let l = stats_line(&event_stat("perf-line", false).unwrap());
    assert!(l.starts_with("iyakki-ui: event stats: app=perf-line events=1 p50="), "{l}");
    assert!(l.contains(" p95=") && l.contains(" max=3.0"), "{l}");
}

#[test]
fn a_stats_line_is_due_the_first_time_and_then_only_after_the_pause() {
    use crate::host::{stats_due, STATS_LINE_EVERY_MS};
    assert!(stats_due(None, 0, STATS_LINE_EVERY_MS));
    assert!(!stats_due(Some(1_000), 1_000 + STATS_LINE_EVERY_MS - 1, STATS_LINE_EVERY_MS));
    assert!(stats_due(Some(1_000), 1_000 + STATS_LINE_EVERY_MS, STATS_LINE_EVERY_MS));
    assert!(!stats_due(Some(5_000), 4_000, STATS_LINE_EVERY_MS), "a clock that went back is not a reason to write");
}
