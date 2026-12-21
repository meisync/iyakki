//! Stereo depth an app may use (docs/development/STEREO-APP.md; rows F-CAM-26 to F-CAM-31): the distance of things, marks with distances, and
//! the lines of a road or a track put on the ground as a top-down map.
//!
//! The core does all the work: an app never touches a camera. A pair of eyes (a [`crate::cameras::StereoInfo`] id) is read from the pictures
//! the person has ALREADY allowed on the camera consent card (an open, visible camera view); this facet starts nothing, pulls nothing and keeps
//! no picture. Without such a view every call says so in a sentence.
//!
//! * **Reads are free**: [`Stereo::distance_in`], [`Stereo::marks`], [`Stereo::lines`], [`Stereo::ground_map`], [`Stereo::frame`],
//!   [`Stereo::calibration`]. They change nothing.
//! * **Changes are the person's**: [`Stereo::mark`], [`Stereo::unmark`], [`Stereo::auto_mark`], [`Stereo::set_calibration`],
//!   [`Stereo::calibrate_with_known`] keep a small preference for the person and that pair (in memory, until the core restarts). The chat tools
//!   ask a card first; the Stereo app is the person's own hand.
//! * **Estimates**: every number carries [`DepthReading::note`] / [`GroundMapInfo::note`]: "estimate only: the camera is not calibrated yet"
//!   until the person calibrates. The matching error is shown with each distance; a wrong focal length or baseline shifts all distances.
//! * **Audit, by names and numbers**: `stereo.mark pair: label`, `stereo.calibrate pair`; never a picture.
//!
//! [`StereoCore`] is the one implementation of all the rules over a [`PairSource`] (where the pictures come from): the fake core, the tests and the
//! real core differ only in the source. Planning of the unbuilt parts (a trained object detector as an isolated k3s job) is in [`detector`].

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use iyakki_depth::{self as depth, DisparityMap, Rgb};
use serde::{Deserialize, Serialize};

pub const STEREO_FACET_VERSION: u32 = 1;
/// Most marks one person keeps on one pair, and the longest label.
pub const MAX_STEREO_MARKS: usize = 16;
pub const MAX_STEREO_LABEL: usize = 40;
/// Pictures wider than this are scaled down by whole factors before matching (the cost grows with width x height x range).
pub const MATCH_WIDTH: usize = 640;
/// The range the core searches (millimetres). Things nearer or farther than this are not matched.
pub const NEAR_MM: f32 = 500.0;
pub const FAR_MM: f32 = 20_000.0;
/// A picture handed to an app is at most this many bytes (an SDK image is at most 1 MiB): larger ones are shrunk by whole factors.
pub const MAX_FRAME_BYTES: usize = 1_000_000;

/// The whole-number factor that brings a `w` x `h` RGBA picture within [`MAX_FRAME_BYTES`].
pub fn display_factor(w: usize, h: usize) -> usize {
    let mut k = 1;
    while (w / k) * (h / k) * 4 > MAX_FRAME_BYTES {
        k += 1;
    }
    k
}

/// What turns a disparity into a distance, as a person states it. Give the focal length as `focal_px` (pixels across an eye `focal_width` pixels
/// wide) or as `fov_deg` (horizontal field of view), not both; the baseline is the distance between the two lenses.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StereoCalibration {
    pub focal_px: Option<f32>,
    /// The eye width in pixels that `focal_px` is for (the core scales it when it matches a smaller picture).
    pub focal_width: u32,
    pub fov_deg: Option<f32>,
    pub baseline_mm: f32,
    /// The person set or measured these values (false: the plain default).
    pub calibrated: bool,
    /// The sentence that goes with every number.
    pub note: String,
}

impl Default for StereoCalibration {
    fn default() -> StereoCalibration {
        let d = depth::Calibration::default();
        StereoCalibration { focal_px: None, focal_width: 0, fov_deg: Some(depth::DEFAULT_FOV_DEG), baseline_mm: d.baseline_mm, calibrated: false, note: d.note().to_string() }
    }
}

impl StereoCalibration {
    /// The calibration for an eye picture `eye_w` pixels wide, or the sentence for what is wrong.
    pub fn to_depth(&self, eye_w: usize) -> Result<depth::Calibration, String> {
        let focal = match (self.focal_px, self.fov_deg) {
            (Some(_), Some(_)) => return Err("give the focal length in pixels or the field of view, not both".into()),
            (Some(p), None) => {
                if self.focal_width == 0 {
                    return Err("a focal length in pixels needs the eye width in pixels it is for".into());
                }
                depth::Focal::Pixels(p * eye_w as f32 / self.focal_width as f32)
            }
            (None, Some(d)) => depth::Focal::FovDeg(d),
            (None, None) => return Err("give the focal length in pixels or the field of view".into()),
        };
        let c = depth::Calibration { focal, baseline_mm: self.baseline_mm, calibrated: self.calibrated };
        c.check()?;
        Ok(c)
    }
    fn from_depth(c: &depth::Calibration, eye_w: usize) -> StereoCalibration {
        let (focal_px, fov_deg) = match c.focal {
            depth::Focal::Pixels(p) => (Some(p), None),
            depth::Focal::FovDeg(d) => (None, Some(d)),
        };
        StereoCalibration { focal_px, focal_width: eye_w as u32, fov_deg, baseline_mm: c.baseline_mm, calibrated: c.calibrated, note: c.note().to_string() }
    }
}

/// One distance, with how far to trust it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DepthReading {
    pub distance_mm: f32,
    /// The matching error alone at this distance.
    pub plus_minus_mm: f32,
    /// Share of the box that had depth (0 to 100); low: the object is hard to match.
    pub valid_pct: u8,
    /// The middle half of the box's distances, nearest first: a wide spread means the box holds more than one thing.
    pub spread_mm: [f32; 2],
    pub calibrated: bool,
    pub note: String,
}

