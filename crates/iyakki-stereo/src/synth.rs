//! Test-only: pictures rendered from a known camera, so the tests know the true answer.
use crate::linalg::*;
use crate::rectify::Camera;
use crate::Image;

/// A smooth, band-limited texture over a plane in metres (wavelengths 3 to 12 cm), values 0..255.
pub fn texture(x: f64, y: f64) -> f64 {
    let t = [(37.0, 11.0, 0.3), (-23.0, 41.0, 1.1), (61.0, -17.0, 2.0), (19.0, 29.0, 0.7), (-53.0, -47.0, 4.0), (83.0, 9.0, 5.0)];
    let mut v = 0.0;
    for (fx, fy, ph) in t {
        v += (fx * x + fy * y + ph).sin();
    }
    (128.0 + v * 16.0 + 40.0 * value_noise(x / 0.02, y / 0.02)).clamp(0.0, 255.0)
}

/// Smooth random values on a lattice (smoothstep between cell corners), -1..1: breaks the repeat of a sum of sines.
fn value_noise(x: f64, y: f64) -> f64 {
    let hash = |i: i64, j: i64| {
        let mut h = (i.wrapping_mul(374761393) ^ j.wrapping_mul(668265263)) as u64;
        h = (h ^ (h >> 13)).wrapping_mul(1274126177);
        ((h ^ (h >> 16)) & 0xffff) as f64 / 32767.5 - 1.0
    };
    let (i, j) = (x.floor(), y.floor());
    let (fx, fy) = (x - i, y - j);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (i, j) = (i as i64, j as i64);
    let top = hash(i, j) * (1.0 - sx) + hash(i + 1, j) * sx;
    let bot = hash(i, j + 1) * (1.0 - sx) + hash(i + 1, j + 1) * sx;
    top * (1.0 - sy) + bot * sy
}

/// Renders a plane z = z0 of the ideal frame, seen from a camera at `centre` whose axes are the ideal axes turned by `q`
/// (camera ray d_cam gives the ideal-frame ray qT d_cam): the same convention the rectifier uses for its common frame.
pub fn render_plane(cam: &Camera, q: &M3, centre: V3, z0: f64, w: usize, h: usize, tex: impl Fn(f64, f64) -> f64) -> Image {
    let qt = tr3(q);
    Image::gray_from_fn(w, h, |u, v| {
        let d = cam.ray(u as f64, v as f64);
        let dc = mulv3(&qt, &d);
        let t = z0 / dc[2];
        let p = [centre[0] + t * dc[0], centre[1] + t * dc[1]];
        tex(p[0], p[1]).round() as u8
    })
}

/// A rectified pair with a known disparity map: the right picture is the left texture shifted by `shift(x, y)` pixels.
pub fn shifted_pair(w: usize, h: usize, shift: impl Fn(usize, usize) -> f64) -> (Image, Image) {
    // right(x, y) = left(x + d(x,y)): built from an analytic texture so a fractional d is exact. The texture is evaluated in pixels.
    let tex = |x: f64, y: f64| texture(x * 0.004, y * 0.004);
    let left = Image::gray_from_fn(w, h, |x, y| tex(x as f64, y as f64).round() as u8);
    // right pixel xr sees the point left pixel xl = xr + d: for a map defined on the left, use the fixed-point: d at the left pixel
    // is used for a locally constant shift, which is exact for the constant and the slowly varying maps the tests use.
    let right = Image::gray_from_fn(w, h, |x, y| {
        let mut d = shift(x, y);
        for _ in 0..3 {
            d = shift(((x as f64 + d).round().max(0.0) as usize).min(w - 1), y);
        }
        tex(x as f64 + d, y as f64).round() as u8
    });
    (left, right)
}

