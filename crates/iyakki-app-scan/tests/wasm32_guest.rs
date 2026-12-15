//! NET SCAN built as a real WASM tile (src/guest.rs, `--features tile`) and run in the real sandbox through the tile host against a SCRIPTED core: the `scan` domain is answered
//! by this file (the real web service answers it in `iyakki-agent`, `tilescan.rs`). The test builds the guest with the installed wasm32 target (offline) and says why it
//! skipped when that target is not installed.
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
        None => (std::env::temp_dir().join(format!("iyakki-app-scan-wasm-{}", std::process::id())), true),
    };
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .args(["build", "--release", "--lib", "--offline", "--target", "wasm32-unknown-unknown", "-p", "iyakki-app-scan", "--features", "tile"])
        .env("CARGO_TARGET_DIR", &dir)
        .env_remove("RUSTFLAGS")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo starts");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let bytes = std::fs::read(dir.join("wasm32-unknown-unknown/release/iyakki_app_scan.wasm")).expect("the wasm file");
    if own {
        let _ = std::fs::remove_dir_all(&dir);
    }
    Some(bytes)
}

#[derive(Default)]
struct Core {
    log: Mutex<Vec<String>>,
    /// events handed out by the next `scan_poll`
    polled: Mutex<bool>,
}

impl ServiceBackend for Core {
    fn call(&self, d: &str, m: &str, j: &str) -> Result<String, String> {
        self.log.lock().unwrap().push(format!("{d}.{m} {j}"));
        let _: Value = serde_json::from_str(j).map_err(|_| "bad json".to_string())?;
        let v = match (d, m) {
            ("dock", _) => json!({}),
            ("scan", "subnets") => json!({ "subnets": [{ "iface": "eth0", "addr": "192.168.1.7", "prefix": 24 }] }),
            ("scan", "hosts_of") => json!({ "hosts": ["192.168.1.20", "192.168.1.21"] }),
            ("scan", "allows_host") | ("scan", "admin") => json!({ "yes": true }),
            ("scan", "scan_poll") => {
                let mut once = self.polled.lock().unwrap();
                if *once {
                    json!({ "events": [] })
                } else {
                    *once = true;
                    json!({ "events": [
                        { "started": { "hosts": 2, "ports": 40 } },
                        { "host": { "ip": "192.168.1.20", "mac": "aa:bb:cc:dd:ee:ff", "name": "studio", "services": [{ "port": 11434, "proto": "tcp", "kind": "Ollama", "name": "Ollama", "detail": "", "confidence": "high", "risk": null, "models": ["qwen3:8b"], "url": null }] } },
                        { "finished": { "hosts": 1, "services": 1, "cancelled": false } }
                    ] })
                }
            }
            _ => json!({}),
        };
        Ok(v.to_string())
    }
}

fn runner(wasm: &[u8], core: &Arc<Core>, w: i32, h: i32) -> TileRunner {
    let mut r = TileRunner::load(wasm, TileManifest::new("scan", &["scan", "dock"]), Budgets::default(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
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
fn scan_as_a_real_wasm_tile_reads_the_networks_at_the_first_heartbeat_scans_on_a_key_and_draws_the_machine_it_found() {
    let Some(wasm) = build_once() else { return };
    assert!(wasm.len() < 4_000_000, "the tile is {} bytes", wasm.len());
    let core = Arc::new(Core::default());
    let mut w = runner(&wasm, &core, 800, 480);
    assert!(core.log.lock().unwrap().is_empty(), "nothing is asked while the module is made: {:?}", core.log.lock().unwrap());
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    assert!(asked(&core, "scan.subnets") && asked(&core, "scan.hosts_of"), "{:?}", core.log.lock().unwrap());
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x.contains("eth0") && x.contains("192.168.1.0/24")), "the network is drawn: {t:?}");
    // key s: a scan of the chosen network
    w.event(&[Event::Key { code: 115, mods: 0, down: true }]).unwrap();
    for _ in 0..3 {
        w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    }
    {
        let log = core.log.lock().unwrap();
        assert!(log.iter().any(|l| l.starts_with("scan.scan_start") && l.contains("192.168.1.20")), "{log:?}");
        assert!(log.iter().any(|l| l.starts_with("scan.scan_poll")), "{log:?}");
    }
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x.contains("192.168.1.20") && x.contains("studio")), "the machine that was found is drawn: {t:?}");
}

#[test]
fn scan_as_a_real_wasm_tile_without_the_capability_is_refused_before_the_core() {
    let Some(wasm) = build_once() else { return };
    let core = Arc::new(Core::default());
    let mut r = TileRunner::load(&wasm, TileManifest::new("scan", &["dock"]), Budgets::default(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
    r.init(800, 480, 100, THEME).unwrap();
    r.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    r.event(&[Event::Key { code: 115, mods: 0, down: true }]).unwrap();
    assert!(!asked(&core, "scan."), "the core was not reached: {:?}", core.log.lock().unwrap());
}
