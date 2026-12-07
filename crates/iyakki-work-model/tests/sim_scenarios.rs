//! Scripted scenarios on the master and its hosts, each one a story from the design's failure table (docs/development/FLEET-WORK-DESIGN.md,
//! section 5): two masters after a partition, a poison item, a budget reached in the middle of a DAG, quiet hours with leases in hand, a
//! host that lies about a result, cancel down a wide fan-out, and long runs. Every scenario ends by reading its whole ledger through the
//! simulation's [`Checker`] (exactly-once effect, fences, slots, DAG order) and by replaying the ledger to the same state.
//!
//! The 10,000-item run is `#[ignore]`d (it takes minutes in a debug build). To run it:
//! `cargo test -p iyakki-work-model --test sim_scenarios -- --ignored`

mod common;

use common::*;
use iyakki_work_model::sim::Checker;
use iyakki_work_model::*;
use std::time::Instant;

/// The ledger, read the way the simulation reads it: every invariant of the checker, and the state it replays to.
fn check_ledger(m: &Master) {
    let mut c = Checker::new();
    for r in m.ledger() {
        c.observe(r).unwrap_or_else(|e| panic!("the ledger broke an invariant: {e}"));
    }
    c.agree(m.state()).unwrap_or_else(|e| panic!("{e}"));
    let replayed = State::replay(m.ledger()).unwrap();
    assert!(&replayed == m.state(), "the ledger replays to the state");
}

fn completions_of(m: &Master, id: &str) -> usize {
    m.ledger().iter().filter(|r| matches!(r, Record::Completed { work, .. } if work == &wid(id))).count()
}

// ------------------------------------------------------------------------------------------------ two masters

#[test]
fn two_masters_after_a_partition_the_lower_term_is_deposed_and_its_work_runs_again_but_each_ledger_completes_it_once() {
    let mut a = master();
    join(&mut a, "h1", 1, 0);
    join(&mut a, "h2", 1, 0);
    a.assign(WorkSpec::simple("w1"), 0).unwrap();
    a.assign(WorkSpec::simple("w2"), 0).unwrap();
    let g1 = run(&mut a, "h1", "w1", 1);
    let g2 = run(&mut a, "h2", "w2", 1);
    assert_eq!((g1.fence, g2.fence), (Fence { term: 1, n: 1 }, Fence { term: 1, n: 2 }));

    // the partition: an operator starts a master from the ledger it has, term 2. Master A does not hear about it.
    let mut b = Master::take_over(Config::default(), a.ledger().to_vec(), 50).unwrap();
    assert_eq!(b.state().term, 2);
    // the work A started on h2 still finishes under A's lease, and A records it
    assert_eq!(complete(&mut a, "h2", &g2, result(1), 55), Some(Verdict::Accepted));
    assert_eq!(completions_of(&a, "w2"), 1);

    // h1 has heard term 2 (from B) and says so to A: A is the lower term and steps down, for good
    let heard = a.handle(FromHost { term: 2, host: hid("h1"), msg: HostMsg::Renew { leases: vec![(wid("w1"), g1.fence)] } }, 56);
    assert!(matches!(a.state().role, Role::Deposed { by: 2 }), "A is deposed by term 2");
    assert!(heard.iter().all(|(_, m)| matches!(m, MasterMsg::Refused { .. })), "a deposed master answers with refusals only");
    assert!(matches!(a.assign(WorkSpec::simple("w3"), 57), Err(e) if e.code == ErrorCode::Deposed));
    check_ledger(&a);

    // B's timers were armed at its start: the leases of w1 and w2 run out there, and the items go back to the queue
    b.tick(80);
    assert_eq!(state_of(&b, "w1"), ItemState::Queued);
    assert_eq!(state_of(&b, "w2"), ItemState::Queued);
    // h1 and h2 ask B (term 2): B offers w1 to h1 and w2 to h2, and both run under B's fences
    let g1b = want(&mut b, "h1", 1, 90).into_iter().find(|g| g.work == wid("w1")).expect("B offers w1 again");
    assert_eq!(g1b.fence.term, 2);
    let g2b = want(&mut b, "h2", 1, 90).into_iter().find(|g| g.work == wid("w2")).expect("B offers w2 again");
    assert_eq!(g2b.fence.term, 2);
    assert_eq!(start(&mut b, "h2", &g2b, 91), Some(Verdict::Accepted));
    assert_eq!(complete(&mut b, "h2", &g2b, result(1), 92), Some(Verdict::Accepted));
    assert_eq!(state_of(&b, "w2"), ItemState::Succeeded);
    // the old lease of A cannot take effect in B: a late completion under A's fence is stale
    assert_eq!(complete(&mut b, "h2", &g2, result(1), 93), Some(Verdict::Stale));
    assert_eq!(completions_of(&b, "w2"), 1);
    assert_eq!(completions_of(&a, "w2"), 1);
    // h1's old lease of w1 (A's fence) is stale in B too
    assert_eq!(start(&mut b, "h1", &g1, 94), Some(Verdict::Stale));
    check_ledger(&b);
    check_ledger(&a);
    // w2 ran twice (once under each term), and each ledger holds one effect for it: that is the promise (at-least-once execution,
    // exactly-once effect inside a ledger)
    assert_eq!(state_of(&b, "w1"), ItemState::Leased, "w1 is held by h1 under term 2");
}

