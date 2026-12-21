//! Block matching and semi-global matching along the rows of a rectified pair. Disparity = x(left) - x(right) of the same point, in pixels.
use crate::frame::to_gray;
use crate::{DisparityMap, Image};

/// Settings of [`block_match`].
#[derive(Clone, Debug)]
pub struct BmParams {
    /// Disparities 0..max_disp are tried (at most 255).
    pub max_disp: usize,
    /// Odd side of the SAD window, 5 to 9 usual.
    pub window: usize,
    /// A pixel whose cost curve is flatter than this (cost(d-1) + cost(d+1) - 2 cost(d)) has no answer; 0 = twice the window area.
    pub min_curvature: u32,
    /// Largest difference between the left and the right answer of one point; `None` skips the check.
    pub lr_tolerance: Option<u32>,
    /// Regions smaller than this many pixels are removed (0 = off) ...
    pub speckle_min_size: usize,
    /// ... where neighbours differ by at most this many pixels.
    pub speckle_max_diff: f32,
}

impl Default for BmParams {
    fn default() -> BmParams {
        BmParams { max_disp: 64, window: 7, min_curvature: 0, lr_tolerance: Some(1), speckle_min_size: 20, speckle_max_diff: 1.0 }
    }
}

const NONE: u16 = u16::MAX;

/// |l[x] - r[x - d]| as u16, 255 where there is no right pixel (x < d).
#[inline]
fn absdiff_row(out: &mut [u16], l: &[u8], r: &[u8], d: usize) {
    let w = out.len();
    let d = d.min(w);
    let (head, tail) = out.split_at_mut(d);
    head.fill(255);
    for ((o, &a), &b) in tail.iter_mut().zip(&l[d..w]).zip(&r[..w - d]) {
        *o = a.abs_diff(b) as u16;
    }
}

