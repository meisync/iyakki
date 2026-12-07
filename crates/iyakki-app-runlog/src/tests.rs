//! The behaviour tests of the full RUNS screen as an SDK app. Every test of the older tile (`iyakki-tile-runlog`: `src/tests.rs` and `src/jobs_tests.rs`) is
//! ported one by one onto `Host` and `MemRunLog` (the first block below, named after theirs; `formats_dates`, the timeline tests and the one about the date are in
//! the SDK's `runlog` module with the function they test); then what the SDK adds: the keys (a printable key is a filter key only after `/` or a tap on Search),
//! no key for a stop or a delete without the person's own answer, every control named inside the pane and big enough at three sizes and text 1x and 3x on every
//! screen, the source rules and golden frames. The comparison with the older tile is in `tests/parity.rs`. Not ported, and why, is in
//! docs/development/SDK-MIGRATION-RUNLOG-NOTES.md (the spinner and the sliding bar: the SDK has no animation clock; the chat's workspace strip: not RUNS).

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::runlog::{Call, Integrity, Job, JobState, RunEvent, RunLog};

use super::*;

mod edge;
mod menu;
mod more;
mod motion_rows;
mod rows;

const SIZES: [(&str, u32, u32); 3] = [("360x740", 360, 740), ("800x480", 800, 480), ("1280x720", 1280, 720)];

fn log(id: &str) -> RunLog {
    RunLog {
        id: id.into(),
        prompt: format!("task {id}"),
        events: vec![
            RunEvent::Model { text: "Reading.".into(), calls: vec![Call { name: "read_file".into(), args_text: "{\"path\":\"n.txt\"}".into() }] },
            RunEvent::Decision { name: "read_file".into(), approved: true, by: "auto".into() },
            RunEvent::ToolResult { name: "read_file".into(), ok: true, text: "line one\nline two".into() },
            RunEvent::Approval { summary: "write 3 characters to /home/amy/n.txt".into(), detail: "@@ line 1 @@\n-old\n+new".into() },
            RunEvent::Decision { name: "write_file".into(), approved: false, by: "user".into() },
            RunEvent::Hidden,
            RunEvent::Final { text: "I left the file alone.".into() },
        ],
    }
}

fn add(mem: &MemRunLog, id: &str, started: u64) {
    mem.add_run(started, "completed", None, log(id), Integrity::Verified);
}

fn add_task(mem: &MemRunLog, id: &str, started: u64, task: &str, agent: &str, row: &str) {
    mem.add_run(started, "completed", Some((task, agent, row)), log(id), Integrity::Verified);
}

const T0: u64 = 1_000_000;

fn running(id: &str, label: &str) -> Job {
    Job { id: id.into(), label: label.into(), command: "sleep 30".into(), state: JobState::Running, started_ms: T0 - 70_000, ended_ms: 0, progress: None, last_line: "started".into(), last_active_ms: T0 }
}

fn ended(id: &str, state: JobState) -> Job {
    Job { state, ended_ms: T0 - 5_000, last_active_ms: 0, ..running(id, "done job") }
}

fn app(mem: &MemRunLog) -> RunLogApp {
    RunLogApp::new(Box::new(mem.clone()))
}

fn host(mem: &MemRunLog, w: u32, h: u32) -> Host<RunLogApp> {
    Host::new(app(mem), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()))
}