/// A rig built from the ideal one (both axes aligned, baseline B): the left camera is the ideal frame turned by Rh^T, the
/// right by Rh with Rh = exp(w/2), so R = exp(w) and T = -Rh (B,0,0); the rectifier must find the ideal frame again.
/// The rectify test rig: the ideal pair (baseline 0.12 m, f 300 px) with the left camera turned by Rh^T and the right by Rh, Rh = exp(w/2).
pub fn rig(w: V3, k1: f64, k2: f64) -> (crate::rectify::StereoCalib, M3, M3) {
    let rh = rot_exp(&[w[0] / 2.0, w[1] / 2.0, w[2] / 2.0]);
    let b = 0.12;
    let c = Camera { k1, k2, ..Camera::pinhole(300.0, 300.0, 160.0, 120.0) };
    let calib = crate::rectify::StereoCalib { left: c, right: c, r: rot_exp(&w), t: mulv3(&rh, &[-b, 0.0, 0.0]), w: 320, h: 240 };
    (calib, tr3(&rh), rh)
}


// ---- the calibration scene

use crate::calib::BoardSpec;
use crate::rectify::StereoCalib;

/// The true pair the calibration tests must find again: slightly different lenses with distortion, a small turn, a 6 cm baseline.
pub fn true_pair(w: usize, h: usize) -> StereoCalib {
    StereoCalib {
        left: Camera { fx: 520.0, fy: 523.0, cx: 243.0, cy: 178.0, k1: -0.12, k2: 0.03, ..Camera::pinhole(0.0, 0.0, 0.0, 0.0) },
        right: Camera { fx: 517.0, fy: 519.0, cx: 238.0, cy: 182.0, k1: -0.10, k2: 0.02, ..Camera::pinhole(0.0, 0.0, 0.0, 0.0) },
        r: rot_exp(&[0.004, -0.006, 0.003]),
        t: [-0.06, 0.0007, 0.001],
        w,
        h,
    }
}

pub fn spec() -> BoardSpec {
    BoardSpec { cols: 9, rows: 6, square_m: 0.03 }
}

/// Board poses seen by the left camera: (rotation vector, position of the board's centre) with a spread of tilts, turns and distances.
pub fn board_poses() -> Vec<(V3, V3)> {
    vec![
        ([0.0, 0.0, 0.0], [0.03, 0.0, 0.55]),
        ([0.35, -0.25, 0.05], [0.03, 0.01, 0.60]),
        ([-0.4, 0.3, -0.1], [0.035, -0.01, 0.58]),
        ([0.2, 0.5, 0.3], [0.03, 0.0, 0.62]),
        ([-0.3, -0.45, -0.25], [0.03, 0.01, 0.57]),
        ([0.5, 0.1, 0.4], [0.035, 0.0, 0.66]),
        ([-0.15, 0.55, -0.4], [0.03, -0.01, 0.64]),
        ([0.45, 0.4, 0.1], [0.03, 0.015, 0.7]),
        ([-0.5, 0.0, 0.2], [0.04, 0.0, 0.6]),
        ([0.1, -0.55, 0.35], [0.03, -0.01, 0.68]),
        ([0.3, 0.3, -0.5], [0.03, 0.0, 0.56]),
        ([-0.35, -0.2, 0.0], [0.025, 0.01, 0.75]),
        ([0.0, 0.35, 0.6], [0.03, 0.0, 0.6]),
        ([0.25, -0.35, -0.35], [0.03, 0.0, 0.72]),
    ]
}

/// A board seen by a camera: `r`, `t` take board coordinates (metres, the first inner corner at the origin) to camera coordinates.
/// The squares are dark where (i + j) is even, with the square outside the first corner dark; 4 x 4 samples per pixel; flat grey around the board.
pub fn render_board(cam: &Camera, r: &M3, t: &V3, spec: &BoardSpec, w: usize, h: usize) -> Image {
    render_board_drawn(cam, r, t, spec, w, h, None)
}

/// Where a hand-drawn board's lines really are: the line k (k = -1 .. cols for the columns, -1 .. rows for the rows, index k + 1)
/// sits `offset[k + 1]` metres away from its ideal place k * square.
pub struct Drawn {
    pub dx: Vec<f64>,
    pub dy: Vec<f64>,
}

