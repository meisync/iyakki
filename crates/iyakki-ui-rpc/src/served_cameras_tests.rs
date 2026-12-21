//! What crosses the socket for the cameras (F-SDK-1442, KI-28303): pictures, the camera rows and the changes the CAMERAS app sends. The calls over a real
//! socket are in `iyakki-compose/tests/remote_cameras_real.rs`. How to remove: delete this file with `served_cameras.rs`.

use super::*;
use iyakki_tile_api::cameras::{CamInfo, Kind, MotionMode, RecMode, Status};

fn frame(w: u32, h: u32) -> Frame {
    Frame { seq: 7, width: w, height: h, rgba: Arc::new((0..w * h * 4).map(|i| (i % 251) as u8).collect()) }
}

#[test]
fn a_picture_crosses_as_the_same_pixels_and_one_that_does_not_fill_its_size_is_dropped() {
    let back = unwire_frame(serde_json::from_value(serde_json::to_value(wire_frame(frame(6, 4))).unwrap()).unwrap()).expect("a whole picture comes back");
    assert_eq!((back.seq, back.width, back.height), (7, 6, 4));
    assert_eq!(*back.rgba, *frame(6, 4).rgba, "the pixels changed on the way");
    let mut short = wire_frame(frame(6, 4));
    short.height = 5;
    assert!(unwire_frame(short).is_none(), "pixels that do not fill the size were drawn");
    let mut bad = wire_frame(frame(2, 2));
    bad.rgba = "***".into();
    assert!(unwire_frame(bad).is_none());
}

#[test]
fn the_camera_rows_and_the_changes_of_the_app_round_trip_through_json() {
    let cam = CamInfo { id: "usb-0".into(), name: "HP True Vision FHD Camera".into(), kind: Kind::Usb, address: String::new(), user: String::new(), status: Status::Busy("in use by another program".into()), fps: 30.0, size: (1280, 720), manage: true, owner: "root".into(), allowed: vec!["ann".into()], has_password: false };
    let back: CamInfo = serde_json::from_value(serde_json::to_value(&cam).unwrap()).unwrap();
    assert_eq!(back, cam);
    let change = iyakki_tile_api::cameras::MotionChange { mode: Some(MotionMode::Always), sensitivity: Some(60), quiet: Some(String::new()), ..Default::default() };
    let back: iyakki_tile_api::cameras::MotionChange = serde_json::from_value(serde_json::to_value(&change).unwrap()).unwrap();
    assert_eq!(back, change, "an empty quiet-hours text (remove them) must stay different from none");
    let rec = iyakki_tile_api::cameras::RecChange { mode: Some(RecMode::Schedule), windows: Some(vec!["weekdays 08:00-18:00".into()]), max_days: None, max_mb: Some(500) };
    let back: iyakki_tile_api::cameras::RecChange = serde_json::from_value(serde_json::to_value(&rec).unwrap()).unwrap();
    assert_eq!(back, rec);
    let zone = ShapeInfo { name: "Door".into(), include: true, sensitivity: 50, points: vec![(0.1, 0.2), (0.9, 0.2), (0.5, 0.8)] };
    let back: ShapeInfo = serde_json::from_value(serde_json::to_value(&zone).unwrap()).unwrap();
    assert_eq!(back, zone);
}

#[test]
fn a_core_that_gives_no_camera_object_gives_no_source() {
    let r = RefusingCameras("not served".into());
    assert!(r.source_for("ann", &iyakki_sec::policy::Role::Admin.template()).is_none());
}
