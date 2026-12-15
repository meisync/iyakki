//! The master's durable state and the records that make it. The ledger (a list of [`Record`]) is the truth: the state is only ever changed
//! by [`State::apply`], so replaying the ledger gives the same state on any machine, after any restart.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::command::Suggestion;
use crate::ids::*;
use crate::msg::{Card, ResultRef};
use crate::spec::*;

/// The states of a work item. The last five are final.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemState {
    /// Ready for a host.
    Queued,
    /// A host holds the lease and has not said it started.
    Leased,
    Running,
    /// A card waits for the person on the host. Nobody else can answer it.
    NeedsApproval,
    /// Cannot be leased, for the reason beside it.
    Blocked,
    Succeeded,
    Failed,
    Cancelled,
    /// The deadline passed.
    Expired,
    /// The item took its hosts down too often: no host gets it again without a person.
    Poisoned,
}

impl ItemState {
    pub fn is_final(self) -> bool {
        matches!(self, ItemState::Succeeded | ItemState::Failed | ItemState::Cancelled | ItemState::Expired | ItemState::Poisoned)
    }
    pub fn has_lease(self) -> bool {
        matches!(self, ItemState::Leased | ItemState::Running | ItemState::NeedsApproval)
    }
    pub fn word(self) -> &'static str {
        match self {
            ItemState::Queued => "queued",
            ItemState::Leased => "leased",
            ItemState::Running => "running",
            ItemState::NeedsApproval => "needs_approval",
            ItemState::Blocked => "blocked",
            ItemState::Succeeded => "succeeded",
            ItemState::Failed => "failed",
            ItemState::Cancelled => "cancelled",
            ItemState::Expired => "expired",
            ItemState::Poisoned => "poisoned",
        }
    }
}

/// Why an item is in the state it is in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    #[default]
    None,
    WaitingDeps,
    UpstreamFailed(WorkId),
    UpstreamCancelled(WorkId),
    /// An `on_failure` item whose upstream did not fail.
    NotNeeded,
    /// No host of the fleet can carry it (needs, trust, pin, every fitting host declined).
    NoHostFits,
    Budget,
    /// The person on the host said no to the card.
    Denied,
    /// It failed and no attempt is left.
    Retries,
    VerifyMismatch,
    ByPerson,
    Deadline,
    HostLost,
    /// The host's own words.
    Words(String),
}

impl Reason {
    /// The reason as a short phrase for a person.
    pub fn words(&self) -> String {
        match self {
            Reason::None => "nothing holds it back".into(),
            Reason::WaitingDeps => "it waits for items it needs".into(),
            Reason::UpstreamFailed(w) => format!("{w}, which it needs, failed"),
            Reason::UpstreamCancelled(w) => format!("{w}, which it needs, was cancelled"),
            Reason::NotNeeded => "the item it only runs after did not fail".into(),
            Reason::NoHostFits => "no computer of the fleet can carry it".into(),
            Reason::Budget => "it used more than its budget".into(),
            Reason::Denied => "the person on the computer said no".into(),
            Reason::Retries => "it failed and no attempt is left".into(),
            Reason::VerifyMismatch => "two computers gave different results".into(),
            Reason::ByPerson => "a person ended it".into(),
            Reason::Deadline => "its deadline passed".into(),
            Reason::HostLost => "the computer running it was lost too often".into(),
            Reason::Words(w) => w.clone(),
        }
    }
}

/// A lease as the ledger knows it. Its timer is not here: timers are the running master's own and are armed afresh after a restart.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lease {
    pub host: HostId,
    pub fence: Fence,
    /// The layer versions (`layer=version`) the host said when it was leased (F-FLEET-40). Empty for a lease from before this was recorded.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<String>,
}

