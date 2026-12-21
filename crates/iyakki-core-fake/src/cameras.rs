//! The fake camera views: scripted cameras with scripted frames, no network, no device, nothing written. It follows the same rules as the
//! real core (the limits and sentences of `iyakki_core_api::cameras`, a camera is visible to its owner and the people on its list only, a
//! view starts nothing until the person allows its card, a snapshot asks every time, the first move of a camera asks) so a test of an SDK
//! app against it means the same thing as against the device. It records `pulled` (how many frames it handed out per camera), the audit
//! lines and the snapshots it was asked to save; it never writes a file, so a test can prove that a view writes nothing.

use iyakki_core_api::cameras::{CameraGrant, GrantScope, CameraModes, ModeChoice, ModeInfo, ModeReport, RateAsk, StereoInfo, SWITCHED_OFF, check_spec, clean_name, view_card, CamAction, CamEvent, CamFrame, CamStatus, CameraInfo, Cameras, FrameFormat, MotionMark, Overlay, OverlayShape, PtzCommand, SourceKind, ViewInfo, ViewPhase, ViewSpec, ViewState, MAX_CELLS, MAX_MARKS, MAX_QUEUED_EVENTS, MAX_SHAPES, MAX_VIEWS_PER_APP, MAX_VIEWS_PER_PERSON, NOT_YOURS};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

/// A camera the test adds.
#[derive(Clone, Debug)]
pub struct FakeCam {
    pub id: String,
    pub name: String,
    pub owner: String,
    pub allowed: Vec<String>,
    pub source: SourceKind,
    pub ptz: bool,
    pub status: CamStatus,
    pub detail: String,
    pub recording: bool,
    pub motion_watch: bool,
    /// The sizes and rates the camera offers (a USB camera that can say; empty: it cannot).
    pub modes: Vec<ModeInfo>,
}

impl FakeCam {
    pub fn new(id: &str, name: &str, owner: &str) -> FakeCam {
        FakeCam { id: id.into(), name: name.into(), owner: owner.into(), allowed: Vec::new(), source: SourceKind::Network, ptz: false, status: CamStatus::Live, detail: String::new(), recording: false, motion_watch: false, modes: Vec::new() }
    }
    /// A USB camera that offers these modes.
    pub fn with_modes(mut self, modes: Vec<ModeInfo>) -> FakeCam {
        self.source = SourceKind::Usb;
        self.modes = modes;
        self
    }
    pub fn allowing(mut self, people: &[&str]) -> FakeCam {
        self.allowed = people.iter().map(|p| p.to_string()).collect();
        self
    }
    pub fn with_ptz(mut self) -> FakeCam {
        self.ptz = true;
        self
    }
    pub fn recording(mut self) -> FakeCam {
        self.recording = true;
        self
    }

    fn visible_to(&self, user: &str) -> bool {
        self.owner == user || self.allowed.iter().any(|a| a == user)
    }
}

struct Pic {
    seq: u64,
    w: u32,
    h: u32,
    rgba: Arc<Vec<u8>>,
    jpeg: Arc<Vec<u8>>,
}

struct Cam {
    spec: FakeCam,
    pic: Option<Pic>,
    seq: u64,
    zones: Vec<OverlayShape>,
    marks: Vec<MotionMark>,
    ptz_log: Vec<PtzCommand>,
}

enum Pending {
    View,
    Snapshot(String),
    Ptz(String, PtzCommand),
}

struct View {
    user: String,
    app: String,
    cameras: Vec<String>,
    phase: ViewPhase,
    visible: bool,
    out: VecDeque<CamEvent>,
    pending: BTreeMap<String, Pending>,
    moved: Vec<String>,
}

/// One kept yes: the person, the app, how long, and the camera ids it names.
struct Held {
    user: String,
    app: String,
    scope: GrantScope,
    cameras: Vec<String>,
}

#[derive(Default)]
struct State {
    cams: BTreeMap<String, Cam>,
    views: BTreeMap<String, View>,
    audit: Vec<String>,
    pulled: BTreeMap<String, u64>,
    snapshots: Vec<(String, String)>,
    next: u32,
    no_screen: bool,
    snapshot_fails: Option<String>,
    off: Vec<String>,
    /// The yes answers kept for apps (D-CAM-CONSENT-CHOICES-1211; the session ones are what F-SDK-9980 kept for the Cameras app).
    held: Vec<Held>,
    /// The saved choice of cameras per person (owner 2026-12-04).
    saved: BTreeMap<String, Vec<String>>,
    /// The WebRTC choices per person (D-CAM-WEBRTC-1216), by the rules the real core shares.
    webrtc: BTreeMap<String, iyakki_core_api::cameras_webrtc::WebrtcChoice>,
    /// Stereo pairs the test declares, the modes chosen per camera or pair, and the rates a test says were measured.
    pairs: Vec<StereoInfo>,
    chosen: BTreeMap<String, ModeChoice>,
    measured: BTreeMap<String, f32>,
}

#[derive(Default)]
pub struct FakeCameras {
    st: Mutex<State>,
}

