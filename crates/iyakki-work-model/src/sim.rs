//! The deterministic simulation: one master, a few hosts, a network that loses, repeats and delays messages, hosts that crash and come
//! back, a master that restarts from its ledger (sometimes with a torn last line), partitions that heal, and a person who cancels, pauses,
//! flips quiet hours and the kill switch. Everything random comes from one seed, so a failing seed is a test case for ever.
//!
//! After every step the [`Checker`] reads the new ledger records and the state and fails the run at the first broken invariant:
//!
//! 1. an item is completed at most once (exactly-once effect), and never under a fence that is not its current lease's;
//! 2. no message about a lease is accepted with a stale fence; fences only rise;
//! 3. an item has at most one lease; a host never holds more leases than it has slots;
//! 4. an item is leased only when its DAG edges allow it; a final item never moves again (unless a person retries it);
//! 5. the state the master holds is exactly the state its ledger replays to, at every step and through the text form;
//! 6. new leases are the best-ranked items the asking host may take (so the fairness rule of the scheduler is what really runs);
//! 7. when the faults stop, every item ends: final, or blocked with a reason. Nothing is left queued, leased, running or waiting for ever.
//!
//! The checker follows leases, fences and completions by itself; for "did this upstream end, and how" it uses a second copy of the state
//! that it builds from the records alone.

use std::collections::{BTreeMap, BTreeSet};

use crate::command::{Command, HostPolicy, Suggestion};
use crate::host::{Effect, HostAgent, HostOut};
use crate::ids::*;
use crate::ledger;
use crate::master::{Config, Master};
use crate::msg::*;
use crate::spec::*;
use crate::state::*;

/// A small seeded generator (splitmix64). Not for secrets.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(0x1234_5678_9ABC_DEF1))
    }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// A number below `n` (0 when `n` is 0).
    pub fn below(&mut self, n: u64) -> u64 {
        if n == 0 {
            0
        } else {
            self.next() % n
        }
    }
    fn chance(&mut self, n: u32, of: u32) -> bool {
        self.below(of as u64) < n as u64
    }
}

/// What one run looks like. `*_pct` are chances per message in percent; `*_permille` are chances per step in thousandths.
#[derive(Clone, Debug)]
pub struct SimConfig {
    pub seed: u64,
    pub hosts: usize,
    pub items: usize,
    /// Steps with faults. After them the faults stop and the run goes on until everything has ended.
    pub steps: u32,
    pub loss_pct: u32,
    pub dup_pct: u32,
    pub reorder_pct: u32,
    pub crash_permille: u32,
    pub master_restart_permille: u32,
    pub partition_permille: u32,
    pub person_permille: u32,
}

impl SimConfig {
    /// The run a seed stands for: sizes and fault rates are drawn from the seed too.
    pub fn for_seed(seed: u64) -> SimConfig {
        let mut r = Rng::new(seed ^ 0xC0FF_EE00);
        SimConfig {
            seed,
            hosts: 1 + r.below(5) as usize,
            items: 4 + r.below(26) as usize,
            steps: 250 + r.below(350) as u32,
            loss_pct: r.below(20) as u32,
            dup_pct: r.below(15) as u32,
            reorder_pct: r.below(30) as u32,
            crash_permille: r.below(12) as u32,
            master_restart_permille: r.below(10) as u32,
            partition_permille: r.below(10) as u32,
            person_permille: r.below(40) as u32,
        }
    }
}

/// What happened in a run (or, added up, in many).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub runs: u64,
    pub steps: u64,
    pub items: u64,
    /// Ledger records the checker read.
    pub records: u64,
    pub delivered: u64,
    pub lost: u64,
    pub duplicated: u64,
    pub reordered: u64,
    pub host_crashes: u64,
    pub master_restarts: u64,
    pub partitions: u64,
    /// Master restarts that found a torn last line, or lost the record of the message they were handling.
    pub torn_writes: u64,
    /// Lease messages the master refused because their fence was not the lease's.
    pub stale_refused: u64,
    /// Repeated messages the master recognised and answered without doing anything twice.
    pub duplicates_absorbed: u64,
    pub stolen: u64,
    /// Items that needed two hosts to agree and got it.
    pub verified: u64,
    pub approvals: u64,
    /// Where the items ended, by state word.
    pub ended: BTreeMap<String, u64>,
}

impl Report {
    pub fn add(&mut self, o: &Report) {
        self.runs += o.runs;
        self.steps += o.steps;
        self.items += o.items;
        self.records += o.records;
        self.delivered += o.delivered;
        self.lost += o.lost;
        self.duplicated += o.duplicated;
        self.reordered += o.reordered;
        self.host_crashes += o.host_crashes;
        self.master_restarts += o.master_restarts;
        self.partitions += o.partitions;
        self.torn_writes += o.torn_writes;
        self.stale_refused += o.stale_refused;
        self.duplicates_absorbed += o.duplicates_absorbed;
        self.stolen += o.stolen;
        self.verified += o.verified;
        self.approvals += o.approvals;
        for (k, v) in &o.ended {
            *self.ended.entry(k.clone()).or_default() += v;
        }
    }
}

pub fn run(seed: u64) -> Result<Report, String> {
    run_with(SimConfig::for_seed(seed))
}

