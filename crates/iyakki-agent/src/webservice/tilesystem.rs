//! The `system` domain of the browser tile host (F-SDK-2483): what the SYSTEM tile (`iyakki-app-system`, the wire is written in its `core_port.rs`) asks of the
//! core, answered over the SDK's `SystemPort`. The real port is [`ServicesSystem`]: the core's host facts (processor, memory, load, heat, network and disk
//! counters, processes, signals) and the agent runs of the machine, for the signed-in person. An ordinary person gets no process list and only their own runs,
//! and the rights are checked again at the moment of a stop.
//!
//! F-SDK-2801 added the rest of the figures: the disks (free and total of the data and the system disk), the dev cluster's health and log and "what is this pod busy
//! with", the compressed-memory, graphics and sound lines, the machine's name and what it is, the programs started for the person (Mine), the hardware report and whether
//! the flow scheduler runs. Still empty in the tile: the pod table's service column and the WASM tasks (F-SDK-6006).

use super::tiledomain::{args, clean, flag, lock, num, text, TileDomain};
use iyakki_core_api::sysinfo::{self, CpuTimes, SysRoots};
use iyakki_core_api::devices::Disks;
use iyakki_core_api::{HostFacts, Os};
use iyakki_sec::policy::Policy;
use iyakki_ui_sdk::system::{ClusterHealth, DiskLine, LiveRun, MineLine, ProcLine, Snapshot, ThreadLine, SystemPort, WasmTask};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

fn pair(p: (f64, f64)) -> Value {
    json!([p.0, p.1])
}

/// The snapshot as the tile reads it.
pub fn snapshot_json(s: &Snapshot) -> Value {
    let c = &s.cluster;
    json!({
        "admin": s.admin, "cpu_now": s.cpu_now, "cpus": s.cpus, "history": s.history,
        "mem_total": s.mem_total, "mem_used": s.mem_used, "swap_total": s.swap_total, "swap_used": s.swap_used, "zram": s.zram,
        "load": [s.load.0, s.load.1, s.load.2], "uptime_s": s.uptime_s, "temp": s.temp, "scheduler": s.scheduler,
        "disks": s.disks.iter().map(|d| json!({ "label": d.label, "free": d.free, "total": d.total })).collect::<Vec<_>>(),
        "net": pair(s.net), "disk_io": pair(s.disk_io), "mac": s.mac, "host_name": s.host_name, "about": s.about, "gpu": s.gpu, "sound": s.sound,
        "cluster": json!({
            "installed": c.installed, "state": c.state, "line": c.line, "failed_reason": c.failed_reason, "data_bytes": c.data_bytes, "disk_pct": c.disk_pct,
            "restarts": c.restarts, "last_restart_reason": c.last_restart_reason, "checked_at": c.checked_at,
        }),
        "procs": s.procs.iter().map(|p| json!({ "pid": p.pid, "user": p.user, "name": p.name, "cpu": p.cpu, "rss": p.rss, "service": p.service, "protected": p.protected, "io_read": p.io_read, "io_write": p.io_write })).collect::<Vec<_>>(),
        "threads": s.threads.iter().map(|t| json!({ "tid": t.tid, "name": t.name, "cpu": t.cpu })).collect::<Vec<_>>(),
        "runs": s.runs.iter().map(|r| json!({ "id": r.id, "user": r.user, "prompt": r.prompt, "started": r.started, "pending": r.pending, "steps": r.steps, "tokens": r.tokens, "last": r.last })).collect::<Vec<_>>(),
        "wasm": s.wasm.iter().map(|w| json!({ "id": w.id, "user": w.user, "entry": w.entry, "bytes": w.bytes, "started": w.started })).collect::<Vec<_>>(),
        "mine": s.mine.iter().map(|m| json!({ "pid": m.pid, "name": m.name, "owner": m.owner, "what": m.what, "net": m.net, "protected": m.protected })).collect::<Vec<_>>(),
        "hardware": s.hardware,
    })
}

