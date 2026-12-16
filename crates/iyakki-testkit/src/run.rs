//! One way to run a test (docs/development/TEST-FRAMEWORK.md). `iyakki_testkit::run("name", |cx| { ... })` gives the body a [`TestCx`]: a
//! private root, a virtual clock, a seeded generator and an audit tape. Around the body the kit keeps the promises: a budget and a
//! watchdog report (rule 1), an account of what the test left behind (threads, child processes, listening ports, files in watched
//! folders: rule 5d), a failure report by default (rule 5c), and the stress mode (rule 5b): with `IYAKKI_STRESS=N` the same body runs N
//! times, several at once, each with a seed of its own, and the first failure is reported with the seed that replays it.

use crate::audit::AuditTape;
use crate::reg;
use crate::rng::{self, TestRng};
use crate::root::TestRoot;
use crate::sync::Watch;
use crate::TestClock;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// `IYAKKI_STRESS=N`: run the body N times.
pub const STRESS_VAR: &str = "IYAKKI_STRESS";
/// `IYAKKI_STRESS_THREADS=K`: K at a time (default: twice the cores, at most 32).
pub const STRESS_THREADS_VAR: &str = "IYAKKI_STRESS_THREADS";

/// The leaks a test may leave, by name: `<test name> <kind>:<name>` a line (kinds: thread, child, port, file). The list may only shrink
/// (`dist/scripts/test-ratchets.py`); it starts empty.
const ALLOWED_LEAKS: &str = include_str!("../leak-allow.txt");

/// How a test is run.
#[derive(Clone)]
pub struct Config {
    name: String,
    budget: Duration,
    leak_grace: Duration,
    seed: Option<u64>,
    stress: Option<u32>,
    stress_threads: Option<usize>,
    allow: Vec<String>,
    exact: bool,
}

impl Config {
    /// The defaults: 120 s budget for one run of the body, 5 s for the threads of the test to end after it.
    pub fn new(name: &str) -> Config {
        Config { name: name.to_string(), budget: Duration::from_secs(120), leak_grace: Duration::from_secs(5), seed: None, stress: None, stress_threads: None, allow: Vec::new(), exact: false }
    }
    /// The longest one run of the body may take before the watchdog stops it.
    pub fn budget(mut self, d: Duration) -> Config {
        self.budget = d;
        self
    }
    /// How long the threads the test started may take to end after the body returned (they are waited for, not slept for).
    pub fn leak_grace(mut self, d: Duration) -> Config {
        self.leak_grace = d;
        self
    }
    /// A fixed seed (else `IYAKKI_TEST_SEED`, else a fresh one).
    pub fn seed(mut self, s: u64) -> Config {
        self.seed = Some(s);
        self
    }
    /// Run the body `n` times, `threads` at a time (else `IYAKKI_STRESS` / `IYAKKI_STRESS_THREADS`).
    pub fn stress(mut self, n: u32, threads: usize) -> Config {
        self.stress = Some(n);
        self.stress_threads = Some(threads);
        self
    }
    /// Tolerate one leak by name (`thread:name`, `child:name`, `port:number`, `file:path`). Prefer the checked-in list, which is counted.
    pub fn allow_leak(mut self, what: &str) -> Config {
        self.allow.push(what.to_string());
        self
    }
    /// Also count the threads and child processes of the WHOLE process before and after (catches a thread the product code started by
    /// itself). Only true when nothing else runs in the test program: use with `--test-threads 1`, never under stress.
    pub fn exact_process_accounting(mut self) -> Config {
        self.exact = true;
        self
    }
}

struct Shared {
    test: u64,
    name: String,
    seed: u64,
    iteration: u32,
    root: TestRoot,
    clock: TestClock,
    audit: AuditTape,
    threads: Mutex<Vec<(String, Arc<Watch<bool>>)>>,
    children: Mutex<Vec<(String, std::process::Child)>>,
    ports: Mutex<Vec<(u16, i32)>>,
    watched: Mutex<Vec<(PathBuf, BTreeSet<String>)>>,
}

/// What a test body is given.
#[derive(Clone)]
pub struct TestCx(Arc<Shared>);

