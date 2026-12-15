//! INBOX built as a real WASM tile (src/guest.rs, `--features tile`) and run in the real sandbox through the tile host against a SCRIPTED core: the `inbox` domain is
//! answered by this file, not by the real core (the browser tile host has no `inbox` arm yet, row F-SDK-2485). The test builds the guest with the installed wasm32 target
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
        None => (std::env::temp_dir().join(format!("iyakki-app-inbox-wasm-{}", std::process::id())), true),
    };
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .args(["build", "--release", "--lib", "--offline", "--target", "wasm32-unknown-unknown", "-p", "iyakki-app-inbox", "--features", "tile"])
        .env("CARGO_TARGET_DIR", &dir)
        .env_remove("RUSTFLAGS")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo starts");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let bytes = std::fs::read(dir.join("wasm32-unknown-unknown/release/iyakki_app_inbox.wasm")).expect("the wasm file");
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
            ("inbox", "now") => json!({ "t": 1800000000 }),
            ("inbox", "is_admin") => json!({ "yes": false }),
            ("inbox", "notice") => json!({}),
            ("inbox", "notes") => json!({ "notes": [{ "id": "n1", "time": 1799999000, "kind": "warning", "title": "Disk almost full", "body": "3 GB left", "source": "system", "link": null, "read": false, "flagged": false, "snoozed_until": 0, "group": "", "count": 1, "plural": "", "items": [], "has_picture": false }] }),
            ("inbox", "tasks") => json!({ "tasks": [{ "id": "t1", "title": "Pay the invoice", "notes": "", "due": 1800086400, "priority": "high", "status": "pending", "created_by": "user", "created": 1800000000, "updated": 1800000000 }] }),
            ("inbox", "approvals") => json!({ "approvals": [{ "run_id": "r1", "user": "ada", "prompt": "Tidy", "call_id": "c1", "tool": "files_delete", "summary": "Delete 12 files", "detail": "", "risk": "high", "since": 1799999880 }] }),
            ("inbox", "secret_requests") => json!({ "requests": [] }),
            ("inbox", "browser_questions") => json!({ "questions": [] }),
            ("inbox", "level") => json!({ "level": "show" }),
            ("inbox", "show_time") => json!({ "text": "2027-01-15 08:00" }),
            _ => return Err("no such call".into()),
        };
        Ok(v.to_string())
    }
}

fn runner(wasm: &[u8], core: &Arc<Core>, w: i32, h: i32) -> TileRunner {
    let mut r = TileRunner::load(wasm, TileManifest::new("inbox", &["inbox", "dock"]), Budgets::default(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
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
fn inbox_as_a_real_wasm_tile_reads_the_inbox_at_the_first_heartbeat_and_draws_the_notes_the_tasks_and_the_approvals_it_got() {
    let Some(wasm) = build_once() else { return };
    assert!(wasm.len() < 4_000_000, "the tile is {} bytes", wasm.len());
    let core = Arc::new(Core::default());
    let mut w = runner(&wasm, &core, 800, 480);
    assert!(core.log.lock().unwrap().is_empty(), "nothing is asked while the module is made: {:?}", core.log.lock().unwrap());
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    assert!(asked(&core, "inbox.notes") && asked(&core, "inbox.tasks") && asked(&core, "inbox.approvals"), "{:?}", core.log.lock().unwrap());
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x.contains("Disk almost full")), "the note is drawn: {t:?}");
    // key 2: the tasks; key 3: the approvals
    w.event(&[Event::Key { code: 50, mods: 0, down: true }]).unwrap();
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x.contains("Pay the invoice")), "{t:?}");
    w.event(&[Event::Key { code: 51, mods: 0, down: true }]).unwrap();
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x.contains("Delete 12 files")), "{t:?}");
}
