//! The workspace chat's own run as a work item (F-IDE-107), written first (docs/development/TDD-RULE.md): the run reports start, state and card through
//! the core; the ledger shows it as `chat-<run>`; cancel and pause reach it (asking first) as a request the run reads between its steps; a person reaches only
//! their own runs; a run the core lost track of (restart) does not stay running; the card waits for a person.
// the boundary scan reads a file's code up to its first #[cfg(test)]: this whole file is test code
#[cfg(test)]
use super::*;
use crate::work_facet::RealWork;
use crate::work_ledger::forget_user;
use iyakki_agent_api::{ChatRunInbox, WorkApi};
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

// F-IDE-142, written first: the person answers a chat run's card and talks to it from the agent inbox, as requests the run reads between its steps.
fn waiting(run: &str) -> ChatRunView {
    ChatRunView { card: Some(("c1".into(), "Run `cargo test`?".into())), ..view(run, "needs_you", "waiting") }
}

#[test]
fn the_answer_to_a_chat_runs_card_is_kept_for_the_run_and_taken_once_and_a_question_decides_nothing() {
    let d = dir("answer");
    let w = RealWork::new(&d);
    w.chat_run_report("ann", &waiting("r1")).unwrap();
    let id = work_id("r1");
    // without the person's press only the question comes back and nothing is kept
    let q = w.answer_card("ann", &id, "c1", true, false).unwrap();
    assert!(!q.done && q.text.contains("cargo test"), "{q:?}");
    assert_eq!(w.chat_run_inbox("ann", "r1").unwrap(), ChatRunInbox::default());
    // a card that does not wait, another person and a made-up run: refused, nothing kept
    assert!(w.answer_card("ann", &id, "c9", true, true).unwrap_err().contains("not waiting"));
    assert!(w.answer_card("bob", &id, "c1", true, true).is_err());
    assert!(w.answer_card("ann", "chat-nope", "c1", true, true).is_err());
    assert_eq!(w.chat_run_inbox("ann", "r1").unwrap(), ChatRunInbox::default());
    // the person's yes is kept for the run, once
    let r = w.answer_card("ann", &id, "c1", true, true).unwrap();
    assert!(r.done && r.text.starts_with("Allowed"), "{r:?}");
    assert!(w.answer_card("ann", &id, "c1", false, true).is_err(), "the card is answered once");
    assert_eq!(w.chat_run_inbox("ann", "r1").unwrap(), ChatRunInbox { answer: Some(("c1".into(), true)), messages: vec![] });
    assert_eq!(w.chat_run_inbox("ann", "r1").unwrap(), ChatRunInbox::default(), "taken once");
    // the run goes on: the card is gone from the item when it reports running
    w.chat_run_report("ann", &view("r1", "running", "going on")).unwrap();
    assert_eq!(w.status("ann", &id).unwrap().card, None);
    forget_user(&d, "ann");
}

#[test]
fn a_message_for_a_chat_run_is_kept_cut_and_cleaned_and_taken_once_and_a_finished_run_takes_none() {
    let d = dir("tell");
    let w = RealWork::new(&d);
    w.chat_run_report("ann", &view("r1", "running", "step 1")).unwrap();
    let id = work_id("r1");
    let q = w.tell("ann", &id, "use the other file", false).unwrap();
    assert!(!q.done && !q.text.contains("other file"), "{q:?}");
    assert!(w.chat_run_inbox("ann", "r1").unwrap().messages.is_empty());
    assert!(w.tell("bob", &id, "hi", true).is_err());
    w.tell("ann", &id, "use the other file", true).unwrap();
    w.tell("ann", &id, "and key sk-abcdefghijklmnopqrstuvwxyz0123456789 is wrong", true).unwrap();
    let t = std::fs::read_to_string(crate::work_chat::file_of(&d, "ann", "r1").unwrap()).unwrap();
    assert!(!t.contains("sk-abcdefgh"), "a credential is never kept: {t}");
    let got = w.chat_run_inbox("ann", "r1").unwrap();
    assert_eq!(got.messages.len(), 2, "{got:?}");
    assert_eq!(got.messages[0], "use the other file");
    assert!(w.chat_run_inbox("ann", "r1").unwrap().messages.is_empty(), "taken once");
    // too many waiting messages: refused in words, nothing lost
    for i in 0..8 {
        w.tell("ann", &id, &format!("m{i}"), true).unwrap();
    }
    assert!(w.tell("ann", &id, "one more", true).unwrap_err().contains("waiting"));
    assert_eq!(w.chat_run_inbox("ann", "r1").unwrap().messages.len(), 8);
    // a finished run takes no message
    w.chat_run_report("ann", &view("r1", "done", "done")).unwrap();
    assert!(w.tell("ann", &id, "late", true).unwrap_err().contains("over"));
    // resume is still the window's own
    assert!(w.resume("ann", &id, true).unwrap_err().contains("own window"));
    forget_user(&d, "ann");
}

// F-IDE-137, written first: when a run starts to wait for the person the core leaves ONE notification in the person's inbox (the bell's number, the bell's
// sound and its source switch do the rest, in any app that is in front), and takes it back when the run goes on.
fn waits_in_inbox(d: &std::path::Path, user: &str) -> Vec<crate::inbox::Notification> {
    crate::inbox::Inbox::new(&d.join("inbox")).list(user).into_iter().filter(|n| n.source == "agent-runs").collect()
}

