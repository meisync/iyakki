//! Fleet jobs (F-FLEET-18; docs/development/SELF-HOSTED-BUILD-PLAN.md, "Fleet jobs", owner decision 2026-11-25): work is shared between members at
//! the level of a JOB (a builder pod, a test run), not by joining k3s nodes. Each computer keeps its own control plane.
//!
//! * [`JobSpec`]: plain words and numbers (image, command as an array, limits, a source reference); no environment, no mount, no capability. Unknown
//!   fields are refused, and a spec that looks like it holds a secret never leaves the planner.
//! * [`pick_worker`]: the planner chooses a member from the heartbeats (free processors, memory, disk, jobs running), and from what the member says
//!   it can take (`Caps`: the images it already has, a GPU), and says in words why nobody fits.
//! * [`judge`]: the worker's rules for an offer: its quota (jobs at once, processors, memory, time), the accept-work switch, and a card for the
//!   person EVERY time: trust in a member does not remove the card of a job, because a job runs a container.
//! * [`manifest`]: the Job the worker creates in its OWN developer namespace (F-K8S-32): the unprivileged user, equal requests and limits, the
//!   command as an array (no shell), a deadline, no host path, no host network, no privilege.
//! * [`JobBook`]: the offers in and out of one computer, over the hub's sealed `job` messages. The worker runs an accepted job through a
//!   [`JobRunner`] (the real one is the developer cluster of this computer; tests give a fake), watches it, and sends the result back with the end
//!   of the log, its hash and its size, after the same credential check task bundles get. A member that leaves loses its jobs: they are stopped.
//!
//! What is NOT here: the real `JobRunner` over the developer cluster, the delivery of the source (the `source` field is a reference to the planner's
//! commit; the bundle path of the task pipeline is the way), the images and GPU in the heartbeat (the planner asks `caps` instead), a Settings page.
//!
//! HOW TO REMOVE: delete this file, its tests, `Hub::set_job_handler`/`jobs` and the `job` kind in `fleet_hub.rs`.

use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::fleet_hub::{Accept, Hub, MemberView, Status};
use iyakki_shared::fleetview::looks_secret;

/// The most of a log that goes back (the end of it).
pub const MAX_LOG: usize = 16 * 1024;
const MAX_ARGS: usize = 32;
const MAX_ARG: usize = 512;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobSpec {
    pub id: String,
    pub title: String,
    /// `build` or `test`.
    pub kind: String,
    pub image: String,
    pub command: Vec<String>,
    /// Processors in thousandths (1000 = one).
    pub cpu_m: u32,
    pub mem_mb: u32,
    pub gpu: bool,
    pub timeout_s: u32,
    /// The planner's commit the work is about (a reference, not the source).
    #[serde(default)]
    pub source: String,
    /// The SHA-256 (64 lowercase hex digits) of the Git bundle of that commit, written by the master. The worker fetches the bundle, refuses it when its digest
    /// differs and unpacks it into the job's `/src` (D-FLEET-5). Empty: the job brings its own source.
    #[serde(default)]
    pub source_sha256: String,
}

pub(crate) fn image_ok(s: &str) -> bool {
    let first = s.chars().next().is_some_and(|c| c.is_ascii_alphanumeric());
    !s.is_empty() && s.len() <= 200 && first && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-' | ':' | '@'))
}

impl JobSpec {
    pub fn check(&self) -> Result<(), String> {
        if self.id.len() != 32 || !self.id.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err("the job id is not 32 hex digits".into());
        }
        if self.title.trim().is_empty() || self.title.chars().count() > 120 || self.title.chars().any(char::is_control) {
            return Err("give the job a short title of one line".into());
        }
        if !matches!(self.kind.as_str(), "build" | "test") {
            return Err("a job is a build or test".into());
        }
        if !image_ok(&self.image) {
            return Err("image: letters, digits and . _ / - : @ only, at most 200, no leading dash".into());
        }
        if self.command.is_empty() || self.command.len() > MAX_ARGS || self.command.iter().any(|a| a.is_empty() || a.len() > MAX_ARG || a.chars().any(char::is_control)) {
            return Err(format!("command: one to {MAX_ARGS} arguments of at most {MAX_ARG} characters each, no control characters"));
        }
        for t in std::iter::once(&self.title).chain(self.command.iter()) {
            if looks_secret(t) {
                return Err("the job looks like it holds a secret; no secret travels between computers, leave it out and let the worker use its own vault".into());
            }
        }
        if !(100..=32_000).contains(&self.cpu_m) {
            return Err("processors: between 0.1 and 32".into());
        }
        if !(256..=262_144).contains(&self.mem_mb) {
            return Err("memory: between 256 MB and 256 GB".into());
        }
        if !(1..=6 * 3600).contains(&self.timeout_s) {
            return Err("time: between 1 second and 6 hours".into());
        }
        if self.source.len() > 64 || !self.source.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-' | ':')) {
            return Err("source: a commit or branch name, plain characters only".into());
        }
        if !self.source_sha256.is_empty() && (self.source_sha256.len() != 64 || !self.source_sha256.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))) {
            return Err("source_sha256: 64 lowercase hex digits (the digest of the source bundle)".into());
        }
        Ok(())
    }
}

