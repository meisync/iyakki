//! The master: the one member of a fleet that hands out work. It owns the ledger; everything it decides is a record first.
//!
//! The master is pure: it never reads a clock (every call takes the caller's tick, which only has to rise), never opens a file (the caller
//! appends [`Master::ledger`]'s new records and syncs them **before** it sends what a call returned), and never talks to a socket (a call
//! returns the messages to send).
//!
//! Timers (when a lease runs out, when a host counts as silent) are the running master's own and are not in the ledger: after a restart
//! every live lease gets a full new term of patience, which can only lengthen a lease, never hand an item to two hosts.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::command::Suggestion;
use crate::ids::*;
use crate::msg::*;
use crate::spec::*;
use crate::state::*;

/// The master's settings. Ticks are the caller's (the core uses seconds).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    /// A lease without a sign of life for this long has run out.
    pub lease_ttl: u64,
    /// A host that said nothing for this long is `silent`.
    pub silent_after: u64,
    /// ... and for this long is `gone`: its leases end at once.
    pub gone_after: u64,
    /// Items that are not final, at most. More is refused with `queue_full` (back-pressure on whoever assigns).
    pub max_queue: usize,
    /// Fairness: an item's rank rises by one priority step for every `aging_step` ticks it has waited (0: no aging). An item of the
    /// lowest priority outranks a new item of the highest after `255 * aging_step` ticks.
    pub aging_step: u64,
    /// A hungry host may take an item that another host has held this long without starting it (0: never).
    pub steal_after: u64,
    /// A host that asks for work more often than this is told when to ask again.
    pub want_min_interval: u64,
    /// New leases per answer, at most (so one host with many slots does not empty the queue while others are about to ask).
    pub max_grant: u32,
    /// No new lease once the fleet's items have cost this much in all (0: no cap).
    pub fleet_cost_cap_cents: u64,
}

impl Default for Config {
    fn default() -> Self {
        Config { lease_ttl: 30, silent_after: 60, gone_after: 600, max_queue: 10_000, aging_step: 50, steal_after: 10, want_min_interval: 0, max_grant: 4, fleet_cost_cap_cents: 0 }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkStatus {
    pub id: WorkId,
    pub state: ItemState,
    pub reason: Reason,
    pub host: Option<HostId>,
    pub fence: Option<Fence>,
    pub attempts: u32,
    pub lost: u32,
    pub pct: u8,
    pub last_text: String,
    pub cost_cents: u64,
    pub tokens: u64,
    pub seq: u64,
    pub result: Option<ResultRef>,
    /// The layer versions the result was built under (F-FLEET-40); empty when none were recorded.
    #[serde(default)]
    pub built_under: Vec<String>,
    pub card: Option<Card>,
    pub paused: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkDigest {
    pub term: u32,
    pub cursor: u64,
    pub counts: BTreeMap<String, u32>,
    pub needs_approval: Vec<WorkId>,
    pub blocked: Vec<(WorkId, Reason)>,
    pub hosts: Vec<(HostId, HostState, u32, u32)>,
    pub cost_cents: u64,
    pub over_budget: bool,
    pub quiet: bool,
    pub killed: bool,
    /// The plans: proposed (waiting for a person), accepted, rejected.
    #[serde(default)]
    pub plans: Vec<PlanLine>,
    /// Every limit that holds now, in words (the same lines as [`Master::limits_words`]).
    #[serde(default)]
    pub limits: Vec<String>,
}

/// One plan in the digest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanLine {
    pub id: PlanId,
    pub title: String,
    pub state: PlanState,
    pub items: u32,
    /// Items that ended well.
    pub done: u32,
    /// Items that failed, expired or were poisoned.
    pub failed: u32,
    /// Items blocked behind another.
    pub blocked: u32,
}

/// What a plan looks like now: its state and each item's, in words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanStatus {
    pub id: PlanId,
    pub title: String,
    pub state: PlanState,
    /// Item id, title, its state (`None` while the plan is only proposed) and a sentence.
    pub items: Vec<(WorkId, String, Option<ItemState>, String)>,
}

impl PlanStatus {
    /// The plan in a few lines for a person.
    pub fn words(&self) -> String {
        let count = |f: &dyn Fn(ItemState) -> bool| self.items.iter().filter(|i| i.2.map(f).unwrap_or(false)).count();
        let head = match self.state {
            PlanState::Proposed => format!("Plan {} \"{}\" waits for a person to accept it; {} item(s), nothing runs yet.", self.id, self.title, self.items.len()),
            PlanState::Rejected => format!("Plan {} \"{}\" was rejected; nothing ran.", self.id, self.title),
            PlanState::Accepted => format!(
                "Plan {} \"{}\": {} item(s): {} done, {} failed, {} blocked, {} running or queued.",
                self.id,
                self.title,
                self.items.len(),
                count(&|s| s == ItemState::Succeeded),
                count(&|s| matches!(s, ItemState::Failed | ItemState::Expired | ItemState::Poisoned)),
                count(&|s| s == ItemState::Blocked),
                count(&|s| matches!(s, ItemState::Queued | ItemState::Leased | ItemState::Running | ItemState::NeedsApproval)),
            ),
        };
        let lines: Vec<String> = self.items.iter().map(|(id, title, _, w)| format!("  {id} {title}: {w}")).collect();
        format!("{head}\n{}", lines.join("\n"))
    }
}

/// What running work does when quiet hours begin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuietRule {
    /// Running work finishes; nothing new starts.
    Finish,
    /// Running work is told to pause (it keeps its lease) until quiet hours end; nothing new starts.
    PauseRunning,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Watch {
    pub events: Vec<Event>,
    pub next: u64,
    pub compacted: bool,
}

pub type Outs = Vec<(HostId, MasterMsg)>;

#[derive(Clone, Debug)]
pub struct Master {
    cfg: Config,
    state: State,
    ledger: Vec<Record>,
    /// When each lease runs out (the master's own ticks). Not in the ledger.
    expires: BTreeMap<WorkId, Tick>,
    /// When each lease was given (for stealing). Not in the ledger.
    leased_at: BTreeMap<WorkId, Tick>,
    /// When each host last said anything. Not in the ledger.
    seen: BTreeMap<HostId, Tick>,
    last_want: BTreeMap<HostId, Tick>,
    /// Hosts that asked and got less than they asked for: (hungry since, last ask, free slots asked for). Not in the ledger.
    hungry: BTreeMap<HostId, (Tick, Tick, u32)>,
}

fn err<T>(code: ErrorCode, words: impl Into<String>) -> WorkResult<T> {
    Err(WorkError::new(code, words))
}

impl Master {
    /// A new master with an empty ledger.
    pub fn new(cfg: Config, limits: Limits, term: u32, now: Tick) -> Master {
        let mut m = Master { cfg, state: State::new(0, limits.clone()), ledger: vec![], expires: BTreeMap::new(), leased_at: BTreeMap::new(), seen: BTreeMap::new(), last_want: BTreeMap::new(), hungry: BTreeMap::new() };
        m.commit(Record::MasterStarted { term: term.max(1), limits, at: now });
        m
    }

