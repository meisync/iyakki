//! Tests of the core-backed Background port (F-IDE-93), over the REAL work facet (a ledger in a temporary data folder) and over a core that serves
//! none: the digest becomes the line, Keep goes through, a missing ledger is `Unavailable`, a person sees only their own.
use super::*;
use iyakki_agent::work_ledger::{for_user, forget_user, SnapState, TaskSnap};
use iyakki_agent_api::NoWork;

fn snap(id: &str, st: SnapState) -> TaskSnap {
    TaskSnap { id: id.into(), title: "t".into(), workspace: "iyakki-src".into(), rows: vec![], branch: String::new(), state: st, text: String::new(), pct: 0, cost_cents: 7, tokens: 0, card: None, needs_secret: false }
}

fn data(tag: &str) -> std::path::PathBuf {
    // the agent crate is not compiled as a test here, so its `cfg!(test)` guard is off: without this a person's ledger would be written under the real
    // home and two test people would share it
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    iyakki_agent::testdir::outside_project("iyakki-wp", tag)
}

#[test]
fn the_digest_of_the_real_ledger_is_the_line_of_the_strip() {
    let d = data("line");
    let w = for_user(&d, "wp-ann").unwrap();
    w.observe(&snap("task-t1", SnapState::Running)).unwrap();
    w.observe(&snap("task-t2", SnapState::Queued)).unwrap();
    let mut card = snap("task-t3", SnapState::Running);
    w.observe(&card).unwrap();
    card.state = SnapState::NeedsYou;
    card.card = Some(("c1".into(), "run it".into()));
    w.observe(&card).unwrap();
    let mut p = CoreWorkPort::new(Arc::new(iyakki_agent::work_facet::RealWork::new(&d)), "wp-ann");
    let l = p.background().unwrap();
    assert_eq!((l.running, l.queued, l.waiting, l.cost_cents), (1, 1, 1, 14));
    assert_eq!(l.text(), "Background: 1 running, 1 queued, 1 waiting for you, 0.14 spent");
    forget_user(&d, "wp-ann");
}

#[test]
fn keep_goes_through_the_core_and_reads_back_and_is_the_persons_own() {
    let d = data("keep");
    let mut ann = CoreWorkPort::new(Arc::new(iyakki_agent::work_facet::RealWork::new(&d)), "wp-ann2");
    let mut bob = CoreWorkPort::new(Arc::new(iyakki_agent::work_facet::RealWork::new(&d)), "wp-bob2");
    assert_eq!(ann.keep("iyakki-src"), Ok(false));
    assert!(ann.set_keep("iyakki-src", true).unwrap().contains("keeps working"));
    assert_eq!(ann.keep("iyakki-src"), Ok(true));
    assert_eq!(bob.keep("iyakki-src"), Ok(false));
    assert!(matches!(ann.set_keep("", true), Err(WorkError::Refused(_))));
    forget_user(&d, "wp-ann2");
    forget_user(&d, "wp-bob2");
}

#[test]
fn a_core_that_serves_no_ledger_is_unavailable_not_an_error_sentence() {
    let mut p = CoreWorkPort::new(Arc::new(NoWork), "ann");
    assert_eq!(p.background(), Err(WorkError::Unavailable));
    assert_eq!(p.set_keep("ws", true), Err(WorkError::Unavailable));
}

