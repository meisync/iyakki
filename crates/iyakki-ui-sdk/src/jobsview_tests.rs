// Tests of `JobsView` (F-SDK-331), written before the component: the strip of detached jobs over a `RunLogPort`.
use crate::event::UiKey;
use crate::geom::Rect;
use crate::jobsview::*;
use crate::list::Op;
use crate::runlog::{MemRunLog, RunLogPort};
use crate::widgetcheck_tests::{hits, record};

const BASE: u32 = 5000;

fn view(mem: &MemRunLog) -> JobsView {
    JobsView::new(Box::new(mem.clone()), BASE)
}

fn draw(v: &mut JobsView) -> crate::list::DisplayList {
    record(500.0, 400.0, false, 1.0, &mut |c, th, m, r| v.draw(c, th, m, Rect::new(r.x, r.y, r.w, r.h)))
}

/// The action of the first button whose name contains `label`.
fn button(v: &mut JobsView, label: &str) -> u32 {
    let l = draw(v);
    hits(&l).into_iter().find(|(_, h)| h.name.contains(label)).map(|(_, h)| h.action).unwrap_or_else(|| panic!("no control named {label}: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()))
}

#[test]
fn the_first_tick_reads_the_jobs_running_ones_first_and_names_each_with_its_state() {
    let mem = MemRunLog::demo();
    let mut v = view(&mem);
    v.tick(0);
    let ids: Vec<&str> = v.jobs().iter().map(|j| j.id.as_str()).collect();
    assert_eq!(ids, ["j1", "j2"], "the running job leads");
    let l = draw(&mut v);
    let t = l.texts();
    assert!(t.contains(&"Build the docs") && t.contains(&"Download the model"), "{t:?}");
}

#[test]
fn the_jobs_are_read_again_only_when_due_a_second_with_work_and_three_with_none() {
    let mem = MemRunLog::demo();
    let mut v = view(&mem);
    let reads = |m: &MemRunLog| m.calls().iter().filter(|c| c.0 == "jobs").count();
    v.tick(0);
    v.tick(500);
    assert_eq!(reads(&mem), 1, "not due yet");
    v.tick(1000);
    assert_eq!(reads(&mem), 2, "a second later with jobs on the list");
    mem.set_jobs(vec![]);
    v.tick(2000);
    assert_eq!(reads(&mem), 3);
    v.tick(4999);
    assert_eq!(reads(&mem), 3, "with nothing to show it waits three seconds");
    v.tick(5000);
    assert_eq!(reads(&mem), 4);
}

#[test]
fn stop_on_a_running_job_asks_the_port_once_and_dismiss_on_an_ended_one_removes_it() {
    let mem = MemRunLog::demo();
    let mut v = view(&mem);
    v.tick(0);
    let stop = button(&mut v, "Stop");
    assert!(v.action(stop));
    v.action(stop);
    assert_eq!(mem.stops(), ["j1"], "one stop however often it is tapped");
    // the ended job is dismissed: choose it, then its Dismiss button
    mem.set_jobs(vec![mem_job("j2")]);
    v.tick(2000);
    let d = button(&mut v, "Dismiss");
    assert!(v.action(d));
    assert!(mem.calls().iter().any(|c| c.0 == "dismiss_job" && c.1 == "j2"), "{:?}", mem.calls());
}

fn mem_job(id: &str) -> crate::runlog::Job {
    MemRunLog::demo().jobs().unwrap().into_iter().find(|j| j.id == id).unwrap()
}

#[test]
fn log_opens_the_tail_of_the_chosen_jobs_output_and_a_second_tap_or_escape_closes_it() {
    let mem = MemRunLog::demo();
    let mut v = view(&mem);
    v.tick(0);
    assert_eq!(v.open_log(), None);
    let log = button(&mut v, "Log");
    v.action(log);
    assert_eq!(v.open_log(), Some("j1"));
    assert_eq!(v.log_lines(), ["page 1 of 30", "page 2 of 30", "page 12 of 30"]);
    assert!(draw(&mut v).texts().contains(&"page 12 of 30"), "the log is drawn under the list");
    assert!(v.key(UiKey::Esc), "Esc closes the log and is used up");
    assert_eq!(v.open_log(), None);
    assert!(!v.key(UiKey::Esc), "with no log open Esc is not the view's");
}

#[test]
fn a_port_that_fails_is_said_in_its_own_sentence_and_no_jobs_say_so() {
    let mem = MemRunLog::new();
    let mut v = view(&mem);
    v.tick(0);
    assert!(draw(&mut v).texts().iter().any(|t| t.contains("No detached jobs")), "{:?}", draw(&mut v).texts());
    mem.fail_next("The jobs could not be read.");
    v.tick(10_000);
    assert_eq!(v.status(), Some("The jobs could not be read."));
    assert!(draw(&mut v).ops.iter().any(|o| matches!(o, Op::Text { text, .. } if text == "The jobs could not be read.")));
}

#[test]
fn the_view_takes_the_port_it_is_given_and_nothing_else() {
    // the same view works over any `RunLogPort`: a bare in-memory one
    let mut p: Box<dyn RunLogPort> = Box::new(MemRunLog::demo());
    assert_eq!(p.jobs().unwrap().len(), 2);
    let mut v = JobsView::new(p, 7000);
    v.tick(0);
    assert_eq!(v.jobs().len(), 2);
}