/// What a member says it can take now (asked with `caps`, never part of the heartbeat).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Caps {
    pub cpu_free_m: u32,
    pub mem_free_mb: u32,
    pub gpu: bool,
    pub images: Vec<String>,
}

/// The member that fits, from the heartbeats and what it says it can take. `Err` says why nobody does.
pub fn pick_worker(st: &Status, fleet: &str, spec: &JobSpec, caps: &dyn Fn(&MemberView) -> Option<Caps>) -> Result<MemberView, String> {
    let f = st.fleets.iter().find(|f| f.id == fleet).ok_or("no such fleet")?;
    let (mut short_cpu, mut short_mem, mut short_disk, mut no_gpu, mut up) = (0, 0, 0, 0, 0);
    let mut fit: Vec<(u64, MemberView)> = vec![];
    for m in f.members.iter().filter(|m| !m.me && m.state == "up") {
        let Some(h) = m.heartbeat.as_ref() else { continue };
        up += 1;
        let free_cpu = (u64::from(h.cpus.max(1)) * 1000 * u64::from(100u32.saturating_sub(h.cpu_load_pct.min(100)))) / 100;
        let free_mem = h.mem_total_mb * u64::from(100u32.saturating_sub(h.mem_used_pct)) / 100;
        let c = caps(m);
        let (cpu, mem) = c.as_ref().map(|c| (u64::from(c.cpu_free_m).min(free_cpu), u64::from(c.mem_free_mb).min(free_mem))).unwrap_or((free_cpu, free_mem));
        let (c_ok, m_ok, d_ok) = (cpu >= u64::from(spec.cpu_m), mem >= u64::from(spec.mem_mb), h.disk_free_mb >= 2000);
        let g_ok = !spec.gpu || c.as_ref().is_some_and(|c| c.gpu);
        short_cpu += usize::from(!c_ok);
        short_mem += usize::from(!m_ok);
        short_disk += usize::from(!d_ok);
        no_gpu += usize::from(!g_ok);
        if !(c_ok && m_ok && d_ok && g_ok) {
            continue;
        }
        let has_image = c.as_ref().is_some_and(|c| c.images.iter().any(|i| i == &spec.image));
        // the image it already has first, then the most free memory and processors, then the id (so the answer does not wander)
        let score = u64::from(has_image) << 60 | (cpu.min(1 << 20) << 30) | mem.min(1 << 29);
        fit.push((score, m.clone()));
    }
    fit.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.id.cmp(&b.1.id)));
    if let Some((_, m)) = fit.into_iter().next() {
        return Ok(m);
    }
    if up == 0 {
        return Err("no member can take the job: none is up with figures to go by".into());
    }
    let mut why = vec![];
    if short_cpu > 0 {
        why.push(format!("{short_cpu} without enough free processors"));
    }
    if short_mem > 0 {
        why.push(format!("{short_mem} without enough free memory"));
    }
    if short_disk > 0 {
        why.push(format!("{short_disk} with under 2 GB of disk"));
    }
    if no_gpu > 0 {
        why.push(format!("{no_gpu} without a GPU"));
    }
    Err(format!("no member can take the job: {}", why.join(", ")))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quota {
    pub max_jobs: usize,
    pub max_cpu_m: u32,
    pub max_mem_mb: u32,
    pub max_timeout_s: u32,
}

