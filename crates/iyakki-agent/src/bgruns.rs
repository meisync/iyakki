//! Workspace agents that work in the background (D-BGAGENTS-1, owner 2026-12-08: "workspace agents works in background").
//!
//! WHAT: a run of a workspace's agent (the built-in loop or an external coding agent: both are a `RunHandle`) that BELONGS TO THE CORE, not to the AI IDE's
//! panel. [`BgRuns::start`] makes a small file for the run, gives it to a detached thread of the core that drives the handle, and returns at once; the person
//! may leave the IDE, switch computer, close the lid of the master or have the screen program restart: the thread goes on and the file says where it stands.
//!
//! WHERE IT RUNS: on the host the work was assigned to (`host`; only `local` today) and, by design, inside the workspace's toolbox: a command line goes
//! through `toolbox_run` (`toolbox_run.rs`: one short-lived hardened pod in the computer's own developer namespace, copy in, patch out, no token, no host
//! path, deny-all network). The [`Starter`] is the seam where that is decided. HONEST STATE: [`HubStarter`], the real one, runs the core's task runner in the
//! workspace folder and does NOT yet send its commands through the toolbox nor give the loop the no-timer approval wait (KI-5958, KI-5959); the chain
//! "run, then toolbox, then review" is proved with fakes (`bgruns_tests`) only.
//!
//! STRATEGY: the run carries the workspace's Strategy (Manual, Accept edits, Plan, Auto, Hands-off with the boxes that are ticked). The loop applies it; a
//! start can only NARROW it (Auto and Hands-off are the workspace's own choice behind their Allow card). A call the strategy does not answer becomes a
//! PENDING APPROVAL: written to the run's file, shown as the item's card, answered only by the person (`answer`), with NO timer and no master call; the
//! never-pre-approved items (licences, trust switches, passwords and users, vault unlock, disks, sudo ...) are marked [`Card::never`] and always wait here.
//!
//! REPORTING: every run is an item `bg-<id>` of the person's work ledger (so `work_status`, `work_digest`, `work_watch` and the phone's watcher see it with
//! its one short line; an approval waits as the item's card, which is what the phone's notice "An agent needs you" is made from). A run that finishes with
//! changes ends as `review`: a patch of what changed is kept (outside the workspace, so the agent cannot edit it), the item waits for the person, and the
//! inbox gets one notice. `forget` is the person's "seen it": it drops the item, the patch and the notice.
//!
//! WAITING AND BLOCKED (F-IDE-163, owner 2026-12-10): a run that waits for a card (`needs_approval`) or says it cannot go on (`blocked`, the agent's tool
//! `report_blocked`, `bgblock.rs`; or the loop's `RunEvent::Blocked`) is PARKED: its driver thread ends and keeps the run's handle in a table, the run's file
//! carries the reason, the run no longer counts against [`MAX_RUNNING`] (only runs that really work do; [`MAX_WAITING`] bounds the parked ones), and the
//! person's answer (the existing inbox path: allow, deny, or a typed answer with `work_tell` for the kinds that take words) starts a driver again that goes
//! on exactly where the loop was. The loop's own thread of the runner sleeps on its channel (no timer, no polling). The ledger item is `NeedsYou` with the
//! card, so the person's notice (once per card) and the phone's "An agent needs you" come from the existing ledger; the chat wake is the pending-work ledger's
//! `work` ticket with `when_waiting`.
//!
//! LIMITS (honest): a run does not survive a restart of the CORE itself (the agent loop's state is in memory): it ends `interrupted` with the words, and the
//! person starts it again; at most [`MAX_RUNNING`] runs per person; the changes the toolbox brings back are already in the workspace folder when the run
//! ends (like the interactive agent's edits), the kept patch is for review and for undoing (`git apply -R`).
//!
//! HOW TO REMOVE: delete this file, `bgruns_tests.rs`, `bgtools.rs`, the `mod` lines, the `bgruns::` lines in `work_hub.rs` and `work_facet.rs` and the
//! `bgtools` lines in `devmode/restarttools.rs`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use iyakki_shared::agent::{CallInfo, RunEvent, RunHandle, Verdict};
use iyakki_shared::strategy::Strategy;
use serde::{Deserialize, Serialize};

use crate::work_ledger::{for_user, name_of, SnapState, TaskSnap};

/// The prefix of the work id of a background run.
pub const PREFIX: &str = "bg-";
/// At most this many background runs go at once for one person.
pub const MAX_RUNNING: usize = 4;
/// At most this many runs of one person wait parked (a card or a block); each keeps the loop's state in memory.
pub const MAX_WAITING: usize = 16;
/// Finished runs kept per person (the oldest go first).
const KEEP_FINISHED: usize = 30;
/// A card waits as long as the person takes: the loop's own timeout (10 minutes) must never answer for a background run. A starter gives the loop this.
pub const APPROVAL_WAIT: Duration = Duration::from_secs(60 * 60 * 24 * 30);
const MAX_GOAL: usize = 8000;
/// The card of a finished run that waits for the person's review.
pub const REVIEW_CARD: &str = "review";

pub fn work_id(run: &str) -> String {
    format!("{PREFIX}{run}")
}

pub fn run_of(work: &str) -> Option<&str> {
    work.strip_prefix(PREFIX).filter(|j| !j.is_empty())
}

/// What a start needs.
#[derive(Clone, Debug)]
pub struct Spec {
    pub user: String,
    /// The workspace's name (the session the ledger groups by).
    pub workspace: String,
    pub folder: PathBuf,
    pub goal: String,
    /// `builtin`, `claude-code`, ...
    pub agent: String,
    /// `local`, or the paired computer the work was assigned to.
    pub host: String,
    pub strategy: Strategy,
}

/// Makes the run's agent loop. The real one is [`HubStarter`]; it must give the loop [`APPROVAL_WAIT`] and route command lines to the toolbox.
pub trait Starter: Send + Sync {
    fn start(&self, spec: &Spec, id: &str) -> Result<RunHandle, String>;
}

/// The way to another computer of the fleet (F-IDE-161): the run is handed to the work master as an item pinned to that computer; the core of
/// that computer runs it and says where it stands. The real one is `bgroute::HubRoute`.
pub trait RemoteRoute: Send + Sync {
    /// Hand the run to `spec.host`; the id of the work item that stands for it.
    fn assign(&self, spec: &Spec, run: &str) -> Result<String, String>;
    /// Where the item stands: `running`, `needs_approval`, `done`, `failed` or `stopped`, and one line in words.
    fn state(&self, work: &str) -> Result<(String, String), String>;
    fn cancel(&self, work: &str) -> Result<(), String>;
}

