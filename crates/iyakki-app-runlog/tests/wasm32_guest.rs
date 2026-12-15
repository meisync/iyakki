//! The full RUNS screen built as a real WASM tile (src/guest.rs, `--features tile`) and run in the real sandbox through the tile host against a SCRIPTED core: the
//! `runlog` and `clipboard` domains are answered by this file with the wire of `core_port.rs` (the real web service answers it in `iyakki-agent`, `tilerunlog.rs`,
//! and proves the two together against the SDK's in-memory port). The test builds the guest with the installed wasm32 target (offline) and says why it skipped when
//! that target is not installed.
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
        None => (std::env::temp_dir().join(format!("iyakki-app-runlog-wasm-{}", std::process::id())), true),
    };
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .args(["build", "--release", "--lib", "--offline", "--target", "wasm32-unknown-unknown", "-p", "iyakki-app-runlog", "--features", "tile"])
        .env("CARGO_TARGET_DIR", &dir)
        .env_remove("RUSTFLAGS")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo starts");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let bytes = std::fs::read(dir.join("wasm32-unknown-unknown/release/iyakki_app_runlog.wasm")).expect("the wasm file");
    if own {
        let _ = std::fs::remove_dir_all(&dir);
    }
    Some(bytes)
}

/// A scripted core: two recorded runs (the first one the person's, with a model turn, a tool result and an answer), one running job with a log.
struct Core {
    log: Mutex<Vec<String>>,
    deleted: Mutex<Vec<String>>,
    copied: Mutex<Option<String>>,
}

impl Core {
    fn new() -> Arc<Core> {
        Arc::new(Core { log: Mutex::new(Vec::new()), deleted: Mutex::new(Vec::new()), copied: Mutex::new(None) })
    }
}

impl ServiceBackend for Core {
    fn call(&self, d: &str, m: &str, j: &str) -> Result<String, String> {
        self.log.lock().unwrap().push(format!("{d}.{m} {j}"));
        let a: Value = serde_json::from_str(j).map_err(|_| "bad json".to_string())?;
        let v = match (d, m) {
            ("dock", _) => json!({}),
            ("clipboard", "copy") => {
                *self.copied.lock().unwrap() = a["text"].as_str().map(str::to_string);
                json!({ "ok": true })
            }
            ("runlog", "list") => {
                let gone = self.deleted.lock().unwrap().clone();
                let all = [("r1", "Tidy the notes folder", 1_791_335_444u64), ("r2", "Summarise the quarterly report", 1_791_335_000)];
                json!({ "runs": all.iter().filter(|r| !gone.contains(&r.0.to_string())).map(|r| json!({ "id": r.0, "started": r.2, "prompt": r.1, "status": "completed", "tool_calls": 1, "task_id": null, "row": null, "agent": null })).collect::<Vec<_>>() })
            }
            ("runlog", "load") if a["id"] == "r1" => json!({
                "found": true,
                "log": { "id": "r1", "prompt": "Tidy the notes folder", "events": [
                    { "kind": "model", "text": "Reading.", "calls": [{ "name": "read_file", "args": "{\"path\":\"notes.txt\"}" }] },
                    { "kind": "decision", "name": "read_file", "approved": true, "by": "auto" },
                    { "kind": "tool_result", "name": "read_file", "ok": true, "text": "line one" },
                    { "kind": "final", "text": "I left the files alone." }
                ] },
                "integrity": { "ok": true }
            }),
            ("runlog", "load") => json!({ "found": false }),
            ("runlog", "delete") => {
                self.deleted.lock().unwrap().push(a["id"].as_str().unwrap_or("").to_string());
                json!({})
            }
            ("runlog", "jobs") => json!({ "jobs": [{ "id": "j1", "label": "Build the docs", "command": "make docs", "state": { "kind": "running" }, "started_ms": 940_000, "ended_ms": 0, "progress": 40.0, "last_line": "page 12 of 30", "last_active_ms": 999_000 }] }),
            ("runlog", "job_log_len") => json!({ "n": 42 }),
            ("runlog", "job_log") => json!({ "text": "page 1 of 30\npage 12 of 30" }),
            ("runlog", "stop_job") | ("runlog", "dismiss_job") => json!({}),
            ("runlog", "now_ms") => json!({ "t": 1_000_000 }),
            _ => return Err("no such call".into()),
        };
        Ok(v.to_string())
    }
}

/// What the screen needs of the host: more than a step of the default budgets (the browser host gives the full RUNS tile the same as the calendar).
fn generous() -> Budgets {
    Budgets { init_fuel: 4_000_000_000, event_fuel: 4_000_000_000, frame_fuel: 4_000_000_000, wall: std::time::Duration::from_secs(20), max_memory: 64 * 1024 * 1024, max_host_calls: 100_000 }
}

