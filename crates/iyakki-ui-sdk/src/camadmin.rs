//! The CAMERAS management port (F-SDK-945): what the Cameras app may ask of the core beyond watching (see [`crate::cameras::CameraPort`]): the saved cameras with their
//! owners and access lists, adding, changing and removing a network camera (its password goes to the owner's vault and is never given back), who may watch, the
//! certificate an encrypted camera showed and that waits for the person's yes, listening to a camera's sound, the recordings (mode, windows, limits, days, playback,
//! export, the log of who looked) and the motion watcher (mode, sensitivity, alerts, zones, masks, events). The plain data is the cameras facade's (`iyakki-tile-api`),
//! shared with the older tile, so one model serves both.
//!
//! The app never opens a stream, a device or the vault: the port knows the signed-in person (the app never names them), says what that person may do (`manage`,
//! `owner`, `can_change`), refuses in a sentence, and writes the audit lines itself. A call that costs the person something private (an export of recorded pictures,
//! trusting a certificate) takes an explicit yes the app only sends after its own Material question. [`MemCamAdmin`] is the in-memory port for tests and the preview:
//! clones share one state, a record of every call lets a test see what was asked and in which order, and no call ever returns a password.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

pub use iyakki_tile_api::cameras::{AuditRow, CamInfo, Kind, Listen, MotionChange, MotionInfo, MotionMode, MotionRow, NewCam, PlayFrame, RecChange, RecDay, RecInfo, RecLimits, RecMode, RecSeek, ShapeInfo, Status};

/// The sentence for a host that has no camera management.
pub const UNAVAILABLE: &str = "Managing cameras is not available here.";

pub trait CamerasAdminPort {
    /// The cameras this person may watch (USB cameras of this computer first), with who owns them and who else may watch.
    fn cameras(&mut self) -> Vec<CamInfo> {
        Vec::new()
    }
    /// People who can be given access (everybody with an account except the person).
    fn people(&mut self) -> Vec<String> {
        Vec::new()
    }
    /// Save a network camera. `password`: `None` keeps the stored one, `Some("")` removes it, `Some(text)` stores it in the owner's vault. The words for the person on success.
    fn save(&mut self, _replacing: Option<&str>, _cam: &NewCam, _password: Option<&str>) -> Result<String, String> {
        Err(UNAVAILABLE.into())
    }
    fn remove(&mut self, _id: &str) -> Result<(), String> {
        Err(UNAVAILABLE.into())
    }
    /// The fingerprint of the certificate an encrypted camera showed and that waits for the person's answer.
    fn trust_waiting(&mut self, _id: &str) -> Option<String> {
        None
    }
    /// The person said yes to the waiting certificate whose fingerprint was shown; refused when what waits is not what was shown.
    fn trust_approve(&mut self, _id: &str, _shown: &str) -> Result<String, String> {
        Err(UNAVAILABLE.into())
    }
    /// Listen to the camera (`on`) or stop; asked about again on every beat while the person listens.
    fn listen(&mut self, _id: &str, _on: bool) -> Listen {
        Listen::Unavailable("This computer cannot play camera sound.".into())
    }

    // ---- recording
    fn rec_info(&mut self, _id: &str) -> Option<RecInfo> {
        None
    }
    fn rec_set(&mut self, _id: &str, _change: &RecChange) -> Result<(), String> {
        Err("Recording is not available here.".into())
    }
    fn rec_limits(&mut self) -> Option<RecLimits> {
        None
    }
    fn rec_limits_set(&mut self, _total_mb: Option<u64>, _min_free_mb: Option<u64>) -> Result<(), String> {
        Err("Recording is not available here.".into())
    }
    /// Days with recordings, newest first (owner only).
    fn rec_days(&mut self, _id: &str) -> Result<Vec<RecDay>, String> {
        Ok(Vec::new())
    }
    /// The person opened the recordings of a camera at this time (written to the camera's log).
    fn rec_play_start(&mut self, _id: &str, _at_ms: u64) -> Result<(), String> {
        Ok(())
    }
    fn rec_frame(&mut self, _id: &str, _at_ms: u64, _seek: RecSeek) -> Result<Option<PlayFrame>, String> {
        Ok(None)
    }
    /// F-SDK-9302: the camera's live still (the newest picture it is giving now), the backdrop to draw a zone or a mask on. None when the camera gives none
    /// (or the host has no live view for management); the page then falls back to the newest recorded picture. The host decides who may look (the camera's owner).
    fn live_still(&mut self, _id: &str) -> Result<Option<PlayFrame>, String> {
        Ok(None)
    }
    /// Copy the pictures between two times, decrypted, into the person's folder. `confirmed` is true only after the person said yes.
    fn rec_export(&mut self, _id: &str, _from_ms: u64, _to_ms: u64, _confirmed: bool) -> Result<String, String> {
        Err("Recording is not available here.".into())
    }
    fn rec_audit(&mut self, _id: &str) -> Result<Vec<AuditRow>, String> {
        Ok(Vec::new())
    }

