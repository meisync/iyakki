//! The master of a fleet's work, on this computer (F-FLEET-25; docs/development/FLEET-WORK-DESIGN.md sections 3 and 4.4, API in FLEET-WORK-API.md).
//!
//! [`WorkMaster`] holds the model's `Master` over the ledger **file** (`iyakki_work_model::file`): every call that changes anything writes the new
//! records and `fsync`s them **before** the call returns the messages to send. A write that fails makes the master refuse everything after it
//! (the file is the truth: a restart replays it), never answer from memory it could not keep.
//!
//! * **Time** is the master's own monotonic ticks: the caller's `elapsed` (seconds since this process started) added to the last clock the
//!   ledger knew, so a restart never turns a clock back and no wall clock of another machine is ever compared.
//! * **The term** is fixed at 1 until F-FLEET-30 names it in the signed fleet record: a ledger of another term is refused at open, and a message
//!   that carries a term above 1 is dropped before the model sees it (the model believes the term it is given).
//! * **Hosts** are the fleet's members: [`host_id_of`] turns a member id into the model's `HostId`; the channel (signature, group key) has
//!   already said who sent a message, and the id in the message is replaced by the sender's own.
//!
//! The hub's side (the sealed `work` messages and the pushes) is the second half of this file.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use iyakki_work_model::file::LedgerFile;
use iyakki_work_model::*;
use iyakki_work_model::{Config, Record};
use serde_json::{json, Value};

use super::*;

/// The term every message must carry (or 0, a host that has not heard a master yet) until the term is a field of the fleet record.
pub const FIXED_TERM: u32 = 1;
/// The commands another member may be allowed to ask for, in the order the page shows them (`shell` is never on the list).
pub const COMMAND_NAMES: [&str; 5] = ["build", "collect_logs", "git_fetch", "layer_versions", "run_tests"];
/// The ledger is replaced by one snapshot when it holds more records than this.
const COMPACT_AT: usize = 20_000;

/// One item of the master in words for the Fleet page: its state, where it runs or ran, its progress and the layer versions that built it
/// (F-FLEET-40). Names and numbers only.
pub fn item_words(s: &WorkStatus, host: &str) -> String {
    let state = format!("{:?}", s.state).to_lowercase();
    let mut out = if s.state == ItemState::NeedsApproval { format!("waits for the person on {}", if host.is_empty() { "the host" } else { host }) } else if host.is_empty() { state } else { format!("{state} on {host}") };
    if s.paused {
        out.push_str(", paused");
    }
    if matches!(s.state, ItemState::Running | ItemState::Succeeded) {
        out.push_str(&format!(", {}%", s.pct));
    }
    if !s.built_under.is_empty() {
        out.push_str(&format!(", built under {}", s.built_under.join(", ")));
    }
    out.push('.');
    if !s.last_text.is_empty() {
        out.push(' ');
        out.push_str(&s.last_text);
    }
    out
}

/// What a host said it can take, in words.
pub fn caps_words(c: &HostCaps) -> String {
    let mut v = vec![format!("{} slots", c.slots)];
    if c.cpus > 0 {
        v.push(format!("{} processors", c.cpus));
    }
    if c.mem_mb > 0 {
        v.push(format!("{} MB memory", c.mem_mb));
    }
    if c.gpu {
        v.push("a GPU".into());
    }
    if !c.images.is_empty() {
        v.push(format!("{} images", c.images.len()));
    }
    if !c.tools.is_empty() {
        v.push(format!("tools {}", c.tools.join(", ")));
    }
    if !c.layers.is_empty() {
        v.push(format!("layers {}", c.layers.join(", ")));
    }
    v.join(", ")
}

/// The model's host id of a fleet member (its signing key): a name made of the first 40 hex digits.
pub fn host_id_of(member_id: &str) -> HostId {
    HostId::new(&format!("m:{}", member_id.get(..40).unwrap_or(member_id)))
}

