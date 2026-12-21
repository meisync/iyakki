//! The guided calibration session of the core (F-STEREO-11, written first): one card, then the core takes the pairs itself from the live
//! pictures of an allowed camera view, calibrates, keeps the result per camera and says it in words. Synthetic boards only (no real camera).
use super::*;
use iyakki_stereo::synth::{left_pose_at, render_board, right_pose, true_pair};
use std::collections::BTreeMap;

const PAIR: &str = "stereo:video0";
const W: usize = 480;
const H: usize = 360;
const SCALE: f64 = 0.78;

struct Scripted {
    pic: Mutex<Option<Arc<PairPicture>>>,
    err: Mutex<Option<String>>,
}
impl PairSource for Scripted {
    fn latest(&self, user: &str, _pair: &str) -> Result<Option<Arc<PairPicture>>, String> {
        if user != "ann" {
            return Err("that camera is not yours to watch".into());
        }
        if let Some(e) = self.err.lock().unwrap().clone() {
            return Err(e);
        }
        Ok(self.pic.lock().unwrap().clone())
    }
}

#[derive(Default)]
struct MemStore(Mutex<BTreeMap<String, BTreeMap<String, StereoCalibration>>>);
impl CalibrationStore for MemStore {
    fn load(&self, user: &str) -> BTreeMap<String, StereoCalibration> {
        self.0.lock().unwrap().get(user).cloned().unwrap_or_default()
    }
    fn save(&self, user: &str, all: &BTreeMap<String, StereoCalibration>) -> Result<(), String> {
        self.0.lock().unwrap().insert(user.into(), all.clone());
        Ok(())
    }
}

fn rgba(img: &iyakki_stereo::Image) -> Vec<u8> {
    img.data.iter().flat_map(|v| [*v, *v, *v, 255]).collect()
}

fn pose(k: usize, seq: u64) -> PairPicture {
    let spec = iyakki_stereo::guide::default_board();
    let pair = true_pair(W, H);
    let (r, t) = left_pose_at(k, &spec, SCALE);
    let (rr, tr) = right_pose(&pair, &r, &t);
    let (l, rt) = (render_board(&pair.left, &r, &t, &spec, W, H), render_board(&pair.right, &rr, &tr, &spec, W, H));
    PairPicture { seq, width: W, height: H, left: rgba(&l), right: rgba(&rt) }
}

fn blank(seq: u64) -> PairPicture {
    PairPicture { seq, width: W, height: H, left: vec![128; W * H * 4], right: vec![128; W * H * 4] }
}

type Rig = (StereoCore, Arc<Scripted>, Arc<Mutex<Vec<String>>>, Arc<MemStore>);

fn rig_with(store: Arc<MemStore>) -> Rig {
    let src = Arc::new(Scripted { pic: Mutex::new(None), err: Mutex::new(None) });
    let log = Arc::new(Mutex::new(Vec::new()));
    let l2 = log.clone();
    let audit: AuditFn = Arc::new(move |u, e, d| l2.lock().unwrap().push(format!("{u} {e} {d}")));
    (StereoCore::new(src.clone(), audit).with_store(store.clone()), src, log, store)
}

fn rig() -> Rig {
    rig_with(Arc::new(MemStore::default()))
}

fn give(s: &Scripted, p: PairPicture) {
    *s.pic.lock().unwrap() = Some(Arc::new(p));
}

fn small() -> GuidedBoard {
    GuidedBoard { pairs: 6, ..GuidedBoard::default() }
}

#[test]
fn the_defaults_are_the_printed_board_of_7_by_10_squares_25_mm_and_28_pairs() {
    let b = GuidedBoard::default();
    assert_eq!((b.inner_cols, b.inner_rows, b.square_mm, b.pairs), (9, 6, 25.0, 28));
    let svg = guided_board_svg(&b, false).unwrap();
    assert!(svg.starts_with("<svg") && svg.contains("297.0mm"), "A4 turned a quarter");
    let words = guided_instructions(&b, false);
    assert!(words.contains("100 percent") && words.contains("25 mm") && words.contains("7 x 10 squares"), "{words}");
    assert!(guided_board_svg(&GuidedBoard { inner_cols: 10, ..b.clone() }, false).unwrap_err().contains("half turn"));
}

