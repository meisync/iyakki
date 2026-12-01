//! Tests of the properties panel model: the fields built for a step, a flow and a connection, the choice lists, the edited flag,
//! renaming a step, and setting a key of a step's configuration. No drawing and no key events are needed for these.

use super::*;
use iyakki_flow::kinds::Registry;

fn http_node() -> Node {
    Node::new("fetch", "http", json!({"url": "https://192.0.2.1/x"}))
}

fn idx(p: &Props, key: &str) -> usize {
    p.fields.iter().position(|f| f.key == key).unwrap_or_else(|| panic!("no field {key}"))
}

fn keys(p: &Props) -> Vec<&str> {
    p.fields.iter().map(|f| f.key.as_str()).collect()
}

#[test]
fn a_step_form_starts_with_its_id_and_name_then_the_kind_fields() {
    let p = Props::for_node(&http_node(), &Registry::builtin());
    assert_eq!(&keys(&p)[..5], &["@id", "@name", "method", "url", "headers"]);
    assert_eq!(p.key, "node:fetch");
    assert_eq!(p.focus, 1);
}

#[test]
fn the_settings_every_step_has_come_last_in_a_fixed_order() {
    let p = Props::for_node(&http_node(), &Registry::builtin());
    let k = keys(&p);
    assert_eq!(&k[k.len() - 6..], &["@timeout", "@retry", "@runner", "@heal", "@track", "@onerror"]);
}

#[test]
fn a_choice_field_starts_on_the_value_the_step_has_or_the_schema_default() {
    let p = Props::for_node(&http_node(), &Registry::builtin());
    let m = idx(&p, "method");
    assert!(p.is_choice(m));
    assert_eq!(p.choices(m)[p.fields[m].sel], "GET");
}

#[test]
fn a_kind_the_registry_does_not_know_gets_only_the_settings_every_step_has() {
    let n = Node::new("x", "no_such_kind", json!({}));
    let p = Props::for_node(&n, &Registry::builtin());
    assert_eq!(p.fields.len(), 8);
    assert_eq!(p.fields[0].key, "@id");
    assert_eq!(p.fields[7].key, "@onerror");
}

#[test]
fn the_runs_choice_maps_each_runner_to_its_position() {
    let reg = Registry::builtin();
    let mut n = http_node();
    n.runner = Some(RunnerKind::K3sJob);
    let p = Props::for_node(&n, &reg);
    let r = idx(&p, "@runner");
    assert_eq!(p.choices(r)[p.fields[r].sel], "sandbox (k3s)");
    n.runner = None;
    let p = Props::for_node(&n, &reg);
    assert_eq!(p.fields[idx(&p, "@runner")].sel, 0);
}

#[test]
fn the_who_fixes_it_choice_follows_the_heal_mode() {
    let reg = Registry::builtin();
    let mut n = http_node();
    n.heal = Some(HealPolicy { mode: HealMode::AlwaysAsk, ..Default::default() });
    let p = Props::for_node(&n, &reg);
    assert_eq!(p.fields[idx(&p, "@heal")].sel, 4);
    assert_eq!(HEALS[4], "always ask");
}

#[test]
fn the_follows_and_if_it_fails_choices_follow_the_step() {
    let reg = Registry::builtin();
    let mut n = http_node();
    n.track = Track::LatestPublished;
    n.on_error = OnError::Continue;
    let p = Props::for_node(&n, &reg);
    let t = idx(&p, "@track");
    let e = idx(&p, "@onerror");
    assert_eq!(p.choices(t)[p.fields[t].sel], "latest-published");
    assert_eq!(p.choices(e)[p.fields[e].sel], "continue");
}

#[test]
fn the_flow_settings_form_gives_the_defaults_of_a_new_flow() {
    let f = Flow::new("f", "F");
    let p = Props::for_flow(&f, "VISION");
    assert_eq!(p.key, "flow");
    assert_eq!(p.focus, 0);
    assert_eq!(p.fields[idx(&p, "#conc")].tf.value, "1");
    assert!(p.fields[idx(&p, "#conc")].required);
    assert_eq!(p.fields[idx(&p, "#par")].tf.value, "4");
    assert_eq!(p.fields[idx(&p, "#timeout")].tf.value, "30000");
}

#[test]
fn the_assist_choice_follows_the_flows_assist_mode() {
    let mut f = Flow::new("f", "F");
    let a = |p: &Props| p.fields[idx(p, "#assist")].sel;
    assert_eq!(a(&Props::for_flow(&f, "")), 0);
    f.defaults.assist.mode = AssistMode::Autopilot;
    let p = Props::for_flow(&f, "");
    assert_eq!(p.choices(idx(&p, "#assist"))[a(&p)], "autopilot");
}

#[test]
fn a_connection_form_has_one_condition_field_with_the_expression() {
    let e = Edge::new("a", "b").when("nodes.a.output.status == 200");
    let p = Props::for_edge(3, &e);
    assert_eq!(p.key, "edge:3");
    assert_eq!(keys(&p), vec!["@when"]);
    assert_eq!(p.fields[0].tf.value, "nodes.a.output.status == 200");
    assert!(!p.is_choice(0));
    assert!(!p.is_multi(0));
}

#[test]
fn a_text_field_counts_as_edited_only_once_its_text_changes() {
    let mut p = Props::for_node(&http_node(), &Registry::builtin());
    let name = idx(&p, "@name");
    assert!(!p.edited(name));
    p.fields[name].tf.value = "Renamed".into();
    assert!(p.edited(name));
}

#[test]
fn renaming_a_step_renames_its_connections_and_the_references_to_it() {
    let mut f = Flow::new("f", "F");
    f.nodes.push(Node::new("a", "start", json!({})));
    f.nodes.push(Node::new("b", "http", json!({"url": "nodes.a.output.v"})));
    f.edges.push(Edge::new("a", "b").when("nodes.a.output.x == 1"));
    rename_node(&mut f, "a", "c");
    assert_eq!(f.nodes[0].id, "c");
    assert_eq!(f.edges[0].from, "c");
    assert_eq!(f.edges[0].to, "b");
    assert_eq!(f.edges[0].when, "nodes.c.output.x == 1");
}

#[test]
fn set_cfg_creates_the_object_then_sets_and_removes_a_key() {
    let mut n = Node::new("n", "http", Value::Null);
    set_cfg(&mut n, "k", Some(json!(1)));
    assert_eq!(n.config, json!({"k": 1}));
    set_cfg(&mut n, "k", None);
    assert_eq!(n.config, json!({}));
}