    // ---- motion watching
    fn motion_info(&mut self, _id: &str) -> Option<MotionInfo> {
        None
    }
    fn motion_set(&mut self, _id: &str, _change: &MotionChange) -> Result<(), String> {
        Err("Motion watching is not available here.".into())
    }
    fn motion_shape_remove(&mut self, _id: &str, _mask: bool, _name: &str) -> Result<(), String> {
        Err("Motion watching is not available here.".into())
    }
    /// F-SDK-7906: add a zone (`mask` false; `include` says motion counts there) or a mask (`mask` true) the person drew on the picture; `points` are
    /// corners in shares of the picture (0 to 1 each way). The default refuses in words: a host that cannot add shapes leaves the zones to the numbers.
    fn motion_shape_add(&mut self, _id: &str, _mask: bool, _name: &str, _include: bool, _points: &[(f32, f32)]) -> Result<(), String> {
        Err("Drawing a shape is not available here.".into())
    }
    /// F-SDK-9301: replace the corners of a zone or a mask that is already saved (same name, same include flag and sensitivity); `points` are shares of the picture
    /// like [`CamerasAdminPort::motion_shape_add`]. A shape that is not there is an error (this call never makes one). The default refuses in words.
    fn motion_shape_replace(&mut self, _id: &str, _mask: bool, _name: &str, _points: &[(f32, f32)]) -> Result<(), String> {
        Err("Moving a corner is not available here.".into())
    }
    /// Events that started between two times, newest first (owner only).
    fn motion_events(&mut self, _id: &str, _from_ms: u64, _to_ms: u64, _limit: usize) -> Result<Vec<MotionRow>, String> {
        Ok(Vec::new())
    }
}

/// A host with no camera management: the app does not offer it.
pub struct NoCamAdmin;

impl CamerasAdminPort for NoCamAdmin {}

// ------------------------------------------------------------------------------------------------ the in-memory port

struct MemCam {
    info: CamInfo,
    /// The password, kept apart from `info` and never given back.
    password: Option<String>,
    rec: RecInfo,
    days: Vec<RecDay>,
    audit: Vec<AuditRow>,
    motion: MotionInfo,
    events: Vec<MotionRow>,
    /// F-SDK-9302: the live still the fake gives (width, height), none for no picture.
    live: Option<(u32, u32)>,
    /// A certificate that waits for the person's yes.
    waiting: Option<String>,
    /// The certificate the person trusted.
    pinned: Option<String>,
}

struct Mem {
    me: String,
    admin: bool,
    people: Vec<String>,
    cams: Vec<MemCam>,
    limits: RecLimits,
    listening: Option<String>,
    listen_beats: u32,
    listen_error: Option<String>,
    log: Vec<String>,
    audit: Vec<(String, String)>,
    fail: Option<String>,
    next_id: usize,
    exported: Vec<(String, u64, u64)>,
}

/// A made-up installation with its cameras (clones share it).
#[derive(Clone)]
pub struct MemCamAdmin(Rc<RefCell<Mem>>);

fn rec_info(owner: bool) -> RecInfo {
    RecInfo { mode: RecMode::Off, windows: Vec::new(), max_days: 14, max_mb: 2048, state: "Recording is off.".into(), recording: false, problem: false, owner, segments: 0, bytes: 0, key_note: "The key is in your vault.".into() }
}

fn motion_info(owner: bool) -> MotionInfo {
    MotionInfo {
        mode: MotionMode::Off,
        sensitivity: 5,
        zones: Vec::new(),
        masks: Vec::new(),
        mask_storage: false,
        alerts_on: false,
        alerts_max_per_hour: 6,
        quiet: String::new(),
        alerts_thumbnail: false,
        person: false,
        person_note: "No person detector is installed.".into(),
        state: "Motion watching is off.".into(),
        analysing: false,
        owner,
        keep_days: 7,
    }
}

impl MemCamAdmin {
    /// The person `ada` (an administrator is set with [`MemCamAdmin::set_admin`]); no cameras.
    pub fn empty() -> MemCamAdmin {
        MemCamAdmin(Rc::new(RefCell::new(Mem {
            me: "ada".into(),
            admin: false,
            people: vec!["bob".into(), "cy".into()],
            cams: Vec::new(),
            limits: RecLimits { total_mb: 10_240, min_free_mb: 2048, min_floor_mb: 512, can_change: false },
            listening: None,
            listen_beats: 0,
            listen_error: None,
            log: Vec::new(),
            audit: Vec::new(),
            fail: None,
            next_id: 1,
            exported: Vec::new(),
        })))
    }