fn lock(m: &Mutex<State>) -> std::sync::MutexGuard<'_, State> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl FakeCameras {
    pub fn new() -> FakeCameras {
        FakeCameras::default()
    }

    /// A sign-out of `user`: the remembered live-view yes ends (F-SDK-9980).
    /// A session yes and a while-open yes end; an always yes stays on the device.
    pub fn sign_out(&self, user: &str) {
        let mut s = lock(&self.st);
        let had = s.held.iter().any(|h| h.user == user && h.scope == GrantScope::Session);
        s.held.retain(|h| !(h.user == user && h.scope != GrantScope::Always));
        if had {
            s.audit.push("cameras.remember cameras taken back (signed out)".into());
        }
    }

    pub fn add(&self, cam: FakeCam) {
        let id = cam.id.clone();
        lock(&self.st).cams.insert(id, Cam { spec: cam, pic: None, seq: 0, zones: Vec::new(), marks: Vec::new(), ptz_log: Vec::new() });
    }

    /// The camera shows a new picture (RGBA, width times height times 4 bytes); the sequence number grows. A fake JPEG (the marker bytes
    /// and the size) is made for the other format. Returns the new sequence number.
    pub fn push_frame(&self, camera: &str, w: u32, h: u32, rgba: Vec<u8>) -> u64 {
        assert_eq!(rgba.len(), (w * h * 4) as usize, "a frame is width x height x 4 bytes");
        let mut s = lock(&self.st);
        let c = s.cams.get_mut(camera).expect("a camera that was added");
        c.seq += 1;
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0];
        jpeg.extend_from_slice(&w.to_be_bytes());
        jpeg.extend_from_slice(&h.to_be_bytes());
        jpeg.push(rgba.first().copied().unwrap_or(0));
        jpeg.extend_from_slice(&[0xFF, 0xD9]);
        c.pic = Some(Pic { seq: c.seq, w, h, rgba: Arc::new(rgba), jpeg: Arc::new(jpeg) });
        c.seq
    }

    /// A flat picture of one colour.
    pub fn push_solid(&self, camera: &str, w: u32, h: u32, rgb: [u8; 3]) -> u64 {
        self.push_frame(camera, w, h, rgb.iter().copied().chain([255]).cycle().take((w * h * 4) as usize).collect())
    }

    pub fn set_status(&self, camera: &str, status: CamStatus, detail: &str) {
        let mut s = lock(&self.st);
        if let Some(c) = s.cams.get_mut(camera) {
            c.spec.status = status;
            c.spec.detail = detail.into();
        }
        let ids: Vec<String> = s.views.iter().filter(|(_, v)| v.cameras.iter().any(|c| c == camera) && v.phase == ViewPhase::Open).map(|(k, _)| k.clone()).collect();
        for id in ids {
            let v = s.views.get_mut(&id).unwrap();
            if v.out.len() < MAX_QUEUED_EVENTS {
                v.out.push_back(CamEvent::Status { camera: camera.into(), status, detail: detail.into() });
            }
        }
    }

    /// The zones and masks of the owner's motion detector, as the overlay shows them to the owner.
    pub fn set_zones(&self, camera: &str, zones: Vec<OverlayShape>) {
        if let Some(c) = lock(&self.st).cams.get_mut(camera) {
            c.zones = zones;
        }
    }

    /// The detector found motion: a mark for the overlay, and an event for every open, allowed view of the camera's owner.
    pub fn push_motion(&self, camera: &str, mark: MotionMark) {
        let mut s = lock(&self.st);
        let Some(c) = s.cams.get_mut(camera) else { return };
        c.marks.push(mark.clone());
        let owner = c.spec.owner.clone();
        for v in s.views.values_mut() {
            if v.user == owner && v.phase == ViewPhase::Open && v.cameras.iter().any(|x| x == camera) && v.out.len() < MAX_QUEUED_EVENTS {
                v.out.push_back(CamEvent::Motion { camera: camera.into(), mark: mark.clone() });
            }
        }
    }

    /// The machine cannot show a card (no screen, a remote session): every card is answered by the system with no.
    pub fn no_screen(&self, on: bool) {
        lock(&self.st).no_screen = on;
    }

    /// The next saved snapshot fails with this sentence.
    pub fn fail_snapshots(&self, why: Option<&str>) {
        lock(&self.st).snapshot_fails = why.map(str::to_string);
    }

    /// Declare a stereo pair (both eyes must be cameras the person may watch for it to be listed).
    pub fn add_pair(&self, pair: StereoInfo) {
        lock(&self.st).pairs.push(pair);
    }

    /// The rate a measurement of this camera or pair reports (none set: nothing arrived, as with a camera that never sends).
    pub fn set_measured(&self, target: &str, fps: f32) {
        lock(&self.st).measured.insert(target.into(), fps);
    }

    /// The audit lines the core wrote (names only).
    pub fn audit(&self) -> Vec<String> {
        lock(&self.st).audit.clone()
    }

    /// How many pictures were handed out for a camera, over all the views.
    pub fn pulled(&self, camera: &str) -> u64 {
        lock(&self.st).pulled.get(camera).copied().unwrap_or(0)
    }

    /// `(person, camera id)` for every snapshot the core was allowed to save. Nothing is written: this is the whole effect.
    pub fn snapshots(&self) -> Vec<(String, String)> {
        lock(&self.st).snapshots.clone()
    }

    /// The commands a camera received, in order.
    pub fn ptz_log(&self, camera: &str) -> Vec<PtzCommand> {
        lock(&self.st).cams.get(camera).map(|c| c.ptz_log.clone()).unwrap_or_default()
    }

    /// The names of the cameras shown right now to anyone (views that are allowed, open and visible): what the machine's sign reports.
    pub fn indicator_names(&self) -> Vec<String> {
        let s = lock(&self.st);
        let mut v: Vec<String> = s.views.values().filter(|v| v.phase == ViewPhase::Open && v.visible).flat_map(|v| v.cameras.iter().filter_map(|c| s.cams.get(c).map(|c| c.spec.name.clone()))).collect();
        v.sort();
        v.dedup();
        v
    }
}

fn info(c: &Cam) -> CameraInfo {
    CameraInfo { id: c.spec.id.clone(), name: clean_name(&c.spec.name), source: c.spec.source, status: c.spec.status, detail: clean_name(&c.spec.detail), ptz: c.spec.ptz, recording: c.spec.recording, motion_watch: c.spec.motion_watch, size: c.pic.as_ref().map(|p| (p.w, p.h)).unwrap_or((0, 0)) }
}

fn mine<'a>(s: &'a mut State, user: &str, view: &str) -> Result<&'a mut View, String> {
    match s.views.get_mut(view) {
        Some(v) if v.user == user && v.phase != ViewPhase::Closed => Ok(v),
        _ => Err("no such camera view".into()),
    }
}

impl State {
    fn call_id(&mut self) -> String {
        self.next += 1;
        format!("c{}", self.next)
    }

    fn names(&self, ids: &[String]) -> Vec<String> {
        ids.iter().filter_map(|i| self.cams.get(i).map(|c| c.spec.name.clone())).collect()
    }
}

/// The mode a choice names among `modes`, or the sentence for why not (the same refusals as the device: never a quiet other size).
fn pick_mode(modes: &[ModeInfo], c: &ModeChoice) -> Result<(ModeInfo, Option<f32>), String> {
    let here: Vec<&ModeInfo> = modes.iter().filter(|m| (m.width, m.height) == (c.width, c.height) && (c.format.is_empty() || m.format == c.format)).collect();
    let offered = || modes.iter().map(|m| format!("{}x{} {} at {}", m.width, m.height, m.format, m.fps.iter().map(|f| format!("{f}")).collect::<Vec<_>>().join("/"))).collect::<Vec<_>>().join(", ");
    if here.is_empty() {
        return Err(format!("the camera does not offer {}x{}; it offers {}", c.width, c.height, offered()));
    }
    let mut best: Option<(&ModeInfo, Option<f32>)> = None;
    for m in here {
        let rate = match c.rate {
            RateAsk::Camera => None,
            RateAsk::Highest => m.fps.iter().copied().fold(None, |a: Option<f32>, f| Some(a.map_or(f, |x| x.max(f)))),
            RateAsk::Fps(f) => match m.fps.iter().copied().find(|o| (o - f).abs() < 0.5) {
                Some(o) => Some(o),
                None => continue,
            },
        };
        let better = best.is_none_or(|(b, br)| rate.unwrap_or(0.0) > br.unwrap_or(0.0) || (rate == br && m.format == "MJPEG" && b.format != "MJPEG"));
        if better {
            best = Some((m, rate));
        }
    }
    best.map(|(m, r)| (m.clone(), r)).ok_or_else(|| format!("the camera does not offer that rate at {}x{}; it offers {}", c.width, c.height, offered()))
}

impl Cameras for FakeCameras {
    fn modes(&self, user: &str, _app: &str) -> Vec<CameraModes> {
        let s = lock(&self.st);
        s.cams.values().filter(|c| c.spec.visible_to(user) && c.spec.source == SourceKind::Usb && !c.spec.modes.is_empty()).map(|c| CameraModes { camera: c.spec.id.clone(), name: clean_name(&c.spec.name), modes: c.spec.modes.clone(), chosen: s.chosen.get(&c.spec.id).cloned() }).collect()
    }

    fn stereo_pairs(&self, user: &str, _app: &str) -> Vec<StereoInfo> {
        let s = lock(&self.st);
        let ok = |id: &str| s.cams.get(id).is_some_and(|c| c.spec.visible_to(user) && c.spec.source == SourceKind::Usb);
        s.pairs.iter().filter(|p| ok(&p.left) && ok(&p.right)).cloned().map(|mut p| {
            p.name = clean_name(&p.name);
            p
        }).collect()
    }

