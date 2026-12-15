//! The master's answer to `want_work`: what fits, in which order, how much, and that nobody starves.

mod common;
use common::*;
use iyakki_work_model::sim::Rng;
use iyakki_work_model::*;

fn names(g: &[LeaseGrant]) -> Vec<String> {
    g.iter().map(|g| g.work.0.clone()).collect()
}

#[test]
fn a_hungry_host_gets_only_what_it_can_carry() {
    let mut m = master();
    let gpu = HostCaps { slots: 4, cpus: 16, mem_mb: 64_000, gpu: true, tools: vec!["cargo".into(), "kubectl".into()], images: vec!["rust:1.99".into()], models: vec!["vision".into()], ..Default::default() };
    let small = HostCaps { slots: 4, cpus: 2, mem_mb: 4_000, tools: vec!["cargo".into()], ..Default::default() };
    join_caps(&mut m, "big", gpu, 0);
    join_caps(&mut m, "small", small, 0);
    m.host_trust(&hid("big"), Trust::Trusted, 0).unwrap();
    let mk = |id: &str, f: &dyn Fn(&mut Requirements)| {
        let mut s = WorkSpec::simple(id);
        f(&mut s.requires);
        s
    };
    m.assign(mk("gpu", &|r| r.gpu = true), 0).unwrap();
    m.assign(mk("mem", &|r| r.mem_mb = 32_000), 0).unwrap();
    m.assign(mk("img", &|r| r.images = vec!["rust:1.99".into()]), 0).unwrap();
    m.assign(mk("trusted", &|r| r.trust = Trust::Trusted), 0).unwrap();
    m.assign(mk("vision", &|r| r.models = vec!["vision".into()]), 0).unwrap();
    m.assign(mk("tiny", &|r| r.tools = vec!["cargo".into()]), 0).unwrap();
    m.assign(mk("dev", &|r| r.trust = Trust::DevComputer), 0).unwrap();
    assert_eq!(names(&want(&mut m, "small", 4, 1)), ["tiny"]);
    assert_eq!(names(&want(&mut m, "big", 4, 2)), ["gpu", "mem", "img", "trusted"], "first come, first served among what fits, four slots");
    assert_eq!((state_of(&m, "dev"), reason_of(&m, "dev")), (ItemState::Blocked, Reason::NoHostFits), "nobody is a developer computer here");
    // a host cannot talk its own trust up: trust is the master's record, not the host's words
    assert!(want(&mut m, "small", 4, 3).iter().all(|g| g.work != wid("trusted") && g.work != wid("dev")));
}

#[test]
fn never_more_leases_than_slots_and_never_more_than_asked() {
    let mut m = master();
    join(&mut m, "a", 3, 0);
    for i in 0..10 {
        m.assign(WorkSpec::simple(&format!("w{i}")), 0).unwrap();
    }
    let g = want(&mut m, "a", 1, 1);
    assert_eq!(g.len(), 1, "one free slot, one lease");
    for x in &g {
        start(&mut m, "a", x, 1);
    }
    // the host claims more free slots than it has: the master counts for itself
    let g2 = want(&mut m, "a", 99, 2);
    assert_eq!(g2.len(), 2);
    assert_eq!(m.state().items.values().filter(|i| i.lease.is_some()).count(), 3);
    for x in &g2 {
        start(&mut m, "a", x, 2);
    }
    assert!(want(&mut m, "a", 99, 3).is_empty());
    assert_eq!(m.host_state(&hid("a")), Some(HostState::Busy));
}

