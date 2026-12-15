//! Tests of the node tooltip text (without a run): the title, the kind line, the problems of the step.

use super::*;
use iyakki_flow::kinds::{Issue, Registry};
use serde_json::json;

fn http_node(name: &str) -> Node {
    let mut n = Node::new("f1", "http", json!({"url": "https://192.0.2.1/status"}));
    n.name = name.into();
    n
}

#[test]
fn the_node_tip_names_the_step_then_its_kind_and_id() {
    let reg = Registry::builtin();
    let label = reg.get("http").expect("http kind is built in").label().to_string();
    let text = node_tip(&reg, &[], &http_node("Fetch"), None);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "Fetch");
    assert_eq!(lines[1], format!("{label} · id f1"));
}

#[test]
fn a_kind_the_registry_does_not_know_is_shown_by_its_own_name() {
    let reg = Registry::builtin();
    let n = Node::new("n2", "no_such_kind", json!({}));
    let text = node_tip(&reg, &[], &n, None);
    assert_eq!(text, "n2\nno_such_kind · id n2");
}

#[test]
fn problems_of_the_step_are_listed_with_their_level_and_others_are_left_out() {
    let reg = Registry::builtin();
    let issues = vec![Issue::error("f1", "give an address"), Issue::warn("f1", "slow"), Issue::error("other", "other-problem")];
    let text = node_tip(&reg, &issues, &http_node("Fetch"), None);
    assert!(text.ends_with("\nProblem: give an address\nWarning: slow"), "got {text:?}");
    assert!(!text.contains("other-problem"));
}

#[test]
fn at_most_six_problems_are_listed() {
    let reg = Registry::builtin();
    let issues: Vec<Issue> = (0..8).map(|i| Issue::warn("f1", format!("warn {i}"))).collect();
    let text = node_tip(&reg, &issues, &http_node("Fetch"), None);
    assert_eq!(text.matches("\nWarning: ").count(), 6);
    assert!(text.ends_with("\nWarning: warn 5"));
}

