//! Lens models and the automatic calibration: the radial model and the fisheye (Kannala-Brandt) model are fitted, the one with the lower
//! error on views it was NOT fitted on is kept, and the pairs that fit worst are left out (and named). Own Levenberg-Marquardt that
//! uses the structure of the problem (a few shared numbers, six numbers per view), so a fit of 30 views takes well under a second.
use super::*;

/// Which lens model a calibration used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LensModel {
    /// x_d = x (1 + k1 r^2 + k2 r^4): ordinary lenses up to about 90 degrees across.
    Radial,
    /// Fisheye, theta_d = theta (1 + k1 theta^2 + k2 theta^4): two terms only (steady with few or similar views).
    Fisheye2,
    /// Fisheye with k1 to k4: wide lenses of 120 degrees and more.
    Fisheye4,
}

impl LensModel {
    pub const ALL: [LensModel; 3] = [LensModel::Radial, LensModel::Fisheye2, LensModel::Fisheye4];
    /// Numbers of one lens: fx, fy, cx, cy and the distortion terms.
    fn nl(self) -> usize {
        if self == LensModel::Fisheye4 {
            8
        } else {
            6
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            LensModel::Radial => "radial (k1, k2)",
            LensModel::Fisheye2 => "fisheye (k1, k2)",
            LensModel::Fisheye4 => "fisheye (k1 to k4)",
        }
    }
    fn camera(self, p: &[f64]) -> Camera {
        let k = |i: usize| p.get(i).copied().unwrap_or(0.0);
        Camera { fx: p[0], fy: p[1], cx: p[2], cy: p[3], k1: p[4], k2: p[5], k3: k(6), k4: k(7), fisheye: self != LensModel::Radial }
    }
    fn params(self, c: &Camera) -> Vec<f64> {
        let mut v = vec![c.fx, c.fy, c.cx, c.cy, c.k1, c.k2];
        if self == LensModel::Fisheye4 {
            v.extend([c.k3, c.k4]);
        }
        v
    }
}

fn pose_to6(p: &Pose) -> [f64; 6] {
    let w = rot_log(&p.r);
    [w[0], w[1], w[2], p.t[0], p.t[1], p.t[2]]
}

fn pose_of6(c: &[f64]) -> Pose {
    Pose { r: rot_exp(&[c[0], c[1], c[2]]), t: [c[3], c[4], c[5]] }
}

/// Levenberg-Marquardt over `ns` shared numbers and six numbers per view. `view(shared, pose6, v)` gives the residuals of view `v`.
/// Shared numbers marked `frozen` stay as they are. Returns the final sum of squares.
fn structured_lm(shared: &mut [f64], frozen: &[bool], poses: &mut [f64], nv: usize, view: &dyn Fn(&[f64], &[f64], usize) -> Vec<f64>, iterations: usize) -> f64 {
    let ns = shared.len();
    let n = ns + 6 * nv;
    let total = |s: &[f64], p: &[f64]| -> f64 { (0..nv).map(|v| view(s, &p[6 * v..6 * v + 6], v).iter().map(|x| x * x).sum::<f64>()).sum() };
    let mut cost = total(shared, poses);
    let mut lambda = 1e-3;
    for _ in 0..iterations {
        let mut jtj = vec![0.0; n * n];
        let mut g = vec![0.0; n];
        for v in 0..nv {
            let r = view(shared, &poses[6 * v..6 * v + 6], v);
            let m = r.len();
            // columns: the free shared numbers, then this view's six
            let mut cols: Vec<(usize, Vec<f64>)> = Vec::new();
            let mut s = shared.to_vec();
            for k in 0..ns {
                if frozen[k] {
                    continue;
                }
                let h = 1e-6 * (1.0 + s[k].abs());
                let old = s[k];
                s[k] = old + h;
                let rp = view(&s, &poses[6 * v..6 * v + 6], v);
                s[k] = old - h;
                let rm = view(&s, &poses[6 * v..6 * v + 6], v);
                s[k] = old;
                cols.push((k, (0..m).map(|i| (rp[i] - rm[i]) / (2.0 * h)).collect()));
            }
            let mut pv = poses[6 * v..6 * v + 6].to_vec();
            for k in 0..6 {
                let h = 1e-6 * (1.0 + pv[k].abs());
                let old = pv[k];
                pv[k] = old + h;
                let rp = view(shared, &pv, v);
                pv[k] = old - h;
                let rm = view(shared, &pv, v);
                pv[k] = old;
                cols.push((ns + 6 * v + k, (0..m).map(|i| (rp[i] - rm[i]) / (2.0 * h)).collect()));
            }
            for (a, ca) in &cols {
                g[*a] += ca.iter().zip(&r).map(|(x, y)| x * y).sum::<f64>();
                for (b, cb) in &cols {
                    if b >= a {
                        jtj[a * n + b] += ca.iter().zip(cb).map(|(x, y)| x * y).sum::<f64>();
                    }
                }
            }
        }
        for a in 0..n {
            for b in 0..a {
                jtj[a * n + b] = jtj[b * n + a];
            }
        }
        let mut improved = false;
        for _ in 0..25 {
            let mut aug = jtj.clone();
            for k in 0..n {
                let fro = k < ns && frozen[k];
                aug[k * n + k] = if fro { 1.0 } else { aug[k * n + k] + lambda * jtj[k * n + k].max(1e-12) };
            }
            let neg: Vec<f64> = g.iter().map(|v| -v).collect();
            if let Some(delta) = solve(&aug, &neg, n) {
                let ts: Vec<f64> = shared.iter().zip(&delta[..ns]).map(|(a, d)| a + d).collect();
                let tp: Vec<f64> = poses.iter().zip(&delta[ns..]).map(|(a, d)| a + d).collect();
                let ct = total(&ts, &tp);
                if ct.is_finite() && ct < cost {
                    let done = (cost - ct) < 1e-13 * cost.max(1e-300);
                    shared.copy_from_slice(&ts);
                    poses.copy_from_slice(&tp);
                    cost = ct;
                    lambda = (lambda / 4.0).max(1e-15);
                    improved = !done;
                    break;
                }
            }
            lambda *= 5.0;
        }
        if !improved {
            break;
        }
    }
    cost
}

