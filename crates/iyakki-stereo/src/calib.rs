//! Checkerboard calibration: find the inner corners of a printed board, solve each lens (Zhang's method, then Levenberg-Marquardt) and
//! the pair's rotation and shift. Pure maths over corner lists; no camera access.
use crate::linalg::*;
use crate::rectify::{Camera, StereoCalib};
use crate::frame::to_gray;
use crate::Image;

mod auto;
mod grid;
pub use grid::{find_board_auto, AutoError, BoardFound, PLAUSIBLE_LONG, PLAUSIBLE_SHORT};
use grid::assemble;
#[cfg(test)]
pub(crate) mod board_tests;
pub use auto::*;

/// A corner or any image point (x, y) in pixels.
pub type Pt = [f64; 2];

/// The printed board: `cols` x `rows` INNER corners (e.g. 9 x 6, a board of 10 x 7 squares) and the side of a square in metres.
/// The corner order is row by row (`cols` per row), from the corner next to a dark square at the top left; this needs `cols + rows` odd
/// so the board looks different turned by half a turn. A board with `cols + rows` even (for example 6 x 10 inner corners, 7 x 11
/// squares) looks the same after a half turn: [`find_corners_checked`] refuses it and says how to fix the board.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoardSpec {
    pub cols: usize,
    pub rows: usize,
    pub square_m: f64,
}

impl BoardSpec {
    /// True when the board looks the same after a half turn (`cols + rows` even), so the first corner cannot be told from the last.
    pub fn is_ambiguous(&self) -> bool {
        (self.cols + self.rows) % 2 == 0
    }
    /// The corners in board coordinates (metres, z = 0), in the order of [`find_corners`].
    pub fn object_points(&self) -> Vec<[f64; 2]> {
        let mut v = Vec::with_capacity(self.cols * self.rows);
        for j in 0..self.rows {
            for i in 0..self.cols {
                v.push([i as f64 * self.square_m, j as f64 * self.square_m]);
            }
        }
        v
    }
}

/// Why [`find_corners_checked`] gave no corners.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindError {
    /// The board is not fully seen (or not sharp enough, or not the size asked for).
    NotFound,
    /// The board looks the same turned by a half turn, so the corner order would be a guess (see [`BoardSpec::is_ambiguous`]).
    Ambiguous,
}

impl FindError {
    /// A sentence for the person.
    pub fn sentence(&self, spec: &BoardSpec) -> String {
        match self {
            FindError::NotFound => format!("the whole board ({} x {} inner corners) was not found: it must be fully seen, flat and sharp", spec.cols, spec.rows),
            FindError::Ambiguous => format!(
                "a board of {c} x {r} inner corners ({sc} x {sr} squares) looks the same turned by a half turn, so the two eyes could disagree on which corner is first. \
                 Fix: cover one row of squares with paper so the board is {sc} x {sr1} squares ({c} x {r1} inner corners), or one column so it is {sc1} x {sr} squares ({c1} x {r} inner corners). \
                 Then the number of inner corners across and down adds up to an odd number",
                c = spec.cols,
                r = spec.rows,
                sc = spec.cols + 1,
                sr = spec.rows + 1,
                r1 = spec.rows.saturating_sub(1),
                sr1 = spec.rows,
                c1 = spec.cols.saturating_sub(1),
                sc1 = spec.cols
            ),
        }
    }
}

/// Like [`find_corners`], but says why nothing was found: an ambiguous board is refused before any picture is looked at.
pub fn find_corners_checked(img: &Image, spec: &BoardSpec) -> Result<Vec<Pt>, FindError> {
    if spec.is_ambiguous() {
        return Err(FindError::Ambiguous);
    }
    find_corners(img, spec).ok_or(FindError::NotFound)
}

/// Finds the inner corners of the board in a picture: saddle points (smallest eigenvalue of the gradient tensor), refined to a fraction of
/// a pixel, kept when the ring around them alternates four times, then put on the board's grid. `None` when the whole board is not seen.
pub fn find_corners(img: &Image, spec: &BoardSpec) -> Option<Vec<Pt>> {
    if spec.is_ambiguous() {
        return None;
    }
    let n = spec.cols * spec.rows;
    let c = corner_candidates(img)?;
    if c.pts.len() < n || n < 4 {
        return None;
    }
    let grid = assemble(&c.pts, spec.cols, spec.rows)?;
    if !grid::cells_alternate(&c.blur, c.w, c.h, &grid) {
        return None;
    }
    let found = orient(&c.blur, c.w, c.h, grid, spec)?;
    c.unpad(found)
}

/// Saddle points of a picture that look like a board corner, in the padded picture's coordinates.
pub(crate) struct Candidates {
    pub pts: Vec<Pt>,
    pub blur: Vec<f32>,
    pub w: usize,
    pub h: usize,
    gw: f64,
    gh: f64,
}

impl Candidates {
    /// Back to the picture's own pixels; `None` when a corner landed outside the picture.
    pub(crate) fn unpad(&self, found: Vec<Pt>) -> Option<Vec<Pt>> {
        let moved: Vec<Pt> = found.iter().map(|p| [p[0] - PAD as f64, p[1] - PAD as f64]).collect();
        // a corner that landed outside the picture is not a corner that was seen
        moved.iter().all(|p| p[0] > -2.0 && p[1] > -2.0 && p[0] < self.gw + 2.0 && p[1] < self.gh + 2.0).then_some(moved)
    }
}

/// Pictures wider than this many pixels are looked at shrunk first (a corner of a big square is a blur of tens of pixels, and ragged
/// hand-drawn edges are then pixel noise), the corners are then placed again on the full picture.
const WORK_WIDTH: f64 = 720.0;

