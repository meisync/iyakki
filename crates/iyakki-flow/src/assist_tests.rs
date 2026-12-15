//! Unit tests of the assist permission matrix, the guards and the reading of a diff (pure code, no files, no clock).

use super::*;
use crate::model::{AssistMode, AssistPolicy, Flow, Node};
use crate::store::{FieldChange, FlowDiff, NodeDiff};
use serde_json::{json, Value};

fn fc(path: &str, old: Value, new: Value) -> FieldChange {
    FieldChange { path: path.into(), old, new }
}

fn node_diff(id: &str, changes: Vec<FieldChange>) -> NodeDiff {
    NodeDiff { id: id.into(), changes }
}

/// A report where every guard in `need` passed.
fn all_ok(need: &[Guard]) -> GuardReport {
    let mut r = GuardReport::default();
    for g in need {
        r.set(*g, Ok(()));
    }
    r
}

fn http_node(id: &str, url: &str) -> Node {
    Node::new(id, "http", json!({ "method": "GET", "url": url }))
}

#[test]
fn kill_switch_turns_every_mode_off() {
    let p = AssistPolicy { mode: AssistMode::Autopilot, ..Default::default() };
    assert_eq!(effective_mode(&p, Situation { kill: true, ..Default::default() }), AssistMode::Off);
}

#[test]
fn pause_or_cooldown_turns_autopilot_into_copilot() {
    let p = AssistPolicy { mode: AssistMode::Autopilot, ..Default::default() };
    assert_eq!(effective_mode(&p, Situation { paused: true, ..Default::default() }), AssistMode::Copilot);
    assert_eq!(effective_mode(&p, Situation { cooling: true, ..Default::default() }), AssistMode::Copilot);
    assert_eq!(effective_mode(&p, Situation::default()), AssistMode::Autopilot);
}

#[test]
fn report_without_a_guard_counts_it_as_not_checked() {
    let r = GuardReport::default();
    assert_eq!(r.failures(&[Guard::Qa, Guard::Trial]), vec!["QA checks: not checked", "trial without side effects: not checked"]);
    assert!(!r.passes(&[Guard::Qa]));
    assert!(r.passes(&[]));
}

#[test]
fn failure_reason_is_prefixed_with_the_guard_label() {
    let mut r = GuardReport::default();
    r.set(Guard::Budget, Err("3 of 5 cents spent today".into()));
    assert_eq!(r.failures(&[Guard::Budget]), vec!["budget: 3 of 5 cents spent today"]);
}

#[test]
fn decide_denies_everything_while_assist_is_off() {
    let p = AssistPolicy::default();
    let d = decide(AssistMode::Off, &p, Class::Fix, None, &all_ok(&DRAFT_GUARDS));
    assert_eq!(d, Decision::Deny("assist is off for this flow".into()));
}

#[test]
fn decide_never_deletes_and_always_asks_before_touching_runs() {
    let p = AssistPolicy::default();
    let ok = all_ok(&PUBLISH_GUARDS);
    assert_eq!(decide(AssistMode::Autopilot, &p, Class::Delete, None, &ok), Decision::Deny("the agent never deletes a flow or a version".into()));
    assert_eq!(decide(AssistMode::Autopilot, &p, Class::ApplyToRuns, None, &ok), Decision::Ask("changing running and scheduled tasks always asks".into()));
}

#[test]
fn draft_over_the_cap_is_denied_with_its_reason() {
    let p = AssistPolicy::default();
    let mut r = all_ok(&DRAFT_GUARDS);
    r.set(Guard::DraftCap, Err("4 drafts today (the limit is 4)".into()));
    assert_eq!(decide(AssistMode::Copilot, &p, Class::Fix, None, &r), Decision::Deny("drafts per flow today: 4 drafts today (the limit is 4)".into()));
}

#[test]
fn upgrade_draft_asks_because_upgrades_are_off_by_default() {
    let p = AssistPolicy::default();
    assert_eq!(decide(AssistMode::Copilot, &p, Class::Upgrade, None, &all_ok(&DRAFT_GUARDS)), Decision::Ask("upgrade is not switched on for this flow".into()));
}

