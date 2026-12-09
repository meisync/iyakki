// F-IDE-93: the chat tools of the core's work ledger, `work_digest`, `work_status`, `work_watch` (free), `work_keep_set` and `work_cards_set` (ask).
// Written before the module (red first). They go through the facade getter `host_probe().work(..)` for the signed-in person; the ask cards never repeat
// typed text and nothing is written before the person's yes.
#![allow(unused_imports)]
mod moved_names {
    pub use iyakki_chatrun::apps::chat_settings::{arg_bool, no_args, Entry, Env};
    pub use serde_json::json;
    pub use iyakki_chatrun::apps::chat_port::ChatPort;
}
use moved_names::*;
use iyakki_chatrun::apps::chat_work::*;

use iyakki_agent::agent::{Risk, ToolDef};
use iyakki_agent::work_ledger::{for_user, forget_user, SnapState, TaskSnap};
use iyakki_shared::agent::Tools;
use iyakki_shared::settingstools::SettingsTools;
use std::sync::{Arc, Mutex};

struct NoTools;
impl Tools for NoTools {
    fn defs(&self) -> Vec<ToolDef> {
        vec![]
    }
    fn call(&self, name: &str, _a: &serde_json::Value) -> Result<String, String> {
        Err(format!("no tool {name}"))
    }
    fn describe(&self, name: &str, _a: &serde_json::Value) -> String {
        name.to_string()
    }
}

fn snap(id: &str, st: SnapState) -> TaskSnap {
    TaskSnap { id: id.into(), title: "PRIVATE TITLE".into(), workspace: "iyakki-src".into(), rows: vec![], branch: String::new(), state: st, text: "halfway".into(), pct: 50, cost_cents: 12, tokens: 3, card: None, needs_secret: false }
}

fn tools(tag: &str) -> (SettingsTools, std::path::PathBuf, String, Arc<Mutex<Vec<String>>>) {
    // a person's ledger lives in their home: never the real one (the agent crate is not compiled as a test here)
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let cx = crate::apps::tests::cx_with_admin_store(tag);
    let user = cx.session.user.clone();
    let dir = cx.data_dir().to_path_buf();
    let log: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(vec![]));
    let l = log.clone();
    let env = Env { dir: dir.clone(), user: user.clone(), admin: true, settings: cx.settings(), audit: Arc::new(move |k, d| l.lock().unwrap().push(format!("{k} {d}"))) };
    let t = SettingsTools::new(Arc::new(NoTools), true, entries(&crate::apps::chat_port::CxChat(&cx), &env));
    (t, dir, user, log)
}

#[test]
fn the_reads_are_free_the_sets_ask_and_the_prompt_rule_names_all_five() {
    let (t, _, _, _) = tools("work-chat-risk");
    let defs = t.defs();
    let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).unwrap_or_else(|| panic!("{n}")).risk;
    for n in ["subtask_status", "inbox_templates", "search_agent_talk", "inbox_prefs", "work_items", "work_digest", "work_status", "work_watch", "work_workspaces", "work_limits"] {
        assert_eq!(risk(n), Risk::Safe, "{n}");
    }
    for n in ["work_keep_set", "work_cards_set", "work_limits_set", "inbox_mark", "inbox_template_set", "subtask_tell", "ide_hand_on_model"] {
        assert_eq!(risk(n), Risk::Ask, "{n}");
    }
    assert_eq!(TOOLS.len(), 26);
    // F-IDE-130..132: the agent inbox's reads are free, its changes ask
    for n in ["list_waiting", "progress"] {
        assert_eq!(risk(n), Risk::Safe, "{n}");
    }
    for n in ["answer_agent", "switch_workspace", "workspace_task_resume"] {
        assert_eq!(risk(n), Risk::Ask, "{n}");
    }
    for n in ["workspace_task_start", "workspace_task_stop", "workspace_task_pause", "workspace_task_forget"] {
        assert_eq!(risk(n), Risk::Ask, "{n}");
    }
    for n in TOOLS {
        assert!(PROMPT_RULE.contains(n), "{n} is in the prompt rule");
    }
}

