//! A seamless restart of the UI program (F-SPLIT-60, F-SPLIT-61, KI-50700; the shared part is `iyakki_core_local::dispdev::handover`).
//!
//! What the supervisor of `iyakki-ui` adds to its restart rules so that a restart (a live push, a crash) never runs the boot display sequence again:
//!
//! - [`start_kind`]: a start while the display is already up is a QUIET one (`--quiet-start`): no boot screen, no pan, no console call, no mode set;
//! - [`Keeper`]: a duplicate of the program's card handle is kept here, so the last picture stays on the screen while no program runs, and the next
//!   program gets the same open file (`--drm-fd`): one file, one master, never two programs that both hold the screen;
//! - [`Swap`]: after a live push the new program must put its first frame on the screen within [`HEALTH_LIMIT`] (the 20 s of the core's own live
//!   restart); when it does not, the program it replaced is started again (also quietly);
//! - [`bounded`]: every display step of the supervisor (taking the duplicate, closing a kept handle, which can make the kernel change the screen) runs on
//!   a worker with a time limit and writes a line BEFORE it begins, so a step that never returns cannot stop the supervisor and leaves evidence.

use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::time::Duration;

use iyakki_core_local::dispdev::handover::Report;

/// A pushed program that has not put a frame on the screen after this long is replaced by the one before it (the core's live restart uses the same 20 s).
pub const HEALTH_LIMIT: Duration = Duration::from_secs(20);
/// The longest a display step of the supervisor is waited for.
pub const STEP_LIMIT: Duration = Duration::from_secs(5);
/// The file that switches the quiet restart off on one image (the old way: every start runs the boot display sequence), for comparing on a device.
pub const OFF_FLAG: &str = "/etc/iyakki/ui-swap.off";

/// Whether the quiet restart is used: on, unless the kernel parameter `iyakki.uiswap=off` or the file [`OFF_FLAG`] asks for the old way.
pub fn enabled(cmdline: &str, off_file: bool) -> bool {
    match crate::boot::cmdline_param(cmdline, "iyakki.uiswap") {
        Some("off") => false,
        Some("on") => true,
        _ => !off_file,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The first start of a boot: the program shows the boot screen and sets the display up.
    Boot,
    /// The display is already up: nothing of the boot sequence is run.
    Quiet,
}

/// Which start this is. `display_up` is the marker a UI program leaves at its first frame (memory: a real boot starts without it).
pub fn start_kind(enabled: bool, display_up: bool) -> Kind {
    if enabled && display_up {
        Kind::Quiet
    } else {
        Kind::Boot
    }
}

/// The arguments the start adds to the program's command: nothing at boot; `--quiet-start` and, with a kept card handle, where the program finds it.
pub fn launch_args(kind: Kind, kept: Option<(i32, &str)>) -> Vec<String> {
    match (kind, kept) {
        (Kind::Boot, _) => Vec::new(),
        (Kind::Quiet, None) => vec!["--quiet-start".into()],
        (Kind::Quiet, Some((fd, card))) => vec!["--quiet-start".into(), "--drm-fd".into(), fd.to_string(), "--drm-card".into(), card.to_string()],
    }
}

// ------------------------------------------------------------------------------------------------ a step that cannot stop the supervisor

/// Run one display step on a worker and wait for it for `limit` at most. A line is written through `say` BEFORE the step begins (a machine that stops in
/// the step leaves it), and one when it did not come back in time: the caller then goes on without the result (`None`); the worker is left behind and its
/// late result is dropped.
pub fn bounded<T: Send + 'static>(step: &str, limit: Duration, say: &dyn Fn(&str), f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    say(&format!("display step: {step} begins"));
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new().name("iyakki-ui-dispstep".into()).spawn(move || {
        let _ = tx.send(f());
    });
    if spawned.is_err() {
        say(&format!("display step: {step} could not be started (no thread); skipped"));
        return None;
    }
    match rx.recv_timeout(limit) {
        Ok(v) => Some(v),
        Err(_) => {
            say(&format!("display step: {step} did not return in {} ms; the supervisor goes on without it", limit.as_millis()));
            None
        }
    }
}

// ------------------------------------------------------------------------------------------------ the health of a pushed program

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// The pushed program put its first frame on the screen: the one it replaced is retired.
    Healthy { after: Duration },
    /// It did not in time: stop it and start this program (the one it replaced) again.
    RollBack(PathBuf),
}

