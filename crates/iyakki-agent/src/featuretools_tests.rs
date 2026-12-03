//! Tests of the feature ledger chat tools (F-IDE-31, and `feature_interrupted` / `feature_resume` of F-IDE-37). Written first.
use super::*;
use crate::agent::{Risk, Tools};
use iyakki_shared::featureledger::{fold, FeatureStore, MemStore, StateName};
use iyakki_shared::featureledger_auto::{detect_restart, record_start, StartInfo};
use serde_json::json;
use std::sync::Arc;

fn start(feature: &str, branch: &str, agent: &str) -> StartInfo {
    StartInfo { feature: feature.into(), title: format!("{feature} title"), summary: "does a thing".into(), branch: branch.into(), base: None, agent_kind: agent.into(), model: None, session: Some("s1".into()), boot: "boot-1".into() }
}

fn world() -> Arc<MemStore> {
    let s = Arc::new(MemStore::new());
    record_start(&*s, &start("F-A-1", "b/a", "copilot"), 10).unwrap();
    record_start(&*s, &start("F-B-2", "b/b", "haiku"), 11).unwrap();
    s
}

fn call(s: &Arc<MemStore>, who: &str, name: &str, args: serde_json::Value) -> Result<String, String> {
    super::call(&**s, who, name, &args, 100)
}

/// F-SDK-7411 (red first: `feature_progress` was an unknown tool). Impl and Test come from the recorded row changes (the last numbers of each row, never typed),
/// the last test run is named, and each task shows agent, model, start, end and tokens only when the agent reported them.
/// F-SDK-7411: the tokens the runner wrote when the agent reported them show on the task they belong to (the window from the agent's start to the next
/// task's), the last report of a window wins (the numbers are running totals), and a task with none still says `tokens unknown`.
#[test]
fn tokens_written_by_the_runner_show_on_their_own_task_and_the_last_report_wins() {
    use iyakki_shared::featureledger_auto::{record_done, record_start, record_tokens, StartInfo};
    let s = world();
    let start = |agent: &str, at: u64| record_start(&*s, &StartInfo { feature: "F-T-1".into(), title: "T".into(), summary: "s".into(), branch: format!("b/{agent}"), base: None, agent_kind: agent.into(), model: None, session: None, boot: "b1".into() }, at).unwrap();
    start("copilot", 100);
    record_tokens(&*s, "F-T-1", 400, "task-manager", 110).unwrap();
    record_tokens(&*s, "F-T-1", 900, "task-manager", 120).unwrap();
    record_done(&*s, "F-T-1", "b1", 130).unwrap();
    start("builtin", 200);
    let t = call(&s, "assistant", "feature_progress", json!({"id": "F-T-1"})).unwrap();
    assert!(t.contains("copilot · started 100 · ended 200 · 900 tokens"), "{t}");
    assert!(t.lines().any(|l| l.starts_with("- builtin · started 200") && l.ends_with("tokens unknown")), "{t}");
}

#[test]
fn progress_gives_the_recorded_row_numbers_the_last_test_run_and_the_tokens_only_when_reported() {
    use iyakki_shared::featureledger_auto::{record_done, record_row_change, record_test_run};
    let s = world();
    record_row_change(&*s, "F-A-1", "F-SDK-1", (0, 0), (40, 10), "task-manager", 20).unwrap();
    record_row_change(&*s, "F-A-1", "F-SDK-1", (40, 10), (60, 30), "task-manager", 30).unwrap();
    record_row_change(&*s, "F-A-1", "F-SDK-2", (0, 0), (100, 50), "task-manager", 31).unwrap();
    record_test_run(&*s, "F-A-1", "cargo test -p x", "green", 12, 0, "mac", "task-manager", 32).unwrap();
    // a second task whose agent reported its tokens
    let agent = iyakki_shared::featureledger::Event::from_json(&json!({"kind": "agent", "at": 40, "by": "task-manager", "v": "1.0", "agent_kind": "claude-code", "model": "sonnet", "tokens": 1234})).unwrap();
    s.append("F-A-1", &agent).unwrap();
    record_done(&*s, "F-A-1", "boot-1", 50).unwrap();
    let t = call(&s, "assistant", "feature_progress", json!({"id": "F-A-1"})).unwrap();
    for needle in ["Row F-SDK-1: Impl 60 · Test 30", "Row F-SDK-2: Impl 100 · Test 50", "Overall: Impl 80 · Test 40 · progress 60 over 2 rows", "Last unit-test run [green]: 12 passed, 0 failed (cargo test -p x)", "Tasks (2):", "copilot", "tokens unknown", "claude-code (sonnet) · started 40 · ended 50 · 1234 tokens"] {
        assert!(t.contains(needle), "missing {needle}: {t}");
    }
    assert!(call(&s, "assistant", "feature_progress", json!({"id": "F-NOPE"})).unwrap_err().contains("not in the ledger"));
    assert!(call(&s, "assistant", "feature_progress", json!({})).unwrap_err().contains("say which feature"));
    // a feature with no row seen to change says so instead of inventing a number
    let b = call(&s, "assistant", "feature_progress", json!({"id": "F-B-2"})).unwrap();
    assert!(b.contains("Rows: none recorded") && b.contains("Last unit-test run: none recorded"), "{b}");
    assert_eq!(defs().iter().find(|d| d.spec.name == "feature_progress").unwrap().risk, Risk::Safe);
}

