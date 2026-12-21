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

    // D-CAM-WEBRTC-1216 (written first): the camera WebRTC choices are reachable by chat. Status is free and honest (engine and sender not built); set asks a
    // card, takes a camera by name or id, refuses a camera the person may not watch or share, and audits.
    #[test]
    fn the_camera_webrtc_tools_status_is_free_set_asks_and_changes_the_persons_own_choice() {
        let mut cx = crate::apps::tests::cx_with_admin_store("embed-cams-webrtc-chat");
        let core = Arc::new(FakeCore::new());
        cx.core = core.clone();
        let user = cx.session.user.clone();
        core.cameras_fake().add(FakeCam::new("front", "Front door", &user));
        core.cameras_fake().add(FakeCam::new("eve", "Eve garage", "eve"));
        let env = Env { dir: cx.data_dir().to_path_buf(), user: user.clone(), admin: true, settings: cx.settings(), audit: Arc::new(|_, _| {}) };
        let t = SettingsTools::new(Arc::new(NoTools), true, entries(&crate::apps::chat_port::CxChat(&cx), &env));
        let defs = t.defs();
        let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).unwrap_or_else(|| panic!("{n}")).risk;
        assert_eq!(risk("camera_webrtc_status"), Risk::Safe);
        assert_eq!(risk("camera_webrtc_set"), Risk::Ask);
        let s = t.call("camera_webrtc_status", &json!({})).unwrap();
        assert!(s.contains("Front door: off") && s.contains("Engine not built here") && s.contains("Stream sender not built yet"), "{s}");
        assert!(!s.contains("Eve garage"), "another person's camera is not listed: {s}");
        let r = t.call("camera_webrtc_set", &json!({"camera": "front door", "setting": "browser_calls"})).unwrap();
        assert!(r.contains("Front door") && r.contains("Browser"), "{r}");
        assert_eq!(core.cameras().webrtc_browser_camera(&user).as_deref(), Some("front"));
        assert!(t.call("camera_webrtc_status", &json!({})).unwrap().contains("Front door: Browser calls"));
        t.call("camera_webrtc_set", &json!({"camera": "front", "setting": "share_on"})).unwrap();
        assert!(t.call("camera_webrtc_status", &json!({})).unwrap().contains("sharing on"));
        assert!(t.call("camera_webrtc_set", &json!({"camera": "Eve garage", "setting": "browser_calls"})).is_err());
        assert!(t.call("camera_webrtc_set", &json!({"camera": "front", "setting": "dance"})).is_err(), "unknown setting");
        assert!(t.call("camera_webrtc_set", &json!({"setting": "share_on"})).is_err(), "a camera is named");
        t.call("camera_webrtc_set", &json!({"setting": "browser_none"})).unwrap();
        t.call("camera_webrtc_set", &json!({"camera": "front", "setting": "share_off"})).unwrap();
        assert!(core.cameras().webrtc_browser_camera(&user).is_none());
        assert!(t.call("camera_webrtc_status", &json!({})).unwrap().contains("Front door: off"));
    }

    fn mode(w: u32, h: u32, f: &str, fps: &[f32]) -> iyakki_core_api::cameras::ModeInfo {
        iyakki_core_api::cameras::ModeInfo { width: w, height: h, format: f.into(), fps: fps.to_vec() }
    }

    fn stereo_tools(tag: &str) -> (SettingsTools, Arc<FakeCore>, Arc<std::sync::Mutex<Vec<String>>>) {
        let mut cx = crate::apps::tests::cx_with_admin_store(tag);
        let core = Arc::new(FakeCore::new());
        cx.core = core.clone();
        let user = cx.session.user.clone();
        let all = vec![mode(3840, 1080, "MJPEG", &[60.0, 30.0]), mode(1920, 1080, "MJPEG", &[60.0, 30.0]), mode(1920, 1080, "YUYV", &[5.0])];
        core.cameras_fake().add(FakeCam::new("usb:video0", "Stereo Camera (Left)", &user).with_modes(all.clone()));
        core.cameras_fake().add(FakeCam::new("usb:video2", "Stereo Camera (Right)", &user).with_modes(all.clone()));
        core.cameras_fake().add(FakeCam::new("front", "Front door", &user));
        core.cameras_fake().add_pair(iyakki_core_api::cameras::StereoInfo { id: "stereo:video0+video2".into(), name: "Stereo Camera".into(), kind: "two_devices".into(), left: "usb:video0".into(), right: "usb:video2".into(), basis: "the names say left and right".into(), modes: all });
        let lines = Arc::new(std::sync::Mutex::new(Vec::new()));
        let l2 = lines.clone();
        let env = Env { dir: cx.data_dir().to_path_buf(), user, admin: true, settings: cx.settings(), audit: Arc::new(move |e, d| l2.lock().unwrap().push(format!("{e}|{d}"))) };
        (SettingsTools::new(Arc::new(NoTools), true, entries(&crate::apps::chat_port::CxChat(&cx), &env)), core, lines)
    }

    #[test]
    fn the_camera_modes_are_read_free_and_name_the_rates_the_pairs_and_the_choice() {
        let (t, core, _) = stereo_tools("cam-modes-read");
        let defs = t.defs();
        assert_eq!(defs.iter().find(|d| d.spec.name == "camera_modes").unwrap().risk, Risk::Safe);
        let s = t.call("camera_modes", &json!({})).unwrap();
        assert!(s.contains("usb:video0") && s.contains("1920x1080 MJPEG 60/30") && s.contains("1920x1080 YUYV 5"), "{s}");
        assert!(s.contains("stereo:video0+video2") && s.contains("two cameras") && s.contains("3840x1080 MJPEG 60/30"), "{s}");
        assert!(!s.contains("front"), "a camera with no modes is not listed: {s}");
        assert!(s.contains("untrusted"), "device text is marked: {s}");
        // nothing plugged in: a plain sentence, not an empty list
        core.cameras_fake().add(FakeCam::new("usb:video9", "Other", "somebody-else").with_modes(vec![]));
    }

    #[test]
    fn switching_a_camera_mode_asks_and_reports_what_was_asked_granted_and_measured() {
        let (t, core, lines) = stereo_tools("cam-modes-set");
        let defs = t.defs();
        assert_eq!(defs.iter().find(|d| d.spec.name == "camera_mode_set").unwrap().risk, Risk::Ask);
        core.cameras_fake().set_measured("usb:video0", 58.9);
        let r = t.call("camera_mode_set", &json!({"camera": "usb:video0", "width": 1920, "height": 1080, "format": "mjpeg", "fps": "highest"})).unwrap();
        assert!(r.contains("asked 60") && r.contains("granted 60") && r.contains("measured 58.9"), "{r}");
        let r = t.call("camera_mode_set", &json!({"camera": "usb:video0", "width": 1920, "height": 1080, "fps": 30, "measure": false})).unwrap();
        assert!(r.contains("asked 30") && r.contains("not measured"), "{r}");
        // the pair, with a number given as text too
        let r = t.call("camera_mode_set", &json!({"camera": "stereo:video0+video2", "width": 3840, "height": 1080, "fps": "60"})).unwrap();
        assert!(r.contains("stereo:video0+video2") && r.contains("3840x1080"), "{r}");
        assert!(lines.lock().unwrap().iter().any(|l| l.starts_with("settings.cameras|") && l.contains("usb:video0")), "{:?}", lines.lock().unwrap());
        // refusals are sentences
        let e = t.call("camera_mode_set", &json!({"camera": "usb:video0", "width": 1920, "height": 1080, "fps": 144})).unwrap_err();
        assert!(e.contains("1920x1080"), "{e}");
        assert!(t.call("camera_mode_set", &json!({"camera": "usb:video0", "width": "wide", "height": 1080})).is_err());
        assert!(t.call("camera_mode_set", &json!({"camera": "usb:video0", "width": 1920})).is_err(), "both sides of the size");
        assert!(t.call("camera_mode_set", &json!({"width": 1920, "height": 1080})).is_err(), "which camera");
        assert!(t.call("camera_mode_set", &json!({"camera": "usb:video0", "width": 1920, "height": 1080, "fps": "fast"})).is_err());
        assert!(t.call("camera_mode_set", &json!({"camera": "front", "width": 1920, "height": 1080})).is_err(), "a camera with no modes");
        let d = t.describe("camera_mode_set", &json!({"camera": "usb:video0", "width": 1920, "height": 1080, "fps": "highest"}));
        assert!(d.contains("usb:video0") && d.contains("1920x1080") && d.contains("opens the camera"), "{d}");
    }

    /// F-STEREO-11 (written first): the guided calibration by chat. One card (the tool's) starts it with the printed board's defaults (7 x 10 squares,
    /// 25 mm, 28 pairs); the status is free and says the counter, what to change and why a picture was refused; stop needs no card; the board to
    /// print is saved into the person's Documents (asks).
    #[test]
    fn the_guided_calibration_starts_on_one_card_says_its_counter_by_chat_and_prints_the_board() {
        let mut cx = crate::apps::tests::cx_with_admin_store("stereo-guided-chat");
        let core = Arc::new(FakeCore::new());
        cx.core = core.clone();
        let who = cx.session.user.clone();
        let env = Env { dir: cx.data_dir().to_path_buf(), user: who.clone(), admin: true, settings: cx.settings(), audit: Arc::new(|_, _| {}) };
        let t = SettingsTools::new(Arc::new(NoTools), true, entries(&crate::apps::chat_port::CxChat(&cx), &env));
        let defs = t.defs();
        let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).unwrap_or_else(|| panic!("{n}")).risk;
        assert_eq!(risk("stereo_calibrate_guided"), Risk::Ask);
        assert_eq!(risk("stereo_board_print"), Risk::Ask);
        assert_eq!(risk("stereo_calibrate_status"), Risk::Safe);
        let pair = "stereo:video0";
        let d = t.describe("stereo_calibrate_guided", &json!({"pair": pair}));
        assert!(d.contains(pair) && d.contains("28") && d.contains("10 x 7") && d.contains("25 mm"), "{d}");
        assert!(t.describe("stereo_calibrate_guided", &json!({"pair": pair, "stop": true})).starts_with("Stop"));
        // the board is fixed (owner 2026-12-20): another size is refused in a plain sentence before anything starts, the right one is just accepted
        for bad in [json!({"pair": pair, "inner_cols": 2}), json!({"pair": pair, "square_mm": 30}), json!({"pair": pair, "inner_rows": 5})] {
            let e = t.call("stereo_calibrate_guided", &bad).unwrap_err();
            assert!(e.contains("fixed") && e.contains("25 mm") && e.contains("found by itself"), "{e}");
            assert!(t.call("stereo_board_print", &bad).unwrap_err().contains("fixed"));
        }
        let schema = defs.iter().find(|d| d.spec.name == "stereo_calibrate_guided").unwrap().spec.schema.to_string();
        assert!(!schema.contains("inner_cols") && !schema.contains("square_mm"), "no board size is offered: {schema}");
        assert!(t.call("stereo_calibrate_guided", &json!({"pair": pair, "inner_cols": 9, "inner_rows": 6, "square_mm": 25})).is_ok(), "the fixed size itself is harmless");
        assert!(t.call("stereo_calibrate_guided", &json!({"pair": pair, "stop": true})).is_ok());
        let s = t.call("stereo_calibrate_guided", &json!({"pair": pair})).unwrap();
        assert!(s.contains("started") && s.contains("28"), "{s}");
        core.stereo_fake().give(&who, iyakki_core_fake::stereo::boxes_pair(1));
        let st = t.call("stereo_calibrate_status", &json!({"pair": pair})).unwrap();
        assert!(st.contains("of 28"), "{st}");
        assert!(st.contains("refused") || st.contains("Refused"), "a picture without the board says why: {st}");
        // the size of each eye and how wide the board was seen, so a person far away hears to come closer (2026-12-19, written first)
        assert!(st.contains("each eye") && st.contains("no board seen") && st.contains(" px in this "), "the eye size and the board seen are said: {st}");
        let stop = t.call("stereo_calibrate_guided", &json!({"pair": pair, "stop": true})).unwrap();
        assert!(stop.contains("Stopped"), "{stop}");
        let p = t.call("stereo_board_print", &json!({})).unwrap();
        assert!(p.contains("Documents/stereo-board-7x10-25mm-a4.svg") && p.contains("100"), "{p}");
        assert!(t.describe("stereo_board_print", &json!({"letter": true})).contains("Letter"));
    }

    #[test]
    fn the_stereo_reads_are_free_the_marks_and_the_calibration_ask_and_every_number_carries_its_error() {
        let mut cx = crate::apps::tests::cx_with_admin_store("stereo-chat");
        let core = Arc::new(FakeCore::new());
        cx.core = core.clone();
        let who = cx.session.user.clone();
        let lines = Arc::new(std::sync::Mutex::new(Vec::new()));
        let l2 = lines.clone();
        let env = Env { dir: cx.data_dir().to_path_buf(), user: who.clone(), admin: true, settings: cx.settings(), audit: Arc::new(move |e, d| l2.lock().unwrap().push(format!("{e}|{d}"))) };
        let t = SettingsTools::new(Arc::new(NoTools), true, entries(&crate::apps::chat_port::CxChat(&cx), &env));
        let defs = t.defs();
        let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).unwrap_or_else(|| panic!("{n}")).risk;
        for n in ["stereo_distance", "stereo_lines", "stereo_map"] {
            assert_eq!(risk(n), Risk::Safe, "{n}");
        }
        for n in ["stereo_mark", "stereo_calibrate"] {
            assert_eq!(risk(n), Risk::Ask, "{n}");
        }
        let pair = "stereo:video0+video2";
        // no camera open: the sentence says how to get a picture
        let e = t.call("stereo_distance", &json!({"pair": pair, "box": [0.25, 0.35, 0.4, 0.65]})).unwrap_err();
        assert!(e.contains("open the Stereo app"), "{e}");
        core.stereo_fake().give(&who, iyakki_core_fake::stereo::boxes_pair(1));
        // not calibrated yet: the answer says it is an estimate
        let r = t.call("stereo_distance", &json!({"pair": pair, "box": [0.25, 0.35, 0.4, 0.65]})).unwrap();
        assert!(r.contains(" m, plus or minus ") && r.contains("estimate only"), "{r}");
        t.call("stereo_calibrate", &json!({"pair": pair, "focal_px": 500, "focal_width": 320, "baseline_mm": 100})).unwrap();
        let r = t.call("stereo_distance", &json!({"pair": pair, "box": [0.25, 0.35, 0.4, 0.65]})).unwrap();
        assert!(r.starts_with("2.0") || r.starts_with("1.9"), "{r}");
        assert!(r.contains("calibrated by the person"), "{r}");
        // a mark, found marks and a removal
        let m = t.call("stereo_mark", &json!({"pair": pair, "label": "chair", "box": [0.25, 0.35, 0.4, 0.65]})).unwrap();
        assert!(m.contains("\"chair\"") && m.contains(" m, plus or minus "), "{m}");
        assert!(t.call("stereo_distance", &json!({"pair": pair})).unwrap().contains("chair"));
        let a = t.call("stereo_mark", &json!({"pair": pair, "auto": true})).unwrap();
        assert!(a.contains("found by itself"), "{a}");
        assert!(t.call("stereo_mark", &json!({"pair": pair, "remove": 1})).unwrap().contains("removed"));
        assert!(t.call("stereo_mark", &json!({"pair": pair, "label": "x"})).is_err(), "a box is needed");
        assert!(t.call("stereo_distance", &json!({"pair": pair, "box": [0.5, 0.5, 0.4, 0.9]})).is_err());
        // calibrate with a known object, reset, and refusals
        let c = t.call("stereo_calibrate", &json!({"pair": pair, "box": [0.25, 0.35, 0.4, 0.65], "known_m": 2.0})).unwrap();
        assert!(c.contains("focal length"), "{c}");
        assert!(t.call("stereo_calibrate", &json!({"pair": pair, "reset": true})).unwrap().contains("estimate only"));
        assert!(t.call("stereo_calibrate", &json!({"pair": pair, "focal_px": "long"})).is_err());
        // lines and the map on a picture with no paint and no ground: plain sentences, nothing invented
        assert!(t.call("stereo_lines", &json!({"pair": pair})).unwrap().contains("No lines found"));
        assert!(t.call("stereo_map", &json!({"pair": pair})).unwrap().contains("No map"));
        // the describe lines for the asking tools name the pair
        assert!(t.describe("stereo_mark", &json!({"pair": pair, "label": "chair"})).contains("chair"));
        assert!(t.describe("stereo_calibrate", &json!({"pair": pair, "known_m": 2.0})).contains("2 m"));
        assert!(lines.lock().unwrap().iter().any(|l| l.contains("Stereo marks changed")) && lines.lock().unwrap().iter().any(|l| l.contains("Stereo calibration changed")));
    }

#[test]
fn every_stereo_tool_the_skill_names_exists_and_the_skill_names_every_stereo_tool() {
    let skill = include_str!("../../../../../dist/skills/iyakki-stereo.md");
    for t in TOOLS.iter().filter(|t| t.starts_with("stereo_")) {
        assert!(skill.contains(t), "the skill teaches {t}");
    }
    for w in skill.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|w| w.starts_with("stereo_")) {
        assert!(TOOLS.contains(&w), "the skill names a tool that does not exist: {w}");
    }
}
