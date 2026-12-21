//! The fake stereo facet (F-CAM-26): the same rules as the real one, because it IS the same implementation (`iyakki_core_api::stereo::StereoCore`)
//! over a scripted pair source. A test hands a pair of pictures to a person (`give`), or none (`take`), and reads what the core audited.

use iyakki_core_api::stereo::{AuditFn, GroundMapInfo, GuidedBoard, GuidedStatus, LineInfo, PairPicture, PairSource, Stereo, StereoCalibration, StereoCore, StereoFrame, StereoMark, DepthReading};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Pairs {
    by_user: Mutex<BTreeMap<String, Arc<PairPicture>>>,
}

impl PairSource for Pairs {
    fn latest(&self, user: &str, _pair: &str) -> Result<Option<Arc<PairPicture>>, String> {
        Ok(self.by_user.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(user).cloned())
    }
}

pub struct FakeStereo {
    pairs: Arc<Pairs>,
    log: Arc<Mutex<Vec<String>>>,
    /// The files the core was asked to save (the board to print): `(user, name, bytes)`, kept in memory, never written.
    saved: Arc<Mutex<Vec<(String, String, usize)>>>,
    core: StereoCore,
}

impl Default for FakeStereo {
    fn default() -> FakeStereo {
        let pairs = Arc::new(Pairs::default());
        let log: Arc<Mutex<Vec<String>>> = Arc::default();
        let l2 = log.clone();
        let audit: AuditFn = Arc::new(move |u, e, d| l2.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(format!("{u} {e} {d}")));
        let saved: Arc<Mutex<Vec<(String, String, usize)>>> = Arc::default();
        let s2 = saved.clone();
        let files: iyakki_core_api::stereo::SaveFileFn = Arc::new(move |u: &str, name: &str, bytes: &[u8]| {
            s2.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((u.to_string(), name.to_string(), bytes.len()));
            Ok(format!("Documents/{name}"))
        });
        FakeStereo { core: StereoCore::new(pairs.clone(), audit).with_files(files), pairs, log, saved }
    }
}

impl FakeStereo {
    /// The person's camera view now shows this pair (RGBA eyes of the same size).
    pub fn give(&self, user: &str, p: PairPicture) {
        self.pairs.by_user.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(user.to_string(), Arc::new(p));
    }
    /// The person's camera view closed.
    pub fn take(&self, user: &str) {
        self.pairs.by_user.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(user);
    }
    /// The files saved for printing, in order.
    pub fn saved(&self) -> Vec<(String, String, usize)> {
        self.saved.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }
    /// What the core audited, in order (`user event detail`).
    pub fn audit(&self) -> Vec<String> {
        self.log.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }
}

impl Stereo for FakeStereo {
    fn calibration(&self, u: &str, p: &str) -> Result<StereoCalibration, String> {
        self.core.calibration(u, p)
    }
    fn set_calibration(&self, u: &str, p: &str, c: &StereoCalibration) -> Result<StereoCalibration, String> {
        self.core.set_calibration(u, p, c)
    }
    fn reset_calibration(&self, u: &str, p: &str) -> Result<StereoCalibration, String> {
        self.core.reset_calibration(u, p)
    }
    fn calibrate_with_known(&self, u: &str, p: &str, b: [f32; 4], k: f32) -> Result<StereoCalibration, String> {
        self.core.calibrate_with_known(u, p, b, k)
    }
    fn frame(&self, u: &str, p: &str, after: u64) -> Result<Option<StereoFrame>, String> {
        self.core.frame(u, p, after)
    }
    fn distance_in(&self, u: &str, p: &str, b: [f32; 4]) -> Result<DepthReading, String> {
        self.core.distance_in(u, p, b)
    }
    fn mark(&self, u: &str, p: &str, l: &str, b: [f32; 4]) -> Result<StereoMark, String> {
        self.core.mark(u, p, l, b)
    }
    fn auto_mark(&self, u: &str, p: &str) -> Result<Vec<StereoMark>, String> {
        self.core.auto_mark(u, p)
    }
    fn unmark(&self, u: &str, p: &str, id: u32) -> Result<(), String> {
        self.core.unmark(u, p, id)
    }
    fn marks(&self, u: &str, p: &str) -> Vec<StereoMark> {
        self.core.marks(u, p)
    }
    fn lines(&self, u: &str, p: &str) -> Result<Vec<LineInfo>, String> {
        self.core.lines(u, p)
    }
    fn ground_map(&self, u: &str, p: &str) -> Result<GroundMapInfo, String> {
        self.core.ground_map(u, p)
    }
    fn guided_start(&self, u: &str, p: &str, b: &GuidedBoard) -> Result<GuidedStatus, String> {
        self.core.guided_start(u, p, b)
    }
    fn guided_decide(&self, u: &str, p: &str, call: &str, yes: bool) -> Result<GuidedStatus, String> {
        self.core.guided_decide(u, p, call, yes)
    }
    fn guided_status(&self, u: &str, p: &str) -> Result<GuidedStatus, String> {
        self.core.guided_status(u, p)
    }
    fn guided_stop(&self, u: &str, p: &str) -> Result<GuidedStatus, String> {
        self.core.guided_stop(u, p)
    }
    fn guided_print(&self, u: &str, b: &GuidedBoard, letter: bool) -> Result<String, String> {
        self.core.guided_print(u, b, letter)
    }
}

/// A synthetic pair for tests of the layers above: a wall at 10 m with a near box at 2 m and a mid box at 5 m (320 x 140, focal 500 px, baseline 100 mm
/// when calibrated with [`known_calibration`]). Exact by construction; no camera.
pub fn boxes_pair(seq: u64) -> PairPicture {
    let (l, r) = iyakki_depth::synth::Scene::plane(320, 140, 5.0).with_rect(60, 30, 140, 100, 25.0).with_rect(200, 40, 290, 110, 10.0).render();
    let rgba = |g: &iyakki_depth::Gray| g.px.iter().flat_map(|v| [*v, *v, *v, 255]).collect::<Vec<u8>>();
    PairPicture { seq, width: 320, height: 140, left: rgba(&l), right: rgba(&r) }
}

/// The calibration that makes [`boxes_pair`] read true: near box 2.0 m, mid box 5.0 m, wall 10 m.
pub fn known_calibration() -> StereoCalibration {
    StereoCalibration { focal_px: Some(500.0), focal_width: 320, fov_deg: None, baseline_mm: 100.0, calibrated: false, note: String::new() }
}
