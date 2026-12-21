//! The stereo port: what an SDK app is handed so it can show distances, marks and a road map from a stereo camera (see
//! [`crate::stereoview::StereoView`]). Like the other ports it holds no device access: the pictures come from a camera view the person already
//! allowed (the app shows one beside this view), and the arithmetic is the core's (`iyakki_core_api::stereo`). The types are the SDK's own copies
//! of the core's, so this crate depends on no other IYAKKI crate; the host maps them. [`MemStereo`] is the in-memory port for tests and the
//! browser preview: scripted answers under the same rules (labels cleaned, a mark limit, a refusal sentence when no camera is open).

use std::cell::RefCell;
use std::rc::Rc;

use crate::canvas::Image;

pub type StereoResult<T> = Result<T, String>;
/// The sentence for a host that has no stereo depth.
pub const UNAVAILABLE: &str = "Stereo depth is not available here.";
pub const MAX_MARKS: usize = 16;
pub const MAX_LABEL: usize = 40;
/// The words the person reads beside a distance that was not calibrated.
pub const ESTIMATE: &str = "estimate only: the camera is not calibrated yet";

#[derive(Clone, Debug, PartialEq)]
pub struct Pair {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Calib {
    pub focal_px: Option<f32>,
    pub focal_width: u32,
    pub fov_deg: Option<f32>,
    pub baseline_mm: f32,
    pub calibrated: bool,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub distance_mm: f32,
    pub plus_minus_mm: f32,
    pub valid_pct: u8,
    pub calibrated: bool,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub id: u32,
    pub label: String,
    /// Left, top, right, bottom, 0.0 to 1.0.
    pub bbox: [f32; 4],
    pub distance_mm: Option<f32>,
    pub plus_minus_mm: Option<f32>,
    pub auto: bool,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MapLine {
    /// (x metres right of the camera, z metres ahead).
    pub points: Vec<(f32, f32)>,
    pub confidence: f32,
    pub dashed: bool,
    pub paint: String,
    pub start_z_m: f32,
    pub end_z_m: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lane {
    pub left_x_m: f32,
    pub right_x_m: f32,
    pub width_m: f32,
    pub camera_offset_m: f32,
    pub at_z_m: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MapObject {
    pub label: String,
    pub x_m: f32,
    pub z_m: f32,
    pub distance_mm: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GroundMap {
    pub ground: bool,
    pub camera_height_m: Option<f32>,
    pub lines: Vec<MapLine>,
    pub lane: Option<Lane>,
    pub objects: Vec<MapObject>,
    pub calibrated: bool,
    pub note: String,
}

/// A line in the picture (points 0.0 to 1.0).
#[derive(Clone, Debug, PartialEq)]
pub struct PicLine {
    pub points: Vec<(f32, f32)>,
    pub dashed: bool,
}

/// One look: both eyes and the depth picture, RGBA images of one size.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub seq: u64,
    pub left: Image,
    pub right: Image,
    pub depth: Image,
    pub near_mm: f32,
    pub far_mm: f32,
}

/// The printed board and the number of pairs of a guided calibration. The default is the board the app prints: 7 x 10 squares (6 x 9 inner
/// corners) of 25 mm, and 28 pairs; a person changes it only in the Advanced fold.
#[derive(Clone, Debug, PartialEq)]
pub struct CalBoard {
    pub inner_cols: u32,
    pub inner_rows: u32,
    pub square_mm: f32,
    pub pairs: u32,
}

impl Default for CalBoard {
    fn default() -> CalBoard {
        CalBoard { inner_cols: 9, inner_rows: 6, square_mm: 25.0, pairs: 28 }
    }
}

impl CalBoard {
    /// Squares across and down as a person counts them on the paper, like `7 x 10`.
    pub fn squares(&self) -> (u32, u32) {
        (self.inner_cols.min(self.inner_rows) + 1, self.inner_cols.max(self.inner_rows) + 1)
    }
}

/// Where a guided calibration is (the core's `GuidedPhase`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CalPhase {
    #[default]
    Idle,
    /// The one card is shown.
    Asking,
    /// The core takes the pairs itself from the live pictures.
    Running,
    Calibrating,
    Done,
    Stopped,
    Failed,
}

/// What a guided calibration shows now (the core's `GuidedStatus`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CalRun {
    pub phase: CalPhase,
    /// The card to answer while `phase` is `Asking`.
    pub call: Option<String>,
    pub card: String,
    pub taken: u32,
    pub target: u32,
    /// One line, like `Picture 7 of 28 - hold still`.
    pub line: String,
    pub hints: Vec<String>,
    /// Why the last picture was refused.
    pub refused: Option<String>,
    /// The result in words, or why it failed.
    pub result: Option<String>,
    pub take_more: bool,
    pub baseline_mm: Option<f32>,
    pub focal_px: Option<f32>,
    pub error_px: Option<f32>,
    /// The size of each eye the run reads, in words, like `each eye 800 x 600 pixels`.
    pub mode: Option<String>,
    /// While running: how wide the board was seen in the last picture against the width needed, or that none was seen.
    pub seen: Option<String>,
    /// Why the run waits and what comes next, with its countdown: `Waiting for the board: looking again in 3 s`.
    pub waiting_reason: Option<String>,
    pub seconds_to_next: Option<u32>,
    /// Whole seconds since the last good picture (or the start).
    pub since_good_s: Option<u32>,
    /// A gentle hint after 20 s without a board.
    pub waiting_hint: Option<String>,
}

impl CalRun {
    /// The card is shown or the core is at work (Stop applies).
    pub fn live(&self) -> bool {
        matches!(self.phase, CalPhase::Asking | CalPhase::Running | CalPhase::Calibrating)
    }
}

pub trait StereoPort {
    /// The stereo pairs of this computer's cameras that the person may use. Free.
    fn pairs(&mut self) -> StereoResult<Vec<Pair>> {
        Err(UNAVAILABLE.into())
    }
    fn calibration(&mut self, _pair: &str) -> StereoResult<Calib> {
        Err(UNAVAILABLE.into())
    }
    fn set_calibration(&mut self, _pair: &str, _c: &Calib) -> StereoResult<Calib> {
        Err(UNAVAILABLE.into())
    }
    fn reset_calibration(&mut self, _pair: &str) -> StereoResult<Calib> {
        Err(UNAVAILABLE.into())
    }
    fn calibrate_with_known(&mut self, _pair: &str, _bbox: [f32; 4], _known_mm: f32) -> StereoResult<Calib> {
        Err(UNAVAILABLE.into())
    }
    /// The newest look above `after`; None: nothing new.
    fn frame(&mut self, _pair: &str, _after: u64) -> StereoResult<Option<Frame>> {
        Err(UNAVAILABLE.into())
    }
    fn distance_in(&mut self, _pair: &str, _bbox: [f32; 4]) -> StereoResult<Reading> {
        Err(UNAVAILABLE.into())
    }
    fn mark(&mut self, _pair: &str, _label: &str, _bbox: [f32; 4]) -> StereoResult<Mark> {
        Err(UNAVAILABLE.into())
    }
    fn auto_mark(&mut self, _pair: &str) -> StereoResult<Vec<Mark>> {
        Err(UNAVAILABLE.into())
    }
    fn unmark(&mut self, _pair: &str, _id: u32) -> StereoResult<()> {
        Err(UNAVAILABLE.into())
    }
    fn marks(&mut self, _pair: &str) -> Vec<Mark> {
        Vec::new()
    }
    fn lines(&mut self, _pair: &str) -> StereoResult<Vec<PicLine>> {
        Err(UNAVAILABLE.into())
    }
    fn ground_map(&mut self, _pair: &str) -> StereoResult<GroundMap> {
        Err(UNAVAILABLE.into())
    }
    /// Start a guided calibration: the core shows ONE card; nothing is looked at before the yes.
    fn guided_start(&mut self, _pair: &str, _board: &CalBoard) -> StereoResult<CalRun> {
        Err(UNAVAILABLE.into())
    }
    /// The person's answer to that card (their own press).
    fn guided_decide(&mut self, _pair: &str, _call: &str, _yes: bool) -> StereoResult<CalRun> {
        Err(UNAVAILABLE.into())
    }
    /// Where the run is. Free.
    fn guided_status(&mut self, _pair: &str) -> StereoResult<CalRun> {
        Err(UNAVAILABLE.into())
    }
    /// Stop: nothing is kept.
    fn guided_stop(&mut self, _pair: &str) -> StereoResult<CalRun> {
        Err(UNAVAILABLE.into())
    }
    /// Save the board file to print (A4, or US Letter when `letter`); the sentence says where and how to print it.
    fn guided_print(&mut self, _board: &CalBoard, _letter: bool) -> StereoResult<String> {
        Err(UNAVAILABLE.into())
    }
}

/// The port of a host with no stereo depth.
pub struct NoStereo;
impl StereoPort for NoStereo {}

struct Mem {
    pairs: Vec<Pair>,
    open: bool,
    frame: Option<Frame>,
    calib: Calib,
    reading: Option<Reading>,
    marks: Vec<Mark>,
    next: u32,
    lines: Vec<PicLine>,
    map: Option<GroundMap>,
    calls: Vec<String>,
    run: CalRun,
    script: std::collections::VecDeque<CalRun>,
    cards: u32,
}

/// The in-memory port: scripted pictures and answers, the core's rules for labels and limits, every call recorded. Clone it: one clone goes to
/// the view, the other stays with the test.
#[derive(Clone)]
pub struct MemStereo {
    st: Rc<RefCell<Mem>>,
}

fn default_calib() -> Calib {
    Calib { focal_px: None, focal_width: 0, fov_deg: Some(70.0), baseline_mm: 60.0, calibrated: false, note: ESTIMATE.into() }
}

impl MemStereo {
    pub fn new() -> MemStereo {
        MemStereo { st: Rc::new(RefCell::new(Mem { pairs: Vec::new(), open: true, frame: None, calib: default_calib(), reading: None, marks: Vec::new(), next: 0, lines: Vec::new(), map: None, calls: Vec::new(), run: CalRun::default(), script: Default::default(), cards: 0 })) }
    }
    pub fn add_pair(&self, id: &str, name: &str) {
        self.st.borrow_mut().pairs.push(Pair { id: id.into(), name: name.into() });
    }
    /// The camera is open (a view the person allowed): `false` makes every read say so.
    pub fn set_open(&self, open: bool) {
        self.st.borrow_mut().open = open;
    }
    pub fn set_frame(&self, f: Frame) {
        self.st.borrow_mut().frame = Some(f);
    }
    /// What every `distance_in` answers (a plain number, no arithmetic: the arithmetic is the core's).
    pub fn set_reading(&self, distance_mm: f32, plus_minus_mm: f32) {
        let mut s = self.st.borrow_mut();
        let c = s.calib.calibrated;
        s.reading = Some(Reading { distance_mm, plus_minus_mm, valid_pct: 90, calibrated: c, note: if c { "calibrated by the person".into() } else { ESTIMATE.into() } });
    }
    pub fn set_lines(&self, l: Vec<PicLine>) {
        self.st.borrow_mut().lines = l;
    }
    pub fn set_map(&self, m: GroundMap) {
        self.st.borrow_mut().map = Some(m);
    }
    /// What the next `guided_status` calls answer while a run is running, one each (the core's steps, scripted).
    pub fn push_guided(&self, r: CalRun) {
        self.st.borrow_mut().script.push_back(r);
    }
    /// The guided run as the port holds it now.
    pub fn guided(&self) -> CalRun {
        self.st.borrow().run.clone()
    }
    pub fn calls(&self) -> Vec<String> {
        self.st.borrow().calls.clone()
    }
    fn gate(&self, call: &str) -> StereoResult<()> {
        let mut s = self.st.borrow_mut();
        s.calls.push(call.into());
        if s.open {
            Ok(())
        } else {
            Err("no picture of this pair yet: open the camera and allow it".into())
        }
    }
}

impl Default for MemStereo {
    fn default() -> MemStereo {
        MemStereo::new()
    }
}

fn check_box(b: &[f32; 4]) -> StereoResult<()> {
    if b.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)) && b[2] > b[0] && b[3] > b[1] {
        Ok(())
    } else {
        Err("a box is left, top, right, bottom as fractions of the picture".into())
    }
}