pub fn run_with(cfg: SimConfig) -> Result<Report, String> {
    run_keep(cfg).map(|x| x.0)
}

// ------------------------------------------------------------------------------------------------ the checker

#[derive(Clone, Debug, Default)]
struct Shadow {
    lease: Option<(HostId, Fence)>,
    running: bool,
    completed: bool,
    claimed: bool,
}

/// Reads ledger records one by one and says when one of them breaks a promise. It keeps its own books on leases, fences and completions,
/// and a state of its own built from the records (never the master's).
pub struct Checker {
    items: BTreeMap<WorkId, Shadow>,
    slots: BTreeMap<HostId, u32>,
    top_fence: Option<Fence>,
    mirror: State,
}

impl Default for Checker {
    fn default() -> Self {
        Checker::new()
    }
}

impl Checker {
    pub fn new() -> Checker {
        Checker { items: BTreeMap::new(), slots: BTreeMap::new(), top_fence: None, mirror: State::new(0, Limits::default()) }
    }

    /// The state the records seen so far make.
    pub fn mirror(&self) -> &State {
        &self.mirror
    }

    fn held(&self, host: &HostId) -> u32 {
        self.items.values().filter(|s| matches!(&s.lease, Some((h, _)) if h == host)).count() as u32
    }

    /// The lease of `work` must be exactly `fence`.
    fn current(&self, what: &str, work: &WorkId, fence: Fence) -> Result<(), String> {
        match self.items.get(work).and_then(|s| s.lease.as_ref()) {
            Some((_, f)) if *f == fence => Ok(()),
            Some((_, f)) => Err(format!("{what} of {work} accepted under a stale fence {fence:?}; the lease is {f:?}")),
            None => Err(format!("{what} of {work} accepted under a stale fence {fence:?}; the item has no lease")),
        }
    }

    pub fn observe(&mut self, r: &Record) -> Result<(), String> {
        match r {
            Record::Snapshot { state } => {
                // a compaction: the books are rebuilt from the snapshot (which the caller has just checked against the state it had)
                self.items.clear();
                self.slots.clear();
                for (id, i) in &state.items {
                    let lease = i.lease.as_ref().map(|l| (l.host.clone(), l.fence));
                    self.items.insert(id.clone(), Shadow { running: i.state == ItemState::Running || i.state == ItemState::NeedsApproval, lease, completed: i.done_fence.is_some(), claimed: i.claimed.is_some() });
                }
                for (id, h) in &state.hosts {
                    self.slots.insert(id.clone(), h.caps.slots);
                }
                if state.next_fence > 1 {
                    self.top_fence = self.top_fence.max(Some(Fence { term: state.term, n: state.next_fence - 1 }));
                }
            }
            Record::HostSeen { host, caps, .. } => {
                self.slots.insert(host.clone(), caps.slots);
            }
            Record::Enqueued { spec, .. } => {
                if self.items.insert(spec.id.clone(), Shadow::default()).is_some() {
                    return Err(format!("{} was enqueued twice", spec.id));
                }
            }
            Record::PlanDecided { plan, accepted: true, .. } => {
                if let Some((p, PlanState::Proposed)) = self.mirror.plans.get(plan) {
                    for s in &p.items {
                        self.items.entry(s.id.clone()).or_default();
                    }
                }
            }
            Record::Leased { work, host, fence, .. } => {
                let Some(item) = self.mirror.items.get(work) else { return Err(format!("{work} was leased but never enqueued")) };
                if item.state.is_final() {
                    return Err(format!("{work} is final ({}) and was leased again", item.state.word()));
                }
                if self.items.get(work).map(|s| s.lease.is_some()).unwrap_or(false) {
                    return Err(format!("{work} was leased while it already has a lease"));
                }
                if self.top_fence.map(|t| *fence <= t).unwrap_or(false) {
                    return Err(format!("the fence {fence:?} of {work} does not rise above {:?}", self.top_fence));
                }
                for d in &item.spec.deps {
                    let up = self.mirror.items.get(&d.on).map(|i| i.state);
                    let ok = match d.kind {
                        EdgeKind::Required => up == Some(ItemState::Succeeded) && self.items.get(&d.on).map(|s| s.completed).unwrap_or(false),
                        EdgeKind::Optional => up.map(|s| s.is_final()).unwrap_or(false),
                        EdgeKind::OnFailure => matches!(up, Some(ItemState::Failed | ItemState::Expired | ItemState::Poisoned)),
                    };
                    if !ok {
                        return Err(format!("{work} was leased before its upstream {} allowed it (the upstream is {:?})", d.on, up));
                    }
                }
                let slots = self.slots.get(host).copied().unwrap_or(0);
                if self.held(host) + 1 > slots {
                    return Err(format!("{host} was given {work} beyond its {slots} slots"));
                }
                if item.spec.pin.as_ref().map(|p| p != host).unwrap_or(false) {
                    return Err(format!("{work} is pinned to another host than {host}"));
                }
                if matches!(&item.claimed, Some((first, _, _)) if first == host) {
                    return Err(format!("{host} was asked to verify its own result of {work}"));
                }
                if item.declined.contains(host) {
                    return Err(format!("{work} went back to {host}, which declined it"));
                }
                self.top_fence = Some(*fence);
                let s = self.items.entry(work.clone()).or_default();
                s.lease = Some((host.clone(), *fence));
                s.running = false;
            }
            Record::RunStarted { work, fence, .. } => {
                self.current("the start", work, *fence)?;
                if let Some(s) = self.items.get_mut(work) {
                    if s.running {
                        return Err(format!("{work} was started twice under one lease"));
                    }
                    s.running = true;
                }
            }
            Record::Progress { work, fence, host_seq, .. } => {
                self.current("progress", work, *fence)?;
                if self.mirror.items.get(work).map(|i| *host_seq <= i.last_host_seq).unwrap_or(false) {
                    return Err(format!("progress {host_seq} of {work} does not rise"));
                }
            }
            Record::NeedsApproval { work, fence, .. } => self.current("a card", work, *fence)?,
            Record::ApprovalAnswered { work, fence, approved, .. } => {
                self.current("an approval", work, *fence)?;
                if !approved {
                    if let Some(s) = self.items.get_mut(work) {
                        s.lease = None;
                    }
                }
            }
            Record::Claimed { work, fence, .. } | Record::Completed { work, fence, .. } => {
                let first = matches!(r, Record::Claimed { .. });
                let s = self.items.get(work).cloned().unwrap_or_default();
                if s.completed || (first && s.claimed) {
                    return Err(format!("{work} was completed twice"));
                }
                self.current("the completion", work, *fence)?;
                if !s.running {
                    return Err(format!("{work} was completed without having been started"));
                }
                if let Some(s) = self.items.get_mut(work) {
                    s.lease = None;
                    s.running = false;
                    if first {
                        s.claimed = true;
                    } else {
                        s.completed = true;
                    }
                }
            }
            Record::Failed { work, fence, .. } | Record::Declined { work, fence, .. } | Record::LeaseEnded { work, fence, .. } => {
                self.current("the end of the lease", work, *fence)?;
                if let Some(s) = self.items.get_mut(work) {
                    s.lease = None;
                    s.running = false;
                }
            }
            Record::Cancelled { work, .. } | Record::DeadlinePassed { work, .. } | Record::BudgetPassed { work, .. } => {
                if let Some(s) = self.items.get_mut(work) {
                    s.lease = None;
                    s.running = false;
                }
            }
            Record::Retried { work, .. } => {
                if let Some(s) = self.items.get_mut(work) {
                    *s = Shadow::default();
                }
            }
            _ => {}
        }
        // a final item never moves again, except by a person's retry
        let before: Vec<(WorkId, ItemState)> = if matches!(r, Record::Retried { .. } | Record::Snapshot { .. }) { vec![] } else { self.mirror.items.iter().filter(|(_, i)| i.state.is_final()).map(|(w, i)| (w.clone(), i.state)).collect() };
        self.mirror.apply(r);
        for (w, st) in before {
            if self.mirror.items.get(&w).map(|i| i.state) != Some(st) {
                return Err(format!("{w} was final ({}) and moved again", st.word()));
            }
        }
        Ok(())
    }

