//! The host's side: what a member does with the leases it is given. Pure like the master: messages in, messages and effects out.
//!
//! The agent's state is plain data and is saved (it is the host's own small ledger): after a reboot the host knows which leases it held,
//! which results the master has not acknowledged, and which card waits. It runs nothing after a reboot until the master has said the lease
//! is still its lease.
//!
//! The host never trusts its own idea of time against the master's: it only counts its **own** ticks since the master last answered about
//! a lease, and stops working when that is longer than the lease time. Stopping late is safe (the fence refuses a stale result); stopping
//! is still right, because work nobody will accept is waste and may touch things.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::command::{Command, HostPolicy};
use crate::ids::*;
use crate::msg::*;
use crate::spec::*;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobPhase {
    /// Taken; the master has not confirmed the start.
    Offered,
    /// A card waits for the person here.
    Waiting,
    Running,
    /// Not working: the master said pause (`paused`), or the master has not answered for a lease time, or the host just restarted.
    Suspended { paused: bool },
    /// The result, the failure or the "not me" is on its way and not acknowledged yet.
    Reporting,
}

/// One lease on the host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostJob {
    pub spec: WorkSpec,
    pub fence: Fence,
    pub ttl: u64,
    pub phase: JobPhase,
    /// The host's own tick when the master last answered about this lease.
    pub last_ack: Tick,
    pub host_seq: u64,
    pub card: Option<Card>,
    /// The person's answer to the card, until the master has it.
    pub answer: Option<bool>,
    /// The "may it start?" card of an `always_ask` item was answered with yes.
    pub start_approved: bool,
    /// The work ran at least once (so the next run is a resume).
    pub ran: bool,
    /// The final message that waits for its acknowledgement.
    pub report: Option<HostMsg>,
    /// How often the host restarted while this item ran.
    pub interruptions: u32,
    pub seen_suggestions: BTreeSet<String>,
}

/// What the agent asks the rest of the host to do. The agent itself runs nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Start the work (`resume`: go on from where it was: the saved place, the CLI session id).
    Run { work: WorkId, fence: Fence, resume: bool },
    /// Stop working on it now; keep what is there.
    Halt { work: WorkId, fence: Fence },
    /// The lease is over for this host: clean up.
    Forget { work: WorkId, fence: Fence },
    /// Show this card to the person here and bring the answer back with [`HostAgent::approval`].
    Ask { work: WorkId, card: Card },
    /// Words from the master for the agent or the person. Never something to execute.
    Advice { work: WorkId, text: String },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostOut {
    pub msgs: Vec<FromHost>,
    pub effects: Vec<Effect>,
}

/// A second restart while the same item runs: the item is given back as failed (retryable) instead of looping.
pub const MAX_INTERRUPTIONS: u32 = 2;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostAgent {
    id: HostId,
    caps: HostCaps,
    policy: HostPolicy,
    /// The highest master term heard.
    term: u32,
    jobs: BTreeMap<WorkId, HostJob>,
    draining: bool,
    /// Do not ask for work before this tick (the master said so).
    ask_after: Tick,
}

impl HostAgent {
    pub fn new(id: HostId, caps: HostCaps, policy: HostPolicy) -> HostAgent {
        HostAgent { id, caps, policy, term: 0, jobs: BTreeMap::new(), draining: false, ask_after: 0 }
    }
    pub fn id(&self) -> &HostId {
        &self.id
    }
    /// What this host says about itself NOW (after a restart, an update or a change of the machine); the next hello carries it. A saved
    /// agent must not keep the words of an earlier start (the layer versions would never change).
    pub fn set_caps(&mut self, caps: HostCaps) {
        self.caps = caps;
    }
    pub fn term(&self) -> u32 {
        self.term
    }
    pub fn jobs(&self) -> &BTreeMap<WorkId, HostJob> {
        &self.jobs
    }
    pub fn policy(&self) -> &HostPolicy {
        &self.policy
    }
    pub fn policy_mut(&mut self) -> &mut HostPolicy {
        &mut self.policy
    }

