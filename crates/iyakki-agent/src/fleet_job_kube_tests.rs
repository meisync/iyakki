//! The real fleet-job runner over the developer cluster seam (F-FLEET-31), played over an in-memory cluster. No test here touches a real cluster.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use super::*;
use crate::devmode::kubedev::{KubeErr, KubeRunner};
use crate::fleet_job::{Caps, JobRunner, JobSpec, RunState};

fn spec(n: u8) -> JobSpec {
    JobSpec { id: format!("{n:02x}").repeat(16), title: "unit tests".into(), kind: "test".into(), image: "rust:1.99".into(), command: vec!["cargo".into(), "test".into()], cpu_m: 2000, mem_mb: 4096, gpu: false, timeout_s: 600, source: "ab12cd34".into() }
}

#[derive(Default)]
struct Cl {
    jobs: BTreeMap<(String, String), Value>,
    logs: BTreeMap<String, String>,
    calls: Vec<String>,
    fail_apply: Option<KubeErr>,
}

#[derive(Clone, Default)]
struct FakeCluster(Arc<Mutex<Cl>>);

impl FakeCluster {
    fn set_status(&self, name: &str, status: Value) {
        let mut c = self.0.lock().unwrap();
        for ((_, n), o) in c.jobs.iter_mut() {
            if n == name {
                o["status"] = status.clone();
            }
        }
    }
    fn calls(&self) -> Vec<String> {
        self.0.lock().unwrap().calls.clone()
    }
    fn has(&self, ns: &str, name: &str) -> bool {
        self.0.lock().unwrap().jobs.contains_key(&(ns.into(), name.into()))
    }
}

impl KubeRunner for FakeCluster {
    fn installed(&self) -> bool {
        true
    }
    fn namespace(&self, _ns: &str) -> Result<Option<Value>, KubeErr> {
        Ok(Some(json!({})))
    }
    fn apply_core(&self, _objects: &[Value]) -> Result<(), KubeErr> {
        panic!("the runner never acts as the core")
    }
    fn delete_namespace(&self, _ns: &str) -> Result<(), KubeErr> {
        panic!("the runner never deletes a namespace")
    }
    fn apply(&self, ns: &str, objects: &[Value], create_only: bool) -> Result<Vec<String>, KubeErr> {
        let mut c = self.0.lock().unwrap();
        c.calls.push(format!("apply {ns} create_only={create_only}"));
        if let Some(e) = c.fail_apply.clone() {
            return Err(e);
        }
        let mut names = vec![];
        for o in objects {
            let name = o["metadata"]["name"].as_str().unwrap_or("").to_string();
            names.push(format!("job.batch/{name}"));
            c.jobs.insert((ns.to_string(), name), o.clone());
        }
        Ok(names)
    }
    fn delete(&self, ns: &str, kind: &str, name: &str) -> Result<String, KubeErr> {
        let mut c = self.0.lock().unwrap();
        c.calls.push(format!("delete {ns} {kind} {name}"));
        c.jobs.remove(&(ns.to_string(), name.to_string())).map(|_| format!("job.batch/{name}")).ok_or(KubeErr::NotFound(name.into()))
    }
    fn get(&self, ns: &str, kind: &str, name: Option<&str>) -> Result<Value, KubeErr> {
        let mut c = self.0.lock().unwrap();
        c.calls.push(format!("get {ns} {kind}"));
        c.jobs.get(&(ns.to_string(), name.unwrap_or("").to_string())).cloned().ok_or(KubeErr::NotFound(name.unwrap_or("").into()))
    }
    fn logs(&self, ns: &str, target: &str, _container: Option<&str>, tail: u32) -> Result<String, KubeErr> {
        let mut c = self.0.lock().unwrap();
        c.calls.push(format!("logs {ns} {target} tail={tail}"));
        c.logs.get(target).cloned().ok_or(KubeErr::NotFound(target.into()))
    }
    fn wait(&self, _ns: &str, _kind: &str, _name: &str, _condition: &str, _t: u32) -> Result<String, KubeErr> {
        Ok(String::new())
    }
    fn pvc_dir(&self, _ns: &str, _pvc: &str) -> Result<std::path::PathBuf, KubeErr> {
        Err(KubeErr::Other("none".into()))
    }
    fn pvc_dir_ro(&self, _ns: &str, _pvc: &str) -> Result<std::path::PathBuf, KubeErr> {
        Err(KubeErr::Other("none".into()))
    }
}

struct Access(FakeCluster);

impl KubeAccess for Access {
    fn with(&self, f: &mut dyn FnMut(&dyn KubeRunner)) {
        f(&self.0)
    }
}

