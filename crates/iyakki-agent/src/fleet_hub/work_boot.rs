//! What starts fleet work and keeps it going on this computer (F-FLEET-25, F-FLEET-26; the wiring of slices 2 and 3).
//!
//! * **Roles are kept.** The person's choice (this computer is the master of a fleet's work; this computer takes work from that master) is
//!   written to `fleet/work/role.json` when it is made and removed when it is switched off. When the channel starts after a restart,
//!   [`Hub::work_roles_restore`] starts the roles again from that file: the master replays its ledger, the host reads its saved state.
//!   Restoring asks nobody: the person already chose. A role that cannot be restored (the fleet or the master member is gone) is written to
//!   the audit log in words and the file is kept, so nothing is dropped without a trace.
//! * **Timers.** The channel's own threads call `work_master_tick` about once a second and `work_host_tick` about every ten seconds while the
//!   role exists. A tick that fails is written to the audit log once per change of the error, never swallowed.
//! * **The clock** is this computer's own steady counter in milliseconds (tests move a fake one). Each role counts its own seconds from the
//!   moment it started, so a role started again never double counts the uptime.
//! * **Trusted developer computer**: read through a closure the door sets (the person's "Trusted dev computer" switch).
//! * **Progress** of a running task (percent, cost, tokens) is kept beside the inbox so the host agent can report it to the master.

use std::sync::atomic::{AtomicU64, Ordering as AO};
use std::time::Instant;

use iyakki_work_model::{Config, Fence, HostCaps, WorkId};

use super::*;

/// See [`Hub::work_wiring`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkWiring {
    pub facts: Option<crate::fleet_machine::MachineFacts>,
    pub job_runner: bool,
    pub week_minute: Option<u32>,
}

pub(super) struct WorkBoot {
    clock: Arc<Mutex<Arc<dyn Fn() -> u64 + Send + Sync>>>,
    dev_trusted: Mutex<Option<Arc<dyn Fn() -> bool + Send + Sync>>>,
    timers_on: AtomicBool,
    ticks: [AtomicU64; 2],
    /// How many times the timer thread looked at the work clock (a quiet-window check waits on this instead of a sleep).
    passes: AtomicU64,
    last_err: Mutex<[String; 2]>,
    progress: Mutex<BTreeMap<String, (u8, u64, u64)>>,
    /// The runner of job items on this computer (the real one is the row F-FLEET-31) and its quota.
    jobs: Mutex<Option<(Arc<dyn crate::fleet_job::JobRunner>, crate::fleet_job::Quota)>>,
    /// The local clock the quiet-hours schedules follow (minutes since Sunday 00:00), and what they did (F-FLEET-35).
    pub(super) wall: Mutex<Option<Arc<dyn Fn() -> u32 + Send + Sync>>>,
    pub(super) sched: Mutex<super::work_schedule::SchedState>,
    /// What this machine says about itself in a hello (F-FLEET-37).
    facts: Mutex<Option<Arc<dyn Fn() -> crate::fleet_machine::MachineFacts + Send + Sync>>>,
    /// Logs of job items on their way to this master (F-FLEET-39).
    pub(super) logs: Mutex<BTreeMap<String, super::work_logs::Part>>,
    /// The lease each running job with a source runs under, by job id (F-FLEET-47), and this hub as an `Arc` could find it (set by `Hub::open`).
    pub(super) source_leases: Mutex<BTreeMap<String, (WorkId, Fence)>>,
    pub(super) me: Mutex<std::sync::Weak<Hub>>,
}

impl Default for WorkBoot {
    fn default() -> WorkBoot {
        let t0 = Instant::now();
        let clock: Arc<dyn Fn() -> u64 + Send + Sync> = Arc::new(move || t0.elapsed().as_millis() as u64);
        WorkBoot { clock: Arc::new(Mutex::new(clock)), dev_trusted: Mutex::new(None), timers_on: AtomicBool::new(true), ticks: [AtomicU64::new(0), AtomicU64::new(0)], passes: AtomicU64::new(0), last_err: Mutex::new([String::new(), String::new()]), progress: Mutex::new(BTreeMap::new()), jobs: Mutex::new(None), wall: Mutex::new(None), sched: Mutex::new(Default::default()), facts: Mutex::new(None), logs: Mutex::new(BTreeMap::new()), source_leases: Mutex::new(BTreeMap::new()), me: Mutex::new(std::sync::Weak::new()) }
    }
}

