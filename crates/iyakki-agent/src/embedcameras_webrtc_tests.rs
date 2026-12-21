//! D-CAM-WEBRTC-1216 (written first, docs/development/TDD-RULE.md): the person's camera WebRTC choices over the real `AgentCameras` and the real hub (the rig of
//! `embedcameras_tests.rs`, a camera on the loopback address; no real camera). Off by default, kept per person on disk, a camera the person may not watch is
//! never kept or returned, only the owner (or a USB camera) can be shared, every change is audited by names, nothing starts a stream or reads a picture.
//! HOW to remove: delete this file, `embedcameras_webrtc.rs` and their `mod` lines.

use super::*;
use iyakki_core_api::cameras::WebrtcSetting as S;

fn file_of(r: &Rig, user: &str) -> PathBuf {
    r.dir.join("data").join("cameras").join(format!("webrtc-{user}.json"))
}

#[test]
fn everything_is_off_by_default_and_the_status_names_what_this_build_cannot_do() {
    let (r, _) = rig("wr1", false);
    let s = r.cams.webrtc_status("amy");
    assert_eq!(s.rows.len(), 1, "{s:?}");
    assert!(!s.rows[0].browser && !s.rows[0].share && !s.rows[0].always && s.rows[0].state == "Off");
    assert_eq!(s.engine_note.as_deref(), Some("Engine not built here"));
    assert_eq!(s.sender_note.as_deref(), Some("Stream sender not built yet"));
    assert_eq!((s.viewers, s.link), (0, None));
    assert!(r.cams.webrtc_browser_camera("amy").is_none());
    assert!(!file_of(&r, "amy").exists(), "looking writes nothing");
    assert!(r.fake.requests().is_empty(), "nothing was asked of the camera");
}

#[test]
fn a_choice_is_kept_per_person_on_disk_private_survives_a_restart_and_is_audited_by_names() {
    let (r, _) = rig("wr2", false);
    let m = r.cams.webrtc_set("amy", &r.id, S::BrowserCalls).unwrap();
    assert!(m.contains("Front door") && m.contains("Engine not built here"), "{m}");
    r.cams.webrtc_set("amy", &r.id, S::ShareOn).unwrap();
    r.cams.webrtc_set("amy", &r.id, S::AlwaysOn).unwrap();
    assert_eq!(r.cams.webrtc_browser_camera("amy"), Some(r.id.clone()));
    assert_eq!(r.cams.webrtc_browser_camera("bob"), None, "each person has their own choice");
    let s = r.cams.webrtc_status("amy");
    assert!(s.rows[0].browser && s.rows[0].share && s.rows[0].always && s.rows[0].may_share);
    assert!(s.rows[0].state.contains("Stream sender not built yet"));
    // a new instance over the same folder (a restart)
    let d2 = r.dir.clone();
    let again = AgentCameras::new(r.hub.clone(), Arc::new(move |u| who_in(&d2, u)), None, None);
    assert_eq!(again.webrtc_browser_camera("amy"), Some(r.id.clone()));
    assert!(again.webrtc_status("amy").rows[0].share);
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(file_of(&r, "amy")).unwrap().permissions().mode() & 0o777, 0o600);
    let a = r.audit.lock().unwrap().clone();
    assert!(a.contains(&"amy|cameras.webrtc|browser_calls: Front door".to_string()) && a.contains(&"amy|cameras.webrtc|share_on: Front door".to_string()), "{a:?}");
    assert!(a.iter().filter(|l| l.contains("cameras.webrtc")).all(|l| !l.contains("rtsp://") && !l.contains("pw-12345")), "names only: {a:?}");
    // everything off again removes the file
    r.cams.webrtc_set("amy", "", S::BrowserNone).unwrap();
    r.cams.webrtc_set("amy", &r.id, S::ShareOff).unwrap();
    r.cams.webrtc_set("amy", &r.id, S::AlwaysOff).unwrap();
    assert!(!file_of(&r, "amy").exists());
}

#[test]
fn another_persons_camera_cannot_be_chosen_and_a_camera_that_is_only_watched_cannot_be_shared() {
    let (r, _) = rig("wr3", false);
    let eve = {
        let sp = NewSpec { name: "Eve garage".into(), address: format!("rtsp://127.0.0.1:{}/live", r.fake.port), user: "admin".into(), allowed: vec![] };
        r.hub.save(&who_in(&r.dir, "eve"), None, &sp, Some("pw-12345")).unwrap()
    };
    assert!(r.cams.webrtc_set("bob", &eve, S::BrowserCalls).is_err(), "not on its list");
    assert!(r.cams.webrtc_set("bob", &r.id, S::BrowserCalls).is_ok(), "bob may watch amy's front door");
    let e = r.cams.webrtc_set("bob", &r.id, S::ShareOn).unwrap_err();
    assert!(e.contains("owner of a camera"), "{e}");
    assert!(!r.cams.webrtc_status("bob").rows[0].may_share);
    assert!(r.cams.webrtc_set("../x", &r.id, S::BrowserCalls).is_err(), "a name that is not a name holds nothing");
    // a hand-edited file never brings back a camera the person may not watch
    std::fs::write(file_of(&r, "bob"), serde_json::json!({"browser": eve, "share": [eve.clone()], "always": []}).to_string()).unwrap();
    assert!(r.cams.webrtc_browser_camera("bob").is_none());
    assert!(r.cams.webrtc_status("bob").rows.iter().all(|x| !x.share && !x.browser));
    // a damaged file reads as "nothing chosen"
    std::fs::write(file_of(&r, "bob"), "{ not json").unwrap();
    assert!(r.cams.webrtc_browser_camera("bob").is_none());
}

#[test]
fn a_camera_taken_off_the_list_drops_out_of_the_choice_and_the_caps_change_the_words() {
    let (r, _) = rig("wr4", false);
    r.cams.webrtc_set("bob", &r.id, S::BrowserCalls).unwrap();
    r.hub.save(&who_in(&r.dir, "amy"), Some(&r.id), &NewSpec { name: "Front door".into(), address: format!("rtsp://127.0.0.1:{}/live", r.fake.port), user: "admin".into(), allowed: vec![] }, None).unwrap();
    assert!(r.cams.webrtc_browser_camera("bob").is_none(), "no longer on the list");
    assert!(r.cams.webrtc_status("bob").rows.is_empty());
    r.cams.set_webrtc_caps(true, true);
    let s = r.cams.webrtc_status("amy");
    assert!(s.engine_note.is_none() && s.sender_note.is_none());
}