/// A box the person marked, or one found by itself, with its distance now.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StereoMark {
    pub id: u32,
    pub label: String,
    /// Left, top, right, bottom, 0.0 to 1.0 across the picture.
    pub bbox: [f32; 4],
    /// None: no picture now, or the box has too little depth (`note` says which).
    pub distance_mm: Option<f32>,
    pub plus_minus_mm: Option<f32>,
    /// Found by itself (blobs), not drawn by the person.
    pub auto: bool,
    pub note: String,
}

/// A line in the picture (points 0.0 to 1.0 across and down).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LineInfo {
    pub points: Vec<(f32, f32)>,
    pub confidence: f32,
    pub dashed: bool,
    /// `white` or `yellow`.
    pub paint: String,
}

/// A line on the ground: x metres to the right of the camera, z metres ahead, nearest first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MapLineInfo {
    pub points: Vec<(f32, f32)>,
    pub confidence: f32,
    pub dashed: bool,
    pub paint: String,
    /// Where the line is nearest and where it ends in view, metres ahead.
    pub start_z_m: f32,
    pub end_z_m: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LaneInfo {
    pub left_x_m: f32,
    pub right_x_m: f32,
    pub width_m: f32,
    /// Positive: the camera is right of the lane's centre.
    pub camera_offset_m: f32,
    pub at_z_m: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MapObject {
    pub label: String,
    pub x_m: f32,
    pub z_m: f32,
    pub distance_mm: f32,
}

/// The top-down map, a plain data list a controller can read. The camera is at (0, 0) looking along z.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GroundMapInfo {
    /// A ground plane was found in view; false: no lines can be placed (`note` says why).
    pub ground: bool,
    pub camera_height_m: Option<f32>,
    pub lines: Vec<MapLineInfo>,
    pub lane: Option<LaneInfo>,
    pub nearest_left_m: Option<f32>,
    pub nearest_right_m: Option<f32>,
    pub objects: Vec<MapObject>,
    pub calibrated: bool,
    pub note: String,
}

/// One look for the app's view: both eyes and the depth picture, all RGBA at the size the core matched (`width` x `height`).
#[derive(Clone, Debug, PartialEq)]
pub struct StereoFrame {
    pub seq: u64,
    pub width: u32,
    pub height: u32,
    pub left: Arc<Vec<u8>>,
    pub right: Arc<Vec<u8>>,
    pub depth: Arc<Vec<u8>>,
    /// The colour map runs from `near_mm` (red) to `far_mm` (blue).
    pub near_mm: f32,
    pub far_mm: f32,
}

/// The printed board and the number of pairs of a guided calibration (F-STEREO-11). The defaults are the board the app prints: 7 x 10 squares
/// (6 x 9 inner corners) of 25 mm, and 28 pairs. A person changes them only in the app's Advanced fold.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GuidedBoard {
    pub inner_cols: u32,
    pub inner_rows: u32,
    pub square_mm: f32,
    pub pairs: u32,
}

impl Default for GuidedBoard {
    fn default() -> GuidedBoard {
        GuidedBoard { inner_cols: 9, inner_rows: 6, square_mm: 25.0, pairs: 28 }
    }
}

/// Where a guided calibration is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum GuidedPhase {
    /// Nothing runs.
    #[default]
    Idle,
    /// The one card is shown; nothing is looked at before the yes.
    Asking,
    /// The core watches the live pictures and takes good pairs by itself.
    Running,
    /// Enough pairs: the lenses and the pair are being worked out.
    Calibrating,
    /// The result is kept for the camera; `result` says it in words.
    Done,
    /// The person pressed Stop; nothing was kept.
    Stopped,
    /// The calibration could not be worked out; `result` says why and what to do.
    Failed,
}

/// What a guided calibration shows now: the card, the line (`Picture 7 of 28 - hold still`), the hints, why the last picture was refused,
/// and at the end the result in words with the numbers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GuidedStatus {
    pub pair: String,
    pub phase: GuidedPhase,
    /// The card to answer while `phase` is `Asking`.
    pub call: Option<String>,
    /// The card's words.
    pub card: String,
    pub board: Option<GuidedBoard>,
    pub taken: u32,
    pub target: u32,
    /// One line for the screen and the chat.
    pub line: String,
    pub hints: Vec<String>,
    pub refused: Option<String>,
    /// The result in words (baseline, focal length, error), or why it failed.
    pub result: Option<String>,
    /// The error is high or the pictures lack variety: offer to take more.
    pub take_more: bool,
    pub baseline_mm: Option<f32>,
    pub focal_px: Option<f32>,
    pub error_px: Option<f32>,
    /// One eye's size in pixels, from the last picture.
    pub eye: Option<(u32, u32)>,
    /// That size in words (`each eye 800 x 600 pixels`), with a warning when it is small.
    #[serde(default)]
    pub mode: Option<String>,
    /// While running, the live line of the last picture: `board seen: 85 px wide, need 266 to 400 px in this 800 x 600 eye: come closer`, or
    /// `no board seen (...)`.
    #[serde(default)]
    pub seen: Option<String>,
    /// While running and waiting, why and what comes next with its countdown (`Waiting for the board: looking again in 3 s`, `Board seen,
    /// hold still: picture in 2 s`, `Picture refused, move the board and try again in 3 s`).
    #[serde(default)]
    pub waiting_reason: Option<String>,
    /// The whole seconds (rounded up) until that next step; `None` when nothing is counted down.
    #[serde(default)]
    pub seconds_to_next: Option<u32>,
    /// Whole seconds since the last good picture (or since the start before the first).
    #[serde(default)]
    pub since_good_s: Option<u32>,
    /// After 20 s without any board seen: a gentle hint (come closer, more light, hold it flat, no glare).
    #[serde(default)]
    pub waiting_hint: Option<String>,
}

