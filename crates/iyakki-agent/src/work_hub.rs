//! The core owns the AI IDE's task managers (F-IDE-94; design docs/development/IDE-BACKGROUND-CORE-DESIGN.md).
//!
//! WHAT: [`Hub`] keeps ONE [`Manager`] per person and workspace folder for as long as the core lives. A screen that opens the AI IDE on a
//! workspace gets an [`Attached`] handle to the manager that is already there (never a second manager over the same folder, KI-4060); closing the
//! IDE, a UI program that stops, crashes or reconnects only detaches. Runs go on.
//!
//! * **Many workspaces**: each has its own manager, queue and cap. The hub is the [`StartGate`] of every manager: at most [`Hub::cap`] agents run
//!   on this computer over all workspaces (count and start are one step under one lock), a freed place goes round the workspaces in turn, and a task
//!   that waits says why in words (`work_status` shows them).
//! * **The runner is the core's**: the composition root gives [`CoreRuns`] (the Autopilot machinery over the account's own session, policy, model
//!   and tools). It is made again before every start. Without one (a test, a developer build with the screen in the process) the runner a screen
//!   hands in is used.
//! * **Sign-out** ([`Hub::end_session`], called by the `work-ledger` session-end hook before the ledger's own): a workspace that is not marked Keep,
//!   or whose home is locked, is HELD: nothing queued starts, and the queue says so. [`Hub::begin_session`] ends the holds at the next sign-in.
//! * **After a core restart** the hub opens the managers of the workspaces that still have open work ([`Hub::restore`], from
//!   `<home>/.data/ide/work/workspaces.json`), so a resume needs no open IDE. Whether an item resumes by itself stays the person's switch.
//!
//! One hub per data folder (one computer); tests use their own folders and never meet. No thread of its own: a finished run nudges the others.
//!
//! HOW TO REMOVE: delete this file and `work_hub_tests.rs`, its `mod` line, `StartGate`/`set_gate` in `tasks.rs`, the calls in `tasks_facet.rs`
//! (`open_for` goes back to `Manager::open`), `sessionend_hooks.rs`, `services.rs` (`on_login`) and `work_facet.rs`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use iyakki_agent_api::{TaskHooksIn, TaskMgr};
use iyakki_shared::tasks::{Approval, AutoAssign, ChatLine, MergeCheck, NewTask, Runner, Task};
use serde::{Deserialize, Serialize};

use crate::services::Services;
use crate::tasks::{Manager, StartGate};

/// At most this many agents run at once on a computer, over all workspaces, unless the person chose otherwise.
pub const COMPUTER_CAP_DEFAULT: usize = 6;
/// The largest cap a person can choose.
pub const COMPUTER_CAP_MAX: usize = 16;

/// What the core gives every manager it owns: the runner (made again before each start, so a model or policy changed since applies) and the hooks.
pub trait CoreRuns: Send + Sync {
    /// The runner of this person's tasks in this workspace; `None`: the account is gone or may not run tasks.
    fn runner(&self, user: &str, root: &Path) -> Option<Runner>;
    /// The runner of a BACKGROUND run (F-IDE-160): the task runner with the plan's card wait and tool wrapper. `None` (the default): this core cannot make one,
    /// and a background run is refused in words rather than run on the host without the toolbox.
    fn background_runner(&self, _user: &str, _root: &Path, _plan: iyakki_shared::tasks::BackgroundPlan) -> Option<Runner> {
        None
    }
    /// Audit, inbox and run-log hooks of this person's workspace (`session` is its name).
    fn hooks(&self, _user: &str, _session: &str) -> Option<TaskHooksIn> {
        None
    }
}

/// One workspace of a person as the hub remembers it across restarts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Remembered {
    root: PathBuf,
    features: PathBuf,
    session: String,
}

/// One workspace with work in the core, for the screen and the chat. Names and numbers only.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceInfo {
    /// The session name (what Keep is set for, what the digest filters by).
    pub session: String,
    pub folder: PathBuf,
    pub running: usize,
    /// Tasks that wait for the person's answer.
    pub waiting: usize,
    pub queued: usize,
    /// How many screens have it open (0: it runs in the background).
    pub attached: usize,
    /// Why nothing new starts there (a sign-out without Keep, a locked home); empty when it is not held.
    pub held: String,
}