pub(crate) fn corner_candidates(img: &Image) -> Option<Candidates> {
    let g0 = to_gray(img);
    if g0.w < 24 || g0.h < 24 {
        return None;
    }
    let f = ((g0.w.max(g0.h) as f64 / WORK_WIDTH).round() as usize).max(1);
    if f == 1 {
        return candidates_one_scale(&g0);
    }
    let small = Image::gray_from_fn(g0.w / f, g0.h / f, |x, y| {
        let mut a = 0u32;
        for dy in 0..f {
            for dx in 0..f {
                a += g0.at(x * f + dx, y * f + dy) as u32;
            }
        }
        (a as f64 / (f * f) as f64).round() as u8
    });
    let c = candidates_one_scale(&small)?;
    let g = Image::gray_from_fn(g0.w + 2 * PAD, g0.h + 2 * PAD, |x, y| g0.at((x.max(PAD) - PAD).min(g0.w - 1), (y.max(PAD) - PAD).min(g0.h - 1)));
    let (w, h) = (g.w, g.h);
    let blur = blur5(&g);
    let (ix, iy) = gradients(&blur, w, h);
    // the corner of the shrunk picture on the full one, then refined there
    let to_full = |p: &Pt| -> Pt { [(p[0] - PAD as f64) * f as f64 + (f as f64 - 1.0) / 2.0 + PAD as f64, (p[1] - PAD as f64) * f as f64 + (f as f64 - 1.0) / 2.0 + PAD as f64] };
    let pts: Vec<Pt> = c.pts.iter().filter_map(|p| refine(&ix, &iy, w, h, to_full(p)).or(Some(to_full(p)))).collect();
    Some(Candidates { pts, blur, w, h, gw: g0.w as f64, gh: g0.h as f64 })
}

fn candidates_one_scale(g0: &Image) -> Option<Candidates> {
    // the edge pixels repeated outward: a corner near the border of a wide-angle picture still has its whole window
    let g = Image::gray_from_fn(g0.w + 2 * PAD, g0.h + 2 * PAD, |x, y| g0.at((x.max(PAD) - PAD).min(g0.w - 1), (y.max(PAD) - PAD).min(g0.h - 1)));
    let (w, h) = (g.w, g.h);
    let blur = blur5(&g);
    let (ix, iy) = gradients(&blur, w, h);
    // smallest eigenvalue of the tensor summed over 5 x 5
    let sum5 = |f: &dyn Fn(usize) -> f32| -> Vec<f32> {
        let src: Vec<f32> = (0..w * h).map(f).collect();
        let mut hs = vec![0.0f32; w * h];
        for y in 0..h {
            for x in 2..w - 2 {
                let i = y * w + x;
                hs[i] = src[i - 2] + src[i - 1] + src[i] + src[i + 1] + src[i + 2];
            }
        }
        let mut out = vec![0.0f32; w * h];
        for y in 2..h - 2 {
            for x in 0..w {
                let i = y * w + x;
                out[i] = hs[i - 2 * w] + hs[i - w] + hs[i] + hs[i + w] + hs[i + 2 * w];
            }
        }
        out
    };
    let sxx = sum5(&|i| ix[i] * ix[i]);
    let sxy = sum5(&|i| ix[i] * iy[i]);
    let syy = sum5(&|i| iy[i] * iy[i]);
    let mut resp = vec![0.0f32; w * h];
    let mut top = 0.0f32;
    for i in 0..w * h {
        let (a, b, c) = (sxx[i], sxy[i], syy[i]);
        let r = (a + c) / 2.0 - (((a - c) / 2.0).powi(2) + b * b).sqrt();
        resp[i] = r;
        top = top.max(r);
    }
    if top <= 0.0 {
        return None;
    }
    // local maxima of the response, strongest first
    let mut cand: Vec<(f32, usize, usize)> = Vec::new();
    for y in 6..h - 6 {
        for x in 6..w - 6 {
            let r = resp[y * w + x];
            if r < 0.05 * top {
                continue;
            }
            let mut best = true;
            'win: for dy in -3i32..=3 {
                for dx in -3i32..=3 {
                    let q = resp[(y as i32 + dy) as usize * w + (x as i32 + dx) as usize];
                    if q > r || (q == r && (dy, dx) < (0, 0)) {
                        best = false;
                        break 'win;
                    }
                }
            }
            if best {
                cand.push((r, x, y));
            }
        }
    }
    cand.sort_by(|a, b| b.0.total_cmp(&a.0));
    cand.truncate(800);
    let mut pts: Vec<Pt> = Vec::new();
    for &(_, x, y) in &cand {
        let Some(q) = refine(&ix, &iy, w, h, [x as f64, y as f64]) else { continue };
        if !alternates_four_times(&blur, w, h, q) {
            continue;
        }
        if pts.iter().any(|p| (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) < 16.0) {
            continue;
        }
        pts.push(q);
    }
    Some(Candidates { pts, blur, w, h, gw: g0.w as f64, gh: g0.h as f64 })
}

/// Border added round a picture for the corner finder, in pixels.
pub(crate) const PAD: usize = 12;

fn blur5(g: &Image) -> Vec<f32> {
    let (w, h) = (g.w, g.h);
    let k = [1.0f32, 4.0, 6.0, 4.0, 1.0];
    let mut tmp = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut a = 0.0;
            for (j, kv) in k.iter().enumerate() {
                let xx = (x + j).saturating_sub(2).min(w - 1);
                a += kv * g.data[y * w + xx] as f32;
            }
            tmp[y * w + x] = a / 16.0;
        }
    }
    let mut out = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut a = 0.0;
            for (j, kv) in k.iter().enumerate() {
                let yy = (y + j).saturating_sub(2).min(h - 1);
                a += kv * tmp[yy * w + x];
            }
            out[y * w + x] = a / 16.0;
        }
    }
    out
}

fn gradients(b: &[f32], w: usize, h: usize) -> (Vec<f32>, Vec<f32>) {
    let mut ix = vec![0.0f32; w * h];
    let mut iy = vec![0.0f32; w * h];
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let i = y * w + x;
            ix[i] = (b[i + 1] - b[i - 1]) / 2.0;
            iy[i] = (b[i + w] - b[i - w]) / 2.0;
        }
    }
    (ix, iy)
}

