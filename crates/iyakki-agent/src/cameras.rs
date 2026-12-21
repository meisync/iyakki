//! Live camera view (F-CAM-02): the cameras of the Cameras tile and of the assistant's `cameras_*` tools.
//!
//! * **Sources.** USB cameras of this computer (through a [`UsbProvider`] the shell supplies, which uses the shared V4L2 module) and
//!   network cameras saved by a person: an `rtsp://` address (the in-house client in `iyakki-rtsp`: TCP interleaved, Basic / Digest,
//!   Motion-JPEG and H.264 packets) or an `http://` Motion-JPEG / snapshot address.
//! * **Secrets.** A camera's saved record (`<data>/cameras/cameras.json`, mode 0600) holds the name, the address *without* a user name
//!   or password, the user name, the owner and the list of allowed people, and the *name* of a vault entry. The password lives in the
//!   owner's vault. An address that arrives with `user:password@` is split: the password goes to the vault and the record keeps the
//!   clean address. Displays, audit lines and error messages go through [`iyakki_rtsp::url::scrub`].
//! * **Access.** The owner and the people on the camera's list may watch; administrators may manage (change the list, remove) but are
//!   not given the picture for that. Every call checks it, in the tile and in the tools alike.
//! * **Streams run only while somebody looks.** Every [`Hub::view`] keeps a camera's stream alive for [`IDLE_STOP`]; after that the
//!   connection (or the USB device) is released. A lost stream is retried with a growing pause. Pictures are decoded at most
//!   [`SMALL_FPS`] / [`BIG_FPS`] times a second, whatever the camera sends.
//! * **H.264** needs a decoder this system does not ship. The packets are read and the camera shows "needs the audio and video add-on"
//!   (the person-clicked download); an [`H264Support`] with a decoder plugs in without changing anything else.
//! * Nothing here records. A snapshot is a person's click or an approved tool call and writes one JPEG into their Pictures.

pub use iyakki_shared::cameras::{Feed, FeedErr, NoUsb, Picture, Sound, Spec, UsbCam, UsbProvider, Who};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use zeroize::Zeroizing;

use iyakki_core_api::appcaps::MemoryBook;
use iyakki_core_api::broker::{Broker, Call, Caller, CallerKind, NoCard, NullSink};
use iyakki_rtsp as rtsp;

use crate::camrec::RecSource as _;
use iyakki_rtsp::rtp::AccessUnit;
use iyakki_rtsp::url::scrub;

pub const MAX_CAMERAS: usize = 64;
pub const MAX_PEOPLE: usize = 32;
/// A stream stops this long after the last [`Hub::view`].
pub const IDLE_STOP: Duration = Duration::from_secs(8);
pub const SMALL_FPS: u32 = 5;
pub const BIG_FPS: u32 = 10;
/// Width of the picture handed to a grid cell and to the enlarged view.
pub const SMALL_W: u32 = 480;
pub const BIG_W: u32 = 1280;

// ------------------------------------------------------------------------------------------------ records


/// What a person enters.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct NewSpec {
    pub name: String,
    pub address: String,
    pub user: String,
    pub allowed: Vec<String>,
}

pub fn can_view(s: &Spec, user: &str) -> bool {
    s.owner == user || s.allowed.iter().any(|a| a == user)
}



#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Usb,
    Network,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Connecting,
    Live,
    Lost(String),
    NeedsAddon(String),
    Busy(String),
    NeedsPassword(String),
    /// Pictures arrive but have been black for a few seconds: the camera may be covered or its privacy shutter closed (KI-082).
    Dark(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub address: String,
    pub user: String,
    pub status: Status,
    pub fps: f32,
    pub size: (u32, u32),
    pub manage: bool,
    pub owner: String,
    pub allowed: Vec<String>,
    pub has_password: bool,
}

#[derive(Clone, Debug)]
pub struct Frame {
    pub seq: u64,
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<Vec<u8>>,
}

// ------------------------------------------------------------------------------------------------ seams

pub trait CamSecrets: Send + Sync {
    fn get(&self, owner: &str, name: &str) -> Result<Zeroizing<String>, String>;
    fn set(&self, owner: &str, name: &str, value: &str) -> Result<(), String>;
    fn delete(&self, owner: &str, name: &str) -> Result<(), String>;
    fn has(&self, owner: &str, name: &str) -> bool;
}

/// The owner's vault, through the services.
pub struct VaultCamSecrets(pub Arc<crate::services::Services>);

impl CamSecrets for VaultCamSecrets {
    fn get(&self, owner: &str, name: &str) -> Result<Zeroizing<String>, String> {
        self.0.user_get(owner, name).map_err(|e| format!("could not read the camera's password from {owner}'s vault: {e}"))
    }
    fn set(&self, owner: &str, name: &str, value: &str) -> Result<(), String> {
        self.0.user_set(owner, name, value).map_err(|e| format!("could not save the camera's password in your vault: {e}"))
    }
    fn delete(&self, owner: &str, name: &str) -> Result<(), String> {
        self.0.user_delete(owner, name).map_err(|e| e.to_string())
    }
    fn has(&self, owner: &str, name: &str) -> bool {
        self.0.user_names(owner).map(|n| n.iter().any(|x| x == name)).unwrap_or(false)
    }
}







pub trait H264Decoder: Send {
    /// A picture when this access unit completes one (width, height, RGBA).
    fn decode(&mut self, au: &AccessUnit) -> Result<Option<(u32, u32, Vec<u8>)>, String>;
}

pub trait H264Support: Send + Sync {
    fn decoder(&self) -> Option<Box<dyn H264Decoder>>;
    /// A decoder for another codec that needs the add-on (H.265, F-CAM-20). The default has none.
    fn video_decoder(&self, kind: crate::camdecode::VideoKind) -> Option<Box<dyn H264Decoder>> {
        match kind {
            crate::camdecode::VideoKind::H264 => self.decoder(),
            crate::camdecode::VideoKind::H265 => None,
        }
    }
    /// An AAC decoder for the camera's sound (F-CAM-20). The default has none: the sound of such a camera is not played.
    fn aac_decoder(&self) -> Option<Box<dyn crate::audiofmt::AacDecoder>> {
        None
    }
    /// What to tell the person when there is none.
    fn hint(&self) -> String;
    /// [`H264Support::hint`] for a codec.
    fn hint_for(&self, kind: crate::camdecode::VideoKind) -> String {
        match kind {
            crate::camdecode::VideoKind::H264 => self.hint(),
            crate::camdecode::VideoKind::H265 => self.hint().replace("H.264", "H.265"),
        }
    }
}

/// No decoder: H.264 cameras are recognised and the person is pointed to the add-on.
pub struct NoH264;
impl H264Support for NoH264 {
    fn decoder(&self) -> Option<Box<dyn H264Decoder>> {
        None
    }
    fn hint(&self) -> String {
        "This camera sends H.264 video. Showing it needs the audio and video add-on (Store, Setup), which you download yourself. Until then, switch the camera to Motion-JPEG or use its snapshot address.".into()
    }
}

/// Something that wants a copy of the small decoded pictures of some cameras (motion watching, F-CAM-04). It is called on the stream's
/// own thread at most [`SMALL_FPS`] times a second per camera, and only for cameras it says it `wants`.
pub trait FrameTap: Send + Sync {
    fn wants(&self, camera: &str) -> bool;
    fn frame(&self, camera: &str, width: u32, height: u32, rgba: &[u8]);
}

pub struct Env {
    pub data: PathBuf,
    pub secrets: Arc<dyn CamSecrets>,
    /// Everybody with an account.
    pub people: Arc<dyn Fn() -> Vec<String> + Send + Sync>,
    pub usb: Arc<dyn UsbProvider>,
    pub h264: Arc<dyn H264Support>,
    /// RGBA to a JPEG file (for snapshots of pictures that did not arrive as JPEG).
    pub encode: Arc<dyn Fn(u32, u32, &[u8]) -> Vec<u8> + Send + Sync>,
    /// Called with every file a snapshot saved (the shell gives it to the account).
    pub after_save: Arc<dyn Fn(&Path) + Send + Sync>,
    /// (user, event, detail)
    pub audit: Arc<dyn Fn(&str, &str, &str) + Send + Sync>,
    /// First pause before a lost stream is tried again (doubles up to 30 s).
    pub backoff_ms: u64,
    /// How long a stream runs after the last look ([`IDLE_STOP`] in the real wiring).
    pub idle: Duration,
}