/// Window SAD along rows, winner by lowest cost, sub-pixel by a parabola through the three costs, left-right check, optional speckle filter.
///
/// One cost layer per disparity: the window sum is a running sum down the rows and a sum of `window` shifted slices along them, every
/// loop over plain slices so the compiler vectorises it; the left winner and the right-referenced winner are kept as it goes, so no
/// cost volume is stored. Pixels closer than half a window to the border have no answer.
pub fn block_match(left: &Image, right: &Image, p: &BmParams) -> DisparityMap {
    let (lg, rg) = (to_gray(left), to_gray(right));
    let (w, h) = (lg.w, lg.h);
    let mut out = DisparityMap::new(w, h);
    let win = p.window.max(3) | 1;
    let rad = win / 2;
    let dmax = p.max_disp.clamp(1, 255);
    if rg.w != w || rg.h != h || w < win + 1 || h < win {
        return out;
    }
    let n = w * h;
    let span = w - 2 * rad;
    let mut best_cost = vec![NONE; n];
    let mut best_d = vec![0u8; n];
    let mut cm = vec![NONE; n];
    let mut cp = vec![NONE; n];
    let mut rbest_cost = vec![NONE; n];
    let mut rbest_d = vec![0u8; n];
    let mut layer = vec![0u16; n];
    let mut prev = vec![NONE; n];
    let mut vs = vec![0u16; w];
    let mut ad = vec![0u16; w];
    let mut cur = vec![0u16; w];
    for d in 0..dmax {
        std::mem::swap(&mut layer, &mut prev);
        let du = d as u8;
        let dm1 = du.wrapping_sub(1);
        vs.fill(0);
        for y in 0..win - 1 {
            absdiff_row(&mut ad, &lg.data[y * w..(y + 1) * w], &rg.data[y * w..(y + 1) * w], d);
            for (v, &a) in vs.iter_mut().zip(&ad) {
                *v += a;
            }
        }
        for y in rad..h - rad {
            let row = y * w;
            // add the row entering the window
            let ya = y + rad;
            absdiff_row(&mut ad, &lg.data[ya * w..(ya + 1) * w], &rg.data[ya * w..(ya + 1) * w], d);
            for (v, &a) in vs.iter_mut().zip(&ad) {
                *v += a;
            }
            // horizontal sum of `win` shifted slices
            let dst = &mut cur[rad..rad + span];
            dst.copy_from_slice(&vs[..span]);
            for k in 1..win {
                for (o, &v) in dst.iter_mut().zip(&vs[k..k + span]) {
                    *o += v;
                }
            }
            layer[row + rad..row + rad + span].copy_from_slice(&cur[rad..rad + span]);
            // left winner with the costs beside it
            let c = &cur[rad..rad + span];
            let pv = &prev[row + rad..row + rad + span];
            let bc = &mut best_cost[row + rad..row + rad + span];
            let bd = &mut best_d[row + rad..row + rad + span];
            let cmv = &mut cm[row + rad..row + rad + span];
            let cpv = &mut cp[row + rad..row + rad + span];
            if d > 0 {
                for ((q, &b), &v) in cpv.iter_mut().zip(bd.iter()).zip(c) {
                    *q = if b == dm1 { v } else { *q };
                }
            }
            for ((((&v, &pr), bc), bd), (cmq, cpq)) in c.iter().zip(pv).zip(bc.iter_mut()).zip(bd.iter_mut()).zip(cmv.iter_mut().zip(cpv.iter_mut())) {
                let better = v < *bc;
                *bc = if better { v } else { *bc };
                *bd = if better { du } else { *bd };
                *cmq = if better { if d > 0 { pr } else { NONE } } else { *cmq };
                *cpq = if better { NONE } else { *cpq };
            }
            // right-referenced winner: right pixel x - d against left pixel x
            let x0 = rad.max(d);
            let x1 = w - rad;
            if x0 < x1 {
                let rc = &mut rbest_cost[row + x0 - d..row + x1 - d];
                let rd = &mut rbest_d[row + x0 - d..row + x1 - d];
                for ((&v, rc), rd) in cur[x0..x1].iter().zip(rc.iter_mut()).zip(rd.iter_mut()) {
                    let better = v < *rc;
                    *rc = if better { v } else { *rc };
                    *rd = if better { du } else { *rd };
                }
            }
            // take the row leaving the window out
            let yr = y - rad;
            absdiff_row(&mut ad, &lg.data[yr * w..(yr + 1) * w], &rg.data[yr * w..(yr + 1) * w], d);
            for (v, &a) in vs.iter_mut().zip(&ad) {
                *v -= a;
            }
        }
    }
    let min_curv = if p.min_curvature == 0 { 2 * (win * win) as i32 } else { p.min_curvature as i32 };
    for y in rad..h - rad {
        for x in rad..w - rad {
            let i = y * w + x;
            let c0 = best_cost[i] as i32;
            let d = best_d[i] as usize;
            let (m, q) = match (cm[i], cp[i]) {
                (NONE, NONE) => continue,
                (NONE, q) => (q as i32, q as i32),
                (m, NONE) => (m as i32, m as i32),
                (m, q) => (m as i32, q as i32),
            };
            let curv = m + q - 2 * c0;
            if curv < min_curv {
                continue;
            }
            if let Some(tol) = p.lr_tolerance {
                if d > x || rbest_cost[y * w + x - d] == NONE || (rbest_d[y * w + x - d] as i64 - d as i64).unsigned_abs() > tol as u64 {
                    continue;
                }
            }
            let off = ((m - q) as f32 / (2.0 * curv as f32)).clamp(-0.5, 0.5);
            out.data[i] = d as f32 + off;
        }
    }
    if p.speckle_min_size > 0 {
        speckle_filter(&mut out, p.speckle_min_size, p.speckle_max_diff);
    }
    out
}

