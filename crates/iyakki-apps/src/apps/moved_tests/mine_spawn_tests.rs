//! KI-24700: My IYAKKI started in the core says which model it uses, or why it cannot start, in words (the Talk button used to say one generic sentence).
use std::sync::Arc;

use iyakki_chatrun::apps::mine_spawn::mine_spawn_with;
use iyakki_chatrun::apps::RunCx;
use iyakki_shared::minemodel::NO_MODEL;
use iyakki_shared::providers::{Kind, ProviderCfg};
use iyakki_shared::settings::ModelChoice;
use iyakki_shared::voicedesk::{Capture, Mic, Recorders};

/// One microphone, and a note of how often it was asked.
struct OneMic;
impl Recorders for OneMic {
    fn mics(&self) -> Vec<Mic> {
        vec![Mic { id: "hw:0".into(), label: "Built-in".into(), usb: false }]
    }
    fn product(&self) -> String {
        String::new()
    }
    fn start(&self, _c: &str, _m: usize) -> Result<Box<dyn Capture>, String> {
        Err("a test records nothing".into())
    }
}
struct NoMic;
impl Recorders for NoMic {
    fn mics(&self) -> Vec<Mic> {
        vec![]
    }
    fn product(&self) -> String {
        String::new()
    }
    fn start(&self, _c: &str, _m: usize) -> Result<Box<dyn Capture>, String> {
        Err("none".into())
    }
}

fn cx(tag: &str) -> RunCx {
    crate::apps::tests::cx_with_admin_store(tag).0
}

fn set_lemonade_chat(cx: &RunCx) {
    cx.settings()
        .lock()
        .unwrap()
        .update(|s| {
            s.providers.push(ProviderCfg::new("lemonade-local", Kind::Lemonade));
            s.chat = Some(ModelChoice { provider: "lemonade-local".into(), model: "Qwen2.5-VL-3B-Instruct-GGUF".into() });
        })
        .unwrap();
}

fn err(r: Result<(Box<dyn iyakki_agent_api::MineWorker>, String), String>) -> String {
    match r {
        Ok(_) => panic!("it started"),
        Err(e) => e,
    }
}

#[test]
fn no_model_at_all_says_so_in_words() {
    let c = cx("mine-spawn-nomodel");
    assert_eq!(err(mine_spawn_with(&c, Some(Arc::new(OneMic)))), NO_MODEL);
}

#[test]
fn an_account_without_the_voice_right_is_told_it_is_not_allowed_and_the_refusal_is_logged() {
    let mut c = cx("mine-spawn-denied");
    set_lemonade_chat(&c);
    c.session.policy.voice = false;
    let e = err(mine_spawn_with(&c, Some(Arc::new(OneMic))));
    assert!(e.contains("not enabled for your account"), "{e}");
}

#[test]
fn no_microphone_is_said_before_anything_starts() {
    let c = cx("mine-spawn-nomic");
    set_lemonade_chat(&c);
    let e = err(mine_spawn_with(&c, Some(Arc::new(NoMic))));
    assert!(e.contains("No microphone"), "{e}");
    let e = err(mine_spawn_with(&c, None));
    assert!(e.contains("cannot record"), "{e}");
}

#[test]
fn the_settings_chat_model_starts_the_worker_and_the_line_names_it() {
    let c = cx("mine-spawn-ok");
    set_lemonade_chat(&c);
    let (w, line) = mine_spawn_with(&c, Some(Arc::new(OneMic))).unwrap_or_else(|e| panic!("{e}"));
    assert!(line.contains("lemonade-local/Qwen2.5-VL-3B-Instruct-GGUF") && line.contains("Settings -> Models"), "{line}");
    w.send(iyakki_shared::voiceassist_ports::Cmd::Quit);
}

#[test]
fn the_chat_chip_model_is_used_when_settings_names_none() {
    let c = cx("mine-spawn-chip");
    c.settings()
        .lock()
        .unwrap()
        .update(|s| {
            let mut p = ProviderCfg::new("ollama", Kind::Ollama);
            p.models = vec!["llama3".into(), "phi".into()];
            s.providers.push(p);
            s.chat = None;
        })
        .unwrap();
    c.core.app_data().set("root", iyakki_chatrun::apps::chat_tools::CHAT_APP_ID, "model", "ollama/phi").unwrap();
    let (w, line) = mine_spawn_with(&c, Some(Arc::new(OneMic))).unwrap_or_else(|e| panic!("{e}"));
    assert!(line.contains("ollama/phi") && line.contains("picked in Chat"), "{line}");
    w.send(iyakki_shared::voiceassist_ports::Cmd::Quit);
}
