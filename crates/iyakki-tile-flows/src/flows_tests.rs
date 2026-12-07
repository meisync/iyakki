//! Tests of the FLOWS tile's own state: the start state, making and opening a flow, the undo and redo of an edit, the selection
//! cycle, deleting and adding steps, and the status line. Edits are saved through the fake port and read back from it.

use std::sync::Arc;

use super::*;
use crate::fake::{quiet_app, FakePort};
use iyakki_flow::model::{Edge, Flow, Node};
use serde_json::json;

fn app_with_flows(flows: &[(&str, &str)]) -> (FlowsApp, Arc<FakePort>) {
    let mut port = Arc::new(FakePort::default());
    for (id, name) in flows {
        port = port.with_flow(id, name);
    }
    let app = quiet_app(port.clone());
    (app, port)
}

fn three_steps() -> Flow {
    let mut f = Flow::new("f", "F");
    f.nodes = vec![Node::new("a", "start", json!({})), Node::new("b", "start", json!({})), Node::new("c", "start", json!({}))];
    f
}

#[test]
fn a_new_tile_starts_on_the_design_list_with_the_flows_the_port_returns() {
    let (app, _port) = app_with_flows(&[("a", "Alpha"), ("b", "Beta")]);
    assert_eq!(app.tab, Tab::Design);
    assert_eq!(app.focus, Focus::Canvas);
    assert_eq!(app.cur, None);
    assert_eq!(app.flows.len(), 2);
    assert_eq!(app.flows[0].id, "a");
    assert!(!app.chat_open);
}

#[test]
fn a_new_flow_is_a_start_step_and_one_notify_step_and_is_opened_at_once() {
    let (mut app, port) = app_with_flows(&[]);
    app.new_flow("Demo");
    let id = port.st().flows.keys().next().cloned().expect("a draft was made");
    assert_eq!(app.cur.as_deref(), Some(id.as_str()));
    assert_eq!(app.flow.name, "Demo");
    // the spec builder adds a start step in front of the one the tile asked for
    assert_eq!(app.flow.nodes.iter().map(|n| n.kind.as_str()).collect::<Vec<_>>(), vec!["start", "notify"]);
    let step = app.flow.node("step1").expect("the notify step");
    assert_eq!(step.kind, "notify");
    assert_eq!(step.config["title"], "Hello from FLOWS");
}

#[test]
fn an_edit_can_be_undone_and_redone_and_each_step_is_saved() {
    let (mut app, port) = app_with_flows(&[]);
    app.new_flow("Demo");
    app.edit("renamed", |f| f.name = "Changed".into());
    assert_eq!(app.flow.name, "Changed");
    app.undo_step();
    assert_eq!(app.flow.name, "Demo");
    app.redo_step();
    assert_eq!(app.flow.name, "Changed");
    assert_eq!(port.st().saved.len(), 3);
}

#[test]
fn undo_with_nothing_to_undo_says_so() {
    let (mut app, _port) = app_with_flows(&[]);
    app.undo_step();
    assert_eq!(app.status, Some(("Nothing to undo.".to_string(), false)));
}

#[test]
fn opening_a_flow_the_port_does_not_have_says_so_and_opens_nothing() {
    let (mut app, _port) = app_with_flows(&[]);
    app.open_flow("zz");
    assert_eq!(app.cur, None);
    assert_eq!(app.status, Some(("There is no flow `zz`.".to_string(), false)));
}

#[test]
fn the_selection_moves_forward_and_back_through_the_steps_and_wraps() {
    let (mut app, _port) = app_with_flows(&[]);
    app.flow = three_steps();
    let picked = |app: &FlowsApp| app.sel.iter().cloned().collect::<Vec<_>>();
    app.cycle_selection(false);
    assert_eq!(picked(&app), vec!["a"]);
    app.cycle_selection(false);
    assert_eq!(picked(&app), vec!["b"]);
    app.cycle_selection(true);
    assert_eq!(picked(&app), vec!["a"]);
    app.cycle_selection(true);
    assert_eq!(picked(&app), vec!["c"]);
}

#[test]
fn deleting_the_selected_step_also_removes_its_connections() {
    let (mut app, _port) = app_with_flows(&[]);
    app.flow = three_steps();
    app.flow.edges.push(Edge::new("a", "b"));
    app.flow.edges.push(Edge::new("b", "c"));
    app.sel = ["b".to_string()].into_iter().collect();
    app.delete_selection();
    assert_eq!(app.flow.nodes.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), vec!["a", "c"]);
    assert!(app.flow.edges.is_empty());
    assert!(app.sel.is_empty());
    assert_eq!(app.status, Some(("Removed 1 step.".to_string(), true)));
}

#[test]
fn delete_with_nothing_selected_changes_nothing() {
    let (mut app, _port) = app_with_flows(&[]);
    app.flow = three_steps();
    app.delete_selection();
    assert_eq!(app.flow.nodes.len(), 3);
}

#[test]
fn adding_a_step_puts_one_node_of_that_kind_in_the_flow_and_selects_it() {
    let (mut app, _port) = app_with_flows(&[]);
    app.add_step("notify");
    assert_eq!(app.flow.nodes.len(), 1);
    assert_eq!(app.flow.nodes[0].kind, "notify");
    assert!(app.sel.contains(&app.flow.nodes[0].id));
    let (text, ok) = app.status.clone().expect("a status line");
    assert!(ok);
    assert!(text.starts_with("Added `"), "got {text:?}");
}