impl Default for Quota {
    fn default() -> Quota {
        Quota { max_jobs: 1, max_cpu_m: 4000, max_mem_mb: 8192, max_timeout_s: 3600 }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The person on this computer is asked.
    Card,
    Refuse(String),
}

/// The worker's rules for an offer: the accept-work switch, the quota, and then a card, always.
pub fn judge(spec: &JobSpec, q: &Quota, active: usize, accept: Accept, _trusted: bool) -> Verdict {
    if accept == Accept::Never {
        return Verdict::Refuse("this computer accepts no work from other members".into());
    }
    if active >= q.max_jobs {
        return Verdict::Refuse(format!("this computer already has {active} job(s) from other members (the limit is {})", q.max_jobs));
    }
    if spec.cpu_m > q.max_cpu_m {
        return Verdict::Refuse(format!("the job wants {} thousandths of a processor; this computer gives a job at most {}", spec.cpu_m, q.max_cpu_m));
    }
    if spec.mem_mb > q.max_mem_mb {
        return Verdict::Refuse(format!("the job wants {} MB of memory; this computer gives a job at most {}", spec.mem_mb, q.max_mem_mb));
    }
    if spec.timeout_s > q.max_timeout_s {
        return Verdict::Refuse(format!("the job may run {} s; this computer allows at most {} s of time", spec.timeout_s, q.max_timeout_s));
    }
    Verdict::Card
}

/// Where an init container fetches the job's source bundle from, and the image it runs (D-FLEET-5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceFetch {
    /// An image with `sh`, `wget`, `sha256sum` and `git`; set by the person who runs the worker, never invented here.
    pub image: String,
    /// The one-shot address of the bundle (carries the job's own token).
    pub url: String,
}

/// The Job a worker creates in its own developer namespace.
pub fn manifest(spec: &JobSpec, namespace: &str, from: &str) -> Value {
    manifest_with_source(spec, namespace, from, None)
}

/// The same Job; with `fetch` (and a digest in the spec) an init container fetches the bundle, checks its digest and clones it into an `emptyDir` at `/src`
/// that the job container mounts and starts in. No host path is mounted and nothing outlives the pod.
pub fn manifest_with_source(spec: &JobSpec, namespace: &str, from: &str, fetch: Option<&SourceFetch>) -> Value {
    let mut limits = json!({"cpu": format!("{}m", spec.cpu_m), "memory": format!("{}Mi", spec.mem_mb)});
    if spec.gpu {
        limits["nvidia.com/gpu"] = json!(1);
    }
    let hard = json!({"allowPrivilegeEscalation": false, "capabilities": {"drop": ["ALL"]}, "seccompProfile": {"type": "RuntimeDefault"}});
    let mut m = json!({
        "apiVersion": "batch/v1",
        "kind": "Job",
        "metadata": {"name": format!("fleet-{}", &spec.id[..12]), "namespace": namespace, "labels": {"iyakki.fleet/job": spec.id[..12].to_string()}, "annotations": {"iyakki.fleet/from": from, "iyakki.fleet/kind": spec.kind}},
        "spec": {
            "backoffLimit": 0,
            "activeDeadlineSeconds": spec.timeout_s,
            "ttlSecondsAfterFinished": 3600,
            "template": {"spec": {
                "restartPolicy": "Never",
                "securityContext": {"runAsUser": 10001, "runAsGroup": 10001, "fsGroup": 10001},
                "containers": [{
                    "name": "job",
                    "image": spec.image,
                    "command": spec.command,
                    "resources": {"requests": limits.clone(), "limits": limits},
                    "securityContext": hard.clone(),
                }],
            }},
        },
    });
    if let (Some(f), false) = (fetch, spec.source_sha256.is_empty()) {
        let pod = &mut m["spec"]["template"]["spec"];
        pod["volumes"] = json!([{"name": "src", "emptyDir": {}}]);
        pod["initContainers"] = json!([{
            "name": "fetch-source",
            "image": f.image,
            "command": crate::fleet_job_source::fetch_args(&f.url, &spec.source_sha256),
            "volumeMounts": [{"name": "src", "mountPath": "/src"}],
            "securityContext": hard,
        }]);
        pod["containers"][0]["volumeMounts"] = json!([{"name": "src", "mountPath": "/src"}]);
        pod["containers"][0]["workingDir"] = json!("/src");
    }
    m
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobResult {
    pub state: String,
    pub exit: Option<i32>,
    /// The end of the log (empty when withheld).
    pub log: String,
    pub log_len: u64,
    pub log_sha256: String,
    /// Why the log was not sent.
    pub withheld: Option<String>,
}

impl JobResult {
    pub fn from_run(state: &str, exit: Option<i32>, log: &str) -> JobResult {
        let log_sha256: String = Sha256::digest(log.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
        let leaks = crate::credguard::detect(log).is_some() || looks_secret(log);
        let (kept, withheld) = if leaks {
            (String::new(), Some("not sent: the log holds something that looks like a credential; read it on the worker".to_string()))
        } else {
            let mut start = log.len().saturating_sub(MAX_LOG);
            while !log.is_char_boundary(start) {
                start += 1;
            }
            (log[start..].to_string(), None)
        };
        JobResult { state: state.into(), exit, log: kept, log_len: log.len() as u64, log_sha256, withheld }
    }
}

impl std::fmt::Display for JobResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} (exit {:?}, log {} bytes)", self.state, self.exit, self.log_len)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunState {
    Running,
    Exited(i32),
    Failed(String),
}