/// The roles this computer has in fleet work, as kept in `fleet/work/role.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkRoles {
    /// The fleet this computer is the work master of.
    #[serde(default)]
    pub master: Option<String>,
    /// The master this computer takes work from.
    #[serde(default)]
    pub host: Option<HostRole>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostRole {
    pub fleet: String,
    /// The member id of the master.
    pub master: String,
    pub slots: u32,
}

/// How often the master's timers run, and the host's (milliseconds).
/// The tool a host lists when it can run job items; a job item requires it.
pub const JOB_RUNNER_TOOL: &str = "job-runner";

pub const MASTER_EVERY_MS: u64 = 1_000;
pub const HOST_EVERY_MS: u64 = 10_000;

impl Hub {
    /// Install the runner that takes job items on this computer (before the host role starts; the role lists the tool `job-runner`).
    pub fn set_work_job_runner(&self, r: Arc<dyn crate::fleet_job::JobRunner>, q: crate::fleet_job::Quota) {
        *lock(&self.wboot.jobs) = Some((r, q));
    }

    /// The job runner that is installed (the tests start jobs on it directly).
    pub fn work_job_runner(&self) -> Option<Arc<dyn crate::fleet_job::JobRunner>> {
        lock(&self.wboot.jobs).as_ref().map(|(r, _)| r.clone())
    }

    /// Is a job runner installed (F-FLEET-42: a cluster that appears after boot gets one then)?
    pub fn job_runner_installed(&self) -> bool {
        lock(&self.wboot.jobs).is_some()
    }

    /// The door: how this computer finds out what it can take (processors, memory, GPU, images, tools, models, layer versions). Asked each
    /// time a work role starts, so a restart after an update says the new versions.
    pub fn set_work_facts(&self, f: Arc<dyn Fn() -> crate::fleet_machine::MachineFacts + Send + Sync>) {
        *lock(&self.wboot.facts) = Some(f);
    }

    /// What the start-up wiring gave this hub (F-FLEET-41): the facts it will say in a hello, whether a job runner is installed, and the
    /// local week-minute the quiet-hours schedule reads now. Nothing here starts anything.
    pub fn work_wiring(&self) -> WorkWiring {
        let facts = lock(&self.wboot.facts).clone().map(|f| f());
        let week_minute = lock(&self.wboot.wall).clone().map(|w| w());
        WorkWiring { facts, job_runner: lock(&self.wboot.jobs).is_some(), week_minute }
    }

    /// Tests: the steady clock of the work timers and roles, in milliseconds.
    pub fn set_work_clock(&self, f: Arc<dyn Fn() -> u64 + Send + Sync>) {
        *lock(&self.wboot.clock) = f;
    }

    /// Tests: switch the channel's work timers off (a test that ticks by hand) or on.
    pub fn set_work_timers(&self, on: bool) {
        self.wboot.timers_on.store(on, AO::SeqCst);
    }

    /// How many times the timers finished the master's tick and the host's tick.
    pub fn work_ticks(&self) -> (u64, u64) {
        (self.wboot.ticks[0].load(AO::SeqCst), self.wboot.ticks[1].load(AO::SeqCst))
    }

    /// How many times the timer thread has read the work clock and decided what was due (tests: "the timer looked again and did nothing").
    pub fn work_timer_passes(&self) -> u64 {
        self.wboot.passes.load(AO::SeqCst)
    }

    /// The door gives the hub the person's "Trusted dev computer" switch, read each time it matters.
    pub fn set_dev_trusted(&self, f: Arc<dyn Fn() -> bool + Send + Sync>) {
        *lock(&self.wboot.dev_trusted) = Some(f);
    }

    pub fn dev_trusted(&self) -> bool {
        lock(&self.wboot.dev_trusted).clone().is_some_and(|f| f())
    }

    fn work_now_ms(&self) -> u64 {
        let f = lock(&self.wboot.clock).clone();
        f()
    }

    /// Seconds since now, on the hub's work clock (a role's own steady counter).
    fn work_elapsed(&self) -> Arc<dyn Fn() -> u64 + Send + Sync> {
        let c = self.wboot.clock.clone();
        let t0 = (lock(&c).clone())();
        Arc::new(move || (lock(&c).clone())().saturating_sub(t0) / 1000)
    }

    fn role_path(&self) -> PathBuf {
        self.fd().join("work").join("role.json")
    }

