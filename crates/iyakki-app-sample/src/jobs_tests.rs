//! F-SDK-9303 (lane Y4, 2026-12-02): the Jobs pane of SAMPLE: an embedded `JobsView` over the SDK's in-memory run-log port, driven through the SDK host
//! with taps, keys and a clock. Written before the pane (red first). The core-backed port is the RUNS app's (`runlog_sdk.rs` in iyakki-apps).
//! HOW TO REMOVE: delete this file, the `mod jobs_tests;` line and the Jobs pane of lib.rs.

use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::Phase;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::runlog::{MemRunLog, RunLogPort};

use super::*;

fn host(m: MemRunLog) -> Host<SampleApp> {
    Host::new(SampleApp::new().with_jobs(Box::new(m)), Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn centre(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { hit.name.starts_with(name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()))
}

fn tap(h: &mut Host<SampleApp>, name: &str) {
    let l = h.record();
    let (x, y) = centre(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

#[test]
fn the_app_has_a_jobs_tab_only_when_the_host_gave_it_a_port() {
    let mut plain = Host::new(SampleApp::new(), Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    assert!(!plain.record().a11y().iter().any(|n| n.name == "Jobs"));
    let mut h = host(MemRunLog::demo());
    assert!(h.record().a11y().iter().any(|n| n.name == "Jobs" && n.role == iyakki_ui_sdk::canvas::Role::Tab));
}

#[test]
fn the_jobs_tab_lists_the_jobs_opens_a_log_and_escape_closes_the_log_first_and_then_goes_back_to_the_notes() {
    let mem = MemRunLog::demo();
    let mut h = host(mem.clone());
    h.record();
    tap(&mut h, "Jobs");
    assert_eq!(h.app.pane, Pane::Jobs);
    h.tick(10);
    let l = h.record();
    let first = mem.clone().jobs().unwrap().first().expect("the demo has jobs").label.clone();
    assert!(l.texts().iter().any(|t| t.contains(&first)), "{:?}", l.texts());
    tap(&mut h, "Log");
    assert!(h.app.jobs().unwrap().open_log().is_some(), "Log opened a job's log");
    h.event(&UiEvent::Key(UiKey::Esc));
    assert!(h.app.jobs().unwrap().open_log().is_none() && h.app.pane == Pane::Jobs, "the first Esc closes the log only");
    h.event(&UiEvent::Key(UiKey::Esc));
    assert_eq!(h.app.pane, Pane::Notes);
}