// F-IDE-94: the picker's list and the line of one workspace, over the real hub of the core's task managers.
#[test]
fn the_workspaces_of_the_core_and_the_line_of_one_of_them_reach_the_port() {
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let cx = crate::apps::tests::cx_with_admin_store("work-port-hub");
    let user = cx.session.user.clone();
    let root = |tag: &str| {
        let r = iyakki_agent::testdir::outside_project("iyakki-wp-ws", tag);
        std::fs::write(r.join("FEATURES.md"), "# Feature board\n").unwrap();
        std::fs::canonicalize(&r).unwrap()
    };
    let (ra, rb) = (root("one"), root("two"));
    let a = cx.tasks_facet().open_for(&user, &ra, &ra.join("FEATURES.md")).unwrap();
    let b = cx.tasks_facet().open_for(&user, &rb, &rb.join("FEATURES.md")).unwrap();
    // no runner in this test: the tasks wait in their queues, which is enough to count them
    a.spawn(iyakki_shared::tasks::NewTask { title: "x".into(), goal: "x".into(), ..Default::default() }).unwrap();
    b.spawn(iyakki_shared::tasks::NewTask { title: "y".into(), goal: "y".into(), ..Default::default() }).unwrap();
    b.spawn(iyakki_shared::tasks::NewTask { title: "z".into(), goal: "z".into(), ..Default::default() }).unwrap();
    b.shutdown();
    let mut p = CoreWorkPort::new(crate::agent().host_probe().work(cx.data_dir()), &user);
    let ws = p.workspaces().unwrap();
    assert_eq!(ws.len(), 2);
    let (wa, wb) = (ws.iter().find(|w| w.queued == 1).unwrap(), ws.iter().find(|w| w.queued == 2).unwrap());
    assert!(wa.open && !wb.open, "{ws:?}");
    assert_eq!(wb.chip(), format!("{} · 2 queued", wb.session));
    assert_eq!(p.background().unwrap().queued, 3, "all workspaces");
    assert_eq!(p.background_of(&wb.session).unwrap().queued, 2, "one workspace");
    assert_eq!(p.background_of(&wa.session).unwrap().queued, 1);
    let mut none = CoreWorkPort::new(Arc::new(NoWork), "ann");
    assert_eq!(none.workspaces(), Err(WorkError::Unavailable));
    forget_user(cx.data_dir(), &user);
}

// F-IDE-104: the runs of the person's workspaces reach the port, read only, a person sees only their own.
#[test]
fn the_runs_of_the_real_ledger_reach_the_port_as_rows_and_a_person_sees_only_their_own() {
    let d = data("runs");
    let w = for_user(&d, "wp-ann3").unwrap();
    w.observe(&snap("task-t1", SnapState::Running)).unwrap();
    let mut card = TaskSnap { workspace: "site".into(), ..snap("task-t2", SnapState::Running) };
    w.observe(&card).unwrap();
    card.state = SnapState::NeedsYou;
    card.card = Some(("c1".into(), "run it".into()));
    w.observe(&card).unwrap();
    let mut p = CoreWorkPort::new(Arc::new(iyakki_agent::work_facet::RealWork::new(&d)), "wp-ann3");
    let all = p.runs("").unwrap();
    assert_eq!(all.iter().map(|r| (r.id.as_str(), r.workspace.as_str(), r.state.as_str(), r.waits_for.as_str())).collect::<Vec<_>>(), [("task-t2", "site", "needs approval", "run it"), ("task-t1", "iyakki-src", "running", "")]);
    assert_eq!(p.runs("site").unwrap().len(), 1);
    assert!(CoreWorkPort::new(Arc::new(iyakki_agent::work_facet::RealWork::new(&d)), "wp-bob3").runs("").unwrap().is_empty());
    assert_eq!(CoreWorkPort::new(Arc::new(NoWork), "ann").runs(""), Err(WorkError::Unavailable));
    forget_user(&d, "wp-ann3");
    forget_user(&d, "wp-bob3");
}