#[test]
fn a_start_asks_one_card_and_nothing_is_taken_before_the_yes() {
    let (c, src, log, _) = rig();
    give(&src, pose(0, 1));
    let s = c.guided_start("ann", PAIR, &GuidedBoard::default()).unwrap();
    assert_eq!(s.phase, GuidedPhase::Asking);
    let call = s.call.clone().expect("a card");
    assert!(s.card.contains("28") && s.card.contains(PAIR) && s.card.contains("calibration"), "{}", s.card);
    give(&src, pose(0, 2));
    let again = c.guided_status("ann", PAIR).unwrap();
    assert_eq!((again.phase, again.taken), (GuidedPhase::Asking, 0), "no picture is looked at before the yes");
    // a second start while one asks is the same card, not a second one
    assert_eq!(c.guided_start("ann", PAIR, &GuidedBoard::default()).unwrap().call, Some(call.clone()));
    assert!(c.guided_decide("ann", PAIR, "guided-nope", true).is_err(), "a card that was not shown");
    assert!(c.guided_decide("bob", PAIR, &call, true).is_err(), "somebody else's card");
    assert_eq!(c.guided_status("bob", PAIR).unwrap().phase, GuidedPhase::Idle, "somebody else sees nothing");
    let no = c.guided_decide("ann", PAIR, &call, false).unwrap();
    assert_eq!(no.phase, GuidedPhase::Idle);
    assert!(no.line.contains("No"), "{}", no.line);
    assert!(log.lock().unwrap().iter().any(|l| l == &format!("ann stereo.guided {PAIR}: asked")), "{:?}", log.lock().unwrap());
    assert!(log.lock().unwrap().iter().any(|l| l == &format!("ann stereo.guided {PAIR}: no")), "{:?}", log.lock().unwrap());
}

#[test]
fn a_bad_board_or_count_is_refused_at_the_start_in_words() {
    let (c, _src, _, _) = rig();
    // the squares are fixed at 25 mm (owner 2026-12-20): any other size is refused in a plain sentence
    let e = c.guided_start("ann", PAIR, &GuidedBoard { square_mm: 30.0, ..GuidedBoard::default() }).unwrap_err();
    assert!(e.contains("25 mm") && e.contains("fixed"), "{e}");
    assert!(c.guided_start("ann", PAIR, &GuidedBoard { square_mm: 0.5, ..GuidedBoard::default() }).unwrap_err().contains("25 mm"));
    assert!(c.guided_start("ann", PAIR, &GuidedBoard { pairs: 61, ..GuidedBoard::default() }).unwrap_err().contains("5 to 60"));
    assert!(c.guided_start("ann", "video0", &GuidedBoard::default()).unwrap_err().contains("not a stereo pair id"));
}

#[test]
fn the_grid_is_not_asked_for_the_inner_corner_fields_are_ignored_and_the_card_says_the_squares_are_found_by_itself() {
    let (c, _src, _, _) = rig();
    // a half-turn size in the old fields no longer stops the start: the grid is found from the pictures
    let s = c.guided_start("ann", PAIR, &GuidedBoard { inner_cols: 10, ..GuidedBoard::default() }).unwrap();
    assert!(s.card.contains("25 mm") && s.card.contains("found by itself"), "{}", s.card);
    assert!(!s.card.contains("11 x 7") && !s.card.contains("7 x 11"), "no size is promised: {}", s.card);
}

fn pose_of(spec: &iyakki_stereo::calib::BoardSpec, k: usize, seq: u64) -> PairPicture {
    let pair = true_pair(W, H);
    let (r, t) = left_pose_at(k, spec, SCALE);
    let (rr, tr) = right_pose(&pair, &r, &t);
    let (l, rt) = (render_board(&pair.left, &r, &t, spec, W, H), render_board(&pair.right, &rr, &tr, spec, W, H));
    PairPicture { seq, width: W, height: H, left: rgba(&l), right: rgba(&rt) }
}

