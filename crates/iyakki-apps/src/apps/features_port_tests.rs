//! Tests of `CoreFeaturesPort` (F-IDE-87, F-IDE-85, F-IDE-86) over the fake core's ledger (`MemFeatureLedger`): the person's own ledger only,
//! a refusal in words, empty ticks refused, the import asks first, only the feature id goes down on a merge.
use super::*;
use iyakki_agent_api::{LedgerCard, LedgerNode, LedgerRow, MemFeatureLedger, NoLedger};
use iyakki_ui_sdk::features::FeaturesPort;

fn row(id: &str) -> LedgerRow {
    LedgerRow { id: id.into(), title: format!("title {id}"), branch: format!("b/{id}"), merge: "open".into(), agent: "claude-code".into(), state: "running".into(), ..Default::default() }
}

fn port(l: &Arc<MemFeatureLedger>, user: &str) -> CoreFeaturesPort {
    CoreFeaturesPort::new(l.clone(), user)
}

#[test]
fn the_list_is_the_signed_in_persons_own_ledger_mapped_to_plain_lines() {
    let l = Arc::new(MemFeatureLedger::new());
    l.put("ann", row("F-A-1"));
    l.put("bob", row("F-B-1"));
    let lines = port(&l, "ann").list().unwrap();
    assert_eq!(lines.len(), 1);
    assert_eq!((lines[0].id.as_str(), lines[0].branch.as_str(), lines[0].agent.as_str()), ("F-A-1", "b/F-A-1", "claude-code"));
}

#[test]
fn a_core_with_no_ledger_is_unavailable_and_any_other_refusal_is_a_sentence() {
    let mut p = CoreFeaturesPort::new(Arc::new(NoLedger), "ann");
    assert_eq!(p.list().unwrap_err(), FeaturesError::Unavailable);
    let l = Arc::new(MemFeatureLedger::new());
    match port(&l, "ann").detail("F-NOPE-1").unwrap_err() {
        FeaturesError::Refused(s) => assert!(s.contains("not in the ledger"), "{s}"),
        e => panic!("{e:?}"),
    }
}

#[test]
fn the_story_carries_the_graph_with_its_offers() {
    let l = Arc::new(MemFeatureLedger::new());
    l.put("ann", row("F-A-1"));
    l.put_detail(
        "ann",
        LedgerDetail {
            id: "F-A-1".into(),
            title: "title".into(),
            summary: "the summary".into(),
            decisions: vec![("use a table".into(), "it is simple".into(), "ann".into())],
            nodes: vec![
                LedgerNode { id: "T1".into(), label: "T1 work".into(), colour: "done".into(), critical: true, ..Default::default() },
                LedgerNode { id: "T2".into(), label: "T2 work".into(), col: 1, colour: "interrupted".into(), resume: true, ..Default::default() },
                LedgerNode { id: "T3".into(), label: "T3 work".into(), col: 1, row: 1, colour: "failed".into(), retry: true, ..Default::default() },
            ],
            edges: vec![(1, 0)],
            cols: 2,
            rows: 2,
            ..Default::default()
        },
    );
    let d = port(&l, "ann").detail("F-A-1").unwrap();
    assert_eq!(d.summary, "the summary");
    assert_eq!((d.decisions[0].what.as_str(), d.decisions[0].why.as_str()), ("use a table", "it is simple"));
    assert_eq!(d.dag.nodes[1].offers, vec![NodeDo::Resume]);
    assert_eq!(d.dag.nodes[2].offers, vec![NodeDo::Retry]);
    assert_eq!((d.dag.cols, d.dag.rows, d.dag.edges.clone()), (2, 2, vec![(1, 0)]));
}