#[test]
fn the_digest_says_names_and_numbers_and_what_waits_for_the_person() {
    let (t, dir, user, _) = tools("work-chat-digest");
    assert!(t.call("work_digest", &json!({})).unwrap().contains("No background work"));
    let w = for_user(&dir, &user).unwrap();
    w.observe(&snap("task-t1", SnapState::Running)).unwrap();
    let mut c = snap("task-t2", SnapState::Running);
    w.observe(&c).unwrap();
    c.state = SnapState::NeedsYou;
    c.card = Some(("call-1".into(), "run cargo publish".into()));
    w.observe(&c).unwrap();
    let said = t.call("work_digest", &json!({})).unwrap();
    assert!(said.contains("Background: 1 running, 1 waiting for you"), "{said}");
    assert!(said.contains("Waits for you: task-t2"), "{said}");
    assert!(!said.contains("PRIVATE") && !said.contains("halfway"), "a digest has no content: {said}");
    forget_user(&dir, &user);
}

#[test]
fn the_status_names_the_card_and_an_unknown_item_is_said_in_words() {
    let (t, dir, user, _) = tools("work-chat-status");
    let w = for_user(&dir, &user).unwrap();
    w.observe(&snap("task-t1", SnapState::Running)).unwrap();
    let said = t.call("work_status", &json!({"id": "task-t1"})).unwrap();
    assert!(said.contains("task-t1 is running") && said.contains("50%"), "{said}");
    assert!(t.call("work_status", &json!({"id": "task-nope"})).unwrap_err().contains("no work item"));
    assert!(t.call("work_status", &json!({})).unwrap_err().contains("which item"));
    forget_user(&dir, &user);
}

#[test]
fn the_watch_goes_on_from_a_cursor() {
    let (t, dir, user, _) = tools("work-chat-watch");
    let w = for_user(&dir, &user).unwrap();
    w.observe(&snap("task-t1", SnapState::Running)).unwrap();
    let first = t.call("work_watch", &json!({})).unwrap();
    assert!(first.contains("task-t1") && first.contains("Next cursor"), "{first}");
    let cur: u64 = first.rsplit("Next cursor ").next().unwrap().trim_end_matches('.').trim().parse().unwrap();
    let again = t.call("work_watch", &json!({"cursor": cur})).unwrap();
    assert!(!again.contains("task-t1"), "{again}");
    forget_user(&dir, &user);
}

#[test]
fn keep_asks_on_a_card_that_never_repeats_typed_text_and_the_yes_writes_it_audited() {
    let (t, dir, user, log) = tools("work-chat-keep");
    let card = t.describe("work_keep_set", &json!({"session": "iyakki-src", "on": true}));
    assert!(card.contains("iyakki-src") && card.contains("sign out"), "{card}");
    assert!(!for_user(&dir, &user).unwrap().keep("iyakki-src"), "describing writes nothing");
    let r = t.call("work_keep_set", &json!({"session": "iyakki-src", "on": true})).unwrap();
    assert!(r.contains("keeps working"), "{r}");
    assert!(for_user(&dir, &user).unwrap().keep("iyakki-src"));
    assert!(log.lock().unwrap().iter().any(|l| l.starts_with("work.keep.chat on: done")), "{:?}", log.lock().unwrap());
    assert!(t.call("work_keep_set", &json!({"session": "iyakki-src"})).unwrap_err().contains("on"), "on is required");
    assert!(t.call("work_keep_set", &json!({"session": " ", "on": true})).is_err());
    forget_user(&dir, &user);
}

#[test]
fn the_card_switch_asks_and_is_off_until_said() {
    let (t, dir, user, _) = tools("work-chat-cards");
    let card = t.describe("work_cards_set", &json!({"on": true}));
    assert!(card.contains("Nothing answers it for you"), "{card}");
    assert!(!for_user(&dir, &user).unwrap().durable_cards());
    t.call("work_cards_set", &json!({"on": true})).unwrap();
    assert!(for_user(&dir, &user).unwrap().durable_cards());
    forget_user(&dir, &user);
}