fn view_res(cam: &Camera, pose: &Pose, obj: &[[f64; 2]], seen: &[Pt]) -> Vec<f64> {
    let mut o = Vec::with_capacity(obj.len() * 2);
    view_residuals(cam, pose, obj, seen, &mut o);
    o
}

/// The board's pose in one picture for a given lens, from the homography of the undistorted rays.
fn pose_guess(cam: &Camera, seen: &[Pt], obj: &[[f64; 2]]) -> Option<Pose> {
    let n: Vec<Pt> = seen
        .iter()
        .map(|p| {
            let r = cam.ray(p[0], p[1]);
            [r[0], r[1]]
        })
        .collect();
    if n.iter().any(|p| !p[0].is_finite() || !p[1].is_finite() || p[0].abs() > 50.0 || p[1].abs() > 50.0) {
        return None;
    }
    let h = homography(obj, &n)?;
    Some(pose_from_homography(&h, 1.0, 1.0, 0.0, 0.0))
}

fn guess_poses(cam: &Camera, views: &[Vec<Pt>], obj: &[[f64; 2]]) -> Option<Vec<f64>> {
    let mut v = Vec::new();
    for s in views {
        v.extend_from_slice(&pose_to6(&pose_guess(cam, s, obj)?));
    }
    Some(v)
}

fn rms_of(cost: f64, points: usize) -> f64 {
    (cost / points.max(1) as f64).sqrt()
}

/// One lens of the given model from several views of the board. For the radial model this is [`calibrate_mono`]'s starting point;
/// the fisheye models start from a scan of focal lengths and equidistant projection.
pub fn calibrate_mono_model(views: &[Vec<Pt>], spec: &BoardSpec, w: usize, h: usize, model: LensModel) -> Result<MonoResult, CalibError> {
    check_views(views, spec)?;
    let obj = spec.object_points();
    let nl = model.nl();
    let (ox, oy) = (w as f64 / 2.0, h as f64 / 2.0);
    let s = w.max(h) as f64;
    // the lens and its starting poses
    // the ordinary route first (Zhang's closed form, fine for mild distortion), else a scan of focal lengths
    let zhang = (model == LensModel::Radial).then(|| {
        let norm_obj = &obj;
        let mut hs = Vec::new();
        for v in views {
            let np: Vec<Pt> = v.iter().map(|p| [(p[0] - ox) / s, (p[1] - oy) / s]).collect();
            hs.push(homography(norm_obj, &np)?);
        }
        let (fx, fy, cx, cy) = intrinsics_from_homographies(&hs)?;
        let mut l = vec![fx * s, fy * s, cx * s + ox, cy * s + oy, 0.0, 0.0];
        let cam = model.camera(&l);
        let mut p = Vec::new();
        for hm in &hs {
            p.extend_from_slice(&pose_to6(&pose_from_homography(hm, fx, fy, cx, cy)));
        }
        l.truncate(nl);
        let c: f64 = views.iter().enumerate().map(|(v, sv)| view_res(&cam, &pose_of6(&p[6 * v..6 * v + 6]), &obj, sv).iter().map(|x| x * x).sum::<f64>()).sum();
        c.is_finite().then_some((l, p))
    });
    let (mut lens, mut poses) = if let Some(Some(init)) = zhang {
        init
    } else {
        let mut best: Option<(f64, Vec<f64>, Vec<f64>)> = None;
        for i in 0..14 {
            let f = s * 0.15 * (10.0f64).powf(i as f64 / 13.0);
            let mut l = vec![f, f, ox, oy, 0.0, 0.0];
            if nl == 8 {
                l.extend([0.0, 0.0]);
            }
            let cam = model.camera(&l);
            let Some(p) = guess_poses(&cam, views, &obj) else { continue };
            let c: f64 = views.iter().enumerate().map(|(v, sv)| view_res(&cam, &pose_of6(&p[6 * v..6 * v + 6]), &obj, sv).iter().map(|x| x * x).sum::<f64>()).sum();
            if c.is_finite() && best.as_ref().is_none_or(|b| c < b.0) {
                best = Some((c, l, p));
            }
        }
        let (_, l, p) = best.ok_or(CalibError::Degenerate)?;
        (l, p)
    };
    let nv = views.len();
    let view = |l: &[f64], p: &[f64], v: usize| view_res(&model.camera(l), &pose_of6(p), &obj, &views[v]);
    if model != LensModel::Radial {
        // first only the focal lengths and the poses, then everything
        let frozen: Vec<bool> = (0..nl).map(|k| k >= 2).collect();
        structured_lm(&mut lens, &frozen, &mut poses, nv, &view, 40);
    }
    let frozen = vec![false; nl];
    let cost = structured_lm(&mut lens, &frozen, &mut poses, nv, &view, 80);
    let camera = model.camera(&lens);
    let rms = rms_of(cost, nv * obj.len());
    if !rms.is_finite() || !camera.fx.is_finite() || camera.fx <= 0.0 || camera.fy <= 0.0 {
        return Err(CalibError::Degenerate);
    }
    Ok(MonoResult { camera, rms, poses: (0..nv).map(|v| pose_of6(&poses[6 * v..6 * v + 6])).collect() })
}

