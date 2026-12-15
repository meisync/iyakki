// Chat tools of the sound cards and the speech engines (F-SDK-420, 422, 561, 563): the status tools are free, every change asks, the changes end in the same call the
// Settings page makes, a person who is not an administrator is refused, and a wrong argument is refused before anything is done.
#![allow(unused_imports)]
mod moved_names {
    pub use iyakki_chatrun::apps::chat_settings::{arg_bool, no_args, Entry, Env};
    pub use serde_json::json;
    pub use iyakki_chatrun::apps::chat_port::ChatPort;
}
use moved_names::*;
use iyakki_chatrun::apps::chat_soundvoice::*;

use iyakki_agent::agent::{Risk, ToolDef};
use iyakki_core_api::hardware::{Card, Volume};
use iyakki_core_fake::FakeOs;
use iyakki_shared::agent::Tools;
use iyakki_shared::settingstools::SettingsTools;
use std::sync::Arc;

struct NoTools;
impl Tools for NoTools {
    fn defs(&self) -> Vec<ToolDef> {
        vec![]
    }
    fn call(&self, name: &str, _a: &serde_json::Value) -> Result<String, String> {
        Err(format!("no tool {name}"))
    }
    fn describe(&self, name: &str, _a: &serde_json::Value) -> String {
        name.to_string()
    }
}

fn rig(tag: &str, admin: bool) -> (SettingsTools, Arc<FakeOs>, crate::apps::AppCx) {
    let mut cx = crate::apps::tests::cx_with_admin_store(tag);
    let os = Arc::new(FakeOs::new());
    os.hardware_fake().set(|s| s.cards = vec![(Card { index: 0, name: "PCH".into(), long_name: "HDA Intel PCH".into() }, Some(Volume { control: "Master".into(), percent: 60, muted: false })), (Card { index: 1, name: "HDMI".into(), long_name: "HDA ATI HDMI".into() }, None)]);
    cx.os = os.clone();
    let env = Env { dir: cx.data_dir().to_path_buf(), user: cx.session.user.clone(), admin, settings: cx.settings(), audit: Arc::new(|_, _| {}) };
    let t = SettingsTools::new(Arc::new(NoTools), admin, entries(&crate::apps::chat_port::CxChat(&cx), &env));
    (t, os, cx)
}

#[test]
fn the_names_and_the_risks_are_the_ones_the_panels_declare_free_for_a_read_and_an_ask_for_every_change() {
    let (t, _os, _cx) = rig("soundvoice-risk", true);
    let defs = t.defs();
    let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).unwrap_or_else(|| panic!("{n}")).risk;
    for n in ["sound_card_status", "voice_engine_status"] {
        assert_eq!(risk(n), Risk::Safe, "{n}");
    }
    for n in ["sound_card_volume_set", "sound_volume_control_set", "voice_engine_set", "voice_test_sentence"] {
        assert_eq!(risk(n), Risk::Ask, "{n}");
    }
    for n in TOOLS {
        assert!(defs.iter().any(|d| d.spec.name == n), "{n} is offered");
    }
    assert!(PROMPT_RULE.contains("sound_card_status") && PROMPT_RULE.contains("voice_test_sentence"));
}

#[test]
fn the_card_status_lists_each_card_with_its_level_mute_and_volume_control() {
    let (t, os, _cx) = rig("soundvoice-status", true);
    let s = t.call("sound_card_status", &json!({})).unwrap();
    assert!(s.contains("card 0 [PCH] HDA Intel PCH: Master 60%, volume control Automatic"), "{s}");
    assert!(s.contains("card 1 [HDMI] HDA ATI HDMI: no volume control"), "{s}");
    os.hardware_fake().set(|s| s.cards.clear());
    assert_eq!(t.call("sound_card_status", &json!({})).unwrap(), "No sound card was found.");
}