// F-IDE-94: the workspace runs the core owns, by chat.
#[test]
fn the_workspaces_tool_lists_a_workspace_that_runs_in_the_background_and_the_limits_ask_before_they_change() {
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let cx = crate::apps::tests::cx_with_admin_store("work-chat-hub");
    let (user, dir) = (cx.session.user.clone(), cx.data_dir().to_path_buf());
    let log: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(vec![]));
    let l = log.clone();
    let env = Env { dir: dir.clone(), user: user.clone(), admin: true, settings: cx.settings(), audit: Arc::new(move |k, d| l.lock().unwrap().push(format!("{k} {d}"))) };
    let t = SettingsTools::new(Arc::new(NoTools), true, entries(&crate::apps::chat_port::CxChat(&cx), &env));
    assert_eq!(t.call("work_workspaces", &json!({})).unwrap(), "No workspace has work in the core.");
    // a workspace with one task that waits (no runner here: nothing starts), opened and closed again by the IDE
    let root = iyakki_agent::testdir::outside_project("iyakki-chat-hub", "ws");
    std::fs::write(root.join("FEATURES.md"), "# Feature board\n").unwrap();
    let root = std::fs::canonicalize(&root).unwrap();
    let m = cx.tasks_facet().open_for(&user, &root, &root.join("FEATURES.md")).unwrap();
    let id = m.spawn(iyakki_shared::tasks::NewTask { title: "PRIVATE TITLE".into(), goal: "PRIVATE GOAL".into(), ..Default::default() }).unwrap();
    let open = t.call("work_workspaces", &json!({})).unwrap();
    let name = root.file_name().unwrap().to_string_lossy().into_owned();
    assert!(open.contains(&format!("{name}: 1 queued (open in the AI IDE)")), "{open}");
    assert!(open.contains(&root.display().to_string()), "{open}");
    assert!(!open.contains("PRIVATE"), "names and numbers only: {open}");
    m.shutdown();
    drop(m);
    let closed = t.call("work_workspaces", &json!({})).unwrap();
    assert!(closed.contains(&format!("{name}: 1 queued (in the background)")), "{closed}");
    // the queued item is in the digest although no screen is on the workspace
    assert!(t.call("work_digest", &json!({})).unwrap().contains("1 queued"));
    assert!(t.call("work_status", &json!({"id": format!("task-{id}")})).unwrap().contains("is queued"));
    // limits: read, then a change that asks on a card with the number only
    let said = t.call("work_limits", &json!({})).unwrap();
    assert!(said.contains("At most 6 agents run at once on this computer") && said.contains("(0 run now"), "{said}");
    let card = t.describe("work_limits_set", &json!({"computer": 2}));
    assert!(card.contains("at most 2 agents"), "{card}");
    assert!(t.call("work_limits", &json!({})).unwrap().contains("At most 6"), "describing changes nothing");
    let r = t.call("work_limits_set", &json!({"computer": 2})).unwrap();
    assert!(r.contains("At most 2 agents"), "{r}");
    assert!(t.call("work_limits", &json!({})).unwrap().contains("At most 2 agents"));
    assert!(log.lock().unwrap().iter().any(|l| l.starts_with("work.limits.chat 2: done")), "{:?}", log.lock().unwrap());
    assert!(t.call("work_limits_set", &json!({})).unwrap_err().contains("computer"));
    assert!(t.call("work_limits_set", &json!({"computer": 99})).is_err());
    forget_user(&dir, &user);
}


