//! The cameras facade: what the CAMERAS tile (a live view of USB and network cameras, F-CAM-02) asks of the shell. Plain data and one
//! source trait; the agent's `cameras` module has the real thing (saved cameras, the vault, access rules, streams) and the shell
//! adapts it. The tile never touches the network or a device: it asks for the newest picture of each camera it shows.

/// Where a camera is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    /// A camera plugged into this computer.
    Usb,
    /// An RTSP or HTTP camera on the network.
    Network,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Status {
    /// Not asked for yet, or asked and nothing has arrived.
    Connecting,
    Live,
    /// The connection failed or broke; the stream is tried again with a growing pause. The text says why, with no secret in it.
    Lost(String),
    /// The camera sends H.264 and this computer has no video decoder: the person can add the video add-on.
    NeedsAddon(String),
    /// The camera is used by something else on this computer.
    Busy(String),
    /// The vault that holds the camera's password is locked, or the password is missing.
    NeedsPassword(String),
    /// Pictures arrive but are black: the camera may be covered or its privacy shutter closed. The text is a plain question.
    Dark(String),
}

impl Status {
    pub fn label(&self) -> &'static str {
        match self {
            Status::Connecting => "Connecting",
            Status::Live => "Live",
            Status::Lost(_) => "Lost",
            Status::NeedsAddon(_) => "Needs video add-on",
            Status::Busy(_) => "In use",
            Status::NeedsPassword(_) => "Needs password",
            Status::Dark(_) => "Black picture",
        }
    }
    pub fn detail(&self) -> &str {
        match self {
            Status::Lost(m) | Status::NeedsAddon(m) | Status::Busy(m) | Status::NeedsPassword(m) | Status::Dark(m) => m,
            _ => "",
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CamInfo {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    /// The address without any user name or password; empty for a USB camera.
    pub address: String,
    pub user: String,
    pub status: Status,
    pub fps: f32,
    pub size: (u32, u32),
    /// The person may change or remove this camera and its access list.
    pub manage: bool,
    pub owner: String,
    /// People who may watch besides the owner (empty for a USB camera: everybody who can use the CAMERA app).
    pub allowed: Vec<String>,
    pub has_password: bool,
}

/// A picture to draw: straight opaque RGBA.
#[derive(Clone, Debug)]
pub struct Frame {
    pub seq: u64,
    pub width: u32,
    pub height: u32,
    pub rgba: std::sync::Arc<Vec<u8>>,
}

/// What the person typed in the form.
#[derive(Clone, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct NewCam {
    pub name: String,
    pub address: String,
    pub user: String,
    pub allowed: Vec<String>,
}

/// How a camera is recorded (F-CAM-03). Recording is off unless the owner turned it on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RecMode {
    Off,
    Continuous,
    Schedule,
}

/// A camera's recording setting and state, as the recordings page shows it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RecInfo {
    pub mode: RecMode,
    /// Weekly windows in words, like `weekdays 08:00-18:00`.
    pub windows: Vec<String>,
    pub max_days: u32,
    pub max_mb: u64,
    /// What the recorder is doing, in words.
    pub state: String,
    /// The recorder is running (the red REC mark).
    pub recording: bool,
    /// Stopped by a problem that needs a person (disk nearly full ...).
    pub problem: bool,
    /// The person is the owner: only they can turn recording on, play it back, export it and read the log.
    pub owner: bool,
    pub segments: usize,
    pub bytes: u64,
    /// The line about the key in the owner's vault.
    pub key_note: String,
}

/// A day with recordings: its recorded stretches in milliseconds since 1970.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RecDay {
    pub label: String,
    pub day_start_ms: u64,
    pub spans: Vec<(u64, u64)>,
    pub frames: u64,
    pub bytes: u64,
}

#[derive(Clone, Debug)]
pub struct PlayFrame {
    pub ts_ms: u64,
    /// Date and time in words (local).
    pub label: String,
    pub width: u32,
    pub height: u32,
    pub rgba: std::sync::Arc<Vec<u8>>,
    pub prev_ms: Option<u64>,
    pub next_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RecSeek {
    AtOrAfter,
    After,
    Before,
}

/// One line of the camera's log of who looked at what.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AuditRow {
    pub time: String,
    pub who: String,
    pub what: String,
    pub ok: bool,
}

/// What a recording change asks for; `None` keeps the current value.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RecChange {
    pub mode: Option<RecMode>,
    pub windows: Option<Vec<String>>,
    pub max_days: Option<u32>,
    pub max_mb: Option<u64>,
}

/// How a camera is watched for motion (F-CAM-04). Off unless the owner turned it on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MotionMode {
    Off,
    /// Only while the camera's picture is on a screen or it is being recorded.
    Watched,
    /// All the time; a red sign shows on every screen.
    Always,
}

