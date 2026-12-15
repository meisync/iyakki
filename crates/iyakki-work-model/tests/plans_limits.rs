//! Slice 4 (plans from a planner's steps, the plan state and what a blocked item says in words) and slice 6 (limits you can read:
//! quiet hours with a rule for running work, a fleet cap a person can set, the words for every limit, drain before an update).

mod common;
use common::*;
use iyakki_work_model::*;

const R: EdgeKind = EdgeKind::Required;

fn step(title: &str, deps: &[usize]) -> PlanStep {
    PlanStep { title: title.into(), goal: format!("do {title}"), files: vec![], depends_on: deps.to_vec(), optional_on: vec![], on_failure_of: vec![] }
}

// ------------------------------------------------------------------------------------------------ slice 4

#[test]
fn a_planners_steps_become_a_plan_with_edges_and_nothing_runs_until_it_is_accepted() {
    let mut m = master();
    join(&mut m, "a", 4, 0);
    let mut cleanup = step("cleanup", &[]);
    cleanup.on_failure_of = vec![1];
    let mut report = step("report", &[]);
    report.optional_on = vec![1];
    let plan = Plan::from_steps("p1", "split the crate", &[step("build", &[]), step("test", &[0]), cleanup, report]).unwrap();
    assert_eq!(plan.items.len(), 4);
    assert_eq!(plan.items[1].deps, vec![Dep { on: wid("p1-1"), kind: R }]);
    assert_eq!(plan.items[2].deps, vec![Dep { on: wid("p1-2"), kind: EdgeKind::OnFailure }]);
    assert_eq!(plan.items[3].deps, vec![Dep { on: wid("p1-2"), kind: EdgeKind::Optional }]);
    m.plan_propose(plan, 1).unwrap();
    assert!(m.state().items.is_empty());
    assert!(want(&mut m, "a", 4, 2).is_empty(), "a plan that waits for a person offers nothing");
    m.plan_accept(&PlanId::new("p1"), 3).unwrap();
    assert_eq!(state_of(&m, "p1-1"), ItemState::Queued);
    assert_eq!(state_of(&m, "p1-2"), ItemState::Blocked);
}

#[test]
fn a_plan_with_a_cycle_or_a_step_that_waits_for_itself_is_refused_with_a_sentence() {
    let e = Plan::from_steps("p", "t", &[step("a", &[1]), step("b", &[0])]).and_then(|p| master().plan_propose(p, 0)).unwrap_err();
    assert_eq!(e.code, ErrorCode::Cycle);
    assert!(e.words.contains("p-1") && e.words.contains("p-2") && e.words.contains("cycle"), "{}", e.words);
    let e = Plan::from_steps("p", "t", &[step("a", &[0])]).unwrap_err();
    assert_eq!(e.code, ErrorCode::Cycle);
    assert!(e.words.contains("step 1"), "{}", e.words);
    let e = Plan::from_steps("p", "t", &[step("a", &[7])]).unwrap_err();
    assert_eq!(e.code, ErrorCode::UnknownDep);
    assert!(e.words.contains("step 8") || e.words.contains('7'), "{}", e.words);
    assert_eq!(Plan::from_steps("p", "t", &[]).unwrap_err().code, ErrorCode::BadRequest);
}

#[test]
fn a_failed_required_item_says_in_words_what_it_stops_and_the_plan_shows_it() {
    let mut m = master();
    join(&mut m, "a", 1, 0);
    let plan = Plan::from_steps("p", "ship", &[step("build", &[]), step("test", &[0]), step("publish", &[1]), step("docs", &[0])]).unwrap();
    m.plan_propose(plan, 0).unwrap();
    let before = m.plan_status(&PlanId::new("p")).unwrap();
    assert_eq!(before.state, PlanState::Proposed);
    assert!(before.words().contains("waits for a person"), "{}", before.words());
    m.plan_accept(&PlanId::new("p"), 1).unwrap();
    finish(&mut m, "a", "p-1", 2);
    let g = run(&mut m, "a", "p-2", 3);
    fail(&mut m, "a", &g, false, 4);
    let why = m.explain(&wid("p-3")).unwrap();
    assert!(why.contains("p-2") && why.contains("failed") && why.contains("blocked"), "{why}");
    let sib = m.explain(&wid("p-4")).unwrap();
    assert!(!sib.contains("blocked"), "the sibling branch is not stopped: {sib}");
    let ps = m.plan_status(&PlanId::new("p")).unwrap();
    assert_eq!(ps.state, PlanState::Accepted);
    assert_eq!(ps.items.len(), 4);
    let w = ps.words();
    assert!(w.contains("1 failed") && w.contains("1 blocked"), "{w}");
    // the digest carries the plan too
    let d = m.digest(None);
    assert_eq!(d.plans.len(), 1);
    assert_eq!((d.plans[0].items, d.plans[0].state), (4, PlanState::Accepted));
    assert_eq!(m.plan_status(&PlanId::new("nope")).unwrap_err().code, ErrorCode::UnknownPlan);
}