fn caps() -> Caps {
    Caps { cpu_free_m: 8000, mem_free_mb: 16_000, gpu: false, images: vec!["rust:1.99".into()] }
}

fn runner(cl: &FakeCluster) -> KubeJobRunner {
    KubeJobRunner::new(Arc::new(Access(cl.clone())), "dev-lenovo", Arc::new(caps))
}

#[test]
fn the_runner_creates_the_planners_job_in_the_computers_own_namespace_and_nowhere_else() {
    let cl = FakeCluster::default();
    let r = runner(&cl);
    let h = r.start(&spec(1), "ab12-cd34").expect("start");
    assert_eq!(h, "fleet-010101010101");
    assert!(cl.has("dev-lenovo", &h), "the Job is in the developer namespace");
    let calls = cl.calls();
    assert!(calls.iter().all(|c| !c.contains(" kube-system") && !c.contains(" default ")), "{calls:?}");
    assert!(calls[0].starts_with("apply dev-lenovo create_only=true"), "a job that exists is never replaced: {calls:?}");
    assert_eq!(r.caps(), caps());
}

#[test]
fn a_job_that_the_cluster_refuses_ends_start_in_the_clusters_words_and_a_quota_is_said_as_such() {
    let cl = FakeCluster::default();
    cl.0.lock().unwrap().fail_apply = Some(KubeErr::Quota("pods".into()));
    let e = runner(&cl).start(&spec(2), "x").unwrap_err();
    assert!(e.contains("quota"), "{e}");
    assert!(!cl.has("dev-lenovo", "fleet-020202020202"));
    let cl2 = FakeCluster::default();
    cl2.0.lock().unwrap().fail_apply = Some(KubeErr::NoCluster);
    assert!(runner(&cl2).start(&spec(2), "x").unwrap_err().contains("no dev cluster"));
}

#[test]
fn poll_reads_the_job_status_running_then_succeeded_or_failed_and_a_vanished_job_is_failed_in_words() {
    let cl = FakeCluster::default();
    let r = runner(&cl);
    let h = r.start(&spec(3), "x").unwrap();
    assert_eq!(r.poll(&h), RunState::Running, "no status yet");
    cl.set_status(&h, json!({"active": 1}));
    assert_eq!(r.poll(&h), RunState::Running);
    cl.set_status(&h, json!({"succeeded": 1}));
    assert_eq!(r.poll(&h), RunState::Exited(0));
    cl.set_status(&h, json!({"failed": 1, "conditions": [{"type": "Failed", "status": "True", "reason": "BackoffLimitExceeded"}]}));
    assert_eq!(r.poll(&h), RunState::Exited(1));
    cl.set_status(&h, json!({"failed": 1, "conditions": [{"type": "Failed", "status": "True", "reason": "DeadlineExceeded"}]}));
    assert!(matches!(r.poll(&h), RunState::Failed(w) if w.contains("time")), "a job past its deadline is a failure in words, not an exit code");
    assert!(matches!(r.poll("fleet-ffffffffffff"), RunState::Failed(w) if w.contains("not found")));
}

#[test]
fn the_log_is_read_as_a_tail_then_the_job_is_deleted_and_a_second_read_gives_the_same_text() {
    let cl = FakeCluster::default();
    let r = runner(&cl);
    let h = r.start(&spec(4), "x").unwrap();
    cl.0.lock().unwrap().logs.insert(format!("job/{h}"), "line 1\nline 2\n".into());
    cl.set_status(&h, json!({"succeeded": 1}));
    assert_eq!(r.log(&h), "line 1\nline 2\n");
    assert!(!cl.has("dev-lenovo", &h), "the finished job is cleaned up after its log is read");
    assert_eq!(r.log(&h), "line 1\nline 2\n", "a repeat (the answer was lost) gets the same bytes, not an empty log");
    assert!(cl.calls().iter().any(|c| c.contains("tail=")));
}

#[test]
fn stop_deletes_the_job_and_a_log_that_cannot_be_read_says_so_instead_of_being_empty() {
    let cl = FakeCluster::default();
    let r = runner(&cl);
    let h = r.start(&spec(5), "x").unwrap();
    assert!(r.log(&h).contains("could not read the log"), "no pod yet: words, never a silent empty log");
    r.stop(&h);
    assert!(!cl.has("dev-lenovo", &h));
    r.stop(&h);
    r.stop("not a handle ; rm -rf");
    assert!(cl.calls().iter().all(|c| !c.contains("rm -rf")), "a handle that is not a job name never reaches the cluster");
}