#[test]
fn priority_first_then_arrival_and_the_grant_limit_shares_between_hosts() {
    let mut m = master_with(Config { max_grant: 2, ..Config::default() });
    join(&mut m, "a", 8, 0);
    join(&mut m, "b", 8, 0);
    for (id, p) in [("l1", 1u8), ("h1", 9), ("l2", 1), ("h2", 9), ("m1", 5)] {
        let mut s = WorkSpec::simple(id);
        s.priority = p;
        m.assign(s, 0).unwrap();
    }
    assert_eq!(names(&want(&mut m, "a", 8, 1)), ["h1", "h2"], "two per answer although eight slots are free");
    assert_eq!(names(&want(&mut m, "b", 8, 1)), ["m1", "l1"]);
    let third = want(&mut m, "a", 8, 2);
    assert!(names(&third).contains(&"l2".to_string()));
}

#[test]
fn a_low_priority_item_is_not_starved_by_a_stream_of_urgent_ones() {
    let cfg = Config { aging_step: 10, max_grant: 1, ..Config::default() };
    let bound = 255 * cfg.aging_step + 10;
    let mut m = master_with(cfg);
    join(&mut m, "a", 1, 0);
    let mut low = WorkSpec::simple("low");
    low.priority = 0;
    m.assign(low, 0).unwrap();
    let mut done_at = None;
    for now in 1..=bound + 50 {
        // a new urgent item arrives every tick, and the single host finishes one item per tick
        let mut s = WorkSpec::simple(&format!("urgent{now}"));
        s.priority = 255;
        m.assign(s, now).unwrap();
        let g = want(&mut m, "a", 1, now);
        assert_eq!(g.len(), 1);
        start(&mut m, "a", &g[0], now);
        complete(&mut m, "a", &g[0], result(1), now);
        if g[0].work == wid("low") {
            done_at = Some(now);
            break;
        }
    }
    let at = done_at.expect("the low item ran");
    assert!(at <= bound, "it ran at {at}, the bound is {bound}");
    assert!(at > 100, "and urgent work really went first for a while (ran at {at})");
}

#[test]
fn the_grants_are_always_the_best_ranked_of_what_the_host_may_take() {
    for seed in 0..300u64 {
        let mut r = Rng::new(seed);
        // stealing is off here: this test is about the ranked list alone
        let mut m = master_with(Config { max_grant: 1 + r.below(4) as u32, aging_step: 1 + r.below(20), steal_after: 0, ..Config::default() });
        let hosts = 1 + r.below(4);
        for h in 0..hosts {
            let mut c = caps(1 + r.below(4) as u32);
            c.gpu = r.below(2) == 0;
            join_caps(&mut m, &format!("h{h}"), c, 0);
        }
        let mut now = 0;
        for i in 0..(5 + r.below(40)) {
            now += r.below(30);
            let mut s = WorkSpec::simple(&format!("w{i}"));
            s.priority = r.below(256) as u8;
            s.requires.gpu = r.below(4) == 0;
            if r.below(6) == 0 {
                s.pin = Some(hid(&format!("h{}", r.below(hosts))));
            }
            m.assign(s, now).unwrap();
            if r.below(3) == 0 {
                let h = format!("h{}", r.below(hosts));
                now += r.below(5);
                let before = m.eligible(&hid(&h), now);
                let held = m.state().items.values().filter(|i| i.lease.as_ref().map(|l| l.host == hid(&h)).unwrap_or(false)).count() as u32;
                let slots = m.state().hosts[&hid(&h)].caps.slots;
                let free = r.below(5) as u32;
                let reoffered: Vec<WorkId> = m.state().items.values().filter(|i| i.state == ItemState::Leased && i.lease.as_ref().unwrap().host == hid(&h)).map(|i| i.spec.id.clone()).collect();
                let got: Vec<WorkId> = want(&mut m, &h, free, now).into_iter().map(|g| g.work).filter(|w| !reoffered.contains(w)).collect();
                let n = (free.saturating_sub(reoffered.len() as u32).min(slots - held).min(m.config().max_grant)) as usize;
                let expect: Vec<WorkId> = before.into_iter().take(n).collect();
                assert_eq!(got, expect, "seed {seed}: the new leases are the first {n} of the ranked list");
            }
        }
    }
}

