//! The machine's cameras over the UI socket (F-SDK-1442, KI-28303): the CAMERAS app of the UI program lists, shows, snapshots and manages the cameras
//! through ONE served object, `CoreCameras`, made by the root call `core_cameras` (the pattern of `served_proc_owner.rs`). The UI program never opens a
//! camera and never holds the installation's hub; the core does (the owner's rule: everything through the core).
//!
//! The rules, kept in this one file:
//! * Who: every call acts for the account signed in on the connection (`acting(reg)?` first); nobody signed in is refused. The screen never names a
//!   person, and the rights (the CAMERA app allowed, the settings rights) are read from the core's own accounts, never taken from the screen.
//! * One source per connection and person: the source keeps what a camera's sound needs (who listens now), so it is made on the first call and kept
//!   until the person or their rights change.
//! * The core's source writes the audit lines itself (a snapshot, a recording change, a zone drawn), exactly as it does for the screen in the same process.
//! * Pictures cross as the pixels the hub made (at most the hub's own sizes), as base64 in the answer; the quiet value on the program's side is "no picture".
//!
//! How to remove: delete this file, its `mod` and `pub use` lines in `lib.rs`, the `cameras` field of `ServedParts`, the root chain lines in
//! `served_person.rs`, the connect in `agent_api.rs`, the wiring in `iyakki-compose/src/rpc.rs` and the line in `dist/split/rpc-manual.txt`.

use std::sync::{Arc, Mutex, PoisonError};

use iyakki_agent_api::{CamerasFacet, SharedCameraSource};
use iyakki_sec::policy::App;
use iyakki_shared::b64::{b64_decode, base64_encode};
use iyakki_tile_api::cameras::{AuditRow, CamInfo, CameraSource, Frame, Listen, MotionChange, MotionInfo, MotionRow, NewCam, PlayFrame, RecChange, RecDay, RecInfo, RecLimits, RecSeek, ShapeInfo};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreCameras";

/// The core's end: the real facet as the root object `CoreCameras`.
pub(crate) fn serve_cameras_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_cameras" => ServedParts::need(&root.parts.cameras, "camera hub").and_then(|facet| ser(&reg.add(Obj::Served(Arc::new(CamerasObj { facet, kept: Mutex::new(None) }))))),
        _ => return None,
    })
}

/// A picture on the wire: the pixels as base64.
#[derive(Serialize, Deserialize)]
struct WFrame {
    seq: u64,
    width: u32,
    height: u32,
    rgba: String,
}

fn wire_frame(f: Frame) -> WFrame {
    WFrame { seq: f.seq, width: f.width, height: f.height, rgba: base64_encode(&f.rgba) }
}

fn unwire_frame(w: WFrame) -> Option<Frame> {
    let rgba = b64_decode(&w.rgba)?;
    // a picture whose pixels do not fill its size is dropped, never drawn
    (rgba.len() == w.width as usize * w.height as usize * 4).then(|| Frame { seq: w.seq, width: w.width, height: w.height, rgba: Arc::new(rgba) })
}

/// A recording's picture on the wire.
#[derive(Serialize, Deserialize)]
struct WPlay {
    ts_ms: u64,
    label: String,
    frame: WFrame,
    prev_ms: Option<u64>,
    next_ms: Option<u64>,
}

struct Kept {
    user: String,
    manage: bool,
    usb_ok: bool,
    src: SharedCameraSource,
}

/// The object the program holds: every call is the source of the account of the connection.
struct CamerasObj {
    facet: Arc<dyn CamerasFacet>,
    kept: Mutex<Option<Kept>>,
}

impl CamerasObj {
    /// The signed-in person's source (made once, made again when the person or their rights change).
    fn source(&self, reg: &Registry<'_>) -> Result<SharedCameraSource, String> {
        let me = acting(reg)?;
        let policy = reg.policy_of(&me)?;
        let (manage, usb_ok) = (policy.manage_settings, policy.allows_app(App::Camera));
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(k) = kept.as_ref().filter(|k| k.user == me && k.manage == manage && k.usb_ok == usb_ok) {
            return Ok(k.src.clone());
        }
        let src = self.facet.source_for(&me, &policy).ok_or_else(|| format!("{}: this core serves no cameras", crate::served::NOT_SERVED))?;
        *kept = Some(Kept { user: me, manage, usb_ok, src: src.clone() });
        Ok(src)
    }
}

