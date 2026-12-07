//! Tests of the real work facet (F-IDE-93): a person sees only their own ledger, a read carries names and numbers, a change asks first.
use super::*;
use crate::work_ledger::{for_user, forget_user, SnapState, TaskSnap};

fn dir(tag: &str) -> PathBuf {
    crate::testdir::outside_project("iyakki-wf", tag)
}

fn snap(id: &str, st: SnapState) -> TaskSnap {
    TaskSnap { id: id.into(), title: "a title".into(), workspace: "iyakki-src".into(), rows: vec![], branch: String::new(), state: st, text: "words".into(), pct: 10, cost_cents: 250, tokens: 5, card: None, needs_secret: false }
}

#[test]
fn a_person_reads_their_own_digest_status_and_events_and_nobody_elses() {
    let d = dir("own");
    let f = RealWork::new(&d);
    for_user(&d, "ann").unwrap().observe(&snap("task-t1", SnapState::Running)).unwrap();
    let dg = f.digest("ann", "").unwrap();
    assert_eq!((dg.count("running"), dg.cost_cents), (1, 250));
    assert!(dg.line().starts_with("Background: 1 running"), "{}", dg.line());
    assert_eq!(f.status("ann", "task-t1").unwrap().state, "running");
    assert!(!f.watch("ann", 0, 50).unwrap().events.is_empty());
    assert_eq!(f.digest("bob", "").unwrap().counts.len(), 0, "bob has his own, empty, ledger");
    assert!(f.status("bob", "task-t1").is_err());
    assert!(f.digest("../evil", "").is_err());
    forget_user(&d, "ann");
}

#[test]
fn an_empty_ledger_has_no_background_line() {
    let d = dir("empty");
    assert_eq!(RealWork::new(&d).digest("ann", "").unwrap().line(), "");
}

#[test]
fn keep_asks_first_and_writes_nothing_before_the_yes() {
    let d = dir("keep");
    let f = RealWork::new(&d);
    let r = f.set_keep("ann", "iyakki-src", true, false).unwrap();
    assert!(!r.done && r.text.contains("iyakki-src"), "{r:?}");
    assert!(!f.keep("ann", "iyakki-src").unwrap());
    let r = f.set_keep("ann", "iyakki-src", true, true).unwrap();
    assert!(r.done);
    assert!(f.keep("ann", "iyakki-src").unwrap());
    assert_eq!(f.digest("ann", "").unwrap().kept, vec!["iyakki-src".to_string()]);
    assert!(f.set_keep("ann", "", true, true).is_err());
}

#[test]
fn the_durable_card_switch_is_off_and_asks_first() {
    let d = dir("cards");
    let f = RealWork::new(&d);
    assert!(!f.durable_cards("ann").unwrap());
    assert!(!f.set_durable_cards("ann", true, false).unwrap().done);
    assert!(!f.durable_cards("ann").unwrap());
    assert!(f.set_durable_cards("ann", true, true).unwrap().done);
    assert!(f.durable_cards("ann").unwrap());
}

#[test]
fn a_blocked_item_is_named_with_its_reason_in_words_and_a_card_without_its_content() {
    let d = dir("blocked");
    let w = for_user(&d, "carl").unwrap();
    w.observe(&snap("task-t1", SnapState::Running)).unwrap();
    let mut t = snap("task-t1", SnapState::NeedsYou);
    t.card = Some(("c1".into(), "run cargo publish".into()));
    w.observe(&t).unwrap();
    let f = RealWork::new(&d);
    let dg = f.digest("carl", "").unwrap();
    assert_eq!(dg.waiting, vec!["task-t1".to_string()]);
    assert_eq!(f.status("carl", "task-t1").unwrap().card, Some(("c1".to_string(), "run cargo publish".to_string())));
    let json = serde_json::to_string(&dg).unwrap();
    assert!(!json.contains("words") && !json.contains("a title"), "a digest has no content: {json}");
}