/// Run one call of the tile on a port; the text is the JSON `CoreSystem` decodes.
pub fn call_on(port: &mut dyn SystemPort, audit: &dyn Fn(&str, &str), method: &str, json: &str) -> Result<String, String> {
    let a = args(json)?;
    Ok(match method {
        "snapshot" => snapshot_json(&port.snapshot()).to_string(),
        "read_hardware" => json!({ "lines": port.read_hardware() }).to_string(),
        "signal" => match port.signal(num(&a, "pid") as u32, flag(&a, "hard"), flag(&a, "mine")) {
            Ok(m) => json!({ "message": m }).to_string(),
            Err(e) => json!({ "error": e }).to_string(),
        },
        "stop_run" => json!({ "yes": port.stop_run(text(&a, "id")) }).to_string(),
        "stop_all_runs" => json!({ "n": port.stop_all_runs() }).to_string(),
        "audit" => {
            audit(&clean(text(&a, "action")), &clean(text(&a, "subject")));
            json!({}).to_string()
        }
        "cluster_log" => match port.cluster_log(num(&a, "lines").clamp(1, 2000) as usize) {
            Ok(t) => json!({ "text": t }).to_string(),
            Err(e) => json!({ "error": e }).to_string(),
        },
        "ask_pod_busy" => match port.ask_pod_busy(text(&a, "namespace"), text(&a, "pod")) {
            Ok(()) => json!({}).to_string(),
            Err(e) => json!({ "error": e }).to_string(),
        },
        "take_pod_busy" => match port.take_pod_busy() {
            Some((pod, t)) => json!({ "pod": pod, "text": t }).to_string(),
            None => json!({}).to_string(),
        },
        "copy" => match port.copy(text(&a, "text")) {
            Ok(()) => json!({}).to_string(),
            Err(e) => json!({ "error": e }).to_string(),
        },
        _ => return Err("unknown method".into()),
    })
}

/// One person's SYSTEM domain over a port.
pub struct SystemDomain(Mutex<Box<dyn SystemPort + Send>>);

impl SystemDomain {
    pub fn new(port: Box<dyn SystemPort + Send>) -> SystemDomain {
        SystemDomain(Mutex::new(port))
    }
}

impl TileDomain for SystemDomain {
    fn call(&self, method: &str, json: &str, audit: &dyn Fn(&str, &str)) -> Result<String, String> {
        call_on(&mut **lock(&self.0), audit, method, json)
    }
}

// ---- the real port ----

/// The machine's figures for one person, read through the core's host facts. The rates need two samples, so the port keeps the last one.
pub struct ServicesSystem {
    pub core: Arc<crate::corehandle::AgentCore>,
    pub runs: Arc<crate::runs::RunStore>,
    pub user: String,
    pub policy: Policy,
    pub audit: Arc<dyn Fn(&str, &str) + Send + Sync>,
    roots: SysRoots,
    last_cpu: Option<CpuTimes>,
    history: Vec<f32>,
    last_net: Option<(std::time::Instant, u64, u64)>,
    last_disk: Option<(std::time::Instant, u64, u64)>,
    last_ticks: HashMap<u32, (std::time::Instant, u64)>,
    /// The disk counters of every process at the last sample, and the rates between the last two (bytes per second, read and write).
    last_threads: Option<(std::time::Instant, Vec<sysinfo::ThreadUse>)>,
    threads: Vec<ThreadLine>,
    last_io: Option<(std::time::Instant, HashMap<u32, sysinfo::DiskUse>)>,
    proc_io: HashMap<u32, (f64, f64)>,
    net: (f64, f64),
    disk_io: (f64, f64),
    /// The machine's services (the dev cluster and its log) and the read-only facts of this computer (memory, hardware, disks).
    svc: Arc<crate::services::Services>,
    os: iyakki_core_local::LocalOs,
    /// "What is this pod busy with" is read on its own thread into this cache.
    busy: crate::sysprocs::PodCache,
}

const HISTORY: usize = 60;

impl ServicesSystem {
    #[cfg(test)]
    /// Read the kernel's figures from another place than `/proc` and `/sys` (a made-up machine of a test: the real process list of a busy build host
    /// holds other programs and other tests' claims).
    pub fn with_roots(mut self, roots: SysRoots) -> ServicesSystem {
        self.roots = roots;
        self
    }