// ------------------------------------------------------------------------------------------------ the hub

struct St {
    status: Status,
    seq: u64,
    /// Pictures read from the camera so far (cap or not).
    pictures: u64,
    small: Option<Frame>,
    big: Option<Frame>,
    latest: Option<Arc<Picture>>,
    /// The newest picture decoded at full size for a reader that needs every pixel (the guided stereo calibration), by picture number.
    full: Option<(u64, Frame)>,
    fps: f32,
    size: (u32, u32),
    touched: Instant,
    want_big: bool,
    last_small: Option<Instant>,
    last_big: Option<Instant>,
    /// The last time a person (not the motion watcher) asked for a picture.
    viewed: Option<Instant>,
    /// The last look from the computer's own screen (the CAMERAS tile), and the last look from any other holder (a connected client,
    /// the assistant's camera tools). Leaving the screen drops only the first: a stream another holder still looks at goes on (KI-093).
    screen_at: Option<Instant>,
    other_at: Option<Instant>,
    /// The camera's sound not yet taken by a listener, at most two seconds, and its rate.
    sound: Vec<i16>,
    sound_rate: u32,
}

struct Shared {
    st: Mutex<St>,
    stop: AtomicBool,
}

impl Shared {
    fn st(&self) -> std::sync::MutexGuard<'_, St> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Who the hub says it is when it asks the broker.
#[derive(Clone)]
struct Gate {
    broker: Arc<Broker>,
    device: String,
    app: String,
    kind: CallerKind,
}

type TapSlot = Arc<Mutex<Option<Arc<dyn FrameTap>>>>;

pub struct Hub {
    env: Env,
    streams: Mutex<HashMap<String, Arc<Shared>>>,
    last_view: Mutex<HashMap<(String, String), Instant>>,
    tap: TapSlot,
    /// Decides every use of this computer's own cameras (capability `camera.view`, docs/development/CORE-ACCESS-MODEL.md) and writes the access log.
    gate: Mutex<Gate>,
    gate_set: AtomicBool,
    share: Arc<crate::camshare::Share>,
    /// The time source of the picture-rate cap and the dark watch: the real clock; a test gives its own with [`Hub::set_clock`].
    now: Clock,
    /// The picture series running per person (F-STEREO-08): the line the screen shows and whether the person asked to stop.
    series: Mutex<HashMap<String, SeriesRun>>,
}

/// One running series of a person.
struct SeriesRun {
    camera: String,
    line: String,
    cancel: bool,
}

/// What a finished (or stopped) series left behind.
#[derive(Clone, Debug, PartialEq)]
pub struct SeriesDone {
    pub folder: PathBuf,
    pub saved: usize,
    pub total: usize,
    /// The person stopped it before the last picture.
    pub stopped: bool,
}

/// The most pictures in one series, and the limits of the pause between two of them, in seconds.
pub const SERIES_MAX: usize = 60;
pub const SERIES_PAUSE_MIN: u64 = 2;
pub const SERIES_PAUSE_MAX: u64 = 10;

type Clock = Arc<dyn Fn() -> Instant + Send + Sync>;

fn registry() -> &'static Mutex<HashMap<PathBuf, Arc<Hub>>> {
    static R: OnceLock<Mutex<HashMap<PathBuf, Arc<Hub>>>> = OnceLock::new();
    R.get_or_init(Default::default)
}

/// The screen of the installation at `data` does not show the cameras in `shown` (all of them when empty): its own cameras close now.
/// A hub that was never made has nothing to close.
pub fn release_screen_at(data: &Path, shown: &[String]) {
    let hub = registry().lock().unwrap_or_else(|e| e.into_inner()).get(data).cloned();
    if let Some(h) = hub {
        h.release_screen_except(shown);
    }
}

/// The installation's hub if one was made (by the Cameras app, the sign-in or a client), else `None`. It never makes one.
pub fn existing(data: &Path) -> Option<Arc<Hub>> {
    registry().lock().unwrap_or_else(|e| e.into_inner()).get(data).cloned()
}

/// The installation's hub (made with the first caller's environment, shared afterwards).
pub fn shared(env: Env) -> Arc<Hub> {
    let mut r = registry().lock().unwrap_or_else(|e| e.into_inner());
    r.entry(env.data.clone()).or_insert_with(|| Arc::new(Hub::new(env))).clone()
}

fn clean_text(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(max).collect::<String>().trim().to_string()
}

pub(crate) fn slug(name: &str) -> String {
    let s: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let s = s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    s.chars().take(24).collect::<String>().trim_matches('-').to_string()
}

/// Shrink by a whole factor (box average) so the width is at most `max_w`.
pub fn shrink(w: u32, h: u32, rgba: &[u8], max_w: u32) -> (u32, u32, Vec<u8>) {
    if w <= max_w || w == 0 || h == 0 || rgba.len() < w as usize * h as usize * 4 {
        return (w, h, rgba.to_vec());
    }
    let k = w.div_ceil(max_w) as usize;
    let (nw, nh) = (w as usize / k, h as usize / k);
    let mut out = vec![255u8; nw * nh * 4];
    for y in 0..nh {
        for x in 0..nw {
            let mut acc = [0u32; 3];
            for dy in 0..k {
                for dx in 0..k {
                    let i = ((y * k + dy) * w as usize + x * k + dx) * 4;
                    acc[0] += rgba[i] as u32;
                    acc[1] += rgba[i + 1] as u32;
                    acc[2] += rgba[i + 2] as u32;
                }
            }
            let n = (k * k) as u32;
            let o = (y * nw + x) * 4;
            out[o] = (acc[0] / n) as u8;
            out[o + 1] = (acc[1] / n) as u8;
            out[o + 2] = (acc[2] / n) as u8;
        }
    }
    (nw as u32, nh as u32, out)
}

impl Hub {
    pub fn new(env: Env) -> Hub {
        // until a real broker is set, the built-in table decides (the Cameras app holds camera.view) and nothing is logged
        let gate = Gate { broker: Arc::new(Broker::new(Arc::new(MemoryBook::default()), Arc::new(NoCard), Arc::new(NullSink), Arc::new(crate::clock::now_unix))), device: "this computer".into(), app: "cameras".into(), kind: CallerKind::Builtin };
        Hub { env, streams: Mutex::new(HashMap::new()), last_view: Mutex::new(HashMap::new()), tap: Arc::new(Mutex::new(None)), gate: Mutex::new(gate), gate_set: AtomicBool::new(false), share: Arc::new(crate::camshare::Share::default()), now: Arc::new(Instant::now), series: Mutex::new(HashMap::new()) }
    }

    /// Tests: the rate cap of the small and big pictures and the dark watch read `now` instead of the wall clock.
    #[cfg(test)]
    pub(crate) fn set_clock(&mut self, now: impl Fn() -> Instant + Send + Sync + 'static) {
        self.now = Arc::new(now);
    }

    /// Tests: how many pictures the stream of `id` has read from its camera (the cap drops most of them).
    #[cfg(test)]
    pub(crate) fn pictures_read(&self, id: &str) -> u64 {
        self.streams().get(id).map_or(0, |s| s.st().pictures)
    }

    /// Whether a broker was set (the shell sets the local one once, when it makes the hub).
    pub fn has_broker(&self) -> bool {
        self.gate_set.load(Ordering::SeqCst)
    }

    /// Use this broker (with the machine's name for the access log) for every use of this computer's own cameras.
    pub fn set_broker(&self, broker: Arc<Broker>, device: &str) {
        self.set_broker_as(broker, device, "cameras", CallerKind::Builtin);
    }

    /// As [`Hub::set_broker`], naming the caller (the Cameras app is a built-in; a store app that is given the hub would be a `CallerKind::Store`).
    pub fn set_broker_as(&self, broker: Arc<Broker>, device: &str, app: &str, kind: CallerKind) {
        self.gate_set.store(true, Ordering::SeqCst);
        *self.gate.lock().unwrap_or_else(|e| e.into_inner()) = Gate { broker, device: device.to_string(), app: app.to_string(), kind };
    }

