//! F-SDK-3021 (added 2026-12-02): the Board tab, the runs in lanes by status (the lanes of the old tile) with a flow filter. To remove the feature: delete this
//! file, its `mod` line in lib.rs and the code marked F-SDK-3021. Written first and seen to fail before the code existed (TDD-RULE.md).

use iyakki_ui_sdk::flows::{MemFlows, RunRow, RunStatus};
use iyakki_ui_sdk::event::UiKey;

use super::slice_tests::{has_control, has_text, host, key, press, tap};

/// The index of a text in the order the screen draws it (the order of the lanes and of the runs in them).
fn at(l: &iyakki_ui_sdk::list::DisplayList, part: &str) -> usize {
    l.texts().iter().position(|t| t.contains(part)).unwrap_or_else(|| panic!("no text with {part}: {:?}", l.texts()))
}

#[test]
fn the_board_tab_shows_the_runs_in_five_lanes_by_status_with_the_count_of_each() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 1280, 720);
    assert!(has_control(&h.record(), "Board"), "a third tab");
    tap(&mut h, "Board");
    assert_eq!(h.app.tab(), "Board");
    let l = h.record();
    for lane in ["Scheduled · 0", "Running · 0", "Needs you · 1", "Failed · 1", "Done · 1"] {
        assert!(has_text(&l, lane), "{lane}: {:?}", l.texts());
    }
    // the lanes are in the old tile's order and each run sits under its own lane's heading
    assert!(at(&l, "Needs you") < at(&l, "run1") && at(&l, "run1") < at(&l, "Failed"));
    assert!(at(&l, "Failed") < at(&l, "run2") && at(&l, "run2") < at(&l, "Done"));
    assert!(at(&l, "Done") < at(&l, "run3"));
}

#[test]
fn a_run_of_each_waiting_and_going_status_lands_in_the_lane_of_its_status_and_newest_stays_first() {
    let mem = MemFlows::demo();
    let mut rows = vec![
        RunRow::new("q1", "f1", "Morning report", RunStatus::Queued, "now"),
        RunRow::new("r1", "f1", "Morning report", RunStatus::Retrying, "now"),
        RunRow::new("r2", "f2", "Backup the notes", RunStatus::Running, "1m ago"),
        RunRow::new("c1", "f2", "Backup the notes", RunStatus::Cancelled, "1h ago"),
    ];
    rows.extend(mem_runs(&mem));
    mem.set_runs(rows);
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Board");
    let l = h.record();
    for lane in ["Scheduled · 1", "Running · 2", "Needs you · 1", "Failed · 1", "Done · 2"] {
        assert!(has_text(&l, lane), "{lane}: {:?}", l.texts());
    }
    assert!(at(&l, "r1") < at(&l, "r2"), "the order the port gave inside a lane");
    assert!(at(&l, "Done") < at(&l, "run3") && at(&l, "Done") < at(&l, "c1"));
}

fn mem_runs(mem: &MemFlows) -> Vec<RunRow> {
    // the demo's own three runs, read through the port the way the app does
    use iyakki_ui_sdk::flows::FlowsPort;
    let mut m = mem.clone();
    m.runs(None).unwrap()
}

#[test]
fn a_tap_on_a_run_of_the_board_opens_it_and_back_returns_to_the_board() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Board");
    tap(&mut h, "run2 · Morning report");
    assert_eq!(h.app.open_run(), Some("run2"));
    tap(&mut h, "Back");
    assert_eq!(h.app.tab(), "Board", "the person comes back to the tab they left");
}

#[test]
fn the_flow_button_picks_one_flow_after_another_and_the_board_shows_only_its_runs() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Board");
    assert!(has_control(&h.record(), "Flow: all flows"));
    tap(&mut h, "Flow: all flows");
    let l = h.record();
    assert!(has_control(&l, "Flow: Morning report"), "{:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>());
    assert!(has_text(&l, "run1") && has_text(&l, "run2") && !has_text(&l, "run3"), "{:?}", l.texts());
    assert!(has_text(&l, "Needs you · 1") && has_text(&l, "Done · 0"), "the counts follow the filter");
    tap(&mut h, "Flow: Morning report");
    let l = h.record();
    assert!(has_control(&l, "Flow: Backup the notes") && has_text(&l, "run3") && !has_text(&l, "run1"), "{:?}", l.texts());
    tap(&mut h, "Flow: Backup the notes");
    assert!(has_control(&h.record(), "Flow: all flows"), "round the end back to all");
    assert!(has_text(&h.record(), "run1") && has_text(&h.record(), "run3"));
    // the other tabs are untouched by looking at the board
    key(&mut h, 'r');
    press(&mut h, UiKey::Left);
    assert_eq!(h.app.tab(), "Runs");
}