struct Slot {
    id: usize,
    user: String,
    root: PathBuf,
    session: String,
    mgr: Manager,
    attached: AtomicUsize,
    hold: Mutex<Option<String>>,
    hub: Weak<Hub>,
}

#[derive(Default)]
struct Turn {
    /// The workspace that started a task last.
    last: Option<usize>,
    /// Workspaces whose queue was refused a place because the computer was full, since the last freed place.
    waiting: BTreeSet<usize>,
}

/// The core's task managers of one computer (see the module text).
pub struct Hub {
    data: PathBuf,
    slots: Mutex<Vec<Arc<Slot>>>,
    /// Held while a place is counted and taken. Lock order: `turn`, then `slots`, then a manager's own state.
    turn: Mutex<Turn>,
    /// Held while a manager is made, so two screens that open one folder at once get the same manager. Taken before every other lock, never inside one.
    making: Mutex<()>,
    cap: Mutex<usize>,
    runs: Mutex<Option<Arc<dyn CoreRuns>>>,
    services: Mutex<Weak<Services>>,
    next_id: AtomicUsize,
}

fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn registry() -> &'static Mutex<BTreeMap<PathBuf, Arc<Hub>>> {
    static R: OnceLock<Mutex<BTreeMap<PathBuf, Arc<Hub>>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(BTreeMap::new()))
}

/// The hub of the core whose data folder is `data` (made on first use).
pub fn for_data(data: &Path) -> Arc<Hub> {
    let mut r = locked(registry());
    if let Some(h) = r.get(data) {
        return h.clone();
    }
    let cap = std::fs::read_to_string(limits_path(data)).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).and_then(|v| v.get("computer").and_then(serde_json::Value::as_u64)).map_or(COMPUTER_CAP_DEFAULT, |n| (n as usize).clamp(1, COMPUTER_CAP_MAX));
    let h = Arc::new(Hub { data: data.to_path_buf(), slots: Mutex::new(vec![]), turn: Mutex::new(Turn::default()), making: Mutex::new(()), cap: Mutex::new(cap), runs: Mutex::new(None), services: Mutex::new(Weak::new()), next_id: AtomicUsize::new(1) });
    r.insert(data.to_path_buf(), h.clone());
    h
}

/// Forget the process's hub of a data folder, as a restart of the core does (a test; the managers' own runs are not touched).
#[cfg(any(test, feature = "testing"))]
pub fn forget(data: &Path) {
    locked(registry()).remove(data);
}

fn limits_path(data: &Path) -> PathBuf {
    data.join("work/limits.json")
}

fn canonical(root: &Path) -> PathBuf {
    std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf())
}

struct SlotGate(Weak<Slot>);

impl StartGate for SlotGate {
    fn admit(&self, start: &mut dyn FnMut()) -> Result<(), String> {
        let Some(slot) = self.0.upgrade() else {
            start();
            return Ok(());
        };
        let Some(hub) = slot.hub.upgrade() else {
            start();
            return Ok(());
        };
        if let Some(why) = locked(&slot.hold).clone() {
            return Err(format!("waiting for a free place: {why}"));
        }
        let mut turn = locked(&hub.turn);
        let slots = locked(&hub.slots).clone();
        let running: usize = slots.iter().map(|s| s.mgr.active_count()).sum();
        let cap = *locked(&hub.cap);
        if running >= cap {
            turn.waiting.insert(slot.id);
            return Err(format!("waiting for a free place on this computer: {running} agents run in all workspaces (the limit is {cap})"));
        }
        // fairness: the workspace that started last lets one that was refused go first (it is nudged right after, see `released`)
        if turn.last == Some(slot.id) && turn.waiting.iter().any(|w| *w != slot.id) {
            return Err("waiting for a free place: another workspace is next in line".into());
        }
        turn.waiting.remove(&slot.id);
        start();
        turn.last = Some(slot.id);
        Ok(())
    }

    fn released(&self) {
        if let Some(hub) = self.0.upgrade().and_then(|s| s.hub.upgrade()) {
            hub.nudge();
        }
    }
}

impl Hub {
    /// The runner and hooks the core gives its managers (the composition root calls this once). Managers that exist get the runner now.
    pub fn set_core_runs(&self, runs: Arc<dyn CoreRuns>) {
        *locked(&self.runs) = Some(runs);
        // D-BGAGENTS-1: the same runner starts the background runs of the workspaces' agents
        crate::bgruns::BgRuns::open(&self.data).set_starter(Arc::new(crate::bgruns::HubStarter { data: self.data.clone(), toolbox: None }));
        for s in self.all() {
            self.refresh(&s);
        }
    }

