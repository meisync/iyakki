//! Unit tests of the control nodes' checks (start, end, condition, switch, parallel, join, delay, approval, notify, subflow,
//! foreach) and the small parsers they use. Pure: the checks read the flow's edges and the node's settings only.

use super::*;
use crate::kinds::{Level, NodeKind};
use crate::model::{Edge, Flow, Node};
use serde_json::json;

fn flow_with(edges: Vec<Edge>) -> Flow {
    let mut f = Flow::new("f", "F");
    f.edges = edges;
    f
}

fn messages(k: &dyn NodeKind, id: &str, cfg: Value, flow: &Flow) -> Vec<String> {
    k.validate(&Node::new(id, k.id(), cfg), flow).into_iter().map(|i| i.msg).collect()
}

#[test]
fn a_start_node_with_an_incoming_edge_is_one_error_on_that_node() {
    let issues = Start.validate(&Node::new("s", "start", Value::Null), &flow_with(vec![Edge::new("x", "s")]));
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].level, Level::Error);
    assert_eq!(issues[0].node.as_deref(), Some("s"));
}

#[test]
fn a_condition_needs_an_expression_and_a_valid_one() {
    let f = flow_with(vec![]);
    assert_eq!(messages(&Condition, "c", json!({"expr": "  "}), &f), vec!["the expression is empty"]);
    assert!(messages(&Condition, "c", json!({"expr": "1 + 2"}), &f).is_empty());
    let bad = messages(&Condition, "c", json!({"expr": "1 +"}), &f);
    assert_eq!(bad.len(), 1);
    assert!(bad[0].starts_with("expression: "), "got {}", bad[0]);
}

#[test]
fn a_switch_needs_at_least_one_case_with_a_port_and_a_test() {
    let f = flow_with(vec![]);
    assert_eq!(messages(&Switch, "w", json!({"value": "1 + 2"}), &f), vec!["give at least one case"]);
    assert_eq!(messages(&Switch, "w", json!({"value": "1 + 2", "cases": [{"equals": 1}]}), &f), vec!["case 1 has no port name"]);
    assert_eq!(messages(&Switch, "w", json!({"value": "1 + 2", "cases": [{"port": "a"}]}), &f), vec!["case 1 needs `equals` or `when`"]);
    assert!(messages(&Switch, "w", json!({"value": "1 + 2", "cases": [{"port": "a", "equals": 3}]}), &f).is_empty());
}

#[test]
fn a_join_warns_below_two_incoming_edges_and_takes_any_or_all() {
    let two_in = flow_with(vec![Edge::new("a", "j"), Edge::new("b", "j")]);
    assert_eq!(messages(&Join, "j", json!({"mode": "maybe"}), &two_in), vec!["mode is `any` or `all`"]);
    assert!(messages(&Join, "j", json!({"mode": "all"}), &two_in).is_empty());
    let one_in = flow_with(vec![Edge::new("a", "j")]);
    assert_eq!(messages(&Join, "j", json!({}), &one_in), vec!["a join with fewer than two incoming edges does nothing"]);
}

#[test]
fn a_delay_needs_a_length_or_a_time_unless_it_is_a_template() {
    let f = flow_with(vec![]);
    assert_eq!(messages(&Delay, "d", json!({}), &f), vec!["give `ms`, `seconds` or `at_ms`"]);
    assert!(messages(&Delay, "d", json!({"seconds": 5}), &f).is_empty());
    assert!(messages(&Delay, "d", json!({"ms": "{{wait}}"}), &f).is_empty());
}

#[test]
fn a_subflow_must_name_another_flow() {
    let f = flow_with(vec![]);
    assert_eq!(messages(&Subflow, "s", json!({"flow": ""}), &f), vec!["name the flow to run"]);
    assert_eq!(messages(&Subflow, "s", json!({"flow": "f"}), &f), vec!["a flow cannot run itself"]);
    assert!(messages(&Subflow, "s", json!({"flow": "g"}), &f).is_empty());
}

#[test]
fn a_foreach_needs_items_a_flow_and_at_most_a_thousand_items() {
    let f = flow_with(vec![]);
    assert_eq!(messages(&Foreach, "h", json!({"flow": "g"}), &f), vec!["give `items`"]);
    assert_eq!(messages(&Foreach, "h", json!({"items": [1], "flow": ""}), &f), vec!["name the flow to run per item"]);
    assert_eq!(messages(&Foreach, "h", json!({"items": [1], "flow": "g", "max_items": 1001}), &f), vec!["max_items is at most 1000"]);
    assert!(messages(&Foreach, "h", json!({"items": [1], "flow": "g", "max_items": 1000}), &f).is_empty());
}
