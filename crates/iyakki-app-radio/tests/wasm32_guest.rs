//! RADIO built as a real WASM tile (src/guest.rs, `--features tile`) and run in the real sandbox through the tile host against a SCRIPTED core: the `radio` domain is
//! answered by this file with the wire of `core_port.rs` (the real web service answers it in `iyakki-agent`, `tileradio.rs`). The test builds the guest with the
//! installed wasm32 target (offline) and says why it skipped when that target is not installed.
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
        None => (std::env::temp_dir().join(format!("iyakki-app-radio-wasm-{}", std::process::id())), true),
    };
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .args(["build", "--release", "--lib", "--offline", "--target", "wasm32-unknown-unknown", "-p", "iyakki-app-radio", "--features", "tile"])
        .env("CARGO_TARGET_DIR", &dir)
        .env_remove("RUSTFLAGS")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo starts");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let bytes = std::fs::read(dir.join("wasm32-unknown-unknown/release/iyakki_app_radio.wasm")).expect("the wasm file");
    if own {
        let _ = std::fs::remove_dir_all(&dir);
    }
    Some(bytes)
}

/// A scripted core: two languages, none of the person's own stations, a player that plays what it is told to and a volume.
struct Core {
    log: Mutex<Vec<String>>,
    playing: Mutex<Option<String>>,
    volume: Mutex<u64>,
    /// a program outside holds the speaker
    holder: bool,
}

impl Core {
    fn new(holder: bool) -> Arc<Core> {
        Arc::new(Core { log: Mutex::new(Vec::new()), playing: Mutex::new(None), volume: Mutex::new(50), holder })
    }
}

impl ServiceBackend for Core {
    fn call(&self, d: &str, m: &str, j: &str) -> Result<String, String> {
        self.log.lock().unwrap().push(format!("{d}.{m} {j}"));
        let a: Value = serde_json::from_str(j).map_err(|_| "bad json".to_string())?;
        let v = match (d, m) {
            ("dock", _) => json!({}),
            ("radio", "languages") => json!({ "languages": [{ "name": "Alpha", "stations": [["Alpha One", "https://alpha.example.org/one.mp3"], ["Alpha Two", "https://alpha.example.org/two.mp3"]] }, { "name": "Beta", "stations": [["Beta One", "https://beta.example.org/one.mp3"]] }] }),
            ("radio", "mine") => json!({ "stations": [] }),
            ("radio", "state") => match self.playing.lock().unwrap().clone() {
                Some(s) => json!({ "state": { "Playing": { "station": s, "title": "A song", "kbps": 128 } } }),
                None => json!({ "state": "Idle" }),
            },
            ("radio", "is_active") => json!({ "yes": self.playing.lock().unwrap().is_some() }),
            ("radio", "is_paused") | ("radio", "pause") | ("radio", "resume") => json!({ "yes": false }),
            ("radio", "volume") => json!({ "v": *self.volume.lock().unwrap() }),
            ("radio", "set_volume") => {
                *self.volume.lock().unwrap() = a["v"].as_u64().unwrap_or(0);
                json!({})
            }
            ("radio", "levels") => json!({ "levels": vec![0.4; 28] }),
            ("radio", "cert_problem") => json!({ "problem": null }),
            ("radio", "notice") => json!({ "text": null }),
            ("radio", "allows_host") => json!({ "yes": true }),
            ("radio", "addon_installed") => json!({ "yes": true }),
            ("radio", "url_needs_addon") | ("radio", "failure_needs_addon") => json!({ "yes": false }),
            ("radio", "holder") if self.holder && self.playing.lock().unwrap().is_none() => json!({ "holder": { "says": "mpv is using the sound card", "own_key": null, "outside": [4242, "mpv"] } }),
            ("radio", "holder") => json!({ "holder": null }),
            ("radio", "play") => {
                *self.playing.lock().unwrap() = a["station"]["name"].as_str().map(str::to_string);
                json!({})
            }
            ("radio", "stop") => {
                *self.playing.lock().unwrap() = None;
                json!({})
            }
            ("radio", "search_answer") | ("radio", "stop_answer") => json!({ "answer": null }),
            ("radio", "audit") | ("radio", "search") | ("radio", "search_cancel") | ("radio", "stop_holder") => json!({}),
            _ => return Err("no such call".into()),
        };
        Ok(v.to_string())
    }
}