    /// The books and the state must agree on who holds what.
    pub fn agree(&self, state: &State) -> Result<(), String> {
        if &self.mirror != state {
            return Err("the master's state is not what its ledger replays to".into());
        }
        for (w, i) in &state.items {
            let mine = self.items.get(w).and_then(|s| s.lease.clone());
            let theirs = i.lease.as_ref().map(|l| (l.host.clone(), l.fence));
            if mine != theirs {
                return Err(format!("{w}: the lease in the state is {theirs:?}, the records say {mine:?}"));
            }
            if i.lease.is_some() != i.state.has_lease() {
                return Err(format!("{w} is {} but its lease is {:?}", i.state.word(), i.lease));
            }
            if i.state == ItemState::Succeeded && !self.items.get(w).map(|s| s.completed).unwrap_or(false) {
                return Err(format!("{w} succeeded without a completion record"));
            }
        }
        for (h, x) in &state.hosts {
            if state.held(h) > x.caps.slots {
                return Err(format!("{h} holds {} leases with {} slots", state.held(h), x.caps.slots));
            }
        }
        Ok(())
    }
}

// ------------------------------------------------------------------------------------------------ the world

/// How an item behaves when a host runs it (the world's truth, which neither the master nor the hosts know in advance).
#[derive(Clone, Debug, Default)]
struct Nature {
    /// Work units to do.
    dur: u32,
    /// It fails this many times (retryable) before it works.
    flaky: u32,
    /// It fails for good.
    broken: bool,
    /// It takes its host down whenever it runs.
    poison: bool,
    /// It raises a card half way.
    card: bool,
    /// ... and the person says no.
    deny: bool,
    /// Cents per work unit.
    cost: u64,
    arrive: u32,
    in_plan: bool,
}

struct Exec {
    left: u32,
    done_units: u32,
}

struct SimHost {
    agent: HostAgent,
    up: bool,
    down_until: u32,
    cut_until: u32,
    exec: BTreeMap<WorkId, Exec>,
    liar: bool,
}

enum Packet {
    Up(FromHost),
    Down(usize, MasterMsg),
}

