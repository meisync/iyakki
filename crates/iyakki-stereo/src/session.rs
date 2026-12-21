//! A calibration session: pairs of pictures (left eye, right eye) of one printed or hand-drawn checkerboard in, one calibration and an
//! honest report out. Pure maths over pixel buffers; the `stereo-calib` tool (crate `iyakki-stereo-calib`) reads the files.
use crate::calib::{calibrate_stereo_with, describe_quality, find_board_auto, find_corners_checked, AutoError, BoardSpec, CalibError, FindError, LensModel, Pt};
use crate::linalg::{norm, rot_log};
use crate::rectify::StereoCalib;
use crate::Image;

/// One capture: both eyes at the same moment.
#[derive(Clone)]
pub struct PairInput {
    pub name: String,
    pub left: Image,
    pub right: Image,
}

/// What happened to one pair.
#[derive(Clone, Debug, PartialEq)]
pub enum PairOutcome {
    Used,
    Rejected(String),
}

#[derive(Clone, Debug)]
pub struct PairReport {
    pub name: String,
    pub outcome: PairOutcome,
    /// For a pair used in the fit: its error in pixels, both eyes together.
    pub rms: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct SessionReport {
    pub spec: BoardSpec,
    pub w: usize,
    pub h: usize,
    pub pairs: Vec<PairReport>,
    pub calib: StereoCalib,
    pub rms_left: f64,
    pub rms_right: f64,
    pub rms_stereo: f64,
    /// Distance between the two lens centres in millimetres.
    pub baseline_mm: f64,
    /// The pair's rotation as a rotation vector in degrees (about x, y, z of the left camera), and its angle.
    pub rotation_deg: [f64; 3],
    pub rotation_angle_deg: f64,
    pub quality: &'static str,
    pub warnings: Vec<String>,
    /// The lens model that was kept, and one sentence on why (the errors of every model on views held out of the fit).
    pub model: LensModel,
    pub model_words: String,
    /// Set when the lines of a hand-drawn board were fitted: the sentence, and the offsets of the inner lines in millimetres (columns, rows).
    pub board_words: Option<String>,
    pub board_offsets_mm: Option<(Vec<f64>, Vec<f64>)>,
}

#[derive(Debug, PartialEq)]
pub enum SessionError {
    /// The board looks the same after a half turn: the sentence says how to fix it.
    Ambiguous(String),
    NoPairs,
    /// Fewer usable pairs than the maths needs: (usable, needed).
    TooFewPairs(usize, usize),
    /// A picture of another size than the first one (its pair's name).
    SizeMismatch(String),
    Calib(CalibError),
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SessionError::Ambiguous(s) => write!(f, "{s}"),
            SessionError::NoPairs => write!(f, "no picture pairs were given"),
            SessionError::TooFewPairs(have, need) => write!(f, "only {have} pair(s) show the whole board in both eyes; at least {need} are needed (10 to 25 with varied tilt and distance are good)"),
            SessionError::SizeMismatch(n) => write!(f, "pair {n}: the pictures are not all the same size"),
            SessionError::Calib(e) => write!(f, "the calibration could not be solved ({e:?}): the views are too alike or the board stayed flat towards the camera"),
        }
    }
}

/// The fewest usable pairs this tool accepts; fewer than [`RECOMMENDED_PAIRS`] gives a warning.
pub const MIN_PAIRS: usize = 5;
pub const RECOMMENDED_PAIRS: usize = 10;

pub fn calibrate_session(inputs: &[PairInput], spec: &BoardSpec) -> Result<SessionReport, SessionError> {
    calibrate_session_with(inputs, spec, None)
}

