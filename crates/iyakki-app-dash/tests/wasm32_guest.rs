//! DASH built as a real WASM tile (src/guest.rs, `--features tile`) and run in the real sandbox through the tile host against a SCRIPTED core: the `dash` domain is answered by
//! this file (the real domain file and its wire are tested in `iyakki-agent`, `webservice/tiledash.rs`). The test builds the guest with the installed wasm32 target (offline) and
//! says why it skipped when that target is not installed. Nothing is asked of the core while the module is made; the boards are read at the first heartbeat; opening a board draws
//! its panels; a host that does not serve the domain is said in words.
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
        None => (std::env::temp_dir().join(format!("iyakki-app-dash-wasm-{}", std::process::id())), true),
    };
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .args(["build", "--release", "--lib", "--offline", "--target", "wasm32-unknown-unknown", "-p", "iyakki-app-dash", "--features", "tile"])
        .env("CARGO_TARGET_DIR", &dir)
        .env_remove("RUSTFLAGS")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo starts");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let bytes = std::fs::read(dir.join("wasm32-unknown-unknown/release/iyakki_app_dash.wasm")).expect("the wasm file");
    if own {
        let _ = std::fs::remove_dir_all(&dir);
    }
    Some(bytes)
}

/// A scripted core: one board with a line panel, a stat and a table, three data sources; it keeps every call. With `serves` unset it answers nothing for `dash`.
#[derive(Default)]
struct Core {
    log: Mutex<Vec<String>>,
    serves: bool,
    open: Mutex<bool>,
}

impl ServiceBackend for Core {
    fn call(&self, d: &str, m: &str, j: &str) -> Result<String, String> {
        self.log.lock().unwrap().push(format!("{d}.{m} {j}"));
        let _: Value = serde_json::from_str(j).map_err(|_| "bad json".to_string())?;
        let v = match (d, m) {
            ("dock", _) => json!({}),
            ("dash", _) if !self.serves => json!({"error": "this machine does not serve the dash page"}),
            ("dash", "boards") => json!({"boards": [{"id": "home", "title": "Home lab", "panels": 3, "shared": false}]}),
            ("dash", "sources") => json!({"sources": [{"id": "prom", "name": "Metrics", "kind": "prometheus", "shared": false, "state": {"k": "ok"}}]}),
            ("dash", "open") => {
                *self.open.lock().unwrap() = true;
                json!({})
            }
            ("dash", "close") => {
                *self.open.lock().unwrap() = false;
                json!({})
            }
            ("dash", "board") if *self.open.lock().unwrap() => json!({"board": {
                "id": "home", "title": "Home lab", "description": "", "range": "1h",
                "panels": [
                    {"id": "cpu", "title": "CPU load", "visual": "line", "unit": "percent", "cell": [0, 0, 12, 6], "state": {"k": "ready"},
                     "body": {"k": "lines", "lines": [{"name": "user", "points": [[1000, 10.0], [2000, 30.0], [3000, 20.0]], "right": false}]}, "notes": [], "steps": []},
                    {"id": "up", "title": "Uptime", "visual": "stat", "unit": "seconds", "cell": [12, 0, 6, 3], "state": {"k": "ready"}, "body": {"k": "stat", "value": 86400.0, "caption": "days"}, "notes": [], "steps": [{"value": 0.0, "tone": "green"}]},
                    {"id": "slow", "title": "Slow query", "visual": "gauge", "unit": "none", "cell": [18, 0, 6, 3], "state": {"k": "failed", "why": "The data source did not answer."}, "body": {"k": "empty"}, "notes": [], "steps": []}
                ]}}),
            ("dash", "board") => json!({"board": null}),
            ("dash", _) => json!({}),
            _ => return Err("no such call".into()),
        };
        Ok(v.to_string())
    }
}

/// What the board's charts need of the host: more than a step of the default budgets (the same the browser host gives the DASH tile).
fn generous() -> Budgets {
    Budgets { init_fuel: 4_000_000_000, event_fuel: 4_000_000_000, frame_fuel: 4_000_000_000, wall: std::time::Duration::from_secs(20), max_memory: 64 * 1024 * 1024, max_host_calls: 100_000 }
}

