//! F-MOB-194: the computer tells the phone its fleet role in the read-only call `mobile.fleet_role` (additive). Written before the code.
use iyakki_mobile_apps::inbox::Role;
use iyakki_mobile_apps::scope::{needed, Scope, ScopeSet};
use iyakki_mobile_apps::serve::serve_agents;
use iyakki_mobile_apps::wire::{fleet_role_read, Answer};
use iyakki_ui_sdk::agentinbox::{AgentsPort, MemAgents};

fn ask(m: &mut MemAgents, s: ScopeSet, line: &str, audit: &mut Vec<String>) -> Answer {
    Answer::parse(&serve_agents(m, s, line, &mut |a, d| audit.push(format!("{a} {d}")))).unwrap()
}

#[test]
fn the_call_needs_only_the_read_scope_and_says_master_slave_or_alone() {
    assert_eq!(needed("mobile.fleet_role"), Some(Scope::WorkRead));
    let mut audit = Vec::new();
    let mut m = MemAgents::new();
    assert_eq!(ask(&mut m, ScopeSet::none(), "call 1 mobile.fleet_role", &mut audit).result.unwrap_err().0, "scope");
    for (set, want) in [("master", Role::Master), ("host", Role::Slave), ("none", Role::Alone)] {
        m.set_fleet_role(set);
        let a = ask(&mut m, ScopeSet::phone_default(), "call 2 mobile.fleet_role", &mut audit);
        assert_eq!(Role::parse(&fleet_role_read(&a.result.unwrap())), want, "{set}");
    }
    assert!(audit.iter().all(|l| l.starts_with("mobile.call.refused")), "reads are not audited one by one: {audit:?}");
}

#[test]
fn a_port_that_cannot_say_answers_unavailable_and_an_unknown_word_is_alone_and_no_argument_is_taken() {
    let mut audit = Vec::new();
    let mut m = MemAgents::new();
    assert_eq!(ask(&mut m, ScopeSet::phone_default(), "call 1 mobile.fleet_role", &mut audit).result.unwrap_err().0, "unavailable");
    m.set_fleet_role("something a later core adds\twith a tab");
    let a = ask(&mut m, ScopeSet::phone_default(), "call 2 mobile.fleet_role", &mut audit);
    assert_eq!(Role::parse(&fleet_role_read(&a.result.unwrap())), Role::Alone);
    assert_eq!(ask(&mut m, ScopeSet::phone_default(), "call 3 mobile.fleet_role\tx", &mut audit).result.unwrap_err().0, "bad_request");
    let _ = AgentsPort::agents(&mut m);
}