impl Drawn {
    /// Deterministic offsets of +-`amp` metres (uneven squares).
    pub fn wobbly(spec: &BoardSpec, amp: f64, seed: u32) -> Drawn {
        let mut s = seed;
        let mut next = |n: usize| -> Vec<f64> {
            (0..n)
                .map(|_| {
                    s = s.wrapping_mul(1664525).wrapping_add(1013904223);
                    ((s >> 8) as f64 / (1u64 << 24) as f64 * 2.0 - 1.0) * amp
                })
                .collect()
        };
        let dx = next(spec.cols + 2);
        let dy = next(spec.rows + 2);
        Drawn { dx, dy }
    }
    /// The true board position of the inner corner (i, j) in metres.
    pub fn corner(&self, spec: &BoardSpec, i: usize, j: usize) -> [f64; 2] {
        [i as f64 * spec.square_m + self.dx[i + 1], j as f64 * spec.square_m + self.dy[j + 1]]
    }
    /// A real board position in metres to the ideal grid position (piecewise linear between the drawn lines).
    fn ideal(off: &[f64], sq: f64, b: f64) -> f64 {
        let n = off.len() as i64; // lines -1 ..= n - 2
        let guess = (b / sq).floor() as i64;
        for k in (guess - 1).max(-1)..=(guess + 1).min(n - 3) {
            let (p0, p1) = (k as f64 * sq + off[(k + 1) as usize], (k + 1) as f64 * sq + off[(k + 2) as usize]);
            if b >= p0 && b < p1 {
                return k as f64 * sq + (b - p0) / (p1 - p0) * sq;
            }
        }
        b
    }
}

/// [`render_board`] with the lines of a hand-drawn board (`drawn`), when given.
pub fn render_board_drawn(cam: &Camera, r: &M3, t: &V3, spec: &BoardSpec, w: usize, h: usize, drawn: Option<&Drawn>) -> Image {
    let col = |k: usize| [r[0][k], r[1][k], r[2][k]];
    let (c0, c1, n) = (col(0), col(1), col(2));
    let nt = dot(&n, t);
    Image::gray_from_fn(w, h, |u, v| {
        let mut acc = 0.0f64;
        // 4 x 4 samples: an edge that runs along the pixel grid then still lands to a quarter of a pixel
        for a in 0..4 {
            for b in 0..4 {
                let d = cam.ray(u as f64 + (a as f64 + 0.5) / 4.0 - 0.5, v as f64 + (b as f64 + 0.5) / 4.0 - 0.5);
                let den = dot(&n, &d);
                let mut val = 128.0;
                if den.abs() > 1e-9 {
                    let lam = nt / den;
                    if lam > 0.0 {
                        let p = [lam * d[0] - t[0], lam * d[1] - t[1], lam * d[2] - t[2]];
                        let (mut bx, mut by) = (dot(&c0, &p), dot(&c1, &p));
                        if let Some(d) = drawn {
                            bx = Drawn::ideal(&d.dx, spec.square_m, bx);
                            by = Drawn::ideal(&d.dy, spec.square_m, by);
                        }
                        let (bx, by) = (bx / spec.square_m, by / spec.square_m);
                        let (i, j) = (bx.floor() as i64, by.floor() as i64);
                        if i >= -1 && i < spec.cols as i64 && j >= -1 && j < spec.rows as i64 {
                            val = if (i + j).rem_euclid(2) == 0 { 30.0 } else { 225.0 };
                        }
                    }
                }
                acc += val;
            }
        }
        (acc / 16.0).round() as u8
    })
}

/// The pose of the board for `board_poses()[k]` in the left camera frame: R from the rotation vector, t so the board's centre is at `c`.
pub fn left_pose(k: usize, spec: &BoardSpec) -> (M3, V3) {
    left_pose_at(k, spec, 1.0)
}

/// [`left_pose`] with the whole scene `scale` times as far (a small board needs to be closer to fill the picture).
pub fn left_pose_at(k: usize, spec: &BoardSpec, scale: f64) -> (M3, V3) {
    let (w, c) = board_poses()[k];
    let c = [c[0] * scale, c[1] * scale, c[2] * scale];
    let r = rot_exp(&w);
    let mid = [(spec.cols - 1) as f64 * spec.square_m / 2.0, (spec.rows - 1) as f64 * spec.square_m / 2.0, 0.0];
    let rm = mulv3(&r, &mid);
    (r, [c[0] - rm[0], c[1] - rm[1], c[2] - rm[2]])
}

