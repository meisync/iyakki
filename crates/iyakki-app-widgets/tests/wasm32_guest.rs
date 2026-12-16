//! WIDGETS built as a real WASM tile (src/guest.rs, `--features tile`) and run in the real sandbox through the tile host against a SCRIPTED core: the `storage` and `dock` domains
//! are answered by this file (an in-memory store). The test builds the guest with the installed wasm32 target (offline) and says why it skipped when that target is not installed.
use iyakki_tile_abi::{Color, DisplayList, Event, Op};
use iyakki_tile_host::{Budgets, ServiceBackend, TileManifest, TileRunner};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const THEME: Event = Event::Theme { dark: false, accent: Color(40, 110, 220, 255), background: Color(245, 245, 245, 255), foreground: Color(20, 20, 20, 255) };

/// The wasm module, built once per test program by the test kit (`iyakki_testkit::wasm_guest`): one build whatever the number of tests that
/// ask, a file lock between test programs, and nobody removes the build folder. Before, every test built into one folder and removed it
/// under the others (gate 2026-12-15: "the wasm file: No such file"); says why it skipped when the wasm32 target is not installed.
fn build_once() -> Option<Vec<u8>> {
    iyakki_testkit::wasm_guest("iyakki-app-widgets", &["tile"], env!("CARGO_MANIFEST_DIR"))
}

/// A scripted core: the tile's own store in memory (`storage.get/set/remove/list`) and the dock; every call is kept.
#[derive(Default)]
struct Core {
    log: Mutex<Vec<String>>,
    kv: Mutex<BTreeMap<String, String>>,
}

impl ServiceBackend for Core {
    fn call(&self, d: &str, m: &str, j: &str) -> Result<String, String> {
        self.log.lock().unwrap().push(format!("{d}.{m} {j}"));
        let a: serde_json::Value = serde_json::from_str(j).map_err(|_| "bad json".to_string())?;
        match (d, m) {
            ("storage", "get") => Ok(self.kv.lock().unwrap().get(a["k"].as_str().unwrap_or("")).map_or("null".to_string(), |v| serde_json::json!(v).to_string())),
            ("storage", "set") => {
                self.kv.lock().unwrap().insert(a["k"].as_str().unwrap_or("").into(), a["v"].as_str().unwrap_or("").into());
                Ok("{}".into())
            }
            ("storage", "remove") => {
                self.kv.lock().unwrap().remove(a["k"].as_str().unwrap_or(""));
                Ok("{}".into())
            }
            ("storage", "list") => Ok(serde_json::json!(self.kv.lock().unwrap().keys().collect::<Vec<_>>()).to_string()),
            ("dock", _) => Ok("{}".into()),
            _ => Err("no such call".into()),
        }
    }
}

fn runner(wasm: &[u8], core: &Arc<Core>, w: i32, h: i32) -> TileRunner {
    let mut r = TileRunner::load(wasm, TileManifest::new("widgets", &["storage", "dock"]), Budgets::default(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
    r.init(w, h, 100, THEME).unwrap();
    r
}

fn texts(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect()
}

fn click_text(w: &mut TileRunner, label: &str) {
    let frame = w.frame().unwrap();
    let (x, y) = frame
        .ops
        .iter()
        .find_map(|o| match o {
            Op::Text { x, y, text, .. } if text == label => Some((*x + 4, *y + 4)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no {label} in {:?}", texts(&frame)));
    w.event(&[Event::PointerDown { x, y, button: 0 }, Event::PointerUp { x, y, button: 0 }]).unwrap();
}

#[test]
fn widgets_as_a_real_wasm_tile_draws_the_bench_reads_its_marks_from_the_store_and_keeps_a_mark_there() {
    let Some(wasm) = build_once() else { return };
    assert!(wasm.len() < 6_000_000, "the tile is {} bytes", wasm.len());
    let core = Arc::new(Core::default());
    let mut w = runner(&wasm, &core, 800, 600);
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x.contains("ListView")), "the component list is drawn: {t:?}");
    assert!(core.log.lock().unwrap().iter().any(|l| l.starts_with("storage.get") && l.contains("marks.txt")), "the earlier marks are asked for: {:?}", core.log.lock().unwrap());
    // the Steps tab lists the manual steps; a tap on Works marks the first one and keeps the marks in the tile's own store
    click_text(&mut w, "Steps");
    click_text(&mut w, "Works");
    let kept = core.kv.lock().unwrap().get("marks.txt").cloned().unwrap_or_default();
    assert!(!kept.is_empty(), "the mark was kept: {:?}", core.log.lock().unwrap());
    // a new session over the same store reads it back and asks for nothing else than the store and the dock
    let mut again = runner(&wasm, &core, 800, 600);
    again.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    assert!(core.log.lock().unwrap().iter().all(|l| l.starts_with("storage.") || l.starts_with("dock.")), "{:?}", core.log.lock().unwrap());
}
