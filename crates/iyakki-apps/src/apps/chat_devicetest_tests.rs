//! The device-test chat tools (F-SDK-2331) over a fake core: the keyboard light test, the screen dim test, the touch-screen probe and the built-in
//! microphone switch ask first, are for administrators only, reach the machine only through the core's `host()` and leave an audit line by names.
#![allow(unused_imports)]
mod moved_names {
    pub use serde_json::json;
    pub use iyakki_chatrun::apps::chat_themes::{no_args, Entry, Env};
    pub use iyakki_chatrun::apps::chat_port::ChatPort;
}
use moved_names::*;

use std::sync::{Arc, Mutex};

use iyakki_agent::settingstools::Env as AgentEnv;
use iyakki_chatrun::apps::chat_devicetest::*;
use iyakki_core_fake::FakeCore;
use iyakki_shared::agent::{Risk, Tools};
use iyakki_shared::settingstools::SettingsTools;

use crate::apps::tests::{cx_with_admin_store, temp_dir};

struct NoTools;
impl Tools for NoTools {
    fn defs(&self) -> Vec<iyakki_shared::agent::ToolDef> {
        vec![]
    }
    fn call(&self, name: &str, _a: &serde_json::Value) -> Result<String, String> {
        Err(format!("no tool {name}"))
    }
    fn describe(&self, name: &str, _a: &serde_json::Value) -> String {
        name.to_string()
    }
}

fn rig(tag: &str, admin: bool) -> (Arc<FakeCore>, SettingsTools, Arc<Mutex<Vec<String>>>) {
    let core = Arc::new(FakeCore::new());
    core.host_fake().set_t2_microphone_state(iyakki_core_api::T2MicState::Off);
    let mut cx = cx_with_admin_store(tag);
    cx.core = core.clone();
    let dir = temp_dir(&format!("{tag}-dev"));
    let settings = Arc::new(Mutex::new(iyakki_shared::settings::SettingsStore::open(&dir.join("settings.json")).unwrap()));
    let log = Arc::new(Mutex::new(Vec::new()));
    let l2 = log.clone();
    let env = AgentEnv { dir, user: "root".into(), admin, settings: iyakki_shared::settings_ref::SettingsRef::of_store(&settings), audit: Arc::new(move |a, d| l2.lock().unwrap().push(format!("{a} {d}"))) };
    let t = SettingsTools::new(Arc::new(NoTools), admin, entries(&crate::apps::chat_port::CxChat(&cx), &env));
    (core, t, log)
}

#[test]
fn the_tools_are_named_in_the_list_and_the_prompt_and_every_change_asks() {
    let (_, t, _) = rig("dt1", true);
    let defs = t.defs();
    let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).unwrap_or_else(|| panic!("{n} is not offered")).risk;
    assert_eq!(risk("t2_microphone_status"), Risk::Safe);
    for n in ["keyboard_light_test", "screen_dim_test", "touch_screen_probe", "t2_microphone_set"] {
        assert_eq!(risk(n), Risk::Ask, "{n} asks every time");
    }
    for n in TOOLS {
        assert!(defs.iter().any(|d| d.spec.name == n), "{n} is in TOOLS and offered");
        assert!(PROMPT_RULE.contains(n), "{n} is explained in the prompt");
    }
}

#[test]
fn the_tests_and_the_switch_go_through_the_cores_host_and_leave_an_audit_line() {
    let (core, t, log) = rig("dt2", true);
    assert!(t.call("keyboard_light_test", &json!({})).unwrap().contains("Keyboard"));
    assert!(t.call("screen_dim_test", &json!({})).unwrap().contains("Panel"));
    assert!(t.call("touch_screen_probe", &json!({})).unwrap().contains("step 1"), "the default step is the panel");
    assert!(t.call("touch_screen_probe", &json!({"step": 2})).unwrap().contains("step 2"));
    assert!(t.call("t2_microphone_status", &json!({})).unwrap().contains("hidden"));
    t.call("t2_microphone_set", &json!({"on": true})).unwrap();
    assert!(t.call("t2_microphone_status", &json!({})).unwrap().contains("allowed"));
    let dev = core.host_fake().device_log();
    for want in ["backlight test Keyboard", "backlight test Panel", "touch probe 1", "touch probe 2", "t2 microphone on"] {
        assert!(dev.iter().any(|l| l == want), "{want} reached the core: {dev:?}");
    }
    let said = log.lock().unwrap().join("\n");
    for want in ["settings.keyboard.light_test", "settings.display.dim_test", "settings.touch.probe step 2 (chat)", "settings.sound.t2_microphone on (chat)"] {
        assert!(said.contains(want), "{want} is audited: {said}");
    }
}

#[test]
fn a_wrong_step_or_a_missing_choice_is_refused_before_the_machine_is_touched() {
    let (core, t, _) = rig("dt3", true);
    assert!(t.call("touch_screen_probe", &json!({"step": 3})).is_err());
    assert!(t.call("touch_screen_probe", &json!({"step": "x"})).is_err());
    assert!(t.call("t2_microphone_set", &json!({})).is_err());
    assert!(core.host_fake().device_log().is_empty(), "nothing reached the machine");
}

#[test]
fn a_mac_without_the_switch_says_so_and_a_person_who_is_not_an_administrator_is_not_offered_the_changes() {
    let (core, t, _) = rig("dt4", true);
    core.host_fake().set_t2_microphone_state(iyakki_core_api::T2MicState::Absent);
    assert!(t.call("t2_microphone_status", &json!({})).unwrap().contains("no switch"));
    assert!(t.call("t2_microphone_set", &json!({"on": true})).unwrap_err().contains("no switch"));
    let (_, plain, _) = rig("dt5", false);
    let names: Vec<String> = plain.defs().into_iter().map(|d| d.spec.name).collect();
    assert!(names.contains(&"t2_microphone_status".to_string()), "reading is for everyone");
    for n in ["keyboard_light_test", "screen_dim_test", "touch_screen_probe", "t2_microphone_set"] {
        assert!(!names.contains(&n.to_string()), "{n} is for administrators");
    }
}