/// Removes regions of fewer than `min_size` pixels whose neighbours differ by at most `max_diff` (4-connected).
pub fn speckle_filter(map: &mut DisparityMap, min_size: usize, max_diff: f32) {
    let (w, h) = (map.w, map.h);
    let mut seen = vec![false; w * h];
    let mut stack: Vec<usize> = Vec::new();
    let mut comp: Vec<usize> = Vec::new();
    for start in 0..w * h {
        if seen[start] || !map.data[start].is_finite() {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        comp.clear();
        while let Some(i) = stack.pop() {
            comp.push(i);
            let (x, y) = (i % w, i / w);
            let v = map.data[i];
            let mut visit = |j: usize| {
                if !seen[j] && map.data[j].is_finite() && (map.data[j] - v).abs() <= max_diff {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 {
                visit(i - 1);
            }
            if x + 1 < w {
                visit(i + 1);
            }
            if y > 0 {
                visit(i - w);
            }
            if y + 1 < h {
                visit(i + w);
            }
        }
        if comp.len() < min_size {
            for &i in &comp {
                map.data[i] = f32::NAN;
            }
        }
    }
}

/// Settings of [`semi_global`].
#[derive(Clone, Debug)]
pub struct SgmParams {
    pub max_disp: usize,
    /// Odd side of the SAD window of the cost volume (3 to 7).
    pub window: usize,
    /// Penalty for a change of one disparity step between neighbours.
    pub p1: u16,
    /// Penalty for a larger jump.
    pub p2: u16,
    pub lr_tolerance: Option<u32>,
    pub speckle_min_size: usize,
    pub speckle_max_diff: f32,
}

impl Default for SgmParams {
    fn default() -> SgmParams {
        SgmParams { max_disp: 64, window: 5, p1: 50, p2: 300, lr_tolerance: Some(1), speckle_min_size: 20, speckle_max_diff: 1.0 }
    }
}

/// Semi-global matching over four paths (left to right, right to left, top to bottom, bottom to top) on a SAD cost volume (5 x 5 by default).
/// Needs about `2 * w * h * max_disp * 2` bytes.
pub fn semi_global(left: &Image, right: &Image, p: &SgmParams) -> DisparityMap {
    let (lg, rg) = (to_gray(left), to_gray(right));
    let (w, h) = (lg.w, lg.h);
    let mut out = DisparityMap::new(w, h);
    let dn = p.max_disp.clamp(2, 255);
    if rg.w != w || rg.h != h || w < 4 || h < 4 {
        return out;
    }
    let n = w * h;
    // cost volume [y][x][d]: window SAD of the left pixel against the right pixel d to the left
    let rad = (p.window.clamp(1, 9) | 1) / 2;
    let mut vol = vec![0u16; n * dn];
    let mut ad = vec![0u16; n];
    let mut hs = vec![0u16; n];
    for d in 0..dn {
        for y in 0..h {
            absdiff_row(&mut ad[y * w..(y + 1) * w], &lg.data[y * w..(y + 1) * w], &rg.data[y * w..(y + 1) * w], d);
        }
        for y in 0..h {
            for x in 0..w {
                hs[y * w + x] = (0..2 * rad + 1).map(|k| ad[y * w + (x + k).saturating_sub(rad).min(w - 1)]).sum();
            }
        }
        for y in 0..h {
            for x in 0..w {
                vol[(y * w + x) * dn + d] = (0..2 * rad + 1).map(|k| hs[(y + k).saturating_sub(rad).min(h - 1) * w + x]).sum();
            }
        }
    }
    let mut agg = vec![0u16; n * dn];
    for (dx, dy) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
        sweep(&vol, &mut agg, w, h, dn, p.p1, p.p2, dx, dy);
    }
    // winner of the left eye and of the right eye
    let mut rdisp = vec![0u8; n];
    for y in 0..h {
        for xr in 0..w {
            let (mut bc, mut bd) = (u16::MAX, 0usize);
            for d in 0..dn.min(w - xr) {
                let c = agg[(y * w + xr + d) * dn + d];
                if c < bc {
                    bc = c;
                    bd = d;
                }
            }
            rdisp[y * w + xr] = bd as u8;
        }
    }
    for y in 0..h {
        for x in 0..w {
            let a = &agg[(y * w + x) * dn..(y * w + x + 1) * dn];
            let (mut bc, mut bd) = (u16::MAX, 0usize);
            for (d, &c) in a.iter().enumerate().take(dn.min(x + 1)) {
                if c < bc {
                    bc = c;
                    bd = d;
                }
            }
            if let Some(tol) = p.lr_tolerance {
                if (rdisp[y * w + x - bd] as i64 - bd as i64).unsigned_abs() > tol as u64 {
                    continue;
                }
            }
            let mut off = 0.0f32;
            if bd > 0 && bd + 1 < dn && bd < x {
                // the parabola goes through the raw costs: the path penalties would tilt the aggregated ones
                let v = &vol[(y * w + x) * dn..(y * w + x + 1) * dn];
                let (m, q, c0) = (v[bd - 1] as i32, v[bd + 1] as i32, v[bd] as i32);
                let curv = m + q - 2 * c0;
                if curv > 0 {
                    off = ((m - q) as f32 / (2.0 * curv as f32)).clamp(-0.5, 0.5);
                }
            }
            out.data[y * w + x] = bd as f32 + off;
        }
    }
    if p.speckle_min_size > 0 {
        speckle_filter(&mut out, p.speckle_min_size, p.speckle_max_diff);
    }
    out
}

/// One path direction of the aggregation, added into `agg`. Path buffers carry a padding entry at both ends (`BIG`) so the shifted reads need no branch.
#[allow(clippy::too_many_arguments)]
fn sweep(vol: &[u16], agg: &mut [u16], w: usize, h: usize, dn: usize, p1: u16, p2: u16, dx: i32, dy: i32) {
    const BIG: u16 = 30000;
    let stride = dn + 2;
    let lanes = if dx != 0 { h } else { w };
    let mut state = vec![0u16; lanes * stride];
    for lane in 0..lanes {
        state[lane * stride] = BIG;
        state[lane * stride + stride - 1] = BIG;
    }
    let mut next = vec![BIG; stride];
    let (outer, inner) = (h, w);
    let ys: Vec<usize> = if dy < 0 { (0..outer).rev().collect() } else { (0..outer).collect() };
    let xs: Vec<usize> = if dx < 0 { (0..inner).rev().collect() } else { (0..inner).collect() };
    for &y in &ys {
        for (k, &x) in xs.iter().enumerate() {
            let lane = if dx != 0 { y } else { x };
            if dx != 0 && k == 0 {
                state[lane * stride + 1..lane * stride + 1 + dn].fill(0);
            }
            let cost = &vol[(y * w + x) * dn..(y * w + x + 1) * dn];
            let prev = &state[lane * stride..(lane + 1) * stride];
            let m = *prev[1..1 + dn].iter().min().unwrap_or(&0);
            let jump = m + p2;
            let (pa, (pb, pc)) = (&prev[1..1 + dn], (&prev[0..dn], &prev[2..2 + dn]));
            for ((((o, &c), &a), &b), &e) in next[1..1 + dn].iter_mut().zip(cost).zip(pa).zip(pb).zip(pc) {
                let best = a.min(b + p1).min(e + p1).min(jump);
                *o = c + best - m;
            }
            let a = &mut agg[(y * w + x) * dn..(y * w + x + 1) * dn];
            for (g, &v) in a.iter_mut().zip(&next[1..1 + dn]) {
                *g = g.saturating_add(v);
            }
            state[lane * stride..(lane + 1) * stride].copy_from_slice(&next);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::shifted_pair;

    fn noisy(img: &Image, amp: i32, seed: u32) -> Image {
        let mut s = seed;
        let mut o = img.clone();
        for v in o.data.iter_mut() {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            let n = ((s >> 16) as i32 % (2 * amp + 1)) - amp;
            *v = (*v as i32 + n).clamp(0, 255) as u8;
        }
        o
    }

    /// (valid share, mean abs error, max abs error) against a truth over a box of the picture.
    fn score(m: &DisparityMap, truth: impl Fn(usize, usize) -> f64, x0: usize, x1: usize, y0: usize, y1: usize) -> (f64, f64, f64) {
        let (mut n, mut ok, mut sum, mut worst) = (0usize, 0usize, 0.0f64, 0.0f64);
        for y in y0..y1 {
            for x in x0..x1 {
                n += 1;
                let d = m.get(x, y);
                if d.is_finite() {
                    ok += 1;
                    let e = (d as f64 - truth(x, y)).abs();
                    sum += e;
                    worst = worst.max(e);
                }
            }
        }
        (ok as f64 / n as f64, sum / ok.max(1) as f64, worst)
    }

    /// Share of the valid answers within a quarter pixel of the truth.
    fn quarter(m: &DisparityMap, truth: impl Fn(usize, usize) -> f64, x0: usize, x1: usize, y0: usize, y1: usize) -> f64 {
        let (mut n, mut ok) = (0usize, 0usize);
        for y in y0..y1 {
            for x in x0..x1 {
                let d = m.get(x, y);
                if d.is_finite() {
                    n += 1;
                    ok += ((d as f64 - truth(x, y)).abs() <= 0.25) as usize;
                }
            }
        }
        ok as f64 / n.max(1) as f64
    }

    const W: usize = 240;
    const H: usize = 100;

    #[test]
    fn block_matching_recovers_a_whole_pixel_shift() {
        let (l, r) = shifted_pair(W, H, |_, _| 7.0);
        let m = block_match(&l, &r, &BmParams { max_disp: 32, ..BmParams::default() });
        let (valid, mean, worst) = score(&m, |_, _| 7.0, 40, W - 10, 10, H - 10);
        assert!(valid > 0.95, "valid {valid}");
        assert!(worst <= 0.25, "worst {worst} mean {mean}");
    }

    #[test]
    fn block_matching_recovers_sub_pixel_shifts_within_a_quarter_pixel() {
        for d in [0.0, 2.5, 5.3, 12.75, 20.4] {
            let (l, r) = shifted_pair(W, H, move |_, _| d);
            let m = block_match(&l, &r, &BmParams { max_disp: 32, ..BmParams::default() });
            let (valid, mean, worst) = score(&m, |_, _| d, 40, W - 10, 10, H - 10);
            assert!(valid > 0.9, "shift {d}: valid {valid}");
            let q = quarter(&m, |_, _| d, 40, W - 10, 10, H - 10);
            assert!(q >= 0.98 && worst <= 0.5 && mean < 0.12, "shift {d}: within a quarter pixel {q}, worst {worst} mean {mean}");
        }
    }

    #[test]
    fn every_window_size_from_five_to_nine_works() {
        let (l, r) = shifted_pair(W, H, |_, _| 9.4);
        for window in [5, 7, 9] {
            let m = block_match(&l, &r, &BmParams { max_disp: 32, window, ..BmParams::default() });
            let (valid, mean, worst) = score(&m, |_, _| 9.4, 40, W - 10, 10, H - 10);
            let q = quarter(&m, |_, _| 9.4, 40, W - 10, 10, H - 10);
            assert!(valid > 0.9 && q >= 0.98 && worst <= 0.5, "window {window}: valid {valid} quarter {q} worst {worst} mean {mean}");
        }
    }

    fn step(x: usize, _y: usize) -> f64 {
        if x < 120 {
            4.0
        } else {
            12.0
        }
    }

    #[test]
    fn two_depth_planes_are_each_found_away_from_the_step() {
        let (l, r) = shifted_pair(W, H, step);
        let m = block_match(&l, &r, &BmParams { max_disp: 32, ..BmParams::default() });
        let (v1, _, w1) = score(&m, step, 20, 100, 10, H - 10);
        let (v2, _, w2) = score(&m, step, 140, W - 10, 10, H - 10);
        assert!(v1 > 0.9 && w1 <= 0.5, "near the left: valid {v1} worst {w1}");
        assert!(v2 > 0.9 && w2 <= 0.5, "right: valid {v2} worst {w2}");
        assert!(quarter(&m, step, 20, 100, 10, H - 10) >= 0.98 && quarter(&m, step, 140, W - 10, 10, H - 10) >= 0.98);
    }

    #[test]
    fn the_left_right_check_removes_wrong_answers_at_the_occlusion() {
        let (l, r) = shifted_pair(W, H, step);
        let with = block_match(&l, &r, &BmParams { max_disp: 32, lr_tolerance: Some(1), speckle_min_size: 0, ..BmParams::default() });
        let without = block_match(&l, &r, &BmParams { max_disp: 32, lr_tolerance: None, speckle_min_size: 0, ..BmParams::default() });
        let wrong = |m: &DisparityMap| {
            let mut n = 0;
            for y in 10..H - 10 {
                for x in 100..160 {
                    let d = m.get(x, y);
                    if d.is_finite() && (d as f64 - step(x, y)).abs() > 1.0 {
                        n += 1;
                    }
                }
            }
            n
        };
        assert!(wrong(&without) > 20, "the scene must have wrong answers to remove, has {}", wrong(&without));
        assert!(wrong(&with) * 2 <= wrong(&without), "with the check {} wrong, without {}", wrong(&with), wrong(&without));
        assert!(with.valid_count() < without.valid_count());
    }

    #[test]
    fn a_flat_patch_has_no_answer() {
        let (mut l, mut r) = shifted_pair(W, H, |_, _| 5.0);
        for y in 30..70 {
            for x in 60..180 {
                l.data[y * W + x] = 100;
                r.data[y * W + x] = 100;
            }
        }
        let m = block_match(&l, &r, &BmParams { max_disp: 32, ..BmParams::default() });
        let flat_valid = (40..60).flat_map(|y| (80..160).map(move |x| (x, y))).filter(|&(x, y)| m.get(x, y).is_finite()).count();
        assert_eq!(flat_valid, 0);
        assert!(m.get(30, 15).is_finite());
    }

    #[test]
    fn noise_in_both_pictures_costs_little_accuracy() {
        let (l, r) = shifted_pair(W, H, |_, _| 8.35);
        let (l, r) = (noisy(&l, 4, 1), noisy(&r, 4, 2));
        let m = block_match(&l, &r, &BmParams { max_disp: 32, window: 9, ..BmParams::default() });
        let (valid, mean, _) = score(&m, |_, _| 8.35, 40, W - 10, 10, H - 10);
        assert!(valid > 0.8 && mean < 0.3, "valid {valid} mean {mean}");
    }

    #[test]
    fn colour_input_is_matched_like_gray() {
        let (l, r) = shifted_pair(W, H, |_, _| 6.0);
        let rgb = |g: &Image| Image::from_vec(g.w, g.h, 3, g.data.iter().flat_map(|&v| [v, v, v]).collect()).unwrap();
        let a = block_match(&l, &r, &BmParams { max_disp: 32, ..BmParams::default() });
        let b = block_match(&rgb(&l), &rgb(&r), &BmParams { max_disp: 32, ..BmParams::default() });
        assert_eq!(a.valid_count(), b.valid_count());
        assert!((a.get(100, 50) - b.get(100, 50)).abs() < 0.05);
    }

    #[test]
    fn the_speckle_filter_drops_a_small_blob_and_keeps_a_large_region() {
        let mut m = DisparityMap::new(40, 40);
        for v in m.data.iter_mut() {
            *v = 5.0;
        }
        for y in 10..13 {
            for x in 10..13 {
                m.data[y * 40 + x] = 20.0;
            }
        }
        speckle_filter(&mut m, 25, 1.0);
        assert!(m.get(11, 11).is_nan());
        assert_eq!(m.get(30, 30), 5.0);
        assert_eq!(m.valid_count(), 40 * 40 - 9);
        // a region as big as the limit stays
        let mut k = DisparityMap::new(20, 20);
        for y in 0..5 {
            for x in 0..5 {
                k.data[y * 20 + x] = 3.0;
            }
        }
        speckle_filter(&mut k, 25, 1.0);
        assert_eq!(k.valid_count(), 25);
        speckle_filter(&mut k, 26, 1.0);
        assert_eq!(k.valid_count(), 0);
    }

    #[test]
    fn the_speckle_option_of_block_matching_cleans_a_noisy_map() {
        let (l, r) = shifted_pair(W, H, |_, _| 8.0);
        let (l, r) = (noisy(&l, 6, 7), noisy(&r, 6, 8));
        let p = BmParams { max_disp: 32, window: 5, ..BmParams::default() };
        let p = BmParams { speckle_min_size: 0, ..p };
        let a = block_match(&l, &r, &p);
        let b = block_match(&l, &r, &BmParams { speckle_min_size: 60, ..p });
        let bad = |m: &DisparityMap| m.data.iter().filter(|d| d.is_finite() && (**d - 8.0).abs() > 1.0).count();
        assert!(bad(&b) <= bad(&a));
        assert!(b.valid_count() <= a.valid_count());
    }

    // ---- semi-global

    fn sgm_small() -> SgmParams {
        SgmParams { max_disp: 24, ..SgmParams::default() }
    }

    #[test]
    fn semi_global_matching_recovers_a_sub_pixel_shift() {
        let (l, r) = shifted_pair(160, 80, |_, _| 6.4);
        let m = semi_global(&l, &r, &sgm_small());
        let (valid, mean, worst) = score(&m, |_, _| 6.4, 30, 150, 8, 72);
        assert!(valid > 0.9, "valid {valid}");
        let q = quarter(&m, |_, _| 6.4, 30, 150, 8, 72);
        assert!(q >= 0.95 && worst <= 0.5 && mean < 0.15, "within a quarter pixel {q}, worst {worst} mean {mean}");
    }

    #[test]
    fn semi_global_matching_fills_a_flat_band_that_block_matching_leaves_empty() {
        let (mut l, mut r) = shifted_pair(160, 80, |_, _| 7.0);
        for y in 36..44 {
            for x in 0..160 {
                l.data[y * 160 + x] = 90;
                r.data[y * 160 + x] = 90;
            }
        }
        let bm = block_match(&l, &r, &BmParams { max_disp: 24, ..BmParams::default() });
        let sg = semi_global(&l, &r, &sgm_small());
        let (bv, _, _) = score(&bm, |_, _| 7.0, 40, 150, 39, 41);
        let (sv, _, sw) = score(&sg, |_, _| 7.0, 40, 150, 39, 41);
        assert!(bv < 0.1, "block matching valid {bv}");
        assert!(sv > 0.8 && sw <= 0.5, "semi-global valid {sv} worst {sw}");
    }

    #[test]
    fn semi_global_matching_is_not_worse_than_block_matching_on_a_noisy_slanted_plane() {
        let slant = |x: usize, _y: usize| 4.0 + 0.04 * x as f64;
        let (l, r) = shifted_pair(160, 80, slant);
        let (l, r) = (noisy(&l, 8, 3), noisy(&r, 8, 4));
        let bm = block_match(&l, &r, &BmParams { max_disp: 24, window: 5, ..BmParams::default() });
        let sg = semi_global(&l, &r, &sgm_small());
        let bad = |m: &DisparityMap| {
            let mut n = 0;
            for y in 8..72 {
                for x in 30..150 {
                    let d = m.get(x, y);
                    // an empty answer counts as wrong too
                    if !d.is_finite() || (d as f64 - slant(x, y)).abs() > 1.0 {
                        n += 1;
                    }
                }
            }
            n
        };
        assert!(bad(&sg) <= bad(&bm), "semi-global {} wrong, block {}", bad(&sg), bad(&bm));
        let (_, mean, _) = score(&sg, slant, 30, 150, 8, 72);
        assert!(mean < 0.4, "mean error {mean}");
    }

    /// Speed target (F-STEREO-04): 800x600 with 64 disparities under 70 ms for block matching on one core, release build.
    /// Run: cargo test --release -p iyakki-stereo speed -- --ignored --nocapture
    #[test]
    #[ignore]
    fn speed_800x600_64_disparities_block_matching() {
        let (l, r) = shifted_pair(800, 600, |x, _| 3.0 + (x / 100) as f64 * 4.0);
        let p = BmParams { max_disp: 64, window: 7, ..BmParams::default() };
        let _ = block_match(&l, &r, &p);
        let mut best = f64::MAX;
        for _ in 0..7 {
            let t = std::time::Instant::now();
            let m = block_match(&l, &r, &p);
            best = best.min(t.elapsed().as_secs_f64() * 1000.0);
            assert!(m.valid_count() > 100_000);
        }
        println!("block matching 800x600, 64 disparities, window 7: best {best:.1} ms");
        assert!(best < 70.0, "{best} ms");
    }
}