fn tap(h: &mut Host<RunLogApp>, name: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn key(h: &mut Host<RunLogApp>, c: char) -> Flow {
    h.event(&UiEvent::Key(UiKey::Char(c)))
}

fn press(h: &mut Host<RunLogApp>, k: UiKey) -> Flow {
    h.event(&UiEvent::Key(k))
}

fn has_text(l: &DisplayList, part: &str) -> bool {
    l.texts().iter().any(|t| t.contains(part))
}

fn has_control(l: &DisplayList, name: &str) -> bool {
    l.a11y().iter().any(|n| n.name == name)
}

fn names(l: &DisplayList) -> Vec<String> {
    l.a11y().into_iter().map(|n| n.name).collect()
}

fn calls_of(mem: &MemRunLog, method: &str) -> usize {
    mem.calls().iter().filter(|c| c.0 == method).count()
}

fn text_color(l: &DisplayList, part: &str) -> [u8; 4] {
    l.ops.iter().find_map(|o| match o {
        Op::Text { color, text, .. } | Op::TextEx { color, text, .. } if text.contains(part) => Some(*color),
        _ => None,
    }).unwrap_or_else(|| panic!("no text with `{part}`: {:?}", l.texts()))
}

fn ids(a: &RunLogApp) -> Vec<&str> {
    a.runs().iter().map(|m| m.id.as_str()).collect()
}

/// The clock of a host that is moved on by whole steps.
struct Clock(u64);

impl Clock {
    fn tick(&mut self, h: &mut Host<RunLogApp>, ms: u64) {
        self.0 += ms;
        h.tick(self.0);
    }
}

// ---- the tests of the older tile (`src/tests.rs`), ported with the same data and the same expected words ----

#[test]
fn the_tile_lists_newest_first_opens_the_first_run_and_says_nothing_to_the_audit_log() {
    let mem = MemRunLog::new();
    add(&mem, "aaaaaaaaaaaa", 100);
    add(&mem, "bbbbbbbbbbbb", 200);
    let a = app(&mem);
    assert_eq!(ids(&a), ["bbbbbbbbbbbb", "aaaaaaaaaaaa"]);
    assert_eq!(a.integrity(), Some(&Integrity::Verified));
    assert_eq!(a.chosen(), Some("bbbbbbbbbbbb"));
    assert!(mem.audit().is_empty());
}

#[test]
fn a_broken_chain_is_flagged_loudly_and_audited_once_per_opening() {
    let mem = MemRunLog::new();
    mem.add_run(100, "completed", None, log("aaaaaaaaaaaa"), Integrity::Tampered("line 3 does not follow line 2".into()));
    let mut h = host(&mem, 1280, 700);
    assert!(matches!(h.app.integrity(), Some(Integrity::Tampered(_))));
    let a = mem.audit();
    assert_eq!(a.len(), 1);
    assert_eq!(a[0].0, "runs.tampered");
    assert!(a[0].1.starts_with("aaaaaaaaaaaa: line 3"));
    let l = h.record();
    assert!(has_text(&l, "NOT TRUSTWORTHY"));
    // drawing again opens nothing again
    h.record();
    assert_eq!(mem.audit().len(), 1);
}

#[test]
fn delete_asks_for_confirmation_then_the_port_audits_and_the_list_is_read_again() {
    let mem = MemRunLog::new();
    add(&mem, "aaaaaaaaaaaa", 100);
    add(&mem, "bbbbbbbbbbbb", 200);
    let mut h = host(&mem, 1280, 720);
    key(&mut h, 'd');
    assert!(h.app.confirming());
    key(&mut h, 'n');
    assert!(!h.app.confirming());
    assert_eq!(h.app.runs().len(), 2, "any other key cancels");
    key(&mut h, 'd');
    key(&mut h, 'y');
    assert_eq!(h.app.runs().len(), 1);
    assert_eq!(h.app.runs()[0].id, "aaaaaaaaaaaa");
    assert_eq!(h.app.status(), Some(&("Run deleted.".to_string(), true)));
    assert_eq!(mem.audit(), [("runs.delete".to_string(), "bbbbbbbbbbbb".to_string())]);
    assert!(calls_of(&mem, "list") >= 2, "the list was read again");
}

#[test]
fn a_refused_delete_says_why_and_changes_nothing() {
    let mem = MemRunLog::new();
    add(&mem, "aaaaaaaaaaaa", 100);
    mem.refuse_delete("The record is read-only.");
    let mut h = host(&mem, 1280, 720);
    key(&mut h, 'd');
    key(&mut h, 'y');
    assert_eq!(h.app.runs().len(), 1);
    assert_eq!(h.app.status(), Some(&("The record is read-only.".to_string(), false)));
    assert!(mem.audit().is_empty());
    assert!(has_text(&h.record(), "The record is read-only."), "the refusal is on the screen in words");
}

#[test]
fn up_down_and_row_clicks_choose_a_run_and_esc_leaves() {
    let mem = MemRunLog::new();
    for (id, t) in [("aaaaaaaaaaaa", 100), ("bbbbbbbbbbbb", 200), ("cccccccccccc", 300)] {
        add(&mem, id, t);
    }
    let mut h = host(&mem, 1280, 720);
    assert_eq!(h.app.chosen(), Some("cccccccccccc"));
    press(&mut h, UiKey::Down);
    assert_eq!(h.app.chosen(), Some("bbbbbbbbbbbb"));
    tap(&mut h, "task aaaaaaaaaaaa");
    assert_eq!(h.app.chosen(), Some("aaaaaaaaaaaa"));
    press(&mut h, UiKey::Down);
    assert_eq!(h.app.chosen(), Some("aaaaaaaaaaaa"), "stops at the last");
    press(&mut h, UiKey::Up);
    assert_eq!(h.app.chosen(), Some("bbbbbbbbbbbb"));
    // a page of the record: Right and Left (the SDK has no PageUp and PageDown keys)
    press(&mut h, UiKey::Right);
    assert_eq!(h.app.scroll(), 12);
    press(&mut h, UiKey::Left);
    assert_eq!(h.app.scroll(), 0);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn copy_transcript_puts_the_readable_record_on_the_clipboard() {
    let mem = MemRunLog::new();
    add(&mem, "aaaaaaaaaaaa", 100);
    let mut h = host(&mem, 1280, 720);
    assert_eq!(mem.clipboard(), None);
    key(&mut h, 'c');
    let c = mem.clipboard().unwrap();
    assert!(c.starts_with("You: task aaaaaaaaaaaa") && c.contains("Answer: I left the file alone."), "{c}");
    // the button does the same
    let mem2 = MemRunLog::new();
    add(&mem2, "aaaaaaaaaaaa", 100);
    let mut h2 = host(&mem2, 1280, 720);
    tap(&mut h2, "Copy transcript");
    assert_eq!(mem2.clipboard(), Some(h2.app.transcript()));
}

#[test]
fn the_filter_cycles_agents_then_tasks_then_all_and_the_board_links_ask_the_ide() {
    let mem = MemRunLog::new();
    add(&mem, "aaaaaaaaaaaa", 100);
    add_task(&mem, "bbbbbbbbbbbb", 200, "t1", "Agent 1", "F-APP-01");
    add_task(&mem, "cccccccccccc", 300, "t2", "Agent 2", "F-APP-02");
    let mut h = host(&mem, 1280, 720);
    assert_eq!(h.app.runs().iter().map(|m| m.task_label()).collect::<Vec<_>>(), ["Task t2 · Agent 2 · F-APP-02", "Task t1 · Agent 1 · F-APP-01", ""]);
    // the hand-off from the board: the item selects that run (whatever filter was on)
    key(&mut h, 'f');
    key(&mut h, 'f');
    assert_eq!(h.app.filter(), Some("Agent 2"));
    h.app.open_item("run:bbbbbbbbbbbb");
    assert_eq!(h.app.filter(), None);
    assert_eq!(h.app.chosen(), Some("bbbbbbbbbbbb"));
    h.app.open_item("run:nope");
    assert!(h.app.status().is_some_and(|s| !s.1));
    key(&mut h, 'f');
    assert_eq!((h.app.filter().map(str::to_string), h.app.runs().len()), (Some("Agent 1".into()), 1));
    key(&mut h, 'f');
    assert_eq!(h.app.filter(), Some("Agent 2"));
    key(&mut h, 'f');
    assert_eq!(h.app.filter(), Some("t1"));
    for _ in 0..2 {
        key(&mut h, 'f');
    }
    assert_eq!((h.app.filter().map(str::to_string), h.app.runs().len()), (None, 3));
    h.app.open_item("run:cccccccccccc");
    key(&mut h, 'g');
    assert_eq!(h.app.take_request(), Some(("ide".into(), "task:t2".into())));
    key(&mut h, 'b');
    assert_eq!(h.app.take_request(), Some(("ide".into(), "row:F-APP-02".into())));
    assert_eq!(h.app.take_request(), None, "taken once");
    h.app.open_item("run:aaaaaaaaaaaa");
    key(&mut h, 'g');
    assert_eq!(h.app.take_request(), None, "a run that is not a task's has no link");
    // the buttons do the same: Show task, Show row and the filter button with its name
    h.app.open_item("run:bbbbbbbbbbbb");
    tap(&mut h, "Show task");
    assert_eq!(h.app.take_request(), Some(("ide".into(), "task:t1".into())));
    tap(&mut h, "Show row");
    assert_eq!(h.app.take_request(), Some(("ide".into(), "row:F-APP-01".into())));
    tap(&mut h, "Filter: all");
    assert_eq!(h.app.filter(), Some("Agent 1"));
    assert!(has_control(&h.record(), "Filter: Agent 1"));
}

#[test]
fn the_empty_state_and_the_screens_fit_the_four_sizes_and_offer_the_links() {
    let mem = MemRunLog::new();
    let mut h = host(&mem, 900, 600);
    assert!(h.app.runs().is_empty() && h.app.integrity().is_none());
    assert!(has_text(&h.record(), "No agent runs yet"));
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
    let many = MemRunLog::new();
    for i in 0..6u64 {
        add_task(&many, &format!("{i:012x}"), 100 + i, &format!("t{i}"), &format!("Agent {}", i % 3 + 1), "F-APP-01");
    }
    for (w, hh) in [(1280u32, 720u32), (1920, 1080), (1024, 600), (800, 480)] {
        let mut h = host(&many, w, hh);
        let l = h.record();
        for n in l.a11y() {
            assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "{w}x{hh}: {} {:?}", n.name, n.rect);
        }
        for want in ["Show task", "Show row"] {
            assert!(has_control(&l, want), "{w}x{hh}: {want} in {:?}", names(&l));
        }
    }
}

#[test]
fn the_jobs_switch_shows_the_running_count_and_j_toggles_between_runs_and_jobs() {
    let mem = MemRunLog::new();
    add(&mem, "aaaaaaaaaaaa", 100);
    mem.set_jobs(vec![running("j1", "nap"), ended("j2", JobState::Succeeded)]);
    mem.set_now(T0);
    let mut h = host(&mem, 1280, 720);
    assert_eq!(h.app.mode(), Mode::Runs);
    key(&mut h, 'j');
    assert!(h.app.mode() == Mode::Jobs && h.app.jobs().len() == 2);
    let l = h.record();
    assert!(has_control(&l, "Jobs (1 running)"), "{:?}", names(&l));
    assert!(has_control(&l, "Stop") && has_control(&l, "Log"), "the chosen job is the running one");
    press(&mut h, UiKey::Down);
    assert!(has_control(&h.record(), "Dismiss"), "the finished one has Dismiss");
    // Esc in the jobs list leaves the app; the Runs switch and j go back
    tap(&mut h, "Runs");
    assert_eq!(h.app.mode(), Mode::Runs);
    h.app.open_item("jobs");
    assert_eq!(h.app.mode(), Mode::Jobs);
    key(&mut h, 'j');
    assert_eq!(h.app.mode(), Mode::Runs);
    tap(&mut h, "Jobs (1 running)");
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn an_empty_jobs_list_says_so_and_a_job_is_dismissed_through_the_port() {
    let mem = MemRunLog::new();
    let mut clock = Clock(0);
    let mut h = host(&mem, 1280, 720);
    h.app.open_item("jobs");
    assert!(has_text(&h.record(), "No detached jobs"));
    mem.set_jobs(vec![ended("j1", JobState::Failed(2))]);
    clock.tick(&mut h, 3000);
    tap(&mut h, "Dismiss");
    assert!(mem.calls().contains(&("dismiss_job".to_string(), "j1".to_string())), "Dismiss went to the port");
    assert!(h.app.jobs().is_empty());
}

// ---- the tests of the Jobs strip and list (`src/jobs_tests.rs`), ported ----

#[test]
fn a_job_that_ended_stays_listed_until_dismissed_and_says_how_it_ended() {
    let mem = MemRunLog::new();
    mem.set_jobs(vec![running("j1", "nap")]);
    let mut clock = Clock(0);
    let mut h = host(&mem, 1280, 720);
    h.app.open_item("jobs");
    assert!(h.app.jobs()[0].running());
    mem.set_jobs(vec![ended("j1", JobState::Stopped)]);
    clock.tick(&mut h, 1000);
    assert!(!h.app.jobs()[0].running());
    assert_eq!(h.app.jobs().len(), 1, "it stays until dismissed");
    // how a job ended is said in words
    let all = MemRunLog::new();
    all.set_jobs(vec![ended("a", JobState::Succeeded), ended("b", JobState::Failed(124)), ended("c", JobState::Failed(3)), ended("d", JobState::Stopped), ended("e", JobState::Lost)]);
    let mut h2 = host(&all, 1280, 720);
    h2.app.open_item("jobs");
    let mut seen: Vec<String> = Vec::new();
    for _ in 0..5 {
        let l = h2.record();
        seen.extend(l.texts().iter().map(|t| t.to_string()));
        press(&mut h2, UiKey::Down);
    }
    for want in ["succeeded", "timed out", "failed (exit 3)", "stopped", "lost"] {
        assert!(seen.iter().any(|x| x.starts_with(want)), "{want}: {seen:?}");
    }
}

#[test]
fn the_poll_is_paced_by_the_hosts_clock() {
    let mem = MemRunLog::new();
    let mut clock = Clock(0);
    let mut h = host(&mem, 1280, 720);
    h.app.open_item("jobs");
    assert_eq!(calls_of(&mem, "jobs"), 1, "opening the list reads at once");
    // nothing to show: every three seconds
    clock.tick(&mut h, 2999);
    assert_eq!(calls_of(&mem, "jobs"), 1);
    clock.tick(&mut h, 1);
    assert_eq!(calls_of(&mem, "jobs"), 2);
    // with a job: every second
    mem.set_jobs(vec![running("j1", "nap")]);
    clock.tick(&mut h, 3000);
    assert_eq!(calls_of(&mem, "jobs"), 3);
    clock.tick(&mut h, 999);
    assert_eq!(calls_of(&mem, "jobs"), 3);
    clock.tick(&mut h, 1);
    assert_eq!(calls_of(&mem, "jobs"), 4);
    // on the runs screen the jobs are not read at all
    key(&mut h, 'j');
    clock.tick(&mut h, 5000);
    assert_eq!(calls_of(&mem, "jobs"), 4);
}

#[test]
fn the_running_jobs_come_first_each_group_as_the_port_listed_them() {
    let mem = MemRunLog::new();
    mem.set_jobs(vec![ended("j3", JobState::Succeeded), running("j2", "b"), ended("j1", JobState::Lost), running("j0", "a")]);
    let mut h = host(&mem, 1280, 720);
    h.app.open_item("jobs");
    assert_eq!(h.app.jobs().iter().map(|j| j.id.as_str()).collect::<Vec<_>>(), ["j2", "j0", "j3", "j1"]);
}

#[test]
fn the_log_view_follows_scrolls_and_keeps_its_place() {
    let mem = MemRunLog::new();
    mem.set_jobs(vec![running("j1", "noisy")]);
    mem.set_job_log(&(1..=300).map(|i| i.to_string()).collect::<Vec<_>>().join("\n"));
    let mut clock = Clock(0);
    let mut h = host(&mem, 1280, 720);
    h.app.open_item("jobs");
    tap(&mut h, "Log");
    assert_eq!(h.app.open_log_id(), Some("j1"));
    assert!(h.app.log_text().ends_with("300") && h.app.log_following(), "it starts at the end");
    // the wheel scrolls up: no longer following, and output that arrives does not move what is being read
    h.event(&UiEvent::Wheel(5));
    assert!(!h.app.log_following());
    let before = h.app.log_scroll();
    mem.set_job_log(&(1..=400).map(|i| i.to_string()).collect::<Vec<_>>().join("\n"));
    clock.tick(&mut h, 1000);
    assert!(h.app.log_text().ends_with("400"));
    assert_eq!(h.app.log_scroll(), before + 100, "100 new lines below: the same text stays in view");
    // Follow goes back to the end
    tap(&mut h, "Follow");
    assert!(h.app.log_following());
    // keys: other keys are not taken; Esc closes the view and is used up
    key(&mut h, 'x');
    assert!(h.app.open_log_id().is_some());
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert!(h.app.open_log_id().is_none());
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back, "with no log open Esc leaves");
    // tapping the same Log button twice closes it again
    tap(&mut h, "Log");
    assert!(h.app.open_log_id().is_some());
    tap(&mut h, "Log");
    assert!(h.app.open_log_id().is_none());
}

#[test]
fn the_log_view_pages_and_follows_and_dismissing_the_job_closes_its_log() {
    let mem = MemRunLog::new();
    mem.set_jobs(vec![ended("j1", JobState::Succeeded)]);
    mem.set_job_log(&(1..=40).map(|i| i.to_string()).collect::<Vec<_>>().join("\n"));
    let mut h = host(&mem, 1280, 720);
    h.app.open_item("jobs");
    tap(&mut h, "Log");
    press(&mut h, UiKey::Left);
    assert_eq!(h.app.log_scroll(), 12);
    press(&mut h, UiKey::Right);
    assert_eq!(h.app.log_scroll(), 0);
    press(&mut h, UiKey::Left);
    tap(&mut h, "Follow");
    assert!(h.app.log_following());
    tap(&mut h, "Close");
    assert!(h.app.open_log_id().is_none());
    tap(&mut h, "Log");
    tap(&mut h, "Dismiss");
    assert!(h.app.open_log_id().is_none() && h.app.jobs().is_empty());
    // a log can be copied
    let mem2 = MemRunLog::new();
    mem2.set_jobs(vec![running("j1", "x")]);
    mem2.set_job_log("a\nb");
    let mut h2 = host(&mem2, 1280, 720);
    h2.app.open_item("jobs");
    tap(&mut h2, "Log");
    tap(&mut h2, "Copy log");
    assert_eq!(mem2.clipboard().as_deref(), Some("a\nb"));
}

#[test]
fn stop_asks_the_port_once_and_a_second_tap_does_nothing() {
    let mem = MemRunLog::new();
    mem.set_jobs(vec![running("j1", "stubborn")]);
    let mut clock = Clock(0);
    let mut h = host(&mem, 1280, 720);
    h.app.open_item("jobs");
    tap(&mut h, "Stop");
    assert_eq!(mem.stops(), ["j1"]);
    h.event(&UiEvent::Action(A_ACT));
    assert_eq!(mem.stops(), ["j1"], "asked once");
    assert_eq!(mem.audit(), [("job.stop".to_string(), "j1 stubborn".to_string())]);
    // while it stops the button says so and is off
    let l = h.record();
    assert!(has_text(&l, "Stopping…") && !has_control(&l, "Stop"), "{:?}", l.texts());
    // once the engine reports it ended, the mark goes
    mem.set_jobs(vec![ended("j1", JobState::Stopped)]);
    clock.tick(&mut h, 1000);
    assert!(!h.app.jobs()[0].running());
    assert!(has_control(&h.record(), "Dismiss"));
}

#[test]
fn the_bar_is_filled_to_the_percentage_and_a_job_without_one_shows_a_still_segment() {
    let frame = |progress: Option<f32>| {
        let mem = MemRunLog::new();
        mem.set_now(T0);
        mem.set_jobs(vec![Job { progress, ..running("j1", "indeterminate") }]);
        let mut h = host(&mem, 1280, 720);
        h.app.open_item("jobs");
        (h.record().to_text(), h.record().to_text())
    };
    let (none, none_again) = frame(None);
    let (half, _) = frame(Some(50.0));
    let (full, _) = frame(Some(100.0));
    assert_eq!(none, none_again, "it draws the same twice: nothing slides");
    assert_ne!(none, half);
    assert_ne!(half, full);
}

#[test]
fn a_quiet_running_job_is_drawn_amber_with_how_long_it_has_been_quiet_and_a_busy_one_is_not() {
    let frame = |last_active: u64| {
        let mem = MemRunLog::new();
        mem.set_now(T0);
        mem.set_jobs(vec![Job { last_active_ms: last_active, ..running("j1", "waiting") }]);
        let mut h = host(&mem, 1280, 720);
        h.app.open_item("jobs");
        h.record()
    };
    let busy = frame(T0);
    let quiet = frame(T0 - 65_000);
    assert!(!has_text(&busy, "no activity"), "{:?}", busy.texts());
    assert!(has_text(&quiet, "no activity for 1m"), "{:?}", quiet.texts());
    assert!(has_text(&quiet, "started"), "the last line is still shown: {:?}", quiet.texts());
    assert_ne!(text_color(&busy, "running ·"), text_color(&quiet, "running ·"), "a quiet job is drawn in another colour");
}

// ---- what the SDK adds ----

#[test]
fn a_printable_key_is_a_filter_key_only_after_slash_or_a_tap_on_search() {
    let mem = MemRunLog::new();
    for i in 0..3u64 {
        add(&mem, &format!("run{i}"), 100 + i);
    }
    let mut h = host(&mem, 1280, 720);
    h.record();
    // without focus the keys are commands: r reads again, the rest does nothing to the list
    let n = calls_of(&mem, "list");
    for c in ['x', 's', 'a'] {
        key(&mut h, c);
    }
    assert_eq!((calls_of(&mem, "list"), h.app.shown().len(), h.app.wants_keyboard()), (n, 3, false));
    key(&mut h, 'r');
    assert_eq!(calls_of(&mem, "list"), n + 1);
    // / puts the keys in the filter: r and d are typed, not commands
    key(&mut h, '/');
    assert!(h.app.wants_keyboard());
    for c in "task run1".chars() {
        key(&mut h, c);
    }
    assert_eq!(h.app.shown(), vec!["task run1"]);
    assert_eq!(h.app.chosen(), Some("run1"), "the run under the cursor opens as you type");
    key(&mut h, 'r');
    key(&mut h, 'd');
    assert!(!h.app.confirming() && h.app.shown().is_empty(), "d went into the filter");
    assert_eq!(calls_of(&mem, "list"), n + 1, "r did not read");
    press(&mut h, UiKey::Backspace);
    press(&mut h, UiKey::Backspace);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay, "Esc clears the filter first");
    assert_eq!(h.app.shown().len(), 3);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay, "then gives the keys back");
    assert!(!h.app.wants_keyboard());
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back, "then leaves");
    // a tap on the Search field and pasted text work too
    tap(&mut h, "Search");
    assert!(h.app.wants_keyboard());
    h.event(&UiEvent::Text("run2".into()));
    assert_eq!(h.app.shown(), vec!["task run2"]);
    assert!(has_control(&h.record(), "Clear"));
}

