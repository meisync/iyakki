//! A workspace chat's run is an item of the ledger while it goes (F-IDE-109), written first: the events of the run (`RunEvent`) are what the ledger is told
//! (names only, never the answer or a prompt), a card waits for a person, a request through the ledger (stop, pause) is read between events and passed to the
//! run once, and the end of the run ends the item.
use super::*;
use iyakki_agent::work_ledger::forget_user;
use iyakki_agent_api::{NoWork, WorkApi};
use iyakki_shared::agent::RunEvent;

fn data(tag: &str) -> std::path::PathBuf {
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    iyakki_agent::testdir::outside_project("iyakki-rl", tag)
}

fn real(d: &std::path::Path) -> Arc<dyn WorkApi> {
    Arc::new(iyakki_agent::work_facet::RealWork::new(d))
}

fn ledger(w: &Arc<dyn WorkApi>, user: &str) -> RunLedger {
    RunLedger::begin(w.clone(), user, "proj", 7)
}

#[test]
fn a_run_is_an_item_while_it_goes_with_a_card_while_it_waits_and_ends_with_the_answer() {
    let d = data("life");
    let w = real(&d);
    let mut l = ledger(&w, "rl-ann");
    let id = l.work_id();
    let s = w.status("rl-ann", &id).unwrap();
    assert_eq!(s.state, "running", "{s:?}");
    assert_eq!(w.items("rl-ann", "proj", 10).unwrap()[0].title, "Chat run in proj", "the title names the workspace, never the prompt");
    l.event(&RunEvent::ToolResult { id: "c1".into(), name: "read_file".into(), ok: true, text: "SECRET FILE TEXT".into() });
    let s = w.status("rl-ann", &id).unwrap();
    assert!(s.last_text.contains("read_file") && !s.last_text.contains("SECRET"), "{s:?}");
    l.event(&RunEvent::Approval { id: "c2".into(), name: "run_command".into(), summary: "Run cargo test".into(), detail: "diff".into() });
    let s = w.status("rl-ann", &id).unwrap();
    assert_eq!((s.state.as_str(), s.card.clone()), ("needs_approval", Some(("c2".to_string(), "Run cargo test".to_string()))), "{s:?}");
    l.event(&RunEvent::Decision { id: "c2".into(), name: "run_command".into(), approved: true, by: "user".into() });
    assert_eq!(w.status("rl-ann", &id).unwrap().state, "running");
    l.event(&RunEvent::Final { text: "the whole answer text".into() });
    let s = w.status("rl-ann", &id).unwrap();
    assert_eq!(s.state, "succeeded");
    assert!(!s.last_text.contains("whole answer"), "{s:?}");
    forget_user(&d, "rl-ann");
}

#[test]
fn a_failed_or_stopped_run_ends_its_item_in_words_and_a_pause_is_reported_as_paused() {
    let d = data("ends");
    let w = real(&d);
    let mut a = RunLedger::begin(w.clone(), "rl-bob", "proj", 1);
    a.event(&RunEvent::Failed { error: "the model refused".into() });
    assert_eq!(w.status("rl-bob", &a.work_id()).unwrap().state, "failed");
    let mut b = RunLedger::begin(w.clone(), "rl-bob", "proj", 2);
    b.event(&RunEvent::Stopped { reason: "cancelled".into() });
    assert_eq!(w.status("rl-bob", &b.work_id()).unwrap().state, "cancelled");
    let mut c = RunLedger::begin(w.clone(), "rl-bob", "proj", 3);
    assert!(w.pause("rl-bob", &c.work_id(), true).unwrap().done);
    assert_eq!(c.control(), Some(RunControl::Pause));
    c.event(&RunEvent::Stopped { reason: "paused".into() });
    assert!(w.status("rl-bob", &c.work_id()).unwrap().paused, "a run that stopped because it was asked to pause says paused");
    forget_user(&d, "rl-bob");
}

#[test]
fn a_request_through_the_ledger_is_handed_to_the_run_once_and_a_core_without_a_ledger_asks_nothing() {
    let d = data("control");
    let w = real(&d);
    let mut l = ledger(&w, "rl-cy");
    assert_eq!(l.control(), None, "nothing asked");
    assert!(w.cancel("rl-cy", &l.work_id(), true).unwrap().done);
    assert_eq!(l.control(), Some(RunControl::Stop));
    assert_eq!(l.control(), None, "the run is told once");
    l.event(&RunEvent::Stopped { reason: "cancelled".into() });
    assert_eq!(w.status("rl-cy", &l.work_id()).unwrap().state, "cancelled");
    let mut none = RunLedger::begin(Arc::new(NoWork), "rl-cy", "proj", 9);
    none.event(&RunEvent::Final { text: "x".into() });
    assert_eq!(none.control(), None);
    forget_user(&d, "rl-cy");
}

#[test]
fn a_run_that_ends_without_saying_how_does_not_stay_running_in_the_ledger() {
    let d = data("close");
    let w = real(&d);
    let mut l = RunLedger::begin(w.clone(), "rl-dee", "proj", 1);
    l.close();
    let s = w.status("rl-dee", &l.work_id()).unwrap();
    assert_eq!(s.state, "failed", "{s:?}");
    let mut done = RunLedger::begin(w.clone(), "rl-dee", "proj", 2);
    done.event(&RunEvent::Final { text: "x".into() });
    done.close();
    assert_eq!(w.status("rl-dee", &done.work_id()).unwrap().state, "succeeded", "a closed run that had ended keeps its end");
    forget_user(&d, "rl-dee");
}

// F-IDE-142, written first: what the person sends from the agent inbox (the answer to the card, a message) is handed to the run once
#[test]
fn a_card_answer_and_a_message_sent_through_the_ledger_are_handed_to_the_run_once() {
    let d = data("inbox");
    let w = real(&d);
    let mut l = ledger(&w, "rl-di");
    assert_eq!(l.inbox(), Default::default(), "nothing sent");
    l.event(&RunEvent::Approval { id: "c2".into(), name: "run_command".into(), summary: "Run cargo test".into(), detail: String::new() });
    assert!(w.answer_card("rl-di", &l.work_id(), "c2", false, true).unwrap().done);
    assert!(w.tell("rl-di", &l.work_id(), "use the other file", true).unwrap().done);
    let got = l.inbox();
    assert_eq!(got.answer, Some(("c2".to_string(), false)));
    assert_eq!(got.messages, vec!["use the other file".to_string()]);
    assert_eq!(l.inbox(), Default::default(), "handed once");
    let mut none = RunLedger::begin(Arc::new(NoWork), "rl-di", "proj", 9);
    assert_eq!(none.inbox(), Default::default(), "a core without a ledger sends nothing");
    forget_user(&d, "rl-di");
}