/// The same board seen by the right camera of `pair`.
pub fn right_pose(pair: &StereoCalib, r: &M3, t: &V3) -> (M3, V3) {
    let rr = mul3(&pair.r, r);
    let tt = mulv3(&pair.r, t);
    (rr, [tt[0] + pair.t[0], tt[1] + pair.t[1], tt[2] + pair.t[2]])
}

/// Deterministic noise of +-amp grey levels.
pub fn add_noise(img: &Image, amp: i32, seed: u32) -> Image {
    let mut s = seed;
    let mut o = img.clone();
    for v in o.data.iter_mut() {
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        *v = (*v as i32 + ((s >> 16) as i32 % (2 * amp + 1)) - amp).clamp(0, 255) as u8;
    }
    o
}

/// A box blur of radius `rad` pixels (a pencil board photographed a little out of focus).
pub fn blur(img: &Image, rad: usize) -> Image {
    let (w, h) = (img.w, img.h);
    let mut tmp = vec![0.0f64; w * h];
    let n = (2 * rad + 1) as f64;
    for y in 0..h {
        for x in 0..w {
            let mut a = 0.0;
            for d in 0..=2 * rad {
                a += img.data[y * w + (x + d).saturating_sub(rad).min(w - 1)] as f64;
            }
            tmp[y * w + x] = a / n;
        }
    }
    Image::gray_from_fn(w, h, |x, y| {
        let mut a = 0.0;
        for d in 0..=2 * rad {
            a += tmp[((y + d).saturating_sub(rad)).min(h - 1) * w + x];
        }
        (a / n).round() as u8
    })
}

/// Uneven light: a brightness ramp of +-`amount` (0..1) from left to right, the way a lamp lights a sheet from one side.
pub fn shade(img: &Image, amount: f64) -> Image {
    Image::gray_from_fn(img.w, img.h, |x, y| {
        let k = 1.0 + amount * (x as f64 / img.w as f64 * 2.0 - 1.0);
        (img.at(x, y) as f64 * k).clamp(0.0, 255.0).round() as u8
    })
}

// ---- a wide-angle (fisheye) scene

/// A fisheye pair for the calibration tests: 640 x 480, about 120 degrees across, a 98 mm baseline and a small turn.
pub fn fisheye_pair(w: usize, h: usize) -> StereoCalib {
    let lens = |f: f64, cx: f64, cy: f64, k: [f64; 4]| Camera { fx: f, fy: f * 1.004, cx, cy, k1: k[0], k2: k[1], k3: k[2], k4: k[3], fisheye: true };
    StereoCalib {
        left: lens(300.0, w as f64 / 2.0 + 3.0, h as f64 / 2.0 - 2.0, [-0.03, 0.02, -0.006, 0.001]),
        right: lens(302.0, w as f64 / 2.0 - 2.0, h as f64 / 2.0 + 3.0, [-0.025, 0.015, -0.004, 0.0005]),
        r: rot_exp(&[0.004, -0.008, 0.003]),
        t: [-0.098, 0.0008, 0.001],
        w,
        h,
    }
}

/// The k-th board pose of a fisheye session: the shared tilts and turns, a close board, moved over the picture (corners of the field included).
pub fn fisheye_left_pose(k: usize, spec: &BoardSpec) -> (M3, V3) {
    // the tilts the corner finder can still read at the edge of a wide picture (the steepest ones of the shared list are left out)
    let (r, t) = left_pose_at([0, 1, 2, 5, 6, 0, 1, 2, 5, 6, 0, 1, 2, 5][k % 14], spec, 0.5);
    let shifts = [(0.0, 0.0), (-0.3, -0.12), (0.3, -0.1), (-0.2, 0.1), (0.2, 0.08), (0.0, -0.2), (0.0, 0.2), (-0.27, 0.02), (0.27, 0.0), (-0.16, 0.0), (0.16, 0.06), (-0.3, -0.16), (0.3, 0.17), (0.06, -0.06)];
    let (dx, dy) = shifts[k % shifts.len()];
    (r, [t[0] + dx, t[1] + dy, t[2]])
}
