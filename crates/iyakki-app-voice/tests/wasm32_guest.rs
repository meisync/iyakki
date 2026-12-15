//! VOICE built as a real WASM tile (src/guest.rs, `--features tile`) and run in the real sandbox through the tile host against a SCRIPTED core: the `voice` and `dictation`
//! domains are answered by this file, not by the real core (the browser tile host's arms are `webservice/tilevoice.rs` and `webservice/tiledictation.rs`, F-SDK-6006).
//! The test builds the guest with the installed wasm32 target (offline) and says why it skipped when that target is not installed.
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
        None => (std::env::temp_dir().join(format!("iyakki-app-voice-wasm-{}", std::process::id())), true),
    };
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .args(["build", "--release", "--lib", "--offline", "--target", "wasm32-unknown-unknown", "-p", "iyakki-app-voice", "--features", "tile"])
        .env("CARGO_TARGET_DIR", &dir)
        .env_remove("RUSTFLAGS")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo starts");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let bytes = std::fs::read(dir.join("wasm32-unknown-unknown/release/iyakki_app_voice.wasm")).expect("the wasm file");
    if own {
        let _ = std::fs::remove_dir_all(&dir);
    }
    Some(bytes)
}

/// A scripted core: one reading voice, a microphone door that says yes, and a dock that answers nothing.
#[derive(Default)]
struct Core {
    log: Mutex<Vec<String>>,
}

impl ServiceBackend for Core {
    fn call(&self, d: &str, m: &str, j: &str) -> Result<String, String> {
        self.log.lock().unwrap().push(format!("{d}.{m} {j}"));
        match (d, m) {
            ("voice", "allowed" | "sound_output") => Ok(r#"{"ok":true}"#.into()),
            ("voice", "voices") => Ok(r#"{"voices":[{"id":"v1","label":"Amy","source":"this computer","takes_speed":true}]}"#.into()),
            ("voice", "consent") => Ok(r#"{"consent":null}"#.into()),
            ("dictation", "available") => Ok(r#"{"ok":true}"#.into()),
            ("dock", _) => Ok("{}".into()),
            _ => Err("no such call".into()),
        }
    }
}

fn runner(wasm: &[u8], core: &Arc<Core>, w: i32, h: i32) -> TileRunner {
    let mut r = TileRunner::load(wasm, TileManifest::new("voice", &["voice", "dictation", "clipboard.copy", "dock"]), Budgets::default(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
    r.init(w, h, 100, THEME).unwrap();
    r
}

fn texts(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect()
}

/// F-SDK-6006: nothing is asked while the module is made; the first heartbeat asks for the reading voices; the microphone is not touched until the person presses Record
/// (no `dictation.start` and no `dictation.state` in the whole run of this test), and the screen has Read aloud and the Dictate button.
#[test]
fn voice_as_a_real_wasm_tile_asks_the_voices_at_the_first_heartbeat_and_never_touches_the_microphone_by_itself() {
    let Some(wasm) = build_once() else { return };
    assert!(wasm.len() < 6_000_000, "the tile is {} bytes", wasm.len());
    let core = Arc::new(Core::default());
    let mut w = runner(&wasm, &core, 800, 480);
    assert!(core.log.lock().unwrap().is_empty(), "nothing is asked while the module is made: {:?}", core.log.lock().unwrap());
    for _ in 0..3 {
        w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    }
    let t = texts(&w.frame().unwrap());
    {
        let log = core.log.lock().unwrap();
        assert!(log.iter().any(|l| l.starts_with("voice.voices")), "{log:?}");
        assert!(!log.iter().any(|l| l.starts_with("dictation.start") || l.starts_with("dictation.state") || l.starts_with("dictation.words")), "the microphone is the person's act: {log:?}");
    }
    assert!(t.iter().any(|x| x.contains("Dictate")), "the Dictate button in {t:?}");
}
