//! F-SDK-8404 / F-SDK-1544 (lane A5, 2026-12-02): the triggers, inputs and outputs of a flow in the editor's draft. The draft shows how the flow starts (a line each, a webhook
//! never shows its path), what it is given and what it hands back; saving writes them back, keeps every setting of a trigger the editor does not edit (a webhook's methods and
//! signature, the missed-run and overlap rules), and a draft that holds none (a client that never read them) leaves the engine's as they are. Written first and seen to fail
//! before the code existed (TDD-RULE.md). To remove: delete this file, its `mod` line in `port.rs` and the code marked F-SDK-8404 meta there.

use super::*;
use iyakki_flow::model::{Param, Trigger, TriggerKind};
use iyakki_ui_sdk::flows::{FlowParam, FlowTrigger};

fn flow() -> Flow {
    let mut f = Flow::new("f1", "Morning report");
    f.nodes.push(Node::new("a", "http", json!({"url": "https://x.test/"})));
    f.inputs = vec![Param { name: "city".into(), ty: "text".into(), required: true, default: Some(json!("Rome")), description: "where".into() }, Param { name: "days".into(), ty: "number".into(), required: false, default: Some(json!(3)), description: String::new() }];
    f.outputs = vec![Param { name: "report".into(), ty: "text".into(), required: false, default: None, description: "the text sent".into() }];
    f.triggers = vec![
        Trigger::new("t-cron", TriggerKind::Cron { expr: "0 7 * * *".into(), tz: "local".into() }),
        Trigger { enabled: false, ..Trigger::new("t-hook", TriggerKind::webhook("secret-path-77")) },
        Trigger::new("t-manual", TriggerKind::Manual),
    ];
    f
}

fn reg() -> Registry {
    Registry::builtin()
}

#[test]
fn the_draft_shows_the_triggers_inputs_and_outputs_and_a_webhook_never_shows_its_path() {
    let d = draft_of(&flow(), 1);
    assert!(d.meta.held, "the real port holds them");
    let t: Vec<(&str, &str, &str, bool)> = d.meta.triggers.iter().map(|t| (t.id.as_str(), t.kind.as_str(), t.detail.as_str(), t.enabled)).collect();
    assert_eq!(t[0], ("t-cron", "cron", "0 7 * * *", true));
    assert_eq!((t[1].0, t[1].1, t[1].3), ("t-hook", "webhook", false));
    assert!(!t[1].2.contains("secret-path-77"), "the path of a webhook is a secret: {:?}", t[1]);
    assert_eq!(t[2], ("t-manual", "manual", "", true));
    assert_eq!(d.meta.inputs[0], FlowParam { name: "city".into(), ty: "text".into(), required: true, default: "Rome".into(), description: "where".into() });
    assert_eq!((d.meta.inputs[1].ty.as_str(), d.meta.inputs[1].default.as_str()), ("number", "3"));
    assert_eq!(d.meta.outputs[0].name, "report");
    assert!(!format!("{d:?}").contains("secret-path-77"), "no path anywhere in the draft");
}

#[test]
fn saving_with_no_change_keeps_the_flows_triggers_inputs_and_outputs_exactly() {
    let mut f = flow();
    f.triggers[1].kind = TriggerKind::Webhook { path: "secret-path-77".into(), methods: vec!["POST".into(), "PUT".into()], max_body: 4096, content_types: vec!["json".into()], rate_per_min: 5, signed: true };
    let before = (f.triggers.clone(), f.inputs.clone(), f.outputs.clone());
    let d = draft_of(&f, 1);
    apply_draft(&mut f, &d, &reg()).unwrap();
    assert_eq!((f.triggers, f.inputs, f.outputs), before);
}

#[test]
fn switching_a_trigger_off_or_on_changes_only_that_flag_and_taking_one_away_takes_it_out() {
    let mut f = flow();
    let mut d = draft_of(&f, 1);
    d.meta.triggers[0].enabled = false;
    d.meta.triggers[1].enabled = true;
    d.meta.triggers.remove(2);
    apply_draft(&mut f, &d, &reg()).unwrap();
    assert_eq!(f.triggers.len(), 2);
    assert!(!f.triggers[0].enabled && f.triggers[1].enabled);
    assert_eq!(f.triggers[1].kind, TriggerKind::webhook("secret-path-77"), "the webhook's own settings stay");
}