#[test]
fn a_pinned_item_goes_only_to_its_host_and_is_pushed_without_being_asked_for() {
    let mut m = master();
    join(&mut m, "a", 1, 0);
    join(&mut m, "b", 1, 0);
    let mut s = WorkSpec::simple("for-b");
    s.pin = Some(hid("b"));
    m.assign(s, 1).unwrap();
    assert!(want(&mut m, "a", 1, 2).is_empty(), "a hungry host does not get another host's item");
    let outs = m.tick(3);
    let pushed: Vec<_> = outs.iter().filter(|(h, x)| h == &hid("b") && matches!(x, MasterMsg::Offer { leases, .. } if leases.len() == 1)).collect();
    assert_eq!(pushed.len(), 1, "the master pushes it: {outs:?}");
    assert_eq!(state_of(&m, "for-b"), ItemState::Leased);
    assert!(m.tick(4).iter().all(|(_, x)| !matches!(x, MasterMsg::Offer { .. })), "pushed once, not every tick");
    // pinned to a host that is gone: blocked with a reason, not waiting for ever
    let mut s = WorkSpec::simple("for-c");
    s.pin = Some(hid("c"));
    m.assign(s, 5).unwrap();
    assert_eq!(state_of(&m, "for-c"), ItemState::Blocked);
    assert_eq!(reason_of(&m, "for-c"), Reason::NoHostFits);
}

#[test]
fn a_lost_offer_is_offered_again_to_the_same_host_under_the_same_fence() {
    let mut m = master();
    join(&mut m, "a", 2, 0);
    m.assign(WorkSpec::simple("w1"), 0).unwrap();
    let first = want(&mut m, "a", 2, 1);
    // the answer never arrived; the host asks again
    let n = m.ledger().len();
    let again = want(&mut m, "a", 2, 2);
    assert_eq!(again, first, "the same lease, the same fence");
    assert_eq!(m.ledger().len(), n, "and nothing new was written");
}

#[test]
fn a_hungry_host_steals_what_another_host_sits_on() {
    let cfg = Config { steal_after: 5, ..Config::default() };
    let mut m = master_with(cfg);
    join(&mut m, "slow", 2, 0);
    m.assign(WorkSpec::simple("w1"), 0).unwrap();
    m.assign(WorkSpec::simple("w2"), 0).unwrap();
    let held = want(&mut m, "slow", 2, 1);
    assert_eq!(held.len(), 2);
    start(&mut m, "slow", &held[0], 1);
    join(&mut m, "hungry", 2, 2);
    assert!(want(&mut m, "hungry", 2, 3).is_empty(), "not yet: the slow host has had no time");
    renew(&mut m, "slow", &[&held[0], &held[1]], 6);
    let got = want(&mut m, "hungry", 2, 8);
    assert_eq!(names(&got), ["w2"], "the item that was leased and never started moves; the running one stays");
    assert!(got[0].fence > held[1].fence);
    assert_eq!(start(&mut m, "slow", &held[1], 9), Some(Verdict::Stale), "the slow host learns it lost the item");
    assert_eq!(state_of(&m, "w1"), ItemState::Running);
    assert_eq!(m.state().items[&wid("w2")].lost, 0, "being stolen from is no black mark on the item");
}

#[test]
fn a_full_queue_and_a_greedy_host_are_told_to_slow_down() {
    let cfg = Config { max_queue: 3, want_min_interval: 10, ..Config::default() };
    let mut m = master_with(cfg);
    join(&mut m, "a", 1, 0);
    for i in 0..3 {
        m.assign(WorkSpec::simple(&format!("w{i}")), 0).unwrap();
    }
    assert_eq!(m.assign(WorkSpec::simple("w3"), 0).unwrap_err().code, ErrorCode::QueueFull);
    // an idempotent repeat of an item that is already in is still answered, full or not
    assert!(m.assign(WorkSpec::simple("w0"), 0).is_ok());
    let outs = send(&mut m, "a", HostMsg::WantWork { free_slots: 1, caps: caps(1) }, 1);
    assert!(matches!(&outs[0].1, MasterMsg::Offer { leases, retry_after: 0, .. } if leases.len() == 1));
    let outs = send(&mut m, "a", HostMsg::WantWork { free_slots: 1, caps: caps(1) }, 2);
    assert!(matches!(&outs[0].1, MasterMsg::Offer { leases, retry_after, .. } if leases.len() == 1 && *retry_after == 9), "asked too soon: only the lease it already has, and when to ask again: {outs:?}");
    // finished items make room again
    finish_first(&mut m);
    assert!(m.assign(WorkSpec::simple("w3"), 20).is_ok());
}

