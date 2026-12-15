//! The DAG: validation, order, fan-out and fan-in, optional and conditional edges, partial failure, cancellation, and plans.

mod common;
use common::*;
use iyakki_work_model::sim::Rng;
use iyakki_work_model::*;

fn spec(id: &str, deps: &[(&str, EdgeKind)]) -> WorkSpec {
    let mut s = WorkSpec::simple(id);
    for (d, k) in deps {
        s = s.after(d, *k);
    }
    s
}

const R: EdgeKind = EdgeKind::Required;

#[test]
fn a_cycle_is_refused_with_its_path_and_nothing_is_taken() {
    let none = |_: &WorkId| false;
    let e = dag::validate(&[spec("a", &[("c", R)]), spec("b", &[("a", R)]), spec("c", &[("b", R)])], &none).unwrap_err();
    assert_eq!(e.code, ErrorCode::Cycle);
    assert!(e.words.contains("a") && e.words.contains("b") && e.words.contains("c"), "{}", e.words);
    assert_eq!(spec("a", &[("a", R)]).check().unwrap_err().code, ErrorCode::Cycle);
    assert_eq!(dag::validate(&[spec("a", &[("ghost", R)])], &none).unwrap_err().code, ErrorCode::UnknownDep);
    assert_eq!(dag::validate(&[spec("a", &[]), spec("a", &[])], &none).unwrap_err().code, ErrorCode::BadRequest);
    // an edge to an item the master already has is fine
    let has_x = |w: &WorkId| w.0 == "x";
    assert_eq!(dag::validate(&[spec("a", &[("x", R)])], &has_x).unwrap(), vec![wid("a")]);
    // through the master: a plan with a cycle is refused whole
    let mut m = master();
    let plan = Plan { id: PlanId::new("p1"), title: "t".into(), items: vec![spec("ok", &[]), spec("a", &[("b", R)]), spec("b", &[("a", R)])] };
    assert_eq!(m.plan_propose(plan, 0).unwrap_err().code, ErrorCode::Cycle);
    assert!(m.state().plans.is_empty() && m.state().items.is_empty());
    // an item that waits for something the master has never heard of
    assert_eq!(m.assign(spec("w", &[("ghost", R)]), 0).unwrap_err().code, ErrorCode::UnknownDep);
}

#[test]
fn the_order_respects_every_edge_and_puts_higher_priority_first_among_the_ready() {
    let mut low = spec("low", &[]);
    low.priority = 1;
    let mut high = spec("high", &[]);
    high.priority = 9;
    let items = [spec("end", &[("low", R), ("high", R)]), low, high];
    let order = dag::validate(&items, &|_| false).unwrap();
    assert_eq!(order, vec![wid("high"), wid("low"), wid("end")]);
}

#[test]
fn random_dags_are_ordered_correctly_and_random_cycles_are_always_caught() {
    for seed in 0..500u64 {
        let mut r = Rng::new(seed);
        let n = 2 + r.below(30) as usize;
        // edges only to earlier items: a DAG by construction; then shuffle the list so the input order tells nothing
        let mut items: Vec<WorkSpec> = (0..n)
            .map(|i| {
                let mut s = WorkSpec::simple(&format!("n{i}"));
                s.priority = r.below(4) as u8;
                for j in 0..i {
                    if r.below(100) < 25 {
                        s = s.after(&format!("n{j}"), [EdgeKind::Required, EdgeKind::Optional, EdgeKind::OnFailure][r.below(3) as usize]);
                    }
                }
                s
            })
            .collect();
        for i in (1..items.len()).rev() {
            items.swap(i, r.below(i as u64 + 1) as usize);
        }
        let order = dag::validate(&items, &|_| false).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        assert_eq!(order.len(), n, "seed {seed}");
        let pos = |w: &WorkId| order.iter().position(|o| o == w).unwrap();
        for s in &items {
            for d in &s.deps {
                assert!(pos(&d.on) < pos(&s.id), "seed {seed}: {} before {}", d.on, s.id);
            }
        }
        // close a cycle between the first and the last item of the order
        let first = order[0].clone();
        let last = order[n - 1].clone();
        let mut cyc = items.clone();
        cyc.iter_mut().find(|s| s.id == last).unwrap().deps.push(Dep { on: first.clone(), kind: EdgeKind::Required });
        cyc.iter_mut().find(|s| s.id == first).unwrap().deps.push(Dep { on: last.clone(), kind: EdgeKind::Optional });
        assert_eq!(dag::validate(&cyc, &|_| false).unwrap_err().code, ErrorCode::Cycle, "seed {seed}");
    }
}

