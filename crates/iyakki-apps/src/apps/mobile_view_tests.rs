//! The Mobile view's calls over the REAL work facet and task hub in a temporary folder (F-MOB-48): what a phone's scopes allow reaches the
//! core as the signed-in person; what they do not allow never does. Written before `mobile_view.rs`.
use super::*;
use iyakki_agent::work_ledger::forget_user;
use iyakki_mobile_apps::wire::{digest_read, agents_read, spaces_read, subtasks_read, templates_read, Answer};

fn ask(work: Arc<dyn iyakki_agent_api::WorkApi>, user: &str, scopes: &str, line: &str, audit: &mut Vec<String>) -> Answer {
    Answer::parse(&port_call_over(work, user, scopes, line, &mut |a, d| audit.push(format!("{a} {d}")))).unwrap()
}

#[test]
fn a_phones_calls_reach_the_real_core_as_the_person_and_only_as_far_as_the_devices_scopes_go() {
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let cx = crate::apps::tests::cx_with_admin_store("mobile-view-calls");
    let user = cx.session.user.clone();
    let root = iyakki_agent::testdir::outside_project("iyakki-mv-ws", "calls");
    std::fs::write(root.join("FEATURES.md"), "# Feature board\n").unwrap();
    let root = std::fs::canonicalize(&root).unwrap();
    let m = cx.tasks_facet().open_for(&user, &root, &root.join("FEATURES.md")).unwrap();
    // no runner in this test: the task waits in its queue
    let id = m.spawn(iyakki_shared::tasks::NewTask { title: "write the docs".into(), goal: "PRIVATE GOAL".into(), ..Default::default() }).unwrap();
    let run = format!("task-{id}");
    let work = || crate::agent().host_probe().work(cx.data_dir());
    let mut audit: Vec<String> = Vec::new();

    // a device nobody gave anything: not even the list
    assert_eq!(ask(work(), &user, "", "call 1 agents.agents", &mut audit).result.unwrap_err().0, "scope");
    // the default of a phone reads the person's runs and workspaces through the cx's own facet (the path the shell takes)
    let text = port_call(&cx, &user, "work.read work.answer", "call 2 agents.agents", &mut |a, d| audit.push(format!("{a} {d}")));
    let list = agents_read(&Answer::parse(&text).unwrap().result.unwrap());
    let r = list.runs.iter().find(|r| r.id == run).expect("the run is listed");
    assert_eq!((r.title.as_str(), r.kind.as_str()), ("write the docs", "task"));
    assert!(list.now > 1_600_000_000 && !text.contains("PRIVATE GOAL"), "the goal is not in a row");
    assert_eq!(spaces_read(&ask(work(), &user, "work.read", "call 3 agents.workspaces", &mut audit).result.unwrap()).len(), 1);
    assert!(ask(work(), &user, "work.read", &format!("call 4 agents.talk\t{run}"), &mut audit).result.is_ok());
    // the subtask level and the saved starts are reads of the same facet
    let reached = |a: &Answer| a.result.as_ref().map_or_else(|e| e.0 != "scope" && e.0 != "unknown" && e.0 != "bad_request", |_| true);
    let subs = ask(work(), &user, "work.read", &format!("call 5 agents.subtasks\t{run}"), &mut audit);
    assert!(reached(&subs), "{subs:?}");
    assert!(subs.result.map(|b| subtasks_read(&b).len()).unwrap_or(0) <= 500);
    let starts = ask(work(), &user, "work.read", "call 6 agents.templates", &mut audit);
    assert!(reached(&starts), "{starts:?}");
    assert!(starts.result.map(|b| templates_read(&b)).unwrap_or_default().is_empty(), "this person saved no start");
    // the core's own refusals come back in its words: a made-up run, an empty message
    assert_eq!(ask(work(), &user, "work.read", "call 7 agents.talk\ttask-nope", &mut audit).result.unwrap_err().0, "refused");
    assert_eq!(ask(work(), &user, "work.read work.answer", &format!("call 8 agents.tell\t{run}\t  "), &mut audit).result.unwrap_err(), ("refused".to_string(), "write the message first".to_string()));
    // what the default does not hold never reaches the core: the run is not stopped, no card is answered
    for line in [format!("call 9 agents.cancel\t{run}"), format!("call 10 agents.pause\t{run}"), format!("call 11 agents.answer\t{run}\tc1\tallow")] {
        assert_eq!(ask(work(), &user, "work.read work.answer", &line, &mut audit).result.unwrap_err().0, "scope", "{line}");
    }
    let still = agents_read(&ask(work(), &user, "work.read", "call 12 agents.agents", &mut audit).result.unwrap());
    assert_eq!(still.runs.iter().find(|r| r.id == run).map(|r| r.state.clone()), list.runs.iter().find(|r| r.id == run).map(|r| r.state.clone()), "nothing changed on the computer");
    // with approve given to the device the call reaches the core, which refuses a card that does not wait, in its own words
    assert_eq!(ask(work(), &user, "work.read work.approve", &format!("call 13 agents.answer\t{run}\tc1\tallow"), &mut audit).result.unwrap_err(), ("refused".to_string(), "that approval is not waiting in this task".to_string()));
    // with control the stop goes through the core
    let stopped = ask(work(), &user, "work.read work.control", &format!("call 14 agents.cancel\t{run}"), &mut audit);
    assert!(reached(&stopped), "{stopped:?}");
    // another person on the same device and scopes sees none of it and cannot reach the run
    assert!(agents_read(&ask(work(), "mv-other", "work.read work.answer work.control", "call 15 agents.agents", &mut audit).result.unwrap()).runs.is_empty());
    assert!(ask(work(), "mv-other", "work.read work.answer work.control", &format!("call 16 agents.cancel\t{run}"), &mut audit).result.is_err());
    // a core that serves no ledger says so in the code a phone shows as "not available"
    assert_eq!(ask(Arc::new(iyakki_agent_api::NoWork), &user, "work.read", "call 17 agents.agents", &mut audit).result.unwrap_err().0, "unavailable");
    // the audit: names only
    let text = audit.join("\n");
    assert!(text.contains(&format!("mobile.call.refused agents.cancel {run} lacks work.control")) && text.contains(&format!("mobile.call agents.cancel {run} ")), "{text}");
    assert!(!text.contains("PRIVATE GOAL") && !text.contains("write the docs"), "{text}");
    forget_user(cx.data_dir(), &user);
}