struct Svc {
    master: Master,
    file: LedgerFile,
    /// How many of `master.ledger()` are in the file.
    written: usize,
    broken: Option<String>,
}

pub struct WorkMaster {
    inner: Mutex<Svc>,
    base: Tick,
    elapsed: Arc<dyn Fn() -> u64 + Send + Sync>,
    torn_tail: bool,
}

impl WorkMaster {
    /// Open (or start) the ledger at `path`. `elapsed` is a steady counter in seconds since this process started.
    pub fn open(path: &Path, cfg: Config, elapsed: Arc<dyn Fn() -> u64 + Send + Sync>) -> Result<WorkMaster, String> {
        let o = LedgerFile::open(path)?;
        let mut file = o.file;
        let (master, base) = if o.records.is_empty() {
            (Master::new(cfg, Limits::default(), FIXED_TERM, 0), 0)
        } else {
            let state = State::replay(&o.records).map_err(|e| e.words)?;
            if state.term != FIXED_TERM {
                return Err(format!("the work ledger is of master term {}; this program serves term {FIXED_TERM} until the master is named in the fleet record (F-FLEET-30)", state.term));
            }
            let base = state.clock;
            let written = o.records.len();
            let m = Master::recover(cfg, o.records, base + elapsed()).map_err(|e| e.words)?;
            let _ = written;
            (m, base)
        };
        let written = file.next_index() as usize;
        file.append(&master.ledger()[written..])?;
        let written = master.ledger().len();
        Ok(WorkMaster { inner: Mutex::new(Svc { master, file, written, broken: None }), base, elapsed, torn_tail: o.torn_tail })
    }

    /// The last record of the file was a torn write and was dropped when it was opened.
    pub fn torn_tail(&self) -> bool {
        self.torn_tail
    }

    fn now(&self) -> Tick {
        self.base + (self.elapsed)()
    }

    /// Run one call on the master, write what it recorded, and only then hand the result back.
    pub(super) fn run<T>(&self, f: impl FnOnce(&mut Master, Tick) -> T) -> Result<T, String> {
        let mut g = lock(&self.inner);
        if let Some(why) = &g.broken {
            return Err(format!("the work ledger is not usable ({why}): restart this computer's work service"));
        }
        let now = self.now();
        let out = f(&mut g.master, now);
        let inner = &mut *g;
        if inner.master.ledger().len() > COMPACT_AT {
            inner.master.compact();
            if let Err(e) = inner.file.rewrite(inner.master.ledger()) {
                inner.broken = Some(e.clone());
                return Err(e);
            }
            inner.written = inner.master.ledger().len();
        } else if inner.master.ledger().len() > inner.written {
            if let Err(e) = inner.file.append(&inner.master.ledger()[inner.written..]) {
                inner.broken = Some(e.clone());
                return Err(e);
            }
            inner.written = inner.master.ledger().len();
        }
        Ok(out)
    }

    /// One message from a host. A term above the fixed one is dropped without a word to the model.
    pub fn handle(&self, m: FromHost) -> Result<Vec<(HostId, MasterMsg)>, String> {
        if m.term > FIXED_TERM {
            return Err(format!("a work message of master term {}: this computer serves term {FIXED_TERM}", m.term));
        }
        self.run(|master, now| master.handle(m, now))
    }

    pub fn tick(&self) -> Result<Vec<(HostId, MasterMsg)>, String> {
        self.run(|m, now| m.tick(now))
    }

    pub fn assign(&self, spec: WorkSpec) -> Result<WorkResult<WorkId>, String> {
        self.run(|m, now| m.assign(spec, now))
    }

    pub fn cancel(&self, work: &WorkId) -> Result<WorkResult<Vec<(HostId, MasterMsg)>>, String> {
        self.run(|m, now| m.cancel(work, now))
    }

    pub fn suggest(&self, s: Suggestion) -> Result<WorkResult<()>, String> {
        self.run(|m, now| m.suggest(s, now))
    }