#[test]
fn fan_out_and_fan_in_run_in_order() {
    let mut m = master();
    join(&mut m, "a", 4, 0);
    for s in [spec("root", &[]), spec("b1", &[("root", R)]), spec("b2", &[("root", R)]), spec("b3", &[("root", R)]), spec("join", &[("b1", R), ("b2", R), ("b3", R)])] {
        m.assign(s, 0).unwrap();
    }
    assert_eq!(want(&mut m, "a", 4, 1).iter().map(|g| g.work.0.clone()).collect::<Vec<_>>(), ["root"], "only the root is ready");
    assert_eq!(reason_of(&m, "join"), Reason::WaitingDeps);
    let root = LeaseGrant { work: wid("root"), fence: m.state().items[&wid("root")].lease.clone().unwrap().fence, ttl: 0, spec: WorkSpec::simple("root") };
    start(&mut m, "a", &root, 1);
    complete(&mut m, "a", &root, result(1), 2);
    let fan = want(&mut m, "a", 4, 3);
    assert_eq!(fan.len(), 3, "the three branches are ready together");
    for (i, g) in fan.iter().enumerate() {
        start(&mut m, "a", g, 3);
        assert_eq!(state_of(&m, "join"), ItemState::Blocked, "the join waits for all of them ({i} done)");
        complete(&mut m, "a", g, result(1), 4);
    }
    assert_eq!(state_of(&m, "join"), ItemState::Queued);
    finish(&mut m, "a", "join", 5);
}

#[test]
fn a_failed_branch_blocks_what_needs_it_and_leaves_the_rest_running() {
    let mut m = master();
    join(&mut m, "a", 1, 0);
    for s in [
        spec("build", &[]),
        spec("test", &[("build", R)]),
        spec("report", &[("test", EdgeKind::Optional)]),
        spec("cleanup", &[("test", EdgeKind::OnFailure)]),
        spec("publish", &[("test", R)]),
        spec("announce", &[("publish", R)]),
        spec("docs", &[("build", R)]),
    ] {
        m.assign(s, 0).unwrap();
    }
    finish(&mut m, "a", "build", 1);
    let g = run(&mut m, "a", "test", 2);
    fail(&mut m, "a", &g, false, 3);
    assert_eq!((state_of(&m, "publish"), reason_of(&m, "publish")), (ItemState::Blocked, Reason::UpstreamFailed(wid("test"))));
    assert_eq!((state_of(&m, "announce"), reason_of(&m, "announce")), (ItemState::Blocked, Reason::WaitingDeps), "blocked behind a blocked item, not failed");
    assert_eq!(state_of(&m, "report"), ItemState::Queued, "an optional edge only waits for the end");
    assert_eq!(state_of(&m, "cleanup"), ItemState::Queued, "the on-failure branch runs because the test failed");
    assert_eq!(state_of(&m, "docs"), ItemState::Queued, "a sibling branch is not touched");
    // the other way round: the test passes, so the clean-up is not needed
    let mut m = master();
    join(&mut m, "a", 4, 0);
    for s in [spec("test", &[]), spec("cleanup", &[("test", EdgeKind::OnFailure)]), spec("after", &[("cleanup", R)]), spec("tidy", &[("cleanup", EdgeKind::Optional)])] {
        m.assign(s, 0).unwrap();
    }
    finish(&mut m, "a", "test", 1);
    assert_eq!((state_of(&m, "cleanup"), reason_of(&m, "cleanup")), (ItemState::Cancelled, Reason::NotNeeded));
    assert_eq!((state_of(&m, "after"), reason_of(&m, "after")), (ItemState::Cancelled, Reason::UpstreamCancelled(wid("cleanup"))));
    assert_eq!(state_of(&m, "tidy"), ItemState::Queued);
}

