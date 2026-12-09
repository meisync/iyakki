//! The core's work ledger for ONE computer (a fleet of one): the IDE's agent runs and board tasks as work items (F-IDE-92, F-IDE-93; design
//! docs/development/FLEET-WORK-DESIGN.md section 1, API docs/development/FLEET-WORK-API.md).
//!
//! WHAT: [`WorkLedger`] is the service over the pure model crate (`iyakki-work-model`). It owns a [`Master`] and a [`HostAgent`] of this computer
//! (host id [`LOCAL`]), the ledger FILE (text records with an index and a CRC-32, written and `fsync`ed before the call returns), the host's own
//! small record, and a sidecar with what a person chose (the sessions marked Keep, why an item was paused). The model is not changed; this file
//! only gives it a disk, a clock and an executor.
//!
//! Public surface (small on purpose; slice 2, `fleet_hub`, shares this type):
//! * writing, for the executor: [`WorkLedger::observe`] (a task's snapshot becomes the item's state), [`WorkLedger::sign_out`],
//!   [`WorkLedger::sign_in`], [`WorkLedger::set_keep`], [`WorkLedger::set_durable_cards`], [`WorkLedger::restarted`].
//! * reading, for the person, the chat and the UI: [`WorkLedger::digest`], [`WorkLedger::status`], [`WorkLedger::watch`].
//! * files: [`LedgerFile`] (open, truncate a torn tail, append and sync, compact); the line format itself stays in the model crate.
//!
//! HOW IT MEETS TODAY'S CODE (migration step 1 of the design): the task manager still runs the work and calls [`WorkLedger::observe`] with a
//! snapshot of each task; the ledger mirrors it as an item (queued items are paused so nobody leases them; a task that runs is leased to
//! this computer and started). What the ledger adds is what survives: after a restart of the core the ledger is replayed, each item that was
//! running is suspended until its lease is confirmed, and the executor is asked to RESUME it (by the saved plan step or the CLI session id, F-IDE-81)
//! only where the person allows it; a card that waited is kept and shown again (only when [`WorkLedger::set_durable_cards`] is on: off by
//! default, the owner decides; slices 1 to 4 do not change today's card behaviour).
//!
//! Rules kept here (decisions of 2026-12-05, docs/development/ALPHA-8-DECISIONS.md):
//! * Sign-out: a session (a workspace) marked Keep goes on for work that needs no secret and no card; anything else is stopped in words
//!   (the item is paused with the reason); an item that waits for a card keeps waiting; an encrypted home that is locked pauses everything
//!   of that person with "home is locked" and goes on at the next sign-in.
//! * Nothing here answers a card: no timer, no master call. [`WorkLedger::observe`] only reflects the answer the person (or their own modes)
//!   gave in the executor.
//! * Digests carry names and numbers only: no goal, no progress text, no result.
//!
//! HOW TO REMOVE: delete this file and `work_ledger_tests.rs`, the `work_mirror.rs` hook in `tasks.rs`, `facets_work.rs` in iyakki-agent-api and
//! `served_work.rs` in iyakki-ui-rpc with their lines in lib.rs, served.rs, served_person.rs, agent_api.rs and iyakki-compose/src/rpc.rs.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use iyakki_work_model::ledger as lfmt;
use iyakki_work_model::*;
use serde::{Deserialize, Serialize};

/// The id of this computer's own host in its own ledger.
pub const LOCAL: &str = "local";

/// Ten years of seconds: the lease of a work item on its own computer never runs out by itself (the master and the host are one program, there
/// is no cable to pull); a dead executor is found by the restart replay, not by a heartbeat.
const FOREVER: u64 = 315_360_000;

/// How long an item that cannot resume by itself waits on the restart card before it is given back (design question 5).
pub const RESTART_CARD_TICKS: u64 = 600;

/// The ledger is rewritten as one snapshot when it holds this many records.
const COMPACT_AT: usize = 5000;

/// The seconds clock the ledger counts ticks with.
pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// A clock of the real time (seconds since 1970).
pub fn system_clock() -> Clock {
    Arc::new(|| crate::clock::now_unix().max(0) as u64)
}

// ------------------------------------------------------------------------------------------------------------------------------ the file

/// The ledger file: header line, then one line per record. Opening drops a torn last line (a write the power interrupted); appending writes the
/// lines and `fsync`s before it returns. The line format and the checks are the model crate's (`iyakki_work_model::ledger`).
pub struct LedgerFile {
    path: PathBuf,
    file: std::fs::File,
    next_index: u64,
}

impl LedgerFile {
    /// Open or make the file; returns it with the records already there and whether a torn tail was cut off.
    pub fn open(path: &Path) -> Result<(LedgerFile, Vec<Record>, bool), String> {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(format!("the work ledger cannot be read: {e}")),
        };
        let d = lfmt::decode(&text).map_err(|e| e.words)?;
        let file = std::fs::OpenOptions::new().create(true).read(true).write(true).truncate(false).open(path).map_err(|e| format!("the work ledger cannot be opened: {e}"))?;
        if d.torn_tail || d.good_bytes != text.len() {
            file.set_len(d.good_bytes as u64).map_err(|e| format!("the work ledger's torn tail cannot be cut: {e}"))?;
        }
        let mut f = std::fs::OpenOptions::new().append(true).open(path).map_err(|e| format!("the work ledger cannot be opened: {e}"))?;
        if d.good_bytes == 0 {
            f.write_all(lfmt::header().as_bytes()).map_err(|e| format!("the work ledger cannot be written: {e}"))?;
        } else if d.needs_break {
            f.write_all(b"\n").map_err(|e| format!("the work ledger cannot be written: {e}"))?;
        }
        f.sync_all().map_err(|e| format!("the work ledger cannot be synced: {e}"))?;
        drop(file);
        Ok((LedgerFile { path: path.to_path_buf(), file: f, next_index: d.next_index }, d.records, d.torn_tail))
    }

    /// Write the records and sync: only after this returns has a record happened.
    pub fn append(&mut self, recs: &[Record]) -> Result<(), String> {
        if recs.is_empty() {
            return Ok(());
        }
        let mut text = String::new();
        for (i, r) in recs.iter().enumerate() {
            text.push_str(&lfmt::encode_record(self.next_index + i as u64, r));
        }
        self.file.write_all(text.as_bytes()).map_err(|e| format!("the work ledger cannot be written: {e}"))?;
        self.file.sync_all().map_err(|e| format!("the work ledger cannot be synced: {e}"))?;
        self.next_index += recs.len() as u64;
        Ok(())
    }

    /// Replace the file by one holding exactly `records` (a snapshot): written beside, synced, renamed over.
    pub fn rewrite(&mut self, records: &[Record]) -> Result<(), String> {
        let tmp = self.path.with_extension("ledger.new");
        {
            let mut f = std::fs::File::create(&tmp).map_err(|e| format!("the work ledger cannot be rewritten: {e}"))?;
            f.write_all(lfmt::encode(records).as_bytes()).map_err(|e| format!("the work ledger cannot be rewritten: {e}"))?;
            f.sync_all().map_err(|e| format!("the work ledger cannot be synced: {e}"))?;
        }
        std::fs::rename(&tmp, &self.path).map_err(|e| format!("the work ledger cannot be replaced: {e}"))?;
        if let Some(dir) = self.path.parent() {
            if let Ok(d) = std::fs::File::open(dir) {
                let _ = d.sync_all();
            }
        }
        self.file = std::fs::OpenOptions::new().append(true).open(&self.path).map_err(|e| format!("the work ledger cannot be opened: {e}"))?;
        self.next_index = records.len() as u64;
        Ok(())
    }
}