fn bilinear(b: &[f32], w: usize, h: usize, x: f64, y: f64) -> f32 {
    let x = x.clamp(0.0, (w - 1) as f64);
    let y = y.clamp(0.0, (h - 1) as f64);
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
    let top = b[y0 * w + x0] * (1.0 - fx) + b[y0 * w + x1] * fx;
    let bot = b[y1 * w + x0] * (1.0 - fx) + b[y1 * w + x1] * fx;
    top * (1.0 - fy) + bot * fy
}

/// The corner as the point nearest to every edge line through the window: q = (sum g g^T)^-1 (sum g g^T p), repeated.
fn refine(ix: &[f32], iy: &[f32], w: usize, h: usize, start: Pt) -> Option<Pt> {
    let mut q = start;
    for _ in 0..15 {
        if q[0] < 9.0 || q[1] < 9.0 || q[0] > (w - 10) as f64 || q[1] > (h - 10) as f64 {
            return None;
        }
        let (mut a, mut b, mut c, mut e, mut f) = (0.0, 0.0, 0.0, 0.0, 0.0);
        // whole pixels round the guess, weighted by their distance from the guess itself: no interpolation of the gradients,
        // which would pull the answer to whole and half pixels
        let (bx, by) = (q[0].round() as i32, q[1].round() as i32);
        for yy in by - 7..=by + 7 {
            for xx in bx - 7..=bx + 7 {
                let (px, py) = (xx as f64, yy as f64);
                let wgt = (-((px - q[0]).powi(2) + (py - q[1]).powi(2)) / 6.0).exp();
                let i = yy as usize * w + xx as usize;
                let (gx, gy) = (ix[i] as f64, iy[i] as f64);
                let (gxx, gxy, gyy) = (wgt * gx * gx, wgt * gx * gy, wgt * gy * gy);
                a += gxx;
                b += gxy;
                c += gyy;
                e += gxx * px + gxy * py;
                f += gxy * px + gyy * py;
            }
        }
        let det = a * c - b * b;
        if det.abs() < 1e-9 * (a + c).powi(2).max(1e-12) {
            return None;
        }
        let nq = [(c * e - b * f) / det, (a * f - b * e) / det];
        let mv = ((nq[0] - q[0]).powi(2) + (nq[1] - q[1]).powi(2)).sqrt();
        // a ragged hand-drawn corner pulls the fit away from the saddle: keep the saddle itself then, the ring test still has to pass
        if ((nq[0] - start[0]).powi(2) + (nq[1] - start[1]).powi(2)).sqrt() > 4.0 {
            return Some(start);
        }
        q = nq;
        if mv < 0.002 {
            return Some(q);
        }
    }
    Some(q)
}

/// A real board corner has two light and two dark quarters round it: a ring of samples crosses its mean exactly four times.
fn alternates_four_times(b: &[f32], w: usize, h: usize, q: Pt) -> bool {
    // the usual ring, and a smaller one for squares that a wide-angle lens or a steep tilt squeezes to a few pixels
    ring_alternates(b, w, h, q, 4.5) || ring_alternates(b, w, h, q, 3.0)
}

fn ring_alternates(b: &[f32], w: usize, h: usize, q: Pt, rad: f64) -> bool {
    const N: usize = 32;
    let v: Vec<f32> = (0..N)
        .map(|k| {
            let a = k as f64 * std::f64::consts::TAU / N as f64;
            bilinear(b, w, h, q[0] + rad * a.cos(), q[1] + rad * a.sin())
        })
        .collect();
    let (lo, hi) = v.iter().fold((f32::MAX, f32::MIN), |(l, h), &x| (l.min(x), h.max(x)));
    if hi - lo < 40.0 {
        return false;
    }
    // Count the prominent extremes round the ring, not the crossings of one grey level: a board whose light squares are not all equally
    // light (paper missing at one edge, so a square shows the grey wood; one eye washed out) has more than two levels round a corner and
    // a middle one sits on any threshold. A corner has two light and two dark quarters: four extremes, three reversals going once round
    // from the highest sample, and both light ones are lighter than both dark ones.
    let t = (0.08 * (hi - lo)).max(8.0);
    let start = v.iter().position(|&x| x == hi).unwrap_or(0);
    let (mut up, mut ext) = (false, v[start]);
    let mut exts = vec![v[start]];
    for k in 1..=N {
        let x = v[(start + k) % N];
        if up {
            if x > ext {
                ext = x;
            } else if ext - x > t {
                exts.push(ext);
                up = false;
                ext = x;
            }
        } else if x < ext {
            ext = x;
        } else if x - ext > t {
            exts.push(ext);
            up = true;
            ext = x;
        }
    }
    // exts: highest, lowest, high, low (the last reversal is the return to the highest, which is the first entry again)
    if exts.len() != 4 {
        return false;
    }
    let (light_min, dark_max) = (exts[0].min(exts[2]), exts[1].max(exts[3]));
    light_min - dark_max >= (0.1 * (hi - lo)).max(10.0)
}

/// Fixes the direction of both axes: the long side first, handedness kept, and the dark square outside the first corner.
fn orient(blur: &[f32], w: usize, h: usize, mut grid: Vec<Vec<Pt>>, spec: &BoardSpec) -> Option<Vec<Pt>> {
    let (cols, rows) = (spec.cols, spec.rows);
    let cross = |a: Pt, b: Pt| a[0] * b[1] - a[1] * b[0];
    let ua = [grid[cols - 1][0][0] - grid[0][0][0], grid[cols - 1][0][1] - grid[0][0][1]];
    let vb = [grid[0][rows - 1][0] - grid[0][0][0], grid[0][rows - 1][1] - grid[0][0][1]];
    if cross(ua, vb) < 0.0 {
        for col in grid.iter_mut() {
            col.reverse();
        }
    }
    let p0 = grid[0][0];
    let (pa, pb) = (grid[1][0], grid[0][1]);
    let (a, b) = ([pa[0] - p0[0], pa[1] - p0[1]], [pb[0] - p0[0], pb[1] - p0[1]]);
    let outer = bilinear(blur, w, h, p0[0] - 0.5 * a[0] - 0.5 * b[0], p0[1] - 0.5 * a[1] - 0.5 * b[1]);
    let neighbour = bilinear(blur, w, h, p0[0] + 0.5 * a[0] - 0.5 * b[0], p0[1] + 0.5 * a[1] - 0.5 * b[1]);
    if outer > neighbour {
        grid.reverse();
        for col in grid.iter_mut() {
            col.reverse();
        }
    }
    let mut out = Vec::with_capacity(cols * rows);
    for b in 0..rows {
        for col in grid.iter().take(cols) {
            out.push(col[b]);
        }
    }
    Some(out)
}

