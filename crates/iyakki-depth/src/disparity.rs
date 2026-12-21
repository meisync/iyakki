//! Block matching on a rectified pair: the disparity of every left pixel, in pixels (the right picture's feature is that many pixels to the
//! left). Sum of absolute differences over a square window, a unique-best test, sub-pixel refinement and a left-right consistency check; what
//! cannot be matched is [`INVALID`], never a guess.

use crate::Gray;

/// A pixel with no trustworthy disparity.
pub const INVALID: f32 = -1.0;

#[derive(Clone, Debug, PartialEq)]
pub struct DisparityMap {
    pub w: usize,
    pub h: usize,
    pub d: Vec<f32>,
}

impl DisparityMap {
    pub fn at(&self, x: usize, y: usize) -> f32 {
        self.d[y * self.w + x]
    }
    pub fn valid_count(&self) -> usize {
        self.d.iter().filter(|v| **v >= 0.0).count()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MatchParams {
    pub min_disp: u16,
    pub max_disp: u16,
    /// Window half size: 3 is a 7 x 7 window.
    pub radius: usize,
    /// The best cost must beat the best cost of a disparity two or more away by this many percent; flat or repeating areas fail it.
    pub uniqueness_pct: u32,
    /// Largest mean grey-level difference per window pixel for a match to count (occlusions and noise fail it).
    pub max_mean_cost: u32,
    /// Largest disagreement (pixels) between the left and the right picture's own answer; None: no check.
    pub lr_tolerance: Option<f32>,
}

impl Default for MatchParams {
    fn default() -> MatchParams {
        MatchParams { min_disp: 0, max_disp: 64, radius: 3, uniqueness_pct: 8, max_mean_cost: 40, lr_tolerance: Some(1.0) }
    }
}

impl MatchParams {
    /// The search range for things between `near_mm` and `far_mm` with this calibration (a margin of two pixels each way).
    pub fn for_range(cal: &crate::Calibration, width: usize, near_mm: f32, far_mm: f32) -> Result<MatchParams, String> {
        if !(near_mm > 0.0 && far_mm > near_mm) {
            return Err("the nearest distance must be above zero and below the farthest".into());
        }
        let hi = cal.disparity_px(near_mm, width).ok_or("no disparity for this calibration")?;
        let lo = cal.disparity_px(far_mm, width).ok_or("no disparity for this calibration")?;
        Ok(MatchParams { min_disp: (lo - 2.0).max(0.0) as u16, max_disp: (hi + 2.0).ceil().min(512.0) as u16, ..MatchParams::default() })
    }
}

/// Sum over the square window of half size `r` (clipped at the border) for every pixel.
pub(crate) fn box_sum(src: &[u32], w: usize, h: usize, r: usize) -> Vec<u32> {
    let mut hs = vec![0u32; w * h];
    for y in 0..h {
        let row = &src[y * w..(y + 1) * w];
        let mut acc: u64 = row[..r.min(w - 1) + 1].iter().map(|v| *v as u64).sum();
        for x in 0..w {
            hs[y * w + x] = acc as u32;
            if x + r + 1 < w {
                acc += row[x + r + 1] as u64;
            }
            if x >= r {
                acc -= row[x - r] as u64;
            }
        }
    }
    let mut out = vec![0u32; w * h];
    for x in 0..w {
        let mut acc: u64 = (0..=r.min(h - 1)).map(|y| hs[y * w + x] as u64).sum();
        for y in 0..h {
            out[y * w + x] = acc as u32;
            if y + r + 1 < h {
                acc += hs[(y + r + 1) * w + x] as u64;
            }
            if y >= r {
                acc -= hs[(y - r) * w + x] as u64;
            }
        }
    }
    out
}

fn layer(l: &Gray, r: &Gray, d: usize, radius: usize) -> Vec<u32> {
    let (w, h) = (l.w, l.h);
    let mut diff = vec![255u32; w * h];
    for y in 0..h {
        for x in d..w {
            diff[y * w + x] = (l.px[y * w + x] as i32 - r.px[y * w + x - d] as i32).unsigned_abs();
        }
    }
    box_sum(&diff, w, h, radius)
}

fn one_way(l: &Gray, r: &Gray, p: &MatchParams) -> DisparityMap {
    let (w, h, rad) = (l.w, l.h, p.radius);
    let mut best = vec![u32::MAX; w * h];
    let mut best_d = vec![0u16; w * h];
    let inside = |x: usize, y: usize, d: usize| x >= rad + d && x + rad < w && y >= rad && y + rad < h;
    for d in p.min_disp..=p.max_disp {
        let c = layer(l, r, d as usize, rad);
        for y in rad..h.saturating_sub(rad) {
            for x in 0..w {
                if inside(x, y, d as usize) && c[y * w + x] < best[y * w + x] {
                    best[y * w + x] = c[y * w + x];
                    best_d[y * w + x] = d;
                }
            }
        }
    }
    // second pass: the neighbours of the best for the sub-pixel step, and the best cost two or more away for the unique-best test
    let mut second = vec![u32::MAX; w * h];
    let mut cm = vec![u32::MAX; w * h];
    let mut cp = vec![u32::MAX; w * h];
    for d in p.min_disp..=p.max_disp {
        let c = layer(l, r, d as usize, rad);
        for y in rad..h.saturating_sub(rad) {
            for x in 0..w {
                let i = y * w + x;
                if best[i] == u32::MAX || !inside(x, y, d as usize) {
                    continue;
                }
                let bd = best_d[i] as i32;
                let dd = d as i32 - bd;
                if dd.abs() > 1 {
                    second[i] = second[i].min(c[i]);
                } else if dd == -1 {
                    cm[i] = c[i];
                } else if dd == 1 {
                    cp[i] = c[i];
                }
            }
        }
    }
    let n = ((2 * rad + 1) * (2 * rad + 1)) as u32;
    let mut out = vec![INVALID; w * h];
    for i in 0..w * h {
        if best[i] == u32::MAX {
            continue;
        }
        if best[i] / n > p.max_mean_cost {
            continue;
        }
        if second[i] != u32::MAX {
            let ok = second[i] > best[i] && (second[i] - best[i]) as u64 * 100 >= second[i] as u64 * p.uniqueness_pct as u64;
            if !ok {
                continue;
            }
        }
        let mut d = best_d[i] as f32;
        if cm[i] != u32::MAX && cp[i] != u32::MAX {
            let (a, b, c) = (cm[i] as f32, best[i] as f32, cp[i] as f32);
            // SAD costs are V-shaped around the true match (not a parabola): the equiangular fit
            let den = 2.0 * (a.max(c) - b);
            if den > 0.0 {
                d += ((a - c) / den).clamp(-0.5, 0.5);
            }
        }
        out[i] = d;
    }
    DisparityMap { w, h, d: out }
}

fn mirror(g: &Gray) -> Gray {
    let mut m = g.clone();
    for y in 0..g.h {
        m.px[y * g.w..(y + 1) * g.w].reverse();
    }
    m
}

/// The disparity map of a rectified pair (same size); what does not match is [`INVALID`].
pub fn match_pair(left: &Gray, right: &Gray, p: &MatchParams) -> Result<DisparityMap, String> {
    if left.w != right.w || left.h != right.h || left.px.len() != left.w * left.h || right.px.len() != right.w * right.h {
        return Err("the two pictures are not the same size".into());
    }
    if p.max_disp < p.min_disp || p.radius == 0 || p.radius > 15 {
        return Err("the search range or the window is not usable".into());
    }
    if left.w < 2 * p.radius + 2 || left.h < 2 * p.radius + 2 {
        return Err("the pictures are too small for this window".into());
    }
    let mut m = one_way(left, right, p);
    if let Some(tol) = p.lr_tolerance {
        // the right picture's own answer: mirror both, swap the roles
        let rm = one_way(&mirror(right), &mirror(left), p);
        let w = m.w;
        for y in 0..m.h {
            for x in 0..w {
                let d = m.d[y * w + x];
                if d < 0.0 {
                    continue;
                }
                let xr = (x as f32 - d).round();
                let ok = xr >= 0.0 && (xr as usize) < w && {
                    let dr = rm.d[y * w + (w - 1 - xr as usize)];
                    dr >= 0.0 && (dr - d).abs() <= tol
                };
                if !ok {
                    m.d[y * w + x] = INVALID;
                }
            }
        }
    }
    Ok(m)
}

/// A picture of the depth for a person: RGBA, near red, then yellow, green, far blue; no depth is black.
pub fn colour_map(m: &DisparityMap, cal: &crate::Calibration, near_mm: f32, far_mm: f32) -> Vec<u8> {
    let mut out = Vec::with_capacity(m.w * m.h * 4);
    for d in &m.d {
        match cal.distance_mm(*d, m.w) {
            None => out.extend_from_slice(&[0, 0, 0, 255]),
            Some(z) => {
                let t = ((z - near_mm) / (far_mm - near_mm).max(1.0)).clamp(0.0, 1.0);
                let (r, g, b) = if t < 1.0 / 3.0 {
                    (255.0, 255.0 * t * 3.0, 0.0)
                } else if t < 2.0 / 3.0 {
                    (255.0 * (2.0 - 3.0 * t), 255.0, 255.0 * (3.0 * t - 1.0))
                } else {
                    (0.0, 255.0 * (3.0 - 3.0 * t), 255.0)
                };
                out.extend_from_slice(&[r as u8, g as u8, b as u8, 255]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::{add_noise, Scene};
    use crate::{Calibration, Focal};

    fn params(max: u16) -> MatchParams {
        MatchParams { max_disp: max, ..MatchParams::default() }
    }

    fn median_in(m: &DisparityMap, x0: usize, y0: usize, x1: usize, y1: usize) -> (f32, usize) {
        let mut v: Vec<f32> = Vec::new();
        for y in y0..y1 {
            for x in x0..x1 {
                let d = m.at(x, y);
                if d >= 0.0 {
                    v.push(d);
                }
            }
        }
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        (if v.is_empty() { f32::NAN } else { v[v.len() / 2] }, v.len())
    }

    #[test]
    fn a_plane_at_a_known_whole_disparity_is_found_exactly_and_masked_pixels_stay_invalid() {
        let (l, r) = Scene::plane(160, 120, 12.0).render();
        let m = match_pair(&l, &r, &params(32)).unwrap();
        let (med, n) = median_in(&m, 40, 20, 140, 100);
        assert!((med - 12.0).abs() < 0.05, "median {med}");
        assert!(n > 7000, "most of the plane is matched: {n} of {}", 100 * 80);
        assert_eq!(m.at(0, 0), INVALID, "the border has no window");
        assert_eq!(m.at(5, 60), INVALID, "left of the first possible match");
    }

    #[test]
    fn a_plane_at_a_fractional_disparity_is_found_within_a_fifth_of_a_pixel() {
        for d in [7.3f32, 15.5, 22.8] {
            let (l, r) = Scene::plane(160, 120, d).render();
            let m = match_pair(&l, &r, &params(32)).unwrap();
            let (med, n) = median_in(&m, 50, 20, 140, 100);
            assert!(n > 4000, "asked {d}: only {n} pixels matched");
            assert!((med - d).abs() < 0.2, "asked {d}, median {med}");
        }
    }

    #[test]
    fn two_boxes_at_different_depths_come_out_at_their_own_disparities() {
        let s = Scene::plane(200, 140, 6.0).with_rect(40, 30, 90, 100, 20.0).with_rect(120, 40, 180, 110, 12.0);
        let (l, r) = s.render();
        let m = match_pair(&l, &r, &params(40)).unwrap();
        let near = median_in(&m, 50, 40, 80, 90).0;
        let mid = median_in(&m, 130, 50, 170, 100).0;
        let far = median_in(&m, 100, 5, 115, 25).0;
        assert!((near - 20.0).abs() < 0.3 && (mid - 12.0).abs() < 0.3 && (far - 6.0).abs() < 0.3, "{near} {mid} {far}");
    }

    #[test]
    fn noise_in_both_pictures_costs_little_accuracy_and_is_never_taken_for_depth_on_a_flat_wall() {
        let (mut l, mut r) = Scene::plane(160, 120, 10.0).render();
        add_noise(&mut l, 6, 1);
        add_noise(&mut r, 6, 2);
        let m = match_pair(&l, &r, &params(32)).unwrap();
        let (med, n) = median_in(&m, 40, 20, 140, 100);
        assert!((med - 10.0).abs() < 0.3, "noisy median {med}");
        assert!(n > 4000, "{n}");
        // a flat grey wall: nothing to match, so nothing is claimed
        let flat = Gray { w: 160, h: 120, px: vec![128; 160 * 120] };
        let m = match_pair(&flat, &flat, &params(32)).unwrap();
        assert_eq!(m.valid_count(), 0, "a plain wall has no depth");
    }

    #[test]
    fn distance_is_focal_times_baseline_over_disparity_with_the_stated_tolerance() {
        // 640 px wide, 70 degree field of view, 60 mm baseline: a plane at 1.5 m
        let cal = Calibration::default();
        let f = cal.focal_px(640).unwrap();
        assert!((f - 457.0).abs() < 1.0, "{f}");
        let d = cal.disparity_px(1500.0, 640).unwrap();
        let (l, r) = Scene::plane(640, 100, d).render();
        let m = match_pair(&l, &r, &MatchParams::for_range(&cal, 640, 500.0, 5000.0).unwrap()).unwrap();
        let (med, _) = median_in(&m, 200, 20, 600, 80);
        let z = cal.distance_mm(med, 640).unwrap();
        assert!((z - 1500.0).abs() < 1500.0 * 0.01, "1.5 m read as {z} mm (asserted: within 1 percent on a clean synthetic plane)");
        assert!(cal.note().contains("estimate only"));
        let own = Calibration { focal: Focal::Pixels(500.0), baseline_mm: 100.0, calibrated: true };
        assert_eq!(own.distance_mm(25.0, 640), Some(2000.0));
        assert!(own.note().contains("calibrated by the person"));
        assert!(own.error_mm(2000.0, 640) > 0.0 && own.error_mm(4000.0, 640) > 3.9 * own.error_mm(2000.0, 640), "the error grows with the square of the distance");
    }

    #[test]
    fn the_colour_map_is_red_near_blue_far_and_black_without_depth() {
        let cal = Calibration { focal: Focal::Pixels(500.0), baseline_mm: 100.0, calibrated: true };
        let m = DisparityMap { w: 3, h: 1, d: vec![INVALID, 50.0, 2.5] }; // none, 1 m, 20 m
        let c = colour_map(&m, &cal, 500.0, 20000.0);
        assert_eq!(&c[0..4], &[0, 0, 0, 255]);
        assert!(c[4] == 255 && c[6] == 0, "near is red: {:?}", &c[4..8]);
        assert!(c[8] == 0 && c[10] == 255, "far is blue: {:?}", &c[8..12]);
    }

    #[test]
    fn a_covered_region_in_one_eye_is_not_given_a_depth() {
        let (l, mut r) = Scene::plane(160, 120, 10.0).render();
        for y in 30..90 {
            for x in 40..100 {
                r.px[y * 160 + x] = 0; // a hand over the right lens
            }
        }
        let m = match_pair(&l, &r, &params(32)).unwrap();
        assert!(median_in(&m, 60, 45, 80, 75).1 < 30, "no depth behind a covered patch");
    }

    #[test]
    fn calibration_is_checked_and_a_known_object_sets_the_focal_length() {
        assert!(Calibration { focal: Focal::FovDeg(0.0), ..Calibration::default() }.check().is_err());
        assert!(Calibration { baseline_mm: 0.0, ..Calibration::default() }.check().is_err());
        assert!(Calibration { focal: Focal::Pixels(f32::NAN), ..Calibration::default() }.check().is_err());
        // an object seen at disparity 30 px that is really 1 m away, baseline 60 mm: f = 30 * 1000 / 60 = 500 px
        let c = Calibration::default().from_known_distance(30.0, 1000.0, 640).unwrap();
        assert!(c.calibrated && (c.focal_px(640).unwrap() - 500.0).abs() < 0.01);
        assert!(Calibration::default().from_known_distance(0.2, 1000.0, 640).is_err());
        assert!(Calibration::default().from_known_distance(30.0, 5.0, 640).is_err());
        assert!(match_pair(&Gray::new(10, 10), &Gray::new(11, 10), &MatchParams::default()).is_err());
    }
}