/// The clock of a guided run: the time since some fixed start. The real core uses the monotonic clock; a test moves its own.
pub type ClockFn = Arc<dyn Fn() -> std::time::Duration + Send + Sync>;

/// The printable board of a guided calibration as an SVG at true size (A4, or US Letter when `letter`), or why it cannot be printed.
pub fn guided_board_svg(b: &GuidedBoard, letter: bool) -> Result<String, String> {
    iyakki_stereo::guide::printable_svg(&board_spec(b)?, if letter { iyakki_stereo::guide::Paper::Letter } else { iyakki_stereo::guide::Paper::A4 })
}

/// The words that go with the printed board.
pub fn guided_instructions(b: &GuidedBoard, letter: bool) -> String {
    let spec = board_spec(b).unwrap_or_else(|_| iyakki_stereo::guide::default_board());
    iyakki_stereo::guide::print_instructions(&spec, if letter { iyakki_stereo::guide::Paper::Letter } else { iyakki_stereo::guide::Paper::A4 })
}

/// The squares of the calibration board, in millimetres: fixed (owner 2026-12-20, so nobody has to match a board size).
pub const SQUARE_MM: f32 = 25.0;

/// What a guided run needs of a [`GuidedBoard`]: the pair count, and the fixed square size. The inner corner fields are ignored: the grid
/// is found from the pictures. The spec returned holds only the square size that counts.
pub(crate) fn run_board_spec(b: &GuidedBoard) -> Result<iyakki_stereo::calib::BoardSpec, String> {
    if (b.square_mm - SQUARE_MM).abs() > 0.01 {
        return Err(format!("the squares are fixed at {SQUARE_MM} mm (the printed board has 25 mm squares) and the number of squares is found by itself: nothing to set. The board you print is 10 x 7 squares of 25 mm"));
    }
    if !(5..=60).contains(&b.pairs) {
        return Err("a calibration takes 5 to 60 pairs".into());
    }
    Ok(iyakki_stereo::calib::BoardSpec { square_m: SQUARE_MM as f64 / 1000.0, ..iyakki_stereo::guide::default_board() })
}

/// The board of the maths, or the sentence for a board or count that cannot be used.
fn board_spec(b: &GuidedBoard) -> Result<iyakki_stereo::calib::BoardSpec, String> {
    if !(3..=30).contains(&b.inner_cols) || !(3..=30).contains(&b.inner_rows) {
        return Err("a board needs 3 to 30 inner corners each way".into());
    }
    if !(5.0..=100.0).contains(&b.square_mm) {
        return Err("the squares are 5 to 100 mm".into());
    }
    if !(5..=60).contains(&b.pairs) {
        return Err("a calibration takes 5 to 60 pairs".into());
    }
    let spec = iyakki_stereo::calib::BoardSpec { cols: b.inner_cols as usize, rows: b.inner_rows as usize, square_m: b.square_mm as f64 / 1000.0 };
    if spec.is_ambiguous() {
        return Err(iyakki_stereo::calib::FindError::Ambiguous.sentence(&spec));
    }
    Ok(spec)
}

/// Where the core keeps the calibrations of a person, per pair (F-STEREO-10): the agent writes them in its data folder, a test keeps them in memory.
pub trait CalibrationStore: Send + Sync {
    fn load(&self, user: &str) -> BTreeMap<String, StereoCalibration>;
    fn save(&self, user: &str, all: &BTreeMap<String, StereoCalibration>) -> Result<(), String>;
}

/// Saves a file the person asked for (the board to print) and says where: `(user, file name, bytes)`. The agent writes in the person's Documents.
pub type SaveFileFn = Arc<dyn Fn(&str, &str, &[u8]) -> Result<String, String> + Send + Sync>;

