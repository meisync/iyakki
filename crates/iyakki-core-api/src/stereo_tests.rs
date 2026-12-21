use super::*;
use detector::{with_distances, Detection, FakeDetector, NoDetector, ObjectDetector};
use iyakki_depth::synth::{Road, RoadLine, Scene};
use iyakki_depth::{Gray, Rgb};

/// A source that hands the pair to one person only.
struct Scripted {
    user: &'static str,
    pic: Mutex<Option<Arc<PairPicture>>>,
}
impl Scripted {
    fn set(&self, p: Option<PairPicture>) {
        *self.pic.lock().unwrap() = p.map(Arc::new);
    }
}
impl PairSource for Scripted {
    fn latest(&self, user: &str, _pair: &str) -> Result<Option<Arc<PairPicture>>, String> {
        if user != self.user {
            return Err("that camera is not yours to watch".into());
        }
        Ok(self.pic.lock().unwrap().clone())
    }
}

fn rgba(g: &Gray) -> Vec<u8> {
    g.px.iter().flat_map(|v| [*v, *v, *v, 255]).collect()
}
fn rgba_of(c: &Rgb) -> Vec<u8> {
    c.px.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect()
}

const PAIR: &str = "stereo:video0";

fn boxes_picture(seq: u64) -> PairPicture {
    let (l, r) = Scene::plane(320, 140, 5.0).with_rect(60, 30, 140, 100, 25.0).with_rect(200, 40, 290, 110, 10.0).render();
    PairPicture { seq, width: 320, height: 140, left: rgba(&l), right: rgba(&r) }
}

fn known_cal() -> StereoCalibration {
    StereoCalibration { focal_px: Some(500.0), focal_width: 320, fov_deg: None, baseline_mm: 100.0, calibrated: false, note: String::new() }
}

fn core() -> (StereoCore, Arc<Scripted>, Arc<Mutex<Vec<String>>>) {
    let src = Arc::new(Scripted { user: "ann", pic: Mutex::new(None) });
    let log = Arc::new(Mutex::new(Vec::new()));
    let l2 = log.clone();
    let audit: AuditFn = Arc::new(move |u, e, d| l2.lock().unwrap().push(format!("{u} {e} {d}")));
    (StereoCore::new(src.clone(), audit), src, log)
}

#[test]
fn without_a_picture_every_read_says_how_to_get_one_and_a_bad_pair_id_is_refused() {
    let (c, _s, _l) = core();
    let e = c.distance_in("ann", PAIR, [0.1, 0.1, 0.5, 0.5]).unwrap_err();
    assert!(e.contains("open the Stereo app"), "{e}");
    assert!(c.lines("ann", PAIR).is_err() && c.ground_map("ann", PAIR).is_err());
    assert!(c.distance_in("ann", "video0", [0.1, 0.1, 0.5, 0.5]).unwrap_err().contains("not a stereo pair id"));
    assert!(c.distance_in("", PAIR, [0.1, 0.1, 0.5, 0.5]).unwrap_err().contains("nobody"));
    assert_eq!(c.frame("ann", PAIR, 0), Ok(None));
    assert!(NoStereo.calibration("ann", PAIR).is_err());
    assert!(NoStereo.marks("ann", PAIR).is_empty());
}

#[test]
fn a_distance_inside_a_box_is_read_with_its_error_and_the_estimate_sentence_until_calibrated() {
    let (c, s, _l) = core();
    s.set(Some(boxes_picture(1)));
    c.set_calibration("ann", PAIR, &known_cal()).unwrap();
    c.reset_calibration("ann", PAIR).unwrap();
    // default calibration: a distance is given, but flagged as an estimate
    let r = c.distance_in("ann", PAIR, [0.25, 0.35, 0.4, 0.65]).unwrap();
    assert!(!r.calibrated && r.note.contains("estimate only"), "{r:?}");
    // with the camera's real values the near box (disparity 25 px of a 320 px eye: 2.0 m) reads 2000 mm
    let cal = c.set_calibration("ann", PAIR, &known_cal()).unwrap();
    assert!(cal.calibrated);
    let r = c.distance_in("ann", PAIR, [0.25, 0.35, 0.4, 0.65]).unwrap();
    assert!((r.distance_mm - 2000.0).abs() < 60.0, "{r:?}");
    assert!(r.calibrated && r.plus_minus_mm > 0.0 && r.valid_pct > 70 && r.note.contains("calibrated by the person"));
    let far = c.distance_in("ann", PAIR, [0.68, 0.4, 0.88, 0.7]).unwrap();
    assert!((far.distance_mm - 5000.0).abs() < 150.0, "{far:?}");
}