/// Write a small JSON file the safe way (beside, sync, rename).
fn save_json<T: Serialize>(path: &Path, v: &T) -> Result<(), String> {
    let tmp = path.with_extension("json.new");
    let text = serde_json::to_string(v).map_err(|e| e.to_string())?;
    {
        let mut f = std::fs::File::create(&tmp).map_err(|e| format!("{}: {e}", path.display()))?;
        f.write_all(text.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))?;
        f.sync_all().map_err(|e| format!("{}: {e}", path.display()))?;
    }
    std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
}

fn load_json<T: for<'a> Deserialize<'a>>(path: &Path) -> Option<T> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

// ------------------------------------------------------------------------------------------------------------------------------ what a person chose

/// The sidecar: what the person chose and why an item was paused. Names only; it is not the truth about items (the ledger is).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Side {
    /// Sessions (workspaces) marked "keep working when I sign out".
    #[serde(default)]
    keep: BTreeSet<String>,
    /// Items paused by a sign-out or a locked home, with the words (they go on at the next sign-in; a person's own pause is not in here).
    #[serde(default)]
    why: BTreeMap<String, String>,
    /// Whether the card of a work item is kept on disk and shown again after a restart (off by default: the owner decides).
    #[serde(default)]
    durable_cards: bool,
    /// Tick at which an item that cannot resume by itself was put on the restart card.
    #[serde(default)]
    on_card_since: BTreeMap<String, u64>,
}

/// What a sign-out did, in words.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignOutReport {
    /// Items that go on (a Keep session, no secret, no card).
    pub continued: Vec<String>,
    /// Items that were stopped, each with the words that say why.
    pub stopped: Vec<(String, String)>,
    /// Items that wait for a card; the card is kept.
    pub waiting: Vec<String>,
}

/// The state of a task as the executor sees it (the words of `tasks::Status`, without the dependency).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SnapState {
    Queued,
    Running,
    NeedsYou,
    Paused,
    Failed,
    Done,
    Merged,
    Discarded,
    Interrupted,
}

/// One task as the ledger mirrors it. `id` is the work id (the task manager uses `task-<id>`). Names and numbers; the goal never comes here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskSnap {
    pub id: String,
    pub title: String,
    pub workspace: String,
    pub rows: Vec<String>,
    pub branch: String,
    pub state: SnapState,
    /// One line of how it is going (the ledger cuts it).
    pub text: String,
    pub pct: u8,
    pub cost_cents: u64,
    pub tokens: u64,
    /// The card the task waits on, when `state` is `NeedsYou`: (card id, one line).
    pub card: Option<(String, String)>,
    /// Does it need a secret from the vault? (Names are never copied; this only keeps it from running after sign-out.)
    pub needs_secret: bool,
}

/// One item as a row of a list (F-IDE-104).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemRow {
    pub id: String,
    pub workspace: String,
    pub title: String,
    pub state: ItemState,
    pub reason: Reason,
    pub pct: u8,
    pub last_text: String,
    pub paused: bool,
    /// The card it waits on: (card id, one line).
    pub card: Option<(String, String)>,
    /// Why a queued item waits, in the executor's words (empty when it says nothing).
    pub why_waits: String,
}

/// What the ledger asks of the program that runs the work. Never called with the ledger's lock held.
pub trait WorkExecutor: Send + Sync {
    /// Go on from the saved place (the plan step, or the CLI session id). Called only where the person's setting allows an automatic resume.
    fn resume(&self, work: &str);
    /// Stop working on it and keep what is there.
    fn halt(&self, work: &str);
    /// Show this card to the person again (only with durable cards on).
    fn ask(&self, work: &str, card: &Card);
}

/// An executor that does nothing (a ledger that only mirrors).
pub struct NoExecutor;
impl WorkExecutor for NoExecutor {
    fn resume(&self, _work: &str) {}
    fn halt(&self, _work: &str) {}
    fn ask(&self, _work: &str, _card: &Card) {}
}

// ------------------------------------------------------------------------------------------------------------------------------ the service

/// A card that waited on the host died with the program (it lived in memory): turn the job that waited into one that ran, so the host can give it
/// back in words. The model has no call for this and is not changed: the host's own record is plain data.
fn forget_card(host: &mut HostAgent, work: &WorkId) {
    if let Ok(mut v) = serde_json::to_value(&*host) {
        let j = &mut v["jobs"][work.as_str()];
        if j.is_object() {
            j["phase"] = serde_json::json!("running");
            j["card"] = serde_json::Value::Null;
            j["answer"] = serde_json::Value::Null;
            if let Ok(h) = serde_json::from_value::<HostAgent>(v) {
                *host = h;
            }
        }
    }
}

struct Last {
    state: SnapState,
    text: String,
    pct: u8,
    cost: u64,
    tokens: u64,
    card: Option<String>,
}

struct Inner {
    master: Master,
    host: HostAgent,
    file: LedgerFile,
    written: usize,
    host_path: PathBuf,
    side_path: PathBuf,
    side: Side,
    last: BTreeMap<String, Last>,
    /// Why a queued item waits, in the executor's words (F-IDE-94: "6 agents already run on this computer"); memory only, the executor says it again.
    waits: BTreeMap<String, String>,
    effects: Vec<Effect>,
    /// Does the person allow an item to go on by itself after a restart (F-IDE-80, or a trusted developer computer)?
    auto_resume: Arc<dyn Fn() -> bool + Send + Sync>,
}