/// One line of an item's history, for `watch`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    /// Rises over all items of a master; never reused. A watcher keeps the last one it saw.
    pub cursor: u64,
    pub work: WorkId,
    /// Rises by one per event of this item.
    pub seq: u64,
    pub at: Tick,
    pub what: EventKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    State { state: ItemState, reason: Reason, host: Option<HostId> },
    Progress { text: String, pct: u8, cut: bool },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub spec: WorkSpec,
    pub state: ItemState,
    pub reason: Reason,
    /// Order of arrival.
    pub enq: u64,
    pub queued_at: Tick,
    pub not_before: Tick,
    pub deadline: Option<Tick>,
    pub lease: Option<Lease>,
    /// Runs started.
    pub attempts: u32,
    /// Leases that ended with the host gone while the item ran.
    pub lost: u32,
    pub declined: BTreeSet<HostId>,
    pub paused: bool,
    /// Paused by quiet hours (not by a person): quiet hours ending lets it go again.
    #[serde(default)]
    pub quiet_held: bool,
    pub result: Option<ResultRef>,
    /// The fence of the lease whose completion was accepted.
    pub done_fence: Option<Fence>,
    /// The host whose completion was accepted (F-FLEET-40; only the host that completed may send the log of a job).
    #[serde(default)]
    pub done_host: Option<HostId>,
    /// The layer versions the completing lease was built under (F-FLEET-40), as the master recorded them when it leased.
    #[serde(default)]
    pub built_under: Vec<String>,
    /// Trust but verify: the first host's result, waiting for a second host to agree.
    pub claimed: Option<(HostId, Fence, ResultRef)>,
    pub cost_cents: u64,
    pub tokens: u64,
    /// Cost and tokens of the leases that ended (a lease reports totals of its own).
    pub cost_base: u64,
    pub tokens_base: u64,
    pub run_ticks: u64,
    pub run_since: Option<Tick>,
    pub last_host_seq: u64,
    pub next_seq: u64,
    pub pct: u8,
    pub last_text: String,
    pub card: Option<Card>,
    /// The ids of the cards of this lease that were answered.
    pub answered: BTreeSet<String>,
}

/// The states of a host, as the master sees it. `busy` is `up` with no free slot and is worked out, not stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HostState {
    Up,
    Busy,
    /// Finishes what it has, takes nothing new.
    Draining,
    /// Missed its heartbeats. Its leases run out by their own timers.
    Silent,
    /// Silent for long, or removed: its leases ended at once.
    Gone,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Host {
    pub caps: HostCaps,
    pub trust: Trust,
    /// `up`, `draining`, `silent` or `gone` (never `busy`).
    pub state: HostState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Active,
    /// A master with a higher term exists: this one issues nothing and accepts nothing.
    Deposed { by: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanState {
    Proposed,
    Accepted,
    Rejected,
}

/// Why a lease ended without the host's word.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndWhy {
    Expired,
    HostGone,
    /// Taken from a host that sat on it, for a hungry one.
    Stolen,
    /// The kill switch.
    Killed,
}

/// Sizes the state keeps to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    /// Events kept for `watch`, over all items.
    pub max_events: usize,
    /// Progress events kept per item (older ones of the same item go first).
    pub keep_progress: usize,
    /// Bytes of a progress text (longer is cut and marked).
    pub max_text: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { max_events: 4096, keep_progress: 8, max_text: 512 }
    }
}

