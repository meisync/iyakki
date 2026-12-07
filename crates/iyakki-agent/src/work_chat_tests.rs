//! The workspace chat's own run as a work item (F-IDE-107), written first (docs/development/TDD-RULE.md): the run reports start, state and card through
//! the core; the ledger shows it as `chat-<run>`; cancel and pause reach it (asking first) as a request the run reads between its steps; a person reaches only
//! their own runs; a run the core lost track of (restart) does not stay running; the card waits for a person.
// the boundary scan reads a file's code up to its first #[cfg(test)]: this whole file is test code
#[cfg(test)]
use super::*;
use crate::work_facet::RealWork;
use crate::work_ledger::forget_user;
use iyakki_agent_api::WorkApi;
use std::path::PathBuf;

fn dir(tag: &str) -> PathBuf {
    crate::testdir::outside_project("iyakki-wc", tag)
}

fn view(run: &str, state: &str, text: &str) -> ChatRunView {
    ChatRunView { run: run.into(), workspace: "proj".into(), title: "fix the parser".into(), state: state.into(), text: text.into(), pct: 0, card: None }
}

#[test]
fn a_chat_run_that_reports_is_an_item_of_its_workspace_with_its_title_and_shows_in_the_digest_and_the_list() {
    let d = dir("shows");
    let w = RealWork::new(&d);
    w.chat_run_report("ann", &ChatRunView { pct: 40, ..view("r1", "running", "reading the tests") }).unwrap();
    let id = work_id("r1");
    assert_eq!(id, "chat-r1");
    let s = w.status("ann", &id).unwrap();
    assert_eq!((s.state.as_str(), s.pct, s.last_text.as_str()), ("running", 40, "reading the tests"), "{s:?}");
    assert_eq!(w.digest("ann", "proj").unwrap().count("running"), 1);
    assert_eq!(w.digest("ann", "other").unwrap().count("running"), 0);
    let rows = w.items("ann", "proj", 10).unwrap();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!((rows[0].id.as_str(), rows[0].title.as_str(), rows[0].workspace.as_str()), ("chat-r1", "fix the parser", "proj"));
    forget_user(&d, "ann");
}

#[test]
fn a_run_that_ends_ends_its_item_as_succeeded_failed_or_cancelled_and_says_how() {
    let d = dir("ends");
    let w = RealWork::new(&d);
    for (run, state, text, want) in [("a", "done", "all tests pass", "succeeded"), ("b", "failed", "the model refused", "failed"), ("c", "stopped", "stopped as asked", "cancelled")] {
        w.chat_run_report("ann", &view(run, "running", "start")).unwrap();
        w.chat_run_report("ann", &view(run, state, text)).unwrap();
        let s = w.status("ann", &work_id(run)).unwrap();
        assert_eq!(s.state, want, "{run}: {s:?}");
    }
    assert_eq!(w.digest("ann", "").unwrap().count("running"), 0);
    forget_user(&d, "ann");
}

#[test]
fn a_run_that_waits_for_a_card_shows_the_card_and_nothing_answers_it_not_even_time() {
    let d = dir("card");
    let w = RealWork::new(&d);
    w.chat_run_report("ann", &ChatRunView { card: Some(("c1".into(), "Run `cargo test`?".into())), ..view("r1", "needs_you", "waiting") }).unwrap();
    let s = w.status("ann", &work_id("r1")).unwrap();
    assert_eq!(s.state, "needs_approval", "{s:?}");
    assert_eq!(s.card, Some(("c1".to_string(), "Run `cargo test`?".to_string())));
    let rows = w.items("ann", "", 10).unwrap();
    assert!(rows[0].waits_for.contains("cargo test"), "{rows:?}");
    assert_eq!(w.digest("ann", "").unwrap().waiting, vec!["chat-r1".to_string()]);
    // a sync later (a read) changes nothing: no timeout approves it
    crate::work_chat::sync(&d, "ann");
    assert_eq!(w.status("ann", &work_id("r1")).unwrap().state, "needs_approval");
    assert_eq!(crate::work_chat::control(&d, "ann", "r1").unwrap(), "go");
    forget_user(&d, "ann");
}

