//! Fleet jobs (F-FLEET-18; docs/development/SELF-HOSTED-BUILD-PLAN.md, "Fleet jobs"): the spec and its limits, choosing a worker from the heartbeats,
//! the quota and the approval on the worker, the namespace manifest, and a job offered, accepted, run and reported between two hubs over a real
//! loopback socket with a fake runner (no cluster here). Nothing in these tests started a pod.

use std::sync::{Arc, Mutex};

use serde_json::json;

use super::*;
use crate::fleet::{FixedSource, Heartbeat};
use crate::fleet_hub::{Hub, MemberView, Status};

fn spec(n: u8) -> JobSpec {
    JobSpec { id: format!("{n:02x}").repeat(16), title: "unit tests of the core".into(), kind: "test".into(), image: "rust:1.99".into(), command: vec!["cargo".into(), "test".into(), "-p".into(), "iyakki-core".into()], cpu_m: 2000, mem_mb: 4096, gpu: false, timeout_s: 1800, source: "ab12cd34".into(), source_sha256: String::new() }
}

fn hb(cpus: u32, load: u32, mem_total: u64, mem_used: u32, running: u32) -> Heartbeat {
    Heartbeat { disk_free_mb: 50_000, disk_total_mb: 100_000, cpu_load_pct: load, cpus, mem_used_pct: mem_used, mem_total_mb: mem_total, tasks_running: running, models: vec![], battery_pct: None }
}

fn member(id: &str, state: &str, h: Option<Heartbeat>) -> MemberView {
    MemberView { id: id.into(), fingerprint: format!("fp-{id}"), name: id.into(), admin: false, me: false, trusted: false, state: state.into(), seen_secs_ago: Some(1), address_known: true, transport: "lan".into(), heartbeat: h }
}

fn status(members: Vec<MemberView>) -> Status {
    let mut st = Hub::load(&dir("status")).unwrap().status();
    st.fleets = vec![crate::fleet_hub::FleetView { id: "f".into(), short: "f".into(), name: "lab".into(), version: 1, generation: 1, i_am_admin: true, members }];
    st
}

fn caps(gpu: bool, images: &[&str]) -> Caps {
    Caps { cpu_free_m: 8000, mem_free_mb: 16_000, gpu, images: images.iter().map(|s| s.to_string()).collect() }
}

// ------------------------------------------------------------------------------------------------ the spec

#[test]
fn a_spec_is_plain_words_with_limits_and_no_secret_and_unknown_fields_are_refused() {
    assert!(spec(1).check().is_ok());
    let bad = |f: &dyn Fn(&mut JobSpec)| {
        let mut s = spec(1);
        f(&mut s);
        s.check().unwrap_err()
    };
    assert!(bad(&|s| s.id = "short".into()).contains("32 hex"));
    assert!(bad(&|s| s.image = "".into()).contains("image"));
    assert!(bad(&|s| s.image = "rust:1.99; rm -rf /".into()).contains("image"));
    assert!(bad(&|s| s.image = "-v/:/host".into()).contains("image"));
    assert!(bad(&|s| s.kind = "shell".into()).contains("build or test"));
    assert!(bad(&|s| s.command.clear()).contains("command"));
    assert!(bad(&|s| s.command = vec!["x".repeat(513)]).contains("command"));
    assert!(bad(&|s| s.command = (0..40).map(|i| i.to_string()).collect()).contains("command"));
    assert!(bad(&|s| s.command = vec!["curl".into(), "-H".into(), "Authorization: Bearer abcdefghijklmnop".into()]).contains("secret"));
    assert!(bad(&|s| s.title = "api_key sk-abcdefghijklmnopqrstu".into()).contains("secret"));
    assert!(bad(&|s| s.cpu_m = 0).contains("processor"));
    assert!(bad(&|s| s.cpu_m = 64_000).contains("processor"));
    assert!(bad(&|s| s.mem_mb = 100).contains("memory"));
    assert!(bad(&|s| s.timeout_s = 0).contains("time"));
    assert!(bad(&|s| s.timeout_s = 7 * 3600).contains("time"));
    assert!(bad(&|s| s.source = "a b".into()).contains("source"));
    let with_extra = json!({"id": spec(1).id, "title": "t", "kind": "test", "image": "rust:1.99", "command": ["x"], "cpu_m": 1000, "mem_mb": 512, "gpu": false, "timeout_s": 60, "source": "", "privileged": true});
    assert!(serde_json::from_value::<JobSpec>(with_extra).is_err(), "a capability cannot ride along");
}

