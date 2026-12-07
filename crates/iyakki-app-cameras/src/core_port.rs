//! The cameras port over a tile's one door, `call("cameras", method, json)` (feature `tile`, F-SDK-949). The host checks that the manifest names the `cameras`
//! capability before anything is forwarded; the core would answer for the person's own cameras only, ask its consent card before any picture, and write the audit
//! lines with names only (the same rules as the in-memory port). The core's tile host has no `cameras` domain yet (the same finding as the calendar's, see
//! `docs/development/SDK-MIGRATION-CAMERAS-NOTES.md`): a host that does not know the domain refuses, and the port then says so in a sentence.
//!
//! Methods and their JSON. `list` -> `[camera]`; `open {cameras, large, label}` -> `[camera]`; `decide {call, approve}`; `state` -> `{phase, reason, indicator, cameras}` with
//! `phase` one of `awaiting_consent`, `open`, `denied`, `closed`; `set_visible {visible}`; `frame {camera, after, format}` -> null or `{format, width, height, seq, data}` (the
//! bytes in base64, `format` `rgba` or `jpeg`); `overlay {camera}` -> `{zones, marks}`; `snapshot {camera}` -> the call id of the card; `ptz {camera, cmd}` -> `{call}` (null
//! when the move ran at once); `events` -> `[event]`; `close`. A camera is `{id, name, status, detail, ptz, recording, motion_watch, width, height}`.

use std::sync::Arc;

use iyakki_sdk_tile::kit::Source;
use iyakki_sdk_tile::ports::Shared;
use iyakki_ui_sdk::cameras::{CamAction, CamEvent, CamInfo, CamResult, CamStatus, CameraPort, Mark, Overlay, Phase, Ptz, Shape, ViewState};
use iyakki_ui_sdk::canvas::{Image, ImageFormat};
use iyakki_ui_sdk::list::b64_decode;
use serde_json::{json, Value};

pub struct CoreCameras<S: Source> {
    door: Shared<S>,
}

impl<S: Source> CoreCameras<S> {
    pub fn new(door: Shared<S>) -> CoreCameras<S> {
        CoreCameras { door }
    }

    fn ask(&self, method: &str, args: Value) -> CamResult<Value> {
        self.door.call("cameras", method, &args).map_err(|e| if e.is_empty() { "The cameras did not answer.".to_string() } else { e })
    }
}

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_string()
}

fn n(v: &Value, k: &str) -> u64 {
    v[k].as_u64().unwrap_or(0)
}

fn status_of(w: &str) -> CamStatus {
    match w {
        "live" => CamStatus::Live,
        "lost" => CamStatus::Lost,
        "needs_addon" => CamStatus::NeedsAddon,
        "busy" => CamStatus::Busy,
        "needs_password" => CamStatus::NeedsPassword,
        "dark" => CamStatus::Dark,
        _ => CamStatus::Connecting,
    }
}

fn action_of(w: &str) -> CamAction {
    match w {
        "snapshot" => CamAction::Snapshot,
        "ptz" => CamAction::Ptz,
        _ => CamAction::View,
    }
}

fn cam_of(v: &Value) -> CamInfo {
    CamInfo {
        id: s(v, "id"),
        name: s(v, "name"),
        status: status_of(&s(v, "status")),
        detail: s(v, "detail"),
        ptz: v["ptz"].as_bool().unwrap_or(false),
        recording: v["recording"].as_bool().unwrap_or(false),
        motion_watch: v["motion_watch"].as_bool().unwrap_or(false),
        size: (n(v, "width") as u32, n(v, "height") as u32),
    }
}

fn cams_of(v: &Value) -> Vec<CamInfo> {
    v.as_array().map(|a| a.iter().map(cam_of).collect()).unwrap_or_default()
}

fn mark_of(v: &Value) -> Mark {
    let b = |i: usize| v["bbox"][i].as_f64().unwrap_or(0.0) as f32;
    Mark { id: n(v, "id"), at_ms: n(v, "at_ms"), zone: s(v, "zone"), score: n(v, "score") as u8, bbox: [b(0), b(1), b(2), b(3)], active: v["active"].as_bool().unwrap_or(false) }
}

fn shape_of(v: &Value) -> Shape {
    Shape {
        name: s(v, "name"),
        include: v["include"].as_bool().unwrap_or(true),
        mask: v["mask"].as_bool().unwrap_or(false),
        points: v["points"].as_array().map(|p| p.iter().map(|q| (q[0].as_f64().unwrap_or(0.0) as f32, q[1].as_f64().unwrap_or(0.0) as f32)).collect()).unwrap_or_default(),
    }
}