/// The approval a run waits on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    pub id: String,
    pub summary: String,
    /// Why no strategy or box may answer it (the never-pre-approved list), else `None`.
    pub never: Option<String>,
    /// The person's answer was handed to the run (it is answered once only).
    #[serde(default)]
    pub sent: bool,
}

/// Why a run is blocked (F-IDE-163): plain strings, so a reader of the snapshot needs nothing else.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blocked {
    /// `needs_answer`, `needs_secret`, `needs_tool`, `failed_dependency`, `refused` or `other`.
    pub kind: String,
    pub reason: String,
    pub need: String,
    /// Unix seconds when it began to wait.
    pub since: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Rec {
    id: String,
    workspace: String,
    folder: PathBuf,
    host: String,
    agent: String,
    strategy: String,
    title: String,
    /// running, needs_approval, blocked, review, done, failed, stopped, interrupted
    state: String,
    line: String,
    card: Option<Card>,
    /// The person's answer to the card, until the run's driver hands it on.
    answer: Option<(String, bool)>,
    /// `go`, `stop` or `pause`.
    control: String,
    base_tree: Option<String>,
    patch: Option<PathBuf>,
    changed: u32,
    tokens: u64,
    cost_cents: u64,
    started: i64,
    updated_ms: u64,
    boot: String,
    /// The work item on the other computer, for a run assigned to a paired computer.
    #[serde(default)]
    remote: Option<String>,
    /// Why the run waits as `blocked` (kept in `interrupted` too, so a restart does not lose the reason).
    #[serde(default)]
    blocked: Option<Blocked>,
}

/// A run that waits for the person (a card or a block): parked, no slot.
fn is_waiting(s: &str) -> bool {
    matches!(s, "needs_approval" | "blocked")
}

fn is_final(s: &str) -> bool {
    matches!(s, "review" | "done" | "failed" | "stopped" | "interrupted" | "paused")
}

/// What the list and the tools show of a run: names, numbers and one line; never the goal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BgView {
    pub id: String,
    pub workspace: String,
    pub folder: PathBuf,
    pub host: String,
    pub agent: String,
    pub strategy: String,
    pub title: String,
    pub state: String,
    pub line: String,
    pub card: Option<Card>,
    pub changed: u32,
    pub patch: Option<PathBuf>,
    pub started: i64,
    pub tokens: u64,
    pub cost_cents: u64,
    /// Set while the run is `blocked` (and in `interrupted` after a restart that found it blocked).
    pub blocked: Option<Blocked>,
}

fn view_of(r: &Rec) -> BgView {
    BgView { id: r.id.clone(), workspace: r.workspace.clone(), folder: r.folder.clone(), host: r.host.clone(), agent: r.agent.clone(), strategy: r.strategy.clone(), title: r.title.clone(), state: r.state.clone(), line: r.line.clone(), card: r.card.clone(), changed: r.changed, patch: r.patch.clone(), started: r.started, tokens: r.tokens, cost_cents: r.cost_cents, blocked: r.blocked.clone() }
}

fn one_line(s: &str, max: usize) -> String {
    let t: String = crate::bugs::redact(s).chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut end = t.len().min(max);
    while !t.is_char_boundary(end) {
        end -= 1;
    }
    t[..end].to_string()
}

fn now_secs() -> i64 {
    iyakki_clock::now_unix()
}

pub struct BgRuns {
    data: PathBuf,
    starter: Mutex<Option<Arc<dyn Starter>>>,
    route: Mutex<Option<Arc<dyn RemoteRoute>>>,
    /// The runs whose thread is in this process: (person, run).
    driving: Mutex<BTreeMap<(String, String), ()>>,
    /// The runs that wait for the person: no thread, only the handle (F-IDE-163).
    parked: Mutex<BTreeMap<(String, String), Parked>>,
    /// The wait of a block the agent's tool raised.
    gates: Mutex<BTreeMap<(String, String), Arc<crate::bgblock::BlockGate>>>,
}

/// A run that waits: its handle and what the loop said meanwhile (read when someone looks, never by a thread of its own).
struct Parked {
    handle: RunHandle,
    backlog: std::collections::VecDeque<RunEvent>,
}

fn registry() -> &'static Mutex<BTreeMap<PathBuf, Arc<BgRuns>>> {
    static R: OnceLock<Mutex<BTreeMap<PathBuf, Arc<BgRuns>>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(BTreeMap::new()))
}

fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl BgRuns {
    /// The background runs of this data folder (one object per folder; a second `open` shares the starter and the threads).
    pub fn open(data: &Path) -> Arc<BgRuns> {
        locked(registry()).entry(data.to_path_buf()).or_insert_with(|| Arc::new(BgRuns { data: data.to_path_buf(), starter: Mutex::new(None), route: Mutex::new(None), driving: Mutex::new(BTreeMap::new()), parked: Mutex::new(BTreeMap::new()), gates: Mutex::new(BTreeMap::new()) })).clone()
    }

    /// A restart of the core drops every thread; a test says so.
    #[cfg(test)]
    pub(crate) fn lose_threads(&self) {
        locked(&self.driving).clear();
        locked(&self.parked).clear();
        locked(&self.gates).clear();
    }

    /// How many driver threads of runs go in this process (a parked run has none).
    pub fn driver_threads(&self) -> usize {
        locked(&self.driving).len()
    }

    /// How many runs wait parked in this process (a card or a block).
    pub fn parked_runs(&self) -> usize {
        locked(&self.parked).len()
    }

    /// How many of the person's runs use a slot of [`MAX_RUNNING`]: the ones that really work.
    pub fn slots_used(&self, user: &str) -> usize {
        self.all(user).iter().filter(|r| r.state == "running").count()
    }

    /// The gate of a blocked run's sleeping call (a test releases it when it simulates a restart).
    #[cfg(test)]
    pub(crate) fn gate_of(&self, user: &str, id: &str) -> Option<Arc<crate::bgblock::BlockGate>> {
        locked(&self.gates).get(&(user.to_string(), id.to_string())).cloned()
    }

    /// A route to the fleet is set (the composition root did it).
    pub fn has_route(&self) -> bool {
        locked(&self.route).is_some()
    }

    pub fn set_route(&self, r: Arc<dyn RemoteRoute>) {
        *locked(&self.route) = Some(r);
    }

    pub fn set_starter(&self, s: Arc<dyn Starter>) {
        *locked(&self.starter) = Some(s);
    }

    fn folder(&self, user: &str) -> Result<PathBuf, String> {
        if !iyakki_sec::policy::valid_username(user) {
            return Err(format!("“{user}” is not a valid account name"));
        }
        Ok(self.data.join("bgruns").join(user))
    }

    pub fn file_of(&self, user: &str, id: &str) -> Result<PathBuf, String> {
        if id.is_empty() || id.len() > 24 || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err("a run name is letters and digits (at most 24)".into());
        }
        Ok(self.folder(user)?.join(format!("{id}.json")))
    }

    fn read(&self, user: &str, id: &str) -> Option<Rec> {
        serde_json::from_str(&std::fs::read_to_string(self.file_of(user, id).ok()?).ok()?).ok()
    }

    fn write(&self, user: &str, r: &Rec) -> Result<(), String> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let f = self.file_of(user, &r.id)?;
        std::fs::create_dir_all(f.parent().ok_or("no folder")?).map_err(|e| format!("cannot keep the run: {e}"))?;
        let tmp = f.with_extension("tmp");
        let mut o = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp).map_err(|e| format!("cannot keep the run: {e}"))?;
        o.write_all(&serde_json::to_vec(r).map_err(|e| e.to_string())?).map_err(|e| format!("cannot keep the run: {e}"))?;
        std::fs::rename(&tmp, &f).map_err(|e| format!("cannot keep the run: {e}"))
    }

    fn all(&self, user: &str) -> Vec<Rec> {
        let Ok(dir) = self.folder(user) else { return vec![] };
        let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
        let mut v: Vec<Rec> = rd.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "json")).filter_map(|e| serde_json::from_str(&std::fs::read_to_string(e.path()).ok()?).ok()).collect();
        v.sort_by_key(|r| (r.started, r.id.clone()));
        v
    }

    /// Change one run's file under a short lock-free read-modify-write: the driver and the person's calls both go through here.
    fn update(&self, user: &str, id: &str, f: impl FnOnce(&mut Rec)) -> Option<Rec> {
        static GUARD: Mutex<()> = Mutex::new(());
        let _g = locked(&GUARD);
        let mut r = self.read(user, id)?;
        f(&mut r);
        r.updated_ms = iyakki_shared::jobs::now_ms();
        if let Err(e) = self.write(user, &r) {
            log::warn!("background run {id}: {e}");
        }
        Some(r)
    }

    pub fn get(&self, user: &str, id: &str) -> Result<BgView, String> {
        self.read(user, id).map(|r| view_of(&r)).ok_or_else(|| format!("no background run {id} in your runs"))
    }

    pub fn list(&self, user: &str) -> Vec<BgView> {
        self.all(user).iter().map(view_of).collect()
    }

    /// Start a run. Refused in words: no goal, a folder that is not a whole path, too many runs, no starter, or the starter's own refusal (nothing is left behind).
    pub fn start(self: &Arc<Self>, spec: Spec) -> Result<String, String> {
        self.folder(&spec.user)?;
        let goal = spec.goal.trim().to_string();
        if goal.is_empty() || goal.len() > MAX_GOAL {
            return Err(format!("say the goal of the run in words (1 to {MAX_GOAL} characters)"));
        }
        if !spec.folder.is_absolute() || !spec.folder.is_dir() {
            return Err("name the workspace by its whole folder path; the folder must exist".into());
        }
        // R-5 (D-SECR-5): the folder confinement and the toolbox cover the built-in agent's tools only; an external coding agent brings its own shell
        // and file tools, which would write wherever the core can. Refused until its shell goes through the toolbox.
        if !matches!(spec.agent.trim(), "" | "builtin") {
            return Err(format!("a background run uses the built-in agent only: {} has its own shell and file tools, which cannot be kept inside the workspace yet. Start it as a normal task in the IDE, or choose the built-in agent", one_line(spec.agent.trim(), 32)));
        }
        if self.slots_used(&spec.user) >= MAX_RUNNING {
            return Err(format!("{MAX_RUNNING} background runs are already running: stop one or wait for one to end"));
        }
        if self.all(&spec.user).iter().filter(|r| is_waiting(&r.state)).count() >= MAX_WAITING {
            return Err(format!("{MAX_WAITING} background runs already wait for you (a card or a block): answer or stop some first"));
        }
        self.check_folder_claim(&spec)?;
        let host = spec.host.trim().to_string();
        let remote_host = !matches!(host.as_str(), "" | "local");
        let route = if remote_host { Some(locked(&self.route).clone().ok_or_else(|| format!("this computer cannot hand a background run to {} yet (it has no link to the fleet)", one_line(&host, 64)))?) } else { None };
        let starter = locked(&self.starter).clone();
        if !remote_host && starter.is_none() {
            return Err("background runs are not available on this computer yet (no agent is connected to the core)".into());
        }
        static N: AtomicU64 = AtomicU64::new(0);
        let id = format!("b{:x}{:x}", now_secs(), N.fetch_add(1, Ordering::SeqCst) + u64::from(std::process::id() % 4096) * 4096);
        // a run for another computer is handed over; the loop never runs here, and the workspace of that computer is its own
        let (handle, remote) = match (&route, &starter) {
            (Some(route), _) => (None, Some(route.assign(&spec, &id)?)),
            (None, Some(starter)) => (Some(starter.start(&spec, &id)?), None),
            (None, None) => return Err("background runs are not available on this computer yet (no agent is connected to the core)".into()),
        };
        let rec = Rec {
            id: id.clone(),
            workspace: name_of(&spec.workspace, 128),
            folder: spec.folder.clone(),
            host: one_line(&spec.host, 64),
            agent: one_line(&spec.agent, 32),
            strategy: spec.strategy.name().to_string(),
            title: one_line(&goal, 60),
            state: "running".into(),
            line: "starting".into(),
            card: None,
            answer: None,
            control: "go".into(),
            base_tree: if remote.is_some() { None } else { snapshot(&spec.folder, &self.scratch(&spec.user)) },
            patch: None,
            changed: 0,
            tokens: 0,
            cost_cents: 0,
            started: now_secs(),
            updated_ms: iyakki_shared::jobs::now_ms(),
            boot: crate::work_chat::boot(),
            remote: remote.clone(),
            blocked: None,
        };
        if let Err(e) = self.write(&spec.user, &rec) {
            if let (Some(h), None) = (&handle, &remote) {
                h.cancel();
            }
            if let (Some(route), Some(work)) = (&route, &remote) {
                let _ = route.cancel(work);
            }
            return Err(e);
        }
        let Some(handle) = handle else {
            self.update(&spec.user, &id, |r| r.line = one_line(&format!("handed to {host}"), 160));
            self.sync(&spec.user);
            return Ok(id);
        };
        self.spawn_drive(&spec.user, &id, handle, std::collections::VecDeque::new())?;
        self.sync(&spec.user);
        Ok(id)
    }

    /// One workspace never works in another's folder (F-IDE-162): a start whose folder is (or links to) the folder of ANOTHER workspace that is running,
    /// or lies inside it or around it, is refused in words. The same workspace may run again in its own folder. Runs on other computers have no folder here.
    fn check_folder_claim(&self, spec: &Spec) -> Result<(), String> {
        let mine = std::fs::canonicalize(&spec.folder).map_err(|e| format!("the workspace folder cannot be read: {e}"))?;
        let name = name_of(&spec.workspace, 128);
        for r in self.all(&spec.user).into_iter().filter(|r| !is_final(&r.state) && r.remote.is_none()) {
            let Ok(other) = std::fs::canonicalize(&r.folder) else { continue };
            let clash = if other == mine { r.workspace != name } else { other.starts_with(&mine) || mine.starts_with(&other) };
            if clash {
                return Err(format!("this folder overlaps the folder of the workspace “{}” that is running ({}): one workspace never works in another's folder; stop that one first or pick another folder", r.workspace, other.display()));
            }
        }
        Ok(())
    }

    fn scratch(&self, user: &str) -> PathBuf {
        self.folder(user).unwrap_or_else(|_| self.data.join("bgruns")).join(".tmp")
    }

    /// Give a run's handle to a new driver thread of the core.
    fn spawn_drive(self: &Arc<Self>, user: &str, id: &str, handle: RunHandle, backlog: std::collections::VecDeque<RunEvent>) -> Result<(), String> {
        locked(&self.driving).insert((user.to_string(), id.to_string()), ());
        let me = self.clone();
        let (u, rid) = (user.to_string(), id.to_string());
        std::thread::Builder::new().name(format!("bgrun-{id}")).spawn(move || me.drive(&u, &rid, handle, backlog)).map(|_| ()).map_err(|e| {
            locked(&self.driving).remove(&(user.to_string(), id.to_string()));
            format!("cannot start the run's thread: {e}")
        })
    }

    /// The person answered, or asked to stop or pause: a parked run gets a driver thread again (nothing happens for a run that is not parked).
    fn wake(self: &Arc<Self>, user: &str, id: &str) {
        let key = (user.to_string(), id.to_string());
        let Some(p) = locked(&self.parked).remove(&key) else { return };
        if let Err(e) = self.spawn_drive(user, id, p.handle, p.backlog) {
            log::warn!("background run {id}: {e}");
            self.finish(user, id, "failed", &e);
        }
    }

    /// Park the run's handle (the driver ends) unless the answer or a control came in meanwhile (or the loop said something); the handle comes back then.
    fn park(&self, user: &str, id: &str, handle: RunHandle, backlog: std::collections::VecDeque<RunEvent>) -> Result<(), (RunHandle, std::collections::VecDeque<RunEvent>)> {
        let key = (user.to_string(), id.to_string());
        locked(&self.parked).insert(key.clone(), Parked { handle, backlog });
        let still = self.read(user, id).is_some_and(|r| is_waiting(&r.state) && r.answer.is_none() && r.control == "go" && r.card.as_ref().is_none_or(|c| !c.sent));
        if still {
            return Ok(());
        }
        // an answer slipped in between the check and the insert: take the handle back and go on driving
        locked(&self.parked).remove(&key).map_or(Ok(()), |p| Err((p.handle, p.backlog)))
    }

    /// Look at the parked runs of this person (no thread does it: whoever syncs does): what a loop said while its run waits is kept, and a run whose loop
    /// said something or is gone gets its driver back, so an end, a usage line or a crash is never missed.
    fn poll_parked(self: &Arc<Self>, user: &str) {
        let keys: Vec<(String, String)> = locked(&self.parked).keys().filter(|k| k.0 == user).cloned().collect();
        for k in keys {
            let wake = {
                let mut g = locked(&self.parked);
                let Some(p) = g.get_mut(&k) else { continue };
                let mut gone = false;
                loop {
                    match p.handle.events.try_recv() {
                        Ok(ev) => p.backlog.push_back(ev),
                        Err(std::sync::mpsc::TryRecvError::Empty) => break,
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            gone = true;
                            break;
                        }
                    }
                }
                gone || !p.backlog.is_empty()
            };
            if wake {
                self.wake(user, &k.1);
            }
        }
    }

    fn drive(self: &Arc<Self>, user: &str, id: &str, handle: RunHandle, backlog: std::collections::VecDeque<RunEvent>) {
        let (mut handle, mut backlog) = (handle, backlog);
        let mut calls: BTreeMap<String, CallInfo> = BTreeMap::new();
        let mut cancelled = false;
        let mut ended = false;
        while !ended {
            if let Some(r) = self.read(user, id) {
                if r.control == "stop" && !cancelled {
                    handle.cancel();
                    cancelled = true;
                    self.update(user, id, |r| r.line = "stopping".into());
                } else if r.control == "pause" && !cancelled {
                    handle.pause();
                    cancelled = true;
                    self.update(user, id, |r| r.line = "pausing".into());
                }
                if let Some((cid, allow)) = r.answer.clone() {
                    handle.decide(&cid, if allow { Verdict::Approve } else { Verdict::Deny });
                    self.update(user, id, |r| {
                        r.answer = None;
                        if let Some(c) = r.card.as_mut().filter(|c| c.id == cid) {
                            c.sent = true;
                        }
                    });
                }
                // a run that waits for the person needs no thread: park the handle until the answer (or a stop) wakes it
                // a loop that said something or is gone is not parked (it would be woken again at once): its words are read first
                let mut gone = false;
                loop {
                    match handle.events.try_recv() {
                        Ok(ev) => backlog.push_back(ev),
                        Err(std::sync::mpsc::TryRecvError::Empty) => break,
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            gone = true;
                            break;
                        }
                    }
                }
                if !gone && backlog.is_empty() && is_waiting(&r.state) && r.answer.is_none() && r.control == "go" && r.remote.is_none() && r.card.as_ref().is_none_or(|c| !c.sent) {
                    match self.park(user, id, handle, std::mem::take(&mut backlog)) {
                        Ok(()) => {
                            locked(&self.driving).remove(&(user.to_string(), id.to_string()));
                            self.sync(user);
                            return;
                        }
                        Err((h, b)) => {
                            handle = h;
                            backlog = b;
                        }
                    }
                }
            }
            if let Some(ev) = backlog.pop_front() {
                ended = self.event(user, id, ev, &mut calls);
                continue;
            }
            match handle.events.recv_timeout(Duration::from_millis(100)) {
                Ok(ev) => ended = self.event(user, id, ev, &mut calls),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    self.finish(user, id, "failed", "the run ended without a result");
                    ended = true;
                }
            }
        }
        locked(&self.driving).remove(&(user.to_string(), id.to_string()));
        if let Some(g) = locked(&self.gates).remove(&(user.to_string(), id.to_string())) {
            g.cancel();
        }
        self.sync(user);
    }

    /// The run cannot go on: the file says `blocked` with the reason and the card the person answers (F-IDE-163). `card` is the id the answer comes back
    /// under (the tool's own: [`crate::bgblock::CARD`]).
    fn mark_blocked(self: &Arc<Self>, user: &str, id: &str, card: &str, kind: &str, reason: &str, need: &str) {
        let (kind, reason, need) = (crate::bgblock::kind_of(kind), one_line(reason, 300), one_line(need, 200));
        let never = (kind == "needs_secret").then(|| "a secret is given by you in the vault, never typed to an agent".to_string());
        let summary = format!("Blocked ({kind}): {reason}{}", if need.is_empty() { String::new() } else { format!(". Needs: {need}") });
        self.update(user, id, |r| {
            if is_final(&r.state) {
                return;
            }
            r.state = "blocked".into();
            r.line = one_line(&format!("blocked: {reason}"), 200);
            r.card = Some(Card { id: card.to_string(), summary: one_line(&summary, 300), never, sent: false });
            r.answer = None;
            r.blocked = Some(Blocked { kind: kind.to_string(), reason: reason.clone(), need: need.clone(), since: now_secs() });
        });
        self.sync(user);
    }

    /// The agent's tool says it is blocked: the file says so and the call gets the gate it sleeps on until the person answers or the run stops.
    pub(crate) fn raise_block(self: &Arc<Self>, user: &str, id: &str, kind: &str, reason: &str, need: &str) -> Arc<crate::bgblock::BlockGate> {
        let gate = crate::bgblock::BlockGate::new();
        if self.read(user, id).is_none_or(|r| is_final(&r.state) || r.control != "go") {
            gate.cancel();
            return gate;
        }
        locked(&self.gates).insert((user.to_string(), id.to_string()), gate.clone());
        self.mark_blocked(user, id, crate::bgblock::CARD, kind, reason, need);
        gate
    }

    /// The person's release of a block: allow ("it is fixed, go on") or deny ("no: do not do that; finish what you can"), through the card.
    fn answer_block(self: &Arc<Self>, user: &str, r: &Rec, card: &str, allow: bool) -> Result<(), String> {
        if !r.card.as_ref().is_some_and(|c| c.id == card && !c.sent) || r.answer.is_some() {
            return Err("that approval is not waiting in this run".into());
        }
        let gate = locked(&self.gates).remove(&(user.to_string(), r.id.clone()));
        match gate {
            Some(g) => {
                g.answer(if allow { Ok("The person says the cause is fixed or answered outside this run: go on from where you were.".into()) } else { Err("The person refused: do not do what you were blocked on. Finish what you can without it, then say plainly what is left.".into()) });
                self.update(user, &r.id, |x| {
                    x.state = "running".into();
                    x.line = if allow { "going on: the person released the block".into() } else { "going on: the person refused, working without it".into() };
                    x.card = None;
                    x.blocked = None;
                });
                self.sync(user);
            }
            // a block the loop reported as an event: the loop waits for a decision under the card's id
            None => {
                self.update(user, &r.id, |x| x.answer = Some((card.to_string(), allow)));
            }
        }
        log::info!("work.answer: {} block answered {}", work_id(&r.id), if allow { "yes" } else { "no" });
        self.wake(user, &r.id);
        Ok(())
    }

    /// The person's typed answer to a block (the kinds that take words; a secret never): the words are the agent's tool result and are kept nowhere.
    pub fn unblock(self: &Arc<Self>, user: &str, id: &str, words: &str) -> Result<(), String> {
        let r = self.read(user, id).ok_or_else(|| format!("no background run {id} in your runs"))?;
        if r.remote.is_some() {
            return Err(format!("this run is on {}: its block is answered on that computer", r.host));
        }
        let Some(b) = r.blocked.as_ref().filter(|_| r.state == "blocked") else {
            return Err(crate::work_hub::inbox::BG_RUN_NO_TELL.into());
        };
        if b.kind == "needs_secret" {
            return Err("this run needs a secret: put it in the vault yourself, then allow the card; a secret is never typed into a message".into());
        }
        let words = words.trim();
        if words.is_empty() || words.chars().count() > 4000 {
            return Err("write the answer first (at most 4000 characters)".into());
        }
        let gate = locked(&self.gates).remove(&(user.to_string(), id.to_string())).ok_or("this block was raised by the loop itself and takes allow or deny only (the card), not words")?;
        gate.answer(Ok(format!("The person answered: {words}")));
        self.update(user, id, |x| {
            x.state = "running".into();
            x.line = "going on: the person answered".into();
            x.card = None;
            x.blocked = None;
        });
        self.sync(user);
        log::info!("work.answer: {} block answered with {} characters", work_id(id), words.chars().count());
        self.wake(user, id);
        Ok(())
    }

    /// One event of the loop. Returns true when the run is over.
    fn event(self: &Arc<Self>, user: &str, id: &str, ev: RunEvent, calls: &mut BTreeMap<String, CallInfo>) -> bool {
        match ev {
            RunEvent::Model { text, calls: cs } => {
                let line = match cs.first() {
                    Some(c) => format!("running {}", c.name),
                    None if !text.trim().is_empty() => text,
                    None => return false,
                };
                for c in cs {
                    calls.insert(c.id.clone(), c);
                }
                self.update(user, id, |r| r.line = one_line(&line, 160));
            }
            RunEvent::Blocked { id: cid, kind, reason, need } => {
                self.mark_blocked(user, id, &cid, &kind, &reason, &need);
                return false;
            }
            RunEvent::Approval { id: cid, name, summary, .. } => {
                let never = calls.get(&cid).map_or_else(|| iyakki_shared::strategy::never_preapprovable(&name, &serde_json::Value::Null), |c| iyakki_shared::strategy::never_preapprovable(&c.name, &c.args)).map(str::to_string);
                self.update(user, id, |r| {
                    r.state = "needs_approval".into();
                    r.line = one_line(&format!("waits for you: {summary}"), 160);
                    r.card = Some(Card { id: cid.clone(), summary: one_line(&summary, 200), never, sent: false });
                    r.answer = None;
                    r.blocked = None;
                });
            }
            RunEvent::Decision { id: cid, .. } => {
                self.update(user, id, |r| {
                    if r.card.as_ref().is_some_and(|c| c.id == cid) {
                        r.card = None;
                        r.blocked = None;
                        r.state = "running".into();
                        r.line = "going on".into();
                    }
                });
            }
            RunEvent::ToolResult { name, ok, .. } => {
                self.update(user, id, |r| r.line = format!("{name} {}", if ok { "done" } else { "failed" }));
            }
            RunEvent::Usage { tokens, cost_cents, .. } => {
                self.update(user, id, |r| {
                    r.tokens = tokens;
                    r.cost_cents = cost_cents.max(0.0) as u64;
                });
            }
            RunEvent::Final { text } => {
                self.finish(user, id, "done", &text);
                return true;
            }
            RunEvent::Failed { error } => {
                self.finish(user, id, "failed", &error);
                return true;
            }
            RunEvent::Stopped { reason } => {
                self.finish(user, id, "stopped", &reason);
                return true;
            }
            _ => {}
        }
        self.sync(user);
        false
    }

    /// The run is over: keep the review patch, the words and one notice.
    fn finish(self: &Arc<Self>, user: &str, id: &str, how: &str, words: &str) {
        let Some(r) = self.read(user, id) else { return };
        let mut state = how.to_string();
        let (mut patch, mut changed) = (None, 0u32);
        if how == "done" || how == "failed" {
            if let (Some(base), Some(end)) = (r.base_tree.as_deref(), snapshot(&r.folder, &self.scratch(user))) {
                if base != end {
                    let out = self.folder(user).map(|d| d.join(format!("{id}.patch"))).unwrap_or_default();
                    if let Some(n) = write_patch(&r.folder, base, &end, &out) {
                        patch = Some(out);
                        changed = n;
                    }
                }
            }
        }
        if how == "done" && changed > 0 {
            state = "review".into();
        }
        if how == "stopped" && r.control == "pause" {
            state = "paused".into();
        }
        let line = match (state.as_str(), changed) {
            ("review", n) => format!("finished: {n} file{} changed, the patch is ready to review. {}", if n == 1 { "" } else { "s" }, one_line(words, 100)),
            ("done", _) => format!("finished: nothing changed. {}", one_line(words, 100)),
            ("failed", _) => format!("failed: {}", one_line(words, 160)),
            ("paused", _) => format!("paused where it was: {}", one_line(words, 120)),
            _ => format!("stopped: {}", one_line(words, 120)),
        };
        let r2 = self.update(user, id, |r| {
            r.state = state.clone();
            r.line = one_line(&line, 200);
            // a finished run with changes waits as a card: allow = keep the changes, deny = undo them with the kept patch
            r.card = (state == "review").then(|| Card { id: REVIEW_CARD.into(), summary: format!("Review {changed} changed file{} of the background run: allow keeps them, deny takes them back", if changed == 1 { "" } else { "s" }), never: None, sent: false });
            r.answer = None;
            r.patch = patch.clone();
            r.changed = changed;
        });
        if let (Some(r), true) = (r2, how != "stopped") {
            let inbox = iyakki_shared::inbox::Inbox::new(&self.data.join("inbox"));
            let title = format!("{} {}", r.title, if how == "failed" { "failed in the background" } else { "finished in the background" });
            let _ = inbox.upsert_keyed(user, &format!("bg-done-{id}"), iyakki_shared::inbox::Kind::Agent, &one_line(&title, 100), &one_line(&line, 200), "agent-runs", Some(iyakki_shared::inbox::Link::new("ide", "")), true, now_secs());
        }
    }

    /// Ask the run to stop (a request its thread reads at once and hands to the loop's cancel switch).
    pub fn stop(self: &Arc<Self>, user: &str, id: &str) -> Result<(), String> {
        let r = self.read(user, id).ok_or_else(|| format!("no background run {id} in your runs"))?;
        if is_final(&r.state) {
            return Err(format!("{id} is over already"));
        }
        if let Some(work) = &r.remote {
            let route = locked(&self.route).clone().ok_or("this computer has no link to the fleet to stop it")?;
            route.cancel(work)?;
            self.update(user, id, |r| {
                r.control = "stop".into();
                r.state = "stopped".into();
                r.line = one_line(&format!("stopped on {}", r.host), 160);
                r.card = None;
            });
            log::info!("work.cancel: {} stopped on {}", work_id(id), r.host);
            self.sync(user);
            return Ok(());
        }
        self.update(user, id, |r| r.control = "stop".into());
        log::info!("work.cancel: {} asked to stop", work_id(id));
        if let Some(g) = locked(&self.gates).remove(&(user.to_string(), id.to_string())) {
            g.cancel();
        }
        self.wake(user, id);
        Ok(())
    }

    /// Ask the run to pause: it stops where it is (an Autopilot run saves its place; a plain run is stopped, its changes stay) and ends as `paused`.
    pub fn pause(self: &Arc<Self>, user: &str, id: &str) -> Result<(), String> {
        let r = self.read(user, id).ok_or_else(|| format!("no background run {id} in your runs"))?;
        if is_final(&r.state) {
            return Err(format!("{id} is over already"));
        }
        if r.remote.is_some() {
            return Err(format!("this run is on {}: pause it there", r.host));
        }
        self.update(user, id, |r| if r.control != "stop" { r.control = "pause".into() });
        log::info!("work.pause: {} asked to pause", work_id(id));
        self.wake(user, id);
        Ok(())
    }

    /// The person's yes or no to the card that waits now (once). Nothing else answers a card.
    pub fn answer(self: &Arc<Self>, user: &str, id: &str, card: &str, allow: bool) -> Result<(), String> {
        let r = self.read(user, id).ok_or_else(|| format!("no background run {id} in your runs"))?;
        if r.remote.is_some() {
            return Err(format!("this run is on {}: its cards are answered on that computer", r.host));
        }
        if r.state == "review" {
            return self.review(user, &r, card, allow);
        }
        if r.state == "blocked" {
            return self.answer_block(user, &r, card, allow);
        }
        if r.state != "needs_approval" || !r.card.as_ref().is_some_and(|c| c.id == card && !c.sent) || r.answer.is_some() {
            return Err("that approval is not waiting in this run".into());
        }
        self.update(user, id, |r| r.answer = Some((card.to_string(), allow)));
        log::info!("work.answer: {} card answered {}", work_id(id), if allow { "yes" } else { "no" });
        self.wake(user, id);
        Ok(())
    }

    /// The person's review of finished work: allow keeps the changes (the run is done), deny takes them back with the kept patch (checked whole first;
    /// when it no longer fits, nothing changes and the card stays).
    fn review(self: &Arc<Self>, user: &str, r: &Rec, card: &str, allow: bool) -> Result<(), String> {
        if card != REVIEW_CARD {
            return Err("that approval is not waiting in this run".into());
        }
        let words = if allow {
            format!("kept: {} file{} changed by the run stay", r.changed, if r.changed == 1 { "" } else { "s" })
        } else {
            let patch = r.patch.as_ref().ok_or("the patch of this run is gone, so its changes cannot be taken back")?;
            let p = patch.to_string_lossy().into_owned();
            let out = |extra: &[&str]| -> Result<(), String> {
                let mut a = vec!["apply", "-R", "--whitespace=nowarn"];
                a.extend_from_slice(extra);
                a.push(&p);
                let o = std::process::Command::new("git").arg("-C").arg(&r.folder).args(&a).output().map_err(|e| format!("git could not be run: {e}"))?;
                if o.status.success() { Ok(()) } else { Err(format!("the changes cannot be taken back (the workspace changed since): {}", one_line(&String::from_utf8_lossy(&o.stderr), 200))) }
            };
            out(&["--check"])?;
            out(&[])?;
            let _ = std::fs::remove_file(patch);
            format!("undone: the {} changed file{} were taken back", r.changed, if r.changed == 1 { "" } else { "s" })
        };
        self.update(user, &r.id, |x| {
            x.state = "done".into();
            x.line = words.clone();
            x.card = None;
            if !allow {
                x.patch = None;
            }
        });
        let _ = iyakki_shared::inbox::Inbox::new(&self.data.join("inbox")).remove_keyed(user, &format!("bg-done-{}", r.id));
        log::info!("work.answer: {} review answered {}", work_id(&r.id), if allow { "keep" } else { "undo" });
        self.sync(user);
        Ok(())
    }

    /// "Seen it": drop a finished run with its patch and its notice.
    pub fn forget(&self, user: &str, id: &str) -> Result<(), String> {
        let r = self.read(user, id).ok_or_else(|| format!("no background run {id} in your runs"))?;
        if !is_final(&r.state) {
            return Err(format!("{id} still runs: stop it first (bg_run_stop), then forget it"));
        }
        if let Some(p) = &r.patch {
            let _ = std::fs::remove_file(p);
        }
        let _ = iyakki_shared::inbox::Inbox::new(&self.data.join("inbox")).remove_keyed(user, &format!("bg-done-{id}"));
        std::fs::remove_file(self.file_of(user, id)?).map_err(|e| format!("cannot drop the run: {e}"))?;
        // the ledger item ends with the file (the next sync sees no file; a final item stays in the ledger's history)
        Ok(())
    }

    /// Bring the person's ledger up to date with their runs; a run whose thread is not in this process ends as interrupted. Never fails the caller.
    pub fn sync(self: &Arc<Self>, user: &str) {
        self.poll_parked(user);
        // one sync at a time: two threads (the person's call, the run's own) must not hand the ledger an older picture after a newer one
        static SYNC: Mutex<()> = Mutex::new(());
        let _one = locked(&SYNC);
        let Ok(ledger) = for_user(&self.data, user) else { return };
        for r in self.all(user) {
            let mut r = r;
            if let (Some(work), false) = (r.remote.clone(), is_final(&r.state)) {
                // a run on another computer: the master's ledger says where it stands (a route that cannot be reached leaves the last line)
                if let Some((st, line)) = locked(&self.route).clone().and_then(|route| route.state(&work).ok()) {
                    let st = if matches!(st.as_str(), "running" | "needs_approval" | "done" | "failed" | "stopped") { st } else { "running".to_string() };
                    if let Some(u) = self.update(user, &r.id, |x| {
                        x.card = (st == "needs_approval").then(|| Card { id: "remote".into(), summary: one_line(&line, 200), never: None, sent: true });
                        x.state = st.clone();
                        x.line = one_line(&line, 200);
                    }) {
                        r = u;
                    }
                }
            }
            let mine = locked(&self.driving).contains_key(&(user.to_string(), r.id.clone())) || locked(&self.parked).contains_key(&(user.to_string(), r.id.clone()));
            if !is_final(&r.state) && !mine && r.remote.is_none() && r.boot != crate::work_chat::boot() {
                if let Some(u) = self.update(user, &r.id, |x| {
                    x.line = match &x.blocked {
                        Some(b) => one_line(&format!("lost: the core restarted while the run was blocked ({}: {}); start it again", b.kind, b.reason), 200),
                        None => "lost: the core restarted while the run was going; start it again".into(),
                    };
                    x.state = "interrupted".into();
                    x.card = None;
                }) {
                    r = u;
                }
            }
            if let Err(e) = ledger.observe(&snap_of(&r)) {
                log::warn!("work ledger: mirroring background run {}: {e}", r.id);
            }
        }
        let mut done: Vec<Rec> = self.all(user).into_iter().filter(|r| is_final(&r.state) && r.state != "review").collect();
        if done.len() > KEEP_FINISHED {
            done.sort_by_key(|r| r.updated_ms);
            for r in &done[..done.len() - KEEP_FINISHED] {
                let _ = self.forget(user, &r.id);
            }
        }
    }
}

