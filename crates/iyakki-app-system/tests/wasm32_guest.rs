//! SYSTEM built as a real WASM tile (src/guest.rs, `--features tile`) and run in the real sandbox through the tile host against a SCRIPTED core: the `system` domain is
//! answered by this file, not by the real core (the browser tile host has no `system` arm yet, row F-SDK-2483). The test builds the guest with the installed wasm32 target
//! (offline) and says why it skipped when that target is not installed.
use iyakki_tile_abi::{Color, DisplayList, Event, Op};
use iyakki_tile_host::{Budgets, ServiceBackend, TileManifest, TileRunner};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};

const THEME: Event = Event::Theme { dark: false, accent: Color(40, 110, 220, 255), background: Color(245, 245, 245, 255), foreground: Color(20, 20, 20, 255) };

fn target_installed() -> bool {
    let sysroot = Command::new("rustc").args(["--print", "sysroot"]).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    sysroot.is_some_and(|s| PathBuf::from(s).join("lib/rustlib/wasm32-unknown-unknown/lib").is_dir())
}

/// The wasm module, built once per test program: tests run in parallel threads of one process, and each building into the same folder and then
/// removing it took the folder from the ones still building (gate 2026-12-15: "the wasm file: No such file").
fn build_once() -> Option<Vec<u8>> {
    static WASM: std::sync::OnceLock<Option<Vec<u8>>> = std::sync::OnceLock::new(); // flaky-ok: the module is built once per test program and only read afterwards
    WASM.get_or_init(build_once_inner).clone()
}

fn build_once_inner() -> Option<Vec<u8>> {
    if !target_installed() {
        eprintln!("skipped: the wasm32-unknown-unknown target is not installed");
        return None;
    }
    let (dir, own) = match std::env::var_os("CARGO_TARGET_DIR") {
        Some(d) => (PathBuf::from(d), false),
        None => (std::env::temp_dir().join(format!("iyakki-app-system-wasm-{}", std::process::id())), true),
    };
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .args(["build", "--release", "--lib", "--offline", "--target", "wasm32-unknown-unknown", "-p", "iyakki-app-system", "--features", "tile"])
        .env("CARGO_TARGET_DIR", &dir)
        .env_remove("RUSTFLAGS")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo starts");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let bytes = std::fs::read(dir.join("wasm32-unknown-unknown/release/iyakki_app_system.wasm")).expect("the wasm file");
    if own {
        let _ = std::fs::remove_dir_all(&dir);
    }
    Some(bytes)
}

#[derive(Default)]
struct Core {
    log: Mutex<Vec<String>>,
}

impl ServiceBackend for Core {
    fn call(&self, d: &str, m: &str, j: &str) -> Result<String, String> {
        self.log.lock().unwrap().push(format!("{d}.{m} {j}"));
        let a: Value = serde_json::from_str(j).map_err(|_| "bad json".to_string())?;
        let _ = &a;
        let v = match (d, m) {
            ("dock", _) => json!({}),
            ("system", "snapshot") => json!({
                "admin": true, "cpu_now": 37.5, "cpus": 8, "history": [10.0, 20.5], "mem_total": 16000000000u64, "mem_used": 9000000000u64, "swap_total": 4000000000u64, "swap_used": 300000000u64,
                "zram": "", "load": [1.25, 0.9, 0.5], "uptime_s": 90000, "temp": 61.0, "scheduler": true,
                "disks": [{ "label": "Data disk", "free": 120000000000u64, "total": 500000000000u64 }], "net": [125.0, 40.0], "disk_io": [2.0, 1.0], "mac": null,
                "host_name": "iyakki-30ed15", "about": "IYAKKI", "gpu": ["AMD Radeon"], "sound": "speakers",
                "cluster": { "installed": false, "state": "not installed", "line": "", "failed_reason": "", "data_bytes": null, "disk_pct": null, "restarts": 0, "last_restart_reason": "", "checked_at": 0 },
                "procs": [{ "pid": 1, "user": "root", "name": "init", "cpu": 0.5, "rss": 4096, "service": "", "protected": "it is the system itself" }, { "pid": 42, "user": "ada", "name": "llama-server", "cpu": 30.0, "rss": 900000000u64, "service": "", "protected": "" }],
                "runs": [], "wasm": [], "mine": [], "hardware": []
            }),
            _ => return Err("no such call".into()),
        };
        Ok(v.to_string())
    }
}

fn runner(wasm: &[u8], core: &Arc<Core>, w: i32, h: i32) -> TileRunner {
    let mut r = TileRunner::load(wasm, TileManifest::new("system", &["system", "dock"]), Budgets::default(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
    r.init(w, h, 100, THEME).unwrap();
    r
}

fn texts(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect()
}

fn asked(core: &Core, what: &str) -> bool {
    core.log.lock().unwrap().iter().any(|l| l.starts_with(what))
}

#[test]
fn system_as_a_real_wasm_tile_reads_the_machine_at_the_first_heartbeat_and_draws_the_pages_and_the_processes_it_got() {
    let Some(wasm) = build_once() else { return };
    assert!(wasm.len() < 4_000_000, "the tile is {} bytes", wasm.len());
    let core = Arc::new(Core::default());
    let mut w = runner(&wasm, &core, 800, 480);
    assert!(core.log.lock().unwrap().is_empty(), "nothing is asked while the module is made: {:?}", core.log.lock().unwrap());
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    assert!(asked(&core, "system.snapshot"), "{:?}", core.log.lock().unwrap());
    let t = texts(&w.frame().unwrap());
    for want in ["Overview", "Processes", "Agents", "Hardware", "Mine"] {
        assert!(t.iter().any(|x| x.contains(want)), "{want} in {t:?}: an administrator's pages appear after the first reading");
    }
    // key 2: the processes
    w.event(&[Event::Key { code: 50, mods: 0, down: true }]).unwrap();
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x.contains("llama-server")), "the process list is drawn: {t:?}");
}
