//! The stereo facet over the UI socket (F-CAM-34): `stereo.*` calls served from the core's `iyakki_core_api::stereo::Stereo` for the person the
//! listener is fixed to, and the client end that gives a UI program the same trait (`SocketStereo`), so the STEREO app runs in the UI program
//! as in the shell.
//!
//! * **Who.** The person and the scopes are the listener's, never the request's. `cameras:view` opens the domain (the pictures are those of a
//!   camera view the person already allowed); a change that stays (a calibration, the yes on the guided calibration's card) needs
//!   `cameras:consent`, like a yes on a camera card. A no, a stop, a mark and the board to print need no more than the view.
//! * **Pictures.** Both eyes and the depth picture (RGBA, one after the other) come in chunks of [`crate::facets::CHUNK`]: `stereo.frame
//!   {pair, after, offset, seq}`. The first chunk (offset 0) works the picture out once and keeps it for the connection; the next chunks name its
//!   `seq` and are read from what was kept, so the depth is not worked out again for every chunk.

use std::sync::{Arc, Mutex};

use iyakki_core_api::stereo::{DepthReading, GroundMapInfo, GuidedBoard, GuidedStatus, LineInfo, Stereo, StereoCalibration, StereoFrame, StereoMark};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

use crate::client::Connection;
use crate::facets::{b64_decode, b64_encode, enc, flag, invalid, missing, no_scope, refused, text, typed, Conn, CAMERAS_CONSENT, CAMERAS_VIEW, CHUNK};
use crate::server::Served;
use crate::CallResult;

/// The picture a connection is handing over: the pair, its number, the sizes and the three blocks one after the other.
pub(crate) struct Held {
    pair: String,
    seq: u64,
    width: u32,
    height: u32,
    near_mm: f32,
    far_mm: f32,
    data: Vec<u8>,
}

fn bbox(a: &Value) -> CallResult<[f32; 4]> {
    let b: [f32; 4] = typed(a, "bbox")?;
    if b.iter().all(|v| v.is_finite()) { Ok(b) } else { Err(invalid("`bbox` is four numbers")) }
}