/// A zone or a privacy mask: corners as fractions of the picture (0.0 to 1.0 from the top left).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ShapeInfo {
    pub name: String,
    /// Zones: motion counts only inside include zones, never inside exclude zones. Masks ignore it.
    pub include: bool,
    pub sensitivity: u8,
    pub points: Vec<(f32, f32)>,
}

/// A camera's motion setting and state, as the motion page shows it.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MotionInfo {
    pub mode: MotionMode,
    pub sensitivity: u8,
    pub zones: Vec<ShapeInfo>,
    pub masks: Vec<ShapeInfo>,
    /// Masks are also black in recordings and snapshots.
    pub mask_storage: bool,
    pub alerts_on: bool,
    pub alerts_max_per_hour: u32,
    /// `22:00-06:30` or empty.
    pub quiet: String,
    pub alerts_thumbnail: bool,
    pub person: bool,
    /// Why there is no person detection (or that there is).
    pub person_note: String,
    /// What the watcher is doing, in words.
    pub state: String,
    /// A picture was analysed in the last few seconds (the MOTION mark).
    pub analysing: bool,
    /// The person is the owner: only they can turn it on, draw shapes, read events.
    pub owner: bool,
    pub keep_days: u32,
}

/// The limits that hold for the recordings of every camera together (F-CAM-03).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RecLimits {
    /// All recordings together, in MiB (0: no limit).
    pub total_mb: u64,
    /// Recording stops when the disk has less than this free, in MiB.
    pub min_free_mb: u64,
    /// The least the free-space floor may be set to, in MiB.
    pub min_floor_mb: u64,
    /// The person is an administrator and may change them.
    pub can_change: bool,
}

/// What a motion change asks for; `None` keeps the current value.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MotionChange {
    pub mode: Option<MotionMode>,
    pub sensitivity: Option<u8>,
    pub mask_storage: Option<bool>,
    pub alerts_on: Option<bool>,
    pub alerts_max_per_hour: Option<u32>,
    /// `Some("")` removes the quiet hours.
    pub quiet: Option<String>,
    pub alerts_thumbnail: Option<bool>,
}

/// One motion event, as the events list and the timeline marks show it.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MotionRow {
    pub id: u64,
    pub start_ms: u64,
    pub end_ms: Option<u64>,
    /// Date and time in words (local).
    pub label: String,
    pub zone: String,
    pub score: u8,
    /// `Some(true)` a person detector said person; `None` not asked or not available.
    pub person: Option<bool>,
    pub has_thumb: bool,
}

/// What listening to a camera's microphone is doing (F-CAM-20).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Listen {
    /// Not listening.
    Off,
    /// Sound is going to the speaker.
    Playing,
    /// Listening is on, the camera has sent no sound yet.
    Waiting,
    /// It cannot be done, in a sentence for the person.
    Unavailable(String),
}

pub trait CameraSource {
    /// Whether cameras can be added, changed and removed through this source (KI-10705: the UI program without a core source cannot, and the tile then
    /// offers none of the three).
    fn can_manage(&self) -> bool {
        true
    }
    /// The fingerprint of the certificate an encrypted camera (rtsps, https) showed and that waits for the person's answer; `None` when
    /// nothing waits (F-CAM-20).
    fn trust_waiting(&self, _id: &str) -> Option<String> {
        None
    }
    /// The person agreed to the waiting certificate whose fingerprint was shown (`shown`): it becomes the camera's pin. Refused with a sentence
    /// when what waits is not what was shown (the camera presented another one meanwhile). The words for the person on success.
    fn trust_approve(&self, _id: &str, _shown: &str) -> Result<String, String> {
        Err("This computer cannot trust a camera's certificate here.".into())
    }

    /// Listen to the camera (`on`) or stop. Called on every drawn frame while the person listens: it drains the camera's sound and plays it
    /// on the speaker; `on` false lets the speaker go. The default: no sound here.
    fn listen(&self, _id: &str, _on: bool) -> Listen {
        Listen::Unavailable("This computer cannot play camera sound.".into())
    }

    /// The cameras this person may watch (USB cameras of this computer first), in a stable order.
    fn cameras(&self) -> Vec<CamInfo>;
    /// The newest picture of a camera; asking also keeps the stream going (it stops a few seconds after the last ask). `big` asks for
    /// the larger size used when one camera fills the window.
    fn view(&self, id: &str, big: bool) -> Option<Frame>;
    /// The person left the tile: close this computer's own cameras at once (their light goes off) instead of waiting for the idle time.
    fn release_local(&self) {}
    /// The window shows only the cameras in `shown` now (another page, a layout with fewer cells, a form instead of the grid): close
    /// this computer's own cameras that are not in the list at once. Called after every drawn frame.
    fn release_local_except(&self, _shown: &[String]) {}
    /// Save the newest picture in the person's Pictures folder; the path (shown to the person) on success.
    fn snapshot(&self, id: &str) -> Result<String, String>;
    /// Save a network camera. `password`: `None` keeps the stored one, `Some("")` removes it, `Some(text)` stores it in the vault.
    fn save(&self, replacing: Option<&str>, cam: &NewCam, password: Option<&str>) -> Result<String, String>;
    fn remove(&self, id: &str) -> Result<(), String>;
    /// People who can be given access (everybody with an account except the person).
    fn people(&self) -> Vec<String>;

