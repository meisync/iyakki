//! F-CAM-34 (written first): the stereo facet over the UI socket, so that the STEREO app runs in the UI program as it does in the shell. The
//! stereo pairs and the camera modes travel in the `cameras` domain, the depth calls in their own `stereo` domain; a picture of both eyes and the
//! depth comes in chunks that fit together; reading needs `cameras:view`, a change (a calibration, a yes on the guided card) needs
//! `cameras:consent`, like a yes on a camera card.

use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use iyakki_core_api::cameras::{ModeInfo, StereoInfo};
use iyakki_core_api::contract::RateLimit;
use iyakki_core_api::stereo::{GuidedBoard, GuidedPhase, Stereo};
use iyakki_core_api::Core;
use iyakki_core_fake::stereo::{boxes_pair, known_calibration, FakeStereo};
use iyakki_core_fake::{FakeCam, FakeCameras};
use iyakki_ui_client::client::{Connection, Remote};
use iyakki_ui_client::server::{serve, settings_hello, Served};
use iyakki_ui_client::socketcore::SocketCore;
use iyakki_ui_client::*;

struct Machine {
    addr: String,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    stereo: Arc<FakeStereo>,
}

fn machine(scopes: &[&str]) -> Machine {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let stop = Arc::new(AtomicBool::new(false));
    let cameras = Arc::new(FakeCameras::new());
    let modes = vec![ModeInfo { width: 1600, height: 600, format: "MJPEG".into(), fps: vec![30.0] }];
    cameras.add(FakeCam::new("usb:video0", "3D USB Camera", "amy").with_modes(modes.clone()));
    cameras.add_pair(StereoInfo { id: "stereo:video0".into(), name: "3D USB Camera".into(), kind: "side_by_side".into(), left: "usb:video0".into(), right: "usb:video0".into(), basis: "a wide picture".into(), modes });
    let stereo = Arc::new(FakeStereo::default());
    let (s2, c2, st2) = (stop.clone(), cameras.clone(), stereo.clone());
    let scopes: Vec<String> = scopes.iter().map(|s| s.to_string()).collect();
    let thread = std::thread::spawn(move || {
        let refs: Vec<&str> = scopes.iter().map(String::as_str).collect();
        let served = Served {
            hello: settings_hello("m", RateLimit { calls: 100_000, per_ms: 1000 }),
            settings: None,
            vault: None,
            flows: None,
            assistant: None,
            cameras: Some(c2 as Arc<dyn iyakki_core_api::Cameras>),
            stereo: Some(st2 as Arc<dyn Stereo>),
            rpc: None,
            appevents: None,
            ctx: CallContext::remote("amy", Transport::LocalSocket, &refs),
        };
        serve(l, Arc::new(served), s2).unwrap();
    });
    Machine { addr, stop, thread: Some(thread), stereo }
}