// ------------------------------------------------------------------------------------------------ poison

#[test]
fn an_item_that_takes_three_hosts_down_is_poisoned_and_offered_to_no_host_until_a_person_retries_it() {
    let mut m = master_with(Config { lease_ttl: 10, ..Config::default() });
    for h in ["h1", "h2", "h3", "h4"] {
        join(&mut m, h, 1, 0);
    }
    let mut p = WorkSpec::simple("p");
    p.retry = RetryPolicy { max_attempts: 10, backoff_ticks: 0, poison_after: 3 };
    m.assign(p, 0).unwrap();
    let mut t = 1;
    for host in ["h1", "h2", "h3"] {
        let g = run(&mut m, host, "p", t);
        assert_eq!(g.work, wid("p"));
        // the host dies: no word from it, so the lease runs out on the master's own timer
        t += 11;
        m.tick(t);
        t += 1;
    }
    assert_eq!(state_of(&m, "p"), ItemState::Poisoned);
    assert_eq!(reason_of(&m, "p"), Reason::HostLost);
    assert_eq!(m.state().items[&wid("p")].lost, 3);
    // no host is given it now, and the one that never ran anything is not offered it either
    assert!(want(&mut m, "h4", 1, t).is_empty());
    assert!(m.eligible(&hid("h4"), t).is_empty());
    check_ledger(&m);
    // a person may send it round again, and then it is leased again with fresh attempts
    m.retry(&wid("p"), t).unwrap();
    assert_eq!(want(&mut m, "h4", 1, t + 1).len(), 1);
    check_ledger(&m);
}

// ------------------------------------------------------------------------------------------------ budgets in a DAG

#[test]
fn the_fleet_cost_cap_stops_new_leases_mid_dag_and_fails_nothing() {
    let mut m = master_with(Config { fleet_cost_cap_cents: 100, ..Config::default() });
    join(&mut m, "h1", 2, 0);
    m.assign(WorkSpec::simple("c1"), 0).unwrap();
    m.assign(WorkSpec::simple("c2").after("c1", EdgeKind::Required), 0).unwrap();
    m.assign(WorkSpec::simple("c3").after("c2", EdgeKind::Required), 0).unwrap();
    let g = run(&mut m, "h1", "c1", 1);
    let f = g.fence;
    send(&mut m, "h1", HostMsg::Progress { work: wid("c1"), fence: f, host_seq: 1, text: "spent".into(), pct: 50, cost_cents: 120, tokens: 0 }, 2);
    assert_eq!(complete(&mut m, "h1", &g, result(1), 3), Some(Verdict::Accepted));
    assert!(m.digest(None).over_budget);
    // the cap stops the next leases: c2 waits (queued, not failed), and nothing is offered
    assert_eq!(state_of(&m, "c2"), ItemState::Queued);
    assert!(want(&mut m, "h1", 2, 4).is_empty());
    assert!(m.eligible(&hid("h1"), 5).is_empty());
    assert_eq!(state_of(&m, "c3"), ItemState::Blocked);
    check_ledger(&m);
}

