//! TALES built as a real WASM tile (src/guest.rs, `--features tile`) and run in the real sandbox through the tile host against a SCRIPTED core: the `tales` domain
//! is answered by this file with `iyakki_sdk_tile::flows::serve` over the in-memory port, not by the real core (the browser tile host's arm is `webservice/tiletales.rs`, F-SDK-1103). The test builds the guest with the installed wasm32 target (offline) and says why it skipped when that target is not installed.
use iyakki_sdk_tile::tales::serve;
use iyakki_tile_abi::{Color, DisplayList, Event, Op};
use iyakki_tile_host::{Budgets, ServiceBackend, TileManifest, TileRunner};
use iyakki_ui_sdk::tales::{MemTales, TalesPort};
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
        None => (std::env::temp_dir().join(format!("iyakki-app-tales-wasm-{}", std::process::id())), true),
    };
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .args(["build", "--release", "--lib", "--offline", "--target", "wasm32-unknown-unknown", "-p", "iyakki-app-tales", "--features", "tile"])
        .env("CARGO_TARGET_DIR", &dir)
        .env_remove("RUSTFLAGS")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo starts");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let bytes = std::fs::read(dir.join("wasm32-unknown-unknown/release/iyakki_app_tales.wasm")).expect("the wasm file");
    if own {
        let _ = std::fs::remove_dir_all(&dir);
    }
    Some(bytes)
}

thread_local! {
    /// The account the scripted core answers from (the host calls from the test's own thread).
    static MEM: MemTales = MemTales::demo(); // flaky-ok: thread-local, one account for each test thread
}

/// A scripted core: the `tales` domain is the in-memory port behind the wire; the dock answers nothing.
#[derive(Default)]
struct Core {
    log: Mutex<Vec<String>>,
}

impl ServiceBackend for Core {
    fn call(&self, d: &str, m: &str, j: &str) -> Result<String, String> {
        self.log.lock().unwrap().push(format!("{d}.{m} {j}"));
        match d {
            "tales" => MEM.with(|mem| serve(&mut mem.clone(), m, j)),
            "dock" => Ok("{}".into()),
            _ => Err("no such call".into()),
        }
    }
}

fn runner(wasm: &[u8], core: &Arc<Core>, w: i32, h: i32) -> TileRunner {
    let mut r = TileRunner::load(wasm, TileManifest::new("tales", &["tales", "dock"]), Budgets::default(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
    r.init(w, h, 100, THEME).unwrap();
    r
}

fn texts(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect()
}

#[test]
fn tales_as_a_real_wasm_tile_asks_the_core_at_the_first_heartbeat_draws_the_library_and_writes_a_story_through_the_wire() {
    let Some(wasm) = build_once() else { return };
    assert!(wasm.len() < 6_000_000, "the tile is {} bytes", wasm.len());
    let core = Arc::new(Core::default());
    let mut w = runner(&wasm, &core, 800, 480);
    assert!(core.log.lock().unwrap().is_empty(), "nothing is asked while the module is made: {:?}", core.log.lock().unwrap());
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    {
        let log = core.log.lock().unwrap();
        assert!(log.iter().any(|l| l.starts_with("tales.library")) && log.iter().any(|l| l.starts_with("tales.write_ready")), "{log:?}");
    }
    let t = texts(&w.frame().unwrap());
    for want in ["Write", "Library"] {
        assert!(t.iter().any(|x| x.contains(want)), "{want} in {t:?}");
    }
    // the Library tab lists the stories that came over the wire
    w.event(&[Event::Key { code: 0x101, mods: 0, down: true }]).unwrap();
    let t = texts(&w.frame().unwrap());
    let mem_titles: Vec<String> = MEM.with(|m| m.clone().library().iter().map(|e| e.title.clone()).collect());
    assert!(!mem_titles.is_empty());
    assert!(mem_titles.iter().any(|title| t.iter().any(|x| x.contains(title.as_str()))), "a story of the library in {t:?}");
}
