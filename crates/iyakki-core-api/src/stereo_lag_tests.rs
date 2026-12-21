//! Why the whole system lagged while the Stereo app was open (written first): the stage timings at the camera's size (1920x1080 an eye),
//! and the rules that came out of them: a slow picture analysis never holds the lock every request takes, an unchanged camera picture is
//! not copied again by the guided calibration, and the preview is asked for no faster than it is made.
use super::*;
use iyakki_stereo::synth::{left_pose_at, render_board, right_pose, true_pair};
use std::time::Instant;

const PAIR: &str = "stereo:video0";
const BW: usize = 1920;
const BH: usize = 1080;

fn rgba(img: &iyakki_stereo::Image) -> Vec<u8> {
    img.data.iter().flat_map(|v| [*v, *v, *v, 255]).collect()
}

/// A full-size pair of noisy-textured frames with a board in the left (cheap to build; the board is the detector's work).
fn big_pair(seq: u64, board: bool) -> PairPicture {
    let mut l = vec![0u8; BW * BH * 4];
    let mut r = vec![0u8; BW * BH * 4];
    for (i, (a, b)) in l.chunks_exact_mut(4).zip(r.chunks_exact_mut(4)).enumerate() {
        let (x, y) = (i % BW, i / BW);
        let v = (((x * 7 + y * 13) ^ (x * y / 37)) & 255) as u8;
        a.copy_from_slice(&[v, v, v, 255]);
        let v2 = ((((x + 9) * 7 + y * 13) ^ ((x + 9) * y / 37)) & 255) as u8;
        b.copy_from_slice(&[v2, v2, v2, 255]);
    }
    if board {
        let spec = iyakki_stereo::guide::default_board();
        let mut pair = true_pair(BW, BH);
        for c in [&mut pair.left, &mut pair.right] {
            c.fx *= 4.0;
            c.fy *= 4.0;
            c.cx *= 4.0;
            c.cy *= 3.0;
        }
        let (rr, t) = left_pose_at(0, &spec, 0.78);
        let (r2, t2) = right_pose(&pair, &rr, &t);
        return PairPicture { seq, width: BW, height: BH, left: rgba(&render_board(&pair.left, &rr, &t, &spec, BW, BH)), right: rgba(&render_board(&pair.right, &r2, &t2, &spec, BW, BH)) };
    }
    PairPicture { seq, width: BW, height: BH, left: l, right: r }
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

/// `cargo test -p iyakki-core-api --release stage_timings -- --ignored --nocapture`
#[test]
#[ignore]
fn stage_timings_at_the_camera_size() {
    let p = big_pair(1, true);
    let t = Instant::now();
    let copy: Vec<u8> = p.left.to_vec();
    let rc: Vec<u8> = p.right.to_vec();
    println!("copy two eyes (16 MB): {:.1} ms", ms(t));
    drop((copy, rc));
    let t = Instant::now();
    let (l, r) = (guided::gray_eye_for_tests(&p.left, BW, BH), guided::gray_eye_for_tests(&p.right, BW, BH));
    println!("gray_eye x2: {:.1} ms", ms(t));
    let spec = iyakki_stereo::guide::default_board();
    let t = Instant::now();
    let a = iyakki_stereo::calib::find_corners_checked(&l, &spec);
    println!("find_corners left (board present: {}): {:.1} ms", a.is_ok(), ms(t));
    let t = Instant::now();
    let b = iyakki_stereo::calib::find_corners_checked(&r, &spec);
    println!("find_corners right (board present: {}): {:.1} ms", b.is_ok(), ms(t));
    let q = big_pair(2, false);
    let (l, r) = (guided::gray_eye_for_tests(&q.left, BW, BH), guided::gray_eye_for_tests(&q.right, BW, BH));
    let t = Instant::now();
    let a = iyakki_stereo::calib::find_corners_checked(&l, &spec);
    println!("find_corners left (no board: {}): {:.1} ms", a.is_err(), ms(t));
    let t = Instant::now();
    let k = BW.div_ceil(MATCH_WIDTH).max(1);
    let (dl, w, h) = downscale(&q.left, BW, BH, k);
    let (dr, _, _) = downscale(&q.right, BW, BH, k);
    println!("downscale x2 to {w}x{h} (k={k}): {:.1} ms", ms(t));
    let t = Instant::now();
    let cal = known_cal().to_depth(w).unwrap();
    let left = Rgb::from_rgba(w, h, &dl).unwrap();
    let right = Rgb::from_rgba(w, h, &dr).unwrap();
    let params = depth::MatchParams::for_range(&cal, w, NEAR_MM, FAR_MM).unwrap();
    let map = depth::match_pair(&left.gray(), &right.gray(), &params).unwrap();
    println!("match_pair at {w}x{h}: {:.1} ms", ms(t));
    let t = Instant::now();
    let colour = depth::colour_map(&map, &cal, NEAR_MM, FAR_MM);
    println!("colour_map: {:.1} ms", ms(t));
    let t = Instant::now();
    let kk = display_factor(w, h);
    let _ = downscale(&dl, w, h, kk);
    let _ = downscale(&dr, w, h, kk);
    let _ = downscale(&colour, w, h, kk);
    println!("display downscale x3 (k={kk}): {:.1} ms", ms(t));
}

fn known_cal() -> StereoCalibration {
    StereoCalibration { focal_px: Some(500.0), focal_width: 320, fov_deg: None, baseline_mm: 100.0, calibrated: false, note: String::new() }
}

struct Once(Arc<PairPicture>, iyakki_testkit::sync::Counter);
impl PairSource for Once {
    fn latest(&self, _u: &str, _p: &str) -> Result<Option<Arc<PairPicture>>, String> {
        self.1.bump();
        Ok(Some(self.0.clone()))
    }
}

/// While one picture is being matched, every other request (the calibration read the UI makes all the time) still answers at once.
#[test]
fn a_slow_analysis_does_not_hold_the_lock_every_request_takes() {
    let src = Arc::new(Once(Arc::new(big_pair(1, false)), iyakki_testkit::sync::Counter::new()));
    let c = Arc::new(StereoCore::new(src, Arc::new(|_, _, _| {})));
    let t = Instant::now();
    let _ = c.frame("ann", PAIR, 0).unwrap();
    let work = t.elapsed();
    // a new picture so the next frame has to be worked out again
    let src2 = Arc::new(Once(Arc::new(big_pair(2, false)), iyakki_testkit::sync::Counter::new()));
    let c2 = Arc::new(StereoCore::new(src2.clone(), Arc::new(|_, _, _| {})));
    let c3 = c2.clone();
    let h = std::thread::spawn(move || c3.frame("ann", PAIR, 0));
    src2.1.wait_at_least(1, "the matching of the new picture started", iyakki_testkit::wait::BUDGET);
    let mut worst = std::time::Duration::ZERO;
    while !h.is_finished() {
        let t = Instant::now();
        let _ = c2.calibration("ann", PAIR);
        worst = worst.max(t.elapsed());
        std::thread::yield_now();
    }
    h.join().unwrap().unwrap();
    assert!(work.as_millis() >= 40, "the analysis must take long enough to measure ({work:?})");
    assert!(worst < work / 4, "a request waited {worst:?} while a picture was matched in {work:?}");
}

/// The real core answers the view's poll at once: the matching runs on a thread of the core, and the picture arrives on a later poll.
#[test]
fn the_view_poll_in_the_real_core_never_waits_for_the_matching() {
    let src = Arc::new(Once(Arc::new(big_pair(1, false)), iyakki_testkit::sync::Counter::new()));
    let c = StereoCore::new(src.clone(), Arc::new(|_, _, _| {})).with_runner();
    let sync = StereoCore::new(src, Arc::new(|_, _, _| {}));
    let t = Instant::now();
    sync.frame("ann", PAIR, 0).unwrap().unwrap();
    let work = t.elapsed();
    let t = Instant::now();
    let first = c.frame("ann", PAIR, 0).unwrap();
    let asked = t.elapsed();
    assert!(first.is_none(), "the first poll has nothing finished to show yet");
    assert!(work.as_millis() >= 40 && asked < work / 4, "a poll took {asked:?} while the matching takes {work:?}");
    let mut got = None;
    iyakki_testkit::wait::wait_until(iyakki_testkit::wait::BUDGET, || {
        got = c.frame("ann", PAIR, 0).unwrap();
        got.is_some()
    });
    let f = got.expect("the picture arrives on a later poll");
    assert_eq!((f.seq, f.width), (1, 640));
    assert_eq!(c.frame("ann", PAIR, 1).unwrap(), None, "nothing newer: nothing again");
}

/// A source that counts how many full-size pictures it was asked to build and what newest picture the caller already had.
struct Counting {
    pic: Arc<PairPicture>,
    built: std::sync::atomic::AtomicUsize,
}
impl PairSource for Counting {
    fn latest(&self, _u: &str, _p: &str) -> Result<Option<Arc<PairPicture>>, String> {
        Ok(Some(self.pic.clone()))
    }
    fn latest_full_after(&self, _u: &str, _p: &str, after: u64) -> Result<Option<Arc<PairPicture>>, String> {
        if self.pic.seq <= after {
            return Ok(None);
        }
        self.built.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(Some(self.pic.clone()))
    }
}

/// The guided calibration steps every 50 ms: an unchanged camera picture must not be built (a 16 MB copy) again each time.
#[test]
fn the_guided_steps_do_not_build_an_unchanged_picture_again() {
    let src = Arc::new(Counting { pic: Arc::new(PairPicture { seq: 7, width: 64, height: 48, left: vec![100; 64 * 48 * 4], right: vec![100; 64 * 48 * 4] }), built: Default::default() });
    let c = StereoCore::new(src.clone(), Arc::new(|_, _, _| {}));
    let ask = c.guided_start("ann", PAIR, &GuidedBoard::default()).unwrap();
    c.guided_decide("ann", PAIR, &ask.call.unwrap(), true).unwrap();
    for _ in 0..6 {
        let _ = c.guided_status("ann", PAIR);
    }
    assert_eq!(src.built.load(std::sync::atomic::Ordering::SeqCst), 1, "the same picture was built more than once");
}

struct Closed;
impl PairSource for Closed {
    fn latest(&self, _u: &str, _p: &str) -> Result<Option<Arc<PairPicture>>, String> {
        Err("the camera of this pair is not open: open the Stereo app".into())
    }
}

/// The Stereo app was closed under a running calibration: the core's thread stops by itself instead of looking every 50 ms for half an hour.
#[test]
fn a_guided_run_ends_by_itself_when_the_camera_can_no_longer_be_read() {
    let c = StereoCore::new(Arc::new(Closed), Arc::new(|_, _, _| {})).with_runner();
    let ask = c.guided_start("ann", PAIR, &GuidedBoard::default()).unwrap();
    c.guided_decide("ann", PAIR, &ask.call.unwrap(), true).unwrap();
    let mut phase = GuidedPhase::Running;
    iyakki_testkit::wait::wait_until(iyakki_testkit::wait::BUDGET, || {
        phase = c.guided_status("ann", PAIR).unwrap().phase;
        phase != GuidedPhase::Running
    });
    assert_eq!(phase, GuidedPhase::Stopped);
    assert!(c.guided_status("ann", PAIR).unwrap().line.contains("Stopped"));
}