    /// The runner of the core for this person's agent in this folder (background runs, F-IDE-157); `None` before the core hands one over or when the account may not run tasks.
    pub fn core_runner(&self, user: &str, root: &Path) -> Option<iyakki_shared::tasks::Runner> {
        let runs = locked(&self.runs).clone()?;
        runs.runner(user, root)
    }

    /// The core's runner for a background run of this person in this workspace.
    pub fn core_background_runner(&self, user: &str, root: &Path, plan: iyakki_shared::tasks::BackgroundPlan) -> Option<iyakki_shared::tasks::Runner> {
        let runs = locked(&self.runs).clone()?;
        runs.background_runner(user, root, plan)
    }

    /// The data folder this hub belongs to.
    pub fn data_dir(&self) -> &Path {
        &self.data
    }

    /// The services the hub opens managers over after a restart (given when the core's services start).
    pub fn set_services(&self, svc: &Arc<Services>) {
        *locked(&self.services) = Arc::downgrade(svc);
    }

    fn all(&self) -> Vec<Arc<Slot>> {
        locked(&self.slots).clone()
    }

    fn of(&self, user: &str) -> Vec<Arc<Slot>> {
        self.all().into_iter().filter(|s| s.user == user).collect()
    }

    /// Give the manager the core's runner as it is now (the person's model and policy of this moment). Nothing happens without [`CoreRuns`].
    fn refresh(&self, slot: &Slot) {
        let runs = locked(&self.runs).clone();
        if let Some(r) = runs.and_then(|r| r.runner(&slot.user, &slot.root)) {
            slot.mgr.set_runner(r);
        }
    }

    // ------------------------------------------------------------------------------------------------------------------ attach and detach

    /// The handle of this person's workspace: the manager that is already there, or a new one that then lives as long as the core.
    pub fn attach(self: &Arc<Self>, svc: &Arc<Services>, user: &str, root: &Path, features: &Path) -> Arc<Attached> {
        self.set_services(svc);
        match self.slot(svc, user, root, features, None) {
            Ok(slot) => {
                slot.attached.fetch_add(1, Ordering::SeqCst);
                Arc::new(Attached { slot, detached: AtomicBool::new(false), reader_of: None })
            }
            // another person's manager works in this folder now: this person may look, not change (a second manager over one folder is KI-4060)
            Err(theirs) => Arc::new(Attached { reader_of: Some(theirs.user.clone()), slot: theirs, detached: AtomicBool::new(true) }),
        }
    }