#[test]
fn cancellation_runs_down_required_edges_and_stops_at_optional_ones() {
    let mut m = master();
    join(&mut m, "a", 1, 0);
    for s in [spec("a1", &[]), spec("a2", &[("a1", R)]), spec("a3", &[("a2", R)]), spec("opt", &[("a1", EdgeKind::Optional)]), spec("fb", &[("a1", EdgeKind::OnFailure)]), spec("other", &[])] {
        m.assign(s, 0).unwrap();
    }
    let g = run(&mut m, "a", "a1", 1);
    let outs = m.cancel(&wid("a1"), 2).unwrap();
    assert_eq!(outs.len(), 1, "one revoke, for the one lease");
    assert_eq!(state_of(&m, "a2"), ItemState::Cancelled);
    assert_eq!(reason_of(&m, "a3"), Reason::UpstreamCancelled(wid("a2")));
    assert_eq!(state_of(&m, "opt"), ItemState::Queued);
    assert_eq!((state_of(&m, "fb"), reason_of(&m, "fb")), (ItemState::Cancelled, Reason::NotNeeded), "a cancel is not a failure");
    assert_eq!(state_of(&m, "other"), ItemState::Queued);
    assert_eq!(complete(&mut m, "a", &g, result(1), 3), Some(Verdict::Stale));
}

#[test]
fn a_plan_is_only_a_proposal_until_it_is_accepted_and_then_it_arrives_whole() {
    let mut m = master();
    join(&mut m, "a", 4, 0);
    let plan = Plan { id: PlanId::new("p1"), title: "split the crate".into(), items: vec![spec("s2", &[("s1", R)]), spec("s1", &[]), spec("s3", &[("s1", R), ("s2", EdgeKind::Optional)])] };
    assert_eq!(m.plan_propose(plan.clone(), 1).unwrap(), vec![wid("s1"), wid("s2"), wid("s3")]);
    assert!(m.state().items.is_empty(), "a proposal makes no item");
    assert!(want(&mut m, "a", 4, 2).is_empty(), "and nothing runs");
    // proposing the same plan again is the same proposal; another plan under the same id is a conflict
    m.plan_propose(plan.clone(), 2).unwrap();
    let mut other = plan.clone();
    other.items.pop();
    assert_eq!(m.plan_propose(other, 2).unwrap_err().code, ErrorCode::IdemConflict);
    assert_eq!(m.plan_accept(&PlanId::new("nope"), 3).unwrap_err().code, ErrorCode::UnknownPlan);
    assert_eq!(m.plan_accept(&PlanId::new("p1"), 3).unwrap().len(), 3);
    assert_eq!(m.state().items.len(), 3);
    assert_eq!(state_of(&m, "s1"), ItemState::Queued);
    assert_eq!(state_of(&m, "s2"), ItemState::Blocked);
    // accepting twice makes nothing new; a rejected plan cannot be accepted later
    let n = m.ledger().len();
    m.plan_accept(&PlanId::new("p1"), 4).unwrap();
    assert_eq!(m.ledger().len(), n);
    let p2 = Plan { id: PlanId::new("p2"), title: "t".into(), items: vec![spec("z1", &[])] };
    m.plan_propose(p2, 5).unwrap();
    m.plan_reject(&PlanId::new("p2"), 5).unwrap();
    assert_eq!(m.plan_accept(&PlanId::new("p2"), 6).unwrap_err().code, ErrorCode::WrongState);
    assert!(!m.state().items.contains_key(&wid("z1")));
    // a plan whose item clashes with an existing item of other content is refused at the proposal
    let mut clash = spec("s1", &[]);
    clash.goal = "different".into();
    let p3 = Plan { id: PlanId::new("p3"), title: "t".into(), items: vec![clash] };
    assert_eq!(m.plan_propose(p3, 7).unwrap_err().code, ErrorCode::IdemConflict);
}
