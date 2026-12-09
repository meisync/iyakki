//! The host side of fleet work, on this computer (F-FLEET-25; docs/development/FLEET-WORK-DESIGN.md section 3 and 6).
//!
//! [`WorkHostSvc`] holds the model's `HostAgent`, saved to a file after every change (the host's own small ledger: after a reboot it knows which
//! leases it held and which results the master has not acknowledged, and runs nothing until the master says the lease is still its own). The
//! agent runs nothing itself; what it asks for comes back as effects and goes to a [`WorkExecutor`] (the task machinery of `fleet_work.rs`, or a
//! fake in tests).
//!
//! * **The master cannot grant anything here.** No message carries an approval or a capability. A card (the start card of an item that must ask,
//!   or one the running work raised) is answered only by a call on this computer ([`Hub::work_card_answer`]).
//! * **What this computer takes** is the person's own accept setting, read through [`WorkGate`] at the moment an offer arrives: `Never` declines
//!   every lease in words; `Ask` makes a start card of every lease; `Direct` (the setting Members and the master is trusted, or this is a trusted
//!   developer computer) starts at once. Pulling (`want_work`) is only done under `Direct` (decision 6 of ALPHA-8-DECISIONS.md).
//! * **Time** is this computer's own steady counter; the master's clock is never read.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use iyakki_work_model::command::{bound_output, LISTABLE};
use iyakki_work_model::*;
use iyakki_work_model::{Config, Record};
use serde_json::{json, Value};

use super::*;

/// What this computer's person has chosen about taking work from the master.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkGate {
    /// Decline every lease, in words.
    Never,
    /// Every lease first shows a start card here.
    Ask,
    /// Start at once; ask the master for work.
    Direct,
}

/// What the running work tells the host (the executor's side of the report).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExecEvent {
    Progress { work: WorkId, text: String, pct: u8, cost_cents: u64, tokens: u64 },
    Card { work: WorkId, card: Card },
    Done { work: WorkId, result: ResultRef },
    Failed { work: WorkId, words: String, retryable: bool },
}

/// What runs a lease on this computer. The agent decides when; the executor does the work through the task machinery under this computer's own
/// approvals and allow-lists.
pub trait WorkExecutor: Send + Sync {
    /// Start the work of the lease (`resume`: go on from where it was).
    fn run(&self, work: &WorkId, spec: &WorkSpec, fence: Fence, resume: bool) -> Result<(), String>;
    /// Stop working now; keep what is there.
    fn halt(&self, work: &WorkId, fence: Fence);
    /// The lease is over for this host: clean up.
    fn forget(&self, work: &WorkId, fence: Fence);
    /// Words from the master for the person here. Never something to execute.
    fn advice(&self, work: &WorkId, text: &str);
    /// What happened since the last call.
    fn poll(&self) -> Vec<ExecEvent>;
    /// The log of a finished job whose bytes the master has not got yet (F-FLEET-39); `None`: nothing to send.
    fn log_of(&self, _work: &WorkId) -> Option<String> {
        None
    }
    /// The master acknowledged the result of this item with this fence: remember it with the kept log (F-FLEET-45).
    fn log_fence(&self, _work: &WorkId, _fence: Fence) {}
    /// The kept logs whose result the master acknowledged, to be offered again after a restart (F-FLEET-45).
    fn log_offers(&self) -> Vec<(WorkId, Fence)> {
        vec![]
    }
    /// The master holds the whole log: forget the copy.
    fn log_sent(&self, _work: &WorkId) {}
}

/// One lease as the person on this computer sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobView {
    pub work: WorkId,
    pub title: String,
    pub fence: Fence,
    pub phase: String,
    /// The card that waits for the person here, if any (id and one line).
    pub card: Option<Card>,
}

