//! CHAT built as a real WASM tile (src/guest.rs, `--features tile`) and run in the real sandbox through the tile host against a SCRIPTED core: the `assistant`,
//! `runs`, `clipboard` and `home` domains are answered by this file, not by the real core (the real tile host is tested in `iyakki-agent`,
//! `webservice/tiles_tests.rs`). The test builds the guest with the installed wasm32 target (offline) and says why it skipped when that target is not installed.
use iyakki_tile_abi::{Color, DisplayList, Event, Op};
use iyakki_tile_host::{Budgets, ServiceBackend, TileManifest, TileRunner};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};

const THEME: Event = Event::Theme { dark: false, accent: Color(40, 110, 220, 255), background: Color(245, 245, 245, 255), foreground: Color(20, 20, 20, 255) };

const CAPS: [&str; 11] = ["assistant", "runs.list", "runs.get", "clipboard.copy", "clipboard.paste", "home", "app", "dictation", "rag.passages", "voice", "dock"];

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
        None => (std::env::temp_dir().join(format!("iyakki-app-chat-wasm-{}", std::process::id())), true),
    };
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .args(["build", "--release", "--lib", "--offline", "--target", "wasm32-unknown-unknown", "-p", "iyakki-app-chat", "--features", "tile"])
        .env("CARGO_TARGET_DIR", &dir)
        .env_remove("RUSTFLAGS")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo starts");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let bytes = std::fs::read(dir.join("wasm32-unknown-unknown/release/iyakki_app_chat.wasm")).expect("the wasm file");
    if own {
        let _ = std::fs::remove_dir_all(&dir);
    }
    Some(bytes)
}

#[derive(Default)]
struct Core {
    log: Mutex<Vec<String>>,
    out: Mutex<Vec<Value>>,
}

impl ServiceBackend for Core {
    fn call(&self, d: &str, m: &str, j: &str) -> Result<String, String> {
        self.log.lock().unwrap().push(format!("{d}.{m} {j}"));
        let a: Value = serde_json::from_str(j).map_err(|_| "bad json".to_string())?;
        let v = match (d, m) {
            ("dock", _) => json!({}),
            ("assistant", "models") => json!([{"id": "default", "label": "Settings model"}]),
            ("assistant", "roles") => json!([{"id": "assistant", "label": "Assistant"}]),
            ("assistant", "open") => json!({"id": "as-1", "resumed": false}),
            ("assistant", "send") => {
                self.out.lock().unwrap().push(json!({"type": "final", "text": format!("# Answer\n- you said **{}**", a["text"].as_str().unwrap_or(""))}));
                json!({"ok": true})
            }
            ("assistant", "poll") => Value::Array(std::mem::take(&mut *self.out.lock().unwrap())),
            ("assistant", "history") => json!([]),
            ("assistant", _) => json!({"ok": true}),
            ("runs", "list") => json!({"runs": [{"id": "r1", "status": "completed", "prompt": "what is the weather", "started": 5}]}),
            ("runs", "get") => json!({"id": "r1", "status": "completed", "done": true, "lines": ["assistant: sunny", "answer: sunny"]}),
            ("clipboard", "paste") => json!({"ok": true, "text": "pasted"}),
            ("clipboard", _) => json!({"ok": true}),
            // F-SDK-3504: the narrow door of My documents; an empty question is the probe and searches nothing
            ("rag", "passages") => json!({"passages": if a["question"].as_str().unwrap_or("").trim().is_empty() { vec![] } else { vec![json!({"source": "sample-ops.md", "text": "The deploy key is kept in the vault."})] }}),
            _ => return Err("no such call".into()),
        };
        Ok(v.to_string())
    }
}

fn runner(wasm: &[u8], core: &Arc<Core>, w: i32, h: i32) -> TileRunner {
    let mut r = TileRunner::load(wasm, TileManifest::new("chat-sdk", &CAPS), Budgets::default(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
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
fn chat_as_a_real_wasm_tile_opens_at_the_first_heartbeat_sends_a_message_and_draws_the_answer_with_its_marks_taken_out() {
    let Some(wasm) = build_once() else { return };
    assert!(wasm.len() < 4_000_000, "the tile is {} bytes", wasm.len());
    let core = Arc::new(Core::default());
    // F-SDK-5701: the list of chats is a tree at the left: a row is one line and may be cut, so the words are found by their first part
    let mut w = runner(&wasm, &core, 1400, 800);
    assert!(!asked(&core, "assistant."), "nothing is asked of the assistant while the module is made: {:?}", core.log.lock().unwrap());
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    assert!(asked(&core, "assistant.open"), "{:?}", core.log.lock().unwrap());
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x.contains("what is the")), "the earlier conversation is listed: {t:?}");
    assert!(core.log.lock().unwrap().iter().any(|l| l.starts_with("runs.list")));
    w.event(&[Event::TextInput { text: "hello".into() }]).unwrap();
    w.event(&[Event::Key { code: 13, mods: 0, down: true }]).unwrap();
    for _ in 0..4 {
        w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    }
    {
        let log = core.log.lock().unwrap();
        assert!(log.iter().any(|l| l.starts_with("assistant.send") && l.contains("\"text\":\"hello\"")), "{log:?}");
        // nothing but the plain message went: no tools limit, no file
        assert!(!log.iter().any(|l| l.contains("iyakki.tools") || l.starts_with("home.")), "{log:?}");
    }
    let t = texts(&w.frame().unwrap());
    assert!(t.iter().any(|x| x == "Answer"), "the heading is drawn without its mark: {t:?}");
    assert!(t.iter().any(|x| x.trim() == "hello"), "the bold word is drawn: {t:?}");
    assert!(!t.iter().any(|x| x.contains("# Answer") || x.contains("**")), "marks left: {t:?}");
}

// F-SDK-3504: the real tile draws the My documents chip because the host answers the narrow door, asks nothing of `rag` but `passages`, and a manifest that does not name
// `rag.passages` is refused before the core, so no chip is drawn and the core is never reached.
#[test]
fn chat_as_a_real_wasm_tile_offers_my_documents_only_through_the_narrow_rag_passages_door() {
    let Some(wasm) = build_once() else { return };
    let core = Arc::new(Core::default());
    let mut w = runner(&wasm, &core, 1400, 800);
    w.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    let t = texts(&w.frame().unwrap()).join(" | ");
    assert!(t.contains("My documents"), "the chip is drawn: {t}");
    {
        let log = core.log.lock().unwrap();
        assert!(log.iter().any(|l| l.starts_with("rag.passages") && l.contains("\"question\":\"\"")), "{log:?}");
        assert!(log.iter().filter(|l| l.starts_with("rag.")).all(|l| l.starts_with("rag.passages")), "nothing else of rag is asked: {log:?}");
    }
    // a manifest without the narrow door: refused before the core, no chip
    let core = Arc::new(Core::default());
    let caps: Vec<&str> = CAPS.iter().copied().filter(|c| *c != "rag.passages").collect();
    let mut r = TileRunner::load(&wasm, TileManifest::new("chat-sdk", &caps), Budgets::default(), Some(core.clone() as Arc<dyn ServiceBackend>), 7).expect("the host accepts the tile");
    r.init(1400, 800, 100, THEME).unwrap();
    r.event(&[Event::Tick { dt_ms: 100 }]).unwrap();
    assert!(!texts(&r.frame().unwrap()).join(" | ").contains("My documents"));
    assert!(!asked(&core, "rag."), "the core was not reached: {:?}", core.log.lock().unwrap());
}