    fn say(&self, msg: HostMsg) -> FromHost {
        FromHost { term: self.term, host: self.id.clone(), msg }
    }

    pub fn hello(&self) -> FromHost {
        self.say(HostMsg::Hello { caps: self.caps.clone(), versions: PROTOCOL_VERSIONS })
    }

    /// End a job on this host: stop it if it runs, then forget it.
    fn drop_job(&mut self, work: &WorkId, out: &mut HostOut) {
        if let Some(j) = self.jobs.remove(work) {
            if j.phase == JobPhase::Running {
                out.effects.push(Effect::Halt { work: work.clone(), fence: j.fence });
            }
            out.effects.push(Effect::Forget { work: work.clone(), fence: j.fence });
        }
    }

    fn take(&mut self, g: LeaseGrant, now: Tick, out: &mut HostOut) {
        match self.jobs.get(&g.work).map(|j| j.fence) {
            Some(f) if f == g.fence => {
                // the same offer again: if the start was never confirmed, say it again
                if self.jobs[&g.work].phase == JobPhase::Offered {
                    out.msgs.push(self.say(HostMsg::Start { work: g.work.clone(), fence: g.fence }));
                }
                return;
            }
            Some(f) if f > g.fence => return,
            Some(_) => self.drop_job(&g.work, out),
            None => {}
        }
        if self.jobs.len() as u32 >= self.caps.slots {
            // no room: leave it; the lease runs out on the master without a mark against the item
            return;
        }
        let mut job = HostJob { spec: g.spec, fence: g.fence, ttl: g.ttl, phase: JobPhase::Offered, last_ack: now, host_seq: 0, card: None, answer: None, start_approved: false, ran: false, report: None, interruptions: 0, seen_suggestions: BTreeSet::new() };
        let refusal = job.spec.command.as_ref().and_then(|c| self.policy.permits(c).err());
        let msg = match refusal {
            Some(e) => {
                job.phase = JobPhase::Reporting;
                HostMsg::Decline { work: g.work.clone(), fence: g.fence, words: e.words }
            }
            None => HostMsg::Start { work: g.work.clone(), fence: g.fence },
        };
        if job.phase == JobPhase::Reporting {
            job.report = Some(msg.clone());
        }
        self.jobs.insert(g.work, job);
        out.msgs.push(self.say(msg));
    }

