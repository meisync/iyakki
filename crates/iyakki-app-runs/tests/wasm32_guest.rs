//! RUNS built as a real WASM tile (src/guest.rs, `--features tile`) and run in the real sandbox through the tile host against a SCRIPTED core: the `runs` domain is
//! answered by this file with the wire of the browser tile host's `runs` domain (`runs_call` in `iyakki-agent`, which the older RUNS tile reads too). The three
//! tests of the older tile's sandbox test (`iyakki-tile-runs`) are ported: the list and a run open, Approve and Stop as the person's own tap, and a tile without
//! the capability. The test builds the guest with the installed wasm32 target (offline) and says why it skipped when that target is not installed.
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
        None => (std::env::temp_dir().join(format!("iyakki-app-runs-wasm-{}", std::process::id())), true),
    };
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .args(["build", "--release", "--lib", "--offline", "--target", "wasm32-unknown-unknown", "-p", "iyakki-app-runs", "--features", "tile"])
        .env("CARGO_TARGET_DIR", &dir)
        .env_remove("RUSTFLAGS")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo starts");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let bytes = std::fs::read(dir.join("wasm32-unknown-unknown/release/iyakki_app_runs.wasm")).expect("the wasm file");
    if own {
        let _ = std::fs::remove_dir_all(&dir);
    }
    Some(bytes)
}

/// A scripted core: one run that goes on with a question waiting, one that is done. A decision or a stop is kept and shows in the next `get`.
struct Core {
    log: Mutex<Vec<String>>,
    /// the waiting question was answered
    answered: Mutex<Option<String>>,
    stopped: Mutex<bool>,
}

impl Core {
    fn new() -> Arc<Core> {
        Arc::new(Core { log: Mutex::new(Vec::new()), answered: Mutex::new(None), stopped: Mutex::new(false) })
    }
}

impl ServiceBackend for Core {
    fn call(&self, d: &str, m: &str, j: &str) -> Result<String, String> {
        self.log.lock().unwrap().push(format!("{d}.{m} {j}"));
        let a: Value = serde_json::from_str(j).map_err(|_| "bad json".to_string())?;
        let v = match (d, m) {
            ("dock", _) => json!({}),
            ("runs", "list") => {
                let status = if *self.stopped.lock().unwrap() { "stopped" } else { "running" };
                json!({ "runs": [{ "id": "r1", "status": status, "prompt": "Tidy the notes folder", "started": 1 }, { "id": "r2", "status": "completed", "prompt": "What is on my calendar", "started": 2 }] })
            }
            ("runs", "get") if a["id"] == "r1" => {
                let stopped = *self.stopped.lock().unwrap();
                let answered = self.answered.lock().unwrap().clone();
                let pending = if answered.is_some() || stopped { json!([]) } else { json!([{ "call": "c9", "tool": "run_command", "summary": "delete the old drafts" }]) };
                let mut lines = vec!["you: tidy my notes".to_string(), "tool list_files ok: 12 files".to_string()];
                if let Some(v) = answered {
                    lines.push(format!("you answered: {v}"));
                }
                json!({ "id": "r1", "status": if stopped { "stopped" } else { "running" }, "done": stopped, "lines": lines, "pending": pending })
            }
            ("runs", "get") => json!({ "id": "r2", "status": "completed", "done": true, "lines": ["you: what is on my calendar", "answer: three meetings"], "pending": [] }),
            ("runs", "decide") => {
                *self.answered.lock().unwrap() = Some(a["verdict"].as_str().unwrap_or("").to_string());
                json!({ "ok": true })
            }
            ("runs", "stop") => {
                *self.stopped.lock().unwrap() = true;
                json!({ "ok": true })
            }
            _ => return Err("that is not a runs call".into()),
        };
        Ok(v.to_string())
    }
}

fn runner(wasm: &[u8], core: &Arc<Core>, w: i32, h: i32) -> TileRunner {
    let mut r = TileRunner::load(wasm, TileManifest::new("runs", &["runs", "dock"]), Budgets::default(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
    r.init(w, h, 100, THEME).unwrap();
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
fn runs_as_a_real_wasm_tile_reads_the_list_at_the_first_heartbeat_and_opens_a_run_with_its_lines_and_its_waiting_question() {
    let Some(wasm) = build_once() else { return };
    assert!(wasm.len() < 4_000_000, "the tile is {} bytes", wasm.len());
    let core = Core::new();
    let mut w = runner(&wasm, &core, 800, 480);
    assert!(core.log.lock().unwrap().is_empty(), "nothing is asked while the module is made: {:?}", core.log.lock().unwrap());
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    assert_eq!(asked(&core, "runs.list"), 1, "{:?}", core.log.lock().unwrap());
    let t = texts(&w.frame().unwrap());
    for want in ["RUNS", "Tidy the notes folder", "What is on my calendar", "running"] {
        assert!(t.iter().any(|x| x.contains(want)), "{want} in {t:?}");
    }
    // Enter opens the chosen run: its lines and the waiting question with Approve and Deny
    w.event(&[Event::Key { code: 13, mods: 0, down: true }]).unwrap();
    assert_eq!(asked(&core, "runs.get"), 1, "{:?}", core.log.lock().unwrap());
    let t = texts(&w.frame().unwrap());
    for want in ["tool list_files ok: 12 files", "asks: delete the old drafts", "Approve", "Deny", "Stop"] {
        assert!(t.iter().any(|x| x.contains(want)), "{want} in {t:?}");
    }
}

#[test]
fn runs_as_a_real_wasm_tile_answers_a_question_and_stops_a_run_only_by_the_persons_own_tap_never_by_a_key() {
    let Some(wasm) = build_once() else { return };
    let core = Core::new();
    let mut w = runner(&wasm, &core, 800, 480);
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    w.event(&[Event::Key { code: 13, mods: 0, down: true }]).unwrap();
    // no key answers or stops: a, y, d, n, s all leave the core untouched
    for c in ['a', 'y', 'd', 'n', 's'] {
        w.event(&[Event::Key { code: c as u32, mods: 0, down: true }]).unwrap();
    }
    assert_eq!(asked(&core, "runs.decide") + asked(&core, "runs.stop"), 0, "{:?}", core.log.lock().unwrap());
    // the tap on Approve answers the first question once, with the run and the question named
    click_text(&mut w, "Approve");
    assert_eq!(asked(&core, "runs.decide"), 1);
    assert!(core.log.lock().unwrap().iter().any(|l| l.starts_with("runs.decide") && l.contains("\"run\":\"r1\"") && l.contains("\"call\":\"c9\"") && l.contains("\"verdict\":\"approve\"")), "{:?}", core.log.lock().unwrap());
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x.contains("you answered: approve")), "the run is read again after the answer: {t:?}");
    // the tap on Stop asks the run to stop
    click_text(&mut w, "Stop");
    assert_eq!(asked(&core, "runs.stop"), 1);
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x.contains("stopped")), "{t:?}");
}

#[test]
fn runs_as_a_real_wasm_tile_without_the_capability_is_refused_before_the_core_and_says_so() {
    let Some(wasm) = build_once() else { return };
    let core = Core::new();
    let mut r = TileRunner::load(&wasm, TileManifest::new("runs", &["dock"]), Budgets::default(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
    r.init(800, 480, 100, THEME).unwrap();
    r.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    assert_eq!(asked(&core, "runs."), 0, "the core was not reached: {:?}", core.log.lock().unwrap());
    let said = texts(&r.frame().unwrap()).join(" ");
    assert!(!said.is_empty(), "something is drawn");
}
