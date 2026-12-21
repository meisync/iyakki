//! Lane and track lines in the left picture: a paint cue (white, yellow, bright on dark), then a RANSAC fit of the road line model to the cue
//! pixels. Dashed lines are found because the fit runs over pixels, not over connected strokes.
//!
//! The model: for a flat road seen by a level camera, a line `X = x0 + x1 Z + k Z^2` on the ground is, in the picture, `u = p + q t + r / t`
//! with `t = v - horizon` (rows below the horizon). Three numbers, exact for straight and gently bending lines. A camera that looks up or down
//! moves the horizon: give its row in [`LineParams::horizon_row`]. A line that runs across the picture (a stop line) is not a function of the
//! row and is not found as a line here.

use crate::disparity::box_sum;
use crate::Rgb;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paint {
    White,
    Yellow,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Picture coordinates (column, row), from the farthest row of the line to the nearest.
    pub points: Vec<(f32, f32)>,
    /// 0.0 to 1.0: how many rows along its length have paint on the fitted curve, and how long the line is. A heuristic, not a probability.
    pub confidence: f32,
    pub dashed: bool,
    pub paint: Paint,
    /// Share of the rows between the line's ends that have paint on the curve.
    pub coverage: f32,
    pub inliers: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct LineParams {
    /// The row of the horizon; None: the middle of the picture (a level camera).
    pub horizon_row: Option<f32>,
    /// Rows within this many rows below the horizon are not searched (the far road is a few pixels wide and no longer a line).
    pub skip_rows: usize,
    pub tol_px: f32,
    pub min_inliers: usize,
    pub min_extent_rows: usize,
    pub max_lines: usize,
    pub iters: usize,
}

impl Default for LineParams {
    fn default() -> LineParams {
        LineParams { horizon_row: None, skip_rows: 15, tol_px: 3.0, min_inliers: 120, min_extent_rows: 40, max_lines: 6, iters: 500 }
    }
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// How far a cue pixel may be from the curve: paint is wider near the camera (in proportion to the rows below the horizon), so the band grows with them.
fn tol_at(p: &LineParams, t: f32) -> f32 {
    p.tol_px + 0.08 * t
}

fn solve3(mut a: [[f64; 4]; 3]) -> Option<[f64; 3]> {
    for c in 0..3 {
        let p = (c..3).max_by(|x, y| a[*x][c].abs().partial_cmp(&a[*y][c].abs()).unwrap())?;
        if a[p][c].abs() < 1e-12 {
            return None;
        }
        a.swap(c, p);
        for r in 0..3 {
            if r != c {
                let f = a[r][c] / a[c][c];
                for k in c..4 {
                    a[r][k] -= f * a[c][k];
                }
            }
        }
    }
    Some([a[0][3] / a[0][0], a[1][3] / a[1][1], a[2][3] / a[2][2]])
}

/// Least squares of `u = p + q t + r / t` over the points (column, t).
fn fit(pts: &[(f32, f32)]) -> Option<[f64; 3]> {
    let mut m = [[0f64; 4]; 3];
    for &(u, t) in pts {
        let (u, t) = (u as f64, t as f64);
        let b = [1.0, t / 100.0, 100.0 / t];
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += b[i] * b[j];
            }
            m[i][3] += b[i] * u;
        }
    }
    solve3(m)
}

fn eval(c: &[f64; 3], t: f32) -> f32 {
    let t = t as f64;
    (c[0] + c[1] * t / 100.0 + c[2] * 100.0 / t) as f32
}

/// The cue pixels as (column, row, paint).
fn cue(img: &Rgb, first_row: usize) -> Vec<(u16, u16, Paint)> {
    let g = img.gray();
    let wide: Vec<u32> = g.px.iter().map(|v| *v as u32).collect();
    let r = 25usize;
    let sums = box_sum(&wide, g.w, g.h, r);
    let mut out = Vec::new();
    for y in first_row..img.h {
        for x in 0..img.w {
            let [rr, gg, bb] = img.at(x, y);
            let (rr, gg, bb) = (rr as i32, gg as i32, bb as i32);
            let yellow = rr >= 150 && gg >= 120 && bb * 10 <= rr.min(gg) * 6 && rr - bb >= 60;
            if yellow {
                out.push((x as u16, y as u16, Paint::Yellow));
                continue;
            }
            let x0 = x.saturating_sub(r);
            let y0 = y.saturating_sub(r);
            let n = ((x + r).min(img.w - 1) - x0 + 1) * ((y + r).min(img.h - 1) - y0 + 1);
            let mean = sums[y * img.w + x] as usize / n.max(1);
            let v = g.px[y * g.w + x] as usize;
            if v >= 160 && v >= mean + 25 {
                out.push((x as u16, y as u16, Paint::White));
            }
        }
    }
    out
}

