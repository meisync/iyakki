//! Camera views an app may embed (docs/development/UI-SDK.md, "Embedding camera views"; owner request 2026-11-16).
//!
//! A camera is a privacy-sensitive device. An app (an SDK app, a WASM tile, a client) never opens one: it asks the core for a *view*, and
//! the core decides everything that matters:
//!
//! * **Who sees what.** [`Cameras::list`] names only the cameras the signed-in person may watch (the camera's owner and the people on its
//!   list; this computer's own USB cameras only for an account that may use them). A camera the person may not watch is not in the list,
//!   cannot be opened, and the refusal sentence is the same as for a camera that does not exist.
//! * **Consent.** [`Cameras::open`] starts nothing. It returns a view that waits for the person: [`CamEvent::Approval`] carries the card
//!   ("App X wants to show 2 cameras: Front door, Yard") and nothing is pulled from a camera before [`Cameras::decide`] allows it. A denied
//!   card leaves the view closed. There is no standing grant for an embedded view, with ONE exception (owner decision 2026-12-03, F-SDK-9980): on
//!   the card of the Cameras app's own view the person may choose "Allow and remember until I sign out" ([`Cameras::decide_remember`]); the core keeps
//!   that yes in its approvals store for the person and that app only, checks it at every `open`, ends it at sign-out or when the person takes it
//!   back (Settings, Apps access), and still asks for snapshots, pan/tilt/zoom, recording and every other app. The sign stays on while a view is open.
//! * **An indicator.** [`ViewState::indicator`] is true while a view is allowed, open and not hidden: the app must show it (the view
//!   component does) and the machine's own sign reports it.
//! * **Nothing is written by a view.** Frames are handed to the app and kept nowhere. A snapshot is a separate request, asks the person
//!   every time and saves one JPEG into the person's own Pictures folder (the core's rule for files), never anywhere else.
//! * **Pan, tilt and zoom** are a separate request that asks once per view and camera, and only for a source that offers them
//!   ([`CameraInfo::ptz`]).
//! * **Audit, by names only.** `cameras.open app: Front door, Yard`, `cameras.consent app allowed`, `cameras.snapshot app: Front door`,
//!   `cameras.ptz app: Front door`, `cameras.close app`. Never a frame, an address, a password or a path.
//! * **Limits** ([`MAX_CELLS`], [`MAX_VIEWS_PER_PERSON`], [`MAX_VIEWS_PER_APP`]) are the core's; a request over a limit is refused with a
//!   sentence. A hidden view pulls nothing ([`Cameras::set_visible`]).
//!
//! Frames come as RGBA or as a complete JPEG ([`FrameFormat`]), newest only: [`Cameras::frame`] gives the latest picture newer than the
//! sequence number the caller has, or `None`. Nothing queues, so a slow viewer sees fewer frames and never old ones.
//!
//! Motion events and the zones of the person's own motion detector are read-only: [`Cameras::overlay`] hands them to the view for
//! drawing; a view cannot change a zone, a mask or the recording.

use serde::{Deserialize, Serialize};

/// The version of this facet (the types and the trait below). Additive changes only.
pub const CAMERAS_FACET_VERSION: u32 = 1;

/// Most cameras in one view (a grid of up to 4).
pub const MAX_CELLS: usize = 4;
/// Most views one person may have open at once, and most of them for one app.
pub const MAX_VIEWS_PER_PERSON: usize = 4;
pub const MAX_VIEWS_PER_APP: usize = 2;
/// Most events kept for a view that does not read them.
pub const MAX_QUEUED_EVENTS: usize = 64;
/// Most motion marks and zone shapes of one overlay.
pub const MAX_MARKS: usize = 16;
pub const MAX_SHAPES: usize = 16;
/// The longest a person's or a camera's name is shown (device text is cut, not trusted).
pub const MAX_NAME: usize = 60;

/// Where a camera is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    /// Plugged into this computer; showing it lights the camera's own light.
    Usb,
    /// A network camera (RTSP, HTTP Motion-JPEG).
    Network,
}

/// What a camera is doing, in the words the hub uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CamStatus {
    /// Not asked yet, or connecting.
    Connecting,
    Live,
    /// The stream broke; the sentence in [`CameraInfo::detail`] says why.
    Lost,
    /// The camera sends video this system cannot decode yet (the add-on).
    NeedsAddon,
    /// Another app holds the camera.
    Busy,
    /// The camera's password is not available (the owner's vault is closed).
    NeedsPassword,
    /// Pictures arrive but are black (covered camera, closed shutter).
    Dark,
}

impl CamStatus {
    pub fn word(self) -> &'static str {
        match self {
            CamStatus::Connecting => "connecting",
            CamStatus::Live => "live",
            CamStatus::Lost => "lost",
            CamStatus::NeedsAddon => "needs the video add-on",
            CamStatus::Busy => "in use by another app",
            CamStatus::NeedsPassword => "needs its password",
            CamStatus::Dark => "dark",
        }
    }
}