    /// The roles kept for this computer. A missing file is no roles; a damaged one is an error in words (nothing is guessed).
    pub fn work_roles(&self) -> Result<WorkRoles, String> {
        match std::fs::read_to_string(self.role_path()) {
            Ok(t) => serde_json::from_str(&t).map_err(|e| format!("the saved work roles of this computer are damaged: {e}")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(WorkRoles::default()),
            Err(e) => Err(format!("could not read the saved work roles: {e}")),
        }
    }

    fn save_roles(&self, r: &WorkRoles) -> Result<(), String> {
        let p = self.role_path();
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("could not make {}: {e}", d.display()))?;
        }
        write_private(&p, &serde_json::to_string(r).map_err(|e| e.to_string())?)
    }

    fn edit_roles(&self, f: impl FnOnce(&mut WorkRoles)) -> Result<(), String> {
        let mut r = self.work_roles()?;
        f(&mut r);
        self.save_roles(&r)
    }

    fn start_master_role(&self, fleet: &str) -> Result<String, String> {
        let fid = self.fleet_id(fleet)?;
        let path = self.fd().join("work").join("ledger");
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("could not make {}: {e}", d.display()))?;
        }
        self.work_master_start(&fid, &path, Config::default(), self.work_elapsed())?;
        Ok(fid)
    }

    fn start_host_role(self: &Arc<Self>, fleet: &str, master: &str, slots: u32) -> Result<HostRole, String> {
        let fid = self.fleet_id(fleet)?;
        let mid = self.work_member(&fid, master)?;
        let mut exec = crate::fleet_work_exec::InboxExecutor::new(self, &fid, &mid).with_runner(Arc::new({ let data = self.dir.clone(); crate::fleet_work_exec::ProcessRunner { cwd: std::env::current_dir().unwrap_or_else(|_| ".".into()), tests: Some({ let w = self.weak(); Arc::new(move || w.upgrade()?.attached().and_then(|a| a.test.clone().map(|(p, args)| (a.root.clone(), p, args)))) }), build: Some({ let w = self.weak(); Arc::new(move |target: &str| { let root = w.upgrade()?.attached()?.root.clone(); let mut parts = crate::projectstate::detect_stack(&root, "").build.split_whitespace().map(str::to_string).collect::<Vec<_>>(); if parts.is_empty() { return None; } let program = parts.remove(0); parts.push(target.to_string()); Some((root, program, parts)) }) }), logs: Some({ let dir = crate::fleet_host_logs::fleet_log_dir(&self.fd().join("work").join("hostlogs"), &fid); Arc::new(move |n: u32| crate::fleet_host_logs::newest_log_tail(&dir, n)) }), layers: Some(Arc::new(move || crate::fleet_machine::layer_words(std::path::Path::new("/"), &data))) } }));
        // F-FLEET-43: the copies of finished job logs are kept on disk, one folder per fleet (the person's own pairing), until the master has them
        exec = exec.with_log_dir(&crate::fleet_host_logs::fleet_log_dir(&self.fd().join("work").join("hostlogs"), &fid));
        let mut caps = HostCaps { slots, ..Default::default() };
        if let Some(f) = lock(&self.wboot.facts).clone() {
            f().apply(&mut caps);
        }
        // a computer with a job runner says so: a job item is only leased to a host that lists the tool
        if let Some((r, q)) = lock(&self.wboot.jobs).clone() {
            // what the job runner can take (the images its cluster holds, a GPU) is part of what this host has
            let c = r.caps();
            caps.gpu |= c.gpu;
            caps.images.extend(c.images);
            caps.images.sort();
            caps.images.dedup();
            exec = exec.with_jobs(r, q);
            caps.tools.push(JOB_RUNNER_TOOL.into());
        }
        self.work_host_start_default(&fid, &mid, caps, Arc::new(exec), self.work_elapsed())?;
        Ok(HostRole { fleet: fid, master: mid, slots })
    }

    /// This computer becomes the master of `fleet`'s work, and stays so after a restart.
    pub fn work_role_master_on(&self, fleet: &str) -> Result<(), String> {
        let fid = self.start_master_role(fleet)?;
        self.edit_roles(|r| r.master = Some(fid))
    }

    pub fn work_role_master_off(&self) -> Result<(), String> {
        self.work_master_stop();
        self.edit_roles(|r| r.master = None)
    }

    /// This computer takes work from `master` (a member of `fleet`), and keeps doing so after a restart.
    pub fn work_role_host_on(self: &Arc<Self>, fleet: &str, master: &str, slots: u32) -> Result<(), String> {
        let role = self.start_host_role(fleet, master, slots)?;
        self.edit_roles(|r| r.host = Some(role))
    }

    pub fn work_role_host_off(&self) -> Result<(), String> {
        self.work_host_stop();
        self.edit_roles(|r| r.host = None)
    }

    /// In words: what this computer does in fleet work now and what is kept for the next start.
    pub fn work_role_text(&self) -> String {
        let live = (lock(&self.work_master).is_some(), lock(&self.work_host).is_some());
        let kept = self.work_roles();
        let (t, h) = self.work_ticks();
        let part = |on: bool, name: &str, kept: bool| format!("{name}: {}{}", if on { "running" } else { "off" }, if kept { " (kept for the next start)" } else { "" });
        match kept {
            Ok(k) => format!("{}; {}. Timers ran {t} master and {h} host ticks.", part(live.0, "master", k.master.is_some()), part(live.1, "host", k.host.is_some())),
            Err(e) => format!("master: {}; host: {}. {e}", if live.0 { "running" } else { "off" }, if live.1 { "running" } else { "off" }),
        }
    }

    /// Start the roles kept in the role file (after a restart, when the channel starts). Nothing is asked: the person chose already. A role
    /// that does not start is written to the audit log in words, and the file keeps it.
    pub fn work_roles_restore(self: &Arc<Self>) {
        let roles = match self.work_roles() {
            Ok(r) => r,
            Err(e) => {
                self.audit("work.role.restore_failed", &format!("which=file {e}"));
                return;
            }
        };
        if let Some(f) = roles.master.as_deref().filter(|_| lock(&self.work_master).is_none()) {
            match self.start_master_role(f) {
                Ok(_) => self.audit("work.role.restored", "which=master"),
                Err(e) => self.audit("work.role.restore_failed", &format!("which=master {e}")),
            }
        }
        if let Some(h) = roles.host.as_ref().filter(|_| lock(&self.work_host).is_none()) {
            match self.start_host_role(&h.fleet, &h.master, h.slots) {
                Ok(_) => self.audit("work.role.restored", "which=host"),
                Err(e) => self.audit("work.role.restore_failed", &format!("which=host {e}")),
            }
        }
    }

    /// One run of a timer: `master` or host. Nothing to do when the role is off; an error is audited once per change.
    pub(super) fn work_timer_step(&self, master: bool) {
        let which = usize::from(!master);
        let on = if master { lock(&self.work_master).is_some() } else { lock(&self.work_host).is_some() };
        if !on {
            return;
        }
        let r = if master { self.work_master_tick() } else { self.work_host_tick() };
        let mut last = lock(&self.wboot.last_err);
        match r {
            Ok(()) => {
                if !last[which].is_empty() {
                    last[which].clear();
                    drop(last);
                    self.audit("work.tick.recovered", if master { "which=master" } else { "which=host" });
                }
            }
            Err(e) => {
                if last[which] != e {
                    last[which] = e.clone();
                    drop(last);
                    self.audit("work.tick.failed", &format!("which={} {}", if master { "master" } else { "host" }, clean(&e, 200)));
                }
            }
        }
        // counted when the tick has finished, audit line included (a test that waits for the count finds the effects done)
        self.wboot.ticks[which].fetch_add(1, AO::SeqCst);
    }

    /// The channel's timer thread: master ticks every second, host ticks every ten, on the work clock.
    pub(super) fn work_timer_loop(self: &Arc<Self>, stop: &AtomicBool) {
        let (mut next_m, mut next_h) = (0u64, 0u64);
        while !stop.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(20));
            if !self.wboot.timers_on.load(AO::SeqCst) {
                continue;
            }
            let now = self.work_now_ms();
            if now >= next_m {
                next_m = now + MASTER_EVERY_MS;
                self.work_timer_step(true);
                self.work_schedule_step();
            }
            if now >= next_h {
                next_h = now + HOST_EVERY_MS;
                self.work_timer_step(false);
            }
            self.wboot.passes.fetch_add(1, AO::SeqCst);
        }
    }

    // ------------------------------------------------------------------------------------------ progress of running tasks

    /// The worker tells how far a running task is (percent, cost in cents, tokens); the next host tick reports it to the master.
    pub fn work_inbox_progress(&self, id: &str, pct: u8, cost_cents: u64, tokens: u64) {
        lock(&self.wboot.progress).insert(id.to_string(), (pct.min(100), cost_cents, tokens));
    }

    pub fn work_inbox_progress_of(&self, id: &str) -> (u8, u64, u64) {
        lock(&self.wboot.progress).get(id).copied().unwrap_or((0, 0, 0))
    }
}
