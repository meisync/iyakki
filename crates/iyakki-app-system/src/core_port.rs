//! The core-backed SYSTEM port of the WASM tile (row F-SDK-2482): the app's [`SystemPort`] over the tile's one door, `call("system", method, json)`. The host checks the
//! manifest's capability (`system`) before a call reaches the core; the core reads the machine, decides what the signed-in person may see and stop (an ordinary person
//! gets no process list and only their own runs), checks the ownership again against the machine as it is now, and writes the audit lines. A host that does not know
//! the domain refuses each call and the port says so in words.
//!
//! The wire, one JSON object each way (a refusal is `{"error": "..."}` and is the sentence shown):
//!
//! * `snapshot` → the [`Snapshot`] as an object: `admin`, `cpu_now`, `cpus`, `history` (numbers), `mem_total`, `mem_used`, `swap_total`, `swap_used`, `zram`,
//!   `load` (three numbers), `uptime_s`, `temp` (or null), `scheduler`, `disks` (`label`, `free`, `total`), `net` and `disk_io` (two numbers), `mac` (or null), `host_name`,
//!   `about`, `gpu`, `sound`, `cluster` (`installed`, `state`, `line`, `failed_reason`, `data_bytes`, `disk_pct`, `restarts`, `last_restart_reason`, `checked_at`),
//!   `procs` (`pid`, `user`, `name`, `cpu`, `rss`, `service`, `protected`), `runs` (`id`, `user`, `prompt`, `started`, `pending`, `steps`, `tokens`, `last`),
//!   `wasm` (`id`, `user`, `entry`, `bytes`, `started`), `mine` (`pid`, `name`, `owner`, `what`, `net`, `protected`), `hardware`;
//! * `read_hardware` → `{"lines": [..]}`; `signal` `{"pid", "hard", "mine"}` → `{"message": "..."}`; `stop_run` `{"id"}` → `{"yes": true}`; `stop_all_runs` → `{"n": 2}`;
//! * `audit` `{"action", "subject"}`; `cluster_log` `{"lines"}` → `{"text": "..."}`; `ask_pod_busy` `{"namespace", "pod"}` → `{}`; `take_pod_busy` → `{"pod", "text"}` or `{}`;
//!   `copy` `{"text"}` → `{}`.

use iyakki_sdk_tile::kit::Source;
use iyakki_sdk_tile::ports::Shared;
use iyakki_ui_sdk::system::{ClusterHealth, DiskLine, LiveRun, MineLine, ProcLine, Snapshot, SystemPort, ThreadLine, WasmTask};
use serde_json::{json, Value};

/// The door refused or did not answer.
const UNAVAILABLE: &str = "The core did not answer the System call.";

pub struct CoreSystem<S: Source> {
    door: Shared<S>,
    /// Why the last hardware read failed (KI-12402).
    hw_err: Option<String>,
}

impl<S: Source> CoreSystem<S> {
    pub fn new(door: Shared<S>) -> CoreSystem<S> {
        CoreSystem { door, hw_err: None }
    }

    fn call(&mut self, method: &str, args: Value) -> Result<Value, String> {
        let v = self.door.call("system", method, &args).map_err(|_| UNAVAILABLE.to_string())?;
        match v.get("error").and_then(Value::as_str) {
            Some(e) => Err(e.to_string()),
            None => Ok(v),
        }
    }
}

fn text(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn opt_text(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::to_string)
}

fn u64_of(v: &Value, k: &str) -> u64 {
    v.get(k).and_then(Value::as_u64).unwrap_or(0)
}

fn i64_of(v: &Value, k: &str) -> i64 {
    v.get(k).and_then(Value::as_i64).unwrap_or(0)
}

fn f64_of(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}

fn flag(v: &Value, k: &str) -> bool {
    v.get(k).and_then(Value::as_bool).unwrap_or(false)
}

fn list(v: &Value, k: &str) -> Vec<Value> {
    v.get(k).and_then(Value::as_array).cloned().unwrap_or_default()
}

fn strings(v: &Value, k: &str) -> Vec<String> {
    list(v, k).iter().filter_map(|s| s.as_str().map(str::to_string)).collect()
}

fn pair(v: &Value, k: &str) -> (f64, f64) {
    let a = list(v, k);
    (a.first().and_then(Value::as_f64).unwrap_or(0.0), a.get(1).and_then(Value::as_f64).unwrap_or(0.0))
}