    fn from_ledger(cfg: Config, records: Vec<Record>, now: Tick, raise_term: bool) -> WorkResult<Master> {
        let state = State::replay(&records)?;
        let mut m = Master { cfg, state, ledger: records, expires: BTreeMap::new(), leased_at: BTreeMap::new(), seen: BTreeMap::new(), last_want: BTreeMap::new(), hungry: BTreeMap::new() };
        let now = m.now(now);
        let term = m.state.term + u32::from(raise_term);
        m.commit(Record::MasterStarted { term, limits: m.state.limits.clone(), at: now });
        // the old process's timers are gone: everybody gets a full term of patience from now
        let leased: Vec<WorkId> = m.state.items.values().filter(|i| i.lease.is_some()).map(|i| i.spec.id.clone()).collect();
        for w in leased {
            m.expires.insert(w.clone(), now + m.cfg.lease_ttl);
            m.leased_at.insert(w, now);
        }
        for h in m.state.hosts.keys() {
            m.seen.insert(h.clone(), now);
        }
        Ok(m)
    }

    /// The same master after a restart: the ledger is the truth, the term stays, every live lease keeps its host and its fence.
    pub fn recover(cfg: Config, records: Vec<Record>, now: Tick) -> WorkResult<Master> {
        Master::from_ledger(cfg, records, now, false)
    }

    /// A new master from the old one's ledger (a hand-over, or the old one is lost): the next term. Hosts follow the highest term they
    /// have heard; the old master steps down when it hears of this one.
    pub fn take_over(cfg: Config, records: Vec<Record>, now: Tick) -> WorkResult<Master> {
        Master::from_ledger(cfg, records, now, true)
    }

    pub fn config(&self) -> &Config {
        &self.cfg
    }
    pub fn state(&self) -> &State {
        &self.state
    }
    /// Every record so far. The caller writes the ones it has not written yet, syncs, and only then sends this call's messages.
    pub fn ledger(&self) -> &[Record] {
        &self.ledger
    }

    /// Replace the history by one snapshot record (the caller writes the new file beside the old one and renames it).
    pub fn compact(&mut self) {
        self.ledger = vec![Record::Snapshot { state: Box::new(self.state.clone()) }];
    }

    fn commit(&mut self, r: Record) {
        self.state.apply(&r);
        self.ledger.push(r);
    }

    fn now(&self, now: Tick) -> Tick {
        now.max(self.state.clock)
    }

    fn active(&self) -> WorkResult<()> {
        match self.state.role {
            Role::Active => Ok(()),
            Role::Deposed { by } => err(ErrorCode::Deposed, format!("this computer is not the fleet's master any more (term {by} took over)")),
        }
    }

    fn item(&self, work: &WorkId) -> WorkResult<&Item> {
        self.state.items.get(work).ok_or_else(|| WorkError::new(ErrorCode::UnknownWork, format!("no work item {work}")))
    }

    fn arm(&mut self, work: &WorkId, now: Tick) {
        self.expires.insert(work.clone(), now.saturating_add(self.cfg.lease_ttl));
    }

    fn open_items(&self) -> usize {
        self.state.items.values().filter(|i| !i.state.is_final()).count()
    }

    fn cost(&self) -> u64 {
        self.state.items.values().fold(0u64, |a, i| a.saturating_add(i.cost_cents))
    }

    fn over_budget(&self) -> bool {
        self.fleet_cap().is_some_and(|c| self.cost() >= c)
    }

    /// The fleet's cap on cost in cents: a person's setting if there is one, else the configuration's. `None`: no cap.
    pub fn fleet_cap(&self) -> Option<u64> {
        let c = self.state.fleet_cap.unwrap_or(self.cfg.fleet_cost_cap_cents);
        (c > 0).then_some(c)
    }

    /// Set (`Some`) or clear (`None`) the fleet's cost cap. It outlives a restart.
    pub fn set_fleet_cap(&mut self, cents: Option<u64>, now: Tick) -> WorkResult<()> {
        self.active()?;
        let want = Some(cents.unwrap_or(0));
        if self.state.fleet_cap != want && !(cents.is_none() && self.state.fleet_cap.is_none() && self.cfg.fleet_cost_cap_cents == 0) {
            let at = self.now(now);
            self.commit(Record::FleetCap { cents: want, at });
        }
        Ok(())
    }

    /// Every limit that holds now, one line each, in words: the fleet cap, quiet hours, the kill switch, and the queue.
    pub fn limits_words(&self) -> Vec<String> {
        let mut v = vec![];
        v.push(match self.fleet_cap() {
            None => "The fleet has no cap on cost (items still have their own budgets).".to_string(),
            Some(c) if self.over_budget() => format!("The fleet's cost cap of {c} cents is reached ({} cents spent): nothing new is handed out until it is raised.", self.cost()),
            Some(c) => format!("The fleet's cost cap is {c} cents ({} cents spent): nothing new is handed out once it is reached.", self.cost()),
        });
        v.push(if self.state.quiet {
            if self.state.quiet_pauses { "Quiet hours are ON: nothing new starts (except urgent items) and running work is paused until they end.".to_string() } else { "Quiet hours are ON: nothing new starts (except urgent items); running work finishes.".to_string() }
        } else {
            "Quiet hours are off.".to_string()
        });
        v.push(if self.state.killed { "The kill switch is ON: every lease ended and nothing is handed out until a person switches it off.".to_string() } else { "The kill switch is off.".to_string() });
        v.push(format!("At most {} items that are not done; {} new leases per answer.", self.cfg.max_queue, self.cfg.max_grant));
        v
    }

    /// One item in words: its state and why, where it runs, what it has used against its budget, and what it blocks.
    pub fn explain(&self, work: &WorkId) -> WorkResult<String> {
        let i = self.item(work)?;
        let mut out = format!("{} \"{}\" is {}", work, i.spec.title, i.state.word());
        match i.state {
            ItemState::Blocked | ItemState::Cancelled | ItemState::Failed | ItemState::Expired | ItemState::Poisoned if i.reason != Reason::None => {
                out.push_str(&format!(": {}", i.reason.words()));
            }
            _ => {}
        }
        if i.state == ItemState::Blocked {
            if let Reason::UpstreamFailed(up) = &i.reason {
                if let Some(u) = self.state.items.get(up) {
                    out.push_str(&format!(" ({} is {}: {}; a person can retry it and this wakes up)", up, u.state.word(), u.reason.words()));
                }
            }
        }
        if let Some(l) = &i.lease {
            out.push_str(&format!(", on {}", l.host));
        }
        if i.state == ItemState::Succeeded && !i.built_under.is_empty() {
            out.push_str(&format!(", built under {}", i.built_under.join(", ")));
        }
        if i.paused {
            out.push_str(if i.quiet_held { ", paused for quiet hours" } else { ", paused" });
        }
        let b = &i.spec.budget;
        let run = i.run_ticks.saturating_add(i.run_since.map(|s| self.state.clock.saturating_sub(s)).unwrap_or(0));
        let mut used = vec![];
        if b.max_run_ticks > 0 {
            used.push(format!("run time {run} of {} seconds", b.max_run_ticks));
        }
        if b.max_tokens > 0 {
            used.push(format!("{} of {} tokens", i.tokens, b.max_tokens));
        }
        if b.max_cost_cents > 0 {
            used.push(format!("{} of {} cents", i.cost_cents, b.max_cost_cents));
        }
        if !used.is_empty() {
            out.push_str(&format!(". Budget used: {}", used.join(", ")));
        }
        out.push('.');
        let blocks: Vec<String> = self.state.items.values().filter(|d| !d.state.is_final() && d.spec.deps.iter().any(|e| &e.on == work)).map(|d| d.spec.id.0.clone()).collect();
        if !blocks.is_empty() && !i.state.is_final() {
            out.push_str(&format!(" {} wait for it.", blocks.join(", ")));
        }
        Ok(out)
    }

