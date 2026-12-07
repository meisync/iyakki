//! F-SDK-328, the row buttons of the jobs list, the cases the older tests did not pin: a button on the second row acts on the second job and
//! moves the cursor there, the Log buttons open and replace one another, and a Dismiss on an ended row removes only that job. Each press is a tap
//! on the button's own rectangle (no action number is needed), as a person presses it. Ported from the unmerged lane-b2 branch and adapted to the
//! row buttons of the current `ListView` (`Item::with_buttons`, `take_button`).

use iyakki_ui_sdk::geom::Rect;

use super::*;

/// The rectangles of the controls named `name`, top to bottom.
fn rects_named(l: &DisplayList, name: &str) -> Vec<Rect> {
    let mut v: Vec<Rect> = l.ops.iter().filter_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some(*r) } else { None }).collect();
    v.sort_by(|a, b| a.y.total_cmp(&b.y));
    v
}

/// One tap on the middle of `r`.
fn tap_rect(h: &mut Host<RunLogApp>, r: Rect) {
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

/// A jobs screen at 1280x720 with the given jobs, opened on the Jobs list.
fn jobs_host(mem: &MemRunLog, jobs: Vec<Job>) -> Host<RunLogApp> {
    mem.set_now(T0);
    mem.set_jobs(jobs);
    let mut h = host(mem, 1280, 720);
    h.app.open_item("jobs");
    h
}

#[test]
fn stop_on_the_second_row_stops_the_second_job_and_moves_the_cursor_there() {
    let mem = MemRunLog::new();
    let mut h = jobs_host(&mem, vec![running("j1", "first"), running("j2", "second")]);
    let stops = rects_named(&h.record(), "Stop");
    assert_eq!(stops.len(), 2, "each running row has its own Stop");
    tap_rect(&mut h, stops[1]);
    assert_eq!(mem.stops(), ["j2"], "the row's own job, not the one under the cursor");
    assert_eq!(h.app.chosen_job(), Some("j2"), "the tapped row becomes the cursor row");
    // the card of the job being stopped has Log only, so one Stop is left and it is the first job's
    let l = h.record();
    assert_eq!(rects_named(&l, "Stop").len(), 1, "only the first job's card has Stop now: {:?}", names(&l));
    assert!(has_text(&l, "Stopping…"));
}

#[test]
fn log_on_a_row_opens_that_jobs_log_and_another_rows_log_replaces_it() {
    let mem = MemRunLog::new();
    mem.set_job_log("one\ntwo");
    let mut h = jobs_host(&mem, vec![running("j1", "first"), ended("j2", JobState::Succeeded)]);
    let logs = rects_named(&h.record(), "Log");
    assert_eq!(logs.len(), 2, "a Log on each row");
    tap_rect(&mut h, logs[1]);
    assert_eq!(h.app.open_log_id(), Some("j2"));
    assert_eq!(h.app.chosen_job(), Some("j2"));
    let logs = rects_named(&h.record(), "Log");
    tap_rect(&mut h, logs[0]);
    assert_eq!(h.app.open_log_id(), Some("j1"), "the other row's log replaces the first");
}

#[test]
fn dismiss_on_an_ended_row_removes_only_that_job() {
    let mem = MemRunLog::new();
    let mut h = jobs_host(&mem, vec![running("j1", "first"), ended("j2", JobState::Succeeded)]);
    let dismiss = rects_named(&h.record(), "Dismiss");
    assert_eq!(dismiss.len(), 1, "only the ended row has Dismiss");
    tap_rect(&mut h, dismiss[0]);
    let calls: Vec<String> = mem.calls().into_iter().filter(|c| c.0 == "dismiss_job").map(|c| c.1).collect();
    assert_eq!(calls, ["j2"], "one tap, one dismiss, on the row tapped");
    assert_eq!(h.app.jobs().iter().map(|j| j.id.as_str()).collect::<Vec<_>>(), ["j1"]);
}
