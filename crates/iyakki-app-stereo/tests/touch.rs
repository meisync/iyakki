//! Touch: every control of the first frame answers a finger, at five sizes and text 1x and 3x.
use iyakki_app_stereo::StereoApp;
use iyakki_ui_sdk::cameras::{CamInfo, MemCameras};
use iyakki_ui_sdk::stereo::MemStereo;

#[test]
fn every_control_answers_a_finger() {
    let make = || {
        let cams = MemCameras::new("stereo");
        cams.add(CamInfo::new("usb:video0", "Stereo Camera"));
        let st = MemStereo::new();
        st.add_pair("stereo:video0", "Stereo Camera");
        StereoApp::new(Box::new(cams), Box::new(st))
    };
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&make) > 0);
}