/// Where a job really runs. The real one creates [`manifest`] in the developer namespace of this computer; a test gives a fake.
pub trait JobRunner: Send + Sync {
    fn caps(&self) -> Caps;
    /// Start the job; `from` is the fingerprint of the member that sent it. The handle names the run.
    fn start(&self, spec: &JobSpec, from: &str) -> Result<String, String>;
    fn poll(&self, handle: &str) -> RunState;
    fn log(&self, handle: &str) -> String;
    fn stop(&self, handle: &str);
}

/// A job waiting on, or running on, this computer.
#[derive(Clone, Debug)]
pub struct JobIn {
    pub spec: JobSpec,
    pub fleet: String,
    pub from: String,
    pub from_name: String,
    pub from_fp: String,
    /// `waiting`, `accepted`, `running`, `done`, `failed`, `declined`, `stopped`.
    pub state: String,
    pub handle: String,
    pub reported: String,
}

/// A job this computer sent.
#[derive(Clone, Debug)]
pub struct JobOut {
    pub spec: JobSpec,
    pub fleet: String,
    pub to: String,
    pub state: String,
    pub result: Option<JobResult>,
}

#[derive(Default)]
struct Book {
    inbox: Vec<JobIn>,
    outbox: Vec<JobOut>,
}

pub struct JobBook {
    hub: Arc<Hub>,
    runner: Arc<dyn JobRunner>,
    quota: Quota,
    namespace: String,
    book: Mutex<Book>,
}

fn active(b: &Book) -> usize {
    b.inbox.iter().filter(|j| matches!(j.state.as_str(), "waiting" | "accepted" | "running")).count()
}

impl JobBook {
    pub fn new(hub: Arc<Hub>, runner: Arc<dyn JobRunner>, quota: Quota, namespace: &str) -> Arc<JobBook> {
        Arc::new(JobBook { hub, runner, quota, namespace: namespace.to_string(), book: Mutex::new(Book::default()) })
    }

    /// Answer the members' `job` messages and let the hub's tools find this book.
    pub fn install(self: &Arc<Self>) {
        let me = Arc::downgrade(self);
        self.hub.set_job_handler(Arc::new(move |fleet, from, from_name, msg| match me.upgrade() {
            Some(b) => b.incoming(fleet, from, from_name, msg),
            None => Err("this computer takes no jobs right now".into()),
        }));
        self.hub.set_jobs(self.clone());
    }

    /// The namespace the worker creates jobs in (for the real runner and the words of the card).
    pub fn namespace(&self) -> &str {
        &self.namespace
    }