#[test]
fn a_board_of_another_size_than_the_printed_one_is_found_by_itself_and_the_line_says_its_squares() {
    let (c, src, _, _) = rig();
    let s = c.guided_start("ann", PAIR, &small()).unwrap();
    c.guided_decide("ann", PAIR, &s.call.unwrap(), true).unwrap();
    // 8 x 5 squares (7 x 4 inner corners), not the 10 x 7 the app prints
    let other = iyakki_stereo::calib::BoardSpec { cols: 7, rows: 4, square_m: 0.025 };
    give(&src, pose_of(&other, 0, 1));
    let st = c.guided_status("ann", PAIR).unwrap();
    assert!(st.seen.as_deref().is_some_and(|m| m.starts_with("board seen: 8 x 5 squares, ")), "{st:?}");
    assert!(st.refused.is_none(), "{st:?}");
}

#[test]
fn the_printed_board_is_reported_as_ten_by_seven_squares() {
    let (c, src, _, _) = rig();
    let s = c.guided_start("ann", PAIR, &small()).unwrap();
    c.guided_decide("ann", PAIR, &s.call.unwrap(), true).unwrap();
    give(&src, pose(0, 1));
    let st = c.guided_status("ann", PAIR).unwrap();
    assert!(st.seen.as_deref().is_some_and(|m| m.starts_with("board seen: 10 x 7 squares, ")), "{st:?}");
}

#[test]
fn after_the_yes_the_core_takes_new_poses_by_itself_calibrates_and_keeps_the_result_per_camera() {
    let (c, src, log, store) = rig();
    let s = c.guided_start("ann", PAIR, &small()).unwrap();
    let yes = c.guided_decide("ann", PAIR, &s.call.unwrap(), true).unwrap();
    assert_eq!(yes.phase, GuidedPhase::Running);
    let mut seq = 10;
    let mut lines = Vec::new();
    let mut last = yes;
    'poses: for k in 0..14 {
        for _ in 0..2 {
            seq += 1;
            give(&src, pose(k, seq));
            last = c.guided_status("ann", PAIR).unwrap();
            lines.push(last.line.clone());
            if last.phase != GuidedPhase::Running {
                break 'poses;
            }
        }
    }
    assert_eq!(last.phase, GuidedPhase::Done, "{last:?}");
    assert_eq!((last.taken, last.target), (6, 6));
    assert!(lines.iter().any(|l| l.starts_with("Picture 1 of 6")), "{lines:?}");
    assert!(lines.iter().any(|l| l.contains("hold still")), "{lines:?}");
    let words = last.result.clone().unwrap();
    assert!(words.contains("Baseline") && words.contains("focal length") && words.contains("error"), "{words}");
    let truth = true_pair(W, H);
    let base = 1000.0 * (truth.t[0].powi(2) + truth.t[1].powi(2) + truth.t[2].powi(2)).sqrt();
    let got = last.baseline_mm.unwrap() as f64;
    assert!((got - base).abs() / base < 0.05, "baseline {got} vs {base}");
    assert!((last.focal_px.unwrap() as f64 - truth.left.fx).abs() / truth.left.fx < 0.03);
    assert!(last.error_px.unwrap() < 1.0);
    // kept for this camera: the depth uses it, and a core that starts again reads it back
    let cal = c.calibration("ann", PAIR).unwrap();
    assert!(cal.calibrated && cal.focal_px.is_some() && cal.focal_width == W as u32 && cal.note.contains("board"), "{cal:?}");
    let (c2, _, _, _) = rig_with(store.clone());
    assert_eq!(c2.calibration("ann", PAIR).unwrap(), cal, "kept across a restart of the core");
    assert!(c2.calibration("bob", PAIR).unwrap().focal_px.is_none(), "per person");
    assert!(log.lock().unwrap().iter().any(|l| l.starts_with(&format!("ann stereo.guided {PAIR}: done, baseline"))), "{:?}", log.lock().unwrap());
    // once more: a new run asks a new card
    assert_eq!(c.guided_start("ann", PAIR, &small()).unwrap().phase, GuidedPhase::Asking);
}