#[test]
fn cancel_and_pause_through_the_ledger_ask_first_then_become_a_request_the_run_reads_and_answers() {
    let d = dir("control");
    let w = RealWork::new(&d);
    w.chat_run_report("ann", &view("r1", "running", "step 1")).unwrap();
    let id = work_id("r1");
    let q = w.cancel("ann", &id, false).unwrap();
    assert!(!q.done && q.text.contains(&id), "{q:?}");
    assert_eq!(w.chat_run_control("ann", "r1").unwrap(), "go", "a question asks nothing of the run");
    assert!(w.pause("ann", &id, true).unwrap().done);
    assert_eq!(w.chat_run_control("ann", "r1").unwrap(), "pause");
    w.chat_run_report("ann", &view("r1", "paused", "paused as asked")).unwrap();
    let s = w.status("ann", &id).unwrap();
    assert!(s.paused, "{s:?}");
    // the run goes on (the person resumed it in the chat): the request is over
    w.chat_run_report("ann", &view("r1", "running", "step 2")).unwrap();
    assert_eq!(w.chat_run_control("ann", "r1").unwrap(), "go");
    assert!(w.cancel("ann", &id, true).unwrap().done);
    assert_eq!(w.chat_run_control("ann", "r1").unwrap(), "stop");
    assert_eq!(w.status("ann", &id).unwrap().state, "running", "the item says what is true: the run has not answered yet");
    w.chat_run_report("ann", &view("r1", "stopped", "stopped as asked")).unwrap();
    assert_eq!(w.status("ann", &id).unwrap().state, "cancelled");
    forget_user(&d, "ann");
}

#[test]
fn a_finished_run_can_be_forgotten_a_running_one_not_and_a_person_reaches_only_their_own() {
    let d = dir("own");
    let w = RealWork::new(&d);
    w.chat_run_report("ann", &view("r1", "running", "x")).unwrap();
    let id = work_id("r1");
    assert!(w.status("bob", &id).is_err(), "bob's ledger has no such item");
    assert!(w.cancel("bob", &id, true).unwrap_err().contains("no chat run"), "bob cannot stop ann's run");
    assert_eq!(w.chat_run_control("bob", "r1").unwrap(), "go", "bob has no such run: nothing to ask of it");
    assert!(w.forget("ann", &id, true).unwrap_err().contains("still runs"));
    w.chat_run_report("ann", &view("r1", "done", "ok")).unwrap();
    assert!(!w.forget("ann", &id, false).unwrap().done, "the question first");
    assert!(w.forget("ann", &id, true).unwrap().done);
    assert_eq!(w.chat_run_control("ann", "r1").unwrap(), "go");
    assert!(crate::work_chat::run_of(&id).is_some());
    forget_user(&d, "ann");
    forget_user(&d, "bob");
}

#[test]
fn a_run_the_core_lost_track_of_by_a_restart_does_not_stay_running() {
    let d = dir("restart");
    let w = RealWork::new(&d);
    w.chat_run_report("ann", &view("r1", "running", "step 1")).unwrap();
    assert_eq!(w.status("ann", &work_id("r1")).unwrap().state, "running");
    // the core restarted: the run's own program is gone with it (the file keeps the boot it was reported in)
    let f = crate::work_chat::file_of(&d, "ann", "r1").unwrap();
    let t = std::fs::read_to_string(&f).unwrap();
    std::fs::write(&f, t.replace(&crate::work_chat::boot(), "an-older-boot")).unwrap();
    let s = w.status("ann", &work_id("r1")).unwrap();
    assert_eq!(s.state, "failed", "{s:?}");
    assert!(s.reason.contains("restart"), "{s:?}");
    forget_user(&d, "ann");
}

#[test]
fn a_report_carries_names_and_numbers_only_and_a_bad_run_name_or_state_is_refused() {
    let d = dir("bad");
    let w = RealWork::new(&d);
    for bad in ["", "../x", "a b", &"x".repeat(49)] {
        assert!(w.chat_run_report("ann", &view(bad, "running", "x")).is_err(), "{bad:?}");
    }
    assert!(w.chat_run_report("ann", &view("r1", "flying", "x")).is_err());
    assert!(w.chat_run_report("../ann", &view("r1", "running", "x")).is_err());
    // a line that looks like a credential never reaches the ledger or the file
    w.chat_run_report("ann", &view("r2", "running", "using key sk-abcdefghijklmnopqrstuvwxyz0123456789")).unwrap();
    let s = w.status("ann", &work_id("r2")).unwrap();
    assert!(!s.last_text.contains("sk-abcdefgh"), "{s:?}");
    let t = std::fs::read_to_string(crate::work_chat::file_of(&d, "ann", "r2").unwrap()).unwrap();
    assert!(!t.contains("sk-abcdefgh"), "{t}");
    forget_user(&d, "ann");
}