    fn incoming(&self, fleet: &str, from: &str, from_name: &str, msg: &Value) -> Result<Value, String> {
        match msg["op"].as_str().unwrap_or("") {
            "caps" => Ok(serde_json::to_value(self.runner.caps()).unwrap_or(Value::Null)),
            "offer" => {
                let spec: JobSpec = serde_json::from_value(msg["spec"].clone()).map_err(|e| format!("the job has fields this system does not accept: {e}"))?;
                spec.check()?;
                let fp = iyakki_shared::fleetview::fingerprint(from);
                let mut b = lock(&self.book);
                if b.inbox.iter().any(|j| j.spec.id == spec.id) {
                    return Err("that job is already here".into());
                }
                let trusted = self.hub.status().fleets.iter().flat_map(|f| f.members.iter()).any(|m| m.id == from && m.trusted);
                match judge(&spec, &self.quota, active(&b), self.hub.status().accept, trusted) {
                    Verdict::Refuse(why) => {
                        drop(b);
                        self.hub.audit_line("fleet.job.refused", &format!("from={fp} job={} {}", &spec.id[..8], why.split(';').next().unwrap_or("")));
                        Err(why)
                    }
                    Verdict::Card => {
                        self.hub.audit_line("fleet.job.offer", &format!("from={fp} job={} kind={} image={}", &spec.id[..8], spec.kind, spec.image));
                        b.inbox.push(JobIn { spec, fleet: fleet.to_string(), from: from.to_string(), from_name: from_name.to_string(), from_fp: fp, state: "waiting".into(), handle: String::new(), reported: String::new() });
                        drop(b);
                        Ok(json!({"state": "waiting"}))
                    }
                }
            }
            "report" => {
                let id = msg["id"].as_str().unwrap_or("");
                let state = msg["state"].as_str().unwrap_or("");
                if !matches!(state, "accepted" | "declined" | "running" | "done" | "failed" | "stopped") {
                    return Err("bad state".into());
                }
                let result: Option<JobResult> = serde_json::from_value(msg["result"].clone()).ok();
                let mut b = lock(&self.book);
                let Some(o) = b.outbox.iter_mut().find(|o| o.spec.id == id && o.to == from) else { return Err("no such job was sent to you".into()) };
                if matches!(o.state.as_str(), "done" | "failed" | "declined" | "stopped") {
                    return Ok(json!({"state": o.state}));
                }
                o.state = state.to_string();
                if result.is_some() {
                    o.result = result;
                }
                drop(b);
                if matches!(state, "done" | "failed" | "stopped") {
                    self.hub.audit_line("fleet.job.result", &format!("from={} job={} state={state}", iyakki_shared::fleetview::fingerprint(from), &id[..8.min(id.len())]));
                }
                Ok(json!({"state": state}))
            }
            _ => Err("a job message this system does not know".into()),
        }
    }

    // ------------------------------------------------------------------------------------------ the planner

    /// Ask a member what it can take now (read only).
    pub fn ask_caps(&self, fleet: &str, member: &str) -> Result<Caps, String> {
        let v = self.hub.job_call(fleet, member, &json!({"op": "caps"}))?;
        serde_json::from_value(v).map_err(|_| "the member's answer is not in the agreed form".to_string())
    }

    /// Offer a job to a member. The caller has asked the core. The answer is the state on the worker (`waiting`: its person decides).
    pub fn send(&self, fleet: &str, to: &str, spec: &JobSpec) -> Result<String, String> {
        spec.check()?;
        let fid = self.hub.fleet_id(fleet)?;
        let v = self.hub.job_call(&fid, to, &json!({"op": "offer", "spec": spec}))?;
        let state = v["state"].as_str().unwrap_or("waiting").to_string();
        let id = self.hub.status().fleets.iter().find(|f| f.id == fid).and_then(|f| f.members.iter().find(|m| m.id == to || m.name.eq_ignore_ascii_case(to) || m.fingerprint == to)).map(|m| m.id.clone()).unwrap_or_else(|| to.to_string());
        lock(&self.book).outbox.push(JobOut { spec: spec.clone(), fleet: fid, to: id, state: state.clone(), result: None });
        self.hub.audit_line("fleet.job.sent", &format!("job={} to={}", &spec.id[..8], iyakki_shared::fleetview::fingerprint(to)));
        Ok(state)
    }

    pub fn outbox(&self) -> Vec<JobOut> {
        lock(&self.book).outbox.clone()
    }

    // ------------------------------------------------------------------------------------------ the worker

    pub fn waiting(&self) -> Vec<JobIn> {
        lock(&self.book).inbox.iter().filter(|j| j.state == "waiting").cloned().collect()
    }

    pub fn all(&self) -> Vec<JobIn> {
        lock(&self.book).inbox.clone()
    }