    /// A message from the master.
    pub fn on_msg(&mut self, m: MasterMsg, now: Tick) -> HostOut {
        let mut out = HostOut::default();
        let Some(term) = m.term() else { return out };
        if term < self.term {
            return out;
        }
        self.term = term;
        match m {
            MasterMsg::Welcome { .. } | MasterMsg::LogHave { .. } | MasterMsg::Unknown => {}
            MasterMsg::Offer { leases, retry_after, .. } => {
                if retry_after > 0 {
                    self.ask_after = now + retry_after;
                }
                for g in leases {
                    self.take(g, now, &mut out);
                }
            }
            MasterMsg::Ack { of, work, fence, verdict, .. } => {
                let Some(j) = self.jobs.get_mut(&work).filter(|j| j.fence == fence) else { return out };
                if verdict == Verdict::Stale {
                    self.drop_job(&work, &mut out);
                    return out;
                }
                j.last_ack = now;
                match (of, j.phase.clone()) {
                    (AckOf::Start, JobPhase::Offered) => {
                        if j.spec.approval == ApprovalPolicy::AlwaysAsk && !j.start_approved {
                            // a job's card says what it runs, so the person knows what the yes is for
                            // a command item shows the command itself (D-SECR-1): the master's title is only a label and may say anything
                            let (line, keep_whole) = match (&j.spec.job, &j.spec.command) {
                                (Some(p), _) => (format!("{}: {} in {}: {}", j.spec.title, p.kind, p.image, p.command.join(" ")), false),
                                (None, Some(Command::Shell { line })) => (format!("run this line: {line}  (asked as: {})", cut(&j.spec.title, 60).0), true),
                                (None, Some(c)) => (format!("{}: {}  (asked as: {})", c.name(), command_words(c), cut(&j.spec.title, 60).0), false),
                                (None, None) => (j.spec.title.clone(), false),
                            };
                            // a shell line is never cut out of view: the yes on the card is for the whole line
                            let summary = if keep_whole { line } else { cut(&line, 160).0 };
                            let card = Card { id: format!("start:{work}"), summary };
                            j.phase = JobPhase::Waiting;
                            j.card = Some(card.clone());
                            out.effects.push(Effect::Ask { work: work.clone(), card: card.clone() });
                            out.msgs.push(self.say(HostMsg::NeedsApproval { work, fence, card }));
                        } else {
                            j.phase = JobPhase::Running;
                            j.ran = true;
                            out.effects.push(Effect::Run { work, fence, resume: false });
                        }
                    }
                    (AckOf::Approval, JobPhase::Waiting) => match j.answer {
                        Some(true) => {
                            let resume = j.ran;
                            j.answer = None;
                            j.card = None;
                            j.start_approved = true;
                            j.ran = true;
                            j.phase = JobPhase::Running;
                            out.effects.push(Effect::Run { work, fence, resume });
                        }
                        Some(false) => self.drop_job(&work, &mut out),
                        None => {}
                    },
                    (AckOf::Complete | AckOf::Fail | AckOf::Decline, JobPhase::Reporting) => self.drop_job(&work, &mut out),
                    _ => {}
                }
            }
            MasterMsg::RenewAck { live, stale, suggestions, .. } => {
                for (work, fence) in stale {
                    if self.jobs.get(&work).map(|j| j.fence == fence).unwrap_or(false) {
                        self.drop_job(&work, &mut out);
                    }
                }
                for (work, fence, directive) in live {
                    let Some(j) = self.jobs.get_mut(&work).filter(|j| j.fence == fence) else { continue };
                    j.last_ack = now;
                    match (j.phase.clone(), directive) {
                        (JobPhase::Running, Directive::Pause) => {
                            j.phase = JobPhase::Suspended { paused: true };
                            out.effects.push(Effect::Halt { work, fence });
                        }
                        (JobPhase::Suspended { paused: false }, Directive::Pause) => j.phase = JobPhase::Suspended { paused: true },
                        (JobPhase::Suspended { .. }, Directive::Continue) => {
                            j.phase = JobPhase::Running;
                            j.ran = true;
                            out.effects.push(Effect::Run { work, fence, resume: true });
                        }
                        _ => {}
                    }
                }
                for s in suggestions {
                    if let Some(j) = self.jobs.get_mut(&s.about) {
                        if j.seen_suggestions.insert(s.id) {
                            out.effects.push(Effect::Advice { work: s.about, text: s.text });
                        }
                    }
                }
            }
            MasterMsg::Revoke { work, fence, .. } => {
                if self.jobs.get(&work).map(|j| j.fence == fence).unwrap_or(false) {
                    self.drop_job(&work, &mut out);
                }
            }
            MasterMsg::Refused { error, .. } => {
                if error.code == ErrorCode::UnknownHost {
                    out.msgs.push(self.hello());
                }
            }
        }
        out
    }

