//! The person's saved choice of cameras for the Cameras app (owner 2026-12-04, Lenovo: "it has to save the config"), over the real `AgentCameras`
//! and the real hub (the rig of `embedcameras_tests.rs`). Written before the code (docs/development/TDD-RULE.md). HOW to remove: delete this file,
//! `embedcameras_view.rs` and their `mod` lines; the view then lists the cameras at every open again.

use super::*;

/// A second camera of amy's (same fake address: saving does not start a stream) and one of eve's that nobody else may watch.
fn more(r: &Rig) -> (String, String) {
    let sp = |name: &str, allowed: Vec<String>| NewSpec { name: name.into(), address: format!("rtsp://127.0.0.1:{}/live", r.fake.port), user: "admin".into(), allowed };
    let yard = r.hub.save(&who_in(&r.dir, "amy"), None, &sp("Yard", vec![]), Some("pw-12345")).unwrap();
    let eve = r.hub.save(&who_in(&r.dir, "eve"), None, &sp("Eve garage", vec![]), Some("pw-12345")).unwrap();
    (yard, eve)
}

fn file_of(r: &Rig, user: &str) -> PathBuf {
    r.dir.join("data").join("cameras").join(format!("embed-view-{user}.json"))
}

#[test]
fn a_saved_view_round_trips_keeps_the_order_and_an_empty_list_clears_it() {
    let (r, _) = rig("sv1", false);
    let (yard, _) = more(&r);
    assert!(r.cams.saved_view("amy").is_empty(), "nothing saved yet");
    r.cams.save_view("amy", &[yard.clone(), r.id.clone()]).unwrap();
    assert_eq!(r.cams.saved_view("amy"), vec![yard.clone(), r.id.clone()]);
    r.cams.save_view("amy", &[]).unwrap();
    assert!(r.cams.saved_view("amy").is_empty());
    assert!(!file_of(&r, "amy").exists(), "cleared: no file is left behind");
    let a = r.audit.lock().unwrap().clone();
    assert!(a.contains(&"amy|cameras.saved|Yard, Front door".to_string()) && a.contains(&"amy|cameras.saved|cleared".to_string()), "names only: {a:?}");
}

#[test]
fn the_choice_is_per_person_and_another_persons_camera_is_never_saved_or_returned() {
    let (r, _) = rig("sv2", false);
    let (yard, eve) = more(&r);
    // bob may watch only the front door (amy listed him); he cannot save amy's yard or eve's camera
    assert!(r.cams.save_view("bob", &[yard.clone()]).is_err());
    assert!(r.cams.save_view("bob", &[eve.clone()]).is_err());
    assert!(r.cams.saved_view("bob").is_empty());
    r.cams.save_view("bob", &[r.id.clone()]).unwrap();
    r.cams.save_view("amy", &[yard.clone()]).unwrap();
    assert_eq!(r.cams.saved_view("bob"), vec![r.id.clone()]);
    assert_eq!(r.cams.saved_view("amy"), vec![yard.clone()], "each person has their own");
    // a file edited by hand (or a camera taken off the list) never returns a camera the person may not watch
    std::fs::write(file_of(&r, "bob"), serde_json::json!({"cameras": [eve.clone(), yard.clone(), r.id.clone()]}).to_string()).unwrap();
    assert_eq!(r.cams.saved_view("bob"), vec![r.id.clone()]);
    // and a person name that is not a name cannot hold one
    assert!(r.cams.save_view("../x", &[r.id.clone()]).is_err());
    assert!(r.cams.saved_view("../x").is_empty());
}

#[test]
fn the_choice_survives_a_new_instance_a_broken_file_reads_as_nothing_and_the_write_is_atomic_and_private() {
    let (r, _) = rig("sv3", false);
    let (yard, _) = more(&r);
    r.cams.save_view("amy", &[r.id.clone(), yard.clone(), r.id.clone()]).unwrap();
    assert_eq!(r.cams.saved_view("amy"), vec![r.id.clone(), yard.clone()], "a repeated camera is kept once");
    // a new instance over the same data folder (a restart)
    let d2 = r.dir.clone();
    let again = AgentCameras::new(r.hub.clone(), Arc::new(move |u| who_in(&d2, u)), None, None);
    assert_eq!(again.saved_view("amy"), vec![r.id.clone(), yard.clone()]);
    // atomic and private: no temp file is left, the file is the person's only
    let f = file_of(&r, "amy");
    let left: Vec<_> = std::fs::read_dir(f.parent().unwrap()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.contains("tmp")).collect();
    assert!(left.is_empty(), "{left:?}");
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
    // a damaged file is read as "nothing saved", never as an error that stops the view
    std::fs::write(&f, "{ not json").unwrap();
    assert!(again.saved_view("amy").is_empty());
    // more than a view holds, and an unknown id, are refused; the old choice stays
    r.cams.save_view("amy", &[r.id.clone()]).unwrap();
    assert!(r.cams.save_view("amy", &["nothing".to_string()]).is_err());
    let five: Vec<String> = (0..5).map(|i| format!("c{i}")).collect();
    assert!(r.cams.save_view("amy", &five).is_err());
    assert_eq!(r.cams.saved_view("amy"), vec![r.id.clone()]);
}