/// A thread the test started through the kit.
pub struct Joiner {
    name: String,
    done: Arc<Watch<bool>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Joiner {
    /// Waits for the thread (up to the kit's default budget) and passes its panic on.
    pub fn join(mut self) {
        self.done.wait(&format!("the thread {:?} to end", self.name), crate::BUDGET, |d| *d);
        if let Some(h) = self.handle.take() {
            if let Err(e) = h.join() {
                std::panic::resume_unwind(e);
            }
        }
    }
    /// Has it ended?
    pub fn is_done(&self) -> bool {
        self.done.get()
    }
}

impl TestCx {
    /// The test's name.
    pub fn name(&self) -> &str {
        &self.0.name
    }
    /// The private root of this run of the test.
    pub fn root(&self) -> &TestRoot {
        &self.0.root
    }
    /// The virtual clock of this run (starts at [`TestClock::START_MS`]).
    pub fn clock(&self) -> &TestClock {
        &self.0.clock
    }
    /// The audit tape of this run.
    pub fn audit(&self) -> &AuditTape {
        &self.0.audit
    }
    /// The seed of this run (in every failure message).
    pub fn seed(&self) -> u64 {
        self.0.seed
    }
    /// Which run of the body this is (0 unless under stress).
    pub fn iteration(&self) -> u32 {
        self.0.iteration
    }
    /// A generator seeded with this run's seed (call it once and keep it: every call starts from the seed again).
    pub fn rng(&self) -> TestRng {
        TestRng::new(self.0.seed)
    }

    /// Starts a thread that belongs to the test: it is named, listed in the watchdog report, its kit waits end with the test, and when it
    /// still runs after the body returned the test FAILS ("leaked thread"). Join it, or make it end.
    pub fn spawn(&self, name: &str, f: impl FnOnce() + Send + 'static) -> Joiner {
        let done = Arc::new(Watch::new(false));
        let (d2, test, n2) = (done.clone(), self.0.test, name.to_string());
        self.0.threads.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((name.to_string(), done.clone()));
        let handle = std::thread::Builder::new()
            .name(format!("kit:{}", name.chars().take(40).collect::<String>()))
            .spawn(move || {
                reg::set_current_test(test);
                let _listed = reg::thread_begin(test, &n2);
                // the flag is set also when `f` panics (the panic itself goes to whoever joins)
                struct Done(Arc<Watch<bool>>);
                impl Drop for Done {
                    fn drop(&mut self) {
                        self.0.set(true);
                    }
                }
                let _done = Done(d2);
                f();
            })
            .unwrap_or_else(|e| panic!("testkit: the thread {name:?} could not be started: {e}"));
        Joiner { name: name.to_string(), done, handle: Some(handle) }
    }

    /// Starts a child process that belongs to the test and returns its process id: it is killed and reaped when the test ends, and when
    /// it still runs after the body returned the test FAILS ("leaked child process"). End it with [`TestCx::end_child`].
    pub fn spawn_child(&self, name: &str, mut cmd: std::process::Command) -> u32 {
        let child = cmd.spawn().unwrap_or_else(|e| panic!("testkit: the child {name:?} could not be started: {e}"));
        let pid = child.id();
        self.0.children.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((name.to_string(), child));
        pid
    }