    /// A plan and what became of each of its items.
    pub fn plan_status(&self, plan: &PlanId) -> WorkResult<PlanStatus> {
        let Some((p, st)) = self.state.plans.get(plan) else { return err(ErrorCode::UnknownPlan, format!("no plan {plan}")) };
        let items = p
            .items
            .iter()
            .map(|s| match (st, self.state.items.get(&s.id)) {
                (PlanState::Accepted, Some(i)) => (s.id.clone(), s.title.clone(), Some(i.state), self.explain(&s.id).unwrap_or_default()),
                _ => {
                    let after: Vec<String> = s.deps.iter().map(|d| d.on.0.clone()).collect();
                    (s.id.clone(), s.title.clone(), None, if after.is_empty() { "starts first".to_string() } else { format!("waits for {}", after.join(", ")) })
                }
            })
            .collect();
        Ok(PlanStatus { id: plan.clone(), title: p.title.clone(), state: *st, items })
    }

    // -------------------------------------------------------------------------------------------- hosts, as the master's person sees them

    /// How far the master's person trusts a host. Only this call sets it; nothing a host sends does.
    pub fn host_trust(&mut self, host: &HostId, trust: Trust, now: Tick) -> WorkResult<()> {
        self.active()?;
        let Some(h) = self.state.hosts.get(host) else { return err(ErrorCode::UnknownHost, format!("no host {host}")) };
        if h.trust != trust {
            let at = self.now(now);
            self.commit(Record::HostTrust { host: host.clone(), trust, at });
        }
        Ok(())
    }

    /// The host left the fleet (unpaired, removed): `gone` now, its leases end now.
    pub fn host_remove(&mut self, host: &HostId, now: Tick) -> WorkResult<Outs> {
        self.active()?;
        if !self.state.hosts.contains_key(host) {
            return err(ErrorCode::UnknownHost, format!("no host {host}"));
        }
        let at = self.now(now);
        Ok(self.host_gone(host, at))
    }

    fn host_gone(&mut self, host: &HostId, at: Tick) -> Outs {
        let mut outs = vec![];
        let held: Vec<(WorkId, Fence)> = self.state.items.values().filter_map(|i| i.lease.as_ref().filter(|l| &l.host == host).map(|l| (i.spec.id.clone(), l.fence))).collect();
        for (work, fence) in held {
            outs.extend(self.end_lease(&work, fence, EndWhy::HostGone, at));
        }
        self.commit(Record::HostState { host: host.clone(), state: HostState::Gone, at });
        self.seen.remove(host);
        self.hungry.remove(host);
        outs
    }

    pub fn host_state(&self, host: &HostId) -> Option<HostState> {
        self.state.host_view(host)
    }

    fn end_lease(&mut self, work: &WorkId, fence: Fence, why: EndWhy, at: Tick) -> Outs {
        let host = self.state.items.get(work).and_then(|i| i.lease.as_ref().map(|l| l.host.clone()));
        self.commit(Record::LeaseEnded { work: work.clone(), fence, why, at });
        self.expires.remove(work);
        self.leased_at.remove(work);
        host.map(|h| vec![(h, MasterMsg::Revoke { term: self.state.term, work: work.clone(), fence })]).unwrap_or_default()
    }

    /// The revoke for an item's lease, if it has one (call before the record that ends it).
    fn revoke_of(&self, work: &WorkId) -> Outs {
        let term = self.state.term;
        self.state.items.get(work).and_then(|i| i.lease.as_ref()).map(|l| vec![(l.host.clone(), MasterMsg::Revoke { term, work: work.clone(), fence: l.fence })]).unwrap_or_default()
    }

    fn drop_timers(&mut self, work: &WorkId) {
        self.expires.remove(work);
        self.leased_at.remove(work);
    }

    // -------------------------------------------------------------------------------------------- work, as the master's person sees it

    /// Give the master an item. Safe to repeat: the same item again (same id and content, or the same idempotency key and content) is
    /// answered with the id of the first and writes nothing.
    pub fn assign(&mut self, spec: WorkSpec, now: Tick) -> WorkResult<WorkId> {
        self.active()?;
        spec.check()?;
        if let Some(known) = self.known(&spec)? {
            return Ok(known);
        }
        if self.open_items() >= self.cfg.max_queue {
            return err(ErrorCode::QueueFull, format!("the queue is full ({} items that are not done)", self.cfg.max_queue));
        }
        let has = |w: &WorkId| self.state.items.contains_key(w);
        crate::dag::validate(std::slice::from_ref(&spec), &has)?;
        let id = spec.id.clone();
        let at = self.now(now);
        self.commit(Record::Enqueued { spec: Box::new(spec), at });
        Ok(id)
    }

    /// Is this spec an item the master already has? `Ok(Some(id))`: yes, the same. `Err`: the id or the key is taken by other content.
    fn known(&self, spec: &WorkSpec) -> WorkResult<Option<WorkId>> {
        if let Some(i) = self.state.items.get(&spec.id) {
            return if i.spec == *spec { Ok(Some(spec.id.clone())) } else { err(ErrorCode::IdemConflict, format!("another item already has the id {}", spec.id)) };
        }
        if let Some(first) = self.state.idem.get(&spec.idem_key) {
            let same = self.state.items.get(first).map(|i| WorkSpec { id: spec.id.clone(), ..i.spec.clone() } == *spec).unwrap_or(false);
            return if same { Ok(Some(first.clone())) } else { err(ErrorCode::IdemConflict, format!("the idempotency key {} belongs to the item {first}, which is something else", spec.idem_key)) };
        }
        Ok(None)
    }