    pub fn new(core: Arc<crate::corehandle::AgentCore>, svc: Arc<crate::services::Services>, runs: Arc<crate::runs::RunStore>, user: &str, policy: Policy, audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> ServicesSystem {
        ServicesSystem {
            core,
            runs,
            user: user.to_string(),
            policy,
            audit,
            roots: SysRoots::real(),
            last_cpu: None,
            history: vec![],
            last_net: None,
            last_disk: None,
            last_ticks: HashMap::new(),
            last_io: None,
            last_threads: None,
            threads: Vec::new(),
            proc_io: HashMap::new(),
            net: (0.0, 0.0),
            disk_io: (0.0, 0.0),
            svc,
            os: iyakki_core_local::LocalOs::system(),
            busy: crate::sysprocs::PodCache::new(),
        }
    }

    fn host(&self) -> &dyn HostFacts {
        iyakki_core_api::Core::host(&*self.core)
    }

    fn admin(&self) -> bool {
        self.policy.manage_settings
    }

    fn live(&self) -> Vec<iyakki_shared::runs::LiveRun> {
        self.runs.live().into_iter().filter(|r| self.admin() || r.user == self.user).collect()
    }
}

/// Compressed memory and memory stall in the words of the Overview page (the older tile's `memory_extra_line`).
fn memory_extra_line(m: &iyakki_core_api::memory::MemStats) -> String {
    let mut parts: Vec<String> = Vec::new();
    match &m.zram {
        Some(z) if z.disksize > 0 => parts.push(if z.compressed > 0 && z.orig > 0 {
            format!("zram {} {:.1}:1 ({} in {})", z.algorithm, z.orig as f64 / z.compressed as f64, sysinfo::human_bytes(z.orig), sysinfo::human_bytes(z.compressed))
        } else {
            format!("zram {} {} (empty)", z.algorithm, sysinfo::human_bytes(z.disksize))
        }),
        Some(_) => parts.push("zram off".into()),
        None => parts.push("no zram".into()),
    }
    if let Some([p10, _, _]) = m.pressure {
        parts.push(format!("stall {p10:.0}%"));
    }
    parts.join(" \u{b7} ")
}

/// One line per graphics card, as the Overview shows them: "AMD Radeon Graphics (Raphael) · driver amdgpu"; virtual display devices are left out.
fn gpu_summary(gpus: &[iyakki_shared::gpu::Gpu]) -> Vec<String> {
    gpus.iter()
        .filter(|g| !matches!(g.vendor, iyakki_shared::gpu::Vendor::Other(_)))
        .map(|g| {
            let name = if g.name.to_ascii_lowercase().contains(&g.vendor.name().to_ascii_lowercase()) { g.name.clone() } else { format!("{} {}", g.vendor.name(), g.name) };
            let driver = g.driver.clone().map(|d| format!("driver {d}")).unwrap_or_else(|| "no driver loaded".to_string());
            let mem = g.vram.filter(|v| *v > 0).map(|v| format!(" \u{b7} {}", sysinfo::human_bytes(v))).unwrap_or_default();
            format!("{name} \u{b7} {driver}{mem}")
        })
        .collect()
}

fn cluster_health(h: &iyakki_shared::k3sdev::Health) -> ClusterHealth {
    ClusterHealth { installed: h.installed, state: h.state.clone(), line: h.line(), failed_reason: h.failed_reason.clone(), data_bytes: h.data_bytes, disk_pct: h.disk_pct, restarts: h.restarts, last_restart_reason: h.last_restart_reason.clone(), checked_at: h.checked_at }
}

fn mine_line(o: &iyakki_agent_api::OwnedProc) -> MineLine {
    let n = &o.net;
    let mut net = Vec::new();
    if n.connections > 0 {
        net.push(format!("{} connection{}", n.connections, if n.connections == 1 { "" } else { "s" }));
    }
    if n.listening > 0 {
        net.push(format!("{} listening", n.listening));
    }
    if n.udp > 0 {
        net.push(format!("{} UDP", n.udp));
    }
    MineLine { pid: o.proc.pid, name: o.proc.name.clone(), owner: o.owner.clone(), what: o.what.clone(), net: net.join(", "), protected: sysinfo::protected(o.proc.pid).unwrap_or("").to_string() }
}

fn rate(prev: &mut Option<(std::time::Instant, u64, u64)>, now: (u64, u64), keep: &mut (f64, f64)) {
    let t = std::time::Instant::now();
    if let Some((t0, a, b)) = *prev {
        let dt = t.duration_since(t0).as_secs_f64();
        if dt >= 0.5 {
            *keep = (now.0.saturating_sub(a) as f64 / dt, now.1.saturating_sub(b) as f64 / dt);
            *prev = Some((t, now.0, now.1));
        }
    } else {
        *prev = Some((t, now.0, now.1));
    }
}

impl SystemPort for ServicesSystem {
    fn snapshot(&mut self) -> Snapshot {
        let admin = self.admin();
        let (cpu_now, cpus, mem, load, uptime, temp, rx_tx, rw, procs) = {
            let h = iyakki_core_api::Core::host(&*self.core);
            let times = h.cpu_times(&self.roots);
            let now = self.last_cpu.map(|p| sysinfo::cpu_percent(p, times));
            self.last_cpu = Some(times);
            (
                now,
                h.cpu_count(&self.roots),
                h.memory_of(&self.roots),
                h.load_average(&self.roots),
                h.uptime_of(&self.roots),
                h.hottest_temp(&self.roots),
                h.net_counters(&self.roots).iter().fold((0u64, 0u64), |a, n| (a.0 + n.rx, a.1 + n.tx)),
                h.disk_counters(&self.roots).iter().fold((0u64, 0u64), |a, d| (a.0 + d.read, a.1 + d.written)),
                if admin { h.processes(&self.roots) } else { Vec::new() },
            )
        };
        if let Some(c) = cpu_now {
            self.history.push(c);
            if self.history.len() > HISTORY {
                self.history.remove(0);
            }
        }
        let mut net = self.net;
        rate(&mut self.last_net, rx_tx, &mut net);
        self.net = net;
        let mut dio = self.disk_io;
        rate(&mut self.last_disk, rw, &mut dio);
        self.disk_io = dio;
        let t = std::time::Instant::now();
        if admin {
            // the kernel's per-process disk counters, read by the core (this program), never by the screen's program
            let pids: Vec<u32> = procs.iter().map(|p| p.pid).collect();
            let now_io = crate::sysinfo::disk_use(&self.roots, &pids);
            match &self.last_io {
                Some((t0, before)) if t.duration_since(*t0).as_secs_f32() >= 0.5 => {
                    self.proc_io = crate::sysinfo::io_rates(before, &now_io, t.duration_since(*t0).as_secs_f32());
                    self.last_io = Some((t, now_io));
                }
                Some(_) => {}
                None => self.last_io = Some((t, now_io)),
            }
        }
        if admin {
            // which thread of process 1 (the core) is busy: the answer to "the system itself uses a whole core"
            let now_t = crate::sysinfo::thread_use(&self.roots, 1);
            match &self.last_threads {
                Some((t0, before)) if t.duration_since(*t0).as_secs_f32() >= 0.5 => {
                    self.threads = crate::sysinfo::thread_rates(before, &now_t, t.duration_since(*t0).as_secs_f32()).into_iter().take(8).map(|(tid, name, cpu)| ThreadLine { tid, name, cpu }).collect();
                    self.last_threads = Some((t, now_t));
                }
                Some(_) => {}
                None => self.last_threads = Some((t, now_t)),
            }
        }
        let mut ticks = HashMap::new();
        let lines: Vec<ProcLine> = procs
            .iter()
            .map(|p| {
                let cpu = self.last_ticks.get(&p.pid).map(|(t0, k0)| {
                    let dt = t.duration_since(*t0).as_secs_f64().max(0.001);
                    (p.ticks.saturating_sub(*k0) as f64 / sysinfo::TICKS_PER_SEC as f64 / dt * 100.0) as f32
                });
                ticks.insert(p.pid, (t, p.ticks));
                ProcLine { pid: p.pid, user: p.user.clone(), name: p.name.clone(), cpu: cpu.unwrap_or(0.0), rss: p.rss, service: String::new(), protected: sysinfo::protected(p.pid).unwrap_or("").to_string(), io_read: self.proc_io.get(&p.pid).map_or(0.0, |x| x.0), io_write: self.proc_io.get(&p.pid).map_or(0.0, |x| x.1) }
            })
            .collect();
        self.last_ticks = ticks;
        Snapshot {
            admin,
            cpu_now: self.history.last().copied().unwrap_or(0.0),
            cpus,
            history: self.history.clone(),
            mem_total: mem.total,
            mem_used: mem.used(),
            swap_total: mem.swap_total,
            swap_used: mem.swap_total.saturating_sub(mem.swap_free),
            zram: memory_extra_line(&self.os.memory().stats()),
            load,
            uptime_s: uptime,
            temp,
            scheduler: iyakki_core_api::Core::flows_view(&*self.core).scheduler_running(&self.user),
            disks: [("Data disk", self.svc.dir().to_string_lossy().into_owned()), ("System disk", "/".to_string())]
                .into_iter()
                .filter_map(|(label, path)| self.os.space(&path).ok().map(|(free, total)| DiskLine { label: label.into(), free, total }))
                .collect(),
            net: self.net,
            disk_io: self.disk_io,
            mac: self.os.hardware().mac_summary(),
            host_name: iyakki_core_local::hostname::current(""),
            about: iyakki_shared::relinfo::machine_about().to_string(),
            gpu: gpu_summary(&iyakki_shared::gpu::detect(std::path::Path::new("/"))),
            sound: crate::audioout::summary_at(&self.roots.proc),
            cluster: cluster_health(&self.svc.k3sdev.health()),
            procs: lines,
            threads: if admin { self.threads.clone() } else { Vec::new() },
            runs: self.live().into_iter().map(|r| LiveRun { id: r.id, user: r.user, prompt: r.prompt, started: r.started, pending: r.pending, steps: r.steps, tokens: r.tokens, last: r.last }).collect(),
            wasm: Vec::<WasmTask>::new(),
            mine: crate::procowner::mine(&self.roots, &crate::procowner::claims(), &self.user, admin).iter().map(mine_line).collect(),
            hardware: Vec::new(),
        }
    }