pub(crate) fn stereo(s: &Served, conn: &mut Conn, method: &str, a: &Value) -> CallResult<Value> {
    let core = s.stereo.as_ref().ok_or_else(|| missing("stereo"))?.clone();
    if !s.ctx.allows(CAMERAS_VIEW) {
        return Err(no_scope(CAMERAS_VIEW));
    }
    let consent = || if s.ctx.allows(CAMERAS_CONSENT) { Ok(()) } else { Err(no_scope(CAMERAS_CONSENT)) };
    let user = conn.acting.clone().unwrap_or_else(|| s.ctx.identity.user.clone());
    let pair = || text(a, "pair");
    let ok = || Ok(json!({"ok": true}));
    match method {
        "calibration" => enc(&core.calibration(&user, pair()?).map_err(refused)?),
        "set_calibration" => {
            consent()?;
            let c: StereoCalibration = typed(a, "calibration")?;
            enc(&core.set_calibration(&user, pair()?, &c).map_err(refused)?)
        }
        "reset_calibration" => {
            consent()?;
            enc(&core.reset_calibration(&user, pair()?).map_err(refused)?)
        }
        "calibrate_with_known" => {
            consent()?;
            let mm = a.get("known_mm").and_then(Value::as_f64).filter(|v| v.is_finite()).ok_or_else(|| invalid("`known_mm` is a number"))?;
            enc(&core.calibrate_with_known(&user, pair()?, bbox(a)?, mm as f32).map_err(refused)?)
        }
        "frame" => {
            let offset = a.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
            let p = pair()?;
            if offset == 0 {
                let after = a.get("after").and_then(Value::as_u64).unwrap_or(0);
                match core.frame(&user, p, after).map_err(refused)? {
                    // `null` cannot be an answer: "nothing newer" is said in words
                    None => {
                        conn.stereo_frame = None;
                        return Ok(json!({"none": true}));
                    }
                    Some(f) => {
                        let mut data = Vec::with_capacity(f.left.len() * 3);
                        for b in [&f.left, &f.right, &f.depth] {
                            data.extend_from_slice(b);
                        }
                        conn.stereo_frame = Some(Held { pair: p.to_string(), seq: f.seq, width: f.width, height: f.height, near_mm: f.near_mm, far_mm: f.far_mm, data });
                    }
                }
            }
            let seq = a.get("seq").and_then(Value::as_u64);
            let h = match &conn.stereo_frame {
                Some(h) if h.pair == p && (offset == 0 || seq == Some(h.seq)) => h,
                // the kept picture is another one: the client starts again at offset 0
                _ => return Ok(json!({"moved": true})),
            };
            if offset > h.data.len() {
                return Err(invalid("`offset` is past the end of the picture"));
            }
            let end = (offset + CHUNK).min(h.data.len());
            Ok(json!({"seq": h.seq, "width": h.width, "height": h.height, "near_mm": h.near_mm, "far_mm": h.far_mm, "total": h.data.len(), "offset": offset, "data": b64_encode(&h.data[offset..end])}))
        }
        "distance_in" => enc(&core.distance_in(&user, pair()?, bbox(a)?).map_err(refused)?),
        "mark" => enc(&core.mark(&user, pair()?, text(a, "label")?, bbox(a)?).map_err(refused)?),
        "auto_mark" => enc(&core.auto_mark(&user, pair()?).map_err(refused)?),
        "unmark" => {
            let id = a.get("id").and_then(Value::as_u64).and_then(|v| u32::try_from(v).ok()).ok_or_else(|| invalid("`id` is a number"))?;
            core.unmark(&user, pair()?, id).map_err(refused)?;
            ok()
        }
        "marks" => enc(&core.marks(&user, pair()?)),
        "lines" => enc(&core.lines(&user, pair()?).map_err(refused)?),
        "ground_map" => enc(&core.ground_map(&user, pair()?).map_err(refused)?),
        // the guided calibration (F-STEREO-11): the start only shows the one card; the yes on it is a yes like a camera card's
        "guided_start" => {
            let b: GuidedBoard = typed(a, "board")?;
            enc(&core.guided_start(&user, pair()?, &b).map_err(refused)?)
        }
        "guided_decide" => {
            let yes = flag(a, "yes")?;
            if yes {
                consent()?;
            }
            enc(&core.guided_decide(&user, pair()?, text(a, "call")?, yes).map_err(refused)?)
        }
        "guided_status" => enc(&core.guided_status(&user, pair()?).map_err(refused)?),
        "guided_stop" => enc(&core.guided_stop(&user, pair()?).map_err(refused)?),
        "guided_print" => {
            let b: GuidedBoard = typed(a, "board")?;
            Ok(json!({"saved": core.guided_print(&user, &b, flag(a, "letter").unwrap_or(false)).map_err(refused)?}))
        }
        other => Err(crate::CallError::new(crate::ErrorCode::Unsupported, "transport.unknown_call", &format!("This machine does not know the call stereo.{other}."))),
    }
}

/// `Stereo` over a connection (the person is the machine's).
pub struct SocketStereo {
    conn: Arc<Mutex<Connection>>,
}

impl SocketStereo {
    pub fn new(conn: Arc<Mutex<Connection>>) -> SocketStereo {
        SocketStereo { conn }
    }

    fn call<T: DeserializeOwned>(&self, call: &str, args: Value) -> Result<T, String> {
        let v = self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner).call(call, args).map_err(|e| e.message)?;
        serde_json::from_value(v).map_err(|_| "the machine's answer was not readable".to_string())
    }
}

