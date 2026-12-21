//! From disparity to metres: depth = fx * baseline / disparity, a point query and a ruler.
use crate::rectify::Camera;
use crate::DisparityMap;

/// The rectified pair as the matcher saw it: the shared camera (focal lengths and centre in pixels) and the baseline in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rig {
    pub camera: Camera,
    pub baseline: f64,
}

/// Depth in metres for one disparity; NaN for a disparity of zero or less, or NaN.
pub fn depth_from_disparity(d: f32, fx: f64, baseline: f64) -> f32 {
    if d > 0.0 {
        (fx * baseline / d as f64) as f32
    } else {
        f32::NAN
    }
}

/// Depth of every pixel (NaN where there is no disparity).
pub fn depth_map(m: &DisparityMap, rig: &Rig) -> Vec<f32> {
    m.data.iter().map(|&d| depth_from_disparity(d, rig.camera.fx, rig.baseline)).collect()
}

/// Depth at a pixel as the median over the (2 * radius + 1) square around it; `None` when fewer than a quarter of the window has an answer.
pub fn depth_at(m: &DisparityMap, rig: &Rig, x: usize, y: usize, radius: usize) -> Option<f64> {
    if x >= m.w || y >= m.h {
        return None;
    }
    let (x0, x1) = (x.saturating_sub(radius), (x + radius + 1).min(m.w));
    let (y0, y1) = (y.saturating_sub(radius), (y + radius + 1).min(m.h));
    let mut v: Vec<f32> = Vec::with_capacity((x1 - x0) * (y1 - y0));
    for yy in y0..y1 {
        v.extend(m.data[yy * m.w + x0..yy * m.w + x1].iter().copied().filter(|d| *d > 0.0));
    }
    // a window cut by the border counts against the full window, so a corner needs a quarter of what a middle pixel needs
    let full = (2 * radius + 1) * (2 * radius + 1);
    let cut = (x1 - x0) * (y1 - y0);
    if v.is_empty() || v.len() * 4 < cut.min(full) {
        return None;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    // the median of the disparities: depth is monotonic in it, and with an even count the two middle ones are averaged
    let med = if v.len() % 2 == 1 { v[v.len() / 2] as f64 } else { (v[v.len() / 2 - 1] as f64 + v[v.len() / 2] as f64) / 2.0 };
    Some(rig.camera.fx * rig.baseline / med)
}

/// The point in camera coordinates (metres, x right, y down, z forward) seen at a pixel.
pub fn point_3d(m: &DisparityMap, rig: &Rig, x: usize, y: usize, radius: usize) -> Option<[f64; 3]> {
    let z = depth_at(m, rig, x, y, radius)?;
    let c = &rig.camera;
    Some([(x as f64 - c.cx) * z / c.fx, (y as f64 - c.cy) * z / c.fy, z])
}

/// Straight distance in metres between the two points seen at two pixels (the ruler of the STEREO app).
pub fn ruler(m: &DisparityMap, rig: &Rig, a: (usize, usize), b: (usize, usize), radius: usize) -> Option<f64> {
    let p = point_3d(m, rig, a.0, a.1, radius)?;
    let q = point_3d(m, rig, b.0, b.1, radius)?;
    Some(((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matching::{block_match, BmParams};
    use crate::rectify::Rectifier;
    use crate::synth::*;

    fn rig0() -> Rig {
        Rig { camera: Camera::pinhole(600.0, 600.0, 160.0, 120.0), baseline: 0.12 }
    }

    fn flat_map(w: usize, h: usize, d: f32) -> DisparityMap {
        DisparityMap { w, h, data: vec![d; w * h] }
    }

    #[test]
    fn depth_is_focal_length_times_baseline_over_disparity() {
        assert_eq!(depth_from_disparity(24.0, 600.0, 0.12), 3.0);
        assert!((depth_from_disparity(7.2, 600.0, 0.12) - 10.0).abs() < 1e-5);
        assert!(depth_from_disparity(0.0, 600.0, 0.12).is_nan());
        assert!(depth_from_disparity(-1.0, 600.0, 0.12).is_nan());
        assert!(depth_from_disparity(f32::NAN, 600.0, 0.12).is_nan());
    }

    #[test]
    fn the_depth_map_keeps_the_holes() {
        let mut m = flat_map(4, 2, 12.0);
        m.data[3] = f32::NAN;
        let d = depth_map(&m, &rig0());
        assert!((d[0] - 6.0).abs() < 1e-5);
        assert!(d[3].is_nan());
        assert_eq!(d.len(), 8);
    }

    #[test]
    fn a_point_query_takes_the_median_and_ignores_holes_and_a_stray_value() {
        let mut m = flat_map(20, 20, 12.0);
        m.data[10 * 20 + 10] = 300.0; // a stray value in the middle
        m.data[10 * 20 + 11] = f32::NAN;
        m.data[9 * 20 + 10] = f32::NAN;
        let z = depth_at(&m, &rig0(), 10, 10, 2).unwrap();
        assert!((z - 6.0).abs() < 1e-4, "{z}");
    }

    #[test]
    fn a_window_with_too_few_answers_gives_none() {
        let mut m = DisparityMap::new(20, 20);
        for x in 8..11 {
            m.data[10 * 20 + x] = 12.0; // 3 of 25
        }
        assert_eq!(depth_at(&m, &rig0(), 10, 10, 2), None);
        assert_eq!(depth_at(&DisparityMap::new(20, 20), &rig0(), 5, 5, 1), None);
        // the window is cut at the picture border, not read outside it
        let f = flat_map(20, 20, 12.0);
        assert!(depth_at(&f, &rig0(), 0, 0, 3).is_some());
        assert!(depth_at(&f, &rig0(), 19, 19, 3).is_some());
    }

    #[test]
    fn the_point_is_back_projected_through_the_camera_matrix() {
        let m = flat_map(320, 240, 24.0); // 3 m
        let p = point_3d(&m, &rig0(), 460 - 160, 120, 1).unwrap(); // 300 px right of the centre... (x = 300)
        assert!((p[2] - 3.0).abs() < 1e-5);
        assert!((p[0] - (300.0 - 160.0) * 3.0 / 600.0).abs() < 1e-5);
        assert!(p[1].abs() < 1e-5);
    }

    #[test]
    fn the_ruler_measures_metres_between_two_pixels_on_a_plane() {
        let m = flat_map(320, 240, 24.0); // a plane 3 m away: 100 px are 0.5 m
        let d = ruler(&m, &rig0(), (100, 120), (200, 120), 1).unwrap();
        assert!((d - 0.5).abs() < 1e-5, "{d}");
        let diag = ruler(&m, &rig0(), (100, 100), (200, 180), 1).unwrap();
        assert!((diag - (100f64 * 100.0 + 80.0 * 80.0).sqrt() * 3.0 / 600.0).abs() < 1e-5);
        assert_eq!(ruler(&DisparityMap::new(320, 240), &rig0(), (1, 1), (2, 2), 1), None);
    }

    #[test]
    fn the_ruler_counts_a_difference_in_depth() {
        let mut m = flat_map(320, 240, 24.0); // 3 m
        for y in 0..240 {
            for x in 160..320 {
                m.data[y * 320 + x] = 48.0; // 1.5 m
            }
        }
        let d = ruler(&m, &rig0(), (80, 120), (240, 120), 1).unwrap();
        let expect = ((80.0f64 * 3.0 / 600.0) + (80.0f64 * 1.5 / 600.0)).powi(2) + 1.5f64.powi(2);
        assert!((d - expect.sqrt()).abs() < 1e-4, "{d} vs {}", expect.sqrt());
    }

    /// The whole chain on a picture of a known scene: a plane 2 m away rendered by both cameras, matched, measured.
    #[test]
    fn a_plane_two_metres_away_is_measured_within_three_percent() {
        let cam = Camera::pinhole(300.0, 300.0, 160.0, 120.0);
        let l = render_plane(&cam, &crate::linalg::I3, [0.0; 3], 2.0, 320, 240, texture);
        let r = render_plane(&cam, &crate::linalg::I3, [0.12, 0.0, 0.0], 2.0, 320, 240, texture);
        let m = block_match(&l, &r, &BmParams { max_disp: 40, ..BmParams::default() });
        let rig = Rig { camera: cam, baseline: 0.12 };
        for &(x, y) in &[(100, 80), (160, 120), (250, 200), (60, 150)] {
            let z = depth_at(&m, &rig, x, y, 2).unwrap();
            assert!((z - 2.0).abs() / 2.0 < 0.03, "({x},{y}): {z} m");
        }
        // a 0.5 m ruler: 75 px apart at 300 px per 2 m... 75 px * 2 m / 300 px = 0.5 m
        let d = ruler(&m, &rig, (100, 120), (175, 120), 2).unwrap();
        assert!((d - 0.5).abs() / 0.5 < 0.03, "{d}");
    }

    #[test]
    fn the_same_plane_seen_by_turned_cameras_is_rectified_matched_and_measured() {
        let (calib, ql, qr) = rig([0.02, -0.04, 0.03], -0.1, 0.0);
        let c = calib.left;
        let l = render_plane(&c, &ql, [0.0; 3], 2.0, 320, 240, texture);
        let r = render_plane(&c, &qr, [0.12, 0.0, 0.0], 2.0, 320, 240, texture);
        let rect = Rectifier::new(&calib).unwrap();
        let (l2, r2) = rect.rectify(&l, &r);
        let m = block_match(&l2, &r2, &BmParams { max_disp: 40, ..BmParams::default() });
        let rig = Rig { camera: rect.camera, baseline: rect.baseline };
        let z = depth_at(&m, &rig, 160, 120, 3).unwrap();
        assert!((z - 2.0).abs() / 2.0 < 0.03, "{z} m");
    }
}
