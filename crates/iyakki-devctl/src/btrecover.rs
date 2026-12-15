//! Bounded software recovery of a Bluetooth UART controller that does not answer (KI-5861, F-NET-08).
//!
//! The MacBook Pro 14,1 chip (BCM on `dw-apb-uart`, bound by `hci_uart_bcm`) keeps its state over a warm restart and ACPI gives the kernel no
//! reset line, so `hci0` can come up with `command 0xfc18 tx timeout` and never get an address. The core tries, at most [`MAX_TRIES`] times
//! per boot and spaced: (1) unbind and bind the serial device (found in sysfs under the driver, never by a fixed name), (2) reload the
//! `hci_uart` and `btbcm` modules when they are modules. Each try is one audit line with the step name and the result (no addresses). When
//! it still does not answer the page says what a person can do: switch the computer fully off for 10 seconds.
//!
//! It acts only on the evidence of the BCM serial device ([`serdev_devices`]) together with a controller that is missing or does not
//! answer, so a computer without that controller and a USB adapter are never touched. The decisions ([`Recovery`]) take the time and the
//! actions take a [`Runner`] and a [`Roots`], so tests use a fake sysfs tree and a fake command runner.

use crate::btstate::BtState;
use crate::Roots;
use std::path::Path;
use std::sync::Mutex;

/// Tries per boot.
pub const MAX_TRIES: u8 = 2;
/// A failing controller is left alone this long first (drivers and firmware may still be loading).
pub const SETTLE_SECS: u64 = 20;
/// Time between a try and the next look or try.
pub const SPACING_SECS: u64 = 30;
/// What a person does when the software tries did not help.
pub const COLD_BOOT: &str = "switch the computer fully off for 10 seconds and on again, a restart cannot reset this controller";
/// The driver that binds the Broadcom UART controller.
const DRIVER: &str = "hci_uart_bcm";
/// Modules of the driver stack, in the order they are removed.
const MODULES: [&str; 2] = ["hci_uart", "btbcm"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    UnbindBind,
    ReloadDriver,
}

impl Step {
    /// The name in the audit line.
    pub fn name(self) -> &'static str {
        match self {
            Step::UnbindBind => "unbind_bind",
            Step::ReloadDriver => "reload_driver",
        }
    }
    /// The step in words for the page.
    pub fn words(self) -> &'static str {
        match self {
            Step::UnbindBind => "unbind and bind",
            Step::ReloadDriver => "reload the driver",
        }
    }
}

/// What the next look at the controller decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    Idle,
    Wait,
    Run(Step),
    Recovered,
    GaveUp,
}

/// Runs a program and waits a moment; a fake in tests.
pub trait Runner: Send + Sync {
    fn run(&self, prog: &str, args: &[&str]) -> Result<(), String>;
    fn pause(&self, ms: u64);
}

/// The BCM serial devices bound to the Bluetooth driver (`serial0-0`), found by sysfs.
pub fn serdev_devices(r: &Roots) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(r.sys.join("bus/serial/drivers").join(DRIVER))
        .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("serial") && n.contains('-')).collect())
        .unwrap_or_default();
    v.sort();
    v
}

/// The controller is a BCM UART one that does not answer: its serial device is there and either no `hci` exists or the kernel lists no
/// controller for it. A held-back driver, an answering controller and a machine without the serial device are not this case.
pub fn is_failing(r: &Roots, st: &BtState) -> bool {
    if st.held || serdev_devices(r).is_empty() {
        return false;
    }
    st.adapters.is_empty() || st.controller().is_none()
}

fn put(p: &Path, text: &str) -> Result<(), String> {
    std::fs::write(p, text).map_err(|e| format!("{}: {e}", p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()))
}