struct World {
    cfg: SimConfig,
    rng: Rng,
    master: Master,
    mcfg: Config,
    hosts: Vec<SimHost>,
    nature: BTreeMap<WorkId, Nature>,
    specs: Vec<WorkSpec>,
    flaked: BTreeMap<WorkId, u32>,
    /// Items whose card was raised (an item raises its card once).
    carded: BTreeSet<WorkId>,
    net: Vec<(u32, u64, Packet)>,
    sent: u64,
    /// Card answers on their way: (step, host, work, yes).
    answers: Vec<(u32, usize, WorkId, bool)>,
    checker: Checker,
    seen: usize,
    report: Report,
    healing: bool,
    crash_on_handle: bool,
    plan: Option<(Plan, u32, bool)>,
}

fn name_hash(s: &str, salt: u64) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64 ^ salt;
    for b in s.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x1000_0000_01b3);
    }
    h
}

/// The digest a (truthful) host reports for an item: the same on every host, so two hosts agree.
fn true_digest(work: &WorkId, salt: u64) -> Digest {
    let mut r = Rng::new(name_hash(&work.0, salt));
    Digest(format!("sha256:{:016x}{:016x}{:016x}{:016x}", r.next(), r.next(), r.next(), r.next()))
}

impl World {
    fn new(cfg: SimConfig) -> World {
        let mut rng = Rng::new(cfg.seed);
        let mcfg = Config { lease_ttl: 20, silent_after: 40, gone_after: 150, max_queue: 10_000, aging_step: 30, steal_after: 8, want_min_interval: rng.below(3), max_grant: 1 + rng.below(3) as u32, fleet_cost_cap_cents: 0 };
        let master = Master::new(mcfg.clone(), Limits { max_events: 64, keep_progress: 2, max_text: 40 }, 1, 0);
        let mut hosts = vec![];
        for i in 0..cfg.hosts {
            let caps = HostCaps { slots: 1 + rng.below(3) as u32, cpus: 4 + 4 * rng.below(3) as u32, mem_mb: 8_000, gpu: rng.chance(1, 3), tools: if rng.chance(2, 3) { vec!["cargo".into()] } else { vec![] }, ..Default::default() };
            let mut policy = HostPolicy::allowing(if i % 2 == 0 { &["run_tests", "build"] } else { &["run_tests"] });
            policy.shell_scope = rng.chance(1, 2);
            hosts.push(SimHost { agent: HostAgent::new(HostId(format!("h{i}")), caps, policy), up: true, down_until: 0, cut_until: 0, exec: BTreeMap::new(), liar: i == 0 && rng.chance(1, 5) });
        }
        let mut specs = vec![];
        let mut nature = BTreeMap::new();
        let mut arrive = 1u32;
        for i in 0..cfg.items {
            let id = format!("w{i}");
            let mut s = WorkSpec::simple(&id);
            s.priority = rng.below(256) as u8;
            s.inputs.workspace = if rng.chance(1, 2) { "ws-a".into() } else { "ws-b".into() };
            for j in 0..i {
                if rng.chance(12, 100) {
                    s = s.after(&format!("w{j}"), [EdgeKind::Required, EdgeKind::Required, EdgeKind::Optional, EdgeKind::OnFailure][rng.below(4) as usize]);
                }
            }
            if rng.chance(1, 16) {
                s.requires.gpu = true;
            }
            if rng.chance(1, 12) {
                s.requires.tools = vec!["cargo".into()];
            }
            if rng.chance(1, 20) {
                s.requires.trust = Trust::Trusted;
            }
            if rng.chance(1, 10) {
                s.pin = Some(HostId(format!("h{}", rng.below(cfg.hosts as u64))));
            }
            if rng.chance(1, 10) {
                s.verify = Verify::Rerun;
            }
            if rng.chance(1, 12) {
                s.deadline_ticks = 40 + rng.below(250);
            }
            if rng.chance(1, 12) {
                s.budget.max_cost_cents = 5 + rng.below(20);
            }
            if rng.chance(1, 20) {
                s.budget.max_run_ticks = 10 + rng.below(30);
            }
            if rng.chance(1, 12) {
                s.approval = ApprovalPolicy::AlwaysAsk;
            }
            if rng.chance(1, 8) {
                s.kind = WorkKind::Command;
                s.command = Some(match rng.below(4) {
                    0 => Command::RunTests { profile: "quick".into() },
                    1 => Command::Build { target: "image".into() },
                    2 => Command::CollectLogs { lines: 50 },
                    _ => {
                        s.approval = ApprovalPolicy::AlwaysAsk;
                        Command::Shell { line: "df -h".into() }
                    }
                });
            }
            s.retry = RetryPolicy { max_attempts: 1 + rng.below(3) as u32, backoff_ticks: rng.below(6), poison_after: 1 + rng.below(3) as u32 };
            s.ignore_quiet = rng.chance(1, 6);
            arrive += rng.below(1 + cfg.steps as u64 / (2 * cfg.items as u64).max(1)) as u32;
            let n = Nature {
                dur: 1 + rng.below(10) as u32,
                flaky: if rng.chance(1, 6) { 1 + rng.below(3) as u32 } else { 0 },
                broken: rng.chance(1, 20),
                poison: cfg.crash_permille > 0 && rng.chance(1, 16),
                card: rng.chance(1, 6),
                deny: rng.chance(1, 4),
                cost: rng.below(4),
                arrive,
                in_plan: false,
            };
            nature.insert(s.id.clone(), n);
            specs.push(s);
        }
        // sometimes the last few items come as one plan instead of one by one
        let mut plan = None;
        if cfg.items >= 6 && rng.chance(1, 3) {
            let k = 2 + rng.below(4) as usize;
            let items: Vec<WorkSpec> = specs[cfg.items - k..].to_vec();
            let at = nature[&items[0].id].arrive;
            for s in &items {
                if let Some(n) = nature.get_mut(&s.id) {
                    n.in_plan = true;
                }
            }
            plan = Some((Plan { id: PlanId::new("plan-1"), title: "the tail".into(), items }, at, rng.chance(1, 8)));
        }
        World { cfg, rng, master, mcfg, hosts, nature, specs, flaked: BTreeMap::new(), carded: BTreeSet::new(), net: vec![], sent: 0, answers: vec![], checker: Checker::new(), seen: 0, report: Report::default(), healing: false, crash_on_handle: false, plan }
    }