    pub fn suggestions(&self, work: &WorkId) -> Vec<Suggestion> {
        lock(&self.inner).master.suggestions(work)
    }

    pub fn host_trust(&self, host: &HostId, trust: Trust) -> Result<WorkResult<()>, String> {
        self.run(|m, now| m.host_trust(host, trust, now))
    }

    pub fn host_remove(&self, host: &HostId) -> Result<WorkResult<Vec<(HostId, MasterMsg)>>, String> {
        self.run(|m, now| m.host_remove(host, now))
    }

    pub fn status(&self, work: &WorkId) -> WorkResult<WorkStatus> {
        lock(&self.inner).master.status(work)
    }

    pub fn digest(&self, workspace: Option<&str>) -> WorkDigest {
        lock(&self.inner).master.digest(workspace)
    }

    pub fn watch(&self, cursor: u64, max: usize) -> Watch {
        lock(&self.inner).master.watch(cursor, max)
    }

    pub fn host_trust_of(&self, host: &HostId) -> Option<Trust> {
        lock(&self.inner).master.state().hosts.get(host).map(|h| h.trust)
    }

    /// What a host said about itself in its last hello (F-FLEET-37).
    pub fn caps_of(&self, host: &HostId) -> Option<HostCaps> {
        lock(&self.inner).master.state().hosts.get(host).map(|h| h.caps.clone())
    }

    /// How many records the ledger holds (the file holds the same).
    pub fn ledger_len(&self) -> usize {
        lock(&self.inner).master.ledger().len()
    }
}

// ---------------------------------------------------------------------------------------------- the hub's side: the sealed `work` messages

/// What the hub knows of the master role of this computer.
pub(super) struct MasterRole {
    pub fleet: String,
    pub svc: Arc<WorkMaster>,
}

fn words(e: &WorkError) -> String {
    e.words.clone()
}

impl Hub {
    /// This computer becomes the master of the work of `fleet` (the person's call; the ask is made by `fleettools.rs`). The ledger file is
    /// opened (replayed after a restart) and kept at `path`.
    pub fn work_master_start(&self, fleet: &str, path: &Path, cfg: Config, elapsed: Arc<dyn Fn() -> u64 + Send + Sync>) -> Result<(), String> {
        let fid = self.fleet_id(fleet)?;
        let svc = Arc::new(WorkMaster::open(path, cfg, elapsed)?);
        let torn = svc.torn_tail();
        *lock(&self.work_master) = Some(MasterRole { fleet: fid.clone(), svc });
        self.audit("work.master.start", &format!("fleet={}{}", short_id(&fid), if torn { " torn_tail=dropped" } else { "" }));
        Ok(())
    }

    pub fn work_master_stop(&self) {
        if lock(&self.work_master).take().is_some() {
            self.audit("work.master.stop", "");
        }
    }

    pub(super) fn master_svc(&self) -> Result<(String, Arc<WorkMaster>), String> {
        lock(&self.work_master).as_ref().map(|r| (r.fleet.clone(), r.svc.clone())).ok_or_else(|| "this computer is not the master of a fleet's work".to_string())
    }

    /// Send what the master answered to hosts other than the one whose message is being answered (revokes, pushed offers).
    /// An `agent_task` offered to a member (pushed, or granted to a host that asked) becomes an entry of the outbox, so the bundle it hands back
    /// is accepted as today's hand-backs are. Safe to repeat; an item offered to another member afterwards moves the entry.
    fn work_note_offers(&self, fleet: &str, outs: &[(HostId, MasterMsg)]) {
        for (h, m) in outs {
            let MasterMsg::Offer { leases, .. } = m else { continue };
            let member = lock(&self.inner).fleets.get(fleet).and_then(|f| f.rec.members.iter().find(|m| host_id_of(&m.id) == *h).map(|m| m.id.clone()));
            let Some(member) = member else { continue };
            for g in leases.iter().filter(|g| g.spec.kind == WorkKind::AgentTask) {
                if let Err(e) = self.work_outbox_add(fleet, &member, crate::fleet_work_exec::assign_body(&g.spec)) {
                    self.audit("work.outbox.failed", &format!("id={} {}", g.work.0, clean(&e, 120)));
                }
            }
        }
    }

