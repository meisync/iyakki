// The names of the moved module the test used to take from it with `use super::*` (the module lives in `iyakki-chatrun` now): a glob, so the test's own imports win.
#![allow(unused_imports)]
mod moved_names {
    pub use iyakki_chatrun::apps::chat_settings::{arg_bool, no_args, Entry, Env};
    pub use serde_json::json;
    pub use iyakki_chatrun::apps::chat_port::ChatPort;
}
use moved_names::*;
use iyakki_chatrun::apps::chat_embedmedia::*;

    use iyakki_shared::agent::{Risk, ToolDef};
    use iyakki_shared::agent::{Tools};
    use iyakki_shared::settingstools::SettingsTools;
    use iyakki_core_api::media::{MediaSource, MediaSpec};
    use iyakki_core_api::Core;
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
    fn the_status_is_free_the_switch_asks_and_off_stops_the_players_through_the_core() {
        let mut cx = crate::apps::tests::cx_with_admin_store("embed-media-chat");
        let core = Arc::new(FakeCore::new());
        cx.core = core.clone();
        let user = cx.session.user.clone();
        core.media_fake().add_file(&user, "a.mp3", 5000, false);
        let env = Env { dir: cx.data_dir().to_path_buf(), user: user.clone(), admin: true, settings: cx.settings(), audit: Arc::new(|_, _| {}) };
        let t = SettingsTools::new(Arc::new(NoTools), true, entries(&crate::apps::chat_port::CxChat(&cx), &env));
        let defs = t.defs();
        let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).unwrap_or_else(|| panic!("{n}")).risk;
        assert_eq!(risk("embedded_media_status"), Risk::Safe);
        assert_eq!(risk("embedded_media_set"), Risk::Ask);
        core.media().open(&user, "sample", &MediaSpec::new(MediaSource::Home { name: "a.mp3".into() })).unwrap();
        let s = t.call("embedded_media_status", &json!({})).unwrap();
        assert!(s.contains("are on for you") && s.contains("One player is open"), "{s}");
        let r = t.call("embedded_media_set", &json!({"on": false})).unwrap();
        assert!(r.contains("off"), "{r}");
        assert!(!core.media().enabled(&user));
        assert_eq!(core.media().open_sessions(&user), 0, "the open player was stopped");
        assert!(t.call("embedded_media_status", &json!({})).unwrap().contains("off"));
        assert!(t.call("embedded_media_set", &json!({"on": "yes"})).is_err());
    }