    /// Propose a DAG. Nothing runs. Returns the order the items could run in.
    pub fn plan_propose(&mut self, plan: Plan, now: Tick) -> WorkResult<Vec<WorkId>> {
        self.active()?;
        check_name("plan id", &plan.id.0, MAX_ID)?;
        check_text("plan title", &plan.title, MAX_TITLE)?;
        if plan.items.is_empty() || plan.items.len() > MAX_PLAN_ITEMS {
            return err(if plan.items.is_empty() { ErrorCode::BadRequest } else { ErrorCode::TooLarge }, format!("a plan has 1 to {MAX_PLAN_ITEMS} items"));
        }
        for s in &plan.items {
            s.check()?;
            self.known(s)?;
        }
        let has = |w: &WorkId| self.state.items.contains_key(w);
        let order = crate::dag::validate(&plan.items, &has)?;
        match self.state.plans.get(&plan.id) {
            Some((p, _)) if *p == plan => return Ok(order),
            Some(_) => return err(ErrorCode::IdemConflict, format!("another plan already has the id {}", plan.id)),
            None => {}
        }
        let at = self.now(now);
        self.commit(Record::PlanProposed { plan: Box::new(plan), at });
        Ok(order)
    }

    /// Accept a proposed plan: all its items arrive together, in one record.
    pub fn plan_accept(&mut self, plan: &PlanId, now: Tick) -> WorkResult<Vec<WorkId>> {
        self.active()?;
        let Some((p, st)) = self.state.plans.get(plan) else { return err(ErrorCode::UnknownPlan, format!("no plan {plan}")) };
        let has = |w: &WorkId| self.state.items.contains_key(w);
        let news: Vec<WorkSpec> = p.items.iter().filter(|s| !has(&s.id)).cloned().collect();
        let ids: Vec<WorkId> = p.items.iter().map(|s| s.id.clone()).collect();
        match st {
            PlanState::Accepted => return Ok(ids),
            PlanState::Rejected => return err(ErrorCode::WrongState, format!("the plan {plan} was rejected")),
            PlanState::Proposed => {}
        }
        // the world may have moved since the proposal: check again against what exists now
        for s in &news {
            self.known(s)?;
        }
        crate::dag::validate(&news, &has)?;
        if self.open_items() + news.len() > self.cfg.max_queue {
            return err(ErrorCode::QueueFull, "the queue has no room for the whole plan");
        }
        let at = self.now(now);
        self.commit(Record::PlanDecided { plan: plan.clone(), accepted: true, at });
        Ok(ids)
    }

    pub fn plan_reject(&mut self, plan: &PlanId, now: Tick) -> WorkResult<()> {
        self.active()?;
        match self.state.plans.get(plan).map(|(_, st)| *st) {
            None => err(ErrorCode::UnknownPlan, format!("no plan {plan}")),
            Some(PlanState::Rejected) => Ok(()),
            Some(PlanState::Accepted) => err(ErrorCode::WrongState, format!("the plan {plan} was accepted; cancel its items instead")),
            Some(PlanState::Proposed) => {
                let at = self.now(now);
                self.commit(Record::PlanDecided { plan: plan.clone(), accepted: false, at });
                Ok(())
            }
        }
    }

    /// Cancel an item. Its lease ends, its host is told, and what needed it is cancelled with it. Safe to repeat.
    pub fn cancel(&mut self, work: &WorkId, now: Tick) -> WorkResult<Outs> {
        self.active()?;
        if self.item(work)?.state.is_final() {
            return Ok(vec![]);
        }
        let outs = self.revoke_of(work);
        let at = self.now(now);
        self.commit(Record::Cancelled { work: work.clone(), at });
        self.drop_timers(work);
        Ok(outs)
    }

    /// Hold an item back (`on`) or let it go again. A queued item is not leased while it is held; a running one is told to pause with the
    /// next renewal and keeps its lease.
    pub fn pause(&mut self, work: &WorkId, on: bool, now: Tick) -> WorkResult<()> {
        self.active()?;
        let i = self.item(work)?;
        if i.state.is_final() {
            return err(ErrorCode::WrongState, format!("the item {work} is {}", i.state.word()));
        }
        if i.paused != on {
            let at = self.now(now);
            self.commit(Record::Paused { work: work.clone(), on, at });
        }
        Ok(())
    }

    /// Send a failed, expired or poisoned item round again, with fresh attempts.
    pub fn retry(&mut self, work: &WorkId, now: Tick) -> WorkResult<()> {
        self.active()?;
        let i = self.item(work)?;
        if !matches!(i.state, ItemState::Failed | ItemState::Expired | ItemState::Poisoned) {
            return err(ErrorCode::WrongState, format!("the item {work} is {}; only a failed, expired or poisoned item is retried", i.state.word()));
        }
        let at = self.now(now);
        self.commit(Record::Retried { work: work.clone(), at });
        Ok(())
    }

    /// Advice about an item. It reaches the item's host with the next renewal; it changes nothing.
    pub fn suggest(&mut self, s: Suggestion, now: Tick) -> WorkResult<()> {
        self.active()?;
        check_name("suggestion id", &s.id, MAX_ID)?;
        check_text("suggestion", &s.text, crate::command::MAX_SUGGESTION)?;
        if s.text.trim().is_empty() || crate::command::looks_secret(&s.text) {
            return err(ErrorCode::BadRequest, "a suggestion is words, and never a credential");
        }
        self.item(&s.about)?;
        let have = self.state.suggestions.get(&s.about).map(|l| l.as_slice()).unwrap_or(&[]);
        if have.iter().any(|x| x.id == s.id) {
            return Ok(());
        }
        if have.len() >= crate::command::MAX_SUGGESTIONS_PER_ITEM {
            return err(ErrorCode::TooLarge, "that item has all the suggestions it can hold");
        }
        let at = self.now(now);
        self.commit(Record::Suggested { suggestion: s, at });
        Ok(())
    }

    /// The advice recorded about an item, oldest first.
    pub fn suggestions(&self, work: &WorkId) -> Vec<Suggestion> {
        self.state.suggestions.get(work).cloned().unwrap_or_default()
    }

    /// Quiet hours on or off. The caller owns the wall clock and the person's schedule; the master only knows "quiet now".
    pub fn set_quiet(&mut self, on: bool, now: Tick) {
        self.set_quiet_with(on, QuietRule::Finish, now);
    }

    /// Quiet hours on (with a rule for what runs) or off. Nothing new starts while they last, except items marked urgent. With the rule
    /// `PauseRunning` every running item is paused (it keeps its lease) and goes on when quiet hours end, except what a person paused.
    pub fn set_quiet_with(&mut self, on: bool, rule: QuietRule, now: Tick) {
        if self.active().is_err() {
            return;
        }
        let want_pause = on && rule == QuietRule::PauseRunning;
        if self.state.quiet == on && self.state.quiet_pauses == want_pause {
            return;
        }
        let at = self.now(now);
        if want_pause {
            self.commit(Record::QuietPause { at });
        } else {
            self.commit(Record::Quiet { on, at });
        }
    }

    /// The kill switch. On: every lease ends now (no blame on the items), every host is told to stop, and nothing is leased until it is off.
    pub fn set_kill(&mut self, on: bool, now: Tick) -> Outs {
        if self.state.killed == on || self.active().is_err() {
            return vec![];
        }
        let at = self.now(now);
        let mut outs = vec![];
        if on {
            let leased: Vec<(WorkId, Fence)> = self.state.items.values().filter_map(|i| i.lease.as_ref().map(|l| (i.spec.id.clone(), l.fence))).collect();
            for (w, f) in leased {
                outs.extend(self.end_lease(&w, f, EndWhy::Killed, at));
            }
        }
        self.commit(Record::Kill { on, at });
        outs
    }