// F-IDE-104: the runs of the person's workspaces as a list, read only.
#[test]
fn the_items_are_listed_waiting_first_then_running_then_queued_then_ended_and_one_workspace_can_be_asked_for() {
    let d = dir("items");
    let f = RealWork::new(&d);
    let w = for_user(&d, "ann").unwrap();
    let s = |id: &str, ws: &str, st: SnapState| {
        let t = TaskSnap { workspace: ws.into(), title: format!("title of {id}"), ..snap(id, st) };
        w.observe(&t).unwrap();
    };
    s("task-q1", "site", SnapState::Queued);
    s("task-r1", "site", SnapState::Running);
    s("task-r2", "docs", SnapState::Running);
    s("task-d1", "docs", SnapState::Running);
    s("task-d1", "docs", SnapState::Done);
    s("task-n1", "docs", SnapState::Running);
    w.observe(&TaskSnap { workspace: "docs".into(), state: SnapState::NeedsYou, card: Some(("c1".into(), "may I push?".into())), ..snap("task-n1", SnapState::Running) }).unwrap();
    let all = f.items("ann", "", 50).unwrap();
    let ids: Vec<&str> = all.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, ["task-n1", "task-r1", "task-r2", "task-q1", "task-d1"], "{all:?}");
    assert_eq!((all[0].state.as_str(), all[0].waits_for.as_str(), all[0].workspace.as_str()), ("needs_approval", "may I push?", "docs"));
    assert_eq!(all[4].state, "succeeded");
    let docs = f.items("ann", "docs", 50).unwrap();
    assert_eq!(docs.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["task-n1", "task-r2", "task-d1"]);
    assert_eq!(f.items("ann", "", 2).unwrap().len(), 2, "the list is cut at max");
    assert_eq!(f.items("ann", "", 0).unwrap().len(), 1, "max is at least one");
    assert!(f.items("ann", "nowhere", 50).unwrap().is_empty());
    forget_user(&d, "ann");
}

#[test]
fn the_item_list_is_the_persons_own_and_carries_no_goal_and_the_view_says_its_line() {
    let d = dir("items-own");
    let f = RealWork::new(&d);
    for_user(&d, "ann").unwrap().observe(&snap("task-t1", SnapState::Running)).unwrap();
    assert_eq!(f.items("ann", "", 50).unwrap().len(), 1);
    assert!(f.items("bob", "", 50).unwrap().is_empty(), "bob has his own, empty, ledger");
    assert!(f.items("../evil", "", 50).is_err());
    assert!(f.items("ann", &"x".repeat(129), 50).is_err());
    let line = f.items("ann", "", 50).unwrap()[0].line();
    assert_eq!(line, "iyakki-src: a title (running, 10%) [task-t1]");
    let none = iyakki_agent_api::NoWork;
    assert!(none.items("ann", "", 50).is_err(), "a core without a ledger says so");
    forget_user(&d, "ann");
    forget_user(&d, "bob");
}

// F-IDE-138: the agent inbox's pins, snoozes and recent workspaces are the person's own small file; another person has their own, bad names are cut.
#[test]
fn the_inbox_prefs_are_the_persons_own_file_bounded_and_nobody_elses() {
    let d = dir("prefs");
    let f = RealWork::new(&d);
    assert_eq!(f.inbox_prefs("ann").unwrap(), InboxPrefsView::default(), "nothing kept yet is an empty set, not an error");
    let long = "x".repeat(129);
    let want = InboxPrefsView { pins: vec!["task-1".into(), String::new(), long.clone()], snoozed: vec![("task-2".into(), 1234), (long, 5)], recents: (0..40).map(|n| format!("ws{n}")).collect() };
    f.set_inbox_prefs("ann", &want).unwrap();
    let got = f.inbox_prefs("ann").unwrap();
    assert_eq!(got.pins, vec!["task-1".to_string()]);
    assert_eq!(got.snoozed, vec![("task-2".to_string(), 1234)]);
    assert_eq!(got.recents.len(), iyakki_agent_api::MAX_INBOX_PREF_RECENTS);
    assert_eq!(got.recents[0], "ws0");
    // a new object over the same folder (a restart) reads the same
    assert_eq!(RealWork::new(&d).inbox_prefs("ann").unwrap(), got);
    assert_eq!(f.inbox_prefs("bob").unwrap(), InboxPrefsView::default(), "bob has his own");
    assert!(f.inbox_prefs("../evil").is_err() && f.set_inbox_prefs("../evil", &want).is_err());
    // a damaged file reads as empty and the next keep repairs it
    let path = crate::work_ledger::person_dir(&d, "ann").unwrap().join("inbox_prefs.json");
    std::fs::write(&path, "{ not json").unwrap();
    assert_eq!(f.inbox_prefs("ann").unwrap(), InboxPrefsView::default());
    f.set_inbox_prefs("ann", &want).unwrap();
    assert_eq!(f.inbox_prefs("ann").unwrap(), got);
}

