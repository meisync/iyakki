// The names of the moved module the test used to take from it with `use super::*` (the module lives in `iyakki-chatrun` now): a glob, so the test's own imports win.
#![allow(unused_imports)]
mod moved_names {
    pub use serde_json::json;
    pub use iyakki_chatrun::apps::chat_port::ChatPort;
    pub use iyakki_chatrun::apps::chat_themes::{Entry, Env};
}
use moved_names::*;
use iyakki_chatrun::apps::chat_widgets::*;
use iyakki_app_widgets::report::Report;

    use crate::apps::chat_port::FakeChatPort;
    use iyakki_core_api::Core;
    use iyakki_core_fake::FakeCore;
    use iyakki_sec::policy::Role;
    use iyakki_shared::agent::{Risk, Tools};
    use iyakki_shared::settings::SettingsStore;
    use iyakki_shared::settingstools::SettingsTools;
    use std::sync::{Arc, Mutex};

    struct NoTools;
    impl iyakki_shared::agent::Tools for NoTools {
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

    fn tools(core: Arc<FakeCore>, user: &str) -> SettingsTools {
        let dir = std::env::temp_dir().join(format!("iyakki-chatwidgets-{user}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let settings = Arc::new(Mutex::new(SettingsStore::open(&dir.join("settings.json")).unwrap()));
        let port = FakeChatPort::new(user, Role::Admin.template(), &dir, core, iyakki_agent_api::SettingsRef::of_store(&settings));
        let env = iyakki_agent::settingstools::Env { dir: dir.clone(), user: user.into(), admin: true, settings: port.settings(), audit: Arc::new(|_: &str, _: &str| {}) };
        SettingsTools::new(Arc::new(NoTools), true, entries(&port, &env))
    }

    fn put(core: &FakeCore, user: &str, r: &Report) {
        core.app_data().set(user, APP, &format!("{REPORTS_DIR}{}.json", r.id), &r.to_json()).unwrap();
        core.app_data().set(user, APP, &format!("{REPORTS_DIR}{}.md", r.id), &r.to_markdown()).unwrap();
    }

    #[test]
    fn the_tool_lists_and_returns_the_persons_own_reports_and_only_reads() {
        let core = Arc::new(FakeCore::new());
        let t = tools(core.clone(), "amy");
        let d = t.defs();
        assert_eq!(d.iter().find(|x| x.spec.name == "widgets_reports").unwrap().risk, Risk::Safe);
        assert_eq!(t.call("widgets_reports", &json!({})).unwrap(), "No reports saved on the bench yet.");
        let a = Report { id: "2026-11-27-1".into(), date: "2026-11-27".into(), component: "ListView".into(), severity: "Major".into(), did: "tapped".into(), happened: "nothing".into(), ..Report::default() };
        let b = Report { id: "2026-11-27-2".into(), date: "2026-11-27".into(), component: "Table".into(), severity: "Minor".into(), ..Report::default() };
        put(&core, "amy", &a);
        put(&core, "amy", &b);
        put(&core, "bob", &Report { id: "2026-11-27-9".into(), component: "Bobs".into(), ..Report::default() });
        let list = t.call("widgets_reports", &json!({})).unwrap();
        assert!(list.starts_with("2 reports:") && list.find("2026-11-27-2").unwrap() < list.find("2026-11-27-1").unwrap() && !list.contains("Bobs"), "{list}");
        let md = t.call("widgets_reports", &json!({"id": "2026-11-27-1"})).unwrap();
        assert!(md.contains("# ListView (Major)") && md.contains("tapped"), "{md}");
        let js = t.call("widgets_reports", &json!({"id": "2026-11-27-1", "format": "json"})).unwrap();
        assert_eq!(Report::from_json(&js).unwrap().component, "ListView");
        assert_eq!(core.app_data().keys("amy", APP).len(), 4, "nothing was written or removed");
    }

    #[test]
    fn another_persons_report_a_bad_id_and_a_path_are_refused() {
        let core = Arc::new(FakeCore::new());
        put(&core, "bob", &Report { id: "2026-11-27-9".into(), component: "Bobs".into(), ..Report::default() });
        let t = tools(core, "amy");
        assert_eq!(t.call("widgets_reports", &json!({"id": "2026-11-27-9"})).unwrap_err(), "no such report");
        for bad in ["../x", "a/b", "2026-11-27-1.json", "x".repeat(40).as_str()] {
            assert!(t.call("widgets_reports", &json!({"id": bad})).unwrap_err().contains("give the report"), "{bad}");
        }
    }

#[test]
fn the_widgets_app_id_the_chat_tools_use_is_the_apps_own() {
    assert_eq!(iyakki_app_widgets::ID, "widgets");
}

#[test]
fn the_report_folder_and_the_ids_the_chat_tools_use_are_the_apps_own() {
    assert_eq!(iyakki_app_widgets::port::REPORTS_DIR, "reports/");
    let kept: Vec<String> = ["reports/2026-11-27-1.json", "reports/2026-11-27-1.md", "reports/2026-11-28-2.json", "reports/2026-11-28-10.json", "marks.txt"].iter().map(|s| s.to_string()).collect();
    assert_eq!(iyakki_app_widgets::report::report_ids(&kept), vec!["2026-11-28-10".to_string(), "2026-11-28-2".to_string(), "2026-11-27-1".to_string()]);
}