    /// The broker's answer for a use of camera `id` by the Cameras app for this person. Only this computer's own cameras go through it in this
    /// slice (network cameras are `net.connect` and keep their own list of people). A refusal is a plain message, code first.
    fn broker_allows(&self, who: &Who, id: &str) -> Result<(), String> {
        if !id.starts_with("usb:") {
            return Ok(());
        }
        let g = self.gate.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let caller = Caller { app: g.app, kind: g.kind, person: who.user.clone(), device: g.device };
        g.broker.decide_with(&Call { caller: &caller, capability: "camera.view", unit: Some(id), label: id }, &|| self.name_of(id)).map_err(|d| d.to_string())
    }

    fn file(&self) -> PathBuf {
        self.env.data.join("cameras").join("cameras.json")
    }

    pub fn specs(&self) -> Vec<Spec> {
        std::fs::read(self.file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn write_specs(&self, v: &[Spec]) -> Result<(), String> {
        let f = self.file();
        std::fs::create_dir_all(f.parent().ok_or("no folder")?).map_err(|e| format!("could not save the cameras: {e}"))?;
        let tmp = f.with_extension("json.tmp");
        {
            use std::os::unix::fs::OpenOptionsExt;
            let mut t = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp).map_err(|e| format!("could not save the cameras: {e}"))?;
            t.write_all(&serde_json::to_vec_pretty(v).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        }
        std::fs::rename(&tmp, &f).map_err(|e| format!("could not save the cameras: {e}"))
    }

    pub(crate) fn audit(&self, who: &str, ev: &str, detail: &str) {
        (self.env.audit)(who, ev, &scrub(detail));
    }

    /// The installation's data folder.
    pub fn data_dir(&self) -> PathBuf {
        self.env.data.clone()
    }

    /// The environment (the recorder, `camrec`, shares the vault, the audit sink and the file hand-over).
    pub(crate) fn env(&self) -> &Env {
        &self.env
    }

    fn streams(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<Shared>>> {
        self.streams.lock().unwrap_or_else(|e| e.into_inner())
    }

    // ------------------------------------------------------------------------------ listing

    /// The cameras this person may watch: USB cameras of this computer first, then saved cameras they own or are allowed on.
    pub fn cameras(&self, who: &Who) -> Vec<View> {
        let mut out = Vec::new();
        if who.usb_ok {
            for u in self.env.usb.list() {
                let id = format!("usb:{}", u.id);
                let (status, fps, size) = self.state_of(&id);
                out.push(View { id, name: u.name, kind: Kind::Usb, address: String::new(), user: String::new(), status, fps, size, manage: false, owner: String::new(), allowed: vec![], has_password: false });
            }
        }
        for s in self.specs() {
            if !can_view(&s, &who.user) && !who.can_manage(&s) {
                continue;
            }
            let visible = can_view(&s, &who.user);
            let (mut status, fps, size) = self.state_of(&s.id);
            if !visible {
                status = Status::Connecting; // a manager who may not watch sees the record only
            }
            let has_password = !s.secret.is_empty() && self.env.secrets.has(&s.owner, &s.secret);
            out.push(View { id: s.id.clone(), name: s.name.clone(), kind: Kind::Network, address: s.address.clone(), user: s.user.clone(), status, fps, size, manage: who.can_manage(&s), owner: s.owner.clone(), allowed: s.allowed.clone(), has_password });
        }
        out
    }

    fn state_of(&self, id: &str) -> (Status, f32, (u32, u32)) {
        match self.streams().get(id) {
            Some(s) => {
                let st = s.st();
                (st.status.clone(), st.fps, st.size)
            }
            None => (Status::Connecting, 0.0, (0, 0)),
        }
    }

    /// Whether the person may watch camera `id`; the name to show on failure is generic on purpose.
    fn watchable(&self, who: &Who, id: &str) -> Result<Option<Spec>, String> {
        if let Some(u) = id.strip_prefix("usb:") {
            if !who.usb_ok {
                return Err("your account may not use this computer's cameras".into());
            }
            if !self.env.usb.list().iter().any(|c| c.id == u) {
                return Err("that camera is not connected".into());
            }
            return Ok(None);
        }
        match self.specs().into_iter().find(|s| s.id == id) {
            Some(s) if can_view(&s, &who.user) => Ok(Some(s)),
            _ => Err("no such camera, or you are not on its list of people who may watch".into()),
        }
    }

    /// What the camera's own control channel (ONVIF, F-SDK-167) needs: the stream address (no login in it), the user name and the password
    /// from the owner's vault. Only for a network camera the person may watch; never logged, never shown.
    pub fn control_login(&self, who: &Who, id: &str) -> Result<(String, String, Zeroizing<String>), String> {
        let v = self.resolve(who, id)?;
        let s = self.specs().into_iter().find(|s| s.id == v.id).ok_or("this camera has no control channel")?;
        let pw = if s.secret.is_empty() { Zeroizing::new(String::new()) } else { self.env.secrets.get(&s.owner, &s.secret)? };
        Ok((s.address, s.user, pw))
    }

    /// A camera by id or name among those the person may watch; a name that fits two is refused.
    pub fn resolve(&self, who: &Who, key: &str) -> Result<View, String> {
        let key = key.trim();
        let all = self.cameras(who);
        if let Some(v) = all.iter().find(|v| v.id == key) {
            return Ok(v.clone());
        }
        let hits: Vec<&View> = all.iter().filter(|v| v.name.eq_ignore_ascii_case(key)).collect();
        match hits.len() {
            1 => Ok(hits[0].clone()),
            0 => Err(format!("no camera called “{}” that you may watch (cameras_list shows them)", clean_text(key, 60))),
            _ => Err(format!("more than one camera is called “{}”; use its id", clean_text(key, 60))),
        }
    }

    // ------------------------------------------------------------------------------ viewing

    /// The newest picture of a camera. Asking starts the stream when none runs and keeps it alive for [`IDLE_STOP`].
    pub fn view(&self, who: &Who, id: &str, big: bool) -> Result<Option<Frame>, String> {
        self.view_as(who, id, big, false)
    }

    /// The same look, taken by the computer's own screen (the CAMERAS tile). It is the holder that [`Hub::release_screen`] lets go of.
    pub fn view_on_screen(&self, who: &Who, id: &str, big: bool) -> Result<Option<Frame>, String> {
        self.view_as(who, id, big, true)
    }

    fn view_as(&self, who: &Who, id: &str, big: bool, screen: bool) -> Result<Option<Frame>, String> {
        let checked = self.watchable(who, id).and_then(|spec| self.broker_allows(who, id).map(|_| spec));
        let spec = match checked {
            Ok(s) => s,
            Err(e) => {
                // the right was taken away (the camera was unplugged, the broker said no): a stream already running stops with the look
                if screen {
                    self.release_screen_where(|i| i == id);
                }
                return Err(e);
            }
        };
        let sh = self.stream_for(id, spec, big);
        sh.st().viewed = Some(Instant::now());
        let mut st = sh.st();
        st.touched = Instant::now();
        if screen {
            st.screen_at = Some(Instant::now());
        } else {
            st.other_at = Some(Instant::now());
        }
        st.want_big = big;
        let f = if big { st.big.clone().or_else(|| st.small.clone()) } else { st.small.clone() };
        drop(st);
        let mut lv = self.last_view.lock().unwrap_or_else(|e| e.into_inner());
        let key = (who.user.clone(), id.to_string());
        if lv.get(&key).is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
            lv.insert(key, Instant::now());
            let name = self.name_of(id);
            self.audit(&who.user, "camera.view", &name);
            crate::camrec::log_event(&self.env.data, id, &who.user, "live.view", "", true);
        }
        Ok(f)
    }

    /// The newest picture at the size the camera sends it (no shrink: [`Hub::view`] caps a big picture at [`BIG_W`], which halves a 1600-wide
    /// side-by-side frame), with the privacy masks for stored pictures applied. The same rights and the same stream as [`Hub::view`]; the
    /// decoded picture is kept until a newer one arrives. `seq` counts the camera's pictures.
    pub fn view_full(&self, who: &Who, id: &str) -> Result<Option<Frame>, String> {
        if self.view(who, id, true)?.is_none() {
            return Ok(None);
        }
        let Some(sh) = self.streams().get(id).cloned() else { return Ok(None) };
        let (n, pic) = {
            let st = sh.st();
            if let Some((k, f)) = st.full.as_ref().filter(|(k, _)| *k == st.pictures) {
                let _ = k;
                return Ok(Some(f.clone()));
            }
            (st.pictures, st.latest.clone())
        };
        let Some(pic) = pic else { return Ok(None) };
        let Some((w, h, mut rgba)) = convert(&pic, u32::MAX) else { return Err("the camera's picture could not be read".into()) };
        crate::camdetect::mask_rgba_for_storage(&self.env.data, id, w, h, &mut rgba)?;
        let f = Frame { seq: n, width: w, height: h, rgba: Arc::new(rgba) };
        sh.st().full = Some((n, f.clone()));
        Ok(Some(f))
    }

    /// The newest small picture as a JPEG for a viewer that is not on this screen (a connected client, `clientmedia::HubFeed`): `None` while no
    /// picture newer than `after` exists. It looks through [`Hub::view`], so the one capture the hub runs is shared with every other viewer
    /// (the machine's own view keeps going), the broker decides and the viewer counts as watching.
    pub fn view_jpeg(&self, who: &Who, id: &str, after: u64) -> Result<Option<(u64, Vec<u8>)>, String> {
        let Some(f) = self.view(who, id, false)? else { return Ok(None) };
        if f.seq <= after {
            return Ok(None);
        }
        let jpeg = (self.env.encode)(f.width, f.height, &f.rgba);
        if jpeg.len() < 4 {
            return Err("the picture could not be encoded".into());
        }
        Ok(Some((f.seq, jpeg)))
    }

    /// The sound a camera with a microphone has sent since the last call (G.711 decoded: 16-bit mono samples and their rate): `None` while
    /// there is none. The person must be allowed to watch the camera and the broker must say yes, as for a picture; asking keeps the stream
    /// alive and counts as listening. One listener drains it. Nothing is kept beyond two seconds and nothing is written anywhere.
    pub fn listen(&self, who: &Who, id: &str) -> Result<Option<Sound>, String> {
        let spec = self.watchable(who, id).and_then(|spec| self.broker_allows(who, id).map(|_| spec))?;
        let sh = self.stream_for(id, spec, false);
        let mut st = sh.st();
        st.touched = Instant::now();
        st.other_at = Some(Instant::now());
        if st.sound.is_empty() {
            return Ok(None);
        }
        let rate = st.sound_rate;
        let pcm = std::mem::take(&mut st.sound);
        drop(st);
        let mut lv = self.last_view.lock().unwrap_or_else(|e| e.into_inner());
        let key = (who.user.clone(), format!("listen:{id}"));
        if lv.get(&key).is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
            lv.insert(key, Instant::now());
            let name = self.name_of(id);
            self.audit(&who.user, "camera.listen", &name);
        }
        Ok(Some(Sound { rate, pcm }))
    }

    fn stream_for(&self, id: &str, spec: Option<Spec>, big: bool) -> Arc<Shared> {
        let mut m = self.streams();
        m.retain(|_, s| !s.stop.load(Ordering::SeqCst));
        match m.get(id) {
            Some(s) => s.clone(),
            None => {
                let s = Arc::new(Shared {
                    st: Mutex::new(St { status: Status::Connecting, seq: 0, small: None, big: None, latest: None, full: None, fps: 0.0, size: (0, 0), touched: Instant::now(), pictures: 0, want_big: big, last_small: None, last_big: None, viewed: None, screen_at: None, other_at: None, sound: Vec::new(), sound_rate: 0 }),
                    stop: AtomicBool::new(false),
                });
                m.insert(id.to_string(), s.clone());
                let (sh2, env) = (s.clone(), self.stream_env());
                let id2 = id.to_string();
                std::thread::spawn(move || run_stream(sh2, env, id2, spec));
                s
            }
        }
    }

    /// A program on this machine (`app`: its name, shown to a client that is told it lost the camera) takes camera `id` for itself. The
    /// person must be allowed to use it; an exclusive hold pushes remote clients out (they find out within a second), a shared one only
    /// shows who is looking. The hold ends when the returned value is dropped.
    pub fn hold_local(&self, who: &Who, id: &str, app: &str, exclusive: bool) -> Result<crate::clientmedia::LocalHold, String> {
        self.watchable(who, id)?;
        crate::clientmedia::leases().hold_local(id, app, exclusive)
    }

    /// Keep a network camera's stream going without a person looking (the motion watcher, the recorder's neighbour). It does not count
    /// as being watched, writes no log line, and never starts a USB camera.
    pub fn keep_alive(&self, id: &str) -> Result<(), String> {
        if id.starts_with("usb:") {
            return Err("this computer's own camera is never kept running in the background".into());
        }
        let spec = self.specs().into_iter().find(|s| s.id == id).ok_or("no such camera")?;
        let sh = self.stream_for(id, Some(spec), false);
        sh.st().touched = Instant::now();
        Ok(())
    }

    /// Whether a person asked for this camera's picture within the idle time (it is on a screen).
    pub fn viewed_recently(&self, id: &str) -> bool {
        self.streams().get(id).is_some_and(|s| s.st().viewed.is_some_and(|t| t.elapsed() <= self.env.idle))
    }

    /// Whether the camera's stream is up and delivering pictures right now.
    pub fn is_live(&self, id: &str) -> bool {
        self.streams().get(id).is_some_and(|s| s.st().status == Status::Live || s.st().status == Status::Dark(DARK_MESSAGE.into()))
    }

    /// Install the one picture tap (motion watching).
    pub fn set_tap(&self, tap: Arc<dyn FrameTap>) {
        *self.tap.lock().unwrap_or_else(|e| e.into_inner()) = Some(tap);
    }

    fn name_of(&self, id: &str) -> String {
        if let Some(u) = id.strip_prefix("usb:") {
            return self.env.usb.list().into_iter().find(|c| c.id == u).map(|c| c.name).unwrap_or_else(|| id.to_string());
        }
        self.specs().into_iter().find(|s| s.id == id).map(|s| s.name).unwrap_or_else(|| id.to_string())
    }

    /// The recorder's connections the live view may use instead of opening a second one ([`crate::camshare`]).
    pub fn share(&self) -> &Arc<crate::camshare::Share> {
        &self.share
    }

    fn stream_env(&self) -> StreamEnv {
        StreamEnv { share: self.share.clone(), secrets: self.env.secrets.clone(), usb: self.env.usb.clone(), h264: self.env.h264.clone(), backoff_ms: self.env.backoff_ms, idle: self.env.idle, tap: self.tap.clone(), data: self.env.data.clone(), now: self.now.clone() }
    }

    /// Stop every stream now (sign-out, shutdown, tests).
    pub fn stop_all(&self) {
        for (_, s) in self.streams().drain() {
            s.stop.store(true, Ordering::SeqCst);
        }
    }

    /// Stop the streams of this computer's own cameras now (the person left the tile); each thread drops its device within a tick, so the
    /// light goes off. A stream another holder (a client, the assistant) looked at within the idle time keeps running for that holder.
    pub fn release_usb(&self) {
        self.release_screen_where(|_| true);
    }

    /// The screen shows only the cameras in `shown` now (a page, a layout or a view without the others): the computer's own cameras not
    /// in the list are let go of at once, as in [`Hub::release_usb`].
    pub fn release_screen_except(&self, shown: &[String]) {
        self.release_screen_where(|id| !shown.iter().any(|s| s == id));
    }

    fn release_screen_where(&self, pick: impl Fn(&str) -> bool) {
        let idle = self.env.idle;
        let mut m = self.streams();
        m.retain(|id, s| {
            if !id.starts_with("usb:") || !pick(id) {
                return true;
            }
            let mut st = s.st();
            st.screen_at = None;
            match st.other_at.filter(|t| t.elapsed() < idle) {
                // another holder still looks: the stream stays, alive for that holder's look only
                Some(t) => {
                    st.touched = t;
                    true
                }
                None => {
                    drop(st);
                    s.stop.store(true, Ordering::SeqCst);
                    false
                }
            }
        });
    }

    pub fn running(&self) -> usize {
        self.streams().values().filter(|s| !s.stop.load(Ordering::SeqCst)).count()
    }

    // ------------------------------------------------------------------------------ series (F-STEREO-08)

    fn series_map(&self) -> std::sync::MutexGuard<'_, HashMap<String, SeriesRun>> {
        self.series.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The camera and the line the screen shows while a series runs for this person, like `Picture 7 of 25 - move the board`.
    pub fn series_state(&self, user: &str) -> Option<(String, String)> {
        self.series_map().get(user).map(|r| (r.camera.clone(), r.line.clone()))
    }

    /// The line only; `None` when no series runs.
    pub fn series_line(&self, user: &str) -> Option<String> {
        self.series_state(user).map(|(_, l)| l)
    }

    /// Stop the person's running series after the picture being waited for; true when one was running.
    pub fn series_cancel(&self, user: &str) -> bool {
        self.series_map().get_mut(user).map(|r| r.cancel = true).is_some()
    }

    /// Save `count` full-size pictures of one camera, one after another, into a NEW folder `stereo-calibration-DATE` of the person's
    /// Pictures, named `stereo-001.jpg` ... Each picture is one that arrived AFTER the pause (so the board has moved), saved exactly as
    /// the camera sent it: no shrink, no mirror; the privacy masks the person asked for are applied as for a snapshot. `wait` is the
    /// pause (a test gives a no-wait one). The approval is the caller's: ONE card for the whole series.
    pub fn snapshot_series(&self, who: &Who, id: &str, count: usize, pause: Duration, wait: &dyn Fn(Duration)) -> Result<SeriesDone, String> {
        let name = self.name_of(id);
        let r = self.series_inner(who, id, count, pause, wait);
        match &r {
            Ok(d) => self.audit(&who.user, "camera.series", &format!("{name}: {} of {} pictures in {}{}", d.saved, d.total, d.folder.display(), if d.stopped { " (stopped)" } else { "" })),
            Err(e) => self.audit(&who.user, "camera.series", &format!("{name}: failed: {e}")),
        }
        r
    }

    fn series_inner(&self, who: &Who, id: &str, count: usize, pause: Duration, wait: &dyn Fn(Duration)) -> Result<SeriesDone, String> {
        if count == 0 || count > SERIES_MAX {
            return Err(format!("a series is 1 to {SERIES_MAX} pictures"));
        }
        self.watchable(who, id)?;
        self.broker_allows(who, id)?;
        let pictures = who.home.join("Pictures");
        if !(who.may_write)(&pictures) {
            return Err(format!("your account may not save in {}", pictures.display()));
        }
        std::fs::create_dir_all(&pictures).map_err(|e| format!("could not make {}: {e}", pictures.display()))?;
        // a folder of its own, never an old one: the date, and a number when the day already has a series
        let day = crate::clock::format(&crate::clock::Zone::system_with(None), crate::clock::now_unix(), "%Y%m%d");
        let mut folder = pictures.join(format!("stereo-calibration-{day}"));
        let mut n = 2;
        loop {
            match std::fs::create_dir(&folder) {
                Ok(()) => break,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 1000 => {
                    folder = pictures.join(format!("stereo-calibration-{day}-{n}"));
                    n += 1;
                }
                Err(e) => return Err(format!("could not make the folder {}: {e}", folder.display())),
            }
        }
        {
            let mut m = self.series_map();
            if m.contains_key(&who.user) {
                let _ = std::fs::remove_dir(&folder);
                return Err("a series of pictures is already running; stop it or wait for it".into());
            }
            m.insert(who.user.clone(), SeriesRun { camera: id.to_string(), line: String::new(), cancel: false });
        }
        // the run is cleared on every way out
        struct Clear<'a>(&'a Hub, String);
        impl Drop for Clear<'_> {
            fn drop(&mut self) {
                self.0.series_map().remove(&self.1);
            }
        }
        let _clear = Clear(self, who.user.clone());
        let mut saved = 0;
        let fail = |saved: usize, why: String| -> String {
            if saved > 0 { format!("{why}; the {saved} picture(s) already saved are in {}", folder.display()) } else { why }
        };
        for k in 1..=count {
            if let Some(r) = self.series_map().get_mut(&who.user) {
                r.line = format!("Picture {k} of {count} - move the board");
            }
            // keep the camera open through the pause (a camera nobody looks at closes by itself)
            self.view(who, id, false).map_err(|e| fail(saved, e))?;
            wait(pause);
            if self.series_map().get(&who.user).is_some_and(|r| r.cancel) {
                return Ok(SeriesDone { folder, saved, total: count, stopped: true });
            }
            // the picture must be one that came AFTER the pause: wait for a picture newer than the one on hand now
            self.view(who, id, false).map_err(|e| fail(saved, e))?;
            self.broker_allows(who, id).map_err(|e| fail(saved, e))?;
            let latest = || self.streams().get(id).and_then(|s| s.st().latest.clone());
            let before = latest();
            let t = Instant::now();
            let pic = loop {
                match latest() {
                    Some(p) if before.as_ref().is_none_or(|b| !Arc::ptr_eq(b, &p)) => break p,
                    _ => {}
                }
                if t.elapsed() > Duration::from_secs(5) {
                    return Err(fail(saved, "no new picture came from the camera in 5 seconds".into()));
                }
                std::thread::sleep(Duration::from_millis(10));
            };
            let bytes = self.picture_bytes(id, &pic).map_err(|e| fail(saved, e))?;
            let path = folder.join(format!("stereo-{k:03}.jpg"));
            {
                use std::os::unix::fs::OpenOptionsExt;
                let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o644).open(&path).map_err(|e| fail(saved, format!("could not save the picture: {e}")))?;
                f.write_all(&bytes).map_err(|e| fail(saved, format!("could not save the picture: {e}")))?;
            }
            (self.env.after_save)(&path);
            saved += 1;
        }
        Ok(SeriesDone { folder, saved, total: count, stopped: false })
    }

    /// The bytes of a picture for storage: the camera's own JPEG as it came (or the picture encoded once), with the privacy masks the person
    /// asked to apply to stored pictures black; a picture that cannot be masked is not saved.
    fn picture_bytes(&self, id: &str, pic: &Picture) -> Result<Vec<u8>, String> {
        let bytes = match pic {
            Picture::Jpeg(j) => crate::camdetect::mask_jpeg_for_storage(&self.env.data, id, j.clone(), &*self.env.encode)?,
            Picture::Rgba { width, height, data } => {
                let mut d = data.clone();
                crate::camdetect::mask_rgba_for_storage(&self.env.data, id, *width, *height, &mut d)?;
                (self.env.encode)(*width, *height, &d)
            }
        };
        if bytes.len() < 4 {
            return Err("the picture could not be encoded".into());
        }
        Ok(bytes)
    }

    // ------------------------------------------------------------------------------ snapshot

    /// Save the newest picture as a JPEG in the person's Pictures. One click, one file; the caller shows the indicator.
    pub fn snapshot(&self, who: &Who, id: &str) -> Result<PathBuf, String> {
        let r = self.snapshot_inner(who, id);
        // the camera's own log (shown to its owner) records the outcome, whoever asked
        if self.specs().iter().any(|s| s.id == id) {
            match &r {
                Ok(p) => crate::camrec::log_event(&self.env.data, id, &who.user, "live.snapshot", &p.display().to_string(), true),
                Err(e) => crate::camrec::log_event(&self.env.data, id, &who.user, "live.snapshot", e, false),
            }
        }
        r
    }

    fn snapshot_inner(&self, who: &Who, id: &str) -> Result<PathBuf, String> {
        self.watchable(who, id)?;
        self.broker_allows(who, id)?;
        let pic = {
            let m = self.streams();
            m.get(id).and_then(|s| s.st().latest.clone())
        };
        let Some(pic) = pic else { return Err("this camera has not shown a picture yet; wait until it is live".into()) };
        let bytes = self.picture_bytes(id, &pic)?;
        let dir = who.home.join("Pictures");
        if !(who.may_write)(&dir) {
            return Err(format!("your account may not save in {}", dir.display()));
        }
        std::fs::create_dir_all(&dir).map_err(|e| format!("could not make {}: {e}", dir.display()))?;
        let name = slug(&self.name_of(id));
        let stamp = crate::clock::format(&crate::clock::Zone::system_with(None), crate::clock::now_unix(), "%Y%m%d-%H%M%S");
        let stem = format!("camera-{}-{stamp}", if name.is_empty() { "view" } else { &name });
        let mut path = dir.join(format!("{stem}.jpg"));
        for n in 2..1000 {
            if !path.exists() {
                break;
            }
            path = dir.join(format!("{stem}-{n}.jpg"));
        }
        {
            use std::os::unix::fs::OpenOptionsExt;
            let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o644).open(&path).map_err(|e| format!("could not save the snapshot: {e}"))?;
            f.write_all(&bytes).map_err(|e| format!("could not save the snapshot: {e}"))?;
        }
        (self.env.after_save)(&path);
        self.audit(&who.user, "camera.snapshot", &format!("{} -> {}", self.name_of(id), path.display()));
        Ok(path)
    }

    // ------------------------------------------------------------------------------ saving

    pub fn people(&self, who: &Who) -> Vec<String> {
        let mut p = (self.env.people)();
        p.retain(|n| *n != who.user);
        p.sort();
        p
    }

    /// Add (`replacing: None`) or change a network camera. `password`: `None` keeps what is stored, `Some("")` removes it, `Some(text)`
    /// stores it in the owner's vault (only the owner can; an administrator can change the list of people). Returns the id.
    pub fn save(&self, who: &Who, replacing: Option<&str>, new: &NewSpec, password: Option<&str>) -> Result<String, String> {
        let name = clean_text(&new.name, 40);
        if name.is_empty() {
            return Err("give the camera a name".into());
        }
        let mut url = rtsp::url::parse_any(&new.address).map_err(|e| scrub(&e))?;
        // credentials typed into the address are moved out of it
        let mut password = password.map(str::to_string);
        if let Some(p) = url.password.take() {
            if password.is_none() {
                password = Some(p);
            }
        }
        let mut user = clean_text(&new.user, 80);
        if let Some(u) = url.user.take() {
            if user.is_empty() {
                user = u;
            }
        }
        let address = url.display();
        let mut all = self.specs();
        let existing = match replacing {
            Some(id) => Some(all.iter().position(|s| s.id == id).ok_or("that camera no longer exists")?),
            None => None,
        };
        if let Some(i) = existing {
            if !who.can_manage(&all[i]) {
                return Err("only the person who added the camera, or an administrator, can change it".into());
            }
        } else if all.len() >= MAX_CAMERAS {
            return Err(format!("at most {MAX_CAMERAS} cameras"));
        }
        let owner = existing.map(|i| all[i].owner.clone()).unwrap_or_else(|| who.user.clone());
        if all.iter().enumerate().any(|(i, s)| s.owner == owner && s.name.eq_ignore_ascii_case(&name) && Some(i) != existing) {
            return Err(format!("a camera called “{name}” already exists"));
        }
        let people = (self.env.people)();
        let mut allowed: Vec<String> = Vec::new();
        for a in new.allowed.iter().map(|a| a.trim().to_string()).filter(|a| !a.is_empty()) {
            if a == owner {
                continue;
            }
            if !people.contains(&a) {
                return Err(format!("there is no account called “{}”", clean_text(&a, 40)));
            }
            if !allowed.contains(&a) {
                allowed.push(a);
            }
        }
        if allowed.len() > MAX_PEOPLE {
            return Err(format!("at most {MAX_PEOPLE} people"));
        }
        let id = match existing {
            Some(i) => all[i].id.clone(),
            None => {
                let seed = format!("{name}{}{}", crate::clock::now_unix(), all.len());
                let h = rtsp::hash::md5_hex(seed.as_bytes());
                format!("{}-{}", if slug(&name).is_empty() { "cam".to_string() } else { slug(&name) }, &h[..6])
            }
        };
        let mut secret = existing.map(|i| all[i].secret.clone()).unwrap_or_default();
        match password.as_deref() {
            None => {}
            Some("") => {
                if !secret.is_empty() {
                    if who.user != owner {
                        return Err("only the person who added the camera can remove its password".into());
                    }
                    let _ = self.env.secrets.delete(&owner, &secret);
                    secret.clear();
                }
            }
            Some(p) => {
                if who.user != owner {
                    return Err("only the person who added the camera can change its password".into());
                }
                if secret.is_empty() {
                    secret = format!("cam.{id}");
                }
                self.env.secrets.set(&owner, &secret, p)?;
            }
        }
        let spec = Spec { id: id.clone(), name: name.clone(), address: address.clone(), user, owner, allowed, secret };
        let changed_stream = existing.is_some_and(|i| all[i].address != spec.address || all[i].user != spec.user || password.is_some());
        match existing {
            Some(i) => all[i] = spec,
            None => all.push(spec),
        }
        self.write_specs(&all)?;
        if changed_stream {
            if let Some(s) = self.streams().remove(&id) {
                s.stop.store(true, Ordering::SeqCst);
            }
        }
        self.audit(&who.user, if existing.is_some() { "camera.edit" } else { "camera.add" }, &format!("{name} {address}"));
        Ok(id)
    }

    /// Record the vault entry a person's masked form stored the password under (the assistant's `cameras_add` route).
    pub fn set_secret_name(&self, who: &Who, id: &str, vault_name: &str) -> Result<(), String> {
        let mut all = self.specs();
        let s = all.iter_mut().find(|s| s.id == id).ok_or("that camera no longer exists")?;
        if s.owner != who.user {
            return Err("only the person who added the camera can set its password".into());
        }
        s.secret = vault_name.to_string();
        self.write_specs(&all)?;
        if let Some(st) = self.streams().remove(id) {
            st.stop.store(true, Ordering::SeqCst);
        }
        Ok(())
    }

    pub fn remove(&self, who: &Who, id: &str) -> Result<(), String> {
        let mut all = self.specs();
        let i = all.iter().position(|s| s.id == id).ok_or("no such camera")?;
        if !who.can_manage(&all[i]) {
            return Err("only the person who added the camera, or an administrator, can remove it".into());
        }
        let s = all.remove(i);
        self.write_specs(&all)?;
        if !s.secret.is_empty() {
            let _ = self.env.secrets.delete(&s.owner, &s.secret);
        }
        if let Some(st) = self.streams().remove(id) {
            st.stop.store(true, Ordering::SeqCst);
        }
        self.audit(&who.user, "camera.remove", &format!("{} {}", s.name, s.address));
        Ok(())
    }
}

