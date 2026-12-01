// The names of the moved module the test used to take from it with `use super::*` (the module lives in `iyakki-chatrun` now): a glob, so the test's own imports win.
#![allow(unused_imports)]
mod moved_names {
    pub use iyakki_chatrun::apps::chat_settings::{arg_bool, no_args, Entry, Env};
    pub use serde_json::json;
    pub use iyakki_chatrun::apps::chat_port::ChatPort;
}
use moved_names::*;
use iyakki_chatrun::apps::chat_embedcameras::*;

    use iyakki_shared::agent::{Tools};
    use iyakki_agent::agent::{Risk, ToolDef};
    use iyakki_shared::settingstools::SettingsTools;
    use iyakki_core_api::cameras::{ViewSpec};
    use iyakki_core_api::Core;
    use iyakki_core_fake::{FakeCam, FakeCore};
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
    fn the_status_is_free_the_switch_asks_and_off_closes_the_views_through_the_core() {
        let mut cx = crate::apps::tests::cx_with_admin_store("embed-cams-chat");
        let core = Arc::new(FakeCore::new());
        cx.core = core.clone();
        let user = cx.session.user.clone();
        core.cameras_fake().add(FakeCam::new("front", "Front door", &user));
        let env = Env { dir: cx.data_dir().to_path_buf(), user: user.clone(), admin: true, settings: cx.settings(), audit: Arc::new(|_, _| {}) };
        let t = SettingsTools::new(Arc::new(NoTools), true, entries(&crate::apps::chat_port::CxChat(&cx), &env));
        let defs = t.defs();
        let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).unwrap_or_else(|| panic!("{n}")).risk;
        assert_eq!(risk("embedded_cameras_status"), Risk::Safe);
        assert_eq!(risk("embedded_cameras_set"), Risk::Ask);
        core.cameras().open(&user, "sample", &ViewSpec { cameras: vec!["front".into()], ..Default::default() }).unwrap();
        let s = t.call("embedded_cameras_status", &json!({})).unwrap();
        assert!(s.contains("are on for you") && s.contains("One view is open"), "{s}");
        let r = t.call("embedded_cameras_set", &json!({"on": false})).unwrap();
        assert!(r.contains("off"), "{r}");
        assert!(!core.cameras().enabled(&user));
        assert_eq!(core.cameras().open_views(&user), 0, "the open view was closed");
        assert!(core.cameras().open(&user, "sample", &ViewSpec { cameras: vec!["front".into()], ..Default::default() }).is_err());
        assert!(t.call("embedded_cameras_status", &json!({})).unwrap().contains("off"));
        assert!(t.call("embedded_cameras_set", &json!({"on": "yes"})).is_err());
    }