/// RMS error of `cam` on views it was not fitted on (only their poses are fitted).
fn held_out_rms(cam: &Camera, views: &[Vec<Pt>], obj: &[[f64; 2]]) -> Option<f64> {
    let mut poses = guess_poses(cam, views, obj)?;
    let mut lens = vec![0.0; 0];
    let view = |_: &[f64], p: &[f64], v: usize| view_res(cam, &pose_of6(p), obj, &views[v]);
    let cost = structured_lm(&mut lens, &[], &mut poses, views.len(), &view, 40);
    let r = rms_of(cost, views.len() * obj.len());
    r.is_finite().then_some(r)
}

/// Error on held-out views for each model: the views are split into folds, each fold is predicted by a lens fitted on the others.
fn cross_validate(eyes: &[&[Vec<Pt>]], spec: &BoardSpec, w: usize, h: usize, model: LensModel) -> Option<f64> {
    let obj = spec.object_points();
    let (mut sum, mut count) = (0.0, 0usize);
    for views in eyes {
        let n = views.len();
        let folds = if n < 8 { n } else { 4 };
        for f in 0..folds {
            let train: Vec<Vec<Pt>> = views.iter().enumerate().filter(|(i, _)| i % folds != f).map(|(_, v)| v.clone()).collect();
            let test: Vec<Vec<Pt>> = views.iter().enumerate().filter(|(i, _)| i % folds == f).map(|(_, v)| v.clone()).collect();
            if train.len() < 4 || test.is_empty() {
                return None;
            }
            let m = calibrate_mono_model(&train, spec, w, h, model).ok()?;
            let e = held_out_rms(&m.camera, &test, &obj)?;
            sum += e * e * (test.len() * obj.len()) as f64;
            count += test.len() * obj.len();
        }
    }
    (count > 0).then(|| (sum / count as f64).sqrt())
}

/// The calibration of a session: the model that was kept, how every model did, the pairs left out.
#[derive(Clone, Debug)]
pub struct AutoResult {
    pub result: StereoResult,
    pub model: LensModel,
    /// Per model: the error in pixels on views held out of the fit (`None`: the model could not be fitted).
    pub held_out: Vec<(LensModel, Option<f64>)>,
    /// The pairs (indexes into the input) that were left out because they fit far worse than the rest, with their error in pixels.
    pub dropped: Vec<(usize, f64)>,
    /// The pairs (indexes into the input) the result is built from.
    pub kept: Vec<usize>,
    /// The error of the middle pair, in pixels (what "far worse" was measured against).
    pub median_pair_rms: f64,
    /// The error of each kept pair (same order as `kept`), both eyes together, in pixels.
    pub pair_rms: Vec<f64>,
    /// The person chose the model; it was not picked by the held-out error.
    pub forced: bool,
    /// Where the lines of the drawn board really are, when fitting them lowered the error clearly (a hand-drawn board).
    pub board: Option<BoardFit>,
}

impl AutoResult {
    /// When the lines of the drawn board were fitted: one sentence with the largest offset.
    pub fn board_words(&self) -> Option<String> {
        self.board.as_ref().map(|b| format!("the lines of the drawn board are up to {:.2} mm off their place; their real places were fitted, which lowered the error", b.largest_mm()))
    }
    /// Why this model: one sentence with the numbers.
    pub fn model_words(&self) -> String {
        if self.forced {
            return format!("lens model: {} (chosen by the person, not by the held-out error)", self.model.name());
        }
        let list: Vec<String> = self.held_out.iter().map(|(m, e)| format!("{} {}", m.name(), e.map_or("could not be fitted".to_string(), |e| if e > 100.0 { "over 100 px".to_string() } else { format!("{e:.2} px") }))).collect();
        let why = match self.model {
            LensModel::Radial if self.held_out.len() == 1 => "the ordinary lens model already places views it has not seen to a fraction of a pixel, so the fisheye models were not tried",
            LensModel::Radial => "the ordinary lens model fits views it has not seen at least as well, so it is used",
            _ => "it predicts views it has not seen best, so it is used (the lens is a wide-angle one)",
        };
        format!("lens model: {}; error on views held out of the fit: {}; {}", self.model.name(), list.join(", "), why)
    }
}