// F-IDE-100: work started and changed from the ledger's side, by chat; every change asks on a card first.
#[test]
fn the_ledger_side_tools_ask_first_start_a_task_through_the_item_and_stop_pause_and_forget_it() {
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let cx = crate::apps::tests::cx_with_admin_store("work-chat-assign");
    let (user, dir) = (cx.session.user.clone(), cx.data_dir().to_path_buf());
    let log: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(vec![]));
    let l = log.clone();
    let env = Env { dir: dir.clone(), user: user.clone(), admin: true, settings: cx.settings(), audit: Arc::new(move |k, d| l.lock().unwrap().push(format!("{k} {d}"))) };
    let t = SettingsTools::new(Arc::new(NoTools), true, entries(&crate::apps::chat_port::CxChat(&cx), &env));
    let root = iyakki_agent::testdir::outside_project("iyakki-chat-assign", "ws");
    std::fs::write(root.join("FEATURES.md"), "# Feature board\n").unwrap();
    let root = std::fs::canonicalize(&root).unwrap();
    let m = cx.tasks_facet().open_for(&user, &root, &root.join("FEATURES.md")).unwrap();
    let name = root.file_name().unwrap().to_string_lossy().into_owned();
    // the card names the workspace and the title and writes nothing
    let card = t.describe("workspace_task_start", &json!({"workspace": name, "title": "tidy the docs"}));
    assert!(card.contains(&name) && card.contains("tidy the docs"), "{card}");
    assert!(m.list().is_empty(), "describing starts nothing");
    // an unknown workspace and a missing goal are said in words
    assert!(t.call("workspace_task_start", &json!({"workspace": "nowhere", "title": "x"})).unwrap_err().contains("no workspace named nowhere"));
    assert!(t.call("workspace_task_start", &json!({"workspace": name})).unwrap_err().contains("title or a goal"));
    let said = t.call("workspace_task_start", &json!({"workspace": name, "title": "tidy the docs", "goal": "tidy the docs"})).unwrap();
    let work = said.split_whitespace().find(|w| w.starts_with("task-")).expect("the answer names the item").trim_end_matches('.').to_string();
    assert_eq!(m.list().len(), 1, "one task made");
    assert!(t.call("work_status", &json!({"id": work})).unwrap().contains(&work), "the item is in the ledger");
    // pause and stop of a task that does not run say so in words; forget drops it
    let card = t.describe("workspace_task_forget", &json!({"work": work}));
    assert!(card.contains(&work) && card.contains("working copy"), "{card}");
    assert!(t.call("workspace_task_forget", &json!({})).unwrap_err().contains("work id"));
    assert!(t.call("workspace_task_forget", &json!({"work": "task-nope"})).unwrap_err().contains("no task behind"));
    t.call("workspace_task_forget", &json!({"work": work})).unwrap();
    assert!(log.lock().unwrap().iter().any(|l| l.starts_with("workspace_task_forget.chat") && l.contains("done")), "{:?}", log.lock().unwrap());
    assert!(log.lock().unwrap().iter().any(|l| l.starts_with("workspace_task_start.chat")), "{:?}", log.lock().unwrap());
    m.shutdown();
    forget_user(&dir, &user);
}

// F-IDE-104: the list of the runs of the person's workspaces, free, read only, waiting-for-you first, names and numbers only.
#[test]
fn work_items_lists_the_runs_one_line_each_with_what_waits_first_and_changes_nothing() {
    let (t, dir, user, log) = tools("work-chat-items");
    assert_eq!(t.call("work_items", &json!({})).unwrap(), "No run in the ledger.");
    let w = for_user(&dir, &user).unwrap();
    w.observe(&snap("task-a1", SnapState::Running)).unwrap();
    let mut card = TaskSnap { workspace: "site".into(), ..snap("task-b2", SnapState::Running) };
    w.observe(&card).unwrap();
    card.state = SnapState::NeedsYou;
    card.card = Some(("c9".into(), "run the tests".into()));
    w.observe(&card).unwrap();
    let all = t.call("work_items", &json!({})).unwrap();
    let lines: Vec<&str> = all.lines().collect();
    assert_eq!(lines.len(), 2, "{all}");
    assert!(lines[0].starts_with("site:") && lines[0].contains("needs approval") && lines[0].contains("run the tests") && lines[0].contains("[task-b2]"), "what waits for the person comes first: {all}");
    assert!(lines[1].starts_with("iyakki-src:") && lines[1].contains("running") && lines[1].contains("[task-a1]"), "{all}");
    let one = t.call("work_items", &json!({"workspace": "site"})).unwrap();
    assert_eq!(one.lines().count(), 1, "{one}");
    assert_eq!(t.call("work_items", &json!({"max": 1})).unwrap().lines().count(), 1);
    assert!(log.lock().unwrap().is_empty(), "a read writes no audit line and answers no card: {:?}", log.lock().unwrap());
    assert!(for_user(&dir, &user).unwrap().digest(None).needs_approval.len() == 1, "the card still waits for the person");
    forget_user(&dir, &user);
}