pub struct WorkHostSvc {
    agent: Mutex<HostAgent>,
    path: PathBuf,
    exec: Arc<dyn WorkExecutor>,
    gate: Arc<dyn Fn() -> WorkGate + Send + Sync>,
    elapsed: Arc<dyn Fn() -> u64 + Send + Sync>,
    /// The fleet and the member id of this computer's master.
    pub(super) master: (String, String),
    /// The first tick says hello (after a restart: and renews what was held).
    first: Mutex<bool>,
    /// The kept logs were offered again after this start (F-FLEET-45).
    logs_offered: Mutex<bool>,
    saved_before: bool,
    /// Audit lines the service made (`work.command.*`); the hub writes them after each call.
    audits: Mutex<Vec<(String, String)>>,
    /// Advice the master gave for the person here, newest last (at most [`MAX_ADVICE`]).
    advice: Mutex<Vec<(WorkId, String)>>,
}

const MAX_ADVICE: usize = 64;

impl WorkHostSvc {
    /// Load the saved agent, or make a new one.
    pub fn open(dir: &Path, id: HostId, caps: HostCaps, master: (String, String), exec: Arc<dyn WorkExecutor>, gate: Arc<dyn Fn() -> WorkGate + Send + Sync>, elapsed: Arc<dyn Fn() -> u64 + Send + Sync>) -> Result<WorkHostSvc, String> {
        let path = dir.join("work_host.json");
        let (agent, saved_before) = match std::fs::read_to_string(&path) {
            Ok(t) => {
                let mut a = serde_json::from_str::<HostAgent>(&t).map_err(|e| format!("the saved work state of this computer is damaged: {e}"))?;
                // the machine may have changed since the state was saved (an update changes the layer versions): say what is true now
                a.set_caps(caps);
                (a, true)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (HostAgent::new(id, caps, HostPolicy::default()), false),
            Err(e) => return Err(format!("could not read the saved work state: {e}")),
        };
        let svc = WorkHostSvc { agent: Mutex::new(agent), path, exec, gate, elapsed, master, first: Mutex::new(true), logs_offered: Mutex::new(false), saved_before, audits: Mutex::new(vec![]), advice: Mutex::new(vec![]) };
        if !saved_before {
            svc.save(&lock(&svc.agent))?;
        }
        Ok(svc)
    }

    pub(super) fn log_of(&self, work: &WorkId) -> Option<String> {
        self.exec.log_of(work)
    }

    pub(super) fn log_sent(&self, work: &WorkId) {
        self.exec.log_sent(work)
    }

    pub(super) fn log_fence(&self, work: &WorkId, fence: Fence) {
        self.exec.log_fence(work, fence)
    }

    /// The kept logs to offer again, once per start of this service (F-FLEET-45); empty after that.
    pub(super) fn take_log_offers(&self) -> Vec<(WorkId, Fence)> {
        if std::mem::replace(&mut *lock(&self.logs_offered), true) {
            return vec![];
        }
        self.exec.log_offers()
    }

    /// A message of this host to its master.
    pub(super) fn say(&self, msg: HostMsg) -> FromHost {
        let a = lock(&self.agent);
        FromHost { term: a.term(), host: a.id().clone(), msg }
    }

    fn now(&self) -> Tick {
        (self.elapsed)()
    }

    fn save(&self, a: &HostAgent) -> Result<(), String> {
        write_private(&self.path, &serde_json::to_string(a).map_err(|e| e.to_string())?)
    }

    /// Let the executor act on what the agent asked for, save, and hand back the messages to send. A lease the executor could not start is
    /// given back as a retryable failure with the reason in words.
    fn apply(&self, a: &mut HostAgent, out: HostOut) -> Result<Vec<FromHost>, String> {
        let mut msgs = out.msgs;
        let mut effects = out.effects;
        let mut rounds = 0;
        while !effects.is_empty() && rounds < 8 {
            rounds += 1;
            let mut failed = vec![];
            for e in std::mem::take(&mut effects) {
                match e {
                    Effect::Run { work, fence, resume } => {
                        let Some(spec) = a.jobs().get(&work).map(|j| j.spec.clone()) else { continue };
                        if let Err(why) = self.exec.run(&work, &spec, fence, resume) {
                            failed.push((work, why));
                        }
                    }
                    Effect::Halt { work, fence } => self.exec.halt(&work, fence),
                    Effect::Forget { work, fence } => self.exec.forget(&work, fence),
                    Effect::Ask { .. } => {}
                    Effect::Advice { work, text } => {
                        let mut adv = lock(&self.advice);
                        adv.push((work.clone(), text.clone()));
                        let n = adv.len();
                        if n > MAX_ADVICE {
                            adv.drain(..n - MAX_ADVICE);
                        }
                        drop(adv);
                        self.exec.advice(&work, &text)
                    }
                }
            }
            for (work, why) in failed {
                let o = a.failed(&work, &why, true);
                msgs.extend(o.msgs);
                effects.extend(o.effects);
            }
        }
        self.save(a)?;
        Ok(msgs)
    }

    /// The first call says hello; later ones renew, repeat what was not acknowledged, take what the executor reports, and ask for work when
    /// there is room and this computer's person chose to take work without asking.
    pub fn tick(&self) -> Result<Vec<FromHost>, String> {
        let now = self.now();
        let mut a = lock(&self.agent);
        let mut msgs = vec![];
        let mut effects = vec![];
        let first = std::mem::replace(&mut *lock(&self.first), false);
        if first {
            let o = if self.saved_before { a.restarted(now) } else { HostOut { msgs: vec![a.hello()], effects: vec![] } };
            msgs.extend(o.msgs);
            effects.extend(o.effects);
        }
        for ev in self.exec.poll() {
            let ev = self.bounded(&a, ev);
            let o = match ev {
                ExecEvent::Progress { work, text, pct, cost_cents, tokens } => a.progress(&work, &text, pct, cost_cents, tokens),
                ExecEvent::Card { work, card } => a.needs_approval(&work, card),
                ExecEvent::Done { work, result } => a.done(&work, result),
                ExecEvent::Failed { work, words, retryable } => a.failed(&work, &words, retryable),
            };
            msgs.extend(o.msgs);
            effects.extend(o.effects);
        }
        let pull = (self.gate)() == WorkGate::Direct;
        let o = a.tick(now);
        msgs.extend(o.msgs.into_iter().filter(|m| pull || !matches!(m.msg, HostMsg::WantWork { .. })));
        effects.extend(o.effects);
        self.apply(&mut a, HostOut { msgs, effects })
    }

    /// What a command printed is cut and scrubbed before it travels: the item is a command item when its spec says so.
    fn bounded(&self, a: &HostAgent, ev: ExecEvent) -> ExecEvent {
        let is_cmd = |w: &WorkId| a.jobs().get(w).is_some_and(|j| j.spec.command.is_some());
        match ev {
            ExecEvent::Progress { work, text, pct, cost_cents, tokens } if is_cmd(&work) => ExecEvent::Progress { text: bound_output(&text, 4, 190), work, pct, cost_cents, tokens },
            ExecEvent::Done { work, mut result } if is_cmd(&work) => {
                result.summary = bound_output(&result.summary, 8, 380);
                ExecEvent::Done { work, result }
            }
            ExecEvent::Failed { work, words, retryable } if is_cmd(&work) => ExecEvent::Failed { words: bound_output(&words, 6, 380), work, retryable },
            other => other,
        }
    }

    /// The audit lines made since the last call.
    pub fn take_audits(&self) -> Vec<(String, String)> {
        std::mem::take(&mut *lock(&self.audits))
    }

    /// This computer's list of commands other members may ask it to run, and the shell switch.
    pub fn policy(&self) -> HostPolicy {
        lock(&self.agent).policy().clone()
    }

    /// Put a command name on the list or take it off. `shell` is never listable, and an unknown name is refused.
    pub fn set_allowed(&self, name: &str, on: bool) -> Result<(), String> {
        if name == "shell" {
            return Err("shell lines are never on the list: each one asks the person here, and only where shell lines from the fleet are switched on".into());
        }
        if !LISTABLE.contains(&name) {
            return Err(format!("no command is called {name:?}; the names are {}", LISTABLE.join(", ")));
        }
        let mut a = lock(&self.agent);
        if on {
            a.policy_mut().allowed.insert(name.to_string());
        } else {
            a.policy_mut().allowed.remove(name);
        }
        self.save(&a)
    }

    pub fn set_shell_scope(&self, on: bool) -> Result<(), String> {
        let mut a = lock(&self.agent);
        a.policy_mut().shell_scope = on;
        self.save(&a)
    }

    /// Advice from the person or agent here about a lease this computer holds.
    pub fn advise(&self, work: &WorkId, text: &str) -> Result<Vec<FromHost>, String> {
        let mut a = lock(&self.agent);
        let o = a.advise(work, text);
        if o.msgs.is_empty() {
            return Err("this computer holds no lease for that work".into());
        }
        self.apply(&mut a, o)
    }

    /// The advice the master gave, as the person here reads it.
    pub fn advice(&self) -> Vec<(WorkId, String)> {
        lock(&self.advice).clone()
    }

    /// A message from the master (its term is already checked by the caller).
    pub fn on_master(&self, m: MasterMsg) -> Result<Vec<FromHost>, String> {
        let now = self.now();
        let mut a = lock(&self.agent);
        let mut declines = vec![];
        let m = match m {
            MasterMsg::Offer { term, leases, retry_after } => {
                let gate = (self.gate)();
                let mut keep = vec![];
                for mut g in leases {
                    if let Some(c) = g.spec.command.clone() {
                        // a shell line asks the person here every time, whatever this computer's accept setting is
                        if matches!(c, Command::Shell { .. }) {
                            g.spec.approval = ApprovalPolicy::AlwaysAsk;
                        }
                        let id = g.work.0.clone();
                        let line = match a.policy().permits(&c) {
                            Ok(()) => ("work.command.allowed".to_string(), format!("id={id} name={}", c.name())),
                            Err(e) => ("work.command.refused".to_string(), format!("id={id} name={} why={}", c.name(), format!("{:?}", e.code).to_lowercase())),
                        };
                        lock(&self.audits).push(line);
                    }
                    // a job asks the person here every time: trust in the master or the dev switch never skips this card (F-FLEET-18)
                    if g.spec.kind == WorkKind::Job {
                        g.spec.approval = ApprovalPolicy::AlwaysAsk;
                    }
                    match gate {
                        WorkGate::Never => declines.push(FromHost { term: a.term().max(term), host: a.id().clone(), msg: HostMsg::Decline { work: g.work.clone(), fence: g.fence, words: "this computer does not take work from other members".into() } }),
                        WorkGate::Ask => {
                            // the person here is asked before it starts; the item's own word is never lowered
                            g.spec.approval = ApprovalPolicy::AlwaysAsk;
                            keep.push(g);
                        }
                        WorkGate::Direct => keep.push(g),
                    }
                }
                MasterMsg::Offer { term, leases: keep, retry_after }
            }
            other => other,
        };
        let o = a.on_msg(m, now);
        let mut msgs = self.apply(&mut a, o)?;
        msgs.extend(declines);
        Ok(msgs)
    }

    /// The person here answers a card. Nobody else can: this is a call on this computer.
    pub fn answer_card(&self, work: &WorkId, approved: bool) -> Result<Vec<FromHost>, String> {
        let mut a = lock(&self.agent);
        if !a.jobs().get(work).is_some_and(|j| j.phase == JobPhase::Waiting && j.answer.is_none()) {
            return Err("no card waits for that work here".into());
        }
        let o = a.approval(work, approved);
        self.apply(&mut a, o)
    }

    pub fn set_drain(&self, on: bool) -> Result<Vec<FromHost>, String> {
        let mut a = lock(&self.agent);
        let o = a.set_drain(on);
        self.apply(&mut a, o)
    }

    pub fn drain_state(&self) -> DrainState {
        lock(&self.agent).drain_state()
    }

    pub fn jobs(&self) -> Vec<JobView> {
        let a = lock(&self.agent);
        a.jobs()
            .iter()
            .map(|(w, j)| JobView { work: w.clone(), title: j.spec.title.clone(), fence: j.fence, phase: format!("{:?}", j.phase).to_lowercase(), card: if j.phase == JobPhase::Waiting && j.answer.is_none() { j.card.clone() } else { None } })
            .collect()
    }

    pub fn term(&self) -> u32 {
        lock(&self.agent).term()
    }
}

// ---------------------------------------------------------------------------------------------- the hub's side

impl Hub {
    /// This computer takes work from the master `master` (a member's name or id) of `fleet`. State is kept in the hub's folder.
    pub fn work_host_start(&self, fleet: &str, master: &str, caps: HostCaps, exec: Arc<dyn WorkExecutor>, gate: Arc<dyn Fn() -> WorkGate + Send + Sync>, elapsed: Arc<dyn Fn() -> u64 + Send + Sync>) -> Result<(), String> {
        let (fid, me, mid) = {
            let i = lock(&self.inner);
            let f = Self::pick(&i, fleet)?;
            let m = f.rec.find(master)?.clone();
            (f.rec.fleet.clone(), i.keys.public().sign, m.id)
        };
        if mid == me {
            return Err("that is this computer: it cannot be its own host".into());
        }
        let svc = WorkHostSvc::open(&self.fd(), host_id_of(&me), caps, (fid.clone(), mid.clone()), exec, gate, elapsed)?;
        *lock(&self.work_host) = Some(Arc::new(svc));
        self.audit("work.host.start", &format!("fleet={} master={}", short_id(&fid), fingerprint(&mid)));
        Ok(())
    }

