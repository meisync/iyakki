//! F-AI-18: the pending-work ledger waits for a work item. Written first (docs/development/TDD-RULE.md): a ticket of kind `work` follows an
//! item of the work ledger by its id, ends when the item ends, wakes the chat once with the batched result and survives a restart of the core.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use iyakki_sec::policy::{CliLevel, Policy, Role};
use serde_json::{json, Value};

use crate::agent::Tools;
use crate::pending::{Feed, Ledger, Source, State, Wake, WorkEnd};
use crate::pendingtools::PendingTools;
use crate::work_ledger::{SnapState, TaskSnap, WorkLedger};

struct Inner;
impl Tools for Inner {
    fn defs(&self) -> Vec<crate::agent::ToolDef> {
        vec![]
    }
    fn call(&self, name: &str, _: &Value) -> Result<String, String> {
        Err(format!("no {name}"))
    }
    fn describe(&self, name: &str, _: &Value) -> String {
        name.into()
    }
}

fn dir(tag: &str) -> PathBuf {
    crate::testdir::outside_project("iyakki-pw", tag)
}

/// A work source the test moves: id to how it stands.
type Book = Arc<Mutex<HashMap<String, WorkEnd>>>;

fn feed(book: &Book) -> Feed {
    let b = book.clone();
    let mut f = Feed::new("alice", "ws");
    f.work = Some(Arc::new(move |id: &str| b.lock().unwrap().get(id).cloned().unwrap_or(WorkEnd::Gone)));
    f
}

fn tools(d: &PathBuf, book: &Book) -> (PendingTools, Ledger) {
    let l = Ledger::open(&d.join("pending"), "alice");
    let mut p = Role::Admin.template();
    p.cli = CliLevel::Full;
    let t = PendingTools::new(Arc::new(Inner), l.clone(), feed(book), p, d);
    (t, l)
}

fn book(id: &str, e: WorkEnd) -> Book {
    Arc::new(Mutex::new(HashMap::from([(id.to_string(), e)])))
}

#[test]
fn wait_for_a_work_item_registers_a_work_ticket_and_the_end_wakes_the_chat_once_with_the_result() {
    let d = dir("wake");
    let b = book("task-t1", WorkEnd::Running);
    let (t, l) = tools(&d, &b);
    let out = t.call("wait_for", &json!({"work_id": "task-t1", "on_done": "tell the person the branch is ready"})).unwrap();
    assert!(out.contains("registered"), "{out}");
    let tk = l.list("ws").into_iter().find(|x| x.source == Source::Work).expect("a work ticket");
    assert_eq!((tk.key.as_str(), tk.state), ("task-t1", State::Running));
    // still running: nothing to say
    l.sync(&feed(&b));
    assert!(l.take_wake("ws", 0, None).is_none());
    // the item ends
    b.lock().unwrap().insert("task-t1".into(), WorkEnd::Ok("merged to main".into()));
    l.sync(&feed(&b));
    match l.take_wake("ws", 0, None) {
        Some(Wake::Turn { text, ids }) => {
            assert!(text.contains("merged to main") && text.contains("finished") && text.contains("tell the person the branch is ready"), "{text}");
            assert_eq!(ids.len(), 1);
        }
        other => panic!("{other:?}"),
    }
    l.sync(&feed(&b));
    assert!(l.take_wake("ws", 0, None).is_none(), "once per ticket");
}

#[test]
fn a_failed_stopped_or_vanished_item_ends_the_wait_in_its_own_words() {
    for (end, state, word) in [
        (WorkEnd::Failed("the build broke".into()), State::FinishedFailed, "the build broke"),
        (WorkEnd::Stopped("cancelled by the person".into()), State::Stopped, "cancelled by the person"),
        (WorkEnd::Gone, State::Lost, "no longer in the work ledger"),
    ] {
        let d = dir("ends");
        let b = book("w9", WorkEnd::Running);
        let (t, l) = tools(&d, &b);
        t.call("wait_for", &json!({"work_id": "w9"})).unwrap();
        b.lock().unwrap().insert("w9".into(), end.clone());
        if end == WorkEnd::Gone {
            b.lock().unwrap().remove("w9");
        }
        l.sync(&feed(&b));
        let tk = l.list("ws").into_iter().find(|x| x.source == Source::Work).unwrap();
        assert_eq!(tk.state, state, "{end:?}");
        assert!(tk.detail.contains(word), "{}", tk.detail);
    }
}

#[test]
fn an_item_that_is_already_over_or_unknown_is_said_not_registered() {
    let d = dir("over");
    let b = book("done1", WorkEnd::Ok("merged".into()));
    let (t, l) = tools(&d, &b);
    let out = t.call("wait_for", &json!({"work_id": "done1"})).unwrap();
    assert!(out.contains("already over") && out.contains("merged"), "{out}");
    let err = t.call("wait_for", &json!({"work_id": "nobody"})).unwrap_err();
    assert!(err.contains("nobody") && err.contains("work ledger"), "{err}");
    assert!(l.list("ws").is_empty(), "nothing was registered");
}

#[test]
fn without_a_work_source_the_wait_is_refused_in_words() {
    let d = dir("nosrc");
    let l = Ledger::open(&d.join("pending"), "alice");
    let mut p: Policy = Role::Admin.template();
    p.cli = CliLevel::Full;
    let t = PendingTools::new(Arc::new(Inner), l, Feed::new("alice", "ws"), p, &d);
    let err = t.call("wait_for", &json!({"work_id": "task-t1"})).unwrap_err();
    assert!(err.contains("work"), "{err}");
}

