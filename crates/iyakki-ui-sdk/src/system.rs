//! The SYSTEM port: what an SDK app needs to show what the machine is doing, and nothing else. The app never reads `/proc`, a sensor, a disk or a socket and
//! never signals a process (the core rule): it is handed a [`SystemPort`], and the port is the core's. One [`SystemPort::snapshot`] gives everything a page
//! shows, already worked out (rates, percentages, the process rows with their owners), so the app only lays it out; the few actions (stop or kill one process,
//! stop one agent run or all, read the hardware page again) are their own calls and refuse in words.
//!
//! The agent runs, the WebAssembly tasks, the dev cluster's health and the memory facts are the facade's plain data, shared with the older SYSTEM tile.
//!
//! [`MemSystem`] is the in-memory port for tests and the browser preview. Clones share one state: a test keeps a handle, hands the other to the app and changes
//! what the "machine" says while the app runs. Every call is written to its log (`calls()`), every audit line to `audit()`.

use std::cell::RefCell;
use std::rc::Rc;

pub use iyakki_tile_api::system::{ClusterHealth, LiveRun, MemStats, WasmTask};

/// One process of the Processes page.
#[derive(Clone, Debug, PartialEq)]
pub struct ProcLine {
    pub pid: u32,
    pub user: String,
    pub name: String,
    /// Processor use in percent of one core.
    pub cpu: f32,
    /// Resident memory in bytes.
    pub rss: u64,
    /// The service it belongs to (a pod of the dev cluster), or empty.
    pub service: String,
    /// Why it cannot be stopped (process 1, the shell itself), or empty.
    pub protected: String,
    /// Bytes per second the process read from and wrote to a disk (the kernel's count in `/proc/PID/io`, read by the core), 0 when not known.
    pub io_read: f64,
    pub io_write: f64,
}

/// One thread of process 1 (the core): its name and its processor use in percent of one core.
#[derive(Clone, Debug, PartialEq)]
pub struct ThreadLine {
    pub tid: u32,
    pub name: String,
    pub cpu: f32,
}

/// A program started for a person (the Mine page).
#[derive(Clone, Debug, PartialEq)]
pub struct MineLine {
    pub pid: u32,
    pub name: String,
    pub owner: String,
    /// What the program was started as (the assistant's command, a terminal).
    pub what: String,
    /// Its network use in words ("2 connections, 1 listening"), or empty.
    pub net: String,
    pub protected: String,
}

/// One disk of the Overview.
#[derive(Clone, Debug, PartialEq)]
pub struct DiskLine {
    pub label: String,
    pub free: u64,
    pub total: u64,
}

/// Everything the pages show, read now.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    /// The signed-in person manages the system: sees every process and every run, may stop them.
    pub admin: bool,
    pub cpu_now: f32,
    pub cpus: usize,
    /// Processor use over the last samples, 0 to 100, oldest first.
    pub history: Vec<f32>,
    pub mem_total: u64,
    pub mem_used: u64,
    pub swap_total: u64,
    pub swap_used: u64,
    pub zram: String,
    pub load: (f32, f32, f32),
    pub uptime_s: u64,
    pub temp: Option<f32>,
    pub scheduler: bool,
    pub disks: Vec<DiskLine>,
    /// Bytes per second received and sent; read and written on the disks.
    pub net: (f64, f64),
    pub disk_io: (f64, f64),
    pub mac: Option<String>,
    pub host_name: String,
    pub about: String,
    pub gpu: Vec<String>,
    pub sound: String,
    pub cluster: ClusterHealth,
    pub procs: Vec<ProcLine>,
    /// The busiest threads of process 1 (the core itself), busiest first (administrators; at most 8).
    pub threads: Vec<ThreadLine>,
    pub runs: Vec<LiveRun>,
    pub wasm: Vec<WasmTask>,
    pub mine: Vec<MineLine>,
    /// The hardware page's lines (administrators); empty until asked for.
    pub hardware: Vec<String>,
}

impl Snapshot {
    /// A machine that has just started: nothing read yet.
    pub fn empty() -> Snapshot {
        Snapshot {
            admin: false,
            cpu_now: 0.0,
            cpus: 1,
            history: Vec::new(),
            mem_total: 0,
            mem_used: 0,
            swap_total: 0,
            swap_used: 0,
            zram: String::new(),
            load: (0.0, 0.0, 0.0),
            uptime_s: 0,
            temp: None,
            scheduler: false,
            disks: Vec::new(),
            net: (0.0, 0.0),
            disk_io: (0.0, 0.0),
            mac: None,
            host_name: String::new(),
            about: String::new(),
            gpu: Vec::new(),
            sound: String::new(),
            cluster: ClusterHealth::default(),
            procs: Vec::new(),
            threads: Vec::new(),
            runs: Vec::new(),
            wasm: Vec::new(),
            mine: Vec::new(),
            hardware: Vec::new(),
        }
    }
}