    pub fn work_host_stop(&self) {
        if lock(&self.work_host).take().is_some() {
            self.audit("work.host.stop", "");
        }
    }

    pub(super) fn host_svc(&self) -> Result<Arc<WorkHostSvc>, String> {
        lock(&self.work_host).clone().ok_or_else(|| "this computer does not take work from a master".to_string())
    }

    /// One call to the master: the messages go out sealed, each answer is opened and handed to the agent, and what it says back goes out
    /// again (a few rounds at most).
    pub(super) fn work_flush(&self, mut msgs: Vec<FromHost>) -> Result<(), String> {
        let svc = self.host_svc()?;
        let mut last_err = None;
        for _ in 0..6 {
            if msgs.is_empty() {
                break;
            }
            let mut next = vec![];
            for m in std::mem::take(&mut msgs) {
                match self.work_call(&svc, &m) {
                    Ok(answers) => {
                        for a in answers {
                            if a.term().is_some_and(|t| t > super::work_master::FIXED_TERM) {
                                self.audit("work.refused", "a master message of another term");
                                continue;
                            }
                            let sent = if let MasterMsg::Ack { of: AckOf::Complete, work, fence, verdict: Verdict::Accepted | Verdict::Duplicate, .. } = &a { Some((work.clone(), *fence)) } else { None };
                            let o = svc.on_master(a);
                            self.work_drain_audits(&svc);
                            next.extend(o?);
                            // the result is the master's now: the bytes of a job's log follow (F-FLEET-39)
                            if let Some((work, fence)) = sent {
                                svc.log_fence(&work, fence);
                                self.work_send_log(&svc, &work, fence);
                            }
                        }
                    }
                    Err(e) => last_err = Some(e),
                }
            }
            msgs = next;
        }
        match last_err {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    pub(super) fn work_call(&self, svc: &WorkHostSvc, m: &FromHost) -> Result<Vec<MasterMsg>, String> {
        let v = self.master_call(svc, "work", "work_reply", &serde_json::to_value(m).map_err(|e| e.to_string())?)?;
        serde_json::from_value(v["msgs"].clone()).map_err(|e| format!("an answer this version does not read: {e}"))
    }

    /// One sealed call to the master of this host's work: `kind` is the message, `reply_label` the label its answer is sealed under (the answer must
    /// open with the group key and belong to this request's nonce). Returns the opened answer.
    pub(super) fn master_call(&self, svc: &WorkHostSvc, kind: &str, reply_label: &str, plain: &Value) -> Result<Value, String> {
        let (fleet, master) = &svc.master;
        let (addr, env, key, generation) = {
            let i = lock(&self.inner);
            let f = i.fleets.get(fleet).ok_or("that fleet is gone")?;
            let addr = f.peers.get(master).and_then(|p| p.addr.clone()).ok_or("this computer does not know where the master is yet (wait for its first heartbeat)")?;
            (addr, self.sealed(&i, fleet, kind, plain)?, f.key.clone(), f.rec.generation)
        };
        let r = self.send_to(&addr, &env)?;
        if !r.ok {
            return Err(r.error);
        }
        let sealed = r.body["sealed"].as_str().ok_or("the answer was not sealed")?;
        let v: Value = key.open(fleet, reply_label, generation, sealed).ok().and_then(|b| serde_json::from_slice(&b).ok()).ok_or("the answer does not open with the group key")?;
        if v["re"].as_str() != Some(env.nonce.as_str()) {
            return Err("the answer does not belong to this request".into());
        }
        Ok(v)
    }

    /// The host's timer: call about every third of a lease time (10 seconds).
    pub fn work_host_tick(&self) -> Result<(), String> {
        let svc = self.host_svc()?;
        let msgs = svc.tick()?;
        let r = self.work_flush(msgs);
        // F-FLEET-45: after a start, the kept copies of logs whose result the master took are offered again (a restart between the result and the last chunk)
        for (work, fence) in svc.take_log_offers() {
            self.work_send_log(&svc, &work, fence);
        }
        r
    }

    /// The person here answers the card of a lease.
    pub fn work_card_answer(&self, work: &str, approved: bool) -> Result<(), String> {
        let svc = self.host_svc()?;
        let msgs = svc.answer_card(&WorkId::new(work), approved)?;
        self.audit("work.approval", &format!("id={work} approved={approved}"));
        self.work_flush(msgs)
    }

    fn work_drain_audits(&self, svc: &WorkHostSvc) {
        for (what, detail) in svc.take_audits() {
            self.audit(&what, &detail);
        }
    }

    /// This computer's list of commands other members may ask it to run (a setting of its person; the master cannot change it).
    pub fn work_policy(&self) -> Result<HostPolicy, String> {
        Ok(self.host_svc()?.policy())
    }

    pub fn work_policy_set(&self, name: &str, on: bool) -> Result<(), String> {
        self.host_svc()?.set_allowed(name, on)?;
        self.audit("work.policy", &format!("command={name} on={on}"));
        Ok(())
    }

    /// Shell lines from the fleet on or off on this computer. Every line still asks.
    pub fn work_shell_scope(&self, on: bool) -> Result<(), String> {
        self.host_svc()?.set_shell_scope(on)?;
        self.audit("work.policy", &format!("command=shell on={on}"));
        Ok(())
    }

    /// Advice from this computer about a lease it holds: the master records it and shows it. It changes nothing there.
    pub fn work_advise(&self, work: &str, text: &str) -> Result<(), String> {
        let svc = self.host_svc()?;
        let msgs = svc.advise(&WorkId::new(work), text)?;
        self.audit("work.advise", &format!("id={work} bytes={}", text.len()));
        self.work_flush(msgs)
    }

    /// The advice the master gave for the work here: (work, words).
    pub fn work_advice(&self) -> Result<Vec<(String, String)>, String> {
        Ok(self.host_svc()?.advice().into_iter().map(|(w, t)| (w.0, t)).collect())
    }

    pub fn work_jobs(&self) -> Result<Vec<JobView>, String> {
        Ok(self.host_svc()?.jobs())
    }

    pub fn work_host_drain(&self, on: bool) -> Result<(), String> {
        let svc = self.host_svc()?;
        let msgs = svc.set_drain(on)?;
        self.work_flush(msgs)
    }

    /// `work_down`: the master pushes messages (a revoke, a pinned offer). Only the member this computer takes work from is heard.
    pub(super) fn handle_work_down(&self, i: MutexGuard<'_, Inner>, env: &Env, fid: &str, plain: Value) -> Reply {
        drop(i);
        let Ok(svc) = self.host_svc() else { return Reply::err("this computer does not take work from a master") };
        if svc.master.0 != fid || svc.master.1 != env.from {
            self.audit("work.refused", &format!("from={} reason=not_my_master", fingerprint(&env.from)));
            return Reply::err("this computer does not take work from you");
        }
        let msgs: Vec<MasterMsg> = match serde_json::from_value(plain["msgs"].clone()) {
            Ok(m) => m,
            Err(e) => return Reply::err(&format!("not a work message this version reads: {e}")),
        };
        let mut out = vec![];
        for m in msgs {
            if m.term().is_some_and(|t| t > super::work_master::FIXED_TERM) {
                self.audit("work.refused", "a master message of another term");
                continue;
            }
            let got = svc.on_master(m);
            self.work_drain_audits(&svc);
            match got {
                Ok(o) => out.extend(o),
                Err(e) => return Reply::err(&e),
            }
        }
        let _ = json!({});
        match self.work_flush(out) {
            Ok(()) => Reply::ok("ok", Value::Null),
            Err(e) => Reply::err(&e),
        }
    }
}

// ---------------------------------------------------------------------------------------------- the task machinery's door

impl Hub {
    /// A lease of the kind `agent_task` becomes an accepted inbox item: the existing worker of `fleet_work.rs` starts it as a task of this
    /// computer's manager (under its own approvals and budgets), follows it and hands the branch back as a bundle. The work protocol has
    /// already asked the person (or the setting did), so the item is `accepted`.
    pub fn work_inbox_add(&self, fleet: &str, from: &str, body: AssignBody) -> Result<(), String> {
        body.check()?;
        let mut i = lock(&self.inner);
        let name = i.fleets.get(fleet).and_then(|f| f.rec.member(from)).map(|m| m.name.clone()).ok_or("the master is not a member of that fleet")?;
        if i.inbox.iter().any(|x| x.id == body.id) {
            return Ok(());
        }
        let item = InboxItem { id: body.id.clone(), fleet: fleet.into(), from: from.into(), from_name: name, body, state: "accepted".into(), at: self.now(), task: String::new(), detail: String::new(), answer: String::new() };
        i.inbox.push(item);
        self.save_misc(&i);
        drop(i);
        self.kick();
        Ok(())
    }

    /// `(state, detail, task)` of an inbox item.
    pub fn work_inbox_view(&self, id: &str) -> Option<(String, String, String)> {
        lock(&self.inner).inbox.iter().find(|x| x.id == id).map(|x| (x.state.clone(), x.detail.clone(), x.task.clone()))
    }

    /// The master's own list of the items it sent to members, so the hand-back of an `agent_task` (a bundle) is accepted as it is today.
    pub fn work_outbox_add(&self, fleet: &str, to_member: &str, body: AssignBody) -> Result<(), String> {
        let mut i = lock(&self.inner);
        let m = i.fleets.get(fleet).and_then(|f| f.rec.member(to_member)).cloned().ok_or("that member is not in the fleet")?;
        if let Some(o) = i.outbox.iter_mut().find(|o| o.id == body.id) {
            // an item offered again to another member (its first host went quiet): the hand-back is expected from the new one
            if o.to != m.id && !super::work::is_final(&o.state) {
                o.to = m.id.clone();
                o.to_name = m.name.clone();
                self.save_misc(&i);
            }
            return Ok(());
        }
        i.outbox.push(OutItem { id: body.id.clone(), fleet: fleet.into(), to: m.id.clone(), to_name: m.name.clone(), title: clean(&body.title, 120), state: "accepted".into(), at: self.now(), rows: body.rows.clone(), body: Some(body), detail: String::new(), head: String::new(), tests: String::new() });
        self.save_misc(&i);
        Ok(())
    }
}

impl Hub {
    /// What this computer's own accept setting says about work from `master` (a member id): `Never`, `Ask`, or `Direct` when the setting is
    /// Members and the master is trusted, or this computer is a trusted developer computer (`dev_trusted`, the person's switch).
    pub fn work_gate_for(&self, master: &str, dev_trusted: bool) -> WorkGate {
        let i = lock(&self.inner);
        match i.config.accept {
            Accept::Never => WorkGate::Never,
            _ if dev_trusted => WorkGate::Direct,
            Accept::Members if i.config.trusted.contains(master) => WorkGate::Direct,
            _ => WorkGate::Ask,
        }
    }

    /// The member id of `who` (a name, fingerprint or id) of `fleet`.
    pub fn work_member(&self, fleet: &str, who: &str) -> Result<String, String> {
        let i = lock(&self.inner);
        let f = Self::pick(&i, fleet)?;
        Ok(f.rec.find(who)?.id.clone())
    }

    /// `work_host_start` with the gate read from this computer's own accept setting at the moment an offer arrives.
    pub fn work_host_start_default(self: &Arc<Self>, fleet: &str, master_member: &str, caps: HostCaps, exec: Arc<dyn WorkExecutor>, elapsed: Arc<dyn Fn() -> u64 + Send + Sync>) -> Result<(), String> {
        let (weak, m) = (Arc::downgrade(self), master_member.to_string());
        let gate: Arc<dyn Fn() -> WorkGate + Send + Sync> = Arc::new(move || weak.upgrade().map(|h| h.work_gate_for(&m, h.dev_trusted())).unwrap_or(WorkGate::Never));
        self.work_host_start(fleet, master_member, caps, exec, gate, elapsed)
    }

    /// Give the master an item; with `member`, pinned to that member (an `agent_task` also becomes an entry of the outbox, so its hand-back
    /// bundle is accepted as today's hand-backs are).
    pub fn work_assign_to(&self, fleet: &str, mut spec: WorkSpec, member: Option<String>) -> Result<String, String> {
        if let Some(m) = &member {
            spec.pin = Some(host_id_of(m));
            if spec.kind == WorkKind::AgentTask {
                self.work_outbox_add(fleet, m, crate::fleet_work_exec::assign_body(&spec))?;
            }
        }
        self.work_assign(spec)
    }
}

// ------------------------------------------------------------------------------------------------ `fleet_assign` through the master

impl Hub {
    /// The hosts the work master of `fleet` knows (they said hello and are not gone): the members that speak the work protocol. A member on
    /// an older build never says hello, so it is not here and `fleet_assign` keeps sending it the old messages (docs/development/FLEET-WORK-API.md,
    /// section "Compatibility with the old fleet messages").
    pub fn work_known_hosts(&self, fleet: &str) -> Vec<String> {
        let Ok((mfleet, _)) = self.master_svc() else { return vec![] };
        if mfleet != fleet {
            return vec![];
        }
        let Ok(d) = self.work_digest(None) else { return vec![] };
        d.hosts.into_iter().filter(|h| !matches!(h.1, HostState::Gone)).map(|h| h.0 .0).collect()
    }

    /// Does the work master of `fleet` (this computer) know `member` as a host?
    pub fn work_member_speaks(&self, fleet: &str, member: &str) -> bool {
        self.work_known_hosts(fleet).contains(&host_id_of(member).0)
    }

    /// The old `assign` of a task, as a lease: a work item of kind `agent_task` pinned to `member`, made from the old assignment (its id is the
    /// item's idempotency key, so asking twice makes one item). Returns the item's id.
    pub fn work_route_task(&self, fleet: &str, member: &str, body: &AssignBody) -> Result<String, String> {
        let mut s = WorkSpec::simple(&format!("w-{}", body.id.chars().take(16).collect::<String>()));
        s.idem_key = IdemKey::new(&body.id);
        s.title = body.title.clone();
        s.goal = body.goal.clone();
        s.inputs.branch = body.base_branch.clone();
        s.inputs.base_commit = body.base_commit.clone();
        s.inputs.rows = body.rows.clone();
        s.inputs.context_digest = body.context_digest.clone();
        s.budget.max_tokens = body.budget_tokens;
        s.check().map_err(|e| e.words)?;
        self.work_assign_to(fleet, s, Some(member.to_string()))
    }

    /// The old fleet job, as a lease of kind `job`: pinned to `member`, or (none) to any host that lists the job runner and asks for work.
    pub fn work_route_job(&self, fleet: &str, member: Option<&str>, spec: &crate::fleet_job::JobSpec) -> Result<String, String> {
        let mut s = WorkSpec::simple(&format!("w-{}", spec.id.chars().take(16).collect::<String>()));
        s.idem_key = IdemKey::new(&spec.id);
        s.kind = WorkKind::Job;
        s.title = spec.title.clone();
        s.requires.tools = vec![work_boot::JOB_RUNNER_TOOL.to_string()];
        s.requires.gpu = spec.gpu;
        s.job = Some(JobParams { kind: spec.kind.clone(), image: spec.image.clone(), command: spec.command.clone(), cpu_m: spec.cpu_m, mem_mb: spec.mem_mb, gpu: spec.gpu, timeout_s: spec.timeout_s, source: spec.source.clone(), source_sha256: spec.source_sha256.clone() });
        s.retry.max_attempts = 1;
        s.check().map_err(|e| e.words)?;
        self.work_assign_to(fleet, s, member.map(str::to_string))
    }
}
