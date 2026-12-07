//! Touch: every control of the first frame answers a finger, at five sizes and text 1x and 3x, over a few cameras.
use iyakki_app_cameras::CamerasApp;
use iyakki_ui_sdk::cameras::{CamInfo, MemCameras};

#[test]
fn every_control_answers_a_finger() {
    let make = || {
        let mem = MemCameras::new("cameras");
        for (i, n) in ["Front door", "Yard", "Garage"].iter().enumerate() {
            mem.add(CamInfo::new(&format!("c{i}"), n));
        }
        CamerasApp::new(Box::new(mem))
    };
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&make) > 0);
}