#[test]
fn publish_in_copilot_always_asks() {
    let p = AssistPolicy { auto_publish: true, ..Default::default() };
    assert_eq!(decide(AssistMode::Copilot, &p, Class::Publish, Some(Class::Fix), &all_ok(&PUBLISH_GUARDS)), Decision::Ask("in copilot the person approves every publish".into()));
}

#[test]
fn publish_of_an_upgrade_always_asks_even_in_autopilot() {
    let p = AssistPolicy { auto_publish: true, ..Default::default() };
    let want = Decision::Ask("an upgrade is published only after the person approves it".into());
    assert_eq!(decide(AssistMode::Autopilot, &p, Class::Publish, Some(Class::Upgrade), &all_ok(&PUBLISH_GUARDS)), want);
    assert_eq!(decide(AssistMode::Autopilot, &p, Class::Publish, None, &all_ok(&PUBLISH_GUARDS)), want);
}

#[test]
fn publish_of_a_fix_is_allowed_only_when_every_guard_passes() {
    let p = AssistPolicy { auto_publish: true, ..Default::default() };
    assert_eq!(decide(AssistMode::Autopilot, &p, Class::Publish, Some(Class::Fix), &all_ok(&PUBLISH_GUARDS)), Decision::Allow);
    let mut r = all_ok(&PUBLISH_GUARDS);
    r.set(Guard::NewHosts, Err("new: https://192.0.2.1".into()));
    assert_eq!(decide(AssistMode::Autopilot, &p, Class::Publish, Some(Class::Fix), &r), Decision::Ask("no new hosts: new: https://192.0.2.1".into()));
}

#[test]
fn rollback_is_automatic_only_in_autopilot_with_a_failing_own_version() {
    let p = AssistPolicy::default();
    let mut failing = GuardReport::default();
    failing.set(Guard::OwnVersionFailing, Ok(()));
    assert_eq!(decide(AssistMode::Autopilot, &p, Class::Rollback, None, &failing), Decision::Allow);
    let healthy = GuardReport::default();
    assert_eq!(decide(AssistMode::Autopilot, &p, Class::Rollback, None, &healthy), Decision::Ask("its own version is failing: not checked".into()));
}

#[test]
fn effectful_treats_reads_over_http_and_pure_kinds_as_safe() {
    assert!(!effectful("start", &Value::Null));
    assert!(!effectful("http", &json!({"method": "GET"})));
    assert!(!effectful("http", &json!({"method": "head"})));
    assert!(!effectful("http", &json!({})));
    assert!(effectful("http", &json!({"method": "post"})));
    assert!(effectful("shell", &Value::Null));
}

#[test]
fn hard_forbidden_names_the_person_only_settings() {
    let d = FlowDiff { other: vec![fc("defaults.assist.mode", json!("off"), json!("autopilot")), fc("name", json!("a"), json!("b"))], ..Default::default() };
    assert_eq!(hard_forbidden(&d), vec!["`defaults.assist.mode` is the person's to change"]);
}

#[test]
fn forbidden_changes_refuses_auth_headers_and_permission_settings() {
    let d = FlowDiff {
        nodes_changed: vec![
            node_diff("n", vec![fc("config.headers.Authorization", json!("a"), json!("b"))]),
            node_diff("n", vec![fc("config.auth.user", json!("a"), json!("b"))]),
        ],
        ..Default::default()
    };
    assert_eq!(
        forbidden_changes(&d),
        vec!["step `n`: header `authorization` is a credential", "step `n`: `config.auth.user` is a permission or credential setting"]
    );
}

#[test]
fn forbidden_changes_refuses_removed_steps_and_connection_changes() {
    let d = FlowDiff { nodes_removed: vec!["a".into(), "b".into()], edges_added: vec!["x".into()], ..Default::default() };
    assert_eq!(forbidden_changes(&d), vec!["steps removed: a, b", "connections changed"]);
}

#[test]
fn hosts_keep_scheme_and_host_and_drop_credentials_and_port_path() {
    let f = {
        let mut f = Flow::new("f", "F");
        f.nodes.push(Node::new("a", "http", json!({"url": "HTTPS://user:pw@192.0.2.1:8443/a?b=1"})));
        f
    };
    assert_eq!(hosts_of(&f).into_iter().collect::<Vec<_>>(), vec!["https://192.0.2.1:8443"]);
}