fn snap_of(r: &Rec) -> TaskSnap {
    let state = match r.state.as_str() {
        "running" => SnapState::Running,
        "needs_approval" | "blocked" | "review" => SnapState::NeedsYou,
        "done" => SnapState::Done,
        "stopped" => SnapState::Discarded,
        "paused" => SnapState::Paused,
        _ => SnapState::Failed,
    };
    let card = match r.state.as_str() {
        "needs_approval" | "blocked" | "review" => r.card.as_ref().map(|c| (c.id.clone(), c.summary.clone())),
        _ => None,
    };
    TaskSnap { id: work_id(&r.id), title: r.title.clone(), workspace: r.workspace.clone(), rows: vec![], branch: String::new(), state, text: r.line.clone(), pct: 0, cost_cents: r.cost_cents, tokens: r.tokens, card, needs_secret: false }
}

// ------------------------------------------------------------------------------------------------------------------------ what changed

fn git(folder: &Path, args: &[&str], index: Option<&Path>) -> Option<std::process::Output> {
    let mut c = std::process::Command::new("git");
    c.arg("-C").arg(folder).args(args);
    if let Some(i) = index {
        c.env("GIT_INDEX_FILE", i);
    }
    c.output().ok().filter(|o| o.status.success())
}

/// A tree id of the workspace as it is now (the real index is never touched: a private index file does the `git add`). `None`: not a git folder.
fn snapshot(folder: &Path, scratch: &Path) -> Option<String> {
    git(folder, &["rev-parse", "--git-dir"], None)?;
    std::fs::create_dir_all(scratch).ok()?;
    static N: AtomicU64 = AtomicU64::new(0);
    let idx = scratch.join(format!("idx-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let tree = (|| {
        git(folder, &["add", "-A", "--", ".", ":(exclude).toolbox"], Some(&idx))?;
        let o = git(folder, &["write-tree"], Some(&idx))?;
        Some(String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|t| t.len() >= 40)
    })();
    let _ = std::fs::remove_file(&idx);
    tree
}

