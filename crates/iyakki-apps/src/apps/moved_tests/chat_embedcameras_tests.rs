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

    // D-CAM-CONSENT-CHOICES-1211 (written first): the kept camera yes answers are reachable by chat. Listing is free; taking one back asks a card; there is
    // no tool that adds or widens one (only the card at a view does, so no model can grant itself a camera).
    #[test]
    fn the_kept_camera_yes_answers_can_be_listed_and_taken_back_by_chat_and_never_widened() {
        let mut cx = crate::apps::tests::cx_with_admin_store("embed-cams-grants-chat");
        let core = Arc::new(FakeCore::new());
        cx.core = core.clone();
        let user = cx.session.user.clone();
        core.cameras_fake().add(FakeCam::new("front", "Front door", &user));
        let env = Env { dir: cx.data_dir().to_path_buf(), user: user.clone(), admin: true, settings: cx.settings(), audit: Arc::new(|_, _| {}) };
        let t = SettingsTools::new(Arc::new(NoTools), true, entries(&crate::apps::chat_port::CxChat(&cx), &env));
        let defs = t.defs();
        let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).unwrap_or_else(|| panic!("{n}")).risk;
        assert_eq!(risk("embedded_cameras_grants"), Risk::Safe);
        assert_eq!(risk("embedded_cameras_grant_remove"), Risk::Ask);
        assert!(defs.iter().all(|d| !d.spec.name.contains("grant_add") && !d.spec.name.contains("grant_set")), "no tool widens a grant");
        assert!(t.call("embedded_cameras_grants", &json!({})).unwrap().contains("No app"), "nothing kept yet");
        let v = core.cameras().open(&user, "stereo", &ViewSpec { cameras: vec!["front".into()], ..Default::default() }).unwrap();
        let call = match core.cameras().events(&user, &v.id).remove(0) {
            iyakki_core_api::cameras::CamEvent::Approval { call, .. } => call,
            e => panic!("{e:?}"),
        };
        core.cameras().decide_scope(&user, &v.id, &call, iyakki_core_api::cameras::GrantScope::Always).unwrap();
        let l = t.call("embedded_cameras_grants", &json!({})).unwrap();
        assert!(l.contains("stereo") && l.contains("Front door") && l.contains("always"), "{l}");
        assert!(t.call("embedded_cameras_grant_remove", &json!({})).is_err(), "the app is named");
        assert!(t.call("embedded_cameras_grant_remove", &json!({"app": "nothing"})).is_err());
        let r = t.call("embedded_cameras_grant_remove", &json!({"app": "stereo"})).unwrap();
        assert!(r.contains("stereo") && r.contains("asks"), "{r}");
        assert!(core.cameras().camera_grants(&user).is_empty());
        assert!(t.call("embedded_cameras_grants", &json!({})).unwrap().contains("No app"));
    }

    // D-CAM-CONSENT-ALL-1212 (written first): every feature has a chat tool. camera_consent_status is free; camera_consent_set and camera_consent_revoke
    // ask a card (the person's own press: the chat card gate refuses a paired computer, see chat_card_gate_tests); a model never grants without that card.
    #[test]
    fn the_camera_consent_tools_status_is_free_set_and_revoke_ask_and_work_per_app_and_scope() {
        let mut cx = crate::apps::tests::cx_with_admin_store("embed-cams-consent-chat");
        let core = Arc::new(FakeCore::new());
        cx.core = core.clone();
        let user = cx.session.user.clone();
        core.cameras_fake().add(FakeCam::new("front", "Front door", &user));
        core.cameras_fake().add(FakeCam::new("yard", "Yard", &user));
        let env = Env { dir: cx.data_dir().to_path_buf(), user: user.clone(), admin: true, settings: cx.settings(), audit: Arc::new(|_, _| {}) };
        let t = SettingsTools::new(Arc::new(NoTools), true, entries(&crate::apps::chat_port::CxChat(&cx), &env));
        let defs = t.defs();
        let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).unwrap_or_else(|| panic!("{n}")).risk;
        assert_eq!(risk("camera_consent_status"), Risk::Safe);
        assert_eq!(risk("camera_consent_set"), Risk::Ask);
        assert_eq!(risk("camera_consent_revoke"), Risk::Ask);
        let s = t.call("camera_consent_status", &json!({})).unwrap();
        assert!(s.contains("No app has a kept yes") && s.contains("Just this once"), "the four answers are named: {s}");
        // set: always for one named camera; session for all; while-open and unknown scopes and cameras are refused
        assert!(t.call("camera_consent_set", &json!({"app": "stereo", "scope": "forever"})).is_err(), "unknown scope");
        assert!(t.call("camera_consent_set", &json!({"app": "stereo", "scope": "once"})).is_err(), "once is a card-only answer");
        assert!(t.call("camera_consent_set", &json!({"app": "stereo", "scope": "always", "cameras": ["nobody"]})).is_err());
        let r = t.call("camera_consent_set", &json!({"app": "stereo", "scope": "always", "cameras": ["Front door"]})).unwrap();
        assert!(r.contains("stereo") && r.contains("always"), "{r}");
        t.call("camera_consent_set", &json!({"app": "cameras", "scope": "session"})).unwrap();
        let s = t.call("camera_consent_status", &json!({})).unwrap();
        assert!(s.contains("stereo: Front door (always)") && s.contains("cameras: Front door, Yard (this session)"), "{s}");
        let g = core.cameras().camera_grants(&user);
        assert_eq!(g.len(), 2, "{g:?}");
        // revoke is per app and leaves the other
        let r = t.call("camera_consent_revoke", &json!({"app": "stereo"})).unwrap();
        assert!(r.contains("stereo"), "{r}");
        assert_eq!(core.cameras().camera_grants(&user).len(), 1);
        assert!(t.call("camera_consent_revoke", &json!({"app": "stereo"})).is_err(), "nothing left to take back");
        assert!(t.call("camera_consent_revoke", &json!({})).is_err());
    }