impl Stereo for SocketStereo {
    fn calibration(&self, _user: &str, pair: &str) -> Result<StereoCalibration, String> {
        self.call("stereo.calibration", json!({"pair": pair}))
    }
    fn set_calibration(&self, _user: &str, pair: &str, c: &StereoCalibration) -> Result<StereoCalibration, String> {
        self.call("stereo.set_calibration", json!({"pair": pair, "calibration": c}))
    }
    fn reset_calibration(&self, _user: &str, pair: &str) -> Result<StereoCalibration, String> {
        self.call("stereo.reset_calibration", json!({"pair": pair}))
    }
    fn calibrate_with_known(&self, _user: &str, pair: &str, bbox: [f32; 4], known_mm: f32) -> Result<StereoCalibration, String> {
        self.call("stereo.calibrate_with_known", json!({"pair": pair, "bbox": bbox, "known_mm": known_mm}))
    }
    fn frame(&self, _user: &str, pair: &str, after: u64) -> Result<Option<StereoFrame>, String> {
        let bad = || "the picture was not readable".to_string();
        'again: for _ in 0..3 {
            let mut data: Vec<u8> = Vec::new();
            let mut seq: Option<u64> = None;
            loop {
                let v: Value = self.call("stereo.frame", json!({"pair": pair, "after": after, "offset": data.len(), "seq": seq}))?;
                if v["none"] == true {
                    return Ok(None);
                }
                if v["moved"] == true {
                    continue 'again;
                }
                let s = v["seq"].as_u64().ok_or_else(bad)?;
                let total = v["total"].as_u64().ok_or_else(bad)? as usize;
                if seq.is_some_and(|x| x != s) {
                    continue 'again;
                }
                let chunk = b64_decode(v["data"].as_str().unwrap_or("")).ok_or_else(bad)?;
                if v["offset"].as_u64() != Some(data.len() as u64) || chunk.is_empty() && total > data.len() || total > 48 * 1024 * 1024 || total % 3 != 0 {
                    return Err(bad());
                }
                seq = Some(s);
                data.extend_from_slice(&chunk);
                if data.len() >= total {
                    let (w, h) = (v["width"].as_u64().unwrap_or(0) as u32, v["height"].as_u64().unwrap_or(0) as u32);
                    let n = total / 3;
                    if n != w as usize * h as usize * 4 {
                        return Err(bad());
                    }
                    let f32_of = |k: &str| v[k].as_f64().unwrap_or(0.0) as f32;
                    return Ok(Some(StereoFrame { seq: s, width: w, height: h, left: Arc::new(data[..n].to_vec()), right: Arc::new(data[n..2 * n].to_vec()), depth: Arc::new(data[2 * n..].to_vec()), near_mm: f32_of("near_mm"), far_mm: f32_of("far_mm") }));
                }
            }
        }
        Err("the picture kept changing; try again".into())
    }
    fn distance_in(&self, _user: &str, pair: &str, bbox: [f32; 4]) -> Result<DepthReading, String> {
        self.call("stereo.distance_in", json!({"pair": pair, "bbox": bbox}))
    }
    fn mark(&self, _user: &str, pair: &str, label: &str, bbox: [f32; 4]) -> Result<StereoMark, String> {
        self.call("stereo.mark", json!({"pair": pair, "label": label, "bbox": bbox}))
    }
    fn auto_mark(&self, _user: &str, pair: &str) -> Result<Vec<StereoMark>, String> {
        self.call("stereo.auto_mark", json!({"pair": pair}))
    }
    fn unmark(&self, _user: &str, pair: &str, id: u32) -> Result<(), String> {
        self.call::<Value>("stereo.unmark", json!({"pair": pair, "id": id})).map(|_| ())
    }
    fn marks(&self, _user: &str, pair: &str) -> Vec<StereoMark> {
        self.call("stereo.marks", json!({"pair": pair})).unwrap_or_default()
    }
    fn lines(&self, _user: &str, pair: &str) -> Result<Vec<LineInfo>, String> {
        self.call("stereo.lines", json!({"pair": pair}))
    }
    fn ground_map(&self, _user: &str, pair: &str) -> Result<GroundMapInfo, String> {
        self.call("stereo.ground_map", json!({"pair": pair}))
    }
    fn guided_start(&self, _user: &str, pair: &str, board: &GuidedBoard) -> Result<GuidedStatus, String> {
        self.call("stereo.guided_start", json!({"pair": pair, "board": board}))
    }
    fn guided_decide(&self, _user: &str, pair: &str, call: &str, yes: bool) -> Result<GuidedStatus, String> {
        self.call("stereo.guided_decide", json!({"pair": pair, "call": call, "yes": yes}))
    }
    fn guided_status(&self, _user: &str, pair: &str) -> Result<GuidedStatus, String> {
        self.call("stereo.guided_status", json!({"pair": pair}))
    }
    fn guided_stop(&self, _user: &str, pair: &str) -> Result<GuidedStatus, String> {
        self.call("stereo.guided_stop", json!({"pair": pair}))
    }
    fn guided_print(&self, _user: &str, board: &GuidedBoard, letter: bool) -> Result<String, String> {
        let v: Value = self.call("stereo.guided_print", json!({"board": board, "letter": letter}))?;
        v["saved"].as_str().map(str::to_string).ok_or_else(|| "the machine's answer was not readable".to_string())
    }
}
