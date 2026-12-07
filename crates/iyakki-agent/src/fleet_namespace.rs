//! This computer's own developer namespace for fleet jobs (F-FLEET-42).
//!
//! WHAT: the fleet's job runner (`fleet_job_kube.rs`) runs its Jobs in `dev-<computer>`. This module finds out whether that namespace is there ([`state`]) and
//! makes it ([`ensure`]) with the core's own identity and the same guard rails as the developer flow (`kubedev::bootstrap`: quota, limits, service account),
//! but only after the person's yes: without `confirmed` the answer is the question and nothing is made.
//! RULES: a namespace the core or the developer flow made is used as it is; one that is not marked as made by IYAKKI for this computer is never taken over or
//! changed; no cluster and a computer name that cannot make a namespace are said in words.
//! HOW TO REMOVE: delete this file and `fleet_namespace_tests.rs` and their `mod` lines.

use crate::devmode::kubedev::{self, KubeRunner};

/// The pairing key the fleet's own namespace is tied to (the developer flow ties its namespace to the paired key).
pub const FLEET_KEY: &str = "fleet";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NsState {
    NoCluster,
    /// The namespace is there and was made by IYAKKI for this computer.
    Ready(String),
    /// The namespace is not there.
    Missing(String),
    /// A namespace of that name is there that IYAKKI did not make for this computer.
    Foreign(String),
}

/// Where this computer's namespace stands.
pub fn state(run: &dyn KubeRunner, computer: &str) -> Result<NsState, String> {
    let ns = kubedev::namespace_for(computer)?;
    if !run.installed() {
        return Ok(NsState::NoCluster);
    }
    match run.namespace(&ns).map_err(|e| e.text())? {
        None => Ok(NsState::Missing(ns)),
        Some(o) => {
            let l = &o["metadata"]["labels"];
            if l["iyakki.dev/managed"] == "true" && l["iyakki.dev/computer"] == computer {
                Ok(NsState::Ready(ns))
            } else {
                Ok(NsState::Foreign(ns))
            }
        }
    }
}

/// The question before the namespace is made.
pub fn question(ns: &str) -> String {
    format!("Make the namespace {ns} in this computer's cluster for jobs from your fleet? It gets the same limits as a developer namespace (a quota on processors, memory, storage and pods) and a service account that can only work inside it.")
}

/// Make the namespace after a yes. `(done, words)`: `done` false means "this is the question, nothing was made".
pub fn ensure(run: &dyn KubeRunner, computer: &str, confirmed: bool) -> Result<(bool, String), String> {
    match state(run, computer)? {
        NsState::NoCluster => Err("no dev cluster is installed on this device (Settings, Linux / dev cluster): fleet jobs have nowhere to run".into()),
        NsState::Ready(ns) => Ok((true, format!("{ns} is already there; jobs from your fleet run in it."))),
        NsState::Foreign(ns) => Err(format!("a namespace {ns} exists that was not made by IYAKKI for this computer: it is left as it is, and fleet jobs will not run in it")),
        NsState::Missing(ns) => {
            if !confirmed {
                return Ok((false, question(&ns)));
            }
            run.apply_core(&kubedev::bootstrap(&ns, computer, FLEET_KEY)).map_err(|e| e.text())?;
            Ok((true, format!("Made {ns}. Jobs from your fleet run in it, inside its quota.")))
        }
    }
}

#[cfg(test)]
#[path = "fleet_namespace_tests.rs"]
pub(crate) mod tests;
