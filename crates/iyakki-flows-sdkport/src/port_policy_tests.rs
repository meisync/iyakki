//! F-SDK-8404 (the part written 2026-12-02): a step's retry, timeout, error and heal policies are settings of the editor's step (`policy_retry`, `policy_timeout_ms`,
//! `policy_on_error`, `policy_heal`): the draft shows the ones a step has, saving writes them to the step's own policy fields (never into its config), and
//! taking the setting away takes the policy away. To remove: delete this file, its `mod` line in `port.rs` and `policy_props`/`apply_policy` there.

use super::*;
use iyakki_flow::model::{HealMode, HealPolicy, OnError};
use iyakki_flow::retry::{Backoff, RetryPolicy};

fn flow_with(node: Node) -> Flow {
    let mut f = Flow::new("f1", "Policies");
    f.nodes.push(node);
    f
}

fn prop<'a>(d: &'a FlowDraft, key: &str) -> Option<&'a Prop> {
    d.steps[0].props.iter().find(|p| p.key == key)
}

#[test]
fn the_draft_shows_the_policies_a_step_has_as_settings_and_none_it_has_not() {
    let mut n = Node::new("a", "http", json!({"url": "https://x.test/", "timeout_ms": 5000}));
    n.retry = Some(RetryPolicy { attempts: 3, ..Default::default() });
    n.timeout_ms = Some(9000);
    n.on_error = OnError::Continue;
    n.heal = Some(HealPolicy { mode: HealMode::Suggest, ..serde_json::from_value(json!({})).unwrap() });
    let d = draft_of(&flow_with(n), 0);
    assert_eq!(prop(&d, "policy_retry").map(|p| (p.value.as_str(), p.kind)), Some(("3", PropKind::Number)));
    assert_eq!(prop(&d, "policy_timeout_ms").map(|p| (p.value.as_str(), p.kind)), Some(("9000", PropKind::Number)));
    assert_eq!(prop(&d, "policy_on_error").map(|p| p.value.as_str()), Some("continue"));
    assert_eq!(prop(&d, "policy_heal").map(|p| p.value.as_str()), Some("suggest"));
    assert_eq!(prop(&d, "timeout_ms").map(|p| p.value.as_str()), Some("5000"), "the step's own setting of that name is a different thing");
    let plain = draft_of(&flow_with(Node::new("a", "http", json!({"url": "https://x.test/"}))), 0);
    assert!(plain.steps[0].props.iter().all(|p| !p.key.starts_with("policy_")), "a step with no policy shows none");
}

#[test]
fn saving_writes_the_policies_to_the_steps_fields_keeps_the_backoff_and_never_puts_them_in_the_config() {
    let mut n = Node::new("a", "http", json!({"url": "https://x.test/"}));
    n.retry = Some(RetryPolicy { attempts: 2, backoff: Backoff::Fixed { delay_ms: 700 }, ..Default::default() });
    let mut f = flow_with(n);
    let mut d = draft_of(&f, 0);
    d.steps[0].props.iter_mut().find(|p| p.key == "policy_retry").unwrap().value = "5".into();
    d.steps[0].props.push(Prop { key: "policy_timeout_ms".into(), value: "12000".into(), kind: PropKind::Number });
    d.steps[0].props.push(Prop { key: "policy_on_error".into(), value: "continue".into(), kind: PropKind::Text });
    d.steps[0].props.push(Prop { key: "policy_heal".into(), value: "always_ask".into(), kind: PropKind::Text });
    apply_draft(&mut f, &d, &Registry::builtin()).unwrap();
    let n = &f.nodes[0];
    let r = n.retry.as_ref().unwrap();
    assert_eq!((r.attempts, r.backoff.clone()), (5, Backoff::Fixed { delay_ms: 700 }), "only the attempts changed");
    assert_eq!((n.timeout_ms, n.on_error), (Some(12000), OnError::Continue));
    assert_eq!(n.heal.as_ref().map(|h| h.mode), Some(HealMode::AlwaysAsk));
    assert!(n.config.as_object().unwrap().keys().all(|k| !k.starts_with("policy_")), "{:?}", n.config);
}

#[test]
fn taking_a_policy_setting_away_takes_the_policy_away_and_a_bad_value_is_refused_in_words() {
    let mut n = Node::new("a", "http", json!({}));
    n.retry = Some(RetryPolicy { attempts: 4, ..Default::default() });
    n.timeout_ms = Some(1000);
    n.on_error = OnError::Continue;
    let mut f = flow_with(n);
    let mut d = draft_of(&f, 0);
    d.steps[0].props.retain(|p| !p.key.starts_with("policy_"));
    apply_draft(&mut f, &d, &Registry::builtin()).unwrap();
    let n = &f.nodes[0];
    assert!(n.retry.is_none() && n.timeout_ms.is_none() && n.heal.is_none());
    assert_eq!(n.on_error, OnError::Fail);
    for (key, value, kind, words) in [
        ("policy_retry", "0", PropKind::Number, "at least 1"),
        ("policy_timeout_ms", "0", PropKind::Number, "more than 0"),
        ("policy_on_error", "maybe", PropKind::Text, "fail or continue"),
        ("policy_heal", "sometimes", PropKind::Text, "off, suggest"),
    ] {
        let mut bad = draft_of(&f, 0);
        bad.steps[0].props.push(Prop { key: key.into(), value: value.into(), kind });
        let e = apply_draft(&mut f, &bad, &Registry::builtin()).unwrap_err();
        assert!(e.contains(words), "{key}: {e}");
    }
}