    // -------------------------------------------------------------------------------------------- reading

    pub fn status(&self, work: &WorkId) -> WorkResult<WorkStatus> {
        let i = self.item(work)?;
        Ok(WorkStatus {
            id: work.clone(),
            state: i.state,
            reason: i.reason.clone(),
            host: i.lease.as_ref().map(|l| l.host.clone()),
            fence: i.lease.as_ref().map(|l| l.fence),
            attempts: i.attempts,
            lost: i.lost,
            pct: i.pct,
            last_text: i.last_text.clone(),
            cost_cents: i.cost_cents,
            tokens: i.tokens,
            seq: i.next_seq,
            result: i.result.clone(),
            built_under: i.built_under.clone(),
            card: i.card.clone(),
            paused: i.paused,
        })
    }

    /// The cheap answer to "how is it going?": counts, who waits for a person, what is blocked and why, the hosts, the cost. Names and
    /// numbers only. `workspace`: only the items of that workspace.
    pub fn digest(&self, workspace: Option<&str>) -> WorkDigest {
        let mut d = WorkDigest { term: self.state.term, cursor: self.state.next_cursor - 1, quiet: self.state.quiet, killed: self.state.killed, over_budget: self.over_budget(), ..Default::default() };
        for i in self.state.items.values().filter(|i| workspace.map(|w| i.spec.inputs.workspace == w).unwrap_or(true)) {
            *d.counts.entry(i.state.word().to_string()).or_default() += 1;
            d.cost_cents = d.cost_cents.saturating_add(i.cost_cents);
            match i.state {
                ItemState::NeedsApproval => d.needs_approval.push(i.spec.id.clone()),
                ItemState::Blocked => d.blocked.push((i.spec.id.clone(), i.reason.clone())),
                _ => {}
            }
        }
        for (id, (p, st)) in &self.state.plans {
            let of = |f: &dyn Fn(ItemState) -> bool| p.items.iter().filter(|s| self.state.items.get(&s.id).map(|i| f(i.state)).unwrap_or(false)).count() as u32;
            d.plans.push(PlanLine {
                id: id.clone(),
                title: p.title.clone(),
                state: *st,
                items: p.items.len() as u32,
                done: of(&|s| s == ItemState::Succeeded),
                failed: of(&|s| matches!(s, ItemState::Failed | ItemState::Expired | ItemState::Poisoned)),
                blocked: of(&|s| s == ItemState::Blocked),
            });
        }
        d.limits = self.limits_words();
        for (id, h) in &self.state.hosts {
            d.hosts.push((id.clone(), self.state.host_view(id).unwrap_or(h.state), self.state.held(id), h.caps.slots));
        }
        d
    }

    /// The events after `cursor`, at most `max`. `compacted`: events between the cursor and the first one returned were dropped (read
    /// `status` or `digest` for the present, then go on from `next`).
    pub fn watch(&self, cursor: u64, max: usize) -> Watch {
        let events: Vec<Event> = self.state.events.iter().filter(|e| e.cursor > cursor).take(max).cloned().collect();
        let next = events.last().map(|e| e.cursor).unwrap_or(cursor.max(self.state.floor));
        Watch { events, next, compacted: cursor < self.state.floor }
    }

    // -------------------------------------------------------------------------------------------- the scheduler

    fn rank(&self, i: &Item, now: Tick) -> u64 {
        let aged = if self.cfg.aging_step == 0 { 0 } else { now.saturating_sub(i.queued_at) / self.cfg.aging_step };
        i.spec.priority as u64 + aged
    }

    fn leasable(&self, i: &Item, host: &HostId, now: Tick) -> bool {
        !i.paused && now >= i.not_before && (!self.state.quiet || i.spec.ignore_quiet) && self.state.host_could_take(i, host)
    }

    /// May `host` send the log of `work` under `fence` for this digest and size (F-FLEET-39)? Only the host whose completion was accepted,
    /// only what the result named, never more than [`MAX_LOG_BYTES`]. The caller keeps the bytes and checks the digest of the whole.
    pub fn log_accepts(&self, host: &HostId, work: &WorkId, fence: Fence, digest: &Digest, size: u64) -> WorkResult<()> {
        let i = self.item(work)?;
        let Some(r) = i.result.as_ref().filter(|_| i.done_fence.is_some()) else {
            return Err(WorkError::new(ErrorCode::WrongState, format!("{work} has no accepted result: there is no log to take")));
        };
        if i.done_fence != Some(fence) {
            return Err(WorkError::new(ErrorCode::StaleFence, "that is not the lease whose result was accepted"));
        }
        if i.done_host.as_ref() != Some(host) {
            return Err(WorkError::new(ErrorCode::NotAllowed, "only the host that completed the item may send its log"));
        }
        if &r.digest != digest || r.size != size {
            return Err(WorkError::new(ErrorCode::BadRequest, "the log is not the one the result named (another digest or size)"));
        }
        if size > MAX_LOG_BYTES {
            return Err(WorkError::new(ErrorCode::TooLarge, format!("the log is {size} bytes; the master keeps at most {MAX_LOG_BYTES}")));
        }
        Ok(())
    }

    /// The items this host could be given now, best first: rank (priority plus age) down, then arrival. Empty when the master is not
    /// leasing at all (deposed, killed, over the fleet's budget) or the host is not `up`.
    pub fn eligible(&self, host: &HostId, now: Tick) -> Vec<WorkId> {
        let up = self.state.hosts.get(host).map(|h| h.state == HostState::Up).unwrap_or(false);
        if !up || self.state.role != Role::Active || self.state.killed || self.over_budget() {
            return vec![];
        }
        let mut list: Vec<&Item> = self.state.items.values().filter(|i| i.state == ItemState::Queued && self.leasable(i, host, now)).collect();
        list.sort_by_key(|i| (std::cmp::Reverse(self.rank(i, now)), i.enq));
        list.into_iter().map(|i| i.spec.id.clone()).collect()
    }

    fn lease_to(&mut self, work: &WorkId, host: &HostId, now: Tick) -> Option<LeaseGrant> {
        let spec = self.state.items.get(work)?.spec.clone();
        let fence = Fence { term: self.state.term, n: self.state.next_fence };
        let layers = self.state.hosts.get(host).map(|h| h.caps.layers.clone()).unwrap_or_default();
        self.commit(Record::Leased { work: work.clone(), host: host.clone(), fence, layers, at: now });
        self.arm(work, now);
        self.leased_at.insert(work.clone(), now);
        Some(LeaseGrant { work: work.clone(), fence, ttl: self.cfg.lease_ttl, spec })
    }