// F-IDE-130..132: the agent inbox's port over the REAL facet and hub: the runs of the person's workspaces reach the SDK model as rows with their
// folder, a message and a pause go through the core, and a card that does not wait is refused in the core's words. Written before the port.
#[test]
fn the_agent_inbox_port_lists_the_runs_of_the_real_hub_and_its_changes_go_through_the_core() {
    use iyakki_ui_sdk::agentinbox::{AgentsPort, Bucket};
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let cx = crate::apps::tests::cx_with_admin_store("work-port-agents");
    let user = cx.session.user.clone();
    let root = iyakki_agent::testdir::outside_project("iyakki-wp-ws", "agents");
    std::fs::write(root.join("FEATURES.md"), "# Feature board\n").unwrap();
    let root = std::fs::canonicalize(&root).unwrap();
    let m = cx.tasks_facet().open_for(&user, &root, &root.join("FEATURES.md")).unwrap();
    // no runner in this test: the task waits in its queue
    let id = m.spawn(iyakki_shared::tasks::NewTask { title: "write the docs".into(), goal: "PRIVATE GOAL".into(), ..Default::default() }).unwrap();
    let mut p = CoreAgentsPort::new(crate::agent().host_probe().work(cx.data_dir()), &user);
    let list = p.agents().unwrap();
    assert!(list.now > 1_600_000_000);
    let r = list.runs.iter().find(|r| r.id == format!("task-{id}")).expect("the run is listed");
    assert_eq!((r.title.as_str(), r.kind.as_str(), r.bucket()), ("write the docs", "task", Bucket::Working));
    assert_eq!(r.folder, root.display().to_string());
    assert!(!format!("{list:?}").contains("PRIVATE GOAL"), "the goal is not in a row");
    assert_eq!(p.workspaces().unwrap().len(), 1);
    // the conversation is the person's own; a made-up run is refused in words
    assert!(p.talk(&r.id).is_ok());
    assert!(matches!(p.talk("task-nope"), Err(WorkError::Refused(_))));
    // a card that does not wait is refused by the core, in its words; an empty message too
    assert_eq!(p.answer(&r.id, "c1", true), Err(WorkError::Refused("that approval is not waiting in this task".into())));
    assert_eq!(p.tell(&r.id, "  "), Err(WorkError::Refused("write the message first".into())));
    // a queued task cannot be resumed (it is not paused), and stop goes through the core
    assert!(matches!(p.resume(&r.id), Err(WorkError::Refused(_))));
    // another person's port sees none of it and cannot reach the run
    let mut other = CoreAgentsPort::new(crate::agent().host_probe().work(cx.data_dir()), "wp-other");
    assert!(other.agents().unwrap().runs.is_empty());
    assert!(other.cancel(&r.id).is_err() && other.tell(&r.id, "hello").is_err() && other.answer(&r.id, "c1", true).is_err());
    // a core that serves no ledger
    let mut none = CoreAgentsPort::new(Arc::new(NoWork), "ann");
    assert_eq!(none.agents().unwrap_err(), WorkError::Unavailable);
    assert_eq!(none.answer("task-x", "c1", true), Err(WorkError::Unavailable));
    forget_user(cx.data_dir(), &user);
}

/// F-IDE-138: the port hands the pins, snoozes and recents to the core's own file for the person and takes them back; another person has their own;
/// a core that serves no ledger says unavailable (the inbox then keeps them for the session only).
#[test]
fn the_inbox_prefs_go_to_the_cores_file_of_the_person_and_come_back() {
    use iyakki_ui_sdk::agentinbox::{AgentsPort, InboxPrefs};
    let d = data("prefs");
    let work = || Arc::new(iyakki_agent::work_facet::RealWork::new(&d));
    let mut p = CoreAgentsPort::new(work(), "wp-ann");
    assert_eq!(p.prefs().unwrap(), InboxPrefs::default());
    let want = InboxPrefs { pins: vec!["task-1".into()], snoozed: vec![("task-2".into(), 99)], recents: vec!["site".into()] };
    p.set_prefs(&want).unwrap();
    assert_eq!(CoreAgentsPort::new(work(), "wp-ann").prefs().unwrap(), want, "a new port (a restart) reads the same");
    assert_eq!(CoreAgentsPort::new(work(), "wp-bob").prefs().unwrap(), InboxPrefs::default());
    let mut none = CoreAgentsPort::new(Arc::new(NoWork), "ann");
    assert_eq!(none.prefs().unwrap_err(), WorkError::Unavailable);
    assert_eq!(none.set_prefs(&want).unwrap_err(), WorkError::Unavailable);
}