/// One camera as the person may see it. `name` and `detail` are device text: show them, do not trust them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CameraInfo {
    pub id: String,
    pub name: String,
    pub source: SourceKind,
    pub status: CamStatus,
    /// The sentence behind a status that is not live (why it was lost, what the add-on is), else empty.
    pub detail: String,
    /// The source takes pan, tilt and zoom commands.
    pub ptz: bool,
    /// The camera is being recorded now (its owner switched that on).
    pub recording: bool,
    /// The camera's pictures are being analysed for motion now.
    pub motion_watch: bool,
    /// The size of the last picture, `(0, 0)` before the first.
    pub size: (u32, u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameSize {
    /// A grid cell (at most 480 wide, 5 pictures a second).
    Small,
    /// One camera filling the view (at most 1280 wide, 10 pictures a second).
    Large,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameFormat {
    /// 8-bit red, green, blue, alpha, row after row (for a canvas that draws pixels).
    Rgba,
    /// One complete JPEG file (for a display list that travels to a browser or client).
    Jpeg,
}

/// What an app asks for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewSpec {
    /// One to [`MAX_CELLS`] camera ids from [`Cameras::list`].
    pub cameras: Vec<String>,
    pub size: FrameSize,
    /// Sound with the picture. This core has no camera audio: `true` is refused with a sentence.
    pub audio: bool,
    /// What the person sees on the card ("Doorbell panel"): the app's own words, cut to [`MAX_NAME`].
    pub label: String,
}

impl Default for ViewSpec {
    fn default() -> ViewSpec {
        ViewSpec { cameras: Vec::new(), size: FrameSize::Small, audio: false, label: String::new() }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewInfo {
    pub id: String,
    /// The cameras of the view, in the order asked.
    pub cameras: Vec<CameraInfo>,
}

/// What a view is waiting for, or doing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "snake_case")]
pub enum ViewPhase {
    /// The card is shown; nothing is pulled from any camera.
    AwaitingConsent { call: String },
    Open,
    /// The person said no (or the core could not ask): the view shows nothing.
    Denied { reason: String },
    Closed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewState {
    pub phase: ViewPhase,
    /// The view is allowed, open and not hidden: pictures are being pulled. The app shows a sign while this is true.
    pub indicator: bool,
    pub visible: bool,
    pub cameras: Vec<CameraInfo>,
}

/// One newest picture of one camera.
#[derive(Clone, Debug, PartialEq)]
pub struct CamFrame {
    /// Grows with every new picture of the camera; ask for `after` this to get a newer one.
    pub seq: u64,
    pub width: u32,
    pub height: u32,
    pub format: FrameFormat,
    pub data: std::sync::Arc<Vec<u8>>,
}

/// A piece of a camera's sound: 16-bit mono samples at `rate` Hz (G.711 already decoded by the core).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CamSound {
    pub rate: u32,
    pub pcm: Vec<i16>,
}

/// A shape of the person's own motion detector: a zone where motion counts (`include`) or does not, or a privacy mask. Points are
/// 0.0 to 1.0 across the picture.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OverlayShape {
    pub name: String,
    pub include: bool,
    pub mask: bool,
    pub points: Vec<(f32, f32)>,
}

/// A recent motion event: when, in which zone, how strong, and where (left, top, right, bottom, 0.0 to 1.0).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MotionMark {
    pub id: u64,
    pub at_ms: u64,
    pub zone: String,
    pub score: u8,
    pub bbox: [f32; 4],
    /// The event is still going on.
    pub active: bool,
}

/// Read-only drawing hints for one camera. Empty for a person who does not own the camera (zones, masks and events are the owner's).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Overlay {
    pub zones: Vec<OverlayShape>,
    pub marks: Vec<MotionMark>,
}

/// Pan, tilt and zoom, one step, a place or a stop. Speeds are -1.0 to 1.0 (negative: left, down, out).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum PtzCommand {
    Move { pan: f32, tilt: f32, zoom: f32 },
    /// Go to a place and stay there (F-SDK-167): `pan` and `tilt` from -1.0 (left, down) to 1.0 (right, up) across the camera's whole range,
    /// `zoom` from 0.0 (wide) to 1.0 (closest).
    Absolute { pan: f32, tilt: f32, zoom: f32 },
    Stop,
}

impl PtzCommand {
    /// The command with every speed brought into -1.0 to 1.0; a speed that is not a number is refused.
    pub fn checked(self) -> Result<PtzCommand, String> {
        match self {
            PtzCommand::Stop => Ok(self),
            PtzCommand::Move { pan, tilt, zoom } => {
                if ![pan, tilt, zoom].iter().all(|v| v.is_finite()) {
                    return Err("a pan, tilt or zoom speed is not a number".into());
                }
                Ok(PtzCommand::Move { pan: pan.clamp(-1.0, 1.0), tilt: tilt.clamp(-1.0, 1.0), zoom: zoom.clamp(-1.0, 1.0) })
            }
            PtzCommand::Absolute { pan, tilt, zoom } => {
                if ![pan, tilt, zoom].iter().all(|v| v.is_finite()) {
                    return Err("a pan, tilt or zoom position is not a number".into());
                }
                Ok(PtzCommand::Absolute { pan: pan.clamp(-1.0, 1.0), tilt: tilt.clamp(-1.0, 1.0), zoom: zoom.clamp(0.0, 1.0) })
            }
        }
    }
}

/// What a card asks about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CamAction {
    /// Show the cameras of the view.
    View,
    /// Save one picture of one camera in the person's Pictures.
    Snapshot,
    /// Move one camera.
    Ptz,
}

