//! The real fleet-job runner over the developer cluster seam (F-FLEET-31), played over an in-memory cluster. No test here touches a real cluster.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use super::*;
use crate::devmode::kubedev::{KubeErr, KubeRunner};
use crate::fleet_job::{Caps, JobRunner, JobSpec, RunState};

fn spec(n: u8) -> JobSpec {
    JobSpec { id: format!("{n:02x}").repeat(16), title: "unit tests".into(), kind: "test".into(), image: "rust:1.99".into(), command: vec!["cargo".into(), "test".into()], cpu_m: 2000, mem_mb: 4096, gpu: false, timeout_s: 600, source: "ab12cd34".into(), source_sha256: String::new() }
}

#[derive(Default)]
struct Cl {
    jobs: BTreeMap<(String, String), Value>,
    logs: BTreeMap<String, String>,
    pods: Vec<Value>,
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
        if kind == "Pod" && name.is_none() {
            return Ok(json!({"kind": "List", "items": c.pods.clone()}));
        }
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
fn a_failed_job_says_the_exit_code_its_pod_ended_with_and_one_when_no_pod_says_it() {
    let cl = FakeCluster::default();
    let r = runner(&cl);
    let h = r.start(&spec(7), "x").unwrap();
    let failed = json!({"failed": 1, "conditions": [{"type": "Failed", "status": "True", "reason": "BackoffLimitExceeded"}]});
    cl.set_status(&h, failed);
    assert_eq!(r.poll(&h), RunState::Exited(1), "no pod to read: one, as before");
    {
        let mut c = cl.0.lock().unwrap();
        // a pod of another job first, then this job's pod with the code of its container
        c.pods.push(json!({"metadata": {"name": "other-x", "labels": {"job-name": "fleet-ffffffffffff"}}, "status": {"containerStatuses": [{"state": {"terminated": {"exitCode": 9}}}]}}));
        c.pods.push(json!({"metadata": {"name": format!("{h}-abc"), "labels": {"job-name": h.clone()}}, "status": {"containerStatuses": [{"state": {"terminated": {"exitCode": 137, "reason": "OOMKilled"}}}]}}));
    }
    assert_eq!(r.poll(&h), RunState::Exited(137), "the code of this job's pod, not another job's");
    cl.0.lock().unwrap().pods[1] = json!({"metadata": {"labels": {"job-name": h.clone()}}, "status": {"containerStatuses": [{"state": {"terminated": {"exitCode": 0}}}]}});
    assert_eq!(r.poll(&h), RunState::Exited(1), "a failed job is never reported as exit 0 by its pod");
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


// ---- the source bundle (F-FLEET-18, 31; D-FLEET-5)

struct Bundles(Mutex<Vec<(String, String)>>, Vec<u8>);
impl crate::fleet_job_source::BundleSource for Bundles {
    fn fetch(&self, work: &str, _source: &str, sha256: &str) -> Result<Vec<u8>, String> {
        self.0.lock().unwrap().push((work.into(), sha256.into()));
        Ok(self.1.clone())
    }
}

fn sha_of(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

fn with_source(cl: &FakeCluster, bytes: &[u8]) -> (KubeJobRunner, Arc<Bundles>) {
    let src = Arc::new(Bundles(Mutex::new(vec![]), bytes.to_vec()));
    let r = runner(cl).with_source(crate::fleet_job_source::SourceDelivery::fixed(src.clone(), crate::fleet_job_source::SourceNet { fetch_image: "alpine/git:2.45".into(), bind: "127.0.0.1:0".into(), advertise: "127.0.0.1".into() }));
    (r, src)
}

#[test]
fn a_job_with_a_source_digest_has_its_bundle_fetched_checked_and_offered_once_to_its_init_container() {
    use std::io::{Read, Write};
    let bytes = b"# v2 git bundle\nPACK".to_vec();
    let cl = FakeCluster::default();
    let (r, src) = with_source(&cl, &bytes);
    let mut sp = spec(11);
    sp.source_sha256 = sha_of(&bytes);
    let h = r.start(&sp, "x").unwrap();
    assert_eq!(src.0.lock().unwrap().clone(), vec![(sp.id.clone(), sp.source_sha256.clone())], "asked for the item's own digest");
    // the Job in the cluster has the init container, and the address in it serves the bundle once
    let job = cl.0.lock().unwrap().jobs.get(&("dev-lenovo".to_string(), h.clone())).cloned().unwrap();
    let init = &job["spec"]["template"]["spec"]["initContainers"][0];
    assert_eq!(init["image"], "alpine/git:2.45");
    let url = init["command"][4].as_str().unwrap().to_string();
    let rest = url.strip_prefix("http://127.0.0.1:").unwrap();
    let (port, path) = rest.split_once('/').unwrap();
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port.parse::<u16>().unwrap())).unwrap();
    write!(s, "GET /{path} HTTP/1.0\r\n\r\n").unwrap();
    let mut got = Vec::new();
    s.read_to_end(&mut got).unwrap();
    assert!(got.ends_with(&bytes) && String::from_utf8_lossy(&got).starts_with("HTTP/1.0 200"));
    // stopping the job ends the server
    r.stop(&h);
}

#[test]
fn a_bundle_that_does_not_match_its_digest_or_a_runner_with_no_way_to_fetch_ends_start_in_words_and_applies_nothing() {
    let cl = FakeCluster::default();
    let (r, _) = with_source(&cl, b"other bytes");
    let mut sp = spec(12);
    sp.source_sha256 = sha_of(b"the bundle the master named");
    let e = r.start(&sp, "x").unwrap_err();
    assert!(e.contains("digest"), "{e}");
    assert!(!cl.calls().iter().any(|c| c.starts_with("apply")), "nothing reached the cluster");
    // a runner that was given no delivery says so instead of running without the source
    let bare = runner(&FakeCluster::default());
    let e = bare.start(&sp, "x").unwrap_err();
    assert!(e.contains("no way to fetch the source"), "{e}");
    // a job without a digest is as before
    sp.source_sha256 = String::new();
    assert!(bare.start(&sp, "x").is_ok());
}

#[test]
fn a_source_net_that_is_not_set_ends_start_in_words_before_anything_is_fetched_or_applied() {
    let cl = FakeCluster::default();
    let src = Arc::new(Bundles(Mutex::new(vec![]), b"x".to_vec()));
    let r = runner(&cl).with_source(crate::fleet_job_source::SourceDelivery { source: src.clone(), net: Arc::new(|| Err("the image and address for fetching a job's source are not set".into())) });
    let mut sp = spec(12);
    sp.source_sha256 = sha_of(b"x");
    let e = r.start(&sp, "x").unwrap_err();
    assert!(e.contains("not set"), "{e}");
    assert!(src.0.lock().unwrap().is_empty(), "nothing was fetched");
    assert!(cl.calls().is_empty(), "nothing reached the cluster");
}