#[test]
fn handles_names_the_seven_tools_and_nothing_else() {
    for n in ["feature_list", "feature_show", "feature_progress", "feature_decide", "feature_note", "feature_interrupted", "feature_resume"] {
        assert!(handles(n), "{n}");
    }
    assert!(!handles("board_list") && !handles("note_add"));
}

#[test]
fn reads_are_safe_and_writes_ask() {
    let d = defs();
    let risk = |n: &str| d.iter().find(|t| t.spec.name == n).unwrap_or_else(|| panic!("{n} missing")).risk;
    for n in ["feature_list", "feature_show", "feature_interrupted"] {
        assert_eq!(risk(n), Risk::Safe, "{n}");
    }
    for n in ["feature_decide", "feature_note", "feature_resume"] {
        assert_eq!(risk(n), Risk::Ask, "{n}");
    }
    assert!(d.iter().all(|t| t.spec.schema["type"] == "object"));
}

#[test]
fn list_shows_branch_merge_agent_and_state_and_filters() {
    let s = world();
    let all = call(&s, "assistant", "feature_list", json!({})).unwrap();
    assert!(all.contains("F-A-1") && all.contains("b/a") && all.contains("copilot") && all.contains("running"), "{all}");
    let one = call(&s, "assistant", "feature_list", json!({"filter": "haiku"})).unwrap();
    assert!(one.contains("F-B-2") && !one.contains("F-A-1"), "{one}");
    let none = call(&s, "assistant", "feature_list", json!({"filter": "zzz"})).unwrap();
    assert!(none.contains("No feature matches"), "{none}");
}

#[test]
fn list_on_an_empty_ledger_says_so() {
    let s = Arc::new(MemStore::new());
    assert!(call(&s, "assistant", "feature_list", json!({})).unwrap().contains("nothing recorded"));
}

#[test]
fn show_gives_the_decisions_with_their_reasons_before_an_agent_starts() {
    let s = world();
    call(&s, "Claude Code", "feature_decide", json!({"id": "F-A-1", "what": "use the release's GIT app", "why": "it is tested", "alternatives": ["the lane's"], "links": ["commit:abc"]})).unwrap();
    let t = call(&s, "assistant", "feature_show", json!({"id": "F-A-1"})).unwrap();
    for needle in ["F-A-1 title", "b/a", "use the release's GIT app", "it is tested", "the lane's", "commit:abc", "Claude Code"] {
        assert!(t.contains(needle), "missing {needle}: {t}");
    }
    assert!(call(&s, "assistant", "feature_show", json!({"id": "F-NOPE"})).unwrap_err().contains("not in the ledger"));
    assert!(call(&s, "assistant", "feature_show", json!({})).unwrap_err().contains("`id`"));
}