/// One line of the ledger. A record is a fact that was accepted; everything that follows from it is worked out by [`State::apply`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "rec", rename_all = "snake_case")]
pub enum Record {
    /// The master (re)started with this term and these size limits.
    MasterStarted {
        term: u32,
        #[serde(default)]
        limits: Limits,
        at: Tick,
    },
    HostSeen { host: HostId, caps: HostCaps, at: Tick },
    HostTrust { host: HostId, trust: Trust, at: Tick },
    HostState { host: HostId, state: HostState, at: Tick },
    Enqueued { spec: Box<WorkSpec>, at: Tick },
    PlanProposed { plan: Box<Plan>, at: Tick },
    PlanDecided { plan: PlanId, accepted: bool, at: Tick },
    Leased {
        work: WorkId,
        host: HostId,
        fence: Fence,
        /// The host's layer versions at this moment (F-FLEET-40); a record from before has none and is read as none.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        layers: Vec<String>,
        at: Tick,
    },
    RunStarted { work: WorkId, fence: Fence, at: Tick },
    Progress { work: WorkId, fence: Fence, host_seq: u64, text: String, pct: u8, cost_cents: u64, tokens: u64, at: Tick },
    NeedsApproval { work: WorkId, fence: Fence, card: Card, at: Tick },
    ApprovalAnswered { work: WorkId, fence: Fence, card: String, approved: bool, at: Tick },
    /// Trust but verify: the first result, kept until a second host agrees.
    Claimed { work: WorkId, fence: Fence, result: ResultRef, at: Tick },
    Completed { work: WorkId, fence: Fence, result: ResultRef, at: Tick },
    Failed { work: WorkId, fence: Fence, words: String, retryable: bool, at: Tick },
    Declined { work: WorkId, fence: Fence, words: String, at: Tick },
    LeaseEnded { work: WorkId, fence: Fence, why: EndWhy, at: Tick },
    Cancelled { work: WorkId, at: Tick },
    Paused { work: WorkId, on: bool, at: Tick },
    /// A person sends a failed, expired or poisoned item round again.
    Retried { work: WorkId, at: Tick },
    DeadlinePassed { work: WorkId, at: Tick },
    BudgetPassed { work: WorkId, at: Tick },
    Quiet { on: bool, at: Tick },
    /// Quiet hours on with the rule "pause what runs": every item that holds a lease is paused (not by a person) until quiet hours end.
    QuietPause { at: Tick },
    /// The fleet's cap on cost, set by a person (`None`: no cap; overrides the master's configuration).
    FleetCap { cents: Option<u64>, at: Tick },
    Kill { on: bool, at: Tick },
    Suggested { suggestion: Suggestion, at: Tick },
    Deposed { by: u32, at: Tick },
    /// The whole state at one point: a ledger may start with one instead of its history (compaction).
    Snapshot { state: Box<State> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub limits: Limits,
    pub term: u32,
    pub role: Role,
    /// The latest tick a record carried.
    pub clock: Tick,
    pub next_fence: u64,
    pub next_enq: u64,
    pub next_cursor: u64,
    pub items: BTreeMap<WorkId, Item>,
    pub idem: BTreeMap<IdemKey, WorkId>,
    pub hosts: BTreeMap<HostId, Host>,
    pub plans: BTreeMap<PlanId, (Plan, PlanState)>,
    pub quiet: bool,
    /// Quiet hours were switched on with the rule that running work pauses.
    #[serde(default)]
    pub quiet_pauses: bool,
    /// The fleet cap a person set (`Some(0)`: no cap, whatever the configuration says).
    #[serde(default)]
    pub fleet_cap: Option<u64>,
    pub killed: bool,
    pub events: VecDeque<Event>,
    /// The cursor below which events were dropped: a watcher with an older cursor must read `status` first.
    pub floor: u64,
    pub suggestions: BTreeMap<WorkId, Vec<Suggestion>>,
}

// ------------------------------------------------------------------------------------------------ the state machine

fn cut_words(s: &str) -> String {
    cut(s, 200).0
}

impl Item {
    fn new(spec: WorkSpec, enq: u64, at: Tick) -> Item {
        let deadline = if spec.deadline_ticks > 0 { Some(at.saturating_add(spec.deadline_ticks)) } else { None };
        Item {
            spec,
            state: ItemState::Queued,
            reason: Reason::None,
            enq,
            queued_at: at,
            not_before: 0,
            deadline,
            lease: None,
            attempts: 0,
            lost: 0,
            declined: BTreeSet::new(),
            paused: false,
            quiet_held: false,
            result: None,
            done_fence: None,
            done_host: None,
            built_under: vec![],
            claimed: None,
            cost_cents: 0,
            tokens: 0,
            cost_base: 0,
            tokens_base: 0,
            run_ticks: 0,
            run_since: None,
            last_host_seq: 0,
            next_seq: 0,
            pct: 0,
            last_text: String::new(),
            card: None,
            answered: BTreeSet::new(),
        }
    }

    /// Is `(host, fence)` the lease this item has now?
    pub fn held_by(&self, host: &HostId, fence: Fence) -> bool {
        matches!(&self.lease, Some(l) if &l.host == host && l.fence == fence)
    }

    /// The lease is over (however): stop the run clock, bank what it cost, drop the card.
    fn end_lease(&mut self, at: Tick) -> Option<Lease> {
        if let Some(since) = self.run_since.take() {
            self.run_ticks = self.run_ticks.saturating_add(at.saturating_sub(since));
        }
        self.cost_base = self.cost_cents;
        self.tokens_base = self.tokens;
        self.card = None;
        self.answered.clear();
        self.last_host_seq = 0;
        self.lease.take()
    }
}

impl State {
    pub fn new(term: u32, limits: Limits) -> State {
        State { limits, term, role: Role::Active, clock: 0, next_fence: 1, next_enq: 0, next_cursor: 1, items: Default::default(), idem: Default::default(), hosts: Default::default(), plans: Default::default(), quiet: false, quiet_pauses: false, fleet_cap: None, killed: false, events: Default::default(), floor: 0, suggestions: Default::default() }
    }

