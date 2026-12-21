//! F-DEV-26..31: the test-tooling verbs of developer mode at the device's routes, without a network and without a screen: the new kinds of
//! `/v1/dev/input` (wheel, pinch, drag, hold, press, move, release, key chords), the switch guard of a press that travels, the test surface
//! route and the client's requests. The shell side (what each queued event becomes) is tested in `iyakki-shell` (`devinput.rs`).
//! To remove: this file and its `mod` line in `mod.rs`.

use std::cell::RefCell;

use iyakki_sec::policy::Role;
use serde_json::{json, Value};

use super::cli::Args;
use super::input::{InputEv, PointerStep};
use super::scopes::Scope;
use super::state::{self, Raw, RawWidget, Rect};
use super::tests_adb::{call, call_audited, key, rig};
use super::*;

fn admin() -> iyakki_sec::policy::Policy {
    Role::Admin.template()
}

fn body(o: &api::Out) -> String {
    String::from_utf8_lossy(&o.body).to_string()
}

fn args(words: &[&str]) -> Args {
    Args::parse(&words.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap()
}

#[test]
fn the_new_gestures_are_validated_and_queued_as_what_was_asked() {
    let r = rig("devtools-queue");
    let (a, k) = (admin(), key("laptop", "root", &[Scope::Input]));
    let send = |b: Value| call(&r, &k, &a, "POST", "/v1/dev/input", &[], b.to_string().as_bytes()).unwrap();
    for b in [
        json!({"kind":"wheel","x":300,"y":400,"dy":-3}),
        json!({"kind":"wheel","x":300,"y":400,"dx":2}),
        json!({"kind":"pinch","x":640,"y":360,"from":100,"to":150,"ms":300}),
        json!({"kind":"drag","x1":10,"y1":20,"x2":110,"y2":220,"hold":600,"ms":500}),
        json!({"kind":"drag","x1":10,"y1":400,"x2":10,"y2":100,"finger":true}),
        json!({"kind":"hold","x":50,"y":60,"ms":800}),
        json!({"kind":"press","x":1,"y":2}),
        json!({"kind":"move","x":3,"y":4}),
        json!({"kind":"release","x":5,"y":6}),
        json!({"kind":"key","name":"ctrl+shift+l"}),
        json!({"kind":"key","name":"alt+2"}),
    ] {
        let o = send(b.clone());
        assert_eq!(o.status, 200, "{b}: {}", body(&o));
    }
    assert_eq!(
        input::take(&r.dir),
        vec![
            InputEv::Wheel(300, 400, -3, 0),
            InputEv::Wheel(300, 400, 0, 2),
            InputEv::Pinch(640, 360, 1000, 1500, 300),
            InputEv::Drag(10, 20, 110, 220, 600, 500, false),
            InputEv::Drag(10, 400, 10, 100, 0, 400, true),
            InputEv::Drag(50, 60, 50, 60, 800, 0, false),
            InputEv::Pointer(PointerStep::Press, 1, 2),
            InputEv::Pointer(PointerStep::Move, 3, 4),
            InputEv::Pointer(PointerStep::Release, 5, 6),
            InputEv::Key("ctrl+shift+l".into()),
            InputEv::Key("alt+2".into()),
        ]
    );
    for bad in [
        json!({"kind":"wheel","x":300,"y":400}),
        json!({"kind":"wheel","x":300,"y":400,"dy":51}),
        json!({"kind":"wheel","x":-1,"y":400,"dy":1}),
        json!({"kind":"pinch","x":1,"y":1,"from":100,"to":100}),
        json!({"kind":"pinch","x":1,"y":1,"from":100,"to":900}),
        json!({"kind":"pinch","x":1,"y":1,"from":5,"to":100}),
        json!({"kind":"pinch","x":1,"y":1,"from":100,"to":200,"ms":5001}),
        json!({"kind":"drag","x1":1,"y1":1,"x2":2}),
        json!({"kind":"drag","x1":1,"y1":1,"x2":2,"y2":2,"hold":5001}),
        json!({"kind":"drag","x1":1,"y1":1,"x2":2,"y2":2,"ms":10001}),
        json!({"kind":"hold","x":1}),
        json!({"kind":"press","x":1,"y":99999}),
        json!({"kind":"key","name":"shift+f5"}),
        json!({"kind":"key","name":"fn+power"}),
        // the two that are not inputs cannot be sent as one
        json!({"kind":"surface","w":640,"h":480}),
        json!({"kind":"shot","scale":2}),
    ] {
        let o = send(bad.clone());
        assert_eq!(o.status, 422, "{bad}: {}", body(&o));
    }
    assert!(input::take(&r.dir).is_empty(), "nothing invalid was queued");
}

#[test]
fn every_new_verb_needs_the_input_scope_is_audited_under_its_own_name_and_stops_at_a_card_or_a_password_field() {
    let r = rig("devtools-audit");
    let a = admin();
    let no = key("laptop", "root", &[Scope::Debug, Scope::Files]);
    for (path, b) in [("/v1/dev/input", json!({"kind":"wheel","x":1,"y":1,"dy":1})), ("/v1/dev/surface", json!({"w":640,"h":480}))] {
        let o = call(&r, &no, &a, "POST", path, &[], b.to_string().as_bytes()).unwrap();
        assert_eq!(o.status, 403, "{path}");
        assert!(body(&o).contains("input"), "{}", body(&o));
    }
    assert!(input::take(&r.dir).is_empty());
    let k = key("laptop", "root", &[Scope::Input]);
    let lines: RefCell<Vec<(String, String)>> = RefCell::new(Vec::new());
    let audit = |action: &str, detail: &str| lines.borrow_mut().push((action.to_string(), detail.to_string()));
    let send = |path: &str, b: Value| call_audited(&r, &k, &a, &audit, "POST", path, &[], b.to_string().as_bytes()).unwrap();
    assert_eq!(send("/v1/dev/input", json!({"kind":"wheel","x":7,"y":8,"dy":-2})).status, 200);
    assert_eq!(send("/v1/dev/input", json!({"kind":"pinch","x":7,"y":8,"from":100,"to":200})).status, 200);
    assert_eq!(send("/v1/dev/input", json!({"kind":"drag","x1":1,"y1":2,"x2":3,"y2":4,"finger":true})).status, 200);
    assert_eq!(send("/v1/dev/input", json!({"kind":"hold","x":1,"y":2})).status, 200);
    assert_eq!(send("/v1/dev/input", json!({"kind":"press","x":1,"y":2})).status, 200);
    assert_eq!(send("/v1/dev/input", json!({"kind":"key","name":"Ctrl+2"})).status, 200);
    assert_eq!(send("/v1/dev/surface", json!({"w":640,"h":480,"seconds":60})).status, 200);
    let got: Vec<(String, String)> = lines.borrow().clone();
    let names: Vec<&str> = got.iter().map(|(a, _)| a.as_str()).collect();
    assert_eq!(names, vec!["devmode.input.wheel", "devmode.input.pinch", "devmode.input.drag", "devmode.input.hold", "devmode.input.press", "devmode.input", "devmode.surface"]);
    assert!(got[0].1.contains("wheel -2 up") && got[0].1.contains("7,8"), "{:?}", got[0]);
    assert!(got[2].1.starts_with("finger drag 1,2 to 3,4"), "{:?}", got[2]);
    assert!(got[3].1.starts_with("hold 1,2"), "{:?}", got[3]);
    assert_eq!(got[6].1, "test surface 640x480 for 60 s");
    input::take(&r.dir);
    // an approval card or a password field on the screen: a gesture is refused like a tap
    input::set_approval_card(&r.dir, true);
    let o = send("/v1/dev/input", json!({"kind":"drag","x1":1,"y1":2,"x2":3,"y2":4}));
    assert_eq!(o.status, 403);
    assert!(body(&o).contains("approval"), "{}", body(&o));
    input::set_approval_card(&r.dir, false);
    input::set_secret_focus(&r.dir, true);
    assert_eq!(send("/v1/dev/input", json!({"kind":"wheel","x":1,"y":1,"dy":1})).status, 403);
    input::set_secret_focus(&r.dir, false);
    assert!(input::take(&r.dir).is_empty());
}

#[test]
fn a_test_surface_is_bounded_in_size_and_time_and_reset_asks_for_the_real_screen() {
    let r = rig("devtools-surface");
    let (a, k) = (admin(), key("laptop", "root", &[Scope::Input]));
    let send = |b: Value| call(&r, &k, &a, "POST", "/v1/dev/surface", &[], b.to_string().as_bytes()).unwrap();
    assert_eq!(send(json!({"w":360,"h":740})).status, 200);
    assert_eq!(send(json!({"w":800,"h":480,"seconds":30})).status, 200);
    assert_eq!(send(json!({"reset":true})).status, 200);
    assert_eq!(input::take(&r.dir), vec![InputEv::Surface(360, 740, 600), InputEv::Surface(800, 480, 30), InputEv::Surface(0, 0, 0)]);
    for bad in [json!({"w":100,"h":480}), json!({"w":640,"h":100}), json!({"w":9000,"h":480}), json!({"w":640,"h":480,"seconds":5}), json!({"w":640,"h":480,"seconds":4000}), json!({"w":640}), json!({})] {
        let o = send(bad.clone());
        assert_eq!(o.status, 422, "{bad}: {}", body(&o));
    }
    assert!(input::take(&r.dir).is_empty());
}

#[test]
fn a_press_that_travels_is_refused_on_a_switch_and_a_finger_drag_or_force_goes_through() {
    let r = rig("devtools-switch");
    let (a, k) = (admin(), key("laptop", "root", &[Scope::Input, Scope::Debug]));
    // the screen: a switch row and a plain row under it
    let rect = |y: f32| Rect { x: 100.0, y, w: 600.0, h: 48.0 };
    let raw = Raw {
        app: "Settings".into(),
        page: "Search".into(),
        size: (1280, 720),
        hits: vec![("Suggestions".to_string(), rect(100.0)), ("About".to_string(), rect(200.0))],
        widgets: vec![RawWidget { rect: rect(100.0), name: "Suggestions".into(), role: "switch".into(), state: 0, value: "off".into() }, RawWidget { rect: rect(200.0), name: "About".into(), role: "button".into(), state: 0, value: String::new() }],
        ..Default::default()
    };
    state::local_heartbeat(&r.dir);
    state::local_publish(&r.dir, &raw);
    let send = |b: Value| call(&r, &k, &a, "POST", "/v1/dev/input", &[], b.to_string().as_bytes()).unwrap();
    for b in [json!({"kind":"swipe","x1":300,"y1":120,"x2":300,"y2":20}), json!({"kind":"drag","x1":300,"y1":120,"x2":300,"y2":20}), json!({"kind":"press","x":300,"y":120}), json!({"kind":"hold","x":300,"y":120})] {
        let o = send(b.clone());
        assert_eq!(o.status, 403, "{b}: {}", body(&o));
        assert!(body(&o).contains("Suggestions") && body(&o).contains("--finger"), "{}", body(&o));
    }
    assert!(input::take(&r.dir).is_empty(), "nothing that would toggle the switch was queued");
    // a finger drag makes no press; --force is the tester's own word; a row that is not a switch is free; a tap is a tap
    for b in [
        json!({"kind":"drag","x1":300,"y1":120,"x2":300,"y2":20,"finger":true}),
        json!({"kind":"drag","x1":300,"y1":120,"x2":300,"y2":20,"force":true}),
        json!({"kind":"swipe","x1":300,"y1":220,"x2":300,"y2":20}),
        json!({"kind":"tap","x":300,"y":120}),
        json!({"kind":"move","x":300,"y":120}),
    ] {
        let o = send(b.clone());
        assert_eq!(o.status, 200, "{b}: {}", body(&o));
    }
    assert_eq!(input::take(&r.dir).len(), 5);
    state::clear(&r.dir);
}

#[test]
fn the_client_builds_the_requests_from_the_words_typed() {
    use super::cli_adb::{gesture_body, shot_query, surface_body};
    let g = |w: &[&str]| gesture_body(&args(w));
    assert_eq!(g(&["input", "wheel", "300", "400", "down", "5"]).unwrap().unwrap(), json!({"kind":"wheel","x":300,"y":400,"dy":-5,"dx":0}));
    assert_eq!(g(&["input", "wheel", "300", "400", "up"]).unwrap().unwrap()["dy"], 3);
    assert_eq!(g(&["input", "wheel", "300", "400", "left", "2"]).unwrap().unwrap()["dx"], 2);
    assert!(g(&["input", "wheel", "300", "400", "sideways"]).is_err() && g(&["input", "wheel", "300", "400", "up", "99"]).is_err());
    assert_eq!(g(&["input", "pinch", "640", "360", "100", "150"]).unwrap().unwrap(), json!({"kind":"pinch","x":640,"y":360,"from":100,"to":150,"ms":400}));
    assert_eq!(g(&["input", "drag", "1", "2", "3", "4", "--hold", "600", "--ms", "900", "--finger"]).unwrap().unwrap(), json!({"kind":"drag","x1":1,"y1":2,"x2":3,"y2":4,"hold":600,"ms":900,"finger":true,"force":false}));
    assert_eq!(g(&["input", "drag", "1", "2", "3", "4", "--force"]).unwrap().unwrap()["force"], true);
    assert!(g(&["input", "drag", "1", "2", "3"]).is_err());
    assert_eq!(g(&["input", "hold", "5", "6"]).unwrap().unwrap(), json!({"kind":"hold","x":5,"y":6,"ms":700,"force":false}));
    assert_eq!(g(&["input", "press", "5", "6"]).unwrap().unwrap()["kind"], "press");
    assert_eq!(g(&["input", "chord", "ctrl+shift+l"]).unwrap().unwrap(), json!({"kind":"key","name":"ctrl+shift+l"}));
    // the older inputs are not this function's
    assert!(g(&["input", "tap", "1", "2"]).unwrap().is_none() && g(&["input", "key", "Enter"]).unwrap().is_none());
    assert_eq!(surface_body(&args(&["surface", "640x480"])).unwrap(), json!({"w":640,"h":480,"seconds":600}));
    assert_eq!(surface_body(&args(&["surface", "360X740", "--seconds", "30"])).unwrap(), json!({"w":360,"h":740,"seconds":30}));
    assert_eq!(surface_body(&args(&["surface", "reset"])).unwrap(), json!({"reset":true}));
    assert!(surface_body(&args(&["surface"])).is_err() && surface_body(&args(&["surface", "big"])).is_err());
    assert_eq!(shot_query(&args(&["screenshot", "--scale", "4", "--region", "0,0,1280,720"])).unwrap(), vec![("scale", "4".to_string()), ("region", "0,0,1280,720".to_string())]);
    assert!(shot_query(&args(&["screenshot"])).unwrap().is_empty());
    assert!(shot_query(&args(&["screenshot", "--scale", "9"])).is_err() && shot_query(&args(&["screenshot", "--region", "1,2,3"])).is_err() && shot_query(&args(&["screenshot", "--region", "1,2,0,4"])).is_err());
}

/// KI-22201, KI-22004, KI-19102, F-SDK-6200 (lane devverbs): a right click, a mouse drag with a set number of steps, the text size and the
/// media keys by their short names are verbs of the same input route, with the same scope, switch guard, card and password rules.
#[test]
fn a_right_click_a_stepped_drag_a_text_size_and_media_key_names_are_verbs_of_the_input_route() {
    let r = rig("devverbs-queue");
    let (a, k) = (admin(), key("laptop", "root", &[Scope::Input]));
    let send = |b: Value| call(&r, &k, &a, "POST", "/v1/dev/input", &[], b.to_string().as_bytes()).unwrap();
    for b in [
        json!({"kind":"rightclick","x":300,"y":200}),
        json!({"kind":"drag","x1":330,"y1":152,"x2":800,"y2":200,"steps":12,"ms":600}),
        json!({"kind":"textsize","size":"Large"}),
        json!({"kind":"textsize","size":"1.5"}),
        json!({"kind":"textsize","size":"huge"}),
        json!({"kind":"key","name":"MediaPlayPause"}),
        json!({"kind":"key","name":"VolumeUp"}),
        json!({"kind":"key","name":"mediaprevious"}),
    ] {
        let o = send(b.clone());
        assert_eq!(o.status, 200, "{b}: {}", body(&o));
    }
    assert_eq!(
        input::take(&r.dir),
        vec![
            InputEv::RightClick(300, 200),
            InputEv::Stepped(330, 152, 800, 200, 12, 600),
            InputEv::TextSize(2),
            InputEv::TextSize(3),
            InputEv::TextSize(4),
            InputEv::Key("MediaPlayPause".into()),
            InputEv::Key("VolumeUp".into()),
            InputEv::Key("mediaprevious".into()),
        ]
    );
    for bad in [
        json!({"kind":"rightclick","x":300}),
        json!({"kind":"rightclick","x":300,"y":99999}),
        json!({"kind":"drag","x1":1,"y1":1,"x2":9,"y2":9,"steps":1}),
        json!({"kind":"drag","x1":1,"y1":1,"x2":9,"y2":9,"steps":201}),
        json!({"kind":"textsize","size":"Gigantic"}),
        json!({"kind":"textsize","size":"3"}),
        json!({"kind":"textsize"}),
        json!({"kind":"key","name":"MediaEject"}),
    ] {
        let o = send(bad.clone());
        assert_eq!(o.status, 422, "{bad}: {}", body(&o));
    }
    assert!(input::take(&r.dir).is_empty(), "nothing invalid was queued");
}

#[test]
fn the_new_dev_verbs_need_the_input_scope_have_their_own_audit_names_and_obey_the_card_and_the_switch_guard() {
    let r = rig("devverbs-audit");
    let a = admin();
    for (b, why) in [(json!({"kind":"rightclick","x":1,"y":1}), "rightclick"), (json!({"kind":"textsize","size":"Large"}), "textsize")] {
        let o = call(&r, &key("laptop", "root", &[Scope::Debug]), &a, "POST", "/v1/dev/input", &[], b.to_string().as_bytes()).unwrap();
        assert_eq!(o.status, 403, "{why}");
        assert!(body(&o).contains("input"), "{}", body(&o));
    }
    assert!(input::take(&r.dir).is_empty());
    let k = key("laptop", "root", &[Scope::Input]);
    let lines: RefCell<Vec<(String, String)>> = RefCell::new(Vec::new());
    let audit = |action: &str, detail: &str| lines.borrow_mut().push((action.to_string(), detail.to_string()));
    let send = |b: Value| call_audited(&r, &k, &a, &audit, "POST", "/v1/dev/input", &[], b.to_string().as_bytes()).unwrap();
    assert_eq!(send(json!({"kind":"rightclick","x":3,"y":4})).status, 200);
    assert_eq!(send(json!({"kind":"drag","x1":1,"y1":2,"x2":30,"y2":40,"steps":8})).status, 200);
    assert_eq!(send(json!({"kind":"textsize","size":"Larger"})).status, 200);
    let got: Vec<(String, String)> = lines.borrow().clone();
    let names: Vec<&str> = got.iter().map(|(a, _)| a.as_str()).collect();
    assert_eq!(names, vec!["devmode.input.rightclick", "devmode.input.drag", "devmode.input.textsize"]);
    assert_eq!(got[0].1, "right click 3,4");
    assert!(got[1].1.contains("8 steps"), "{:?}", got[1]);
    assert_eq!(got[2].1, "text size Larger");
    input::take(&r.dir);
    input::set_approval_card(&r.dir, true);
    for b in [json!({"kind":"rightclick","x":3,"y":4}), json!({"kind":"textsize","size":"Large"})] {
        assert_eq!(send(b).status, 403);
    }
    input::set_approval_card(&r.dir, false);
    input::set_secret_focus(&r.dir, true);
    assert_eq!(send(json!({"kind":"rightclick","x":3,"y":4})).status, 403);
    input::set_secret_focus(&r.dir, false);
    assert!(input::take(&r.dir).is_empty());
    // a stepped drag is a press that travels: it is refused when it starts on a switch, unless forced
    let raw = Raw {
        hits: vec![("Suggestions".to_string(), Rect { x: 0.0, y: 100.0, w: 600.0, h: 40.0 })],
        widgets: vec![RawWidget { rect: Rect { x: 0.0, y: 100.0, w: 600.0, h: 40.0 }, name: "Suggestions".into(), role: "switch".into(), state: 0, value: "off".into() }],
        ..Default::default()
    };
    state::local_heartbeat(&r.dir);
    state::local_publish(&r.dir, &raw);
    let o = send(json!({"kind":"drag","x1":300,"y1":120,"x2":300,"y2":20,"steps":6}));
    assert_eq!(o.status, 403, "{}", body(&o));
    assert_eq!(send(json!({"kind":"rightclick","x":300,"y":120})).status, 200, "a right click toggles nothing");
    assert_eq!(send(json!({"kind":"drag","x1":300,"y1":120,"x2":300,"y2":20,"steps":6,"force":true})).status, 200);
    input::take(&r.dir);
    state::clear(&r.dir);
}

#[test]
fn the_client_builds_the_requests_of_the_new_dev_verbs_from_the_words_typed() {
    use super::cli_adb::gesture_body;
    let g = |w: &[&str]| gesture_body(&args(w));
    assert_eq!(g(&["input", "rightclick", "5", "6"]).unwrap().unwrap(), json!({"kind":"rightclick","x":5,"y":6,"force":false}));
    assert!(g(&["input", "rightclick", "5"]).is_err());
    assert_eq!(g(&["input", "drag", "1", "2", "3", "4", "--steps", "12", "--ms", "600"]).unwrap().unwrap()["steps"], 12);
    assert!(g(&["input", "drag", "1", "2", "3", "4"]).unwrap().unwrap().get("steps").is_none(), "no steps said: the older drag, unchanged");
    assert!(g(&["input", "drag", "1", "2", "3", "4", "--steps", "1"]).is_err() && g(&["input", "drag", "1", "2", "3", "4", "--steps", "x"]).is_err());
    assert_eq!(g(&["input", "textsize", "Large"]).unwrap().unwrap(), json!({"kind":"textsize","size":"Large"}));
    assert_eq!(g(&["input", "textsize", "1.5"]).unwrap().unwrap()["size"], "1.5");
    assert!(g(&["input", "textsize"]).is_err());
}

#[test]
fn media_keys_have_short_names_and_text_sizes_are_words_or_factors() {
    use iyakki_shared::devmode::input::{canonical_key, text_size_level, valid_key};
    for (name, want) in [("MediaPlayPause", "Fn+PlayPause"), ("mediaplaypause", "Fn+PlayPause"), ("MediaNext", "Fn+Next"), ("MediaPrevious", "Fn+Prev"), ("MediaPrev", "Fn+Prev"), ("MediaStop", "Fn+Stop"), ("VolumeUp", "Fn+VolumeUp"), ("volumedown", "Fn+VolumeDown"), ("VolumeMute", "Fn+VolumeMute")] {
        assert_eq!(canonical_key(name).as_deref(), Some(want), "{name}");
    }
    assert!(!valid_key("MediaEject") && !valid_key("MediaPower") && !valid_key("Fn+Power"));
    for (w, l) in [("Small", 0), ("normal", 1), ("Large", 2), ("1.25", 2), ("Larger", 3), ("1.5", 3), ("Huge", 4), ("2", 4), ("2.0", 4), ("0.85", 0), ("1", 1)] {
        assert_eq!(text_size_level(w), Some(l), "{w}");
    }
    for w in ["", "Gigantic", "3", "0.5", "1.3", "-1"] {
        assert_eq!(text_size_level(w), None, "{w}");
    }
}

/// KI-9701 (D-FABLE-04 a): `input text` is refused in the core when the screen being drawn has no focused text field, so letters are never
/// read as a page's shortcuts; a key goes through as before, and text into a focused field (a password field too, then by its own rule) works.
#[test]
fn text_is_refused_when_no_text_field_has_the_focus_and_a_key_is_not() {
    use super::state::RawField;
    let r = rig("devtools-text-focus");
    let (a, k) = (admin(), key("laptop", "root", &[Scope::Input]));
    let send = |b: Value| call(&r, &k, &a, "POST", "/v1/dev/input", &[], b.to_string().as_bytes()).unwrap();
    // no screen is being drawn: nothing to check against, as before
    assert_eq!(send(json!({"kind":"text","text":"hi"})).status, 200);
    assert_eq!(input::take(&r.dir), vec![InputEv::Text("hi".into())]);
    // a screen with no focused field: refused with a plain sentence, nothing queued; a shortcut by `key` is fine
    let rect = Rect { x: 190.0, y: 135.0, w: 300.0, h: 30.0 };
    let mut raw = Raw { app: "Settings".into(), page: "Developer mode".into(), size: (1280, 720), fields: vec![RawField { rect, focused: false, secret: false }], ..Default::default() };
    state::local_heartbeat(&r.dir);
    state::local_publish(&r.dir, &raw);
    let o = send(json!({"kind":"text","text":"platform"}));
    assert_eq!(o.status, 403, "{}", body(&o));
    assert!(body(&o).contains("No text field has the focus") && body(&o).contains("input key"), "{}", body(&o));
    assert!(input::take(&r.dir).is_empty(), "nothing reached the page");
    assert_eq!(send(json!({"kind":"key","name":"p"})).status, 200);
    assert_eq!(input::take(&r.dir), vec![InputEv::Key("p".into())]);
    // a focused text field: as before
    raw.fields[0].focused = true;
    state::local_publish(&r.dir, &raw);
    assert_eq!(send(json!({"kind":"text","text":"hello"})).status, 200);
    assert_eq!(input::take(&r.dir), vec![InputEv::Text("hello".into())]);
    // a focused password field is a field: the password rule decides, and the sentence of the answer never holds the text
    raw.fields[0].secret = true;
    state::local_publish(&r.dir, &raw);
    input::set_secret_focus(&r.dir, true);
    let o = send(json!({"kind":"text","text":"hunter2 and more"}));
    assert_eq!(o.status, 403);
    assert!(body(&o).contains("password") && !body(&o).contains("hunter2"), "{}", body(&o));
    input::set_secret_focus(&r.dir, false);
    state::clear(&r.dir);
}

/// KI-48206: `iyakki dev input text --newline-shift 'a\nb'` sends the lines as text with a Shift+Enter between them, so a chat box that sends
/// on Enter gets one message of several lines; without the flag the text goes as one request, as before.
#[test]
fn text_with_newline_shift_is_lines_joined_by_shift_enter() {
    use super::cli_adb::text_bodies;
    let t = |w: &[&str]| text_bodies(&args(w));
    assert_eq!(t(&["input", "text", "one line"]).unwrap(), vec![json!({"kind":"text","text":"one line"})]);
    assert_eq!(t(&["input", "text", "a\nb"]).unwrap(), vec![json!({"kind":"text","text":"a\nb"})], "the old way is kept");
    assert_eq!(
        t(&["input", "text", "--newline-shift", "a\nb\n\nc"]).unwrap(),
        vec![
            json!({"kind":"text","text":"a"}),
            json!({"kind":"key","name":"Shift+Enter"}),
            json!({"kind":"text","text":"b"}),
            json!({"kind":"key","name":"Shift+Enter"}),
            json!({"kind":"key","name":"Shift+Enter"}),
            json!({"kind":"text","text":"c"}),
        ]
    );
    assert_eq!(t(&["input", "text", "--newline-shift", "--", "-x\ny"]).unwrap().len(), 3, "after a bare -- too");
    assert!(t(&["input", "text", "--newline-shift"]).is_err(), "no text is an error");
}