// ------------------------------------------------------------------------------------------------ choosing a worker

#[test]
fn the_planner_picks_the_member_that_fits_from_the_heartbeats_and_says_why_when_none_does() {
    let st = status(vec![
        member("busy", "up", Some(hb(8, 95, 16_000, 40, 1))),
        member("roomy", "up", Some(hb(16, 10, 64_000, 20, 0))),
        member("lost", "lost", Some(hb(32, 0, 128_000, 0, 0))),
        member("nohb", "up", None),
        member("small", "up", Some(hb(2, 10, 3_000, 10, 0))),
    ]);
    let none = |_: &MemberView| None;
    let got = pick_worker(&st, "f", &spec(1), &none).unwrap();
    assert_eq!(got.id, "roomy", "the member with the most free processors and memory that is up wins");
    // too big for everyone that is up: the words name what was missing
    let mut big = spec(2);
    big.cpu_m = 30_000;
    big.mem_mb = 300_000;
    let e = pick_worker(&st, "f", &big, &none).unwrap_err();
    assert!(e.contains("no member can take") && e.contains("memory"), "{e}");
    // an image it already has wins over a bigger machine that would have to pull it
    let st2 = status(vec![member("roomy", "up", Some(hb(16, 10, 64_000, 20, 0))), member("cached", "up", Some(hb(8, 20, 32_000, 20, 0)))]);
    let by_caps = |m: &MemberView| Some(if m.id == "cached" { caps(false, &["rust:1.99"]) } else { caps(false, &[]) });
    assert_eq!(pick_worker(&st2, "f", &spec(1), &by_caps).unwrap().id, "cached");
    // a job that needs a GPU goes only to a member that says it has one
    let mut g = spec(3);
    g.gpu = true;
    assert!(pick_worker(&st2, "f", &g, &by_caps).unwrap_err().contains("GPU"));
    let with_gpu = |m: &MemberView| Some(caps(m.id == "roomy", &[]));
    assert_eq!(pick_worker(&st2, "f", &g, &with_gpu).unwrap().id, "roomy");
    // the planner never sends a job to itself through this door
    let mut me = member("me", "this computer", Some(hb(64, 0, 256_000, 0, 0)));
    me.me = true;
    assert!(pick_worker(&status(vec![me]), "f", &spec(1), &none).is_err());
}

// ------------------------------------------------------------------------------------------------ quota and approval

#[test]
fn the_worker_judges_a_job_by_its_quota_and_never_lets_a_trusted_member_skip_the_card() {
    let q = Quota { max_jobs: 1, max_cpu_m: 4000, max_mem_mb: 8192, max_timeout_s: 3600 };
    assert_eq!(judge(&spec(1), &q, 0, crate::fleet_hub::Accept::Ask, false), Verdict::Card);
    assert_eq!(judge(&spec(1), &q, 0, crate::fleet_hub::Accept::Members, true), Verdict::Card, "a job runs a container: trust does not remove the card");
    assert!(matches!(judge(&spec(1), &q, 0, crate::fleet_hub::Accept::Never, false), Verdict::Refuse(m) if m.contains("accepts no work")));
    assert!(matches!(judge(&spec(1), &q, 1, crate::fleet_hub::Accept::Ask, false), Verdict::Refuse(m) if m.contains("already")));
    let mut big = spec(1);
    big.cpu_m = 6000;
    assert!(matches!(judge(&big, &q, 0, crate::fleet_hub::Accept::Ask, false), Verdict::Refuse(m) if m.contains("processor")));
    let mut long = spec(1);
    long.timeout_s = 7200;
    assert!(matches!(judge(&long, &q, 0, crate::fleet_hub::Accept::Ask, false), Verdict::Refuse(m) if m.contains("time")));
}