/// F-IDE-143: the switcher's port lists the workspaces of the person's AI IDE list that have no work in the core, with nothing running there.
#[test]
fn the_switchers_port_lists_the_ide_workspaces_that_have_no_work_in_the_core() {
    use iyakki_ui_sdk::agentinbox::AgentsPort;
    let d = data("ide-list");
    let root = iyakki_agent::testdir::outside_project("iyakki-wp-ide", "docs");
    iyakki_shared::workspace::Registry::load(&d, "wp-ann").add("Docs", &root).unwrap();
    let mut p = CoreAgentsPort::new(Arc::new(iyakki_agent::work_facet::RealWork::new(&d)), "wp-ann");
    let ws = p.workspaces().unwrap();
    assert_eq!(ws.len(), 1, "{ws:?}");
    assert_eq!((ws[0].running, ws[0].queued, ws[0].waiting, ws[0].open), (0, 0, 0, false));
    assert_eq!(ws[0].folder, root.display().to_string());
    // another person's port has its own list; a core that serves no ledger is Unavailable
    assert!(CoreAgentsPort::new(Arc::new(iyakki_agent::work_facet::RealWork::new(&d)), "wp-bob").workspaces().unwrap().is_empty());
    assert_eq!(CoreAgentsPort::new(Arc::new(NoWork), "ann").workspaces(), Err(WorkError::Unavailable));
}

/// F-IDE-141: the port reads the person's saved starts and a start asks first (the core's own question) before it makes the work item.
#[test]
fn the_port_reads_the_saved_starts_and_a_start_asks_first_then_asks_for_a_workspace_the_core_has() {
    use iyakki_ui_sdk::agentinbox::AgentsPort;
    let d = data("tpl");
    let f = iyakki_agent::work_facet::RealWork::new(&d);
    iyakki_agent_api::WorkApi::set_start_templates(&f, "wp-ann", &[iyakki_agent_api::WorkTemplateView { id: "t1".into(), workspace: "site".into(), title: "Check".into(), goal: "check the links".into() }]).unwrap();
    let mut p = CoreAgentsPort::new(Arc::new(iyakki_agent::work_facet::RealWork::new(&d)), "wp-ann");
    let t = p.templates().unwrap();
    assert_eq!((t[0].id.as_str(), t[0].workspace.as_str(), t[0].goal.as_str()), ("t1", "site", "check the links"));
    let (done, q) = p.start_template("site", "Check", "check the links", false).unwrap();
    assert!(!done && q.contains("Start a new background task"), "{q}");
    // with the yes, a workspace the core has no manager for is refused in the core's words
    assert!(matches!(p.start_template("site", "Check", "check the links", true), Err(WorkError::Refused(m)) if m.contains("no workspace named site")));
    assert_eq!(CoreAgentsPort::new(Arc::new(NoWork), "ann").templates(), Err(WorkError::Unavailable));
    assert!(CoreAgentsPort::new(Arc::new(iyakki_agent::work_facet::RealWork::new(&d)), "wp-bob").templates().unwrap().is_empty());
}

/// F-IDE-150: the port reads the subtasks of a run and sends a message about one; a run the core does not have is refused in words, a core with no ledger is
/// unavailable.
#[test]
fn the_port_reads_the_subtasks_and_refuses_a_run_the_core_does_not_have() {
    use iyakki_ui_sdk::agentinbox::AgentsPort;
    let d = data("subtasks");
    let mut p = CoreAgentsPort::new(Arc::new(iyakki_agent::work_facet::RealWork::new(&d)), "wp-ann");
    assert!(matches!(p.subtasks("task-nope"), Err(WorkError::Refused(_))));
    assert!(matches!(p.tell_subtask("task-nope", "F-A-1", "hello"), Err(WorkError::Refused(_))));
    let mut none = CoreAgentsPort::new(Arc::new(NoWork), "ann");
    assert_eq!(none.subtasks("task-1"), Err(WorkError::Unavailable));
    assert_eq!(none.tell_subtask("task-1", "F-A-1", "hello"), Err(WorkError::Unavailable));
}

