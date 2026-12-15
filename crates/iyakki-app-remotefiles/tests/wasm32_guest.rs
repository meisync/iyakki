//! REMOTE FILES built as a real WASM tile (src/guest.rs, `--features tile`) and run in the real sandbox through the tile host against a SCRIPTED core: the `remote` domain is
//! answered by this file (the real web service answers it in `iyakki-agent`, `tileremote.rs`). The test builds the guest with the installed wasm32 target (offline) and
//! says why it skipped when that target is not installed.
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
        None => (std::env::temp_dir().join(format!("iyakki-app-remotefiles-wasm-{}", std::process::id())), true),
    };
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .args(["build", "--release", "--lib", "--offline", "--target", "wasm32-unknown-unknown", "-p", "iyakki-app-remotefiles", "--features", "tile"])
        .env("CARGO_TARGET_DIR", &dir)
        .env_remove("RUSTFLAGS")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo starts");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let bytes = std::fs::read(dir.join("wasm32-unknown-unknown/release/iyakki_app_remotefiles.wasm")).expect("the wasm file");
    if own {
        let _ = std::fs::remove_dir_all(&dir);
    }
    Some(bytes)
}

#[derive(Default)]
struct Core {
    log: Mutex<Vec<String>>,
    jobs: Mutex<Vec<Value>>,
}

impl ServiceBackend for Core {
    fn call(&self, d: &str, m: &str, j: &str) -> Result<String, String> {
        self.log.lock().unwrap().push(format!("{d}.{m} {j}"));
        let a: Value = serde_json::from_str(j).map_err(|_| "bad json".to_string())?;
        let v = match (d, m) {
            ("dock", _) => json!({}),
            ("home", "list") => json!({ "entries": [] }),
            ("remote", "connections") => json!({ "conns": [{ "name": "office", "host": "files.example.net", "port": 22, "user": "ada", "proto": "Sftp", "auth": "Password", "key": "", "plain_ok": false, "has_password": true }] }),
            ("remote", "key_names") => json!({ "names": [] }),
            ("remote", "transfers") => json!({ "transfers": [] }),
            ("remote", "download_dir") => json!({ "dir": "Downloads" }),
            ("remote", "submit") => {
                let mut jobs = self.jobs.lock().unwrap();
                jobs.push(a["job"].clone());
                json!({ "ticket": jobs.len() })
            }
            ("remote", "take") => {
                let jobs = self.jobs.lock().unwrap();
                let job = jobs.get(a["ticket"].as_u64().unwrap_or(0) as usize - 1).cloned().unwrap_or(Value::Null);
                if job.get("Open").is_some() {
                    json!({ "result": { "Opened": { "Ready": 5 } } })
                } else if job.get("List").is_some() {
                    json!({ "result": { "Listing": ["/", [{ "name": "reports", "is_dir": true, "is_link": false, "size": 0, "modified": 0, "perms": "" }, { "name": "notes.txt", "is_dir": false, "is_link": false, "size": 12, "modified": 0, "perms": "" }]] } })
                } else {
                    json!({ "result": null })
                }
            }
            _ => json!({}),
        };
        Ok(v.to_string())
    }
}

fn runner(wasm: &[u8], core: &Arc<Core>, w: i32, h: i32) -> TileRunner {
    let mut r = TileRunner::load(wasm, TileManifest::new("remote", &["remote", "home", "dock"]), Budgets::default(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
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
fn remote_as_a_real_wasm_tile_reads_the_saved_connections_at_the_first_heartbeat_opens_one_and_draws_the_folder_it_got() {
    let Some(wasm) = build_once() else { return };
    assert!(wasm.len() < 4_000_000, "the tile is {} bytes", wasm.len());
    let core = Arc::new(Core::default());
    let mut w = runner(&wasm, &core, 800, 480);
    assert!(core.log.lock().unwrap().is_empty(), "nothing is asked while the module is made: {:?}", core.log.lock().unwrap());
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    assert!(asked(&core, "remote.connections"), "{:?}", core.log.lock().unwrap());
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x.contains("office")), "the saved connection is drawn: {t:?}");
    // Enter on the first row opens it: a job to the core, then the answer is taken at the next heartbeats, then the folder is listed
    w.event(&[Event::Key { code: 13, mods: 0, down: true }]).unwrap();
    for _ in 0..4 {
        w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    }
    {
        let log = core.log.lock().unwrap();
        assert!(log.iter().any(|l| l.starts_with("remote.submit") && l.contains("\"Open\":\"office\"")), "{log:?}");
        assert!(log.iter().any(|l| l.starts_with("remote.take")), "{log:?}");
    }
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x.contains("reports")) && t.iter().any(|x| x.contains("notes.txt")), "the folder is drawn: {t:?}");
}

#[test]
fn remote_as_a_real_wasm_tile_without_the_capability_is_refused_before_the_core_and_the_screen_says_so() {
    let Some(wasm) = build_once() else { return };
    let core = Arc::new(Core::default());
    let mut r = TileRunner::load(&wasm, TileManifest::new("remote", &["dock"]), Budgets::default(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
    r.init(800, 480, 100, THEME).unwrap();
    r.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    assert!(!asked(&core, "remote."), "the core was not reached: {:?}", core.log.lock().unwrap());
    let t = texts(&r.frame().unwrap());
    assert!(!t.iter().any(|x| x.contains("office")), "{t:?}");
}