impl StereoPort for MemStereo {
    fn pairs(&mut self) -> StereoResult<Vec<Pair>> {
        Ok(self.st.borrow().pairs.clone())
    }
    fn calibration(&mut self, _pair: &str) -> StereoResult<Calib> {
        Ok(self.st.borrow().calib.clone())
    }
    fn set_calibration(&mut self, _pair: &str, c: &Calib) -> StereoResult<Calib> {
        if c.focal_px.is_some() == c.fov_deg.is_some() {
            return Err("give the focal length in pixels or the field of view, not both".into());
        }
        if !(1.0..=2000.0).contains(&c.baseline_mm) {
            return Err("a baseline (the distance between the two lenses) is 1 to 2000 mm".into());
        }
        let mut s = self.st.borrow_mut();
        s.calls.push("set_calibration".into());
        s.calib = Calib { calibrated: true, note: "calibrated by the person".into(), ..c.clone() };
        Ok(s.calib.clone())
    }
    fn reset_calibration(&mut self, _pair: &str) -> StereoResult<Calib> {
        let mut s = self.st.borrow_mut();
        s.calls.push("reset_calibration".into());
        s.calib = default_calib();
        Ok(s.calib.clone())
    }
    fn calibrate_with_known(&mut self, _pair: &str, bbox: [f32; 4], known_mm: f32) -> StereoResult<Calib> {
        self.gate("calibrate_with_known")?;
        check_box(&bbox)?;
        if !(100.0..=100_000.0).contains(&known_mm) {
            return Err("the known distance is 0.1 to 100 metres".into());
        }
        let mut s = self.st.borrow_mut();
        let focal = s.reading.as_ref().map(|r| r.distance_mm).unwrap_or(known_mm);
        // scripted: the focal length scales with how far the scripted reading was from the known distance
        let f = 500.0 * known_mm / focal.max(1.0);
        s.calib = Calib { focal_px: Some(f), focal_width: 320, fov_deg: None, baseline_mm: s.calib.baseline_mm, calibrated: true, note: "calibrated by the person".into() };
        Ok(s.calib.clone())
    }
    fn frame(&mut self, _pair: &str, after: u64) -> StereoResult<Option<Frame>> {
        self.gate("frame")?;
        Ok(self.st.borrow().frame.clone().filter(|f| f.seq > after))
    }
    fn distance_in(&mut self, _pair: &str, bbox: [f32; 4]) -> StereoResult<Reading> {
        self.gate("distance_in")?;
        check_box(&bbox)?;
        self.st.borrow().reading.clone().ok_or_else(|| "only 0 percent of the marked box has depth: mark a textured object".to_string())
    }
    fn mark(&mut self, pair: &str, label: &str, bbox: [f32; 4]) -> StereoResult<Mark> {
        check_box(&bbox)?;
        let label: String = label.chars().filter(|c| !c.is_control()).collect::<String>().trim().chars().take(MAX_LABEL).collect();
        if label.is_empty() {
            return Err("a mark needs a name".into());
        }
        let r = self.st.borrow().reading.clone();
        let mut s = self.st.borrow_mut();
        s.calls.push(format!("mark {pair}"));
        if s.marks.len() >= MAX_MARKS {
            return Err(format!("{MAX_MARKS} marks are the most for one pair: remove one first"));
        }
        s.next += 1;
        let m = Mark { id: s.next, label, bbox, distance_mm: r.as_ref().map(|r| r.distance_mm), plus_minus_mm: r.as_ref().map(|r| r.plus_minus_mm), auto: false, note: r.map(|r| r.note).unwrap_or_default() };
        s.marks.push(m.clone());
        Ok(m)
    }
    fn auto_mark(&mut self, _pair: &str) -> StereoResult<Vec<Mark>> {
        self.gate("auto_mark")?;
        let mut s = self.st.borrow_mut();
        s.marks.retain(|m| !m.auto);
        let r = s.reading.clone();
        s.next += 1;
        let m = Mark { id: s.next, label: "object 1".into(), bbox: [0.3, 0.3, 0.6, 0.7], distance_mm: r.as_ref().map(|r| r.distance_mm), plus_minus_mm: r.map(|r| r.plus_minus_mm), auto: true, note: String::new() };
        s.marks.push(m.clone());
        Ok(vec![m])
    }
    fn unmark(&mut self, _pair: &str, id: u32) -> StereoResult<()> {
        let mut s = self.st.borrow_mut();
        s.calls.push(format!("unmark {id}"));
        let n = s.marks.len();
        s.marks.retain(|m| m.id != id);
        if s.marks.len() == n {
            return Err("there is no such mark".into());
        }
        Ok(())
    }
    fn marks(&mut self, _pair: &str) -> Vec<Mark> {
        self.st.borrow().marks.clone()
    }
    fn lines(&mut self, _pair: &str) -> StereoResult<Vec<PicLine>> {
        self.gate("lines")?;
        Ok(self.st.borrow().lines.clone())
    }
    fn ground_map(&mut self, _pair: &str) -> StereoResult<GroundMap> {
        self.gate("ground_map")?;
        self.st.borrow().map.clone().ok_or_else(|| "no map yet".to_string())
    }
    fn guided_start(&mut self, pair: &str, b: &CalBoard) -> StereoResult<CalRun> {
        let mut s = self.st.borrow_mut();
        s.calls.push(format!("guided_start {pair} {}x{} {} mm {}", b.inner_cols, b.inner_rows, b.square_mm, b.pairs));
        if (b.inner_cols + b.inner_rows) % 2 == 0 {
            return Err("this board looks the same after a half turn: cover one row or column".into());
        }
        if !(5..=60).contains(&b.pairs) {
            return Err("a calibration takes 5 to 60 pairs".into());
        }
        if s.run.live() {
            return Ok(s.run.clone());
        }
        s.cards += 1;
        s.run = CalRun { phase: CalPhase::Asking, call: Some(format!("card-{}", s.cards)), card: format!("Calibrate the stereo camera {pair}? It takes {} pictures of the printed board (squares of 25 mm; the number of squares is found by itself) by itself and keeps the calibration for this camera.", b.pairs), target: b.pairs, line: "Answer the card to start the calibration".into(), ..CalRun::default() };
        Ok(s.run.clone())
    }
    fn guided_decide(&mut self, _pair: &str, call: &str, yes: bool) -> StereoResult<CalRun> {
        let mut s = self.st.borrow_mut();
        s.calls.push(format!("guided_decide {call} {yes}"));
        if s.run.phase != CalPhase::Asking || s.run.call.as_deref() != Some(call) {
            return Err("there is no such calibration card to answer".into());
        }
        s.run.call = None;
        if yes {
            s.run.phase = CalPhase::Running;
            s.run.line = format!("Picture 1 of {} - waiting for a picture from the camera", s.run.target);
        } else {
            s.run.phase = CalPhase::Idle;
            s.run.line = "No calibration: you said no on the card.".into();
        }
        Ok(s.run.clone())
    }
    fn guided_status(&mut self, _pair: &str) -> StereoResult<CalRun> {
        let mut s = self.st.borrow_mut();
        if s.run.phase == CalPhase::Running {
            if let Some(next) = s.script.pop_front() {
                s.run = next;
            }
        }
        Ok(s.run.clone())
    }
    fn guided_stop(&mut self, _pair: &str) -> StereoResult<CalRun> {
        let mut s = self.st.borrow_mut();
        s.calls.push("guided_stop".into());
        if !s.run.live() {
            return Err("no calibration of yours runs on this camera".into());
        }
        s.run.phase = CalPhase::Stopped;
        s.run.call = None;
        s.run.line = format!("Stopped at {} of {} pictures - nothing was kept", s.run.taken, s.run.target);
        Ok(s.run.clone())
    }
    fn guided_print(&mut self, b: &CalBoard, letter: bool) -> StereoResult<String> {
        let (a, d) = b.squares();
        let name = format!("stereo-board-{a}x{d}-{}mm-{}.svg", b.square_mm.round() as u32, if letter { "letter" } else { "a4" });
        self.st.borrow_mut().calls.push(format!("guided_print {name}"));
        Ok(format!("Saved Documents/{name}. Print the board file at 100 percent (turn OFF fit to page)."))
    }
}