fn pair_errors(res: &StereoResult, pairs: &[(Vec<Pt>, Vec<Pt>)], poses: &[Pose], obj: &[[f64; 2]]) -> Vec<f64> {
    let (r, t) = (res.calib.r, res.calib.t);
    poses
        .iter()
        .zip(pairs)
        .map(|(p, (l, rt))| {
            let rp = Pose { r: mul3(&r, &p.r), t: { let x = mulv3(&r, &p.t); [x[0] + t[0], x[1] + t[1], x[2] + t[2]] } };
            let mut v = view_res(&res.calib.left, p, obj, l);
            v.extend(view_res(&res.calib.right, &rp, obj, rt));
            (v.iter().map(|x| x * x).sum::<f64>() / (v.len() / 2) as f64).sqrt()
        })
        .collect()
}

/// Both lenses and the pair for one model: the lenses are first fitted alone, then everything together (lenses, pair, poses).
/// The board as it was really drawn: the position of each inner line (columns, rows) in millimetres off the ideal grid.
/// The first and last line stay where they are (they fix the scale), so only the lines in between are fitted.
#[derive(Clone, Debug, PartialEq)]
pub struct BoardFit {
    pub dx_mm: Vec<f64>,
    pub dy_mm: Vec<f64>,
}

impl BoardFit {
    fn from_params(spec: &BoardSpec, p: &[f64]) -> BoardFit {
        let mut dx = vec![0.0; spec.cols];
        let mut dy = vec![0.0; spec.rows];
        for i in 1..spec.cols - 1 {
            dx[i] = p[i - 1];
        }
        for j in 1..spec.rows - 1 {
            dy[j] = p[spec.cols - 2 + j - 1];
        }
        BoardFit { dx_mm: dx, dy_mm: dy }
    }
    fn object_points(&self, spec: &BoardSpec) -> Vec<[f64; 2]> {
        let mut v = Vec::with_capacity(spec.cols * spec.rows);
        for j in 0..spec.rows {
            for i in 0..spec.cols {
                v.push([i as f64 * spec.square_m + self.dx_mm[i] * 1e-3, j as f64 * spec.square_m + self.dy_mm[j] * 1e-3]);
            }
        }
        v
    }
    /// The largest the drawn lines are off their place, in millimetres.
    pub fn largest_mm(&self) -> f64 {
        self.dx_mm.iter().chain(&self.dy_mm).fold(0.0, |a: f64, b| a.max(b.abs()))
    }
}

type JointFit = (StereoResult, Vec<Pose>, Option<BoardFit>);

