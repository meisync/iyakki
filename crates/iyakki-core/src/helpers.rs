//! Helper services that init starts and keeps running as child processes of the core: the fan service (F-DRIVERS-14) and the
//! privileged VPN helper (F-VPN-05, F-VPN-16). One small supervisor serves both.
//!
//! * A helper is the core's own program with a subcommand (`iyakki fan-service`, `iyakki vpn-helper`), started with a fixed
//!   argument list and no shell. Nothing is started unless the person's setting for it is on.
//! * It is restarted when it exits, with a growing pause; a helper that keeps dying straight after it starts is given up on
//!   (and the audit log says so) instead of being restarted forever.
//! * Stopping sends SIGTERM, waits a grace period, then kills it.
//! * Everything it prints on standard output is read by the supervisor: a line `AUDIT<TAB>event<TAB>detail` becomes an audit
//!   line written by the core (one writer of the audit log), any other line goes to the log. Every start, exit, restart and
//!   give-up is audited by the supervisor itself.

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What to run.
#[derive(Clone, Debug)]
pub struct Spec {
    pub name: String,
    pub program: PathBuf,
    pub args: Vec<String>,
}

/// What one start of a helper adds to its [`Spec`]: decided right before every start (the first, and each restart), see [`supervise_prepared`].
#[derive(Debug, Default)]
pub struct Launch {
    /// Arguments after the ones of the spec.
    pub args: Vec<String>,
    /// A descriptor the helper inherits under the same number (everything else of the core stays close-on-exec). Closed here after the start.
    pub inherit: Option<std::os::fd::OwnedFd>,
}

/// Asked right before every start of a prepared helper.
pub type Prepare = Arc<dyn Fn() -> Launch + Send + Sync>;

/// How hard to try.
#[derive(Clone, Copy, Debug)]
pub struct Policy {
    pub first_pause: Duration,
    pub max_pause: Duration,
    /// A helper that ran at least this long is healthy: the pause and the failure count start over.
    pub healthy_after: Duration,
    /// This many starts in a row that died before `healthy_after`: give up.
    pub max_rapid: u32,
    /// Time between SIGTERM and the kill.
    pub grace: Duration,
}