/// What the SYSTEM app asks of the rest of the system. The port knows who is signed in; the app never names a person.
pub trait SystemPort {
    /// Read the machine now and work out the rates since the last call. The app calls it about once a second.
    fn snapshot(&mut self) -> Snapshot;
    /// Read the hardware page (what the kernel found, PCI devices with their drivers, loaded drivers; administrators).
    fn read_hardware(&mut self) -> Vec<String>;
    /// KI-12402: why the last [`SystemPort::read_hardware`] gave no line, in words for the page (the core's refusal or silence, or that the person is not an
    /// administrator).
    fn hardware_empty_reason(&mut self) -> String {
        "No hardware facts came back: the core gave none for this account. Press Read again; if it stays empty, run `iyakki dev info` from another computer to see the same facts.".into()
    }
    /// Ask a process to stop (`hard` kills it); `mine` says it was chosen on the Mine page (the ownership is checked again against the machine as it is now).
    /// The sentence that says what happened, or why not.
    fn signal(&mut self, pid: u32, hard: bool, mine: bool) -> Result<String, String>;
    /// Stop one agent run; false when it was not found any more.
    fn stop_run(&mut self, id: &str) -> bool;
    /// Stop every run (the person's own, or everyone's for an administrator); how many were told to stop.
    fn stop_all_runs(&mut self) -> usize;
    /// One audit line of the signed-in person.
    fn audit(&mut self, action: &str, subject: &str);
    /// The end of the dev cluster's service log, at most `lines` lines (administrators). The sentence of the refusal when it cannot be read.
    fn cluster_log(&mut self, _lines: usize) -> Result<String, String> {
        Err("The dev cluster's log is not available here.".into())
    }
    /// Start reading "what is this pod busy with" (its recent log and usage figures) in the background; the answer comes from [`SystemPort::take_pod_busy`].
    fn ask_pod_busy(&mut self, _namespace: &str, _pod: &str) -> Result<(), String> {
        Err("What a pod is busy with cannot be read here.".into())
    }
    /// The finished answer of [`SystemPort::ask_pod_busy`]: the pod's name and the text; none while it is still being read.
    fn take_pod_busy(&mut self) -> Option<(String, String)> {
        None
    }
    /// Put a text on the person's clipboard (what a selection in the log window copies).
    fn copy(&mut self, _text: &str) -> Result<(), String> {
        Err("Copying is not available here.".into())
    }
}

/// A size in the pages' words ("1.5 GB").
pub fn human_bytes(b: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    const STEP: f64 = 1000.0;
    let (mut v, mut i) = (b as f64, 0);
    while v >= STEP && i < UNITS.len() - 1 {
        v /= STEP;
        i += 1;
    }
    if i == 0 {
        format!("{b} B")
    } else {
        format!("{v:.1} {}", UNITS[i])
    }
}

/// A time span in the pages' words ("3d 4h", "5m 10s").
pub fn human_duration(secs: u64) -> String {
    const DAY: u64 = 86_400;
    const HOUR: u64 = 3_600;
    const MINUTE: u64 = 60;
    let (d, h, m) = (secs / DAY, secs % DAY / HOUR, secs % HOUR / MINUTE);
    if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else if m > 0 {
        format!("{m}m {}s", secs % MINUTE)
    } else {
        format!("{secs}s")
    }
}

#[derive(Default)]
struct Mem {
    snap: Option<Snapshot>,
    calls: Vec<String>,
    audit: Vec<(String, String)>,
    refuse: Option<String>,
    hardware: Vec<String>,
    log: Option<String>,
    busy: Option<(String, String)>,
    busy_ready: bool,
    copied: Vec<String>,
}

/// The in-memory port.
#[derive(Clone)]
pub struct MemSystem(Rc<RefCell<Mem>>);

impl MemSystem {
    pub fn new(snap: Snapshot) -> MemSystem {
        MemSystem(Rc::new(RefCell::new(Mem { snap: Some(snap), ..Mem::default() })))
    }

    /// What the hardware page reads next (a test).
    pub fn set_hardware(&self, lines: Vec<String>) {
        self.0.borrow_mut().hardware = lines;
    }