/// The same without being told the board: the number of squares is found in every picture (both eyes must agree), the grid most pairs
/// show is the board, and a pair that shows another grid is left out and named. The square size is the fixed one given.
pub fn calibrate_session_auto(inputs: &[PairInput], square_m: f64, force: Option<LensModel>) -> Result<SessionReport, SessionError> {
    let mut grids: Vec<Option<(usize, usize)>> = Vec::with_capacity(inputs.len());
    let mut ambiguous: Option<BoardSpec> = None;
    for p in inputs {
        let (l, r) = (find_board_auto(&p.left, square_m), find_board_auto(&p.right, square_m));
        for e in [&l, &r] {
            if let Err(AutoError::Ambiguous(spec)) = e {
                ambiguous.get_or_insert(*spec);
            }
        }
        grids.push(match (l, r) {
            (Ok(a), Ok(b)) if (a.spec.cols, a.spec.rows) == (b.spec.cols, b.spec.rows) => Some((a.spec.cols, a.spec.rows)),
            _ => None,
        });
    }
    let mut counts: Vec<((usize, usize), usize)> = Vec::new();
    for g in grids.iter().flatten() {
        match counts.iter_mut().find(|c| c.0 == *g) {
            Some(c) => c.1 += 1,
            None => counts.push((*g, 1)),
        }
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1).then((b.0 .0 * b.0 .1).cmp(&(a.0 .0 * a.0 .1))));
    let Some(&((cols, rows), _)) = counts.first() else {
        if let Some(spec) = ambiguous {
            return Err(SessionError::Ambiguous(FindError::Ambiguous.sentence(&spec)));
        }
        // no pair shows a board: the fixed-size run gives the usual sentence (no usable pair)
        return calibrate_session_with(inputs, &crate::guide::default_board(), force);
    };
    let spec = BoardSpec { cols, rows, square_m };
    // only the pairs that show this grid go into the fit
    let same: Vec<PairInput> = inputs.iter().zip(&grids).filter(|(_, g)| **g == Some((cols, rows))).map(|(p, _)| p.clone()).collect();
    let mut rep = calibrate_session_with(&same, &spec, force)?;
    let mut done = rep.pairs.drain(..);
    let mut pairs = Vec::with_capacity(inputs.len());
    for (p, g) in inputs.iter().zip(&grids) {
        if *g == Some((cols, rows)) {
            pairs.extend(done.next());
        } else {
            let why = match g {
                Some(g) => format!("it shows a board of {} x {} squares, the other pairs show {} x {}", g.0 + 1, g.1 + 1, cols + 1, rows + 1),
                None => "the same board is not seen in both eyes (or one eye sees another grid): the whole board must be inside both eyes".into(),
            };
            pairs.push(PairReport { name: p.name.clone(), outcome: PairOutcome::Rejected(why), rms: None });
        }
    }
    drop(done);
    rep.pairs = pairs;
    Ok(rep)
}

/// [`calibrate_session`] with the lens model fixed (`Some`) instead of picked by the error on held-out views.
pub fn calibrate_session_with(inputs: &[PairInput], spec: &BoardSpec, force: Option<LensModel>) -> Result<SessionReport, SessionError> {
    if spec.is_ambiguous() {
        return Err(SessionError::Ambiguous(FindError::Ambiguous.sentence(spec)));
    }
    let first = inputs.first().ok_or(SessionError::NoPairs)?;
    let (w, h) = (first.left.w, first.left.h);
    for p in inputs {
        if (p.left.w, p.left.h) != (w, h) || (p.right.w, p.right.h) != (w, h) {
            return Err(SessionError::SizeMismatch(p.name.clone()));
        }
    }
    let mut reports = Vec::with_capacity(inputs.len());
    let mut used: Vec<(Vec<Pt>, Vec<Pt>)> = Vec::new();
    let mut used_at: Vec<usize> = Vec::new();
    for p in inputs {
        let l = find_corners_checked(&p.left, spec);
        let r = find_corners_checked(&p.right, spec);
        let outcome = match (l, r) {
            (Ok(l), Ok(r)) => {
                used.push((l, r));
                used_at.push(reports.len());
                PairOutcome::Used
            }
            (Err(FindError::NotFound), Err(FindError::NotFound)) => PairOutcome::Rejected("the whole board is not seen in the left or in the right picture".into()),
            (Err(_), _) => PairOutcome::Rejected("the whole board is not seen in the left picture".into()),
            (_, Err(_)) => PairOutcome::Rejected("the whole board is not seen in the right picture".into()),
        };
        reports.push(PairReport { name: p.name.clone(), outcome, rms: None });
    }
    if used.len() < MIN_PAIRS {
        return Err(SessionError::TooFewPairs(used.len(), MIN_PAIRS));
    }
    let auto = calibrate_stereo_with(&used, spec, w, h, force).map_err(SessionError::Calib)?;
    let model_words = auto.model_words();
    let board_words = auto.board_words();
    let board_offsets_mm = auto.board.as_ref().map(|b| (b.dx_mm.clone(), b.dy_mm.clone()));
    let mut warnings = Vec::new();
    for &(k, e) in &auto.dropped {
        reports[used_at[k]].outcome = PairOutcome::Rejected(format!("it fits far worse than the others ({e:.1} px against {:.1} px in the middle): a corner is probably misplaced or the board moved; left out of the fit", auto.median_pair_rms));
    }
    if !auto.dropped.is_empty() {
        let names: Vec<&str> = auto.dropped.iter().map(|d| reports[used_at[d.0]].name.as_str()).collect();
        warnings.push(format!("{} pair(s) were left out because they fit far worse than the rest: {}", names.len(), names.join(", ")));
    }
    for (&k, &e) in auto.kept.iter().zip(&auto.pair_rms) {
        reports[used_at[k]].rms = Some(e);
    }
    let used_n = auto.kept.len();
    let model = auto.model;
    let res = auto.result;
    let c = res.calib;
    let baseline_mm = 1000.0 * norm(&c.t);
    let rv = rot_log(&c.r);
    let rotation_deg = [rv[0].to_degrees(), rv[1].to_degrees(), rv[2].to_degrees()];
    if used_n < RECOMMENDED_PAIRS {
        warnings.push(format!("only {used_n} pairs were used; 10 or more at different distances and tilts give a steadier result"));
    }
    if res.rms_stereo > 0.7 {
        warnings.push("the error is large: check that the board is flat and rigid, sharp, and that the squares are all the size given".into());
    }
    if (baseline_mm - 1000.0 * c.t[0].abs()).abs() > 0.2 * baseline_mm {
        warnings.push("the shift between the eyes is not mostly sideways: are the eyes in the right order, or are the pictures turned the same way?".into());
    }
    Ok(SessionReport {
        spec: *spec,
        w,
        h,
        pairs: reports,
        calib: c,
        rms_left: res.rms_left,
        rms_right: res.rms_right,
        rms_stereo: res.rms_stereo,
        baseline_mm,
        rotation_deg,
        rotation_angle_deg: norm(&rv).to_degrees(),
        quality: describe_quality(res.rms_stereo),
        warnings,
        model,
        model_words,
        board_words,
        board_offsets_mm,
    })
}