/// F-IDE-141a: the port keeps the whole list of saved starts in the core's file of the person and gives it back; a core that serves no ledger is unavailable.
#[test]
fn the_port_keeps_the_saved_starts_typed_on_the_screen_and_gives_them_back() {
    use iyakki_ui_sdk::agentinbox::{AgentsPort, StartTemplate};
    let d = data("tpl-set");
    let mut p = CoreAgentsPort::new(Arc::new(iyakki_agent::work_facet::RealWork::new(&d)), "wp-ann");
    let t = vec![StartTemplate { id: "t1".into(), workspace: "site".into(), title: "Check".into(), goal: "check the links".into() }, StartTemplate { id: "t2".into(), workspace: "".into(), title: "Unfit".into(), goal: String::new() }];
    p.set_templates(&t).unwrap();
    assert_eq!(p.templates().unwrap(), vec![t[0].clone()], "the core drops the one that is not fit");
    assert_eq!(CoreAgentsPort::new(Arc::new(NoWork), "ann").set_templates(&t), Err(WorkError::Unavailable));
}

/// F-IDE-151: the port hands a stopped run to another model through the core's call, with the confirmation the view collected, and refuses what the core refuses.
#[test]
fn the_port_hands_a_run_to_another_model_through_the_core_and_refuses_a_run_the_core_does_not_have() {
    use iyakki_ui_sdk::agentinbox::AgentsPort;
    let d = data("handmodel");
    let mut p = CoreAgentsPort::new(Arc::new(iyakki_agent::work_facet::RealWork::new(&d)), "wp-ann");
    assert!(matches!(p.hand_on_model("task-nope", "model-new", false), Err(WorkError::Refused(_))));
    assert!(matches!(p.hand_on_model("task-nope", "model-new", true), Err(WorkError::Refused(_))));
    let mut none = CoreAgentsPort::new(Arc::new(NoWork), "ann");
    assert_eq!(none.hand_on_model("task-1", "model-new", true), Err(WorkError::Unavailable));
}

// F-SDK-9995: the Work pane's calls over a core facet (a fake one that records what it was asked): the rows are the core's items, a change goes
// to the core with `confirmed` only because the pane asked the person first, and what the facet cannot do is said in words, not faked.
#[derive(Default)]
struct FakeWork {
    asked: std::sync::Mutex<Vec<String>>,
}

impl iyakki_agent_api::WorkApi for FakeWork {
    fn items(&self, _user: &str, _workspace: &str, _max: u32) -> Result<Vec<iyakki_agent_api::WorkItemView>, String> {
        let row = |id: &str, st: &str, w: &str, paused: bool| iyakki_agent_api::WorkItemView { id: id.into(), workspace: "iyakki-src".into(), title: format!("title {id}"), state: st.into(), waits_for: w.into(), pct: 40, last_text: String::new(), paused };
        Ok(vec![row("task-1", "running", "", false), row("task-2", "needs_approval", "run the tests", false), row("task-3", "failed", "it failed and no attempt is left", true)])
    }
    fn cancel(&self, _user: &str, work: &str, confirmed: bool) -> Result<iyakki_agent_api::WorkReply, String> {
        self.asked.lock().unwrap().push(format!("cancel {work} {confirmed}"));
        Ok(iyakki_agent_api::WorkReply { done: confirmed, text: format!("{work} stopped") })
    }
    fn pause(&self, _user: &str, work: &str, confirmed: bool) -> Result<iyakki_agent_api::WorkReply, String> {
        self.asked.lock().unwrap().push(format!("pause {work} {confirmed}"));
        Ok(iyakki_agent_api::WorkReply { done: confirmed, text: format!("{work} paused") })
    }
}