    /// Up to `n` new leases for a host: the best of what it may take; then, if it is still hungry, what other hosts sit on.
    fn grant(&mut self, host: &HostId, n: usize, now: Tick) -> (Vec<LeaseGrant>, Outs) {
        let mut grants = vec![];
        let mut outs = vec![];
        let claimed = self.claimed_by_longer_waiters(host, now);
        for w in self.eligible(host, now).into_iter().filter(|w| !claimed.contains(w)).take(n) {
            grants.extend(self.lease_to(&w, host, now));
        }
        if grants.len() < n && self.cfg.steal_after > 0 && !self.eligible_blocked(host) {
            let mut sat_on: Vec<(std::cmp::Reverse<u64>, u64, WorkId, Fence)> = self
                .state
                .items
                .values()
                .filter(|i| i.state == ItemState::Leased && i.spec.pin.is_none() && self.leasable(i, host, now))
                .filter_map(|i| {
                    let l = i.lease.as_ref()?;
                    let since = *self.leased_at.get(&i.spec.id)?;
                    (&l.host != host && now.saturating_sub(since) >= self.cfg.steal_after).then(|| (std::cmp::Reverse(self.rank(i, now)), i.enq, i.spec.id.clone(), l.fence))
                })
                .collect();
            sat_on.sort();
            for (_, _, w, f) in sat_on.into_iter().take(n - grants.len()) {
                outs.extend(self.end_lease(&w, f, EndWhy::Stolen, now));
                // the item may not be leasable any more only if something else changed; it was checked above
                grants.extend(self.lease_to(&w, host, now));
            }
        }
        (grants, outs)
    }

    /// Fairness between hungry hosts: the items that hosts which have been hungry longer than `host` (and asked within `steal_after`
    /// ticks, so they are still there) would be given by their own ask, best first. A host that stopped asking loses its claim, so
    /// nobody is kept waiting by a host that is gone; with `steal_after` 0 there is no claim at all.
    pub fn claimed_by_longer_waiters(&self, host: &HostId, now: Tick) -> std::collections::BTreeSet<WorkId> {
        let mut claimed = std::collections::BTreeSet::new();
        if self.cfg.steal_after == 0 {
            return claimed;
        }
        let mine = self.hungry.get(host).map(|h| h.0).unwrap_or(now);
        let mut waiters: Vec<(&HostId, &(Tick, Tick, u32))> = self.hungry.iter().filter(|(h, w)| *h != host && w.0 < mine && now.saturating_sub(w.1) <= self.cfg.steal_after).collect();
        waiters.sort_by_key(|(h, w)| (w.0, (*h).clone()));
        for (h, w) in waiters {
            let room = self.state.hosts.get(h).map(|x| x.caps.slots).unwrap_or(0).saturating_sub(self.state.held(h));
            let n = w.2.min(room).min(self.cfg.max_grant) as usize;
            let list: Vec<WorkId> = self.eligible(h, now).into_iter().filter(|x| !claimed.contains(x)).take(n).collect();
            claimed.extend(list);
        }
        claimed
    }

    fn eligible_blocked(&self, host: &HostId) -> bool {
        let up = self.state.hosts.get(host).map(|h| h.state == HostState::Up).unwrap_or(false);
        !up || self.state.role != Role::Active || self.state.killed || self.over_budget()
    }

    // -------------------------------------------------------------------------------------------- the protocol