/// The position of a board in camera coordinates: X_camera = r X_board + t.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub r: M3,
    pub t: V3,
}

#[derive(Clone, Debug)]
pub struct MonoResult {
    pub camera: Camera,
    /// Root mean square distance in pixels between the seen corners and the corners the result predicts.
    pub rms: f64,
    pub poses: Vec<Pose>,
}

#[derive(Clone, Debug)]
pub struct StereoResult {
    pub calib: StereoCalib,
    pub rms_left: f64,
    pub rms_right: f64,
    /// Both eyes together, with the shared pose per view.
    pub rms_stereo: f64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum CalibError {
    /// Fewer than three views (the number given).
    TooFewViews(usize),
    /// A view with the wrong number of corners (its index).
    BadView(usize),
    /// The views do not fix the lens: all alike, or a flat board turned never.
    Degenerate,
}

fn project_with(cam: &Camera, pose: &Pose, obj: &[[f64; 2]]) -> Vec<Option<Pt>> {
    obj.iter()
        .map(|o| {
            let x = mulv3(&pose.r, &[o[0], o[1], 0.0]);
            cam.project(&[x[0] + pose.t[0], x[1] + pose.t[1], x[2] + pose.t[2]])
        })
        .collect()
}

/// Sum of squared pixel distances over one view (a point behind the camera counts as a big miss).
fn view_residuals(cam: &Camera, pose: &Pose, obj: &[[f64; 2]], seen: &[Pt], out: &mut Vec<f64>) {
    for (p, s) in project_with(cam, pose, obj).iter().zip(seen) {
        match p {
            Some(p) => {
                out.push(p[0] - s[0]);
                out.push(p[1] - s[1]);
            }
            None => {
                out.push(1e3);
                out.push(1e3);
            }
        }
    }
}

/// Mean error in pixels of `poses` and `cam` against `views`.
pub fn reprojection_rms(cam: &Camera, poses: &[Pose], views: &[Vec<Pt>], spec: &BoardSpec) -> f64 {
    let obj = spec.object_points();
    let mut r = Vec::new();
    for (pose, v) in poses.iter().zip(views) {
        view_residuals(cam, pose, &obj, v, &mut r);
    }
    (r.iter().map(|x| x * x).sum::<f64>() / (r.len() / 2).max(1) as f64).sqrt()
}

/// Homography taking board points to image points (direct linear transform on Hartley-normalised points).
fn homography(obj: &[[f64; 2]], img: &[Pt]) -> Option<M3> {
    fn norm_t(p: &[[f64; 2]]) -> (M3, Vec<[f64; 2]>) {
        let n = p.len() as f64;
        let (cx, cy) = (p.iter().map(|q| q[0]).sum::<f64>() / n, p.iter().map(|q| q[1]).sum::<f64>() / n);
        let d = p.iter().map(|q| ((q[0] - cx).powi(2) + (q[1] - cy).powi(2)).sqrt()).sum::<f64>() / n;
        let s = if d > 1e-12 { std::f64::consts::SQRT_2 / d } else { 1.0 };
        ([[s, 0.0, -s * cx], [0.0, s, -s * cy], [0.0, 0.0, 1.0]], p.iter().map(|q| [(q[0] - cx) * s, (q[1] - cy) * s]).collect())
    }
    let (to, o) = norm_t(obj);
    let (ti, im) = norm_t(img);
    let mut ata = vec![0.0; 81];
    for (p, q) in o.iter().zip(&im) {
        let rows = [[-p[0], -p[1], -1.0, 0.0, 0.0, 0.0, q[0] * p[0], q[0] * p[1], q[0]], [0.0, 0.0, 0.0, -p[0], -p[1], -1.0, q[1] * p[0], q[1] * p[1], q[1]]];
        for r in rows {
            for a in 0..9 {
                for b in 0..9 {
                    ata[a * 9 + b] += r[a] * r[b];
                }
            }
        }
    }
    let (_, vecs) = sym_eigen(&mut ata, 9);
    let hv = &vecs[0];
    let hn = [[hv[0], hv[1], hv[2]], [hv[3], hv[4], hv[5]], [hv[6], hv[7], hv[8]]];
    // image = ti^-1 * hn * to
    let (s, cx, cy) = (ti[0][0], -ti[0][2] / ti[0][0], -ti[1][2] / ti[1][1]);
    let ti_inv = [[1.0 / s, 0.0, cx], [0.0, 1.0 / s, cy], [0.0, 0.0, 1.0]];
    let h = mul3(&mul3(&ti_inv, &hn), &to);
    h.iter().flatten().all(|v| v.is_finite()).then_some(h)
}

/// Zhang's closed form with no skew: the camera matrix from the homographies of at least three views (coordinates already centred and scaled).
fn intrinsics_from_homographies(hs: &[M3]) -> Option<(f64, f64, f64, f64)> {
    let v = |h: &M3, i: usize, j: usize| -> [f64; 6] {
        let (hi, hj) = ([h[0][i], h[1][i], h[2][i]], [h[0][j], h[1][j], h[2][j]]);
        [hi[0] * hj[0], hi[0] * hj[1] + hi[1] * hj[0], hi[1] * hj[1], hi[2] * hj[0] + hi[0] * hj[2], hi[2] * hj[1] + hi[1] * hj[2], hi[2] * hj[2]]
    };
    let pick = |r: [f64; 6]| [r[0], r[2], r[3], r[4], r[5]];
    let mut rows: Vec<[f64; 5]> = Vec::new();
    for h in hs {
        // scale each homography so its first column has length 1: equal weight for every view
        let sc = (h[0][0].powi(2) + h[1][0].powi(2) + h[2][0].powi(2)).sqrt().max(1e-12);
        let hn = [[h[0][0] / sc, h[0][1] / sc, h[0][2] / sc], [h[1][0] / sc, h[1][1] / sc, h[1][2] / sc], [h[2][0] / sc, h[2][1] / sc, h[2][2] / sc]];
        let (a, b, c) = (v(&hn, 0, 1), v(&hn, 0, 0), v(&hn, 1, 1));
        rows.push(pick(a));
        rows.push(pick([b[0] - c[0], b[1] - c[1], b[2] - c[2], b[3] - c[3], b[4] - c[4], b[5] - c[5]]));
    }
    let mut vtv = vec![0.0; 25];
    for r in &rows {
        for a in 0..5 {
            for b in 0..5 {
                vtv[a * 5 + b] += r[a] * r[b];
            }
        }
    }
    let (vals, vecs) = sym_eigen(&mut vtv, 5);
    // five unknowns need five independent equations: a second small eigenvalue means the views are too alike
    if vals[1] < 1e-9 * vals[4].max(1e-300) {
        return None;
    }
    let mut b = vecs[0].clone();
    if b[0] < 0.0 {
        b.iter_mut().for_each(|x| *x = -*x);
    }
    let (b11, b22, b13, b23, b33) = (b[0], b[1], b[2], b[3], b[4]);
    if b11 <= 0.0 || b22 <= 0.0 {
        return None;
    }
    let (cx, cy) = (-b13 / b11, -b23 / b22);
    let lam = b33 - b13 * b13 / b11 - b23 * b23 / b22;
    if lam <= 0.0 {
        return None;
    }
    Some(((lam / b11).sqrt(), (lam / b22).sqrt(), cx, cy))
}

/// The board's pose from its homography and the camera matrix.
fn pose_from_homography(h: &M3, fx: f64, fy: f64, cx: f64, cy: f64) -> Pose {
    let kinv = |c: usize| [(h[0][c] - cx * h[2][c]) / fx, (h[1][c] - cy * h[2][c]) / fy, h[2][c]];
    let (c1, c2, c3) = (kinv(0), kinv(1), kinv(2));
    let lam = 1.0 / norm(&c1);
    let mut r1 = [c1[0] * lam, c1[1] * lam, c1[2] * lam];
    let mut r2 = [c2[0] * lam, c2[1] * lam, c2[2] * lam];
    let mut t = [c3[0] * lam, c3[1] * lam, c3[2] * lam];
    if t[2] < 0.0 {
        for v in [&mut r1, &mut r2, &mut t] {
            v.iter_mut().for_each(|x| *x = -*x);
        }
    }
    let n1 = norm(&r1);
    r1 = [r1[0] / n1, r1[1] / n1, r1[2] / n1];
    let d = dot(&r1, &r2);
    r2 = [r2[0] - d * r1[0], r2[1] - d * r1[1], r2[2] - d * r1[2]];
    let n2 = norm(&r2);
    r2 = [r2[0] / n2, r2[1] / n2, r2[2] / n2];
    let r3 = cross(&r1, &r2);
    Pose { r: [[r1[0], r2[0], r3[0]], [r1[1], r2[1], r3[1]], [r1[2], r2[2], r3[2]]], t }
}

fn pose_list(p: &[f64]) -> Vec<Pose> {
    p.chunks(6).map(|c| Pose { r: rot_exp(&[c[0], c[1], c[2]]), t: [c[3], c[4], c[5]] }).collect()
}

fn check_views(views: &[Vec<Pt>], spec: &BoardSpec) -> Result<(), CalibError> {
    if views.len() < 3 {
        return Err(CalibError::TooFewViews(views.len()));
    }
    if let Some(k) = views.iter().position(|v| v.len() != spec.cols * spec.rows || v.iter().any(|p| !p[0].is_finite() || !p[1].is_finite())) {
        return Err(CalibError::BadView(k));
    }
    Ok(())
}

/// One lens from several views of the board (3 or more; 12 to 25 with varied tilt are good).
pub fn calibrate_mono(views: &[Vec<Pt>], spec: &BoardSpec, w: usize, h: usize) -> Result<MonoResult, CalibError> {
    check_views(views, spec)?;
    let obj = spec.object_points();
    let s = w.max(h) as f64;
    let (ox, oy) = (w as f64 / 2.0, h as f64 / 2.0);
    let mut hs = Vec::new();
    for v in views {
        let norm_pts: Vec<Pt> = v.iter().map(|p| [(p[0] - ox) / s, (p[1] - oy) / s]).collect();
        hs.push(homography(&obj, &norm_pts).ok_or(CalibError::Degenerate)?);
    }
    let (fx, fy, cx, cy) = intrinsics_from_homographies(&hs).ok_or(CalibError::Degenerate)?;
    let poses0: Vec<Pose> = hs.iter().map(|h| pose_from_homography(h, fx, fy, cx, cy)).collect();
    // refine everything together: lens (focal lengths, centre, two radial terms) and one pose per view
    let mut params = vec![fx * s, fy * s, cx * s + ox, cy * s + oy, 0.0, 0.0];
    for p in &poses0 {
        params.extend_from_slice(&rot_log(&p.r));
        params.extend_from_slice(&p.t);
    }
    let unpack = |p: &[f64]| -> (Camera, Vec<Pose>) {
        let cam = Camera { fx: p[0], fy: p[1], cx: p[2], cy: p[3], k1: p[4], k2: p[5], ..Camera::pinhole(0.0, 0.0, 0.0, 0.0) };
        let poses = pose_list(&p[6..]);
        (cam, poses)
    };
    let f = |p: &[f64]| -> Vec<f64> {
        let (cam, poses) = unpack(p);
        let mut r = Vec::with_capacity(views.len() * obj.len() * 2);
        for (pose, v) in poses.iter().zip(views) {
            view_residuals(&cam, pose, &obj, v, &mut r);
        }
        r
    };
    let cost = levenberg_marquardt(&mut params, &f, 60);
    let (camera, poses) = unpack(&params);
    let rms = (cost / (views.len() * obj.len()) as f64).sqrt();
    if !rms.is_finite() || !camera.fx.is_finite() || camera.fx <= 0.0 || camera.fy <= 0.0 {
        return Err(CalibError::Degenerate);
    }
    Ok(MonoResult { camera, rms, poses })
}

/// Both lenses and the pair from corner lists seen at the same moment (left, right).
pub fn calibrate_stereo(pairs: &[(Vec<Pt>, Vec<Pt>)], spec: &BoardSpec, w: usize, h: usize) -> Result<StereoResult, CalibError> {
    let lefts: Vec<Vec<Pt>> = pairs.iter().map(|p| p.0.clone()).collect();
    let rights: Vec<Vec<Pt>> = pairs.iter().map(|p| p.1.clone()).collect();
    check_views(&lefts, spec)?;
    check_views(&rights, spec)?;
    let (ml, mr) = (calibrate_mono(&lefts, spec, w, h)?, calibrate_mono(&rights, spec, w, h)?);
    let obj = spec.object_points();
    // first guess of the pair from each view, combined by the median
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
    let mut params = vec![med(&ws, 0), med(&ws, 1), med(&ws, 2), med(&ts, 0), med(&ts, 1), med(&ts, 2)];
    for p in &ml.poses {
        params.extend_from_slice(&rot_log(&p.r));
        params.extend_from_slice(&p.t);
    }
    let (cl, cr) = (ml.camera, mr.camera);
    let split = |p: &[f64]| -> (M3, V3, Vec<Pose>) {
        let r = rot_exp(&[p[0], p[1], p[2]]);
        let poses = pose_list(&p[6..]);
        (r, [p[3], p[4], p[5]], poses)
    };
    let right_pose = |r: &M3, t: &V3, p: &Pose| -> Pose {
        let rr = mul3(r, &p.r);
        let tt = mulv3(r, &p.t);
        Pose { r: rr, t: [tt[0] + t[0], tt[1] + t[1], tt[2] + t[2]] }
    };
    let f = |p: &[f64]| -> Vec<f64> {
        let (r, t, poses) = split(p);
        let mut out = Vec::with_capacity(pairs.len() * obj.len() * 4);
        for (pose, (l, rt)) in poses.iter().zip(pairs) {
            view_residuals(&cl, pose, &obj, l, &mut out);
            view_residuals(&cr, &right_pose(&r, &t, pose), &obj, rt, &mut out);
        }
        out
    };
    let cost = levenberg_marquardt(&mut params, &f, 60);
    let (r, t, poses) = split(&params);
    let rights_poses: Vec<Pose> = poses.iter().map(|p| right_pose(&r, &t, p)).collect();
    let rms_stereo = (cost / (2 * pairs.len() * obj.len()) as f64).sqrt();
    if !rms_stereo.is_finite() {
        return Err(CalibError::Degenerate);
    }
    Ok(StereoResult {
        calib: StereoCalib { left: cl, right: cr, r, t, w, h },
        rms_left: reprojection_rms(&cl, &poses, &lefts, spec),
        rms_right: reprojection_rms(&cr, &rights_poses, &rights, spec),
        rms_stereo,
    })
}

/// A sentence for the person about a reprojection error.
pub fn describe_quality(rms: f64) -> &'static str {
    if rms < 0.35 {
        "The calibration is good: the corners are placed to a third of a pixel."
    } else if rms < 0.7 {
        "The calibration is fair: it will work, a few more views at other angles would make it better."
    } else if rms < 1.5 {
        "The calibration is weak: take more views, closer to the corners of the picture and tilted."
    } else {
        "The calibration is poor: hold the board flat and sharp and capture the views again."
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::depth::{depth_at, Rig};
    use crate::matching::{block_match, BmParams};
    use crate::rectify::Rectifier;
    use crate::synth::*;

    const W: usize = 480;
    const H: usize = 360;

    fn project_all(cam: &Camera, r: &M3, t: &V3, s: &BoardSpec) -> Vec<Pt> {
        s.object_points()
            .iter()
            .map(|p| {
                let x = mulv3(r, &[p[0], p[1], 0.0]);
                cam.project(&[x[0] + t[0], x[1] + t[1], x[2] + t[2]]).unwrap()
            })
            .collect()
    }

    fn worst_and_mean(a: &[Pt], b: &[Pt]) -> (f64, f64) {
        let e: Vec<f64> = a.iter().zip(b).map(|(p, q)| ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt()).collect();
        (e.iter().cloned().fold(0.0, f64::max), e.iter().sum::<f64>() / e.len() as f64)
    }

    fn left_view(k: usize) -> (Image, Vec<Pt>) {
        let pair = true_pair(W, H);
        let s = spec();
        let (r, t) = left_pose(k, &s);
        (render_board(&pair.left, &r, &t, &s, W, H), project_all(&pair.left, &r, &t, &s))
    }

    #[test]
    fn the_object_points_run_along_the_long_side_first() {
        let o = spec().object_points();
        assert_eq!(o.len(), 54);
        assert_eq!(o[1], [0.03, 0.0]);
        assert_eq!(o[9], [0.0, 0.03]);
        assert_eq!(o[53], [8.0 * 0.03, 5.0 * 0.03]);
    }

    #[test]
    fn the_corners_of_a_straight_board_are_found_in_board_order_within_a_fifth_of_a_pixel() {
        let (img, truth) = left_view(0);
        let found = find_corners(&img, &spec()).expect("no board found");
        let (worst, mean) = worst_and_mean(&found, &truth);
        assert!(worst < 0.4 && mean < 0.2, "worst {worst} mean {mean}");
    }

    #[test]
    fn tilted_and_turned_boards_are_found_in_the_same_order() {
        for k in 1..board_poses().len() {
            let (img, truth) = left_view(k);
            let found = find_corners(&img, &spec()).unwrap_or_else(|| panic!("view {k}: no board found"));
            let (worst, mean) = worst_and_mean(&found, &truth);
            assert!(worst < 0.6 && mean < 0.25, "view {k}: worst {worst} mean {mean}");
        }
    }

    #[test]
    fn a_board_turned_in_its_plane_keeps_its_own_corner_order() {
        let pair = true_pair(W, H);
        let s = spec();
        let (r0, t0) = left_pose(0, &s);
        let mid = [4.0 * 0.03, 2.5 * 0.03, 0.0];
        let centre = {
            let m = mulv3(&r0, &mid);
            [m[0] + t0[0], m[1] + t0[1], m[2] + t0[2]]
        };
        for deg in [20.0f64, 90.0, 180.0, -90.0, 200.0] {
            let rz = rot_exp(&[0.0, 0.0, deg.to_radians()]);
            let r = mul3(&r0, &rz);
            let m = mulv3(&r, &mid);
            let t = [centre[0] - m[0], centre[1] - m[1], centre[2] - m[2]];
            let img = render_board(&pair.left, &r, &t, &s, W, H);
            let found = find_corners(&img, &s).unwrap_or_else(|| panic!("{deg} degrees: no board found"));
            let (worst, _) = worst_and_mean(&found, &project_all(&pair.left, &r, &t, &s));
            assert!(worst < 0.6, "{deg} degrees: worst {worst}");
        }
    }

    #[test]
    fn grey_noise_of_three_levels_does_not_lose_the_board() {
        let (img, truth) = left_view(3);
        let found = find_corners(&add_noise(&img, 3, 5), &spec()).expect("no board found in noise");
        let (worst, mean) = worst_and_mean(&found, &truth);
        assert!(worst < 0.8 && mean < 0.3, "worst {worst} mean {mean}");
    }

    #[test]
    fn no_board_is_reported_for_a_blank_picture_noise_or_half_a_board() {
        let s = spec();
        assert!(find_corners(&Image::new(W, H, 1), &s).is_none());
        assert!(find_corners(&add_noise(&Image::gray_from_fn(W, H, |_, _| 128), 40, 9), &s).is_none());
        let (img, _) = left_view(0);
        let half = Image::gray_from_fn(W, H, |x, y| if x < 250 { img.at(x, y) } else { 128 });
        assert!(find_corners(&half, &s).is_none());
        // a smaller board than asked for
        let small = BoardSpec { cols: 7, rows: 4, square_m: 0.03 };
        let pair = true_pair(W, H);
        let (r, t) = left_pose(0, &small);
        assert!(find_corners(&render_board(&pair.left, &r, &t, &small, W, H), &s).is_none());
    }

    #[test]
    fn a_board_that_looks_the_same_after_a_half_turn_is_refused_with_the_fix() {
        // the owner's hand-drawn board: 7 x 11 squares = 6 x 10 inner corners
        let hand = BoardSpec { cols: 10, rows: 6, square_m: 0.025 };
        assert!(hand.is_ambiguous());
        assert!(!spec().is_ambiguous());
        let blank = Image::new(W, H, 1);
        let e = find_corners_checked(&blank, &hand).unwrap_err();
        assert_eq!(e, FindError::Ambiguous);
        let sentence = e.sentence(&hand);
        assert!(sentence.contains("cover one row"), "{sentence}");
        assert!(sentence.contains("7 x 10 squares") || sentence.contains("11 x 6 squares"), "{sentence}");
        // even a clean picture of that board gives no corners, never a guessed order
        let pair = true_pair(W, H);
        let (r, t) = left_pose(0, &hand);
        let img = render_board(&pair.left, &r, &t, &hand, W, H);
        assert_eq!(find_corners_checked(&img, &hand), Err(FindError::Ambiguous));
        assert!(find_corners(&img, &hand).is_none());
        // a blank picture of a fine board is "not found", a different answer
        assert_eq!(find_corners_checked(&blank, &spec()), Err(FindError::NotFound));
    }

    #[test]
    fn the_hand_drawn_board_with_one_row_covered_keeps_its_order_in_every_turn() {
        // 7 x 10 squares = 6 x 9 inner corners of 25 mm
        let s = BoardSpec { cols: 9, rows: 6, square_m: 0.025 };
        let pair = true_pair(W, H);
        let (r0, t0) = left_pose(0, &s);
        let mid = [4.0 * 0.025, 2.5 * 0.025, 0.0];
        let m0 = mulv3(&r0, &mid);
        let centre = [m0[0] + t0[0], m0[1] + t0[1], m0[2] + t0[2]];
        for deg in [0.0f64, 90.0, 180.0, 270.0, 35.0] {
            let r = mul3(&r0, &rot_exp(&[0.0, 0.0, deg.to_radians()]));
            let m = mulv3(&r, &mid);
            let t = [centre[0] - m[0], centre[1] - m[1], centre[2] - m[2]];
            let img = render_board(&pair.left, &r, &t, &s, W, H);
            let found = find_corners_checked(&img, &s).unwrap_or_else(|e| panic!("{deg} degrees: {e:?}"));
            let (worst, _) = worst_and_mean(&found, &project_all(&pair.left, &r, &t, &s));
            assert!(worst < 0.6, "{deg} degrees: worst {worst}");
        }
    }

    #[allow(clippy::type_complexity)]
    fn all_views() -> (Vec<(Vec<Pt>, Vec<Pt>)>, Vec<Vec<Pt>>) {
        let pair = true_pair(W, H);
        let s = spec();
        let (mut pairs, mut lefts) = (Vec::new(), Vec::new());
        for k in 0..board_poses().len() {
            let (r, t) = left_pose(k, &s);
            let (rr, tr) = right_pose(&pair, &r, &t);
            let l = find_corners(&render_board(&pair.left, &r, &t, &s, W, H), &s);
            let rt = find_corners(&render_board(&pair.right, &rr, &tr, &s, W, H), &s);
            if let (Some(l), Some(rt)) = (l, rt) {
                lefts.push(l.clone());
                pairs.push((l, rt));
            }
        }
        (pairs, lefts)
    }

    #[test]
    fn one_lens_is_recovered_from_fourteen_views_within_two_percent() {
        let (pairs, lefts) = all_views();
        assert!(pairs.len() >= 12, "only {} of 14 views found a board in both eyes", pairs.len());
        let m = calibrate_mono(&lefts, &spec(), W, H).unwrap();
        let t = true_pair(W, H).left;
        eprintln!("mono: fx {:.2} (true {}) fy {:.2} cx {:.2} cy {:.2} k1 {:.4} k2 {:.4} rms {:.3}", m.camera.fx, t.fx, m.camera.fy, m.camera.cx, m.camera.cy, m.camera.k1, m.camera.k2, m.rms);
        assert!((m.camera.fx - t.fx).abs() / t.fx < 0.02);
        assert!((m.camera.fy - t.fy).abs() / t.fy < 0.02);
        assert!((m.camera.cx - t.cx).abs() < 5.0 && (m.camera.cy - t.cy).abs() < 5.0);
        assert!((m.camera.k1 - t.k1).abs() < 0.08, "k1 {}", m.camera.k1);
        assert!(m.rms < 0.5, "rms {}", m.rms);
        assert_eq!(m.poses.len(), lefts.len());
    }

    #[test]
    fn the_pair_is_recovered_focal_length_within_two_and_baseline_within_three_percent() {
        let (pairs, _) = all_views();
        let res = calibrate_stereo(&pairs, &spec(), W, H).unwrap();
        let truth = true_pair(W, H);
        let base = norm(&res.calib.t);
        eprintln!(
            "stereo: fx {:.2}/{:.2} (true {}/{}), baseline {:.5} (true {:.5}), rms left {:.3} right {:.3} pair {:.3}, turn {:?}",
            res.calib.left.fx, res.calib.right.fx, truth.left.fx, truth.right.fx, base, norm(&truth.t), res.rms_left, res.rms_right, res.rms_stereo, rot_log(&res.calib.r)
        );
        assert!((res.calib.left.fx - truth.left.fx).abs() / truth.left.fx < 0.02);
        assert!((res.calib.right.fx - truth.right.fx).abs() / truth.right.fx < 0.02);
        assert!((base - norm(&truth.t)).abs() / norm(&truth.t) < 0.03, "baseline {base}");
        assert!(res.rms_stereo < 0.5 && res.rms_left < 0.5 && res.rms_right < 0.5);
        let w = rot_log(&res.calib.r);
        let tw = rot_log(&truth.r);
        for k in 0..3 {
            assert!((w[k] - tw[k]).abs() < 0.01, "turn {w:?} vs {tw:?}");
        }
    }

    #[test]
    fn too_few_or_broken_views_are_refused() {
        let (pairs, lefts) = all_views();
        assert_eq!(calibrate_mono(&lefts[..2], &spec(), W, H).err(), Some(CalibError::TooFewViews(2)));
        let mut bad = lefts[..4].to_vec();
        bad[2].pop();
        assert_eq!(calibrate_mono(&bad, &spec(), W, H).err(), Some(CalibError::BadView(2)));
        assert_eq!(calibrate_stereo(&pairs[..1], &spec(), W, H).err(), Some(CalibError::TooFewViews(1)));
        // the same view four times fixes nothing
        let same = vec![lefts[0].clone(); 4];
        assert_eq!(calibrate_mono(&same, &spec(), W, H).err(), Some(CalibError::Degenerate));
    }

    #[test]
    fn the_reprojection_error_is_in_pixels_and_has_a_sentence() {
        let (_, lefts) = all_views();
        let m = calibrate_mono(&lefts, &spec(), W, H).unwrap();
        let again = reprojection_rms(&m.camera, &m.poses, &lefts, &spec());
        assert!((again - m.rms).abs() < 1e-9);
        let off = Camera { fx: m.camera.fx * 1.05, ..m.camera };
        assert!(reprojection_rms(&off, &m.poses, &lefts, &spec()) > 5.0 * m.rms);
        assert!(describe_quality(0.2).contains("good") && describe_quality(3.0).contains("again"));
        assert_ne!(describe_quality(0.2), describe_quality(0.8));
    }

    /// The whole chain: calibrate from boards, then measure a textured plane 1.5 m away that was rendered by the TRUE cameras.
    #[test]
    fn a_plane_is_measured_within_three_percent_through_the_estimated_calibration() {
        let (pairs, _) = all_views();
        let est = calibrate_stereo(&pairs, &spec(), W, H).unwrap().calib;
        let truth = true_pair(W, H);
        let l = render_plane(&truth.left, &I3, [0.0; 3], 1.5, W, H, texture);
        let c = mulv3(&tr3(&truth.r), &truth.t);
        let r = render_plane(&truth.right, &truth.r, [-c[0], -c[1], -c[2]], 1.5, W, H, texture);
        let rect = Rectifier::new(&est).unwrap();
        let (l2, r2) = rect.rectify(&l, &r);
        let m = block_match(&l2, &r2, &BmParams { max_disp: 48, ..BmParams::default() });
        let rig = Rig { camera: rect.camera, baseline: rect.baseline };
        let mut errs = Vec::new();
        for &(x, y) in &[(200, 150), (240, 180), (300, 220), (150, 200)] {
            let z = depth_at(&m, &rig, x, y, 3).expect("no depth");
            errs.push((z - 1.5).abs() / 1.5);
        }
        eprintln!("plane at 1.5 m through the estimated calibration: relative errors {errs:?}");
        assert!(errs.iter().all(|e| *e < 0.03), "{errs:?}");
    }
}
