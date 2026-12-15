//! MESH built as a real WASM tile (src/guest.rs, `--features tile`) and run in the real sandbox through the tile host against a SCRIPTED core: the `mesh` domain is
//! answered by this file, not by the real core (the browser tile host has no `mesh` arm yet). The test builds the guest with the installed wasm32 target (offline) and
//! says why it skipped when that target is not installed.
use iyakki_tile_abi::{Color, DisplayList, Event, Op};
use iyakki_tile_host::{Budgets, ServiceBackend, TileManifest, TileRunner};
use serde_json::{json, Value};
use std::collections::BTreeMap;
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
        None => (std::env::temp_dir().join(format!("iyakki-app-mesh-wasm-{}", std::process::id())), true),
    };
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .args(["build", "--release", "--lib", "--offline", "--target", "wasm32-unknown-unknown", "-p", "iyakki-app-mesh", "--features", "tile"])
        .env("CARGO_TARGET_DIR", &dir)
        .env_remove("RUSTFLAGS")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo starts");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let bytes = std::fs::read(dir.join("wasm32-unknown-unknown/release/iyakki_app_mesh.wasm")).expect("the wasm file");
    if own {
        let _ = std::fs::remove_dir_all(&dir);
    }
    Some(bytes)
}

/// A scripted cluster: two services, one node, a small key/value store; the person is an administrator with no token yet.
#[derive(Default)]
struct Core {
    log: Mutex<Vec<String>>,
    kv: Mutex<BTreeMap<String, String>>,
}

impl ServiceBackend for Core {
    fn call(&self, d: &str, m: &str, j: &str) -> Result<String, String> {
        self.log.lock().unwrap().push(format!("{d}.{m} {j}"));
        let a: Value = serde_json::from_str(j).map_err(|_| "bad json".to_string())?;
        let s = |k: &str| a[k].as_str().unwrap_or("").to_string();
        let v = match (d, m) {
            ("dock", _) => json!({}),
            ("mesh", "address") => json!({ "address": "http://consul.local:8500" }),
            ("mesh", "can_configure") => json!({ "yes": true }),
            ("mesh", "has_token") => json!({ "yes": false }),
            ("mesh", "audit") => json!({}),
            ("mesh", "ask") => {
                let ans = match s("kind").as_str() {
                    "cluster" => json!({ "kind": "cluster", "ok": { "leader": "10.0.0.1:8300", "peers": ["10.0.0.1:8300"], "version": "1.18.0", "datacenter": "dc1" } }),
                    "services" => json!({ "kind": "services", "ok": [{ "name": "web", "tags": ["v1"] }, { "name": "api", "tags": [] }] }),
                    "nodes" => json!({ "kind": "nodes", "ok": [{ "name": "n1", "address": "10.0.0.5" }] }),
                    "keys" => {
                        let kv = self.kv.lock().unwrap();
                        json!({ "kind": "keys", "name": s("key"), "ok": kv.keys().cloned().collect::<Vec<_>>() })
                    }
                    "put" => {
                        self.kv.lock().unwrap().insert(s("key"), s("value"));
                        json!({ "kind": "changed", "name": format!("Saved {}", s("key")), "ok": true })
                    }
                    "delete" => {
                        self.kv.lock().unwrap().remove(&s("key"));
                        json!({ "kind": "changed", "name": format!("Deleted {}", s("key")), "ok": true })
                    }
                    _ => return Ok(json!({ "error": "That request is not known." }).to_string()),
                };
                json!({ "answer": ans })
            }
            _ => return Err("no such call".into()),
        };
        Ok(v.to_string())
    }
}

fn runner(wasm: &[u8], core: &Arc<Core>, w: i32, h: i32) -> TileRunner {
    let mut r = TileRunner::load(wasm, TileManifest::new("mesh", &["mesh", "dock"]), Budgets::default(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
    r.init(w, h, 100, THEME).unwrap();
    r
}

fn texts(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect()
}

#[test]
fn mesh_as_a_real_wasm_tile_asks_the_core_at_the_first_heartbeat_and_draws_the_services_nodes_and_keys_it_got() {
    let Some(wasm) = build_once() else { return };
    assert!(wasm.len() < 4_000_000, "the tile is {} bytes", wasm.len());
    let core = Arc::new(Core::default());
    let mut w = runner(&wasm, &core, 800, 480);
    assert!(core.log.lock().unwrap().is_empty(), "nothing is asked while the module is made: {:?}", core.log.lock().unwrap());
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    {
        let log = core.log.lock().unwrap();
        assert!(log.iter().any(|l| l.starts_with("mesh.address")), "{log:?}");
        assert!(log.iter().any(|l| l.starts_with("mesh.ask") && l.contains("\"services\"")), "{log:?}");
    }
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    let t = texts(&w.frame().unwrap());
    for want in ["Services", "Nodes", "Key/Value", "Setup", "web", "api"] {
        assert!(t.iter().any(|x| x.contains(want)), "{want} in {t:?}");
    }
    // key 2: the nodes
    w.event(&[Event::Key { code: 50, mods: 0, down: true }]).unwrap();
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    assert!(core.log.lock().unwrap().iter().any(|l| l.starts_with("mesh.ask") && l.contains("\"nodes\"")));
    assert!(texts(&w.frame().unwrap()).iter().any(|x| x.contains("n1")));
}