#[test]
fn calibration_rules_one_focal_form_a_sane_baseline_and_a_known_object_fixes_the_focal_length() {
    let (c, s, log) = core();
    s.set(Some(boxes_picture(1)));
    let both = StereoCalibration { fov_deg: Some(70.0), ..known_cal() };
    assert!(c.set_calibration("ann", PAIR, &both).unwrap_err().contains("not both"));
    assert!(c.set_calibration("ann", PAIR, &StereoCalibration { baseline_mm: 0.0, ..known_cal() }).is_err());
    assert!(c.set_calibration("ann", PAIR, &StereoCalibration { focal_width: 0, ..known_cal() }).unwrap_err().contains("eye width"));
    assert!(!c.calibration("ann", PAIR).unwrap().calibrated, "a refused change keeps the default");
    // the person measured the near box at 2 m, baseline 100 mm (default focal is wrong for this camera)
    c.set_calibration("ann", PAIR, &StereoCalibration { focal_px: Some(400.0), ..known_cal() }).unwrap();
    let wrong = c.distance_in("ann", PAIR, [0.25, 0.35, 0.4, 0.65]).unwrap().distance_mm;
    assert!((wrong - 1600.0).abs() < 60.0, "a wrong focal length shifts the distance: {wrong}");
    let fixed = c.calibrate_with_known("ann", PAIR, [0.25, 0.35, 0.4, 0.65], 2000.0).unwrap();
    assert!(fixed.calibrated && (fixed.focal_px.unwrap() - 500.0).abs() < 15.0, "{fixed:?}");
    let now = c.distance_in("ann", PAIR, [0.25, 0.35, 0.4, 0.65]).unwrap().distance_mm;
    assert!((now - 2000.0).abs() < 30.0, "{now}");
    // an unusable known distance or a box with no depth is refused in words
    assert!(c.calibrate_with_known("ann", PAIR, [0.25, 0.35, 0.4, 0.65], 3.0).is_err());
    assert!(c.calibrate_with_known("ann", PAIR, [0.0, 0.0, 0.02, 0.02], 2000.0).unwrap_err().contains("percent of the marked box"));
    assert!(log.lock().unwrap().iter().any(|l| l.contains("stereo.calibrate") && l.contains("known object")));
    assert!(log.lock().unwrap().iter().all(|l| !l.contains("rgba")), "names and numbers only");
}

#[test]
fn marks_keep_their_label_and_follow_the_picture_and_are_limited_cleaned_and_removable() {
    let (c, s, log) = core();
    s.set(Some(boxes_picture(1)));
    c.set_calibration("ann", PAIR, &known_cal()).unwrap();
    let m = c.mark("ann", PAIR, "  chair\u{7}  ", [0.25, 0.35, 0.4, 0.65]).unwrap();
    assert_eq!(m.label, "chair");
    assert!((m.distance_mm.unwrap() - 2000.0).abs() < 60.0 && !m.auto);
    assert_eq!(c.marks("ann", PAIR).len(), 1);
    assert!(c.mark("ann", PAIR, "   ", [0.1, 0.1, 0.2, 0.2]).is_err());
    assert!(c.mark("ann", PAIR, "x", [0.5, 0.5, 0.4, 0.9]).is_err());
    assert_eq!(c.mark("ann", PAIR, &"y".repeat(200), [0.0, 0.0, 0.02, 0.02]).unwrap().label.chars().count(), MAX_STEREO_LABEL);
    // a mark with no depth is kept and says why
    let bad = c.marks("ann", PAIR).into_iter().find(|m| m.label.starts_with('y')).unwrap();
    assert!(bad.distance_mm.is_none() && bad.note.contains("percent of the marked box"), "{bad:?}");
    // the scene moves: the mark's distance follows (new pair, the near box is now far)
    let (l, r) = Scene::plane(320, 140, 5.0).with_rect(60, 30, 140, 100, 10.0).render();
    s.set(Some(PairPicture { seq: 2, width: 320, height: 140, left: rgba(&l), right: rgba(&r) }));
    let d = c.marks("ann", PAIR).into_iter().find(|m| m.label == "chair").unwrap().distance_mm.unwrap();
    assert!((d - 5000.0).abs() < 150.0, "{d}");
    c.unmark("ann", PAIR, m.id).unwrap();
    assert!(c.unmark("ann", PAIR, m.id).is_err());
    for i in 0..MAX_STEREO_MARKS {
        let r = c.mark("ann", PAIR, &format!("m{i}"), [0.1, 0.1, 0.2, 0.2]);
        if r.is_err() {
            assert!(r.unwrap_err().contains("most for one pair"));
            break;
        }
    }
    assert!(c.marks("ann", PAIR).len() <= MAX_STEREO_MARKS);
    let l = log.lock().unwrap();
    assert!(l.iter().any(|x| x.starts_with("ann stereo.mark") && x.contains("chair")));
}