    pub(super) fn work_push(&self, fleet: &str, outs: Vec<(HostId, MasterMsg)>) {
        self.work_note_offers(fleet, &outs);
        let mut by: BTreeMap<HostId, Vec<MasterMsg>> = BTreeMap::new();
        for (h, m) in outs {
            by.entry(h).or_default().push(m);
        }
        let mut jobs = vec![];
        {
            let i = lock(&self.inner);
            for (h, msgs) in by {
                let Some(f) = i.fleets.get(fleet) else { return };
                let Some(m) = f.rec.members.iter().find(|m| host_id_of(&m.id) == h) else { continue };
                let Some(addr) = f.peers.get(&m.id).and_then(|p| p.addr.clone()) else { continue };
                if let Ok(env) = self.sealed(&i, fleet, "work_down", &json!({"msgs": msgs})) {
                    jobs.push((addr, env));
                }
            }
        }
        if jobs.is_empty() {
            return;
        }
        let link = self.relay_link();
        let h = std::thread::spawn(move || {
            for (addr, env) in jobs {
                let _ = exchange_via(link.as_ref(), &addr, &env, &|_, _, _| Err("not read here".into()));
            }
        });
        let mut p = lock(&self.pushers);
        p.retain(|h| !h.is_finished());
        p.push(h);
    }

    /// The master's timers (silent hosts, leases that ran out, deadlines, pinned items): call about once a second.
    pub fn work_master_tick(&self) -> Result<(), String> {
        let (fid, svc) = self.master_svc()?;
        let outs = svc.tick()?;
        self.work_push(&fid, outs);
        Ok(())
    }

    /// Give the master an item. Safe to repeat. A pinned item is offered to its host at once.
    pub fn work_assign(&self, spec: WorkSpec) -> Result<String, String> {
        let (fid, svc) = self.master_svc()?;
        let kind = format!("{:?}", spec.kind).to_lowercase();
        let id = svc.assign(spec)?.map_err(|e| words(&e))?;
        self.audit("work.assign", &format!("id={id} kind={kind}"));
        let outs = svc.tick()?;
        self.work_push(&fid, outs);
        Ok(id.0)
    }

    /// Cancel an item. The lease ends and the host is told to stop.
    pub fn work_cancel(&self, work: &str) -> Result<(), String> {
        let (fid, svc) = self.master_svc()?;
        let outs = svc.cancel(&WorkId::new(work))?.map_err(|e| words(&e))?;
        self.audit("work.cancel", &format!("id={work}"));
        self.work_push(&fid, outs);
        Ok(())
    }

    /// Hold an item back (`on`) or let it go again (F-DEV-21): a queued item is not leased while held, a running one is told to pause with the next
    /// renewal. Audited by id only.
    pub fn work_pause(&self, work: &str, on: bool) -> Result<(), String> {
        let (_, svc) = self.master_svc()?;
        svc.run(|m, now| m.pause(&WorkId::new(work), on, now))?.map_err(|e| words(&e))?;
        self.audit(if on { "work.pause" } else { "work.resume" }, &format!("id={work}"));
        Ok(())
    }

    /// Advice from the master's person (or its planner) about an item. It reaches the item's host with its next renewal; it changes nothing.
    /// The audit says that advice was given and how long it was, never the words.
    pub fn work_suggest(&self, work: &str, text: &str) -> Result<String, String> {
        let (_, svc) = self.master_svc()?;
        let sid = format!("m{}", &crate::ocipush::sha256_hex(format!("{work}\n{text}").as_bytes())[..16]);
        svc.suggest(Suggestion { id: sid.clone(), about: WorkId::new(work), text: text.to_string() })?.map_err(|e| words(&e))?;
        self.audit("work.suggest", &format!("id={work} sid={sid} bytes={}", text.len()));
        Ok(sid)
    }

