//! The deterministic simulation: seeded runs of a master and its hosts over a network that loses, repeats and reorders messages, with hosts
//! that crash and restart, a master that restarts from its ledger, and partitions that heal. Every invariant is checked after every step.
//!
//! `IYAKKI_WORK_SIM_SEEDS=N` runs N seeds instead of the default; `IYAKKI_WORK_SIM_FROM=K` starts at seed K.

use iyakki_work_model::sim::*;
use iyakki_work_model::*;

fn env(name: &str, default: u64) -> u64 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

#[test]
fn two_thousand_seeded_runs_keep_every_invariant() {
    let from = env("IYAKKI_WORK_SIM_FROM", 0);
    let n = env("IYAKKI_WORK_SIM_SEEDS", 2000);
    let mut total = Report::default();
    for seed in from..from + n {
        let r = run(seed).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        total.add(&r);
    }
    println!("simulation: {n} seeds from {from}: {total:?}");
    if n >= 500 {
        // the faults really happened, and the work really got done: a run that tests nothing must not pass
        assert!(total.lost > 1000 && total.duplicated > 1000 && total.reordered > 1000, "{total:?}");
        assert!(total.host_crashes > 200 && total.master_restarts > 200 && total.partitions > 200 && total.torn_writes > 50, "{total:?}");
        assert!(total.stale_refused > 200, "stale fences were really presented and refused: {total:?}");
        assert!(total.duplicates_absorbed > 200, "{total:?}");
        for state in ["succeeded", "failed", "cancelled", "expired", "poisoned", "blocked"] {
            assert!(total.ended.get(state).copied().unwrap_or(0) > 20, "{state} was reached often: {total:?}");
        }
        assert!(total.ended["succeeded"] > total.items / 3, "most runs do real work: {total:?}");
        assert!(total.stolen > 20 && total.verified > 20 && total.approvals > 100, "{total:?}");
    }
}

#[test]
#[ignore = "a long sweep (about ten minutes): cargo test -p iyakki-work-model --test sim -- --ignored"]
fn twenty_thousand_more_seeds_keep_every_invariant() {
    let mut total = Report::default();
    for seed in 2000..22_000u64 {
        let r = run(seed).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        total.add(&r);
    }
    println!("simulation: seeds 2000 to 21999: {total:?}");
}

#[test]
fn the_same_seed_gives_the_same_run_bit_for_bit() {
    for seed in [1u64, 7, 99, 12345] {
        let a = run_keep(SimConfig::for_seed(seed)).unwrap();
        let b = run_keep(SimConfig::for_seed(seed)).unwrap();
        assert_eq!(a.0, b.0);
        assert_eq!(ledger::encode(&a.1), ledger::encode(&b.1), "seed {seed}");
    }
    let a = run_keep(SimConfig::for_seed(1)).unwrap();
    let b = run_keep(SimConfig::for_seed(2)).unwrap();
    assert_ne!(ledger::encode(&a.1), ledger::encode(&b.1), "another seed is another run");
}

#[test]
fn large_fleets_and_long_runs_hold_too() {
    let n = env("IYAKKI_WORK_SIM_BIG", 20);
    for seed in 0..n {
        let cfg = SimConfig { hosts: 8, items: 150, steps: 3000, ..SimConfig::for_seed(1_000_000 + seed) };
        let r = run_with(cfg).unwrap_or_else(|e| panic!("big seed {seed}: {e}"));
        assert_eq!(r.items, r.ended.values().sum::<u64>(), "every item is accounted for");
    }
}

#[test]
fn a_quiet_network_finishes_everything_that_can_finish() {
    for seed in 0..100 {
        let cfg = SimConfig { loss_pct: 0, dup_pct: 0, reorder_pct: 0, crash_permille: 0, master_restart_permille: 0, partition_permille: 0, person_permille: 0, ..SimConfig::for_seed(seed) };
        let r = run_with(cfg).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        assert_eq!(r.ended.get("poisoned").copied().unwrap_or(0), 0, "seed {seed}: nothing is poisoned when no host is lost: {r:?}");
        assert_eq!(r.host_crashes + r.master_restarts + r.partitions + r.lost + r.duplicated, 0);
        assert_eq!(r.items, r.ended.values().sum::<u64>());
    }
}

// ---------------------------------------------------------------- the checker itself must catch what it is there to catch

