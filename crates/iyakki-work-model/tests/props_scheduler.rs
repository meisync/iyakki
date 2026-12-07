//! Property tests of the master's scheduler and fences, over random runs (seeded, no new dependency):
//! a host never gets more leases than it has slots nor more than it asked for; a low-priority item is leased within a bound however many
//! urgent items arrive; the order of the eligible list is the rank (priority plus age) and then arrival, every time; fences only rise and
//! every record that carries a fence carries the fence of the lease that is current.

mod common;

use common::*;
use iyakki_work_model::sim::{Checker, Rng};
use iyakki_work_model::*;

#[test]
fn a_host_never_holds_more_leases_than_slots_and_never_gets_more_than_it_asked_for() {
    for seed in 0..120u64 {
        let mut rng = Rng::new(seed);
        let hosts: Vec<(String, u32)> = (0..1 + rng.below(4)).map(|i| (format!("h{i}"), 1 + rng.below(4) as u32)).collect();
        let cfg = Config { max_grant: 1 + rng.below(4) as u32, steal_after: 0, ..Config::default() };
        let mut m = master_with(cfg.clone());
        for (h, slots) in &hosts {
            join(&mut m, h, *slots, 0);
        }
        for i in 0..(5 + rng.below(30)) {
            let mut s = WorkSpec::simple(&format!("w{i}"));
            s.priority = rng.below(256) as u8;
            m.assign(s, 1).unwrap();
        }
        let mut out: Vec<(String, LeaseGrant)> = vec![];
        for t in 2..200u64 {
            match rng.below(4) {
                0 | 1 => {
                    let (h, slots) = hosts[rng.below(hosts.len() as u64) as usize].clone();
                    let free = rng.below(6) as u32;
                    let held_before = m.state().held(&hid(&h));
                    let got = want(&mut m, &h, free, t);
                    // an offer carries the leases the master believes the host holds (re-offers) plus the new ones, at most `free` in all
                    // (or the re-offers, when there are more of those than free slots)
                    assert!(got.len() as u32 <= free.max(held_before), "seed {seed}: {h} asked for {free} and was offered {}", got.len());
                    assert!(got.len() as u32 <= slots + held_before, "seed {seed}");
                    for g in got {
                        out.push((h.clone(), g));
                    }
                }
                2 => {
                    if let Some(pos) = (!out.is_empty()).then(|| rng.below(out.len() as u64) as usize) {
                        let (h, g) = out.remove(pos);
                        if start(&mut m, &h, &g, t) == Some(Verdict::Accepted) {
                            complete(&mut m, &h, &g, result(1), t);
                        }
                    }
                }
                _ => {
                    m.tick(t);
                }
            }
            for (h, slots) in &hosts {
                let held = m.state().held(&hid(h));
                assert!(held <= *slots, "seed {seed}: {h} holds {held} leases with {slots} slots");
            }
        }
    }
}

#[test]
fn a_low_priority_item_is_leased_within_the_bound_however_many_urgent_items_arrive() {
    // the rank of an item is priority + (wait / aging_step). A new urgent item ranks 255. The old item ranks 0 + (wait / step): it passes
    // every newcomer once it has waited 255 steps, and the tie at that moment goes to the earlier arrival. Bound: 255 * step + 2 ticks.
    for seed in 0..60u64 {
        let mut rng = Rng::new(seed ^ 0xFA1);
        let step = 1 + rng.below(10);
        let mut m = master_with(Config { aging_step: step, max_grant: 1, ..Config::default() });
        join(&mut m, "a", 1, 0);
        let t0 = 1 + rng.below(20);
        let mut victim = WorkSpec::simple("victim");
        victim.priority = 0;
        m.assign(victim, t0).unwrap();
        let bound = t0 + 255 * step + 2;
        let mut leased_at = None;
        for t in t0 + 1..=bound + 5 {
            let mut urgent = WorkSpec::simple(&format!("u{t}"));
            urgent.priority = 255;
            m.assign(urgent, t).unwrap();
            let got = want(&mut m, "a", 1, t);
            if let Some(g) = got.iter().find(|g| g.work == wid("victim")) {
                leased_at = Some(t);
                start(&mut m, "a", g, t);
                complete(&mut m, "a", g, result(1), t);
                break;
            }
            for g in got {
                start(&mut m, "a", &g, t);
                complete(&mut m, "a", &g, result(1), t);
            }
        }
        let at = leased_at.unwrap_or_else(|| panic!("seed {seed} (step {step}): the victim was starved past tick {bound}"));
        assert!(at <= bound, "seed {seed}: leased at {at}, bound {bound}");
    }
}

