//! Tests of the DAG view model (F-IDE-35, the part that needs no drawing). Written before the code.
use super::*;
use crate::featureledger::*;
use serde_json::json;

fn task(id: &str, deps: &[&str], state: Option<&str>) -> Event {
    let mut v = json!({"kind":"task","at":1,"by":"task-manager","v":"1.0","task":id,"title":format!("{id} title"),"agent":"copilot","depends_on":deps});
    if let Some(s) = state {
        v["state"] = json!(s);
    }
    Event::from_json(&v).unwrap()
}

/// a -> (b, c) -> d: b and c wait for a, d waits for both.
fn diamond() -> Graph {
    fold(&[task("a", &[], Some("done")), task("b", &["a"], Some("running")), task("c", &["a"], Some("interrupted")), task("d", &["b", "c"], Some("queued"))]).graph
}

#[test]
fn columns_run_left_to_right_from_what_a_task_waited_for() {
    let l = layout(&diamond());
    let col = |id: &str| l.nodes.iter().find(|n| n.id == id).unwrap().col;
    assert_eq!((col("a"), col("b"), col("c"), col("d")), (0, 1, 1, 2));
    assert_eq!(l.cols, 3);
    assert_eq!(l.rows, 2, "b and c share a column");
    assert_eq!(l.edges.len(), 4);
}

#[test]
fn the_critical_path_is_marked_and_comes_first_in_its_column() {
    let g = fold(&[task("a", &[], None), task("x", &["a"], None), task("b", &["a"], None), task("c", &["b"], None)]).graph;
    let l = layout(&g);
    let n = |id: &str| l.nodes.iter().find(|n| n.id == id).unwrap().clone();
    assert!(n("a").critical && n("b").critical && n("c").critical && !n("x").critical);
    assert!(n("b").row < n("x").row, "the critical task is drawn first in its column");
}

#[test]
fn colours_follow_the_state_and_a_merged_task_is_merged() {
    let g = fold(&[
        task("q", &[], Some("queued")),
        task("r", &[], Some("running")),
        task("n", &[], Some("needs_you")),
        task("i", &[], Some("interrupted")),
        task("f", &[], Some("stopped")),
        task("d", &[], Some("done")),
        task("w", &["ghost"], Some("done")),
        Event::from_json(&json!({"kind":"task","at":2,"by":"core","v":"1.0","task":"m","state":"done","merge":{"status":"merged","how":"squash","hash":"abc"}})).unwrap(),
    ])
    .graph;
    let c = |id: &str| colour_of(g.nodes.iter().find(|n| n.id == id).unwrap());
    assert_eq!(c("q"), NodeColour::Queued);
    assert_eq!(c("r"), NodeColour::Running);
    assert_eq!(c("n"), NodeColour::NeedsYou);
    assert_eq!(c("i"), NodeColour::Interrupted);
    assert_eq!(c("f"), NodeColour::Failed);
    assert_eq!(c("d"), NodeColour::Done);
    assert_eq!(c("m"), NodeColour::Merged);
    assert_eq!(c("ghost"), NodeColour::Unknown, "a missing id is shown, not dropped");
    for col in [NodeColour::Queued, NodeColour::Running, NodeColour::NeedsYou, NodeColour::Interrupted, NodeColour::Failed, NodeColour::Done, NodeColour::Merged, NodeColour::Unknown] {
        assert!(!col.word().is_empty());
    }
}

#[test]
fn a_failed_or_interrupted_node_offers_retry_or_resume_and_every_node_opens() {
    assert_eq!(node_actions(NodeColour::Interrupted), vec![NodeAction::Open, NodeAction::Resume]);
    assert_eq!(node_actions(NodeColour::Failed), vec![NodeAction::Open, NodeAction::Retry]);
    for c in [NodeColour::Queued, NodeColour::Running, NodeColour::NeedsYou, NodeColour::Done, NodeColour::Merged] {
        assert_eq!(node_actions(c), vec![NodeAction::Open], "{c:?}");
    }
    assert!(node_actions(NodeColour::Unknown).is_empty(), "an unknown node has no page to open");
}

#[test]
fn a_cycle_still_lays_out_and_the_words_are_kept() {
    let g = fold(&[task("a", &["b"], None), task("b", &["a"], None), task("c", &[], None)]).graph;
    assert!(!g.refused.is_empty());
    let l = layout(&g);
    assert_eq!(l.nodes.len(), 3);
    assert!(l.notes.iter().any(|n| n.contains("waits for")), "{:?}", l.notes);
}

#[test]
fn the_plain_list_indents_by_column_and_names_the_state_and_the_action() {
    let lines = plain_list(&diamond());
    assert_eq!(lines.len(), 4);
    assert!(lines[0].starts_with("a ") && lines[0].contains("done"), "{lines:?}");
    let d = lines.iter().find(|l| l.trim_start().starts_with("d ")).unwrap();
    assert!(d.starts_with("    "), "d is two columns in: {d:?}");
    let c = lines.iter().find(|l| l.trim_start().starts_with("c ")).unwrap();
    assert!(c.contains("interrupted") && c.contains("Resume"), "{c}");
}

#[test]
fn small_windows_get_the_plain_list() {
    assert!(use_plain_list(360));
    assert!(use_plain_list(599));
    assert!(!use_plain_list(800));
    assert!(!use_plain_list(1280));
}

#[test]
fn an_empty_graph_lays_out_to_nothing() {
    let l = layout(&Graph::default());
    assert!(l.nodes.is_empty() && l.cols == 0 && l.rows == 0);
    assert!(plain_list(&Graph::default()).is_empty());
}