    /// A USB camera of this computer and two network cameras (one of ada's with bob allowed, one of bob's that ada may only watch).
    pub fn demo() -> MemCamAdmin {
        let m = MemCamAdmin::empty();
        m.add_usb("usb0", "Built-in camera");
        m.add_network("front", "Front door", "rtsp://192.168.1.20/stream1", "viewer", "ada", &["bob"], true);
        m.add_network("yard", "Yard", "rtsps://192.168.1.21/main", "", "bob", &["ada"], false);
        m
    }

    fn cam(id: &str, name: &str, kind: Kind, address: &str, user: &str, owner: &str, allowed: &[&str], manage: bool, has_password: bool) -> MemCam {
        MemCam {
            info: CamInfo { id: id.into(), name: name.into(), kind, address: address.into(), user: user.into(), status: Status::Live, fps: 15.0, size: (640, 480), manage, owner: owner.into(), allowed: allowed.iter().map(|s| s.to_string()).collect(), has_password },
            password: has_password.then(|| "stored".to_string()),
            rec: rec_info(manage),
            days: Vec::new(),
            audit: Vec::new(),
            motion: motion_info(manage),
            events: Vec::new(),
            live: None,
            waiting: None,
            pinned: None,
        }
    }

    pub fn add_usb(&self, id: &str, name: &str) {
        self.0.borrow_mut().cams.push(MemCamAdmin::cam(id, name, Kind::Usb, "", "", "", &[], false, false));
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_network(&self, id: &str, name: &str, address: &str, user: &str, owner: &str, allowed: &[&str], has_password: bool) {
        let mut i = self.0.borrow_mut();
        let manage = owner == i.me || i.admin;
        i.cams.push(MemCamAdmin::cam(id, name, Kind::Network, address, user, owner, allowed, manage, has_password));
    }

    pub fn set_admin(&self, on: bool) {
        let mut i = self.0.borrow_mut();
        i.admin = on;
        i.limits.can_change = on;
    }

    pub fn set_people(&self, p: &[&str]) {
        self.0.borrow_mut().people = p.iter().map(|s| s.to_string()).collect();
    }

    /// Every change is refused with this sentence; `None` lets them through.
    pub fn fail_with(&self, why: Option<&str>) {
        self.0.borrow_mut().fail = why.map(str::to_string);
    }

    /// A certificate of an encrypted camera that waits for the person's yes.
    pub fn wait_for_trust(&self, id: &str, fingerprint: &str) {
        if let Some(c) = self.0.borrow_mut().cams.iter_mut().find(|c| c.info.id == id) {
            c.waiting = Some(fingerprint.into());
        }
    }

    /// The camera presents another certificate than the one that was shown.
    pub fn change_waiting(&self, id: &str, fingerprint: &str) {
        self.wait_for_trust(id, fingerprint);
    }

    pub fn pinned(&self, id: &str) -> Option<String> {
        self.0.borrow().cams.iter().find(|c| c.info.id == id).and_then(|c| c.pinned.clone())
    }

    /// Every camera as the app reads it now.
    pub fn cameras_now(&self) -> Vec<CamInfo> {
        self.0.borrow().cams.iter().map(|c| c.info.clone()).collect()
    }

    pub fn camera(&self, id: &str) -> Option<CamInfo> {
        self.0.borrow().cams.iter().find(|c| c.info.id == id).map(|c| c.info.clone())
    }

    /// The password kept for a camera (a test checks the vault got it; the port never returns it to the app).
    pub fn vault_password(&self, id: &str) -> Option<String> {
        self.0.borrow().cams.iter().find(|c| c.info.id == id).and_then(|c| c.password.clone())
    }

    pub fn set_listen_error(&self, why: Option<&str>) {
        self.0.borrow_mut().listen_error = why.map(str::to_string);
    }

    /// Who is listened to now, and how many times the app asked while listening.
    pub fn listening(&self) -> (Option<String>, u32) {
        let i = self.0.borrow();
        (i.listening.clone(), i.listen_beats)
    }

    pub fn set_days(&self, id: &str, days: Vec<RecDay>) {
        if let Some(c) = self.0.borrow_mut().cams.iter_mut().find(|c| c.info.id == id) {
            c.rec.segments = days.len();
            c.days = days;
        }
    }

    /// F-SDK-9302: give the camera a live still of this size (0 by 0 takes it away).
    pub fn set_live(&self, id: &str, w: u32, h: u32) {
        if let Some(c) = self.0.borrow_mut().cams.iter_mut().find(|c| c.info.id == id) {
            c.live = (w > 0 && h > 0).then_some((w, h));
        }
    }

    pub fn set_events(&self, id: &str, events: Vec<MotionRow>) {
        if let Some(c) = self.0.borrow_mut().cams.iter_mut().find(|c| c.info.id == id) {
            c.events = events;
        }
    }

    pub fn set_shapes(&self, id: &str, zones: Vec<ShapeInfo>, masks: Vec<ShapeInfo>) {
        if let Some(c) = self.0.borrow_mut().cams.iter_mut().find(|c| c.info.id == id) {
            c.motion.zones = zones;
            c.motion.masks = masks;
        }
    }

    pub fn rec_now(&self, id: &str) -> Option<RecInfo> {
        self.0.borrow().cams.iter().find(|c| c.info.id == id).map(|c| c.rec.clone())
    }

    pub fn motion_now(&self, id: &str) -> Option<MotionInfo> {
        self.0.borrow().cams.iter().find(|c| c.info.id == id).map(|c| c.motion.clone())
    }

    pub fn limits_now(&self) -> RecLimits {
        self.0.borrow().limits.clone()
    }

    /// The exports that ran: `(camera, from, to)`.
    pub fn exports(&self) -> Vec<(String, u64, u64)> {
        self.0.borrow().exported.clone()
    }

    /// The audit lines the port wrote: `(action, subject)`; never a password.
    pub fn audit_lines(&self) -> Vec<(String, String)> {
        self.0.borrow().audit.clone()
    }

    /// Every call of the app, in order (a read is written too), to see what was asked.
    pub fn calls(&self) -> Vec<String> {
        self.0.borrow().log.clone()
    }

    fn check(&self) -> Result<(), String> {
        self.0.borrow().fail.clone().map_or(Ok(()), Err)
    }

    fn with<R>(&self, id: &str, f: impl FnOnce(&mut MemCam) -> R) -> Result<R, String> {
        let mut i = self.0.borrow_mut();
        i.cams.iter_mut().find(|c| c.info.id == id).map(f).ok_or_else(|| "That camera is not there any more.".to_string())
    }

    fn owner_of(&self, id: &str) -> Result<(), String> {
        self.with(id, |c| c.info.manage)?.then_some(()).ok_or_else(|| "Only the owner of a camera can do this.".to_string())
    }

    fn note(&self, line: String) {
        self.0.borrow_mut().log.push(line);
    }

    fn audit(&self, action: &str, subject: &str) {
        self.0.borrow_mut().audit.push((action.into(), subject.into()));
    }
}

impl CamerasAdminPort for MemCamAdmin {
    fn cameras(&mut self) -> Vec<CamInfo> {
        self.0.borrow().cams.iter().map(|c| c.info.clone()).collect()
    }