#[test]
fn an_item_whose_edges_are_met_by_work_on_another_host_is_offered_to_whoever_asks() {
    let mut m = master();
    join(&mut m, "a", 1, 0);
    join(&mut m, "b", 1, 0);
    let plan = Plan::from_steps("p", "t", &[step("one", &[]), step("two", &[0])]).unwrap();
    m.plan_propose(plan, 0).unwrap();
    m.plan_accept(&PlanId::new("p"), 0).unwrap();
    assert!(want(&mut m, "b", 1, 1).iter().all(|g| g.work != wid("p-2")), "not ready yet");
    let g = run(&mut m, "b", "p-1", 1);
    assert!(want(&mut m, "a", 1, 2).is_empty(), "p-2 waits while p-1 runs on the other computer");
    assert_eq!(complete(&mut m, "b", &g, result(1), 2), Some(Verdict::Accepted));
    assert_eq!(want(&mut m, "a", 1, 3).iter().map(|g| g.work.0.clone()).collect::<Vec<_>>(), ["p-2"]);
}

// ------------------------------------------------------------------------------------------------ slice 6

#[test]
fn quiet_hours_with_the_pause_rule_pause_running_work_and_hand_it_back_when_they_end() {
    let mut m = master();
    join(&mut m, "a", 3, 0);
    for id in ["w1", "w2"] {
        m.assign(WorkSpec::simple(id), 0).unwrap();
    }
    let g1 = run(&mut m, "a", "w1", 1);
    let g2 = run(&mut m, "a", "w2", 1);
    m.assign(WorkSpec::simple("w3"), 1).unwrap();
    m.pause(&wid("w2"), true, 2).unwrap(); // a person paused this one on their own
    m.set_quiet_with(true, QuietRule::PauseRunning, 3);
    let live = |m: &mut Master, g: &LeaseGrant, now| renew(m, "a", &[g], now).iter().find_map(|(_, x)| if let MasterMsg::RenewAck { live, .. } = x { live.first().map(|l| l.2) } else { None });
    assert_eq!(live(&mut m, &g1, 4), Some(Directive::Pause), "the running item is told to pause");
    assert!(want(&mut m, "a", 3, 4).is_empty(), "and nothing new starts");
    assert!(m.digest(None).quiet);
    m.set_quiet(false, 5);
    assert_eq!(live(&mut m, &g1, 6), Some(Directive::Continue), "quiet hours over: it goes on");
    assert_eq!(live(&mut m, &g2, 6), Some(Directive::Pause), "what a person paused stays paused");
    assert!(m.status(&wid("w2")).unwrap().paused);
}

#[test]
fn quiet_hours_with_the_finish_rule_let_running_work_finish() {
    let mut m = master();
    join(&mut m, "a", 2, 0);
    m.assign(WorkSpec::simple("w1"), 0).unwrap();
    let g = run(&mut m, "a", "w1", 1);
    m.set_quiet_with(true, QuietRule::Finish, 2);
    assert!(!m.status(&wid("w1")).unwrap().paused);
    assert_eq!(complete(&mut m, "a", &g, result(1), 3), Some(Verdict::Accepted));
    // the rule survives a restart from the ledger
    m.set_quiet_with(false, QuietRule::Finish, 4);
    m.set_quiet_with(true, QuietRule::PauseRunning, 5);
    let again = Master::recover(Config::default(), m.ledger().to_vec(), 6).unwrap();
    assert!(again.state().quiet);
    assert!(again.limits_words().iter().any(|l| l.to_lowercase().contains("quiet hours") && l.contains("paused")), "{:?}", again.limits_words());
}

