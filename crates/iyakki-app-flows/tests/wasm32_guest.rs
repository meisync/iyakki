//! FLOWS built as a real WASM tile (src/guest.rs, `--features tile`) and run in the real sandbox through the tile host against a SCRIPTED core: the `flows` domain
//! is answered by this file with `iyakki_sdk_tile::flows::serve` over the in-memory port, not by the real core (the browser tile host has no `flows` arm yet:
//! row F-SDK-3010). The test builds the guest with the installed wasm32 target (offline) and says why it skipped when that target is not installed.
use iyakki_sdk_tile::flows::serve;
use iyakki_tile_abi::{Color, DisplayList, Event, Op};
use iyakki_tile_host::{Budgets, ServiceBackend, TileManifest, TileRunner};
use iyakki_ui_sdk::flows::MemFlows;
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
        None => (std::env::temp_dir().join(format!("iyakki-app-flows-wasm-{}", std::process::id())), true),
    };
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .args(["build", "--release", "--lib", "--offline", "--target", "wasm32-unknown-unknown", "-p", "iyakki-app-flows", "--features", "tile"])
        .env("CARGO_TARGET_DIR", &dir)
        .env_remove("RUSTFLAGS")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo starts");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let bytes = std::fs::read(dir.join("wasm32-unknown-unknown/release/iyakki_app_flows.wasm")).expect("the wasm file");
    if own {
        let _ = std::fs::remove_dir_all(&dir);
    }
    Some(bytes)
}

thread_local! {
    /// The account the scripted core answers from (the host calls from the test's own thread).
    static MEM: MemFlows = MemFlows::demo(); // flaky-ok: thread-local, one account for each test thread
}

/// A scripted core: the `flows` domain is the in-memory port behind the wire; the dock answers nothing.
#[derive(Default)]
struct Core {
    log: Mutex<Vec<String>>,
}

impl ServiceBackend for Core {
    fn call(&self, d: &str, m: &str, j: &str) -> Result<String, String> {
        self.log.lock().unwrap().push(format!("{d}.{m} {j}"));
        match d {
            "flows" => MEM.with(|mem| serve(&mut mem.clone(), m, j)),
            "dock" => Ok("{}".into()),
            _ => Err("no such call".into()),
        }
    }
}

fn runner(wasm: &[u8], core: &Arc<Core>, w: i32, h: i32) -> TileRunner {
    let mut r = TileRunner::load(wasm, TileManifest::new("flows", &["flows", "dock"]), Budgets::default(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
    r.init(w, h, 100, THEME).unwrap();
    r
}

fn texts(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect()
}

fn key(code: u32) -> Event {
    Event::Key { code, mods: 0, down: true }
}

#[test]
fn flows_as_a_real_wasm_tile_asks_the_core_at_the_first_heartbeat_opens_the_editor_and_its_graph_and_publishes() {
    let Some(wasm) = build_once() else { return };
    assert!(wasm.len() < 6_000_000, "the tile is {} bytes", wasm.len());
    let core = Arc::new(Core::default());
    let mut w = runner(&wasm, &core, 800, 480);
    assert!(core.log.lock().unwrap().is_empty(), "nothing is asked while the module is made: {:?}", core.log.lock().unwrap());
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    {
        let log = core.log.lock().unwrap();
        assert!(log.iter().any(|l| l.starts_with("flows.flows")) && log.iter().any(|l| l.starts_with("flows.runs")), "{log:?}");
    }
    let t = texts(&w.frame().unwrap());
    for want in ["FLOWS", "Morning report", "Backup the notes", "Run"] {
        assert!(t.iter().any(|x| x.contains(want)), "{want} in {t:?}");
    }
    // e opens the editor of the chosen flow: the draft comes over the wire with its steps, places and arrows
    w.event(&[key(101)]).unwrap();
    assert!(core.log.lock().unwrap().iter().any(|l| l.starts_with("flows.draft") && l.contains("\"f1\"")), "{:?}", core.log.lock().unwrap());
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x.contains("Edit · Morning report")) && t.iter().any(|x| x == "Read the calendar"), "{t:?}");
    // g shows the graph: the boxes carry the steps' names
    w.event(&[key(103)]).unwrap();
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x.starts_with("Read the cal")) && t.iter().any(|x| x.starts_with("Ask before")) && t.iter().any(|x| x == "http") && t.iter().any(|x| x == "Zoom in"), "{t:?}");
    // d deletes the chosen step; s saves it: the draft goes back over the wire without that step
    w.event(&[key(100)]).unwrap();
    w.event(&[key(115)]).unwrap();
    let saved = MEM.with(|m| m.saved_draft("f1").unwrap());
    assert_eq!((saved.steps.len(), saved.edges.len()), (2, 1), "{saved:?}");
    assert!(core.log.lock().unwrap().iter().any(|l| l.starts_with("flows.save_draft")));
}