fn stereo_joint(pairs: &[(Vec<Pt>, Vec<Pt>)], spec: &BoardSpec, w: usize, h: usize, model: LensModel, board: bool) -> Result<JointFit, CalibError> {
    let lefts: Vec<Vec<Pt>> = pairs.iter().map(|p| p.0.clone()).collect();
    let rights: Vec<Vec<Pt>> = pairs.iter().map(|p| p.1.clone()).collect();
    check_views(&lefts, spec)?;
    check_views(&rights, spec)?;
    let (ml, mr) = (calibrate_mono_model(&lefts, spec, w, h, model)?, calibrate_mono_model(&rights, spec, w, h, model)?);
    let obj = spec.object_points();
    let (mut ws, mut ts): (Vec<V3>, Vec<V3>) = (Vec::new(), Vec::new());
    for (pl, pr) in ml.poses.iter().zip(&mr.poses) {
        let r = mul3(&pr.r, &tr3(&pl.r));
        let rt = mulv3(&r, &pl.t);
        ws.push(rot_log(&r));
        ts.push([pr.t[0] - rt[0], pr.t[1] - rt[1], pr.t[2] - rt[2]]);
    }
    let med = |v: &[V3], k: usize| {
        let mut c: Vec<f64> = v.iter().map(|x| x[k]).collect();
        c.sort_by(|a, b| a.total_cmp(b));
        c[c.len() / 2]
    };
    let nl = model.nl();
    let mut shared = model.params(&ml.camera);
    shared.extend(model.params(&mr.camera));
    shared.extend([med(&ws, 0), med(&ws, 1), med(&ws, 2), med(&ts, 0), med(&ts, 1), med(&ts, 2)]);
    let nb = if board { spec.cols - 2 + spec.rows - 2 } else { 0 };
    shared.extend(std::iter::repeat_n(0.0, nb));
    let mut poses = Vec::new();
    for p in &ml.poses {
        poses.extend_from_slice(&pose_to6(p));
    }
    let view = |s: &[f64], p: &[f64], v: usize| {
        let (cl, cr) = (model.camera(&s[..nl]), model.camera(&s[nl..2 * nl]));
        let r = rot_exp(&[s[2 * nl], s[2 * nl + 1], s[2 * nl + 2]]);
        let t = [s[2 * nl + 3], s[2 * nl + 4], s[2 * nl + 5]];
        let pl = pose_of6(p);
        let x = mulv3(&r, &pl.t);
        let pr = Pose { r: mul3(&r, &pl.r), t: [x[0] + t[0], x[1] + t[1], x[2] + t[2]] };
        let drawn;
        let ob = if board {
            drawn = BoardFit::from_params(spec, &s[2 * nl + 6..]).object_points(spec);
            &drawn
        } else {
            &obj
        };
        let mut o = view_res(&cl, &pl, ob, &pairs[v].0);
        o.extend(view_res(&cr, &pr, ob, &pairs[v].1));
        o
    };
    let frozen = vec![false; shared.len()];
    let cost = structured_lm(&mut shared, &frozen, &mut poses, pairs.len(), &view, 80);
    let rms_stereo = rms_of(cost, 2 * pairs.len() * obj.len());
    if !rms_stereo.is_finite() {
        return Err(CalibError::Degenerate);
    }
    let (cl, cr) = (model.camera(&shared[..nl]), model.camera(&shared[nl..2 * nl]));
    let r = rot_exp(&[shared[2 * nl], shared[2 * nl + 1], shared[2 * nl + 2]]);
    let t = [shared[2 * nl + 3], shared[2 * nl + 4], shared[2 * nl + 5]];
    let fit = board.then(|| BoardFit::from_params(spec, &shared[2 * nl + 6..]));
    let obj = fit.as_ref().map_or(obj, |f| f.object_points(spec));
    let lposes: Vec<Pose> = (0..pairs.len()).map(|v| pose_of6(&poses[6 * v..6 * v + 6])).collect();
    let rposes: Vec<Pose> = lposes.iter().map(|p| { let x = mulv3(&r, &p.t); Pose { r: mul3(&r, &p.r), t: [x[0] + t[0], x[1] + t[1], x[2] + t[2]] } }).collect();
    let res = StereoResult {
        calib: StereoCalib { left: cl, right: cr, r, t, w, h },
        rms_left: rms_on(&cl, &lposes, &lefts, &obj),
        rms_right: rms_on(&cr, &rposes, &rights, &obj),
        rms_stereo,
    };
    Ok((res, lposes, fit))
}

fn rms_on(cam: &Camera, poses: &[Pose], views: &[Vec<Pt>], obj: &[[f64; 2]]) -> f64 {
    let mut r = Vec::new();
    for (p, v) in poses.iter().zip(views) {
        view_residuals(cam, p, obj, v, &mut r);
    }
    (r.iter().map(|x| x * x).sum::<f64>() / (r.len() / 2).max(1) as f64).sqrt()
}

/// Held-out error of the radial model below which the fisheye models are not tried, in pixels.
const GOOD_ENOUGH_PX: f64 = 0.2;

/// Above this error (pixels) the lines of the board are fitted too.
const BOARD_FIT_FROM_PX: f64 = 0.5;

/// The fewest pairs a robust fit keeps.
const KEEP_AT_LEAST: usize = 5;

/// Both lenses and the pair, with the lens model chosen by the error on held-out views and the worst-fitting pairs left out.
/// A pair is left out when its error is more than 2.5 times the middle pair's and more than 1 px above it (at most a quarter of the pairs,
/// at most three rounds); the pairs and their errors are in the result.
pub fn calibrate_stereo_auto(pairs: &[(Vec<Pt>, Vec<Pt>)], spec: &BoardSpec, w: usize, h: usize) -> Result<AutoResult, CalibError> {
    calibrate_stereo_with(pairs, spec, w, h, None)
}