#[test]
fn a_card_volume_is_set_through_the_hardware_and_the_mute_is_made_to_match() {
    let (t, os, _cx) = rig("soundvoice-volume", true);
    let r = t.call("sound_card_volume_set", &json!({"card": 0, "percent": 80})).unwrap();
    assert!(r.contains("Master 80%"), "{r}");
    t.call("sound_card_volume_set", &json!({"card": 0, "muted": true})).unwrap();
    t.call("sound_card_volume_set", &json!({"card": 0, "muted": true})).unwrap();
    assert!(t.call("sound_card_status", &json!({})).unwrap().contains("(muted)"), "asking for the same mute twice does not undo it");
    let calls = os.hardware_fake().calls();
    assert_eq!(calls.iter().filter(|c| c.starts_with("change_volume(0,None)")).count(), 1, "{calls:?}");
    assert!(calls.contains(&"set_volume(0,80)".to_string()));
    // wrong arguments are refused before anything is done
    for bad in [json!({}), json!({"card": 0}), json!({"card": 0, "percent": 101}), json!({"percent": 10})] {
        assert!(t.refusal("sound_card_volume_set", &bad).is_some(), "{bad}");
    }
    assert!(t.call("sound_card_volume_set", &json!({"card": 9, "percent": 10})).is_err(), "a card with no control");
}

#[test]
fn the_volume_control_of_a_card_is_chosen_by_its_id_and_a_wrong_word_is_refused() {
    let (t, _os, cx) = rig("soundvoice-mode", true);
    assert_eq!(t.call("sound_volume_control_set", &json!({"card_id": "PCH", "mode": "Software"})).unwrap(), "Volume control of PCH: Software.");
    assert_eq!(cx.settings().lock().unwrap().get().sound.volume_mode_for("PCH").label(), "Software");
    assert!(t.call("sound_card_status", &json!({})).unwrap().contains("volume control Software"));
    assert!(t.refusal("sound_volume_control_set", &json!({"card_id": "PCH", "mode": "loud"})).is_some());
    assert!(t.refusal("sound_volume_control_set", &json!({"mode": "hardware"})).is_some());
    t.call("sound_volume_control_set", &json!({"card_id": "PCH", "mode": "automatic"})).unwrap();
    assert_eq!(cx.settings().lock().unwrap().get().sound.volume_mode_for("PCH").label(), "Automatic");
}

#[test]
fn a_person_who_is_not_an_administrator_is_not_offered_the_changes() {
    let (t, _os, _cx) = rig("soundvoice-plain", false);
    let names: Vec<String> = t.defs().into_iter().map(|d| d.spec.name).collect();
    for n in ["sound_card_volume_set", "sound_volume_control_set", "voice_engine_set"] {
        assert!(!names.contains(&n.to_string()), "{n} is for administrators");
    }
    assert!(names.contains(&"sound_card_status".to_string()) && names.contains(&"voice_engine_status".to_string()));
}

#[test]
fn the_voice_engine_status_says_when_looking_is_off_and_the_engine_choice_refuses_what_is_not_there() {
    let (t, _os, cx) = rig("soundvoice-voice", true);
    let s = t.call("voice_engine_status", &json!({})).unwrap();
    assert!(!s.is_empty(), "{s}");
    assert!(t.call("voice_engine_set", &json!({"engine": "nonsense"})).unwrap_err().contains("not a speech engine id"));
    assert!(t.call("voice_engine_set", &json!({})).is_err());
    assert_eq!(t.call("voice_engine_set", &json!({"engine": "browser"})).unwrap(), "Text to speech: browser voice.");
    assert!(matches!(cx.settings().lock().unwrap().get().voice.tts, Some(iyakki_shared::voice::SpeechEngine::Browser)));
    assert_eq!(t.call("voice_engine_set", &json!({"engine": "automatic"})).unwrap(), "Text to speech: automatic.");
    assert!(cx.settings().lock().unwrap().get().voice.tts.is_none());
    assert!(t.refusal("voice_test_sentence", &json!({"language": "Klingon"})).is_some());
    assert!(t.call("voice_test_sentence", &json!({})).is_err(), "no engine is ready on a machine in a test");
}
