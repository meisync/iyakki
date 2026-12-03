//! Unit tests of the flow and run model: ids, slugs, policy defaults and parsing, graph helpers, trigger and status labels.

use super::*;
use crate::retry::RetryPolicy;
use serde_json::json;

fn run_from(v: Value) -> Run {
    serde_json::from_value(v).unwrap()
}

fn bare_run() -> Run {
    run_from(json!({"id": "r1", "flow_id": "f", "flow": {"id": "f", "name": "F"}, "trigger": {"kind": "manual"}, "status": "running"}))
}

#[test]
fn valid_id_rejects_empty_leading_dash_spaces_dots_and_long_ids() {
    assert!(!valid_id(""));
    assert!(!valid_id("-a"));
    assert!(!valid_id("a b"));
    assert!(!valid_id("a.b"));
    assert!(valid_id(&"a".repeat(48)));
    assert!(!valid_id(&"a".repeat(49)));
}

#[test]
fn slug_lowercases_and_collapses_separators() {
    assert_eq!(slug("My  Flow!! v2"), "my-flow-v2");
}

#[test]
fn slug_of_only_punctuation_falls_back_to_flow() {
    assert_eq!(slug("!!!"), "flow");
    assert_eq!(slug(""), "flow");
}

#[test]
fn assist_mode_parse_trims_ignores_case_and_accepts_hyphenated_copilot() {
    assert_eq!(AssistMode::parse(" Co-Pilot "), Some(AssistMode::Copilot));
    assert_eq!(AssistMode::parse("AUTOPILOT"), Some(AssistMode::Autopilot));
    assert_eq!(AssistMode::parse("auto-pilot"), Some(AssistMode::Autopilot));
    assert_eq!(AssistMode::parse("maybe"), None);
}

#[test]
fn heal_mode_parse_treats_dash_and_space_alike() {
    assert_eq!(HealMode::parse("auto fix simple"), Some(HealMode::AutoFixSimple));
    assert_eq!(HealMode::parse("Always-Ask"), Some(HealMode::AlwaysAsk));
    assert_eq!(HealMode::parse("auto"), Some(HealMode::AutoFixSimple));
    assert_eq!(HealMode::parse("suggest"), Some(HealMode::Suggest));
    assert_eq!(HealMode::parse("sometimes"), None);
}

#[test]
fn heal_mode_labels_match_the_settings_text() {
    assert_eq!(HealMode::AutoFixSimple.label(), "auto-fix simple");
    assert_eq!(HealMode::AlwaysAsk.label(), "always ask");
}

#[test]
fn assist_policy_default_is_off_and_empty_json_loads_to_it() {
    let p = AssistPolicy::default();
    assert_eq!(p.mode, AssistMode::Off);
    assert!(p.allow_fix);
    assert!(!p.allow_upgrade);
    assert_eq!(p.max_cents_per_day, 50);
    assert_eq!(p.cooldown_hours, 24);
    assert!(p.is_default());
    assert_eq!(serde_json::from_str::<AssistPolicy>("{}").unwrap(), p);
}

#[test]
fn flow_from_json_names_the_problem_when_it_is_not_a_flow() {
    let err = Flow::from_json("{").unwrap_err();
    assert!(err.starts_with("not a flow: "), "got {err}");
}

#[test]
fn flow_json_round_trips() {
    let mut f = Flow::new("f1", "Name");
    f.nodes.push(Node::new("a", "http", json!({"url": "https://192.0.2.1/x"})));
    let back = Flow::from_json(&f.to_json()).unwrap();
    assert_eq!(back, f);
}

#[test]
fn descendants_follow_edges_once_and_stop_before_the_start_node() {
    let mut f = Flow::new("f", "F");
    f.edges = vec![Edge::new("a", "b"), Edge::new("b", "c"), Edge::new("a", "d"), Edge::new("c", "a")];
    assert_eq!(f.descendants("a"), vec!["b", "d", "c"]);
}

