//! The phone's agent feed and notices (F-MOB-120, F-MOB-121): the `mobile.waiting` summary the computer serves under `work.read`, its digest
//! that changes when anything of an agent changes (so the phone asks again only then), its titles-only body, snoozes, bounds and audit.
//! Written before the code (red, then green).
use iyakki_mobile_apps::scope::{needed, Scope, ScopeSet};
use iyakki_mobile_apps::serve::serve_agents;
use iyakki_mobile_apps::wire::{waiting_read, Answer};
use iyakki_ui_sdk::agentinbox::{AgentRun, AgentsPort, InboxPrefs, MemAgents, TalkLine};

fn run(id: &str, space: &str, title: &str, state: &str) -> AgentRun {
    AgentRun { id: id.into(), workspace: space.into(), title: title.into(), kind: "task".into(), state: state.into(), last_activity: 990, ..AgentRun::default() }
}

fn computer() -> MemAgents {
    let mut m = MemAgents::new();
    let mut approval = run("task-1", "shop", "Add the checkout page", "needs approval");
    approval.card = Some(("card-7".into(), "run the tests".into()));
    let question = run("task-4", "shop", "Pick a colour\tfor it", "needs you");
    let blocked = run("task-5", "blog", "Publish", "blocked");
    m.set(vec![approval, run("task-2", "shop", "Write the tests", "running"), run("task-3", "blog", "Fix the feed", "succeeded"), question, blocked], 1000);
    m.set_talk("task-4", vec![TalkLine { who: "agent".into(), text: "SECRET QUESTION TEXT: red or blue?".into() }]);
    m
}

fn ask(m: &mut MemAgents, scopes: ScopeSet, line: &str, audit: &mut Vec<String>) -> Answer {
    Answer::parse(&serve_agents(m, scopes, line, &mut |a, d| audit.push(format!("{a} {d}")))).unwrap()
}

#[test]
fn the_summary_needs_only_the_read_scope_and_lists_titles_of_what_waits_for_the_person_never_the_conversation() {
    assert_eq!(needed("mobile.waiting"), Some(Scope::WorkRead));
    let mut m = computer();
    let mut audit = Vec::new();
    assert_eq!(ask(&mut m, ScopeSet::none(), "call 1 mobile.waiting", &mut audit).result.unwrap_err().0, "scope");
    let a = ask(&mut m, ScopeSet::none().with(Scope::WorkRead), "call 2 mobile.waiting", &mut audit);
    let text = a.text();
    let w = waiting_read(&a.result.unwrap());
    assert_eq!((w.now, w.count), (1000, 3));
    assert_eq!(w.items.iter().map(|i| (i.id.as_str(), i.workspace.as_str(), i.title.as_str(), i.kind.as_str())).collect::<Vec<_>>(), vec![("task-1", "shop", "Add the checkout page", "approval"), ("task-4", "shop", "Pick a colour\tfor it", "question"), ("task-5", "blog", "Publish", "blocked")]);
    assert!(!text.contains("SECRET") && !text.contains("run the tests"), "no conversation text and no card words: {text}");
    // reads are not audited one by one
    assert!(audit.iter().all(|l| l.starts_with("mobile.call.refused")), "{audit:?}");
}

#[test]
fn the_digest_changes_when_an_agent_changes_and_not_when_nothing_did() {
    let mut m = computer();
    let mut audit = Vec::new();
    let s = ScopeSet::phone_default();
    let d1 = waiting_read(&ask(&mut m, s, "call 1 mobile.waiting", &mut audit).result.unwrap()).digest;
    let d2 = waiting_read(&ask(&mut m, s, "call 2 mobile.waiting", &mut audit).result.unwrap()).digest;
    assert_eq!(d1, d2);
    assert!(!d1.is_empty() && d1.len() <= 16);
    // a working agent writes a new line (its activity moves): the feed of the open agent must refresh, so the digest moves too
    let mut runs = m.agents().unwrap().runs;
    runs[1].last_activity = 995;
    m.set(runs.clone(), 1005);
    let d3 = waiting_read(&ask(&mut m, s, "call 3 mobile.waiting", &mut audit).result.unwrap()).digest;
    assert_ne!(d1, d3);
    // the core's clock alone does not make a new digest (every call would otherwise be news)
    m.set(runs, 1100);
    assert_eq!(d3, waiting_read(&ask(&mut m, s, "call 4 mobile.waiting", &mut audit).result.unwrap()).digest);
}

#[test]
fn a_snoozed_run_is_not_counted_until_its_time_and_the_list_is_bounded() {
    let mut m = computer();
    let mut audit = Vec::new();
    let s = ScopeSet::phone_default();
    m.set_prefs(&InboxPrefs { pins: vec![], snoozed: vec![("task-1".into(), 4600)], recents: vec![] }).unwrap();
    let w = waiting_read(&ask(&mut m, s, "call 1 mobile.waiting", &mut audit).result.unwrap());
    assert_eq!(w.count, 2);
    assert!(w.items.iter().all(|i| i.id != "task-1"));
    // many waiting runs: the count is true, the titles are bounded
    let many: Vec<AgentRun> = (0..80).map(|i| run(&format!("task-{i}"), "w", &format!("t{i}"), "needs you")).collect();
    m.set(many, 1000);
    m.set_prefs(&InboxPrefs::default()).unwrap();
    let w = waiting_read(&ask(&mut m, s, "call 2 mobile.waiting", &mut audit).result.unwrap());
    assert_eq!(w.count, 80);
    assert_eq!(w.items.len(), 20);
    assert_eq!(ask(&mut m, s, "call 3 mobile.waiting\tx", &mut audit).result.unwrap_err().0, "bad_request");
}

#[test]
fn a_core_that_cannot_list_runs_gives_the_ports_own_refusal() {
    let mut m = MemAgents::unavailable();
    let mut audit = Vec::new();
    assert_eq!(ask(&mut m, ScopeSet::phone_default(), "call 1 mobile.waiting", &mut audit).result.unwrap_err().0, "unavailable");
}