#[test]
fn no_key_deletes_or_stops_without_the_persons_own_answer() {
    let mem = MemRunLog::new();
    add(&mem, "aaaaaaaaaaaa", 100);
    mem.set_jobs(vec![running("j1", "nap")]);
    let mut h = host(&mem, 1280, 720);
    // runs: no letter but y after d deletes; d then anything else cancels
    for c in ['s', 'x', 'y', 'n', ' '] {
        key(&mut h, c);
    }
    for k in [UiKey::Enter, UiKey::Backspace, UiKey::Tab, UiKey::Delete] {
        press(&mut h, k);
    }
    assert_eq!(calls_of(&mem, "delete"), 0);
    key(&mut h, 'd');
    press(&mut h, UiKey::Esc);
    assert_eq!((calls_of(&mem, "delete"), h.app.confirming()), (0, false), "Esc cancels the question");
    key(&mut h, 'd');
    key(&mut h, 'Y');
    assert_eq!(calls_of(&mem, "delete"), 0, "only a lower case y deletes");
    // jobs: Stop and Dismiss are buttons only
    key(&mut h, 'j');
    for c in ['s', 'x', 'y', 'd', 'k', ' '] {
        key(&mut h, c);
    }
    for k in [UiKey::Enter, UiKey::Backspace, UiKey::Delete, UiKey::Left, UiKey::Right] {
        press(&mut h, k);
    }
    assert_eq!((mem.stops().len(), calls_of(&mem, "stop_job"), calls_of(&mem, "dismiss_job")), (0, 0, 0));
}