    fn set_mode(&self, user: &str, target: &str, choice: &ModeChoice, measure: bool) -> Result<ModeReport, String> {
        let choice = choice.checked()?;
        let mut s = lock(&self.st);
        let (modes, eyes): (Vec<ModeInfo>, Vec<String>) = if let Some(p) = s.pairs.iter().find(|p| p.id == target) {
            let ok = |id: &str| s.cams.get(id).is_some_and(|c| c.spec.visible_to(user) && c.spec.source == SourceKind::Usb);
            if !(ok(&p.left) && ok(&p.right)) {
                return Err(NOT_YOURS.into());
            }
            (p.modes.clone(), vec![p.left.clone(), p.right.clone()])
        } else {
            match s.cams.get(target) {
                Some(c) if c.spec.visible_to(user) && c.spec.source == SourceKind::Usb && !c.spec.modes.is_empty() => (c.spec.modes.clone(), vec![target.to_string()]),
                _ => return Err(NOT_YOURS.into()),
            }
        };
        let (mode, rate) = pick_mode(&modes, &choice)?;
        for e in &eyes {
            s.chosen.insert(e.clone(), choice.clone());
        }
        s.chosen.insert(target.to_string(), choice.clone());
        s.audit.push(format!("cameras.mode {target}: {}x{} {}{}", mode.width, mode.height, mode.format, if measure { " (measured)" } else { "" }));
        let measured = if measure { s.measured.get(target).copied() } else { None };
        Ok(ModeReport { target: target.into(), width: mode.width, height: mode.height, format: mode.format, asked_fps: rate, granted_fps: if measure { rate } else { None }, measured_fps: measured, right_measured_fps: None, frames: if measured.is_some() { 120 } else { 0 }, seconds: if measure { 2.0 } else { 0.0 }, note: if measure { String::new() } else { "chosen for the next time the camera opens".into() } })
    }

    fn list(&self, user: &str, _app: &str) -> Vec<CameraInfo> {
        lock(&self.st).cams.values().filter(|c| c.spec.visible_to(user)).map(info).collect()
    }

    fn webrtc_status(&self, user: &str) -> iyakki_core_api::cameras::WebrtcStatus {
        let s = lock(&self.st);
        let cams: Vec<CameraInfo> = s.cams.values().filter(|c| c.spec.visible_to(user)).map(info).collect();
        let may = |id: &str| s.cams.get(id).is_some_and(|c| c.spec.owner == user || c.spec.source == SourceKind::Usb);
        s.webrtc.get(user).cloned().unwrap_or_default().status(&cams, &may, Default::default())
    }

    fn webrtc_set(&self, user: &str, camera: &str, setting: iyakki_core_api::cameras::WebrtcSetting) -> Result<String, String> {
        let mut s = lock(&self.st);
        let cams: Vec<CameraInfo> = s.cams.values().filter(|c| c.spec.visible_to(user)).map(info).collect();
        let may = |id: &str| s.cams.get(id).is_some_and(|c| c.spec.owner == user || c.spec.source == SourceKind::Usb);
        let mut choice = s.webrtc.get(user).cloned().unwrap_or_default();
        let said = choice.apply(setting, camera, &cams, &may, Default::default())?;
        let name = cams.iter().find(|c| c.id == camera).map(|c| c.name.clone()).unwrap_or_default();
        s.webrtc.insert(user.to_string(), choice);
        s.audit.push(format!("cameras.webrtc {user} {}: {name}", setting.word()));
        Ok(said)
    }

    fn saved_view(&self, user: &str) -> Vec<String> {
        let s = lock(&self.st);
        s.saved.get(user).map(|v| v.iter().filter(|i| s.cams.get(*i).is_some_and(|c| c.spec.visible_to(user))).take(MAX_CELLS).cloned().collect()).unwrap_or_default()
    }

    fn save_view(&self, user: &str, ids: &[String]) -> Result<(), String> {
        if ids.len() > MAX_CELLS {
            return Err(format!("a camera view shows 1 to {MAX_CELLS} cameras"));
        }
        let mut s = lock(&self.st);
        for id in ids {
            if !s.cams.get(id).is_some_and(|c| c.spec.visible_to(user)) {
                return Err(NOT_YOURS.into());
            }
        }
        let mut seen: Vec<String> = Vec::new();
        for id in ids {
            if !seen.contains(id) {
                seen.push(id.clone());
            }
        }
        let names = s.names(&seen).iter().map(|n| clean_name(n)).collect::<Vec<_>>().join(", ");
        s.audit.push(if seen.is_empty() { "cameras.saved view cleared".to_string() } else { format!("cameras.saved view: {names}") });
        if seen.is_empty() {
            s.saved.remove(user);
        } else {
            s.saved.insert(user.into(), seen);
        }
        Ok(())
    }

    fn open(&self, user: &str, app: &str, spec: &ViewSpec) -> Result<ViewInfo, String> {
        check_spec(app, spec)?;
        let mut s = lock(&self.st);
        if s.off.iter().any(|u| u == user) {
            return Err(SWITCHED_OFF.into());
        }
        let live = |v: &&View| v.phase != ViewPhase::Closed && !matches!(v.phase, ViewPhase::Denied { .. });
        if s.views.values().filter(live).filter(|v| v.user == user).count() >= MAX_VIEWS_PER_PERSON {
            return Err(format!("you have {MAX_VIEWS_PER_PERSON} camera views open; close one first"));
        }
        if s.views.values().filter(live).filter(|v| v.user == user && v.app == app).count() >= MAX_VIEWS_PER_APP {
            return Err(format!("this app may have {MAX_VIEWS_PER_APP} camera views open at once; close one first"));
        }
        for id in &spec.cameras {
            if !s.cams.get(id).is_some_and(|c| c.spec.visible_to(user)) {
                return Err(NOT_YOURS.into());
            }
        }
        let cams: Vec<CameraInfo> = spec.cameras.iter().filter_map(|i| s.cams.get(i)).map(info).collect();
        let id = format!("v{}", s.call_id());
        let call = s.call_id();
        let (summary, detail) = view_card(app, &spec.label, &s.names(&spec.cameras));
        // a kept yes of this app that names every camera asked for opens the view at once, with no card (the red sign still follows `phase`)
        let covering = s.held.iter().find(|h| h.user == user && h.app == app && spec.cameras.iter().all(|c| h.cameras.contains(c))).map(|h| h.scope);
        if let Some(scope) = covering {
            let names = s.names(&spec.cameras).iter().map(|n| clean_name(n)).collect::<Vec<_>>().join(", ");
            let how = match scope {
                GrantScope::Session => "remembered yes",
                GrantScope::WhileOpen => "allowed while the app is open",
                GrantScope::Always => "always allowed",
                GrantScope::Once => "allowed once",
            };
            s.audit.push(format!("cameras.open {app}: {names} ({how})"));
            let mut v = View { user: user.into(), app: app.into(), cameras: spec.cameras.clone(), phase: ViewPhase::Open, visible: true, out: VecDeque::new(), pending: BTreeMap::new(), moved: Vec::new() };
            v.out.push_back(CamEvent::Decision { call: String::new(), action: CamAction::View, approved: true, by: "remembered".into() });
            s.views.insert(id.clone(), v);
            return Ok(ViewInfo { id, cameras: cams });
        }
        let mut v = View { user: user.into(), app: app.into(), cameras: spec.cameras.clone(), phase: ViewPhase::AwaitingConsent { call: call.clone() }, visible: true, out: VecDeque::new(), pending: BTreeMap::new(), moved: Vec::new() };
        v.pending.insert(call.clone(), Pending::View);
        v.out.push_back(CamEvent::Approval { call: call.clone(), action: CamAction::View, camera: String::new(), summary, detail, remember: true });
        let names = s.names(&spec.cameras).iter().map(|n| clean_name(n)).collect::<Vec<_>>().join(", ");
        let no_screen = s.no_screen;
        s.views.insert(id.clone(), v);
        s.audit.push(format!("cameras.open {app}: {names}"));
        drop(s);
        if no_screen {
            let _ = self.decide_as(user, &id, &call, false, "system");
        }
        Ok(ViewInfo { id, cameras: cams })
    }

    fn decide(&self, user: &str, view: &str, call: &str, approve: bool) -> Result<(), String> {
        self.decide_as(user, view, call, approve, "user")
    }