pub trait Stereo: Send + Sync {
    fn calibration(&self, _user: &str, _pair: &str) -> Result<StereoCalibration, String> {
        Err(NO_STEREO.into())
    }
    /// Keep the person's values for a pair (marks it calibrated). A change: the chat tool asks first.
    fn set_calibration(&self, _user: &str, _pair: &str, _c: &StereoCalibration) -> Result<StereoCalibration, String> {
        Err(NO_STEREO.into())
    }
    /// Go back to the plain default (not calibrated).
    fn reset_calibration(&self, _user: &str, _pair: &str) -> Result<StereoCalibration, String> {
        Err(NO_STEREO.into())
    }
    /// Calibrate with a known object: the person marks a box over something at a distance they measured; the focal length that makes it read that
    /// distance is kept (the baseline stays). A change: asks first.
    fn calibrate_with_known(&self, _user: &str, _pair: &str, _bbox: [f32; 4], _known_mm: f32) -> Result<StereoCalibration, String> {
        Err(NO_STEREO.into())
    }
    /// The newest look with a number above `after`; None: nothing new, or no picture yet.
    fn frame(&self, _user: &str, _pair: &str, _after: u64) -> Result<Option<StereoFrame>, String> {
        Err(NO_STEREO.into())
    }
    /// The median distance inside a box (0.0 to 1.0 fractions), free.
    fn distance_in(&self, _user: &str, _pair: &str, _bbox: [f32; 4]) -> Result<DepthReading, String> {
        Err(NO_STEREO.into())
    }
    fn mark(&self, _user: &str, _pair: &str, _label: &str, _bbox: [f32; 4]) -> Result<StereoMark, String> {
        Err(NO_STEREO.into())
    }
    /// Find blobs of equal distance and keep them as marks (replacing the earlier automatic ones), nearest first.
    fn auto_mark(&self, _user: &str, _pair: &str) -> Result<Vec<StereoMark>, String> {
        Err(NO_STEREO.into())
    }
    fn unmark(&self, _user: &str, _pair: &str, _id: u32) -> Result<(), String> {
        Err(NO_STEREO.into())
    }
    /// The person's marks with their distance in the newest picture.
    fn marks(&self, _user: &str, _pair: &str) -> Vec<StereoMark> {
        Vec::new()
    }
    /// Road and track lines in the picture; empty when there are none.
    fn lines(&self, _user: &str, _pair: &str) -> Result<Vec<LineInfo>, String> {
        Err(NO_STEREO.into())
    }
    /// The lines on the ground as a top-down map, with the marks. Reads only; nothing here moves anything.
    fn ground_map(&self, _user: &str, _pair: &str) -> Result<GroundMapInfo, String> {
        Err(NO_STEREO.into())
    }
    /// Start a guided calibration (F-STEREO-11): shows ONE card; nothing is looked at before the yes. A second start while one asks or runs
    /// gives the same run.
    fn guided_start(&self, _user: &str, _pair: &str, _board: &GuidedBoard) -> Result<GuidedStatus, String> {
        Err(NO_STEREO.into())
    }
    /// The person's answer to the card. Yes: the core takes the pairs itself from the live pictures of the allowed camera view.
    fn guided_decide(&self, _user: &str, _pair: &str, _call: &str, _yes: bool) -> Result<GuidedStatus, String> {
        Err(NO_STEREO.into())
    }
    /// Where the run is (free).
    fn guided_status(&self, _user: &str, _pair: &str) -> Result<GuidedStatus, String> {
        Err(NO_STEREO.into())
    }
    /// Stop the run; nothing is kept.
    fn guided_stop(&self, _user: &str, _pair: &str) -> Result<GuidedStatus, String> {
        Err(NO_STEREO.into())
    }
    /// Save the board file for printing (the person's own press), and say where and how to print it.
    fn guided_print(&self, _user: &str, _board: &GuidedBoard, _letter: bool) -> Result<String, String> {
        Err(NO_STEREO.into())
    }
}

pub const NO_STEREO: &str = "this core has no stereo depth";

/// The refusal of a core with no stereo.
pub struct NoStereo;
impl Stereo for NoStereo {}

/// Both eyes of one moment, RGBA, the same size.
#[derive(Clone, Debug)]
pub struct PairPicture {
    pub seq: u64,
    pub width: usize,
    pub height: usize,
    pub left: Vec<u8>,
    pub right: Vec<u8>,
}

/// Where the pictures come from. The real one reads the person's open, allowed camera views; a test scripts it.
pub trait PairSource: Send + Sync {
    /// The newest pair of this person for the pair id; Ok(None): none yet; Err: a sentence (no consent, not this person's pair, no such pair).
    fn latest(&self, user: &str, pair: &str) -> Result<Option<Arc<PairPicture>>, String>;
    /// The newest pair at the size the camera sends it (no shrink for a view): what the guided calibration reads, since a board needs every
    /// pixel. The default is [`PairSource::latest`].
    fn latest_full(&self, user: &str, pair: &str) -> Result<Option<Arc<PairPicture>>, String> {
        self.latest(user, pair)
    }
    /// [`PairSource::latest_full`] only when it is newer than `after` (else None, and nothing is built): the guided calibration steps every
    /// 50 ms and the camera makes a new picture every 33 ms or slower.
    fn latest_full_after(&self, user: &str, pair: &str, after: u64) -> Result<Option<Arc<PairPicture>>, String> {
        Ok(self.latest_full(user, pair)?.filter(|p| p.seq > after))
    }
}

pub type AuditFn = Arc<dyn Fn(&str, &str, &str) + Send + Sync>;

struct Analysis {
    seq: u64,
    cal_version: u64,
    w: usize,
    h: usize,
    map: DisparityMap,
    cal: depth::Calibration,
    left: Rgb,
    right_rgba: Arc<Vec<u8>>,
    left_rgba: Arc<Vec<u8>>,
    lines: Option<Vec<depth::lines::Line>>,
}

#[derive(Default)]
struct PairState {
    cal: Option<StereoCalibration>,
    cal_version: u64,
    marks: Vec<(u32, String, [f32; 4], bool)>,
    next_id: u32,
    analysis: Option<Analysis>,
    /// A thread of the core is matching a newer pair now, and the sentence of the last matching that failed.
    computing: bool,
    error: Option<String>,
}

/// All the rules of the facet over a [`PairSource`].
pub struct StereoCore {
    source: Arc<dyn PairSource>,
    audit: AuditFn,
    st: Arc<Mutex<BTreeMap<(String, String), PairState>>>,
    /// The guided calibrations (F-STEREO-11), the store of the calibrations (F-STEREO-10), the people whose store was read, the file saver and
    /// whether a thread of the core drives a run (the real core) or each status call does (tests, the fake core).
    guided: Arc<Mutex<BTreeMap<(String, String), guided::Run>>>,
    store: Option<Arc<dyn CalibrationStore>>,
    loaded: Arc<Mutex<std::collections::BTreeSet<String>>>,
    files: Option<SaveFileFn>,
    runner: bool,
    /// The clock of the guided runs and the pacing: how long to wait before looking again after no board, and how long a good pose is held
    /// before the picture is kept (both zero: every new picture is judged at once, as in the tests of the fake core).
    clock: ClockFn,
    look_every: std::time::Duration,
    hold: std::time::Duration,
}