    fn post(&mut self, t: u32, p: Packet) {
        let faults = !self.healing;
        if faults && self.rng.chance(self.cfg.loss_pct, 100) {
            self.report.lost += 1;
            return;
        }
        let mut delay = 1 + self.rng.below(3) as u32;
        if faults && self.rng.chance(self.cfg.reorder_pct, 100) {
            delay += self.rng.below(15) as u32;
            self.report.reordered += 1;
        }
        if faults && self.rng.chance(self.cfg.dup_pct, 100) {
            self.report.duplicated += 1;
            let copy = match &p {
                Packet::Up(m) => Packet::Up(m.clone()),
                Packet::Down(h, m) => Packet::Down(*h, m.clone()),
            };
            let d2 = delay + self.rng.below(12) as u32;
            self.sent += 1;
            self.net.push((t + d2, self.sent, copy));
        }
        self.sent += 1;
        self.net.push((t + delay, self.sent, p));
    }

    fn post_outs(&mut self, t: u32, outs: Vec<(HostId, MasterMsg)>) {
        for (h, m) in outs {
            if let Some(i) = self.hosts.iter().position(|x| x.agent.id() == &h) {
                self.post(t, Packet::Down(i, m));
            }
        }
    }

    /// What a host's agent said and asked for.
    fn host_out(&mut self, t: u32, hi: usize, out: HostOut) {
        for m in out.msgs {
            self.post(t, Packet::Up(m));
        }
        for e in out.effects {
            match e {
                Effect::Run { work, .. } => {
                    let dur = self.nature.get(&work).map(|n| n.dur).unwrap_or(1);
                    self.hosts[hi].exec.insert(work, Exec { left: dur, done_units: 0 });
                }
                Effect::Halt { work, .. } | Effect::Forget { work, .. } => {
                    self.hosts[hi].exec.remove(&work);
                }
                Effect::Ask { work, .. } => {
                    // the person at that host answers in a while; sometimes only when the storm is over (nobody is signed in)
                    let deny = self.nature.get(&work).map(|n| n.deny).unwrap_or(false);
                    let away = !self.healing && self.rng.chance(1, 3);
                    let when = if away { self.cfg.steps + 1 + self.rng.below(20) as u32 } else { t + 1 + self.rng.below(25) as u32 };
                    self.answers.push((when, hi, work, !deny));
                }
                Effect::Advice { .. } => {}
            }
        }
    }

    fn restart_master(&mut self, t: u32) -> Result<(), String> {
        let mut text = ledger::encode(self.master.ledger());
        let mut torn = false;
        if self.rng.chance(1, 3) {
            // the power went in the middle of the next record
            let line = ledger::encode_record(self.master.ledger().len() as u64, &Record::Quiet { on: true, at: t as u64 });
            let cut = 1 + self.rng.below(line.len() as u64 - 2) as usize;
            text.push_str(&line[..cut]);
            torn = true;
        }
        let d = ledger::decode(&text).map_err(|e| format!("the ledger did not load after a restart: {e}"))?;
        if d.torn_tail != torn {
            return Err(format!("torn tail: expected {torn}, the reader said {}", d.torn_tail));
        }
        if d.records.len() != self.master.ledger().len() {
            return Err("a restart lost or invented records".into());
        }
        if torn {
            self.report.torn_writes += 1;
        }
        self.master = Master::recover(self.mcfg.clone(), d.records, t as u64).map_err(|e| e.to_string())?;
        self.report.master_restarts += 1;
        Ok(())
    }

