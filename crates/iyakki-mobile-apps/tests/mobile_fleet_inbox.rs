//! F-MOB-196 (the computer's Home says "N waiting for you" with the SAME code as the phone's inbox) and F-MOB-198 (a slave computer's
//! questions are visible in the master's inbox and answered through the master). Written before the code. Fakes only.
use iyakki_app_launcher::{HomeData, HomeGroup, HomeTile};
use iyakki_mobile_apps::inbox::{merge, merge_fleet, reply_call, waiting_line, split_route};
use iyakki_mobile_apps::serve::serve_agents;
use iyakki_mobile_apps::scope::ScopeSet;
use iyakki_mobile_apps::wire::{waiting_body, waiting_read, Answer, WaitingItem, Waiting};
use iyakki_ui_sdk::agentinbox::{waiting_counts, waiting_phrase, AgentRun, MemAgents};

fn run(id: &str, state: &str, card: bool) -> AgentRun {
    AgentRun { id: id.into(), workspace: "shop".into(), title: format!("t-{id}"), kind: "task".into(), state: state.into(), card: card.then(|| ("card-1".into(), "run it".into())), last_activity: 5, ..AgentRun::default() }
}

fn list() -> iyakki_ui_sdk::agentinbox::AgentList {
    iyakki_ui_sdk::agentinbox::AgentList { now: 100, runs: vec![run("a", "needs you", false), run("b", "needs approval", true), run("c", "blocked", false), run("d", "running", false), run("e", "needs you", false)] }
}

#[test]
fn the_sentence_is_one_function_for_the_phone_the_home_and_the_shell() {
    assert_eq!(waiting_phrase(0, 0), "Nothing is waiting for you");
    assert_eq!(waiting_phrase(4, 0), "4 waiting for you");
    assert_eq!(waiting_phrase(4, 3), "4 waiting for you, 3 only at the computer");
    assert_eq!(waiting_line(&merge(&[("K".into(), waiting_read(&waiting_body(&list(), &[])))])), waiting_phrase(4, 2));
}

#[test]
fn the_shell_counts_the_waiting_runs_exactly_as_the_phone_is_told_and_leaves_snoozed_ones_out() {
    let l = list();
    assert_eq!(waiting_counts(&l, &[]), (4, 2));
    assert_eq!(waiting_counts(&l, &[("a".into(), 200)]), (3, 2), "a snooze that has not run out");
    assert_eq!(waiting_counts(&l, &[("a".into(), 50)]), (4, 2), "a snooze that ran out");
    let told = waiting_read(&waiting_body(&l, &[("a".into(), 200)]));
    assert_eq!(told.count, waiting_counts(&l, &[("a".into(), 200)]).0);
}

#[test]
fn the_computers_home_draws_the_same_line_as_the_phone_from_the_same_numbers() {
    let l = list();
    let (total, at_machine) = waiting_counts(&l, &[]);
    let tile = |key: &str, badge: u32| HomeTile { key: key.into(), label: key.into(), icon: "chat".into(), accent: [0; 4], badge, line: String::new() };
    let home = HomeData { machine: "Kitchen".into(), groups: vec![HomeGroup { id: "g".into(), label: "G".into(), tiles: vec![tile("sys:chat", total - 1), tile("sys:ide", 1)] }] };
    assert_eq!(home.needs_me(), total);
    assert_eq!(home.waiting_line(at_machine), waiting_line(&merge(&[("Kitchen".into(), waiting_read(&waiting_body(&l, &[])))])));
    assert_eq!(HomeData::default().waiting_line(0), "Nothing is waiting for you");
}

fn w(items: Vec<(&str, &str)>) -> Waiting {
    Waiting { digest: "d".into(), now: 1, count: items.len() as u32, items: items.into_iter().map(|(id, kind)| WaitingItem { id: id.into(), workspace: "w".into(), title: format!("t-{id}"), kind: kind.into() }).collect() }
}

#[test]
fn a_slaves_questions_show_in_the_masters_inbox_under_the_slaves_name_and_are_answered_through_the_master() {
    let inbox = merge_fleet("Study", &w(vec![("task-1", "question")]), &[("lenovo".into(), w(vec![("task-9", "question"), ("task-8", "approval")]))]);
    assert_eq!(inbox.total, 3);
    assert_eq!(inbox.at_machine, 1);
    let q: Vec<(&str, &str, &str)> = inbox.questions.iter().map(|q| (q.computer.as_str(), q.id.as_str(), q.via.as_deref().unwrap_or(""))).collect();
    // one session, the master's: the phone pairs one computer, the slave's run is named as run@host
    assert_eq!(q, vec![("Study", "task-1", ""), ("Study", "task-9@lenovo", "lenovo")]);
    let call = reply_call(5, &inbox.questions[1], "go on").unwrap();
    assert_eq!(call.args, vec!["task-9@lenovo".to_string(), "go on".to_string()]);
    assert_eq!(split_route("task-9@lenovo"), ("task-9", Some("lenovo")));
    assert_eq!(split_route("task-1"), ("task-1", None));
    assert_eq!(split_route("a@b@c"), ("a@b", Some("c")));
    assert_eq!(split_route("@x"), ("@x", None), "no run before the at sign: it is not a route");
}

#[test]
fn a_slave_cannot_name_a_host_that_breaks_the_route_and_the_audit_keeps_the_names() {
    let inbox = merge_fleet("Study", &w(vec![]), &[("len@ovo\t\n".into(), w(vec![("task-9", "question")]))]);
    let id = &inbox.questions[0].id;
    assert!(!id.contains(['\t', '\n']) && id.matches('@').count() == 1, "{id}");
    // the computer's own serve audits the call by names, the route included, never the words
    let mut m = MemAgents::new();
    m.set(vec![run("task-9", "needs you", false)], 1);
    let mut audit = Vec::new();
    let call = reply_call(1, &inbox.questions[0], "secret words").unwrap().line();
    let _ = Answer::parse(&serve_agents(&mut m, ScopeSet::phone_default(), &call, &mut |a, d| audit.push(format!("{a} {d}")))).unwrap();
    let last = audit.last().unwrap();
    assert!(last.contains("task-9@") && !last.contains("secret"), "{last}");
}
