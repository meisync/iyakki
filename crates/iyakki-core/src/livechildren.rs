//! The children of the old core after a live restart that the new core would start a second time (F-SDK-761, KI-1083). The new program is the same
//! process 1, so the helpers the old core started (fan service, VPN helper) are still its children and still run; the new supervisors know nothing
//! of them and would start another copy. A child whose name and arguments are exactly those of a helper the new core is about to start is stopped
//! first (the supervisor then starts the one it owns); every other child (k3s, which the dev cluster adopts by itself, audio and tile helpers, a
//! person's own processes) is left running and only named in the result.

use std::path::Path;
use std::time::Duration;

use crate::helpers::Spec;
use crate::liverestart::{children_of, ChildRec};

/// What was done with the children of the old core.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Copies of a helper the new core starts itself: stopped.
    pub stopped: Vec<ChildRec>,
    /// Everything else: still running, not touched.
    pub left: Vec<ChildRec>,
}

/// The arguments after the program name of a process (`/proc/PID/cmdline`, NUL separated). `None` when it cannot be read.
pub fn args_of(proc_root: &Path, pid: u32) -> Option<Vec<String>> {
    let raw = std::fs::read(proc_root.join(pid.to_string()).join("cmdline")).ok()?;
    let mut parts = raw.split(|b| *b == 0).map(|p| String::from_utf8_lossy(p).into_owned()).collect::<Vec<_>>();
    if parts.last().is_some_and(String::is_empty) {
        parts.pop();
    }
    (!parts.is_empty()).then(|| parts.split_off(1))
}

/// Does this child run the helper `spec`? Same file name (the kernel names a process after the file it was started from, a pushed core keeps
/// its file name) and exactly the same arguments.
pub fn is_copy_of(child: &ChildRec, args: &[String], spec: &Spec) -> bool {
    spec.program.file_name().and_then(|n| n.to_str()) == Some(child.comm.as_str()) && !spec.args.is_empty() && spec.args == args
}

/// Decide, without touching anything: the children to stop and the ones to leave.
pub fn plan(proc_root: &Path, parent: u32, wanted: &[Spec]) -> Outcome {
    let mut out = Outcome::default();
    for c in children_of(proc_root, parent) {
        let args = args_of(proc_root, c.pid).unwrap_or_default();
        if wanted.iter().any(|w| is_copy_of(&c, &args, w)) {
            out.stopped.push(c);
        } else {
            out.left.push(c);
        }
    }
    out
}

/// Stop the copies (SIGTERM, then SIGKILL after `grace`) so that the supervisors start the helpers they own. Returns the plan that was carried out.
pub fn reconcile(proc_root: &Path, parent: u32, wanted: &[Spec], grace: Duration) -> Outcome {
    let out = plan(proc_root, parent, wanted);
    let pids: Vec<u32> = out.stopped.iter().map(|c| c.pid).collect();
    if !pids.is_empty() {
        crate::uiprocess_live::stop_pids(proc_root, &pids, grace);
    }
    out
}

#[cfg(test)]
#[path = "livechildren_tests.rs"]
mod tests;
