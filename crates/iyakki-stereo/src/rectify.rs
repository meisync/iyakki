//! Rectification: a calibration in, eyes whose rows line up out.
use crate::linalg::*;
use crate::Image;

/// One lens: pinhole camera matrix and distortion terms. Two models:
/// * radial (`fisheye == false`): x_d = x (1 + k1 r^2 + k2 r^4) on normalised coordinates; `k3` and `k4` are not used;
/// * fisheye (`fisheye == true`, Kannala-Brandt): theta = atan(r), theta_d = theta (1 + k1 theta^2 + k2 theta^4 + k3 theta^6 + k4 theta^8),
///   x_d = x theta_d / r. For lenses of 100 degrees and more, where the radial model cannot follow the edge of the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub fx: f64,
    pub fy: f64,
    pub cx: f64,
    pub cy: f64,
    pub k1: f64,
    pub k2: f64,
    pub k3: f64,
    pub k4: f64,
    pub fisheye: bool,
}

impl Camera {
    /// No distortion.
    pub fn pinhole(fx: f64, fy: f64, cx: f64, cy: f64) -> Camera {
        Camera { fx, fy, cx, cy, k1: 0.0, k2: 0.0, k3: 0.0, k4: 0.0, fisheye: false }
    }
    /// The angle theta_d the fisheye model gives for the true angle theta.
    fn theta_d(&self, th: f64) -> f64 {
        let t2 = th * th;
        th * (1.0 + t2 * (self.k1 + t2 * (self.k2 + t2 * (self.k3 + t2 * self.k4))))
    }
    fn d_theta_d(&self, th: f64) -> f64 {
        let t2 = th * th;
        1.0 + t2 * (3.0 * self.k1 + t2 * (5.0 * self.k2 + t2 * (7.0 * self.k3 + t2 * 9.0 * self.k4)))
    }
    /// Pixel of a point in camera coordinates (z forward); `None` behind the camera.
    pub fn project(&self, p: &V3) -> Option<[f64; 2]> {
        if p[2] <= 1e-9 {
            return None;
        }
        let (x, y) = (p[0] / p[2], p[1] / p[2]);
        let r2 = x * x + y * y;
        if self.fisheye {
            let r = r2.sqrt();
            let d = if r < 1e-9 { 1.0 } else { self.theta_d(r.atan()) / r };
            return Some([self.fx * x * d + self.cx, self.fy * y * d + self.cy]);
        }
        let d = 1.0 + self.k1 * r2 + self.k2 * r2 * r2;
        Some([self.fx * x * d + self.cx, self.fy * y * d + self.cy])
    }
    /// The ray (z = 1) through a pixel, undoing the distortion.
    pub fn ray(&self, u: f64, v: f64) -> V3 {
        let (xd, yd) = ((u - self.cx) / self.fx, (v - self.cy) / self.fy);
        if self.fisheye {
            let rd = xd.hypot(yd);
            if rd < 1e-12 {
                return [xd, yd, 1.0];
            }
            // Newton on theta_d(theta) = rd; the lens never turns past a quarter turn
            let mut th = rd.min(1.5);
            for _ in 0..30 {
                let step = (self.theta_d(th) - rd) / self.d_theta_d(th).max(1e-6);
                th = (th - step).clamp(0.0, 1.55);
                if step.abs() < 1e-13 {
                    break;
                }
            }
            let s = th.tan() / rd;
            return [xd * s, yd * s, 1.0];
        }
        let (mut x, mut y) = (xd, yd);
        for _ in 0..40 {
            let r2 = x * x + y * y;
            let d = 1.0 + self.k1 * r2 + self.k2 * r2 * r2;
            x = xd / d;
            y = yd / d;
        }
        [x, y, 1.0]
    }
}

/// Both lenses and the pair: a point X_left in the left camera has X_right = R X_left + T in the right camera (metres).
#[derive(Clone, Debug, PartialEq)]
pub struct StereoCalib {
    pub left: Camera,
    pub right: Camera,
    pub r: M3,
    pub t: V3,
    pub w: usize,
    pub h: usize,
}