#[test]
fn a_new_trigger_is_made_from_its_kind_and_a_bad_cron_a_webhook_or_a_second_id_is_refused_in_words() {
    let mut f = flow();
    let mut d = draft_of(&f, 1);
    d.meta.triggers.push(FlowTrigger { id: "t-new1".into(), kind: "interval".into(), detail: "3600".into(), enabled: true });
    d.meta.triggers.push(FlowTrigger { id: "t-new2".into(), kind: "event".into(), detail: "disk.low".into(), enabled: true });
    d.meta.triggers.push(FlowTrigger { id: "t-new3".into(), kind: "cron".into(), detail: "*/15 * * * *".into(), enabled: true });
    d.meta.triggers.push(FlowTrigger { id: "t-new4".into(), kind: "chat".into(), detail: String::new(), enabled: true });
    apply_draft(&mut f, &d, &reg()).unwrap();
    assert_eq!(f.triggers[3].kind, TriggerKind::Interval { every_s: 3600, anchor_ms: None });
    assert_eq!(f.triggers[4].kind, TriggerKind::Event { name: "disk.low".into() });
    assert_eq!(f.triggers[5].kind, TriggerKind::Cron { expr: "*/15 * * * *".into(), tz: "local".into() });
    assert_eq!(f.triggers[6].kind, TriggerKind::Chat);

    let refuse = |kind: &str, detail: &str, id: &str| {
        let mut f = flow();
        let mut d = draft_of(&f, 1);
        d.meta.triggers.push(FlowTrigger { id: id.into(), kind: kind.into(), detail: detail.into(), enabled: true });
        let before = f.clone();
        let e = apply_draft(&mut f, &d, &reg()).unwrap_err();
        assert_eq!(f, before, "a refused save changes nothing");
        e
    };
    assert!(refuse("cron", "not a cron line", "t-x").to_lowercase().contains("cron"), "a bad cron says so");
    assert!(refuse("interval", "0", "t-x").contains("seconds"));
    assert!(refuse("interval", "soon", "t-x").contains("seconds"));
    assert!(refuse("event", "", "t-x").contains("event"));
    assert!(refuse("webhook", "x", "t-x").contains("webhook"), "a webhook is not made here");
    assert!(refuse("manual", "", "t-cron").contains("same"), "two triggers with one id");
}

#[test]
fn inputs_and_outputs_are_written_back_with_their_defaults_in_the_type_they_name_and_a_bad_one_is_refused() {
    let mut f = flow();
    let mut d = draft_of(&f, 1);
    d.meta.inputs.push(FlowParam { name: "loud".into(), ty: "switch".into(), required: false, default: "true".into(), description: String::new() });
    d.meta.inputs.push(FlowParam { name: "opts".into(), ty: "json".into(), required: false, default: r#"{"a":1}"#.into(), description: String::new() });
    d.meta.outputs.push(FlowParam { name: "count".into(), ty: "number".into(), required: false, default: "7".into(), description: String::new() });
    apply_draft(&mut f, &d, &reg()).unwrap();
    assert_eq!(f.inputs[2].default, Some(json!(true)));
    assert_eq!(f.inputs[3].default, Some(json!({"a": 1})));
    assert_eq!((f.outputs[1].name.as_str(), f.outputs[1].default.clone()), ("count", Some(json!(7))));
    let refuse = |p: FlowParam| {
        let mut f = flow();
        let mut d = draft_of(&f, 1);
        d.meta.inputs.push(p);
        apply_draft(&mut f, &d, &reg()).unwrap_err()
    };
    let base = FlowParam { name: "x".into(), ty: "text".into(), required: false, default: String::new(), description: String::new() };
    assert!(refuse(FlowParam { name: "9bad name".into(), ..base.clone() }).contains("name"));
    assert!(refuse(FlowParam { name: "city".into(), ..base.clone() }).contains("twice") || refuse(FlowParam { name: "city".into(), ..base.clone() }).contains("already"));
    assert!(refuse(FlowParam { ty: "number".into(), default: "many".into(), ..base.clone() }).contains("number"));
    assert!(refuse(FlowParam { ty: "switch".into(), default: "maybe".into(), ..base.clone() }).contains("true or false"));
    assert!(refuse(FlowParam { ty: "json".into(), default: "{oops".into(), ..base }).contains("JSON"));
}

#[test]
fn a_draft_that_holds_none_leaves_the_engines_triggers_inputs_and_outputs_alone() {
    let mut f = flow();
    let before = (f.triggers.clone(), f.inputs.clone(), f.outputs.clone());
    let mut d = draft_of(&f, 1);
    d.meta = Default::default(); // a client that never read them (held is false)
    apply_draft(&mut f, &d, &reg()).unwrap();
    assert_eq!((f.triggers, f.inputs, f.outputs), before);
}