#[test]
fn a_refused_picture_says_why_on_the_line_and_a_closed_camera_says_how_to_open_it() {
    let (c, src, _, _) = rig();
    let s = c.guided_start("ann", PAIR, &small()).unwrap();
    c.guided_decide("ann", PAIR, &s.call.unwrap(), true).unwrap();
    let st = c.guided_status("ann", PAIR).unwrap();
    assert!(st.line.contains("waiting for a picture"), "{}", st.line);
    give(&src, blank(1));
    let st = c.guided_status("ann", PAIR).unwrap();
    assert!(st.refused.as_deref().is_some_and(|r| r.contains("not found") && r.contains("contrast")), "{st:?}");
    assert!(st.line.starts_with("Picture 1 of 6 - ") && st.line.contains("480 x 360"), "{}", st.line);
    *src.err.lock().unwrap() = Some("the camera of this pair is not open: open the Stereo app".into());
    let st = c.guided_status("ann", PAIR).unwrap();
    assert_eq!(st.phase, GuidedPhase::Running, "a closed view pauses the run, it does not end it");
    assert!(st.line.contains("open the Stereo app"), "{}", st.line);
}

#[test]
fn stop_ends_the_run_keeps_nothing_and_says_how_many_were_taken() {
    let (c, src, log, store) = rig();
    let s = c.guided_start("ann", PAIR, &small()).unwrap();
    c.guided_decide("ann", PAIR, &s.call.unwrap(), true).unwrap();
    give(&src, pose(0, 1));
    c.guided_status("ann", PAIR).unwrap();
    give(&src, pose(0, 2));
    assert_eq!(c.guided_status("ann", PAIR).unwrap().taken, 1);
    let st = c.guided_stop("ann", PAIR).unwrap();
    assert_eq!(st.phase, GuidedPhase::Stopped);
    assert!(st.line.contains("Stopped") && st.line.contains("1 of 6"), "{}", st.line);
    give(&src, pose(3, 3));
    assert_eq!(c.guided_status("ann", PAIR).unwrap().taken, 1, "nothing more after Stop");
    assert!(!c.calibration("ann", PAIR).unwrap().calibrated);
    assert!(store.load("ann").is_empty());
    assert!(c.guided_stop("bob", PAIR).is_err(), "nothing of bob's runs");
    assert!(log.lock().unwrap().iter().any(|l| l == &format!("ann stereo.guided {PAIR}: stopped at 1 of 6")), "{:?}", log.lock().unwrap());
}

#[test]
fn the_board_file_is_saved_through_the_core_for_printing_and_a_core_without_files_says_so() {
    let (c, _, _, _) = rig();
    assert!(c.guided_print("ann", &GuidedBoard::default(), false).unwrap_err().contains("cannot save"));
    let saved = Arc::new(Mutex::new(Vec::new()));
    let s2 = saved.clone();
    let c = c.with_files(Arc::new(move |u: &str, name: &str, bytes: &[u8]| {
        s2.lock().unwrap().push((u.to_string(), name.to_string(), bytes.len()));
        Ok(format!("Documents/{name}"))
    }));
    let said = c.guided_print("ann", &GuidedBoard::default(), true).unwrap();
    assert!(said.contains("Documents/stereo-board-7x10-25mm-letter.svg") && said.contains("100 percent"), "{said}");
    assert_eq!(saved.lock().unwrap()[0].0, "ann");
    assert!(c.guided_print("", &GuidedBoard::default(), true).is_err());
}