impl Drop for Machine {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn core(m: &Machine) -> SocketCore {
    SocketCore::new(Connection::tcp(m.addr.as_str(), Duration::from_secs(20)).unwrap())
}

const BOX: [f32; 4] = [60.0 / 320.0, 30.0 / 140.0, 140.0 / 320.0, 100.0 / 140.0];

#[test]
fn the_stereo_pairs_and_the_depth_of_a_pair_go_over_the_socket_and_a_big_picture_comes_in_chunks() {
    let m = machine(&["cameras:view", "cameras:consent"]);
    let c = core(&m);
    let pairs = c.cameras().stereo_pairs("u", "stereo");
    assert_eq!(pairs.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["stereo:video0"], "the app sees the pair");
    assert_eq!(c.cameras().modes("u", "stereo")[0].modes[0].width, 1600);
    // no picture yet: the core's own words come back
    assert!(c.stereo().frame("u", "stereo:video0", 0).unwrap().is_none());
    m.stereo.give("amy", boxes_pair(1));
    c.stereo().set_calibration("u", "stereo:video0", &known_calibration()).unwrap();
    // 320 x 140 RGBA eyes and depth: three blocks of 179 200 bytes, many chunks of 40 KB
    let f = c.stereo().frame("u", "stereo:video0", 0).unwrap().expect("a picture");
    let local = m.stereo.frame("amy", "stereo:video0", 0).unwrap().unwrap();
    assert_eq!((f.width, f.height, f.seq), (local.width, local.height, local.seq));
    assert_eq!((*f.left == *local.left, *f.right == *local.right, *f.depth == *local.depth), (true, true, true), "the chunks fit together");
    assert_eq!((f.near_mm, f.far_mm), (local.near_mm, local.far_mm));
    assert!(c.stereo().frame("u", "stereo:video0", f.seq).unwrap().is_none(), "nothing newer");
    let r = c.stereo().distance_in("u", "stereo:video0", BOX).unwrap();
    assert!((r.distance_mm - 2000.0).abs() < 80.0, "{r:?}");
    let mk = c.stereo().mark("u", "stereo:video0", "box", BOX).unwrap();
    assert_eq!(c.stereo().marks("u", "stereo:video0").len(), 1);
    c.stereo().unmark("u", "stereo:video0", mk.id).unwrap();
    assert!(c.stereo().marks("u", "stereo:video0").is_empty());
    assert!(c.stereo().calibration("u", "stereo:video0").unwrap().focal_px.is_some());
    assert!(c.stereo().lines("u", "stereo:video0").is_ok());
    assert!(c.stereo().ground_map("u", "stereo:video0").is_ok());
    // the person is the listener's, never the call's: the fake audited amy
    assert!(m.stereo.audit().iter().any(|a| a.starts_with("amy stereo.calibrate")), "{:?}", m.stereo.audit());
}

#[test]
fn the_guided_calibration_goes_over_the_socket_and_a_yes_or_a_change_needs_the_consent_scope() {
    let m = machine(&["cameras:view"]);
    let r = Remote::new(Connection::tcp(m.addr.as_str(), Duration::from_secs(20)).unwrap());
    let st = iyakki_ui_client::facets::SocketStereo::new(r.connection());
    let s = st.guided_start("u", "stereo:video0", &GuidedBoard::default()).unwrap();
    assert_eq!(s.phase, GuidedPhase::Asking, "{s:?}");
    let call = s.call.clone().expect("one card");
    assert!(!s.card.is_empty());
    assert!(st.guided_decide("u", "stereo:video0", &call, true).unwrap_err().contains("cameras:consent"));
    assert!(st.set_calibration("u", "stereo:video0", &known_calibration()).unwrap_err().contains("cameras:consent"));
    // a no is not a yes: it needs no more than the view
    let no = st.guided_decide("u", "stereo:video0", &call, false).unwrap();
    assert_eq!(no.phase, GuidedPhase::Idle);
    assert_eq!(st.guided_status("u", "stereo:video0").unwrap().phase, GuidedPhase::Idle);
    let printed = st.guided_print("u", &GuidedBoard::default(), false).unwrap();
    assert!(printed.contains("Documents/stereo-board-"), "{printed}");
    assert_eq!(m.stereo.saved()[0].0, "amy");

    // with the consent scope the yes starts the run
    let m2 = machine(&["cameras:view", "cameras:consent"]);
    let r2 = Remote::new(Connection::tcp(m2.addr.as_str(), Duration::from_secs(20)).unwrap());
    let st2 = iyakki_ui_client::facets::SocketStereo::new(r2.connection());
    let s2 = st2.guided_start("u", "stereo:video0", &GuidedBoard::default()).unwrap();
    let yes = st2.guided_decide("u", "stereo:video0", s2.call.as_deref().unwrap(), true).unwrap();
    assert_eq!(yes.phase, GuidedPhase::Running, "{yes:?}");
    assert_eq!(st2.guided_stop("u", "stereo:video0").unwrap().phase, GuidedPhase::Stopped);
}

#[test]
fn without_the_stereo_domain_the_program_says_so_in_words() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let stop = Arc::new(AtomicBool::new(false));
    let s2 = stop.clone();
    let t = std::thread::spawn(move || {
        let served = Served { hello: settings_hello("m", RateLimit { calls: 100_000, per_ms: 1000 }), settings: None, vault: None, flows: None, assistant: None, cameras: None, stereo: None, rpc: None, appevents: None, ctx: CallContext::remote("amy", Transport::LocalSocket, &["cameras:view"]) };
        serve(l, Arc::new(served), s2).unwrap();
    });
    let c = SocketCore::new(Connection::tcp(addr.as_str(), Duration::from_secs(20)).unwrap());
    let e = c.stereo().calibration("u", "stereo:video0").unwrap_err();
    assert!(e.contains("stereo"), "{e}");
    stop.store(true, Ordering::Relaxed);
    let _ = t.join();
}