    // ---- recording (F-CAM-03); a source without recording keeps these defaults

    /// The ids of the cameras whose recorder is running now (each gets a red REC mark).
    fn recording_ids(&self) -> Vec<String> {
        vec![]
    }
    fn rec_info(&self, _id: &str) -> Option<RecInfo> {
        None
    }
    fn rec_set(&self, _id: &str, _change: &RecChange) -> Result<(), String> {
        Err("Recording is not available here.".into())
    }
    /// The limits for all cameras together (everybody may read them).
    fn rec_limits(&self) -> Option<RecLimits> {
        None
    }
    /// Change them (administrators); `None` keeps a value.
    fn rec_limits_set(&self, _total_mb: Option<u64>, _min_free_mb: Option<u64>) -> Result<(), String> {
        Err("Recording is not available here.".into())
    }
    /// Days with recordings, newest first (owner only).
    fn rec_days(&self, _id: &str) -> Result<Vec<RecDay>, String> {
        Ok(vec![])
    }
    /// The person opened the recordings of a camera at this time (written to the camera's log).
    fn rec_play_start(&self, _id: &str, _at_ms: u64) -> Result<(), String> {
        Ok(())
    }
    fn rec_frame(&self, _id: &str, _at_ms: u64, _seek: RecSeek) -> Result<Option<PlayFrame>, String> {
        Ok(None)
    }
    /// Copy the pictures between two times, decrypted, into the person's folder. `confirmed` is true only after the person said yes.
    fn rec_export(&self, _id: &str, _from_ms: u64, _to_ms: u64, _confirmed: bool) -> Result<String, String> {
        Err("Recording is not available here.".into())
    }
    fn rec_audit(&self, _id: &str) -> Result<Vec<AuditRow>, String> {
        Ok(vec![])
    }

    // ---- motion watching (F-CAM-04); a source without it keeps these defaults

    /// The ids of the cameras whose pictures are being analysed for motion right now (each gets a MOTION mark).
    fn motion_ids(&self) -> Vec<String> {
        vec![]
    }
    fn motion_info(&self, _id: &str) -> Option<MotionInfo> {
        None
    }
    fn motion_set(&self, _id: &str, _change: &MotionChange) -> Result<(), String> {
        Err("Motion watching is not available here.".into())
    }
    /// Add or replace (by name) a zone (`mask` false) or a privacy mask (`mask` true).
    fn motion_shape_set(&self, _id: &str, _mask: bool, _shape: &ShapeInfo) -> Result<(), String> {
        Err("Motion watching is not available here.".into())
    }
    fn motion_shape_remove(&self, _id: &str, _mask: bool, _name: &str) -> Result<(), String> {
        Err("Motion watching is not available here.".into())
    }
    /// Events that started between two times, newest first (owner only).
    fn motion_events(&self, _id: &str, _from_ms: u64, _to_ms: u64, _limit: usize) -> Result<Vec<MotionRow>, String> {
        Ok(vec![])
    }
    /// The thumbnail of an event (owner only).
    fn motion_thumb(&self, _id: &str, _event: u64) -> Result<Option<Frame>, String> {
        Ok(None)
    }
}

/// A source with no cameras.
pub struct NoCameras;

impl CameraSource for NoCameras {
    fn can_manage(&self) -> bool {
        false
    }
    fn cameras(&self) -> Vec<CamInfo> {
        vec![]
    }
    fn view(&self, _: &str, _: bool) -> Option<Frame> {
        None
    }
    fn snapshot(&self, _: &str) -> Result<String, String> {
        Err("no cameras".into())
    }
    fn save(&self, _: Option<&str>, _: &NewCam, _: Option<&str>) -> Result<String, String> {
        Err(CANNOT_MANAGE.into())
    }
    fn remove(&self, _: &str) -> Result<(), String> {
        Err(CANNOT_MANAGE.into())
    }
    fn people(&self) -> Vec<String> {
        vec![]
    }
}

/// The sentence for a source that cannot add, change or remove a camera.
pub const CANNOT_MANAGE: &str = "Cameras cannot be added or changed from here: they are managed on the computer that holds them.";