#[test]
fn a_core_with_no_stereo_refuses_the_guided_calls() {
    assert!(NoStereo.guided_start("ann", PAIR, &GuidedBoard::default()).is_err());
    assert!(NoStereo.guided_status("ann", PAIR).is_err());
}

/// The owner's Lenovo run (2026-12-19, written first): the session got 400 x 300 eyes, the shrunk picture of the view, and the person could not
/// see why every picture was refused. The session reads the source's full-size picture (`latest_full`), and the status says the eye size and,
/// live, how wide the board was seen against the width it needs (or that none was seen).
#[test]
fn the_session_reads_the_full_size_picture_and_says_the_eye_size_and_how_wide_the_board_was_seen() {
    struct TwoSizes;
    impl PairSource for TwoSizes {
        fn latest(&self, _: &str, _: &str) -> Result<Option<Arc<PairPicture>>, String> {
            Ok(Some(Arc::new(PairPicture { seq: 1, width: 400, height: 300, left: vec![128; 400 * 300 * 4], right: vec![128; 400 * 300 * 4] })))
        }
        fn latest_full(&self, _: &str, _: &str) -> Result<Option<Arc<PairPicture>>, String> {
            Ok(Some(Arc::new(PairPicture { seq: 1, width: 800, height: 600, left: vec![128; 800 * 600 * 4], right: vec![128; 800 * 600 * 4] })))
        }
    }
    let c = StereoCore::new(Arc::new(TwoSizes), Arc::new(|_, _, _| {}));
    let s = c.guided_start("ann", PAIR, &small()).unwrap();
    c.guided_decide("ann", PAIR, &s.call.unwrap(), true).unwrap();
    let st = c.guided_status("ann", PAIR).unwrap();
    assert_eq!(st.eye, Some((800, 600)), "the full-size picture, not the view's");
    assert!(st.mode.as_deref().is_some_and(|m| m.contains("each eye 800 x 600")), "{st:?}");
    assert!(st.seen.as_deref().is_some_and(|m| m.contains("no board seen") && m.contains("266 to 400 px")), "{st:?}");
    // a board that is found is told its width
    let (c, src, _, _) = rig();
    let s = c.guided_start("ann", PAIR, &small()).unwrap();
    c.guided_decide("ann", PAIR, &s.call.unwrap(), true).unwrap();
    give(&src, pose(0, 1));
    let st = c.guided_status("ann", PAIR).unwrap();
    assert!(st.seen.as_deref().is_some_and(|m| m.starts_with("board seen: ") && m.contains(" px wide")), "{st:?}");
    assert!(st.mode.as_deref().is_some_and(|m| m.contains("each eye 480 x 360")), "{st:?}");
}

// ---- the waiting is said with a countdown (owner 2026-12-20, written first): a clock the test moves, so every second is exact ----

use std::time::Duration;

struct Tick(Arc<Mutex<Duration>>);
impl Tick {
    fn advance(&self, s: u64) {
        *self.0.lock().unwrap() += Duration::from_secs(s);
    }
}

fn timed() -> (StereoCore, Arc<Scripted>, Tick) {
    let src = Arc::new(Scripted { pic: Mutex::new(None), err: Mutex::new(None) });
    let now = Arc::new(Mutex::new(Duration::ZERO));
    let n2 = now.clone();
    let audit: AuditFn = Arc::new(|_, _, _| {});
    let c = StereoCore::new(src.clone(), audit).with_clock(Arc::new(move || *n2.lock().unwrap())).with_pacing(Duration::from_secs(3), Duration::from_secs(2));
    (c, src, Tick(now))
}

fn running(c: &StereoCore) -> GuidedStatus {
    let s = c.guided_start("ann", PAIR, &small()).unwrap();
    c.guided_decide("ann", PAIR, &s.call.unwrap(), true).unwrap()
}

