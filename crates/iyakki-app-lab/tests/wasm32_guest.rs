//! LAB built as a real WASM tile (src/guest.rs, `--features tile`) and run in the real sandbox through the tile host against a SCRIPTED core: the `lab` domain
//! is answered by this file with `iyakki_sdk_tile::lab::serve` over the in-memory port, not by the real core (the browser tile host's arm is `webservice/tilelab.rs`, F-SDK-1064). The test builds the guest with the installed wasm32 target (offline) and says why it skipped when that target is not installed.
use iyakki_sdk_tile::lab::serve;
use iyakki_tile_abi::{Color, DisplayList, Event, Op};
use iyakki_tile_host::{Budgets, ServiceBackend, TileManifest, TileRunner};
use iyakki_ui_sdk::lab::MemLab;
use std::sync::{Arc, Mutex};

const THEME: Event = Event::Theme { dark: false, accent: Color(40, 110, 220, 255), background: Color(245, 245, 245, 255), foreground: Color(20, 20, 20, 255) };

/// The wasm module, built once per test program by the test kit (`iyakki_testkit::wasm_guest`): one build whatever the number of tests that
/// ask, a file lock between test programs, and nobody removes the build folder. Before, every test built into one folder and removed it
/// under the others (gate 2026-12-15: "the wasm file: No such file"); says why it skipped when the wasm32 target is not installed.
fn build_once() -> Option<Vec<u8>> {
    iyakki_testkit::wasm_guest("iyakki-app-lab", &["tile"], env!("CARGO_MANIFEST_DIR"))
}

thread_local! {
    /// The account the scripted core answers from (the host calls from the test's own thread).
    static MEM: MemLab = MemLab::demo(); // flaky-ok: thread-local, one account for each test thread
}

/// A scripted core: the `lab` domain is the in-memory port behind the wire; the dock answers nothing.
#[derive(Default)]
struct Core {
    log: Mutex<Vec<String>>,
}

impl ServiceBackend for Core {
    fn call(&self, d: &str, m: &str, j: &str) -> Result<String, String> {
        self.log.lock().unwrap().push(format!("{d}.{m} {j}"));
        match d {
            "lab" => MEM.with(|mem| serve(&mut mem.clone(), m, j)),
            "dock" => Ok("{}".into()),
            // the person's files, for the Browse chooser: one folder
            "home" if m == "list" => Ok(r#"{"dir":"","entries":[{"name":"Pictures","is_dir":true,"size":0}],"truncated":false}"#.into()),
            _ => Err("no such call".into()),
        }
    }
}

fn runner(wasm: &[u8], core: &Arc<Core>, w: i32, h: i32) -> TileRunner {
    let mut r = TileRunner::load(wasm, TileManifest::new("lab", &["lab", "home", "dock"]), Budgets::default(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
    r.init(w, h, 100, THEME).unwrap();
    r
}

fn texts(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect()
}

#[test]
fn lab_as_a_real_wasm_tile_asks_the_core_at_the_first_heartbeat_draws_its_models_and_starts_nothing_without_the_person() {
    let Some(wasm) = build_once() else { return };
    assert!(wasm.len() < 6_000_000, "the tile is {} bytes", wasm.len());
    let core = Arc::new(Core::default());
    let mut w = runner(&wasm, &core, 800, 480);
    assert!(core.log.lock().unwrap().is_empty(), "nothing is asked while the module is made: {:?}", core.log.lock().unwrap());
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    {
        let log = core.log.lock().unwrap();
        assert!(log.iter().any(|l| l.starts_with("lab.catalogue")) && log.iter().any(|l| l.starts_with("lab.has_camera")), "{log:?}");
    }
    let t = texts(&w.frame().unwrap());
    for want in ["Picture", "Vision", "Video"] {
        assert!(t.iter().any(|x| x.contains(want)), "{want} in {t:?}");
    }
    let before = MEM.with(|m| m.jobs_started());
    for _ in 0..3 {
        w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    }
    assert_eq!(MEM.with(|m| m.jobs_started()), before, "nothing starts without the person");
    assert!(!core.log.lock().unwrap().iter().any(|l| l.starts_with("lab.start ")), "{:?}", core.log.lock().unwrap());
}

const HIT_VISION_FILE: u32 = 10; // the tile ABI sends the action plus one: A_SRC_FILE (9), "From a file" on the Vision tab
const HIT_BROWSE: u32 = 410; // action plus one: the Browse button of the first field of the form at action base 400 (409)

#[test]
fn lab_as_a_real_wasm_tile_browses_the_persons_files_through_the_home_domain_and_without_it_the_core_is_not_reached() {
    let Some(wasm) = build_once() else { return };
    let core = Arc::new(Core::default());
    let mut w = runner(&wasm, &core, 800, 700);
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    // the Vision tab (Right), From a file, Browse
    w.event(&[Event::Key { code: 0x101, mods: 0, down: true }, Event::Hit { id: HIT_VISION_FILE }, Event::Hit { id: HIT_BROWSE }]).unwrap();
    {
        let log = core.log.lock().unwrap();
        assert!(log.iter().any(|l| l.starts_with("home.list")), "the chooser listed the person's home through the door: {log:?}");
    }
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x.contains("Pictures")), "the folder is drawn in the chooser: {t:?}");
    // the same module with no `home` capability: the host refuses before the core
    let core2 = Arc::new(Core::default());
    let mut r = TileRunner::load(&wasm, TileManifest::new("lab", &["lab", "dock"]), Budgets::default(), Some(core2.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
    r.init(800, 700, 100, THEME).unwrap();
    r.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    r.event(&[Event::Key { code: 0x101, mods: 0, down: true }, Event::Hit { id: HIT_VISION_FILE }, Event::Hit { id: HIT_BROWSE }]).unwrap();
    assert!(!core2.log.lock().unwrap().iter().any(|l| l.starts_with("home.")), "the core was not reached: {:?}", core2.log.lock().unwrap());
}
