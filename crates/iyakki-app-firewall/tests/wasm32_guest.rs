//! FIREWALL built as a real WASM tile (src/guest.rs, `--features tile`) and run in the real sandbox through the tile host against a SCRIPTED core: the `firewall`
//! domain is answered by this file (the real web service answers it in `iyakki-agent`, `tilefirewall.rs`). The test builds the guest with the installed wasm32
//! target (offline) and says why it skipped when that target is not installed.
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
        None => (std::env::temp_dir().join(format!("iyakki-app-firewall-wasm-{}", std::process::id())), true),
    };
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .args(["build", "--release", "--lib", "--offline", "--target", "wasm32-unknown-unknown", "-p", "iyakki-app-firewall", "--features", "tile"])
        .env("CARGO_TARGET_DIR", &dir)
        .env_remove("RUSTFLAGS")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo starts");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let bytes = std::fs::read(dir.join("wasm32-unknown-unknown/release/iyakki_app_firewall.wasm")).expect("the wasm file");
    if own {
        let _ = std::fs::remove_dir_all(&dir);
    }
    Some(bytes)
}

/// A scripted core. `pending`: a change waits for Keep or Undo and the countdown loses ten seconds at every read; otherwise the firewall is on with two rules
/// and a bad news line.
struct Core {
    log: Mutex<Vec<String>>,
    pending: bool,
    reads: Mutex<i64>,
}

impl Core {
    fn new(pending: bool) -> Arc<Core> {
        Arc::new(Core { log: Mutex::new(Vec::new()), pending, reads: Mutex::new(0) })
    }
}

impl ServiceBackend for Core {
    fn call(&self, d: &str, m: &str, j: &str) -> Result<String, String> {
        self.log.lock().unwrap().push(format!("{d}.{m} {j}"));
        let _: Value = serde_json::from_str(j).map_err(|_| "bad json".to_string())?;
        let v = match (d, m) {
            ("firewall", "facts") => {
                let n = {
                    let mut r = self.reads.lock().unwrap();
                    *r += 1;
                    *r
                };
                if self.pending {
                    json!({ "status": { "kind": "pending", "secs_left": 70 - 10 * n }, "open_rules": 1, "outgoing": null, "last_error": null, "warnings": [], "blocked_recent": 0 })
                } else {
                    json!({ "status": { "kind": "on" }, "open_rules": 2, "outgoing": { "block_by_default": true, "rules": 3, "forwards": 0, "port_forwards": 1 }, "last_error": null, "warnings": ["Port 22 is open to every network."], "blocked_recent": 7 })
                }
            }
            ("firewall", "open_rules") => json!({}),
            ("dock", _) => json!({}),
            _ => return Err("no such call".into()),
        };
        Ok(v.to_string())
    }
}