    fn read_hardware(&mut self) -> Vec<String> {
        if !self.admin() {
            return Vec::new();
        }
        self.os.hardware().hardware_report()
    }

    fn signal(&mut self, pid: u32, hard: bool, mine: bool) -> Result<String, String> {
        if !mine && !self.admin() {
            return Err("only an administrator may stop any process".into());
        }
        if let Some(why) = sysinfo::protected(pid) {
            return Err(format!("process {pid} cannot be stopped: {why}"));
        }
        // from My programs the ownership is checked again against the machine as it is now
        if mine {
            let m = crate::procowner::stop(&self.roots, &crate::procowner::claims(), &self.user, self.admin(), pid, hard)?;
            (self.audit)(if hard { "system.kill" } else { "system.stop" }, &pid.to_string());
            return Ok(m);
        }
        self.host().signal(pid, hard)?;
        (self.audit)(if hard { "system.kill" } else { "system.stop" }, &pid.to_string());
        Ok(format!("{} process {pid}.", if hard { "Killed" } else { "Asked to stop" }))
    }

    fn stop_run(&mut self, id: &str) -> bool {
        // a person may stop only their own runs
        let own = self.runs.live().into_iter().find(|r| r.id == id).is_some_and(|r| self.admin() || r.user == self.user);
        own && self.runs.stop_live(id)
    }

