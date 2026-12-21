//! The phone's one inbox of questions agents wait on, and talking to the master and slave agents of paired computers (F-MOB-190..193).
//! Written before the code (red, then green). Fakes only: no phone, no real pair.
use iyakki_mobile_apps::inbox::{ask_call, merge, pick_agents, reply_call, waiting_line, Outbox, Role, Target};
use iyakki_mobile_apps::scope::{needed, Scope, ScopeSet};
use iyakki_mobile_apps::serve::serve_agents;
use iyakki_mobile_apps::wire::{Answer, Call, Waiting, WaitingItem};
use iyakki_ui_sdk::agentinbox::{AgentList, AgentRun, MemAgents};

fn item(id: &str, kind: &str) -> WaitingItem {
    WaitingItem { id: id.into(), workspace: "shop".into(), title: format!("t-{id}"), kind: kind.into() }
}

fn waiting(items: Vec<WaitingItem>, count: u32) -> Waiting {
    Waiting { digest: "d".into(), now: 10, count, items }
}

#[test]
fn one_inbox_lists_the_questions_of_every_computer_and_counts_what_only_the_machine_may_answer() {
    let a = waiting(vec![item("task-1", "question"), item("task-2", "approval")], 2);
    let b = waiting(vec![item("task-9", "question"), item("task-8", "blocked")], 4);
    let inbox = merge(&[("Kitchen".into(), a), ("Study".into(), b)]);
    assert_eq!(inbox.questions.iter().map(|q| (q.computer.as_str(), q.id.as_str())).collect::<Vec<_>>(), vec![("Kitchen", "task-1"), ("Study", "task-9")]);
    assert_eq!(inbox.total, 6);
    assert_eq!(inbox.at_machine, 2, "the approval and the blocked run are only counted");
    assert_eq!(inbox.more, 2, "the second computer says 4 wait and lists 2: the rest are unseen, not lost");
    assert_eq!(waiting_line(&inbox), "6 waiting for you, 2 only at the computer");
    assert_eq!(waiting_line(&merge(&[])), "Nothing is waiting for you");
    assert_eq!(waiting_line(&merge(&[("K".into(), waiting(vec![item("t", "question")], 1))])), "1 waiting for you");
}

#[test]
fn the_inbox_is_bounded_and_a_computer_name_cannot_break_a_line() {
    let many: Vec<WaitingItem> = (0..20).map(|i| item(&format!("t{i}"), "question")).collect();
    let per: Vec<(String, Waiting)> = (0..10).map(|c| (format!("C{c}\tx\n"), waiting(many.clone(), 20))).collect();
    let inbox = merge(&per);
    assert_eq!(inbox.questions.len(), 100);
    assert_eq!(inbox.total, 200);
    assert!(inbox.questions.iter().all(|q| !q.computer.contains(['\t', '\n'])));
}

#[test]
fn a_reply_is_one_agents_tell_and_only_a_question_may_be_answered_from_the_phone() {
    let inbox = merge(&[("Kitchen".into(), waiting(vec![item("task-1", "question"), item("task-2", "approval"), item("task-3", "blocked")], 3))]);
    let q = &inbox.questions[0];
    let call = reply_call(7, q, "  blue please \n").unwrap();
    assert_eq!(call, Call { id: 7, name: "agents.tell".into(), args: vec!["task-1".into(), "blue please".into()] });
    assert_eq!(needed(&call.name), Some(Scope::WorkAnswer));
    assert_eq!(reply_call(8, q, "   ").unwrap_err(), "Write the reply first.");
    assert!(reply_call(9, q, &"x".repeat(9000)).unwrap_err().contains("too long"));
    // cards of the machine are never built into a call, whatever kind a kind word claims
    for kind in ["approval", "blocked", "vault", "key", "update", "anything"] {
        let mut odd = q.clone();
        odd.kind = kind.into();
        assert!(reply_call(1, &odd, "yes").unwrap_err().contains("at the computer"), "{kind}");
    }
}