impl StereoCalib {
    /// Two equal lenses side by side, no turn: the right camera is `baseline` metres to the right.
    pub fn ideal(cam: Camera, baseline: f64, w: usize, h: usize) -> StereoCalib {
        StereoCalib { left: cam, right: cam, r: I3, t: [-baseline, 0.0, 0.0], w, h }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum RectifyError {
    /// The two cameras are at the same place.
    NoBaseline,
}

/// Lookup tables from the rectified pixels to the source pixels of both eyes.
pub struct Rectifier {
    pub w: usize,
    pub h: usize,
    /// The shared camera of the rectified pair (no distortion, the same row for both eyes).
    pub camera: Camera,
    pub baseline: f64,
    map_l: Vec<[f32; 2]>,
    map_r: Vec<[f32; 2]>,
}

impl Rectifier {
    /// Bouguet's way: each eye is turned half the pair's rotation toward the other, then both are turned so the line between the
    /// two centres is the x axis; both get one new camera (mean focal length and centre, no distortion).
    pub fn new(c: &StereoCalib) -> Result<Rectifier, RectifyError> {
        let baseline = norm(&c.t);
        if baseline < 1e-12 {
            return Err(RectifyError::NoBaseline);
        }
        let w = rot_log(&c.r);
        let rh = rot_exp(&[w[0] / 2.0, w[1] / 2.0, w[2] / 2.0]);
        let rht = tr3(&rh);
        // in the common frame X_right = X_left + tp, so the right centre is at -tp
        let tp = mulv3(&rht, &c.t);
        let n = norm(&tp);
        let e1 = [-tp[0] / n, -tp[1] / n, -tp[2] / n];
        let h = (e1[0] * e1[0] + e1[1] * e1[1]).sqrt();
        let e2 = if h < 1e-9 { [0.0, 1.0, 0.0] } else { [-e1[1] / h, e1[0] / h, 0.0] };
        let e3 = cross(&e1, &e2);
        let rrect = [e1, e2, e3];
        let rl = tr3(&mul3(&rrect, &rh));
        let rr = tr3(&mul3(&rrect, &rht));
        let camera = Camera {
            fx: (c.left.fx + c.right.fx) / 2.0,
            fy: (c.left.fy + c.right.fy) / 2.0,
            cx: (c.left.cx + c.right.cx) / 2.0,
            cy: (c.left.cy + c.right.cy) / 2.0,
            k1: 0.0,
            k2: 0.0,
            k3: 0.0,
            k4: 0.0,
            fisheye: false,
        };
        let build = |lens: &Camera, back: &M3| {
            let mut m = Vec::with_capacity(c.w * c.h);
            for v in 0..c.h {
                for u in 0..c.w {
                    let d = [(u as f64 - camera.cx) / camera.fx, (v as f64 - camera.cy) / camera.fy, 1.0];
                    let src = mulv3(back, &d);
                    m.push(match lens.project(&src) {
                        Some(p) => [p[0] as f32, p[1] as f32],
                        None => [-1.0, -1.0],
                    });
                }
            }
            m
        };
        Ok(Rectifier { w: c.w, h: c.h, camera, baseline, map_l: build(&c.left, &rl), map_r: build(&c.right, &rr) })
    }
    /// Both eyes rectified (same size as the source).
    pub fn rectify(&self, left: &Image, right: &Image) -> (Image, Image) {
        (remap(left, &self.map_l, self.w, self.h), remap(right, &self.map_r, self.w, self.h))
    }
    /// Source pixel of a rectified pixel of the left eye (for tests and overlays).
    pub fn source_left(&self, x: usize, y: usize) -> [f32; 2] {
        self.map_l[y * self.w + x]
    }
    pub fn source_right(&self, x: usize, y: usize) -> [f32; 2] {
        self.map_r[y * self.w + x]
    }
}

/// Bilinear sampling through a map; outside the source gives 0.
pub fn remap(src: &Image, map: &[[f32; 2]], w: usize, h: usize) -> Image {
    let c = src.channels;
    let mut out = Image::new(w, h, c);
    if src.w == 0 || src.h == 0 {
        return out;
    }
    let (maxx, maxy) = ((src.w - 1) as f32, (src.h - 1) as f32);
    for (px, &[sx, sy]) in out.data.chunks_exact_mut(c).zip(map.iter()) {
        if !(sx >= 0.0 && sy >= 0.0 && sx <= maxx && sy <= maxy) {
            continue;
        }
        let (x0, y0) = (sx.floor() as usize, sy.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(src.w - 1), (y0 + 1).min(src.h - 1));
        let (fx, fy) = (sx - x0 as f32, sy - y0 as f32);
        let at = |x: usize, y: usize, k: usize| src.data[(y * src.w + x) * c + k] as f32;
        for (k, o) in px.iter_mut().enumerate() {
            let top = at(x0, y0, k) * (1.0 - fx) + at(x1, y0, k) * fx;
            let bot = at(x0, y1, k) * (1.0 - fx) + at(x1, y1, k) * fx;
            *o = (top * (1.0 - fy) + bot * fy + 0.5) as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::*;

    const W: usize = 320;
    const H: usize = 240;

    fn cam() -> Camera {
        Camera::pinhole(300.0, 300.0, 160.0, 120.0)
    }

    fn mean_abs_diff(a: &Image, b: &Image, margin: usize) -> f64 {
        let (mut s, mut n) = (0.0, 0.0);
        for y in margin..a.h - margin {
            for x in margin..a.w - margin {
                s += (a.at(x, y) as f64 - b.at(x, y) as f64).abs();
                n += 1.0;
            }
        }
        s / n
    }

    #[test]
    fn camera_projection_and_ray_agree_with_and_without_distortion() {
        for (k1, k2) in [(0.0, 0.0), (-0.25, 0.08), (0.1, -0.02)] {
            let c = Camera { k1, k2, ..cam() };
            for &(u, v) in &[(160.0, 120.0), (10.0, 20.0), (300.0, 230.0), (50.5, 200.25)] {
                let d = c.ray(u, v);
                assert!((d[2] - 1.0).abs() < 1e-12);
                let p = c.project(&[d[0] * 3.0, d[1] * 3.0, 3.0]).unwrap();
                assert!((p[0] - u).abs() < 1e-6 && (p[1] - v).abs() < 1e-6, "{k1}: {p:?} vs {u},{v}");
            }
        }
        assert!(cam().project(&[0.0, 0.0, -1.0]).is_none());
    }

    #[test]
    fn identity_calibration_leaves_both_eyes_unchanged() {
        let (l, r) = shifted_pair(W, H, |_, _| 3.0);
        let rect = Rectifier::new(&StereoCalib::ideal(cam(), 0.1, W, H)).unwrap();
        let (l2, r2) = rect.rectify(&l, &r);
        assert_eq!(l2, l);
        assert_eq!(r2, r);
        assert!((rect.baseline - 0.1).abs() < 1e-12);
        assert!((rect.camera.fx - 300.0).abs() < 1e-9);
    }

    #[test]
    fn remap_samples_bilinear_and_blanks_outside() {
        let src = Image::gray_from_fn(4, 1, |x, _| (x * 60) as u8);
        let out = remap(&src, &[[0.5, 0.0], [2.25, 0.0], [-1.0, 0.0], [3.0, 0.0], [3.5, 0.0]], 5, 1);
        assert_eq!(out.data, vec![30, 135, 0, 180, 0]);
    }

    #[test]
    fn two_cameras_at_one_place_are_refused() {
        let mut c = StereoCalib::ideal(cam(), 0.1, W, H);
        c.t = [0.0; 3];
        assert_eq!(Rectifier::new(&c).err(), Some(RectifyError::NoBaseline));
    }

    fn ideal_pair() -> (Image, Image) {
        let c = cam();
        let l = render_plane(&c, &I3, [0.0; 3], 2.0, W, H, texture);
        let r = render_plane(&c, &I3, [0.12, 0.0, 0.0], 2.0, W, H, texture);
        (l, r)
    }

    #[test]
    fn a_turned_pair_is_rectified_to_what_the_ideal_rig_would_have_seen() {
        let (calib, ql, qr) = rig([0.02, -0.05, 0.03], 0.0, 0.0);
        let c = calib.left;
        let l = render_plane(&c, &ql, [0.0; 3], 2.0, W, H, texture);
        let r = render_plane(&c, &qr, [0.12, 0.0, 0.0], 2.0, W, H, texture);
        let (il, ir) = ideal_pair();
        // before: the turned pictures differ from the ideal ones a lot
        assert!(mean_abs_diff(&l, &il, 30) > 8.0);
        let rect = Rectifier::new(&calib).unwrap();
        let (l2, r2) = rect.rectify(&l, &r);
        assert!(mean_abs_diff(&l2, &il, 30) < 2.0, "left {}", mean_abs_diff(&l2, &il, 30));
        assert!(mean_abs_diff(&r2, &ir, 30) < 2.0, "right {}", mean_abs_diff(&r2, &ir, 30));
        assert!((rect.baseline - 0.12).abs() < 1e-9);
    }

    #[test]
    fn lens_distortion_is_taken_out_too() {
        let (calib, ql, qr) = rig([0.0, 0.03, -0.02], -0.22, 0.05);
        let c = calib.left;
        let l = render_plane(&c, &ql, [0.0; 3], 2.0, W, H, texture);
        let r = render_plane(&c, &qr, [0.12, 0.0, 0.0], 2.0, W, H, texture);
        let (il, ir) = ideal_pair();
        let (l2, r2) = Rectifier::new(&calib).unwrap().rectify(&l, &r);
        assert!(mean_abs_diff(&l2, &il, 40) < 2.5, "left {}", mean_abs_diff(&l2, &il, 40));
        assert!(mean_abs_diff(&r2, &ir, 40) < 2.5, "right {}", mean_abs_diff(&r2, &ir, 40));
    }

    #[test]
    fn rectified_points_of_both_eyes_share_a_row() {
        // a point in front of the pair, seen by the turned cameras, lands on the same rectified row in both
        let (calib, _, _) = rig([0.03, 0.04, -0.06], -0.1, 0.0);
        let rect = Rectifier::new(&calib).unwrap();
        let mut worst = 0.0f64;
        for y in (10..H - 10).step_by(37) {
            for x in (40..W - 10).step_by(41) {
                let sl = rect.source_left(x, y);
                let ray = calib.left.ray(sl[0] as f64, sl[1] as f64);
                let p = [ray[0] * 2.5, ray[1] * 2.5, 2.5];
                let pr = mulv3(&calib.r, &p);
                let q = [pr[0] + calib.t[0], pr[1] + calib.t[1], pr[2] + calib.t[2]];
                let pix = calib.right.project(&q).unwrap();
                // the right eye's rectified row y must pass within a pixel of where the point really lands
                let mut best = f64::MAX;
                for xx in 0..W {
                    let s = rect.source_right(xx, y);
                    best = best.min(((s[0] as f64 - pix[0]).powi(2) + (s[1] as f64 - pix[1]).powi(2)).sqrt());
                }
                worst = worst.max(best);
            }
        }
        assert!(worst < 0.8, "the point is {worst} px from the same row of the other eye");
    }
}