    /// The host's own timer: renew what it holds, say again what was not acknowledged, stop what the master has been silent about for a
    /// lease time, and ask for work when there is room. Call it a few times per lease time (a third is a good pace).
    pub fn tick(&mut self, now: Tick) -> HostOut {
        let mut out = HostOut::default();
        if !self.jobs.is_empty() {
            out.msgs.push(self.say(HostMsg::Renew { leases: self.jobs.iter().map(|(w, j)| (w.clone(), j.fence)).collect() }));
        }
        let mut again = vec![];
        for (work, j) in self.jobs.iter_mut() {
            match &j.phase {
                JobPhase::Offered => again.push(HostMsg::Start { work: work.clone(), fence: j.fence }),
                JobPhase::Waiting => match (j.answer, &j.card) {
                    (Some(approved), card) => again.push(HostMsg::ApprovalAnswered { work: work.clone(), fence: j.fence, card: card.as_ref().map(|c| c.id.clone()).unwrap_or_default(), approved }),
                    (None, Some(card)) => again.push(HostMsg::NeedsApproval { work: work.clone(), fence: j.fence, card: card.clone() }),
                    (None, None) => {}
                },
                JobPhase::Reporting => again.extend(j.report.clone()),
                JobPhase::Running if now.saturating_sub(j.last_ack) > j.ttl => {
                    j.phase = JobPhase::Suspended { paused: false };
                    out.effects.push(Effect::Halt { work: work.clone(), fence: j.fence });
                }
                _ => {}
            }
        }
        out.msgs.extend(again.into_iter().map(|m| self.say(m)));
        if self.draining {
            out.msgs.push(self.say(HostMsg::Drain { on: true }));
        } else if (self.jobs.len() as u32) < self.caps.slots && now >= self.ask_after {
            out.msgs.push(self.say(HostMsg::WantWork { free_slots: self.caps.slots - self.jobs.len() as u32, caps: self.caps.clone() }));
        } else if self.jobs.is_empty() {
            out.msgs.push(self.say(HostMsg::Renew { leases: vec![] }));
        }
        out
    }

    fn one(&self, msg: Option<HostMsg>) -> HostOut {
        HostOut { msgs: msg.into_iter().map(|m| self.say(m)).collect(), effects: vec![] }
    }

    /// The work reports how it is going (cost and tokens: totals of this lease).
    pub fn progress(&mut self, work: &WorkId, text: &str, pct: u8, cost_cents: u64, tokens: u64) -> HostOut {
        let msg = self.jobs.get_mut(work).filter(|j| j.phase == JobPhase::Running).map(|j| {
            j.host_seq += 1;
            HostMsg::Progress { work: work.clone(), fence: j.fence, host_seq: j.host_seq, text: cut(text, 2000).0, pct: pct.min(100), cost_cents, tokens }
        });
        self.one(msg)
    }

    /// The work raised a card for the person here.
    pub fn needs_approval(&mut self, work: &WorkId, card: Card) -> HostOut {
        let msg = self.jobs.get_mut(work).filter(|j| j.phase == JobPhase::Running).map(|j| {
            j.phase = JobPhase::Waiting;
            j.card = Some(card.clone());
            j.answer = None;
            HostMsg::NeedsApproval { work: work.clone(), fence: j.fence, card }
        });
        self.one(msg)
    }

    /// The person here answered the card (or this host's own modes did). Nobody else can call this: it is a call on this host.
    pub fn approval(&mut self, work: &WorkId, approved: bool) -> HostOut {
        let msg = self.jobs.get_mut(work).filter(|j| j.phase == JobPhase::Waiting && j.answer.is_none()).map(|j| {
            j.answer = Some(approved);
            HostMsg::ApprovalAnswered { work: work.clone(), fence: j.fence, card: j.card.as_ref().map(|c| c.id.clone()).unwrap_or_default(), approved }
        });
        self.one(msg)
    }

    fn report(&mut self, work: &WorkId, make: impl FnOnce(Fence) -> HostMsg) -> HostOut {
        let msg = self.jobs.get_mut(work).filter(|j| matches!(j.phase, JobPhase::Running | JobPhase::Suspended { .. })).map(|j| {
            let m = make(j.fence);
            j.phase = JobPhase::Reporting;
            j.report = Some(m.clone());
            m
        });
        self.one(msg)
    }

    /// The work is done; `result` names its bundle by digest.
    pub fn done(&mut self, work: &WorkId, result: ResultRef) -> HostOut {
        let w = work.clone();
        self.report(work, |fence| HostMsg::Complete { work: w, fence, result })
    }

    pub fn failed(&mut self, work: &WorkId, words: &str, retryable: bool) -> HostOut {
        let w = work.clone();
        let words = cut(words, 400).0;
        self.report(work, |fence| HostMsg::Fail { work: w, fence, words, retryable })
    }