// ---- F-IDE-130..132: the agent inbox by chat, written before the tools
#[test]
fn list_waiting_and_progress_say_what_waits_for_the_person_and_how_far_each_run_is_and_change_nothing() {
    let (t, dir, user, _) = tools("work-chat-inbox");
    assert!(t.call("list_waiting", &json!({})).unwrap().contains("No agent waits"));
    assert_eq!(t.call("progress", &json!({})).unwrap(), "No agent run in the ledger.");
    let w = for_user(&dir, &user).unwrap();
    w.observe(&snap("task-t1", SnapState::Running)).unwrap();
    let mut c = snap("task-t2", SnapState::Running);
    w.observe(&c).unwrap();
    c.state = SnapState::NeedsYou;
    c.card = Some(("call-1".into(), "run cargo publish".into()));
    w.observe(&c).unwrap();
    let said = t.call("list_waiting", &json!({})).unwrap();
    assert!(said.starts_with("1 wait for the person:"), "{said}");
    assert!(said.contains("[task-t2]") && said.contains("waits for: run cargo publish") && said.contains("only the person answers it"), "{said}");
    assert!(!said.contains("task-t1"), "a run that works does not wait: {said}");
    let p = t.call("progress", &json!({})).unwrap();
    assert!(p.contains("iyakki-src: 1 waiting for you, 1 working"), "{p}");
    assert!(p.contains("[task-t1]") && p.contains("50%") && p.contains("[task-t2]"), "{p}");
    assert!(p.contains("now 1 waiting for you, 1 working"), "the last day in one line: {p}");
    let one = t.call("progress", &json!({"work": "task-t1"})).unwrap();
    assert!(one.contains("running") && one.contains("Last: halfway") && !one.contains("task-t2"), "{one}");
    assert!(t.call("progress", &json!({"work": "task-nope"})).unwrap_err().contains("no run"));
    assert!(t.call("progress", &json!({"workspace": "nope"})).unwrap().contains("No workspace named nope"));
    // reading changed nothing: the card still waits
    assert!(w.status("task-t2").unwrap().card.is_some());
    forget_user(&dir, &user);
}

#[test]
fn answer_agent_never_answers_an_approval_card_and_its_card_shows_the_message_before_anything_is_sent() {
    let (t, dir, user, log) = tools("work-chat-answer");
    let w = for_user(&dir, &user).unwrap();
    let mut c = snap("task-t2", SnapState::Running);
    w.observe(&c).unwrap();
    c.state = SnapState::NeedsYou;
    c.card = Some(("call-1".into(), "run cargo publish".into()));
    w.observe(&c).unwrap();
    // every way of trying to approve through the tool is refused before the person is asked, and refused again if the call is made anyway
    for args in [json!({"work": "task-t2", "reply": "yes", "approve": true}), json!({"work": "task-t2", "allow": true}), json!({"work": "task-t2", "deny": true, "reply": "no"}), json!({"work": "task-t2", "card": "call-1", "verdict": "approve", "reply": "ok"})] {
        assert_eq!(t.refusal("answer_agent", &args).as_deref(), Some(iyakki_agent_api::ANSWER_IS_THE_PERSONS), "{args}");
        assert_eq!(t.call("answer_agent", &args).unwrap_err(), iyakki_agent_api::ANSWER_IS_THE_PERSONS, "{args}");
    }
    assert!(w.status("task-t2").unwrap().card.is_some(), "the card still waits for the person");
    assert!(log.lock().unwrap().is_empty(), "nothing was sent or audited as sent: {:?}", log.lock().unwrap());
    // a plain message: no refusal; the card names the run, and the preview shows the person what would be sent
    let args = json!({"work": "task-t2", "reply": "use the staging registry"});
    assert_eq!(t.refusal("answer_agent", &args), None);
    assert!(t.describe("answer_agent", &args).contains("task-t2"));
    assert!(t.preview("answer_agent", &args).unwrap().contains("use the staging registry"));
    // this ledger item has no task behind it (a snapshot): the core says so in words, and the audit never has the words of the message
    let e = t.call("answer_agent", &args).unwrap_err();
    assert!(e.contains("no task behind"), "{e}");
    assert!(t.call("answer_agent", &json!({"work": "task-t2"})).unwrap_err().contains("reply"));
    assert!(!log.lock().unwrap().iter().any(|l| l.contains("staging")), "{:?}", log.lock().unwrap());
    assert!(w.status("task-t2").unwrap().card.is_some(), "a message answers no card");
    forget_user(&dir, &user);
}