// ------------------------------------------------------------------------------------------------ streams

struct StreamEnv {
    share: Arc<crate::camshare::Share>,
    secrets: Arc<dyn CamSecrets>,
    usb: Arc<dyn UsbProvider>,
    h264: Arc<dyn H264Support>,
    backoff_ms: u64,
    idle: Duration,
    tap: TapSlot,
    data: PathBuf,
    now: Clock,
}

pub(crate) fn tcp(host: &str, port: u16) -> Result<std::net::TcpStream, FeedErr> {
    use std::net::ToSocketAddrs;
    let addrs: Vec<_> = (host, port).to_socket_addrs().map_err(|_| FeedErr::Lost(format!("cannot find {host}")))?.collect();
    let mut last = String::from("no address");
    for a in addrs.into_iter().take(4) {
        match std::net::TcpStream::connect_timeout(&a, Duration::from_secs(5)) {
            Ok(s) => {
                let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
                let _ = s.set_write_timeout(Some(Duration::from_secs(5)));
                let _ = s.set_nodelay(true);
                return Ok(s);
            }
            Err(e) => last = e.to_string(),
        }
    }
    Err(FeedErr::Lost(format!("cannot reach {host}:{port}: {last}")))
}

pub(crate) fn map_err(e: rtsp::Error) -> FeedErr {
    match e {
        rtsp::Error::Timeout => FeedErr::Timeout,
        rtsp::Error::Auth(m) => FeedErr::Auth(m),
        rtsp::Error::Unsupported(m) => FeedErr::Lost(scrub(&m)),
        e => FeedErr::Lost(scrub(&e.to_string())),
    }
}