fn runner(wasm: &[u8], core: &Arc<Core>) -> TileRunner {
    let mut r = TileRunner::load(wasm, TileManifest::new("runlog", &["runlog", "clipboard", "dock"]), generous(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
    r.init(1000, 700, 100, THEME).unwrap();
    r
}

fn texts(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect()
}

fn asked(core: &Core, what: &str) -> usize {
    core.log.lock().unwrap().iter().filter(|l| l.starts_with(what)).count()
}

fn click_text(w: &mut TileRunner, label: &str) {
    let (x, y) = w
        .frame()
        .unwrap()
        .ops
        .iter()
        .find_map(|o| match o {
            Op::Text { x, y, text, .. } if text == label => Some((*x + 4, *y + 4)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no text {label}"));
    w.event(&[Event::PointerDown { x, y, button: 0 }, Event::PointerUp { x, y, button: 0 }]).unwrap();
}

#[test]
fn the_full_runs_screen_as_a_real_wasm_tile_reads_the_runs_at_the_first_heartbeat_and_draws_the_record_of_the_first() {
    let Some(wasm) = build_once() else { return };
    assert!(wasm.len() < 6_000_000, "the tile is {} bytes", wasm.len());
    let core = Core::new();
    let mut w = runner(&wasm, &core);
    assert_eq!(asked(&core, "runlog."), 0, "nothing is asked while the module is made: {:?}", core.log.lock().unwrap());
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    assert_eq!(asked(&core, "runlog.list"), 1, "{:?}", core.log.lock().unwrap());
    assert!(asked(&core, "runlog.load") >= 1, "the first run is opened: {:?}", core.log.lock().unwrap());
    let t = texts(&w.frame().unwrap());
    for want in ["Runs", "Jobs", "Tidy the no", "Summarise t", "I left the files alone."] {
        assert!(t.iter().any(|x| x.contains(want)), "{want} in {t:?}");
    }
    // the page keys reach the app (it asks for all keys): Page Down and Page Up change nothing in a short record, and nothing breaks
    w.event(&[Event::Key { code: 0x107, mods: 0, down: true }, Event::Key { code: 0x106, mods: 0, down: true }]).unwrap();
    w.frame().unwrap();
}

#[test]
fn the_full_runs_screen_as_a_real_wasm_tile_copies_the_transcript_through_the_clipboard_domain_and_deletes_after_the_question() {
    let Some(wasm) = build_once() else { return };
    let core = Core::new();
    let mut w = runner(&wasm, &core);
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    click_text(&mut w, "Copy transcript");
    assert!(core.copied.lock().unwrap().as_deref().is_some_and(|t| t.contains("You: Tidy the notes folder") && t.contains("Answer: I left the files alone.")), "{:?}", core.copied.lock().unwrap());
    // Delete asks first: nothing is deleted until the person says yes
    w.event(&[Event::Key { code: 100, mods: 0, down: true }]).unwrap();
    assert_eq!(asked(&core, "runlog.delete"), 0, "the question comes first: {:?}", core.log.lock().unwrap());
    w.event(&[Event::Key { code: 121, mods: 0, down: true }]).unwrap();
    assert_eq!(asked(&core, "runlog.delete"), 1, "{:?}", core.log.lock().unwrap());
    assert_eq!(core.deleted.lock().unwrap().clone(), vec!["r1".to_string()]);
}

#[test]
fn the_full_runs_screen_as_a_real_wasm_tile_shows_the_detached_jobs_and_their_log() {
    let Some(wasm) = build_once() else { return };
    let core = Core::new();
    let mut w = runner(&wasm, &core);
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    w.event(&[Event::Key { code: 106, mods: 0, down: true }]).unwrap();
    assert!(asked(&core, "runlog.jobs") >= 1, "{:?}", core.log.lock().unwrap());
    let t = texts(&w.frame().unwrap());
    for want in ["Build the docs", "page 12 of 30"] {
        assert!(t.iter().any(|x| x.contains(want)), "{want} in {t:?}");
    }
    // Enter opens the log of the job under the cursor
    w.event(&[Event::Key { code: 13, mods: 0, down: true }]).unwrap();
    assert!(asked(&core, "runlog.job_log") >= 1, "{:?}", core.log.lock().unwrap());
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x.contains("page 12 of 30")), "{t:?}");
}

#[test]
fn the_full_runs_screen_as_a_real_wasm_tile_without_the_capability_is_refused_before_the_core() {
    let Some(wasm) = build_once() else { return };
    let core = Core::new();
    let mut r = TileRunner::load(&wasm, TileManifest::new("runlog", &["dock"]), generous(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
    r.init(1000, 700, 100, THEME).unwrap();
    r.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    assert_eq!(asked(&core, "runlog."), 0, "the core was not reached: {:?}", core.log.lock().unwrap());
    r.frame().unwrap();
}