#[test]
fn a_run_that_starts_to_wait_leaves_one_notice_that_opens_the_ai_ide_and_goes_when_the_run_goes_on() {
    let d = dir("notice");
    let w = RealWork::new(&d);
    w.chat_run_report("nia", &view("r1", "running", "step 1")).unwrap();
    assert!(waits_in_inbox(&d, "nia").is_empty(), "a running run says nothing");
    w.chat_run_report("nia", &waiting("r1")).unwrap();
    let n = waits_in_inbox(&d, "nia");
    assert_eq!(n.len(), 1, "{n:?}");
    assert!(n[0].title.contains("fix the parser") && n[0].body.contains("proj") && !n[0].read, "{:?}", n[0]);
    assert_eq!(n[0].link.as_ref().map(|l| l.app.as_str()), Some("ide"), "the notice opens the AI IDE");
    assert!(!n[0].body.contains("cargo test"), "the card's line is not copied into the inbox");
    // the same wait reported again is not a second notice, and a read one stays read
    crate::inbox::Inbox::new(&d.join("inbox")).mark_read("nia", &n[0].id, true).unwrap();
    w.chat_run_report("nia", &ChatRunView { text: "still waiting".into(), ..waiting("r1") }).unwrap();
    let n = waits_in_inbox(&d, "nia");
    assert!(n.len() == 1 && n[0].read, "{n:?}");
    // another person sees nothing
    assert!(waits_in_inbox(&d, "bob").is_empty());
    // the run goes on: nothing waits any more, so the notice goes
    w.chat_run_report("nia", &view("r1", "running", "going on")).unwrap();
    assert!(waits_in_inbox(&d, "nia").is_empty());
    forget_user(&d, "nia");
}

#[test]
fn a_second_wait_of_the_same_run_is_a_new_unread_notice_and_a_person_who_turned_the_source_off_gets_none() {
    let d = dir("notice2");
    let w = RealWork::new(&d);
    w.chat_run_report("nia", &waiting("r2")).unwrap();
    let ib = crate::inbox::Inbox::new(&d.join("inbox"));
    let id = waits_in_inbox(&d, "nia")[0].id.clone();
    ib.mark_read("nia", &id, true).unwrap();
    w.chat_run_report("nia", &view("r2", "running", "went on")).unwrap();
    w.chat_run_report("nia", &ChatRunView { card: Some(("c2".into(), "Write a file?".into())), ..view("r2", "needs_you", "waiting") }).unwrap();
    let n = waits_in_inbox(&d, "nia");
    assert!(n.len() == 1 && !n[0].read, "a new card is a new unread notice: {n:?}");
    // the person's own switch for the source (Settings, notification levels): off means no notice
    ib.set_level("nia", "agent-runs", crate::inbox::Level::Off).unwrap();
    w.chat_run_report("nia", &view("r2", "running", "went on")).unwrap();
    w.chat_run_report("nia", &ChatRunView { card: Some(("c3".into(), "Delete it?".into())), ..view("r2", "needs_you", "waiting") }).unwrap();
    assert!(waits_in_inbox(&d, "nia").is_empty());
    // and the run itself still waits for the person as before
    assert_eq!(w.status("nia", &work_id("r2")).unwrap().state, "needs_approval");
    forget_user(&d, "nia");
}

// F-IDE-136, written first: the number of runs that wait for the person is what the core says about the AI IDE's tile (the corner badge, the line under
// the name, the Attention row) and what the Home chip counts; a person with nothing waiting has no status and no folder is made for asking.
#[test]
fn the_ai_ide_tile_says_how_many_runs_wait_for_the_person_and_nothing_when_none_do() {
    let d = dir("tile");
    assert_eq!(crate::work_inbox_status::ide_status(&d, "tia"), None, "no ledger: no status, and asking made no folder");
    assert!(!crate::work_ledger::person_dir(&d, "tia").unwrap().exists());
    let w = RealWork::new(&d);
    w.chat_run_report("tia", &view("r1", "running", "going")).unwrap();
    assert_eq!(crate::work_inbox_status::ide_status(&d, "tia"), None, "a running run is not a wait");
    w.chat_run_report("tia", &waiting("r2")).unwrap();
    let s = crate::work_inbox_status::ide_status(&d, "tia").expect("one waits");
    assert_eq!((s.kind, s.count, s.line.as_str()), (iyakki_core_api::StatusKind::Attention, 1, "1 agent run waiting for you"), "{s:?}");
    assert!(s.needs.as_ref().is_some_and(|n| n.1.contains("AI IDE")), "{s:?}");
    w.chat_run_report("tia", &ChatRunView { card: Some(("c5".into(), "x".into())), ..view("r3", "needs_you", "waiting") }).unwrap();
    assert_eq!(crate::work_inbox_status::ide_status(&d, "tia").unwrap().count, 2);
    assert_eq!(crate::work_inbox_status::ide_status(&d, "other"), None, "another person's runs are not counted");
    w.chat_run_report("tia", &view("r2", "running", "went on")).unwrap();
    w.chat_run_report("tia", &view("r3", "stopped", "stopped")).unwrap();
    assert_eq!(crate::work_inbox_status::ide_status(&d, "tia"), None);
    forget_user(&d, "tia");
}