    /// The state a ledger describes. The first record is the master's start or a snapshot; anything else is not a ledger.
    pub fn replay(records: &[Record]) -> WorkResult<State> {
        match records.first() {
            Some(Record::MasterStarted { .. } | Record::Snapshot { .. }) => {}
            Some(_) => return Err(WorkError::new(ErrorCode::Corrupt, "a work ledger starts with the master's start or a snapshot")),
            None => return Err(WorkError::new(ErrorCode::Corrupt, "an empty work ledger")),
        }
        let mut st = State::new(0, Limits::default());
        for r in records {
            st.apply(r);
        }
        Ok(st)
    }

    /// How many leases a host holds.
    pub fn held(&self, host: &HostId) -> u32 {
        self.items.values().filter(|i| matches!(&i.lease, Some(l) if &l.host == host)).count() as u32
    }

    /// A host's state for people: `busy` when it is up and every slot is taken.
    pub fn host_view(&self, host: &HostId) -> Option<HostState> {
        let h = self.hosts.get(host)?;
        Some(if h.state == HostState::Up && self.held(host) >= h.caps.slots { HostState::Busy } else { h.state })
    }

    /// Could this host ever take the item (leaving aside what it is doing right now)?
    pub fn host_could_take(&self, item: &Item, host: &HostId) -> bool {
        let Some(h) = self.hosts.get(host) else { return false };
        h.state != HostState::Gone
            && fits(&item.spec.requires, &h.caps, h.trust)
            && !item.declined.contains(host)
            && item.spec.pin.as_ref().map(|p| p == host).unwrap_or(true)
            && item.claimed.as_ref().map(|(first, _, _)| first != host).unwrap_or(true)
    }

    /// Where an item without a lease belongs, from its edges and the hosts there are.
    fn classify(&self, item: &Item) -> (ItemState, Reason) {
        let state_of = |w: &WorkId| self.items.get(w).map(|i| i.state);
        match crate::dag::dep_verdict(&item.spec.deps, &state_of) {
            crate::dag::DepVerdict::UpstreamCancelled(w) => (ItemState::Cancelled, Reason::UpstreamCancelled(w)),
            crate::dag::DepVerdict::NotNeeded => (ItemState::Cancelled, Reason::NotNeeded),
            crate::dag::DepVerdict::UpstreamFailed(w) => (ItemState::Blocked, Reason::UpstreamFailed(w)),
            crate::dag::DepVerdict::Waiting => (ItemState::Blocked, Reason::WaitingDeps),
            crate::dag::DepVerdict::Ready => {
                if !self.hosts.is_empty() && !self.hosts.keys().any(|h| self.host_could_take(item, h)) {
                    (ItemState::Blocked, Reason::NoHostFits)
                } else {
                    (ItemState::Queued, Reason::None)
                }
            }
        }
    }

    fn push_event(&mut self, work: &WorkId, at: Tick, what: EventKind) {
        let Some(item) = self.items.get_mut(work) else { return };
        item.next_seq += 1;
        let seq = item.next_seq;
        if matches!(what, EventKind::Progress { .. }) {
            let mine = |e: &Event| &e.work == work && matches!(e.what, EventKind::Progress { .. });
            while self.limits.keep_progress > 0 && self.events.iter().filter(|e| mine(e)).count() >= self.limits.keep_progress {
                if let Some(i) = self.events.iter().position(mine) {
                    self.events.remove(i);
                }
            }
        }
        self.events.push_back(Event { cursor: self.next_cursor, work: work.clone(), seq, at, what });
        self.next_cursor += 1;
        self.trim_events();
    }

    fn trim_events(&mut self) {
        while self.events.len() > self.limits.max_events.max(1) {
            if let Some(e) = self.events.pop_front() {
                self.floor = e.cursor;
            }
        }
    }