    /// The answer of the person on this computer to the card of a job (the caller has asked the core). Accepting does not start it: the next
    /// [`JobBook::tick`] does, so the person's answer and the pod are two steps.
    pub fn decide(&self, id: &str, accept: bool) -> Result<String, String> {
        let (from, fleet, job) = {
            let mut b = lock(&self.book);
            let j = b.inbox.iter_mut().find(|j| j.state == "waiting" && (j.spec.id == id || j.spec.id.starts_with(id))).ok_or("no job waits for your answer")?;
            j.state = if accept { "accepted" } else { "declined" }.into();
            (j.from.clone(), j.fleet.clone(), j.spec.clone())
        };
        self.hub.audit_line(if accept { "fleet.job.accepted" } else { "fleet.job.declined" }, &format!("job={}", &job.id[..8]));
        let _ = self.hub.job_call(&fleet, &from, &json!({"op": "report", "id": job.id, "state": if accept { "accepted" } else { "declined" }}));
        Ok(if accept { format!("Accepted \"{}\". It starts in this computer's developer namespace {}.", job.title, self.namespace) } else { format!("Declined \"{}\".", job.title) })
    }

    fn report(&self, j: &JobIn, state: &str, result: Option<&JobResult>) {
        let _ = self.hub.job_call(&j.fleet, &j.from, &json!({"op": "report", "id": j.spec.id, "state": state, "result": result}));
    }

    /// One pass: stop what a member that left sent, start what was accepted, tell the planner how running jobs are doing and hand back what ended.
    pub fn tick(&self) -> Vec<String> {
        let mut out = vec![];
        let members: Vec<String> = self.hub.status().fleets.iter().flat_map(|f| f.members.iter().map(|m| m.id.clone())).collect();
        let jobs = self.all();
        for j in jobs {
            let set = |state: &str, handle: &str, reported: &str| {
                if let Some(x) = lock(&self.book).inbox.iter_mut().find(|x| x.spec.id == j.spec.id) {
                    x.state = state.into();
                    if !handle.is_empty() {
                        x.handle = handle.into();
                    }
                    if !reported.is_empty() {
                        x.reported = reported.into();
                    }
                }
            };
            let gone = !members.contains(&j.from);
            match j.state.as_str() {
                "waiting" | "accepted" | "running" if gone => {
                    if !j.handle.is_empty() {
                        self.runner.stop(&j.handle);
                    }
                    set("stopped", "", "");
                    self.hub.audit_line("fleet.job.stopped", &format!("job={} reason=member_left", &j.spec.id[..8]));
                    out.push(format!("stopped {}: the member that sent it left", &j.spec.id[..8]));
                }
                "accepted" => match self.runner.start(&j.spec, &j.from_fp) {
                    Ok(h) => {
                        set("running", &h, "");
                        self.hub.audit_line("fleet.job.start", &format!("job={} namespace={}", &j.spec.id[..8], self.namespace));
                        out.push(format!("started {}", &j.spec.id[..8]));
                    }
                    Err(e) => {
                        let r = JobResult::from_run("failed", None, &format!("could not start: {e}"));
                        set("failed", "", "failed");
                        self.report(&j, "failed", Some(&r));
                        out.push(format!("could not start {}: {e}", &j.spec.id[..8]));
                    }
                },
                "running" => match self.runner.poll(&j.handle) {
                    RunState::Running => {
                        if j.reported != "running" {
                            self.report(&j, "running", None);
                            set("running", "", "running");
                        }
                    }
                    RunState::Exited(code) => {
                        let state = if code == 0 { "done" } else { "failed" };
                        let r = JobResult::from_run(state, Some(code), &self.runner.log(&j.handle));
                        set(state, "", state);
                        self.report(&j, state, Some(&r));
                        self.hub.audit_line("fleet.job.end", &format!("job={} state={state}", &j.spec.id[..8]));
                        out.push(format!("job {} {state}", &j.spec.id[..8]));
                    }
                    RunState::Failed(why) => {
                        let r = JobResult::from_run("failed", None, &why);
                        set("failed", "", "failed");
                        self.report(&j, "failed", Some(&r));
                        out.push(format!("job {} failed: {why}", &j.spec.id[..8]));
                    }
                },
                _ => {}
            }
        }
        out
    }
}

#[cfg(test)]
#[path = "fleet_job_tests.rs"]
mod tests;