fn finish_first(m: &mut Master) {
    let (id, fence) = m.state().items.values().find(|i| i.state == ItemState::Leased).map(|i| (i.spec.id.clone(), i.lease.as_ref().unwrap().fence)).unwrap();
    let g = LeaseGrant { work: id.clone(), fence, ttl: 0, spec: WorkSpec::simple(&id.0) };
    start(m, "a", &g, 15);
    complete(m, "a", &g, result(1), 16);
}

// ---------------------------------------------------------------------------------------------- fairness between hungry hosts (F-FLEET-26)

#[test]
fn a_host_that_waited_longer_is_served_before_one_that_only_just_asked() {
    let mut m = master();
    join(&mut m, "old", 1, 0);
    join(&mut m, "new", 1, 0);
    assert!(want(&mut m, "old", 1, 1).is_empty(), "nothing to do: old is hungry since 1");
    assert!(want(&mut m, "new", 1, 2).is_empty(), "new is hungry since 2");
    let mut top = WorkSpec::simple("top");
    top.priority = 200;
    m.assign(top, 3).unwrap();
    m.assign(WorkSpec::simple("low"), 3).unwrap();
    // the newer one asks first and does not get the best item: the host that waited longer has a claim on it
    assert_eq!(names(&want(&mut m, "new", 1, 4)), ["low"], "new takes what old has no claim on");
    assert_eq!(names(&want(&mut m, "old", 1, 5)), ["top"], "old, who waited longer, gets the best item");
}

#[test]
fn a_waiting_host_that_stops_asking_holds_nothing_back_for_ever() {
    let mut m = master_with(Config { steal_after: 10, ..Config::default() });
    join(&mut m, "ghost", 1, 0);
    join(&mut m, "live", 1, 0);
    assert!(want(&mut m, "ghost", 1, 1).is_empty());
    assert!(want(&mut m, "live", 1, 2).is_empty());
    m.assign(WorkSpec::simple("w"), 3).unwrap();
    assert!(want(&mut m, "live", 1, 4).is_empty(), "the ghost asked recently and waited longer: the item is kept for it");
    assert_eq!(names(&want(&mut m, "live", 1, 20)), ["w"], "the ghost has not asked for a long time: its claim is gone");
}

#[test]
fn a_host_that_is_full_or_served_has_no_claim_and_no_host_is_kept_waiting_in_a_rotation() {
    let mut m = master_with(Config { max_grant: 1, ..Config::default() });
    for h in ["a", "b", "c"] {
        join(&mut m, h, 1, 0);
    }
    let mut served: Vec<String> = vec![];
    let mut now = 1;
    // a stream of single items; the hosts ask in the same order every round, the first one finishing at once
    for round in 0..6 {
        for h in ["a", "b", "c"] {
            m.assign(WorkSpec::simple(&format!("i{round}{h}")), now).unwrap();
            now += 1;
            for g in want(&mut m, h, 1, now) {
                served.push(format!("{h}"));
                finish(&mut m, h, &g.work.0, now);
            }
            now += 1;
        }
    }
    for h in ["a", "b", "c"] {
        assert!(served.iter().filter(|s| *s == h).count() >= 3, "{h} was starved: {served:?}");
    }
}