    fn stop_all_runs(&mut self) -> usize {
        let user = self.user.clone();
        self.runs.stop_all_live(if self.admin() { None } else { Some(user.as_str()) })
    }

    fn audit(&mut self, action: &str, subject: &str) {
        (self.audit)(action, subject);
    }

    fn cluster_log(&mut self, lines: usize) -> Result<String, String> {
        if !self.admin() {
            return Err("only an administrator reads the dev cluster's log".into());
        }
        if self.svc.k3sdev.installed().is_none() {
            return Err("no dev cluster is installed".into());
        }
        Ok(self.svc.k3sdev.log_tail(lines))
    }

    fn ask_pod_busy(&mut self, namespace: &str, pod: &str) -> Result<(), String> {
        if !self.admin() {
            return Err("only an administrator reads what a pod is busy with".into());
        }
        if self.busy.asking() {
            return Err("an answer is still being read".into());
        }
        let kube: Arc<dyn iyakki_shared::kubectl::Kubectl> = iyakki_agent_api::DevCluster::kubectl_reader(self.svc.k3sdev.clone());
        self.busy.ask_busy(kube, namespace.to_string(), pod.to_string());
        Ok(())
    }

    fn take_pod_busy(&mut self) -> Option<(String, String)> {
        self.busy.take_answer()
    }