    /// Kills and reaps a child started with [`TestCx::spawn_child`].
    pub fn end_child(&self, pid: u32) {
        let mut kids = self.0.children.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(i) = kids.iter().position(|(_, c)| c.id() == pid) {
            let (_, mut c) = kids.remove(i);
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    /// A listener on a port of its own. The port is accounted for: still listening after the body returned is a failure ("open port").
    pub fn listener(&self) -> std::net::TcpListener {
        use std::os::fd::AsRawFd;
        let l = self.0.root.listener();
        if let Ok(a) = l.local_addr() {
            self.0.ports.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((a.port(), l.as_raw_fd()));
        }
        l
    }

    /// Watches a folder OUTSIDE the private root that the code under test might write to by mistake (a stand-in home, a shared cache): a
    /// new entry there after the body returned is a failure ("leaked file").
    pub fn watch_dir(&self, dir: &Path) {
        self.0.watched.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((dir.to_path_buf(), names_in(dir)));
    }

    /// The failure report of this run so far (it is printed by itself when the test fails).
    pub fn diagnostics(&self) -> String {
        diagnostics(&self.0)
    }
}

fn names_in(dir: &Path) -> BTreeSet<String> {
    std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect()).unwrap_or_default()
}

/// Is the descriptor still a socket bound to `port`? (The listener the kit handed out was not closed.)
fn still_listening(port: u16, fd: i32) -> bool {
    use std::os::fd::FromRawFd;
    // SAFETY: the descriptor is only looked at (`getsockname`); ManuallyDrop keeps this borrowed view from closing it. When the number was
    // closed (and maybe reused by another file) the call fails or names another port, and the answer is "no".
    let view = std::mem::ManuallyDrop::new(unsafe { std::net::TcpListener::from_raw_fd(fd) });
    view.local_addr().is_ok_and(|a| a.port() == port)
}

fn diagnostics(s: &Shared) -> String {
    let wall = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let files = s.root.listing(200);
    let audit = s.audit.last(50);
    let mut out = vec![
        format!("--- testkit report for {} ---", s.name),
        format!("seed {} (run it again with {}={}), iteration {}", s.seed, rng::SEED_VAR, s.seed, s.iteration),
        format!("virtual clock: {} ms (unix {}); wall clock: unix {wall}", s.clock.now_ms(), s.clock.now_unix()),
        format!("boot id: {}", crate::os::boot_id().unwrap_or_else(|| "(none on this operating system)".to_string())),
        format!("private root: {} ({} entr{})", s.root.path().display(), files.len(), if files.len() == 1 { "y" } else { "ies" }),
    ];
    out.extend(files.iter().map(|f| format!("  {f}")));
    out.push(format!("last audit events ({} of {}):", audit.len(), s.audit.events().len()));
    out.extend(if audit.is_empty() { vec![String::from("  none")] } else { audit.iter().map(|a| format!("  {a}")).collect() });
    out.push(reg::report(s.test));
    out.push(String::from("--- end of the report ---"));
    out.join("\n")
}

fn allowed(name: &str, leak: &str, extra: &[String]) -> bool {
    extra.iter().any(|a| a == leak) || ALLOWED_LEAKS.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).any(|l| l.split_once(' ').is_some_and(|(t, k)| t == name && k.trim() == leak))
}

/// What the test left behind; each line is one failure.
fn leaks(s: &Shared, cfg: &Config) -> Vec<String> {
    let mut out = Vec::new();
    // threads: waited for (woken by the thread's own end), never slept for
    let deadline = std::time::Instant::now() + cfg.leak_grace;
    for (name, done) in s.threads.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter() {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if done.wait_quiet(left, |d| *d).is_none() && !allowed(&s.name, &format!("thread:{name}"), &cfg.allow) {
            out.push(format!("leaked thread {name:?}: started by the test and still running {:?} after the test body returned (join it, or tell it to end)", cfg.leak_grace));
        }
    }
    for (name, child) in s.children.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter_mut() {
        if matches!(child.try_wait(), Ok(None)) {
            if !allowed(&s.name, &format!("child:{name}"), &cfg.allow) {
                out.push(format!("leaked child process {name:?} (pid {}): still running after the test body returned (it is killed now)", child.id()));
            }
            let _ = child.kill();
        }
        let _ = child.wait();
    }
    for (port, fd) in s.ports.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter() {
        if still_listening(*port, *fd) && !allowed(&s.name, &format!("port:{port}"), &cfg.allow) {
            out.push(format!("open port {port}: the listener the test took is still open after the test body returned"));
        }
    }
    for (dir, before) in s.watched.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter() {
        for n in names_in(dir).difference(before) {
            let p = dir.join(n);
            if !allowed(&s.name, &format!("file:{}", p.display()), &cfg.allow) {
                out.push(format!("leaked file {}: written outside the private root of the test", p.display()));
            }
        }
    }
    out
}

fn one(cfg: &Config, seed: u64, iteration: u32, body: &Arc<dyn Fn(&TestCx) + Send + Sync>) -> Result<(), String> {
    let test = reg::new_test_id();
    let clock = TestClock::default();
    let tag: String = cfg.name.chars().filter(|c| c.is_ascii_alphanumeric()).take(6).collect();
    let shared = Arc::new(Shared { test, name: cfg.name.clone(), seed, iteration, root: TestRoot::new(&tag), audit: AuditTape::new(clock.clone()), clock, threads: Mutex::default(), children: Mutex::default(), ports: Mutex::default(), watched: Mutex::default() });
    let before = cfg.exact.then(|| (crate::os::thread_count(), crate::os::child_pids()));
    let (cx, b2) = (TestCx(shared.clone()), body.clone());
    let mut problems: Vec<String> = Vec::new();
    if let Err(e) = crate::watchdog::guarded_as(test, &cfg.name, cfg.budget, move || b2(&cx)) {
        problems.push(e);
    }
    problems.extend(leaks(&shared, cfg));
    if let Some((threads, kids)) = before {
        // the test thread of the watchdog has ended by now; anything above the count before is a thread nobody owns
        if let (Some(a), Some(b)) = (threads, crate::os::thread_count()) {
            if b > a && !allowed(&cfg.name, "thread:(process)", &cfg.allow) {
                problems.push(format!("leaked thread(s): the process had {a} thread(s) before the test and has {b} after it (a thread the code under test started and did not end)"));
            }
        }
        if let (Some(a), Some(b)) = (kids, crate::os::child_pids()) {
            let new: Vec<u32> = b.into_iter().filter(|p| !a.contains(p)).collect();
            if !new.is_empty() && !allowed(&cfg.name, "child:(process)", &cfg.allow) {
                problems.push(format!("leaked child process(es) {new:?}: started during the test and still there after it (not waited for, or not ended)"));
            }
        }
    }
    if problems.is_empty() {
        return Ok(());
    }
    let report = diagnostics(&shared);
    // whatever still waits for this test is told to end (a leaked thread parked in a kit wait unwinds)
    reg::cancel(test);
    Err(format!("testkit: {} FAILED (seed {seed}, iteration {iteration}; run it again with {}={seed})\n{}\n{report}", cfg.name, rng::SEED_VAR, problems.join("\n")))
}

/// Runs the body under the kit's rules and returns the failure as words (the kit's own tests use this; a test calls [`run`]).
pub fn try_run(cfg: Config, body: impl Fn(&TestCx) + Send + Sync + 'static) -> Result<(), String> {
    let body: Arc<dyn Fn(&TestCx) + Send + Sync> = Arc::new(body);
    let (env_seed, fixed) = rng::seed_from_env();
    let (seed, fixed) = match cfg.seed {
        Some(s) => (s, true),
        None => (env_seed, fixed),
    };
    let n = cfg.stress.or_else(|| std::env::var(STRESS_VAR).ok().and_then(|v| v.trim().parse().ok())).unwrap_or(1).max(1);
    if n == 1 {
        return one(&cfg, seed, 0, &body);
    }
    let cores = std::thread::available_parallelism().map(|c| c.get()).unwrap_or(4);
    let workers = cfg.stress_threads.or_else(|| std::env::var(STRESS_THREADS_VAR).ok().and_then(|v| v.trim().parse().ok())).unwrap_or((cores * 2).min(32)).clamp(1, n as usize);
    let (next, passed, stop) = (AtomicU32::new(0), AtomicU32::new(0), AtomicBool::new(false));
    let first: Mutex<Option<String>> = Mutex::new(None);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::SeqCst);
                if i >= n || stop.load(Ordering::SeqCst) {
                    break;
                }
                // a fixed seed is the seed of the first run, so a replay of one failure is run 0 of the stress too
                let s_i = if i == 0 && fixed { seed } else { rng::mix(seed ^ ((i as u64) << 32 | i as u64)) };
                match one(&cfg, s_i, i, &body) {
                    Ok(()) => drop(passed.fetch_add(1, Ordering::SeqCst)),
                    Err(e) => {
                        stop.store(true, Ordering::SeqCst);
                        first.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get_or_insert(e);
                    }
                }
            });
        }
    });
    let passed = passed.load(Ordering::SeqCst);
    match first.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner) {
        None => {
            eprintln!("testkit stress: {} passed {passed} of {n} runs, {workers} at a time (base seed {seed})", cfg.name);
            Ok(())
        }
        Some(e) => Err(format!("testkit stress: {} failed after {passed} good run(s) of {n} ({workers} at a time, base seed {seed}); the first failure:\n{e}", cfg.name)),
    }
}