fn snapshot_of(v: &Value) -> Snapshot {
    let load = list(v, "load");
    let l = |i: usize| load.get(i).and_then(Value::as_f64).unwrap_or(0.0) as f32;
    let c = v.get("cluster").cloned().unwrap_or(Value::Null);
    Snapshot {
        admin: flag(v, "admin"),
        cpu_now: f64_of(v, "cpu_now") as f32,
        cpus: u64_of(v, "cpus").max(1) as usize,
        history: list(v, "history").iter().filter_map(|x| x.as_f64().map(|f| f as f32)).collect(),
        mem_total: u64_of(v, "mem_total"),
        mem_used: u64_of(v, "mem_used"),
        swap_total: u64_of(v, "swap_total"),
        swap_used: u64_of(v, "swap_used"),
        zram: text(v, "zram"),
        load: (l(0), l(1), l(2)),
        uptime_s: u64_of(v, "uptime_s"),
        temp: v.get("temp").and_then(Value::as_f64).map(|t| t as f32),
        scheduler: flag(v, "scheduler"),
        disks: list(v, "disks").iter().map(|d| DiskLine { label: text(d, "label"), free: u64_of(d, "free"), total: u64_of(d, "total") }).collect(),
        net: pair(v, "net"),
        disk_io: pair(v, "disk_io"),
        mac: opt_text(v, "mac"),
        host_name: text(v, "host_name"),
        about: text(v, "about"),
        gpu: strings(v, "gpu"),
        sound: text(v, "sound"),
        cluster: ClusterHealth {
            installed: flag(&c, "installed"),
            state: text(&c, "state"),
            line: text(&c, "line"),
            failed_reason: text(&c, "failed_reason"),
            data_bytes: c.get("data_bytes").and_then(Value::as_u64),
            disk_pct: c.get("disk_pct").and_then(Value::as_u64).map(|p| p.min(100) as u8),
            restarts: u64_of(&c, "restarts") as u32,
            last_restart_reason: text(&c, "last_restart_reason"),
            checked_at: i64_of(&c, "checked_at"),
        },
        procs: list(v, "procs").iter().map(|p| ProcLine { pid: u64_of(p, "pid") as u32, user: text(p, "user"), name: text(p, "name"), cpu: f64_of(p, "cpu") as f32, rss: u64_of(p, "rss"), service: text(p, "service"), protected: text(p, "protected"), io_read: f64_of(p, "io_read"), io_write: f64_of(p, "io_write") }).collect(),
        threads: list(v, "threads").iter().map(|t| ThreadLine { tid: u64_of(t, "tid") as u32, name: text(t, "name"), cpu: f64_of(t, "cpu") as f32 }).collect(),
        runs: list(v, "runs").iter().map(|r| LiveRun { id: text(r, "id"), user: text(r, "user"), prompt: text(r, "prompt"), started: i64_of(r, "started"), pending: u64_of(r, "pending") as usize, steps: u64_of(r, "steps") as usize, tokens: u64_of(r, "tokens"), last: text(r, "last") }).collect(),
        wasm: list(v, "wasm").iter().map(|w| WasmTask { id: u64_of(w, "id"), user: text(w, "user"), entry: text(w, "entry"), bytes: u64_of(w, "bytes") as usize, started: i64_of(w, "started") }).collect(),
        mine: list(v, "mine").iter().map(|m| MineLine { pid: u64_of(m, "pid") as u32, name: text(m, "name"), owner: text(m, "owner"), what: text(m, "what"), net: text(m, "net"), protected: text(m, "protected") }).collect(),
        hardware: strings(v, "hardware"),
    }
}

impl<S: Source> SystemPort for CoreSystem<S> {
    fn snapshot(&mut self) -> Snapshot {
        self.call("snapshot", json!({})).map(|v| snapshot_of(&v)).unwrap_or_else(|_| Snapshot::empty())
    }

    fn read_hardware(&mut self) -> Vec<String> {
        match self.call("read_hardware", json!({})) {
            Ok(v) => {
                self.hw_err = None;
                strings(&v, "lines")
            }
            Err(e) => {
                self.hw_err = Some(e.to_string());
                Vec::new()
            }
        }
    }

    fn hardware_empty_reason(&mut self) -> String {
        match &self.hw_err {
            Some(e) => format!("The core did not give the hardware facts: {e}. Press Read again."),
            None => "No hardware facts came back: the core gave none for this account. Press Read again; if it stays empty, run `iyakki dev info` from another computer to see the same facts.".into(),
        }
    }