    fn people(&mut self) -> Vec<String> {
        self.0.borrow().people.clone()
    }

    fn save(&mut self, replacing: Option<&str>, cam: &NewCam, password: Option<&str>) -> Result<String, String> {
        self.check()?;
        self.note(format!("save {} {}", replacing.unwrap_or("new"), cam.name));
        if cam.name.trim().is_empty() {
            return Err("A camera needs a name.".into());
        }
        if !["rtsp://", "rtsps://", "http://", "https://"].iter().any(|p| cam.address.starts_with(p)) {
            return Err("The address starts with rtsp://, rtsps://, http:// or https://.".into());
        }
        if cam.address.contains('@') {
            return Err("Leave the user name and password out of the address; type them in their own fields.".into());
        }
        let known = self.0.borrow().people.clone();
        if let Some(p) = cam.allowed.iter().find(|p| !known.contains(p)) {
            return Err(format!("{p} is not a person of this computer."));
        }
        match replacing {
            Some(id) => {
                self.owner_of(id)?;
                self.with(id, |c| {
                    c.info.name = cam.name.clone();
                    c.info.address = cam.address.clone();
                    c.info.user = cam.user.clone();
                    c.info.allowed = cam.allowed.clone();
                    match password {
                        None => {}
                        Some("") => {
                            c.password = None;
                            c.info.has_password = false;
                        }
                        Some(p) => {
                            c.password = Some(p.to_string());
                            c.info.has_password = true;
                        }
                    }
                })?;
                self.audit("camera.edit", &cam.name);
                Ok(format!("Saved {}.", cam.name))
            }
            None => {
                let (id, me) = {
                    let mut i = self.0.borrow_mut();
                    let id = format!("net{}", i.next_id);
                    i.next_id += 1;
                    (id, i.me.clone())
                };
                let allowed: Vec<&str> = cam.allowed.iter().map(String::as_str).collect();
                self.add_network(&id, &cam.name, &cam.address, &cam.user, &me, &allowed, false);
                if let Some(p) = password.filter(|p| !p.is_empty()) {
                    self.with(&id, |c| {
                        c.password = Some(p.to_string());
                        c.info.has_password = true;
                    })?;
                }
                self.audit("camera.add", &cam.name);
                Ok(format!("Added {}.", cam.name))
            }
        }
    }

