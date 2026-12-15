//! F-SDK-328: every row of the jobs list has its own Log and Stop (or Dismiss once it ended) button, each finger-sized and answering one tap on its own
//! job. F-SDK-327: the spinner of a job that shows signs of work turns with the clock; nothing turns with reduced motion, and a quiet or ended job
//! does not turn.

use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::look::{Look, Motion};

use super::*;
use crate::bar_slide;

/// The sizes of the golden frames.
const JOB_SIZES: [(u32, u32); 3] = [(360, 740), (800, 480), (1280, 720)];

/// A running job that is busy now, a finished one and a failed one.
fn three_jobs(mem: &MemRunLog) {
    mem.set_now(T0);
    mem.set_jobs(vec![running("j1", "build the docs"), ended("j2", JobState::Succeeded), ended("j3", JobState::Failed(2))]);
}

/// The rectangles of the controls named `name`, top to bottom.
fn rects_named(l: &DisplayList, name: &str) -> Vec<Rect> {
    let mut v: Vec<Rect> = l.ops.iter().filter_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some(*r) } else { None }).collect();
    v.sort_by(|a, b| a.y.total_cmp(&b.y));
    v
}

fn tap_rect(h: &mut Host<RunLogApp>, r: Rect) {
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn host_with(mem: &MemRunLog, look: Look, w: u32, h: u32) -> Host<RunLogApp> {
    Host::new(app(mem), look, Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn calm() -> Look {
    let mut look = Look::default();
    look.motion = Motion::Reduced;
    look
}

fn dismissed(mem: &MemRunLog) -> Vec<String> {
    mem.calls().into_iter().filter(|c| c.0 == "dismiss_job").map(|c| c.1).collect()
}

#[test]
fn every_job_row_has_its_own_log_and_stop_or_dismiss_and_each_is_finger_sized_at_three_sizes() {
    for (w, h) in JOB_SIZES {
        let mem = MemRunLog::new();
        three_jobs(&mem);
        let mut ho = host(&mem, w, h);
        ho.touch = true;
        ho.app.open_item("jobs");
        let l = ho.record();
        let (logs, stops, dismisses) = (rects_named(&l, "Log"), rects_named(&l, "Stop"), rects_named(&l, "Dismiss"));
        assert_eq!(logs.len(), 3, "one Log button per row at {w}x{h}");
        assert_eq!(stops.len(), 1, "the running row has Stop at {w}x{h}");
        assert_eq!(dismisses.len(), 2, "each ended row has Dismiss at {w}x{h}");
        for r in logs.iter().chain(&stops).chain(&dismisses) {
            assert!(r.h >= 44.0, "a row button is {} px high at {w}x{h}; a finger needs 44", r.h);
        }
    }
}

#[test]
fn a_tap_on_a_rows_button_acts_on_that_job_and_only_once() {
    let mem = MemRunLog::new();
    three_jobs(&mem);
    let mut h = host(&mem, 1280, 720);
    h.touch = true;
    h.app.open_item("jobs");
    // the second row is the ended job j2: its Dismiss removes j2 and nothing else
    let dismiss = rects_named(&h.record(), "Dismiss");
    tap_rect(&mut h, dismiss[0]);
    assert_eq!(dismissed(&mem), ["j2"], "one tap, one dismiss, on the row tapped");
    assert_eq!(h.app.jobs().iter().map(|j| j.id.as_str()).collect::<Vec<_>>(), ["j1", "j3"]);
    // Log on the running row opens its log
    let logs = rects_named(&h.record(), "Log");
    tap_rect(&mut h, logs[0]);
    assert_eq!(h.app.open_log_id(), Some("j1"));
    // Stop on the running row asks for the stop once
    let stop = rects_named(&h.record(), "Stop");
    tap_rect(&mut h, stop[0]);
    assert_eq!(mem.stops(), ["j1"], "one tap, one stop");
}

#[test]
fn the_spinner_of_a_running_job_turns_with_the_clock() {
    let mem = MemRunLog::new();
    three_jobs(&mem);
    let mut h = host(&mem, 1280, 720);
    h.app.open_item("jobs");
    h.tick(1000);
    let first = h.record().to_text();
    assert_eq!(first, h.record().to_text(), "the same clock draws the same frame");
    h.tick(1125);
    assert_ne!(first, h.record().to_text(), "a quarter of a second later the spinner has turned");
}

#[test]
fn nothing_turns_when_reduced_motion_is_on() {
    let mem = MemRunLog::new();
    three_jobs(&mem);
    let mut h = host_with(&mem, calm(), 1280, 720);
    h.app.open_item("jobs");
    h.tick(1000);
    let first = h.record().to_text();
    h.tick(1125);
    assert_eq!(first, h.record().to_text(), "reduced motion: the spinner stays where it is");
}

#[test]
fn a_quiet_or_ended_job_does_not_turn() {
    // a running job that has shown no sign of work for a long time is amber and still
    let quiet = MemRunLog::new();
    quiet.set_now(T0);
    quiet.set_jobs(vec![Job { last_active_ms: T0 - 60_000, ..running("j1", "waiting") }]);
    let mut h = host(&quiet, 1280, 720);
    h.app.open_item("jobs");
    h.tick(1000);
    let first = h.record().to_text();
    h.tick(1125);
    assert_eq!(first, h.record().to_text(), "a quiet job does not turn");
    // an ended job does not turn either
    let done = MemRunLog::new();
    done.set_now(T0);
    done.set_jobs(vec![ended("j1", JobState::Succeeded)]);
    let mut h = host(&done, 1280, 720);
    h.app.open_item("jobs");
    h.tick(1000);
    let first = h.record().to_text();
    h.tick(1125);
    assert_eq!(first, h.record().to_text(), "an ended job does not turn");
}

#[test]
fn the_bar_without_a_percentage_slides_along_its_track_and_stays_inside_it() {
    let (track, seg) = (300.0, 90.0);
    assert_eq!(bar_slide(0, track, seg), 0.0, "it starts at the left end");
    assert_ne!(bar_slide(0, track, seg), bar_slide(400, track, seg), "a little later it has moved");
    for ms in (0..5000).step_by(37) {
        let x = bar_slide(ms, track, seg);
        assert!((0.0..=track - seg).contains(&x), "the segment is at {x} at {ms} ms, outside its track");
    }
}

#[test]
fn only_a_running_job_on_the_jobs_list_asks_for_frames() {
    let mem = MemRunLog::new();
    mem.set_now(T0);
    mem.set_jobs(vec![ended("j1", JobState::Succeeded)]);
    let mut h = host(&mem, 1280, 720);
    h.app.open_item("jobs");
    assert!(!h.wants_frames(), "an ended job needs no frame");
    mem.set_jobs(vec![running("j2", "nap")]);
    h.app.open_item("jobs");
    assert!(h.wants_frames(), "a running job asks for frames");
    key(&mut h, 'j');
    assert!(!h.wants_frames(), "on the runs there is nothing that moves");
}
