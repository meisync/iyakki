//! F-MOB-14 (written before the code; red, then green): the phone's home screen shows a digest of the background work of each paired
//! computer. The computer serves it as `mobile.work_digest` under `work.read` (counts, names only: no goal, no conversation, no card words),
//! the phone's link asks once and keeps the last answer, and one line per computer is made from it.
use iyakki_mobile_apps::remote::{Link, RemoteAgents, ASKING};
use iyakki_mobile_apps::scope::{needed, Scope, ScopeSet};
use iyakki_mobile_apps::serve::serve_agents;
use iyakki_mobile_apps::wire::{digest_read, home_digest_line, Answer};
use iyakki_ui_sdk::agentinbox::{AgentsPort, MemAgents};
use iyakki_ui_sdk::work::{WorkError, WorkLine};

fn busy() -> WorkLine {
    WorkLine { running: 2, queued: 1, waiting: 3, blocked: 1, failed: 0, cost_cents: 1234, kept: vec!["shop".into()], killed: false }
}

fn ask(m: &mut MemAgents, scopes: ScopeSet, line: &str, audit: &mut Vec<String>) -> Answer {
    Answer::parse(&serve_agents(m, scopes, line, &mut |a, d| audit.push(format!("{a} {d}")))).unwrap()
}

#[test]
fn the_computer_serves_the_digest_under_the_read_scope_as_counts_only_and_a_port_without_one_says_so() {
    assert_eq!(needed("mobile.work_digest"), Some(Scope::WorkRead));
    let mut m = MemAgents::new();
    let mut audit = Vec::new();
    assert_eq!(ask(&mut m, ScopeSet::none(), "call 1 mobile.work_digest", &mut audit).result.unwrap_err().0, "scope");
    // a computer that keeps no work digest
    assert_eq!(ask(&mut m, ScopeSet::phone_default(), "call 2 mobile.work_digest", &mut audit).result.unwrap_err().0, "unavailable");
    m.set_background(busy());
    let a = ask(&mut m, ScopeSet::phone_default(), "call 3 mobile.work_digest", &mut audit);
    let text = a.text();
    assert_eq!(digest_read(&a.result.unwrap()), busy());
    assert!(!text.contains("shop\tsecret") && text.lines().count() <= 3, "{text}");
    assert_eq!(ask(&mut m, ScopeSet::phone_default(), "call 4 mobile.work_digest\tx", &mut audit).result.unwrap_err().0, "bad_request");
    // a read is not audited one by one; the refusal is
    assert!(audit.iter().all(|l| l.starts_with("mobile.call.refused")) && audit.len() == 1, "{audit:?}");
}

#[test]
fn the_phone_asks_once_keeps_the_last_answer_and_does_not_ask_without_the_scope() {
    let link = Link::shared(ScopeSet::phone_default());
    let mut port = RemoteAgents::new(link.clone());
    assert_eq!(port.background(), Err(WorkError::Refused(ASKING.into())));
    assert_eq!(port.background(), Err(WorkError::Refused(ASKING.into())));
    let out = link.borrow_mut().take_out();
    assert_eq!(out.len(), 1, "asked once while the first is on its way: {out:?}");
    assert!(out[0].contains("mobile.work_digest"));
    let mut m = MemAgents::new();
    m.set_background(busy());
    let answer = serve_agents(&mut m, ScopeSet::phone_default(), &out[0], &mut |_, _| {});
    link.borrow_mut().put(&answer);
    assert_eq!(port.background(), Ok(busy()));
    // later reads ask again (the digest moves), but still one at a time
    assert_eq!(link.borrow_mut().take_out().len(), 1);
    // a device without the read scope is refused at once, nothing is sent
    let none = Link::shared(ScopeSet::none());
    let mut p2 = RemoteAgents::new(none.clone());
    assert!(matches!(p2.background(), Err(WorkError::Refused(_))));
    assert!(none.borrow_mut().take_out().is_empty());
}

#[test]
fn one_line_a_computer_for_the_home_screen_in_words_with_no_goal_or_card_text() {
    assert_eq!(home_digest_line("Kitchen", &busy()), "Kitchen: 3 waiting for you, 1 blocked, 2 running, 1 queued");
    assert_eq!(home_digest_line("Kitchen", &WorkLine::default()), "Kitchen: nothing in the background");
    assert_eq!(home_digest_line("Kitchen", &WorkLine { killed: true, ..busy() }), "Kitchen: the kill switch is on, nothing runs");
    // names are cut and cleaned, so a computer's name cannot write a long line on the home screen
    let long = "x".repeat(200);
    assert!(home_digest_line(&format!("{long}\nline2"), &busy()).len() < 120);
    assert!(!home_digest_line("A\tB\nC", &busy()).contains('\n'));
}