#[test]
fn decide_is_recorded_under_the_callers_name_and_needs_a_reason() {
    let s = world();
    let e = call(&s, "Copilot", "feature_decide", json!({"id": "F-A-1", "what": "x"})).unwrap_err();
    assert!(e.contains("why"), "{e}");
    call(&s, "Copilot", "feature_decide", json!({"id": "F-A-1", "what": "x", "why": "y"})).unwrap();
    let f = fold(&s.events("F-A-1").unwrap());
    assert_eq!(f.decisions[0].decided_by.as_deref(), Some("agent:Copilot"));
    // the person is recorded as the person
    call(&s, "person", "feature_decide", json!({"id": "F-A-1", "what": "x2", "why": "y2"})).unwrap();
    let f = fold(&s.events("F-A-1").unwrap());
    assert_eq!(f.decisions[1].decided_by.as_deref(), Some("person"));
}

#[test]
fn note_is_recorded_and_an_empty_one_refused() {
    let s = world();
    call(&s, "Copilot", "feature_note", json!({"id": "F-B-2", "text": "blocked on the key"})).unwrap();
    assert_eq!(fold(&s.events("F-B-2").unwrap()).notes[0].text, "blocked on the key");
    assert!(call(&s, "Copilot", "feature_note", json!({"id": "F-B-2", "text": " "})).is_err());
}

#[test]
fn a_note_that_holds_a_secret_is_refused() {
    let s = world();
    let e = call(&s, "Copilot", "feature_note", json!({"id": "F-B-2", "text": "the token is ghp_abcdefghijklmnopqrstuvwxyz0123456789"})).unwrap_err();
    assert!(e.contains("secret") || e.contains("credential"), "{e}");
    assert!(fold(&s.events("F-B-2").unwrap()).notes.is_empty());
}

#[test]
fn interrupted_lists_the_card_in_words_and_resume_queues_only_what_is_named() {
    let s = world();
    assert!(call(&s, "assistant", "feature_interrupted", json!({})).unwrap().contains("Nothing was interrupted"));
    detect_restart(&*s, "boot-2", Some("update"), 50).unwrap();
    let t = call(&s, "assistant", "feature_interrupted", json!({})).unwrap();
    assert!(t.contains("2 tasks were running when this computer restarted"), "{t}");
    assert!(t.contains("F-A-1") && t.contains("continues its own session") && t.contains("F-B-2") && t.contains("cannot continue"), "{t}");
    let r = call(&s, "person", "feature_resume", json!({"ids": ["F-A-1"]})).unwrap();
    assert!(r.contains("queued") && r.contains("F-A-1") && r.contains("approvals"), "{r}");
    assert_eq!(fold(&s.events("F-A-1").unwrap()).state, Some(StateName::Queued));
    assert_eq!(fold(&s.events("F-B-2").unwrap()).state, Some(StateName::Interrupted));
    // nothing named: refused in words, nothing happens
    let e = call(&s, "person", "feature_resume", json!({})).unwrap_err();
    assert!(e.contains("ids") && e.contains("all"), "{e}");
    // all: the rest
    call(&s, "person", "feature_resume", json!({"all": true})).unwrap();
    assert_eq!(fold(&s.events("F-B-2").unwrap()).state, Some(StateName::Queued));
}

#[test]
fn describe_names_what_the_approval_would_do() {
    let d = describe("feature_decide", &json!({"id": "F-A-1", "what": "use X"}));
    assert!(d.contains("F-A-1") && d.contains("use X"), "{d}");
    assert!(describe("feature_resume", &json!({"all": true})).contains("every interrupted"));
    assert!(describe("feature_note", &json!({"id": "F-A-1"})).contains("F-A-1"));
}

#[test]
fn the_ledger_of_a_person_lives_under_their_home_data_folder_and_survives_reopening() {
    let d = std::env::temp_dir().join(format!("iyakki-ftools-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let store = open_person_ledger(&d, "alice").expect("the ledger opens");
    record_start(&*store, &start("F-A-1", "b/a", "copilot"), 10).unwrap();
    let again = open_person_ledger(&d, "alice").unwrap();
    assert_eq!(again.features().unwrap(), vec!["F-A-1".to_string()]);
    // another person has their own, empty ledger
    assert!(open_person_ledger(&d, "bob").unwrap().features().unwrap().is_empty());
    assert!(open_person_ledger(&d, "../outside").is_err(), "a user name cannot leave its folder");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_unknown_tool_name_is_an_error() {
    let s = world();
    assert!(call(&s, "x", "feature_zap", json!({})).is_err());
}