    /// The manager of this person's folder. `Err`: the folder's manager belongs to another person and has work or a screen on it (one folder has
    /// one manager; an idle one of another person is let go and replaced).
    fn slot(self: &Arc<Self>, svc: &Arc<Services>, user: &str, root: &Path, features: &Path, session: Option<&str>) -> Result<Arc<Slot>, Arc<Slot>> {
        let root = canonical(root);
        let _making = locked(&self.making);
        let there = locked(&self.slots).iter().find(|s| s.root == root).cloned();
        if let Some(s) = there {
            if s.user == user {
                return Ok(s);
            }
            let (running, waiting, queued) = s.mgr.counts();
            if s.attached.load(Ordering::SeqCst) > 0 || running + waiting + queued > 0 {
                return Err(s);
            }
            // nothing runs, nothing waits, nobody looks: the folder passes to the person who works in it now
            locked(&self.slots).retain(|x| x.id != s.id);
            s.mgr.set_gate(None);
            if let Ok(w) = crate::work_ledger::for_user(&self.data, &s.user) {
                w.drop_executor_for(&s.session);
            }
        }
        let slots = self.all();
        let remembered = self.remembered(user);
        let session = session.map(str::to_string).or_else(|| remembered.iter().find(|r| r.root == root).map(|r| r.session.clone())).unwrap_or_else(|| {
            // the folder's name; a second folder of this person with the same name gets a short mark of its path
            let base = crate::work_mirror::session_name(&root);
            let taken = slots.iter().any(|s| s.user == user && s.session == base) || remembered.iter().any(|r| r.session == base);
            if taken {
                format!("{base}-{}", &iyakki_shared::clis::sha256_hex(root.display().to_string().as_bytes())[..4])
            } else {
                base
            }
        });
        let m = Manager::open(&root, features);
        let mut auto_path: Option<PathBuf> = None;
        // F-IDE-60: the person's own ledger from the start of the workspace's manager (restart detection and the first refresh run now)
        if let Some(h) = crate::tasks_ledger::person_hook(svc.dir(), user, &root) {
            // F-IDE-81: the external agent's own session id (Claude Code, Copilot) is the one the core's session map keeps for the task's chat name
            let svc2 = svc.clone();
            let h = h.with_cli_session(Arc::new(move |t| if matches!(t.agent.as_str(), "" | "builtin") { None } else { svc2.ext_sessions.get(&t.session, &t.agent) }));
            m.set_ledger(h.clone());
            // F-IDE-63: the first open imports the lane ledger and the unrecorded branches; every open makes the resume card
            let lanes = std::fs::read_to_string(root.join("docs/development/LANE-LEDGER.txt")).ok();
            if let Err(e) = h.open_ide(lanes.as_deref(), crate::clock::now_unix().max(0) as u64) {
                log::warn!("feature ledger: opening the AI IDE: {e}");
            }
            // F-IDE-74: the person's own switch decides; off unless they turned it on and named the agent
            if let Some(path) = h.auto_resume.as_ref() {
                auto_path = Some(path.clone());
                m.auto_resume(path);
            }
        }
        let slot = Arc::new(Slot { id: self.next_id.fetch_add(1, Ordering::SeqCst), user: user.to_string(), root: root.clone(), session: session.clone(), mgr: m.clone(), attached: AtomicUsize::new(0), hold: Mutex::new(None), hub: Arc::downgrade(self) });
        // in the list before anything can start: the gate counts every manager of the list
        locked(&self.slots).push(slot.clone());
        m.set_gate(Some(Arc::new(SlotGate(Arc::downgrade(&slot)))));
        let runs = locked(&self.runs).clone();
        if let Some(r) = &runs {
            if let Some(h) = r.hooks(user, &session) {
                TaskMgr::set_hooks(&m, h);
            }
            if let Some(run) = r.runner(user, &root) {
                m.set_runner(run);
            }
        }
        // F-IDE-92: the person's own work ledger in the core mirrors this workspace's tasks; it resumes or stops them through this manager
        if let Ok(w) = crate::work_ledger::for_user(svc.dir(), user) {
            w.set_auto_resume(Arc::new(move || auto_path.as_ref().is_some_and(|p| crate::ideledger::load_auto_resume(p).enabled)));
            m.set_work(w, &session);
        }
        if !remembered.iter().any(|r| r.root == root) {
            let mut all = remembered;
            all.push(Remembered { root, features: features.to_path_buf(), session });
            self.remember(user, &all);
        }
        Ok(slot)
    }

    fn remembered_path(&self, user: &str) -> Option<PathBuf> {
        crate::work_ledger::person_dir(&self.data, user).ok().map(|d| d.join("workspaces.json"))
    }

