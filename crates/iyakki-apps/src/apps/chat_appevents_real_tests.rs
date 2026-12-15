//! The chat tools of the events apps hear (F-SDK-193, F-SDK-216, F-SDK-201), run over the REAL core services (`AgentCore` over `Services`: the real event
//! engine with its sources, the real action book) and not over `FakeCore` (lane sdk70, 2026-12-13). Not covered: a model choosing the tools, a card drawn on a screen.
//! To remove: delete this file and its `mod` line.

use std::sync::Arc;

use iyakki_agent::agent::{Risk, ToolDef};
use iyakki_chatrun::apps::chat_appevents::entries;
use iyakki_chatrun::apps::chat_settings::Env;
use iyakki_shared::agent::Tools;
use iyakki_shared::settingstools::SettingsTools;
use serde_json::json;

use super::conformance_real::cx;

struct One;
impl Tools for One {
    fn defs(&self) -> Vec<ToolDef> {
        vec![ToolDef { spec: iyakki_agent::chat::ToolSpec { name: "wifi_status".into(), description: "x".into(), schema: json!({"type": "object"}) }, risk: Risk::Safe, untrusted: false }]
    }
    fn call(&self, name: &str, a: &serde_json::Value) -> Result<String, String> {
        if name == "wifi_status" { Ok(format!("connected {a}")) } else { Err(format!("no tool {name}")) }
    }
    fn describe(&self, name: &str, _a: &serde_json::Value) -> String {
        name.to_string()
    }
}

/// The tools over the real core: the person, the real core and the tool stack.
fn rig(tag: &str) -> (SettingsTools, Arc<dyn iyakki_core_api::Core>, String) {
    let mut cx = cx(tag);
    let core: Arc<dyn iyakki_core_api::Core> = Arc::new(iyakki_agent::corehandle::AgentCore::new(iyakki_agent::services::Services::from_handle(&cx.services)));
    cx.core = core.clone();
    let user = cx.session.user.clone();
    let env = Env { dir: cx.data_dir().to_path_buf(), user: user.clone(), admin: true, settings: cx.settings(), audit: Arc::new(|_, _| {}) };
    let t = SettingsTools::new(Arc::new(One), true, entries(&super::chat_port::CxChat(&cx), &env, Arc::new(One)));
    (t, core, user)
}

#[test]
fn the_events_tools_register_list_and_unregister_through_the_real_event_engine() {
    let (t, _core, _user) = rig("real-appev-chat");
    let defs = t.defs();
    let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).unwrap_or_else(|| panic!("{n}")).risk;
    assert_eq!((risk("app_events_list"), risk("app_events_register")), (Risk::Safe, Risk::Ask));
    assert!(t.call("app_events_list", &json!({})).unwrap().contains("No app listens"));
    let cat = t.call("app_events_catalogue", &json!({})).unwrap();
    assert!(cat.contains("power.source v1 [events.power]"), "the real catalogue: {cat}");
    // the real scope check: an app nobody approved cannot hear the event
    let e = t.call("app_events_register", &json!({"app": "ghost-app", "event": "power.source"})).unwrap_err();
    assert!(e.contains("events.power"), "{e}");
    // a built-in app holds the scope in the core's own table
    t.call("app_events_register", &json!({"app": "sample", "event": "power.source"})).unwrap();
    let l = t.call("app_events_list", &json!({})).unwrap();
    assert!(l.contains("sample: power.source") && l.contains("0 waiting"), "{l}");
    t.call("app_events_switch", &json!({"app": "sample", "event": "power.source", "on": false})).unwrap();
    assert!(t.call("app_events_list", &json!({})).unwrap().contains("switched off"));
    t.call("app_events_unregister", &json!({"app": "sample", "event": "power.source"})).unwrap();
    assert!(t.call("app_events_unregister", &json!({"app": "sample", "event": "power.source"})).is_err(), "once");
    assert!(t.call("app_events_list", &json!({})).unwrap().contains("No app listens"));
}

#[test]
fn a_tool_an_app_asked_for_through_the_real_action_book_runs_only_when_the_person_approves() {
    let (t, core, user) = rig("real-appact-chat");
    assert!(t.call("app_actions_pending", &json!({})).unwrap().contains("No app request"));
    let id = core.app_actions().request_tool(&user, "sample", "wifi_status", r#"{"x":1}"#).unwrap();
    let l = t.call("app_actions_pending", &json!({})).unwrap();
    assert!(l.contains("sample asks to run wifi_status") && !l.contains("\"x\""), "arguments are on the card, not in the list: {l}");
    let r = t.call("app_actions_decide", &json!({"id": id, "approve": true})).unwrap();
    assert!(r.contains("connected") && r.contains("for sample"), "{r}");
    assert!(t.call("app_actions_decide", &json!({"id": id, "approve": true})).is_err(), "once");
    let id = core.app_actions().request_tool(&user, "sample", "wifi_status", "").unwrap();
    assert!(t.call("app_actions_decide", &json!({"id": id, "approve": false})).unwrap().contains("dropped"));
    assert!(core.app_actions().pending(&user).is_empty());
    assert!(core.app_actions().request_tool(&user, "ghost-app", "wifi_status", "").unwrap_err().contains("tools.request"));
}

#[test]
fn the_permission_status_names_what_an_app_holds_in_the_real_core_without_values() {
    let (t, core, user) = rig("real-appperm-chat");
    assert!(t.call("app_permissions_status", &json!({"app": "ghost-app"})).unwrap().contains("none told yet"));
    core.app_events().permissions_changed(&user, "sample", &["events.network".to_string()], &[], "administrator", true).unwrap();
    let r = t.call("app_permissions_status", &json!({"app": "sample"})).unwrap();
    assert!(r.contains("sample: holds [") && r.contains("by administrator: granted [events.network]") && r.contains("restart needed"), "{r}");
}
