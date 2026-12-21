//! Picture sizes with their frame rates, and asking for a rate (F-CAM-23). Everything here is plain logic with no device: the V4L2
//! calls that fill it (`VIDIOC_ENUM_FRAMEINTERVALS`, `VIDIOC_S_PARM`) are in `v4l2.rs` behind the same names the tests use, so the choice
//! of a size, a format and a rate is tested without a camera. A camera that can do 1080p at 60 pictures a second only does it when
//! asked: V4L2 leaves the rate at the camera's own default (often 30) until `VIDIOC_S_PARM` names another one.

use std::time::{Duration, Instant};

use super::{Capture, Mode, Pix};

/// A picture size and format with every rate the camera offers for it, fastest first (whole or fractional pictures per second).
#[derive(Clone, Debug, PartialEq)]
pub struct RatedMode {
    pub mode: Mode,
    pub fps: Vec<f32>,
}

impl RatedMode {
    pub fn new(mode: Mode, mut fps: Vec<f32>) -> RatedMode {
        fps.retain(|f| f.is_finite() && *f > 0.0);
        fps.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
        fps.dedup_by(|a, b| (*a - *b).abs() < 0.01);
        RatedMode { mode, fps }
    }
    /// The fastest rate offered, 0 when the camera did not say.
    pub fn best(&self) -> f32 {
        self.fps.first().copied().unwrap_or(0.0)
    }
    pub fn offers(&self, fps: f32) -> bool {
        self.fps.iter().any(|f| (f - fps).abs() < 0.5)
    }
}

/// Pictures per second from a frame interval (`num/den` seconds, as V4L2 writes it): 1/60 is 60. None for a zero.
pub fn fps_of(num: u32, den: u32) -> Option<f32> {
    (num != 0 && den != 0).then(|| den as f32 / num as f32)
}

/// The interval V4L2 is asked for to get `fps` pictures a second: whole rates are `1/fps`, fractional ones (29.97) are scaled by 1000.
pub fn interval_for(fps: f32) -> (u32, u32) {
    let whole = fps.round();
    if (fps - whole).abs() < 0.005 {
        (1, whole.max(1.0) as u32)
    } else {
        (1000, (fps * 1000.0).round().max(1.0) as u32)
    }
}

/// The usual rates that fall inside a stepwise or continuous interval range (a camera that does not list its rates one by one).
/// `min` is the SHORTEST interval (fastest rate), `max` the longest, each `(num, den)`.
pub fn rates_in_range(min: (u32, u32), max: (u32, u32)) -> Vec<f32> {
    let (Some(fast), Some(slow)) = (fps_of(min.0, min.1), fps_of(max.0, max.1)) else { return Vec::new() };
    [120.0, 90.0, 60.0, 50.0, 30.0, 25.0, 24.0, 15.0, 10.0, 5.0].into_iter().filter(|r| *r <= fast + 0.01 && *r >= slow - 0.01).collect()
}

/// What the person (or a tool) asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FpsWant {
    /// Leave the rate at what the camera starts with (what opening has always done).
    Camera,
    /// The fastest rate the camera offers for the chosen size.
    Highest,
    /// Exactly this rate; a camera that does not offer it is refused with what it offers.
    Exactly(f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Want {
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub pix: Option<Pix>,
    pub fps: FpsWant,
}

impl Want {
    pub const CAMERA_DEFAULT: Want = Want { width: None, height: None, pix: None, fps: FpsWant::Camera };
    pub fn highest() -> Want {
        Want { fps: FpsWant::Highest, ..Want::CAMERA_DEFAULT }
    }
}

/// What to ask the camera: a mode and, when a rate was wanted, the rate to put in `VIDIOC_S_PARM`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    pub mode: Mode,
    pub fps: Option<f32>,
}

fn pix_rank(p: Pix) -> u8 {
    // MJPEG first: YUYV over USB 2 rarely reaches a high rate at a big size (the bus is the limit), and the pictures are what the apps take
    if p == Pix::Mjpeg { 0 } else { 1 }
}

fn offers_text(m: &[&RatedMode]) -> String {
    let mut v: Vec<String> = m.iter().map(|r| format!("{}x{} {} at {}", r.mode.width, r.mode.height, r.mode.pix.name(), r.fps.iter().map(|f| fmt_fps(*f)).collect::<Vec<_>>().join("/"))).collect();
    v.truncate(8);
    v.join(", ")
}

