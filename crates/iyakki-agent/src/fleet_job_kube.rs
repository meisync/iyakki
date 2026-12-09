//! The real `JobRunner` of a fleet job (F-FLEET-31): the Job of [`crate::fleet_job::manifest`] is created in the developer namespace of THIS
//! computer (`dev-<computer>`, F-K8S-32), watched through its status, its log tail is read, and it is deleted.
//!
//! * It acts only through [`KubeRunner`] as the namespace's own service account (never as the core, never in another namespace), and only
//!   with the object the planner's manifest built, after the same check a person's `kubectl apply` gets ([`kubecheck::check`]).
//! * `start` creates the Job and never replaces one (`create_only`). The handle is the Job's name, and nothing that is not a name of this
//!   shape (`fleet-` and a DNS label) ever reaches the cluster.
//! * `poll` reads the Job's status. A job past its deadline is a failure in words; an exit code is not in a Job's status, so it is read from
//!   the job's pod (`job-name` label, the first non-zero code of a container) and is `Exited(1)` when no pod says one. A cluster that does not answer for a moment is `Running` (the job's own deadline ends it), a cluster that is gone is a failure.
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
use crate::fleet_job::{manifest_with_source, Caps, JobRunner, JobSpec, RunState, SourceFetch};
use crate::fleet_job_source::{BundleServer, SourceDelivery};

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
    /// How a job's source bundle reaches its pod (D-FLEET-5); without it a job that names a source digest is refused.
    delivery: Option<SourceDelivery>,
    /// The one-shot servers of the jobs that have a source, by handle.
    servers: Mutex<BTreeMap<String, BundleServer>>,
}

/// How long a pod has to fetch its bundle before the offer ends.
const OFFER_TTL: std::time::Duration = std::time::Duration::from_secs(600);

impl KubeJobRunner {
    /// `ns` is the computer's own developer namespace (`namespace_for`), `caps` what it can take now.
    pub fn new(access: Arc<dyn KubeAccess>, ns: &str, caps: Arc<dyn Fn() -> Caps + Send + Sync>) -> KubeJobRunner {
        KubeJobRunner { access, ns: ns.to_string(), caps, logs: Mutex::new(BTreeMap::new()), delivery: None, servers: Mutex::new(BTreeMap::new()) }
    }

    /// Give the runner a way to deliver the source of jobs that name a digest.
    pub fn with_source(mut self, d: SourceDelivery) -> KubeJobRunner {
        self.delivery = Some(d);
        self
    }

    /// The code the job's container ended with, read from its pod (a Job's status has none). A pod that is gone, says nothing, or says 0 for a
    /// job that failed gives `None`, so the caller keeps its one.
    fn exit_code_of(&self, handle: &str) -> Option<i32> {
        let ns = self.ns.clone();
        let list = call(self.access.as_ref(), |k| k.get(&ns, "Pod", None))?.ok()?;
        list["items"]
            .as_array()?
            .iter()
            .filter(|p| p["metadata"]["labels"]["job-name"] == handle)
            .flat_map(|p| p["status"]["containerStatuses"].as_array().cloned().unwrap_or_default())
            .filter_map(|c| c["state"]["terminated"]["exitCode"].as_i64().or_else(|| c["lastState"]["terminated"]["exitCode"].as_i64()))
            .find(|c| *c != 0)
            .and_then(|c| i32::try_from(c).ok())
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
        // the source first: fetched, checked against the item's digest and offered once; nothing reaches the cluster when any step fails
        let server = if spec.source_sha256.is_empty() {
            None
        } else {
            let d = self.delivery.as_ref().ok_or("this computer has no way to fetch the source of a job (no source delivery is set up)")?;
            let net = (d.net)()?;
            let bytes = d.source.fetch(&spec.id, &spec.source, &spec.source_sha256)?;
            Some((BundleServer::serve(&net.bind, bytes, &spec.source_sha256, OFFER_TTL)?, net))
        };
        let fetch = server.as_ref().map(|(s, net)| SourceFetch { image: net.fetch_image.clone(), url: s.url(&net.advertise) });
        let m = manifest_with_source(spec, &self.ns, from, fetch.as_ref());
        let name = m["metadata"]["name"].as_str().unwrap_or("").to_string();
        if !handle_ok(&name) {
            return Err("the job's name is not one this computer can use".into());
        }
        let checked = kubecheck::check(&self.ns, &m.to_string())?;
        let ns = self.ns.clone();
        match call(self.access.as_ref(), |k| k.apply(&ns, &checked.objects, true)) {
            Some(Ok(_)) => {
                if let Some((s, _)) = server {
                    self.servers.lock().unwrap_or_else(PoisonError::into_inner).insert(name.clone(), s);
                }
                Ok(name)
            }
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
            RunState::Exited(self.exit_code_of(handle).unwrap_or(1))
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
            if let Some(s) = self.servers.lock().unwrap_or_else(PoisonError::into_inner).remove(handle) {
                s.stop();
            }
            self.logs.lock().unwrap_or_else(PoisonError::into_inner).remove(handle);
        }
    }
}

#[cfg(test)]
#[path = "fleet_job_kube_tests.rs"]
mod tests;