#[test]
fn the_delete_question_is_answered_by_two_buttons_and_nothing_else_moves_meanwhile() {
    let mem = MemRunLog::new();
    add(&mem, "aaaaaaaaaaaa", 100);
    add(&mem, "bbbbbbbbbbbb", 200);
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Delete run");
    let l = h.record();
    assert!(h.app.confirming() && has_text(&l, "Delete this run and its record?") && has_control(&l, "Delete") && has_control(&l, "Cancel"), "{:?}", names(&l));
    assert!(!has_control(&l, "Copy transcript"), "the other buttons wait for the answer");
    assert_eq!(h.app.hint(), HINT_CONFIRM);
    h.event(&UiEvent::Action(A_REFRESH));
    h.event(&UiEvent::Wheel(-3));
    assert!(h.app.confirming() && h.app.scroll() == 0);
    tap(&mut h, "Cancel");
    assert!(!h.app.confirming() && h.app.runs().len() == 2);
    tap(&mut h, "Delete run");
    tap(&mut h, "Delete");
    assert_eq!(h.app.runs().len(), 1);
    assert_eq!(mem.audit(), [("runs.delete".to_string(), "bbbbbbbbbbbb".to_string())]);
}

#[test]
fn the_wheel_and_the_buttons_scroll_a_record_that_does_not_fit_and_nothing_leaves_the_pane() {
    let mem = MemRunLog::new();
    let mut l = log("long");
    for i in 0..120 {
        l.events.push(RunEvent::Note { text: format!("note number {i}") });
    }
    mem.add_run(100, "completed", None, l, Integrity::Verified);
    let mut h = host(&mem, 800, 480);
    let before = h.record();
    assert!(has_control(&before, "Down") && has_control(&before, "Up"), "paging buttons when the record does not fit: {:?}", names(&before));
    assert!(has_text(&before, "You: task long"));
    tap(&mut h, "Down");
    assert!(h.app.scroll() > 0);
    let after = h.record();
    assert!(has_text(&after, "note number"), "{:?}", after.texts());
    h.event(&UiEvent::Wheel(2));
    h.event(&UiEvent::Wheel(-100));
    let end = h.record();
    assert!(has_text(&end, "note number 119"), "the end of the record can be reached");
    for n in end.a11y() {
        assert!(n.rect.x + n.rect.w <= 800.5 && n.rect.y + n.rect.h <= 480.5, "{} {:?}", n.name, n.rect);
    }
}

