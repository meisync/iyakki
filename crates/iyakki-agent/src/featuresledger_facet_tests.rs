//! Tests of the real feature-ledger facet (F-IDE-72), written first (docs/development/TDD-RULE.md): the person's own ledger only, a change asks
//! first and writes nothing before the yes, a secret in typed text is refused, the writer is named by the account, park keeps the reason.
use super::*;
use iyakki_agent_api::{FeatureLedger, LedgerChange};
use iyakki_shared::featureledger::{fold, FeatureStore};
use iyakki_shared::featureledger_auto::{record_start, StartInfo};

fn tmpdir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-flf-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn start(d: &std::path::Path, user: &str, id: &str, boot: &str) {
    let store = crate::featuretools::open_person_ledger(d, user).unwrap();
    record_start(&*store, &StartInfo { feature: id.into(), title: format!("{id} title"), summary: "s".into(), branch: format!("b/{id}"), base: None, agent_kind: "claude-code".into(), model: None, session: Some("sess".into()), boot: boot.into() }, 10).unwrap();
}

#[test]
fn a_person_sees_only_their_own_ledger() {
    let d = tmpdir("own");
    start(&d, "ann", "F-A-1", "b1");
    start(&d, "bob", "F-B-1", "b1");
    let f = RealFeatureLedger::new(&d);
    let rows = f.rows("ann").unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].id.as_str(), rows[0].branch.as_str(), rows[0].agent.as_str(), rows[0].state.as_str()), ("F-A-1", "b/F-A-1", "claude-code", "running"));
    assert_eq!(f.rows("bob").unwrap()[0].id, "F-B-1");
    assert!(f.rows("../evil").is_err(), "a name that is not an account is refused");
}

#[test]
fn a_change_without_the_yes_is_only_the_question_and_writes_nothing() {
    let d = tmpdir("ask");
    start(&d, "ann", "F-A-1", "b1");
    let f = RealFeatureLedger::new(&d);
    let r = f.change("ann", LedgerChange::Note, "F-A-1", "remember the plan", "", &[], false).unwrap();
    assert!(!r.done && r.text.contains("F-A-1") && !r.text.contains("remember the plan"), "{r:?}");
    let store = crate::featuretools::open_person_ledger(&d, "ann").unwrap();
    assert!(fold(&store.events("F-A-1").unwrap()).notes.is_empty());
}

#[test]
fn decide_note_and_park_are_written_by_the_account_and_a_decision_needs_its_reason() {
    let d = tmpdir("write");
    start(&d, "ann", "F-A-1", "b1");
    let f = RealFeatureLedger::new(&d);
    assert!(f.change("ann", LedgerChange::Decide, "F-A-1", "use a table", "", &[], true).unwrap_err().contains("why"));
    assert!(f.change("ann", LedgerChange::Decide, "F-A-1", "use a table", "it is simple", &[], true).unwrap().done);
    assert!(f.change("ann", LedgerChange::Note, "F-A-1", "ping me", "", &[], true).unwrap().done);
    assert!(f.change("ann", LedgerChange::Park, "F-A-1", "waiting for the owner", "", &[], true).unwrap().done);
    let store = crate::featuretools::open_person_ledger(&d, "ann").unwrap();
    let x = fold(&store.events("F-A-1").unwrap());
    assert_eq!(x.decisions[0].decided_by.as_deref(), Some("ann"), "named by the account, not by what the screen says");
    assert_eq!(x.notes.len(), 1);
    assert_eq!(f.rows("ann").unwrap()[0].merge, "parked: waiting for the owner");
    assert!(f.change("ann", LedgerChange::Park, "F-A-1", "", "", &[], true).is_err(), "a park needs its reason");
}

#[test]
fn a_secret_in_the_typed_text_is_refused_and_an_unknown_feature_is_said() {
    let d = tmpdir("secret");
    start(&d, "ann", "F-A-1", "b1");
    let f = RealFeatureLedger::new(&d);
    let key = format!("{}{}", "ghp_", "abcdefghijklmnopqrstuvwxyz0123456789AB");
    assert!(f.change("ann", LedgerChange::Note, "F-A-1", &format!("token {key}"), "", &[], true).is_err());
    assert!(f.change("ann", LedgerChange::Note, "F-NOPE-1", "hello", "", &[], true).unwrap_err().contains("not in the ledger"));
}

#[test]
fn the_card_lists_the_interrupted_and_resume_queues_only_the_named_ones() {
    let d = tmpdir("card");
    start(&d, "ann", "F-A-1", "old");
    start(&d, "ann", "F-A-2", "old");
    let store = crate::featuretools::open_person_ledger(&d, "ann").unwrap();
    iyakki_shared::featureledger_auto::detect_restart(&*store, "new", Some("reboot"), 20).unwrap();
    let f = RealFeatureLedger::new(&d);
    let card = f.card("ann").unwrap();
    assert_eq!(card.len(), 2);
    assert_eq!(card[0].cause, "reboot");
    assert!(card[0].how.contains("session"), "{}", card[0].how);
    let q = f.change("ann", LedgerChange::Resume, "", "", "", &["F-A-2".into()], false).unwrap();
    assert!(!q.done && q.text.contains("F-A-2"));
    let r = f.change("ann", LedgerChange::Resume, "", "", "", &["F-A-2".into()], true).unwrap();
    assert!(r.done && r.text.contains("Nothing has started"), "{r:?}");
    assert_eq!(fold(&store.events("F-A-2").unwrap()).state, Some(iyakki_shared::featureledger::StateName::Queued));
    assert_eq!(fold(&store.events("F-A-1").unwrap()).state, Some(iyakki_shared::featureledger::StateName::Interrupted), "the other stays");
    let l = f.change("ann", LedgerChange::Leave, "", "", "", &[], true).unwrap();
    assert!(l.done);
    assert_eq!(fold(&store.events("F-A-1").unwrap()).state, Some(iyakki_shared::featureledger::StateName::Stopped));
}