fn lk<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn clean_label(s: &str) -> Result<String, String> {
    let t: String = s.chars().filter(|c| !c.is_control()).collect();
    let t = t.trim();
    if t.is_empty() {
        return Err("a mark needs a name".into());
    }
    Ok(t.chars().take(MAX_STEREO_LABEL).collect())
}

/// Match one pair of pictures (the heavy part: no lock is held while it runs).
fn analyse(pic: &PairPicture, cal: Option<StereoCalibration>, cal_version: u64) -> Result<Analysis, String> {
    if pic.left.len() != pic.width * pic.height * 4 || pic.right.len() != pic.left.len() {
        return Err("the two eyes are not the same size".into());
    }
    let k = pic.width.div_ceil(MATCH_WIDTH).max(1);
    let (l, w, h) = downscale(&pic.left, pic.width, pic.height, k);
    let (r, _, _) = downscale(&pic.right, pic.width, pic.height, k);
    let cal = cal.unwrap_or_default().to_depth(w)?;
    let left = Rgb::from_rgba(w, h, &l)?;
    let right = Rgb::from_rgba(w, h, &r)?;
    let params = depth::MatchParams::for_range(&cal, w, NEAR_MM, FAR_MM)?;
    let map = depth::match_pair(&left.gray(), &right.gray(), &params)?;
    Ok(Analysis { seq: pic.seq, cal_version, w, h, map, cal, left, left_rgba: Arc::new(l), right_rgba: Arc::new(r), lines: None })
}

/// The picture the view shows for a finished analysis (the colour map and the two eyes within [`MAX_FRAME_BYTES`]).
fn frame_of(a: &Analysis) -> StereoFrame {
    let colour = depth::colour_map(&a.map, &a.cal, NEAR_MM, FAR_MM);
    let k = display_factor(a.w, a.h);
    let (left, w, h) = downscale(&a.left_rgba, a.w, a.h, k);
    let (right, _, _) = downscale(&a.right_rgba, a.w, a.h, k);
    let (colour, _, _) = downscale(&colour, a.w, a.h, k);
    StereoFrame { seq: a.seq, width: w as u32, height: h as u32, left: Arc::new(left), right: Arc::new(right), depth: Arc::new(colour), near_mm: NEAR_MM, far_mm: FAR_MM }
}

fn downscale(rgba: &[u8], w: usize, h: usize, k: usize) -> (Vec<u8>, usize, usize) {
    if k <= 1 {
        return (rgba.to_vec(), w, h);
    }
    let (nw, nh) = (w / k, h / k);
    let mut out = vec![0u8; nw * nh * 4];
    for y in 0..nh {
        for x in 0..nw {
            for c in 0..4 {
                let mut s = 0u32;
                for dy in 0..k {
                    for dx in 0..k {
                        s += rgba[((y * k + dy) * w + x * k + dx) * 4 + c] as u32;
                    }
                }
                out[(y * nw + x) * 4 + c] = (s / (k * k) as u32) as u8;
            }
        }
    }
    (out, nw, nh)
}

impl StereoCore {
    pub fn new(source: Arc<dyn PairSource>, audit: AuditFn) -> StereoCore {
        StereoCore { source, audit, st: Arc::new(Mutex::new(BTreeMap::new())), guided: Arc::default(), store: None, loaded: Arc::default(), files: None, runner: false, clock: guided::real_clock(), look_every: std::time::Duration::ZERO, hold: std::time::Duration::ZERO }
    }

    /// Keep the calibrations in `store` (read back at the first use of each person).
    pub fn with_store(mut self, store: Arc<dyn CalibrationStore>) -> StereoCore {
        self.store = Some(store);
        self
    }

    /// Save the files the person asks for (the board to print) with `files`.
    pub fn with_files(mut self, files: SaveFileFn) -> StereoCore {
        self.files = Some(files);
        self
    }

    /// A thread of the core drives each guided run after the yes, so a run goes on while no screen asks (the chat). Without it each
    /// [`Stereo::guided_status`] call takes the next step.
    /// Time the guided runs with `clock` (a test moves its own, so the countdowns are exact).
    pub fn with_clock(mut self, clock: ClockFn) -> StereoCore {
        self.clock = clock;
        self
    }

    /// Wait `look_every` before looking again after no board was seen, and keep a good pose only after it was held for `hold`.
    pub fn with_pacing(mut self, look_every: std::time::Duration, hold: std::time::Duration) -> StereoCore {
        self.look_every = look_every;
        self.hold = hold;
        self
    }

    pub fn with_runner(mut self) -> StereoCore {
        self.runner = true;
        self
    }

    fn key(user: &str, pair: &str) -> Result<(String, String), String> {
        if user.is_empty() {
            return Err("nobody is signed in".into());
        }
        if !pair.starts_with("stereo:") || pair.len() > 80 || pair.chars().any(|c| c.is_control()) {
            return Err("that is not a stereo pair id (the ids come from the camera list of stereo pairs, like stereo:video0)".into());
        }
        Ok((user.to_string(), pair.to_string()))
    }