/// The core's work ledger of one computer (see the module text).
pub struct WorkLedger {
    inner: Mutex<Inner>,
    clock: Clock,
    exec: Mutex<Arc<dyn WorkExecutor>>,
    /// F-IDE-94: the executor of each session (workspace). An item is asked of its own session's executor; `exec` answers for the rest.
    execs: Mutex<BTreeMap<String, Arc<dyn WorkExecutor>>>,
    /// F-IDE-137: where a run that starts to wait for the person leaves its notice: (the folder of the person's inbox, the person). `None` in a ledger
    /// opened on its own (a test of the ledger), which then says nothing.
    notice: Mutex<Option<(PathBuf, String)>>,
}

fn config() -> Config {
    Config { lease_ttl: FOREVER, silent_after: FOREVER, gone_after: FOREVER, steal_after: 0, ..Config::default() }
}

fn caps() -> HostCaps {
    HostCaps { slots: 64, ..Default::default() }
}

/// A name the model accepts, made of anything: other characters become `-`, cut to `max` bytes, never empty.
pub fn name_of(s: &str, max: usize) -> String {
    let mut out: String = s.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-' | ':') { c } else { '-' }).take(max).collect();
    if out.is_empty() {
        out.push('-');
    }
    out
}

fn one_line(s: &str, max: usize) -> String {
    let t: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let t = t.trim();
    let mut end = t.len().min(max);
    while !t.is_char_boundary(end) {
        end -= 1;
    }
    t[..end].to_string()
}

fn spec_of(t: &TaskSnap) -> WorkSpec {
    let mut s = WorkSpec::simple(&name_of(&t.id, MAX_ID));
    s.kind = WorkKind::AgentTask;
    s.title = {
        let l = one_line(&t.title, MAX_TITLE);
        if l.is_empty() {
            t.id.clone()
        } else {
            l
        }
    };
    s.inputs.workspace = name_of(&t.workspace, MAX_NAME);
    s.inputs.branch = if t.branch.is_empty() { String::new() } else { name_of(&t.branch, MAX_NAME) };
    s.inputs.rows = t.rows.iter().take(MAX_LIST).map(|r| name_of(r, MAX_NAME)).collect();
    if t.needs_secret {
        // a NAME that says "this needs the vault" (never a value): a sign-out does not let it go on
        s.inputs.vault_names = vec!["vault".into()];
    }
    s.pin = Some(HostId::new(LOCAL));
    // the task manager owns retries; the ledger never gives up for it
    s.retry = RetryPolicy { max_attempts: 1000, backoff_ticks: 0, poison_after: 1000 };
    s.ignore_quiet = true;
    s
}

fn reason_words(r: &Reason) -> String {
    match r {
        Reason::None => String::new(),
        Reason::WaitingDeps => "waiting for work it depends on".into(),
        Reason::UpstreamFailed(w) => format!("{w} failed"),
        Reason::UpstreamCancelled(w) => format!("{w} was cancelled"),
        Reason::NotNeeded => "not needed".into(),
        Reason::NoHostFits => "no computer can take it".into(),
        Reason::Budget => "over its budget".into(),
        Reason::Denied => "the person said no".into(),
        Reason::Retries => "out of retries".into(),
        Reason::VerifyMismatch => "the second run gave another result".into(),
        Reason::ByPerson => "stopped by the person".into(),
        Reason::Deadline => "its deadline passed".into(),
        Reason::HostLost => "the computer running it was lost".into(),
        Reason::Words(w) => w.clone(),
    }
}

impl Inner {
    /// Write what the model decided since the last write, then the host's own record: `fsync` first, answer after.
    fn flush(&mut self) -> Result<(), String> {
        let recs = self.master.ledger();
        if self.written > recs.len() {
            // the model compacted: the file is replaced by the snapshot
            self.file.rewrite(recs)?;
        } else if self.written < recs.len() {
            self.file.append(&recs[self.written..])?;
        }
        self.written = self.master.ledger().len();
        save_json(&self.host_path, &self.host)?;
        if self.written >= COMPACT_AT {
            self.master.compact();
            self.file.rewrite(self.master.ledger())?;
            self.written = self.master.ledger().len();
        }
        Ok(())
    }

    fn save_side(&self) -> Result<(), String> {
        save_json(&self.side_path, &self.side)
    }

    /// Messages of the host go to the master, the master's answers back, until nothing is left to say.
    fn route(&mut self, first: Vec<FromHost>, now: Tick) {
        let mut q: VecDeque<FromHost> = first.into();
        let mut guard = 0;
        while let Some(m) = q.pop_front() {
            guard += 1;
            if guard > 10_000 {
                break;
            }
            for (h, mm) in self.master.handle(m, now) {
                if h.as_str() == LOCAL {
                    let o = self.host.on_msg(mm, now);
                    self.effects.extend(o.effects);
                    q.extend(o.msgs);
                }
            }
        }
    }

    fn send(&mut self, out: HostOut, now: Tick) {
        self.effects.extend(out.effects);
        self.route(out.msgs, now);
    }

    /// The task manager no longer waits on a card of this item: the person answered it there (the ledger cannot tell yes from no, and the task
    /// goes on either way). The host records the answer; the "run again" the model asks for is NOT delivered, the task already runs.
    fn card_gone(&mut self, id: &WorkId, now: Tick) {
        if self.host.jobs().get(id).map(|j| j.phase == JobPhase::Waiting).unwrap_or(false) {
            let o = self.host.approval(id, true);
            self.send(o, now);
            self.effects.retain(|e| !matches!(e, Effect::Run { work, .. } if work == id));
        }
    }

    /// Say "I still hold this lease" for ONE item: the master answers continue, and a suspended job runs again (the executor is asked to resume).
    fn confirm_lease(&mut self, id: &WorkId, now: Tick) {
        let Some(fence) = self.host.jobs().get(id).map(|j| j.fence) else { return };
        let m = FromHost { term: self.host.term(), host: HostId::new(LOCAL), msg: HostMsg::Renew { leases: vec![(id.clone(), fence)] } };
        self.route(vec![m], now);
    }

