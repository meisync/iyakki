//! F-SDK-9012 (real run, 2026-12-20): the host's memory share of an app's heartbeats against the REAL resident memory of this very process.
//! Its own test program (the probe is set once per process, the unit tests set a made-up one). The probe asks `ps` for this process's resident
//! kB (works on macOS and Linux); the app's heartbeat really allocates and touches 96 MB, so the resident memory really grows. Not the
//! device: this proves the arithmetic against a real process; the line on the Lenovo is still to be read.
//! To remove: delete this file.
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::host::{memory_grown_kb, set_memory_probe, Host};
use iyakki_ui_sdk::look::Look;

/// The resident memory of this process in kB, read from the system (`ps -o rss=`), 0 when it cannot be read.
fn real_rss_kb() -> u64 {
    let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output();
    out.ok().and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse().ok()).unwrap_or(0)
}

/// An app whose heartbeat holds 96 MB it has really written to.
struct Hog(Vec<Vec<u8>>);
impl UiApp for Hog {
    fn id(&self) -> &'static str {
        "realmem-hog"
    }
    fn title(&self) -> String {
        "Hog".into()
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if matches!(ev, UiEvent::Tick) {
            // every byte is written (non-zero), so the pages are really resident
            self.0.push((0..96 * 1024 * 1024usize).map(|i| (i % 255 + 1) as u8).collect());
        }
        Flow::Stay
    }
    fn view(&mut self, _c: &mut dyn Canvas, _cx: &UiCx) {}
}

#[test]
fn the_memory_a_heartbeat_really_takes_is_counted_for_the_app_from_the_real_process_memory() {
    assert!(real_rss_kb() > 1024, "ps could not read this process's memory");
    set_memory_probe(real_rss_kb);
    let mut h = Host::new(Hog(Vec::new()), Look::default(), Arrangement::single(400, 300), Box::new(MemDock::knowing(&["realmem-hog"])), Box::new(MemWallpaper::default()));
    assert_eq!(memory_grown_kb("realmem-hog"), 0);
    h.tick(10);
    let grown = memory_grown_kb("realmem-hog");
    // 96 MB written: the real resident memory grew by about that much (allow the system's own rounding and page compression)
    assert!(grown >= 80 * 1024, "the heartbeat took 96 MB but the share is {grown} kB");
    assert!(grown <= 160 * 1024, "the share {grown} kB is far more than the 96 MB taken");
    // an event that is no heartbeat is not measured
    h.event(&UiEvent::Action(1));
    assert_eq!(memory_grown_kb("realmem-hog"), grown);
    drop(h);
}