    fn remembered(&self, user: &str) -> Vec<Remembered> {
        self.remembered_path(user).and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    fn remember(&self, user: &str, all: &[Remembered]) {
        let Some(p) = self.remembered_path(user) else { return };
        let write = || -> Result<(), String> {
            if let Some(d) = p.parent() {
                std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
            }
            let tmp = p.with_extension("json.new");
            std::fs::write(&tmp, serde_json::to_string(all).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
        };
        if let Err(e) = write() {
            log::warn!("work hub: the list of {user}'s workspaces cannot be written: {e}");
        }
    }

    /// After a restart of the core: open the managers of this person's workspaces that still have open work, so the ledger can resume or stop
    /// them with no IDE open. Returns the sessions opened. Nothing happens for a workspace that is already open or whose folder is gone.
    pub fn restore(self: &Arc<Self>, user: &str) -> Vec<String> {
        let Some(svc) = locked(&self.services).upgrade() else { return vec![] };
        if !crate::work_ledger::exists(&self.data, user) {
            return vec![];
        }
        let Ok(ledger) = crate::work_ledger::for_user(&self.data, user) else { return vec![] };
        let open = ledger.open_sessions();
        let mut out = vec![];
        for r in self.remembered(user) {
            let live = locked(&self.slots).iter().any(|s| s.user == user && s.root == r.root);
            if live || !open.contains(&crate::work_ledger::name_of(&r.session, iyakki_work_model::MAX_NAME)) || !r.root.is_dir() {
                continue;
            }
            if self.slot(&svc, user, &r.root, &r.features, Some(&r.session)).is_ok() {
                out.push(r.session);
            }
        }
        out
    }

    // ------------------------------------------------------------------------------------------------------------------ work from the ledger's side (F-IDE-100)

    fn session_slot(&self, user: &str, session: &str) -> Result<Arc<Slot>, String> {
        self.of(user).into_iter().find(|s| s.session == session).ok_or_else(|| format!("no workspace named {session} has work in the core"))
    }

    /// The workspace of this person that holds the work item (`task-<id>`) and the task id.
    fn owner_of_work(&self, user: &str, work: &str) -> Result<(Arc<Slot>, String), String> {
        let id = crate::work_mirror::task_of(work).ok_or_else(|| format!("no task behind {work}"))?;
        self.of(user).into_iter().find(|s| s.mgr.get(id).is_some()).map(|s| (s, id.to_string())).ok_or_else(|| format!("no task behind {work} in your workspaces"))
    }

    /// `assign`: the ledger makes the item FIRST (queued, with its words), then the workspace's manager makes the task under the same id and
    /// starts it when a place is free, as the executor of that item. If the task cannot be made the item is cancelled and the reason returned.
    /// Returns the work id. The caller has asked the person.
    pub fn assign(&self, user: &str, session: &str, n: NewTask) -> Result<String, String> {
        let slot = self.session_slot(user, session)?;
        if let Some(owner) = locked(&self.slots).iter().find(|s| s.id == slot.id).map(|s| s.user.clone()).filter(|o| o != user) {
            return Err(format!("{owner} runs this workspace's tasks on this computer now"));
        }
        self.refresh(&slot);
        let ledger = crate::work_ledger::for_user(&self.data, user)?;
        let id = slot.mgr.reserve_id();
        let work = crate::work_mirror::work_id(&id);
        let title = if n.title.trim().is_empty() { n.goal.chars().take(60).collect::<String>() } else { n.title.trim().to_string() };
        let snap = crate::work_ledger::TaskSnap { id: work.clone(), title, workspace: slot.session.clone(), rows: n.rows.clone(), branch: String::new(), state: crate::work_ledger::SnapState::Queued, text: "assigned from the ledger: waiting to be started".into(), pct: 0, cost_cents: 0, tokens: 0, card: None, needs_secret: false };
        ledger.observe(&snap)?;
        slot.mgr.audit_pub("work.assign", &format!("{work} made in the ledger for {}", slot.session));
        match slot.mgr.spawn_as(n, Some(id)) {
            Ok(_) => {
                slot.mgr.work_sync();
                Ok(work)
            }
            Err(e) => {
                let _ = ledger.observe(&crate::work_ledger::TaskSnap { state: crate::work_ledger::SnapState::Discarded, text: format!("not started: {e}"), ..snap });
                Err(e)
            }
        }
    }

    /// `cancel`: stop the task of this item (it keeps what it did; the item ends as the manager reports it).
    pub fn cancel(&self, user: &str, work: &str) -> Result<(), String> {
        if crate::work_jobs::job_of(work).is_some() {
            return crate::work_jobs::stop(&self.data, user, work);
        }
        if crate::work_chat::run_of(work).is_some() {
            return crate::work_chat::cancel(&self.data, user, work);
        }
        if let Some(id) = crate::bgruns::run_of(work) {
            return crate::bgruns::BgRuns::open(&self.data).stop(user, id);
        }
        let (slot, id) = self.owner_of_work(user, work)?;
        slot.mgr.stop(&id)?;
        slot.mgr.audit_pub("work.cancel", &format!("{work} stopped through the ledger"));
        Ok(())
    }

    /// `pause`: the task of this item stops where it is and can be resumed.
    pub fn pause(&self, user: &str, work: &str) -> Result<(), String> {
        if crate::work_jobs::job_of(work).is_some() {
            return crate::work_jobs::pause(&self.data, user, work);
        }
        if crate::work_chat::run_of(work).is_some() {
            return crate::work_chat::pause(&self.data, user, work);
        }
        if crate::bgruns::run_of(work).is_some() {
            return Err("a background run cannot be paused: stop it (bg_run_stop) and start it again".into());
        }
        let (slot, id) = self.owner_of_work(user, work)?;
        slot.mgr.pause(&id)?;
        slot.mgr.audit_pub("work.pause", &format!("{work} paused through the ledger"));
        Ok(())
    }

    /// `forget`: drop a task that does not run (its working tree is removed, its rows are free). An active task is stopped first.
    pub fn forget(&self, user: &str, work: &str) -> Result<(), String> {
        if crate::work_jobs::job_of(work).is_some() {
            return crate::work_jobs::forget(&self.data, user, work);
        }
        if crate::work_chat::run_of(work).is_some() {
            return crate::work_chat::forget(&self.data, user, work);
        }
        if let Some(id) = crate::bgruns::run_of(work) {
            return crate::bgruns::BgRuns::open(&self.data).forget(user, id);
        }
        let (slot, id) = self.owner_of_work(user, work)?;
        slot.mgr.discard(&id)?;
        slot.mgr.audit_pub("work.forget", &format!("{work} forgotten through the ledger"));
        slot.mgr.work_sync();
        Ok(())
    }

    // ------------------------------------------------------------------------------------------------------------------ limits and turns

    /// At most this many agents run at once on this computer, over all workspaces of all people.
    pub fn cap(&self) -> usize {
        *locked(&self.cap)
    }

    /// Choose the computer's cap (1 to [`COMPUTER_CAP_MAX`]); kept in `<data>/work/limits.json`. Waiting workspaces are nudged.
    pub fn set_cap(&self, n: usize) -> Result<usize, String> {
        let n = n.clamp(1, COMPUTER_CAP_MAX);
        let p = limits_path(&self.data);
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("the limits cannot be kept: {e}"))?;
        }
        std::fs::write(&p, serde_json::json!({ "computer": n }).to_string()).map_err(|e| format!("the limits cannot be kept: {e}"))?;
        *locked(&self.cap) = n;
        self.nudge();
        Ok(n)
    }