    fn to_master(&mut self, t: u32, m: FromHost) -> Result<(), String> {
        if self.crash_on_handle {
            // the master dies while it handles this message, before the record reached the disk: by the rule "record first, then
            // answer", nothing was sent, so it is as if the message never arrived
            self.crash_on_handle = false;
            let mut doomed = self.master.clone();
            doomed.handle(m, t as u64);
            self.report.torn_writes += 1;
            return self.restart_master(t);
        }
        // invariant 6: what a hungry host gets is the top of the ranked list
        let rank_check = match (&m.msg, self.master.state().hosts.get(&m.host)) {
            (HostMsg::WantWork { free_slots, caps }, Some(h)) if h.state == HostState::Up && &h.caps == caps && self.master.state().role == Role::Active => {
                let st = self.master.state();
                let reoffers = st.items.values().filter(|i| i.state == ItemState::Leased && i.lease.as_ref().map(|l| l.host == m.host).unwrap_or(false)).count() as u32;
                let n = free_slots.saturating_sub(reoffers).min(h.caps.slots.saturating_sub(st.held(&m.host))).min(self.mcfg.max_grant) as usize;
                let at = (t as u64).max(st.clock);
                let claimed = self.master.claimed_by_longer_waiters(&m.host, at);
                Some((m.host.clone(), self.master.eligible(&m.host, at).into_iter().filter(|w| !claimed.contains(w)).collect::<Vec<_>>(), n, self.master.ledger().len()))
            }
            _ => None,
        };
        let outs = self.master.handle(m, t as u64);
        for (_, o) in &outs {
            match o {
                MasterMsg::Ack { verdict: Verdict::Stale, .. } | MasterMsg::Revoke { .. } => self.report.stale_refused += 1,
                MasterMsg::RenewAck { stale, .. } => self.report.stale_refused += stale.len() as u64,
                MasterMsg::Ack { verdict: Verdict::Duplicate, .. } => self.report.duplicates_absorbed += 1,
                _ => {}
            }
        }
        if let Some((host, before, n, from)) = rank_check {
            let new = &self.master.ledger()[from.min(self.master.ledger().len())..];
            let throttled = outs.iter().any(|(_, o)| matches!(o, MasterMsg::Offer { retry_after, .. } if *retry_after > 0));
            if !throttled {
                let stolen: BTreeSet<&WorkId> = new.iter().filter_map(|r| if let Record::LeaseEnded { work, why: EndWhy::Stolen, .. } = r { Some(work) } else { None }).collect();
                let fresh: Vec<WorkId> = new.iter().filter_map(|r| if let Record::Leased { work, host: h, .. } = r { (h == &host && !stolen.contains(work)).then(|| work.clone()) } else { None }).collect();
                let want: Vec<WorkId> = before.into_iter().take(n).collect();
                if fresh != want {
                    return Err(format!("{host} asked for work and got {fresh:?}; the ranked list said {want:?}"));
                }
            }
        }
        self.post_outs(t, outs);
        Ok(())
    }

    fn check(&mut self) -> Result<(), String> {
        let ledger = self.master.ledger();
        if self.seen > ledger.len() {
            return Err("the ledger got shorter".into());
        }
        for r in &ledger[self.seen..] {
            match r {
                Record::LeaseEnded { why: EndWhy::Stolen, .. } => self.report.stolen += 1,
                Record::ApprovalAnswered { .. } => self.report.approvals += 1,
                _ => {}
            }
            self.checker.observe(r)?;
            self.report.records += 1;
        }
        self.seen = ledger.len();
        self.checker.agree(self.master.state())
    }