    /// One message from a host. Returns what to send (after the ledger is on disk).
    ///
    /// The caller has already checked who sent it (the fleet envelope: a member of the pair group, signed, sealed, a fresh nonce) and
    /// that the term it carries is one the fleet's signed record really names. This function believes `m.term`: a term above the
    /// master's own makes it step down, so a term that was not checked against the record would let any member depose the master.
    pub fn handle(&mut self, m: FromHost, now: Tick) -> Outs {
        let now = self.now(now);
        let FromHost { term: host_term, host, msg } = m;
        let refused = |term: u32, e: WorkError| vec![(host.clone(), MasterMsg::Refused { term, error: e })];
        if let Err(e) = self.active() {
            return refused(self.state.term, e);
        }
        if host_term > self.state.term {
            // a host has heard a master with a higher term: this one is the old master. It stops, and says so.
            self.commit(Record::Deposed { by: host_term, at: now });
            self.expires.clear();
            self.leased_at.clear();
            return refused(self.state.term, self.active().err().unwrap_or_else(|| WorkError::new(ErrorCode::Deposed, "deposed")));
        }
        let term = self.state.term;
        if let HostMsg::Hello { caps, versions } = &msg {
            let version = match negotiate(PROTOCOL_VERSIONS, *versions).and_then(|v| check_caps(caps).map(|_| v)) {
                Ok(v) => v,
                Err(e) => return refused(term, e),
            };
            let known = self.state.hosts.get(&host);
            if known.map(|h| &h.caps != caps || matches!(h.state, HostState::Silent | HostState::Gone)).unwrap_or(true) {
                self.commit(Record::HostSeen { host: host.clone(), caps: caps.clone(), at: now });
            }
            self.seen.insert(host.clone(), now);
            return vec![(host, MasterMsg::Welcome { term, version })];
        }
        let known = self.state.hosts.get(&host).map(|h| h.state);
        let lease_of = |m: &HostMsg| match m {
            HostMsg::Start { work, fence } | HostMsg::Progress { work, fence, .. } | HostMsg::NeedsApproval { work, fence, .. } | HostMsg::ApprovalAnswered { work, fence, .. } | HostMsg::Complete { work, fence, .. } | HostMsg::Fail { work, fence, .. } | HostMsg::Decline { work, fence, .. } | HostMsg::Advise { work, fence, .. } => Some((work.clone(), *fence)),
            _ => None,
        };
        if matches!(known, None | Some(HostState::Gone)) {
            // not a host of this master (never said hello, or removed): it gets no work; about a lease it is told to stop
            let of = match &msg {
                HostMsg::Start { .. } => Some(AckOf::Start),
                HostMsg::ApprovalAnswered { .. } => Some(AckOf::Approval),
                HostMsg::Complete { .. } => Some(AckOf::Complete),
                HostMsg::Fail { .. } => Some(AckOf::Fail),
                HostMsg::Decline { .. } => Some(AckOf::Decline),
                HostMsg::Advise { .. } => Some(AckOf::Advise),
                _ => None,
            };
            return match (&msg, lease_of(&msg), of) {
                (HostMsg::Renew { leases }, _, _) => vec![(host, MasterMsg::RenewAck { term, live: vec![], stale: leases.clone(), suggestions: vec![] })],
                (_, Some((work, fence)), Some(of)) => vec![(host, MasterMsg::Ack { term, of, work, fence, verdict: Verdict::Stale })],
                (_, Some((work, fence)), None) => vec![(host, MasterMsg::Revoke { term, work, fence })],
                _ => refused(term, WorkError::new(ErrorCode::UnknownHost, "this master does not know that host: say hello first")),
            };
        }
        self.seen.insert(host.clone(), now);
        if known == Some(HostState::Silent) {
            self.commit(Record::HostState { host: host.clone(), state: HostState::Up, at: now });
        }
        let ack = |of: AckOf, work: &WorkId, fence: Fence, verdict: Verdict| vec![(host.clone(), MasterMsg::Ack { term, of, work: work.clone(), fence, verdict })];
        let held = |s: &State, work: &WorkId, fence: Fence| s.items.get(work).filter(|i| i.held_by(&host, fence)).map(|i| i.state);
        match msg {
            HostMsg::Hello { .. } => vec![],
            HostMsg::WantWork { free_slots, caps } => {
                // a host that asks for work is not draining (any more): the "I take work again" may have been lost on the way
                if known == Some(HostState::Draining) {
                    self.commit(Record::HostState { host: host.clone(), state: HostState::Up, at: now });
                }
                if self.state.hosts.get(&host).map(|h| h.caps != caps).unwrap_or(false) {
                    if let Err(e) = check_caps(&caps) {
                        return refused(term, e);
                    }
                    self.commit(Record::HostSeen { host: host.clone(), caps, at: now });
                }
                // what the master believes this host holds and has not started: offered again (the first offer may be lost)
                let mut leases: Vec<LeaseGrant> = self
                    .state
                    .items
                    .values()
                    .filter(|i| i.state == ItemState::Leased)
                    .filter_map(|i| i.lease.as_ref().filter(|l| l.host == host).map(|l| LeaseGrant { work: i.spec.id.clone(), fence: l.fence, ttl: self.cfg.lease_ttl, spec: i.spec.clone() }))
                    .collect();
                let since = self.last_want.get(&host).map(|t| now.saturating_sub(*t));
                let mut outs = vec![];
                let mut retry_after = 0;
                match since {
                    Some(s) if s < self.cfg.want_min_interval => retry_after = self.cfg.want_min_interval - s,
                    _ => {
                        self.last_want.insert(host.clone(), now);
                        let slots = self.state.hosts.get(&host).map(|h| h.caps.slots).unwrap_or(0);
                        let room = slots.saturating_sub(self.state.held(&host));
                        let n = free_slots.saturating_sub(leases.len() as u32).min(room).min(self.cfg.max_grant) as usize;
                        let (new, stolen) = self.grant(&host, n, now);
                        leases.extend(new);
                        // asked for more than it got: it is hungry, and waiting counts from the first time (fairness between hosts)
                        if (leases.len() as u32) < free_slots.min(room) {
                            let e = self.hungry.entry(host.clone()).or_insert((now, now, free_slots));
                            e.1 = now;
                            e.2 = free_slots.saturating_sub(leases.len() as u32);
                        } else {
                            self.hungry.remove(&host);
                        }
                        outs = stolen;
                    }
                }
                outs.push((host, MasterMsg::Offer { term: self.state.term, leases, retry_after }));
                outs
            }
            HostMsg::Start { work, fence } => match held(&self.state, &work, fence) {
                Some(ItemState::Leased) => {
                    self.commit(Record::RunStarted { work: work.clone(), fence, at: now });
                    self.arm(&work, now);
                    ack(AckOf::Start, &work, fence, Verdict::Accepted)
                }
                Some(_) => ack(AckOf::Start, &work, fence, Verdict::Duplicate),
                None => ack(AckOf::Start, &work, fence, Verdict::Stale),
            },
            HostMsg::Renew { leases } => {
                let mut live = vec![];
                let mut stale = vec![];
                let mut suggestions = vec![];
                for (work, fence) in leases {
                    match self.state.items.get(&work).filter(|i| i.held_by(&host, fence)) {
                        Some(i) => {
                            live.push((work.clone(), fence, if i.paused { Directive::Pause } else { Directive::Continue }));
                            suggestions.extend(self.state.suggestions.get(&work).cloned().unwrap_or_default());
                            self.arm(&work, now);
                        }
                        None => stale.push((work, fence)),
                    }
                }
                vec![(host, MasterMsg::RenewAck { term, live, stale, suggestions })]
            }
            HostMsg::Progress { work, fence, host_seq, text, pct, cost_cents, tokens } => match held(&self.state, &work, fence) {
                Some(ItemState::Running) => {
                    let last = self.state.items.get(&work).map(|i| i.last_host_seq).unwrap_or(0);
                    if host_seq <= last {
                        return vec![];
                    }
                    self.commit(Record::Progress { work: work.clone(), fence, host_seq, text, pct, cost_cents, tokens, at: now });
                    self.arm(&work, now);
                    let over = self.state.items.get(&work).map(|i| (i.spec.budget.max_cost_cents > 0 && i.cost_cents > i.spec.budget.max_cost_cents) || (i.spec.budget.max_tokens > 0 && i.tokens > i.spec.budget.max_tokens)).unwrap_or(false);
                    if over {
                        let outs = self.revoke_of(&work);
                        self.commit(Record::BudgetPassed { work: work.clone(), at: now });
                        self.drop_timers(&work);
                        return outs;
                    }
                    vec![]
                }
                Some(_) => vec![],
                None => vec![(host, MasterMsg::Revoke { term, work, fence })],
            },
            HostMsg::NeedsApproval { work, fence, card } => match held(&self.state, &work, fence) {
                Some(ItemState::Running) => {
                    if self.state.items.get(&work).map(|i| i.answered.contains(&card.id)).unwrap_or(false) {
                        // a late copy of a card that was answered already
                        return vec![];
                    }
                    if check_text("card", &card.summary, MAX_TITLE).is_err() || check_name("card id", &card.id, MAX_NAME).is_err() {
                        return refused(term, WorkError::new(ErrorCode::BadRequest, "a card is an id and one short line"));
                    }
                    self.commit(Record::NeedsApproval { work: work.clone(), fence, card, at: now });
                    self.arm(&work, now);
                    vec![]
                }
                Some(_) => vec![],
                None => vec![(host, MasterMsg::Revoke { term, work, fence })],
            },
            HostMsg::ApprovalAnswered { work, fence, card, approved } => match held(&self.state, &work, fence) {
                // the answer may overtake its own card on the way: it is taken while the item runs, too
                Some(ItemState::NeedsApproval | ItemState::Running) => {
                    if self.state.items.get(&work).map(|i| i.answered.contains(&card)).unwrap_or(false) {
                        return ack(AckOf::Approval, &work, fence, Verdict::Duplicate);
                    }
                    if check_name("card id", &card, MAX_NAME).is_err() {
                        return refused(term, WorkError::new(ErrorCode::BadRequest, "an answer names its card"));
                    }
                    self.commit(Record::ApprovalAnswered { work: work.clone(), fence, card, approved, at: now });
                    if approved {
                        self.arm(&work, now);
                    } else {
                        self.drop_timers(&work);
                    }
                    ack(AckOf::Approval, &work, fence, Verdict::Accepted)
                }
                _ => ack(AckOf::Approval, &work, fence, Verdict::Stale),
            },
            HostMsg::Complete { work, fence, result } => {
                if let Err(e) = check_digest(&result.digest).and_then(|_| check_text("result summary", &result.summary, 400)) {
                    return refused(term, e);
                }
                match held(&self.state, &work, fence) {
                    Some(ItemState::Running) => {
                        let first_of_two = self.state.items.get(&work).map(|i| i.spec.verify == Verify::Rerun && i.claimed.is_none()).unwrap_or(false);
                        if first_of_two {
                            self.commit(Record::Claimed { work: work.clone(), fence, result, at: now });
                        } else {
                            self.commit(Record::Completed { work: work.clone(), fence, result, at: now });
                        }
                        self.drop_timers(&work);
                        ack(AckOf::Complete, &work, fence, Verdict::Accepted)
                    }
                    _ => {
                        // the same completion again (its answer was lost) is fine; anything else under this fence is not
                        let again = self.state.items.get(&work).map(|i| {
                            let done = i.done_fence == Some(fence) && i.result.as_ref().map(|r| r.digest == result.digest).unwrap_or(false);
                            let claimed = matches!(&i.claimed, Some((h, f, r)) if h == &host && *f == fence && r.digest == result.digest);
                            done || claimed
                        });
                        ack(AckOf::Complete, &work, fence, if again == Some(true) { Verdict::Duplicate } else { Verdict::Stale })
                    }
                }
            }
            HostMsg::Fail { work, fence, words, retryable } => match held(&self.state, &work, fence) {
                Some(_) => {
                    self.commit(Record::Failed { work: work.clone(), fence, words: cut(&words, 400).0, retryable, at: now });
                    self.drop_timers(&work);
                    ack(AckOf::Fail, &work, fence, Verdict::Accepted)
                }
                None => ack(AckOf::Fail, &work, fence, Verdict::Stale),
            },
            HostMsg::Decline { work, fence, words } => match held(&self.state, &work, fence) {
                Some(ItemState::Leased) => {
                    self.commit(Record::Declined { work: work.clone(), fence, words: cut(&words, 400).0, at: now });
                    self.drop_timers(&work);
                    ack(AckOf::Decline, &work, fence, Verdict::Accepted)
                }
                _ => ack(AckOf::Decline, &work, fence, Verdict::Stale),
            },
            HostMsg::Drain { on } => {
                let want = if on { HostState::Draining } else { HostState::Up };
                if self.state.hosts.get(&host).map(|h| h.state != want).unwrap_or(false) {
                    self.commit(Record::HostState { host, state: want, at: now });
                }
                vec![]
            }
            HostMsg::Advise { work, fence, id, text } => match held(&self.state, &work, fence) {
                Some(_) => {
                    // the id is the host's own name for it: another host's advice never collides with it
                    let sid = format!("{}:{id}", host.0);
                    match self.suggest(Suggestion { id: cut(&sid, MAX_ID).0, about: work.clone(), text }, now) {
                        Ok(()) => ack(AckOf::Advise, &work, fence, Verdict::Accepted),
                        Err(e) => refused(term, e),
                    }
                }
                None => ack(AckOf::Advise, &work, fence, Verdict::Stale),
            },
            // the bytes of a log are kept by the caller (the fleet hub), which asks `log_accepts` first; one that reaches here is not that caller
            HostMsg::LogChunk { .. } => refused(term, WorkError::new(ErrorCode::BadRequest, "the bytes of a log are kept by the hub, not by the state machine")),
            HostMsg::Unknown => refused(term, WorkError::new(ErrorCode::BadRequest, "a message kind this master does not know")),
        }
    }