fn event_of(v: &Value) -> Option<CamEvent> {
    Some(match v["kind"].as_str()? {
        "approval" => CamEvent::Approval { call: s(v, "call"), action: action_of(&s(v, "action")), camera: s(v, "camera"), summary: s(v, "summary"), detail: s(v, "detail"), remember: false },
        "decision" => CamEvent::Decision { call: s(v, "call"), action: action_of(&s(v, "action")), approved: v["approved"].as_bool().unwrap_or(false), by: s(v, "by") },
        "motion" => CamEvent::Motion { camera: s(v, "camera"), mark: mark_of(&v["mark"]) },
        "snapshot" => CamEvent::Snapshot { camera: s(v, "camera"), file: s(v, "file"), folder: s(v, "folder") },
        "failed" => CamEvent::Failed { camera: s(v, "camera"), action: action_of(&s(v, "action")), error: s(v, "error") },
        "status" => CamEvent::Status { camera: s(v, "camera"), status: status_of(&s(v, "status")), detail: s(v, "detail") },
        _ => return None,
    })
}

impl<S: Source> CameraPort for CoreCameras<S> {
    fn list(&mut self) -> CamResult<Vec<CamInfo>> {
        self.ask("list", json!({})).map(|v| cams_of(&v))
    }

    fn open(&mut self, cameras: &[String], large: bool, label: &str) -> CamResult<Vec<CamInfo>> {
        self.ask("open", json!({ "cameras": cameras, "large": large, "label": label })).map(|v| cams_of(&v))
    }

    fn decide(&mut self, call: &str, approve: bool) -> CamResult<()> {
        self.ask("decide", json!({ "call": call, "approve": approve })).map(|_| ())
    }

    fn state(&mut self) -> CamResult<ViewState> {
        let v = self.ask("state", json!({}))?;
        let phase = match s(&v, "phase").as_str() {
            "awaiting_consent" => Phase::AwaitingConsent,
            "open" => Phase::Open,
            "denied" => Phase::Denied(s(&v, "reason")),
            _ => Phase::Closed,
        };
        Ok(ViewState { phase, indicator: v["indicator"].as_bool().unwrap_or(false), cameras: cams_of(&v["cameras"]) })
    }

    fn set_visible(&mut self, visible: bool) -> CamResult<()> {
        self.ask("set_visible", json!({ "visible": visible })).map(|_| ())
    }

    fn frame(&mut self, camera: &str, after: u64, format: ImageFormat) -> CamResult<Option<Image>> {
        let v = self.ask("frame", json!({ "camera": camera, "after": after, "format": format.key() }))?;
        if v.is_null() {
            return Ok(None);
        }
        let data = b64_decode(v["data"].as_str().unwrap_or("")).ok_or("The picture was not readable.")?;
        let img = Image { format: ImageFormat::from_key(&s(&v, "format")).unwrap_or(format), width: n(&v, "width") as u32, height: n(&v, "height") as u32, seq: n(&v, "seq"), data: Arc::new(data) };
        // a picture that breaks the limits is dropped here, never handed to a canvas
        img.check().map(|()| Some(img))
    }

    fn overlay(&mut self, camera: &str) -> CamResult<Overlay> {
        let v = self.ask("overlay", json!({ "camera": camera }))?;
        Ok(Overlay { zones: v["zones"].as_array().map(|a| a.iter().map(shape_of).collect()).unwrap_or_default(), marks: v["marks"].as_array().map(|a| a.iter().map(mark_of).collect()).unwrap_or_default() })
    }

    fn snapshot(&mut self, camera: &str) -> CamResult<String> {
        let v = self.ask("snapshot", json!({ "camera": camera }))?;
        v.as_str().map(str::to_string).ok_or_else(|| "The core gave no card for the picture.".to_string())
    }

    fn ptz(&mut self, camera: &str, cmd: Ptz) -> CamResult<Option<String>> {
        let cmd = match cmd {
            Ptz::Move { pan, tilt, zoom } => json!({ "kind": "move", "pan": pan, "tilt": tilt, "zoom": zoom }),
            Ptz::Absolute { pan, tilt, zoom } => json!({ "kind": "absolute", "pan": pan, "tilt": tilt, "zoom": zoom }),
            Ptz::Stop => json!({ "kind": "stop" }),
        };
        let v = self.ask("ptz", json!({ "camera": camera, "cmd": cmd }))?;
        Ok(v["call"].as_str().map(str::to_string))
    }

    fn events(&mut self) -> Vec<CamEvent> {
        match self.ask("events", json!({})) {
            Ok(v) => v.as_array().map(|a| a.iter().filter_map(event_of).collect()).unwrap_or_default(),
            Err(_) => Vec::new(),
        }
    }

    fn close(&mut self) {
        let _ = self.ask("close", json!({}));
    }
}