#[test]
fn automatic_marks_are_the_blobs_nearest_first_and_replace_the_earlier_automatic_ones_only() {
    let (c, s, _l) = core();
    s.set(Some(boxes_picture(1)));
    c.set_calibration("ann", PAIR, &known_cal()).unwrap();
    let by_hand = c.mark("ann", PAIR, "mine", [0.25, 0.35, 0.4, 0.65]).unwrap();
    let a = c.auto_mark("ann", PAIR).unwrap();
    assert!(a.len() >= 2 && a.iter().all(|m| m.auto && m.distance_mm.is_some()), "{a:?}");
    assert!((a[0].distance_mm.unwrap() - 2000.0).abs() < 80.0, "the nearest blob first: {:?}", a[0]);
    assert!(a.windows(2).all(|w| w[0].distance_mm <= w[1].distance_mm));
    let again = c.auto_mark("ann", PAIR).unwrap();
    let all = c.marks("ann", PAIR);
    assert_eq!(all.len(), again.len() + 1, "replaced, not doubled; the hand mark stays");
    assert!(all.iter().any(|m| m.id == by_hand.id));
}

#[test]
fn another_person_sees_none_of_it() {
    let (c, s, _l) = core();
    s.set(Some(boxes_picture(1)));
    c.set_calibration("ann", PAIR, &known_cal()).unwrap();
    c.mark("ann", PAIR, "mine", [0.25, 0.35, 0.4, 0.65]).unwrap();
    assert!(c.marks("gus", PAIR).is_empty());
    assert!(c.distance_in("gus", PAIR, [0.25, 0.35, 0.4, 0.65]).unwrap_err().contains("not yours"));
    assert!(!c.calibration("gus", PAIR).unwrap().calibrated);
}

#[test]
fn the_frame_carries_both_eyes_and_a_colour_depth_picture_and_waits_for_a_newer_one() {
    let (c, s, _l) = core();
    s.set(Some(boxes_picture(3)));
    c.set_calibration("ann", PAIR, &known_cal()).unwrap();
    let f = c.frame("ann", PAIR, 0).unwrap().unwrap();
    assert_eq!((f.seq, f.width, f.height), (3, 320, 140));
    assert!(f.left.len() == 320 * 140 * 4 && f.right.len() == f.left.len() && f.depth.len() == f.left.len());
    assert!(f.depth.chunks_exact(4).any(|p| p[0] > 200 && p[2] < 50), "the near box is red");
    assert_eq!(c.frame("ann", PAIR, 3), Ok(None));
    assert!(c.frame("ann", PAIR, 2).unwrap().is_some());
}

fn road_picture(lines: Vec<RoadLine>) -> PairPicture {
    let (l, r) = Road { w: 320, h: 240, focal_px: 300.0, baseline_m: 0.12, cam_h_m: 1.0, lines }.render();
    PairPicture { seq: 1, width: 320, height: 240, left: rgba_of(&l), right: rgba_of(&r) }
}