    /// The host asks for work and the master answers (one round).
    fn drive(&mut self, now: Tick) {
        let free = caps().slots.saturating_sub(self.host.jobs().len() as u32);
        let m = FromHost { term: self.host.term(), host: HostId::new(LOCAL), msg: HostMsg::WantWork { free_slots: free, caps: caps() } };
        self.route(vec![m], now);
    }
}

impl WorkLedger {
    /// Open the ledger in `dir` (made when missing): replay the file, bring the host's own record back, and treat this as a restart of the
    /// host (`restarted`: nothing runs until the lease is confirmed; a card that waited is raised again when cards are durable).
    pub fn open(dir: &Path, clock: Clock) -> Result<Arc<WorkLedger>, String> {
        WorkLedger::open_with(dir, clock, Arc::new(|| false), Arc::new(NoExecutor))
    }

    /// [`WorkLedger::open`] with the person's automatic-resume setting and the executor given before the restart is handled, so an item that
    /// may go on is resumed at once (the executor is asked once, here).
    pub fn open_with(dir: &Path, clock: Clock, auto_resume: Arc<dyn Fn() -> bool + Send + Sync>, exec: Arc<dyn WorkExecutor>) -> Result<Arc<WorkLedger>, String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("the work ledger folder cannot be made: {e}"))?;
        let (file, records, _torn) = LedgerFile::open(&dir.join("work.ledger"))?;
        let now = clock();
        let master = if records.is_empty() { Master::new(config(), Limits::default(), 1, now) } else { Master::recover(config(), records, now).map_err(|e| e.words)? };
        let host_path = dir.join("work-host.json");
        let host: HostAgent = load_json(&host_path).unwrap_or_else(|| HostAgent::new(HostId::new(LOCAL), caps(), HostPolicy::default()));
        let side_path = dir.join("work-side.json");
        let side: Side = load_json(&side_path).unwrap_or_default();
        let mut inner = Inner { master, host, file, written: 0, host_path, side_path, side, last: BTreeMap::new(), waits: BTreeMap::new(), effects: vec![], auto_resume };
        // the file holds everything the master had: what the restart added is written now
        inner.written = inner.file_len_hint();
        let w = Arc::new(WorkLedger { inner: Mutex::new(inner), clock, exec: Mutex::new(exec), execs: Mutex::new(BTreeMap::new()), notice: Mutex::new(None) });
        w.restarted()?;
        Ok(w)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The program that runs the work (the task manager's adapter). Effects that were waiting are delivered now.
    pub fn set_executor(&self, e: Arc<dyn WorkExecutor>) {
        *self.exec.lock().unwrap_or_else(|x| x.into_inner()) = e;
        self.dispatch();
    }

    /// The program that runs the work of ONE session (a workspace's own task manager, F-IDE-94). Effects that were waiting are delivered now.
    pub fn set_executor_for(&self, session: &str, e: Arc<dyn WorkExecutor>) {
        self.execs.lock().unwrap_or_else(|x| x.into_inner()).insert(name_of(session, MAX_NAME), e);
        self.dispatch();
    }

    /// The executor of a session went away (its manager is gone): its items are asked of the default executor again.
    pub fn drop_executor_for(&self, session: &str) {
        self.execs.lock().unwrap_or_else(|x| x.into_inner()).remove(&name_of(session, MAX_NAME));
    }

    /// Whether the person allows work to go on by itself after a restart (the setting of F-IDE-80 or a trusted developer computer).
    pub fn set_auto_resume(&self, f: Arc<dyn Fn() -> bool + Send + Sync>) {
        self.lock().auto_resume = f;
    }

    /// Cards kept on disk and raised again after a restart (OFF by default, the owner decides; see the module text).
    pub fn set_durable_cards(&self, on: bool) -> Result<(), String> {
        let mut g = self.lock();
        g.side.durable_cards = on;
        g.save_side()
    }

    pub fn durable_cards(&self) -> bool {
        self.lock().side.durable_cards
    }

    /// The host came up again. Called by `open`; a test calls it to model a second restart without reopening.
    ///
    /// Nothing runs until the master has confirmed the lease. Where the person allows an automatic resume (F-IDE-80, or a trusted developer
    /// computer) the confirmation goes out at once and the executor is asked to resume; otherwise the lease is NOT renewed: the item waits on the
    /// restart card, and [`WorkLedger::resume_after_restart`] (the person's choice) or [`WorkLedger::settle_restart_cards`] (ten minutes, given back)
    /// ends the wait. A card that waited is kept and raised again only with the durable-card switch on; without it today's rule holds (a card lived
    /// in memory): the item is given back as a retryable failure, in words.
    pub fn restarted(&self) -> Result<(), String> {
        let now = (self.clock)();
        {
            let mut g = self.lock();
            // the master wrote `master_started`; make the file hold it before anything else happens
            g.flush()?;
            let out = g.host.restarted(now);
            let allow = (g.auto_resume)();
            let mut msgs = out.msgs;
            if !allow {
                msgs.retain(|m| !matches!(m.msg, HostMsg::Renew { .. }));
            }
            g.effects.extend(out.effects);
            g.route(msgs, now);
            if !g.side.durable_cards {
                let waiting: Vec<WorkId> = g.host.jobs().iter().filter(|(_, j)| j.phase == JobPhase::Waiting).map(|(w, _)| w.clone()).collect();
                g.effects.retain(|e| !matches!(e, Effect::Ask { .. }));
                for w in waiting {
                    forget_card(&mut g.host, &w);
                    let o = g.host.failed(&w, "the approval card did not survive the restart; the work was interrupted", true);
                    g.send(o, now);
                    let _ = g.master.pause(&w, true, now);
                }
            }
            if !allow {
                let suspended: Vec<String> = g.host.jobs().iter().filter(|(_, j)| matches!(j.phase, JobPhase::Suspended { .. })).map(|(w, _)| w.to_string()).collect();
                for w in suspended {
                    g.side.on_card_since.entry(w).or_insert(now);
                }
                g.save_side()?;
            }
            g.flush()?;
        }
        self.dispatch();
        Ok(())
    }

    /// Items that wait on the restart card give themselves back after [`RESTART_CARD_TICKS`] ("the host keeps the item for 10 minutes on its
    /// restart card and then gives it back", design question 5). Call it now and then (the digest and status calls do).
    pub fn settle_restart_cards(&self) -> Result<Vec<String>, String> {
        let now = (self.clock)();
        let mut gave = vec![];
        {
            let mut g = self.lock();
            let due: Vec<String> = g.side.on_card_since.iter().filter(|(_, since)| now.saturating_sub(**since) >= RESTART_CARD_TICKS).map(|(w, _)| w.clone()).collect();
            for w in due {
                g.side.on_card_since.remove(&w);
                let id = WorkId::new(&w);
                let suspended = g.host.jobs().get(&id).map(|j| matches!(j.phase, JobPhase::Suspended { .. })).unwrap_or(false);
                if suspended {
                    let o = g.host.failed(&id, "not resumed within ten minutes of the restart; given back", true);
                    g.send(o, now);
                    // a retryable failure queues it again; the task manager owns the real task, so the item waits paused
                    let _ = g.master.pause(&id, true, now);
                    gave.push(w);
                }
            }
            if !gave.is_empty() {
                g.save_side()?;
            }
            g.flush()?;
        }
        self.dispatch();
        Ok(gave)
    }

    /// The person chose to resume what the restart interrupted: the lease of this item is confirmed (the master answers "continue") and only now
    /// is the executor asked to resume it, by the saved plan step or the CLI session id.
    pub fn resume_after_restart(&self, work: &str) -> Result<(), String> {
        let now = (self.clock)();
        {
            let mut g = self.lock();
            g.side.on_card_since.remove(work);
            g.confirm_lease(&WorkId::new(work), now);
            g.save_side()?;
            g.flush()?;
        }
        self.dispatch();
        Ok(())
    }

    fn dispatch(&self) {
        // each effect goes to the executor of its item's session; an effect whose session has no executor yet (its manager is not open) is KEPT
        // when another session has one, so a resume is never handed to the wrong workspace
        let default = self.exec.lock().unwrap_or_else(|x| x.into_inner()).clone();
        let execs = self.execs.lock().unwrap_or_else(|x| x.into_inner()).clone();
        let todo: Vec<(Effect, Arc<dyn WorkExecutor>)> = {
            let mut g = self.lock();
            let effects = std::mem::take(&mut g.effects);
            let mut out = vec![];
            for e in effects {
                let work = match &e {
                    Effect::Run { work, .. } | Effect::Halt { work, .. } | Effect::Ask { work, .. } | Effect::Forget { work, .. } | Effect::Advice { work, .. } => work.clone(),
                };
                let session = g.master.state().items.get(&work).map(|i| i.spec.inputs.workspace.clone()).unwrap_or_default();
                match execs.get(&session) {
                    Some(x) => out.push((e, x.clone())),
                    None if execs.is_empty() => out.push((e, default.clone())),
                    // sessions have their own executors and this one's is not there yet: wait for it (`set_executor_for` dispatches again)
                    None if matches!(e, Effect::Run { resume: true, .. } | Effect::Ask { .. }) => g.effects.push(e),
                    None => {}
                }
            }
            out
        };
        let mirrored_tasks = true;
        for (e, exec) in todo {
            match e {
                // a run the executor already runs (a mirrored task) is not started again; only a resume is asked
                Effect::Run { work, resume: true, .. } => exec.resume(work.as_str()),
                Effect::Run { resume: false, .. } if mirrored_tasks => {}
                Effect::Run { work, .. } => exec.resume(work.as_str()),
                Effect::Halt { work, .. } => exec.halt(work.as_str()),
                Effect::Ask { work, card } => exec.ask(work.as_str(), &card),
                Effect::Forget { .. } | Effect::Advice { .. } => {}
            }
        }
    }

    // -------------------------------------------------------------------------------------------------------------------- mirroring

    /// A task changed: bring its item to the same state. Safe to repeat (a snapshot equal to the last one writes nothing). A task the ledger
    /// never saw that is already over is not entered (history is the feature ledger's).
    pub fn observe(&self, t: &TaskSnap) -> Result<(), String> {
        let now = (self.clock)();
        let mut prev: Option<(SnapState, Option<String>)> = None;
        {
            let mut g = self.lock();
            let id = WorkId::new(&name_of(&t.id, MAX_ID));
            prev = g.last.get(t.id.as_str()).map(|l| (l.state, l.card.clone()));
            let sig = Last { state: t.state, text: t.text.clone(), pct: t.pct, cost: t.cost_cents, tokens: t.tokens, card: t.card.as_ref().map(|c| c.0.clone()) };
            if let Some(l) = g.last.get(t.id.as_str()) {
                if l.state == sig.state && l.text == sig.text && l.pct == sig.pct && l.cost == sig.cost && l.tokens == sig.tokens && l.card == sig.card {
                    return Ok(());
                }
            }
            // a queued task says why it waits (the cap of the computer, memory, a hold after sign-out): kept for `status`
            if t.state == SnapState::Queued && !t.text.trim().is_empty() {
                g.waits.insert(id.to_string(), one_line(&t.text, 200));
            } else {
                g.waits.remove(id.as_str());
            }
            let over = matches!(t.state, SnapState::Failed | SnapState::Done | SnapState::Merged | SnapState::Discarded | SnapState::Interrupted);
            if !g.master.state().items.contains_key(&id) {
                if over {
                    g.last.insert(t.id.clone(), sig);
                    return Ok(());
                }
                g.master.assign(spec_of(t), now).map_err(|e| e.words)?;
                // nobody leases an item the task manager has not started
                g.master.pause(&id, true, now).map_err(|e| e.words)?;
            }
            self.apply(&mut g, &id, t, now)?;
            g.last.insert(t.id.clone(), sig);
            g.flush()?;
        }
        self.wait_notice(t, prev);
        self.dispatch();
        Ok(())
    }

    /// Where the notices of this ledger go (the person's inbox folder).
    pub fn set_notice_target(&self, inbox_dir: &Path, user: &str) {
        *self.notice.lock().unwrap_or_else(|e| e.into_inner()) = Some((inbox_dir.to_path_buf(), user.to_string()));
    }

    /// F-IDE-137: a run that STARTS to wait for the person (a new card) leaves one notice in their inbox (the bell's number and sound, the source `agent-runs`
    /// switch of the notification levels, a tap opens the AI IDE); a run that goes on takes it back. Names only: the card's line is not copied. A run seen
    /// for the first time in this process (after a restart) does not ring again. Never fails the ledger: a refusal (the source is off) is only logged.
    fn wait_notice(&self, t: &TaskSnap, prev: Option<(SnapState, Option<String>)>) {
        let Some((dir, user)) = self.notice.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return };
        let key = format!("wait-{}", name_of(&t.id, 48));
        let inbox = iyakki_shared::inbox::Inbox::new(&dir);
        let was_waiting = prev.as_ref().is_some_and(|(s, _)| *s == SnapState::NeedsYou);
        match (&t.state, &t.card) {
            (SnapState::NeedsYou, Some((card, _))) => {
                let same = prev.as_ref().is_some_and(|(s, c)| *s == SnapState::NeedsYou && c.as_deref() == Some(card.as_str()));
                if !same {
                    let ws = if t.workspace.is_empty() { "a workspace" } else { t.workspace.as_str() };
                    let r = inbox.upsert_keyed(&user, &key, iyakki_shared::inbox::Kind::Agent, &format!("{} waits for you", one_line(&t.title, 80)), &format!("An agent run in {ws} needs your answer. Open the AI IDE, Agents tab."), "agent-runs", Some(iyakki_shared::inbox::Link::new("ide", "")), prev.is_some(), iyakki_clock::now_unix());
                    if let Err(e) = r {
                        log::info!("work ledger: no notice for {}: {e}", t.id);
                    }
                }
            }
            _ if was_waiting || prev.is_none() => {
                let _ = inbox.remove_keyed(&user, &key);
            }
            _ => {}
        }
    }

    fn apply(&self, g: &mut Inner, id: &WorkId, t: &TaskSnap, now: Tick) -> Result<(), String> {
        let item_state = |g: &Inner| g.master.state().items.get(id).map(|i| i.state);
        // a failed task that the person retried: the item goes round again with fresh attempts (the only way out of a final state)
        if matches!(g.master.state().items.get(id).map(|i| i.state), Some(ItemState::Failed | ItemState::Expired | ItemState::Poisoned)) && matches!(t.state, SnapState::Queued | SnapState::Running | SnapState::NeedsYou | SnapState::Paused) {
            g.master.retry(id, now).map_err(|e| e.words)?;
            g.master.pause(id, true, now).map_err(|e| e.words)?;
        }
        let paused_by_signout = g.side.why.contains_key(id.as_str());
        let live = |g: &Inner| g.host.jobs().get(id).map(|j| j.phase.clone());
        match t.state {
            SnapState::Queued => {
                if item_state(g) == Some(ItemState::Queued) && !g.master.state().items[id].paused {
                    g.master.pause(id, true, now).map_err(|e| e.words)?;
                }
            }
            SnapState::Running | SnapState::NeedsYou | SnapState::Paused | SnapState::Done | SnapState::Merged | SnapState::Failed => {
                self.ensure_running(g, id, paused_by_signout, now);
                match t.state {
                    SnapState::Running => {
                        // the person (or the feature ledger's own resume) restarted the task by hand after a restart: the lease is
                        // confirmed now, and the executor is NOT asked to resume what already runs
                        if matches!(live(g), Some(JobPhase::Suspended { paused: false })) && !paused_by_signout {
                            g.side.on_card_since.remove(id.as_str());
                            g.confirm_lease(id, now);
                            g.effects.retain(|e| !matches!(e, Effect::Run { work, .. } if work == id));
                        }
                        // a card that was waiting and is gone: the person answered in the task manager (the task runs again)
                        g.card_gone(id, now);
                        let o = g.host.progress(id, &t.text, t.pct, t.cost_cents, t.tokens);
                        g.send(o, now);
                        if !paused_by_signout && g.master.state().items.get(id).map(|i| i.paused).unwrap_or(false) {
                            g.master.pause(id, false, now).map_err(|e| e.words)?;
                        }
                    }
                    SnapState::NeedsYou => {
                        if let (Some((cid, summary)), Some(JobPhase::Running)) = (t.card.clone(), live(g)) {
                            let o = g.host.needs_approval(id, Card { id: name_of(&cid, 128), summary: one_line(&summary, 120) });
                            g.send(o, now);
                        }
                    }
                    SnapState::Paused => {
                        if !g.master.state().items.get(id).map(|i| i.paused).unwrap_or(true) {
                            g.master.pause(id, true, now).map_err(|e| e.words)?;
                            g.confirm_lease(id, now);
                            g.effects.retain(|e| !matches!(e, Effect::Halt { work, .. } if work == id));
                        }
                    }
                    SnapState::Done | SnapState::Merged => {
                        g.card_gone(id, now);
                        if g.master.state().items.get(id).map(|i| !i.state.is_final()).unwrap_or(false) {
                            let summary = one_line(&t.text, 400);
                            let digest = iyakki_shared::clis::sha256_hex(format!("{}|{}", t.id, summary).as_bytes());
                            let o = g.host.done(id, ResultRef { digest: Digest(format!("sha256:{digest}")), size: 0, summary });
                            g.send(o, now);
                        }
                    }
                    SnapState::Failed => {
                        g.card_gone(id, now);
                        if g.master.state().items.get(id).map(|i| !i.state.is_final()).unwrap_or(false) {
                            let o = g.host.failed(id, &one_line(&t.text, 400), false);
                            g.send(o, now);
                        }
                    }
                    _ => {}
                }
            }
            SnapState::Discarded => {
                if g.master.state().items.get(id).map(|i| !i.state.is_final()).unwrap_or(false) {
                    for (_, m) in g.master.cancel(id, now).map_err(|e| e.words)? {
                        let o = g.host.on_msg(m, now);
                        g.effects.extend(o.effects);
                    }
                }
            }
            SnapState::Interrupted => {
                // a restart already suspended the job (see `restarted`); an interruption of a live one is given back as retryable
                if matches!(live(g), Some(JobPhase::Running)) {
                    let o = g.host.failed(id, &one_line(&t.text, 400), true);
                    g.send(o, now);
                    g.master.pause(id, true, now).map_err(|e| e.words)?;
                }
            }
        }
        Ok(())
    }

    /// Make sure the item is leased to this computer and started (a task that runs).
    fn ensure_running(&self, g: &mut Inner, id: &WorkId, paused_by_signout: bool, now: Tick) {
        let st = g.master.state().items.get(id).map(|i| (i.state, i.paused));
        if let Some((ItemState::Queued, paused)) = st {
            if paused && !paused_by_signout {
                let _ = g.master.pause(id, false, now);
            }
            g.drive(now);
        }
    }

    // -------------------------------------------------------------------------------------------------------------------- Keep and sign-out

    /// Is this session (workspace) marked "keep working when I sign out"? Default off.
    pub fn keep(&self, workspace: &str) -> bool {
        self.lock().side.keep.contains(&name_of(workspace, MAX_NAME))
    }

    /// The sessions marked Keep.
    pub fn kept(&self) -> Vec<String> {
        self.lock().side.keep.iter().cloned().collect()
    }

    pub fn set_keep(&self, workspace: &str, on: bool) -> Result<(), String> {
        let mut g = self.lock();
        let ws = name_of(workspace, MAX_NAME);
        if on {
            g.side.keep.insert(ws);
        } else {
            g.side.keep.remove(&ws);
        }
        g.save_side()
    }

    /// The person signs out. A Keep session goes on for work that needs no secret and no card; every other open item is stopped in words
    /// (paused, with the reason kept); an item that waits for a card keeps waiting. `home_locked`: the person's home is encrypted and is
    /// locked now: everything pauses with "home is locked" (a Keep session cannot go on without its folder).
    pub fn sign_out(&self, home_locked: bool) -> Result<SignOutReport, String> {
        let now = (self.clock)();
        let mut rep = SignOutReport::default();
        {
            let mut g = self.lock();
            let open: Vec<(WorkId, ItemState, bool, String, bool)> = g.master.state().items.values().filter(|i| !i.state.is_final()).map(|i| (i.spec.id.clone(), i.state, i.paused, i.spec.inputs.workspace.clone(), !i.spec.inputs.vault_names.is_empty())).collect();
            for (id, state, paused, ws, secret) in open {
                let name = id.to_string();
                let words = if home_locked {
                    Some("home is locked".to_string())
                } else if state == ItemState::NeedsApproval {
                    rep.waiting.push(name);
                    continue;
                } else if paused && state == ItemState::Queued {
                    // not started: nothing runs; it stays as it is
                    continue;
                } else if secret && g.side.keep.contains(&ws) {
                    Some("it needs a secret from the vault, which is locked after sign-out".to_string())
                } else if g.side.keep.contains(&ws) {
                    rep.continued.push(name);
                    continue;
                } else {
                    Some("you signed out and this session is not marked Keep".to_string())
                };
                if let Some(w) = words {
                    // a card that waits stays (the home being locked only pauses; the card is on disk)
                    if state == ItemState::NeedsApproval {
                        rep.waiting.push(name.clone());
                    }
                    if !paused {
                        g.master.pause(&id, true, now).map_err(|e| e.words)?;
                    }
                    g.side.why.insert(name.clone(), w.clone());
                    if state != ItemState::NeedsApproval {
                        rep.stopped.push((name, w));
                    }
                }
            }
            g.save_side()?;
            // the master tells the host "pause" with the next renewal: do that round now (for the paused items only) so the executor is told at once
            let paused: Vec<WorkId> = g.side.why.keys().map(|w| WorkId::new(w)).collect();
            for id in paused {
                g.confirm_lease(&id, now);
            }
            g.flush()?;
        }
        self.dispatch();
        Ok(rep)
    }

    /// The person signed in again: what a sign-out or a locked home paused goes on (the executor is asked to resume by the saved place).
    pub fn sign_in(&self) -> Result<Vec<String>, String> {
        let now = (self.clock)();
        let mut went = vec![];
        {
            let mut g = self.lock();
            let why: Vec<String> = g.side.why.keys().cloned().collect();
            for w in why {
                let id = WorkId::new(&w);
                if g.master.state().items.get(&id).map(|i| !i.state.is_final()).unwrap_or(false) {
                    let running = g.master.state().items[&id].state != ItemState::Queued;
                    g.master.pause(&id, false, now).map_err(|e| e.words)?;
                    if !running {
                        // never started: it is queued again for the task manager, which starts it (the observe call re-pauses it until then)
                        let _ = g.master.pause(&id, true, now);
                    }
                    went.push(w.clone());
                }
                g.side.why.remove(&w);
            }
            g.save_side()?;
            for w in &went {
                g.confirm_lease(&WorkId::new(w), now);
            }
            g.flush()?;
        }
        self.dispatch();
        Ok(went)
    }

    /// Why a queued item waits, in the executor's words (empty when it says nothing). F-IDE-94.
    pub fn waiting_why(&self, work: &str) -> String {
        self.lock().waits.get(work).cloned().unwrap_or_default()
    }

    /// The person answered the card of an item in the executor (KI-4061): the verdict is recorded as the model's own `approval_answered`, yes or no,
    /// instead of being guessed from the card having gone. `Ok(false)`: the item does not wait on that card (nothing is written).
    ///
    /// After a NO the model fails the item (`denied`). Today's executor lets the agent go on after a refused tool call (the refusal is the tool's
    /// result), so the item is sent round again in the same write: the trail reads card, answered no, running again, and a reader never sees it as
    /// failed in between. The executor is not asked to start or stop anything: the task already runs.
    pub fn card_answered(&self, work: &str, card: &str, approved: bool) -> Result<bool, String> {
        let now = (self.clock)();
        {
            let mut g = self.lock();
            let id = WorkId::new(&name_of(work, MAX_ID));
            let card = name_of(card, 128);
            let waits_on = g.host.jobs().get(&id).is_some_and(|j| j.phase == JobPhase::Waiting && j.card.as_ref().is_some_and(|c| c.id == card));
            if !waits_on {
                return Ok(false);
            }
            let o = g.host.approval(&id, approved);
            g.send(o, now);
            if !approved && matches!(g.master.state().items.get(&id).map(|i| i.state), Some(ItemState::Failed)) {
                g.master.retry(&id, now).map_err(|e| e.words)?;
                if g.master.state().items.get(&id).is_some_and(|i| i.paused) {
                    g.master.pause(&id, false, now).map_err(|e| e.words)?;
                }
                g.drive(now);
            }
            // nothing is started or stopped by an answer: the task runs on in the executor
            g.effects.retain(|e| !matches!(e, Effect::Run { work, .. } | Effect::Halt { work, .. } | Effect::Forget { work, .. } if *work == id));
            g.flush()?;
        }
        self.dispatch();
        Ok(true)
    }

    /// Why an item is paused after a sign-out or a locked home (empty when it is not).
    pub fn paused_why(&self, work: &str) -> String {
        self.lock().side.why.get(work).cloned().unwrap_or_default()
    }

    // -------------------------------------------------------------------------------------------------------------------- reading

    /// How is it going? Counts, who waits for a person, what is blocked and why, cost. Names and numbers only.
    pub fn digest(&self, workspace: Option<&str>) -> WorkDigest {
        let _ = self.settle_restart_cards();
        self.lock().master.digest(workspace.map(|w| name_of(w, MAX_NAME)).as_deref())
    }

    pub fn status(&self, work: &str) -> Result<WorkStatus, WorkError> {
        self.lock().master.status(&WorkId::new(work))
    }

    pub fn watch(&self, cursor: u64, max: usize) -> Watch {
        self.lock().master.watch(cursor, max.clamp(1, 500))
    }

    /// The words of an item's reason, for people.
    pub fn words_of(r: &Reason) -> String {
        reason_words(r)
    }

    /// The sessions (workspaces) that have items which are not final (F-IDE-94: the hub opens their managers again after a restart).
    pub fn open_sessions(&self) -> BTreeSet<String> {
        self.lock().master.state().items.values().filter(|i| !i.state.is_final()).map(|i| i.spec.inputs.workspace.clone()).collect()
    }

    /// The items of the ledger as rows for a list (F-IDE-104): those of one workspace or of all, the ones that wait for the person first, then the ones that
    /// run, then the ones that wait to start, then the ones that ended (the newest id first), at most `max` (1 to 200). Names and numbers only.
    pub fn items(&self, workspace: Option<&str>, max: usize) -> Vec<ItemRow> {
        let _ = self.settle_restart_cards();
        let ws = workspace.map(|w| name_of(w, MAX_NAME));
        let g = self.lock();
        let mut rows: Vec<ItemRow> = g
            .master
            .state()
            .items
            .values()
            .filter(|i| ws.as_deref().is_none_or(|w| i.spec.inputs.workspace == w))
            .map(|i| ItemRow { id: i.spec.id.to_string(), workspace: i.spec.inputs.workspace.clone(), title: i.spec.title.clone(), state: i.state, reason: i.reason.clone(), pct: i.pct, last_text: i.last_text.clone(), paused: i.paused, card: i.card.as_ref().map(|c| (c.id.clone(), c.summary.clone())), why_waits: g.waits.get(i.spec.id.as_str()).cloned().unwrap_or_default() })
            .collect();
        let rank = |r: &ItemRow| match r.state {
            ItemState::NeedsApproval => 0,
            ItemState::Running | ItemState::Leased => 1,
            ItemState::Queued | ItemState::Blocked => 2,
            _ => 3,
        };
        rows.sort_by(|a, b| rank(a).cmp(&rank(b)).then_with(|| if rank(a) == 3 { b.id.cmp(&a.id) } else { a.id.cmp(&b.id) }));
        rows.truncate(max.clamp(1, 200));
        rows
    }

    /// The ids of the items that are not final.
    pub fn open_items(&self) -> Vec<String> {
        self.lock().master.state().items.values().filter(|i| !i.state.is_final()).map(|i| i.spec.id.to_string()).collect()
    }
}

