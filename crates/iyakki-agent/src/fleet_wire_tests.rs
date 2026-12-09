//! The start-up wiring of fleet work (F-FLEET-41): the pieces the hub is given, over fakes; the real composition is proved in
//! `crates/iyakki-core/tests/fleetboot.rs`.

use std::sync::atomic::{AtomicI64, Ordering};

use iyakki_core_api::{LoadAvg, MemInfo};
use iyakki_core_fake::{Canned, FakeOs};

use super::*;

struct NoCluster;
impl KubeAccess for NoCluster {
    fn with(&self, _f: &mut dyn FnMut(&dyn crate::devmode::kubedev::KubeRunner)) {}
}

fn os() -> Arc<dyn Os> {
    let mut c = Canned::default();
    c.meminfo = Some(MemInfo { total_kb: 16 * 1024 * 1024, free_kb: 1, available_kb: 8 * 1024 * 1024, swap_total_kb: 0, swap_free_kb: 0 });
    c.loadavg = Some(LoadAvg { one: 0.0, five: 0.0, fifteen: 0.0 });
    c.cpu_count = Some(8);
    Arc::new(FakeOs::with(c))
}

fn list(l: &[&str]) -> List {
    let v: Vec<String> = l.iter().map(|s| s.to_string()).collect();
    Arc::new(move || v.clone())
}

fn parts(kube: bool, now: Arc<AtomicI64>, zone: &'static str) -> Parts {
    Parts {
        kube: kube.then(|| (Arc::new(NoCluster) as Arc<dyn KubeAccess>, "dev-box".to_string())),
        os: os(),
        gpu: Arc::new(|| true),
        images: list(&["rust:1.99"]),
        tools: list(&["cargo", "git"]),
        models: list(&["vision"]),
        layers: list(&["core=0.1.0-alpha.14"]),
        unix_now: Arc::new(move || now.load(Ordering::SeqCst)),
        zone: Arc::new(move || iyakki_clock::Zone::from_posix(zone).unwrap()),
    }
}

fn hub(tag: &str) -> (Arc<Hub>, std::path::PathBuf) {
    let dir = crate::testdir::outside_project("fleet-wire", tag);
    (Arc::new(Hub::load(&dir).unwrap()), dir)
}

#[test]
fn the_week_minute_is_the_local_one_counted_from_sunday_midnight() {
    let utc = iyakki_clock::Zone::from_posix("UTC0").unwrap();
    assert_eq!(week_minute(&utc, 0), 4 * 1440, "1 January 1970 was a Thursday");
    let ahead = iyakki_clock::Zone::from_posix("UTC-9").unwrap();
    assert_eq!(week_minute(&ahead, 0), 4 * 1440 + 9 * 60, "nine hours ahead");
    assert_eq!(week_minute(&utc, 3 * 86_400 + 90), 1, "Sunday 00:01:30 is minute 1 of the week");
}

#[test]
fn only_tags_of_the_clusters_images_are_listed_once_each() {
    let nodes = serde_json::json!({"items": [
        {"status": {"images": [{"names": ["docker.io/library/rust@sha256:abc", "docker.io/library/rust:1.99"], "sizeBytes": 1}, {"names": ["registry.k8s.io/pause:3.9"]}]}},
        {"status": {"images": [{"names": ["docker.io/library/rust:1.99"]}, {"names": ["<none>"]}]}}
    ]});
    assert_eq!(images_of_nodes(&nodes.to_string()), vec!["docker.io/library/rust:1.99".to_string(), "registry.k8s.io/pause:3.9".to_string()]);
    assert!(images_of_nodes("not json").is_empty() && images_of_nodes("{}").is_empty());
}