    fn signal(&mut self, pid: u32, hard: bool, mine: bool) -> Result<String, String> {
        self.call("signal", json!({ "pid": pid, "hard": hard, "mine": mine })).map(|v| text(&v, "message"))
    }

    fn stop_run(&mut self, id: &str) -> bool {
        matches!(self.call("stop_run", json!({ "id": id })), Ok(v) if flag(&v, "yes"))
    }

    fn stop_all_runs(&mut self) -> usize {
        self.call("stop_all_runs", json!({})).map(|v| u64_of(&v, "n") as usize).unwrap_or(0)
    }

    fn audit(&mut self, action: &str, subject: &str) {
        let _ = self.call("audit", json!({ "action": action, "subject": subject }));
    }

    fn cluster_log(&mut self, lines: usize) -> Result<String, String> {
        self.call("cluster_log", json!({ "lines": lines })).map(|v| text(&v, "text"))
    }

    fn ask_pod_busy(&mut self, namespace: &str, pod: &str) -> Result<(), String> {
        self.call("ask_pod_busy", json!({ "namespace": namespace, "pod": pod })).map(|_| ())
    }

    fn take_pod_busy(&mut self) -> Option<(String, String)> {
        let v = self.call("take_pod_busy", json!({})).ok()?;
        let pod = opt_text(&v, "pod")?;
        Some((pod, text(&v, "text")))
    }

