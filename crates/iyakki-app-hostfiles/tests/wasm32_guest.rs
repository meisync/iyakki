//! HOST FILES built as a real WASM tile (src/guest.rs, `--features tile`) and run in the real sandbox through the tile host against a SCRIPTED core: the `hostfiles`
//! domain is answered by this file (the real web service answers it in `iyakki-agent`, `tilehostfiles.rs`). The test builds the guest with the installed wasm32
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
        None => (std::env::temp_dir().join(format!("iyakki-app-hostfiles-wasm-{}", std::process::id())), true),
    };
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .args(["build", "--release", "--lib", "--offline", "--target", "wasm32-unknown-unknown", "-p", "iyakki-app-hostfiles", "--features", "tile"])
        .env("CARGO_TARGET_DIR", &dir)
        .env_remove("RUSTFLAGS")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo starts");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let bytes = std::fs::read(dir.join("wasm32-unknown-unknown/release/iyakki_app_hostfiles.wasm")).expect("the wasm file");
    if own {
        let _ = std::fs::remove_dir_all(&dir);
    }
    Some(bytes)
}

struct Core {
    log: Mutex<Vec<String>>,
    /// the person accepted what host files allow
    consented: bool,
    /// host files work on this machine
    available: bool,
}

impl Core {
    fn new(consented: bool, available: bool) -> Arc<Core> {
        Arc::new(Core { log: Mutex::new(Vec::new()), consented, available })
    }
}

impl ServiceBackend for Core {
    fn call(&self, d: &str, m: &str, j: &str) -> Result<String, String> {
        self.log.lock().unwrap().push(format!("{d}.{m} {j}"));
        let _: Value = serde_json::from_str(j).map_err(|_| "bad json".to_string())?;
        let v = match (d, m) {
            ("dock", _) => json!({}),
            ("hostfiles", "availability") if !self.available => json!({ "error": "Host files work only in the desktop window." }),
            ("hostfiles", "availability") => json!({}),
            ("hostfiles", "consented") => json!({ "yes": self.consented }),
            ("hostfiles", "mounts") => json!({ "mounts": [{ "name": "Music", "path": "/host/Music", "write": false }] }),
            ("hostfiles", "home") => json!({ "home": "/host" }),
            ("hostfiles", "dest_label") => json!({ "text": "your Uploads folder" }),
            ("hostfiles", "listing") => json!({ "listing": { "dir": "/host", "shown": "~", "at_home": true, "parent": null, "writable": true, "quick": [["Music", "/host/Music"]], "dirs": [{ "name": "Documents", "path": "/host/Documents" }], "files": [{ "name": "notes.csv", "path": "/host/notes.csv" }] } }),
            _ => json!({}),
        };
        Ok(v.to_string())
    }
}

fn runner(wasm: &[u8], core: &Arc<Core>, w: i32, h: i32) -> TileRunner {
    let mut r = TileRunner::load(wasm, TileManifest::new("hostfiles", &["hostfiles", "dock"]), Budgets::default(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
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
fn hostfiles_as_a_real_wasm_tile_decides_its_first_screen_at_the_first_heartbeat_and_shows_the_menu_and_the_shared_folder() {
    let Some(wasm) = build_once() else { return };
    assert!(wasm.len() < 4_000_000, "the tile is {} bytes", wasm.len());
    let core = Core::new(true, true);
    let mut w = runner(&wasm, &core, 800, 480);
    assert!(core.log.lock().unwrap().is_empty(), "nothing is asked while the module is made: {:?}", core.log.lock().unwrap());
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    assert!(asked(&core, "hostfiles.availability") && asked(&core, "hostfiles.consented") && asked(&core, "hostfiles.mounts"), "{:?}", core.log.lock().unwrap());
    let t = texts(&w.frame().unwrap());
    for want in ["Import files or folders from your computer", "Share a folder of your computer", "host:Music"] {
        assert!(t.iter().any(|x| x.contains(want)), "{want} in {t:?}");
    }
    // Enter on the first row: the host browser at the home folder
    w.event(&[Event::Key { code: 13, mods: 0, down: true }]).unwrap();
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    assert!(asked(&core, "hostfiles.listing"), "{:?}", core.log.lock().unwrap());
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x.contains("Documents")) && t.iter().any(|x| x.contains("notes.csv")), "the host folder is drawn: {t:?}");
}

#[test]
fn hostfiles_as_a_real_wasm_tile_asks_for_the_persons_consent_first_and_says_why_when_host_files_are_not_here() {
    let Some(wasm) = build_once() else { return };
    let core = Core::new(false, true);
    let mut w = runner(&wasm, &core, 800, 480);
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    // a dialog grows in over the entry: let it finish (F-SDK-811)
    let _ = w.frame().unwrap();
    w.event(&[Event::Tick { dt_ms: 600 }]).unwrap();
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x.contains("I understand, continue")), "the first-use explanation has its button: {t:?}");
    assert!(!asked(&core, "hostfiles.mounts"), "nothing of the computer is read before the person accepted: {:?}", core.log.lock().unwrap());
    let core = Core::new(true, false);
    let mut w = runner(&wasm, &core, 800, 480);
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    // a dialog grows in over the entry: let it finish (F-SDK-811)
    let _ = w.frame().unwrap();
    w.event(&[Event::Tick { dt_ms: 600 }]).unwrap();
    let t = texts(&w.frame().unwrap());
    let said = t.join(" ");
    assert!(said.contains("not available here") && said.contains("desktop window"), "{t:?}");
}

#[test]
fn hostfiles_as_a_real_wasm_tile_without_the_capability_is_refused_before_the_core() {
    let Some(wasm) = build_once() else { return };
    let core = Core::new(true, true);
    let mut r = TileRunner::load(&wasm, TileManifest::new("hostfiles", &["dock"]), Budgets::default(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
    r.init(800, 480, 100, THEME).unwrap();
    r.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    assert!(!asked(&core, "hostfiles."), "the core was not reached: {:?}", core.log.lock().unwrap());
    let _ = r.frame().unwrap();
    r.event(&[Event::Tick { dt_ms: 600 }]).unwrap();
    let t = texts(&r.frame().unwrap());
    assert!(t.join(" ").contains("not available here"), "{t:?}");
}
