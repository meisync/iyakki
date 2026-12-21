//! Marking: the distance inside a box the person drew, and blobs of equal distance found by themselves.

use crate::disparity::DisparityMap;
use crate::Calibration;

/// A box as fractions of the picture (left, top, right, bottom), each 0.0 to 1.0.
pub type FBox = [f32; 4];

#[derive(Clone, Debug, PartialEq)]
pub struct BoxReading {
    pub distance_mm: f32,
    /// The matching error alone at this distance ([`Calibration::error_mm`]); see [`Calibration::note`] for the rest.
    pub plus_minus_mm: f32,
    /// Share of the box's pixels that had a disparity at all (0 to 100).
    pub valid_pct: u8,
    /// The middle half of the box's distances, nearest to farthest: a wide spread means the box holds more than one thing.
    pub spread_mm: (f32, f32),
    pub median_disparity_px: f32,
}

/// The least share of a box that must have depth before a median is given (a box of mostly unmatched pixels is refused in words).
pub const MIN_VALID_PCT: u8 = 15;

pub fn check_box(b: &FBox) -> Result<(), String> {
    if !b.iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= 1.0) || b[2] <= b[0] || b[3] <= b[1] {
        return Err("a box is left, top, right, bottom as fractions of the picture, with right and bottom beyond left and top".into());
    }
    Ok(())
}

fn px_box(m: &DisparityMap, b: &FBox) -> (usize, usize, usize, usize) {
    let x0 = (b[0] * m.w as f32).floor() as usize;
    let y0 = (b[1] * m.h as f32).floor() as usize;
    let x1 = (((b[2] * m.w as f32).ceil() as usize).max(x0 + 1)).min(m.w);
    let y1 = (((b[3] * m.h as f32).ceil() as usize).max(y0 + 1)).min(m.h);
    (x0, y0, x1, y1)
}