    /// Agents running now on this computer (running or waiting for an answer), over all workspaces.
    pub fn running(&self) -> usize {
        self.all().iter().map(|s| s.mgr.active_count()).sum()
    }

    /// A place may be free: every workspace looks at its queue, in turn, starting after the one that started last.
    pub fn nudge(&self) {
        let last = {
            let mut t = locked(&self.turn);
            t.waiting.clear();
            t.last
        };
        let mut slots = self.all();
        slots.sort_by_key(|s| s.id);
        let at = last.and_then(|l| slots.iter().position(|s| s.id > l)).unwrap_or(0);
        slots.rotate_left(at);
        for s in slots {
            s.mgr.pump();
        }
    }

    // ------------------------------------------------------------------------------------------------------------------ the person's view

    /// This person's workspaces that have a manager in the core, by name.
    pub fn workspaces(&self, user: &str) -> Vec<WorkspaceInfo> {
        let mut v: Vec<WorkspaceInfo> = self
            .of(user)
            .iter()
            .map(|s| {
                let (running, waiting, queued) = s.mgr.counts();
                WorkspaceInfo { session: s.session.clone(), folder: s.root.clone(), running, waiting, queued, attached: s.attached.load(Ordering::SeqCst), held: locked(&s.hold).clone().unwrap_or_default() }
            })
            .collect();
        v.sort_by(|a, b| a.session.cmp(&b.session));
        v
    }

    /// Bring the ledger up to date with every task of this person (cheap: a task that did not change writes nothing). The reads call it, so a
    /// digest is right with no screen open.
    pub fn sync(&self, user: &str) {
        for s in self.of(user) {
            s.mgr.work_sync();
        }
        // F-IDE-103: the person's detached jobs are items of the same ledger
        crate::work_jobs::sync(&self.data, user);
        // F-IDE-107: the workspace chat's own runs are items too
        crate::work_chat::sync(&self.data, user);
        // D-BGAGENTS-1: the background runs of the workspaces' agents are items too
        crate::bgruns::BgRuns::open(&self.data).sync(user);
    }