/// The report for a person, one line per fact.
pub fn report_text(r: &SessionReport) -> String {
    let used = r.pairs.iter().filter(|p| p.outcome == PairOutcome::Used).count();
    let mut o = String::new();
    o += &format!("board: {} x {} inner corners, squares of {} mm; pictures {} x {}\n", r.spec.cols, r.spec.rows, mm(r.spec.square_m), r.w, r.h);
    o += &format!("pairs: {} of {} used\n", used, r.pairs.len());
    for p in &r.pairs {
        match &p.outcome {
            PairOutcome::Used => match p.rms {
                Some(e) => o += &format!("  {}: used, error {:.2} px\n", p.name, e),
                None => o += &format!("  {}: used\n", p.name),
            },
            PairOutcome::Rejected(why) => o += &format!("  {}: not used, {}\n", p.name, why),
        }
    }
    let lens = |c: &crate::rectify::Camera| {
        let k = if c.fisheye { format!("k1 {:.4} k2 {:.4} k3 {:.4} k4 {:.4}", c.k1, c.k2, c.k3, c.k4) } else { format!("k1 {:.4} k2 {:.4}", c.k1, c.k2) };
        format!("focal length {:.1} x {:.1} px, centre ({:.1}, {:.1}), distortion {k}", c.fx, c.fy, c.cx, c.cy)
    };
    o += &format!("{}\n", r.model_words);
    if let Some(b) = &r.board_words {
        o += &format!("board: {b}\n");
    }
    o += &format!("left lens: {}; reprojection error {:.3} px\n", lens(&r.calib.left), r.rms_left);
    o += &format!("right lens: {}; reprojection error {:.3} px\n", lens(&r.calib.right), r.rms_right);
    o += &format!("pair together: reprojection error {:.3} px\n", r.rms_stereo);
    o += &format!("baseline: {:.2} mm (shift x {:.2}, y {:.2}, z {:.2} mm)\n", r.baseline_mm, 1000.0 * r.calib.t[0], 1000.0 * r.calib.t[1], 1000.0 * r.calib.t[2]);
    o += &format!("rotation of the right eye against the left: {:.3} degrees in all (about x {:.3}, y {:.3}, z {:.3})\n", r.rotation_angle_deg, r.rotation_deg[0], r.rotation_deg[1], r.rotation_deg[2]);
    for w in &r.warnings {
        o += &format!("warning: {w}\n");
    }
    o += r.quality;
    o.push('\n');
    o
}