// ------------------------------------------------------------------------------------------------ the pod

#[test]
fn the_pod_is_made_in_the_developer_namespace_as_the_unprivileged_user_with_limits_and_no_host_access() {
    let m = manifest(&spec(7), "dev-lenovo", "ab12-cd34");
    let text = m.to_string();
    assert_eq!(m["metadata"]["namespace"], "dev-lenovo");
    assert_eq!(m["kind"], "Job");
    let pod = &m["spec"]["template"]["spec"];
    assert_eq!(pod["securityContext"]["runAsUser"], 10001);
    assert_eq!(pod["restartPolicy"], "Never");
    assert_eq!(m["spec"]["activeDeadlineSeconds"], 1800);
    assert_eq!(m["spec"]["backoffLimit"], 0);
    let c = &pod["containers"][0];
    assert_eq!(c["image"], "rust:1.99");
    assert_eq!(c["command"], json!(["cargo", "test", "-p", "iyakki-core"]), "the command is an array, no shell between");
    assert_eq!(c["resources"]["limits"]["cpu"], "2000m");
    assert_eq!(c["resources"]["limits"]["memory"], "4096Mi");
    assert_eq!(c["resources"]["requests"], c["resources"]["limits"]);
    assert_eq!(c["securityContext"]["allowPrivilegeEscalation"], false);
    assert_eq!(c["securityContext"]["privileged"], json!(null));
    for forbidden in ["hostPath", "hostNetwork", "hostPID", "privileged\":true", "docker.sock"] {
        assert!(!text.contains(forbidden), "{forbidden} must not be in a fleet job: {text}");
    }
    assert!(text.contains("ab12-cd34"), "the pod says which member sent it");
    // a GPU is asked for by the resource name only when the job needs one
    assert!(!text.contains("nvidia.com/gpu"));
    let mut g = spec(8);
    g.gpu = true;
    assert!(manifest(&g, "dev-lenovo", "x").to_string().contains("nvidia.com/gpu"));
}

// ------------------------------------------------------------------------------------------------ the result

#[test]
fn a_result_keeps_the_end_of_the_log_with_its_hash_and_withholds_a_log_that_holds_a_credential() {
    let log = format!("{}\nfinished ok\n", "line\n".repeat(5000));
    let r = JobResult::from_run("done", Some(0), &log);
    assert_eq!(r.state, "done");
    assert!(r.log.ends_with("finished ok\n") && r.log.len() <= MAX_LOG, "{}", r.log.len());
    assert_eq!(r.log_len, log.len() as u64);
    assert_eq!(r.log_sha256.len(), 64);
    assert!(r.withheld.is_none());
    let leaky = "building\nexport API_KEY=sk-abcdefghijklmnopqrstuvwx\ndone\n";
    let r = JobResult::from_run("done", Some(0), leaky);
    assert!(r.log.is_empty() && r.withheld.as_deref().is_some_and(|w| w.contains("credential")), "{r:?}");
    assert_eq!(r.log_sha256.len(), 64, "the hash still says which log it was");
    assert!(!format!("{r:?}").contains("sk-abc"));
}

// ------------------------------------------------------------------------------------------------ two hubs, one job

#[derive(Default)]
struct FakeRunner {
    started: Mutex<Vec<(String, String)>>,
    stopped: Mutex<Vec<String>>,
    exit: Mutex<Option<RunState>>,
    log: Mutex<String>,
}

impl JobRunner for FakeRunner {
    fn caps(&self) -> Caps {
        caps(false, &["rust:1.99"])
    }
    fn start(&self, spec: &JobSpec, from: &str) -> Result<String, String> {
        self.started.lock().unwrap().push((spec.image.clone(), from.to_string()));
        Ok(format!("pod-{}", &spec.id[..4]))
    }
    fn poll(&self, _h: &str) -> RunState {
        self.exit.lock().unwrap().clone().unwrap_or(RunState::Running)
    }
    fn log(&self, _h: &str) -> String {
        self.log.lock().unwrap().clone()
    }
    fn stop(&self, h: &str) {
        self.stopped.lock().unwrap().push(h.to_string());
    }
}