    fn copy(&mut self, text: &str) -> Result<(), String> {
        if super::tiles::clipboard_put(&self.user, text) {
            Ok(())
        } else {
            Err("the clipboard is full".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_ui_sdk::system::MemSystem;

    fn j(r: Result<String, String>) -> Value {
        serde_json::from_str(&r.unwrap()).unwrap()
    }

    #[test]
    fn every_field_of_the_snapshot_is_in_the_wire_the_tile_reads_and_a_signal_a_run_and_a_copy_reach_the_port() {
        let audit = |_: &str, _: &str| {};
        let mut m = MemSystem::demo();
        let s = j(call_on(&mut m, &audit, "snapshot", "{}"));
        for k in ["admin", "cpu_now", "cpus", "history", "mem_total", "mem_used", "swap_total", "swap_used", "zram", "load", "uptime_s", "temp", "scheduler", "disks", "net", "disk_io", "mac", "host_name", "about", "gpu", "sound", "cluster", "procs", "threads", "runs", "wasm", "mine", "hardware"] {
            assert!(s.get(k).is_some(), "{k} is in the snapshot: {s}");
        }
        assert_eq!(s["load"].as_array().unwrap().len(), 3);
        assert_eq!(s["net"].as_array().unwrap().len(), 2);
        assert!(s["procs"][0]["pid"].is_u64() && s["cluster"]["state"].is_string());
        assert!(s["procs"][0]["io_read"].is_f64() && s["procs"][0]["io_write"].is_f64(), "the disk rates of each process are in the wire: {}", s["procs"][0]);
        assert!(j(call_on(&mut m, &audit, "read_hardware", "{}"))["lines"].is_array());
        let sig = j(call_on(&mut m, &audit, "signal", r#"{"pid":4242,"hard":true,"mine":false}"#));
        assert!(sig.get("message").is_some() || sig.get("error").is_some(), "{sig}");
        assert!(m.calls().iter().any(|c| c.contains("4242")), "the signal reached the port: {:?}", m.calls());
        assert!(j(call_on(&mut m, &audit, "stop_run", r#"{"id":"nope"}"#))["yes"].is_boolean());
        assert!(j(call_on(&mut m, &audit, "stop_all_runs", "{}"))["n"].is_u64());
        assert!(j(call_on(&mut m, &audit, "take_pod_busy", "{}")).get("pod").is_none(), "nothing was asked");
        assert!(call_on(&mut m, &audit, "nope", "{}").is_err());
        assert!(call_on(&mut m, &audit, "snapshot", "not json").is_err());
    }

    #[test]
    fn the_audit_line_is_cleaned_before_it_is_written() {
        let lines = Arc::new(Mutex::new(Vec::<String>::new()));
        let l2 = lines.clone();
        let audit = move |a: &str, s: &str| l2.lock().unwrap().push(format!("{a}|{s}"));
        let mut m = MemSystem::demo();
        call_on(&mut m, &audit, "audit", &json!({ "action": "system.stop\nfake", "subject": "9".repeat(400) }).to_string()).unwrap();
        let l = lines.lock().unwrap();
        assert!(!l[0].contains('\n') && l[0].len() < 260, "{l:?}");
    }
}