    /// The advice recorded about an item: its id and its words.
    pub fn work_suggestions(&self, work: &str) -> Result<Vec<(String, String)>, String> {
        let (_, svc) = self.master_svc()?;
        svc.status(&WorkId::new(work)).map_err(|e| words(&e))?;
        Ok(svc.suggestions(&WorkId::new(work)).into_iter().map(|s| (s.id, s.text)).collect())
    }

    /// Is this computer the master of a fleet's work?
    /// What the member `member` said about itself in its hello: slots, processors, memory, GPU, images, tools, models, layer versions.
    pub fn work_host_caps(&self, member: &str) -> Result<Option<HostCaps>, String> {
        let (_, svc) = self.master_svc()?;
        Ok(svc.caps_of(&host_id_of(member)))
    }

    /// The work part of the Fleet page (F-FLEET-18, 40): up to 40 of the master's items (newest first) with their state in words, the hosts that said hello
    /// with what they can take, and the cards that wait for the person on this computer. `name_of` turns a member id into the name the page shows.
    pub fn work_panel(&self, name_of: &dyn Fn(&str) -> String) -> iyakki_shared::fleetview::WorkPanel {
        use iyakki_shared::fleetview::{AdviceLine, CommandLine, HostLine, WorkCardLine, WorkLine, WorkPanel};
        let mut out = WorkPanel::default();
        if let Ok((_, svc)) = self.master_svc() {
            let host_name = |h: &HostId| name_of(h.0.strip_prefix("m:").unwrap_or(&h.0));
            if let Ok((items, hosts)) = svc.run(|m, _| {
                let mut ids: Vec<(u64, WorkId)> = m.state().items.iter().map(|(id, it)| (it.enq, id.clone())).collect();
                ids.sort_by(|a, b| b.0.cmp(&a.0));
                let items: Vec<(WorkSpec, WorkStatus)> = ids.iter().take(40).filter_map(|(_, id)| Some((m.state().items.get(id)?.spec.clone(), m.status(id).ok()?))).collect();
                let hosts: Vec<(HostId, HostState, HostCaps)> = m.state().hosts.iter().map(|(id, h)| (id.clone(), h.state, h.caps.clone())).collect();
                (items, hosts)
            }) {
                for (spec, st) in items {
                    let who = st.host.as_ref().map(&host_name).unwrap_or_default();
                    out.items.push(WorkLine { id: spec.id.0.clone(), title: spec.title.clone(), kind: format!("{:?}", spec.kind).to_lowercase().replace("agenttask", "agent_task"), state: format!("{:?}", st.state).to_lowercase(), words: item_words(&st, &who) });
                }
                for (id, state, caps) in hosts {
                    out.hosts.push(HostLine { name: host_name(&id), state: format!("{state:?}").to_lowercase(), words: caps_words(&caps) });
                }
            }
        }
        if let Ok(jobs) = self.work_jobs() {
            for j in jobs {
                if let Some(c) = j.card {
                    out.cards.push(WorkCardLine { id: j.work.0.clone(), summary: c.summary });
                }
            }
        }
        // the host's own list of commands other members may ask for, and the advice it was given (F-FLEET-28); a computer that takes no work shows neither
        if let Ok(p) = self.work_policy() {
            out.commands = COMMAND_NAMES.iter().map(|n| CommandLine { name: n.to_string(), on: p.allowed.contains(*n) }).collect();
            out.shell_lines = p.shell_scope;
        }
        if let Ok(a) = self.work_advice() {
            out.advice = a.into_iter().map(|(work, text)| AdviceLine { work, text }).collect();
        }
        out
    }

    pub fn is_work_master(&self) -> bool {
        self.master_svc().is_ok()
    }