impl CamAction {
    pub fn word(self) -> &'static str {
        match self {
            CamAction::View => "view",
            CamAction::Snapshot => "snapshot",
            CamAction::Ptz => "ptz",
        }
    }
}

/// What a view tells the app, in order. [`Cameras::events`] hands each event out once.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CamEvent {
    /// A card: the person decides ([`Cameras::decide`]) before anything happens. `camera` is empty for a card about the whole view.
    /// `remember` (added 2026-12-03, additive, F-SDK-9980) is true only on the card of a whole view of the Cameras app: the card then offers a
    /// second choice, "Allow and remember until I sign out" ([`Cameras::decide_remember`]). An older program that does not send it reads false.
    Approval { call: String, action: CamAction, camera: String, summary: String, detail: String, #[serde(default)] remember: bool },
    /// How a card was answered: `by` is `user` or `system` (no screen to ask on, the view was closed).
    Decision { call: String, action: CamAction, approved: bool, by: String },
    /// A motion event of a camera in the view (the owner's detector).
    Motion { camera: String, mark: MotionMark },
    /// A snapshot was saved: the file's name and the folder's name, never the whole path.
    Snapshot { camera: String, file: String, folder: String },
    /// A request that was allowed did not work, in a sentence.
    Failed { camera: String, action: CamAction, error: String },
    /// A camera's status changed.
    Status { camera: String, status: CamStatus, detail: String },
}

/// How long a yes to the card of a whole view lasts (D-CAM-CONSENT-CHOICES-1211, additive). Recording, saving and moving never use it: they ask every time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GrantScope {
    /// Until the app closes (the default, the first button).
    WhileOpen,
    /// Until the person signs out.
    Session,
    /// Kept on the device for the app and the cameras it asked for, until the person removes it.
    Always,
    /// This one opening only (D-CAM-CONSENT-ALL-1212): nothing is kept, the next opening asks again. Same effect as a plain yes, said by name on the card.
    Once,
}

impl GrantScope {
    pub fn word(self) -> &'static str {
        match self {
            GrantScope::WhileOpen => "while open",
            GrantScope::Session => "this session",
            GrantScope::Always => "always",
            GrantScope::Once => "just once",
        }
    }
}

/// One yes the core keeps for an app: it covers the cameras named here and no others (a new camera, or more cameras, ask again).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CameraGrant {
    pub app: String,
    pub scope: GrantScope,
    pub cameras: Vec<String>,
    pub names: Vec<String>,
}

/// D-CAM-WEBRTC-1216 (owner 2026-12-16): a camera as a WebRTC source. WHAT: the person's two choices, kept per person by the core. (A) one camera
/// the Browser's calls and meetings use; (B) a per-camera switch that shares the camera as a live stream. Both are OFF until the person switches them on and
/// nothing starts by itself: the setting only says what MAY start, and a start still asks the camera card unless the person chose "always for this camera".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebrtcSetting {
    /// This camera is the one the Browser's calls use (a radio: it replaces the one chosen before).
    BrowserCalls,
    /// No camera for the Browser's calls (the `camera` argument is ignored).
    BrowserNone,
    /// Share this camera as a live stream (its switch on).
    ShareOn,
    /// Stop sharing this camera and end every viewer of it.
    ShareOff,
    /// Start this camera without asking the card each time ("always for this camera").
    AlwaysOn,
    /// Ask the card every time again (the default).
    AlwaysOff,
}

impl WebrtcSetting {
    pub fn word(self) -> &'static str {
        match self {
            WebrtcSetting::BrowserCalls => "browser_calls",
            WebrtcSetting::BrowserNone => "browser_none",
            WebrtcSetting::ShareOn => "share_on",
            WebrtcSetting::ShareOff => "share_off",
            WebrtcSetting::AlwaysOn => "always_on",
            WebrtcSetting::AlwaysOff => "always_off",
        }
    }
    pub fn from_word(w: &str) -> Option<WebrtcSetting> {
        [WebrtcSetting::BrowserCalls, WebrtcSetting::BrowserNone, WebrtcSetting::ShareOn, WebrtcSetting::ShareOff, WebrtcSetting::AlwaysOn, WebrtcSetting::AlwaysOff].into_iter().find(|s| s.word() == w)
    }
}

/// One camera as the WebRTC settings show it. `state` is a sentence in the words of the page ("Off", "Chosen for the Browser's calls; engine not built here").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebrtcRow {
    pub id: String,
    pub name: String,
    /// The camera the Browser's calls use (at most one row).
    pub browser: bool,
    /// The share switch is on.
    pub share: bool,
    /// Starts without the card each time.
    pub always: bool,
    /// This person may share this camera (their own camera or one plugged into this computer); a camera they may only watch cannot be shared by them.
    pub may_share: bool,
    pub state: String,
}

/// What the WebRTC settings page, the chat tool and the engine hook ask. Names and counts only: never an address, a token or a picture.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebrtcStatus {
    /// `Some(sentence)` while the web engine of this image has no camera path ([`ENGINE_NOT_BUILT`]); `None` when it has one.
    pub engine_note: Option<String>,
    /// `Some(sentence)` while this core has no stream sender ([`SENDER_NOT_BUILT`]); `None` when it has one.
    pub sender_note: Option<String>,
    pub rows: Vec<WebrtcRow>,
    /// How many viewers are connected to the person's streams now (0 while nothing streams).
    pub viewers: u32,
    /// The link of the person's live stream while one runs (never shown otherwise).
    pub link: Option<String>,
}

