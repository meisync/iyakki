//! The page's own devices of a browser tab over the REAL core's UI socket (F-SDK-1441): the core's broker carries what the page delivered (`Op::Media`),
//! the program's web worker keeps it where the tiles of the program look (the registry of `iyakki_shared::browsermedia`, and the program's agent
//! handle `browser_media_for_user`), and what a tile asks of the page goes back to the core as `Report::Media`. No QEMU, no browser. Linux only.
//! Its own test binary: the registry is per process and the account is `root`.
#![cfg(all(target_os = "linux", feature = "socket-shell"))]

mod common;

use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::Device;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiSocketConfig};
use iyakki_shared::browsermedia::{for_user, Delta, Kind, MirrorState, Requested, WireCamera};
use iyakki_ui_bin::socket_shell::environment;
use iyakki_websession::{Broker, MediaAsk, Op, Report, SendError};

fn stop_flag() -> &'static AtomicBool {
    Box::leak(Box::new(AtomicBool::new(false)))
}

fn state(mic: bool) -> MirrorState {
    MirrorState { mic, camera: false, clip_read: false, audio_out: false, sink: "browser".into(), allowed: [true; 4] }
}

#[test]
fn the_pages_devices_reach_the_programs_tiles_and_what_they_ask_goes_back_to_the_core() {
    let dev = Device::new("webmedia");
    let dir = std::path::PathBuf::from("/tmp").join(format!("iyk-wsmedia-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let broker = Arc::new(Broker::new(dir.clone()));
    let core = iyakki_agent::contract_local::core_for(&dev.svc);
    let roots = dev.roots().with_web_sessions(broker.clone());
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &dev.dir.join("media.sock"), &facets).unwrap();
    let _env = environment(on.path(), false, 3, &std::thread::yield_now).unwrap();
    iyakki_ui_bin::websessions::spawn(on.path().to_path_buf(), stop_flag()).unwrap();
    iyakki_testkit::wait_for_state(Duration::from_secs(10), || if broker.ui_running() { Ok(()) } else { Err("the program has not asked for work yet".to_string()) });
    let session = broker.open("root", Some("rootpass12".into()), 800, 600).unwrap();
    broker.send(&session, "root", Op::Viewing(true)).unwrap();
    assert!(for_user("root").is_none(), "before the page says anything the tiles find no page");

    // the page's microphone is on (the person clicked in the page): the sound reaches the tile's side
    let pcm = vec![5u8, 0, 6, 0, 7, 0];
    broker.send(&session, "root", Op::Media(Delta { state: Some(state(true)), mic: pcm.clone(), ..Delta::default() })).unwrap();
    let mut heard = Vec::new();
    iyakki_testkit::wait_for_state(Duration::from_secs(60), || {
        if let Some(m) = for_user("root") {
            heard.extend(m.take_mic());
        }
        if heard == pcm {
            Ok(())
        } else {
            Err(format!("heard {} bytes so far", heard.len()))
        }
    });
    let m = for_user("root").expect("the tile's registry holds the page");
    assert!(m.is_mirror() && m.is_on(Kind::Mic) && !m.is_on(Kind::Camera));
    // the program's own agent handle (what the shell's sign and the VOICE tile ask) answers from the same page
    let handle = iyakki_apps::agent().browser_media_for_user("root").expect("the program's agent finds the page of root");
    assert!(handle.is_on(Kind::Mic));
    assert!(iyakki_apps::agent().browser_media_for_user("bob").is_none(), "another person has no page here");

    // a message that does not check is dropped whole, said in the program's log, and the session goes on
    broker.send(&session, "root", Op::Media(Delta { camera: Some(WireCamera { frames: 9, jpeg: vec![1, 2, 3, 4] }), ..Delta::default() })).unwrap();
    let good = vec![0xFF, 0xD8, 9, 0xFF, 0xD9];
    let mut on_cam = state(true);
    on_cam.camera = true;
    broker.send(&session, "root", Op::Media(Delta { state: Some(on_cam), camera: Some(WireCamera { frames: 1, jpeg: good.clone() }), ..Delta::default() })).unwrap();
    iyakki_testkit::wait_for_state(Duration::from_secs(60), || if m.camera() == Some(good.clone()) { Ok(()) } else { Err(format!("camera frame is {:?}", m.camera().map(|c| c.len()))) });
    assert_eq!(m.camera_frames(), 1, "the damaged picture was never counted");

    // another account can neither put sound into this session nor claim its asks
    assert_eq!(broker.send(&session, "bob", Op::Media(Delta::default())), Err(SendError::NotYours));
    assert!(broker.report(&session, "bob", Report::Media(MediaAsk::StopCapture)).unwrap_err().contains("another account"));

    // what the tiles ask goes to the core, in order, by name only
    assert_eq!(m.request(Kind::Camera), Requested::Already, "the camera is already on");
    assert_eq!(m.request(Kind::ClipRead), Requested::Asked);
    assert!(m.stop_capture());
    let mut asks: Vec<MediaAsk> = Vec::new();
    let end = Instant::now() + Duration::from_secs(60);
    while asks.len() < 2 && Instant::now() < end {
        match broker.take(&session, "root", Duration::from_millis(100)) {
            Ok(v) => asks.extend(v.into_iter().filter_map(|r| if let Report::Media(a) = r { Some(a) } else { None })),
            Err(e) => panic!("the session ended: {e}"),
        }
    }
    assert_eq!(asks, vec![MediaAsk::Request("clipread".into()), MediaAsk::StopCapture]);
    assert!(!m.is_on(Kind::Mic) && !m.is_on(Kind::Camera), "the sign's click stops the devices on the tile's side at once");

    // closing the window takes the page's devices out of the program
    broker.close(&session, "root");
    iyakki_testkit::wait_for_state(Duration::from_secs(30), || if for_user("root").is_none() { Ok(()) } else { Err("the page is still registered".to_string()) });
    let _ = std::fs::remove_dir_all(&dir);
}