fn road_cal() -> StereoCalibration {
    StereoCalibration { focal_px: Some(300.0), focal_width: 320, fov_deg: None, baseline_mm: 120.0, calibrated: false, note: String::new() }
}

#[test]
fn a_road_gives_lines_a_lane_and_the_marked_things_on_one_top_down_map() {
    let (c, s, _l) = core();
    s.set(Some(road_picture(vec![RoadLine::white(-1.2), RoadLine::white(2.3)])));
    c.set_calibration("ann", PAIR, &road_cal()).unwrap();
    let lines = c.lines("ann", PAIR).unwrap();
    assert_eq!(lines.len(), 2);
    assert!(lines.iter().all(|l| l.points.iter().all(|p| (0.0..=1.05).contains(&p.0) && (0.0..=1.0).contains(&p.1))), "fractions of the picture");
    let m = c.ground_map("ann", PAIR).unwrap();
    assert!(m.ground && m.calibrated && (m.camera_height_m.unwrap() - 1.0).abs() < 0.1, "{m:?}");
    let lane = m.lane.unwrap();
    assert!((lane.width_m - 3.5).abs() < 0.3 && (lane.camera_offset_m + 0.55).abs() < 0.3, "{lane:?}");
    assert_eq!(m.lines.len(), 2);
}

#[test]
fn no_paint_means_no_lines_and_no_ground_in_view_means_no_map_with_the_reason() {
    let (c, s, _l) = core();
    s.set(Some(road_picture(vec![])));
    c.set_calibration("ann", PAIR, &road_cal()).unwrap();
    assert!(c.lines("ann", PAIR).unwrap().is_empty());
    let m = c.ground_map("ann", PAIR).unwrap();
    assert!(m.ground && m.lines.is_empty() && m.lane.is_none() && m.note.contains("no lines found"), "{m:?}");
    // a wall: no ground plane
    s.set(Some(boxes_picture(9)));
    c.set_calibration("ann", PAIR, &known_cal()).unwrap();
    let m = c.ground_map("ann", PAIR).unwrap();
    assert!(!m.ground && m.lines.is_empty() && m.note.contains("ground plane"), "{m:?}");
}

#[test]
fn the_detector_hook_has_a_fake_a_quiet_default_and_adds_distances() {
    assert!(NoDetector.detect("ann", &[], 0, 0).unwrap_err().contains("no object detector"));
    let found = FakeDetector(vec![
        Detection { class: "box".into(), score: 0.9, bbox: [0.25, 0.35, 0.4, 0.65] },
        Detection { class: "ghost".into(), score: 0.2, bbox: [0.25, 0.35, 0.4, 0.65] },
        Detection { class: "sky".into(), score: 0.8, bbox: [0.0, 0.0, 0.02, 0.02] },
    ])
    .detect("ann", &[], 0, 0)
    .unwrap();
    let (l, r) = Scene::plane(320, 140, 5.0).with_rect(60, 30, 140, 100, 25.0).render();
    let cal = iyakki_depth::Calibration { focal: iyakki_depth::Focal::Pixels(500.0), baseline_mm: 100.0, calibrated: true };
    let map = iyakki_depth::match_pair(&l, &r, &iyakki_depth::MatchParams { max_disp: 40, ..Default::default() }).unwrap();
    let out = with_distances(&map, &cal, &found, 0.5);
    assert_eq!(out.len(), 2, "the low score is dropped");
    assert!((out[0].1.unwrap() - 2000.0).abs() < 60.0);
    assert!(out[1].1.is_none(), "a box with no depth gets no distance, not a guess");
}

#[test]
fn a_picture_for_an_app_is_shrunk_by_whole_factors_to_fit_an_sdk_image() {
    assert_eq!(display_factor(320, 140), 1);
    assert_eq!(display_factor(640, 360), 1, "640 x 360 x 4 = 921600 bytes fits");
    assert_eq!(display_factor(640, 480), 2);
    assert!(display_factor(1280, 720) >= 2);
    for (w, h) in [(640usize, 480usize), (640, 360), (320, 240), (1280, 720)] {
        let k = display_factor(w, h);
        assert!((w / k) * (h / k) * 4 <= MAX_FRAME_BYTES, "{w}x{h}");
    }
}