/// The honest sentence while the web engine has no camera path (WEB_MEDIA off in the build, F-BROW-72).
pub const ENGINE_NOT_BUILT: &str = "Engine not built here";
/// The honest sentence while this core cannot send a camera as a stream.
pub const SENDER_NOT_BUILT: &str = "Stream sender not built yet";

/// The camera views of the core, as an app embeds them. Every call names the signed-in person; a view belongs to the person who opened
/// it and to the app that named itself at `open`, and another person's view id is refused like an unknown one.
pub trait Cameras: Send + Sync {
    /// The cameras the person may watch. Free: no stream starts, no picture is read. Empty: none, or this core has no cameras.
    fn list(&self, _user: &str, _app: &str) -> Vec<CameraInfo> {
        Vec::new()
    }
    /// Make a view. Nothing is pulled from a camera until the person allows the card that [`CamEvent::Approval`] carries.
    fn open(&self, _user: &str, _app: &str, _spec: &ViewSpec) -> Result<ViewInfo, String> {
        Err("this core has no camera views".into())
    }
    /// The person's answer to a card (`call` from [`CamEvent::Approval`]).
    fn decide(&self, _user: &str, _view: &str, _call: &str, _approve: bool) -> Result<(), String> {
        Err("this core has no camera views".into())
    }
    /// The person's yes to the card of a whole view, with "remember until I sign out" (F-SDK-9980, owner decision 2026-12-03, additive). Only the
    /// card of a view of the Cameras app that offered it ([`CamEvent::Approval::remember`]) can be answered so; the core keeps the yes in its own
    /// approvals store for the person and the app, checks it at every `open` and ends it at sign-out or when the person takes it back. A core that
    /// cannot remember says a plain yes (the safe default: the next open asks again).
    fn decide_remember(&self, user: &str, view: &str, call: &str) -> Result<(), String> {
        self.decide(user, view, call, true)
    }
    /// D-CAM-CONSENT-CHOICES-1211 (additive): the person's yes to the card of a whole view of ANY app, kept for `scope`. A core that cannot keep a yes
    /// answers a plain yes (the next open asks again); `Session` falls back to [`Cameras::decide_remember`]. Only the card of a whole view can be answered
    /// so (a snapshot, recording or move card is refused and left waiting).
    fn decide_scope(&self, user: &str, view: &str, call: &str, scope: GrantScope) -> Result<(), String> {
        match scope {
            GrantScope::Session => self.decide_remember(user, view, call),
            GrantScope::WhileOpen | GrantScope::Always | GrantScope::Once => self.decide(user, view, call, true),
        }
    }
    /// Whether this core keeps the three yes answers for EVERY app ([`Cameras::decide_scope`], [`Cameras::camera_grants`]). A core that does not (the default)
    /// still offers the older single "remember until I sign out" choice on the Cameras app's card, and the view then shows only that one.
    fn offers_choices(&self) -> bool {
        false
    }
    /// The yes answers the core keeps for the person, one per app and scope (free; names, never a path or an address).
    fn camera_grants(&self, _user: &str) -> Vec<CameraGrant> {
        Vec::new()
    }
    /// Take back every kept yes of `app` for the person (Settings, or a chat tool that asks a card). Widening is never done here: only a card at a view widens.
    fn remove_camera_grant(&self, _user: &str, _app: &str) -> Result<(), String> {
        Err("this core keeps no camera grants".into())
    }
    /// D-CAM-CONSENT-ALL-1212: keep a yes for `app` WITHOUT a view's card (the chat tool `camera_consent_set` asks the person on its own card first; the
    /// caller must have had that answer). `cameras` empty means every camera the person may watch now. `Once` has nothing to keep and is refused. A core that
    /// keeps no grants refuses.
    fn set_camera_grant(&self, _user: &str, _app: &str, _scope: GrantScope, _cameras: &[String]) -> Result<(), String> {
        Err("this core keeps no camera grants".into())
    }
    /// The app closed: a yes kept `WhileOpen` ends. Does nothing by default.
    fn app_closed(&self, _user: &str, _app: &str) {}
    /// The cameras the person last chose to show (owner 2026-12-04, Lenovo: "it has to save the config"; additive): camera ids, at most [`MAX_CELLS`], in
    /// the order saved, kept per person. Only ids the person may watch NOW are returned (a camera that is gone or no longer shared is dropped; another
    /// person's camera never comes back). Free: nothing starts, no picture is read, and the consent card still decides about pictures. Empty: nothing saved.
    fn saved_view(&self, _user: &str) -> Vec<String> {
        Vec::new()
    }
    /// Keep the person's choice for the next open (ids from [`Cameras::list`], at most [`MAX_CELLS`]; an empty list clears it). An id the person may not
    /// watch is refused with the same sentence as for `open`. Changes only the person's own preference, never a camera, a zone or a grant.
    fn save_view(&self, _user: &str, _ids: &[String]) -> Result<(), String> {
        Err("this core has no camera views".into())
    }
    fn state(&self, _user: &str, _view: &str) -> Result<ViewState, String> {
        Err("this core has no camera views".into())
    }
    /// The view is on screen (`true`) or hidden (a tab behind, a window minimised, a pane scrolled away). A hidden view pulls nothing.
    fn set_visible(&self, _user: &str, _view: &str, _visible: bool) -> Result<(), String> {
        Err("this core has no camera views".into())
    }
    /// The newest picture of a camera of the view with a sequence number above `after`; `None` when there is none (nothing new, the view
    /// waits for consent, is hidden or closed). The core paces itself: asking faster than the camera's rate returns `None`, not an error.
    fn frame(&self, _user: &str, _view: &str, _camera: &str, _after: u64, _format: FrameFormat) -> Result<Option<CamFrame>, String> {
        Err("this core has no camera views".into())
    }
    /// The sound a camera of the view has sent since the last call (G.711 decoded: 16-bit mono samples and their rate); `None` while there
    /// is none. Added in alpha.7 (F-CAM-20), additive. A core may refuse with a sentence: the embedded views of this system carry no sound
    /// (their consent card promises pictures only), so [`crate::cameras::check_spec`] still refuses `audio` and the agent's answer here is the
    /// same sentence; the machine's own Cameras tile listens through its own source instead.
    fn listen(&self, _user: &str, _view: &str, _camera: &str) -> Result<Option<CamSound>, String> {
        Err("this core has no camera views".into())
    }
    /// Zones, masks and recent motion marks of a camera of the view, read-only.
    fn overlay(&self, _user: &str, _view: &str, _camera: &str) -> Result<Overlay, String> {
        Err("this core has no camera views".into())
    }
    /// Ask to save one picture of a camera in the person's Pictures. The answer is the call id of the card; after the person allows it
    /// a [`CamEvent::Snapshot`] (or [`CamEvent::Failed`]) comes. Asks every time.
    fn snapshot(&self, _user: &str, _view: &str, _camera: &str) -> Result<String, String> {
        Err("this core has no camera views".into())
    }
    /// A pan, tilt or zoom command. The first command of a view for a camera asks (the answer is the call id of the card, the command
    /// runs once the person allows it); later commands for the same camera and view run at once (`Ok(None)`). A source without pan, tilt
    /// and zoom refuses with a sentence.
    fn ptz(&self, _user: &str, _view: &str, _camera: &str, _cmd: PtzCommand) -> Result<Option<String>, String> {
        Err("this core has no camera views".into())
    }
    /// The events since the last call, in order.
    fn events(&self, _user: &str, _view: &str) -> Vec<CamEvent> {
        Vec::new()
    }
    /// Close the view: nothing more is pulled, a waiting card is denied.
    fn close(&self, _user: &str, _view: &str) {}
    /// Whether apps may show this person's cameras in their own windows at all (the person's switch; on until they switch it off). A
    /// core that has no camera views says `false`.
    fn enabled(&self, _user: &str) -> bool {
        false
    }
    /// Switch it. Off closes every view of the person at once (nothing more is pulled, a waiting card is denied) and `open` is refused with
    /// a sentence until it is switched on again. The switch is the person's: Settings, or a chat tool that asks a card.
    fn set_enabled(&self, _user: &str, _on: bool) -> Result<(), String> {
        Err("this core has no camera views".into())
    }
    /// The names of the cameras being shown to anybody on this machine right now (views that are allowed, open and visible): what the
    /// machine's own red sign says besides recordings. Names only.
    fn indicator_names(&self) -> Vec<String> {
        Vec::new()
    }
    /// D-CAM-WEBRTC-1216 (additive): the person's WebRTC choices for the cameras they may watch, with honest notes about what this build can do. Free: nothing
    /// starts, no picture is read. A core without the feature answers an empty status.
    fn webrtc_status(&self, _user: &str) -> WebrtcStatus {
        WebrtcStatus::default()
    }
    /// Change one choice of the person (their own preference; it never starts a camera, a stream or a picture: a start asks the camera card). An id the person
    /// may not watch, or share, is refused with a sentence. Answers the sentence to tell the person.
    fn webrtc_set(&self, _user: &str, _camera: &str, _setting: WebrtcSetting) -> Result<String, String> {
        Err("this core has no camera WebRTC settings".into())
    }
    /// The camera the person chose for the Browser's calls, when they may still watch it (the engine hook asks this; free).
    fn webrtc_browser_camera(&self, user: &str) -> Option<String> {
        self.webrtc_status(user).rows.into_iter().find(|r| r.browser).map(|r| r.id)
    }
    /// How many views of the person are open now (allowed or waiting for the card).
    fn open_views(&self, _user: &str) -> usize {
        0
    }
    /// The sizes, formats and rates of this computer's USB cameras the person may use (F-CAM-23, additive). Free: the camera is asked what it
    /// offers, no stream starts and no picture is read. Empty: none, or this core cannot say.
    fn modes(&self, _user: &str, _app: &str) -> Vec<CameraModes> {
        Vec::new()
    }
    /// The stereo pairs among those cameras (F-CAM-24, additive): a camera whose picture is two eyes side by side, or two cameras that are
    /// left and right. Free and read-only. Empty: none, or this core cannot say.
    fn stereo_pairs(&self, _user: &str, _app: &str) -> Vec<StereoInfo> {
        Vec::new()
    }
    /// Choose a mode (and a rate) for a camera or a stereo pair and use it the next time the camera opens (kept until the core restarts);
    /// with `measure` the camera is opened for about two seconds, the pictures counted and thrown away, and the report says what was asked,
    /// what the camera granted and what really arrived. Changes a device setting and opens a camera, so the caller asks the person first.
    fn set_mode(&self, _user: &str, _target: &str, _choice: &ModeChoice, _measure: bool) -> Result<ModeReport, String> {
        Err("this core has no camera modes".into())
    }
}