fn runner(wasm: &[u8], core: &Arc<Core>, caps: &[&str]) -> TileRunner {
    let mut r = TileRunner::load(wasm, TileManifest::new("dash", caps), generous(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
    r.init(800, 600, 100, THEME).unwrap();
    r
}

fn texts(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect()
}

fn click_text(w: &mut TileRunner, label: &str) {
    let (x, y) = w
        .frame()
        .unwrap()
        .ops
        .iter()
        .find_map(|o| match o {
            Op::Text { x, y, text, .. } if text.contains(label) => Some((*x + 4, *y + 4)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no text {label} in {:?}", texts(&w.frame().unwrap())));
    w.event(&[Event::PointerDown { x, y, button: 0 }, Event::PointerUp { x, y, button: 0 }]).unwrap();
}

#[test]
fn dash_as_a_real_wasm_tile_asks_nothing_while_the_module_is_made_reads_the_boards_at_the_first_heartbeat_and_draws_an_opened_board() {
    let Some(wasm) = build_once() else { return };
    assert!(wasm.len() < 4_000_000, "the tile is {} bytes", wasm.len());
    let core = Arc::new(Core { serves: true, ..Core::default() });
    let mut w = runner(&wasm, &core, &["dash", "dock"]);
    assert!(core.log.lock().unwrap().is_empty(), "nothing is asked while the module is made: {:?}", core.log.lock().unwrap());
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    assert!(core.log.lock().unwrap().iter().any(|l| l.starts_with("dash.boards")), "{:?}", core.log.lock().unwrap());
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x.contains("Home lab")), "the board is listed: {t:?}");
    click_text(&mut w, "Home lab");
    w.event(&[Event::Tick { dt_ms: 600 }]).unwrap();
    w.event(&[Event::Tick { dt_ms: 600 }]).unwrap();
    let log = core.log.lock().unwrap().clone();
    assert!(log.iter().any(|l| l.starts_with("dash.open") && l.contains("home")), "{log:?}");
    assert!(log.iter().any(|l| l.starts_with("dash.board")), "{log:?}");
    let t = texts(&w.frame().unwrap());
    for want in ["CPU load", "Uptime", "Slow query"] {
        assert!(t.iter().any(|x| x.contains(want)), "{want} in {t:?}");
    }
    assert!(t.iter().any(|x| x.contains("did not answer")), "a failed panel says why: {t:?}");
    assert!(log.iter().all(|l| l.starts_with("dock.") || l.starts_with("dash.")), "only the dock and the dash domain were asked: {log:?}");
}

#[test]
fn dash_as_a_real_wasm_tile_says_in_words_when_the_host_does_not_serve_the_domain() {
    let Some(wasm) = build_once() else { return };
    let core = Arc::new(Core::default());
    let mut w = runner(&wasm, &core, &["dash", "dock"]);
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x.contains("does not serve")), "{t:?}");
}

#[test]
fn dash_as_a_real_wasm_tile_without_the_capability_is_refused_before_the_core() {
    let Some(wasm) = build_once() else { return };
    let core = Arc::new(Core { serves: true, ..Core::default() });
    let mut w = runner(&wasm, &core, &["dock"]);
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    assert!(core.log.lock().unwrap().iter().all(|l| !l.starts_with("dash.")), "the host forwarded nothing the manifest does not name: {:?}", core.log.lock().unwrap());
}

// F-SDK-9600: the assistant beside an open board runs over the tile's door: the Assistant button is offered and the conversation is opened through the core's `assistant` domain.
#[test]
fn dash_as_a_real_wasm_tile_offers_the_assistant_and_opens_its_conversation_through_the_assistant_domain() {
    let Some(wasm) = build_once() else { return };
    let core = Arc::new(Core { serves: true, ..Core::default() });
    let mut w = runner(&wasm, &core, &["dash", "assistant", "dock"]);
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    click_text(&mut w, "Home lab");
    w.event(&[Event::Tick { dt_ms: 600 }]).unwrap();
    w.event(&[Event::Tick { dt_ms: 600 }]).unwrap();
    assert!(texts(&w.frame().unwrap()).iter().any(|x| x == "Assistant"), "the button is offered once the host gave a port: {:?}", texts(&w.frame().unwrap()));
    assert!(core.log.lock().unwrap().iter().all(|l| !l.starts_with("assistant.")), "nothing is asked of the assistant before the person presses");
    click_text(&mut w, "Assistant");
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    // the conversation is opened when the person sends the first message (the core's own consent and limits are the port's business)
    // the person taps the question field (it takes the keys), types and sends
    let (fx, fy) = w
        .frame()
        .unwrap()
        .ops
        .iter()
        .find_map(|o| match o {
            Op::Access { role: iyakki_tile_abi::Role::Field, r, .. } => Some((r.x + 4, r.y + 4)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no question field in {:?}", texts(&w.frame().unwrap())));
    w.event(&[Event::PointerDown { x: fx, y: fy, button: 0 }, Event::PointerUp { x: fx, y: fy, button: 0 }]).unwrap();
    w.event(&[Event::TextInput { text: "hello".into() }]).unwrap();
    w.event(&[Event::Key { code: 13, mods: 0, down: true }]).unwrap();
    let _ = w.frame().unwrap();
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    let _ = w.frame().unwrap();
    let log = core.log.lock().unwrap().clone();
    assert!(log.iter().any(|l| l.starts_with("assistant.") && l.contains("dash")), "the conversation named dash is opened: {log:?}");
}