#[test]
fn the_hub_is_given_the_machines_words_the_job_runner_and_the_local_clock() {
    let (h, dir) = hub("full");
    assert_eq!(h.work_wiring(), crate::fleet_hub::WorkWiring { facts: None, job_runner: false, week_minute: None }, "before: nothing is wired");
    let now = Arc::new(AtomicI64::new(0));
    wire(&h, parts(true, now.clone(), "UTC0"));
    let w = h.work_wiring();
    let f = w.facts.expect("facts are wired");
    assert_eq!((f.cpus, f.mem_mb, f.gpu), (8, 16 * 1024, true), "processors and memory came through the core");
    assert_eq!((f.images, f.tools, f.models, f.layers), (vec!["rust:1.99".to_string()], vec!["cargo".to_string(), "git".to_string()], vec!["vision".to_string()], vec!["core=0.1.0-alpha.14".to_string()]));
    assert!(w.job_runner, "a computer with a cluster takes job items");
    assert_eq!(w.week_minute, Some(4 * 1440));
    now.store(86_400 + 3600 + 60, Ordering::SeqCst);
    assert_eq!(h.work_wiring().week_minute, Some(5 * 1440 + 61), "the clock is read each time, not once");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_computer_without_a_cluster_gets_no_job_runner_but_still_the_facts_and_the_clock() {
    let (h, dir) = hub("nocluster");
    wire(&h, parts(false, Arc::new(AtomicI64::new(0)), "UTC0"));
    let w = h.work_wiring();
    assert!(!w.job_runner && w.facts.is_some() && w.week_minute.is_some());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_update_drain_and_the_plan_sink_exist_only_on_a_computer_that_has_a_hub() {
    let dir = crate::testdir::outside_project("fleet-wire", "none");
    assert!(plan_sink_for(&dir).is_none(), "no hub: no sink");
    assert!(!crate::devmode::centre::Centre::real(&dir).has_drain(), "no hub: the update centre is as before");
    assert!(!dir.join("fleet").exists(), "asking made no fleet folder");
    let hub = Hub::open(&dir).unwrap();
    assert!(crate::devmode::centre::Centre::real(&dir).has_drain(), "a hub: the update waits for fleet work");
    let sink = plan_sink_for(&dir).expect("a hub: a sink");
    assert!(!sink.active(), "the hub is no work master: task_plan starts local tasks as before");
    drop(hub);
    let _ = std::fs::remove_dir_all(dir);
}

// F-FLEET-42: a cluster that appears after the core started gets the job runner then, once; no cluster changes nothing.
#[test]
fn a_cluster_that_appears_after_boot_gets_the_job_runner_once_and_none_changes_nothing() {
    let (h, dir) = hub("late");
    wire(&h, parts(false, Arc::new(AtomicI64::new(0)), "UTC0"));
    assert!(!h.work_wiring().job_runner && !h.job_runner_installed(), "booted without a cluster");
    let caps_of = || (os(), Arc::new(|| true) as Arc<dyn Fn() -> bool + Send + Sync>, list(&["rust:1.99"]));
    let (o, g, i) = caps_of();
    assert!(!install_runner_late(&h, None, o, g, i), "still no cluster: nothing installed");
    assert!(!h.job_runner_installed());
    let (o, g, i) = caps_of();
    assert!(install_runner_late(&h, Some((Arc::new(NoCluster) as Arc<dyn KubeAccess>, "dev-box".to_string())), o, g, i), "the cluster came: the runner is installed now");
    assert!(h.job_runner_installed() && h.work_wiring().job_runner);
    let (o, g, i) = caps_of();
    assert!(!install_runner_late(&h, Some((Arc::new(NoCluster) as Arc<dyn KubeAccess>, "dev-box".to_string())), o, g, i), "a runner that is there is not replaced");
    let _ = std::fs::remove_dir_all(dir);
}

// F-FLEET-47: the runner that is installed delivers a job's source over the channel, and says so in words when the person set nothing
#[test]
fn the_installed_runner_refuses_a_job_with_a_source_digest_while_the_image_and_address_are_not_set() {
    use crate::fleet_job::{JobRunner, JobSpec};
    let dir = crate::testdir::outside_project("fleetwire", "srcrunner");
    let h = Hub::open(&dir).unwrap();
    wire(&h, parts(true, Arc::new(AtomicI64::new(0)), "UTC0"));
    assert!(h.job_runner_installed());
    let runner = h.work_job_runner().expect("installed");
    let spec = JobSpec { id: "b".repeat(32), title: "t".into(), kind: "test".into(), image: "rust:1.99".into(), command: vec!["cargo".into()], cpu_m: 1000, mem_mb: 512, gpu: false, timeout_s: 60, source: "c".repeat(40), source_sha256: "d".repeat(64) };
    let e = runner.start(&spec, "x").unwrap_err();
    assert!(e.contains("not set"), "{e}");
    h.work_source_set("alpine/git:2.45", "10.0.0.5").unwrap();
    let e = runner.start(&spec, "x").unwrap_err();
    assert!(e.contains("no lease"), "set: the runner goes on to ask for the source with the job's lease, and there is none here: {e}");
}
