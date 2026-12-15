//! USAGE built as a real WASM tile (src/guest.rs, `--features tile`) and run in the real sandbox through the tile host against a SCRIPTED core: the
//! `usage` domain is answered by this file, not by the real core (the browser tile host has no `usage` arm yet). The test builds the guest with the
//! installed wasm32 target (offline) and says why it skipped when that target is not installed.
use iyakki_tile_abi::{Color, DisplayList, Event, Op};
use iyakki_tile_host::{Budgets, ServiceBackend, TileManifest, TileRunner};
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
        None => (std::env::temp_dir().join(format!("iyakki-app-usage-wasm-{}", std::process::id())), true),
    };
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .args(["build", "--release", "--lib", "--offline", "--target", "wasm32-unknown-unknown", "-p", "iyakki-app-usage", "--features", "tile"])
        .env("CARGO_TARGET_DIR", &dir)
        .env_remove("RUSTFLAGS")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo starts");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let bytes = std::fs::read(dir.join("wasm32-unknown-unknown/release/iyakki_app_usage.wasm")).expect("the wasm file");
    if own {
        let _ = std::fs::remove_dir_all(&dir);
    }
    Some(bytes)
}

/// A scripted core: the person may see everyone's usage; a week has seven buckets, anything else twenty-four; everyone's usage is twice the person's.
#[derive(Default)]
struct Core {
    log: Mutex<Vec<String>>,
}

impl ServiceBackend for Core {
    fn call(&self, d: &str, m: &str, j: &str) -> Result<String, String> {
        self.log.lock().unwrap().push(format!("{d}.{m} {j}"));
        let a: serde_json::Value = serde_json::from_str(j).map_err(|_| "bad json".to_string())?;
        match (d, m) {
            ("usage", "can_see_everyone") => Ok(r#"{"all":true}"#.into()),
            ("usage", "series") => {
                let n = if a["range"] == "week" { 7 } else { 24 };
                let k = if a["scope"] == "everyone" { 2 } else { 1 };
                let buckets: Vec<serde_json::Value> = (0..n).map(|i| serde_json::json!({"label": format!("b{i}"), "full": format!("bucket {i}"), "by_model": [if i == n - 1 { 1000 * k } else { 0 }, 0], "input": if i == n - 1 { 700 * k } else { 0 }, "output": if i == n - 1 { 300 * k } else { 0 }, "calls": if i == n - 1 { k } else { 0 }})).collect();
                Ok(serde_json::json!({"models": ["qwen3:8b", "llama3.2"], "totals": [1000 * k, 0], "input": 700 * k, "output": 300 * k, "calls": k, "buckets": buckets}).to_string())
            }
            ("dock", _) => Ok("{}".into()),
            _ => Err("no such call".into()),
        }
    }
}

fn runner(wasm: &[u8], core: &Arc<Core>, w: i32, h: i32) -> TileRunner {
    let mut r = TileRunner::load(wasm, TileManifest::new("usage", &["usage", "dock"]), Budgets::default(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
    r.init(w, h, 100, THEME).unwrap();
    r
}

fn texts(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect()
}

#[test]
fn usage_as_a_real_wasm_tile_asks_the_core_at_the_first_heartbeat_switches_range_and_scope_and_draws_the_numbers() {
    let Some(wasm) = build_once() else { return };
    assert!(wasm.len() < 4_000_000, "the tile is {} bytes", wasm.len());
    let core = Arc::new(Core::default());
    let mut w = runner(&wasm, &core, 800, 480);
    assert!(core.log.lock().unwrap().is_empty(), "nothing is asked while the module is made: {:?}", core.log.lock().unwrap());
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    {
        let log = core.log.lock().unwrap();
        assert!(log.iter().any(|l| l.starts_with("usage.can_see_everyone")), "{log:?}");
        assert!(log.iter().any(|l| l.starts_with("usage.series") && l.contains("\"week\"") && l.contains("\"mine\"")), "{log:?}");
    }
    let t = texts(&w.frame().unwrap());
    for want in ["Day", "Week", "Month", "3 months", "Year", "Only me", "TOKENS", "TOP MODEL", "qwen3:8b"] {
        assert!(t.iter().any(|x| x.contains(want)), "{want} in {t:?}");
    }
    assert!(t.iter().any(|x| x == "1.0k"), "the card: 1000 tokens in all (1 call), as 1.0k: {t:?}");
    // key 1: the day; key e: everyone's (twice the numbers)
    w.event(&[Event::Key { code: 49, mods: 0, down: true }]).unwrap();
    assert!(core.log.lock().unwrap().iter().any(|l| l.starts_with("usage.series") && l.contains("\"day\"")), "{:?}", core.log.lock().unwrap());
    w.event(&[Event::Key { code: 101, mods: 0, down: true }]).unwrap();
    assert!(core.log.lock().unwrap().iter().any(|l| l.contains("\"everyone\"")), "{:?}", core.log.lock().unwrap());
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x == "Everyone") && t.iter().any(|x| x == "2.0k"), "{t:?}");
}