/// One picture size and format a camera offers, with the pictures-per-second rates it offers for it (fastest first).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModeInfo {
    pub width: u32,
    pub height: u32,
    /// `MJPEG` or `YUYV`.
    pub format: String,
    pub fps: Vec<f32>,
}

/// What a person asks for when switching a camera's mode (F-CAM-23).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModeChoice {
    pub width: u32,
    pub height: u32,
    /// `MJPEG` or `YUYV` (any case); empty: the core picks (MJPEG when it offers the rate, since YUYV rarely fits the bus at a big size).
    pub format: String,
    pub rate: RateAsk,
}

/// The rate part of a [`ModeChoice`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RateAsk {
    /// Leave the rate at the camera's own default.
    Camera,
    /// The fastest rate the camera offers for the size.
    Highest,
    /// This rate; refused (with what is offered) when the camera does not offer it.
    Fps(f32),
}

/// The widest and the fastest a choice may ask for (a sanity bound, not what a camera offers).
pub const MAX_MODE_DIM: u32 = 16384;
pub const MAX_MODE_FPS: f32 = 480.0;

impl ModeChoice {
    /// The choice with its format written one way, or the sentence for what is wrong.
    pub fn checked(&self) -> Result<ModeChoice, String> {
        if self.width == 0 || self.height == 0 || self.width > MAX_MODE_DIM || self.height > MAX_MODE_DIM {
            return Err(format!("a picture size is 1 to {MAX_MODE_DIM} pixels each way"));
        }
        let format = match self.format.trim().to_ascii_uppercase().as_str() {
            "" => String::new(),
            "MJPEG" | "MJPG" | "JPEG" => "MJPEG".to_string(),
            "YUYV" | "YUY2" => "YUYV".to_string(),
            _ => return Err("the format is MJPEG or YUYV (or leave it out)".into()),
        };
        if let RateAsk::Fps(f) = self.rate {
            if !f.is_finite() || f <= 0.0 || f > MAX_MODE_FPS {
                return Err(format!("a rate is more than 0 and at most {MAX_MODE_FPS} pictures a second"));
            }
        }
        Ok(ModeChoice { format, ..self.clone() })
    }
}