#[test]
fn an_item_budget_reached_mid_dag_fails_the_item_and_blocks_what_needs_it() {
    let mut m = master();
    join(&mut m, "h1", 1, 0);
    let mut x = WorkSpec::simple("x");
    x.budget.max_cost_cents = 50;
    m.assign(x, 0).unwrap();
    m.assign(WorkSpec::simple("y").after("x", EdgeKind::Required), 0).unwrap();
    m.assign(WorkSpec::simple("z").after("y", EdgeKind::OnFailure), 0).unwrap();
    let g = run(&mut m, "h1", "x", 1);
    let outs = send(&mut m, "h1", HostMsg::Progress { work: wid("x"), fence: g.fence, host_seq: 1, text: "over".into(), pct: 60, cost_cents: 60, tokens: 0 }, 2);
    assert!(outs.iter().any(|(_, msg)| matches!(msg, MasterMsg::Revoke { .. })), "the host is told to stop");
    assert_eq!(state_of(&m, "x"), ItemState::Failed);
    assert_eq!(reason_of(&m, "x"), Reason::Budget);
    assert_eq!(state_of(&m, "y"), ItemState::Blocked);
    assert_eq!(reason_of(&m, "y"), Reason::UpstreamFailed(wid("x")));
    // z waits for y to fail; y is blocked (never failed), so z is still waiting
    assert_eq!(reason_of(&m, "z"), Reason::WaitingDeps);
    check_ledger(&m);
}

// ------------------------------------------------------------------------------------------------ quiet hours

#[test]
fn quiet_hours_hold_back_new_work_while_a_draining_host_finishes_what_it_has() {
    let mut m = master();
    join(&mut m, "h1", 1, 0);
    join(&mut m, "h2", 1, 0);
    m.assign(WorkSpec::simple("w1"), 0).unwrap();
    m.assign(WorkSpec::simple("w2"), 0).unwrap();
    let mut urgent = WorkSpec::simple("w3");
    urgent.ignore_quiet = true;
    m.assign(urgent, 0).unwrap();
    let g1 = run(&mut m, "h1", "w1", 1);
    m.set_quiet(true, 2);
    send(&mut m, "h1", HostMsg::Drain { on: true }, 2);
    assert_eq!(m.host_state(&hid("h1")), Some(HostState::Draining));
    // the host that is not draining gets only the urgent item: the normal one waits for the morning
    let got = want(&mut m, "h2", 1, 3);
    assert_eq!(got.iter().map(|g| g.work.clone()).collect::<Vec<_>>(), vec![wid("w3")]);
    assert_eq!(state_of(&m, "w2"), ItemState::Queued);
    // the draining host keeps its own lease: progress and completion are accepted
    assert!(m.eligible(&hid("h1"), 4).is_empty(), "a draining host is offered nothing");
    send(&mut m, "h1", HostMsg::Progress { work: wid("w1"), fence: g1.fence, host_seq: 1, text: "still going".into(), pct: 80, cost_cents: 0, tokens: 0 }, 4);
    assert_eq!(complete(&mut m, "h1", &g1, result(1), 5), Some(Verdict::Accepted));
    // the morning: quiet is over and the host is back
    m.set_quiet(false, 6);
    send(&mut m, "h1", HostMsg::Drain { on: false }, 6);
    assert_eq!(want(&mut m, "h1", 1, 7).iter().map(|g| g.work.clone()).collect::<Vec<_>>(), vec![wid("w2")]);
    check_ledger(&m);
}

