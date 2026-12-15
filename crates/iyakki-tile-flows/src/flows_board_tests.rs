//! Tests of the runs board: which lane a run status goes to, the order of the cards, the flow filter, the search box, and the
//! child runs that stay off the board. The runs are set directly on the tile; no engine and no clock.

use std::sync::Arc;

use super::*;
use crate::fake::{quiet_app, FakePort};
use iyakki_flow::model::{RunStatus, RunSummary};

fn run(id: &str, flow: &str, status: RunStatus) -> RunSummary {
    RunSummary {
        id: id.into(),
        flow_id: flow.into(),
        flow_name: format!("Flow {flow}"),
        version: 1,
        status,
        trigger: "manual".into(),
        created_ms: 0,
        scheduled_ms: None,
        started_ms: 0,
        ended_ms: 0,
        nodes_done: 0,
        nodes_total: 0,
        error: String::new(),
        blocked: String::new(),
        cards: 0,
        rev: 0,
        parent: None,
    }
}

fn app_with_runs(runs: Vec<RunSummary>) -> FlowsApp {
    let mut app = quiet_app(Arc::new(FakePort::default()));
    app.runs = runs;
    app
}

#[test]
fn each_run_status_goes_to_one_of_the_five_lanes() {
    assert_eq!(lane_of(RunStatus::Scheduled), 0);
    assert_eq!(lane_of(RunStatus::Queued), 0);
    assert_eq!(lane_of(RunStatus::Running), 1);
    assert_eq!(lane_of(RunStatus::Retrying), 1);
    assert_eq!(lane_of(RunStatus::Healing), 1);
    assert_eq!(lane_of(RunStatus::Blocked), 2);
    assert_eq!(lane_of(RunStatus::Failed), 3);
    assert_eq!(lane_of(RunStatus::Succeeded), 4);
    assert_eq!(lane_of(RunStatus::Cancelled), 4);
}

#[test]
fn runs_are_dealt_into_their_lanes_and_keep_the_order_they_came_in() {
    let app = app_with_runs(vec![run("r1", "a", RunStatus::Running), run("r2", "b", RunStatus::Succeeded), run("r3", "a", RunStatus::Scheduled), run("r4", "a", RunStatus::Running)]);
    let lanes = app.board_lanes();
    assert_eq!(lanes.len(), 5);
    assert_eq!(lanes[0].iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), vec!["r3"]);
    assert_eq!(lanes[1].iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), vec!["r1", "r4"]);
    assert_eq!(lanes[4].iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), vec!["r2"]);
}

#[test]
fn child_runs_stay_off_the_board() {
    let mut child = run("c1", "a", RunStatus::Running);
    child.parent = Some("r1".into());
    let app = app_with_runs(vec![run("r1", "a", RunStatus::Running), child]);
    assert_eq!(app.board_rows(), vec!["r1"]);
}

#[test]
fn the_flow_filter_keeps_only_the_runs_of_that_flow() {
    let mut app = app_with_runs(vec![run("r1", "a", RunStatus::Running), run("r2", "b", RunStatus::Succeeded)]);
    app.board.flow_filter = Some("b".into());
    assert_eq!(app.board_rows(), vec!["r2"]);
}

#[test]
fn the_search_box_matches_ignoring_case_and_surrounding_spaces() {
    let mut app = app_with_runs(vec![run("r1", "a", RunStatus::Running), run("r2", "b", RunStatus::Succeeded)]);
    app.board.search.value = "  R2 ".into();
    assert_eq!(app.board_rows(), vec!["r2"]);
}