/// Watches one live push of the UI program from the start of the new file to its first frame.
#[derive(Debug, Default)]
pub struct Swap {
    pending: Option<(PathBuf, Duration)>,
}

impl Swap {
    /// A push replaced `old` at `now` (any steady clock).
    pub fn pushed(&mut self, old: PathBuf, now: Duration) {
        self.pending = Some((old, now));
    }

    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }

    /// Look once. `report` is the program's display report, `pid` the pid of the program the supervisor runs now (`None` between two starts). A report of
    /// another pid (the program before, a start that crashed) is not this program's first frame.
    pub fn tick(&mut self, now: Duration, report: Option<&Report>, pid: Option<u32>) -> Option<Verdict> {
        let (_, since) = self.pending.as_ref()?;
        let waited = now.saturating_sub(*since);
        if pid.is_some() && report.is_some_and(|r| Some(r.pid) == pid && r.first_frame) {
            self.pending = None;
            return Some(Verdict::Healthy { after: waited });
        }
        if waited >= HEALTH_LIMIT {
            return self.pending.take().map(|(old, _)| Verdict::RollBack(old));
        }
        None
    }
}

// ------------------------------------------------------------------------------------------------ the kept card handle

/// Takes a duplicate of descriptor `fd` of process `pid` (the same open file, not a second open).
pub trait Grab: Send + Sync + 'static {
    fn grab(&self, pid: u32, fd: i32) -> Result<OwnedFd, String>;
}

/// Any function with the shape of the grab is one (the tests hand out duplicates of an ordinary file this way).
impl<F: Fn(u32, i32) -> Result<OwnedFd, String> + Send + Sync + 'static> Grab for F {
    fn grab(&self, pid: u32, fd: i32) -> Result<OwnedFd, String> {
        self(pid, fd)
    }
}

/// The real thing: `pidfd_open` + `pidfd_getfd` (Linux 5.6). The core may do this to its own child.
pub struct PidfdGrab;

impl Grab for PidfdGrab {
    #[cfg(not(target_os = "linux"))]
    fn grab(&self, pid: u32, _fd: i32) -> Result<OwnedFd, String> {
        Err(format!("pidfd_getfd of {pid}: only on Linux"))
    }

    #[cfg(target_os = "linux")]
    fn grab(&self, pid: u32, fd: i32) -> Result<OwnedFd, String> {
        // SAFETY: two system calls with plain integer arguments; each returned descriptor is owned by exactly one `OwnedFd`.
        unsafe {
            let pidfd = libc::syscall(libc::SYS_pidfd_open, pid as libc::pid_t, 0);
            if pidfd < 0 {
                return Err(format!("pidfd_open of {pid}: {}", std::io::Error::last_os_error()));
            }
            let pidfd = OwnedFd::from_raw_fd(pidfd as i32);
            let got = libc::syscall(libc::SYS_pidfd_getfd, pidfd.as_raw_fd(), fd, 0);
            if got < 0 {
                return Err(format!("pidfd_getfd of {pid}/{fd}: {}", std::io::Error::last_os_error()));
            }
            // descriptors made by pidfd_getfd are close-on-exec: no other helper of the core inherits the card
            Ok(OwnedFd::from_raw_fd(got as i32))
        }
    }
}

struct Kept {
    pid: u32,
    generation: u32,
    card: String,
    fd: OwnedFd,
}

/// Keeps a duplicate of the running UI program's card handle. While it is held the card's open file lives on when the program ends: the mastership, the
/// framebuffers and so the last picture stay, and the kernel does not put its own framebuffer back (which is a display change).
pub struct Keeper<G: Grab> {
    grab: std::sync::Arc<G>,
    kept: Option<Kept>,
    limit: Duration,
}

impl<G: Grab> Keeper<G> {
    pub fn new(grab: G) -> Keeper<G> {
        Keeper { grab: std::sync::Arc::new(grab), kept: None, limit: STEP_LIMIT }
    }

    pub fn with_limit(mut self, limit: Duration) -> Keeper<G> {
        self.limit = limit;
        self
    }

    /// The card whose handle is kept, and from which program and open.
    pub fn kept(&self) -> Option<(u32, u32, &str)> {
        self.kept.as_ref().map(|k| (k.pid, k.generation, k.card.as_str()))
    }