impl Served for CamerasObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let s = self.source(reg)?;
        match method {
            "can_manage" => ser(&s.can_manage()),
            "cameras" => ser(&s.cameras()),
            "people" => ser(&s.people()),
            "view" => {
                let (id, big): (String, bool) = de(a)?;
                ser(&s.view(&id, big).map(wire_frame))
            }
            "release_local" => ser(&s.release_local()),
            "release_local_except" => {
                let (shown,): (Vec<String>,) = de(a)?;
                ser(&s.release_local_except(&shown))
            }
            "snapshot" => {
                let (id,): (String,) = de(a)?;
                ser(&s.snapshot(&id)?)
            }
            "save" => {
                let (replacing, cam, password): (Option<String>, NewCam, Option<String>) = de(a)?;
                ser(&s.save(replacing.as_deref(), &cam, password.as_deref())?)
            }
            "remove" => {
                let (id,): (String,) = de(a)?;
                s.remove(&id)?;
                ser(&())
            }
            "trust_waiting" => {
                let (id,): (String,) = de(a)?;
                ser(&s.trust_waiting(&id))
            }
            "trust_approve" => {
                let (id, shown): (String, String) = de(a)?;
                ser(&s.trust_approve(&id, &shown)?)
            }
            "listen" => {
                let (id, on): (String, bool) = de(a)?;
                ser(&s.listen(&id, on))
            }
            "recording_ids" => ser(&s.recording_ids()),
            "rec_info" => {
                let (id,): (String,) = de(a)?;
                ser(&s.rec_info(&id))
            }
            "rec_set" => {
                let (id, change): (String, RecChange) = de(a)?;
                s.rec_set(&id, &change)?;
                ser(&())
            }
            "rec_limits" => ser(&s.rec_limits()),
            "rec_limits_set" => {
                let (total, free): (Option<u64>, Option<u64>) = de(a)?;
                s.rec_limits_set(total, free)?;
                ser(&())
            }
            "rec_days" => {
                let (id,): (String,) = de(a)?;
                ser(&s.rec_days(&id)?)
            }
            "rec_play_start" => {
                let (id, at): (String, u64) = de(a)?;
                s.rec_play_start(&id, at)?;
                ser(&())
            }
            "rec_frame" => {
                let (id, at, seek): (String, u64, RecSeek) = de(a)?;
                let p = s.rec_frame(&id, at, seek)?;
                ser(&p.map(|p| WPlay { ts_ms: p.ts_ms, label: p.label, frame: wire_frame(Frame { seq: 0, width: p.width, height: p.height, rgba: p.rgba }), prev_ms: p.prev_ms, next_ms: p.next_ms }))
            }
            "rec_export" => {
                let (id, from, to, confirmed): (String, u64, u64, bool) = de(a)?;
                ser(&s.rec_export(&id, from, to, confirmed)?)
            }
            "rec_audit" => {
                let (id,): (String,) = de(a)?;
                ser(&s.rec_audit(&id)?)
            }
            "motion_ids" => ser(&s.motion_ids()),
            "motion_info" => {
                let (id,): (String,) = de(a)?;
                ser(&s.motion_info(&id))
            }
            "motion_set" => {
                let (id, change): (String, MotionChange) = de(a)?;
                s.motion_set(&id, &change)?;
                ser(&())
            }
            "motion_shape_set" => {
                let (id, mask, shape): (String, bool, ShapeInfo) = de(a)?;
                s.motion_shape_set(&id, mask, &shape)?;
                ser(&())
            }
            "motion_shape_remove" => {
                let (id, mask, name): (String, bool, String) = de(a)?;
                s.motion_shape_remove(&id, mask, &name)?;
                ser(&())
            }
            "motion_events" => {
                let (id, from, to, limit): (String, u64, u64, usize) = de(a)?;
                ser(&s.motion_events(&id, from, to, limit)?)
            }
            "motion_thumb" => {
                let (id, event): (String, u64) = de(a)?;
                ser(&s.motion_thumb(&id, event)?.map(wire_frame))
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The object the core made for this program; released when the last holder (the facet or a source made from it) goes.
struct Handle {
    rpc: Rpc,
    obj: u64,
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

/// The cameras as the program has them: every call goes to the core, which holds it to the signed-in person. A call the core cannot answer gives the
/// quiet value (no cameras, no picture) or the core's sentence for a change; never a made-up camera.
pub struct RemoteCameras {
    h: Arc<Handle>,
}

impl RemoteCameras {
    /// Ask the core for its object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteCameras>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_cameras", json!([]))?;
        Ok(Arc::new(RemoteCameras { h: Arc::new(Handle { rpc: rpc.clone(), obj }) }))
    }
}

impl CamerasFacet for RemoteCameras {
    fn source_for(&self, _user: &str, _policy: &iyakki_sec::policy::Policy) -> Option<SharedCameraSource> {
        // the account and its rights are the connection's: what the program names here is dropped
        Some(Arc::new(RemoteCameraSource { h: self.h.clone() }))
    }
}

/// The CAMERAS app's source over the socket.
struct RemoteCameraSource {
    h: Arc<Handle>,
}

impl RemoteCameraSource {
    fn ask<T: serde::de::DeserializeOwned>(&self, method: &str, args: Value) -> Result<T, String> {
        self.h.rpc.call::<T>(IFACE, self.h.obj, method, args)
    }
}

impl CameraSource for RemoteCameraSource {
    fn can_manage(&self) -> bool {
        self.ask("can_manage", json!([])).unwrap_or(false)
    }
    fn cameras(&self) -> Vec<CamInfo> {
        self.ask("cameras", json!([])).unwrap_or_default()
    }
    fn people(&self) -> Vec<String> {
        self.ask("people", json!([])).unwrap_or_default()
    }
    fn view(&self, id: &str, big: bool) -> Option<Frame> {
        self.ask::<Option<WFrame>>("view", json!([id, big])).ok().flatten().and_then(unwire_frame)
    }
    fn release_local(&self) {
        let _ = self.ask::<()>("release_local", json!([]));
    }
    fn release_local_except(&self, shown: &[String]) {
        let _ = self.ask::<()>("release_local_except", json!([shown]));
    }
    fn snapshot(&self, id: &str) -> Result<String, String> {
        self.ask("snapshot", json!([id]))
    }
    fn save(&self, replacing: Option<&str>, cam: &NewCam, password: Option<&str>) -> Result<String, String> {
        self.ask("save", json!([replacing, cam, password]))
    }
    fn remove(&self, id: &str) -> Result<(), String> {
        self.ask("remove", json!([id]))
    }
    fn trust_waiting(&self, id: &str) -> Option<String> {
        self.ask::<Option<String>>("trust_waiting", json!([id])).ok().flatten()
    }
    fn trust_approve(&self, id: &str, shown: &str) -> Result<String, String> {
        self.ask("trust_approve", json!([id, shown]))
    }
    fn listen(&self, id: &str, on: bool) -> Listen {
        self.ask("listen", json!([id, on])).unwrap_or_else(Listen::Unavailable)
    }
    fn recording_ids(&self) -> Vec<String> {
        self.ask("recording_ids", json!([])).unwrap_or_default()
    }
    fn rec_info(&self, id: &str) -> Option<RecInfo> {
        self.ask::<Option<RecInfo>>("rec_info", json!([id])).ok().flatten()
    }
    fn rec_set(&self, id: &str, change: &RecChange) -> Result<(), String> {
        self.ask("rec_set", json!([id, change]))
    }
    fn rec_limits(&self) -> Option<RecLimits> {
        self.ask::<Option<RecLimits>>("rec_limits", json!([])).ok().flatten()
    }
    fn rec_limits_set(&self, total_mb: Option<u64>, min_free_mb: Option<u64>) -> Result<(), String> {
        self.ask("rec_limits_set", json!([total_mb, min_free_mb]))
    }
    fn rec_days(&self, id: &str) -> Result<Vec<RecDay>, String> {
        self.ask("rec_days", json!([id]))
    }
    fn rec_play_start(&self, id: &str, at_ms: u64) -> Result<(), String> {
        self.ask("rec_play_start", json!([id, at_ms]))
    }
    fn rec_frame(&self, id: &str, at_ms: u64, seek: RecSeek) -> Result<Option<PlayFrame>, String> {
        let p: Option<WPlay> = self.ask("rec_frame", json!([id, at_ms, seek]))?;
        Ok(p.and_then(|p| unwire_frame(p.frame).map(|f| PlayFrame { ts_ms: p.ts_ms, label: p.label, width: f.width, height: f.height, rgba: f.rgba, prev_ms: p.prev_ms, next_ms: p.next_ms })))
    }
    fn rec_export(&self, id: &str, from_ms: u64, to_ms: u64, confirmed: bool) -> Result<String, String> {
        self.ask("rec_export", json!([id, from_ms, to_ms, confirmed]))
    }
    fn rec_audit(&self, id: &str) -> Result<Vec<AuditRow>, String> {
        self.ask("rec_audit", json!([id]))
    }
    fn motion_ids(&self) -> Vec<String> {
        self.ask("motion_ids", json!([])).unwrap_or_default()
    }
    fn motion_info(&self, id: &str) -> Option<MotionInfo> {
        self.ask::<Option<MotionInfo>>("motion_info", json!([id])).ok().flatten()
    }
    fn motion_set(&self, id: &str, change: &MotionChange) -> Result<(), String> {
        self.ask("motion_set", json!([id, change]))
    }
    fn motion_shape_set(&self, id: &str, mask: bool, shape: &ShapeInfo) -> Result<(), String> {
        self.ask("motion_shape_set", json!([id, mask, shape]))
    }
    fn motion_shape_remove(&self, id: &str, mask: bool, name: &str) -> Result<(), String> {
        self.ask("motion_shape_remove", json!([id, mask, name]))
    }
    fn motion_events(&self, id: &str, from_ms: u64, to_ms: u64, limit: usize) -> Result<Vec<MotionRow>, String> {
        self.ask("motion_events", json!([id, from_ms, to_ms, limit]))
    }
    fn motion_thumb(&self, id: &str, event: u64) -> Result<Option<Frame>, String> {
        let f: Option<WFrame> = self.ask("motion_thumb", json!([id, event]))?;
        Ok(f.and_then(unwire_frame))
    }
}

/// What the program has when the core gives no camera object: no cameras, nothing to change, and a change says why.
pub struct RefusingCameras(pub String);

impl CamerasFacet for RefusingCameras {}

#[cfg(test)]
#[path = "served_cameras_tests.rs"]
mod tests;