    fn remove(&mut self, id: &str) -> Result<(), String> {
        self.check()?;
        self.note(format!("remove {id}"));
        self.owner_of(id)?;
        let name = self.with(id, |c| c.info.name.clone())?;
        self.0.borrow_mut().cams.retain(|c| c.info.id != id);
        self.audit("camera.remove", &name);
        Ok(())
    }

    fn trust_waiting(&mut self, id: &str) -> Option<String> {
        self.with(id, |c| c.waiting.clone()).ok().flatten()
    }

    fn trust_approve(&mut self, id: &str, shown: &str) -> Result<String, String> {
        self.check()?;
        self.note(format!("trust {id}"));
        self.owner_of(id)?;
        let waiting = self.with(id, |c| c.waiting.clone())?;
        match waiting {
            Some(w) if w == shown => {
                self.with(id, |c| {
                    c.pinned = Some(w.clone());
                    c.waiting = None;
                })?;
                self.audit("camera.trust", id);
                Ok("From now on this camera must show that same certificate.".into())
            }
            Some(_) => Err("The camera showed another certificate meanwhile. Nothing was trusted; look at the new one.".into()),
            None => Err("No certificate waits for an answer.".into()),
        }
    }

    fn listen(&mut self, id: &str, on: bool) -> Listen {
        let mut i = self.0.borrow_mut();
        if !on {
            if i.listening.as_deref() == Some(id) {
                i.listening = None;
            }
            return Listen::Off;
        }
        if let Some(e) = i.listen_error.clone() {
            return Listen::Unavailable(e);
        }
        i.listening = Some(id.to_string());
        i.listen_beats += 1;
        if i.listen_beats > 1 {
            Listen::Playing
        } else {
            Listen::Waiting
        }
    }

    fn rec_info(&mut self, id: &str) -> Option<RecInfo> {
        self.with(id, |c| c.rec.clone()).ok()
    }

    fn rec_set(&mut self, id: &str, change: &RecChange) -> Result<(), String> {
        self.check()?;
        self.note(format!("rec_set {id}"));
        self.owner_of(id)?;
        self.with(id, |c| {
            if let Some(m) = change.mode {
                c.rec.mode = m;
                c.rec.recording = m == RecMode::Continuous;
                c.rec.state = match m {
                    RecMode::Off => "Recording is off.".into(),
                    RecMode::Continuous => "Recording all the time.".into(),
                    RecMode::Schedule => "Recording in its weekly windows.".into(),
                };
            }
            if let Some(w) = &change.windows {
                c.rec.windows = w.clone();
            }
            if let Some(d) = change.max_days {
                c.rec.max_days = d;
            }
            if let Some(mb) = change.max_mb {
                c.rec.max_mb = mb;
            }
        })?;
        self.audit("camera.rec.set", id);
        Ok(())
    }

    fn rec_limits(&mut self) -> Option<RecLimits> {
        Some(self.0.borrow().limits.clone())
    }

    fn rec_limits_set(&mut self, total_mb: Option<u64>, min_free_mb: Option<u64>) -> Result<(), String> {
        self.check()?;
        self.note("rec_limits_set".into());
        let mut i = self.0.borrow_mut();
        if !i.limits.can_change {
            return Err("Only an administrator can change the limits for all cameras.".into());
        }
        if let Some(f) = min_free_mb {
            if f < i.limits.min_floor_mb {
                return Err(format!("The free space to keep is at least {} MB.", i.limits.min_floor_mb));
            }
            i.limits.min_free_mb = f;
        }
        if let Some(t) = total_mb {
            i.limits.total_mb = t;
        }
        Ok(())
    }

    fn rec_days(&mut self, id: &str) -> Result<Vec<RecDay>, String> {
        self.owner_of(id)?;
        self.with(id, |c| c.days.clone())
    }

    fn live_still(&mut self, id: &str) -> Result<Option<PlayFrame>, String> {
        self.note(format!("live_still {id}"));
        self.owner_of(id)?;
        let live = self.with(id, |c| c.live)?;
        Ok(live.map(|(w, h)| PlayFrame { ts_ms: 0, label: "live".into(), width: w, height: h, rgba: Arc::new(vec![128; (w * h * 4) as usize]), prev_ms: None, next_ms: None }))
    }

