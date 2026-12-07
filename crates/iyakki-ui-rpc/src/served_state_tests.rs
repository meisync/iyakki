//! Unit tests for the dev screen state over the socket: the wire form of a frame, the beat and publish pacing, and the refusals of a
//! published frame. Nothing here touches the data folder (the refusals come before any write).

use super::*;
use crate::Host;
use iyakki_shared::b64::base64_encode;
use iyakki_shared::devmode_state::{Rect, RawField};
use serde_json::json;
use std::sync::Mutex;

fn sample_raw() -> Raw {
    Raw {
        app: "Home".to_string(),
        page: "Dev".to_string(),
        size: (800, 600),
        texts: vec![(1.5, 2.0, "Hi".to_string())],
        hits: vec![("ok".to_string(), Rect { x: 1.0, y: 2.0, w: 3.0, h: 4.0 })],
        fields: vec![RawField { rect: Rect { x: 0.0, y: 0.0, w: 5.0, h: 6.0 }, focused: true, secret: false }],
    }
}

fn host_and_reg() -> Host {
    Host::new()
}

#[test]
fn a_frame_goes_to_the_wire_as_one_json_object_with_arrays_for_its_parts() {
    let wire = WRaw::from(&sample_raw());
    assert_eq!(
        serde_json::to_value(&wire).expect("encodes"),
        json!({
            "app": "Home",
            "page": "Dev",
            "size": [800, 600],
            "texts": [[1.5, 2.0, "Hi"]],
            "hits": [["ok", [1.0, 2.0, 3.0, 4.0]]],
            "fields": [[[0.0, 0.0, 5.0, 6.0], true, false]]
        })
    );
}

#[test]
fn a_frame_read_back_from_the_wire_form_is_the_same_frame() {
    let back: Raw = WRaw::from(&sample_raw()).into();
    assert_eq!(back.app, "Home");
    assert_eq!(back.page, "Dev");
    assert_eq!(back.size, (800, 600));
    assert_eq!(back.texts, vec![(1.5, 2.0, "Hi".to_string())]);
    assert_eq!(back.hits[0].0, "ok");
    assert_eq!((back.hits[0].1.x, back.hits[0].1.w), (1.0, 3.0));
    assert_eq!(back.fields[0].rect.h, 6.0);
    assert!(back.fields[0].focused);
    assert!(!back.fields[0].secret);
}

#[test]
fn a_beat_waits_the_full_interval_before_it_asks_again() {
    let last = Mutex::new(None);
    let t0 = Instant::now();
    assert!(due(&last, t0, BEAT));
    assert!(!due(&last, t0 + Duration::from_millis(499), BEAT));
    assert!(due(&last, t0 + BEAT, BEAT));
}

#[test]
fn the_core_refuses_a_frame_that_is_not_base64() {
    let host = host_and_reg();
    let reg = Registry { host: &host, conn: 1 };
    let obj = DevStateObj { dir: PathBuf::new() };
    assert_eq!(obj.serve(&reg, "publish", json!(["!!", 0])), Err("the bytes are not valid base64".to_string()));
}

#[test]
fn the_core_refuses_bytes_that_are_not_a_frame() {
    let host = host_and_reg();
    let reg = Registry { host: &host, conn: 1 };
    let obj = DevStateObj { dir: PathBuf::new() };
    let err = obj.serve(&reg, "publish", json!([base64_encode(b"{}"), 0])).unwrap_err();
    assert!(err.starts_with("the frame is not one: missing field `app`"), "got {err}");
}

#[test]
fn the_core_refuses_a_frame_over_four_mib() {
    let host = host_and_reg();
    let reg = Registry { host: &host, conn: 1 };
    let obj = DevStateObj { dir: PathBuf::new() };
    let big = vec![b' '; MAX_FRAME + 1];
    let err = obj.serve(&reg, "publish", json!([base64_encode(&big), 0])).unwrap_err();
    assert_eq!(err, "a frame of 4194305 bytes is more than the 4194304 the core takes");
}

#[test]
fn the_dev_state_object_names_no_other_call() {
    let host = host_and_reg();
    let reg = Registry { host: &host, conn: 1 };
    let obj = DevStateObj { dir: PathBuf::new() };
    assert_eq!(obj.serve(&reg, "zap", json!([])), Err("DevState has no call zap".to_string()));
}