/// The patch from the first tree to the second, kept at `out`; the number of files it changes.
fn write_patch(folder: &Path, base: &str, end: &str, out: &Path) -> Option<u32> {
    let p = git(folder, &["diff", "--binary", "--no-renames", "--no-color", "--no-ext-diff", base, end], None)?;
    let names = git(folder, &["diff", "--name-only", "--no-renames", base, end], None)?;
    std::fs::write(out, &p.stdout).ok()?;
    Some(String::from_utf8_lossy(&names.stdout).lines().filter(|l| !l.is_empty()).count() as u32)
}

// ------------------------------------------------------------------------------------------------------------------------ the real starter

/// The real starter: the core's task runner for a BACKGROUND run (model, tools in the workspace, the loop), used on the workspace folder itself, with the
/// loop's approval wait set to [`APPROVAL_WAIT`] (KI-5959) and the agent's command lines sent through the toolbox (KI-5958, `bgtoolbox.rs`). A core that
/// cannot make such a runner refuses the run in words; nothing runs on the host without the toolbox. Proved with fakes; one real run on a cluster is open.
pub struct HubStarter {
    pub data: PathBuf,
    /// The toolbox the commands go to; `None`: the core's own ([`crate::toolbox_run::global_runner`]).
    pub toolbox: Option<Arc<dyn crate::devmode::toolboxmap::Runner>>,
}