    /// The master's timers: silent and gone hosts, leases that ran out, deadlines, run budgets, and the push of pinned items. Call it
    /// about once a tick.
    pub fn tick(&mut self, now: Tick) -> Outs {
        if self.active().is_err() {
            return vec![];
        }
        let now = self.now(now);
        let mut outs = vec![];
        // hosts
        let hosts: Vec<(HostId, HostState)> = self.state.hosts.iter().map(|(h, x)| (h.clone(), x.state)).collect();
        for (h, st) in hosts {
            if st == HostState::Gone {
                continue;
            }
            let quiet_for = now.saturating_sub(*self.seen.entry(h.clone()).or_insert(now));
            if quiet_for > self.cfg.gone_after {
                outs.extend(self.host_gone(&h, now));
            } else if quiet_for > self.cfg.silent_after && st != HostState::Silent {
                self.commit(Record::HostState { host: h, state: HostState::Silent, at: now });
            }
        }
        // leases that ran out
        let over: Vec<WorkId> = self.expires.iter().filter(|(_, t)| now >= **t).map(|(w, _)| w.clone()).collect();
        for w in over {
            match self.state.items.get(&w).and_then(|i| i.lease.as_ref().map(|l| l.fence)) {
                Some(f) => outs.extend(self.end_lease(&w, f, EndWhy::Expired, now)),
                None => self.drop_timers(&w),
            }
        }
        // deadlines and run budgets
        let late: Vec<WorkId> = self.state.items.values().filter(|i| !i.state.is_final() && i.deadline.map(|d| now >= d).unwrap_or(false)).map(|i| i.spec.id.clone()).collect();
        for w in late {
            outs.extend(self.revoke_of(&w));
            self.commit(Record::DeadlinePassed { work: w.clone(), at: now });
            self.drop_timers(&w);
        }
        let spent: Vec<WorkId> = self
            .state
            .items
            .values()
            .filter(|i| i.spec.budget.max_run_ticks > 0 && i.run_ticks.saturating_add(i.run_since.map(|s| now.saturating_sub(s)).unwrap_or(0)) > i.spec.budget.max_run_ticks && !i.state.is_final())
            .map(|i| i.spec.id.clone())
            .collect();
        for w in spent {
            outs.extend(self.revoke_of(&w));
            self.commit(Record::BudgetPassed { work: w.clone(), at: now });
            self.drop_timers(&w);
        }
        // push: an item pinned to a host goes to it without being asked for, while the host has room
        let pinned: Vec<(WorkId, HostId)> = self.state.items.values().filter(|i| i.state == ItemState::Queued).filter_map(|i| i.spec.pin.clone().map(|h| (i.spec.id.clone(), h))).collect();
        let mut pushes: BTreeMap<HostId, Vec<LeaseGrant>> = BTreeMap::new();
        for (w, h) in pinned {
            let room = self.state.hosts.get(&h).map(|x| x.caps.slots.saturating_sub(self.state.held(&h))).unwrap_or(0);
            if room > 0 && self.eligible(&h, now).contains(&w) {
                pushes.entry(h.clone()).or_default().extend(self.lease_to(&w, &h, now));
            }
        }
        let term = self.state.term;
        outs.extend(pushes.into_iter().map(|(h, leases)| (h, MasterMsg::Offer { term, leases, retry_after: 0 })));
        outs
    }
}

/// A host's own words about itself: sizes and characters only (what it claims is not trusted for anything but fitting).
fn check_caps(c: &HostCaps) -> WorkResult<()> {
    if c.slots > 64 {
        return err(ErrorCode::TooLarge, "at most 64 slots on one host");
    }
    for (what, list) in [("images", &c.images), ("tools", &c.tools), ("models", &c.models), ("layers", &c.layers)] {
        if list.len() > MAX_LIST {
            return err(ErrorCode::TooLarge, format!("{what}: at most {MAX_LIST}"));
        }
        for s in list {
            check_name(what, &s.replace('=', ":"), MAX_NAME)?;
        }
    }
    Ok(())
}