    /// Match the newest pair if it is newer than the last analysis (or the calibration changed); run `f` over the result. The matching itself
    /// (about half a second at the camera's size) runs without the lock, so every other request keeps being answered meanwhile.
    fn with<T>(&self, user: &str, pair: &str, f: impl FnOnce(&mut Analysis, &mut PairState) -> Result<T, String>) -> Result<T, String> {
        let key = Self::key(user, pair)?;
        self.parts().ensure_loaded(user);
        let pic = self.source.latest(user, pair)?.ok_or("no picture of this pair yet: open the Stereo app (or a camera view of the pair) and allow the camera")?;
        let todo = {
            let mut all = lk(&self.st);
            let ps = all.entry(key.clone()).or_default();
            let fresh = ps.analysis.as_ref().is_some_and(|a| a.seq == pic.seq && a.cal_version == ps.cal_version);
            (!fresh).then(|| (ps.cal.clone(), ps.cal_version))
        };
        let made = match todo {
            Some((cal, version)) => Some(analyse(&pic, cal, version)?),
            None => None,
        };
        let mut all = lk(&self.st);
        let ps = all.entry(key).or_default();
        if let Some(a) = made {
            ps.analysis = Some(a);
        }
        let mut a = ps.analysis.take().ok_or("no analysis")?;
        let r = f(&mut a, ps);
        ps.analysis = Some(a);
        r
    }

    /// The view's poll in the real core: answer at once with the newest finished picture (None when it is not newer than `after`); a newer
    /// pair is matched by one thread of the core at a time, so a poll never waits for the matching and the matching never runs faster than
    /// it can finish.
    fn frame_in_background(&self, user: &str, pair: &str, pic: &Arc<PairPicture>, after: u64) -> Result<Option<StereoFrame>, String> {
        let key = Self::key(user, pair)?;
        self.parts().ensure_loaded(user);
        let mut all = lk(&self.st);
        let ps = all.entry(key.clone()).or_default();
        let fresh = ps.analysis.as_ref().is_some_and(|a| a.seq == pic.seq && a.cal_version == ps.cal_version);
        if !fresh && !ps.computing {
            ps.computing = true;
            let (st, pic, cal, version) = (self.st.clone(), pic.clone(), ps.cal.clone(), ps.cal_version);
            let job = key.clone();
            let spawned = std::thread::Builder::new().name("stereo-match".into()).spawn(move || {
                let out = analyse(&pic, cal, version);
                let mut all = lk(&st);
                let ps = all.entry(job).or_default();
                ps.computing = false;
                match out {
                    Ok(a) => {
                        ps.analysis = Some(a);
                        ps.error = None;
                    }
                    Err(e) => ps.error = Some(e),
                }
            });
            if let Err(e) = spawned {
                ps.computing = false;
                return Err(format!("the picture could not be worked out: {e}"));
            }
        }
        match &ps.analysis {
            Some(a) if a.seq > after => Ok(Some(frame_of(a))),
            Some(_) => Ok(None),
            None => ps.error.clone().map_or(Ok(None), Err),
        }
    }

    fn mark_info(a: &Analysis, id: u32, label: &str, bbox: [f32; 4], auto: bool) -> StereoMark {
        match depth::marks::read_box(&a.map, &a.cal, &bbox) {
            Ok(r) => StereoMark { id, label: label.to_string(), bbox, distance_mm: Some(r.distance_mm), plus_minus_mm: Some(r.plus_minus_mm), auto, note: a.cal.note().to_string() },
            Err(e) => StereoMark { id, label: label.to_string(), bbox, distance_mm: None, plus_minus_mm: None, auto, note: e },
        }
    }
}

impl Stereo for StereoCore {
    fn calibration(&self, user: &str, pair: &str) -> Result<StereoCalibration, String> {
        let key = Self::key(user, pair)?;
        self.parts().ensure_loaded(user);
        Ok(lk(&self.st).get(&key).and_then(|p| p.cal.clone()).unwrap_or_default())
    }

    fn set_calibration(&self, user: &str, pair: &str, c: &StereoCalibration) -> Result<StereoCalibration, String> {
        let key = Self::key(user, pair)?;
        let mut keep = c.clone();
        keep.to_depth(640)?;
        keep.calibrated = true;
        keep.note = depth::Calibration { calibrated: true, ..depth::Calibration::default() }.note().to_string();
        self.parts().ensure_loaded(user);
        let mut all = lk(&self.st);
        let ps = all.entry(key).or_default();
        ps.cal = Some(keep.clone());
        ps.cal_version += 1;
        drop(all);
        self.parts().persist(user);
        (self.audit)(user, "stereo.calibrate", &format!("{pair}: baseline {:.0} mm", keep.baseline_mm));
        Ok(keep)
    }

    fn reset_calibration(&self, user: &str, pair: &str) -> Result<StereoCalibration, String> {
        let key = Self::key(user, pair)?;
        self.parts().ensure_loaded(user);
        let mut all = lk(&self.st);
        let ps = all.entry(key).or_default();
        ps.cal = None;
        ps.cal_version += 1;
        drop(all);
        self.parts().persist(user);
        (self.audit)(user, "stereo.calibrate", &format!("{pair}: back to the default"));
        Ok(StereoCalibration::default())
    }

    fn calibrate_with_known(&self, user: &str, pair: &str, bbox: [f32; 4], known_mm: f32) -> Result<StereoCalibration, String> {
        let (cal, w) = self.with(user, pair, |a, ps| {
            let r = depth::marks::read_box(&a.map, &a.cal, &bbox)?;
            let new = a.cal.from_known_distance(r.median_disparity_px, known_mm, a.w)?;
            let mut s = StereoCalibration::from_depth(&new, a.w);
            s.note = new.note().to_string();
            ps.cal = Some(s.clone());
            ps.cal_version += 1;
            Ok((s, a.w))
        })?;
        let _ = w;
        self.parts().persist(user);
        (self.audit)(user, "stereo.calibrate", &format!("{pair}: with a known object at {:.0} mm", known_mm));
        Ok(cal)
    }