    /// Put an item in a state and say so in its history (only when something changed).
    fn set(&mut self, work: &WorkId, state: ItemState, reason: Reason, at: Tick) {
        let Some(item) = self.items.get_mut(work) else { return };
        if item.state == state && item.reason == reason {
            return;
        }
        item.state = state;
        item.reason = reason.clone();
        let host = item.lease.as_ref().map(|l| l.host.clone());
        self.push_event(work, at, EventKind::State { state, reason, host });
    }

    /// An item that just lost its lease, or just arrived: where does it go?
    fn place(&mut self, work: &WorkId, at: Tick) {
        let Some(item) = self.items.get(work) else { return };
        let (s, r) = self.classify(item);
        self.set(work, s, r, at);
    }

    /// Every item without a lease that is not final: does it still belong where it is? Repeats until nothing moves (a cancel runs down a
    /// chain; a success wakes a dependent).
    fn reconsider(&mut self, at: Tick) {
        loop {
            let moved: Vec<(WorkId, ItemState, Reason)> = self
                .items
                .values()
                .filter(|i| !i.state.is_final() && i.lease.is_none())
                .filter_map(|i| {
                    let (s, r) = self.classify(i);
                    if (s, &r) != (i.state, &i.reason) {
                        Some((i.spec.id.clone(), s, r))
                    } else {
                        None
                    }
                })
                .collect();
            if moved.is_empty() {
                break;
            }
            for (w, s, r) in moved {
                self.set(&w, s, r, at);
            }
        }
    }

    fn enqueue(&mut self, spec: &WorkSpec, at: Tick) {
        if self.items.contains_key(&spec.id) {
            return;
        }
        let item = Item::new(spec.clone(), self.next_enq, at);
        self.next_enq += 1;
        let (s, r) = self.classify(&item);
        self.idem.insert(spec.idem_key.clone(), spec.id.clone());
        let id = spec.id.clone();
        let mut item = item;
        item.state = s;
        item.reason = r.clone();
        self.items.insert(id.clone(), item);
        self.push_event(&id, at, EventKind::State { state: s, reason: r, host: None });
    }

