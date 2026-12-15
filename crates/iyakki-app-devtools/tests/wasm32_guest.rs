//! DEV TOOLS built as a real WASM tile (src/guest.rs, `--features tile`) and run in the real sandbox through the tile host. The thirteen tools are plain functions of the pure
//! engine and run inside the sandbox with no call to the core; what needs the machine (an `@/file`, ping, the port checker) is asked through the `devtools` domain (F-SDK-2364),
//! and a host that does not serve it makes the tile say so in words.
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

/// A scripted core that answers the dock and, when `serves` is set, the `devtools` domain; it keeps every call.
#[derive(Default)]
struct Core {
    log: Mutex<Vec<String>>,
    serves: bool,
}

impl ServiceBackend for Core {
    fn call(&self, d: &str, m: &str, j: &str) -> Result<String, String> {
        self.log.lock().unwrap().push(format!("{d}.{m} {j}"));
        match (d, m) {
            ("dock", _) => Ok("{}".into()),
            ("devtools", "read_text") if self.serves => Ok(r#"{"text":"from the core's file"}"#.into()),
            ("devtools", "net_ports") if self.serves => Ok("{}".into()),
            ("devtools", "net_poll") if self.serves => Ok(r#"{"state":{"text":"Checking 1 port on 127.0.0.1\n22 closed","finished":true}}"#.into()),
            ("devtools", "stamp") if self.serves => Ok(r#"{"text":"20261130-010203"}"#.into()),
            _ => Err("no such call".into()),
        }
    }
}

fn runner(wasm: &[u8], core: &Arc<Core>, w: i32, h: i32) -> TileRunner {
    let mut r = TileRunner::load(wasm, TileManifest::new("devtools", &["devtools", "clipboard.copy", "clipboard.paste", "home", "dock"]), Budgets::default(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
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
    // nothing was asked of the core by a pure tool
    {
        let log = core.log.lock().unwrap();
        assert!(log.iter().all(|l| l.starts_with("dock.")), "{log:?}");
    }
    // a file is the core's: a host that does not serve the domain makes the tile say so in words and nothing pretends to have read it
    click_text(&mut w, "Clear");
    w.event(&[Event::TextInput { text: "@/etc/hosts".into() }]).unwrap();
    click_text(&mut w, first);
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x.contains("does not serve to a browser tile")), "{t:?}");
    assert!(core.log.lock().unwrap().iter().any(|l| l.starts_with("devtools.read_text")), "the tile asked the core for the file");
}

#[test]
fn devtools_as_a_real_wasm_tile_reads_a_file_through_the_devtools_domain_when_the_host_serves_it() {
    let Some(wasm) = build_once() else { return };
    let core = Arc::new(Core { serves: true, ..Core::default() });
    let mut w = runner(&wasm, &core, 800, 480);
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    let first = TOOLS[0].actions[0].0;
    w.event(&[Event::TextInput { text: "@/home/x/notes.txt".into() }]).unwrap();
    click_text(&mut w, first);
    let log = core.log.lock().unwrap().clone();
    assert!(log.iter().any(|l| l.starts_with("devtools.read_text") && l.contains("/home/x/notes.txt")), "{log:?}");
    assert!(log.iter().all(|l| l.starts_with("dock.") || l.starts_with("devtools.")), "only the dock and the devtools domain were asked: {log:?}");
}

#[test]
fn devtools_as_a_real_wasm_tile_without_the_capability_is_refused_before_the_core() {
    let Some(wasm) = build_once() else { return };
    let core = Arc::new(Core { serves: true, ..Core::default() });
    let mut r = TileRunner::load(&wasm, TileManifest::new("devtools", &["dock"]), Budgets::default(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
    r.init(800, 480, 100, THEME).unwrap();
    r.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    r.event(&[Event::TextInput { text: "@/etc/hosts".into() }]).unwrap();
    click_text(&mut r, TOOLS[0].actions[0].0);
    assert!(core.log.lock().unwrap().iter().all(|l| !l.starts_with("devtools.")), "the host did not forward a call the manifest does not name");
}