/// One camera with its modes. `camera` is the id [`Cameras::list`] uses for a USB camera of this computer (`usb:video0`), also for a node
/// that list shows no row for (the second eye of a stereo camera). `name` is device text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CameraModes {
    pub camera: String,
    pub name: String,
    pub modes: Vec<ModeInfo>,
    /// The mode chosen with [`Cameras::set_mode`] and used the next time the camera opens, if any (kept until the core restarts).
    pub chosen: Option<ModeChoice>,
}

/// Two eyes found among the cameras: one camera whose picture is both eyes side by side, or two cameras. `id` (`stereo:video0+video2`)
/// is what [`Cameras::set_mode`] takes. `basis` and `name` are device text and reasoning of the core, shown, not trusted.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StereoInfo {
    pub id: String,
    pub name: String,
    /// `two_devices` or `side_by_side`.
    pub kind: String,
    pub left: String,
    pub right: String,
    pub basis: String,
    /// The modes of the whole stream (side by side: the wide size, the eyes are the halves).
    pub modes: Vec<ModeInfo>,
}

/// What switching a mode found out (F-CAM-23): what was asked, what the camera said it granted, and how fast pictures really arrived over
/// a short run (counted and thrown away, never kept or shown).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModeReport {
    pub target: String,
    pub width: u32,
    pub height: u32,
    pub format: String,
    pub asked_fps: Option<f32>,
    pub granted_fps: Option<f32>,
    /// Pictures per second measured; None when not measured or fewer than two arrived.
    pub measured_fps: Option<f32>,
    /// Two devices only: the right eye's measured rate (`measured_fps` is the left eye's).
    pub right_measured_fps: Option<f32>,
    pub frames: u32,
    pub seconds: f32,
    pub note: String,
}

impl ModeReport {
    /// One sentence for a person or an assistant.
    pub fn sentence(&self) -> String {
        let f = |x: f32| if (x - x.round()).abs() < 0.005 { format!("{}", x.round() as u32) } else { format!("{x:.2}") };
        let mut s = format!("{}: {}x{} {}", self.target, self.width, self.height, self.format);
        s.push_str(&match self.asked_fps {
            Some(a) => format!(", asked {}", f(a)),
            None => ", asked the camera's own rate".into(),
        });
        s.push_str(&match self.granted_fps {
            Some(g) => format!(", camera granted {}", f(g)),
            None => ", camera did not say what it granted".into(),
        });
        match self.measured_fps {
            Some(m) => {
                s.push_str(&format!(", measured {m:.1} a second ({} pictures in {:.1} s", self.frames, self.seconds));
                if let Some(r) = self.right_measured_fps {
                    s.push_str(&format!("; right eye {r:.1}"));
                }
                s.push(')');
            }
            None => s.push_str(", not measured"),
        }
        if !self.note.is_empty() {
            s.push_str(&format!(". {}", self.note));
        }
        s
    }
}