fn rec_base() -> Vec<Record> {
    let f = |n| Fence { term: 1, n };
    vec![
        Record::MasterStarted { term: 1, limits: Limits::default(), at: 0 },
        Record::HostSeen { host: HostId::new("a"), caps: HostCaps { slots: 1, ..Default::default() }, at: 0 },
        Record::HostSeen { host: HostId::new("b"), caps: HostCaps { slots: 1, ..Default::default() }, at: 0 },
        Record::Enqueued { spec: Box::new(WorkSpec::simple("w1")), at: 0 },
        Record::Enqueued { spec: Box::new(WorkSpec::simple("w2").after("w1", EdgeKind::Required)), at: 0 },
        Record::Leased { work: WorkId::new("w1"), host: HostId::new("a"), fence: f(1), layers: vec![], at: 1 },
        Record::RunStarted { work: WorkId::new("w1"), fence: f(1), at: 1 },
    ]
}

fn check(recs: &[Record]) -> Result<(), String> {
    let mut c = Checker::new();
    for r in recs {
        c.observe(r)?;
    }
    Ok(())
}

fn res() -> ResultRef {
    ResultRef { digest: Digest(format!("sha256:{}", "ab".repeat(32))), size: 0, summary: String::new() }
}

#[test]
fn the_checker_accepts_a_correct_history() {
    let f = |n| Fence { term: 1, n };
    let mut r = rec_base();
    r.push(Record::Completed { work: WorkId::new("w1"), fence: f(1), result: res(), at: 2 });
    r.push(Record::Leased { work: WorkId::new("w2"), host: HostId::new("b"), fence: f(2), layers: vec![], at: 3 });
    check(&r).unwrap();
}

#[test]
fn the_checker_catches_a_completion_under_a_stale_fence() {
    let f = |n| Fence { term: 1, n };
    let mut r = rec_base();
    r.push(Record::LeaseEnded { work: WorkId::new("w1"), fence: f(1), why: EndWhy::Expired, at: 40 });
    r.push(Record::Leased { work: WorkId::new("w1"), host: HostId::new("b"), fence: f(2), layers: vec![], at: 41 });
    r.push(Record::RunStarted { work: WorkId::new("w1"), fence: f(2), at: 41 });
    r.push(Record::Completed { work: WorkId::new("w1"), fence: f(1), result: res(), at: 42 });
    let e = check(&r).unwrap_err();
    assert!(e.contains("stale"), "{e}");
}

#[test]
fn the_checker_catches_a_second_effect_a_second_lease_a_fence_that_does_not_rise_and_a_broken_order() {
    let f = |n| Fence { term: 1, n };
    let w1 = || WorkId::new("w1");
    // completed twice
    let mut r = rec_base();
    r.push(Record::Completed { work: w1(), fence: f(1), result: res(), at: 2 });
    r.push(Record::Completed { work: w1(), fence: f(1), result: res(), at: 3 });
    assert!(check(&r).unwrap_err().contains("twice"));
    // leased while leased
    let mut r = rec_base();
    r.push(Record::Leased { work: w1(), host: HostId::new("b"), fence: f(2), layers: vec![], at: 2 });
    assert!(check(&r).unwrap_err().contains("already"));
    // a fence that is not larger than the last one
    let mut r = rec_base();
    r.push(Record::LeaseEnded { work: w1(), fence: f(1), why: EndWhy::Expired, at: 40 });
    r.push(Record::Leased { work: w1(), host: HostId::new("b"), fence: f(1), layers: vec![], at: 41 });
    assert!(check(&r).unwrap_err().contains("fence"));
    // the dependent leased before its upstream succeeded
    let mut r = rec_base();
    r.push(Record::Leased { work: WorkId::new("w2"), host: HostId::new("b"), fence: f(2), layers: vec![], at: 2 });
    assert!(check(&r).unwrap_err().contains("before"));
    // more leases than the host has slots
    let mut r = rec_base();
    r.insert(4, Record::Enqueued { spec: Box::new(WorkSpec::simple("w0")), at: 0 });
    r.push(Record::Leased { work: WorkId::new("w0"), host: HostId::new("a"), fence: f(2), layers: vec![], at: 2 });
    assert!(check(&r).unwrap_err().contains("slots"));
    // a final item that moves again
    let mut r = rec_base();
    r.push(Record::Cancelled { work: w1(), at: 2 });
    r.push(Record::Leased { work: w1(), host: HostId::new("b"), fence: f(2), layers: vec![], at: 3 });
    assert!(check(&r).unwrap_err().contains("final"));
    // an approval answered by a host that does not hold the lease
    let mut r = rec_base();
    r.push(Record::NeedsApproval { work: w1(), fence: f(1), card: Card { id: "c".into(), summary: "s".into() }, at: 2 });
    r.push(Record::ApprovalAnswered { work: w1(), fence: f(9), card: "c".into(), approved: true, at: 3 });
    assert!(check(&r).unwrap_err().contains("stale"));
}