    /// The one way the state changes. Total: a record about something this state does not have changes nothing.
    pub fn apply(&mut self, r: &Record) {
        let mut reconsider = true;
        let at = match r {
            Record::MasterStarted { term, limits, at } => {
                self.limits = limits.clone();
                self.trim_events();
                if *term > self.term {
                    self.term = *term;
                    if matches!(self.role, Role::Deposed { by } if *term > by) {
                        self.role = Role::Active;
                    }
                }
                *at
            }
            Record::HostSeen { host, caps, at } => {
                match self.hosts.get_mut(host) {
                    Some(h) => {
                        h.caps = caps.clone();
                        if matches!(h.state, HostState::Silent | HostState::Gone) {
                            h.state = HostState::Up;
                        }
                    }
                    None => {
                        self.hosts.insert(host.clone(), Host { caps: caps.clone(), trust: Trust::Member, state: HostState::Up });
                    }
                }
                *at
            }
            Record::HostTrust { host, trust, at } => {
                if let Some(h) = self.hosts.get_mut(host) {
                    h.trust = *trust;
                }
                *at
            }
            Record::HostState { host, state, at } => {
                if let Some(h) = self.hosts.get_mut(host) {
                    h.state = if *state == HostState::Busy { HostState::Up } else { *state };
                }
                *at
            }
            Record::Enqueued { spec, at } => {
                self.enqueue(spec, *at);
                *at
            }
            Record::PlanProposed { plan, at } => {
                self.plans.entry(plan.id.clone()).or_insert_with(|| ((**plan).clone(), PlanState::Proposed));
                reconsider = false;
                *at
            }
            Record::PlanDecided { plan, accepted, at } => {
                let specs = match self.plans.get_mut(plan) {
                    Some((p, st)) if *st == PlanState::Proposed => {
                        *st = if *accepted { PlanState::Accepted } else { PlanState::Rejected };
                        if *accepted {
                            p.items.clone()
                        } else {
                            vec![]
                        }
                    }
                    _ => vec![],
                };
                for s in &specs {
                    self.enqueue(s, *at);
                }
                *at
            }
            Record::Leased { work, host, fence, layers, at } => {
                if let Some(i) = self.items.get_mut(work) {
                    i.lease = Some(Lease { host: host.clone(), fence: *fence, layers: layers.clone() });
                    i.last_host_seq = 0;
                    self.next_fence = self.next_fence.max(fence.n + 1);
                    self.set(work, ItemState::Leased, Reason::None, *at);
                }
                reconsider = false;
                *at
            }
            Record::RunStarted { work, at, .. } => {
                if let Some(i) = self.items.get_mut(work) {
                    i.attempts += 1;
                    i.run_since = Some(*at);
                    self.set(work, ItemState::Running, Reason::None, *at);
                }
                reconsider = false;
                *at
            }
            Record::Progress { work, host_seq, text, pct, cost_cents, tokens, at, .. } => {
                let max = self.limits.max_text;
                if let Some(i) = self.items.get_mut(work) {
                    i.last_host_seq = *host_seq;
                    // a host's figures are its own words: they must not be able to overflow the master's sums
                    i.cost_cents = i.cost_base.saturating_add(*cost_cents);
                    i.tokens = i.tokens_base.saturating_add(*tokens);
                    i.pct = (*pct).min(100);
                    let (t, was_cut) = cut(text, max);
                    i.last_text = t.clone();
                    let pct = i.pct;
                    self.push_event(work, *at, EventKind::Progress { text: t, pct, cut: was_cut });
                }
                reconsider = false;
                *at
            }
            Record::NeedsApproval { work, card, at, .. } => {
                if let Some(i) = self.items.get_mut(work).filter(|i| !i.answered.contains(&card.id)) {
                    if let Some(since) = i.run_since.take() {
                        i.run_ticks = i.run_ticks.saturating_add(at.saturating_sub(since));
                    }
                    i.card = Some(card.clone());
                    self.set(work, ItemState::NeedsApproval, Reason::None, *at);
                }
                reconsider = false;
                *at
            }
            Record::ApprovalAnswered { work, card, approved, at, .. } => {
                if let Some(i) = self.items.get_mut(work) {
                    i.answered.insert(card.clone());
                    let waits_for_it = i.state == ItemState::NeedsApproval && i.card.as_ref().map(|c| &c.id == card).unwrap_or(false);
                    if *approved {
                        // a yes to the card that waits lets the item run; a yes that overtook its card only notes the card as answered
                        if waits_for_it {
                            i.card = None;
                            i.run_since = Some(*at);
                            self.set(work, ItemState::Running, Reason::None, *at);
                        }
                    } else {
                        i.card = None;
                        i.end_lease(*at);
                        self.set(work, ItemState::Failed, Reason::Denied, *at);
                    }
                }
                *at
            }
            Record::Claimed { work, fence, result, at } => {
                if let Some(i) = self.items.get_mut(work) {
                    if let Some(l) = i.end_lease(*at) {
                        i.claimed = Some((l.host, *fence, result.clone()));
                        i.queued_at = *at;
                    }
                    self.place(work, *at);
                }
                *at
            }
            Record::Completed { work, fence, result, at } => {
                if let Some(i) = self.items.get_mut(work) {
                    if let Some(l) = i.end_lease(*at) {
                        i.done_host = Some(l.host);
                        i.built_under = l.layers;
                    }
                    let same = i.claimed.as_ref().map(|(_, _, first)| first.digest == result.digest).unwrap_or(true);
                    i.result = Some(result.clone());
                    i.done_fence = Some(*fence);
                    i.pct = 100;
                    if same {
                        self.set(work, ItemState::Succeeded, Reason::None, *at);
                    } else {
                        self.set(work, ItemState::Failed, Reason::VerifyMismatch, *at);
                    }
                }
                *at
            }
            Record::Failed { work, words, retryable, at, .. } => {
                if let Some(i) = self.items.get_mut(work) {
                    i.end_lease(*at);
                    if *retryable && i.attempts < i.spec.retry.max_attempts {
                        i.not_before = at.saturating_add(i.spec.retry.backoff_ticks.saturating_mul(i.attempts as u64));
                        i.queued_at = *at;
                        self.place(work, *at);
                    } else {
                        let why = if *retryable { Reason::Retries } else { Reason::Words(cut_words(words)) };
                        self.set(work, ItemState::Failed, why, *at);
                    }
                }
                *at
            }
            Record::Declined { work, at, .. } => {
                if let Some(i) = self.items.get_mut(work) {
                    if let Some(l) = i.end_lease(*at) {
                        i.declined.insert(l.host);
                    }
                    self.place(work, *at);
                }
                *at
            }
            Record::LeaseEnded { work, why, at, .. } => {
                if let Some(i) = self.items.get_mut(work) {
                    let ran = matches!(i.state, ItemState::Running | ItemState::NeedsApproval);
                    i.end_lease(*at);
                    if ran && matches!(why, EndWhy::Expired | EndWhy::HostGone) {
                        i.lost += 1;
                        if i.lost >= i.spec.retry.poison_after {
                            self.set(work, ItemState::Poisoned, Reason::HostLost, *at);
                        } else {
                            i.not_before = at.saturating_add(i.spec.retry.backoff_ticks.saturating_mul(i.lost as u64));
                            i.queued_at = *at;
                            self.place(work, *at);
                        }
                    } else {
                        self.place(work, *at);
                    }
                }
                *at
            }
            Record::Cancelled { work, at } => {
                if let Some(i) = self.items.get_mut(work) {
                    if !i.state.is_final() {
                        i.end_lease(*at);
                        self.set(work, ItemState::Cancelled, Reason::ByPerson, *at);
                    }
                }
                *at
            }
            Record::Paused { work, on, at } => {
                if let Some(i) = self.items.get_mut(work) {
                    i.paused = *on;
                    i.quiet_held = false;
                }
                reconsider = false;
                *at
            }
            Record::Retried { work, at } => {
                if let Some(i) = self.items.get_mut(work) {
                    if matches!(i.state, ItemState::Failed | ItemState::Expired | ItemState::Poisoned) {
                        i.attempts = 0;
                        i.lost = 0;
                        i.declined.clear();
                        i.claimed = None;
                        i.result = None;
                        i.done_fence = None;
                        i.not_before = 0;
                        i.queued_at = *at;
                        i.deadline = if i.spec.deadline_ticks > 0 { Some(at.saturating_add(i.spec.deadline_ticks)) } else { None };
                        // out of its final state first, so that `place` may put it anywhere
                        i.state = ItemState::Blocked;
                        i.reason = Reason::None;
                        self.place(work, *at);
                    }
                }
                *at
            }
            Record::DeadlinePassed { work, at } => {
                if let Some(i) = self.items.get_mut(work) {
                    if !i.state.is_final() {
                        i.end_lease(*at);
                        self.set(work, ItemState::Expired, Reason::Deadline, *at);
                    }
                }
                *at
            }
            Record::BudgetPassed { work, at } => {
                if let Some(i) = self.items.get_mut(work) {
                    if !i.state.is_final() {
                        i.end_lease(*at);
                        self.set(work, ItemState::Failed, Reason::Budget, *at);
                    }
                }
                *at
            }
            Record::Quiet { on, at } => {
                self.quiet = *on;
                self.quiet_pauses = false;
                if !*on {
                    for i in self.items.values_mut().filter(|i| i.quiet_held) {
                        i.quiet_held = false;
                        i.paused = false;
                    }
                }
                reconsider = false;
                *at
            }
            Record::QuietPause { at } => {
                self.quiet = true;
                self.quiet_pauses = true;
                for i in self.items.values_mut().filter(|i| i.state.has_lease() && !i.paused) {
                    i.paused = true;
                    i.quiet_held = true;
                }
                reconsider = false;
                *at
            }
            Record::FleetCap { cents, at } => {
                self.fleet_cap = *cents;
                reconsider = false;
                *at
            }
            Record::Kill { on, at } => {
                self.killed = *on;
                reconsider = false;
                *at
            }
            Record::Suggested { suggestion, at } => {
                let list = self.suggestions.entry(suggestion.about.clone()).or_default();
                if !list.iter().any(|s| s.id == suggestion.id) {
                    list.push(suggestion.clone());
                }
                reconsider = false;
                *at
            }
            Record::Deposed { by, at } => {
                self.role = Role::Deposed { by: *by };
                reconsider = false;
                *at
            }
            Record::Snapshot { state } => {
                *self = (**state).clone();
                return;
            }
        };
        self.clock = self.clock.max(at);
        if reconsider {
            self.reconsider(at);
        }
    }
}