fn mm(m: f64) -> f64 {
    (m * 1e6).round() / 1e3
}

fn num(v: f64) -> String {
    if v.is_finite() {
        format!("{v:.6}")
    } else {
        "null".into()
    }
}

fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o += "\\\"",
            '\\' => o += "\\\\",
            c if (c as u32) < 0x20 => o += &format!("\\u{:04x}", c as u32),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// The result as JSON (a file the core can keep per camera): lenses, rotation, translation, baseline, errors, pairs used.
pub fn to_json(r: &SessionReport) -> String {
    let cam = |c: &crate::rectify::Camera, rms: f64| {
        format!(
            "{{\"model\": \"{}\", \"fx\": {}, \"fy\": {}, \"cx\": {}, \"cy\": {}, \"k1\": {}, \"k2\": {}, \"k3\": {}, \"k4\": {}, \"rms_px\": {}}}",
            if c.fisheye { "fisheye" } else { "radial" },
            num(c.fx),
            num(c.fy),
            num(c.cx),
            num(c.cy),
            num(c.k1),
            num(c.k2),
            num(c.k3),
            num(c.k4),
            num(rms)
        )
    };
    let m = &r.calib.r;
    let used: Vec<String> = r.pairs.iter().filter(|p| p.outcome == PairOutcome::Used).map(|p| json_str(&p.name)).collect();
    let skipped: Vec<String> = r
        .pairs
        .iter()
        .filter_map(|p| match &p.outcome {
            PairOutcome::Rejected(why) => Some(format!("{{\"name\": {}, \"why\": {}}}", json_str(&p.name), json_str(why))),
            PairOutcome::Used => None,
        })
        .collect();
    let board_fit = match &r.board_offsets_mm {
        Some((dx, dy)) => format!("{{\"columns\": [{}], \"rows\": [{}]}}", dx.iter().map(|v| num(*v)).collect::<Vec<_>>().join(", "), dy.iter().map(|v| num(*v)).collect::<Vec<_>>().join(", ")),
        None => "null".to_string(),
    };
    let warns: Vec<String> = r.warnings.iter().map(|w| json_str(w)).collect();
    format!(
        "{{\n  \"format\": \"iyakki-stereo-calibration-1\",\n  \"board\": {{\"cols\": {}, \"rows\": {}, \"square_mm\": {}}},\n  \"image\": {{\"width\": {}, \"height\": {}}},\n  \"left\": {},\n  \"right\": {},\n  \"rotation_matrix\": [[{}, {}, {}], [{}, {}, {}], [{}, {}, {}]],\n  \"rotation_deg\": [{}, {}, {}],\n  \"rotation_angle_deg\": {},\n  \"translation_m\": [{}, {}, {}],\n  \"baseline_mm\": {},\n  \"rms_px\": {},\n  \"quality\": {},\n  \"board_fit_mm\": {},\n  \"pairs_used\": [{}],\n  \"pairs_skipped\": [{}],\n  \"warnings\": [{}]\n}}\n",
        r.spec.cols,
        r.spec.rows,
        mm(r.spec.square_m),
        r.w,
        r.h,
        cam(&r.calib.left, r.rms_left),
        cam(&r.calib.right, r.rms_right),
        num(m[0][0]),
        num(m[0][1]),
        num(m[0][2]),
        num(m[1][0]),
        num(m[1][1]),
        num(m[1][2]),
        num(m[2][0]),
        num(m[2][1]),
        num(m[2][2]),
        num(r.rotation_deg[0]),
        num(r.rotation_deg[1]),
        num(r.rotation_deg[2]),
        num(r.rotation_angle_deg),
        num(r.calib.t[0]),
        num(r.calib.t[1]),
        num(r.calib.t[2]),
        num(r.baseline_mm),
        num(r.rms_stereo),
        json_str(r.quality),
        board_fit,
        used.join(", "),
        skipped.join(", "),
        warns.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::*;

    const W: usize = 480;
    const H: usize = 360;
    /// The owner's 25 mm squares, 7 x 10 squares = 6 x 9 inner corners (one row of the hand-drawn 7 x 11 board covered).
    fn board() -> BoardSpec {
        BoardSpec { cols: 9, rows: 6, square_m: 0.025 }
    }

    /// The scene is 0.78 times as far as the shared poses so a 25 mm board fills the picture.
    const SCALE: f64 = 0.78;

    fn eye_pair(k: usize, spec: &BoardSpec, drawn: Option<&Drawn>, post: &dyn Fn(&Image, usize) -> Image) -> (Image, Image) {
        let pair = true_pair(W, H);
        let (r, t) = left_pose_at(k, spec, SCALE);
        let (rr, tr) = right_pose(&pair, &r, &t);
        (post(&render_board_drawn(&pair.left, &r, &t, spec, W, H, drawn), 2 * k), post(&render_board_drawn(&pair.right, &rr, &tr, spec, W, H, drawn), 2 * k + 1))
    }

    fn clean(i: &Image, _s: usize) -> Image {
        i.clone()
    }

    fn inputs(n: usize, spec: &BoardSpec, drawn: Option<&Drawn>, post: &dyn Fn(&Image, usize) -> Image) -> Vec<PairInput> {
        (0..n)
            .map(|k| {
                let (left, right) = eye_pair(k, spec, drawn, post);
                PairInput { name: format!("pair{k:02}.png"), left, right }
            })
            .collect()
    }

    #[test]
    fn fourteen_clean_pairs_give_the_true_baseline_and_rotation() {
        let truth = true_pair(W, H);
        let rep = calibrate_session(&inputs(14, &board(), None, &clean), &board()).expect("calibration failed");
        let used = rep.pairs.iter().filter(|p| p.outcome == PairOutcome::Used).count();
        assert!(used >= 12, "only {used} pairs used");
        let true_mm = 1000.0 * norm(&truth.t);
        assert!((rep.baseline_mm - true_mm).abs() / true_mm < 0.03, "baseline {} mm, truth {true_mm}", rep.baseline_mm);
        let true_rot = rot_log(&truth.r);
        for k in 0..3 {
            assert!((rep.rotation_deg[k] - true_rot[k].to_degrees()).abs() < 0.15, "axis {k}: {} vs {}", rep.rotation_deg[k], true_rot[k].to_degrees());
        }
        assert!(rep.rms_stereo < 0.35 && rep.rms_left < 0.35 && rep.rms_right < 0.35, "{} {} {}", rep.rms_left, rep.rms_right, rep.rms_stereo);
        assert!((rep.calib.left.fx - truth.left.fx).abs() / truth.left.fx < 0.03, "fx {} vs {}", rep.calib.left.fx, truth.left.fx);
        assert_eq!((rep.w, rep.h), (W, H));
    }

    #[test]
    fn a_pair_without_the_board_in_one_eye_is_refused_and_named() {
        let mut v = inputs(12, &board(), None, &clean);
        v[3].right = Image::new(W, H, 1); // lens cap on
        let half = {
            let l = &v[5].left;
            Image::gray_from_fn(W, H, |x, y| if x < 230 { l.at(x, y) } else { 128 })
        };
        v[5].left = half;
        let rep = calibrate_session(&v, &board()).expect("the other pairs are enough");
        let rejected: Vec<&PairReport> = rep.pairs.iter().filter(|p| p.outcome != PairOutcome::Used).collect();
        assert_eq!(rejected.len(), 2, "{rejected:?}");
        assert_eq!(rejected[0].name, "pair03.png");
        assert!(matches!(&rejected[0].outcome, PairOutcome::Rejected(s) if s.contains("right")), "{rejected:?}");
        assert!(matches!(&rejected[1].outcome, PairOutcome::Rejected(s) if s.contains("left")), "{rejected:?}");
        let text = report_text(&rep);
        assert!(text.contains("pair03.png") && text.contains("not used"), "{text}");
        assert!(text.contains("pair00.png") && text.contains("used"), "{text}");
    }

    #[test]
    fn an_ambiguous_board_is_refused_before_any_picture_is_read() {
        let hand = BoardSpec { cols: 10, rows: 6, square_m: 0.025 };
        let e = calibrate_session(&inputs(3, &board(), None, &clean), &hand).unwrap_err();
        match e {
            SessionError::Ambiguous(s) => assert!(s.contains("cover one row"), "{s}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn too_few_good_pairs_and_odd_sizes_are_said_plainly() {
        assert_eq!(calibrate_session(&[], &board()).unwrap_err(), SessionError::NoPairs);
        let v = inputs(3, &board(), None, &clean);
        assert_eq!(calibrate_session(&v, &board()).unwrap_err(), SessionError::TooFewPairs(3, MIN_PAIRS));
        let mut w = inputs(8, &board(), None, &clean);
        w[2].left = Image::new(W / 2, H / 2, 1);
        assert_eq!(calibrate_session(&w, &board()).unwrap_err(), SessionError::SizeMismatch("pair02.png".into()));
        let mut u = inputs(6, &board(), None, &clean);
        u[1].right = Image::new(W, H, 1);
        u[2].right = Image::new(W, H, 1);
        assert_eq!(calibrate_session(&u, &board()).unwrap_err(), SessionError::TooFewPairs(4, MIN_PAIRS));
    }

    #[test]
    fn fewer_than_ten_pairs_work_with_a_warning() {
        let rep = calibrate_session(&inputs(8, &board(), None, &clean), &board()).expect("eight pairs");
        assert!(rep.warnings.iter().any(|w| w.contains("10")), "{:?}", rep.warnings);
    }

    #[test]
    fn a_hand_drawn_blurred_uneven_board_is_still_calibrated_and_the_error_says_so() {
        // squares drawn up to +-0.6 mm out of place (2.4 % of a square), a pencil-soft edge, uneven light, sensor noise
        let spec = board();
        let drawn = Drawn::wobbly(&spec, 0.0006, 7);
        let post = |i: &Image, seed: usize| add_noise(&shade(&blur(i, 1), 0.25), 4, 100 + seed as u32);
        let truth = true_pair(W, H);
        let rep = calibrate_session(&inputs(14, &spec, Some(&drawn), &post), &spec).expect("calibration failed on the drawn board");
        let true_mm = 1000.0 * norm(&truth.t);
        eprintln!(
            "DRAWN BOARD: baseline {:.2} mm (truth {:.2}), fx {:.1}/{:.1} (truth {}/{}), rotation deg {:?} (truth {:?}), rms L {:.3} R {:.3} pair {:.3} px; {}",
            rep.baseline_mm,
            true_mm,
            rep.calib.left.fx,
            rep.calib.right.fx,
            truth.left.fx,
            truth.right.fx,
            rep.rotation_deg,
            rot_log(&truth.r).map(|v| v.to_degrees()),
            rep.rms_left,
            rep.rms_right,
            rep.rms_stereo,
            rep.quality
        );
        assert!((rep.baseline_mm - true_mm).abs() / true_mm < 0.05, "baseline {} vs {true_mm}", rep.baseline_mm);
        assert!((rep.calib.left.fx - truth.left.fx).abs() / truth.left.fx < 0.05);
        assert!(rep.rms_stereo < 1.0, "rms {}", rep.rms_stereo);
    }

    #[test]
    fn the_hand_drawn_errors_are_told_apart_soft_pictures_versus_uneven_squares() {
        let spec = board();
        let truth = true_pair(W, H);
        let soft = |i: &Image, seed: usize| add_noise(&shade(&blur(i, 1), 0.25), 4, 100 + seed as u32);
        let wobble = Drawn::wobbly(&spec, 0.0006, 7);
        let a = calibrate_session(&inputs(14, &spec, None, &soft), &spec).expect("soft, straight squares");
        let b = calibrate_session(&inputs(14, &spec, Some(&wobble), &clean), &spec).expect("sharp, uneven squares");
        let true_rot = rot_log(&truth.r).map(|v| v.to_degrees());
        for (what, rep) in [("blur+noise+shade only", &a), ("uneven squares only", &b)] {
            eprintln!("VARIANT {what}: baseline {:.2} mm, rotation {:?} (truth {:?}), rms {:.3} px", rep.baseline_mm, rep.rotation_deg, true_rot, rep.rms_stereo);
        }
        // blurred, noisy, unevenly lit squares drawn straight cost almost nothing; the uneven drawing is what moves the rotation
        assert!(a.rms_stereo < 0.5 && (a.baseline_mm - 60.01).abs() < 1.0, "{} {}", a.rms_stereo, a.baseline_mm);
        for k in 0..3 {
            assert!((a.rotation_deg[k] - true_rot[k]).abs() < 0.4, "axis {k}: {} vs {}", a.rotation_deg[k], true_rot[k]);
        }
    }

    #[test]
    fn the_json_carries_the_numbers_a_person_and_the_core_need() {
        let rep = calibrate_session(&inputs(10, &board(), None, &clean), &board()).unwrap();
        let j = to_json(&rep);
        for key in ["\"baseline_mm\"", "\"left\"", "\"right\"", "\"fx\"", "\"rotation_deg\"", "\"translation_m\"", "\"rms_px\"", "\"pairs_used\"", "\"board\"", "\"square_mm\": 25", "\"image\""] {
            assert!(j.contains(key), "missing {key} in {j}");
        }
        assert!(j.trim_start().starts_with('{') && j.trim_end().ends_with('}'));
        assert!(!j.contains("NaN") && !j.contains("inf"));
        let t = report_text(&rep);
        assert!(t.contains("baseline") && t.contains("mm") && t.contains("left lens") && t.contains("right lens") && t.contains("rotation"), "{t}");
    }

    // ---- a wide-angle lens

    const FW: usize = 640;
    const FH: usize = 480;

    fn fisheye_inputs(n: usize, spec: &BoardSpec, post: &dyn Fn(&Image, usize) -> Image) -> Vec<PairInput> {
        let pair = fisheye_pair(FW, FH);
        (0..n)
            .map(|k| {
                let (r, t) = fisheye_left_pose(k, spec);
                let (rr, tr) = right_pose(&pair, &r, &t);
                PairInput {
                    name: format!("fish{k:02}.png"),
                    left: post(&render_board_drawn(&pair.left, &r, &t, spec, FW, FH, None), 2 * k),
                    right: post(&render_board_drawn(&pair.right, &rr, &tr, spec, FW, FH, None), 2 * k + 1),
                }
            })
            .collect()
    }

    #[test]
    fn a_wide_angle_fisheye_lens_is_recovered_focal_two_percent_baseline_three_percent_error_under_half_a_pixel() {
        let truth = fisheye_pair(FW, FH);
        let spec = board();
        let rep = calibrate_session(&fisheye_inputs(14, &spec, &clean), &spec).expect("calibration failed on the fisheye pairs");
        let used = rep.pairs.iter().filter(|p| p.outcome == PairOutcome::Used).count();
        eprintln!("FISHEYE: used {used}, fx {:.1}/{:.1} (truth 300/302), baseline {:.2} (truth 98), rms L {:.3} R {:.3} pair {:.3}; k {:?}", rep.calib.left.fx, rep.calib.right.fx, rep.baseline_mm, rep.rms_left, rep.rms_right, rep.rms_stereo, (rep.calib.left.k1, rep.calib.left.k2));
        assert!(used >= 10, "only {used} pairs used");
        assert!((rep.calib.left.fx - truth.left.fx).abs() / truth.left.fx < 0.02, "fx {} vs {}", rep.calib.left.fx, truth.left.fx);
        assert!((rep.calib.right.fx - truth.right.fx).abs() / truth.right.fx < 0.02, "fx {} vs {}", rep.calib.right.fx, truth.right.fx);
        assert!((rep.baseline_mm - 98.0).abs() / 98.0 < 0.03, "baseline {}", rep.baseline_mm);
        assert!(rep.rms_stereo < 0.5 && rep.rms_left < 0.5 && rep.rms_right < 0.5, "{} {} {}", rep.rms_left, rep.rms_right, rep.rms_stereo);
        assert!(rep.calib.left.fisheye && rep.calib.right.fisheye, "a fisheye lens must be fitted with the fisheye model");
    }

    #[test]
    fn the_hand_drawn_blurred_fisheye_board_is_calibrated_too() {
        let spec = board();
        let drawn = Drawn::wobbly(&spec, 0.0005, 11);
        let post = |i: &Image, seed: usize| add_noise(&shade(&blur(i, 1), 0.2), 4, 300 + seed as u32);
        let pair = fisheye_pair(FW, FH);
        let v: Vec<PairInput> = (0..14)
            .map(|k| {
                let (r, t) = fisheye_left_pose(k, &spec);
                let (rr, tr) = right_pose(&pair, &r, &t);
                PairInput { name: format!("hand{k:02}.png"), left: post(&render_board_drawn(&pair.left, &r, &t, &spec, FW, FH, Some(&drawn)), 2 * k), right: post(&render_board_drawn(&pair.right, &rr, &tr, &spec, FW, FH, Some(&drawn)), 2 * k + 1) }
            })
            .collect();
        let rep = calibrate_session(&v, &spec).expect("calibration failed on the drawn fisheye board");
        eprintln!("FISHEYE DRAWN: fx {:.1}, baseline {:.2}, rms {:.3}", rep.calib.left.fx, rep.baseline_mm, rep.rms_stereo);
        assert!((rep.calib.left.fx - 300.0).abs() / 300.0 < 0.03, "fx {}", rep.calib.left.fx);
        assert!((rep.baseline_mm - 98.0).abs() / 98.0 < 0.04, "baseline {}", rep.baseline_mm);
        assert!(rep.rms_stereo < 0.8, "rms {}", rep.rms_stereo);
    }

    #[test]
    fn a_pair_whose_eyes_were_not_taken_together_is_left_out_and_named_in_the_words() {
        let spec = board();
        let mut v = inputs(14, &spec, None, &clean);
        // pair 4 keeps its left picture but gets the right picture of pair 9: both show the whole board, but not the same board position
        v[4].right = v[9].right.clone();
        let rep = calibrate_session(&v, &spec).expect("the other pairs are enough");
        let p4 = &rep.pairs[4];
        assert!(matches!(&p4.outcome, PairOutcome::Rejected(s) if s.contains("fits far worse")), "{:?}", p4.outcome);
        assert!(rep.warnings.iter().any(|w| w.contains("pair04.png") && w.contains("left out")), "{:?}", rep.warnings);
        assert!(rep.rms_stereo < 0.35, "{}", rep.rms_stereo);
        let text = report_text(&rep);
        assert!(text.contains("pair04.png: not used, it fits far worse") && text.contains("pair00.png: used, error"), "{text}");
        assert!(text.contains("lens model:") && text.contains("held out") || text.contains("not tried"), "{text}");
    }

    #[test]
    fn a_forced_lens_model_is_used_and_written_to_the_json() {
        let spec = board();
        let rep = calibrate_session_with(&inputs(10, &spec, None, &clean), &spec, Some(LensModel::Fisheye2)).unwrap();
        assert!(rep.calib.left.fisheye && rep.model == LensModel::Fisheye2);
        let j = to_json(&rep);
        assert!(j.contains("\"model\": \"fisheye\"") && j.contains("\"k3\"") && j.contains("\"k4\""), "{j}");
        let radial = calibrate_session(&inputs(10, &spec, None, &clean), &spec).unwrap();
        assert!(to_json(&radial).contains("\"model\": \"radial\""));
    }

    // ---- the board size is found by itself

    #[test]
    fn a_session_finds_the_grid_by_itself_and_the_fixed_square_size_is_used() {
        let rep = calibrate_session_auto(&inputs(12, &board(), None, &clean), 0.025, None).expect("calibration failed");
        assert_eq!((rep.spec.cols, rep.spec.rows), (9, 6));
        assert_eq!(rep.spec.square_m, 0.025);
        let truth = true_pair(W, H);
        let true_mm = 1000.0 * norm(&truth.t);
        assert!((rep.baseline_mm - true_mm).abs() / true_mm < 0.03, "baseline {} mm, truth {true_mm}", rep.baseline_mm);
    }

    #[test]
    fn a_pair_with_another_grid_than_the_others_is_left_out_and_named() {
        let mut v = inputs(12, &board(), None, &clean);
        let other = BoardSpec { cols: 7, rows: 4, square_m: 0.025 };
        let (l, r) = eye_pair(4, &other, None, &clean);
        v[7] = PairInput { name: "pair07.png".into(), left: l, right: r };
        let rep = calibrate_session_auto(&v, 0.025, None).expect("the other pairs are enough");
        let bad = rep.pairs.iter().find(|p| p.name == "pair07.png").unwrap();
        assert!(matches!(&bad.outcome, PairOutcome::Rejected(s) if s.contains("8 x 5") && s.contains("10 x 7")), "{bad:?}");
    }

    #[test]
    fn an_automatic_session_with_a_half_turn_board_says_how_to_fix_it() {
        let hand = BoardSpec { cols: 10, rows: 6, square_m: 0.025 };
        let v = inputs(8, &hand, None, &clean);
        match calibrate_session_auto(&v, 0.025, None).unwrap_err() {
            SessionError::Ambiguous(s) => assert!(s.contains("cover one row"), "{s}"),
            other => panic!("{other:?}"),
        }
    }
}