    fn frame(&self, user: &str, pair: &str, after: u64) -> Result<Option<StereoFrame>, String> {
        let pic = self.source.latest(user, pair)?;
        match pic {
            Some(p) if p.seq > after && self.runner => self.frame_in_background(user, pair, &p, after),
            Some(p) if p.seq > after => self.with(user, pair, |a, _| Ok(Some(frame_of(a)))),
            _ => Ok(None),
        }
    }

    fn distance_in(&self, user: &str, pair: &str, bbox: [f32; 4]) -> Result<DepthReading, String> {
        let r = self.with(user, pair, |a, _| {
            let r = depth::marks::read_box(&a.map, &a.cal, &bbox)?;
            Ok(DepthReading { distance_mm: r.distance_mm, plus_minus_mm: r.plus_minus_mm, valid_pct: r.valid_pct, spread_mm: [r.spread_mm.0, r.spread_mm.1], calibrated: a.cal.calibrated, note: a.cal.note().to_string() })
        })?;
        (self.audit)(user, "stereo.distance", pair);
        Ok(r)
    }

    fn mark(&self, user: &str, pair: &str, label: &str, bbox: [f32; 4]) -> Result<StereoMark, String> {
        let label = clean_label(label)?;
        depth::marks::check_box(&bbox)?;
        let key = Self::key(user, pair)?;
        {
            let all = lk(&self.st);
            if all.get(&key).is_some_and(|p| p.marks.len() >= MAX_STEREO_MARKS) {
                return Err(format!("{MAX_STEREO_MARKS} marks are the most for one pair: remove one first"));
            }
        }
        // the mark is kept even when there is no picture now (it follows the scene); its distance is read when there is one
        let id = {
            let mut all = lk(&self.st);
            let ps = all.entry(key).or_default();
            ps.next_id += 1;
            ps.marks.push((ps.next_id, label.clone(), bbox, false));
            ps.next_id
        };
        (self.audit)(user, "stereo.mark", &format!("{pair}: {label}"));
        Ok(self.with(user, pair, |a, _| Ok(Self::mark_info(a, id, &label, bbox, false))).unwrap_or(StereoMark {
            id,
            label,
            bbox,
            distance_mm: None,
            plus_minus_mm: None,
            auto: false,
            note: "no picture yet: the distance appears when the camera is open".into(),
        }))
    }

    fn auto_mark(&self, user: &str, pair: &str) -> Result<Vec<StereoMark>, String> {
        let out = self.with(user, pair, |a, ps| {
            let blobs = depth::marks::blobs(&a.map, &a.cal, &depth::marks::BlobParams::default());
            ps.marks.retain(|m| !m.3);
            let room = MAX_STEREO_MARKS.saturating_sub(ps.marks.len());
            let mut out = Vec::new();
            for (i, b) in blobs.iter().take(room.min(8)).enumerate() {
                ps.next_id += 1;
                let label = format!("object {}", i + 1);
                ps.marks.push((ps.next_id, label.clone(), b.bbox, true));
                out.push(Self::mark_info(a, ps.next_id, &label, b.bbox, true));
            }
            Ok(out)
        })?;
        (self.audit)(user, "stereo.mark", &format!("{pair}: {} found by themselves", out.len()));
        Ok(out)
    }

    fn unmark(&self, user: &str, pair: &str, id: u32) -> Result<(), String> {
        let key = Self::key(user, pair)?;
        let mut all = lk(&self.st);
        let ps = all.get_mut(&key).ok_or("there is no such mark")?;
        let n = ps.marks.len();
        ps.marks.retain(|m| m.0 != id);
        if ps.marks.len() == n {
            return Err("there is no such mark".into());
        }
        drop(all);
        (self.audit)(user, "stereo.unmark", pair);
        Ok(())
    }

    fn marks(&self, user: &str, pair: &str) -> Vec<StereoMark> {
        let Ok(key) = Self::key(user, pair) else { return Vec::new() };
        let kept: Vec<(u32, String, [f32; 4], bool)> = lk(&self.st).get(&key).map(|p| p.marks.clone()).unwrap_or_default();
        if kept.is_empty() {
            return Vec::new();
        }
        let live = self.with(user, pair, |a, _| Ok(kept.iter().map(|m| Self::mark_info(a, m.0, &m.1, m.2, m.3)).collect::<Vec<_>>()));
        live.unwrap_or_else(|e| kept.iter().map(|m| StereoMark { id: m.0, label: m.1.clone(), bbox: m.2, distance_mm: None, plus_minus_mm: None, auto: m.3, note: e.clone() }).collect())
    }

    fn lines(&self, user: &str, pair: &str) -> Result<Vec<LineInfo>, String> {
        let r = self.with::<Vec<LineInfo>>(user, pair, |a, _| {
            if a.lines.is_none() {
                a.lines = Some(depth::lines::find_lines(&a.left, &depth::lines::LineParams::default()));
            }
            let (w, h) = (a.w as f32, a.h as f32);
            Ok(a.lines.as_ref().map(|ls| ls.iter().map(|l| LineInfo { points: l.points.iter().map(|(u, v)| (u / w, v / h)).collect(), confidence: l.confidence, dashed: l.dashed, paint: paint_word(l.paint) }).collect()).unwrap_or_default())
        })?;
        (self.audit)(user, "stereo.lines", &format!("{pair}: {} found", r.len()));
        Ok(r)
    }

