//! The real `JobRunner` of a fleet job (F-FLEET-31): the Job of [`crate::fleet_job::manifest`] is created in the developer namespace of THIS
//! computer (`dev-<computer>`, F-K8S-32), watched through its status, its log tail is read, and it is deleted.
//!
//! * It acts only through [`KubeRunner`] as the namespace's own service account (never as the core, never in another namespace), and only
//!   with the object the planner's manifest built, after the same check a person's `kubectl apply` gets ([`kubecheck::check`]).
//! * `start` creates the Job and never replaces one (`create_only`). The handle is the Job's name, and nothing that is not a name of this
//!   shape (`fleet-` and a DNS label) ever reaches the cluster.
//! * `poll` reads the Job's status. A job past its deadline is a failure in words; an exit code is not in a Job's status, so a failed job
//!   is `Exited(1)`. A cluster that does not answer for a moment is `Running` (the job's own deadline ends it), a cluster that is gone is a failure.
//! * `log` reads the tail once, keeps it for a repeat, and deletes the finished Job (its pod goes with it). A log that cannot be read is
//!   said in words, never an empty log.
//!
//! What is NOT here: building the [`KubeAccess`] over the device's services at start-up (the Hub is given a runner with `set_work_job_runner`),
//! and the images the cluster holds (the caps come from the closure the caller gives).
//!
//! HOW TO REMOVE: delete this file, its tests and the `mod` line in `lib.rs`.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use crate::devmode::kubecheck;
use crate::devmode::kubedev::{dns_label, KubeErr, KubeRunner};
use crate::fleet_job::{manifest, Caps, JobRunner, JobSpec, RunState};

/// How the runner reaches the cluster of this computer. The real one builds a `KubectlRunner` over the device's services for each call;
/// a test hands out an in-memory cluster.
pub trait KubeAccess: Send + Sync {
    fn with(&self, f: &mut dyn FnMut(&dyn KubeRunner));
}

fn call<T>(a: &dyn KubeAccess, f: impl FnOnce(&dyn KubeRunner) -> T) -> Option<T> {
    let mut f = Some(f);
    let mut out = None;
    a.with(&mut |k| {
        if let Some(f) = f.take() {
            out = Some(f(k));
        }
    });
    out
}

const NO_ACCESS: &str = "the developer cluster of this computer is not reachable from here";
/// Lines of a log read from the cluster (the planner keeps the last 16 KiB of them).
const LOG_LINES: u32 = 400;

fn handle_ok(h: &str) -> bool {
    h.starts_with("fleet-") && dns_label(h)
}

pub struct KubeJobRunner {
    access: Arc<dyn KubeAccess>,
    ns: String,
    caps: Arc<dyn Fn() -> Caps + Send + Sync>,
    logs: Mutex<BTreeMap<String, String>>,
}

impl KubeJobRunner {
    /// `ns` is the computer's own developer namespace (`namespace_for`), `caps` what it can take now.
    pub fn new(access: Arc<dyn KubeAccess>, ns: &str, caps: Arc<dyn Fn() -> Caps + Send + Sync>) -> KubeJobRunner {
        KubeJobRunner { access, ns: ns.to_string(), caps, logs: Mutex::new(BTreeMap::new()) }
    }

    fn delete(&self, h: &str) {
        let ns = self.ns.clone();
        let _ = call(self.access.as_ref(), |k| k.delete(&ns, "Job", h));
    }
}

impl JobRunner for KubeJobRunner {
    fn caps(&self) -> Caps {
        (self.caps)()
    }

    fn start(&self, spec: &JobSpec, from: &str) -> Result<String, String> {
        spec.check()?;
        let m = manifest(spec, &self.ns, from);
        let name = m["metadata"]["name"].as_str().unwrap_or("").to_string();
        if !handle_ok(&name) {
            return Err("the job's name is not one this computer can use".into());
        }
        let checked = kubecheck::check(&self.ns, &m.to_string())?;
        let ns = self.ns.clone();
        match call(self.access.as_ref(), |k| k.apply(&ns, &checked.objects, true)) {
            Some(Ok(_)) => Ok(name),
            Some(Err(e)) => Err(e.text()),
            None => Err(NO_ACCESS.into()),
        }
    }

    fn poll(&self, handle: &str) -> RunState {
        if !handle_ok(handle) {
            return RunState::Failed("not a job of this computer".into());
        }
        let ns = self.ns.clone();
        let job = match call(self.access.as_ref(), |k| k.get(&ns, "Job", Some(handle))) {
            Some(Ok(v)) => v,
            Some(Err(e @ (KubeErr::NotFound(_) | KubeErr::NoCluster | KubeErr::Forbidden(_)))) => return RunState::Failed(e.text()),
            // a cluster that is slow or restarting: look again at the next pass; the job's own deadline ends it
            Some(Err(_)) => return RunState::Running,
            None => return RunState::Failed(NO_ACCESS.into()),
        };
        let st = &job["status"];
        let n = |k: &str| st[k].as_u64().unwrap_or(0);
        let past_deadline = st["conditions"].as_array().into_iter().flatten().any(|c| c["type"] == "Failed" && c["status"] == "True" && c["reason"] == "DeadlineExceeded");
        if past_deadline {
            return RunState::Failed(format!("the job ran past its time limit of {} s and was stopped", job["spec"]["activeDeadlineSeconds"].as_u64().unwrap_or(0)));
        }
        if n("succeeded") > 0 {
            RunState::Exited(0)
        } else if n("failed") > 0 {
            RunState::Exited(1)
        } else {
            RunState::Running
        }
    }

    fn log(&self, handle: &str) -> String {
        if !handle_ok(handle) {
            return "could not read the log: not a job of this computer".into();
        }
        if let Some(t) = self.logs.lock().unwrap_or_else(PoisonError::into_inner).get(handle) {
            return t.clone();
        }
        let (ns, target) = (self.ns.clone(), format!("job/{handle}"));
        match call(self.access.as_ref(), |k| k.logs(&ns, &target, None, LOG_LINES)) {
            Some(Ok(text)) => {
                self.logs.lock().unwrap_or_else(PoisonError::into_inner).insert(handle.to_string(), text.clone());
                // the end is read: the finished job and its pod are not kept
                self.delete(handle);
                text
            }
            Some(Err(e)) => format!("could not read the log: {}", e.text()),
            None => format!("could not read the log: {NO_ACCESS}"),
        }
    }

    fn stop(&self, handle: &str) {
        if handle_ok(handle) {
            self.delete(handle);
            self.logs.lock().unwrap_or_else(PoisonError::into_inner).remove(handle);
        }
    }
}

#[cfg(test)]
#[path = "fleet_job_kube_tests.rs"]
mod tests;