#[test]
fn the_pane_lists_the_cores_items_and_a_change_goes_with_the_yes_the_view_asked_for() {
    let f = Arc::new(FakeWork::default());
    let mut p = CoreWorkPort::new(f.clone(), "ann");
    let rows = p.items().unwrap();
    assert_eq!(rows.iter().map(|r| (r.id.as_str(), r.state.as_str())).collect::<Vec<_>>(), [("task-1", "running"), ("task-2", "needs_approval"), ("task-3", "failed")]);
    assert_eq!(rows[1].card, "run the tests", "the card's one line is what the core said it waits for");
    assert_eq!(rows[2].waits_for, "it failed and no attempt is left");
    assert!(rows[2].paused);
    assert_eq!(p.cancel("task-1").unwrap(), "task-1 stopped");
    assert_eq!(p.pause("task-1", true).unwrap(), "task-1 paused");
    assert_eq!(*f.asked.lock().unwrap(), ["cancel task-1 true", "pause task-1 true"]);
}

#[test]
fn what_the_core_facet_cannot_do_yet_is_said_and_nothing_is_sent() {
    let f = Arc::new(FakeWork::default());
    let mut p = CoreWorkPort::new(f.clone(), "ann");
    // the facet pauses but has no resume, no retry and no plans: the port says so in words and calls nothing
    for r in [p.pause("task-3", false), p.retry("task-3"), p.plan_accept("p1"), p.plan_reject("p1")] {
        match r {
            Err(WorkError::Refused(w)) => assert!(w.contains("not served by this core"), "{w}"),
            other => panic!("{other:?}"),
        }
    }
    assert!(f.asked.lock().unwrap().is_empty());
    assert_eq!(p.hosts(), Ok(vec![]));
    assert_eq!(p.plans(), Ok(vec![]));
}

#[test]
fn a_core_that_serves_no_ledger_gives_the_pane_unavailable() {
    let mut p = CoreWorkPort::new(Arc::new(NoWork), "ann");
    assert_eq!(p.items(), Err(WorkError::Unavailable));
    assert_eq!(p.cancel("x"), Err(WorkError::Unavailable));
}

// R-2: ALLOW on an Agents-pane card is the person's own press at the screen; Deny reaches the core from anywhere.
#[test]
fn an_agents_card_allow_from_a_non_screen_route_is_refused_until_the_switch_is_on_and_deny_goes_through() {
    use crate::card_gate::{take_refusals, with_os_trust, NEEDS_SCREEN};
    use iyakki_core_api::broker::synthetic_input;
    use iyakki_ui_sdk::agentinbox::AgentsPort as _;
    let mut p = CoreAgentsPort::new(Arc::new(NoWork), "ann");
    let _ = take_refusals();
    // the screen (no marker): the call reaches the core, which here serves no ledger
    assert_eq!(p.answer("task-1", "c1", true), Err(WorkError::Unavailable));
    // dev input, a resume ticket, a fleet master with the switch off: refused in words, with an audit line
    assert_eq!(synthetic_input(|| p.answer("task-1", "c1", true)), Err(WorkError::Refused(NEEDS_SCREEN.into())));
    assert_eq!(synthetic_input(|| with_os_trust(false, || p.answer("task-1", "c1", true))), Err(WorkError::Refused(NEEDS_SCREEN.into())));
    assert_eq!(take_refusals().len(), 2);
    // the switch on: as before
    assert_eq!(synthetic_input(|| with_os_trust(true, || p.answer("task-1", "c1", true))), Err(WorkError::Unavailable));
    // Deny from anywhere
    assert_eq!(synthetic_input(|| p.answer("task-1", "c1", false)), Err(WorkError::Unavailable));
    assert!(take_refusals().is_empty());
}