#[test]
fn without_a_board_the_page_says_it_waits_and_counts_down_to_the_next_look() {
    let (c, src, t) = timed();
    running(&c);
    give(&src, blank(1));
    let s = c.guided_status("ann", PAIR).unwrap();
    assert_eq!(s.seconds_to_next, Some(3), "{s:?}");
    assert_eq!(s.waiting_reason.as_deref(), Some("Waiting for the board: looking again in 3 s"));
    t.advance(1);
    give(&src, blank(2));
    let s = c.guided_status("ann", PAIR).unwrap();
    assert_eq!((s.seconds_to_next, s.waiting_reason.as_deref()), (Some(2), Some("Waiting for the board: looking again in 2 s")));
    t.advance(2);
    give(&src, blank(3));
    let s = c.guided_status("ann", PAIR).unwrap();
    assert_eq!(s.seconds_to_next, Some(3), "it looked again at 3 s and counts the next wait: {s:?}");
}

#[test]
fn after_twenty_seconds_without_a_board_a_gentle_hint_appears_and_the_time_since_the_last_good_picture_is_said() {
    let (c, src, t) = timed();
    running(&c);
    for i in 0..6u64 {
        give(&src, blank(i + 1));
        let s = c.guided_status("ann", PAIR).unwrap();
        assert_eq!(s.since_good_s, Some((i * 3) as u32), "{s:?}");
        assert!(s.waiting_hint.is_none(), "no hint before 20 s (at {} s): {s:?}", i * 3);
        t.advance(3);
    }
    give(&src, blank(10));
    let s = c.guided_status("ann", PAIR).unwrap();
    assert_eq!(s.since_good_s, Some(18));
    assert!(s.waiting_hint.is_none());
    t.advance(3);
    give(&src, blank(11));
    let s = c.guided_status("ann", PAIR).unwrap();
    let h = s.waiting_hint.expect("a hint at 21 s");
    for w in ["closer", "light", "flat", "glare"] {
        assert!(h.contains(w), "{h}");
    }
}

#[test]
fn a_board_seen_and_held_still_counts_down_the_hold_before_the_picture_is_kept() {
    let (c, src, t) = timed();
    running(&c);
    give(&src, pose(0, 1));
    let s = c.guided_status("ann", PAIR).unwrap();
    assert_eq!(s.waiting_reason.as_deref(), Some("Board seen, hold still"), "{s:?}");
    assert_eq!(s.seconds_to_next, None);
    give(&src, pose(0, 2));
    let s = c.guided_status("ann", PAIR).unwrap();
    assert_eq!((s.taken, s.seconds_to_next), (0, Some(2)), "{s:?}");
    assert_eq!(s.waiting_reason.as_deref(), Some("Board seen, hold still: picture in 2 s"));
    t.advance(1);
    let s = c.guided_status("ann", PAIR).unwrap();
    assert_eq!((s.taken, s.seconds_to_next), (0, Some(1)), "{s:?}");
    t.advance(1);
    let s = c.guided_status("ann", PAIR).unwrap();
    assert_eq!((s.taken, s.since_good_s), (1, Some(0)), "the picture is kept when the hold is over: {s:?}");
    assert!(s.waiting_reason.is_none() && s.seconds_to_next.is_none(), "{s:?}");
}

#[test]
fn a_refused_picture_with_the_board_seen_says_to_move_it_and_when_it_looks_again() {
    let (c, src, _t) = timed();
    running(&c);
    let mut p = pose(0, 1);
    p.right = vec![128; W * H * 4];
    give(&src, p);
    let s = c.guided_status("ann", PAIR).unwrap();
    assert!(s.refused.is_some(), "{s:?}");
    assert_eq!(s.waiting_reason.as_deref(), Some("Picture refused, move the board and try again in 3 s"), "{s:?}");
    assert_eq!(s.seconds_to_next, Some(3));
}

#[test]
fn without_pacing_nothing_is_counted_down() {
    let (c, src, _, _) = rig();
    running(&c);
    give(&src, blank(1));
    let s = c.guided_status("ann", PAIR).unwrap();
    assert_eq!((s.seconds_to_next, s.waiting_reason.is_some()), (None, true), "a reason is said, no countdown: {s:?}");
}
