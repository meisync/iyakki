//! The cameras port over the tile's door (F-SDK-949), against a scripted core: the JSON each call sends, how each answer is read, a refusal in words, a picture that is not
//! readable and the whole app driven through it (the list, the question, the picture). Not run: the real core's tile host (it has no `cameras` domain yet) and a real sandbox.

use std::sync::{Arc, Mutex};

use iyakki_sdk_tile::kit::Source;
use iyakki_sdk_tile::ports::Shared;
use iyakki_ui_sdk::app::UiApp;
use iyakki_ui_sdk::cameras::{CamAction, CamEvent, CamStatus, CameraPort, Phase, Ptz};
use iyakki_ui_sdk::canvas::ImageFormat;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::b64_encode;
use iyakki_ui_sdk::look::Look;
use serde_json::{json, Value};

use crate::core_port::CoreCameras;
use crate::{CamerasApp, ID};

/// A scripted core: answers by method, records every call (domain, method, args).
#[derive(Clone, Default)]
struct Core {
    log: Arc<Mutex<Vec<(String, String, String)>>>,
    refuse: Arc<Mutex<Option<String>>>,
    picture: Arc<Mutex<Option<Value>>>,
}

impl Source for Core {
    fn call(&mut self, domain: &str, method: &str, json: &str) -> Result<String, String> {
        self.log.lock().unwrap().push((domain.into(), method.into(), json.into()));
        if let Some(e) = self.refuse.lock().unwrap().clone() {
            return Err(e);
        }
        let cam = |id: &str, name: &str, status: &str| json!({"id": id, "name": name, "status": status, "detail": "", "ptz": id == "front", "recording": false, "motion_watch": false, "width": 32, "height": 24});
        Ok(match method {
            "list" | "open" => json!([cam("front", "Front door", "live"), cam("yard", "Yard", "needs_password")]),
            "state" => json!({"phase": "awaiting_consent", "reason": "", "indicator": false, "cameras": [cam("front", "Front door", "live")]}),
            "frame" => self.picture.lock().unwrap().clone().unwrap_or(Value::Null),
            "overlay" => json!({"zones": [{"name": "Door", "include": true, "mask": false, "points": [[0.1, 0.1], [0.9, 0.1], [0.9, 0.9]]}], "marks": [{"id": 4, "at_ms": 99, "zone": "Door", "score": 55, "bbox": [0.1, 0.2, 0.3, 0.4], "active": true}]}),
            "snapshot" => json!("call-7"),
            "ptz" => json!({"call": "call-8"}),
            "events" => json!([
                {"kind": "approval", "call": "call-1", "action": "view", "camera": "front", "summary": "Show 1 camera", "detail": "Front door"},
                {"kind": "decision", "call": "call-1", "action": "snapshot", "approved": true, "by": "ada"},
                {"kind": "status", "camera": "front", "status": "lost", "detail": "no route"},
                {"kind": "something-new"}
            ]),
            _ => json!(null),
        }
        .to_string())
    }
}

fn port(core: &Core) -> CoreCameras<Core> {
    CoreCameras::new(Shared::new(core.clone()))
}

fn last(core: &Core) -> (String, String, Value) {
    let (d, m, a) = core.log.lock().unwrap().last().cloned().expect("a call was made");
    (d, m, serde_json::from_str(&a).unwrap())
}

