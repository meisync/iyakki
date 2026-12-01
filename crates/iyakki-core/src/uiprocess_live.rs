//! A live push of the UI program (docs/development/LIVE-RESTART.md, "Hot push"): the core restarts only `iyakki-ui`, from the new file, and after a
//! live restart of the core stops the UI program the old core left behind. Next to `uiprocess` (the supervisor of that program).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

static SUPERVISED: AtomicBool = AtomicBool::new(false);
static CURRENT: Mutex<Option<PathBuf>> = Mutex::new(None);
static PENDING: Mutex<Option<PathBuf>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The watch thread says: the program runs under the supervisor from this file.
pub fn mark_running(exe: &Path) {
    SUPERVISED.store(true, Ordering::SeqCst);
    *lock(&CURRENT) = Some(exe.to_path_buf());
}

/// The program was given up on (the shell runs as a thread): a live push of it has nothing to restart.
pub fn mark_stopped() {
    SUPERVISED.store(false, Ordering::SeqCst);
}

pub fn supervised() -> bool {
    SUPERVISED.load(Ordering::SeqCst)
}

/// The file the program runs from now.
pub fn current_exe() -> Option<PathBuf> {
    lock(&CURRENT).clone()
}

/// Ask the watch thread to stop the program and start it again from `exe`. Refused when the UI is not a supervised program.
pub fn request_restart(exe: &Path) -> Result<(), String> {
    if !supervised() {
        return Err("the UI is not running as its own program on this start".into());
    }
    *lock(&PENDING) = Some(exe.to_path_buf());
    Ok(())
}

/// The watch thread takes a restart request, once.
pub fn take_restart() -> Option<PathBuf> {
    lock(&PENDING).take()
}

/// The file in the live folder that names the UI program a hot push started, so the next core process starts that one (F-SDK-1372).
pub const KEPT_FILE: &str = "ui-program";

/// Remember which program the UI runs from: a pushed one (not the image's own file `image`) is written to `dir` (memory, gone with a restart of the
/// device); the image's own file removes the record. A failure to write is not an error: the next core process then starts the image's file.
pub fn keep_for_restart(dir: &Path, running: &Path, image: &Path) {
    let f = dir.join(KEPT_FILE);
    if running == image {
        let _ = std::fs::remove_file(&f);
        return;
    }
    let tmp = dir.join(format!("{KEPT_FILE}.tmp"));
    if std::fs::write(&tmp, running.to_string_lossy().as_bytes()).and_then(|()| std::fs::rename(&tmp, &f)).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// The pushed UI program a core process before a live restart started, if it is still a file under `dir` (nothing outside the live folder is
/// trusted, whatever the record says).
pub fn kept_program(dir: &Path, image: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(dir.join(KEPT_FILE)).ok()?;
    let p = PathBuf::from(text.trim());
    (p != image && p.starts_with(dir) && p.is_file()).then_some(p)
}

/// The pids of the children of `parent` that are the UI program (by name).
pub fn child_pids(proc_root: &Path, parent: u32) -> Vec<u32> {
    crate::liverestart::children_of(proc_root, parent).into_iter().filter(|c| c.comm == "iyakki-ui").map(|c| c.pid).collect()
}

fn is_zombie(proc_root: &Path, pid: u32) -> bool {
    std::fs::read_to_string(proc_root.join(pid.to_string()).join("stat")).ok().and_then(|t| t.rsplit(')').next().map(|r| r.trim_start().starts_with('Z'))).unwrap_or(true)
}

/// After a live restart of the core the UI program of the old core is still running, adopted by process 1, and its socket is gone: stop it (SIGTERM,
/// then SIGKILL after `grace`) so the supervisor starts a fresh one. Returns how many were stopped.
pub fn stop_children(proc_root: &Path, parent: u32, name: &str, grace: Duration) -> usize {
    let kids: Vec<u32> = crate::liverestart::children_of(proc_root, parent).into_iter().filter(|c| c.comm == name).map(|c| c.pid).collect();
    stop_pids(proc_root, &kids, grace);
    kids.len()
}

/// Stop children of this process by pid: SIGTERM, then SIGKILL after `grace`, and reap them. The caller has checked that each pid is its own child.
pub fn stop_pids(proc_root: &Path, kids: &[u32], grace: Duration) {
    for p in kids {
        // SAFETY: kill(2) with the pid of a child of this process and a plain signal number.
        unsafe { libc::kill(*p as libc::pid_t, libc::SIGTERM) };
    }
    let end = Instant::now() + grace;
    let reap = |p: u32| {
        let mut st = 0;
        // SAFETY: waitpid(2) on a child of this process; the status is a local integer
        unsafe { libc::waitpid(p as libc::pid_t, &mut st, libc::WNOHANG) }
    };
    while Instant::now() < end {
        for p in kids {
            reap(*p);
        }
        if kids.iter().all(|p| !proc_root.join(p.to_string()).exists() || is_zombie(proc_root, *p)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    for p in kids {
        if proc_root.join(p.to_string()).exists() && !is_zombie(proc_root, *p) {
            // SAFETY: as above
            unsafe { libc::kill(*p as libc::pid_t, libc::SIGKILL) };
        }
        std::thread::sleep(Duration::from_millis(5));
        reap(*p);
    }
}

#[cfg(test)]
#[path = "uiprocess_live_tests.rs"]
mod tests;