#[test]
fn switch_workspace_asks_then_leaves_the_request_for_the_ide_and_resume_asks_first() {
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let cx = crate::apps::tests::cx_with_admin_store("work-chat-switch");
    let (user, dir) = (cx.session.user.clone(), cx.data_dir().to_path_buf());
    let log: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(vec![]));
    let l = log.clone();
    let env = Env { dir: dir.clone(), user: user.clone(), admin: true, settings: cx.settings(), audit: Arc::new(move |k, d| l.lock().unwrap().push(format!("{k} {d}"))) };
    let t = SettingsTools::new(Arc::new(NoTools), true, entries(&crate::apps::chat_port::CxChat(&cx), &env));
    let root = iyakki_agent::testdir::outside_project("iyakki-chat-switch", "ws");
    std::fs::write(root.join("FEATURES.md"), "# Feature board\n").unwrap();
    let root = std::fs::canonicalize(&root).unwrap();
    let m = cx.tasks_facet().open_for(&user, &root, &root.join("FEATURES.md")).unwrap();
    let id = m.spawn(iyakki_shared::tasks::NewTask { title: "x".into(), goal: "x".into(), ..Default::default() }).unwrap();
    let name = root.file_name().unwrap().to_string_lossy().into_owned();
    let work = crate::agent().host_probe().work(cx.data_dir());
    // the card names the workspace; describing it leaves no request
    let card = t.describe("switch_workspace", &json!({"workspace": name}));
    assert!(card.contains(&name) && card.contains("keeps running"), "{card}");
    assert_eq!(work.take_open(&user).unwrap(), None);
    assert!(t.call("switch_workspace", &json!({"workspace": "no-such"})).unwrap_err().contains("no workspace"));
    assert!(t.call("switch_workspace", &json!({})).unwrap_err().contains("workspace"));
    let r = t.call("switch_workspace", &json!({"workspace": name})).unwrap();
    assert!(r.contains(&name), "{r}");
    assert_eq!(work.take_open(&user).unwrap(), Some(root.display().to_string()), "the AI IDE takes the folder");
    assert!(log.lock().unwrap().iter().any(|l| l.starts_with("switch_workspace.chat asked")), "{:?}", log.lock().unwrap());
    // resume: its card names the run; a queued run is not resumed, in the core's words
    let wid = format!("task-{id}");
    assert!(t.describe("workspace_task_resume", &json!({"work": wid})).contains(&wid));
    assert!(t.call("workspace_task_resume", &json!({"work": wid})).unwrap_err().contains("queued"));
    assert!(t.call("workspace_task_resume", &json!({})).unwrap_err().contains("work"));
    drop(m);
    forget_user(&dir, &user);
}

// F-IDE-138: the chat tool that says what the agent inbox keeps for the person: free, read only, the person's own file.
#[test]
fn inbox_prefs_says_what_the_inbox_keeps_and_changes_nothing() {
    let (t, dir, user, log) = tools("work-chat-prefs");
    assert!(t.call("inbox_prefs", &json!({})).unwrap().contains("keeps nothing yet"));
    iyakki_agent_api::WorkApi::set_inbox_prefs(&iyakki_agent::work_facet::RealWork::new(&dir), &user, &iyakki_agent_api::InboxPrefsView { pins: vec!["task-1".into()], snoozed: vec![("task-2".into(), 77)], recents: vec!["site".into()] }).unwrap();
    let said = t.call("inbox_prefs", &json!({})).unwrap();
    assert!(said.contains("Pinned: task-1") && said.contains("task-2 until 77") && said.contains("Recent workspaces: site"), "{said}");
    assert!(log.lock().unwrap().is_empty(), "a read writes no audit line");
    forget_user(&dir, &user);
}