#[test]
fn a_port_that_does_not_answer_or_refuses_is_said_in_words_and_the_screen_keeps_what_it_had() {
    let mut e = Host::new(RunLogApp::empty(), Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    assert!(has_text(&e.record(), "The runs are not available now."));
    let mem = MemRunLog::new();
    add(&mem, "aaaaaaaaaaaa", 100);
    let mut h = host(&mem, 800, 480);
    mem.fail_next("the run store did not answer");
    key(&mut h, 'r');
    assert!(has_text(&h.record(), "the run store did not answer"));
    assert_eq!(h.app.runs().len(), 1, "the list it had stays");
    mem.set_jobs(vec![running("j1", "nap")]);
    mem.fail_next("the jobs did not answer");
    key(&mut h, 'j');
    assert!(has_text(&h.record(), "the jobs did not answer"));
}

#[test]
fn an_empty_prompt_still_has_a_name() {
    let mem = MemRunLog::new();
    mem.add_run(100, "completed", None, RunLog { id: "a".into(), prompt: "  ".into(), events: vec![] }, Integrity::Verified);
    let mut h = host(&mem, 800, 480);
    assert!(has_control(&h.record(), "(no request text)"));
}

#[test]
fn on_a_pane_too_short_for_both_the_list_and_the_record_a_tap_or_enter_shows_the_record_and_esc_goes_back_to_the_list() {
    let mem = MemRunLog::new();
    for i in 0..4u64 {
        add(&mem, &format!("run{i}"), 100 + i);
    }
    let mut h = host(&mem, 360, 440);
    h.text_scale = 3.0;
    let l = h.record();
    assert!(has_control(&l, "task run3") && !has_control(&l, "Copy transcript"), "the list first: {:?}", names(&l));
    press(&mut h, UiKey::Enter);
    let l = h.record();
    assert!(has_control(&l, "List") && !has_control(&l, "task run3"), "then the record, not the list (at this size the buttons that do not fit are left out; c copies): {:?}", names(&l));
    assert!(has_control(&l, "List"), "a way back for a touch screen");
    for n in l.a11y() {
        assert!(n.rect.x >= -0.5 && n.rect.x + n.rect.w <= 360.5 && n.rect.y + n.rect.h <= 440.5, "{} {:?}", n.name, n.rect);
    }
    tap(&mut h, "List");
    assert!(has_control(&h.record(), "task run3"));
    press(&mut h, UiKey::Enter);
    h.record();
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay, "Esc goes back to the list");
    assert!(has_control(&h.record(), "task run3"));
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size_on_every_screen() {
    for (_, w, h) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for screen in ["runs", "tampered", "confirm", "jobs", "job-log", "refused"] {
                    let mem = MemRunLog::demo();
                    if screen == "refused" {
                        mem.fail_next("the run store did not answer, so this sentence is long enough to need two lines on a phone");
                    }
                    let mut hst = host(&mem, w, h);
                    hst.touch = touch;
                    hst.text_scale = scale;
                    match screen {
                        "tampered" => {
                            for _ in 0..2 {
                                press(&mut hst, UiKey::Down);
                            }
                            press(&mut hst, UiKey::Enter);
                        }
                        "confirm" => {
                            press(&mut hst, UiKey::Enter);
                            key(&mut hst, 'd');
                        }
                        "jobs" | "job-log" => {
                            key(&mut hst, 'j');
                            if screen == "job-log" {
                                press(&mut hst, UiKey::Enter);
                            }
                        }
                        _ => {}
                    }
                    let l = hst.record();
                    let nodes = l.a11y();
                    assert!(has_control(&l, "Runs"), "{screen} {w}x{h} text x{scale}: the switch is there");
                    for n in nodes {
                        assert!(!n.name.is_empty(), "a control has no name at {screen} {w}x{h}, text x{scale}");
                        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= h as f32 + 0.5, "`{}` leaves the pane at {screen} {w}x{h}, text x{scale}: {:?}", n.name, n.rect);
                        if touch && matches!(n.role, Role::Button | Role::ListItem | Role::Field) {
                            assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {screen} {w}x{h}, text x{scale}", n.name, n.rect.h);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn a_big_screen_shows_the_whole_runs_screen_and_the_jobs_screen_with_their_controls() {
    let mem = MemRunLog::demo();
    let mut h = host(&mem, 1280, 720);
    let l = h.record();
    for want in ["Runs", "Jobs", "Search", "Show task", "Show row", "Copy transcript", "Delete run", "Refresh", "Filter: all"] {
        assert!(has_control(&l, want), "{want} in {:?}", names(&l));
    }
    assert!(has_text(&l, "✓ record verified (hash chain intact)"));
    assert!(has_text(&l, "2026-10-07 01:10 UTC · 1 tool call · Task t7 · Agent 1 · F-APP-01"), "{:?}", l.texts());
    key(&mut h, 'j');
    let l = h.record();
    for want in ["Runs", "Jobs (1 running)", "Log", "Stop"] {
        assert!(has_control(&l, want), "{want} in {:?}", names(&l));
    }
}

#[test]
fn id_title_hint_and_help_are_the_apps_own_words() {
    let a = app(&MemRunLog::new());
    assert_eq!((a.id(), a.title().as_str(), a.hint().as_str()), ("runlog", "Runs", HINT));
    assert_eq!(a.help().len(), HELP.len());
    assert!(!a.wants_keyboard() && a.dock_status().is_none());
}

// ---- source rules and golden frames ----

#[test]
fn no_styling_numbers_in_the_drawing_code() {
    let code = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs")).unwrap();
    let bad = iyakki_ui_sdk::lint::style_literals(&code);
    assert!(bad.is_empty(), "src/lib.rs has styling numbers; use m.size(TypeRole::..), m.gap(Space::..), m.radius(Radius::..), m.line(Line::..):\n{}", bad.join("\n"));
}

#[test]
fn the_source_keeps_the_sdk_rules_and_the_manifest_names_no_other_iyakki_crate() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let code = std::fs::read_to_string(dir.join("src/lib.rs")).unwrap();
    for bad in ["rgb(", "rgba(", "std::fs", "std::net", "std::process", "std::thread", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "\"/proc", "\"/sys", "\"/dev"] {
        assert!(!code.contains(bad), "src/lib.rs contains `{bad}`: colours come from cx.colors(), the machine only through a port");
    }
    let m = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    let mut in_deps = false;
    for l in m.lines() {
        if l.starts_with('[') {
            in_deps = l.trim() == "[dependencies]";
        } else if in_deps && l.starts_with("iyakki-") {
            assert!(l.starts_with("iyakki-ui-sdk") || l.starts_with("iyakki-sdk-tile"), "Cargo.toml [dependencies] has `{l}`");
        }
    }
    let manifest = std::fs::read_to_string(dir.join("app.toml")).unwrap();
    assert!(manifest.contains(&format!("id = \"{ID}\"")) && manifest.contains("ports = [\"runs\", \"jobs\"]"));
}

#[test]
fn the_frames_match_their_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, h) in SIZES {
        let mut frames: Vec<(&str, String)> = Vec::new();
        let mem = MemRunLog::demo();
        frames.push(("runs", host(&mem, w, h).record().to_text()));
        let mut t = host(&mem, w, h);
        for _ in 0..2 {
            press(&mut t, UiKey::Down);
        }
        frames.push(("tampered-run", t.record().to_text()));
        key(&mut t, 'd');
        frames.push(("delete-question", t.record().to_text()));
        let mut j = host(&mem, w, h);
        key(&mut j, 'j');
        frames.push(("jobs", j.record().to_text()));
        press(&mut j, UiKey::Enter);
        frames.push(("job-log", j.record().to_text()));
        frames.push(("empty", host(&MemRunLog::new(), w, h).record().to_text()));
        for (kind, got) in frames {
            let file = dir.join(format!("{kind}-{name}.txt"));
            if std::env::var("IYAKKI_GOLDEN_WRITE").is_ok_and(|v| v == "1") {
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(&file, &got).unwrap();
                continue;
            }
            let Ok(want) = std::fs::read_to_string(&file) else {
                // the first run makes the golden file; read it and commit it (a later run compares against it)
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(&file, &got).unwrap();
                eprintln!("wrote {}: read it and commit it", file.display());
                continue;
            };
            assert_eq!(got, want, "the {kind} {name} frame changed; if you meant it, delete tests/golden and run the tests once, then read the diff");
        }
    }
}