    fn person(&mut self, t: u32) -> Result<(), String> {
        let ids: Vec<WorkId> = self.master.state().items.keys().cloned().collect();
        let pick = |r: &mut Rng| if ids.is_empty() { None } else { Some(ids[r.below(ids.len() as u64) as usize].clone()) };
        let now = t as u64;
        match self.rng.below(12) {
            0 => {
                if let Some(w) = pick(&mut self.rng) {
                    let outs = self.master.cancel(&w, now).map_err(|e| e.to_string())?;
                    self.post_outs(t, outs);
                }
            }
            1 | 2 => {
                if let Some(w) = pick(&mut self.rng) {
                    let on = self.rng.chance(1, 2);
                    // a final item cannot be paused: that refusal is fine
                    let _ = self.master.pause(&w, on, now);
                }
            }
            3 => {
                let on = !self.master.state().quiet;
                self.master.set_quiet(on, now);
            }
            4 => {
                let on = !self.master.state().killed && self.rng.chance(1, 3);
                let outs = self.master.set_kill(on, now);
                self.post_outs(t, outs);
            }
            5 => {
                let hi = self.rng.below(self.hosts.len() as u64) as usize;
                if self.hosts[hi].up {
                    let on = self.rng.chance(1, 2);
                    let out = self.hosts[hi].agent.set_drain(on);
                    self.host_out(t, hi, out);
                }
            }
            6 => {
                if let Some(w) = pick(&mut self.rng) {
                    let _ = self.master.suggest(Suggestion { id: format!("s{t}"), about: w, text: "try it another way".into() }, now);
                }
            }
            7 => {
                if let Some(w) = pick(&mut self.rng) {
                    // only failed, expired or poisoned items are retried: the refusal for the others is fine
                    let _ = self.master.retry(&w, now);
                }
            }
            8 => {
                let hi = self.rng.below(self.hosts.len() as u64) as usize;
                let trust = [Trust::Member, Trust::Trusted, Trust::DevComputer][self.rng.below(3) as usize];
                let _ = self.master.host_trust(self.hosts[hi].agent.id(), trust, now);
            }
            9 => {
                // the ledger is compacted to one snapshot; first the checker reads what it has not read
                self.check()?;
                self.master.compact();
                self.seen = 0;
            }
            10 => {
                // an assign that was sent twice
                if let Some(w) = pick(&mut self.rng) {
                    if let Some(s) = self.specs.iter().find(|s| s.id == w).cloned() {
                        let n = self.master.ledger().len();
                        self.master.assign(s, now).map_err(|e| format!("a repeated assign was refused: {e}"))?;
                        if self.master.ledger().len() != n {
                            return Err("a repeated assign wrote a record".into());
                        }
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn arrivals(&mut self, t: u32) -> Result<(), String> {
        let now = t as u64;
        let due: Vec<WorkSpec> = self.specs.iter().filter(|s| self.nature[&s.id].arrive == t && !self.nature[&s.id].in_plan).cloned().collect();
        for s in due {
            self.master.assign(s, now).map_err(|e| format!("assign refused: {e}"))?;
        }
        if let Some((plan, at, reject)) = self.plan.clone() {
            if t == at {
                self.master.plan_propose(plan.clone(), now).map_err(|e| format!("plan refused: {e}"))?;
            }
            if t == at + 5 {
                if reject {
                    self.master.plan_reject(&plan.id, now).map_err(|e| e.to_string())?;
                } else {
                    self.master.plan_accept(&plan.id, now).map_err(|e| format!("plan not accepted: {e}"))?;
                }
            }
        }
        Ok(())
    }

    fn crash(&mut self, t: u32, hi: usize) {
        let h = &mut self.hosts[hi];
        h.up = false;
        h.exec.clear();
        h.down_until = t + 1 + self.rng.below(40) as u32;
        self.report.host_crashes += 1;
    }

    fn hosts_step(&mut self, t: u32) {
        for hi in 0..self.hosts.len() {
            if !self.hosts[hi].up {
                if t >= self.hosts[hi].down_until {
                    self.hosts[hi].up = true;
                    let out = self.hosts[hi].agent.restarted(t as u64);
                    self.host_out(t, hi, out);
                }
                continue;
            }
            // the work itself
            let running: Vec<WorkId> = self.hosts[hi].exec.keys().cloned().collect();
            let mut crashed = false;
            for w in running {
                let n = self.nature.get(&w).cloned().unwrap_or_default();
                if n.poison {
                    crashed = true;
                    break;
                }
                let Some(x) = self.hosts[hi].exec.get_mut(&w) else { continue };
                if n.card && x.done_units * 2 >= n.dur && self.carded.insert(w.clone()) {
                    let card = Card { id: format!("card:{w}"), summary: "may I?".into() };
                    let out = self.hosts[hi].agent.needs_approval(&w, card.clone());
                    // the work waits; the executor forgets it until the agent says run again
                    self.hosts[hi].exec.remove(&w);
                    self.host_out(t, hi, out);
                    self.host_out(t, hi, HostOut { msgs: vec![], effects: vec![Effect::Ask { work: w.clone(), card }] });
                    continue;
                }
                x.left = x.left.saturating_sub(1);
                x.done_units += 1;
                let (left, units) = (x.left, x.done_units);
                if left > 0 {
                    if self.rng.chance(1, 3) {
                        let out = self.hosts[hi].agent.progress(&w, "working on it, step by step, with a long line of text", (units * 100 / n.dur.max(1)) as u8, n.cost * units as u64, units as u64 * 10);
                        self.host_out(t, hi, out);
                    }
                    continue;
                }
                self.hosts[hi].exec.remove(&w);
                let flaked = self.flaked.get(&w).copied().unwrap_or(0);
                let out = if flaked < n.flaky {
                    self.flaked.insert(w.clone(), flaked + 1);
                    self.hosts[hi].agent.failed(&w, "it failed this time", true)
                } else if n.broken {
                    self.hosts[hi].agent.failed(&w, "it cannot work", false)
                } else {
                    let salt = if self.hosts[hi].liar { 99 } else { 0 };
                    self.hosts[hi].agent.done(&w, ResultRef { digest: true_digest(&w, salt), size: 100, summary: "done".into() })
                };
                self.host_out(t, hi, out);
            }
            if crashed {
                self.crash(t, hi);
                continue;
            }
            if (t as usize + hi) % 3 == 0 {
                let out = self.hosts[hi].agent.tick(t as u64);
                self.host_out(t, hi, out);
            }
        }
    }

    fn step(&mut self, t: u32) -> Result<(), String> {
        if !self.healing {
            if self.rng.chance(self.cfg.crash_permille, 1000) {
                let hi = self.rng.below(self.hosts.len() as u64) as usize;
                if self.hosts[hi].up {
                    self.crash(t, hi);
                }
            }
            if self.rng.chance(self.cfg.partition_permille, 1000) {
                let hi = self.rng.below(self.hosts.len() as u64) as usize;
                self.hosts[hi].cut_until = t + 5 + self.rng.below(60) as u32;
                self.report.partitions += 1;
            }
            if self.rng.chance(self.cfg.master_restart_permille, 1000) {
                if self.rng.chance(1, 2) {
                    self.crash_on_handle = true;
                } else {
                    self.check()?;
                    self.restart_master(t)?;
                }
            }
            if self.rng.chance(self.cfg.person_permille, 1000) {
                self.person(t)?;
            }
        }
        self.arrivals(t)?;
        // the person's answers to cards
        let due: Vec<(u32, usize, WorkId, bool)> = self.answers.iter().filter(|a| a.0 <= t).cloned().collect();
        self.answers.retain(|a| a.0 > t);
        for (_, hi, w, yes) in due {
            let out = self.hosts[hi].agent.approval(&w, yes);
            if self.hosts[hi].up {
                self.host_out(t, hi, out);
            }
        }
        // the network
        let mut due: Vec<(u32, u64, Packet)> = vec![];
        let mut i = 0;
        while i < self.net.len() {
            if self.net[i].0 <= t {
                due.push(self.net.swap_remove(i));
            } else {
                i += 1;
            }
        }
        due.sort_by_key(|p| (p.0, p.1));
        for (_, _, p) in due {
            match p {
                Packet::Up(m) => {
                    let hi = self.hosts.iter().position(|h| h.agent.id() == &m.host);
                    if hi.map(|i| self.hosts[i].cut_until > t).unwrap_or(false) {
                        self.report.lost += 1;
                        continue;
                    }
                    self.report.delivered += 1;
                    self.to_master(t, m)?;
                    self.check()?;
                }
                Packet::Down(hi, m) => {
                    if !self.hosts[hi].up || self.hosts[hi].cut_until > t {
                        self.report.lost += 1;
                        continue;
                    }
                    self.report.delivered += 1;
                    let out = self.hosts[hi].agent.on_msg(m, t as u64);
                    self.host_out(t, hi, out);
                }
            }
        }
        self.hosts_step(t);
        let outs = self.master.tick(t as u64);
        self.post_outs(t, outs);
        self.check()
    }

    fn settled(&self) -> bool {
        self.master.state().items.values().all(|i| i.state.is_final() || i.state == ItemState::Blocked) && self.expected_items() == self.master.state().items.len()
    }

    fn expected_items(&self) -> usize {
        let rejected = self.plan.as_ref().map(|(p, _, reject)| if *reject { p.items.len() } else { 0 }).unwrap_or(0);
        self.specs.len() - rejected
    }

    /// The storm is over: the network delivers, the hosts stay up (unless an item takes one down), the person is back.
    fn heal(&mut self, t: u32) -> Result<(), String> {
        self.healing = true;
        self.crash_on_handle = false;
        let now = t as u64;
        let outs = self.master.set_kill(false, now);
        self.post_outs(t, outs);
        self.master.set_quiet(false, now);
        let paused: Vec<WorkId> = self.master.state().items.values().filter(|i| i.paused && !i.state.is_final()).map(|i| i.spec.id.clone()).collect();
        for w in paused {
            self.master.pause(&w, false, now).map_err(|e| e.to_string())?;
        }
        for hi in 0..self.hosts.len() {
            self.hosts[hi].cut_until = 0;
            let out = self.hosts[hi].agent.set_drain(false);
            if self.hosts[hi].up {
                self.host_out(t, hi, out);
            }
        }
        Ok(())
    }
}

/// Run one configuration and give back the report and the final ledger.
pub fn run_keep(cfg: SimConfig) -> Result<(Report, Vec<Record>), String> {
    if cfg.hosts == 0 || cfg.items == 0 {
        return Err("a run needs a host and an item".into());
    }
    let steps = cfg.steps;
    let mut w = World::new(cfg);
    // every host says hello (and will say it again when the answer is lost: the master tells a stranger to)
    for hi in 0..w.hosts.len() {
        let hello = w.hosts[hi].agent.hello();
        w.post(0, Packet::Up(hello));
    }
    let mut t = 0;
    while t < steps {
        t += 1;
        w.step(t).map_err(|e| format!("step {t}: {e}"))?;
    }
    w.heal(t).map_err(|e| format!("heal: {e}"))?;
    // a bound far beyond what any item needs: every retry, every backoff, every host restart
    let bound = steps + 6000;
    while !w.settled() {
        t += 1;
        if t > bound {
            let stuck: Vec<String> = w.master.state().items.values().filter(|i| !i.state.is_final() && i.state != ItemState::Blocked).map(|i| format!("{}={}", i.spec.id, i.state.word())).collect();
            return Err(format!("not settled {} steps after the faults stopped: {}", bound - steps, stuck.join(" ")));
        }
        w.step(t).map_err(|e| format!("step {t} (healing): {e}"))?;
    }
    w.check()?;
    // invariant 7, spelled out: whatever is not final is blocked, with a reason, behind something that cannot move by itself
    let st = w.master.state();
    for i in st.items.values() {
        match (&i.state, &i.reason) {
            (s, _) if s.is_final() => {}
            (ItemState::Blocked, Reason::UpstreamFailed(_) | Reason::NoHostFits) => {}
            (ItemState::Blocked, Reason::WaitingDeps) => {
                let held_up = i.spec.deps.iter().any(|d| st.items.get(&d.on).map(|u| u.state == ItemState::Blocked).unwrap_or(false));
                if !held_up {
                    return Err(format!("{} waits for items that have all ended", i.spec.id));
                }
            }
            (s, r) => return Err(format!("{} ended as {} with the reason {:?}", i.spec.id, s.word(), r)),
        }
    }
    // invariant 5, through the text form
    let text = ledger::encode(w.master.ledger());
    let back = ledger::decode(&text).map_err(|e| e.to_string())?;
    if &State::replay(&back.records).map_err(|e| e.to_string())? != st {
        return Err("the ledger's text form does not replay to the final state".into());
    }
    let mut report = w.report.clone();
    report.runs = 1;
    report.steps = t as u64;
    report.items = st.items.len() as u64;
    for i in st.items.values() {
        *report.ended.entry(i.state.word().to_string()).or_default() += 1;
        if i.spec.verify == Verify::Rerun && i.state == ItemState::Succeeded {
            report.verified += 1;
        }
    }
    Ok((report, w.master.ledger().to_vec()))
}