    /// An administrator's machine: a busy processor, 12 processes, two agent runs, three programs of the person's own, a hardware page and a dev cluster.
    pub fn demo() -> MemSystem {
        let procs = (0..12u32)
            .map(|i| ProcLine {
                pid: 1 + i * 37,
                user: if i % 3 == 0 { "root".into() } else { "ada".into() },
                name: ["init", "iyakki-core", "iyakki-ui", "llama-server", "k3s", "pipewire", "sshd", "cron", "python3", "node", "ffmpeg", "bash"][i as usize].into(),
                cpu: 40.0 - i as f32 * 3.0,
                rss: 900_000_000 / (i as u64 + 1),
                service: if i == 4 { "default/k3s-0".into() } else { String::new() },
                protected: if i == 0 { "it is the system itself".into() } else { String::new() },
                io_read: 0.0,
                io_write: [0.0, 2_048.0, 0.0, 5_120.0, 173_600.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0][i as usize],
            })
            .collect();
        let snap = Snapshot {
            admin: true,
            cpu_now: 37.0,
            cpus: 8,
            history: (0..60).map(|i| 20.0 + (i % 7) as f32 * 9.0).collect(),
            mem_total: 16_000_000_000,
            mem_used: 9_400_000_000,
            swap_total: 4_000_000_000,
            swap_used: 300_000_000,
            zram: "compressed memory 2.1 GB held in 0.7 GB (3.0x)".into(),
            load: (1.25, 0.9, 0.7),
            uptime_s: 3 * 86_400 + 4 * 3_600,
            temp: Some(61.0),
            scheduler: true,
            disks: vec![DiskLine { label: "Data disk".into(), free: 120_000_000_000, total: 500_000_000_000 }, DiskLine { label: "System disk".into(), free: 8_000_000_000, total: 32_000_000_000 }],
            net: (125_000.0, 40_000.0),
            disk_io: (2_000_000.0, 500_000.0),
            mac: Some("MAC: aa:bb:cc:dd:ee:ff (private)".into()),
            host_name: "iyakki-30ed15".into(),
            about: "IYAKKI 0.1.0-alpha.11 on an installed image".into(),
            gpu: vec!["AMD Radeon Graphics (Raphael) · driver amdgpu".into()],
            sound: "sound plays on the built-in speakers".into(),
            cluster: ClusterHealth { installed: true, state: "running".into(), line: "dev cluster running, 6 pods".into(), disk_pct: Some(41), ..ClusterHealth::default() },
            procs,
            threads: vec![ThreadLine { tid: 33, name: "audio-out".into(), cpu: 92.0 }, ThreadLine { tid: 1, name: "main".into(), cpu: 3.0 }],
            runs: vec![
                LiveRun { id: "r1".into(), user: "ada".into(), prompt: "Summarise the audit log".into(), started: 0, pending: 1, steps: 7, tokens: 1200, last: "asked to read a file".into() },
                LiveRun { id: "r2".into(), user: "bob".into(), prompt: "Plan a trip".into(), started: 0, pending: 0, steps: 3, tokens: 300, last: "thinking".into() },
            ],
            wasm: vec![],
            mine: vec![
                MineLine { pid: 2201, name: "python3".into(), owner: "ada".into(), what: "python3 build.py".into(), net: "2 connections".into(), protected: String::new() },
                MineLine { pid: 2202, name: "ffmpeg".into(), owner: "ada".into(), what: "ffmpeg -i in.mp4 out.webm".into(), net: String::new(), protected: String::new() },
                MineLine { pid: 2203, name: "bash".into(), owner: "ada".into(), what: "a terminal".into(), net: String::new(), protected: "it is this shell".into() },
            ],
            hardware: Vec::new(),
        };
        let m = MemSystem::new(snap);
        m.0.borrow_mut().hardware = (0..30).map(|i| format!("00:{i:02x}.0 device {i}: driver drv{i}")).collect();
        m
    }

    /// A machine of an ordinary person: no processes, no hardware page, only their own runs.
    pub fn ordinary() -> MemSystem {
        let m = MemSystem::demo();
        m.change(|s| {
            s.admin = false;
            s.procs.clear();
            s.runs.retain(|r| r.user == "ada");
        });
        m
    }

    /// Change what the machine says (the next snapshot has it).
    pub fn change(&self, f: impl FnOnce(&mut Snapshot)) {
        if let Some(s) = self.0.borrow_mut().snap.as_mut() {
            f(s);
        }
    }

    /// The next signal is refused with this sentence.
    pub fn refuse(&self, why: Option<&str>) {
        self.0.borrow_mut().refuse = why.map(str::to_string);
    }

    /// What the dev cluster's log says (none: the log cannot be read).
    pub fn set_cluster_log(&self, text: Option<&str>) {
        self.0.borrow_mut().log = text.map(str::to_string);
    }

    /// The text the next "what is this pod busy with" will answer.
    pub fn set_pod_busy_text(&self, pod: &str, text: &str) {
        self.0.borrow_mut().busy = Some((pod.to_string(), text.to_string()));
    }