#[test]
fn the_eligible_list_is_ranked_by_priority_plus_age_then_by_arrival_at_every_moment() {
    for seed in 0..80u64 {
        let mut rng = Rng::new(seed ^ 0x5A17);
        let step = rng.below(20); // 0 switches aging off
        let mut m = master_with(Config { aging_step: step, ..Config::default() });
        join(&mut m, "a", 1, 0);
        let mut now = 1;
        for i in 0..(3 + rng.below(40)) {
            now += rng.below(15);
            let mut s = WorkSpec::simple(&format!("w{i}"));
            s.priority = [0u8, 100, 200, 255][rng.below(4) as usize]; // few distinct values, so ties are common
            m.assign(s, now).unwrap();
        }
        for probe in 0..10 {
            let t = now + probe * rng.below(200);
            let list = m.eligible(&hid("a"), t);
            let key = |w: &WorkId| {
                let i = &m.state().items[w];
                let aged = if step == 0 { 0 } else { t.saturating_sub(i.queued_at) / step };
                (std::cmp::Reverse(i.spec.priority as u64 + aged), i.enq)
            };
            for pair in list.windows(2) {
                assert!(key(&pair[0]) < key(&pair[1]), "seed {seed} at {t}: {} before {} breaks the rank", pair[0], pair[1]);
            }
            assert_eq!(m.eligible(&hid("a"), t), list, "seed {seed}: the same question gives the same answer");
        }
    }
}

#[test]
fn fences_only_rise_across_every_transition_and_every_fenced_record_is_about_the_current_lease() {
    for seed in 0..80u64 {
        let mut rng = Rng::new(seed ^ 0xF3CE);
        let hosts = ["a", "b", "c"];
        let mut m = master_with(Config { lease_ttl: 6, silent_after: 500, gone_after: 900, steal_after: 3, ..Config::default() });
        for h in hosts {
            join(&mut m, h, 2, 0);
        }
        let mut old_fences: Vec<Fence> = vec![];
        for i in 0..8 {
            let mut s = WorkSpec::simple(&format!("w{i}"));
            s.retry.max_attempts = 4;
            s.retry.poison_after = 4;
            s.retry.backoff_ticks = 0;
            m.assign(s, 1).unwrap();
        }
        let mut last_next = 0;
        for t in 2..260u64 {
            let host = hosts[rng.below(3) as usize];
            let id = format!("w{}", rng.below(8));
            let w = wid(&id);
            let st = m.status(&w).unwrap();
            // the message uses the lease the item has (or an old one, to be refused)
            let (f, h) = match (st.fence, st.host.clone()) {
                (Some(f), Some(h)) if rng.below(4) > 0 => (f, h.0),
                _ => (old_fences.last().copied().unwrap_or(Fence { term: 1, n: 1 }), host.to_string()),
            };
            let msg = match rng.below(7) {
                0 => HostMsg::WantWork { free_slots: 2, caps: caps(2) },
                1 => HostMsg::Start { work: w.clone(), fence: f },
                2 => HostMsg::Complete { work: w.clone(), fence: f, result: result(1) },
                3 => HostMsg::Fail { work: w.clone(), fence: f, words: "no".into(), retryable: rng.below(2) == 0 },
                4 => HostMsg::Renew { leases: vec![(w.clone(), f)] },
                5 => HostMsg::Decline { work: w.clone(), fence: f, words: "no".into() },
                _ => HostMsg::Progress { work: w.clone(), fence: f, host_seq: t, text: "x".into(), pct: 1, cost_cents: 0, tokens: 0 },
            };
            send(&mut m, &h, msg, t);
            if rng.below(3) == 0 {
                m.tick(t);
            }
            if rng.below(25) == 0 {
                // a new term: the master is taken over from its own ledger; the next leases must outrank every old one
                m = Master::take_over(m.config().clone(), m.ledger().to_vec(), t).unwrap();
                for h in hosts {
                    join(&mut m, h, 2, t);
                }
            }
            // the next fence number never goes back
            assert!(m.state().next_fence >= last_next, "seed {seed}: the fence counter went back");
            last_next = m.state().next_fence;
            if let Some(f) = m.status(&w).unwrap().fence {
                old_fences.push(f);
            }
        }
        // every lease the ledger records rises above the one before it, across terms too
        let mut prev: Option<Fence> = None;
        for r in m.ledger() {
            if let Record::Leased { fence, .. } = r {
                if let Some(p) = prev {
                    assert!(*fence > p, "seed {seed}: a lease with fence {fence:?} after {p:?}");
                }
                prev = Some(*fence);
            }
        }
        // the checker (which refuses stale fences, a second lease, a second effect) reads the whole ledger
        let mut c = Checker::new();
        for r in m.ledger() {
            if let Err(e) = c.observe(r) {
                // a message from a host that held an old lease is refused by the master; the checker only sees what the master wrote
                panic!("seed {seed}: {e}");
            }
        }
        c.agree(m.state()).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
    }
}