struct RtspFeed<T: std::io::Read + std::io::Write + Send> {
    client: rtsp::client::Client<T>,
    dec: Option<Box<dyn H264Decoder>>,
    /// The camera's sound since the last [`Feed::take_sound`], at most [`SOUND_KEEP_SECS`] seconds (the oldest goes): G.711 decoded in-house,
    /// AAC through the add-on.
    sound: Vec<i16>,
    /// The rate of `sound` (an AAC track is decoded at the rate of the program's output).
    sound_rate: u32,
    /// The AAC track's decoder, when the camera's sound is AAC and the add-on is installed.
    aac: Option<crate::camdecode::AacTrack>,
}

/// The feed of an open RTSP client: the video decoder the camera's codec needs (the add-on's, or the person is told) and the AAC sound's
/// decoder when there is one. A missing add-on stops a camera whose VIDEO needs it; its sound alone is only left unplayed.
fn rtsp_feed<T: std::io::Read + std::io::Write + Send>(env: &StreamEnv, client: rtsp::client::Client<T>) -> Result<RtspFeed<T>, FeedErr> {
    use crate::camdecode::VideoKind;
    let kind = match &client.codec {
        rtsp::sdp::Codec::H264 { .. } => Some(VideoKind::H264),
        rtsp::sdp::Codec::H265 { .. } => Some(VideoKind::H265),
        _ => None,
    };
    let dec = match kind {
        Some(k) => Some(env.h264.video_decoder(k).ok_or_else(|| FeedErr::Addon(env.h264.hint_for(k)))?),
        None => None,
    };
    let aac = match client.audio.as_ref().map(|a| &a.codec) {
        Some(rtsp::sdp::AudioCodec::Aac { config, .. }) => env.h264.aac_decoder().and_then(|d| crate::camdecode::AacTrack::new(config, d).ok()),
        _ => None,
    };
    Ok(RtspFeed { client, dec, sound: Vec::new(), sound_rate: 0, aac })
}