/// Do one step.
pub fn apply(step: Step, r: &Roots, run: &dyn Runner) -> Result<(), String> {
    match step {
        Step::UnbindBind => {
            let devs = serdev_devices(r);
            if devs.is_empty() {
                return Err("no serial device is bound to the Bluetooth driver".into());
            }
            let drv = r.sys.join("bus/serial/drivers").join(DRIVER);
            let mut err = None;
            for d in &devs {
                if let Err(e) = put(&drv.join("unbind"), d) {
                    err.get_or_insert(e);
                }
            }
            run.pause(300);
            for d in &devs {
                if let Err(e) = put(&drv.join("bind"), d) {
                    err.get_or_insert(e);
                }
            }
            err.map_or(Ok(()), Err)
        }
        Step::ReloadDriver => {
            let loadable: Vec<&str> = MODULES.iter().copied().filter(|m| r.sys.join("module").join(m).join("initstate").exists()).collect();
            if loadable.is_empty() {
                return Err("the driver is built into the kernel and cannot be reloaded".into());
            }
            let mut err = None;
            for m in &loadable {
                if let Err(e) = run.run("modprobe", &["-r", m]) {
                    err.get_or_insert(e);
                }
            }
            run.pause(500);
            for m in loadable.iter().rev() {
                if let Err(e) = run.run("modprobe", &[m]) {
                    err.get_or_insert(e);
                }
            }
            err.map_or(Ok(()), Err)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Watching,
    Recovered,
    GaveUp,
}

/// The bookkeeping of the tries of one boot.
#[derive(Debug)]
pub struct Recovery {
    first_seen: Option<u64>,
    last_try: Option<u64>,
    steps: Vec<(Step, Result<(), String>)>,
    phase: Phase,
}

impl Default for Recovery {
    fn default() -> Self {
        Recovery { first_seen: None, last_try: None, steps: Vec::new(), phase: Phase::Watching }
    }
}

impl Recovery {
    /// What to do now. `now` is seconds on any steady clock; `failing` is [`is_failing`].
    pub fn plan(&mut self, now: u64, failing: bool) -> Plan {
        if !failing {
            self.first_seen = None;
            if !self.steps.is_empty() && self.phase != Phase::Recovered {
                self.phase = Phase::Recovered;
                return Plan::Recovered;
            }
            return Plan::Idle;
        }
        if self.phase == Phase::Recovered {
            self.phase = Phase::Watching;
        }
        let first = *self.first_seen.get_or_insert(now);
        let since_try = self.last_try.map(|t| now.saturating_sub(t));
        if self.steps.len() >= usize::from(MAX_TRIES) {
            return match (self.phase, since_try) {
                (Phase::GaveUp, _) => Plan::Idle,
                (_, Some(s)) if s >= SPACING_SECS => {
                    self.phase = Phase::GaveUp;
                    Plan::GaveUp
                }
                _ => Plan::Wait,
            };
        }
        if now.saturating_sub(first) < SETTLE_SECS || since_try.is_some_and(|s| s < SPACING_SECS) {
            return Plan::Wait;
        }
        Plan::Run(if self.steps.is_empty() { Step::UnbindBind } else { Step::ReloadDriver })
    }

    /// A step was done.
    pub fn record(&mut self, step: Step, res: Result<(), String>, now: u64) {
        self.steps.push((step, res));
        self.last_try = Some(now);
    }

    /// Plan, do and audit in one go (the tests and the caller that has no thread to spare use this).
    pub fn tick(&mut self, now: u64, failing: bool, r: &Roots, run: &dyn Runner, audit: &dyn Fn(&str)) -> Plan {
        let plan = self.plan(now, failing);
        match plan {
            Plan::Run(step) => {
                let res = apply(step, r, run);
                audit(&audit_line(step, &res));
                self.record(step, res, now);
            }
            Plan::Recovered => audit(&format!("bluetooth.recover step=check result=recovered tries={}", self.steps.len())),
            Plan::GaveUp => audit(&format!("bluetooth.recover step=check result=gave_up tries={}", self.steps.len())),
            Plan::Idle | Plan::Wait => {}
        }
        plan
    }

    /// The words for the Bluetooth page and `dev info`; `None` while nothing was tried.
    pub fn report(&self) -> Option<String> {
        if self.steps.is_empty() {
            return None;
        }
        let tried: Vec<String> = self.steps.iter().map(|(s, r)| if r.is_ok() { s.words().to_string() } else { format!("{} (failed)", s.words()) }).collect();
        Some(match self.phase {
            Phase::Recovered => format!("The controller answered after: {}.", tried.join(", ")),
            Phase::GaveUp => format!("Tried: {}. Still no answer: {COLD_BOOT}.", tried.join(", ")),
            Phase::Watching if self.steps.len() >= usize::from(MAX_TRIES) => format!("Tried: {}. Still no answer: {COLD_BOOT}.", tried.join(", ")),
            Phase::Watching => format!("Tried: {}. Waiting to see whether the controller answers.", tried.join(", ")),
        })
    }
}

fn audit_line(step: Step, res: &Result<(), String>) -> String {
    match res {
        Ok(()) => format!("bluetooth.recover step={} result=ok", step.name()),
        Err(e) => format!("bluetooth.recover step={} result=failed ({})", step.name(), e.lines().next().unwrap_or("")),
    }
}

// ------------------------------------------------------------------------------------------------ the real machine

struct RealRunner;

impl Runner for RealRunner {
    fn run(&self, prog: &str, args: &[&str]) -> Result<(), String> {
        let out = std::process::Command::new(prog).args(args).output().map_err(|e| format!("{prog} did not run: {e}"))?;
        if out.status.success() {
            Ok(())
        } else {
            Err(format!("{prog} failed: {}", String::from_utf8_lossy(&out.stderr).lines().next().unwrap_or("no reason")))
        }
    }
    fn pause(&self, ms: u64) {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
}

struct Global {
    rec: Recovery,
    running: bool,
}

static GLOBAL: Mutex<Option<Global>> = Mutex::new(None);
static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
type Sink = std::sync::Arc<dyn Fn(&str) + Send + Sync>;
static AUDIT: Mutex<Option<Sink>> = Mutex::new(None);

/// The core registers where the audit lines go (the audit log); a later call replaces the earlier one. Lines that another program (the one
/// that showed the page) left in the state file are forwarded to it at once and whenever the core reports.
pub fn set_audit_sink(f: Box<dyn Fn(&str) + Send + Sync>) {
    *AUDIT.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(std::sync::Arc::from(f));
    forward_pending();
}

fn sink() -> Option<Sink> {
    AUDIT.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

/// Audit one line: to the sink of this program when it has one, and always into the state file, so the core can audit what another program did.
fn audit(line: &str) {
    let sk = sink();
    match &sk {
        Some(_) => {}
        None => eprintln!("{line}"),
    }
    let rep = lock().as_ref().and_then(|g| g.rec.report());
    Spool::system().note(unix_now(), line, rep, sk.as_deref().map(|f| f as &dyn Fn(&str)));
}

/// Send the lines nobody audited yet (written by another program) to this program's sink, if it has one.
pub fn forward_pending() {
    if let Some(f) = sink() {
        Spool::system().forward(unix_now(), &*f);
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

// ------------------------------------------------------------------------------------------------ the state file (KI-5924)

/// A file older than this is not this boot's story (the file lives in a memory-backed folder that a boot empties anyway).
pub const STALE_SECS: u64 = 6 * 3600;
const MAX_LINES: usize = 50;
const HEADER: &str = "iyakki-bt-recover 1";

/// What the program that ran the recovery leaves for the core: the report words and the audit lines, each marked when it was audited.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Saved {
    pub at: u64,
    pub report: Option<String>,
    pub lines: Vec<String>,
    /// How many of `lines` reached the audit log.
    pub forwarded: usize,
}

/// The state file: written whole to a temporary name and renamed, read with a version header, a timestamp and a size limit.
pub struct Spool {
    path: std::path::PathBuf,
}

/// Mask a Bluetooth address (six hex pairs) so no address reaches a line or the report.
pub fn scrub(s: &str) -> String {
    let b: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < b.len() {
        let is_addr = i + 17 <= b.len() && (0..17).all(|k| if k % 3 == 2 { b[i + k] == ':' } else { b[i + k].is_ascii_hexdigit() }) && b.get(i + 17).is_none_or(|c| !c.is_ascii_hexdigit());
        if is_addr {
            out.push_str("<address>");
            i += 17;
        } else {
            out.push(if b[i] == '\n' || b[i] == '\r' { ' ' } else { b[i] });
            i += 1;
        }
    }
    out
}

impl Spool {
    pub fn at(path: impl Into<std::path::PathBuf>) -> Spool {
        Spool { path: path.into() }
    }
    /// The real place: `IYAKKI_BT_RECOVER_STATE` or the runtime folder.
    pub fn system() -> Spool {
        Spool::at(std::env::var_os("IYAKKI_BT_RECOVER_STATE").map(std::path::PathBuf::from).unwrap_or_else(|| "/run/iyakki/bt-recover.state".into()))
    }
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The saved state; `None` when missing, corrupt or older than [`STALE_SECS`].
    pub fn load(&self, now: u64) -> Option<Saved> {
        let text = std::fs::read_to_string(&self.path).ok()?;
        if text.len() > 64 * 1024 {
            return None;
        }
        let mut it = text.lines();
        if it.next()? != HEADER {
            return None;
        }
        let mut s = Saved::default();
        let mut have_at = false;
        for l in it {
            if let Some(v) = l.strip_prefix("at=") {
                s.at = v.parse().ok()?;
                have_at = true;
            } else if let Some(v) = l.strip_prefix("forwarded=") {
                s.forwarded = v.parse().ok()?;
            } else if let Some(v) = l.strip_prefix("report=") {
                s.report = Some(v.to_string());
            } else if let Some(v) = l.strip_prefix("line=") {
                s.lines.push(v.to_string());
            } else {
                return None;
            }
        }
        if !have_at || now.saturating_sub(s.at) > STALE_SECS || s.forwarded > s.lines.len() {
            return None;
        }
        Some(s)
    }

    fn save(&self, s: &Saved) {
        let mut t = format!("{HEADER}\nat={}\nforwarded={}\n", s.at, s.forwarded);
        if let Some(r) = &s.report {
            t.push_str(&format!("report={}\n", scrub(r)));
        }
        for l in &s.lines {
            t.push_str(&format!("line={}\n", scrub(l)));
        }
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = self.path.with_extension(format!("tmp{}", std::process::id()));
        if std::fs::write(&tmp, t).and_then(|()| std::fs::rename(&tmp, &self.path)).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }

    /// Keep one audit line (and the report words when given); pass the sink of this program to audit it now.
    pub fn note(&self, now: u64, line: &str, report: Option<String>, sink: Option<&dyn Fn(&str)>) {
        let mut s = self.load(now).unwrap_or_default();
        s.at = now;
        if report.is_some() {
            s.report = report;
        }
        s.lines.push(scrub(line));
        if s.lines.len() > MAX_LINES {
            let drop = s.lines.len() - MAX_LINES;
            s.lines.drain(..drop);
            s.forwarded = s.forwarded.saturating_sub(drop);
        }
        if let Some(f) = sink {
            for l in &s.lines[s.forwarded..] {
                f(l);
            }
            s.forwarded = s.lines.len();
        }
        self.save(&s);
    }

    /// Keep the report words.
    pub fn set_report(&self, now: u64, report: Option<String>) {
        let mut s = self.load(now).unwrap_or_default();
        s.at = now;
        s.report = report;
        self.save(&s);
    }

    /// Audit the lines nobody audited yet.
    pub fn forward(&self, now: u64, sink: &dyn Fn(&str)) {
        let Some(mut s) = self.load(now) else { return };
        if s.forwarded >= s.lines.len() {
            return;
        }
        for l in &s.lines[s.forwarded..] {
            sink(l);
        }
        s.forwarded = s.lines.len();
        self.save(&s);
    }

    /// The saved report words.
    pub fn report(&self, now: u64) -> Option<String> {
        self.load(now)?.report
    }
}

/// The words for `dev info`: this program's own report, else what the program that ran the recovery left in the state file.
pub fn report_from(spool: &Spool, now: u64) -> Option<String> {
    lock().as_ref().and_then(|g| g.rec.report()).or_else(|| spool.report(now))
}

fn secs() -> u64 {
    START.get_or_init(std::time::Instant::now).elapsed().as_secs()
}

fn lock() -> std::sync::MutexGuard<'static, Option<Global>> {
    GLOBAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Called whenever the Bluetooth state is read: looks at the evidence and, when a try is due, runs it on its own thread (a module reload
/// takes seconds). Does nothing on a machine without the BCM serial device.
pub fn drive(r: &Roots, st: &BtState) {
    forward_pending();
    let failing = is_failing(r, st);
    let now = secs();
    let mut line = None;
    {
        let mut g = lock();
        let g = g.get_or_insert_with(|| Global { rec: Recovery::default(), running: false });
        if g.running {
            return;
        }
        match g.rec.plan(now, failing) {
            Plan::Run(step) => {
                g.running = true;
                let roots = r.clone();
                std::thread::spawn(move || {
                    let res = apply(step, &roots, &RealRunner);
                    audit(&audit_line(step, &res));
                    let rep = {
                        let mut g = lock();
                        g.as_mut().map(|g| {
                            g.rec.record(step, res, secs());
                            g.running = false;
                            g.rec.report()
                        })
                    };
                    if let Some(rep) = rep {
                        Spool::system().set_report(unix_now(), rep);
                    }
                });
            }
            Plan::Recovered => line = Some(format!("bluetooth.recover step=check result=recovered tries={}", g.rec.steps.len())),
            Plan::GaveUp => line = Some(format!("bluetooth.recover step=check result=gave_up tries={}", g.rec.steps.len())),
            Plan::Idle | Plan::Wait => {}
        }
    }
    // the lock is free here: auditing takes it again to read the report
    if let Some(l) = line {
        audit(&l);
        let rep = lock().as_ref().and_then(|g| g.rec.report());
        Spool::system().set_report(unix_now(), rep);
    }
}

/// What was tried so far on this boot, in words.
pub fn report() -> Option<String> {
    forward_pending();
    report_from(&Spool::system(), unix_now())
}

#[cfg(test)]
#[path = "btrecover_tests.rs"]
mod btrecover_tests;
