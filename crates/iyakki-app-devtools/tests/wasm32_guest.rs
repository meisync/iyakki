//! DEV TOOLS built as a real WASM tile (src/guest.rs, `--features tile`) and run in the real sandbox through the tile host. The tile asks the core for nothing but the dock:
//! the thirteen tools are plain functions of the pure engine and run inside the sandbox; what needs the machine (a file, ping, a saved picture) answers a sentence that says so.
//! The test builds the guest with the installed wasm32 target (offline) and says why it skipped when that target is not installed.
use iyakki_tile_abi::{Color, DisplayList, Event, Op};
use iyakki_tile_host::{Budgets, ServiceBackend, TileManifest, TileRunner};
use iyakki_ui_sdk::devtools::tools::TOOLS;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};

const THEME: Event = Event::Theme { dark: false, accent: Color(40, 110, 220, 255), background: Color(245, 245, 245, 255), foreground: Color(20, 20, 20, 255) };

fn target_installed() -> bool {
    let sysroot = Command::new("rustc").args(["--print", "sysroot"]).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    sysroot.is_some_and(|s| PathBuf::from(s).join("lib/rustlib/wasm32-unknown-unknown/lib").is_dir())
}

fn build_once() -> Option<Vec<u8>> {
    if !target_installed() {
        eprintln!("skipped: the wasm32-unknown-unknown target is not installed");
        return None;
    }
    let (dir, own) = match std::env::var_os("CARGO_TARGET_DIR") {
        Some(d) => (PathBuf::from(d), false),
        None => (std::env::temp_dir().join(format!("iyakki-app-devtools-wasm-{}", std::process::id())), true),
    };
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .args(["build", "--release", "--lib", "--offline", "--target", "wasm32-unknown-unknown", "-p", "iyakki-app-devtools", "--features", "tile"])
        .env("CARGO_TARGET_DIR", &dir)
        .env_remove("RUSTFLAGS")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo starts");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let bytes = std::fs::read(dir.join("wasm32-unknown-unknown/release/iyakki_app_devtools.wasm")).expect("the wasm file");
    if own {
        let _ = std::fs::remove_dir_all(&dir);
    }
    Some(bytes)
}

/// A core that answers only the dock and keeps every call: the tile must ask for nothing else.
#[derive(Default)]
struct Core {
    log: Mutex<Vec<String>>,
}

impl ServiceBackend for Core {
    fn call(&self, d: &str, m: &str, j: &str) -> Result<String, String> {
        self.log.lock().unwrap().push(format!("{d}.{m} {j}"));
        match d {
            "dock" => Ok("{}".into()),
            _ => Err("no such call".into()),
        }
    }
}

fn runner(wasm: &[u8], core: &Arc<Core>, w: i32, h: i32) -> TileRunner {
    let mut r = TileRunner::load(wasm, TileManifest::new("devtools", &["dock"]), Budgets::default(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
    r.init(w, h, 100, THEME).unwrap();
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
            Op::Text { x, y, text, .. } if text == label => Some((*x + 4, *y + 4)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no text {label}"));
    w.event(&[Event::PointerDown { x, y, button: 0 }, Event::PointerUp { x, y, button: 0 }]).unwrap();
}

#[test]
fn devtools_as_a_real_wasm_tile_runs_a_pure_tool_inside_the_sandbox_and_says_so_when_a_file_is_needed() {
    let Some(wasm) = build_once() else { return };
    assert!(wasm.len() < 4_000_000, "the tile is {} bytes", wasm.len());
    let core = Arc::new(Core::default());
    let mut w = runner(&wasm, &core, 800, 480);
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    let t = texts(&w.frame().unwrap());
    for want in ["JSON", "Base64"] {
        assert!(t.iter().any(|x| x.contains(want)), "{want} in {t:?}");
    }
    // a pure tool: the first tool's first button runs the typed text through the engine inside the sandbox
    let first = TOOLS[0].actions[0].0;
    w.event(&[Event::TextInput { text: r#"{"b":[1,2],"a":1}"#.into() }]).unwrap();
    click_text(&mut w, first);
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x.contains("\"b\"") || x.contains("\"a\"")), "the tool's output is drawn: {t:?}");
    // a file is the core's: the tile says so in words and nothing pretends to have read it
    click_text(&mut w, "Clear");
    w.event(&[Event::TextInput { text: "@/etc/hosts".into() }]).unwrap();
    click_text(&mut w, first);
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x.contains("browser tile does not have")), "{t:?}");
    // nothing but the dock was ever asked
    let log = core.log.lock().unwrap();
    assert!(log.iter().all(|l| l.starts_with("dock.")), "{log:?}");
}