    fn ground_map(&self, user: &str, pair: &str) -> Result<GroundMapInfo, String> {
        let kept: Vec<(u32, String, [f32; 4], bool)> = Self::key(user, pair).ok().and_then(|k| lk(&self.st).get(&k).map(|p| p.marks.clone())).unwrap_or_default();
        let r = self.with::<GroundMapInfo>(user, pair, |a, _| {
            if a.lines.is_none() {
                a.lines = Some(depth::lines::find_lines(&a.left, &depth::lines::LineParams::default()));
            }
            let objects: Vec<MapObject> = kept
                .iter()
                .filter_map(|m| {
                    let r = depth::marks::read_box(&a.map, &a.cal, &m.2).ok()?;
                    let (x, z) = depth::ground::object_position(&m.2, r.distance_mm, &a.cal, a.w).ok()?;
                    Some(MapObject { label: m.1.clone(), x_m: x, z_m: z, distance_mm: r.distance_mm })
                })
                .collect();
            let none = |note: String| GroundMapInfo { ground: false, camera_height_m: None, lines: Vec::new(), lane: None, nearest_left_m: None, nearest_right_m: None, objects: objects.clone(), calibrated: a.cal.calibrated, note };
            let plane = match depth::ground::fit_plane(&a.map, &a.cal, &depth::ground::GroundParams::default()) {
                Ok(p) => p,
                Err(e) => return Ok(none(format!("{e}; {}", a.cal.note()))),
            };
            let lines = a.lines.clone().unwrap_or_default();
            let m = depth::ground::ground_map(&plane, &lines, &a.cal, a.w, a.h, FAR_MM / 1000.0)?;
            Ok(GroundMapInfo {
                ground: true,
                camera_height_m: Some(plane.height_m),
                lines: m.lines.iter().map(|l| MapLineInfo { points: l.points.clone(), confidence: l.confidence, dashed: l.dashed, paint: paint_word(l.paint), start_z_m: l.start_z_m, end_z_m: l.end_z_m }).collect(),
                lane: m.lane.as_ref().map(|l| LaneInfo { left_x_m: l.left_x_m, right_x_m: l.right_x_m, width_m: l.width_m, camera_offset_m: l.camera_offset_m, at_z_m: l.at_z_m }),
                nearest_left_m: m.nearest_left_m,
                nearest_right_m: m.nearest_right_m,
                objects,
                calibrated: a.cal.calibrated,
                note: m.note,
            })
        })?;
        (self.audit)(user, "stereo.map", &format!("{pair}: {} lines", r.lines.len()));
        Ok(r)
    }

    fn guided_start(&self, user: &str, pair: &str, board: &GuidedBoard) -> Result<GuidedStatus, String> {
        self.g_start(user, pair, board)
    }
    fn guided_decide(&self, user: &str, pair: &str, call: &str, yes: bool) -> Result<GuidedStatus, String> {
        self.g_decide(user, pair, call, yes)
    }
    fn guided_status(&self, user: &str, pair: &str) -> Result<GuidedStatus, String> {
        self.g_status(user, pair)
    }
    fn guided_stop(&self, user: &str, pair: &str) -> Result<GuidedStatus, String> {
        self.g_stop(user, pair)
    }
    fn guided_print(&self, user: &str, board: &GuidedBoard, letter: bool) -> Result<String, String> {
        self.g_print(user, board, letter)
    }
}

fn paint_word(p: depth::lines::Paint) -> String {
    match p {
        depth::lines::Paint::White => "white".into(),
        depth::lines::Paint::Yellow => "yellow".into(),
    }
}

/// The hook for a trained object detector (docs/development/DATASCI-TOOLKIT-K3S.md: an isolated k3s job, OpenCV or ONNX in a pod, the frame handed
/// over by a flow). Only the interface and a fake exist: the real detector is parked (row F-CAM-29). A detector returns boxes with a class name
/// and a score; [`detector::with_distances`] adds the distance from the depth map, so a detected "person" gets metres.
pub mod detector {
    use super::*;

    /// A box a detector found: fractions of the picture, a class name (device text, shown not trusted), a score 0.0 to 1.0.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct Detection {
        pub class: String,
        pub score: f32,
        pub bbox: [f32; 4],
    }

    /// What runs a detector. The real one hands one left picture to an isolated job through the core's flows (asking the person first, nothing
    /// leaves the machine) and reads the boxes back; the picture is handed over once and not kept.
    pub trait ObjectDetector: Send + Sync {
        fn detect(&self, user: &str, left_rgba: &[u8], width: usize, height: usize) -> Result<Vec<Detection>, String>;
    }

    /// The detector of a core that has none.
    pub struct NoDetector;
    impl ObjectDetector for NoDetector {
        fn detect(&self, _: &str, _: &[u8], _: usize, _: usize) -> Result<Vec<Detection>, String> {
            Err("no object detector is installed: objects are marked by hand or by distance (the trained detector is planned, F-CAM-29)".into())
        }
    }

    /// A scripted detector for tests.
    pub struct FakeDetector(pub Vec<Detection>);
    impl ObjectDetector for FakeDetector {
        fn detect(&self, _: &str, _: &[u8], _: usize, _: usize) -> Result<Vec<Detection>, String> {
            Ok(self.0.clone())
        }
    }

    /// Detections with the distance inside each box (None where the box has no depth), keeping only scores of `min_score` and above.
    pub fn with_distances(map: &DisparityMap, cal: &depth::Calibration, found: &[Detection], min_score: f32) -> Vec<(Detection, Option<f32>)> {
        found.iter().filter(|d| d.score >= min_score).map(|d| (d.clone(), depth::marks::read_box(map, cal, &d.bbox).ok().map(|r| r.distance_mm))).collect()
    }
}

#[path = "stereo_guided.rs"]
mod guided;

#[cfg(test)]
#[path = "stereo_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "stereo_guided_tests.rs"]
mod guided_tests;

#[cfg(test)]
#[path = "stereo_lag_tests.rs"]
mod lag_tests;