    pub fn work_status(&self, work: &str) -> Result<WorkStatus, String> {
        self.master_svc()?.1.status(&WorkId::new(work)).map_err(|e| words(&e))
    }

    pub fn work_digest(&self, workspace: Option<&str>) -> Result<WorkDigest, String> {
        Ok(self.master_svc()?.1.digest(workspace))
    }

    pub fn work_watch(&self, cursor: u64, max: usize) -> Result<Watch, String> {
        Ok(self.master_svc()?.1.watch(cursor, max))
    }

    /// The master's own word on how far a host is trusted: from this computer's list of trusted members, never from the host.
    fn work_sync_trust(&self, svc: &WorkMaster, fleet: &str, member: &Member, host: &HostId) {
        let trusted = lock(&self.inner).config.trusted.contains(&member.id);
        let want = if trusted { Trust::Trusted } else { Trust::Member };
        if svc.host_trust_of(host).is_some_and(|t| t != want && t != Trust::DevComputer) {
            let _ = svc.host_trust(host, want);
            let _ = fleet;
        }
    }

    /// A `work` message from a member: the master side. The answer is sealed with the group key and bound to the request's nonce.
    pub(super) fn handle_work_msg(&self, i: MutexGuard<'_, super::Inner>, env: &Env, fid: &str, sender: &Member, plain: Value) -> Reply {
        let (key, generation) = (i.fleets[fid].key.clone(), i.fleets[fid].rec.generation);
        drop(i);
        let Ok((mfleet, svc)) = self.master_svc() else {
            return Reply::err("this computer is not the master of this fleet's work");
        };
        if mfleet != fid {
            return Reply::err("this computer is not the master of this fleet's work");
        }
        let mut fh: FromHost = match serde_json::from_value(plain) {
            Ok(m) => m,
            Err(e) => return Reply::err(&format!("not a work message this version reads: {e}")),
        };
        // who the host is, is the channel's word (the signed sender), never the message's own
        let host = host_id_of(&sender.id);
        fh.host = host.clone();
        if matches!(fh.msg, HostMsg::Hello { .. }) {
            // the master's person decides the trust; the hello only brings the host to the list
        }
        let hello = matches!(fh.msg, HostMsg::Hello { .. });
        let advice = if let HostMsg::Advise { work, text, .. } = &fh.msg { Some((work.0.clone(), text.len())) } else { None };
        // the bytes of a job's log are kept here and never reach the state machine (F-FLEET-39)
        let handled = if matches!(fh.msg, HostMsg::LogChunk { .. }) { Ok(vec![(host.clone(), self.work_log_take(&svc, &host, &fh.msg))]) } else { svc.handle(fh) };
        let outs = match handled {
            Ok(o) => o,
            Err(e) => {
                self.audit("work.refused", &format!("from={} {}", fingerprint(&env.from), e.split(':').next().unwrap_or("")));
                return Reply::err(&e);
            }
        };
        if let Some((work, n)) = advice {
            self.audit("work.advice", &format!("id={work} from={} bytes={n}", fingerprint(&sender.id)));
        }
        if hello {
            self.work_sync_trust(&svc, fid, sender, &host);
        }
        // what is granted to the sender itself (a pulled item) is noted too: `work_push` notes the others
        self.work_note_offers(fid, &outs.iter().filter(|(h, _)| *h == host).cloned().collect::<Vec<_>>());
        let (mine, others): (Vec<_>, Vec<_>) = outs.into_iter().partition(|(h, _)| *h == host);
        self.work_push(fid, others);
        let msgs: Vec<MasterMsg> = mine.into_iter().map(|(_, m)| m).collect();
        let mut body = json!({"msgs": msgs, "re": env.nonce});
        body["re"] = json!(env.nonce);
        match key.seal(fid, "work_reply", generation, body.to_string().as_bytes()) {
            Ok(s) => Reply::ok("work", json!({"sealed": s})),
            Err(e) => Reply::err(&e),
        }
    }
}