/// F-SDK-9995, Test 70 (2026-12-19, AMD host): the Work pane's port over the REAL hub of the core's task managers and the real ledger (files of a data folder), not a table:
/// two real queued tasks are listed as items, a pause is refused by the real hub in its words, a stop goes through the real hub with the yes the view asked for, the item list follows, another person's port
/// cannot reach them. Not run: the pane on a screen, a real agent run behind a task (no runner here), the facet calls that this core does not serve.
#[test]
fn the_work_pane_port_lists_and_stops_real_tasks_of_the_real_hub_and_a_stranger_reaches_none() {
    let _data = data("pane"); // the helper keeps the people of this test out of the real home folder
    let cx = crate::apps::tests::cx_with_admin_store("work-port-pane");
    let user = cx.session.user.clone();
    let root = iyakki_agent::testdir::outside_project("iyakki-wp-ws", "pane");
    std::fs::write(root.join("FEATURES.md"), "# Feature board\n").unwrap();
    let root = std::fs::canonicalize(&root).unwrap();
    let m = cx.tasks_facet().open_for(&user, &root, &root.join("FEATURES.md")).unwrap();
    let a = m.spawn(iyakki_shared::tasks::NewTask { title: "write the docs".into(), goal: "PRIVATE GOAL".into(), ..Default::default() }).unwrap();
    let b = m.spawn(iyakki_shared::tasks::NewTask { title: "fix the build".into(), goal: "PRIVATE GOAL".into(), ..Default::default() }).unwrap();
    let mut p = CoreWorkPort::new(crate::agent().host_probe().work(cx.data_dir()), &user);
    let rows = p.items().unwrap();
    let (ra, rb) = (rows.iter().find(|r| r.id == format!("task-{a}")).expect("the first task is an item"), rows.iter().find(|r| r.id == format!("task-{b}")).expect("the second task is an item"));
    assert_eq!((ra.title.as_str(), rb.title.as_str()), ("write the docs", "fix the build"));
    // the ledger mirrors a task that waits for a place as a queued item that is paused (nobody leases it), and says why it waits
    assert!(ra.state == "queued" && rb.state == "queued" && ra.paused && rb.paused && ra.waits_for == "waiting for a free place", "{rows:?}");
    assert!(!format!("{rows:?}").contains("PRIVATE GOAL"), "the goal is not in a row");
    // the real hub refuses to pause a task that only waits in its queue, in its own words; resuming is not served by this core and says so
    assert_eq!(p.pause(&ra.id, true), Err(WorkError::Refused("the task is queued".into())));
    assert!(matches!(p.pause(&ra.id, false), Err(WorkError::Refused(_))));
    // a stop goes through the real hub and the item leaves the running or waiting rows
    assert!(p.cancel(&rb.id).unwrap().contains(&rb.id));
    let stopped = p.items().unwrap();
    // the ledger shows a task the person stopped as failed, with the reason in words
    assert_eq!(stopped.iter().find(|r| r.id == rb.id).map(|r| (r.state.as_str(), r.waits_for.as_str())), Some(("failed", "stopped by you")), "{stopped:?}");
    assert_eq!(stopped.iter().find(|r| r.id == ra.id).map(|r| r.state.as_str()), Some("queued"), "the other item is untouched: {stopped:?}");
    // a name the core does not have is refused in words; another person reaches none of it
    assert!(matches!(p.cancel("task-nope"), Err(WorkError::Refused(_))));
    let mut other = CoreWorkPort::new(crate::agent().host_probe().work(cx.data_dir()), "wp-other");
    assert!(other.items().unwrap().is_empty());
    assert!(other.cancel(&ra.id).is_err() && other.pause(&ra.id, true).is_err());
    forget_user(cx.data_dir(), &user);
}