    /// The person signs out (called before the ledger's own sign-out). A workspace not marked Keep, or any workspace when the home is locked, is
    /// held: nothing queued starts and the queue says why. Returns the sessions held.
    pub fn end_session(&self, user: &str, home_locked: bool, keep: &dyn Fn(&str) -> bool) -> Vec<String> {
        let mut held = vec![];
        for s in self.of(user) {
            let why = if home_locked {
                Some("home is locked")
            } else if !keep(&s.session) {
                Some("you signed out and this session is not marked Keep")
            } else {
                None
            };
            if let Some(w) = why {
                *locked(&s.hold) = Some(w.to_string());
                held.push(s.session.clone());
                // the words reach the tasks that already wait
                s.mgr.pump();
            }
        }
        held
    }

    /// The person signed in (called before the ledger's own sign-in): managers of workspaces with open work are opened again after a restart,
    /// holds end, queues move.
    pub fn begin_session(self: &Arc<Self>, user: &str) {
        self.restore(user);
        for s in self.of(user) {
            *locked(&s.hold) = None;
        }
        self.nudge();
    }
}

/// The sign-out of a person for the hub of `data` (the `work-ledger` hook): Keep is read from the person's own ledger.
pub fn end_session(data: &Path, user: &str, home_locked: bool) -> Vec<String> {
    let hub = for_data(data);
    if hub.of(user).is_empty() {
        return vec![];
    }
    let ledger = crate::work_ledger::for_user(data, user).ok();
    hub.end_session(user, home_locked, &|s| ledger.as_ref().is_some_and(|l| l.keep(s)))
}

/// The sign-in of a person for the hub of `data`.
pub fn begin_session(data: &Path, user: &str) {
    for_data(data).begin_session(user);
}

// ---------------------------------------------------------------------------------------------------------------------- the handle

/// A screen's handle on a workspace's manager. `shutdown` and dropping it DETACH; the manager and its runs stay with the core.
pub struct Attached {
    slot: Arc<Slot>,
    detached: AtomicBool,
    /// `Some(owner)`: the folder's manager is another person's. This handle reads the task list and changes nothing.
    reader_of: Option<String>,
}

impl Attached {
    fn m(&self) -> &Manager {
        &self.slot.mgr
    }

    fn detach(&self) {
        if !self.detached.swap(true, Ordering::SeqCst) {
            self.slot.attached.fetch_sub(1, Ordering::SeqCst);
        }
    }

    fn hub(&self) -> Option<Arc<Hub>> {
        self.slot.hub.upgrade()
    }

    /// The core's runner of this moment, before something starts.
    fn refresh(&self) {
        if let Some(h) = self.hub() {
            h.refresh(&self.slot);
        }
    }

    fn core_runs(&self) -> bool {
        self.hub().is_some_and(|h| locked(&h.runs).is_some())
    }

    /// The session name of the workspace (what Keep is set for).
    pub fn session(&self) -> &str {
        &self.slot.session
    }

    /// Refuse a change through a handle that only reads, in words that name whose work it is.
    fn mine(&self) -> Result<(), String> {
        match &self.reader_of {
            Some(owner) => Err(format!("{owner} runs this workspace's tasks on this computer now: you can see them, not change them")),
            None => Ok(()),
        }
    }

    fn reads(&self) -> bool {
        self.reader_of.is_some()
    }
}

impl Drop for Attached {
    fn drop(&mut self) {
        self.detach();
    }
}