// ---- F-SDK-870: the shared scroll harness over the record of a run

#[test]
fn the_record_of_a_run_scrolls_by_wheel_trackpad() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemRunLog::new();
    let mut l = log("long");
    for i in 0..120 {
        l.events.push(RunEvent::Note { text: format!("note number {i}") });
    }
    mem.add_run(100, "completed", None, l, Integrity::Verified);
    let mut h = host(&mem, 800, 300);
    let l = h.record();
    let s = check(&mut h, &Probe::new("the record of a run", iyakki_ui_sdk::geom::Rect::new(0.0, 0.0, l.width, l.height - 80.0))).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

#[test]
fn the_preview_runs_are_three_newest_first_and_the_tampered_one_says_so_at_every_size() {
    // F-SDK-323: the browser preview serves this app over MemRunLog::demo(); the data it serves is checked here, the browser is not
    let mem = MemRunLog::demo();
    let a = app(&mem);
    assert_eq!(ids(&a), ["r1", "r2", "r3"]);
    assert_eq!(a.integrity(), Some(&Integrity::Verified));
    for (_, w, h) in SIZES {
        let mut t = host(&mem, w, h);
        press(&mut t, UiKey::Down);
        press(&mut t, UiKey::Down);
        let rec = t.record();
        assert!(has_text(&rec, "NOT TRUSTWORTHY"), "the broken chain is said at {w}x{h}");
        // a pane shorter than the whole panel gives the verdict one row only, so the reason is said where there is room for it
        if w == 1280 {
            assert!(has_text(&rec, "line 3 does not follow line 2"), "the reason is said at {w}x{h}");
        }
    }
}

