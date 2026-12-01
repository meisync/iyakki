// The names of the moved module the test used to take from it with `use super::*` (the module lives in `iyakki-chatrun` now): a glob, so the test's own imports win.
#![allow(unused_imports)]
mod moved_names {
    pub use iyakki_chatrun::apps::chat_settings::{arg_bool, arg_str, no_args, Entry, Env};
    pub use iyakki_shared::agent::Tools;
    pub use serde_json::json;
    pub use std::sync::Arc;
    pub use iyakki_chatrun::apps::chat_port::ChatPort;
}
use moved_names::*;
use iyakki_chatrun::apps::chat_appevents::*;

    use iyakki_agent::agent::{Risk, ToolDef};
    use iyakki_core_api::appevents::{payload, AppEvents, Val};
    use iyakki_shared::agent::Tools;
    use iyakki_shared::settingstools::SettingsTools;
    use iyakki_core_fake::FakeCore;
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

    #[test]
    fn the_list_is_free_the_changes_ask_and_everything_goes_through_the_core() {
        let mut cx = crate::apps::tests::cx_with_admin_store("appev-chat");
        let core = Arc::new(FakeCore::new());
        cx.core = core.clone();
        let user = cx.session.user.clone();
        let env = Env { dir: cx.data_dir().to_path_buf(), user: user.clone(), admin: true, settings: cx.settings(), audit: Arc::new(|_, _| {}) };
        let t = SettingsTools::new(Arc::new(NoTools), true, entries(&crate::apps::chat_port::CxChat(&cx), &env, Arc::new(NoTools)));
        let defs = t.defs();
        let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).unwrap_or_else(|| panic!("{n}")).risk;
        for n in ["app_events_list", "app_events_catalogue"] {
            assert_eq!(risk(n), Risk::Safe, "{n}");
        }
        for n in ["app_events_register", "app_events_unregister", "app_events_switch", "app_events_replay_missed"] {
            assert_eq!(risk(n), Risk::Ask, "{n}");
        }
        assert_eq!(defs.iter().filter(|d| d.spec.name.starts_with("app_events_")).count(), TOOLS.len() - 4);
        let f = core.app_events_fake();
        assert!(t.call("app_events_list", &json!({})).unwrap().contains("No app"));
        assert!(t.call("app_events_register", &json!({"app": "notes", "event": "power.source"})).unwrap_err().contains("events.power"), "the scope is the core's rule");
        f.grant("notes", "events.power");
        t.call("app_events_register", &json!({"app": "notes", "event": "power.source"})).unwrap();
        let l = t.call("app_events_list", &json!({})).unwrap();
        assert!(l.contains("notes: power.source") && l.contains("0 waiting"), "{l}");
        f.emit("power.source", Some(&user), payload(&[("source", Val::Text("battery".into()))])).unwrap();
        assert!(t.call("app_events_list", &json!({})).unwrap().contains("1 waiting"));
        t.call("app_events_switch", &json!({"app": "notes", "event": "power.source", "on": false})).unwrap();
        assert!(t.call("app_events_list", &json!({})).unwrap().contains("switched off"));
        assert!(t.call("app_events_switch", &json!({"app": "notes", "event": "power.source", "on": "no"})).is_err());
        t.call("app_events_switch", &json!({"app": "notes", "event": "power.source", "on": true})).unwrap();
        f.start(&user, "notes");
        f.emit("power.source", Some(&user), payload(&[("source", Val::Text("ac".into()))])).unwrap();
        f.poll(&user, "notes", 9);
        let r = t.call("app_events_replay_missed", &json!({"app": "notes"})).unwrap();
        assert!(r.contains("1 events wait"), "{r}");
        assert_eq!(f.poll(&user, "notes", 9)[0].late, true);
        assert!(t.call("app_events_catalogue", &json!({})).unwrap().contains("power.source v1 [events.power]"));
        t.call("app_events_unregister", &json!({"app": "notes", "event": "power.source"})).unwrap();
        assert!(t.call("app_events_unregister", &json!({"app": "notes", "event": "power.source"})).is_err());
    }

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

    #[test]
    fn a_tool_an_app_asked_for_runs_only_when_the_person_approves_the_card_and_never_by_the_app() {
        use iyakki_core_api::AppActions;
        let mut cx = crate::apps::tests::cx_with_admin_store("appact-chat");
        let core = Arc::new(FakeCore::new());
        cx.core = core.clone();
        let user = cx.session.user.clone();
        let env = Env { dir: cx.data_dir().to_path_buf(), user: user.clone(), admin: true, settings: cx.settings(), audit: Arc::new(|_, _| {}) };
        let t = SettingsTools::new(Arc::new(One), true, entries(&crate::apps::chat_port::CxChat(&cx), &env, Arc::new(One)));
        let defs = t.defs();
        let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).unwrap_or_else(|| panic!("{n}")).risk;
        assert_eq!((risk("app_actions_pending"), risk("app_actions_decide")), (Risk::Safe, Risk::Ask));
        assert_eq!((risk("app_permissions_status"), risk("app_permissions_set")), (Risk::Safe, Risk::Ask));
        let f = core.app_actions_fake();
        assert!(t.call("app_actions_pending", &json!({})).unwrap().contains("No app request"));
        f.grant("notes", "tools.request");
        let id = f.request_tool(&user, "notes", "wifi_status", r#"{"x":1}"#).unwrap();
        let l = t.call("app_actions_pending", &json!({})).unwrap();
        assert!(l.contains("notes asks to run wifi_status") && !l.contains("\"x\""), "arguments are on the card, not in the list: {l}");
        let card = t.describe("app_actions_decide", &json!({"id": id, "approve": true}));
        assert!(card.contains("Run wifi_status for notes") && card.contains("{\"x\":1}"), "{card}");
        let r = t.call("app_actions_decide", &json!({"id": id, "approve": true})).unwrap();
        assert!(r.contains("connected") && r.contains("for notes"), "{r}");
        assert!(t.call("app_actions_decide", &json!({"id": id, "approve": true})).is_err(), "once");
        // a decline drops it and runs nothing; a request for a tool that does not exist fails and is gone
        let id = f.request_tool(&user, "notes", "wifi_status", "").unwrap();
        assert!(t.call("app_actions_decide", &json!({"id": id, "approve": false})).unwrap().contains("dropped"));
        let id = f.request_tool(&user, "notes", "rm_everything", "").unwrap();
        assert!(t.call("app_actions_decide", &json!({"id": id, "approve": true})).unwrap_err().contains("no tool"));
        assert!(f.pending(&user).is_empty());
    }

    #[test]
    fn the_permission_status_lists_what_an_app_holds_and_the_last_change_without_values() {
        let mut cx = crate::apps::tests::cx_with_admin_store("appperm-chat");
        let core = Arc::new(FakeCore::new());
        cx.core = core.clone();
        let user = cx.session.user.clone();
        let env = Env { dir: cx.data_dir().to_path_buf(), user: user.clone(), admin: true, settings: cx.settings(), audit: Arc::new(|_, _| {}) };
        let t = SettingsTools::new(Arc::new(One), true, entries(&crate::apps::chat_port::CxChat(&cx), &env, Arc::new(One)));
        assert!(t.call("app_permissions_status", &json!({})).unwrap().contains("No app has"));
        let f = core.app_events_fake();
        f.grant("notes", "events.network");
        f.permissions_changed(&user, "notes", &["events.network".to_string()], &[], "administrator", true).unwrap();
        let r = t.call("app_permissions_status", &json!({"app": "notes"})).unwrap();
        assert!(r.contains("notes: holds [events.network]") && r.contains("by administrator: granted [events.network]") && r.contains("restart needed"), "{r}");
        assert!(t.call("app_permissions_status", &json!({})).unwrap().contains("notes:"));
        assert!(t.call("app_permissions_status", &json!({"app": "ghost"})).unwrap().contains("none told yet"));
    }

    #[test]
    fn the_person_takes_a_permission_away_by_chat_and_the_app_hears_it_and_gets_it_back() {
        let mut cx = crate::apps::tests::cx_with_admin_store("appperm-set");
        let core = Arc::new(FakeCore::new());
        cx.core = core.clone();
        let user = cx.session.user.clone();
        let env = Env { dir: cx.data_dir().to_path_buf(), user: user.clone(), admin: true, settings: cx.services.settings(), audit: Arc::new(|_, _| {}) };
        let t = SettingsTools::new(Arc::new(One), true, entries(&crate::apps::chat_port::CxChat(&cx), &env, Arc::new(One)));
        let f = core.app_events_fake();
        f.grant("sample", "events.network");
        f.register(&user, "sample", "connectivity.changed", "").unwrap();
        f.start(&user, "sample");
        assert!(t.describe("app_permissions_set", &json!({"app": "sample", "permission": "events.network", "allow": false})).contains("Take away events.network from sample"));
        t.call("app_permissions_set", &json!({"app": "sample", "permission": "events.network", "allow": false})).unwrap();
        let got = f.poll(&user, "sample", 5);
        assert!(got[0].payload["revoked"] == iyakki_core_api::appevents::Val::Text("events.network".into()));
        assert!(f.list(&user, "sample").is_empty());
        assert!(t.call("app_permissions_status", &json!({"app": "sample"})).unwrap().contains("holds []"));
        t.call("app_permissions_set", &json!({"app": "sample", "permission": "events.network", "allow": true})).unwrap();
        assert!(t.call("app_permissions_status", &json!({"app": "sample"})).unwrap().contains("events.network"));
        assert!(t.call("app_permissions_set", &json!({"app": "sample", "permission": "bogus", "allow": false})).is_err());
    }