    fn decide_remember(&self, user: &str, view: &str, call: &str) -> Result<(), String> {
        self.decide_scope(user, view, call, GrantScope::Session)
    }

    fn decide_scope(&self, user: &str, view: &str, call: &str, scope: GrantScope) -> Result<(), String> {
        let (app, cameras) = {
            let mut s = lock(&self.st);
            let v = mine(&mut s, user, view)?;
            match v.pending.get(call) {
                None => return Err("there is no such card waiting".into()),
                // only the card of a whole view; any other card is left waiting
                Some(p) if !matches!(p, Pending::View) => return Err("only the card of a live view can be kept; answer this card with a plain yes or no".into()),
                Some(_) => {}
            }
            (v.app.clone(), v.cameras.clone())
        };
        self.decide_as(user, view, call, true, "user")?;
        let mut s = lock(&self.st);
        let names = s.names(&cameras).iter().map(|n| clean_name(n)).collect::<Vec<_>>().join(", ");
        if scope == GrantScope::Once {
            // nothing is kept: the view is open this once, the next opening asks again
            s.audit.push(format!("cameras.grant {app} just once: {names}"));
            return Ok(());
        }
        match s.held.iter_mut().find(|h| h.user == user && h.app == app && h.scope == scope) {
            Some(h) => {
                for c in &cameras {
                    if !h.cameras.contains(c) {
                        h.cameras.push(c.clone());
                    }
                }
            }
            None => s.held.push(Held { user: user.into(), app: app.clone(), scope, cameras }),
        }
        match scope {
            GrantScope::Session => s.audit.push(format!("cameras.remember {app} made")),
            _ => s.audit.push(format!("cameras.grant {app} {}: {names}", if scope == GrantScope::Always { "always" } else { "while open" })),
        }
        Ok(())
    }

    fn set_camera_grant(&self, user: &str, app: &str, scope: GrantScope, cameras: &[String]) -> Result<(), String> {
        if scope == GrantScope::Once {
            return Err("just once is answered on the card of a view only; nothing is kept".into());
        }
        let mut s = lock(&self.st);
        let ids: Vec<String> = if cameras.is_empty() { s.cams.iter().filter(|(_, c)| c.spec.visible_to(user)).map(|(i, _)| i.clone()).collect() } else { cameras.to_vec() };
        if ids.is_empty() || ids.iter().any(|i| !s.cams.get(i).is_some_and(|c| c.spec.visible_to(user))) {
            return Err(NOT_YOURS.into());
        }
        let names = s.names(&ids).iter().map(|n| clean_name(n)).collect::<Vec<_>>().join(", ");
        match s.held.iter_mut().find(|h| h.user == user && h.app == app && h.scope == scope) {
            Some(h) => {
                for c in &ids {
                    if !h.cameras.contains(c) {
                        h.cameras.push(c.clone());
                    }
                }
            }
            None => s.held.push(Held { user: user.into(), app: app.into(), scope, cameras: ids }),
        }
        s.audit.push(format!("cameras.grant {app} {}: {names}", scope.word()));
        Ok(())
    }

    fn offers_choices(&self) -> bool {
        true
    }

    fn camera_grants(&self, user: &str) -> Vec<CameraGrant> {
        let s = lock(&self.st);
        s.held.iter().filter(|h| h.user == user).map(|h| CameraGrant { app: h.app.clone(), scope: h.scope, cameras: h.cameras.clone(), names: s.names(&h.cameras).iter().map(|n| clean_name(n)).collect() }).collect()
    }

    fn remove_camera_grant(&self, user: &str, app: &str) -> Result<(), String> {
        let mut s = lock(&self.st);
        let before = s.held.len();
        s.held.retain(|h| !(h.user == user && h.app == app));
        if s.held.len() == before {
            return Err(format!("{app} holds no kept yes for cameras"));
        }
        s.audit.push(format!("cameras.grant {app} removed"));
        Ok(())
    }

    fn app_closed(&self, user: &str, app: &str) {
        let mut s = lock(&self.st);
        let before = s.held.len();
        s.held.retain(|h| !(h.user == user && h.app == app && h.scope == GrantScope::WhileOpen));
        if s.held.len() != before {
            s.audit.push(format!("cameras.grant {app} while open ended (app closed)"));
        }
    }

    fn state(&self, user: &str, view: &str) -> Result<ViewState, String> {
        let mut s = lock(&self.st);
        let (cams, phase, visible) = {
            let v = mine(&mut s, user, view)?;
            (v.cameras.clone(), v.phase.clone(), v.visible)
        };
        let cameras = cams.iter().filter_map(|i| s.cams.get(i)).map(info).collect();
        Ok(ViewState { indicator: phase == ViewPhase::Open && visible, phase, visible, cameras })
    }

    fn set_visible(&self, user: &str, view: &str, visible: bool) -> Result<(), String> {
        let mut s = lock(&self.st);
        mine(&mut s, user, view)?.visible = visible;
        Ok(())
    }

    fn frame(&self, user: &str, view: &str, camera: &str, after: u64, format: FrameFormat) -> Result<Option<CamFrame>, String> {
        let mut s = lock(&self.st);
        let v = mine(&mut s, user, view)?;
        if !v.cameras.iter().any(|c| c == camera) {
            return Err(NOT_YOURS.into());
        }
        if v.phase != ViewPhase::Open || !v.visible {
            return Ok(None);
        }
        let Some(p) = s.cams.get(camera).and_then(|c| c.pic.as_ref()).filter(|p| p.seq > after) else { return Ok(None) };
        let f = CamFrame { seq: p.seq, width: p.w, height: p.h, format, data: if format == FrameFormat::Rgba { p.rgba.clone() } else { p.jpeg.clone() } };
        *s.pulled.entry(camera.into()).or_default() += 1;
        Ok(Some(f))
    }

    fn listen(&self, user: &str, view: &str, camera: &str) -> Result<Option<iyakki_core_api::cameras::CamSound>, String> {
        let mut s = lock(&self.st);
        let v = mine(&mut s, user, view)?;
        if !v.cameras.iter().any(|c| c == camera) {
            return Err(NOT_YOURS.into());
        }
        Err(iyakki_core_api::cameras::NO_VIEW_SOUND.into())
    }

    fn overlay(&self, user: &str, view: &str, camera: &str) -> Result<Overlay, String> {
        let mut s = lock(&self.st);
        let v = mine(&mut s, user, view)?;
        if !v.cameras.iter().any(|c| c == camera) {
            return Err(NOT_YOURS.into());
        }
        let open = v.phase == ViewPhase::Open;
        let Some(c) = s.cams.get(camera) else { return Err(NOT_YOURS.into()) };
        if !open || c.spec.owner != user {
            return Ok(Overlay::default());
        }
        Ok(Overlay { zones: c.zones.iter().take(MAX_SHAPES).cloned().collect(), marks: c.marks.iter().rev().take(MAX_MARKS).rev().cloned().collect() })
    }

    fn snapshot(&self, user: &str, view: &str, camera: &str) -> Result<String, String> {
        let mut s = lock(&self.st);
        let v = mine(&mut s, user, view)?;
        if v.phase != ViewPhase::Open {
            return Err("the view is not open: the person has not allowed it".into());
        }
        if !v.cameras.iter().any(|c| c == camera) {
            return Err(NOT_YOURS.into());
        }
        let call = s.call_id();
        let name = s.cams.get(camera).map(|c| clean_name(&c.spec.name)).unwrap_or_default();
        let v = s.views.get_mut(view).expect("view");
        v.pending.insert(call.clone(), Pending::Snapshot(camera.into()));
        v.out.push_back(CamEvent::Approval { call: call.clone(), action: CamAction::Snapshot, camera: camera.into(), summary: format!("Save one picture of {name} in your Pictures folder"), detail: "One JPEG file. The view saves nothing else.".into(), remember: false });
        let no_screen = s.no_screen;
        drop(s);
        if no_screen {
            let _ = self.decide_as(user, view, &call, false, "system");
        }
        Ok(call)
    }