/// How much of a camera's sound waits for the listener.
const SOUND_KEEP_SECS: usize = 2;

impl<T: std::io::Read + std::io::Write + Send> Feed for RtspFeed<T> {
    fn take_sound(&mut self) -> Option<Sound> {
        let rate = if self.sound_rate > 0 { self.sound_rate } else { self.client.audio.as_ref()?.clock };
        (!self.sound.is_empty()).then(|| Sound { rate, pcm: std::mem::take(&mut self.sound) })
    }

    fn next(&mut self) -> Result<Picture, FeedErr> {
        loop {
            match self.client.next_media().map_err(map_err)? {
                rtsp::client::Media::Jpeg(j) => return Ok(Picture::Jpeg(j)),
                // G.711 sound is decoded and kept for a listener ([`Feed::take_sound`]); AAC is not decoded here; H.265 needs a decoder this image does not have
                rtsp::client::Media::Audio(f) => {
                    if let Some(a) = &self.client.audio {
                        let (rate, pcm) = if let Some(t) = self.aac.as_mut() {
                            // AAC through the add-on: a decoder that stops ends the camera's sound, not its picture
                            match t.push(&f.data) {
                                Ok(Some((r, p))) => (r as usize, Some(p)),
                                Ok(None) => (0, None),
                                Err(_) => {
                                    self.aac = None;
                                    (0, None)
                                }
                            }
                        } else {
                            ((a.clock as usize).max(1), rtsp::g711::decode(&a.codec, &f.data))
                        };
                        if let Some(pcm) = pcm {
                            if self.sound_rate != 0 && self.sound_rate as usize != rate {
                                self.sound.clear();
                            }
                            self.sound_rate = if matches!(a.codec, rtsp::sdp::AudioCodec::Aac { .. }) { rate as u32 } else { 0 };
                            self.sound.extend(pcm);
                            let over = self.sound.len().saturating_sub(rate.max(1) * SOUND_KEEP_SECS);
                            self.sound.drain(..over);
                        }
                    }
                }
                rtsp::client::Media::H264(au) | rtsp::client::Media::H265(au) => {
                    let d = self.dec.as_mut().ok_or_else(|| FeedErr::Addon(String::new()))?;
                    if let Some((w, h, rgba)) = d.decode(&au).map_err(|e| FeedErr::Lost(scrub(&e)))? {
                        return Ok(Picture::Rgba { width: w, height: h, data: rgba });
                    }
                }
            }
        }
    }
}