#[test]
fn node_policies_fall_back_to_the_flow_defaults() {
    let mut f = Flow::new("f", "F");
    f.defaults.retry.attempts = 5;
    f.defaults.runner = RunnerKind::K3sJob;
    let plain = Node::new("a", "http", Value::Null);
    assert_eq!(f.retry_of(&plain).attempts, 5);
    assert_eq!(f.timeout_of(&plain), 30_000);
    assert_eq!(f.runner_of(&plain), RunnerKind::K3sJob);
    assert_eq!(f.heal_of(&plain).mode, HealMode::Off);

    let mut own = Node::new("b", "http", Value::Null);
    own.retry = Some(RetryPolicy { attempts: 2, ..Default::default() });
    own.timeout_ms = Some(5);
    own.runner = Some(RunnerKind::Remote);
    assert_eq!(f.retry_of(&own).attempts, 2);
    assert_eq!(f.timeout_of(&own), 5);
    assert_eq!(f.runner_of(&own), RunnerKind::Remote);
}

#[test]
fn edge_json_without_a_port_loads_as_out() {
    let e: Edge = serde_json::from_str(r#"{"from":"a","to":"b"}"#).unwrap();
    assert_eq!(e.port, "out");
    assert_eq!(e.when, "");
}

#[test]
fn same_definition_ignores_position_and_who_touched_it() {
    let a = Node::new("n", "http", json!({"u": 1}));
    let mut b = a.clone().at(5.0, 6.0);
    b.modified_by = Some(Change { who: "agent:fixer".into(), node: "n".into(), summary: "x".into(), at_ms: 1, simple: true });
    assert!(a.same_definition(&b));
    let c = Node::new("n", "http", json!({"u": 2}));
    assert!(!a.same_definition(&c));
}

#[test]
fn default_webhook_trigger_omits_its_optional_settings_in_json() {
    let v = serde_json::to_value(Trigger::new("t", TriggerKind::webhook("hook-1"))).unwrap();
    assert_eq!(v["kind"], "webhook");
    assert_eq!(v["path"], "hook-1");
    assert!(v.get("methods").is_none());
    assert!(v.get("signed").is_none());
    assert!(v.get("rate_per_min").is_none());
}

#[test]
fn run_status_terminal_and_active_sets() {
    assert!(RunStatus::Failed.is_terminal());
    assert!(RunStatus::Succeeded.is_terminal());
    assert!(RunStatus::Cancelled.is_terminal());
    assert!(!RunStatus::Blocked.is_terminal());
    assert!(RunStatus::Healing.is_active());
    assert!(RunStatus::Queued.is_active());
    assert!(!RunStatus::Scheduled.is_active());
    assert!(!RunStatus::Blocked.is_active());
    assert_eq!(RunStatus::Blocked.label(), "needs you");
}

#[test]
fn duration_is_zero_before_start_and_uses_the_end_when_known() {
    let mut r = bare_run();
    assert_eq!(r.duration_ms(9_000), 0);
    r.started_ms = 1_000;
    assert_eq!(r.duration_ms(1_500), 500);
    r.ended_ms = 1_800;
    assert_eq!(r.duration_ms(9_000), 800);
}

#[test]
fn open_cards_are_the_proposed_and_investigating_ones() {
    let card = |id: &str, state: CardState| HealCard { id: id.into(), node: "n".into(), state, diagnosis: String::new(), patch: None, class: None, created_ms: 0, decided_by: String::new(), note: String::new(), draft_rev: 0, cost_cents: 0 };
    let mut r = bare_run();
    r.heal = vec![card("c1", CardState::Proposed), card("c2", CardState::Applied), card("c3", CardState::Investigating), card("c4", CardState::Rejected)];
    let ids: Vec<&str> = r.open_cards().iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, vec!["c1", "c3"]);
}

#[test]
fn summary_counts_finished_nodes_and_carries_the_trigger_kind() {
    let mut r = bare_run();
    r.nodes.insert("a".into(), NodeRun { state: NodeState::Succeeded, ..Default::default() });
    r.nodes.insert("b".into(), NodeRun { state: NodeState::Skipped, ..Default::default() });
    r.nodes.insert("c".into(), NodeRun { state: NodeState::Running, ..Default::default() });
    let s = r.summary();
    assert_eq!(s.nodes_done, 2);
    assert_eq!(s.nodes_total, 3);
    assert_eq!(s.trigger, "manual");
    assert_eq!(s.cards, 0);
    assert_eq!(s.status, RunStatus::Running);
}

#[test]
fn content_hash_ignores_the_stored_hash_but_not_the_content() {
    let mut f = Flow::new("f", "F");
    let h = f.content_hash();
    assert_eq!(h.len(), 16);
    f.meta.hash = "stale".into();
    assert_eq!(f.content_hash(), h);
    f.name = "G".into();
    assert_ne!(f.content_hash(), h);
}