/// The lines in the picture, most confident first; empty when there are none (nothing is invented).
pub fn find_lines(img: &Rgb, p: &LineParams) -> Vec<Line> {
    let hz = p.horizon_row.unwrap_or(img.h as f32 / 2.0);
    let first = (hz.max(0.0) as usize + p.skip_rows).min(img.h.saturating_sub(1));
    let mut pts = cue(img, first);
    if pts.len() > 6000 {
        let stride = pts.len().div_ceil(6000);
        pts = pts.into_iter().enumerate().filter(|(i, _)| i % stride == 0).map(|(_, v)| v).collect();
    }
    let all = pts.clone();
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    let mut lines = Vec::new();
    for _ in 0..p.max_lines {
        if pts.len() < p.min_inliers {
            break;
        }
        let tp: Vec<(f32, f32)> = pts.iter().map(|q| (q.0 as f32, q.1 as f32 - hz)).collect();
        let mut best: (usize, [f64; 3]) = (0, [0.0; 3]);
        for _ in 0..p.iters {
            let i = [rng.next() as usize % tp.len(), rng.next() as usize % tp.len(), rng.next() as usize % tp.len()];
            let (t0, t1, t2) = (tp[i[0]].1, tp[i[1]].1, tp[i[2]].1);
            if (t0 - t1).abs() < 20.0 || (t0 - t2).abs() < 20.0 || (t1 - t2).abs() < 20.0 {
                continue;
            }
            let Some(c) = fit(&[tp[i[0]], tp[i[1]], tp[i[2]]]) else { continue };
            let n = tp.iter().filter(|q| (eval(&c, q.1) - q.0).abs() <= tol_at(p, q.1)).count();
            if n > best.0 {
                best = (n, c);
            }
        }
        if best.0 < p.min_inliers {
            break;
        }
        // refine on the inliers twice
        let mut c = best.1;
        for _ in 0..2 {
            let inl: Vec<(f32, f32)> = tp.iter().copied().filter(|q| (eval(&c, q.1) - q.0).abs() <= tol_at(p, q.1)).collect();
            if let Some(nc) = fit(&inl) {
                c = nc;
            }
        }
        let inside: Vec<usize> = (0..tp.len()).filter(|i| (eval(&c, tp[*i].1) - tp[*i].0).abs() <= tol_at(p, tp[*i].1)).collect();
        if inside.len() < p.min_inliers {
            break;
        }
        let (mut r0, mut r1) = (f32::MAX, f32::MIN);
        let mut rows = std::collections::BTreeSet::new();
        let (mut white, mut yellow) = (0usize, 0usize);
        for &i in &inside {
            r0 = r0.min(tp[i].1);
            r1 = r1.max(tp[i].1);
            rows.insert(pts[i].1);
            match pts[i].2 {
                Paint::White => white += 1,
                Paint::Yellow => yellow += 1,
            }
        }
        let extent = (r1 - r0) as usize + 1;
        let coverage = rows.len() as f32 / extent as f32;
        // remove the claimed pixels before the next line, whether or not this one is kept
        let mut keep = vec![true; pts.len()];
        for &i in &inside {
            keep[i] = false;
        }
        let mut k = keep.iter();
        pts.retain(|_| *k.next().unwrap());
        // paint stands out from its surroundings; bright texture (brick, gravel, leaves) is as dense beside the curve as on it
        let flank = all
            .iter()
            .filter(|q| {
                let t = q.1 as f32 - hz;
                let off = (eval(&c, t) - q.0 as f32).abs();
                let h = tol_at(p, t);
                t >= r0 && t <= r1 && off > h && off <= 3.0 * h
            })
            .count();
        if extent < p.min_extent_rows || coverage < 0.3 || (inside.len() as f32) < 3.0 * (flank as f32 / 2.0 + 1.0) {
            continue;
        }
        let mut points = Vec::new();
        let mut t = r0;
        while t < r1 {
            points.push((eval(&c, t), t + hz));
            t += 8.0;
        }
        points.push((eval(&c, r1), r1 + hz));
        let span = (img.h as f32 - first as f32).max(1.0);
        lines.push(Line {
            points,
            confidence: (coverage * 0.5 + (extent as f32 / (0.3 * span)).min(1.0) * 0.5).clamp(0.0, 1.0),
            dashed: coverage < 0.8,
            paint: if yellow > white { Paint::Yellow } else { Paint::White },
            coverage,
            inliers: inside.len(),
        });
    }
    lines.sort_by(|a, b| b.confidence.partial_cmp(&a.confidence).unwrap());
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::{Road, RoadLine};

    /// The picture column of a straight ground line at lateral `x0` on row `v` (320 x 240, f = 300, camera 1 m high).
    fn u_at(x0: f32, v: f32) -> f32 {
        160.0 + x0 * (v - 120.0) / 1.0
    }

    fn road(lines: Vec<RoadLine>) -> Rgb {
        Road { w: 320, h: 240, focal_px: 300.0, baseline_m: 0.12, cam_h_m: 1.0, lines }.render().0
    }

    fn assert_on(line: &Line, x0: f32, tol: f32) {
        // x0 is metres; u = 160 + f x0 / Z with Z = f h / t gives u = 160 + x0 t / h
        for (u, v) in &line.points {
            let t = v - 120.0;
            assert!((u - (160.0 + x0 * t)).abs() <= tol, "point ({u}, {v}) is {} px off a line at {x0} m", (u - (160.0 + x0 * t)).abs());
        }
    }

    #[test]
    fn two_parallel_white_lines_are_found_on_their_true_columns_within_three_pixels() {
        let img = road(vec![RoadLine::white(-1.8), RoadLine::white(1.8)]);
        let l = find_lines(&img, &LineParams::default());
        assert_eq!(l.len(), 2, "{l:?}");
        let (left, right) = if l[0].points[0].0 < l[1].points[0].0 { (&l[0], &l[1]) } else { (&l[1], &l[0]) };
        assert_on(left, -1.8, 3.0);
        assert_on(right, 1.8, 3.0);
        assert!(l.iter().all(|x| x.confidence > 0.6 && !x.dashed && x.paint == Paint::White));
        let _ = u_at(0.0, 0.0);
    }

    #[test]
    fn a_yellow_centre_line_is_found_and_called_yellow() {
        let img = road(vec![RoadLine::yellow(0.4), RoadLine::white(2.2)]);
        let l = find_lines(&img, &LineParams::default());
        assert_eq!(l.len(), 2, "{l:?}");
        assert!(l.iter().any(|x| x.paint == Paint::Yellow) && l.iter().any(|x| x.paint == Paint::White));
    }

    #[test]
    fn dashed_lines_are_found_as_one_dashed_line() {
        let img = road(vec![RoadLine::white(-1.5).dashed(1.5, 1.5), RoadLine::white(1.5)]);
        let l = find_lines(&img, &LineParams::default());
        assert_eq!(l.len(), 2, "{l:?}");
        let d: Vec<_> = l.iter().filter(|x| x.dashed).collect();
        assert_eq!(d.len(), 1, "exactly one line is dashed: {l:?}");
        assert!(d[0].coverage > 0.3 && d[0].coverage < 0.8, "{}", d[0].coverage);
        assert_on(d[0], -1.5, 2.5);
    }

    #[test]
    fn a_curve_is_followed_by_the_polyline() {
        // X = x0 + 0.004 Z^2: 0.9 m to the right at 15 m
        let img = road(vec![RoadLine::white(-1.5).bent(0.004), RoadLine::white(1.5).bent(0.004)]);
        let l = find_lines(&img, &LineParams::default());
        assert_eq!(l.len(), 2, "{l:?}");
        for line in &l {
            let x0 = if line.points[line.points.len() - 1].0 < 160.0 { -1.5f32 } else { 1.5 };
            for (u, v) in &line.points {
                let t = v - 120.0;
                let z = 300.0 / t;
                let expect = 160.0 + 300.0 * (x0 + 0.004 * z * z) / z;
                assert!((u - expect).abs() < 3.0, "({u},{v}) vs {expect}");
            }
        }
    }

    #[test]
    fn a_track_with_one_edge_gives_one_line_and_a_bare_road_gives_none() {
        let l = find_lines(&road(vec![RoadLine::white(1.4)]), &LineParams::default());
        assert_eq!(l.len(), 1, "{l:?}");
        assert!(find_lines(&road(vec![]), &LineParams::default()).is_empty(), "no paint, no line: nothing is invented");
    }

    #[test]
    fn bright_random_texture_is_not_a_line() {
        // the grey noise of the synthetic stereo scenes: about a third of the pixels are bright
        let (l, _) = crate::synth::Scene::plane(320, 240, 5.0).render();
        let img = Rgb { w: 320, h: 240, px: l.px.iter().flat_map(|v| [*v, *v, *v]).collect() };
        assert!(find_lines(&img, &LineParams::default()).is_empty());
    }

    #[test]
    fn scattered_bright_specks_are_not_a_line() {
        let mut img = road(vec![]);
        let mut s: u32 = 12345;
        for _ in 0..1500 {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            let x = (s >> 8) as usize % 320;
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            let y = 140 + (s >> 8) as usize % 100;
            img.set(x, y, [250, 250, 250]);
        }
        assert!(find_lines(&img, &LineParams::default()).is_empty());
    }

    #[test]
    fn a_line_that_ends_is_reported_with_where_it_ends_in_the_picture() {
        let img = road(vec![RoadLine::white(-1.5).until(6.0), RoadLine::white(1.5)]);
        let l = find_lines(&img, &LineParams::default());
        assert_eq!(l.len(), 2, "{l:?}");
        // 6 m ahead is row 120 + 300 / 6 = 170
        let short = l.iter().min_by(|a, b| (a.points[0].1).partial_cmp(&b.points[0].1).unwrap().reverse()).unwrap();
        assert!((short.points[0].1 - 170.0).abs() < 6.0, "{:?}", short.points[0]);
    }
}