// F-IDE-138a: the chat pins, unpins, snoozes and wakes a run of the person's own inbox settings; it asks on a card, and names a run the ledger has.
#[test]
fn inbox_mark_pins_snoozes_and_wakes_a_known_run_after_a_card_and_refuses_the_rest() {
    let (t, dir, user, log) = tools("work-chat-mark");
    let w = for_user(&dir, &user).unwrap();
    w.observe(&snap("task-a1", SnapState::Running)).unwrap();
    let card = t.describe("inbox_mark", &json!({"run": "task-a1", "action": "snooze", "minutes": 15}));
    assert!(card.contains("task-a1") && card.contains("15"), "{card}");
    assert!(t.call("inbox_prefs", &json!({})).unwrap().contains("keeps nothing yet"), "describing changes nothing");
    assert!(t.call("inbox_mark", &json!({"run": "task-a1", "action": "pin"})).unwrap().contains("Pinned task-a1"));
    let r = t.call("inbox_mark", &json!({"run": "task-a1", "action": "snooze", "minutes": 15})).unwrap();
    assert!(r.contains("15 minutes"), "{r}");
    let said = t.call("inbox_prefs", &json!({})).unwrap();
    assert!(said.contains("Pinned: task-a1") && said.contains("task-a1 until "), "{said}");
    t.call("inbox_mark", &json!({"run": "task-a1", "action": "wake"})).unwrap();
    t.call("inbox_mark", &json!({"run": "task-a1", "action": "unpin"})).unwrap();
    assert!(t.call("inbox_prefs", &json!({})).unwrap().contains("keeps nothing yet"));
    assert!(log.lock().unwrap().iter().any(|l| l.starts_with("inbox.mark.chat task-a1 pin")), "{:?}", log.lock().unwrap());
    // a run the ledger does not have, a bad action and a silly time are refused in words
    assert!(t.call("inbox_mark", &json!({"run": "task-zz", "action": "pin"})).unwrap_err().contains("no run"));
    assert!(t.call("inbox_mark", &json!({"run": "task-a1", "action": "delete"})).unwrap_err().contains("pin, unpin, snooze or wake"));
    assert!(t.call("inbox_mark", &json!({"run": "task-a1", "action": "snooze", "minutes": 0})).is_err());
    assert!(t.call("inbox_mark", &json!({"run": "task-a1", "action": "snooze", "minutes": 999999})).is_err());
    forget_user(&dir, &user);
}

// F-IDE-139: the chat's search over the person's own runs' conversations: free, read only, bounded, an empty text refused; it finds nothing for a person with no run.
#[test]
fn search_agent_talk_is_free_read_only_and_says_so_when_no_run_of_the_person_said_it() {
    let (t, dir, user, log) = tools("work-chat-search");
    assert_eq!(t.call("search_agent_talk", &json!({"words": "staging key"})).unwrap(), "No run of yours said that.");
    assert!(t.call("search_agent_talk", &json!({"words": "   "})).unwrap_err().contains("say what to look for"));
    assert!(t.call("search_agent_talk", &json!({"words": "x".repeat(101)})).is_err());
    assert!(log.lock().unwrap().is_empty(), "a read writes no audit line");
    forget_user(&dir, &user);
}