    /// Follow the program's report: a card handle that is new (another program, or the same program opened a card again) is duplicated and the one kept
    /// before is let go of. A report without a card (the framebuffer device) keeps nothing. No report changes nothing: the handle of a program that
    /// just ended is exactly what the next start needs. Returns true when a new handle was taken.
    pub fn follow(&mut self, report: Option<&Report>, say: &dyn Fn(&str)) -> bool {
        let Some(r) = report else { return false };
        let Some(fd) = r.drm_fd else {
            if self.kept.as_ref().is_some_and(|k| k.pid != r.pid || k.generation != r.generation) {
                self.release("the program does not drive a card any more", say);
            }
            return false;
        };
        if self.kept.as_ref().is_some_and(|k| k.pid == r.pid && k.generation == r.generation) {
            return false;
        }
        let (grab, pid) = (self.grab.clone(), r.pid);
        match bounded(&format!("keeping a duplicate of the card handle of the UI program (pid {pid}, {})", r.card), self.limit, say, move || grab.grab(pid, fd)) {
            Some(Ok(new)) => {
                // the one kept before: of the program before (the new program took the same open file over, so this is not its last close) or of an
                // earlier open
                self.release("a newer handle is kept", say);
                self.kept = Some(Kept { pid: r.pid, generation: r.generation, card: r.card.clone(), fd: new });
                true
            }
            Some(Err(e)) => {
                say(&format!("display step: the card handle could not be kept ({e}); a restart of the program opens the card itself"));
                false
            }
            None => false,
        }
    }

    /// Let go of the kept handle (on a worker with the time limit: the last close of a card makes the kernel put its own framebuffer back).
    pub fn release(&mut self, why: &str, say: &dyn Fn(&str)) {
        if let Some(k) = self.kept.take() {
            let _ = bounded(&format!("closing the kept card handle of {} ({why})", k.card), self.limit, say, move || drop(k.fd));
        }
    }

    /// A duplicate for the next program to inherit, and its card. When the duplicate cannot be made the kept handle is let go of, so that the program can
    /// open the card and become its master itself.
    pub fn for_child(&mut self, say: &dyn Fn(&str)) -> Option<(OwnedFd, String)> {
        let k = self.kept.as_ref()?;
        match k.fd.try_clone() {
            Ok(fd) => Some((fd, k.card.clone())),
            Err(e) => {
                say(&format!("display step: the kept card handle could not be duplicated for the program ({e})"));
                self.release("it cannot be handed on", say);
                None
            }
        }
    }
}

/// What the supervisor shares between its watch thread and the start of the program.
pub struct Seamless<G: Grab = PidfdGrab> {
    pub enabled: bool,
    pub keeper: std::sync::Mutex<Keeper<G>>,
    pub up_file: PathBuf,
}

impl<G: Grab> Seamless<G> {
    pub fn new(enabled: bool, grab: G, up_file: &Path) -> Seamless<G> {
        Seamless { enabled, keeper: std::sync::Mutex::new(Keeper::new(grab)), up_file: up_file.to_path_buf() }
    }

    /// Decide one start of the program: the extra arguments and the descriptor the program inherits. Called by the supervisor right before every start
    /// (the first of a boot, a restart after a crash, a live push), so every one of them takes the same quiet path once the display is up.
    pub fn launch(&self, say: &dyn Fn(&str)) -> crate::helpers::Launch {
        let kind = start_kind(self.enabled, self.up_file.exists());
        if kind == Kind::Boot {
            say("boot start (the boot screen is shown, the display is set up)");
            return crate::helpers::Launch::default();
        }
        let kept = self.keeper.lock().unwrap_or_else(std::sync::PoisonError::into_inner).for_child(say);
        say(&format!("quiet start, the display is already up (no boot screen, no pan, no console call, no mode set; {})", if kept.is_some() { "the kept card handle is handed on" } else { "no kept card handle" }));
        match kept {
            Some((fd, card)) => crate::helpers::Launch { args: launch_args(kind, Some((fd.as_raw_fd(), &card))), inherit: Some(fd) },
            None => crate::helpers::Launch { args: launch_args(kind, None), inherit: None },
        }
    }
}

#[cfg(test)]
#[path = "uiswap_tests.rs"]
mod tests;