// ------------------------------------------------------------------------------------------------ a host that lies

fn verified(id: &str) -> WorkSpec {
    let mut s = WorkSpec::simple(id);
    s.verify = Verify::Rerun;
    s
}

#[test]
fn a_host_that_reports_a_wrong_digest_is_checked_by_another_host_and_the_item_fails() {
    let mut m = master();
    join(&mut m, "liar", 1, 0);
    join(&mut m, "honest", 1, 0);
    m.assign(verified("v"), 0).unwrap();
    let g = run(&mut m, "liar", "v", 1);
    let lie = ResultRef { digest: digest(9), size: 1, summary: "42 passed".into() };
    assert_eq!(complete(&mut m, "liar", &g, lie, 2), Some(Verdict::Accepted));
    assert_eq!(state_of(&m, "v"), ItemState::Queued, "the first result is not an answer yet");
    // the liar is never offered its own result again; the other host re-runs it under a new fence
    assert!(want(&mut m, "liar", 1, 3).is_empty());
    let g2 = want(&mut m, "honest", 1, 3).into_iter().find(|g| g.work == wid("v")).unwrap();
    assert!(g2.fence > g.fence);
    assert_eq!(start(&mut m, "honest", &g2, 4), Some(Verdict::Accepted));
    assert_eq!(complete(&mut m, "honest", &g2, result(1), 5), Some(Verdict::Accepted));
    assert_eq!(state_of(&m, "v"), ItemState::Failed);
    assert_eq!(reason_of(&m, "v"), Reason::VerifyMismatch);
    check_ledger(&m);
}

#[test]
fn two_honest_hosts_agree_and_the_item_succeeds() {
    let mut m = master();
    join(&mut m, "h1", 1, 0);
    join(&mut m, "h2", 1, 0);
    m.assign(verified("v"), 0).unwrap();
    let g = run(&mut m, "h1", "v", 1);
    assert_eq!(complete(&mut m, "h1", &g, result(1), 2), Some(Verdict::Accepted));
    let g2 = want(&mut m, "h2", 1, 3).into_iter().find(|g| g.work == wid("v")).unwrap();
    assert_eq!(start(&mut m, "h2", &g2, 4), Some(Verdict::Accepted));
    assert_eq!(complete(&mut m, "h2", &g2, result(1), 5), Some(Verdict::Accepted));
    assert_eq!(state_of(&m, "v"), ItemState::Succeeded);
    check_ledger(&m);
}

// ------------------------------------------------------------------------------------------------ cancel on a wide fan-out

#[test]
fn cancelling_the_root_of_a_wide_fan_out_cancels_every_required_descendant_and_no_optional_one() {
    let mut m = master();
    join(&mut m, "h1", 1, 0);
    m.assign(WorkSpec::simple("root"), 0).unwrap();
    for i in 0..200 {
        m.assign(WorkSpec::simple(&format!("c{i}")).after("root", EdgeKind::Required), 0).unwrap();
        m.assign(WorkSpec::simple(&format!("g{i}")).after(&format!("c{i}"), EdgeKind::Required), 0).unwrap();
    }
    for j in 0..50 {
        m.assign(WorkSpec::simple(&format!("o{j}")).after("root", EdgeKind::Optional), 0).unwrap();
    }
    m.cancel(&wid("root"), 1).unwrap();
    for i in 0..200 {
        assert_eq!(state_of(&m, &format!("c{i}")), ItemState::Cancelled);
        assert_eq!(reason_of(&m, &format!("c{i}")), Reason::UpstreamCancelled(wid("root")));
        assert_eq!(state_of(&m, &format!("g{i}")), ItemState::Cancelled);
        assert_eq!(reason_of(&m, &format!("g{i}")), Reason::UpstreamCancelled(wid(&format!("c{i}"))));
    }
    for j in 0..50 {
        assert_eq!(state_of(&m, &format!("o{j}")), ItemState::Queued, "an optional edge does not carry a cancel");
    }
    check_ledger(&m);
}