    fn ptz(&self, user: &str, view: &str, camera: &str, cmd: PtzCommand) -> Result<Option<String>, String> {
        let cmd = cmd.checked()?;
        let mut s = lock(&self.st);
        let v = mine(&mut s, user, view)?;
        if v.phase != ViewPhase::Open {
            return Err("the view is not open: the person has not allowed it".into());
        }
        if !v.cameras.iter().any(|c| c == camera) {
            return Err(NOT_YOURS.into());
        }
        let moved = v.moved.iter().any(|c| c == camera);
        let Some(c) = s.cams.get_mut(camera) else { return Err(NOT_YOURS.into()) };
        if !c.spec.ptz {
            return Err("this camera has no pan, tilt or zoom control".into());
        }
        if moved {
            c.ptz_log.push(cmd);
            return Ok(None);
        }
        let name = clean_name(&c.spec.name);
        let call = s.call_id();
        let v = s.views.get_mut(view).expect("view");
        v.pending.insert(call.clone(), Pending::Ptz(camera.into(), cmd));
        v.out.push_back(CamEvent::Approval { call: call.clone(), action: CamAction::Ptz, camera: camera.into(), summary: format!("Let this view move the camera {name}"), detail: "Pan, tilt and zoom for as long as this view is open. Nothing is recorded.".into(), remember: false });
        let no_screen = s.no_screen;
        drop(s);
        if no_screen {
            let _ = self.decide_as(user, view, &call, false, "system");
        }
        Ok(Some(call))
    }

    fn events(&self, user: &str, view: &str) -> Vec<CamEvent> {
        let mut s = lock(&self.st);
        match s.views.get_mut(view) {
            Some(v) if v.user == user => v.out.drain(..).collect(),
            _ => Vec::new(),
        }
    }

    fn enabled(&self, user: &str) -> bool {
        !lock(&self.st).off.iter().any(|u| u == user)
    }

    fn set_enabled(&self, user: &str, on: bool) -> Result<(), String> {
        let ids: Vec<String> = {
            let mut s = lock(&self.st);
            s.off.retain(|u| u != user);
            if on {
                s.audit.push(format!("cameras.switch {user} on"));
                return Ok(());
            }
            s.off.push(user.to_string());
            s.audit.push(format!("cameras.switch {user} off"));
            s.views.iter().filter(|(_, v)| v.user == user).map(|(k, _)| k.clone()).collect()
        };
        for id in ids {
            self.close(user, &id);
        }
        Ok(())
    }

    fn indicator_names(&self) -> Vec<String> {
        FakeCameras::indicator_names(self)
    }

    fn open_views(&self, user: &str) -> usize {
        lock(&self.st).views.values().filter(|v| v.user == user && !matches!(v.phase, ViewPhase::Closed | ViewPhase::Denied { .. })).count()
    }

    fn close(&self, user: &str, view: &str) {
        let mut s = lock(&self.st);
        let Some(v) = s.views.get_mut(view).filter(|v| v.user == user && v.phase != ViewPhase::Closed) else { return };
        let app = v.app.clone();
        v.pending.clear();
        v.phase = ViewPhase::Closed;
        v.out.clear();
        s.audit.push(format!("cameras.close {app}"));
    }
}