impl Default for Policy {
    fn default() -> Policy {
        Policy { first_pause: Duration::from_secs(1), max_pause: Duration::from_secs(30), healthy_after: Duration::from_secs(20), max_rapid: 5, grace: Duration::from_secs(5) }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Running { pid: u32, starts: u32 },
    Waiting { starts: u32 },
    GaveUp { starts: u32 },
    Stopped { starts: u32 },
}

/// A running supervisor of one helper.
pub struct Handle {
    stop: Arc<AtomicBool>,
    state: Arc<Mutex<State>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

pub type Audit = Arc<dyn Fn(&str, &str) + Send + Sync>;

impl Handle {
    pub fn state(&self) -> State {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    /// Stops the helper (SIGTERM, then the kill after the grace period) and ends the supervisor.
    pub fn stop(mut self) -> State {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.state()
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Starts supervising `spec` on a thread of its own. `audit(event, detail)` receives the supervisor's lines and the helper's `AUDIT` lines.
pub fn supervise(spec: Spec, policy: Policy, audit: Audit) -> Handle {
    let stop = Arc::new(AtomicBool::new(false));
    let state = Arc::new(Mutex::new(State::Waiting { starts: 0 }));
    let (s2, st2) = (stop.clone(), state.clone());
    let thread = std::thread::Builder::new().name(format!("iyakki-svc-{}", spec.name)).spawn(move || run(&spec, policy, &audit, &s2, &st2, None, None)).ok();
    Handle { stop, state, thread }
}

/// [`supervise`] for a helper whose command depends on the moment it is started: `prepare` is asked before EVERY start (the first one and each restart
/// after a crash), and what it answers is added to the spec for that start only. The UI program uses it (F-SPLIT-60): its first start of a boot shows the
/// boot screen, every later one is quiet and inherits the kept card handle.
pub fn supervise_prepared(spec: Spec, policy: Policy, audit: Audit, prepare: Prepare) -> Handle {
    let stop = Arc::new(AtomicBool::new(false));
    let state = Arc::new(Mutex::new(State::Waiting { starts: 0 }));
    let (s2, st2) = (stop.clone(), state.clone());
    let thread = std::thread::Builder::new().name(format!("iyakki-svc-{}", spec.name)).spawn(move || run(&spec, policy, &audit, &s2, &st2, None, Some(prepare))).ok();
    Handle { stop, state, thread }
}

/// The command of one start: the spec, plus what `launch` adds. The inherited descriptor loses its close-on-exec flag in the child only.
fn command(spec: &Spec, launch: &Launch) -> Command {
    let mut c = Command::new(&spec.program);
    c.args(&spec.args).args(&launch.args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(fd) = &launch.inherit {
        use std::os::fd::AsRawFd;
        use std::os::unix::process::CommandExt;
        let raw = fd.as_raw_fd();
        // SAFETY: runs in the child between fork and exec; fcntl is async-signal-safe and touches only the child's descriptor table.
        unsafe {
            c.pre_exec(move || if libc::fcntl(raw, libc::F_SETFD, 0) < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
        }
    }
    c
}

/// F-SDK-4902: supervise a helper the OLD core started and that still runs as a child of this process (a live restart is an exec of the same process 1, so it is
/// ours to wait for). The supervisor keeps that process (same pid, no stop, no second copy); only when it ends does it start its own by the usual rule, and a
/// stop ends it like one it started. `adopted.start_ticks` guards against a reused pid: a process that started at another tick is not adopted and the
/// supervisor starts its own. The helper's output pipe belonged to the old core and is gone, so its `AUDIT` lines are not forwarded until it is started again.
pub fn supervise_adopting(spec: Spec, policy: Policy, audit: Audit, adopted: crate::liverestart::ChildRec) -> Handle {
    let stop = Arc::new(AtomicBool::new(false));
    let state = Arc::new(Mutex::new(State::Waiting { starts: 0 }));
    let (s2, st2) = (stop.clone(), state.clone());
    let thread = std::thread::Builder::new().name(format!("iyakki-svc-{}", spec.name)).spawn(move || run(&spec, policy, &audit, &s2, &st2, Some(adopted), None)).ok();
    Handle { stop, state, thread }
}

/// Is the process still the one that was adopted? Same pid, same start tick, not a zombie. A child of this process that ended is reaped here (`waitpid`), so
/// its supervisor never leaves a zombie; a process that is not our child is only looked at in `/proc`.
fn adopted_alive(proc_root: &std::path::Path, rec: &crate::liverestart::ChildRec) -> bool {
    let mut st = 0;
    // SAFETY: waitpid(2) with the pid of a child of this process (or one that is not: ECHILD) and a local status
    let r = unsafe { libc::waitpid(rec.pid as libc::pid_t, &mut st, libc::WNOHANG) };
    if r == rec.pid as libc::pid_t {
        return false;
    }
    let Ok(text) = std::fs::read_to_string(proc_root.join(rec.pid.to_string()).join("stat")) else { return false };
    let Some((_, _, ticks)) = crate::liverestart::parse_stat(&text) else { return false };
    let zombie = text.rsplit(')').next().is_some_and(|r| r.trim_start().starts_with('Z'));
    ticks == rec.start_ticks && !zombie
}

/// SIGTERM an adopted process, wait for the grace period, then SIGKILL. Returns how it ended, in words.
fn terminate_adopted(rec: &crate::liverestart::ChildRec, grace: Duration) -> String {
    let proc_root = std::path::Path::new("/proc");
    // SAFETY: kill(2) with the pid of a process we checked just before and a plain signal number
    unsafe { libc::kill(rec.pid as libc::pid_t, libc::SIGTERM) };
    let end = Instant::now() + grace;
    while Instant::now() < end {
        if !adopted_alive(proc_root, rec) {
            return "ended".into();
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    // SAFETY: as above
    unsafe { libc::kill(rec.pid as libc::pid_t, libc::SIGKILL) };
    let mut st = 0;
    // SAFETY: waitpid(2) on our own child (or ECHILD)
    unsafe { libc::waitpid(rec.pid as libc::pid_t, &mut st, 0) };
    "killed after the grace period".into()
}

fn set(state: &Mutex<State>, s: State) {
    *state.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = s;
}

fn pause(total: Duration, stop: &AtomicBool) {
    let end = Instant::now() + total;
    while Instant::now() < end && !stop.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Waits for the child; a child somebody else already reaped counts as gone.
fn try_exit(child: &mut Child) -> Option<String> {
    match child.try_wait() {
        Ok(Some(s)) => Some(s.to_string()),
        Ok(None) => None,
        Err(e) => Some(format!("gone ({e})")),
    }
}

fn terminate(child: &mut Child, grace: Duration) -> String {
    // SAFETY: kill(2) with a pid of our own child and a plain signal number.
    unsafe {
        libc::kill(child.id() as libc::pid_t, libc::SIGTERM);
    }
    let end = Instant::now() + grace;
    loop {
        if let Some(s) = try_exit(child) {
            return s;
        }
        if Instant::now() >= end {
            let _ = child.kill();
            let _ = child.wait();
            return "killed after the grace period".into();
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn forward_output(child: &mut Child, name: &str, audit: &Audit) -> Option<std::thread::JoinHandle<()>> {
    let out = child.stdout.take()?;
    let (name, audit) = (name.to_string(), audit.clone());
    std::thread::Builder::new()
        .name(format!("iyakki-svc-{name}-out"))
        .spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                match line.strip_prefix("AUDIT\t").and_then(|r| r.split_once('\t')) {
                    Some((event, detail)) => audit(event, &detail.chars().take(500).collect::<String>()),
                    None => log::info!("{name}: {line}"),
                }
            }
        })
        .ok()
}

/// The last lines a program wrote to its error output, kept so that the exit record can say why it stopped (a program that exits at once says
/// its reason there, and the supervisor used to throw it away).
type Tail = std::sync::Arc<Mutex<std::collections::VecDeque<String>>>;

fn keep_error_tail(child: &mut Child, name: &str) -> (Tail, Option<std::thread::JoinHandle<()>>) {
    let tail: Tail = Default::default();
    let Some(err) = child.stderr.take() else { return (tail, None) };
    let kept = tail.clone();
    let reader = std::thread::Builder::new()
        .name(format!("iyakki-svc-{name}-err"))
        .spawn(move || {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                let mut q = kept.lock().unwrap_or_else(|e| e.into_inner());
                if q.len() >= 5 {
                    q.pop_front();
                }
                q.push_back(line.chars().take(200).collect());
            }
        })
        .ok();
    (tail, reader)
}

/// The kept lines as one short text for a record, empty when the program said nothing.
fn tail_text(tail: &Tail) -> String {
    let q = tail.lock().unwrap_or_else(|e| e.into_inner());
    if q.is_empty() {
        return String::new();
    }
    let joined = q.iter().cloned().collect::<Vec<_>>().join(" / ");
    format!(" (it said: {})", joined.chars().take(400).collect::<String>())
}

fn run(spec: &Spec, policy: Policy, audit: &Audit, stop: &AtomicBool, state: &Mutex<State>, adopted: Option<crate::liverestart::ChildRec>, prepare: Option<Prepare>) {
    let (mut starts, mut rapid, mut wait) = (0u32, 0u32, policy.first_pause);
    // F-SDK-4902: a helper of the old core is watched first; when it ends the ordinary loop below starts the supervisor's own
    if let Some(rec) = adopted.filter(|r| adopted_alive(std::path::Path::new("/proc"), r)) {
        starts = 1;
        crate::keep_supervised(rec.pid);
        set(state, State::Running { pid: rec.pid, starts });
        audit("service.adopted", &format!("{} pid {} of the old core is kept running; the new core waits for it", spec.name, rec.pid));
        let proc_root = std::path::Path::new("/proc");
        loop {
            if stop.load(Ordering::SeqCst) {
                let s = terminate_adopted(&rec, policy.grace);
                crate::release_supervised(rec.pid);
                audit("service.stop", &format!("{}: {s}", spec.name));
                set(state, State::Stopped { starts });
                return;
            }
            if !adopted_alive(proc_root, &rec) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        crate::release_supervised(rec.pid);
        audit("service.exit", &format!("{}: the adopted helper (pid {}) ended", spec.name, rec.pid));
        set(state, State::Waiting { starts });
        pause(wait, stop);
        wait = (wait * 2).min(policy.max_pause);
    }
    while !stop.load(Ordering::SeqCst) {
        let began = Instant::now();
        let launch = prepare.as_ref().map(|p| p()).unwrap_or_default();
        let spawned = command(spec, &launch).spawn();
        // the child has its copy of an inherited descriptor now (or the start failed): the supervisor's copy for this start is closed
        drop(launch);
        let mut child = match spawned {
            Ok(c) => c,
            Err(e) => {
                audit("service.start-failed", &format!("{}: {e}", spec.name));
                rapid += 1;
                if rapid >= policy.max_rapid {
                    audit("service.gave-up", &format!("{}: could not be started {rapid} times in a row", spec.name));
                    set(state, State::GaveUp { starts });
                    return;
                }
                set(state, State::Waiting { starts });
                pause(wait, stop);
                wait = (wait * 2).min(policy.max_pause);
                continue;
            }
        };
        starts += 1;
        crate::keep_supervised(child.id());
        set(state, State::Running { pid: child.id(), starts });
        audit("service.start", &format!("{} pid {} (start {starts})", spec.name, child.id()));
        let reader = forward_output(&mut child, &spec.name, audit);
        let (err_tail, err_reader) = keep_error_tail(&mut child, &spec.name);
        let status = loop {
            if stop.load(Ordering::SeqCst) {
                let s = terminate(&mut child, policy.grace);
                crate::release_supervised(child.id());
                if let Some(r) = reader {
                    let _ = r.join();
                }
                audit("service.stop", &format!("{}: {s}", spec.name));
                set(state, State::Stopped { starts });
                return;
            }
            if let Some(s) = try_exit(&mut child) {
                break s;
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        crate::release_supervised(child.id());
        if let Some(r) = reader {
            let _ = r.join();
        }
        if let Some(r) = err_reader {
            let _ = r.join();
        }
        audit("service.exit", &format!("{}: {status}{}", spec.name, tail_text(&err_tail)));
        if began.elapsed() >= policy.healthy_after {
            rapid = 0;
            wait = policy.first_pause;
        } else {
            rapid += 1;
            if rapid >= policy.max_rapid {
                audit("service.gave-up", &format!("{}: stopped {rapid} times in a row soon after it started; not started again", spec.name));
                set(state, State::GaveUp { starts });
                return;
            }
        }
        set(state, State::Waiting { starts });
        pause(wait, stop);
        wait = (wait * 2).min(policy.max_pause);
    }
    set(state, State::Stopped { starts });
}

/// The fan service as the core starts it: the same program, the real `/sys` and the data folder.
pub fn fan_spec(exe: PathBuf, sys: &str, data_dir: &str) -> Spec {
    Spec { name: "fan".into(), program: exe, args: vec!["fan-service".into(), "--sys".into(), sys.into(), "--data".into(), data_dir.into()] }
}

/// The VPN helper as the core starts it: allowing only `uid` (the user the VPN session runs as) at `socket`.
pub fn vpn_helper_spec(exe: PathBuf, uid: u32, socket: &str) -> Spec {
    Spec { name: "vpn-helper".into(), program: exe, args: vec!["vpn-helper".into(), "--allow-uid".into(), uid.to_string(), "--socket".into(), socket.into()] }
}

/// What init should start now, given the settings below `data_dir`: the fan service only when the person turned fan control on, the
/// VPN helper only when its setting says so. Pure: the caller starts them.
pub fn wanted(exe: &std::path::Path, sys: &str, data_dir: &std::path::Path, own_uid: u32) -> Vec<Spec> {
    wanted_with(exe, sys, data_dir, own_uid, &std::fs::read_to_string("/etc/passwd").unwrap_or_default())
}

/// The user id of the account `name` in the text of a passwd file (`name:x:uid:gid:...`), if it has one.
pub fn account_uid(passwd: &str, name: &str) -> Option<u32> {
    passwd.lines().filter(|l| !l.starts_with('#')).find_map(|l| {
        let mut f = l.split(':');
        (f.next() == Some(name)).then(|| f.nth(1).and_then(|u| u.parse().ok())).flatten()
    })
}

/// [`wanted`] with the passwd file given (tests). The helper allows the account's OWN user id when its setting names none: the VPN
/// session of that person runs as them, not as the core, so the helper no longer has to trust the core's (root's) id on an image
/// whose session runs without root (F-VPN-05). Without a passwd entry the core's own id is the fallback, as before.
pub fn wanted_with(exe: &std::path::Path, sys: &str, data_dir: &std::path::Path, own_uid: u32, passwd: &str) -> Vec<Spec> {
    let mut v = Vec::new();
    if iyakki_drivers::fanservice::load(data_dir).enabled {
        v.push(fan_spec(exe.to_path_buf(), sys, &data_dir.to_string_lossy()));
    }
    #[cfg(feature = "headless")]
    {
        // one helper per socket, whichever account asked for it (the setting lives in each account's VPN folder)
        let mut dirs: Vec<_> = std::fs::read_dir(data_dir.join("vpn")).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        dirs.sort();
        let mut sockets: Vec<String> = Vec::new();
        for d in dirs {
            let s = iyakki_agent::vpn_helper::read_setting(&d);
            if s.enabled && !sockets.contains(&s.socket) {
                let account = d.file_name().and_then(|n| n.to_str()).unwrap_or("");
                let uid = s.allow_uid.or_else(|| account_uid(passwd, account)).unwrap_or(own_uid);
                v.push(vpn_helper_spec(exe.to_path_buf(), uid, &s.socket));
                sockets.push(s.socket);
            }
        }
    }
    let _ = own_uid;
    v
}

/// Keeps the helpers in line with the settings: a helper whose setting was turned on is started, one whose setting was turned
/// off (or changed) is stopped. [`Reconciler::tick`] is cheap; init calls it every few seconds on a thread.
pub struct Reconciler {
    running: Vec<(Spec, Handle)>,
    policy: Policy,
    audit: Audit,
}

impl Reconciler {
    pub fn new(policy: Policy, audit: Audit) -> Reconciler {
        Reconciler { running: Vec::new(), policy, audit }
    }

    /// F-SDK-4902: take over a helper of the old core (see [`supervise_adopting`]); the next [`Reconciler::tick`] keeps it while its spec is wanted and stops it when not.
    pub fn adopt(&mut self, spec: Spec, child: crate::liverestart::ChildRec) {
        let h = supervise_adopting(spec.clone(), self.policy, self.audit.clone(), child);
        self.running.push((spec, h));
    }

    pub fn tick(&mut self, wanted: Vec<Spec>) {
        let (keep, drop): (Vec<_>, Vec<_>) = std::mem::take(&mut self.running).into_iter().partition(|(s, _)| wanted.iter().any(|w| w.name == s.name && w.args == s.args));
        for (_, h) in drop {
            h.stop();
        }
        self.running = keep;
        for w in wanted {
            if !self.running.iter().any(|(s, _)| s.name == w.name && s.args == w.args) {
                let h = supervise(w.clone(), self.policy, self.audit.clone());
                self.running.push((w, h));
            }
        }
    }

    pub fn states(&self) -> Vec<(String, State)> {
        self.running.iter().map(|(s, h)| (s.name.clone(), h.state())).collect()
    }

    pub fn stop_all(&mut self) {
        for (_, h) in std::mem::take(&mut self.running) {
            h.stop();
        }
    }
}

/// Init's part: a thread that reconciles the helpers with the settings every `every` until `stop` is set.
pub fn keep_running(exe: PathBuf, sys: String, data_dir: PathBuf, own_uid: u32, audit: Audit, every: Duration, stop: Arc<AtomicBool>) -> std::io::Result<std::thread::JoinHandle<()>> {
    std::thread::Builder::new().name("iyakki-helpers".into()).spawn(move || {
        let mut r = Reconciler::new(Policy::default(), audit.clone());
        // after a live restart of the core the helpers of the old core still run as children of this process (F-SDK-761, F-SDK-4902): the ones that are exactly what
        // is wanted now are ADOPTED (same process, no stop, no second copy), a helper of ours that is not wanted as it is (arguments changed, setting off, a second copy)
        // is stopped, and on a normal boot there is nothing to find
        let first = wanted(&exe, &sys, &data_dir, own_uid);
        let exe_name = exe.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
        let out = crate::livechildren::reconcile_adopt(std::path::Path::new("/proc"), std::process::id(), &first, &exe_name, crate::livechildren::HELPER_SUBCOMMANDS, Duration::from_secs(5));
        for c in &out.stale {
            audit("live-restart.helper.replaced", &format!("{} (pid {}) of the old core is not wanted as it was and was stopped; the new core starts its own if needed", c.comm, c.pid));
        }
        for (name, c) in out.adopt {
            if let Some(spec) = first.iter().find(|w| w.name == name) {
                audit("live-restart.helper.adopted", &format!("{} (pid {}) of the old core keeps running; the new core took it over", c.comm, c.pid));
                r.adopt(spec.clone(), c);
            }
        }
        while !stop.load(Ordering::SeqCst) {
            r.tick(wanted(&exe, &sys, &data_dir, own_uid));
            pause(every, &stop);
        }
        r.stop_all();
    })
}

#[cfg(test)]
#[path = "helpers_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "helpers_adopt_tests.rs"]
mod adopt_tests;
