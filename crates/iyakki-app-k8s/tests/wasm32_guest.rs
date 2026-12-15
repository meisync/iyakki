//! K8S built as a real WASM tile (src/guest.rs, `--features tile`) and run in the real sandbox through the tile host against a SCRIPTED core: the `k8s` domain is answered by this
//! file (the real domain file and its wire are tested in `iyakki-agent`, `webservice/tilek8s.rs`). The test builds the guest with the installed wasm32 target (offline) and says why
//! it skipped when that target is not installed. Nothing is asked of the core while the module is made; the clusters, the kinds and the table are read at the first heartbeat; a
//! host that does not serve the domain is said in words; a tile without the capability is refused before the core; nothing but reads is ever asked.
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
        None => (std::env::temp_dir().join(format!("iyakki-app-k8s-wasm-{}", std::process::id())), true),
    };
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .args(["build", "--release", "--lib", "--offline", "--target", "wasm32-unknown-unknown", "-p", "iyakki-app-k8s", "--features", "tile"])
        .env("CARGO_TARGET_DIR", &dir)
        .env_remove("RUSTFLAGS")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo starts");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let bytes = std::fs::read(dir.join("wasm32-unknown-unknown/release/iyakki_app_k8s.wasm")).expect("the wasm file");
    if own {
        let _ = std::fs::remove_dir_all(&dir);
    }
    Some(bytes)
}

/// A scripted core: one running cluster and a table of two pods, one of them failing; it keeps every call. With `serves` unset it answers nothing for `k8s`.
#[derive(Default)]
struct Core {
    log: Mutex<Vec<String>>,
    serves: bool,
}

impl ServiceBackend for Core {
    fn call(&self, d: &str, m: &str, j: &str) -> Result<String, String> {
        self.log.lock().unwrap().push(format!("{d}.{m} {j}"));
        let _: Value = serde_json::from_str(j).map_err(|_| "bad json".to_string())?;
        let ready = |v: Value| json!({"k": "ready", "v": v});
        let v = match (d, m) {
            ("dock", _) => json!({}),
            ("k8s", _) if !self.serves => json!({"error": "this machine does not serve the k8s page"}),
            ("k8s", "clusters") => json!({"clusters": [{"key": "local", "label": "This computer", "phrase": "this computer", "state": {"k": "running"}, "current": true}]}),
            ("k8s", "kinds") => json!({"kinds": [{"id": "pods", "label": "Pods", "namespaced": true}, {"id": "nodes", "label": "Nodes", "namespaced": false}]}),
            ("k8s", "view") => json!({"namespace": "", "kind": "pods"}),
            ("k8s", "namespaces") => json!({"rows": [{"name": "default", "phase": "Active", "pods": 2, "failing": 1}], "pods_known": true}),
            ("k8s", "table") => json!({
                "kind": "pods",
                "columns": [{"title": "Name", "weight": 2.0, "prio": 0}, {"title": "Status", "weight": 1.0, "prio": 1}],
                "rows": [
                    {"name": "web-1", "ns": "default", "cells": ["web-1", "Running"], "health": "good", "warn": false},
                    {"name": "api-2", "ns": "default", "cells": ["api-2", "CrashLoopBackOff"], "health": "bad", "warn": true}
                ],
                "count_line": "2 pods", "feed": {"k": "ready"}}),
            ("k8s", "detail") => json!({
                "summary": ready(json!([["Name", "web-1"], ["Node", "node-a"]])), "yaml": {"k": "idle"}, "events": {"k": "idle"}, "logs": {"k": "idle"},
                "containers": ["web"], "related": {"k": "idle"}, "instances": {"k": "idle"}, "revealed": false}),
            ("k8s", _) => json!({}),
            _ => return Err("no such call".into()),
        };
        Ok(v.to_string())
    }
}

/// What the table's screen needs of the host: more than a step of the default budgets (the same the browser host gives the K8S tile).
fn generous() -> Budgets {
    Budgets { init_fuel: 4_000_000_000, event_fuel: 4_000_000_000, frame_fuel: 4_000_000_000, wall: std::time::Duration::from_secs(20), max_memory: 64 * 1024 * 1024, max_host_calls: 100_000 }
}

fn runner(wasm: &[u8], core: &Arc<Core>, caps: &[&str]) -> TileRunner {
    let mut r = TileRunner::load(wasm, TileManifest::new("k8s", caps), generous(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
    r.init(1000, 700, 100, THEME).unwrap();
    r
}

fn texts(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect()
}

#[test]
fn k8s_as_a_real_wasm_tile_asks_nothing_while_the_module_is_made_reads_the_cluster_at_the_first_heartbeat_draws_the_table_and_only_reads() {
    let Some(wasm) = build_once() else { return };
    assert!(wasm.len() < 4_000_000, "the tile is {} bytes", wasm.len());
    let core = Arc::new(Core { serves: true, ..Core::default() });
    let mut w = runner(&wasm, &core, &["k8s", "dock"]);
    assert!(core.log.lock().unwrap().is_empty(), "nothing is asked while the module is made: {:?}", core.log.lock().unwrap());
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    let log = core.log.lock().unwrap().clone();
    for m in ["k8s.clusters", "k8s.kinds", "k8s.view", "k8s.table"] {
        assert!(log.iter().any(|l| l.starts_with(m)), "{m} in {log:?}");
    }
    let t = texts(&w.frame().unwrap());
    for want in ["web-1", "api-2", "CrashLoopBackOff"] {
        assert!(t.iter().any(|x| x.contains(want)), "{want} in {t:?}");
    }
    assert!(log.iter().all(|l| l.starts_with("dock.") || l.starts_with("k8s.")), "only the dock and the k8s domain were asked: {log:?}");
    for bad in ["run_change", "plan_change", "set_allow", "reveal", "start_forward", "terminal"] {
        assert!(!log.iter().any(|l| l.contains(&format!("k8s.{bad}"))), "a change is not asked by a read-only tile: {bad}");
    }
}

#[test]
fn k8s_as_a_real_wasm_tile_says_in_words_when_the_host_does_not_serve_the_domain() {
    let Some(wasm) = build_once() else { return };
    let core = Arc::new(Core::default());
    let mut w = runner(&wasm, &core, &["k8s", "dock"]);
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x.contains("does not serve")), "{t:?}");
}

#[test]
fn k8s_as_a_real_wasm_tile_without_the_capability_is_refused_before_the_core() {
    let Some(wasm) = build_once() else { return };
    let core = Arc::new(Core { serves: true, ..Core::default() });
    let mut w = runner(&wasm, &core, &["dock"]);
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    assert!(core.log.lock().unwrap().iter().all(|l| !l.starts_with("k8s.")), "the host forwarded nothing the manifest does not name: {:?}", core.log.lock().unwrap());
}