/// Runs a test body under the kit's rules with the defaults of [`Config::new`]; panics with the full report when it fails.
pub fn run(name: &str, body: impl Fn(&TestCx) + Send + Sync + 'static) {
    run_with(Config::new(name), body);
}

/// [`run`] with a chosen configuration.
pub fn run_with(cfg: Config, body: impl Fn(&TestCx) + Send + Sync + 'static) {
    if let Err(e) = try_run(cfg, body) {
        panic!("{e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failing_run_reports_the_seed_the_clock_the_boot_the_files_the_audit_trail_and_the_threads() {
        let e = try_run(Config::new("report-selftest").seed(77), |cx| {
            std::fs::write(cx.root().join("state.json"), b"{}").unwrap();
            cx.clock().advance(Duration::from_secs(90));
            for i in 0..60 {
                cx.audit().record("vault.read", &format!("entry {i}"));
            }
            crate::note("about to compare the lists");
            assert_eq!(cx.rng().range(0, 10), 99, "the lists differ");
        })
        .unwrap_err();
        assert!(e.contains("report-selftest FAILED (seed 77") && e.contains("IYAKKI_TEST_SEED=77"), "{e}");
        assert!(e.contains("the lists differ"), "the test's own words: {e}");
        assert!(e.contains(&format!("virtual clock: {} ms", TestClock::START_MS + 90_000)) && e.contains("boot id: "), "{e}");
        assert!(e.contains("state.json (2 bytes)"), "the files of the private root: {e}");
        assert!(e.contains("last audit events (50 of 60)") && e.contains("entry 59") && e.contains("entry 10") && !e.contains("entry 9\n"), "the last 50 audit events: {e}");
        assert!(e.contains("about to compare the lists"), "the last events: {e}");
    }

    #[test]
    fn a_child_left_running_a_listener_left_open_and_a_file_outside_the_root_fail_the_test_and_tidy_ones_pass() {
        let outside = Arc::new(TestRoot::new("home"));
        let o2 = outside.clone();
        let kept: Arc<Mutex<Vec<std::net::TcpListener>>> = Arc::default();
        let k2 = kept.clone();
        let e = try_run(Config::new("leftovers-selftest"), move |cx| {
            cx.watch_dir(o2.path());
            let mut cat = std::process::Command::new("cat");
            cat.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null());
            cx.spawn_child("the-forgotten-recorder", cat);
            k2.lock().unwrap().push(cx.listener());
            std::fs::write(o2.join("oops.txt"), b"x").unwrap();
        })
        .unwrap_err();
        assert!(e.contains("leaked child process \"the-forgotten-recorder\""), "{e}");
        assert!(e.contains("open port") && e.contains("leaked file") && e.contains("oops.txt"), "{e}");
        kept.lock().unwrap().clear();
        let o3 = outside.clone();
        try_run(Config::new("tidy-selftest").allow_leak("child:the-tolerated-one"), move |cx| {
            cx.watch_dir(o3.path());
            let mut cat = std::process::Command::new("cat");
            cat.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null());
            let pid = cx.spawn_child("the-ended-one", cat);
            cx.end_child(pid);
            let mut cat = std::process::Command::new("cat");
            cat.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null());
            cx.spawn_child("the-tolerated-one", cat);
            drop(cx.listener());
            std::fs::write(cx.root().join("inside.txt"), b"x").unwrap();
        })
        .unwrap();
    }

    #[test]
    fn stress_runs_the_body_many_times_with_roots_and_seeds_of_their_own_and_reports_the_first_failure_with_its_seed() {
        let seen: Arc<Mutex<Vec<(u64, PathBuf)>>> = Arc::default();
        let s2 = seen.clone();
        try_run(Config::new("stress-selftest").stress(40, 8).seed(1), move |cx| {
            assert!(cx.root().path().is_dir());
            s2.lock().unwrap().push((cx.seed(), cx.root().path().to_path_buf()));
        })
        .unwrap();
        let v = seen.lock().unwrap().clone();
        let (seeds, roots): (BTreeSet<u64>, BTreeSet<PathBuf>) = (v.iter().map(|x| x.0).collect(), v.iter().map(|x| x.1.clone()).collect());
        assert_eq!((v.len(), seeds.len(), roots.len()), (40, 40, 40), "forty runs, forty seeds, forty roots");
        assert!(seeds.contains(&1), "the fixed seed is the seed of the first run");
        // a body that fails for one seed in a few: the failure names that seed, and that seed alone fails again
        let flaky = |cx: &TestCx| assert!(cx.rng().range(0, 7) != 3, "the unlucky order");
        let e = try_run(Config::new("flaky-selftest").stress(200, 8).seed(5), flaky).unwrap_err();
        assert!(e.contains("testkit stress: flaky-selftest failed after") && e.contains("the unlucky order"), "{e}");
        let seed: u64 = e.split("IYAKKI_TEST_SEED=").nth(1).and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next()).and_then(|d| d.parse().ok()).expect("the seed is in the message");
        let again = try_run(Config::new("flaky-selftest").seed(seed), flaky).unwrap_err();
        assert!(again.contains("the unlucky order"), "the same seed fails the same way: {again}");
    }
}