#[test]
fn a_work_ticket_carries_on_after_a_restart_because_the_work_ledger_remembers_the_item() {
    let d = dir("restart");
    let b = book("task-t2", WorkEnd::Running);
    let (t, l) = tools(&d, &b);
    t.call("wait_for", &json!({"work_id": "task-t2"})).unwrap();
    let path = d.join("pending/alice.json");
    let mut v: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    for tk in v["tickets"].as_array_mut().unwrap() {
        tk["boot"] = json!(1);
    }
    std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
    let l2 = Ledger::open(&d.join("pending"), "alice");
    assert_eq!(l2.list("ws").iter().find(|x| x.source == Source::Work).unwrap().state, State::Running, "not lost: the item is read again");
    drop(l);
}

#[test]
fn cancelling_the_wait_says_the_item_itself_keeps_going() {
    let d = dir("cancel");
    let b = book("task-t3", WorkEnd::Running);
    let (t, l) = tools(&d, &b);
    t.call("wait_for", &json!({"work_id": "task-t3"})).unwrap();
    let id = l.list("ws")[0].id.clone();
    let out = t.call("pending_cancel", &json!({"id": id})).unwrap();
    assert!(out.contains("work item itself keeps"), "{out}");
}

#[test]
fn the_wait_for_tool_names_work_id_in_its_schema_and_its_describe_line() {
    let d = dir("schema");
    let b = book("x", WorkEnd::Running);
    let (t, _) = tools(&d, &b);
    let def = t.defs().into_iter().find(|x| x.spec.name == "wait_for").unwrap();
    assert!(def.spec.schema["properties"].get("work_id").is_some());
    assert!(def.spec.description.contains("work_id"));
    assert!(t.describe("wait_for", &json!({"work_id": "task-t1"})).contains("task-t1"));
}

#[test]
fn the_real_reader_follows_an_item_of_the_work_ledger_to_its_end_and_never_reads_another_persons() {
    let d = dir("real");
    let c: crate::work_ledger::Clock = Arc::new(|| 1000);
    let w = WorkLedger::open(&d.join("alice-work"), c).unwrap();
    let read = crate::pendingwork::reader(w.clone());
    let snap = |st| TaskSnap { id: "task-t1".into(), title: "t".into(), workspace: "iyakki-src".into(), rows: vec![], branch: "b".into(), state: st, text: "merged to main".into(), pct: 100, cost_cents: 0, tokens: 0, card: None, needs_secret: false };
    w.observe(&snap(SnapState::Running)).unwrap();
    assert_eq!(read("task-t1"), WorkEnd::Running);
    w.observe(&snap(SnapState::Paused)).unwrap();
    assert_eq!(read("task-t1"), WorkEnd::Running, "paused is not over");
    w.observe(&snap(SnapState::Merged)).unwrap();
    assert!(matches!(read("task-t1"), WorkEnd::Ok(s) if s.contains("merged to main")));
    assert_eq!(read("task-other"), WorkEnd::Gone);
    // the item of a failed run
    let mut f = snap(SnapState::Failed);
    f.id = "task-t2".into();
    w.observe(&snap(SnapState::Running)).ok();
    let mut r = f.clone();
    r.state = SnapState::Running;
    w.observe(&r).unwrap();
    f.text = "tests failed".into();
    w.observe(&f).unwrap();
    assert!(matches!(read("task-t2"), WorkEnd::Failed(s) if s.contains("tests failed")));
}

// ---- F-IDE-163: the chat is woken for a work item that WAITS for the person, only when asked ----

#[test]
fn a_ticket_that_asked_wakes_the_chat_once_when_the_item_waits_for_the_person_and_one_that_did_not_stays_quiet() {
    let d = dir("needs");
    let b = book("bg-b1", WorkEnd::Running);
    b.lock().unwrap().insert("bg-b2".into(), WorkEnd::Running);
    let (t, l) = tools(&d, &b);
    t.call("wait_for", &json!({"work_id": "bg-b1", "when_waiting": true, "label": "deploy agent"})).unwrap();
    t.call("wait_for", &json!({"work_id": "bg-b2", "label": "plain wait"})).unwrap();
    // both items are blocked / wait for a card
    let words = "Blocked (needs_answer): the build needs the staging password";
    b.lock().unwrap().insert("bg-b1".into(), WorkEnd::Needs(words.into()));
    b.lock().unwrap().insert("bg-b2".into(), WorkEnd::Needs(words.into()));
    l.sync(&feed(&b));
    l.sync(&feed(&b));
    let tickets = l.list("ws");
    let asked = tickets.iter().find(|x| x.label == "deploy agent").unwrap();
    let plain = tickets.iter().find(|x| x.label == "plain wait").unwrap();
    assert_eq!(asked.state, State::NeedsYou);
    assert_eq!(plain.state, State::Running, "without when_waiting only the end wakes it");
    match l.take_wake("ws", 0, None) {
        Some(Wake::Turn { text, ids }) => {
            assert!(text.contains("WAITS FOR THE PERSON") && text.contains("staging password"), "{text}");
            assert_eq!(ids.len(), 1, "only the ticket that asked");
        }
        other => panic!("the chat is woken: {other:?}"),
    }
    assert!(l.take_wake("ws", 0, None).is_none(), "once per ticket: no second notice for the same wait");
    // the plain ticket still ends normally later
    b.lock().unwrap().insert("bg-b2".into(), WorkEnd::Ok("deployed".into()));
    l.sync(&feed(&b));
    assert!(l.list("ws").iter().any(|x| x.label == "plain wait" && x.state == State::FinishedOk));
}