impl Inner {
    /// The number of records the file already holds: the master was recovered from them (`open` read them) plus none yet for the restart.
    fn file_len_hint(&self) -> usize {
        // the records read from the file are the master's first records; `master_started` of this restart is the one not written yet
        self.master.ledger().len().saturating_sub(1)
    }
}

// ------------------------------------------------------------------------------------------------------------------------------ one per person

fn registry() -> &'static Mutex<BTreeMap<PathBuf, Arc<WorkLedger>>> {
    static R: OnceLock<Mutex<BTreeMap<PathBuf, Arc<WorkLedger>>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(BTreeMap::new()))
}

/// The folder of a person's work ledger: beside their feature ledger, inside their home (so an encrypted home keeps it encrypted).
pub fn person_dir(data_dir: &Path, user: &str) -> Result<PathBuf, String> {
    if !iyakki_sec::policy::valid_username(user) {
        return Err(format!("“{user}” is not a valid account name"));
    }
    Ok(crate::scope::home_root_for_writes(user, data_dir).join(".data/ide/work"))
}

/// The one ledger of a person in this process (made on first use).
pub fn for_user(data_dir: &Path, user: &str) -> Result<Arc<WorkLedger>, String> {
    let dir = person_dir(data_dir, user)?;
    let mut r = registry().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(w) = r.get(&dir) {
        return Ok(w.clone());
    }
    let w = WorkLedger::open(&dir, system_clock())?;
    w.set_notice_target(&data_dir.join("inbox"), user);
    r.insert(dir, w.clone());
    Ok(w)
}