/// F-MOB-14 (red first: the call did not exist). The digest of the background work reaches the phone through the REAL work facet: counts of the signed-in
/// person only (a queued task is counted, its goal never travels), under the read scope, and another person's phone on the same computer sees none of it.
#[test]
fn the_phones_work_digest_counts_the_persons_background_work_from_the_real_facet_and_never_carries_a_goal() {
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let cx = crate::apps::tests::cx_with_admin_store("mobile-view-digest");
    let user = cx.session.user.clone();
    let root = iyakki_agent::testdir::outside_project("iyakki-mv-ws", "digest");
    std::fs::write(root.join("FEATURES.md"), "# Feature board\n").unwrap();
    let root = std::fs::canonicalize(&root).unwrap();
    let m = cx.tasks_facet().open_for(&user, &root, &root.join("FEATURES.md")).unwrap();
    m.spawn(iyakki_shared::tasks::NewTask { title: "write the docs".into(), goal: "PRIVATE GOAL".into(), ..Default::default() }).unwrap();
    let work = || crate::agent().host_probe().work(cx.data_dir());
    let mut audit: Vec<String> = Vec::new();
    assert_eq!(ask(work(), &user, "", "call 1 mobile.work_digest", &mut audit).result.unwrap_err().0, "scope");
    let text = port_call(&cx, &user, "work.read", "call 2 mobile.work_digest", &mut |a, d| audit.push(format!("{a} {d}")));
    let line = digest_read(&Answer::parse(&text).unwrap().result.unwrap());
    assert!(line.running + line.queued + line.waiting >= 1, "the task is counted: {line:?}");
    assert!(!text.contains("PRIVATE GOAL") && !text.contains("write the docs"), "{text}");
    let other = digest_read(&ask(work(), "mv-other", "work.read", "call 3 mobile.work_digest", &mut audit).result.unwrap());
    assert_eq!((other.running, other.queued, other.waiting, other.blocked), (0, 0, 0, 0), "another person's phone sees none of it");
}