#[test]
fn park_goes_to_the_core_with_the_reason_and_changes_the_row() {
    let l = Arc::new(MemFeatureLedger::new());
    l.put("ann", row("F-A-1"));
    let mut p = port(&l, "ann");
    assert!(p.park("F-A-1", "  ").is_err(), "a park needs its reason");
    assert!(p.park("F-A-1", "waiting").unwrap().contains("Parked"));
    assert_eq!(p.list().unwrap()[0].merge, "parked: waiting");
    assert!(port(&l, "bob").park("F-A-1", "mine now").is_err(), "another person's ledger is not reachable through a port bound to bob");
}

#[test]
fn ticking_nothing_never_resumes_everything() {
    let l = Arc::new(MemFeatureLedger::new());
    let card = |f: &str| LedgerCard { feature: f.into(), title: "t".into(), agent: "a".into(), cause: "reboot".into(), how: "h".into() };
    l.set_card("ann", vec![card("F-1"), card("F-2")]);
    let mut p = port(&l, "ann");
    assert!(p.choose(&CardChoice::Ticked(vec![])).is_err());
    assert_eq!(p.card().unwrap().len(), 2, "nothing was queued");
    assert!(p.choose(&CardChoice::NotNow).unwrap().contains("next opening"));
    assert_eq!(p.card().unwrap().len(), 2, "not now changes nothing");
    assert!(p.choose(&CardChoice::Ticked(vec!["F-1".into()])).unwrap().contains("1"));
    assert_eq!(p.card().unwrap().len(), 1);
    assert!(p.choose(&CardChoice::Leave).unwrap().contains("stopped"));
    assert!(p.card().unwrap().is_empty());
}

#[test]
fn a_merge_sends_only_the_feature_id_and_a_retry_is_said_to_be_unserved() {
    let l = Arc::new(MemFeatureLedger::new());
    l.put("ann", row("F-A-1"));
    let mut p = port(&l, "ann");
    assert!(p.merge("F-A-1").unwrap().contains("Merged"));
    assert!(p.merge("F-A-1").is_err(), "merged already");
    assert!(p.merge("--exec=evil").is_err(), "screen text is only ever an id of the ledger");
    assert!(matches!(p.node("F-A-1", "T3", NodeDo::Retry), Err(FeaturesError::Refused(s)) if s.contains("not served")));
}

#[test]
fn the_import_asks_first_and_only_the_second_press_is_the_yes() {
    let l = Arc::new(MemFeatureLedger::new());
    let mut p = port(&l, "ann");
    let first = p.import().unwrap();
    assert!(first.contains("Read the lane ledger") && first.contains("again"), "{first}");
    // another call in between disarms: the next press is a question again, not a yes
    p.list().unwrap();
    assert!(p.import().unwrap().contains("again"));
    assert!(p.import().unwrap().contains("Imported"), "the second press is the person's yes");
    assert!(p.import().unwrap().contains("again"), "and it asks again the next time");
}

// F-SDK-7411: the feature map through the port, written first.
#[test]
fn the_feature_map_is_the_cores_groups_mapped_and_a_workspace_without_a_file_says_so() {
    use iyakki_agent_api::LedgerGroup;
    let l = Arc::new(MemFeatureLedger::new());
    l.put_groups("ann", vec![LedgerGroup { group: 1, id: "F-A-2".into(), status: "partial".into(), title: "Two".into(), waits_for: vec![] }, LedgerGroup { group: 1, id: "F-A-1".into(), status: "planned".into(), title: "One".into(), waits_for: vec!["F-A-2 (partial)".into()] }]);
    let g = port(&l, "ann").groups().unwrap();
    assert_eq!((g[1].id.as_str(), g[1].waits_for.clone()), ("F-A-1", vec!["F-A-2 (partial)".to_string()]));
    assert_eq!(port(&l, "bob").groups().unwrap_err(), FeaturesError::Refused("no feature file in this workspace".into()));
    assert_eq!(CoreFeaturesPort::new(Arc::new(NoLedger), "ann").groups().unwrap_err(), FeaturesError::Unavailable);
}