fn runner(wasm: &[u8], core: &Arc<Core>, w: i32, h: i32) -> TileRunner {
    let mut r = TileRunner::load(wasm, TileManifest::new("firewall", &["firewall", "dock", "appevents:firewall.changed"]), Budgets::default(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
    r.init(w, h, 100, THEME).unwrap();
    r
}

fn texts(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect()
}

fn count(core: &Core, what: &str) -> usize {
    core.log.lock().unwrap().iter().filter(|l| l.starts_with(what)).count()
}

#[test]
fn firewall_as_a_real_wasm_tile_asks_nothing_while_the_module_is_made_reads_at_the_first_heartbeat_and_draws_the_words() {
    let Some(wasm) = build_once() else { return };
    assert!(wasm.len() < 4_000_000, "the tile is {} bytes", wasm.len());
    let core = Core::new(false);
    let mut w = runner(&wasm, &core, 800, 480);
    assert!(core.log.lock().unwrap().is_empty(), "nothing is asked while the module is made: {:?}", core.log.lock().unwrap());
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    assert_eq!(count(&core, "firewall.facts"), 1, "{:?}", core.log.lock().unwrap());
    let said = texts(&w.frame().unwrap()).join(" ");
    for want in ["Open the rules", "Read again", "The firewall is ON", "Incoming: 2 rules allowed", "Outgoing:", "Port 22 is open", "7 connections blocked lately"] {
        assert!(said.contains(want), "{want} in {said}");
    }
    // `s` asks the shell for the rules page: one call, nothing else changes
    w.event(&[Event::Key { code: 115, mods: 0, down: true }]).unwrap();
    assert_eq!(count(&core, "firewall.open_rules"), 1, "{:?}", core.log.lock().unwrap());
    // `r` reads again at once
    w.event(&[Event::Key { code: 114, mods: 0, down: true }]).unwrap();
    assert_eq!(count(&core, "firewall.facts"), 2);
}

#[test]
fn firewall_as_a_real_wasm_tile_reads_again_on_its_own_while_a_change_waits_for_keep_or_undo() {
    let Some(wasm) = build_once() else { return };
    let core = Core::new(true);
    let mut w = runner(&wasm, &core, 800, 480);
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    let said = texts(&w.frame().unwrap()).join(" ");
    assert!(said.contains("keep it within 60 seconds"), "{said}");
    // two seconds of the host's clock later the countdown is read again, without any key
    for _ in 0..20 {
        w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    }
    assert!(count(&core, "firewall.facts") >= 2, "{:?}", core.log.lock().unwrap());
    let said = texts(&w.frame().unwrap()).join(" ");
    assert!(said.contains("keep it within 50 seconds") || said.contains("keep it within 40 seconds"), "{said}");
}

#[test]
fn firewall_as_a_real_wasm_tile_without_the_capability_is_refused_before_the_core_and_says_so() {
    let Some(wasm) = build_once() else { return };
    let core = Core::new(false);
    let mut r = TileRunner::load(&wasm, TileManifest::new("firewall", &["dock"]), Budgets::default(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
    r.init(800, 480, 100, THEME).unwrap();
    r.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    assert_eq!(count(&core, "firewall."), 0, "the core was not reached: {:?}", core.log.lock().unwrap());
    let said = texts(&r.frame().unwrap()).join(" ");
    assert!(said.contains("The firewall state is not available now."), "{said}");
}

// F-SDK-3800, the guest side: "Open the rules" asks the core (the audit line) AND leaves the tile as an open request in the next frame, once.
#[test]
fn firewall_as_a_real_wasm_tile_turns_open_the_rules_into_one_open_request_for_the_settings_page() {
    let Some(wasm) = build_once() else { return };
    let core = Core::new(false);
    let mut w = runner(&wasm, &core, 800, 480);
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    let opens = |l: &DisplayList| l.ops.iter().filter_map(|o| if let Op::Open { app, item } = o { Some((app.clone(), item.clone())) } else { None }).collect::<Vec<_>>();
    assert!(opens(&w.frame().unwrap()).is_empty(), "nothing is asked before the person presses");
    w.event(&[Event::Key { code: 115, mods: 0, down: true }]).unwrap();
    assert_eq!(count(&core, "firewall.open_rules"), 1, "the core is told (the audit line)");
    assert_eq!(opens(&w.frame().unwrap()), [("settings".to_string(), "tab:firewall".to_string())]);
    assert!(opens(&w.frame().unwrap()).is_empty(), "a request leaves once");
    // a refused call (no capability) sends no request: the person is not sent to a page the core did not agree to
    let mut r = TileRunner::load(&wasm, TileManifest::new("firewall", &["dock"]), Budgets::default(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
    r.init(800, 480, 100, THEME).unwrap();
    r.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    r.event(&[Event::Key { code: 115, mods: 0, down: true }]).unwrap();
    assert!(opens(&r.frame().unwrap()).is_empty(), "a refused open_rules sends no request");
}

// F-SDK-7903: the tile is built for tile ABI 3 and listens for the engine's `firewall.changed`: the host hands the event to the tile, which reads the facts again at
// once (no key, no timer), an event it does not listen for changes nothing, and a tile whose manifest does not name the event is not sent it (the host's rule).
#[test]
fn firewall_as_a_real_wasm_tile_declares_abi_3_and_reads_again_at_once_when_the_engine_reports_a_change() {
    let Some(wasm) = build_once() else { return };
    let core = Core::new(false);
    let mut w = runner(&wasm, &core, 800, 480);
    assert!(w.takes_app_events(), "the tile declares tile ABI 3 (it listens for app events)");
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    assert_eq!(count(&core, "firewall.facts"), 1);
    let app = |name: &str| Event::App { seq: 1, late: false, replayed: false, name: name.into(), payload: "{}".into() };
    // an event the screen does not name is not the app's: no read
    w.event(&[app("power.source")]).unwrap();
    assert_eq!(count(&core, "firewall.facts"), 1, "{:?}", core.log.lock().unwrap());
    // the engine's own word: one more read at once, with no tick in between
    w.event(&[app("firewall.changed")]).unwrap();
    assert_eq!(count(&core, "firewall.facts"), 2, "{:?}", core.log.lock().unwrap());
    assert!(texts(&w.frame().unwrap()).join(" ").contains("The firewall is ON"));
    // the manifest of the app names the event the host sends (the same words as TILE_CAPS)
    assert!(iyakki_app_firewall::TILE_CAPS.contains(&"appevents:firewall.changed"));
    let m = include_str!("../app.toml");
    assert!(m.contains("tile_abi = 3") && m.contains("appevents:firewall.changed"), "{m}");
}