    fn rec_play_start(&mut self, id: &str, at_ms: u64) -> Result<(), String> {
        self.note(format!("rec_play_start {id} {at_ms}"));
        self.owner_of(id)?;
        let row = AuditRow { time: "now".into(), who: "ada".into(), what: format!("looked at the recordings from {at_ms}"), ok: true };
        self.with(id, |c| c.audit.push(row))
    }

    fn rec_frame(&mut self, id: &str, at_ms: u64, seek: RecSeek) -> Result<Option<PlayFrame>, String> {
        self.owner_of(id)?;
        let spans: Vec<u64> = self.with(id, |c| c.days.iter().flat_map(|d| d.spans.iter().flat_map(|s| [s.0, s.1]).collect::<Vec<_>>()).collect())?;
        let mut stamps = spans;
        stamps.sort_unstable();
        stamps.dedup();
        let at = match seek {
            RecSeek::AtOrAfter => stamps.iter().copied().find(|t| *t >= at_ms),
            RecSeek::After => stamps.iter().copied().find(|t| *t > at_ms),
            RecSeek::Before => stamps.iter().rev().copied().find(|t| *t < at_ms),
        };
        Ok(at.map(|ts| {
            let prev = stamps.iter().rev().copied().find(|t| *t < ts);
            let next = stamps.iter().copied().find(|t| *t > ts);
            let shade = (ts % 200) as u8 + 20;
            PlayFrame { ts_ms: ts, label: format!("at {ts} ms"), width: 4, height: 3, rgba: Arc::new((0..12).flat_map(|_| [shade, shade, shade, 255]).collect()), prev_ms: prev, next_ms: next }
        }))
    }

    fn rec_export(&mut self, id: &str, from_ms: u64, to_ms: u64, confirmed: bool) -> Result<String, String> {
        self.check()?;
        self.note(format!("rec_export {id} {from_ms} {to_ms} {confirmed}"));
        self.owner_of(id)?;
        if !confirmed {
            return Err("Exporting decrypts the recording: the person has to say yes first.".into());
        }
        self.0.borrow_mut().exported.push((id.to_string(), from_ms, to_ms));
        self.audit("camera.rec.export", id);
        Ok(format!("Copied the pictures into your Videos folder as {id}-{from_ms}.mp4."))
    }

    fn rec_audit(&mut self, id: &str) -> Result<Vec<AuditRow>, String> {
        self.owner_of(id)?;
        self.with(id, |c| c.audit.clone())
    }

    fn motion_info(&mut self, id: &str) -> Option<MotionInfo> {
        self.with(id, |c| c.motion.clone()).ok()
    }

    fn motion_set(&mut self, id: &str, change: &MotionChange) -> Result<(), String> {
        self.check()?;
        self.note(format!("motion_set {id}"));
        self.owner_of(id)?;
        if let Some(q) = &change.quiet {
            let ok = q.is_empty() || (q.len() == 11 && q.as_bytes()[2] == b':' && q.as_bytes()[5] == b'-' && q.as_bytes()[8] == b':');
            if !ok {
                return Err("Quiet hours are written like 22:00-06:30, or left empty for none.".into());
            }
        }
        self.with(id, |c| {
            if let Some(m) = change.mode {
                c.motion.mode = m;
                c.motion.state = match m {
                    MotionMode::Off => "Motion watching is off.".into(),
                    MotionMode::Watched => "Watching while the picture is on a screen or recorded.".into(),
                    MotionMode::Always => "Watching all the time.".into(),
                };
            }
            if let Some(s) = change.sensitivity {
                c.motion.sensitivity = s.clamp(1, 10);
            }
            if let Some(v) = change.mask_storage {
                c.motion.mask_storage = v;
            }
            if let Some(v) = change.alerts_on {
                c.motion.alerts_on = v;
            }
            if let Some(n) = change.alerts_max_per_hour {
                c.motion.alerts_max_per_hour = n;
            }
            if let Some(q) = &change.quiet {
                c.motion.quiet = q.clone();
            }
            if let Some(v) = change.alerts_thumbnail {
                c.motion.alerts_thumbnail = v;
            }
        })?;
        self.audit("camera.motion.set", id);
        Ok(())
    }

