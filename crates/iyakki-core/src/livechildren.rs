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

/// The subcommands of the core's own program that are helpers it supervises (`iyakki fan-service`, `iyakki vpn-helper`): a child of the old core that runs one of
/// them under the core's own file name is a helper, and one the new core does not want as it is must not be left running next to its own.
pub const HELPER_SUBCOMMANDS: &[&str] = &["fan-service", "vpn-helper"];

/// F-SDK-4902: what the new core finds among the children of the old one. Nothing is touched by [`plan_adopt`].
#[derive(Debug, Default, PartialEq, Eq)]
pub struct AdoptPlan {
    /// Children that run exactly a helper the new core wants (spec name, child): the supervisor ADOPTS them, nothing is stopped or started. One child per spec.
    pub adopt: Vec<(String, ChildRec)>,
    /// Helpers of the core's own program that the new core does not want as they are (arguments changed, setting now off, a second copy): stopped.
    pub stale: Vec<ChildRec>,
    /// Everything else (k3s, audio and tile helpers, a person's own processes): left running.
    pub left: Vec<ChildRec>,
}

/// Decide, without touching anything. `exe_name` is the file name the core runs under and `subcommands` the first arguments that make a child a helper of it
/// ([`HELPER_SUBCOMMANDS`] in the program). Stricter than adopting anything that looks alike: the file name AND every argument must be equal to adopt; only
/// children of this process are listed (`children_of` reads the parent in `/proc`), and the start tick is kept so a reused pid is caught later.
pub fn plan_adopt(proc_root: &Path, parent: u32, wanted: &[Spec], exe_name: &str, subcommands: &[&str]) -> AdoptPlan {
    let mut out = AdoptPlan::default();
    for c in children_of(proc_root, parent) {
        let args = args_of(proc_root, c.pid).unwrap_or_default();
        let taken = |out: &AdoptPlan, name: &str| out.adopt.iter().any(|(n, _)| n == name);
        if let Some(w) = wanted.iter().find(|w| is_copy_of(&c, &args, w) && !taken(&out, &w.name)) {
            out.adopt.push((w.name.clone(), c));
        } else if c.comm == exe_name && args.first().is_some_and(|a| subcommands.contains(&a.as_str())) {
            out.stale.push(c);
        } else {
            out.left.push(c);
        }
    }
    out
}

/// [`plan_adopt`], then stop the stale helpers (SIGTERM, SIGKILL after `grace`). The adopted ones are handed to the supervisors by the caller.
pub fn reconcile_adopt(proc_root: &Path, parent: u32, wanted: &[Spec], exe_name: &str, subcommands: &[&str], grace: Duration) -> AdoptPlan {
    let out = plan_adopt(proc_root, parent, wanted, exe_name, subcommands);
    let pids: Vec<u32> = out.stale.iter().map(|c| c.pid).collect();
    if !pids.is_empty() {
        crate::uiprocess_live::stop_pids(proc_root, &pids, grace);
    }
    out
}

#[cfg(test)]
#[path = "livechildren_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "livechildren_adopt_tests.rs"]
mod adopt_tests;