#[test]
fn cancelling_one_middle_item_takes_only_its_own_subtree() {
    let mut m = master();
    join(&mut m, "h1", 1, 0);
    m.assign(WorkSpec::simple("root"), 0).unwrap();
    for i in 0..40 {
        m.assign(WorkSpec::simple(&format!("c{i}")).after("root", EdgeKind::Required), 0).unwrap();
        m.assign(WorkSpec::simple(&format!("g{i}")).after(&format!("c{i}"), EdgeKind::Required), 0).unwrap();
    }
    m.cancel(&wid("c7"), 1).unwrap();
    assert_eq!(state_of(&m, "g7"), ItemState::Cancelled);
    assert_eq!(state_of(&m, "root"), ItemState::Queued);
    // c8 waits for the root (required), which has not succeeded: it is blocked, not cancelled
    assert_eq!(state_of(&m, "c8"), ItemState::Blocked);
    assert_eq!(reason_of(&m, "c8"), Reason::WaitingDeps);
    check_ledger(&m);
}

// ------------------------------------------------------------------------------------------------ long runs

/// Drain a DAG on a fleet with every host taking `max_grant` items a round, running and finishing each at once. Returns the rounds used.
fn drain(m: &mut Master, hosts: usize, slots: u32, max_rounds: u64) -> u64 {
    for h in 0..hosts {
        join(m, &format!("h{h}"), slots, 0);
    }
    let mut round = 0;
    loop {
        round += 1;
        let mut moved = false;
        for h in 0..hosts {
            let host = format!("h{h}");
            let got = want(m, &host, slots, round);
            for g in got {
                moved = true;
                assert_eq!(start(m, &host, &g, round), Some(Verdict::Accepted));
                assert_eq!(complete(m, &host, &g, result(1), round), Some(Verdict::Accepted));
            }
        }
        if !moved && m.state().items.values().all(|i| i.state.is_final()) {
            return round;
        }
        assert!(round < max_rounds, "not drained after {round} rounds");
        if !moved && round > 3 {
            // nothing leasable and not all final: the rest must be blocked (which the caller checks)
            return round;
        }
    }
}

fn tree(m: &mut Master, n: usize) {
    for i in 0..n {
        let mut s = WorkSpec::simple(&format!("t{i}"));
        s.priority = (i % 7) as u8;
        if i > 0 {
            s = s.after(&format!("t{}", (i - 1) / 4), EdgeKind::Required);
        }
        m.assign(s, 1).unwrap();
    }
}

#[test]
fn a_thousand_item_tree_drains_with_every_invariant_and_in_a_bounded_number_of_rounds() {
    let started = Instant::now();
    let mut m = master_with(Config { max_grant: 16, ..Config::default() });
    tree(&mut m, 1000);
    let rounds = drain(&mut m, 8, 4, 2000);
    assert!(m.state().items.values().all(|i| i.state == ItemState::Succeeded), "every item succeeded");
    // the tree has depth about log4(1000) = 5; with 32 slots a round, the work fits in a few dozen rounds
    assert!(rounds <= 80, "{rounds} rounds for 1000 items");
    check_ledger(&m);
    println!("1000-item tree: {rounds} rounds, {:?}", started.elapsed());
}

#[test]
#[ignore = "about minutes in a debug build: cargo test -p iyakki-work-model --test sim_scenarios -- --ignored"]
fn a_ten_thousand_item_run_keeps_the_invariants_in_bounded_time() {
    let started = Instant::now();
    let mut m = master_with(Config { max_grant: 16, max_queue: 20_000, ..Config::default() });
    tree(&mut m, 10_000);
    let rounds = drain(&mut m, 16, 8, 5000);
    assert!(m.state().items.values().all(|i| i.state == ItemState::Succeeded), "every item succeeded");
    assert!(rounds <= 400, "{rounds} rounds for 10000 items");
    check_ledger(&m);
    println!("10000-item tree: {rounds} rounds, {:?}", started.elapsed());
}