/// The sentence for a person who switched camera views off.
pub const SWITCHED_OFF: &str = "Camera views in apps are switched off for you (Settings, or ask the assistant to switch them on).";

/// The cameras of a core that has none: every call is refused with a sentence, the list is empty.
pub struct NoCameras;

impl Cameras for NoCameras {}

/// The words every implementation uses for a camera the person may not watch (the same for one that does not exist).
pub const NOT_YOURS: &str = "no such camera, or you are not on its list of people who may watch";

/// The refusal for a request that breaks a limit or is malformed, as a sentence; used by every implementation so the words are the same.
pub fn check_spec(app: &str, spec: &ViewSpec) -> Result<(), String> {
    if app.is_empty() || app.len() > 40 || !app.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') || !app.starts_with(|c: char| c.is_ascii_lowercase()) {
        return Err("the app name must be lower-case letters, digits and `-`, starting with a letter".into());
    }
    if spec.cameras.is_empty() {
        return Err("a camera view needs at least one camera".into());
    }
    if spec.cameras.len() > MAX_CELLS {
        return Err(format!("a camera view shows at most {MAX_CELLS} cameras"));
    }
    let mut seen = std::collections::BTreeSet::new();
    for c in &spec.cameras {
        if c.is_empty() || c.len() > 64 || c.chars().any(char::is_control) {
            return Err("a camera id is 1 to 64 characters without control characters".into());
        }
        if !seen.insert(c.as_str()) {
            return Err("a camera may be in a view once".into());
        }
    }
    if spec.audio {
        return Err(NO_VIEW_SOUND.into());
    }
    if spec.label.chars().any(char::is_control) {
        return Err("the label of a camera view has no control characters".into());
    }
    Ok(())
}

/// The sentence for sound asked of an embedded camera view.
pub const NO_VIEW_SOUND: &str = "camera views carry no sound in this system";

/// Text made safe to show or write to an audit line: no control characters, cut at [`MAX_NAME`].
pub fn clean_name(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(MAX_NAME).collect::<String>().trim().to_string()
}