#[test]
fn new_hosts_lists_only_hosts_the_base_did_not_name() {
    let mut base = Flow::new("f", "F");
    base.nodes.push(http_node("a", "https://192.0.2.1/a"));
    let mut draft = base.clone();
    draft.nodes.push(http_node("b", "http://other.test/x"));
    draft.nodes.push(http_node("c", "https://192.0.2.1/c"));
    assert_eq!(new_hosts(&base, &draft), vec!["http://other.test"]);
}

#[test]
fn gained_effects_flags_a_read_step_that_became_a_write() {
    let mut base = Flow::new("f", "F");
    base.nodes.push(http_node("a", "https://192.0.2.1/a"));
    let mut draft = base.clone();
    draft.node_mut("a").unwrap().config = json!({"method": "POST", "url": "https://192.0.2.1/a"});
    let d = FlowDiff { nodes_changed: vec![node_diff("a", vec![fc("config.method", json!("GET"), json!("POST"))])], ..Default::default() };
    assert_eq!(gained_effects(&base, &draft, &d), vec!["step `a` went from reading to writing"]);
}

#[test]
fn diff_size_counts_steps_and_settings_together() {
    let d = FlowDiff {
        nodes_added: vec!["a".into()],
        nodes_removed: vec!["b".into()],
        nodes_changed: vec![node_diff("c", vec![fc("name", Value::Null, Value::Null), fc("runner", Value::Null, Value::Null)])],
        edges_added: vec!["e1".into()],
        edges_removed: vec![],
        other: vec![fc("description", Value::Null, Value::Null)],
    };
    assert_eq!(diff_size(&d), (3, 6));
}

#[test]
fn evaluate_passes_a_small_safe_change_and_only_the_rollback_guard_fails() {
    let policy = AssistPolicy::default();
    let base = Flow::new("f", "F");
    let draft = Flow::new("f", "G");
    let d = FlowDiff { other: vec![fc("name", json!("F"), json!("G"))], ..Default::default() };
    let r = evaluate(&policy, &base, &draft, &d, &Facts::clean());
    assert!(r.passes(&PUBLISH_GUARDS));
    assert_eq!(r.failures(&ROLLBACK_GUARDS), vec!["its own version is failing: it is not failing"]);
}

#[test]
fn evaluate_diff_size_limit_counts_steps_first() {
    let policy = AssistPolicy::default();
    let f = Flow::new("f", "F");
    let three = FlowDiff { nodes_added: vec!["a".into(), "b".into(), "c".into()], ..Default::default() };
    let r = evaluate(&policy, &f, &f, &three, &Facts::clean());
    assert_eq!(r.failures(&[Guard::DiffSize]), vec!["size of the change: 3 steps changed (the limit is 2)"]);
    let two = FlowDiff { nodes_added: vec!["a".into(), "b".into()], ..Default::default() };
    let r = evaluate(&policy, &f, &f, &two, &Facts::clean());
    assert!(r.passes(&[Guard::DiffSize]));
}

#[test]
fn evaluate_budget_limits_are_inclusive_at_the_fix_cost() {
    let policy = AssistPolicy::default();
    let f = Flow::new("f", "F");
    let d = FlowDiff { other: vec![fc("name", json!("F"), json!("G"))], ..Default::default() };
    let mut facts = Facts::clean();
    facts.cents_this_fix = 10;
    assert!(evaluate(&policy, &f, &f, &d, &facts).passes(&[Guard::Budget]));
    facts.cents_this_fix = 11;
    assert_eq!(evaluate(&policy, &f, &f, &d, &facts).failures(&[Guard::Budget]), vec!["budget: this fix cost 11 cents (the limit is 10)"]);
    facts.cents_this_fix = 0;
    facts.cents_today = 50;
    assert_eq!(evaluate(&policy, &f, &f, &d, &facts).failures(&[Guard::Budget]), vec!["budget: 50 of 50 cents spent today"]);
}

#[test]
fn watch_verdict_fails_on_any_failure_among_the_first_runs() {
    let p = AssistPolicy::default();
    assert_eq!(watch_verdict(&p, &[true, false]), Verdict::Failing);
    assert_eq!(watch_verdict(&p, &[true, true, true, false]), Verdict::Healthy);
}