#[test]
fn the_preview_jobs_show_the_running_build_and_the_finished_download() {
    let mem = MemRunLog::demo();
    for (_, w, h) in SIZES {
        let mut h2 = host(&mem, w, h);
        key(&mut h2, 'j');
        let rec = h2.record();
        assert!(has_control(&rec, "Jobs (1 running)"), "{:?}", names(&rec));
        assert!(has_text(&rec, "Build the docs"), "the running job is listed at {w}x{h}");
        // on a phone-sized pane the second job is below the fold of the list, so it is checked where both fit
        if w == 1280 {
            assert!(has_text(&rec, "Download the model"), "the finished job is listed at {w}x{h}");
        }
    }
}

/// F-SDK-7495 (F-SDK-284): the keyboard walk reaches every button and tab of RUNLOG. The key decision: the screen uses no Tab key of its own and
/// the walk is not offered while a text field is in focus, so its own letter and Enter keys still work. Added with the `wants_walk` line in `lib.rs`;
/// remove both together.
#[test]
fn the_keyboard_walk_reaches_every_button_and_tab() {
    let mem = MemRunLog::new();
    add(&mem, "aaaaaaaaaaaa", 100);
    add(&mem, "bbbbbbbbbbbb", 200);
    let mut h = host(&mem, 1280, 900);
    let frame = h.record();
    let mut names: Vec<String> = Vec::new();
    for op in &frame.ops {
        if let iyakki_ui_sdk::list::Op::Hit(_, hit) = op {
            if matches!(hit.role, iyakki_ui_sdk::canvas::Role::Button | iyakki_ui_sdk::canvas::Role::Tab) && hit.state & iyakki_ui_sdk::canvas::Hit::DISABLED == 0 && !names.contains(&hit.name) {
                names.push(hit.name.clone());
            }
        }
    }
    assert!(!names.is_empty(), "the screen has buttons");
    let mut seen: Vec<String> = Vec::new();
    for _ in 0..names.len() * 2 + 2 {
        h.event(&UiEvent::Key(UiKey::Tab));
        if let Some(n) = h.walk_name() {
            seen.push(n);
        }
    }
    for n in &names {
        assert!(seen.contains(n), "the walk never reached `{n}`; it visited {seen:?}");
    }
}