#[test]
fn the_fleet_cap_can_be_set_by_a_person_survives_a_restart_and_stops_new_leases() {
    let mut m = master();
    join(&mut m, "a", 2, 0);
    assert!(m.limits_words().iter().any(|l| l.contains("fleet") && l.contains("no cap")), "{:?}", m.limits_words());
    m.set_fleet_cap(Some(50), 1).unwrap();
    assert_eq!(m.fleet_cap(), Some(50));
    m.assign(WorkSpec::simple("w1"), 1).unwrap();
    let g = run(&mut m, "a", "w1", 2);
    m.assign(WorkSpec::simple("w2"), 2).unwrap();
    send(&mut m, "a", HostMsg::Progress { work: wid("w1"), fence: g.fence, host_seq: 1, text: "x".into(), pct: 5, cost_cents: 60, tokens: 1 }, 3);
    assert!(m.digest(None).over_budget);
    assert!(want(&mut m, "a", 2, 4).is_empty());
    let words = m.limits_words().join(" ");
    assert!(words.contains("50 cents") && words.contains("reached"), "{words}");
    // a restart keeps it; raising it opens the gate; clearing it removes the cap
    let mut again = Master::recover(Config::default(), m.ledger().to_vec(), 5).unwrap();
    assert_eq!(again.fleet_cap(), Some(50));
    again.set_fleet_cap(Some(500), 6).unwrap();
    assert!(!again.digest(None).over_budget);
    again.set_fleet_cap(None, 7).unwrap();
    assert_eq!(again.fleet_cap(), None);
}

#[test]
fn every_limit_is_in_words_the_item_budget_the_cap_quiet_hours_and_the_kill_switch() {
    let mut m = master_with(Config { fleet_cost_cap_cents: 900, ..Config::default() });
    join(&mut m, "a", 2, 0);
    let mut s = WorkSpec::simple("w1");
    s.budget = Budget { max_run_ticks: 60, max_tokens: 5000, max_cost_cents: 40 };
    m.assign(s, 0).unwrap();
    let g = run(&mut m, "a", "w1", 1);
    send(&mut m, "a", HostMsg::Progress { work: wid("w1"), fence: g.fence, host_seq: 1, text: "x".into(), pct: 5, cost_cents: 12, tokens: 1200 }, 11);
    let e = m.explain(&wid("w1")).unwrap();
    assert!(e.contains("12 of 40 cents") && e.contains("1200 of 5000 tokens") && e.contains("of 60"), "{e}");
    let all = m.limits_words().join("\n");
    assert!(all.contains("900 cents") && all.contains("Quiet hours are off") && all.contains("kill switch is off"), "{all}");
    m.set_kill(true, 12);
    assert!(m.limits_words().join("\n").contains("kill switch is ON"));
    assert_eq!(m.digest(None).limits, m.limits_words(), "the digest carries the same words");
}

#[test]
fn a_host_that_drains_for_an_update_is_ready_only_when_it_holds_nothing() {
    let mut a = HostAgent::new(hid("a"), caps(1), HostPolicy::default());
    assert_eq!(a.drain_state(), DrainState { draining: false, holding: 0 });
    assert!(!a.ready_for_update(), "a host that still takes work is not ready");
    a.set_drain(true);
    assert!(a.ready_for_update(), "draining with nothing held");
    assert_eq!(a.drain_state().words(), "draining, holds nothing: an update may start");
    // with work held it says so in words
    let mut m = master();
    m.assign(WorkSpec::simple("w1"), 0).unwrap();
    let mut b = HostAgent::new(hid("b"), caps(1), HostPolicy::default());
    let hello = HostOut { msgs: vec![b.hello()], effects: vec![] };
    let mut to_master = hello.msgs;
    for _ in 0..10 {
        let mut next = vec![];
        for f in to_master.drain(..) {
            for (_, r) in m.handle(f, 1) {
                next.extend(b.on_msg(r, 1).msgs);
            }
        }
        if next.is_empty() {
            next = b.tick(1).msgs;
            if b.drain_state().holding == 1 {
                break;
            }
        }
        to_master = next;
    }
    assert_eq!(b.drain_state().holding, 1);
    b.set_drain(true);
    assert!(!b.ready_for_update());
    assert!(b.drain_state().words().contains("holds 1 item"), "{}", b.drain_state().words());
}