struct HttpFeed<T: std::io::Read + std::io::Write + Send> {
    h: rtsp::httpmjpeg::HttpMjpeg<T>,
    last: Option<Instant>,
}

impl<T: std::io::Read + std::io::Write + Send> Feed for HttpFeed<T> {
    fn next(&mut self) -> Result<Picture, FeedErr> {
        if self.h.is_snapshot() {
            // a snapshot address is asked again for each picture; not faster than twice a second
            if let Some(t) = self.last {
                let gap = Duration::from_millis(500);
                if t.elapsed() < gap {
                    std::thread::sleep(gap - t.elapsed());
                }
            }
            self.last = Some(Instant::now());
        }
        self.h.next_jpeg().map(Picture::Jpeg).map_err(map_err)
    }
}

/// The live view reading the recorder's connection (F-CAM-19).
struct SharedFeed {
    v: Box<dyn crate::camrec::RecFeed>,
    dec: Option<Box<dyn H264Decoder>>,
}

impl Feed for SharedFeed {
    fn next(&mut self) -> Result<Picture, FeedErr> {
        loop {
            match self.v.next()? {
                crate::camrec::Unit::Jpeg(j) => return Ok(Picture::Jpeg(j)),
                crate::camrec::Unit::H264 { annex_b, .. } => {
                    let d = self.dec.as_mut().ok_or_else(|| FeedErr::Addon(String::new()))?;
                    let au = rtsp::rtp::AccessUnit { nals: crate::camshare::nals_from_annex_b(&annex_b), timestamp: 0 };
                    if let Some((w, h, rgba)) = d.decode(&au).map_err(|e| FeedErr::Lost(scrub(&e)))? {
                        return Ok(Picture::Rgba { width: w, height: h, data: rgba });
                    }
                }
            }
        }
    }
}

fn connect(env: &StreamEnv, id: &str, spec: Option<&Spec>) -> Result<Box<dyn Feed>, FeedErr> {
    if let Some(u) = id.strip_prefix("usb:") {
        return env.usb.open(u);
    }
    let spec = spec.ok_or_else(|| FeedErr::Lost("the camera was removed".into()))?;
    // the recorder already holds the connection: look through it (a camera that allows one connection cannot be opened twice)
    if let Some(v) = env.share.subscribe(id) {
        let dec = if v.kind == crate::camrec_format::RecKind::H264 { Some(env.h264.decoder().ok_or_else(|| FeedErr::Addon(env.h264.hint()))?) } else { None };
        return Ok(Box::new(SharedFeed { v: Box::new(v), dec }));
    }
    // a recorder wants this camera and nobody holds it: open the connection through the recorder's own reader and keep it in the table, so
    // the recorder looks through this live view's connection instead of opening a second one (the other direction of F-CAM-19)
    if env.share.is_wanted(id) && rtsp::url::parse_any(&spec.address).is_ok() {
        if let Ok(raw) = crate::camrec::NetSource(env.secrets.clone()).open_at(spec, &env.data) {
            let kind = raw.kind();
            let dec = if kind == crate::camrec_format::RecKind::H264 { Some(env.h264.decoder().ok_or_else(|| FeedErr::Addon(env.h264.hint()))?) } else { None };
            let feed = env.share.tee(id, raw);
            return Ok(Box::new(SharedFeed { v: Box::new(crate::camshare::ParamsFirst::new(feed)), dec }));
        }
    }
    let url = rtsp::url::parse_any(&spec.address).map_err(|e| FeedErr::Lost(scrub(&e)))?;
    let creds = if spec.secret.is_empty() {
        if spec.user.is_empty() { None } else { Some((spec.user.clone(), String::new())) }
    } else {
        let pw = env.secrets.get(&spec.owner, &spec.secret).map_err(|e| FeedErr::Auth(format!("{e}. The owner signs in so the vault opens, or enters the password again.")))?;
        Some((spec.user.clone(), pw.to_string()))
    };
    match url.scheme {
        // encrypted: the certificate is judged first (the person's trust choice), the sign-in is sent only after that
        rtsp::url::Scheme::Rtsps => {
            let t = crate::camtls::connect_for(&env.data, id, &url.host, url.port).map_err(FeedErr::Lost)?;
            let client = rtsp::client::Client::open_with(t, &url, creds, None).map_err(map_err)?;
            Ok(Box::new(rtsp_feed(env, client)?))
        }
        rtsp::url::Scheme::Https => {
            let (host, port, data, cid) = (url.host.clone(), url.port, env.data.clone(), id.to_string());
            let h = rtsp::httpmjpeg::HttpMjpeg::open(Box::new(move || crate::camtls::connect_for(&data, &cid, &host, port).map_err(rtsp::Error::Io)), &url, creds).map_err(map_err)?;
            Ok(Box::new(HttpFeed { h, last: None }))
        }
        rtsp::url::Scheme::Rtsp => {
            let t = tcp(&url.host, url.port)?;
            // a camera that refuses video over the same connection is asked for UDP, from the address the connection runs to
            let peer = t.peer_addr().ok().map(|a| a.ip());
            let client = rtsp::client::Client::open_with(t, &url, creds, peer).map_err(map_err)?;
            Ok(Box::new(rtsp_feed(env, client)?))
        }
        rtsp::url::Scheme::Http => {
            let (host, port) = (url.host.clone(), url.port);
            let h = rtsp::httpmjpeg::HttpMjpeg::open(Box::new(move || tcp(&host, port).map_err(|e| rtsp::Error::Io(format!("{e:?}")))), &url, creds).map_err(map_err)?;
            Ok(Box::new(HttpFeed { h, last: None }))
        }
    }
}