    /// What was put on the clipboard.
    pub fn copied(&self) -> Vec<String> {
        self.0.borrow().copied.clone()
    }

    pub fn calls(&self) -> Vec<String> {
        self.0.borrow().calls.clone()
    }

    pub fn audit(&self) -> Vec<(String, String)> {
        self.0.borrow().audit.clone()
    }
}

impl SystemPort for MemSystem {
    fn snapshot(&mut self) -> Snapshot {
        let mut m = self.0.borrow_mut();
        m.calls.push("snapshot".into());
        m.snap.clone().unwrap_or_else(Snapshot::empty)
    }

    fn read_hardware(&mut self) -> Vec<String> {
        let mut m = self.0.borrow_mut();
        m.calls.push("read_hardware".into());
        m.hardware.clone()
    }

    fn signal(&mut self, pid: u32, hard: bool, mine: bool) -> Result<String, String> {
        let mut m = self.0.borrow_mut();
        m.calls.push(format!("signal {pid} {} {}", if hard { "kill" } else { "stop" }, if mine { "mine" } else { "any" }));
        if let Some(e) = m.refuse.clone() {
            return Err(e);
        }
        if let Some(s) = m.snap.as_mut() {
            s.procs.retain(|p| p.pid != pid);
            s.mine.retain(|p| p.pid != pid);
        }
        Ok(format!("{} process {pid}.", if hard { "Killed" } else { "Asked to stop" }))
    }

    fn stop_run(&mut self, id: &str) -> bool {
        let mut m = self.0.borrow_mut();
        m.calls.push(format!("stop_run {id}"));
        match m.snap.as_mut() {
            Some(s) if s.runs.iter().any(|r| r.id == id) => {
                s.runs.retain(|r| r.id != id);
                true
            }
            _ => false,
        }
    }

    fn stop_all_runs(&mut self) -> usize {
        let mut m = self.0.borrow_mut();
        m.calls.push("stop_all_runs".into());
        match m.snap.as_mut() {
            Some(s) => std::mem::take(&mut s.runs).len(),
            None => 0,
        }
    }

    fn audit(&mut self, action: &str, subject: &str) {
        self.0.borrow_mut().audit.push((action.to_string(), subject.to_string()));
    }

    fn cluster_log(&mut self, lines: usize) -> Result<String, String> {
        let mut m = self.0.borrow_mut();
        m.calls.push(format!("cluster_log {lines}"));
        match m.log.clone() {
            Some(t) => {
                let all: Vec<&str> = t.lines().collect();
                Ok(all[all.len().saturating_sub(lines)..].join("\n"))
            }
            None => Err("The dev cluster is not running, so it has no log.".into()),
        }
    }

    fn ask_pod_busy(&mut self, namespace: &str, pod: &str) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        m.calls.push(format!("ask_pod_busy {namespace}/{pod}"));
        if let Some(e) = m.refuse.clone() {
            return Err(e);
        }
        m.busy_ready = true;
        if m.busy.is_none() {
            m.busy = Some((format!("{namespace}/{pod}"), format!("{pod} is idle")));
        }
        Ok(())
    }

    fn copy(&mut self, text: &str) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        m.copied.push(text.to_string());
        Ok(())
    }

    fn take_pod_busy(&mut self) -> Option<(String, String)> {
        let mut m = self.0.borrow_mut();
        if std::mem::take(&mut m.busy_ready) {
            m.busy.take()
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_for_sizes_and_spans_match_the_older_pages() {
        assert_eq!((human_bytes(999), human_bytes(1_500), human_bytes(2_100_000_000)), ("999 B".to_string(), "1.5 KB".to_string(), "2.1 GB".to_string()));
        assert_eq!((human_duration(5), human_duration(310), human_duration(3_700), human_duration(190_000)), ("5s".to_string(), "5m 10s".to_string(), "1h 1m".to_string(), "2d 4h".to_string()));
    }

    #[test]
    fn the_memory_machine_changes_what_it_says_and_stops_what_it_is_told_to() {
        let mut m = MemSystem::demo();
        assert_eq!(m.snapshot().procs.len(), 12);
        assert!(m.signal(38, false, false).unwrap().contains("Asked to stop"));
        assert_eq!(m.snapshot().procs.len(), 11);
        m.refuse(Some("not allowed"));
        assert_eq!(m.signal(75, true, false).unwrap_err(), "not allowed");
        assert!(m.stop_run("r1") && !m.stop_run("r1"));
        assert_eq!(m.stop_all_runs(), 1);
        m.change(|s| s.admin = false);
        assert!(!m.snapshot().admin);
    }
}