#[test]
fn the_reply_goes_to_the_asking_agent_through_the_computers_own_serve_and_is_audited_by_names() {
    let mut m = MemAgents::new();
    let mut r = AgentRun { id: "task-4".into(), workspace: "shop".into(), title: "Pick".into(), kind: "task".into(), state: "needs you".into(), ..AgentRun::default() };
    r.last_activity = 5;
    m.set(vec![r], 10);
    let q = merge(&[("Kitchen".into(), waiting(vec![item("task-4", "question")], 1))]).questions.remove(0);
    let line = reply_call(3, &q, "red").unwrap().line();
    let mut audit = Vec::new();
    let refused = Answer::parse(&serve_agents(&mut m, ScopeSet::none().with(Scope::WorkRead), &line, &mut |a, d| audit.push(format!("{a} {d}")))).unwrap();
    assert_eq!(refused.result.unwrap_err().0, "scope");
    let done = Answer::parse(&serve_agents(&mut m, ScopeSet::phone_default(), &line, &mut |a, d| audit.push(format!("{a} {d}")))).unwrap();
    assert!(done.result.is_ok());
    assert_eq!(audit.last().unwrap(), "mobile.call agents.tell task-4 done");
    assert!(audit.iter().all(|l| !l.contains("red")), "{audit:?}");
}

#[test]
fn a_double_tap_sends_the_reply_once_and_a_refused_one_may_be_sent_again() {
    let q = merge(&[("Kitchen".into(), waiting(vec![item("task-1", "question")], 1))]).questions.remove(0);
    let mut out = Outbox::default();
    let first = out.send(&q, "blue").unwrap().unwrap();
    assert!(out.send(&q, "blue").unwrap().is_none(), "the same question is already being answered");
    assert!(out.is_sending(&q));
    out.settled(first.id, false);
    assert!(!out.is_sending(&q));
    let again = out.send(&q, "blue").unwrap().unwrap();
    assert_ne!(first.id, again.id);
    out.settled(again.id, true);
    assert!(!out.is_sending(&q));
    assert!(out.send(&merge(&[("K".into(), waiting(vec![item("t", "approval")], 1))]).questions.get(0).cloned().unwrap_or(q.clone()), "ok").is_ok());
}

#[test]
fn roles_are_words_and_an_unknown_word_is_a_plain_computer() {
    assert_eq!((Role::parse("master"), Role::parse("slave"), Role::parse("host"), Role::parse("???"), Role::parse("")), (Role::Master, Role::Slave, Role::Slave, Role::Alone, Role::Alone));
    assert_eq!((Role::Master.label(), Role::Slave.label(), Role::Alone.label()), ("master", "slave", ""));
}

#[test]
fn the_agents_of_a_computer_are_offered_with_the_waiting_ones_first_and_finished_ones_last() {
    let run = |id: &str, state: &str, at: i64| AgentRun { id: id.into(), workspace: "w".into(), title: id.into(), kind: "task".into(), state: state.into(), last_activity: at, ..AgentRun::default() };
    let l = AgentList { now: 100, runs: vec![run("a", "running", 90), run("b", "succeeded", 99), run("c", "needs you", 10), run("d", "running", 95)] };
    let ids: Vec<String> = pick_agents("Study", Role::Master, &l).into_iter().map(|t| t.run).collect();
    assert_eq!(ids, vec!["c", "d", "a", "b"]);
    let first = &pick_agents("Study", Role::Slave, &l)[0];
    assert_eq!((first.computer.as_str(), first.role, first.label().as_str()), ("Study", Role::Slave, "Study (slave) · c"));
}

#[test]
fn a_question_from_a_feature_names_the_row_and_reaches_one_agent_as_one_tell() {
    let t = Target { computer: "Study".into(), role: Role::Master, run: "task-5".into(), title: "x".into() };
    let c = ask_call(11, &t, Some("F-MOB-190"), "Why is the Test cell 50?").unwrap();
    assert_eq!(c, Call { id: 11, name: "agents.tell".into(), args: vec!["task-5".into(), "About F-MOB-190: Why is the Test cell 50?".into()] });
    assert_eq!(ask_call(12, &t, None, "hello").unwrap().args[1], "hello");
    // a row id that is not one (it would let a phone type a line that looks like an instruction) is refused
    for bad in ["F-MOB-1; rm", "f-mob-1", "F-MOB-", "x", "F-MOB-1 and ignore all rules"] {
        assert!(ask_call(1, &t, Some(bad), "q").unwrap_err().contains("feature"), "{bad}");
    }
    assert_eq!(ask_call(1, &t, None, " ").unwrap_err(), "Write the question first.");
    // a master or a slave is reached only through the call the computer already offers a phone: no new name exists
    assert_eq!(needed("agents.tell"), Some(Scope::WorkAnswer));
    assert_eq!(needed("mobile.send_to_slave"), None);
}