    fn motion_shape_remove(&mut self, id: &str, mask: bool, name: &str) -> Result<(), String> {
        self.check()?;
        self.note(format!("shape_remove {id} {name}"));
        self.owner_of(id)?;
        let gone = self.with(id, |c| {
            let list = if mask { &mut c.motion.masks } else { &mut c.motion.zones };
            let before = list.len();
            list.retain(|s| s.name != name);
            before != list.len()
        })?;
        if !gone {
            return Err("That shape is not there any more.".into());
        }
        self.audit("camera.motion.shape", name);
        Ok(())
    }

    fn motion_shape_add(&mut self, id: &str, mask: bool, name: &str, include: bool, points: &[(f32, f32)]) -> Result<(), String> {
        self.check()?;
        self.note(format!("shape_add {id} {name}"));
        self.owner_of(id)?;
        if points.len() < 3 || points.iter().any(|p| !(0.0..=1.0).contains(&p.0) || !(0.0..=1.0).contains(&p.1)) {
            return Err("A shape needs three or more corners inside the picture.".into());
        }
        let row = ShapeInfo { name: name.to_string(), include: include && !mask, sensitivity: 5, points: points.to_vec() };
        let ok = self.with(id, |c| {
            let list = if mask { &mut c.motion.masks } else { &mut c.motion.zones };
            if list.iter().any(|s| s.name == row.name) {
                return false;
            }
            list.push(row);
            true
        })?;
        if !ok {
            return Err("There is a shape with that name already.".into());
        }
        self.audit("camera.motion.shape", name);
        Ok(())
    }

    fn motion_shape_replace(&mut self, id: &str, mask: bool, name: &str, points: &[(f32, f32)]) -> Result<(), String> {
        self.check()?;
        self.note(format!("shape_replace {id} {name}"));
        self.owner_of(id)?;
        if points.len() < 3 || points.iter().any(|p| !(0.0..=1.0).contains(&p.0) || !(0.0..=1.0).contains(&p.1)) {
            return Err("A shape needs three or more corners inside the picture.".into());
        }
        let found = self.with(id, |c| {
            let list = if mask { &mut c.motion.masks } else { &mut c.motion.zones };
            match list.iter_mut().find(|s| s.name == name) {
                Some(s) => {
                    s.points = points.to_vec();
                    true
                }
                None => false,
            }
        })?;
        if !found {
            return Err("That shape is not there any more.".into());
        }
        self.audit("camera.motion.shape", name);
        Ok(())
    }