/// The median distance inside a box.
pub fn read_box(m: &DisparityMap, cal: &Calibration, b: &FBox) -> Result<BoxReading, String> {
    check_box(b)?;
    let (x0, y0, x1, y1) = px_box(m, b);
    let mut v: Vec<f32> = Vec::new();
    for y in y0..y1 {
        for x in x0..x1 {
            let d = m.at(x, y);
            if d > 0.05 {
                v.push(d);
            }
        }
    }
    let total = (x1 - x0) * (y1 - y0);
    let pct = (v.len() * 100 / total.max(1)) as u8;
    if v.is_empty() || pct < MIN_VALID_PCT {
        return Err(format!("only {pct} percent of the marked box has depth: mark a textured object (a plain wall, a window or a shiny surface cannot be matched), or move closer"));
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let med = v[v.len() / 2];
    let z = cal.distance_mm(med, m.w).ok_or("the median disparity gives no distance")?;
    // nearest = largest disparity
    let q3 = v[(v.len() * 3 / 4).min(v.len() - 1)];
    let q1 = v[v.len() / 4];
    Ok(BoxReading {
        distance_mm: z,
        plus_minus_mm: cal.error_mm(z, m.w),
        valid_pct: pct,
        spread_mm: (cal.distance_mm(q3, m.w).unwrap_or(z), cal.distance_mm(q1, m.w).unwrap_or(z)),
        median_disparity_px: med,
    })
}

#[derive(Clone, Copy, Debug)]
pub struct BlobParams {
    /// Neighbouring pixels belong together when their disparities differ by at most this many pixels.
    pub tol_px: f32,
    /// Smallest blob in pixels.
    pub min_area_px: usize,
    /// Ignore blobs farther than this (0: no limit).
    pub max_distance_mm: f32,
}

impl Default for BlobParams {
    fn default() -> BlobParams {
        BlobParams { tol_px: 0.8, min_area_px: 400, max_distance_mm: 0.0 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Blob {
    pub bbox: FBox,
    pub distance_mm: f32,
    pub plus_minus_mm: f32,
    pub area_px: usize,
}

/// Blobs of equal distance (4-connected, neighbours within `tol_px`), nearest first. A slanted surface stays one blob while its steps are
/// small; the ground in front of the camera is therefore one blob and a box standing on it is its own.
pub fn blobs(m: &DisparityMap, cal: &Calibration, p: &BlobParams) -> Vec<Blob> {
    let (w, h) = (m.w, m.h);
    let mut seen = vec![false; w * h];
    let mut out = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    for s in 0..w * h {
        if seen[s] || m.d[s] <= 0.05 {
            continue;
        }
        seen[s] = true;
        stack.clear();
        stack.push(s);
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0usize, 0usize);
        let mut ds: Vec<f32> = Vec::new();
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            x0 = x0.min(x);
            x1 = x1.max(x);
            y0 = y0.min(y);
            y1 = y1.max(y);
            ds.push(m.d[i]);
            let push = |j: usize, seen: &mut Vec<bool>, stack: &mut Vec<usize>| {
                if !seen[j] && m.d[j] > 0.05 && (m.d[j] - m.d[i]).abs() <= p.tol_px {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 {
                push(i - 1, &mut seen, &mut stack);
            }
            if x + 1 < w {
                push(i + 1, &mut seen, &mut stack);
            }
            if y > 0 {
                push(i - w, &mut seen, &mut stack);
            }
            if y + 1 < h {
                push(i + w, &mut seen, &mut stack);
            }
        }
        if ds.len() < p.min_area_px {
            continue;
        }
        ds.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let Some(z) = cal.distance_mm(ds[ds.len() / 2], w) else { continue };
        if p.max_distance_mm > 0.0 && z > p.max_distance_mm {
            continue;
        }
        out.push(Blob {
            bbox: [x0 as f32 / w as f32, y0 as f32 / h as f32, (x1 + 1) as f32 / w as f32, (y1 + 1) as f32 / h as f32],
            distance_mm: z,
            plus_minus_mm: cal.error_mm(z, w),
            area_px: ds.len(),
        });
    }
    out.sort_by(|a, b| a.distance_mm.partial_cmp(&b.distance_mm).unwrap());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disparity::{match_pair, MatchParams};
    use crate::synth::Scene;

    fn two_boxes() -> (DisparityMap, Calibration) {
        // 200 x 140, focal 500 px, baseline 100 mm: disparity 25 = 2000 mm, 10 = 5000 mm, 5 = 10000 mm
        let cal = Calibration { focal: crate::Focal::Pixels(500.0), baseline_mm: 100.0, calibrated: true };
        let (l, r) = Scene::plane(200, 140, 5.0).with_rect(30, 30, 90, 100, 25.0).with_rect(120, 40, 180, 110, 10.0).render();
        (match_pair(&l, &r, &MatchParams { max_disp: 40, ..MatchParams::default() }).unwrap(), cal)
    }

    #[test]
    fn a_marked_box_gives_the_median_distance_of_what_is_inside_within_two_percent() {
        let (m, cal) = two_boxes();
        let near = read_box(&m, &cal, &[0.2, 0.3, 0.4, 0.65]).unwrap();
        assert!((near.distance_mm - 2000.0).abs() < 40.0, "{}", near.distance_mm);
        assert!(near.valid_pct > 80 && near.plus_minus_mm > 0.0);
        let far = read_box(&m, &cal, &[0.65, 0.35, 0.85, 0.7]).unwrap();
        assert!((far.distance_mm - 5000.0).abs() < 100.0, "{}", far.distance_mm);
        assert!(far.plus_minus_mm > near.plus_minus_mm, "a far object is less certain");
        // a box over both things has a wide spread and says so
        let both = read_box(&m, &cal, &[0.1, 0.3, 0.9, 0.7]).unwrap();
        assert!(both.spread_mm.0 < both.spread_mm.1);
    }

    #[test]
    fn a_box_with_no_depth_or_a_bad_box_is_refused_in_words() {
        let (m, cal) = two_boxes();
        assert!(read_box(&m, &cal, &[0.0, 0.0, 0.02, 0.02]).unwrap_err().contains("percent of the marked box"));
        assert!(read_box(&m, &cal, &[0.5, 0.5, 0.4, 0.9]).is_err());
        assert!(read_box(&m, &cal, &[0.0, 0.0, 1.5, 0.9]).is_err());
        assert!(read_box(&m, &cal, &[f32::NAN, 0.0, 0.5, 0.9]).is_err());
    }

    #[test]
    fn blobs_are_the_two_boxes_and_the_wall_nearest_first_each_with_its_distance() {
        let (m, cal) = two_boxes();
        let b = blobs(&m, &cal, &BlobParams::default());
        assert!(b.len() >= 3, "{b:?}");
        assert!((b[0].distance_mm - 2000.0).abs() < 60.0, "nearest blob {:?}", b[0]);
        assert!((b[1].distance_mm - 5000.0).abs() < 150.0, "{:?}", b[1]);
        // the near box covers x 30..90 of 200
        assert!((b[0].bbox[0] - 0.15).abs() < 0.05 && (b[0].bbox[2] - 0.45).abs() < 0.05, "{:?}", b[0].bbox);
        assert!(b.windows(2).all(|w| w[0].distance_mm <= w[1].distance_mm));
        let only_near = blobs(&m, &cal, &BlobParams { max_distance_mm: 3000.0, ..BlobParams::default() });
        assert_eq!(only_near.len(), 1);
    }

    #[test]
    fn nothing_found_is_an_empty_list() {
        let cal = Calibration::default();
        let m = DisparityMap { w: 50, h: 50, d: vec![crate::INVALID; 2500] };
        assert!(blobs(&m, &cal, &BlobParams::default()).is_empty());
    }
}