    fn copy(&mut self, text: &str) -> Result<(), String> {
        self.call("copy", json!({ "text": text })).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// A door that answers from a script and keeps what it was asked.
    struct Script(Rc<RefCell<Vec<String>>>, fn(&str, &Value) -> Result<Value, String>);

    impl Source for Script {
        fn call(&mut self, domain: &str, method: &str, json: &str) -> Result<String, String> {
            self.0.borrow_mut().push(format!("{domain}.{method} {json}"));
            let a: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
            (self.1)(method, &a).map(|v| v.to_string())
        }
    }

    fn port(f: fn(&str, &Value) -> Result<Value, String>) -> (CoreSystem<Script>, Rc<RefCell<Vec<String>>>) {
        let log = Rc::new(RefCell::new(Vec::new()));
        (CoreSystem::new(Shared::new(Script(log.clone(), f))), log)
    }

    fn the_core(m: &str, a: &Value) -> Result<Value, String> {
        Ok(match m {
            "snapshot" => json!({
                "admin": true, "cpu_now": 37.5, "cpus": 8, "history": [10.0, 20.5], "mem_total": 16000, "mem_used": 9000, "swap_total": 4000, "swap_used": 300,
                "zram": "2.1 GB held", "load": [1.25, 0.9, 0.5], "uptime_s": 90000, "temp": 61.0, "scheduler": true,
                "disks": [{ "label": "Data disk", "free": 120, "total": 500 }], "net": [125.0, 40.0], "disk_io": [2.0, 1.0], "mac": null,
                "host_name": "iyakki-30ed15", "about": "IYAKKI", "gpu": ["AMD Radeon"], "sound": "speakers",
                "cluster": { "installed": true, "state": "running", "line": "dev cluster running", "failed_reason": "", "data_bytes": 1000, "disk_pct": 41, "restarts": 2, "last_restart_reason": "update", "checked_at": 1800000000 },
                "procs": [{ "pid": 1, "user": "root", "name": "init", "cpu": 0.5, "rss": 4096, "service": "", "protected": "it is the system itself", "io_read": 10.0, "io_write": 177766.4 }],
                "threads": [{ "tid": 33, "name": "audio-out", "cpu": 92.0 }], "runs": [{ "id": "r1", "user": "ada", "prompt": "Summarise", "started": 5, "pending": 1, "steps": 7, "tokens": 1200, "last": "thinking" }],
                "wasm": [{ "id": 3, "user": "ada", "entry": "tile", "bytes": 2048, "started": 9 }],
                "mine": [{ "pid": 2201, "name": "python3", "owner": "ada", "what": "python3 build.py", "net": "2 connections", "protected": "" }],
                "hardware": ["00:00.0 host bridge"]
            }),
            "read_hardware" => json!({ "lines": ["00:00.0 host bridge", "00:02.0 vga"] }),
            "signal" if a["pid"] == 1 => json!({ "error": "Process 1 is the system itself and is never touched." }),
            "signal" => json!({ "message": format!("Asked process {} to stop.", a["pid"]) }),
            "stop_run" => json!({ "yes": a["id"] == "r1" }),
            "stop_all_runs" => json!({ "n": 2 }),
            "cluster_log" => json!({ "text": "line one\nline two" }),
            "take_pod_busy" => json!({ "pod": "web-0", "text": "busy with requests" }),
            _ => json!({}),
        })
    }

    #[test]
    fn the_machine_is_read_and_every_field_of_the_snapshot_reaches_the_app() {
        let (mut p, log) = port(the_core);
        let s = p.snapshot();
        assert!(s.admin && s.cpus == 8 && s.cpu_now == 37.5 && s.history == vec![10.0, 20.5]);
        assert_eq!((s.mem_total, s.mem_used, s.swap_used, s.uptime_s), (16000, 9000, 300, 90000));
        assert_eq!((s.load.0, s.load.2, s.temp, s.mac.clone()), (1.25, 0.5, Some(61.0), None));
        assert_eq!((s.disks[0].label.as_str(), s.disks[0].free, s.net, s.disk_io), ("Data disk", 120, (125.0, 40.0), (2.0, 1.0)));
        assert_eq!((s.cluster.state.as_str(), s.cluster.disk_pct, s.cluster.data_bytes, s.cluster.restarts, s.cluster.checked_at), ("running", Some(41), Some(1000), 2, 1_800_000_000));
        assert_eq!((s.procs[0].pid, s.procs[0].protected.as_str()), (1, "it is the system itself"));
        assert_eq!((s.procs[0].io_read, s.procs[0].io_write), (10.0, 177766.4), "the disk rates reach the app");
        assert_eq!((s.threads[0].name.as_str(), s.threads[0].cpu), ("audio-out", 92.0), "the core's busiest thread reaches the app");
        assert_eq!((s.runs[0].id.as_str(), s.runs[0].pending, s.runs[0].tokens), ("r1", 1, 1200));
        assert_eq!((s.wasm[0].id, s.wasm[0].bytes), (3, 2048));
        assert_eq!((s.mine[0].pid, s.mine[0].net.as_str()), (2201, "2 connections"));
        assert_eq!(s.hardware, ["00:00.0 host bridge"]);
        assert_eq!(p.read_hardware().len(), 2);
        assert!(log.borrow()[0].starts_with("system.snapshot"));
    }

    #[test]
    fn a_signal_a_run_and_the_log_go_to_the_core_and_its_refusals_are_the_sentences_shown() {
        let (mut p, log) = port(the_core);
        assert_eq!(p.signal(42, true, false).unwrap(), "Asked process 42 to stop.");
        assert_eq!(p.signal(1, false, false).unwrap_err(), "Process 1 is the system itself and is never touched.");
        assert!(log.borrow()[0].contains("\"hard\":true") && log.borrow()[0].contains("\"pid\":42"));
        assert!(p.stop_run("r1") && !p.stop_run("nope"));
        assert_eq!(p.stop_all_runs(), 2);
        assert_eq!(p.cluster_log(400).unwrap(), "line one\nline two");
        assert!(log.borrow().iter().any(|l| l.contains("\"lines\":400")));
        assert!(p.ask_pod_busy("default", "web-0").is_ok());
        assert_eq!(p.take_pod_busy(), Some(("web-0".to_string(), "busy with requests".to_string())));
        assert!(p.copy("x").is_ok());
        p.audit("system.stop", "42");
        assert!(log.borrow().last().unwrap().contains("system.audit") && log.borrow().last().unwrap().contains("system.stop"));
    }

    #[test]
    fn a_closed_door_gives_an_empty_machine_and_words_for_every_action() {
        let (mut p, _) = port(|_, _| Err("unknown domain".into()));
        let s = p.snapshot();
        assert!(!s.admin && s.procs.is_empty() && s.cpus == 1);
        assert!(p.read_hardware().is_empty());
        assert_eq!(p.signal(5, false, false).unwrap_err(), UNAVAILABLE);
        assert!(!p.stop_run("r1"));
        assert_eq!(p.stop_all_runs(), 0);
        assert_eq!(p.cluster_log(10).unwrap_err(), UNAVAILABLE);
        assert_eq!(p.ask_pod_busy("a", "b").unwrap_err(), UNAVAILABLE);
        assert!(p.take_pod_busy().is_none());
        assert_eq!(p.copy("x").unwrap_err(), UNAVAILABLE);
    }
}