/// A rate written as people say it: `60`, `29.97`.
pub fn fmt_fps(f: f32) -> String {
    if (f - f.round()).abs() < 0.005 { format!("{}", f.round() as u32) } else { format!("{f:.2}") }
}

/// Choose the mode and the rate to ask for. A size that is not given is the camera's usual one (MJPEG 1280x720 if offered, else the
/// largest MJPEG up to 1920 wide; the same choice as opening without a rate); a format that is not given is MJPEG when it offers the
/// same rate, because YUYV does not fit the bus at a big size. Never invents a size or a rate: asking for one the camera does not
/// offer is an error that says what it does offer.
pub fn plan(modes: &[RatedMode], want: &Want) -> Result<Plan, String> {
    if modes.is_empty() {
        return Err("the camera offers neither MJPEG nor YUYV pictures".into());
    }
    let size = match (want.width, want.height) {
        (Some(w), Some(h)) => Some((w, h)),
        (None, None) => None,
        _ => return Err("give both the width and the height, or neither".into()),
    };
    let plain: Vec<Mode> = modes.iter().map(|m| m.mode).collect();
    let size = size.or_else(|| super::v4l2::default_mode(&plain).map(|m| (m.width, m.height)));
    let Some((w, h)) = size else { return Err("the camera offers no picture size".into()) };
    let here: Vec<&RatedMode> = modes.iter().filter(|m| (m.mode.width, m.mode.height) == (w, h) && want.pix.is_none_or(|p| p == m.mode.pix)).collect();
    if here.is_empty() {
        let all: Vec<&RatedMode> = modes.iter().collect();
        return Err(format!("the camera does not offer {w}x{h}{}; it offers {}", want.pix.map(|p| format!(" {}", p.name())).unwrap_or_default(), offers_text(&all)));
    }
    let mut best: Option<(&RatedMode, Option<f32>)> = None;
    for r in &here {
        let rate = match want.fps {
            FpsWant::Camera => None,
            FpsWant::Highest => (r.best() > 0.0).then(|| r.best()),
            FpsWant::Exactly(f) => {
                if !r.offers(f) {
                    continue;
                }
                Some(r.fps.iter().copied().min_by(|a, b| (a - f).abs().total_cmp(&(b - f).abs())).unwrap_or(f))
            }
        };
        let better = match &best {
            None => true,
            Some((b, br)) => (rate.unwrap_or(0.0) > br.unwrap_or(0.0) + 0.5) || ((rate.unwrap_or(0.0) - br.unwrap_or(0.0)).abs() <= 0.5 && pix_rank(r.mode.pix) < pix_rank(b.mode.pix)),
        };
        if better {
            best = Some((r, rate));
        }
    }
    match best {
        Some((r, fps)) => Ok(Plan { mode: r.mode, fps }),
        None => {
            let f = if let FpsWant::Exactly(f) = want.fps { f } else { 0.0 };
            Err(format!("the camera does not offer {} pictures a second at {w}x{h}; it offers {}", fmt_fps(f), offers_text(&here)))
        }
    }
}

/// How fast pictures really arrive, from the times they came (milliseconds, any start).
#[derive(Clone, Debug, Default)]
pub struct FpsMeter {
    stamps: Vec<f64>,
}

impl FpsMeter {
    pub fn record(&mut self, t_ms: f64) {
        self.stamps.push(t_ms);
    }
    pub fn frames(&self) -> usize {
        self.stamps.len()
    }
    /// Pictures per second between the first and the last one (so the wait for the first does not count); None under two pictures.
    pub fn fps(&self) -> Option<f32> {
        let (first, last) = (self.stamps.first()?, self.stamps.last()?);
        let span = last - first;
        (self.stamps.len() >= 2 && span > 0.0).then(|| ((self.stamps.len() - 1) as f64 * 1000.0 / span) as f32)
    }
    /// The longest gap between two pictures, in milliseconds.
    pub fn longest_gap_ms(&self) -> f32 {
        self.stamps.windows(2).map(|w| (w[1] - w[0]) as f32).fold(0.0, f32::max)
    }
}