    fn motion_events(&mut self, id: &str, from_ms: u64, to_ms: u64, limit: usize) -> Result<Vec<MotionRow>, String> {
        self.owner_of(id)?;
        self.with(id, |c| c.events.iter().filter(|e| e.start_ms >= from_ms && e.start_ms <= to_ms).take(limit).cloned().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_camera_is_saved_changed_and_removed_by_its_owner_and_the_password_never_comes_back() {
        let mut m = MemCamAdmin::demo();
        assert_eq!(m.cameras().len(), 3);
        let cam = NewCam { name: "Garage".into(), address: "rtsp://192.168.1.30/s".into(), user: "u".into(), allowed: vec!["cy".into()] };
        assert_eq!(m.save(None, &cam, Some("secret-pw")).unwrap(), "Added Garage.");
        let id = m.cameras().last().unwrap().id.clone();
        assert_eq!(m.camera(&id).unwrap().allowed, vec!["cy".to_string()]);
        assert!(m.camera(&id).unwrap().has_password);
        assert_eq!(m.vault_password(&id).as_deref(), Some("secret-pw"));
        // the password is never in what the app reads, nor in a line of the audit
        assert!(!format!("{:?}", m.cameras()).contains("secret-pw") && !format!("{:?}", m.audit_lines()).contains("secret-pw") && !m.calls().join(" ").contains("secret-pw"));
        // None keeps it, Some("") removes it
        m.save(Some(&id), &cam, None).unwrap();
        assert!(m.camera(&id).unwrap().has_password);
        m.save(Some(&id), &cam, Some("")).unwrap();
        assert!(!m.camera(&id).unwrap().has_password && m.vault_password(&id).is_none());
        // somebody else's camera cannot be changed or removed
        assert_eq!(m.remove("yard").unwrap_err(), "Only the owner of a camera can do this.");
        m.remove(&id).unwrap();
        assert_eq!(m.cameras().len(), 3);
        assert!(m.remove(&id).is_err());
        // bad input is said in words
        assert!(m.save(None, &NewCam { address: "rtsp://x".into(), ..NewCam::default() }, None).unwrap_err().contains("needs a name"));
        assert!(m.save(None, &NewCam { name: "x".into(), address: "ftp://x".into(), ..NewCam::default() }, None).unwrap_err().contains("starts with"));
        assert!(m.save(None, &NewCam { name: "x".into(), address: "rtsp://u:p@x".into(), ..NewCam::default() }, None).unwrap_err().contains("Leave the user name"));
        assert!(m.save(None, &NewCam { name: "x".into(), address: "rtsp://x".into(), allowed: vec!["zed".into()], ..NewCam::default() }, None).unwrap_err().contains("not a person"));
        m.fail_with(Some("the vault is locked"));
        assert_eq!(m.save(None, &cam, None).unwrap_err(), "the vault is locked");
    }

    #[test]
    fn a_waiting_certificate_is_trusted_only_when_it_is_the_one_that_was_shown() {
        let mut m = MemCamAdmin::demo();
        m.add_network("lab", "Lab", "rtsps://10.0.0.5/s", "", "ada", &[], false);
        assert!(m.trust_waiting("lab").is_none());
        m.wait_for_trust("lab", "AA:BB");
        assert_eq!(m.trust_waiting("lab").as_deref(), Some("AA:BB"));
        m.change_waiting("lab", "CC:DD");
        assert!(m.trust_approve("lab", "AA:BB").unwrap_err().contains("another certificate"));
        assert!(m.pinned("lab").is_none());
        assert!(m.trust_approve("lab", "CC:DD").is_ok() && m.pinned("lab").as_deref() == Some("CC:DD") && m.trust_waiting("lab").is_none());
    }

    #[test]
    fn recording_and_motion_are_the_owners_and_an_export_needs_the_yes() {
        let mut m = MemCamAdmin::demo();
        m.set_days("front", vec![RecDay { label: "Today".into(), day_start_ms: 1000, spans: vec![(1000, 2000), (5000, 6000)], frames: 40, bytes: 1 << 20 }]);
        m.rec_set("front", &RecChange { mode: Some(RecMode::Continuous), ..RecChange::default() }).unwrap();
        assert!(m.rec_info("front").unwrap().recording);
        assert!(m.rec_set("yard", &RecChange::default()).is_err(), "bob's camera is not ada's to record");
        assert_eq!(m.rec_frame("front", 0, RecSeek::AtOrAfter).unwrap().unwrap().ts_ms, 1000);
        let f = m.rec_frame("front", 2000, RecSeek::After).unwrap().unwrap();
        assert_eq!((f.ts_ms, f.prev_ms, f.next_ms), (5000, Some(2000), Some(6000)));
        assert!(m.rec_frame("front", 1000, RecSeek::Before).unwrap().is_none());
        assert!(m.rec_export("front", 1000, 2000, false).unwrap_err().contains("say yes"));
        assert!(m.exports().is_empty());
        m.rec_export("front", 1000, 2000, true).unwrap();
        assert_eq!(m.exports(), vec![("front".to_string(), 1000, 2000)]);
        m.motion_set("front", &MotionChange { mode: Some(MotionMode::Always), sensitivity: Some(99), ..MotionChange::default() }).unwrap();
        let mi = m.motion_info("front").unwrap();
        assert_eq!((mi.mode, mi.sensitivity), (MotionMode::Always, 10));
        assert!(m.motion_set("front", &MotionChange { quiet: Some("late".into()), ..MotionChange::default() }).is_err());
        m.set_shapes("front", vec![ShapeInfo { name: "Door".into(), include: true, sensitivity: 5, points: vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)] }], vec![]);
        m.motion_shape_remove("front", false, "Door").unwrap();
        assert!(m.motion_shape_remove("front", false, "Door").is_err());
        // the limits for all cameras are an administrator's
        assert!(m.rec_limits_set(Some(1), None).is_err());
        m.set_admin(true);
        assert!(m.rec_limits_set(None, Some(10)).unwrap_err().contains("at least"));
        m.rec_limits_set(Some(5000), Some(1024)).unwrap();
        assert_eq!((m.limits_now().total_mb, m.limits_now().min_free_mb), (5000, 1024));
    }

    #[test]
    fn listening_asks_again_on_every_beat_and_stops_when_told() {
        let mut m = MemCamAdmin::demo();
        assert_eq!(m.listen("front", true), Listen::Waiting);
        assert_eq!(m.listen("front", true), Listen::Playing);
        assert_eq!(m.listening(), (Some("front".to_string()), 2));
        assert_eq!(m.listen("front", false), Listen::Off);
        assert_eq!(m.listening().0, None);
        m.set_listen_error(Some("no speaker"));
        assert_eq!(m.listen("front", true), Listen::Unavailable("no speaker".into()));
        // a port that does not override anything says so in words
        let mut n = NoCamAdmin;
        assert!(n.cameras().is_empty() && n.save(None, &NewCam::default(), None).is_err() && matches!(n.listen("x", true), Listen::Unavailable(_)));
    }
}