// ---- F-IDE-85, F-IDE-86: the story and the merge/import words, written before `detail`, `merge` and `import` of the real facet

#[test]
fn the_story_holds_summary_decisions_with_reasons_notes_agents_and_is_the_accounts_own() {
    let d = tmpdir("story");
    start(&d, "ann", "F-A-1", "b1");
    start(&d, "bob", "F-B-1", "b1");
    let f = RealFeatureLedger::new(&d);
    f.change("ann", LedgerChange::Decide, "F-A-1", "use a table", "it is simple", &[], true).unwrap();
    f.change("ann", LedgerChange::Note, "F-A-1", "ping me", "", &[], true).unwrap();
    let s = f.detail("ann", "F-A-1").unwrap();
    assert_eq!((s.id.as_str(), s.summary.as_str(), s.branch.as_str()), ("F-A-1", "s", "b/F-A-1"));
    assert_eq!(s.decisions, vec![("use a table".to_string(), "it is simple".to_string(), "ann".to_string())]);
    assert_eq!(s.notes.len(), 1);
    assert!(s.notes[0].contains("ping me"));
    assert!(s.agents.iter().any(|a| a.contains("claude-code")), "{:?}", s.agents);
    assert!(f.detail("ann", "F-B-1").unwrap_err().contains("not in the ledger"), "another account's feature is not here");
    assert!(f.detail("ann", "../x").is_err());
}

#[test]
fn the_graph_of_a_story_is_laid_out_by_the_models_own_layout() {
    let d = tmpdir("graph");
    start(&d, "ann", "F-A-1", "b1");
    let store = crate::featuretools::open_person_ledger(&d, "ann").unwrap();
    for (id, dep) in [("T1", None), ("T2", Some("T1"))] {
        let mut j = serde_json::json!({"kind": "task", "at": 20, "by": "ann", "v": iyakki_shared::featureledger::SCHEMA_VERSION, "task": id, "title": format!("{id} work"), "state": "running"});
        if let Some(dep) = dep {
            j["depends_on"] = serde_json::json!([dep]);
        }
        store.append("F-A-1", &Event::from_json(&j).unwrap()).unwrap();
    }
    let s = RealFeatureLedger::new(&d).detail("ann", "F-A-1").unwrap();
    assert_eq!(s.nodes.len(), 2, "{:?}", s.nodes);
    let t2 = s.nodes.iter().find(|n| n.id == "T2").unwrap();
    let t1 = s.nodes.iter().find(|n| n.id == "T1").unwrap();
    assert!(t2.col > t1.col, "a task that waited is further right");
    assert_eq!(s.cols, 2);
    assert_eq!(s.edges.len(), 1);
    assert!(!s.plain.is_empty());
}

#[test]
fn merge_and_import_say_in_words_that_the_workspace_part_is_not_built_instead_of_the_generic_refusal() {
    let d = tmpdir("merge");
    start(&d, "ann", "F-A-1", "b1");
    let f = RealFeatureLedger::new(&d);
    let e = f.merge("ann", "F-A-1", true).unwrap_err();
    assert!(e.contains("workspace"), "{e}");
    let e = f.import("ann", true).unwrap_err();
    assert!(e.contains("workspace"), "{e}");
    assert!(f.merge("ann", "F-NOPE-1", true).unwrap_err().contains("not in the ledger"), "an unknown feature is said first");
}

// ---- F-IDE-80: the setting file through the facet

#[test]
fn the_auto_resume_setting_is_off_by_default_asks_first_names_agents_and_is_the_accounts_own() {
    let d = tmpdir("auto");
    start(&d, "ann", "F-A-1", "b1");
    start(&d, "bob", "F-B-1", "b1");
    let f = RealFeatureLedger::new(&d);
    assert!(!f.auto_resume("ann").unwrap().enabled);
    assert!(f.set_auto_resume("ann", true, &[], true).is_err(), "on with nobody named is refused");
    assert!(f.set_auto_resume("ann", true, &["a b".to_string()], true).is_err(), "a name with a space is refused");
    assert!(f.set_auto_resume("ann", true, &["../x".to_string()], true).is_err());
    let q = f.set_auto_resume("ann", true, &["copilot".to_string()], false).unwrap();
    assert!(!q.done && q.text.contains("copilot"));
    assert!(!f.auto_resume("ann").unwrap().enabled, "the question wrote nothing");
    assert!(f.set_auto_resume("ann", true, &["copilot".to_string()], true).unwrap().done);
    assert_eq!(f.auto_resume("ann").unwrap().agents, vec!["copilot".to_string()]);
    assert!(!f.auto_resume("bob").unwrap().enabled, "bob's setting is his own");
    // the file the core reads at the AI IDE's start is the one written
    let store = crate::featuretools::open_person_ledger(&d, "ann").unwrap();
    assert!(crate::ideledger::load_auto_resume(&store.root().join("auto-resume.json")).enabled);
    assert!(f.set_auto_resume("ann", false, &[], true).unwrap().done);
    assert!(!f.auto_resume("ann").unwrap().enabled);
}