/// Forget the process's copy of a person's ledger (a test; a real sign-out keeps it, the file is the truth).
pub fn forget_user(data_dir: &Path, user: &str) {
    if let Ok(dir) = person_dir(data_dir, user) {
        registry().lock().unwrap_or_else(|e| e.into_inner()).remove(&dir);
    }
}

/// Does this person have a work ledger on disk? (A sign-out or a sign-in must not make one.)
pub fn exists(data_dir: &Path, user: &str) -> bool {
    person_dir(data_dir, user).map(|d| d.join("work.ledger").is_file()).unwrap_or(false)
}

/// The sign-in hook: what a sign-out or a locked home paused goes on. Nothing happens (and nothing is made) for a person with no ledger.
pub fn sign_in_if_any(data_dir: &Path, user: &str) -> Vec<String> {
    if !exists(data_dir, user) {
        return vec![];
    }
    match for_user(data_dir, user).and_then(|w| w.sign_in()) {
        Ok(v) => v,
        Err(e) => {
            log::warn!("work ledger: sign-in of {user}: {e}");
            vec![]
        }
    }
}

/// The sign-out hook of every ledger of this process (registered by `sessionend_hooks`): the person's Keep sessions go on, the rest stop in words.
/// `home_locked` is asked of the caller (the encrypted home's state).
pub fn end_session(data_dir: &Path, user: &str, home_locked: bool) -> SignOutReport {
    if !exists(data_dir, user) {
        return SignOutReport::default();
    }
    match for_user(data_dir, user).and_then(|w| w.sign_out(home_locked)) {
        Ok(r) => r,
        Err(e) => {
            log::warn!("work ledger: sign-out of {user}: {e}");
            SignOutReport::default()
        }
    }
}

#[cfg(test)]
#[path = "work_ledger_tests.rs"]
mod tests;