/// What the radio's screen needs of the host: more than a step of the default budgets (the same the browser host gives the radio tile).
fn generous() -> Budgets {
    Budgets { init_fuel: 4_000_000_000, event_fuel: 4_000_000_000, frame_fuel: 4_000_000_000, wall: std::time::Duration::from_secs(20), max_memory: 64 * 1024 * 1024, max_host_calls: 100_000 }
}

fn runner(wasm: &[u8], core: &Arc<Core>) -> TileRunner {
    let mut r = TileRunner::load(wasm, TileManifest::new("radio", &["radio", "dock"]), generous(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
    r.init(1000, 700, 100, THEME).unwrap();
    r
}

fn texts(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect()
}

fn asked(core: &Core, what: &str) -> usize {
    core.log.lock().unwrap().iter().filter(|l| l.starts_with(what)).count()
}

#[test]
fn radio_as_a_real_wasm_tile_asks_nothing_while_the_module_is_made_loads_the_lists_at_the_first_heartbeat_and_plays_a_station_through_the_core() {
    let Some(wasm) = build_once() else { return };
    assert!(wasm.len() < 6_000_000, "the tile is {} bytes", wasm.len());
    let core = Core::new(false);
    let mut w = runner(&wasm, &core);
    assert!(asked(&core, "radio.languages") == 0 && asked(&core, "radio.mine") == 0, "the person's stations and the lists are not asked while the module is made: {:?}", core.log.lock().unwrap());
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    assert!(asked(&core, "radio.languages") >= 1 && asked(&core, "radio.mine") >= 1 && asked(&core, "radio.state") >= 1, "{:?}", core.log.lock().unwrap());
    let t = texts(&w.frame().unwrap());
    for want in ["Alpha", "Beta", "Alpha One", "Alpha Two"] {
        assert!(t.iter().any(|x| x.contains(want)), "{want} in {t:?}");
    }
    // Enter plays the chosen station: the core is told which one, after the host check
    w.event(&[Event::Key { code: 13, mods: 0, down: true }]).unwrap();
    assert!(asked(&core, "radio.allows_host") >= 1, "{:?}", core.log.lock().unwrap());
    assert!(core.log.lock().unwrap().iter().any(|l| l.starts_with("radio.play") && l.contains("Alpha One") && l.contains("https://alpha.example.org/one.mp3")), "{:?}", core.log.lock().unwrap());
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    // a dialog grows in over the entry: let it finish (F-SDK-811)
    let _ = w.frame().unwrap();
    w.event(&[Event::Tick { dt_ms: 600 }]).unwrap();
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x.contains("A song")), "the player's own title is drawn: {t:?}");
    // the space bar stops it
    w.event(&[Event::Key { code: 32, mods: 0, down: true }]).unwrap();
    assert_eq!(asked(&core, "radio.stop "), 1, "{:?}", core.log.lock().unwrap());
}

#[test]
fn radio_as_a_real_wasm_tile_asks_the_speaker_question_before_it_plays_when_a_program_outside_holds_the_sound() {
    let Some(wasm) = build_once() else { return };
    let core = Core::new(true);
    let mut w = runner(&wasm, &core);
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    w.event(&[Event::Key { code: 13, mods: 0, down: true }]).unwrap();
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    assert_eq!(asked(&core, "radio.play"), 0, "nothing plays before the person answered: {:?}", core.log.lock().unwrap());
    // the question grows in over the host's clock: draw it, let the entry pass, draw it again (F-SDK-811)
    let _ = w.frame().unwrap();
    w.event(&[Event::Tick { dt_ms: 600 }]).unwrap();
    let t = texts(&w.frame().unwrap()).join(" ");
    assert!(t.contains("mpv is using the sound card"), "the question names the program: {t}");
}

#[test]
fn radio_as_a_real_wasm_tile_without_the_capability_is_refused_before_the_core() {
    let Some(wasm) = build_once() else { return };
    let core = Core::new(false);
    let mut r = TileRunner::load(&wasm, TileManifest::new("radio", &["dock"]), generous(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
    r.init(1000, 700, 100, THEME).unwrap();
    r.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    assert_eq!(asked(&core, "radio."), 0, "the core was not reached: {:?}", core.log.lock().unwrap());
    r.frame().unwrap();
}