struct Rig {
    planner: Arc<Hub>,
    worker: Arc<Hub>,
    pbook: Arc<JobBook>,
    wbook: Arc<JobBook>,
    run: Arc<FakeRunner>,
    fid: String,
    lines: Arc<Mutex<Vec<String>>>,
}

fn dir(tag: &str) -> std::path::PathBuf {
    let p = std::path::PathBuf::from("/tmp").join(format!("iyk-fjob-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn rig(tag: &str, quota: Quota) -> Rig {
    let (planner, worker) = (Arc::new(Hub::load(&dir(&format!("{tag}p"))).unwrap()), Arc::new(Hub::load(&dir(&format!("{tag}w"))).unwrap()));
    let waddr = worker.start_node("127.0.0.1:0", Arc::new(FixedSource(hb(8, 10, 32_000, 20, 0)))).unwrap().to_string();
    planner.start_node("127.0.0.1:0", Arc::new(FixedSource(hb(4, 10, 16_000, 20, 0)))).unwrap();
    let fid = worker.create_fleet("lab", "worker").unwrap();
    let (code, _) = worker.offer_code(&fid).unwrap();
    let t = planner.join_start(&waddr, &code, "planner").unwrap();
    planner.poll_pending();
    let req = worker.status().requests;
    worker.approve_join(&req[0].id).unwrap();
    planner.poll_pending();
    planner.join_accept(&t).unwrap();
    worker.settle();
    for _ in 0..2 {
        worker.heartbeat_tick(&FixedSource(hb(8, 10, 32_000, 20, 0)));
        planner.heartbeat_tick(&FixedSource(hb(4, 10, 16_000, 20, 0)));
    }
    let lines: Arc<Mutex<Vec<String>>> = Arc::default();
    for h in [&planner, &worker] {
        let l = lines.clone();
        h.set_audit(Arc::new(move |w, d| l.lock().unwrap().push(format!("{w} {d}"))));
    }
    let run = Arc::new(FakeRunner::default());
    let wbook = JobBook::new(worker.clone(), run.clone(), quota.clone(), "dev-worker");
    wbook.install();
    let pbook = JobBook::new(planner.clone(), Arc::new(FakeRunner::default()), quota, "dev-planner");
    pbook.install();
    Rig { planner, worker, pbook, wbook, run, fid, lines }
}

fn q() -> Quota {
    Quota { max_jobs: 1, max_cpu_m: 4000, max_mem_mb: 8192, max_timeout_s: 3600 }
}

fn said(r: &Rig, w: &str) -> bool {
    r.lines.lock().unwrap().iter().any(|l| l.contains(w))
}

#[test]
fn a_job_is_offered_waits_for_the_card_on_the_worker_runs_in_its_namespace_and_the_result_comes_back() {
    let r = rig("flow", q());
    let s = spec(1);
    // the planner asks what the worker can take (read only), then offers the job
    let c = r.pbook.ask_caps(&r.fid, "worker").unwrap();
    assert!(c.images.contains(&"rust:1.99".to_string()));
    assert_eq!(r.pbook.send(&r.fid, "worker", &s).unwrap(), "waiting");
    assert_eq!(r.wbook.waiting().len(), 1);
    assert_eq!(r.wbook.waiting()[0].from_name, "planner");
    assert!(r.run.started.lock().unwrap().is_empty(), "nothing runs before the person on the worker answers");
    // nothing starts by itself on a tick either
    assert!(r.wbook.tick().is_empty());
    assert!(r.run.started.lock().unwrap().is_empty());
    // the worker's person says yes: it starts in the worker's own namespace, named after who sent it
    assert!(r.wbook.decide(&s.id, true).unwrap().contains("Accepted"));
    r.wbook.tick();
    let started = r.run.started.lock().unwrap().clone();
    assert_eq!(started.len(), 1);
    assert_eq!(started[0].0, "rust:1.99");
    assert!(started[0].1.contains("fp") || started[0].1.len() > 4, "the pod says which member sent it: {}", started[0].1);
    // it is running: the planner can see it
    r.wbook.tick();
    assert_eq!(r.pbook.outbox()[0].state, "running");
    // it ends: the result goes back with the log, as the task bundle goes back
    *r.run.log.lock().unwrap() = "compiling\n12 tests passed\n".into();
    *r.run.exit.lock().unwrap() = Some(RunState::Exited(0));
    r.wbook.tick();
    let o = r.pbook.outbox();
    assert_eq!(o[0].state, "done");
    let res = o[0].result.clone().unwrap();
    assert_eq!(res.exit, Some(0));
    assert!(res.log.contains("12 tests passed"));
    assert_eq!(res.log_sha256.len(), 64);
    // the audit says which job and which member, never what the job printed or its command
    for w in ["fleet.job.offer", "fleet.job.accepted", "fleet.job.result"] {
        assert!(said(&r, w), "{w}: {:?}", r.lines.lock().unwrap());
    }
    let all = r.lines.lock().unwrap().join("\n");
    assert!(!all.contains("12 tests passed") && !all.contains("cargo"), "{all}");
    r.planner.stop_node();
    r.worker.stop_node();
}

#[test]
fn a_declined_job_a_job_over_the_quota_and_a_job_to_a_worker_that_accepts_no_work_each_end_in_words() {
    let r = rig("no", q());
    let s = spec(2);
    assert_eq!(r.pbook.send(&r.fid, "worker", &s).unwrap(), "waiting");
    assert!(r.wbook.decide(&s.id, false).unwrap().contains("Declined"));
    assert_eq!(r.pbook.outbox()[0].state, "declined");
    assert!(r.run.started.lock().unwrap().is_empty());
    // over the quota: refused at the door with the reason, nothing waits
    let mut big = spec(3);
    big.cpu_m = 6000;
    let e = r.pbook.send(&r.fid, "worker", &big).unwrap_err();
    assert!(e.contains("processor"), "{e}");
    assert!(r.wbook.waiting().is_empty());
    // one running already: the next is refused until it ends
    let a = spec(4);
    r.pbook.send(&r.fid, "worker", &a).unwrap();
    r.wbook.decide(&a.id, true).unwrap();
    r.wbook.tick();
    let e = r.pbook.send(&r.fid, "worker", &spec(5)).unwrap_err();
    assert!(e.contains("already"), "{e}");
    // the worker accepts no work at all
    r.worker.set_accept(crate::fleet_hub::Accept::Never);
    let e = r.pbook.send(&r.fid, "worker", &spec(6)).unwrap_err();
    assert!(e.contains("accepts no work"), "{e}");
    // a spec with a secret never leaves the planner
    let mut leaky = spec(9);
    leaky.command = vec!["curl".into(), "-H".into(), "Authorization: Bearer abcdefghijklmnop".into()];
    assert!(r.pbook.send(&r.fid, "worker", &leaky).unwrap_err().contains("secret"));
    r.planner.stop_node();
    r.worker.stop_node();
}

#[test]
fn a_member_that_leaves_loses_its_jobs_at_once_and_a_failed_or_timed_out_run_is_reported_as_it_is() {
    let r = rig("left", q());
    let s = spec(1);
    r.pbook.send(&r.fid, "worker", &s).unwrap();
    r.wbook.decide(&s.id, true).unwrap();
    r.wbook.tick();
    assert_eq!(r.run.started.lock().unwrap().len(), 1);
    // the planner is removed from the fleet: its running job is stopped on the worker
    r.worker.remove_member(&r.fid, "planner").unwrap();
    r.wbook.tick();
    assert_eq!(r.run.stopped.lock().unwrap().len(), 1, "the pod of a member that is gone is stopped");
    assert!(r.wbook.all().iter().any(|j| j.state == "stopped"));
    r.planner.stop_node();
    r.worker.stop_node();

    let r = rig("fail", q());
    let s = spec(2);
    r.pbook.send(&r.fid, "worker", &s).unwrap();
    r.wbook.decide(&s.id, true).unwrap();
    r.wbook.tick();
    *r.run.exit.lock().unwrap() = Some(RunState::Exited(101));
    *r.run.log.lock().unwrap() = "test failed\n".into();
    r.wbook.tick();
    let res = r.pbook.outbox()[0].result.clone().unwrap();
    assert_eq!((r.pbook.outbox()[0].state.as_str(), res.exit), ("failed", Some(101)));
    r.planner.stop_node();
    r.worker.stop_node();
}

// ------------------------------------------------------------------------------------------------ the chat tools (fleet_assign with a job, fleet_receive)

use crate::fleettools::{ASSIGN, RECEIVE};
use crate::fleettools_machines_tests::{call, paired};

fn job_args() -> serde_json::Value {
    json!({"title": "unit tests of the core", "job": {"kind": "test", "image": "rust:1.99", "command": ["cargo", "test", "-p", "iyakki-core"], "cpu": 2, "memory_mb": 4096, "timeout_s": 1800}})
}

#[test]
fn fleet_assign_with_a_job_asks_the_core_picks_the_member_and_the_card_on_the_worker_is_answered_by_fleet_receive() {
    let (a, b, _screen) = paired("jobtool");
    let (arun, brun) = (Arc::new(FakeRunner::default()), Arc::new(FakeRunner::default()));
    JobBook::new(a.api.hub.clone(), arun.clone(), q(), "dev-alpha").install();
    JobBook::new(b.api.hub.clone(), brun, q(), "dev-bravo").install();
    // bravo is the planner, alpha the worker. The members' own figures say there is no room (1 MB of disk): nobody is picked, in words
    let e = call(&b, ASSIGN, job_args()).unwrap_err();
    assert!(e.contains("no member can take the job") && e.contains("disk"), "{e}");
    for _ in 0..2 {
        for s in [&a, &b] {
            s.api.hub.heartbeat_tick(&FixedSource(hb(8, 10, 32_000, 20, 0)));
        }
    }
    // a job with a secret is refused before anything is asked
    let mut leaky = job_args();
    leaky["job"]["command"] = json!(["curl", "-H", "Authorization: Bearer abcdefghijklmnop"]);
    assert!(call(&b, ASSIGN, leaky).unwrap_err().contains("secret"));
    // the core refuses: nothing was sent
    b.fake.fleet_fake().refuse(true);
    assert!(call(&b, ASSIGN, job_args()).unwrap_err().contains("refused"));
    assert!(a.api.hub.jobs().unwrap().waiting().is_empty());
    b.fake.fleet_fake().refuse(false);
    let said = call(&b, ASSIGN, job_args()).unwrap();
    assert!(said.contains("job") && said.contains("waiting"), "{said}");
    assert!(b.fake.fleet_fake().calls().iter().any(|c| c.starts_with("assign(")), "the planner's core was asked to assign");
    let waiting = a.api.hub.jobs().unwrap().waiting();
    assert_eq!(waiting.len(), 1);
    // the worker's person: the card is a hard ask of the core; a refusal changes nothing
    let id = waiting[0].spec.id.clone();
    a.fake.fleet_fake().refuse(true);
    assert!(call(&a, RECEIVE, json!({"action": "accept", "task": id})).unwrap_err().contains("refused"));
    assert!(arun.started.lock().unwrap().is_empty());
    a.fake.fleet_fake().refuse(false);
    let t = call(&a, RECEIVE, json!({"action": "accept", "task": id[..8]})).unwrap();
    assert!(t.contains("Accepted") && t.contains("dev-alpha"), "{t}");
    assert_eq!(arun.started.lock().unwrap().len(), 1, "accepting starts it in this computer's namespace");
    assert!(a.fake.fleet_fake().calls().iter().any(|c| c.starts_with("receive(")));
    a.api.hub.stop_node();
    b.api.hub.stop_node();
}


#[test]
fn a_job_with_a_source_bundle_gets_an_init_container_that_fetches_and_checks_it_into_an_emptydir_the_job_mounts() {
    let mut sp = spec(9);
    let plain = manifest(&sp, "dev-lenovo", "ab12");
    assert!(plain["spec"]["template"]["spec"]["initContainers"].is_null() && plain["spec"]["template"]["spec"]["volumes"].is_null(), "no bundle, no change");
    sp.source_sha256 = "ab".repeat(32);
    sp.check().unwrap();
    let fetch = SourceFetch { image: "alpine/git:2.45".into(), url: "http://10.0.0.5:7700/b/0123456789abcdef0123456789abcdef".into() };
    let m = manifest_with_source(&sp, "dev-lenovo", "ab12", Some(&fetch));
    let pod = &m["spec"]["template"]["spec"];
    assert_eq!(pod["volumes"], json!([{"name": "src", "emptyDir": {}}]), "an emptyDir and nothing from the host");
    let init = &pod["initContainers"][0];
    assert_eq!((init["name"].as_str(), init["image"].as_str()), (Some("fetch-source"), Some("alpine/git:2.45")));
    assert_eq!(init["command"][0], "sh");
    assert_eq!(init["command"][5], "ab".repeat(32), "the digest is a word of the command");
    assert!(init["command"][4].as_str().unwrap().ends_with("0123456789abcdef0123456789abcdef"));
    assert_eq!(init["volumeMounts"], json!([{"name": "src", "mountPath": "/src"}]));
    let job = &pod["containers"][0];
    assert_eq!(job["volumeMounts"], json!([{"name": "src", "mountPath": "/src"}]));
    assert_eq!(job["workingDir"], "/src");
    // the init container is as hard as the job: unprivileged, no capability, no escalation
    assert_eq!(init["securityContext"]["allowPrivilegeEscalation"], false);
    assert_eq!(init["securityContext"]["capabilities"]["drop"], json!(["ALL"]));
    // and the cluster's own check, the same a person's kubectl apply gets, lets it through
    crate::devmode::kubecheck::check("dev-lenovo", &m.to_string()).expect("the manifest passes the check");
}

#[test]
fn a_source_digest_must_be_64_lowercase_hex_digits_or_empty() {
    let mut sp = spec(10);
    for ok in ["", &"0f".repeat(32)] {
        sp.source_sha256 = ok.to_string();
        sp.check().unwrap();
    }
    for bad in ["abc", &"AB".repeat(32), &"zz".repeat(32), &"ab".repeat(33)] {
        sp.source_sha256 = bad.to_string();
        assert!(sp.check().unwrap_err().contains("source_sha256"), "{bad}");
    }
}

// ------------------------------------------------------------------------------------------------ F-SDK-8001a: the chat tool `toolbox_job`

use crate::agent::Tools as _;
use crate::fleettools::{is_fleet_tool, TOOLBOX_JOB};

fn toolbox_paired(tag: &str) -> (crate::fleettools_machines_tests::Side, crate::fleettools_machines_tests::Side, Arc<FakeRunner>) {
    let (a, b, _screen) = paired(tag);
    let (arun, brun) = (Arc::new(FakeRunner::default()), Arc::new(FakeRunner::default()));
    JobBook::new(a.api.hub.clone(), arun.clone(), q(), "dev-alpha").install();
    JobBook::new(b.api.hub.clone(), brun, q(), "dev-bravo").install();
    for _ in 0..2 {
        for s in [&a, &b] {
            s.api.hub.heartbeat_tick(&FixedSource(hb(8, 10, 32_000, 20, 0)));
        }
    }
    (a, b, arun)
}

#[test]
fn toolbox_job_is_a_hard_ask_tool_with_a_card_that_shows_the_command_and_the_computer() {
    let (a, b, _run) = toolbox_paired("tbjobdef");
    assert!(is_fleet_tool(TOOLBOX_JOB));
    assert!(crate::agent::hard_ask(TOOLBOX_JOB, &json!({})).is_some(), "Auto mode never approves it");
    let d = b.tools.defs().into_iter().find(|d| d.spec.name == TOOLBOX_JOB).expect("the tool is listed");
    assert_eq!(d.risk, crate::agent::Risk::Ask);
    let card = b.tools.preview(TOOLBOX_JOB, &json!({"to": "alpha", "command": "git status && cargo test -p iyakki-core"})).expect("a card");
    assert!(card.contains("alpha") && card.contains("git status && cargo test -p iyakki-core"), "{card}");
    // a secret, an empty line, a line with a control character and a missing command are refused before anything is asked
    for bad in [json!({"command": ""}), json!({}), json!({"command": "echo a\u{7}b"}), json!({"command": "curl -H 'Authorization: Bearer abcdefghijklmnop' x"})] {
        assert!(b.tools.refusal(TOOLBOX_JOB, &bad).is_some(), "{bad}");
    }
    assert!(b.tools.refusal(TOOLBOX_JOB, &json!({"command": "git status"})).is_none());
    a.api.hub.stop_node();
    b.api.hub.stop_node();
}

#[test]
fn toolbox_job_sends_one_line_through_the_job_channel_asks_first_and_the_workers_card_is_the_second_ask() {
    let (a, b, arun) = toolbox_paired("tbjobrun");
    // the core refuses: nothing was sent
    b.fake.fleet_fake().refuse(true);
    assert!(call(&b, TOOLBOX_JOB, json!({"to": "alpha", "command": "git status"})).unwrap_err().contains("refused"));
    assert!(a.api.hub.jobs().unwrap().waiting().is_empty());
    b.fake.fleet_fake().refuse(false);
    let said = call(&b, TOOLBOX_JOB, json!({"to": "alpha", "command": "git status"})).unwrap();
    assert!(said.contains("waiting"), "{said}");
    assert!(b.fake.fleet_fake().calls().iter().any(|c| c.starts_with("assign(") && c.contains("git status")), "the core was asked with the command in the words: {:?}", b.fake.fleet_fake().calls());
    let waiting = a.api.hub.jobs().unwrap().waiting();
    assert_eq!(waiting.len(), 1);
    let spec = &waiting[0].spec;
    assert_eq!(spec.command, vec!["bash".to_string(), "-c".into(), "git status".into()], "one line, run by bash, nothing else");
    assert_eq!(spec.image, crate::toolbox_run::IMAGE);
    assert!(spec.title.contains("git status"), "the title carries the command: {}", spec.title);
    assert!(arun.started.lock().unwrap().is_empty(), "nothing runs before the worker's person answers");
    a.api.hub.stop_node();
    b.api.hub.stop_node();
}

#[test]
fn toolbox_job_result_gives_the_exit_code_and_the_end_of_the_output_and_says_so_while_it_runs() {
    let (a, b, arun) = toolbox_paired("tbjobres");
    let said = call(&b, TOOLBOX_JOB, json!({"to": "alpha", "command": "cargo test -p iyakki-core"})).unwrap();
    let id = a.api.hub.jobs().unwrap().waiting()[0].spec.id.clone();
    let short = &id[..8];
    assert!(said.contains(short), "the answer names the job: {said}");
    let w = call(&b, TOOLBOX_JOB, json!({"action": "result", "id": short})).unwrap();
    assert!(w.contains("waiting") && w.contains("no result yet"), "{w}");
    assert!(call(&b, TOOLBOX_JOB, json!({"action": "result", "id": "ffffffff"})).unwrap_err().contains("no job"));
    a.api.hub.jobs().unwrap().decide(&id, true).unwrap();
    a.api.hub.jobs().unwrap().tick();
    assert_eq!(arun.started.lock().unwrap().len(), 1);
    *arun.exit.lock().unwrap() = Some(RunState::Exited(101));
    *arun.log.lock().unwrap() = "test result: FAILED. 1 failed\n".into();
    a.api.hub.jobs().unwrap().tick();
    let r = call(&b, TOOLBOX_JOB, json!({"action": "result", "id": short})).unwrap();
    assert!(r.contains("exit 101") && r.contains("FAILED. 1 failed"), "{r}");
    a.api.hub.stop_node();
    b.api.hub.stop_node();
}