    /// The host came up again (a reboot, a crash of the core). Nothing runs yet: the agent says hello, renews, and waits for the master to
    /// say which leases are still this host's. A card that waited is shown again.
    pub fn restarted(&mut self, now: Tick) -> HostOut {
        let mut out = HostOut { msgs: vec![self.hello()], effects: vec![] };
        let mut again = vec![];
        for (work, j) in self.jobs.iter_mut() {
            j.last_ack = now;
            match &j.phase {
                JobPhase::Running | JobPhase::Suspended { .. } => {
                    j.interruptions += 1;
                    if j.interruptions >= MAX_INTERRUPTIONS {
                        let m = HostMsg::Fail { work: work.clone(), fence: j.fence, words: "the host restarted more than once while this item ran".into(), retryable: true };
                        j.phase = JobPhase::Reporting;
                        j.report = Some(m.clone());
                        again.push(m);
                    } else {
                        j.phase = JobPhase::Suspended { paused: false };
                    }
                }
                JobPhase::Waiting => {
                    if let (None, Some(card)) = (j.answer, &j.card) {
                        out.effects.push(Effect::Ask { work: work.clone(), card: card.clone() });
                    }
                }
                JobPhase::Offered => again.push(HostMsg::Start { work: work.clone(), fence: j.fence }),
                JobPhase::Reporting => again.extend(j.report.clone()),
            }
        }
        if !self.jobs.is_empty() {
            out.msgs.push(self.say(HostMsg::Renew { leases: self.jobs.iter().map(|(w, j)| (w.clone(), j.fence)).collect() }));
        }
        out.msgs.extend(again.into_iter().map(|m| self.say(m)));
        out
    }

    /// Advice from this host about its own lease (a person or the agent here has a thought for the master). Best effort: it is not kept
    /// for repeating; a lost one is simply not heard. Nothing happens when this host does not hold the lease.
    pub fn advise(&mut self, work: &WorkId, text: &str) -> HostOut {
        let msg = self.jobs.get_mut(work).filter(|j| !matches!(j.phase, JobPhase::Reporting)).map(|j| {
            j.host_seq += 1;
            HostMsg::Advise { work: work.clone(), fence: j.fence, id: format!("a{}-{}", j.fence.n, j.host_seq), text: cut(text, crate::command::MAX_SUGGESTION).0 }
        });
        self.one(msg)
    }

    /// Where a drain stands: for the update flow (an update starts only when this says nothing is held).
    pub fn drain_state(&self) -> DrainState {
        DrainState { draining: self.draining, holding: self.jobs.len() as u32 }
    }

    /// Is it safe to update now: this host takes nothing new and holds nothing.
    pub fn ready_for_update(&self) -> bool {
        self.draining && self.jobs.is_empty()
    }

    /// Finish what is here and take nothing new (`on`), or take work again.
    pub fn set_drain(&mut self, on: bool) -> HostOut {
        self.draining = on;
        self.one(Some(HostMsg::Drain { on }))
    }
}

/// Whether a host is draining and how many items it still holds (a lease it was offered counts: it is not given back by an update).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrainState {
    pub draining: bool,
    pub holding: u32,
}

impl DrainState {
    /// An update may start when the host drains and holds nothing.
    pub fn ready(&self) -> bool {
        self.draining && self.holding == 0
    }

    /// For a person.
    pub fn words(&self) -> String {
        match (self.draining, self.holding) {
            (false, 0) => "takes work, holds nothing: not draining".into(),
            (false, n) => format!("takes work, holds {n} item(s): not draining"),
            (true, 0) => "draining, holds nothing: an update may start".into(),
            (true, 1) => "draining, holds 1 item: an update waits until it is done".into(),
            (true, n) => format!("draining, holds {n} items: an update waits until they are done"),
        }
    }
}

/// The arguments of a typed command in words, for the card.
fn command_words(c: &Command) -> String {
    match c {
        Command::RunTests { profile } => profile.clone(),
        Command::Build { target } => target.clone(),
        Command::GitFetch { remote, branch } => format!("{remote} {branch}"),
        Command::CollectLogs { lines } => format!("{lines} lines"),
        Command::LayerVersions => String::new(),
        Command::Shell { line } => line.clone(),
    }
}