/// F-MOB-182 (written before the wiring; red: `port_call_with` did not exist). The two browsers' calls are routed by name to the workspace and
/// feature ports built over the REAL work facet's workspace list and a files port: the folder comes from the core's workspace, the files from the
/// files port, no new scope, and a core without the files port says so.
#[test]
fn the_browse_and_features_calls_reach_the_real_workspace_list_and_a_files_port_by_name_under_the_read_scope() {
    let _env = iyakki_testkit::EnvGuard::set(&[("IYAKKI_NO_HOST_HOME", Some("1"))]);
    let cx = crate::apps::tests::cx_with_admin_store("mobile-view-browse");
    let user = cx.session.user.clone();
    let root = iyakki_agent::testdir::outside_project("iyakki-mv-ws", "browse");
    std::fs::write(root.join("FEATURES.md"), "# Feature board\n").unwrap();
    let root = std::fs::canonicalize(&root).unwrap();
    let m = cx.tasks_facet().open_for(&user, &root, &root.join("FEATURES.md")).unwrap();
    m.spawn(iyakki_shared::tasks::NewTask { title: "write the docs".into(), goal: "PRIVATE GOAL".into(), ..Default::default() }).unwrap();
    let work = || crate::agent().host_probe().work(cx.data_dir());
    let space = spaces_read(&ask(work(), &user, "work.read", "call 1 agents.workspaces", &mut Vec::new()).result.unwrap()).remove(0);
    let rel = space.folder.trim_start_matches('/').to_string();
    let mut files = iyakki_ui_sdk::files::MemFiles::new();
    files.put(&format!("{rel}/src/lib.rs"), "pub fn a() {}\n");
    files.put(&format!("{rel}/FEATURES.md"), "| F-X-1 | One | P1 | planned | P1 | 0/0 | none | — | n |\n");
    let mut audit: Vec<String> = Vec::new();
    let mut go = |scopes: &str, line: &str, audit: &mut Vec<String>, files: &mut iyakki_ui_sdk::files::MemFiles| Answer::parse(&port_call_with(work(), files, "", &user, scopes, line, &mut |a, d| audit.push(format!("{a} {d}")))).unwrap();
    let dir = iyakki_mobile_apps::browse::dir_read(&go("work.read", &format!("call 2 browse.dir\t{}\t", space.session), &mut audit, &mut files).result.unwrap());
    assert_eq!(dir.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), vec!["src", "FEATURES.md"]);
    let f = iyakki_mobile_apps::browse::file_read(&go("work.read", &format!("call 3 browse.file\t{}\tsrc/lib.rs", space.session), &mut audit, &mut files).result.unwrap());
    assert_eq!(f.text, "pub fn a() {}\n");
    let page = iyakki_mobile_apps::features::page_read(&go("work.read", "call 4 features.page\t\t\t\t0", &mut audit, &mut files).result.unwrap());
    assert_eq!(page.rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), vec!["F-X-1"]);
    // no scope: nothing reaches a port; the audit names the call and the missing scope only
    assert_eq!(go("", &format!("call 5 browse.dir\t{}\t", space.session), &mut audit, &mut files).result.unwrap_err().0, "scope");
    assert!(audit.iter().any(|l| l == "mobile.call.refused browse.dir lacks work.read"), "{audit:?}");
    assert!(audit.iter().any(|l| l == &format!("mobile.call.file {} src/lib.rs", space.session)), "{audit:?}");
    // a core with no files port says so, and the agent inbox calls still go to the inbox
    let off = Answer::parse(&port_call_over(work(), &user, "work.read", &format!("call 6 browse.dir\t{}\t", space.session), &mut |_, _| {})).unwrap();
    assert_eq!(off.result.unwrap_err().0, "unavailable");
    assert!(ask(work(), &user, "work.read", "call 7 agents.agents", &mut audit).result.is_ok());
    forget_user(cx.data_dir(), &user);
}
