//! The SDK's `StereoPort` over the core's stereo facet (`cx.core.stereo()`, F-CAM-26), for one person: what the STEREO app gets so that it can show
//! distances, marks and the road map. The port only maps types; the core decides everything (which pair, the picture only from a camera view the
//! person allowed, the arithmetic, the limits, the audit lines), so a refusal arrives here as a sentence and is handed to the app. The list of pairs is
//! the camera facet's (`Cameras::stereo_pairs`).

use std::sync::Arc;

use iyakki_core_api::stereo as api;
use iyakki_core_api::Core;
use iyakki_ui_sdk::canvas::{Image, ImageFormat};
use iyakki_ui_sdk::stereo as sdk;

pub struct CoreStereoPort {
    core: Arc<dyn Core>,
    user: String,
    app: String,
    /// The picture numbers the app has seen: a look for the same number is not asked again.
    seq: u64,
}

impl CoreStereoPort {
    pub fn new(core: Arc<dyn Core>, user: &str, app: &str) -> CoreStereoPort {
        CoreStereoPort { core, user: user.into(), app: app.into(), seq: 0 }
    }
}

fn calib_out(c: api::StereoCalibration) -> sdk::Calib {
    sdk::Calib { focal_px: c.focal_px, focal_width: c.focal_width, fov_deg: c.fov_deg, baseline_mm: c.baseline_mm, calibrated: c.calibrated, note: c.note }
}

fn calib_in(c: &sdk::Calib) -> api::StereoCalibration {
    api::StereoCalibration { focal_px: c.focal_px, focal_width: c.focal_width, fov_deg: c.fov_deg, baseline_mm: c.baseline_mm, calibrated: c.calibrated, note: String::new() }
}

fn mark_out(m: api::StereoMark) -> sdk::Mark {
    sdk::Mark { id: m.id, label: m.label, bbox: m.bbox, distance_mm: m.distance_mm, plus_minus_mm: m.plus_minus_mm, auto: m.auto, note: m.note }
}

fn image(w: u32, h: u32, seq: u64, data: &Arc<Vec<u8>>) -> Image {
    Image { format: ImageFormat::Rgba, width: w, height: h, seq, data: data.clone() }
}

fn board_in(b: &sdk::CalBoard) -> api::GuidedBoard {
    api::GuidedBoard { inner_cols: b.inner_cols, inner_rows: b.inner_rows, square_mm: b.square_mm, pairs: b.pairs }
}

fn run_out(r: api::GuidedStatus) -> sdk::CalRun {
    let phase = match r.phase {
        api::GuidedPhase::Idle => sdk::CalPhase::Idle,
        api::GuidedPhase::Asking => sdk::CalPhase::Asking,
        api::GuidedPhase::Running => sdk::CalPhase::Running,
        api::GuidedPhase::Calibrating => sdk::CalPhase::Calibrating,
        api::GuidedPhase::Done => sdk::CalPhase::Done,
        api::GuidedPhase::Stopped => sdk::CalPhase::Stopped,
        api::GuidedPhase::Failed => sdk::CalPhase::Failed,
    };
    sdk::CalRun { phase, call: r.call, card: r.card, taken: r.taken, target: r.target, line: r.line, hints: r.hints, refused: r.refused, result: r.result, take_more: r.take_more, baseline_mm: r.baseline_mm, focal_px: r.focal_px, error_px: r.error_px, mode: r.mode, seen: r.seen, waiting_reason: r.waiting_reason, seconds_to_next: r.seconds_to_next, since_good_s: r.since_good_s, waiting_hint: r.waiting_hint }
}

/// A core that has no stereo says so in one sentence.
fn refused(e: String) -> String {
    if e.contains("no stereo depth") { sdk::UNAVAILABLE.to_string() } else { e }
}