fn sleep_unless_stopped(sh: &Shared, idle: Duration, total: Duration) {
    let end = Instant::now() + total;
    while Instant::now() < end {
        if sh.stop.load(Ordering::SeqCst) || sh.st().touched.elapsed() > idle {
            return;
        }
        std::thread::sleep(Duration::from_millis(50).min(end.saturating_duration_since(Instant::now())));
    }
}

/// What the tile says when the picture stays black. A question, because a genuinely dark room looks the same.
pub const DARK_MESSAGE: &str = "The picture is black. Is the camera covered or the privacy shutter closed?";
/// A picture counts as black when nearly every sampled pixel is darker than this brightness (0-255) ...
const DARK_LEVEL: u32 = 12;
/// ... and it must stay that way, picture after picture, for this long before the message appears.
pub const DARK_AFTER: Duration = Duration::from_secs(6);

/// Whether a straight RGBA picture is black or near-uniform dark: about 99 in 100 sampled pixels are below [`DARK_LEVEL`].
/// A dim room still shows some noise or light above that level, so it does not count.
pub(crate) fn is_black(rgba: &[u8]) -> bool {
    let px = rgba.len() / 4;
    if px == 0 {
        return false;
    }
    let step = (px / 1500).max(1);
    let (mut seen, mut dim) = (0u32, 0u32);
    for i in (0..px).step_by(step) {
        let p = &rgba[i * 4..i * 4 + 3];
        let y = (p[0] as u32 * 54 + p[1] as u32 * 183 + p[2] as u32 * 19) >> 8;
        seen += 1;
        if y < DARK_LEVEL {
            dim += 1;
        }
    }
    dim * 100 >= seen * 99
}

/// Tells whether pictures have been black for [`DARK_AFTER`] without a break; one lit picture resets it.
#[derive(Default)]
pub(crate) struct DarkWatch {
    since: Option<Instant>,
}

impl DarkWatch {
    pub(crate) fn observe(&mut self, now: Instant, rgba: &[u8]) -> bool {
        if !is_black(rgba) {
            self.since = None;
            return false;
        }
        let t = *self.since.get_or_insert(now);
        now.duration_since(t) >= DARK_AFTER
    }
}

fn set_status(sh: &Shared, s: Status) {
    sh.st().status = s;
}

fn convert(p: &Picture, max_w: u32) -> Option<(u32, u32, Vec<u8>)> {
    let (w, h, rgba) = match p {
        Picture::Jpeg(j) => {
            let b = iyakki_web::jpeg::decode(j).ok()?;
            (b.width, b.height, b.rgba)
        }
        Picture::Rgba { width, height, data } => (*width, *height, data.clone()),
    };
    Some(shrink(w, h, &rgba, max_w))
}

fn run_stream(sh: Arc<Shared>, env: StreamEnv, id: String, spec: Option<Spec>) {
    let base = Duration::from_millis(env.backoff_ms.max(10));
    let mut pause = base;
    'outer: loop {
        if sh.stop.load(Ordering::SeqCst) || sh.st().touched.elapsed() > env.idle {
            break;
        }
        set_status(&sh, Status::Connecting);
        let mut feed = match connect(&env, &id, spec.as_ref()) {
            Ok(f) => f,
            Err(e) => {
                let wait = match e {
                    FeedErr::Addon(m) => {
                        set_status(&sh, Status::NeedsAddon(m));
                        Duration::from_secs(60).max(pause)
                    }
                    FeedErr::Auth(m) => {
                        set_status(&sh, if m.contains("vault") || m.contains("needs a user name") { Status::NeedsPassword(m) } else { Status::Lost(m) });
                        pause.max(Duration::from_secs(5)).min(Duration::from_secs(30))
                    }
                    FeedErr::Busy(m) => {
                        set_status(&sh, Status::Busy(m));
                        pause
                    }
                    FeedErr::Lost(m) => {
                        set_status(&sh, Status::Lost(m));
                        pause
                    }
                    FeedErr::Timeout => {
                        set_status(&sh, Status::Lost("no answer".into()));
                        pause
                    }
                };
                sleep_unless_stopped(&sh, env.idle, wait);
                pause = (pause * 2).min(Duration::from_secs(30));
                continue;
            }
        };
        let (mut count, mut window) = (0u32, Instant::now());
        let mut dark = DarkWatch::default();
        loop {
            if sh.stop.load(Ordering::SeqCst) || sh.st().touched.elapsed() > env.idle {
                break 'outer;
            }
            match feed.next() {
                Ok(pic) => {
                    if let Some(s) = feed.take_sound() {
                        let mut st = sh.st();
                        st.sound_rate = s.rate;
                        st.sound.extend(s.pcm);
                        let over = st.sound.len().saturating_sub(s.rate.max(1) as usize * 2);
                        st.sound.drain(..over);
                    }
                    pause = base;
                    count += 1;
                    sh.st().pictures += 1;
                    let pic = Arc::new(pic);
                    let (small_due, big_due) = {
                        let mut st = sh.st();
                        st.status = Status::Live;
                        st.latest = Some(pic.clone());
                        if window.elapsed() >= Duration::from_secs(2) {
                            st.fps = count as f32 / window.elapsed().as_secs_f32();
                            count = 0;
                            window = Instant::now();
                        }
                        let now = (env.now)();
                        let due = |last: Option<Instant>, fps: u32| last.is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_millis(1000 / fps as u64));
                        (due(st.last_small, SMALL_FPS), st.want_big && due(st.last_big, BIG_FPS))
                    };
                    let mut tap_frame: Option<Frame> = None;
                    if small_due || big_due {
                        let small = convert(&pic, if big_due && !small_due { BIG_W } else { SMALL_W });
                        let big = if big_due && small_due { convert(&pic, BIG_W) } else { None };
                        let mut st = sh.st();
                        st.seq += 1;
                        let seq = st.seq;
                        let mk = |t: (u32, u32, Vec<u8>)| Frame { seq, width: t.0, height: t.1, rgba: Arc::new(t.2) };
                        if big_due {
                            let b = big.or_else(|| small.clone());
                            if let Some(b) = b {
                                st.size = (b.0, b.1);
                                st.big = Some(mk(b));
                                st.last_big = Some((env.now)());
                            }
                        }
                        if small_due {
                            if let Some(s) = small.map(|s| if big_due && s.0 > SMALL_W { shrink(s.0, s.1, &s.2, SMALL_W) } else { s }) {
                                if !big_due {
                                    st.size = (s.0, s.1);
                                }
                                st.status = if dark.observe((env.now)(), &s.2) { Status::Dark(DARK_MESSAGE.into()) } else { Status::Live };
                                let f = mk(s);
                                tap_frame = Some(f.clone());
                                st.small = Some(f);
                                st.last_small = Some((env.now)());
                            }
                        }
                    }
                    if let Some(f) = tap_frame {
                        let tap = env.tap.lock().unwrap_or_else(|e| e.into_inner()).clone();
                        if let Some(t) = tap.filter(|t| t.wants(&id)) {
                            t.frame(&id, f.width, f.height, &f.rgba);
                        }
                    }
                }
                Err(FeedErr::Timeout) => {}
                Err(FeedErr::Lost(m)) => {
                    set_status(&sh, Status::Lost(m));
                    break;
                }
                Err(FeedErr::Addon(m)) => {
                    set_status(&sh, Status::NeedsAddon(m));
                    break;
                }
                Err(FeedErr::Auth(m)) => {
                    set_status(&sh, Status::Lost(m));
                    break;
                }
                Err(FeedErr::Busy(m)) => {
                    set_status(&sh, Status::Busy(m));
                    break;
                }
            }
        }
        sleep_unless_stopped(&sh, env.idle, pause);
        pause = (pause * 2).min(Duration::from_secs(30));
    }
    // the connection (or the USB device) is released when `feed` drops
    sh.stop.store(true, Ordering::SeqCst);
}

#[cfg(test)]
#[path = "cameras_tests.rs"]
pub(crate) mod tests;