impl Starter for HubStarter {
    fn start(&self, spec: &Spec, id: &str) -> Result<RunHandle, String> {
        let hub = crate::work_hub::for_data(&self.data);
        let toolbox: Arc<dyn crate::devmode::toolboxmap::Runner> = match &self.toolbox {
            Some(t) => t.clone(),
            None => Arc::new(crate::toolbox_run::global_runner(crate::devmode::DevMode::open(&self.data).dir())),
        };
        let folder = spec.folder.clone();
        let (runs, user, run) = (BgRuns::open(&self.data), spec.user.clone(), id.to_string());
        let plan = iyakki_shared::tasks::BackgroundPlan { approval_wait: APPROVAL_WAIT, wrap: Arc::new(move |t| {
            let boxed: Arc<dyn iyakki_shared::agent::Tools> = Arc::new(crate::bgtoolbox::ToolboxCommands::new(Arc::new(crate::bgconfine::WorkspaceConfined::new(t, folder.clone())), toolbox.clone(), folder.clone()));
            Arc::new(crate::bgblock::BlockedTool::new(boxed, runs.clone(), &user, &run))
        }) };
        let runner = hub.core_background_runner(&spec.user, &spec.folder, plan).ok_or("no agent is set up for this account (no model, no permission to run tasks, or this core cannot run a background agent in the toolbox)")?;
        let mut task = iyakki_shared::tasks::Task { id: format!("bg-{id}"), title: one_line(&spec.goal, 60), goal: spec.goal.clone(), agent: spec.agent.clone(), tree: spec.folder.clone(), session: spec.workspace.clone(), ..Default::default() };
        task.created = now_secs();
        let dir = self.data.join("bgruns").join(&spec.user).join(".run").join(id);
        std::fs::create_dir_all(&dir).map_err(|e| format!("cannot make the run's folder: {e}"))?;
        let rs = iyakki_shared::tasks::RunSpec {
            prompt: format!("{}{}", spec.goal, crate::bgblock::INSTRUCTION),
            features: dir.join("features"),
            state_path: dir.join("state.json"),
            dir: dir.clone(),
            root: spec.folder.clone(),
            tree: spec.folder.clone(),
            resume: false,
            interjection: None,
            agent_name: "Background agent".into(),
            live: Some(iyakki_shared::livemode::LiveMode::new(spec.strategy.mode())),
            task,
        };
        Ok(runner(rs))
    }
}

#[cfg(test)]
#[path = "bgruns_tests.rs"]
mod tests;