#[test]
fn every_call_goes_to_the_cameras_domain_with_its_own_json_and_the_answers_are_read_into_the_ports_types() {
    let core = Core::default();
    let mut p = port(&core);
    let list = p.list().unwrap();
    assert_eq!((list[0].id.as_str(), list[0].name.as_str(), list[0].status, list[0].ptz, list[0].size), ("front", "Front door", CamStatus::Live, true, (32, 24)));
    assert_eq!(list[1].status, CamStatus::NeedsPassword);
    assert_eq!(last(&core).0, "cameras");
    p.open(&["front".to_string()], true, "Cameras").unwrap();
    assert_eq!(last(&core).2, json!({"cameras": ["front"], "large": true, "label": "Cameras"}));
    p.decide("call-1", false).unwrap();
    assert_eq!((last(&core).1.as_str(), last(&core).2), ("decide", json!({"call": "call-1", "approve": false})));
    let st = p.state().unwrap();
    assert_eq!((st.phase, st.cameras.len()), (Phase::AwaitingConsent, 1));
    p.set_visible(false).unwrap();
    assert_eq!(last(&core).2, json!({"visible": false}));
    assert_eq!(p.snapshot("front").unwrap(), "call-7");
    assert_eq!(p.ptz("front", Ptz::Move { pan: 0.5, tilt: 0.0, zoom: 0.0 }).unwrap().as_deref(), Some("call-8"));
    assert_eq!(last(&core).2["cmd"]["kind"], "move");
    p.ptz("front", Ptz::Stop).unwrap();
    assert_eq!(last(&core).2["cmd"], json!({"kind": "stop"}));
    let o = p.overlay("front").unwrap();
    assert_eq!((o.zones[0].name.as_str(), o.zones[0].points.len(), o.marks[0].score, o.marks[0].bbox), ("Door", 3, 55, [0.1, 0.2, 0.3, 0.4]));
    let ev = p.events();
    assert_eq!(ev.len(), 3, "an event this port does not know is left out, not a failure");
    assert!(matches!(&ev[0], CamEvent::Approval { action: CamAction::View, camera, .. } if camera == "front"));
    assert!(matches!(&ev[1], CamEvent::Decision { action: CamAction::Snapshot, approved: true, .. }));
    assert!(matches!(&ev[2], CamEvent::Status { status: CamStatus::Lost, .. }));
    p.close();
    assert_eq!(last(&core).1, "close");
}

#[test]
fn a_picture_is_read_from_base64_and_one_that_breaks_the_limits_is_never_handed_on() {
    let core = Core::default();
    let mut p = port(&core);
    assert!(p.frame("front", 0, ImageFormat::Rgba).unwrap().is_none(), "nothing newer: null");
    let px: Vec<u8> = (0..4 * 3).flat_map(|_| [10u8, 20, 30, 255]).collect();
    *core.picture.lock().unwrap() = Some(json!({"format": "rgba", "width": 4, "height": 3, "seq": 9, "data": b64_encode(&px)}));
    let img = p.frame("front", 8, ImageFormat::Rgba).unwrap().unwrap();
    assert_eq!((img.width, img.height, img.seq, img.data.len()), (4, 3, 9, 48));
    assert_eq!(last(&core).2, json!({"camera": "front", "after": 8, "format": "rgba"}));
    // the bytes do not match the size: refused in words
    *core.picture.lock().unwrap() = Some(json!({"format": "rgba", "width": 40, "height": 30, "seq": 10, "data": b64_encode(&px)}));
    assert!(p.frame("front", 9, ImageFormat::Rgba).unwrap_err().contains("RGBA"));
    *core.picture.lock().unwrap() = Some(json!({"format": "rgba", "width": 4, "height": 3, "seq": 11, "data": "!!!not base64!!!"}));
    assert!(p.frame("front", 10, ImageFormat::Rgba).unwrap_err().contains("not readable"));
}

#[test]
fn a_host_that_does_not_know_the_domain_is_said_in_words_and_never_panics() {
    let core = Core::default();
    *core.refuse.lock().unwrap() = Some("this program has no cameras domain".into());
    let mut p = port(&core);
    assert_eq!(p.list().unwrap_err(), "this program has no cameras domain");
    assert!(p.state().is_err() && p.snapshot("front").is_err() && p.events().is_empty());
    *core.refuse.lock().unwrap() = Some(String::new());
    assert_eq!(p.list().unwrap_err(), "The cameras did not answer.");
    // the app over it says so on screen
    let mut h = Host::new(CamerasApp::new(Box::new(port(&core))), Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    h.tick(0);
    let l = h.record();
    assert!(l.texts().iter().any(|t| t.contains("did not answer")) || l.texts().iter().any(|t| t.contains("No cameras")), "{:?}", l.texts());
    assert_eq!(h.app.id(), "cameras");
}

#[test]
fn the_app_over_the_door_lists_the_cameras_asks_first_and_pulls_no_picture_before_the_yes() {
    let core = Core::default();
    let mut h = Host::new(CamerasApp::new(Box::new(port(&core))), Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    h.tick(0);
    let l = h.record();
    assert!(l.texts().iter().any(|t| t.contains("Front door")), "{:?}", l.texts());
    assert!(!core.log.lock().unwrap().iter().any(|c| c.1 == "frame"), "the list pulls no picture");
    assert!(core.log.lock().unwrap().iter().all(|c| c.0 == "cameras"), "every call is on the one domain");
}