impl sdk::StereoPort for CoreStereoPort {
    fn pairs(&mut self) -> sdk::StereoResult<Vec<sdk::Pair>> {
        Ok(self.core.cameras().stereo_pairs(&self.user, &self.app).into_iter().map(|p| sdk::Pair { id: p.id, name: p.name }).collect())
    }
    fn calibration(&mut self, pair: &str) -> sdk::StereoResult<sdk::Calib> {
        self.core.stereo().calibration(&self.user, pair).map(calib_out).map_err(refused)
    }
    fn set_calibration(&mut self, pair: &str, c: &sdk::Calib) -> sdk::StereoResult<sdk::Calib> {
        self.core.stereo().set_calibration(&self.user, pair, &calib_in(c)).map(calib_out).map_err(refused)
    }
    fn reset_calibration(&mut self, pair: &str) -> sdk::StereoResult<sdk::Calib> {
        self.core.stereo().reset_calibration(&self.user, pair).map(calib_out).map_err(refused)
    }
    fn calibrate_with_known(&mut self, pair: &str, bbox: [f32; 4], known_mm: f32) -> sdk::StereoResult<sdk::Calib> {
        self.core.stereo().calibrate_with_known(&self.user, pair, bbox, known_mm).map(calib_out).map_err(refused)
    }
    fn frame(&mut self, pair: &str, after: u64) -> sdk::StereoResult<Option<sdk::Frame>> {
        let f = self.core.stereo().frame(&self.user, pair, after.max(self.seq)).map_err(refused)?;
        Ok(f.map(|f| {
            self.seq = f.seq;
            sdk::Frame { seq: f.seq, left: image(f.width, f.height, f.seq, &f.left), right: image(f.width, f.height, f.seq, &f.right), depth: image(f.width, f.height, f.seq, &f.depth), near_mm: f.near_mm, far_mm: f.far_mm }
        }))
    }
    fn distance_in(&mut self, pair: &str, bbox: [f32; 4]) -> sdk::StereoResult<sdk::Reading> {
        self.core.stereo().distance_in(&self.user, pair, bbox).map(|r| sdk::Reading { distance_mm: r.distance_mm, plus_minus_mm: r.plus_minus_mm, valid_pct: r.valid_pct, calibrated: r.calibrated, note: r.note }).map_err(refused)
    }
    fn mark(&mut self, pair: &str, label: &str, bbox: [f32; 4]) -> sdk::StereoResult<sdk::Mark> {
        self.core.stereo().mark(&self.user, pair, label, bbox).map(mark_out).map_err(refused)
    }
    fn auto_mark(&mut self, pair: &str) -> sdk::StereoResult<Vec<sdk::Mark>> {
        self.core.stereo().auto_mark(&self.user, pair).map(|v| v.into_iter().map(mark_out).collect()).map_err(refused)
    }
    fn unmark(&mut self, pair: &str, id: u32) -> sdk::StereoResult<()> {
        self.core.stereo().unmark(&self.user, pair, id).map_err(refused)
    }
    fn marks(&mut self, pair: &str) -> Vec<sdk::Mark> {
        self.core.stereo().marks(&self.user, pair).into_iter().map(mark_out).collect()
    }
    fn lines(&mut self, pair: &str) -> sdk::StereoResult<Vec<sdk::PicLine>> {
        self.core.stereo().lines(&self.user, pair).map(|v| v.into_iter().map(|l| sdk::PicLine { points: l.points, dashed: l.dashed }).collect()).map_err(refused)
    }
    fn ground_map(&mut self, pair: &str) -> sdk::StereoResult<sdk::GroundMap> {
        self.core.stereo().ground_map(&self.user, pair).map_err(refused).map(|m| sdk::GroundMap {
            ground: m.ground,
            camera_height_m: m.camera_height_m,
            lines: m.lines.into_iter().map(|l| sdk::MapLine { points: l.points, confidence: l.confidence, dashed: l.dashed, paint: l.paint, start_z_m: l.start_z_m, end_z_m: l.end_z_m }).collect(),
            lane: m.lane.map(|l| sdk::Lane { left_x_m: l.left_x_m, right_x_m: l.right_x_m, width_m: l.width_m, camera_offset_m: l.camera_offset_m, at_z_m: l.at_z_m }),
            objects: m.objects.into_iter().map(|o| sdk::MapObject { label: o.label, x_m: o.x_m, z_m: o.z_m, distance_mm: o.distance_mm }).collect(),
            calibrated: m.calibrated,
            note: m.note,
        })
    }
    fn guided_start(&mut self, pair: &str, board: &sdk::CalBoard) -> sdk::StereoResult<sdk::CalRun> {
        self.core.stereo().guided_start(&self.user, pair, &board_in(board)).map(run_out).map_err(refused)
    }
    fn guided_decide(&mut self, pair: &str, call: &str, yes: bool) -> sdk::StereoResult<sdk::CalRun> {
        self.core.stereo().guided_decide(&self.user, pair, call, yes).map(run_out).map_err(refused)
    }
    fn guided_status(&mut self, pair: &str) -> sdk::StereoResult<sdk::CalRun> {
        self.core.stereo().guided_status(&self.user, pair).map(run_out).map_err(refused)
    }
    fn guided_stop(&mut self, pair: &str) -> sdk::StereoResult<sdk::CalRun> {
        self.core.stereo().guided_stop(&self.user, pair).map(run_out).map_err(refused)
    }
    fn guided_print(&mut self, board: &sdk::CalBoard, letter: bool) -> sdk::StereoResult<String> {
        self.core.stereo().guided_print(&self.user, &board_in(board), letter).map_err(refused)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_core_api::cameras::StereoInfo;
    use iyakki_core_fake::FakeCam;
    use iyakki_core_fake::stereo::{boxes_pair, known_calibration};
    use iyakki_core_fake::FakeCore;
    use iyakki_ui_sdk::stereo::StereoPort;

    fn modes() -> Vec<iyakki_core_api::cameras::ModeInfo> {
        vec![iyakki_core_api::cameras::ModeInfo { width: 1920, height: 1080, format: "MJPEG".into(), fps: vec![30.0] }]
    }

    fn rig() -> (CoreStereoPort, Arc<FakeCore>) {
        let core = Arc::new(FakeCore::new());
        core.cameras_fake().add(FakeCam::new("usb:video0", "Stereo Camera (Left)", "ann").with_modes(modes()));
        core.cameras_fake().add(FakeCam::new("usb:video2", "Stereo Camera (Right)", "ann").with_modes(modes()));
        core.cameras_fake().add_pair(StereoInfo { id: "stereo:video0".into(), name: "Stereo Camera".into(), kind: "two_devices".into(), left: "usb:video0".into(), right: "usb:video2".into(), basis: "the names say left and right".into(), modes: modes() });
        (CoreStereoPort::new(core.clone(), "ann", "stereo"), core)
    }

    #[test]
    fn the_port_maps_the_core_facet_both_ways_and_hands_refusals_on_as_sentences() {
        let (mut p, core) = rig();
        assert_eq!(p.pairs().unwrap()[0].id, "stereo:video0");
        // no picture yet: nothing to show, and a read says how to get one (the core's sentence, unchanged)
        assert!(p.frame("stereo:video0", 0).unwrap().is_none());
        assert!(p.distance_in("stereo:video0", [0.25, 0.35, 0.4, 0.65]).unwrap_err().contains("camera"));
        core.stereo_fake().give("ann", boxes_pair(1));
        let k = known_calibration();
        let c = p.set_calibration("stereo:video0", &sdk::Calib { focal_px: k.focal_px, focal_width: k.focal_width, fov_deg: None, baseline_mm: k.baseline_mm, calibrated: false, note: String::new() }).unwrap();
        assert!(c.calibrated && c.note.contains("calibrated by the person"));
        let f = p.frame("stereo:video0", 0).unwrap().unwrap();
        assert_eq!((f.seq, f.left.width, f.left.height), (1, 320, 140));
        assert!(f.left.check().is_ok() && f.depth.check().is_ok());
        assert!(p.frame("stereo:video0", 0).unwrap().is_none(), "the same picture is not handed twice");
        let r = p.distance_in("stereo:video0", [0.25, 0.35, 0.4, 0.65]).unwrap();
        assert!((r.distance_mm - 2000.0).abs() < 60.0 && r.calibrated);
        let m = p.mark("stereo:video0", "chair", [0.25, 0.35, 0.4, 0.65]).unwrap();
        assert_eq!(p.marks("stereo:video0")[0].label, "chair");
        p.unmark("stereo:video0", m.id).unwrap();
        assert!(p.marks("stereo:video0").is_empty());
        assert!(p.auto_mark("stereo:video0").unwrap().len() >= 2);
        let known = p.calibrate_with_known("stereo:video0", [0.25, 0.35, 0.4, 0.65], 2000.0).unwrap();
        assert!(known.focal_px.is_some());
        assert!(p.lines("stereo:video0").unwrap().is_empty());
        assert!(!p.ground_map("stereo:video0").unwrap().ground, "a wall has no ground");
        assert!(p.reset_calibration("stereo:video0").unwrap().note.contains("estimate only"));
        // another person's port sees none of it
        let mut gus = CoreStereoPort::new(core.clone(), "gus", "stereo");
        assert!(gus.marks("stereo:video0").is_empty());
        assert!(gus.distance_in("stereo:video0", [0.25, 0.35, 0.4, 0.65]).is_err());
    }

    // F-STEREO-11/12 (written first): the wizard's calls reach the core's guided run unchanged, one card, and the answers come back mapped
    #[test]
    fn the_guided_calibration_calls_reach_the_core_and_come_back_mapped() {
        let (mut p, _core) = rig();
        let r = p.guided_start("stereo:video0", &sdk::CalBoard::default()).unwrap();
        assert_eq!(r.phase, sdk::CalPhase::Asking);
        assert!(r.card.contains("28") && r.target == 28, "{r:?}");
        let call = r.call.clone().unwrap();
        let mut gus = CoreStereoPort::new(_core.clone(), "gus", "stereo");
        assert!(gus.guided_decide("stereo:video0", &call, true).is_err(), "another person cannot answer the card");
        let y = p.guided_decide("stereo:video0", &call, true).unwrap();
        assert_eq!(y.phase, sdk::CalPhase::Running);
        let s = p.guided_status("stereo:video0").unwrap();
        assert!(s.line.starts_with("Picture 1 of 28"), "{}", s.line);
        assert_eq!(p.guided_stop("stereo:video0").unwrap().phase, sdk::CalPhase::Stopped);
        assert!(p.guided_start("stereo:video0", &sdk::CalBoard { square_mm: 30.0, ..sdk::CalBoard::default() }).unwrap_err().contains("25 mm"), "the square is fixed");
    }

}
