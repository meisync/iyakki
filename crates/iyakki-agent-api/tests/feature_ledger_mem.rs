//! F-IDE-87: the fake core's ledger (`MemFeatureLedger`) and the facade getter `HostProbeFacet::feature_ledger`.
//! Written first (red): neither exists when this file is added.
use iyakki_agent_api::{FeatureLedger, HostProbeFacet, LedgerChange, LedgerRow, MemFeatureLedger, NoS6B, LEDGER_UNAVAILABLE};
use std::path::Path;

fn row(id: &str) -> LedgerRow {
    LedgerRow { id: id.into(), title: format!("title {id}"), merge: "open".into(), ..Default::default() }
}

#[test]
fn a_facade_with_no_ledger_refuses_in_words_by_default() {
    let l = NoS6B.feature_ledger(Path::new("/nonexistent"));
    assert_eq!(l.rows("ann").unwrap_err(), LEDGER_UNAVAILABLE);
    assert_eq!(l.card("ann").unwrap_err(), LEDGER_UNAVAILABLE);
}

#[test]
fn each_person_sees_only_their_own_rows() {
    let m = MemFeatureLedger::new();
    m.put("ann", row("F-A-1"));
    m.put("bob", row("F-B-1"));
    let ids: Vec<String> = m.rows("ann").unwrap().into_iter().map(|r| r.id).collect();
    assert_eq!(ids, vec!["F-A-1"]);
    assert!(m.rows("nobody").unwrap().is_empty());
}

#[test]
fn a_change_without_the_yes_is_only_the_question_and_writes_nothing() {
    let m = MemFeatureLedger::new();
    m.put("ann", row("F-A-1"));
    let r = m.change("ann", LedgerChange::Park, "F-A-1", "later", "", &[], false).unwrap();
    assert!(!r.done);
    assert!(r.text.contains("Park F-A-1"));
    assert_eq!(m.rows("ann").unwrap()[0].merge, "open");
    let r = m.change("ann", LedgerChange::Park, "F-A-1", "later", "", &[], true).unwrap();
    assert!(r.done);
    assert_eq!(m.rows("ann").unwrap()[0].merge, "parked: later");
}

#[test]
fn a_park_needs_a_reason_and_a_known_feature() {
    let m = MemFeatureLedger::new();
    m.put("ann", row("F-A-1"));
    assert!(m.change("ann", LedgerChange::Park, "F-A-1", "  ", "", &[], true).is_err());
    assert!(m.change("ann", LedgerChange::Park, "F-X-9", "why", "", &[], true).is_err());
    assert!(m.change("bob", LedgerChange::Park, "F-A-1", "why", "", &[], true).is_err(), "another person's feature is not in bob's ledger");
}

#[test]
fn the_story_the_merge_the_import_and_the_auto_resume_setting_of_the_fake_ledger_follow_the_rules() {
    let m = MemFeatureLedger::new();
    m.put("ann", row("F-A-1"));
    assert_eq!(m.detail("ann", "F-A-1").unwrap().title, "title F-A-1");
    assert!(m.detail("bob", "F-A-1").is_err(), "another account's feature is not in bob's ledger");
    let q = m.merge("ann", "F-A-1", false).unwrap();
    assert!(!q.done && q.text.contains("F-A-1"));
    assert_eq!(m.rows("ann").unwrap()[0].merge, "open", "a question merges nothing");
    assert!(m.merge("ann", "F-A-1", true).unwrap().done);
    assert!(m.merge("ann", "F-A-1", true).is_err(), "merged already");
    assert!(!m.import("ann", false).unwrap().done);
    assert!(m.import("ann", true).unwrap().done);
    // F-IDE-80: off when never set, an "on" names an agent, and it asks first
    assert_eq!(m.auto_resume("ann").unwrap(), iyakki_agent_api::LedgerAutoResume::default());
    assert!(m.set_auto_resume("ann", true, &[], true).is_err());
    let q = m.set_auto_resume("ann", true, &["copilot".to_string()], false).unwrap();
    assert!(!q.done && q.text.contains("copilot"));
    assert!(!m.auto_resume("ann").unwrap().enabled, "a question changes nothing");
    assert!(m.set_auto_resume("ann", true, &["copilot".to_string()], true).unwrap().done);
    assert_eq!(m.auto_resume("ann").unwrap().agents, vec!["copilot"]);
    assert!(!m.auto_resume("bob").unwrap().enabled, "the setting is the account's own");
}

// F-SDK-7411: the feature map is read-only, one account's own, and a workspace without a feature file says so in words.
#[test]
fn the_feature_map_is_the_accounts_own_and_a_missing_file_is_said_in_words() {
    use iyakki_agent_api::{LedgerGroup, NO_FEATURE_FILE};
    let m = MemFeatureLedger::new();
    m.put_groups("ann", vec![LedgerGroup { group: 1, id: "F-A-1".into(), status: "planned".into(), title: "A".into(), waits_for: vec![] }]);
    assert_eq!(m.groups("ann").unwrap()[0].id, "F-A-1");
    assert_eq!(m.groups("bob").unwrap_err(), NO_FEATURE_FILE);
    assert_eq!(NO_FEATURE_FILE, "no feature file in this workspace");
    assert_eq!(iyakki_agent_api::NoLedger.groups("ann").unwrap_err(), LEDGER_UNAVAILABLE);
}