/// [`calibrate_stereo_auto`] with the lens model fixed (`Some`) instead of chosen.
pub fn calibrate_stereo_with(pairs: &[(Vec<Pt>, Vec<Pt>)], spec: &BoardSpec, w: usize, h: usize, force: Option<LensModel>) -> Result<AutoResult, CalibError> {
    let lefts: Vec<Vec<Pt>> = pairs.iter().map(|p| p.0.clone()).collect();
    let rights: Vec<Vec<Pt>> = pairs.iter().map(|p| p.1.clone()).collect();
    check_views(&lefts, spec)?;
    check_views(&rights, spec)?;
    let obj = spec.object_points();
    let mut kept: Vec<usize> = (0..pairs.len()).collect();
    let mut dropped: Vec<(usize, f64)> = Vec::new();
    let mut held_out: Vec<(LensModel, Option<f64>)> = Vec::new();
    let mut model = LensModel::Radial;
    for round in 0..4 {
        let sub: Vec<(Vec<Pt>, Vec<Pt>)> = kept.iter().map(|&i| pairs[i].clone()).collect();
        if round == 0 {
            if let Some(m) = force {
                model = m;
            } else {
            let (l, r): (Vec<Vec<Pt>>, Vec<Vec<Pt>>) = (sub.iter().map(|p| p.0.clone()).collect(), sub.iter().map(|p| p.1.clone()).collect());
            // the ordinary model first: when it already places held-out corners to a fifth of a pixel nothing else is tried
            held_out = Vec::new();
            for &m in &LensModel::ALL {
                held_out.push((m, cross_validate(&[&l, &r], spec, w, h, m)));
                if m == LensModel::Radial && held_out[0].1.is_some_and(|e| e < GOOD_ENOUGH_PX) {
                    break;
                }
            }
            // the lower held-out error wins; a model that needs more numbers must win by 5 % to be kept over a simpler one
            let mut best: Option<(LensModel, f64)> = None;
            for (m, e) in &held_out {
                if let Some(e) = e {
                    if best.is_none_or(|(_, b)| *e < b * 0.95) {
                        best = Some((*m, *e));
                    }
                }
            }
            model = best.map(|b| b.0).unwrap_or(LensModel::Radial);
            }
        }
        let (res, poses, _) = stereo_joint(&sub, spec, w, h, model, false)?;
        let errs = pair_errors(&res, &sub, &poses, &obj);
        let mut sorted = errs.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let med = sorted[sorted.len() / 2];
        let budget = (pairs.len() / 4).saturating_sub(dropped.len());
        let mut worst: Vec<(usize, f64)> = errs.iter().enumerate().filter(|(_, &e)| e > 2.5 * med && e > med + 1.0).map(|(k, &e)| (k, e)).collect();
        worst.sort_by(|a, b| b.1.total_cmp(&a.1));
        worst.truncate(budget.min(sub.len().saturating_sub(KEEP_AT_LEAST)));
        if worst.is_empty() || round == 3 {
            let mut out = AutoResult { result: res, model, held_out, dropped, kept, median_pair_rms: med, pair_rms: errs, forced: force.is_some(), board: None };
            // a hand-drawn board has uneven squares: when the error is still large, fit where the lines really are,
            // and keep that only when it clearly lowers the error
            if out.result.rms_stereo > BOARD_FIT_FROM_PX && spec.cols > 2 && spec.rows > 2 && sub.len() >= 8 {
                if let Ok((r2, p2, Some(fit))) = stereo_joint(&sub, spec, w, h, model, true) {
                    if r2.rms_stereo < 0.85 * out.result.rms_stereo {
                        out.pair_rms = pair_errors(&r2, &sub, &p2, &fit.object_points(spec));
                        out.result = r2;
                        out.board = Some(fit);
                    }
                }
            }
            return Ok(out);
        }
        let gone: Vec<usize> = worst.iter().map(|w| w.0).collect();
        for (k, e) in &worst {
            dropped.push((kept[*k], *e));
        }
        kept = kept.iter().enumerate().filter(|(k, _)| !gone.contains(k)).map(|(_, &i)| i).collect();
    }
    unreachable!()
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::*;

    fn spec() -> BoardSpec {
        BoardSpec { cols: 9, rows: 6, square_m: 0.025 }
    }

    /// The corners a camera sees of the board at a pose (rotation vector, centre), no picture involved.
    fn corners(cam: &Camera, r: &M3, t: &V3) -> Vec<Pt> {
        spec().object_points().iter().map(|p| { let x = mulv3(r, &[p[0], p[1], 0.0]); cam.project(&[x[0] + t[0], x[1] + t[1], x[2] + t[2]]).unwrap() }).collect()
    }

    /// Boards spread over a wide field: (tilt vector, centre of the board) from straight ahead out to about 55 degrees off the axis.
    fn wide_poses() -> Vec<(V3, V3)> {
        let mut v = Vec::new();
        let angles = [0.0f64, 0.45, 0.8, 1.0];
        for (a, &th) in angles.iter().enumerate() {
            for k in 0..4 {
                let az = k as f64 * 1.6 + a as f64 * 0.7;
                let z = 0.3;
                let d = z * th.tan();
                let tilt = [0.3 * (az + 1.0).sin() - 0.2, 0.35 * az.cos() + 0.1 * a as f64, 0.5 * az.sin()];
                v.push((tilt, [d * az.cos(), d * az.sin(), z]));
            }
        }
        v
    }

    fn board_pose(tilt: &V3, c: &V3) -> (M3, V3) {
        let r = rot_exp(tilt);
        let mid = mulv3(&r, &[4.0 * 0.025, 2.5 * 0.025, 0.0]);
        (r, [c[0] - mid[0], c[1] - mid[1], c[2] - mid[2]])
    }

    #[test]
    fn a_fisheye_camera_projects_and_unprojects_and_the_radial_one_is_unchanged() {
        let f = Camera { fx: 300.0, fy: 301.0, cx: 320.0, cy: 240.0, k1: -0.03, k2: 0.02, k3: -0.006, k4: 0.001, fisheye: true };
        for p in [[0.0, 0.0, 1.0], [0.4, -0.3, 1.0], [1.5, 0.9, 1.0], [-1.2, 0.2, 0.7]] {
            let px = f.project(&p).unwrap();
            let ray = f.ray(px[0], px[1]);
            let (a, b) = ([p[0] / p[2], p[1] / p[2]], [ray[0], ray[1]]);
            assert!((a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9, "{p:?} -> {px:?} -> {ray:?}");
        }
        // equidistant at k = 0: the pixel distance from the centre is f times the angle
        let e = Camera { k1: 0.0, k2: 0.0, k3: 0.0, k4: 0.0, ..f };
        let px = e.project(&[1.0, 0.0, 1.0]).unwrap();
        assert!((px[0] - 320.0 - 300.0 * std::f64::consts::FRAC_PI_4).abs() < 1e-9, "{px:?}");
        let r = Camera { fx: 500.0, fy: 500.0, cx: 100.0, cy: 100.0, k1: -0.1, k2: 0.02, ..Camera::pinhole(0.0, 0.0, 0.0, 0.0) };
        let px = r.project(&[0.2, 0.1, 1.0]).unwrap();
        assert!((px[0] - (100.0 + 500.0 * 0.2 * (1.0 - 0.1 * 0.05 + 0.02 * 0.0025))).abs() < 1e-9, "{px:?}");
    }

    #[test]
    fn one_wide_fisheye_lens_is_recovered_from_corners_over_the_whole_field() {
        let truth = Camera { fx: 300.0, fy: 301.0, cx: 322.0, cy: 238.0, k1: -0.03, k2: 0.02, k3: -0.006, k4: 0.001, fisheye: true };
        let views: Vec<Vec<Pt>> = wide_poses().iter().map(|(t, c)| { let (r, tt) = board_pose(t, c); corners(&truth, &r, &tt) }).collect();
        let m = calibrate_mono_model(&views, &spec(), 640, 480, LensModel::Fisheye4).expect("the fisheye lens was not solved");
        assert!(m.rms < 0.05, "rms {}", m.rms);
        assert!((m.camera.fx - 300.0).abs() / 300.0 < 0.02, "fx {}", m.camera.fx);
        assert!(m.camera.fisheye);
    }

    #[test]
    fn the_radial_model_cannot_follow_the_edge_of_a_wide_field_and_the_fisheye_one_can() {
        let truth = Camera { fx: 300.0, fy: 301.0, cx: 322.0, cy: 238.0, k1: -0.03, k2: 0.02, k3: -0.006, k4: 0.001, fisheye: true };
        let views: Vec<Vec<Pt>> = wide_poses().iter().map(|(t, c)| { let (r, tt) = board_pose(t, c); corners(&truth, &r, &tt) }).collect();
        let radial = calibrate_mono_model(&views, &spec(), 640, 480, LensModel::Radial);
        let fish = calibrate_mono_model(&views, &spec(), 640, 480, LensModel::Fisheye4).unwrap();
        eprintln!("WIDE FIELD: radial {:?}, fisheye {:.4}", radial.as_ref().map(|r| r.rms), fish.rms);
        if let Ok(r) = radial {
            assert!(r.rms > 5.0 * fish.rms.max(0.01), "radial {} fisheye {}", r.rms, fish.rms);
        }
    }

    fn fisheye_pairs() -> (Vec<(Vec<Pt>, Vec<Pt>)>, StereoCalib) {
        let truth = fisheye_pair(640, 480);
        let v = wide_poses()
            .iter()
            .map(|(t, c)| {
                let (r, tt) = board_pose(t, c);
                let (rr, tr) = right_pose(&truth, &r, &tt);
                (corners(&truth.left, &r, &tt), corners(&truth.right, &rr, &tr))
            })
            .collect();
        (v, truth)
    }

    #[test]
    fn the_automatic_choice_takes_the_fisheye_model_for_a_fisheye_lens_and_gets_focal_baseline_and_error_right() {
        let (pairs, truth) = fisheye_pairs();
        let a = calibrate_stereo_auto(&pairs, &spec(), 640, 480).expect("no calibration");
        eprintln!("AUTO fisheye: {} | fx {:.1} baseline {:.2} rms {:.4}", a.model_words(), a.result.calib.left.fx, 1000.0 * norm(&a.result.calib.t), a.result.rms_stereo);
        assert_ne!(a.model, LensModel::Radial, "{}", a.model_words());
        assert!((a.result.calib.left.fx - truth.left.fx).abs() / truth.left.fx < 0.02);
        assert!((a.result.calib.right.fx - truth.right.fx).abs() / truth.right.fx < 0.02);
        assert!((1000.0 * norm(&a.result.calib.t) - 98.0).abs() / 98.0 < 0.03);
        assert!(a.result.rms_stereo < 0.5);
        assert!(a.dropped.is_empty());
        assert!(a.model_words().contains("held out") && a.model_words().contains("fisheye"), "{}", a.model_words());
    }

    #[test]
    fn the_automatic_choice_keeps_the_radial_model_for_an_ordinary_lens() {
        let truth = true_pair(480, 360);
        let pairs: Vec<(Vec<Pt>, Vec<Pt>)> = (0..14)
            .map(|k| {
                let s = spec();
                let (r, t) = left_pose_at(k, &s, 0.78);
                let (rr, tr) = right_pose(&truth, &r, &t);
                (corners(&truth.left, &r, &t), corners(&truth.right, &rr, &tr))
            })
            .collect();
        let a = calibrate_stereo_auto(&pairs, &spec(), 480, 360).expect("no calibration");
        assert_eq!(a.model, LensModel::Radial, "{}", a.model_words());
        assert!((a.result.calib.left.fx - truth.left.fx).abs() / truth.left.fx < 0.01);
        assert!((1000.0 * norm(&a.result.calib.t) - 60.0).abs() < 0.6);
        assert!(a.result.rms_stereo < 0.05);
    }

    #[test]
    fn the_pairs_that_fit_far_worse_are_left_out_and_named() {
        let (mut pairs, truth) = fisheye_pairs();
        // pair 3: the right eye's corners are 9 px off to the side (a board that moved between the two shots); pair 9: a corner badly placed
        for p in pairs[3].1.iter_mut() {
            p[0] += 9.0;
        }
        pairs[9].0[20][1] += 14.0;
        let a = calibrate_stereo_auto(&pairs, &spec(), 640, 480).expect("no calibration");
        let gone: Vec<usize> = a.dropped.iter().map(|d| d.0).collect();
        assert!(gone.contains(&3) && gone.contains(&9), "dropped {gone:?}");
        assert_eq!(a.kept.len() + a.dropped.len(), pairs.len());
        assert!(a.result.rms_stereo < 0.2, "rms after dropping {}", a.result.rms_stereo);
        assert!((1000.0 * norm(&a.result.calib.t) - 98.0).abs() / 98.0 < 0.03);
        assert!((a.result.calib.left.fx - truth.left.fx).abs() / truth.left.fx < 0.02);
        for d in &a.dropped {
            assert!(d.1 > a.median_pair_rms * 2.5, "{d:?} median {}", a.median_pair_rms);
        }
    }

    #[test]
    fn a_good_set_loses_no_pair_and_a_forced_model_is_said_to_be_forced() {
        let (pairs, _) = fisheye_pairs();
        let a = calibrate_stereo_with(&pairs, &spec(), 640, 480, Some(LensModel::Fisheye4)).unwrap();
        assert!(a.dropped.is_empty() && a.forced && a.model == LensModel::Fisheye4);
        assert!(a.model_words().contains("chosen by the person"), "{}", a.model_words());
        assert_eq!(a.pair_rms.len(), a.kept.len());
    }

    #[test]
    fn the_places_of_unevenly_drawn_lines_are_found_and_lower_the_error() {
        // a board whose inner lines are drawn up to 1.2 mm off: the pairs see the drawn board, the maths is told the ideal one
        let truth = true_pair(480, 360);
        let sp = spec();
        let dx = [0.0, 0.9, -1.2, 0.5, 1.1, -0.7, 0.3, -0.9, 0.0];
        let dy = [0.0, -1.0, 0.8, 0.6, -0.4, 0.0];
        let drawn: Vec<[f64; 2]> = (0..sp.rows).flat_map(|j| (0..sp.cols).map(move |i| (i, j))).map(|(i, j)| [i as f64 * 0.025 + dx[i] * 1e-3, j as f64 * 0.025 + dy[j] * 1e-3]).collect();
        let see = |cam: &Camera, r: &M3, t: &V3| -> Vec<Pt> { drawn.iter().map(|p| { let x = mulv3(r, &[p[0], p[1], 0.0]); cam.project(&[x[0] + t[0], x[1] + t[1], x[2] + t[2]]).unwrap() }).collect() };
        let pairs: Vec<(Vec<Pt>, Vec<Pt>)> = (0..14)
            .map(|k| {
                let (r, t) = left_pose_at(k, &sp, 0.78);
                let (rr, tr) = right_pose(&truth, &r, &t);
                (see(&truth.left, &r, &t), see(&truth.right, &rr, &tr))
            })
            .collect();
        let a = calibrate_stereo_auto(&pairs, &sp, 480, 360).expect("no calibration");
        let b = a.board.as_ref().expect("the uneven lines were not fitted");
        eprintln!("BOARD FIT: rms {:.3}, offsets x {:?} y {:?}; {}", a.result.rms_stereo, b.dx_mm, b.dy_mm, a.board_words().unwrap());
        assert!(a.result.rms_stereo < 0.1, "rms {}", a.result.rms_stereo);
        for (i, v) in dx.iter().enumerate() {
            assert!((b.dx_mm[i] - v).abs() < 0.15, "column line {i}: {} vs {v}", b.dx_mm[i]);
        }
        for (j, v) in dy.iter().enumerate() {
            assert!((b.dy_mm[j] - v).abs() < 0.15, "row line {j}: {} vs {v}", b.dy_mm[j]);
        }
        assert!((1000.0 * norm(&a.result.calib.t) - 60.0).abs() < 0.9);
        // a straight board is never given offsets
        let (good, _) = fisheye_pairs();
        assert!(calibrate_stereo_auto(&good, &sp, 640, 480).unwrap().board.is_none());
    }
}
