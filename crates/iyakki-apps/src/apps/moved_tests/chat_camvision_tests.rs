// The names of the moved module the test used to take from it with `use super::*` (the module lives in `iyakki-chatrun` now): a glob, so the test's own imports win.
#![allow(unused_imports)]
mod moved_names {
    pub use iyakki_shared::settingstools::{Entry};
    pub use iyakki_shared::settingstools::{no_args};
    pub use iyakki_chatrun::apps::chat_settings::Env;
    pub use serde_json::json;
    pub use iyakki_chatrun::apps::chat_port::ChatPort;
}
use moved_names::*;
use iyakki_chatrun::apps::chat_camvision::*;

    use iyakki_shared::agent::{Risk, ToolDef};
    use iyakki_shared::agent::{Tools};
    use iyakki_shared::settingstools::SettingsTools;
    use serde_json::Value;
    use std::sync::{Arc, Mutex};

    struct NoTools;
    impl Tools for NoTools {
        fn defs(&self) -> Vec<ToolDef> {
            vec![]
        }
        fn call(&self, name: &str, _a: &Value) -> Result<String, String> {
            Err(format!("no tool {name}"))
        }
        fn describe(&self, name: &str, _a: &Value) -> String {
            name.to_string()
        }
    }

    #[test]
    fn status_is_free_changing_asks_and_the_choice_is_kept_and_audited() {
        let cx = crate::apps::tests::cx_with_admin_store("chatcamvision");
        cx.services.on_login("root", "rootpass12", true);
        let audits = Arc::new(Mutex::new(Vec::new()));
        let a2 = audits.clone();
        let settings = Arc::new(Mutex::new(iyakki_shared::settings::SettingsStore::open(&cx.data_dir().join("settings.json")).unwrap()));
        let env = Env { dir: cx.data_dir().to_path_buf(), user: "root".into(), admin: true, settings: iyakki_shared::settings_ref::SettingsRef::of_store(&settings), audit: Arc::new(move |a, d| a2.lock().unwrap().push(format!("{a} {d}"))) };
        let t = SettingsTools::new(Arc::new(NoTools), true, entries(&crate::apps::chat_port::CxChat(&cx), &env));
        let d = t.defs();
        assert_eq!(d.iter().find(|x| x.spec.name == "camera_vision_status").unwrap().risk, Risk::Safe);
        assert_eq!(d.iter().find(|x| x.spec.name == "camera_vision_set").unwrap().risk, Risk::Ask);
        assert!(t.call("camera_vision_status", &json!({})).unwrap().contains("are off"));
        assert!(t.call("camera_vision_set", &json!({})).is_err());
        assert!(t.call("camera_vision_set", &json!({"on": true})).unwrap().contains("picture of each single motion event goes to it"));
        assert!(iyakki_shared::camvision::Setting::load(cx.data_dir(), "root").on);
        assert!(t.call("camera_vision_status", &json!({})).unwrap().contains("are on"));
        assert!(audits.lock().unwrap().iter().any(|a| a == "settings.cameras.vision on"));
        t.call("camera_vision_set", &json!({"on": false})).unwrap();
        assert!(!iyakki_shared::camvision::Setting::load(cx.data_dir(), "root").on);
    }