impl FakeCameras {
    fn decide_as(&self, user: &str, view: &str, call: &str, approve: bool, by: &str) -> Result<(), String> {
        let mut s = lock(&self.st);
        let v = mine(&mut s, user, view)?;
        let Some(p) = v.pending.remove(call) else { return Err("there is no such card waiting".into()) };
        let app = v.app.clone();
        let (action, camera) = match &p {
            Pending::View => (CamAction::View, String::new()),
            Pending::Snapshot(c) => (CamAction::Snapshot, c.clone()),
            Pending::Ptz(c, _) => (CamAction::Ptz, c.clone()),
        };
        v.out.push_back(CamEvent::Decision { call: call.into(), action, approved: approve, by: by.into() });
        let cname = s.cams.get(&camera).map(|c| clean_name(&c.spec.name)).unwrap_or_default();
        let fail = s.snapshot_fails.clone();
        match p {
            Pending::View => {
                s.audit.push(format!("cameras.consent {app} {}", if approve { "allowed" } else { "denied" }));
                let v = s.views.get_mut(view).expect("view");
                v.phase = if approve { ViewPhase::Open } else { ViewPhase::Denied { reason: if by == "system" { "there is no screen to ask on".into() } else { "you said no".into() } } };
            }
            Pending::Snapshot(c) => {
                if approve {
                    match fail {
                        Some(e) => s.views.get_mut(view).expect("view").out.push_back(CamEvent::Failed { camera: c, action: CamAction::Snapshot, error: e }),
                        None => {
                            s.snapshots.push((user.into(), c.clone()));
                            s.audit.push(format!("cameras.snapshot {app}: {cname}"));
                            s.views.get_mut(view).expect("view").out.push_back(CamEvent::Snapshot { camera: c, file: "camera-snapshot.jpg".into(), folder: "Pictures".into() });
                        }
                    }
                }
            }
            Pending::Ptz(c, cmd) => {
                if approve {
                    s.audit.push(format!("cameras.ptz {app}: {cname}"));
                    let v = s.views.get_mut(view).expect("view");
                    v.moved.push(c.clone());
                    if let Some(cam) = s.cams.get_mut(&c) {
                        cam.ptz_log.push(cmd);
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(cams: &[&str]) -> ViewSpec {
        ViewSpec { cameras: cams.iter().map(|s| s.to_string()).collect(), ..ViewSpec::default() }
    }

    fn rig() -> FakeCameras {
        let f = FakeCameras::new();
        f.add(FakeCam::new("front", "Front door", "amy").allowing(&["bob"]).with_ptz());
        f.add(FakeCam::new("yard", "Yard", "amy"));
        f.push_solid("front", 4, 2, [10, 20, 30]);
        f
    }

    #[test]
    fn a_person_sees_only_the_cameras_they_own_or_are_listed_on_and_cannot_open_the_others() {
        let f = rig();
        assert_eq!(f.list("amy", "app").len(), 2);
        assert_eq!(f.list("bob", "app").iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), vec!["front"]);
        assert!(f.list("eve", "app").is_empty());
        assert_eq!(f.open("bob", "app", &spec(&["yard"])).unwrap_err(), NOT_YOURS);
        assert_eq!(f.open("bob", "app", &spec(&["nothing"])).unwrap_err(), NOT_YOURS, "the same words for a camera that is not there");
    }

    #[test]
    fn an_embedded_view_carries_no_sound_and_another_persons_view_or_camera_is_refused_like_an_unknown_one() {
        let f = rig();
        let v = f.open("amy", "app", &spec(&["front"])).unwrap();
        assert_eq!(f.listen("amy", &v.id, "front").unwrap_err(), iyakki_core_api::cameras::NO_VIEW_SOUND);
        assert_eq!(f.listen("amy", &v.id, "yard").unwrap_err(), NOT_YOURS);
        assert!(f.listen("bob", &v.id, "front").is_err());
        let mut s = spec(&["front"]);
        s.audio = true;
        assert_eq!(f.open("amy", "app", &s).unwrap_err(), iyakki_core_api::cameras::NO_VIEW_SOUND);
    }

    #[test]
    fn nothing_is_pulled_until_the_card_is_allowed_and_a_denied_card_shows_nothing() {
        let f = rig();
        let v = f.open("amy", "app", &spec(&["front"])).unwrap();
        assert!(matches!(f.state("amy", &v.id).unwrap().phase, ViewPhase::AwaitingConsent { .. }));
        assert!(f.frame("amy", &v.id, "front", 0, FrameFormat::Rgba).unwrap().is_none());
        let ev = f.events("amy", &v.id);
        let CamEvent::Approval { call, action, summary, .. } = &ev[0] else { panic!("{ev:?}") };
        assert_eq!(*action, CamAction::View);
        assert!(summary.contains("Front door"));
        f.decide("amy", &v.id, call, false).unwrap();
        assert!(matches!(f.state("amy", &v.id).unwrap().phase, ViewPhase::Denied { .. }));
        assert!(!f.state("amy", &v.id).unwrap().indicator);
        assert!(f.frame("amy", &v.id, "front", 0, FrameFormat::Rgba).unwrap().is_none());
        assert_eq!(f.pulled("front"), 0);
        assert!(f.audit().contains(&"cameras.consent app denied".to_string()));
    }

    #[test]
    fn an_allowed_view_hands_out_the_newest_picture_only_and_hidden_views_pull_nothing() {
        let f = rig();
        let v = f.open("amy", "app", &spec(&["front"])).unwrap();
        let CamEvent::Approval { call, .. } = f.events("amy", &v.id).remove(0) else { panic!() };
        f.decide("amy", &v.id, &call, true).unwrap();
        assert!(f.state("amy", &v.id).unwrap().indicator, "the sign is on while the view is open and visible");
        let a = f.frame("amy", &v.id, "front", 0, FrameFormat::Rgba).unwrap().unwrap();
        assert_eq!((a.width, a.height, a.data.len()), (4, 2, 32));
        assert!(f.frame("amy", &v.id, "front", a.seq, FrameFormat::Rgba).unwrap().is_none(), "nothing new");
        f.push_solid("front", 4, 2, [1, 2, 3]);
        f.push_solid("front", 4, 2, [4, 5, 6]);
        let b = f.frame("amy", &v.id, "front", a.seq, FrameFormat::Jpeg).unwrap().unwrap();
        assert!(b.seq > a.seq && b.data.starts_with(&[0xFF, 0xD8]), "the newest picture, as a JPEG");
        f.set_visible("amy", &v.id, false).unwrap();
        assert!(!f.state("amy", &v.id).unwrap().indicator);
        f.push_solid("front", 4, 2, [7, 8, 9]);
        let pulled = f.pulled("front");
        assert!(f.frame("amy", &v.id, "front", 0, FrameFormat::Rgba).unwrap().is_none());
        assert_eq!(f.pulled("front"), pulled, "hidden: nothing pulled");
        f.close("amy", &v.id);
        assert!(f.state("amy", &v.id).is_err() && f.frame("amy", &v.id, "front", 0, FrameFormat::Rgba).is_err());
    }

    #[test]
    fn limits_per_person_and_app_are_sentences_and_another_persons_view_is_unknown() {
        let f = rig();
        f.add(FakeCam::new("c3", "Three", "amy"));
        f.open("amy", "app", &spec(&["front"])).unwrap();
        f.open("amy", "app", &spec(&["yard"])).unwrap();
        assert!(f.open("amy", "app", &spec(&["c3"])).unwrap_err().contains("this app may have 2"));
        f.open("amy", "other", &spec(&["c3"])).unwrap();
        f.open("amy", "third", &spec(&["c3"])).unwrap();
        assert!(f.open("amy", "fourth", &spec(&["c3"])).unwrap_err().contains("4 camera views"));
        let v = f.open("bob", "app", &spec(&["front"])).unwrap();
        assert!(f.state("amy", &v.id).is_err(), "bob's view is unknown to amy");
        assert!(f.events("amy", &v.id).is_empty());
    }

    #[test]
    fn a_snapshot_asks_every_time_and_a_move_asks_once_per_view_and_camera() {
        let f = rig();
        let v = f.open("amy", "app", &spec(&["front", "yard"])).unwrap();
        let CamEvent::Approval { call, .. } = f.events("amy", &v.id).remove(0) else { panic!() };
        f.decide("amy", &v.id, &call, true).unwrap();
        f.events("amy", &v.id);
        let s1 = f.snapshot("amy", &v.id, "front").unwrap();
        assert!(f.snapshots().is_empty(), "nothing before the card is allowed");
        f.decide("amy", &v.id, &s1, true).unwrap();
        let s2 = f.snapshot("amy", &v.id, "front").unwrap();
        assert_ne!(s1, s2);
        f.decide("amy", &v.id, &s2, false).unwrap();
        assert_eq!(f.snapshots().len(), 1, "one saved, one denied");
        let ev = f.events("amy", &v.id);
        assert!(ev.iter().any(|e| matches!(e, CamEvent::Snapshot { folder, .. } if folder == "Pictures")));
        assert!(f.ptz("amy", &v.id, "yard", PtzCommand::Stop).unwrap_err().contains("no pan, tilt or zoom"));
        let call = f.ptz("amy", &v.id, "front", PtzCommand::Move { pan: 0.5, tilt: 0.0, zoom: 0.0 }).unwrap().expect("the first move asks");
        assert!(f.ptz_log("front").is_empty(), "the camera has not moved yet");
        f.decide("amy", &v.id, &call, true).unwrap();
        assert_eq!(f.ptz_log("front").len(), 1);
        assert_eq!(f.ptz("amy", &v.id, "front", PtzCommand::Stop).unwrap(), None, "the next move runs at once");
        assert_eq!(f.ptz_log("front").len(), 2);
        assert!(f.audit().iter().all(|l| !l.contains("rtsp") && !l.contains("http")), "{:?}", f.audit());
    }

    #[test]
    fn switching_camera_views_off_closes_the_persons_views_and_refuses_new_ones_in_words() {
        let f = rig();
        assert!(f.enabled("amy") && f.open_views("amy") == 0);
        let v = f.open("amy", "app", &spec(&["front"])).unwrap();
        f.open("bob", "app", &spec(&["front"])).unwrap();
        assert_eq!((f.open_views("amy"), f.open_views("bob")), (1, 1));
        f.set_enabled("amy", false).unwrap();
        assert!(!f.enabled("amy") && f.enabled("bob"), "the switch is the person's");
        assert_eq!((f.open_views("amy"), f.open_views("bob")), (0, 1));
        assert!(f.state("amy", &v.id).is_err());
        assert_eq!(f.open("amy", "app", &spec(&["front"])).unwrap_err(), iyakki_core_api::cameras::SWITCHED_OFF);
        f.set_enabled("amy", true).unwrap();
        assert!(f.open("amy", "app", &spec(&["front"])).is_ok());
    }

    #[test]
    fn no_screen_means_the_system_says_no_and_motion_marks_reach_the_owner_only() {
        let f = rig();
        f.no_screen(true);
        let v = f.open("amy", "app", &spec(&["front"])).unwrap();
        assert!(matches!(f.state("amy", &v.id).unwrap().phase, ViewPhase::Denied { .. }));
        assert!(f.events("amy", &v.id).iter().any(|e| matches!(e, CamEvent::Decision { by, approved: false, .. } if by == "system")));
        f.no_screen(false);
        let a = f.open("amy", "app", &spec(&["front"])).unwrap();
        let b = f.open("bob", "app", &spec(&["front"])).unwrap();
        for (u, v) in [("amy", &a.id), ("bob", &b.id)] {
            let CamEvent::Approval { call, .. } = f.events(u, v).remove(0) else { panic!() };
            f.decide(u, v, &call, true).unwrap();
        }
        f.set_zones("front", vec![OverlayShape { name: "door".into(), include: true, mask: false, points: vec![(0.1, 0.1), (0.9, 0.1), (0.5, 0.9)] }]);
        f.push_motion("front", MotionMark { id: 1, at_ms: 5, zone: "door".into(), score: 40, bbox: [0.1, 0.1, 0.5, 0.5], active: true });
        assert!(f.events("amy", &a.id).iter().any(|e| matches!(e, CamEvent::Motion { .. })));
        assert!(!f.events("bob", &b.id).iter().any(|e| matches!(e, CamEvent::Motion { .. })), "the owner's detector is the owner's");
        assert_eq!(f.overlay("amy", &a.id, "front").unwrap().zones.len(), 1);
        assert_eq!(f.overlay("bob", &b.id, "front").unwrap(), Overlay::default());
        assert_eq!(f.indicator_names(), vec!["Front door".to_string()]);
    }

    // owner 2026-12-04 (Lenovo): "It has to save the config."
    #[test]
    fn a_saved_view_is_kept_per_person_dropped_when_the_camera_is_no_longer_theirs_and_cleared_by_an_empty_list() {
        let f = rig();
        assert!(f.saved_view("amy").is_empty(), "nothing saved yet");
        f.save_view("amy", &["yard".into(), "front".into()]).unwrap();
        assert_eq!(f.saved_view("amy"), vec!["yard", "front"], "the order saved");
        assert!(f.saved_view("bob").is_empty(), "another person has their own (empty) choice");
        // bob may watch only "front": he cannot save the yard, and his own choice never carries amy's camera
        assert_eq!(f.save_view("bob", &["yard".into()]).unwrap_err(), NOT_YOURS);
        f.save_view("bob", &["front".into()]).unwrap();
        assert_eq!(f.saved_view("bob"), vec!["front"]);
        // amy stops sharing the front door with nobody: a camera that is gone is dropped when used
        f.add(FakeCam::new("front", "Front door", "amy"));
        f.save_view("bob", &["front".into()]).unwrap_err();
        assert!(f.saved_view("bob").is_empty(), "no longer visible: dropped");
        assert_eq!(f.saved_view("amy"), vec!["yard", "front"]);
        // more than a view holds, an unknown id: refused, the old choice stays
        f.add(FakeCam::new("c3", "Three", "amy"));
        f.add(FakeCam::new("c4", "Four", "amy"));
        f.add(FakeCam::new("c5", "Five", "amy"));
        let five: Vec<String> = ["yard", "front", "c3", "c4", "c5"].iter().map(|s| s.to_string()).collect();
        assert!(f.save_view("amy", &five).is_err());
        assert!(f.save_view("amy", &["nothing".into()]).is_err());
        assert_eq!(f.saved_view("amy"), vec!["yard", "front"]);
        // an empty list clears it; the audit names cameras and never an address
        f.save_view("amy", &[]).unwrap();
        assert!(f.saved_view("amy").is_empty());
        let a = f.audit();
        assert!(a.contains(&"cameras.saved view: Yard, Front door".to_string()) && a.contains(&"cameras.saved view cleared".to_string()), "{a:?}");
    }

    // ---- D-CAM-CONSENT-CHOICES-1211 (written first): three yes answers on the card of a whole view, for every app ----------------------------

    fn card(f: &FakeCameras, user: &str, app: &str, cams: &[&str]) -> (ViewInfo, Option<String>, bool) {
        let v = f.open(user, app, &spec(cams)).unwrap();
        let ev = f.events(user, &v.id);
        match ev.first() {
            Some(CamEvent::Approval { call, remember, .. }) => (v, Some(call.clone()), *remember),
            _ => (v, None, false),
        }
    }

    #[test]
    fn the_view_card_of_every_app_offers_the_choices_and_the_other_cards_do_not() {
        let f = rig();
        let (v, call, offers) = card(&f, "amy", "stereo", &["front"]);
        assert!(offers && call.is_some(), "any app's view card offers the three yes answers");
        f.decide("amy", &v.id, &call.unwrap(), true).unwrap();
        f.snapshot("amy", &v.id, "front").unwrap();
        let ev = f.events("amy", &v.id);
        assert!(ev.iter().any(|e| matches!(e, CamEvent::Approval { action: CamAction::Snapshot, remember: false, .. })), "a saving card never offers it: {ev:?}");
    }

    #[test]
    fn while_open_covers_the_next_view_of_the_same_app_until_the_app_closes() {
        let f = rig();
        let (v, call, _) = card(&f, "amy", "stereo", &["front"]);
        f.decide_scope("amy", &v.id, &call.unwrap(), GrantScope::WhileOpen).unwrap();
        f.close("amy", &v.id);
        let again = f.open("amy", "stereo", &spec(&["front"])).unwrap();
        assert_eq!(f.state("amy", &again.id).unwrap().phase, ViewPhase::Open, "no card: the app is still open");
        assert!(f.events("amy", &again.id).iter().all(|e| !matches!(e, CamEvent::Approval { .. })));
        let other = f.open("amy", "panel", &spec(&["front"])).unwrap();
        assert!(matches!(f.state("amy", &other.id).unwrap().phase, ViewPhase::AwaitingConsent { .. }), "another app still asks");
        f.app_closed("amy", "stereo");
        let third = f.open("amy", "stereo", &spec(&["front"])).unwrap();
        assert!(matches!(f.state("amy", &third.id).unwrap().phase, ViewPhase::AwaitingConsent { .. }), "the app closed: asks again");
    }

    #[test]
    fn a_session_yes_ends_at_sign_out_and_an_always_yes_survives_it_and_is_listed_then_removed_and_audited() {
        let f = rig();
        let (v, call, _) = card(&f, "amy", "stereo", &["front"]);
        f.decide_scope("amy", &v.id, &call.unwrap(), GrantScope::Session).unwrap();
        f.close("amy", &v.id);
        let o = f.open("amy", "stereo", &spec(&["front"])).unwrap();
        assert_eq!(f.state("amy", &o.id).unwrap().phase, ViewPhase::Open);
        f.close("amy", &o.id);
        f.sign_out("amy");
        let (v2, call2, _) = card(&f, "amy", "stereo", &["front"]);
        assert!(call2.is_some(), "sign-out ended the session yes");
        f.decide_scope("amy", &v2.id, &call2.unwrap(), GrantScope::Always).unwrap();
        f.close("amy", &v2.id);
        f.sign_out("amy");
        f.app_closed("amy", "stereo");
        let o2 = f.open("amy", "stereo", &spec(&["front"])).unwrap();
        assert_eq!(f.state("amy", &o2.id).unwrap().phase, ViewPhase::Open, "kept on the device");
        f.close("amy", &o2.id);
        let g = f.camera_grants("amy");
        assert_eq!(g, vec![CameraGrant { app: "stereo".into(), scope: GrantScope::Always, cameras: vec!["front".into()], names: vec!["Front door".into()] }]);
        assert!(f.camera_grants("bob").is_empty(), "another person's list is not shown");
        f.remove_camera_grant("amy", "stereo").unwrap();
        assert!(f.camera_grants("amy").is_empty());
        assert!(f.remove_camera_grant("amy", "stereo").is_err(), "nothing left to remove");
        let (_, call3, _) = card(&f, "amy", "stereo", &["front"]);
        assert!(call3.is_some(), "asks again after the removal");
        let a = f.audit();
        assert!(a.contains(&"cameras.grant stereo always: Front door".to_string()), "{a:?}");
        assert!(a.contains(&"cameras.grant stereo removed".to_string()), "{a:?}");
        assert!(a.contains(&"cameras.open stereo: Front door (always allowed)".to_string()), "{a:?}");
    }

    #[test]
    fn a_new_camera_or_more_cameras_than_the_grant_names_ask_again_and_a_snapshot_still_asks() {
        let f = rig();
        let (v, call, _) = card(&f, "amy", "stereo", &["front"]);
        f.decide_scope("amy", &v.id, &call.unwrap(), GrantScope::Always).unwrap();
        f.close("amy", &v.id);
        let (v2, c, _) = card(&f, "amy", "stereo", &["front", "yard"]);
        assert!(c.is_some(), "more cameras than the grant names: asks");
        f.close("amy", &v2.id);
        let (v3, c, _) = card(&f, "amy", "stereo", &["yard"]);
        assert!(c.is_some(), "a camera the grant does not name: asks");
        f.close("amy", &v3.id);
        let ok = f.open("amy", "stereo", &spec(&["front"])).unwrap();
        f.snapshot("amy", &ok.id, "front").unwrap();
        assert!(f.events("amy", &ok.id).iter().any(|e| matches!(e, CamEvent::Approval { action: CamAction::Snapshot, .. })), "a saving card asks every time");
    }

    #[test]
    fn only_a_whole_view_card_can_be_kept_and_a_stray_call_is_left_waiting() {
        let f = rig();
        let (v, call, _) = card(&f, "amy", "stereo", &["front"]);
        f.decide("amy", &v.id, &call.unwrap(), true).unwrap();
        f.snapshot("amy", &v.id, "front").unwrap();
        let CamEvent::Approval { call: snap, .. } = f.events("amy", &v.id).into_iter().find(|e| matches!(e, CamEvent::Approval { .. })).unwrap() else { panic!() };
        assert!(f.decide_scope("amy", &v.id, &snap, GrantScope::Always).is_err());
        assert!(f.decide_scope("bob", &v.id, &snap, GrantScope::Always).is_err(), "another person's view");
        assert!(f.camera_grants("amy").is_empty());
    }
    // D-CAM-WEBRTC-1216 (written first): the fake keeps the same WebRTC choices by the same rules as the real core (one shared rule module).
    #[test]
    fn the_webrtc_choices_follow_the_shared_rules_per_person() {
        use iyakki_core_api::cameras::WebrtcSetting as S;
        let f = rig();
        assert!(f.webrtc_status("amy").rows.iter().all(|r| r.state == "Off"), "off by default");
        assert!(f.webrtc_status("amy").engine_note.is_some() && f.webrtc_status("amy").sender_note.is_some());
        assert!(f.webrtc_set("amy", "front", S::BrowserCalls).unwrap().contains("Engine not built here"));
        assert_eq!(f.webrtc_browser_camera("amy").as_deref(), Some("front"));
        assert_eq!(f.webrtc_browser_camera("bob"), None, "per person");
        f.webrtc_set("amy", "front", S::ShareOn).unwrap();
        assert!(f.webrtc_status("amy").rows.iter().any(|r| r.id == "front" && r.share));
        assert!(f.webrtc_set("bob", "yard", S::BrowserCalls).is_err(), "not on bob's list");
        assert!(f.webrtc_set("bob", "front", S::ShareOn).is_err(), "bob only watches amy's camera");
        assert!(f.audit().iter().any(|l| l.contains("cameras.webrtc") && l.contains("share_on") && l.contains("Front door")), "{:?}", f.audit());
        f.webrtc_set("amy", "", S::BrowserNone).unwrap();
        f.webrtc_set("amy", "front", S::ShareOff).unwrap();
        assert!(f.webrtc_browser_camera("amy").is_none() && f.webrtc_status("amy").rows.iter().all(|r| !r.share));
    }

    fn usb_modes() -> Vec<ModeInfo> {
        vec![ModeInfo { width: 1920, height: 1080, format: "MJPEG".into(), fps: vec![60.0, 30.0] }, ModeInfo { width: 1920, height: 1080, format: "YUYV".into(), fps: vec![5.0] }, ModeInfo { width: 3840, height: 1080, format: "MJPEG".into(), fps: vec![60.0] }]
    }

    fn stereo_fake() -> FakeCameras {
        let f = FakeCameras::new();
        f.add(FakeCam::new("usb:video0", "Stereo Camera (Left)", "ann").with_modes(usb_modes()));
        f.add(FakeCam::new("usb:video2", "Stereo Camera (Right)", "ann").with_modes(usb_modes()));
        f.add(FakeCam::new("front", "Front door", "ann"));
        f.add_pair(StereoInfo { id: "stereo:video0+video2".into(), name: "Stereo Camera".into(), kind: "two_devices".into(), left: "usb:video0".into(), right: "usb:video2".into(), basis: "the names say left and right".into(), modes: usb_modes() });
        f
    }

    #[test]
    fn modes_and_pairs_are_listed_to_the_people_who_may_watch_and_only_usb_cameras_that_can_say() {
        let f = stereo_fake();
        let m = f.modes("ann", "chat");
        assert_eq!(m.iter().map(|c| c.camera.as_str()).collect::<Vec<_>>(), ["usb:video0", "usb:video2"], "the network camera has no modes");
        assert_eq!(f.stereo_pairs("ann", "chat").len(), 1);
        assert!(f.modes("bob", "chat").is_empty() && f.stereo_pairs("bob", "chat").is_empty(), "somebody else sees nothing");
    }

    #[test]
    fn switching_a_mode_follows_the_device_rules_and_audits_names_only() {
        let f = stereo_fake();
        let c = ModeChoice { width: 1920, height: 1080, format: String::new(), rate: RateAsk::Highest };
        let r = f.set_mode("ann", "usb:video0", &c, true).unwrap();
        assert_eq!((r.format.as_str(), r.asked_fps, r.granted_fps, r.measured_fps), ("MJPEG", Some(60.0), Some(60.0), None));
        f.set_measured("usb:video0", 58.9);
        assert_eq!(f.set_mode("ann", "usb:video0", &c, true).unwrap().measured_fps, Some(58.9));
        assert!(f.modes("ann", "chat")[0].chosen.is_some());
        // a rate the camera lacks, a size it lacks, somebody else's camera, a camera with no modes
        assert!(f.set_mode("ann", "usb:video0", &ModeChoice { rate: RateAsk::Fps(120.0), ..c.clone() }, false).unwrap_err().contains("1920x1080"));
        assert!(f.set_mode("ann", "usb:video0", &ModeChoice { width: 800, height: 600, ..c.clone() }, false).unwrap_err().contains("800x600"));
        assert_eq!(f.set_mode("bob", "usb:video0", &c, false).unwrap_err(), NOT_YOURS);
        assert_eq!(f.set_mode("ann", "front", &c, false).unwrap_err(), NOT_YOURS);
        assert!(f.set_mode("ann", "usb:video0", &ModeChoice { width: 0, ..c }, false).is_err());
        assert!(f.audit().iter().any(|l| l == "cameras.mode usb:video0: 1920x1080 MJPEG (measured)"), "{:?}", f.audit());
        assert!(f.audit().iter().all(|l| !l.contains("http")));
    }

    #[test]
    fn switching_a_pair_sets_both_eyes_and_needs_both_eyes_to_be_the_persons() {
        let f = stereo_fake();
        let c = ModeChoice { width: 3840, height: 1080, format: "mjpeg".into(), rate: RateAsk::Fps(60.0) };
        let r = f.set_mode("ann", "stereo:video0+video2", &c, false).unwrap();
        assert_eq!((r.width, r.asked_fps, r.granted_fps), (3840, Some(60.0), None));
        let m = f.modes("ann", "chat");
        assert!(m[0].chosen.is_some() && m[1].chosen.is_some());
        assert_eq!(f.set_mode("bob", "stereo:video0+video2", &c, false).unwrap_err(), NOT_YOURS);
    }
}