// F-IDE-143: the person's list of AI IDE workspaces is part of the workspaces the core names, also the ones nothing was ever started in.
#[test]
fn a_workspace_of_the_ide_list_with_no_work_is_named_by_the_core_with_nothing_running_and_is_not_listed_twice() {
    let d = dir("registry");
    let f = RealWork::new(&d);
    assert!(f.ide_workspaces("ann").unwrap().is_empty());
    let (a, b) = (dir("registry-site"), dir("registry-docs"));
    let mut reg = iyakki_shared::workspace::Registry::load(&d, "ann");
    reg.add("Site", &a).unwrap();
    reg.add("Docs", &b).unwrap();
    let mut got: Vec<(String, String, u32, bool)> = f.ide_workspaces("ann").unwrap().into_iter().map(|w| (w.session, w.folder, w.running + w.queued + w.waiting, w.open)).collect();
    got.sort();
    assert_eq!(got.len(), 2, "{got:?}");
    assert!(got.iter().all(|(_, _, n, open)| *n == 0 && !open), "no work, not open: {got:?}");
    assert!(got.iter().any(|(_, folder, _, _)| *folder == a.display().to_string()), "{got:?}");
    // another person has their own list
    assert!(f.ide_workspaces("bob").unwrap().is_empty());
    assert!(f.workspaces("ann").unwrap().is_empty(), "the list of workspaces that have work is not changed by the IDE list");
    // the chat's switch asks for one of them, and the AI IDE takes the folder once
    let name = got.iter().map(|g| g.0.clone()).find(|n| n.contains("site")).unwrap();
    let r = f.ask_open("ann", &name, true).unwrap();
    assert!(r.done, "{r:?}");
    assert_eq!(f.take_open("ann").unwrap(), Some(a.display().to_string()));
    assert_eq!(f.take_open("ann").unwrap(), None, "taken once");
    assert!(f.ask_open("ann", "nowhere", true).is_err());
    // a folder that already has a manager in the core is listed once, by the core's own entry (checked by the folder)
    let again = f.ide_workspaces("ann").unwrap();
    let mut folders: Vec<_> = again.iter().map(|w| w.folder.clone()).collect();
    folders.sort();
    folders.dedup();
    assert_eq!(folders.len(), again.len());
}

// F-IDE-141: the saved starts are the person's own small file, bounded, the unfit ones dropped, and another person has their own.
#[test]
fn the_saved_starts_are_the_persons_own_file_bounded_and_the_unfit_are_dropped() {
    let d = dir("templates");
    let f = RealWork::new(&d);
    assert!(f.start_templates("ann").unwrap().is_empty());
    let t = |id: &str, ws: &str, title: &str| WorkTemplateView { id: id.into(), workspace: ws.into(), title: title.into(), goal: "line one\nline two".into() };
    let mut want = vec![t("t1", "site", "Check"), t("t2", "", "No workspace"), t("t3", "docs", ""), t("t4", "docs", &"x".repeat(121)), t("t5", "a\u{7}b", "Bell")];
    want.extend((6..80).map(|n| t(&format!("t{n}"), "site", "More")));
    f.set_start_templates("ann", &want).unwrap();
    let got = f.start_templates("ann").unwrap();
    assert_eq!(got.len(), iyakki_agent_api::MAX_TEMPLATES);
    assert_eq!(got[0], t("t1", "site", "Check"));
    assert!(got.iter().all(|x| x.fit()) && got.iter().all(|x| x.id != "t2" && x.id != "t3" && x.id != "t4" && x.id != "t5"));
    assert_eq!(got[0].goal, "line one\nline two", "a goal keeps its line breaks");
    assert_eq!(RealWork::new(&d).start_templates("ann").unwrap(), got, "a new object over the same folder reads the same");
    assert!(f.start_templates("bob").unwrap().is_empty());
    assert!(f.start_templates("../evil").is_err() && f.set_start_templates("../evil", &want).is_err());
    let path = crate::work_ledger::person_dir(&d, "ann").unwrap().join("start_templates.json");
    std::fs::write(&path, "[ not json").unwrap();
    assert!(f.start_templates("ann").unwrap().is_empty(), "a damaged file reads as empty");
}