/// What a camera did over a short run.
#[derive(Clone, Debug, PartialEq)]
pub struct Measured {
    pub frames: u32,
    pub seconds: f32,
    pub fps: Option<f32>,
    pub longest_gap_ms: f32,
    /// How the run ended when it was not the time or the frame count (a camera pulled out).
    pub error: Option<String>,
}

/// Read pictures for at most `window` or `max_frames` and say how fast they came. Pictures are counted and thrown away.
pub fn measure(cap: &mut dyn Capture, window: Duration, max_frames: u32) -> Measured {
    let t0 = Instant::now();
    let mut meter = FpsMeter::default();
    let mut error = None;
    while t0.elapsed() < window && (meter.frames() as u32) < max_frames {
        match cap.next(200) {
            Ok(Some(_)) => meter.record(t0.elapsed().as_secs_f64() * 1000.0),
            Ok(None) => {}
            Err(e) => {
                error = Some(e);
                break;
            }
        }
    }
    Measured { frames: meter.frames() as u32, seconds: t0.elapsed().as_secs_f32(), fps: meter.fps(), longest_gap_ms: meter.longest_gap_ms(), error }
}

/// One line for people and for the measurement script: `1920x1080 MJPEG asked 60, camera granted 60, measured 58.9 (121 pictures in 2.1 s)`.
pub fn report_line(mode: Mode, asked: Option<f32>, granted: Option<f32>, m: Option<&Measured>) -> String {
    let mut s = format!("{}x{} {}", mode.width, mode.height, mode.pix.name());
    s.push_str(&match asked {
        Some(f) => format!(" asked {}", fmt_fps(f)),
        None => " asked the camera's own rate".into(),
    });
    s.push_str(&match granted {
        Some(f) => format!(", camera granted {}", fmt_fps(f)),
        None => ", camera did not say what it granted".into(),
    });
    if let Some(m) = m {
        match m.fps {
            Some(f) => s.push_str(&format!(", measured {:.1} ({} pictures in {:.1} s, longest gap {:.0} ms)", f, m.frames, m.seconds, m.longest_gap_ms)),
            None => s.push_str(&format!(", measured nothing ({} picture(s) in {:.1} s)", m.frames, m.seconds)),
        }
        if let Some(e) = &m.error {
            s.push_str(&format!(" [{e}]"));
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{FakeCapture, FakeOpener};
    use crate::Opener;

    fn m(pix: Pix, w: u32, h: u32) -> Mode {
        Mode { pix, width: w, height: h }
    }

    /// What a 1080p60 UVC stereo camera typically offers: MJPEG fast, YUYV slow at the big sizes.
    fn stereo_cam_modes() -> Vec<RatedMode> {
        vec![
            RatedMode::new(m(Pix::Mjpeg, 3840, 1080), vec![60.0, 30.0]),
            RatedMode::new(m(Pix::Mjpeg, 1920, 1080), vec![60.0, 30.0, 15.0]),
            RatedMode::new(m(Pix::Mjpeg, 1280, 720), vec![60.0, 30.0]),
            RatedMode::new(m(Pix::Yuyv, 1920, 1080), vec![5.0]),
            RatedMode::new(m(Pix::Yuyv, 1280, 720), vec![10.0]),
            RatedMode::new(m(Pix::Yuyv, 640, 480), vec![30.0]),
        ]
    }

    #[test]
    fn intervals_become_rates_and_back() {
        assert_eq!(fps_of(1, 60), Some(60.0));
        assert_eq!(fps_of(1001, 30000), Some(29.97003));
        assert_eq!(fps_of(0, 30), None);
        assert_eq!(fps_of(1, 0), None);
        assert_eq!(interval_for(60.0), (1, 60));
        assert_eq!(interval_for(29.97), (1000, 29970));
        assert_eq!(interval_for(0.0), (1, 1), "never a zero interval");
        assert_eq!(fmt_fps(60.0), "60");
        assert_eq!(fmt_fps(29.97), "29.97");
    }

    #[test]
    fn a_stepwise_range_offers_the_usual_rates_inside_it_and_a_zero_range_nothing() {
        assert_eq!(rates_in_range((1, 60), (1, 5)), [60.0, 50.0, 30.0, 25.0, 24.0, 15.0, 10.0, 5.0]);
        assert_eq!(rates_in_range((1, 30), (1, 15)), [30.0, 25.0, 24.0, 15.0]);
        assert!(rates_in_range((0, 0), (1, 5)).is_empty());
    }

    #[test]
    fn rates_are_sorted_fastest_first_without_doubles_or_nonsense() {
        let r = RatedMode::new(m(Pix::Mjpeg, 640, 480), vec![15.0, 60.0, 30.0, 30.0, 0.0, f32::NAN, -5.0]);
        assert_eq!(r.fps, [60.0, 30.0, 15.0]);
        assert_eq!(r.best(), 60.0);
        assert!(r.offers(30.0) && !r.offers(25.0));
        assert_eq!(RatedMode::new(m(Pix::Yuyv, 1, 1), vec![]).best(), 0.0);
    }

    #[test]
    fn the_highest_rate_of_1080p_is_asked_for_as_mjpeg_not_yuyv() {
        let p = plan(&stereo_cam_modes(), &Want { width: Some(1920), height: Some(1080), pix: None, fps: FpsWant::Highest }).unwrap();
        assert_eq!(p, Plan { mode: m(Pix::Mjpeg, 1920, 1080), fps: Some(60.0) });
    }

    #[test]
    fn the_wide_side_by_side_size_gets_its_own_best_rate() {
        let p = plan(&stereo_cam_modes(), &Want { width: Some(3840), height: Some(1080), pix: None, fps: FpsWant::Highest }).unwrap();
        assert_eq!(p, Plan { mode: m(Pix::Mjpeg, 3840, 1080), fps: Some(60.0) });
    }

    #[test]
    fn an_exact_rate_is_asked_for_only_when_the_camera_offers_it_and_the_refusal_says_what_it_offers() {
        let w = |fps| Want { width: Some(1920), height: Some(1080), pix: None, fps };
        assert_eq!(plan(&stereo_cam_modes(), &w(FpsWant::Exactly(30.0))).unwrap(), Plan { mode: m(Pix::Mjpeg, 1920, 1080), fps: Some(30.0) });
        let e = plan(&stereo_cam_modes(), &w(FpsWant::Exactly(120.0))).unwrap_err();
        assert!(e.contains("120") && e.contains("1920x1080") && e.contains("60/30/15"), "{e}");
        // a pixel format that has the size but not the rate is not swapped for another silently
        let e = plan(&stereo_cam_modes(), &Want { width: Some(1920), height: Some(1080), pix: Some(Pix::Yuyv), fps: FpsWant::Exactly(60.0) }).unwrap_err();
        assert!(e.contains("YUYV") && e.contains("5"), "{e}");
    }

    #[test]
    fn a_size_the_camera_does_not_have_is_refused_with_the_list_and_half_a_size_is_refused() {
        let e = plan(&stereo_cam_modes(), &Want { width: Some(800), height: Some(600), pix: None, fps: FpsWant::Highest }).unwrap_err();
        assert!(e.contains("800x600") && e.contains("3840x1080"), "{e}");
        assert!(plan(&stereo_cam_modes(), &Want { width: Some(800), height: None, pix: None, fps: FpsWant::Camera }).is_err());
        assert!(plan(&[], &Want::highest()).is_err());
    }

    #[test]
    fn without_a_size_the_usual_one_is_used_and_without_a_rate_none_is_asked() {
        let p = plan(&stereo_cam_modes(), &Want::highest()).unwrap();
        assert_eq!((p.mode, p.fps), (m(Pix::Mjpeg, 1280, 720), Some(60.0)));
        let p = plan(&stereo_cam_modes(), &Want::CAMERA_DEFAULT).unwrap();
        assert_eq!((p.mode, p.fps), (m(Pix::Mjpeg, 1280, 720), None), "opening as before asks no rate");
        // a camera with only YUYV works too
        let yuyv = vec![RatedMode::new(m(Pix::Yuyv, 640, 480), vec![30.0, 15.0])];
        assert_eq!(plan(&yuyv, &Want::highest()).unwrap(), Plan { mode: m(Pix::Yuyv, 640, 480), fps: Some(30.0) });
    }

    #[test]
    fn a_camera_that_does_not_list_its_rates_is_opened_without_asking_one() {
        let silent = vec![RatedMode::new(m(Pix::Mjpeg, 1280, 720), vec![])];
        assert_eq!(plan(&silent, &Want::highest()).unwrap().fps, None);
        assert!(plan(&silent, &Want { fps: FpsWant::Exactly(60.0), ..Want::CAMERA_DEFAULT }).is_err());
    }

    #[test]
    fn the_meter_counts_from_the_first_picture_and_finds_the_longest_gap() {
        let mut me = FpsMeter::default();
        assert_eq!(me.fps(), None);
        me.record(500.0);
        assert_eq!(me.fps(), None, "one picture says nothing");
        for i in 1..=60 {
            me.record(500.0 + i as f64 * (1000.0 / 60.0));
        }
        let f = me.fps().unwrap();
        assert!((f - 60.0).abs() < 0.1, "{f}");
        assert!((me.longest_gap_ms() - 16.67).abs() < 0.1);
        let mut late = FpsMeter::default();
        for t in [0.0, 100.0, 200.0, 800.0] {
            late.record(t);
        }
        assert_eq!(late.longest_gap_ms(), 600.0);
        assert!((late.fps().unwrap() - 3.75).abs() < 0.01);
    }

    #[test]
    fn measuring_reads_a_fake_camera_for_a_short_time_and_reports_what_came() {
        let mut cap = FakeCapture { mode: m(Pix::Mjpeg, 320, 240), n: 0, controls: Default::default(), fail_after: None, granted: None };
        let r = measure(&mut cap, Duration::from_millis(400), 1000);
        assert!(r.frames >= 5 && r.fps.is_some() && r.error.is_none(), "{r:?}");
        // the fake sleeps about 20 ms a picture: far from 60, which is the point of measuring instead of believing the request
        assert!(r.fps.unwrap() < 60.0);
        let r = measure(&mut cap, Duration::from_secs(5), 3);
        assert_eq!(r.frames, 3, "stops at the frame count");
    }

    #[test]
    fn a_camera_pulled_out_during_a_measurement_ends_it_with_the_reason() {
        let mut cap = FakeCapture { mode: m(Pix::Mjpeg, 320, 240), n: 0, controls: Default::default(), fail_after: Some(4), granted: None };
        let r = measure(&mut cap, Duration::from_secs(5), 1000);
        assert_eq!(r.frames, 4);
        assert!(r.error.as_deref().unwrap().contains("disconnected"));
    }

    #[test]
    fn the_report_line_says_asked_granted_and_measured_apart() {
        let m1 = Measured { frames: 121, seconds: 2.1, fps: Some(58.94), longest_gap_ms: 31.0, error: None };
        let l = report_line(m(Pix::Mjpeg, 1920, 1080), Some(60.0), Some(60.0), Some(&m1));
        assert_eq!(l, "1920x1080 MJPEG asked 60, camera granted 60, measured 58.9 (121 pictures in 2.1 s, longest gap 31 ms)");
        let l = report_line(m(Pix::Yuyv, 640, 480), None, None, None);
        assert_eq!(l, "640x480 YUYV asked the camera's own rate, camera did not say what it granted");
        let none = Measured { frames: 0, seconds: 1.0, fps: None, longest_gap_ms: 0.0, error: Some("the camera was disconnected".into()) };
        assert!(report_line(m(Pix::Mjpeg, 1, 1), Some(30.0), Some(15.0), Some(&none)).contains("granted 15, measured nothing (0 picture(s) in 1.0 s) [the camera was disconnected]"));
    }

    #[test]
    fn the_fake_opener_offers_rates_and_grants_what_was_asked_or_the_nearest_it_has() {
        let o = FakeOpener::default();
        let dev = crate::fake::device("video0", "Stereo");
        let rated = o.rated_modes(&dev);
        assert!(rated.iter().any(|r| r.mode == m(Pix::Mjpeg, 1280, 720) && r.offers(60.0)));
        let opened = o.open_rated(&dev, &Want { width: Some(1280), height: Some(720), pix: None, fps: FpsWant::Highest }).unwrap();
        assert_eq!(opened.cap.mode(), m(Pix::Mjpeg, 1280, 720));
        assert_eq!(opened.cap.fps(), Some(60.0));
        let e = o.open_rated(&dev, &Want { width: Some(1280), height: Some(720), pix: None, fps: FpsWant::Exactly(144.0) });
        assert!(e.is_err());
        // opening the old way asks no rate and the camera says none
        assert_eq!(o.open(&dev, None).unwrap().cap.fps(), None);
    }
}