impl TaskMgr for Attached {
    fn concurrency(&self) -> usize {
        self.m().concurrency()
    }
    fn set_concurrency(&self, n: usize) {
        if self.reads() {
            return;
        }
        self.m().set_concurrency(n)
    }
    fn approvals(&self) -> Vec<Approval> {
        if self.reads() {
            return vec![];
        }
        self.m().approvals()
    }
    fn log(&self, id: &str) -> Vec<String> {
        if self.reads() {
            return vec![];
        }
        self.m().log(id)
    }
    fn stop(&self, id: &str) -> Result<(), String> {
        self.mine()?;
        self.m().stop(id)
    }
    /// A screen that closes does not stop the workspace's runs: it lets go of its handle.
    fn shutdown(&self) {
        self.detach();
    }
    fn resume(&self, id: &str, message: &str) -> Result<(), String> {
        self.mine()?;
        self.refresh();
        self.m().resume(id, message)
    }
    fn pause(&self, id: &str) -> Result<(), String> {
        self.mine()?;
        self.m().pause(id)
    }
    fn merge_check(&self, id: &str) -> Result<MergeCheck, String> {
        self.mine()?;
        self.m().merge_check(id)
    }
    fn counts(&self) -> (usize, usize, usize) {
        self.m().counts()
    }
    fn chat(&self, id: &str) -> Vec<ChatLine> {
        if self.reads() {
            return vec![];
        }
        self.m().chat(id)
    }
    fn spawn(&self, n: NewTask) -> Result<String, String> {
        self.mine()?;
        self.refresh();
        self.m().spawn(n)
    }
    fn set_auto_assign(&self, a: AutoAssign) {
        if self.reads() {
            return;
        }
        self.m().set_auto_assign(a)
    }
    fn run_tests(&self, id: &str, program: &str, args: &[String]) -> Result<String, String> {
        self.mine()?;
        self.m().run_tests(id, program, args)
    }
    fn retry(&self, id: &str) -> Result<(), String> {
        self.mine()?;
        self.refresh();
        self.m().retry(id)
    }
    fn rebase(&self, id: &str) -> Result<String, String> {
        self.mine()?;
        self.m().rebase(id)
    }
    /// The screen's slow nudge reaches every workspace of the core (each manager looks at most every five seconds), so a queue of a workspace
    /// that is not open moves too.
    fn poll(&self) {
        match self.hub() {
            Some(h) => {
                for s in h.all() {
                    s.mgr.poll();
                }
            }
            None => self.m().poll(),
        }
    }
    fn mode(&self, id: &str) -> Option<iyakki_shared::livemode::Mode> {
        self.m().mode(id)
    }
    fn merge(&self, id: &str) -> Result<String, String> {
        self.mine()?;
        self.m().merge(id)
    }
    fn list(&self) -> Vec<Task> {
        self.m().list()
    }
    fn keep(&self, id: &str) -> Result<String, String> {
        self.mine()?;
        self.m().keep(id)
    }
    fn guide(&self, id: &str, message: &str) -> Result<(), String> {
        self.mine()?;
        self.m().guide(id, message)
    }
    fn discard(&self, id: &str) -> Result<(), String> {
        self.mine()?;
        self.m().discard(id)
    }
    fn auto_assign(&self) -> AutoAssign {
        self.m().auto_assign()
    }
    fn diff(&self, id: &str) -> Result<String, String> {
        self.mine()?;
        self.m().diff(id)
    }
    fn answer(&self, id: &str, call_id: &str, v: iyakki_shared::agent::Verdict) -> Result<(), String> {
        self.mine()?;
        self.m().answer(id, call_id, v)
    }
    fn cycle_mode(&self, id: &str, by: &str) -> Result<iyakki_shared::livemode::Mode, String> {
        self.mine()?;
        self.m().cycle_mode(id, by)
    }
    fn effective_concurrency(&self) -> usize {
        self.m().effective_concurrency()
    }
    fn get(&self, id: &str) -> Option<Task> {
        self.m().get(id)
    }
    fn bring_my_changes(&self, t: &Task) -> Result<String, String> {
        self.mine()?;
        crate::taskenv::bring_my_changes(self.m(), t)
    }
    fn agent_manager_any(&self) -> Arc<dyn std::any::Any + Send + Sync> {
        // a reader gets no manager to hang chat tools on
        if self.reads() {
            return Arc::new(());
        }
        Arc::new(self.m().clone())
    }
    fn owner_of(&self, row: &str) -> Option<String> {
        self.m().owner_of(row)
    }
    fn waiting_on(&self, id: &str) -> Vec<String> {
        self.m().waiting_on(id)
    }
    fn set_memory_source(&self, f: Option<Arc<dyn Fn() -> Option<u64> + Send + Sync>>) {
        if self.reads() {
            return;
        }
        self.m().set_memory_source(f)
    }
    /// A screen's runner is used only where the core has none of its own (a test, a developer build with the screen in the process).
    fn set_runner(&self, r: Runner) {
        if self.reads() {
            return;
        }
        if !self.core_runs() {
            self.m().set_runner(r)
        }
    }
    fn set_hooks(&self, h: TaskHooksIn) {
        if self.reads() {
            return;
        }
        if !self.core_runs() {
            TaskMgr::set_hooks(self.m(), h)
        }
    }
}

/// F-IDE-130, F-IDE-131: what the agent inbox adds (answer, tell, resume, the conversation). A child module so it reaches the hub's own lookups.
#[path = "work_inbox.rs"]
pub mod inbox;

#[cfg(test)]
#[path = "work_hub_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "work_assign_tests.rs"]
mod assign_tests;