/// The card text for opening a view: what is shown and what is not kept.
pub fn view_card(app: &str, label: &str, names: &[String]) -> (String, String) {
    let shown: Vec<String> = names.iter().map(|n| clean_name(n)).collect();
    let what = if label.trim().is_empty() { app.to_string() } else { format!("{app} ({})", clean_name(label)) };
    let summary = format!("{what} wants to show {} camera{}: {}", shown.len(), if shown.len() == 1 { "" } else { "s" }, shown.join(", "));
    (summary, "Live pictures only. Nothing is recorded or saved by the view. A sign shows while it is open and visible.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(cams: &[&str]) -> ViewSpec {
        ViewSpec { cameras: cams.iter().map(|s| s.to_string()).collect(), ..ViewSpec::default() }
    }

    #[test]
    fn the_limits_refuse_with_a_sentence() {
        assert!(check_spec("sample", &spec(&["a"])).is_ok());
        assert!(check_spec("Sample", &spec(&["a"])).unwrap_err().contains("lower-case"));
        assert!(check_spec("sample", &spec(&[])).unwrap_err().contains("at least one"));
        assert!(check_spec("sample", &spec(&["a", "b", "c", "d", "e"])).unwrap_err().contains("at most 4"));
        assert!(check_spec("sample", &spec(&["a", "a"])).unwrap_err().contains("once"));
        assert!(check_spec("sample", &spec(&["a\n"])).unwrap_err().contains("control"));
        let mut s = spec(&["a"]);
        s.audio = true;
        assert!(check_spec("sample", &s).unwrap_err().contains("no sound"));
    }

    #[test]
    fn a_core_with_no_cameras_refuses_and_lists_nothing() {
        let n = NoCameras;
        assert!(n.list("u", "app").is_empty() && n.events("u", "v").is_empty());
        assert!(n.open("u", "app", &spec(&["a"])).unwrap_err().contains("no camera views"));
        assert!(n.frame("u", "v", "a", 0, FrameFormat::Rgba).is_err() && n.snapshot("u", "v", "a").is_err());
        assert!(n.ptz("u", "v", "a", PtzCommand::Stop).is_err() && n.state("u", "v").is_err());
        assert!(!n.enabled("u") && n.open_views("u") == 0 && n.set_enabled("u", true).is_err());
    }

    #[test]
    fn ptz_speeds_are_clamped_and_must_be_numbers() {
        assert_eq!(PtzCommand::Move { pan: 4.0, tilt: -3.0, zoom: 0.5 }.checked().unwrap(), PtzCommand::Move { pan: 1.0, tilt: -1.0, zoom: 0.5 });
        assert!(PtzCommand::Move { pan: f32::NAN, tilt: 0.0, zoom: 0.0 }.checked().is_err());
        assert_eq!(PtzCommand::Stop.checked().unwrap(), PtzCommand::Stop);
    }

    #[test]
    fn the_card_names_the_cameras_and_says_nothing_is_kept_and_device_text_is_cleaned() {
        let (s, d) = view_card("sample", "Panel", &["Front\u{7}door".into(), "Yard".into()]);
        assert_eq!(s, "sample (Panel) wants to show 2 cameras: Frontdoor, Yard");
        assert!(d.contains("Nothing is recorded"));
        assert!(view_card("sample", "", &["A".into()]).0.contains("1 camera: A"));
    }

    /// F-SDK-9980: `remember` is additive: an event from an older core (no such field) reads false, one that sets it round-trips, and a core that cannot
    /// remember answers `decide_remember` as a plain yes (the safe default: the next open asks again).
    #[test]
    fn the_remember_field_is_additive_and_a_core_that_cannot_remember_says_a_plain_yes() {
        let old = r#"{"type":"approval","call":"c1","action":"view","camera":"","summary":"s","detail":"d"}"#;
        assert!(matches!(serde_json::from_str::<CamEvent>(old).unwrap(), CamEvent::Approval { remember: false, .. }));
        let e = CamEvent::Approval { call: "c1".into(), action: CamAction::View, camera: String::new(), summary: "s".into(), detail: "d".into(), remember: true };
        assert_eq!(serde_json::from_str::<CamEvent>(&serde_json::to_string(&e).unwrap()).unwrap(), e);
        // NoCameras refuses everything with its one sentence, also this call
        assert!(NoCameras.decide_remember("u", "v", "c1").unwrap_err().contains("no camera views"));
    }

    #[test]
    fn events_have_a_stable_wire_shape() {
        let e = CamEvent::Snapshot { camera: "front".into(), file: "camera-front.jpg".into(), folder: "Pictures".into() };
        let j = serde_json::to_string(&e).unwrap();
        assert_eq!(j, "{\"type\":\"snapshot\",\"camera\":\"front\",\"file\":\"camera-front.jpg\",\"folder\":\"Pictures\"}");
        assert_eq!(serde_json::from_str::<CamEvent>(&j).unwrap(), e);
        let c = serde_json::to_string(&PtzCommand::Move { pan: 0.5, tilt: 0.0, zoom: 0.0 }).unwrap();
        assert_eq!(c, "{\"cmd\":\"move\",\"pan\":0.5,\"tilt\":0.0,\"zoom\":0.0}");
    }

    #[test]
    fn camera_modes_and_stereo_pairs_are_read_only_additions_that_a_core_without_them_answers_with_nothing_and_a_sentence() {
        let n = NoCameras;
        assert!(n.modes("u", "app").is_empty() && n.stereo_pairs("u", "app").is_empty());
        let c = ModeChoice { width: 1920, height: 1080, format: "MJPEG".into(), rate: RateAsk::Highest };
        assert!(n.set_mode("u", "usb:video0", &c, true).unwrap_err().contains("no camera modes"));
    }

    #[test]
    fn a_mode_choice_checks_its_numbers_and_names_and_has_a_stable_wire_shape() {
        let ok = ModeChoice { width: 1920, height: 1080, format: "mjpeg".into(), rate: RateAsk::Fps(60.0) };
        assert_eq!(ok.checked().unwrap().format, "MJPEG", "the format is written one way");
        assert!(ModeChoice { width: 0, height: 1080, ..ok.clone() }.checked().is_err());
        assert!(ModeChoice { width: 20000, height: 1080, ..ok.clone() }.checked().is_err());
        assert!(ModeChoice { format: "H264".into(), ..ok.clone() }.checked().unwrap_err().contains("MJPEG or YUYV"));
        assert!(ModeChoice { format: String::new(), ..ok.clone() }.checked().is_ok(), "no format: the core picks");
        assert!(ModeChoice { rate: RateAsk::Fps(0.0), ..ok.clone() }.checked().is_err());
        assert!(ModeChoice { rate: RateAsk::Fps(f32::NAN), ..ok.clone() }.checked().is_err());
        assert!(ModeChoice { rate: RateAsk::Fps(500.0), ..ok.clone() }.checked().is_err());
        let j = serde_json::to_string(&ok).unwrap();
        assert_eq!(j, "{\"width\":1920,\"height\":1080,\"format\":\"mjpeg\",\"rate\":{\"fps\":60.0}}");
        assert_eq!(serde_json::from_str::<ModeChoice>(&j).unwrap(), ok);
        assert_eq!(serde_json::to_string(&RateAsk::Highest).unwrap(), "\"highest\"");
        assert_eq!(serde_json::from_str::<RateAsk>("\"camera\"").unwrap(), RateAsk::Camera);
    }

    #[test]
    fn a_mode_report_reads_as_one_sentence_with_asked_granted_and_measured_apart() {
        let r = ModeReport { target: "usb:video0".into(), width: 1920, height: 1080, format: "MJPEG".into(), asked_fps: Some(60.0), granted_fps: Some(30.0), measured_fps: Some(29.6), right_measured_fps: None, frames: 60, seconds: 2.0, note: String::new() };
        let t = r.sentence();
        assert!(t.contains("1920x1080 MJPEG") && t.contains("asked 60") && t.contains("granted 30") && t.contains("measured 29.6"), "{t}");
        let un = ModeReport { granted_fps: None, measured_fps: None, asked_fps: None, ..r.clone() };
        let t = un.sentence();
        assert!(t.contains("not measured") && t.contains("did not say"), "{t}");
        let pair = ModeReport { right_measured_fps: Some(29.5), ..r };
        assert!(pair.sentence().contains("right eye 29.5"));
    }
}