// F-IDE-141: saved starts by chat: listed free, saved and removed after a card, nothing started, bounded, and the person's own file.
#[test]
fn inbox_templates_are_listed_free_saved_and_removed_after_a_card_and_start_nothing() {
    let (t, dir, user, log) = tools("work-chat-templates");
    assert_eq!(t.call("inbox_templates", &json!({})).unwrap(), "No saved start yet.");
    let card = t.describe("inbox_template_set", &json!({"action": "save", "workspace": "site", "title": "Nightly check", "goal": "check the links"}));
    assert!(card.contains("Nightly check") && card.contains("site") && card.contains("starts nothing"), "{card}");
    assert_eq!(t.call("inbox_templates", &json!({})).unwrap(), "No saved start yet.", "describing changes nothing");
    let said = t.call("inbox_template_set", &json!({"action": "save", "workspace": "site", "title": "Nightly check", "goal": "check the links\nreport the broken ones"})).unwrap();
    assert!(said.contains("t1") && said.contains("workspace_task_start"), "{said}");
    t.call("inbox_template_set", &json!({"action": "save", "workspace": "docs", "title": "Spell check", "goal": ""})).unwrap();
    let all = t.call("inbox_templates", &json!({})).unwrap();
    assert_eq!(all.lines().count(), 2, "{all}");
    assert!(all.contains("t1: Nightly check in site - check the links") && !all.contains("report the broken"), "{all}");
    assert!(t.call("inbox_template_set", &json!({"action": "save", "workspace": "", "title": "x"})).is_err());
    assert!(t.call("inbox_template_set", &json!({"action": "save", "workspace": "site", "title": "x".repeat(121)})).is_err());
    assert!(t.call("inbox_template_set", &json!({"action": "other"})).unwrap_err().contains("save or remove"));
    assert!(t.call("inbox_template_set", &json!({"action": "remove", "id": "t9"})).unwrap_err().contains("no saved start"));
    t.call("inbox_template_set", &json!({"action": "remove", "id": "t1"})).unwrap();
    assert_eq!(t.call("inbox_templates", &json!({})).unwrap().lines().count(), 1);
    assert!(log.lock().unwrap().iter().any(|l| l.starts_with("inbox.template.chat")), "{:?}", log.lock().unwrap());
    assert!(for_user(&dir, &user).unwrap().digest(None).counts.is_empty(), "nothing was started");
    forget_user(&dir, &user);
}

// F-IDE-150: the chat tools of the subtask level: the status is free and read only, the tell asks on a card that names the run and the subtask and never the words.
#[test]
fn subtask_status_is_free_and_subtask_tell_asks_names_the_subtask_and_refuses_what_is_not_there() {
    let (t, dir, user, log) = tools("work-chat-subtasks");
    // a run that is not a task of this person's workspaces has no subtasks
    assert!(t.call("subtask_status", &json!({"run": "task-nope"})).is_err());
    assert!(t.call("subtask_status", &json!({})).is_err());
    let card = t.describe("subtask_tell", &json!({"run": "task-a1", "subtask": "F-A-2", "message": "CANARY words"}));
    assert!(card.contains("task-a1") && card.contains("F-A-2") && !card.contains("CANARY"), "{card}");
    assert!(t.call("subtask_tell", &json!({"run": "task-nope", "subtask": "F-A-2", "message": "hello"})).is_err());
    assert!(!log.lock().unwrap().iter().any(|l| l.contains("CANARY")), "the words are in no audit line");
    forget_user(&dir, &user);
}

// F-IDE-151: the chat tool that hands a stopped run to another model asks on a card that names the run and the model (never the goal), and refuses what is not there.
#[test]
fn ide_hand_on_model_asks_names_the_run_and_the_model_and_refuses_what_is_not_there() {
    let (t, dir, user, log) = tools("work-chat-handmodel");
    let card = t.describe("ide_hand_on_model", &json!({"run": "task-a1", "model": "model-new"}));
    assert!(card.contains("task-a1") && card.contains("model-new") && card.contains("conversation"), "{card}");
    assert!(t.call("ide_hand_on_model", &json!({"run": "task-nope", "model": "model-new"})).is_err());
    assert!(t.call("ide_hand_on_model", &json!({"run": "task-nope"})).is_err());
    assert!(t.call("ide_hand_on_model", &json!({"model": "m"})).is_err());
    assert!(!log.lock().unwrap().iter().any(|l| l.contains("model-new")), "a refused hand-on is not logged as done");
    forget_user(&dir, &user);
}
