//! The ground under the camera: a plane fitted to the depth points, the lines put on it, and a top-down map in metres (x to the right of
//! the camera, z ahead). Estimates only until the camera is calibrated, and only where the plane is in view.

use crate::disparity::DisparityMap;
use crate::lines::{Line, Paint};
use crate::Calibration;

/// The ground as `Y = height + slope_x X + slope_z Z` in camera coordinates (X right, Y down, Z ahead, metres).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane {
    pub height_m: f32,
    pub slope_x: f32,
    pub slope_z: f32,
    pub inliers: usize,
    pub candidates: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct GroundParams {
    pub iters: usize,
    /// A point is on the ground when it is within `tol_m + tol_per_m * Z` of the plane.
    pub tol_m: f32,
    pub tol_per_m: f32,
    pub max_z_m: f32,
    /// The plane must hold at least this share of the candidate points, else there is no ground in view.
    pub min_inliers_pct: usize,
    /// Only the picture below this row fraction is searched (the ground is in the lower part).
    pub from_row_frac: f32,
}

impl Default for GroundParams {
    fn default() -> GroundParams {
        GroundParams { iters: 300, tol_m: 0.06, tol_per_m: 0.012, max_z_m: 20.0, min_inliers_pct: 40, from_row_frac: 0.55 }
    }
}

fn solve3(mut a: [[f64; 4]; 3]) -> Option<[f64; 3]> {
    for c in 0..3 {
        let p = (c..3).max_by(|x, y| a[*x][c].abs().partial_cmp(&a[*y][c].abs()).unwrap())?;
        if a[p][c].abs() < 1e-9 {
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

fn lsq(pts: &[[f32; 3]]) -> Option<[f64; 3]> {
    let mut m = [[0f64; 4]; 3];
    for p in pts {
        let b = [1.0, p[0] as f64, p[2] as f64];
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += b[i] * b[j];
            }
            m[i][3] += b[i] * p[1] as f64;
        }
    }
    solve3(m)
}

/// Fit the ground plane to the depth points of the lower picture (RANSAC, then least squares on the inliers).
pub fn fit_plane(m: &DisparityMap, cal: &Calibration, p: &GroundParams) -> Result<Plane, String> {
    let f = cal.focal_px(m.w)?;
    let (cx, cy) = (m.w as f32 / 2.0, m.h as f32 / 2.0);
    let first = (m.h as f32 * p.from_row_frac) as usize;
    let mut pts: Vec<[f32; 3]> = Vec::new();
    for y in first..m.h {
        for x in 0..m.w {
            let d = m.d[y * m.w + x];
            if let Some(zmm) = cal.distance_mm(d, m.w) {
                let z = zmm / 1000.0;
                if z <= p.max_z_m {
                    pts.push([(x as f32 + 0.5 - cx) * z / f, (y as f32 + 0.5 - cy) * z / f, z]);
                }
            }
        }
    }
    if pts.len() > 4000 {
        let s = pts.len().div_ceil(4000);
        pts = pts.into_iter().enumerate().filter(|(i, _)| i % s == 0).map(|(_, v)| v).collect();
    }
    if pts.len() < 50 {
        return Err("there is too little depth in the lower picture to find the ground".into());
    }
    let near = |c: &[f64; 3], q: &[f32; 3]| ((c[0] + c[1] * q[0] as f64 + c[2] * q[2] as f64) as f32 - q[1]).abs() <= p.tol_m + p.tol_per_m * q[2];
    let mut s: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut rnd = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        s as usize
    };
    let mut best: (usize, [f64; 3]) = (0, [0.0; 3]);
    for _ in 0..p.iters {
        let tri = [pts[rnd() % pts.len()], pts[rnd() % pts.len()], pts[rnd() % pts.len()]];
        let Some(c) = lsq(&tri) else { continue };
        if c[0] < 0.0 || c[1].abs() > 0.5 || c[2].abs() > 0.5 {
            continue; // the ground is below the camera and not a wall
        }
        let n = pts.iter().filter(|q| near(&c, q)).count();
        if n > best.0 {
            best = (n, c);
        }
    }
    if best.0 == 0 {
        return Err("no ground plane was found in view".into());
    }
    let mut c = best.1;
    for _ in 0..2 {
        let inl: Vec<[f32; 3]> = pts.iter().copied().filter(|q| near(&c, q)).collect();
        if let Some(n) = lsq(&inl) {
            c = n;
        }
    }
    let inliers = pts.iter().filter(|q| near(&c, q)).count();
    if inliers * 100 < pts.len() * p.min_inliers_pct {
        return Err(format!("no ground plane was found in view (the best plane holds {} percent of the depth points)", inliers * 100 / pts.len()));
    }
    if !(c[0] > 0.05 && c[0] < 5.0) {
        return Err(format!("no ground plane was found in view (the best plane is {:.2} m below the camera, which is not a floor or a road)", c[0]));
    }
    Ok(Plane { height_m: c[0] as f32, slope_x: c[1] as f32, slope_z: c[2] as f32, inliers, candidates: pts.len() })
}

impl Plane {
    /// Where the ray through picture point (u, v) meets the ground: (x, z) in metres, or None (above the horizon, or beyond `max_z`).
    pub fn ground_point(&self, u: f32, v: f32, w: usize, h: usize, focal_px: f32, max_z: f32) -> Option<(f32, f32)> {
        let dx = (u - w as f32 / 2.0) / focal_px;
        let dy = (v - h as f32 / 2.0) / focal_px;
        let den = dy - self.slope_x * dx - self.slope_z;
        if den <= 1e-6 {
            return None;
        }
        let z = self.height_m / den;
        if !(z > 0.2 && z <= max_z) {
            return None;
        }
        Some((dx * z, z))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MapLine {
    /// (x right, z ahead) in metres, nearest first.
    pub points: Vec<(f32, f32)>,
    pub confidence: f32,
    pub dashed: bool,
    pub paint: Paint,
    /// Where the line is nearest and where it ends in view, metres ahead.
    pub start_z_m: f32,
    pub end_z_m: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lane {
    pub left_x_m: f32,
    pub right_x_m: f32,
    pub width_m: f32,
    /// Positive: the camera is to the right of the lane's centre.
    pub camera_offset_m: f32,
    /// The distance ahead at which the two lines were compared.
    pub at_z_m: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GroundMap {
    pub plane: Plane,
    pub lines: Vec<MapLine>,
    /// Both a line to the left and a line to the right: the lane between them.
    pub lane: Option<Lane>,
    /// Lateral position of the nearest line on each side at `lane.at_z`/the comparison distance; None: no such line in view.
    pub nearest_left_m: Option<f32>,
    pub nearest_right_m: Option<f32>,
    pub note: String,
}

fn x_at(l: &MapLine, z: f32) -> Option<f32> {
    if z < l.start_z_m - 1e-3 || z > l.end_z_m + 1e-3 {
        return None;
    }
    for w in l.points.windows(2) {
        let (a, b) = (w[0], w[1]);
        if z >= a.1.min(b.1) && z <= a.1.max(b.1) && (b.1 - a.1).abs() > 1e-6 {
            return Some(a.0 + (b.0 - a.0) * (z - a.1) / (b.1 - a.1));
        }
    }
    None
}

/// Put the picture's lines on the ground plane and read the lane.
pub fn ground_map(plane: &Plane, lines: &[Line], cal: &Calibration, w: usize, h: usize, max_z_m: f32) -> Result<GroundMap, String> {
    let f = cal.focal_px(w)?;
    let mut out: Vec<MapLine> = Vec::new();
    for l in lines {
        let mut pts: Vec<(f32, f32)> = l.points.iter().filter_map(|(u, v)| plane.ground_point(*u, *v, w, h, f, max_z_m)).collect();
        if pts.len() < 2 {
            continue;
        }
        pts.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
        out.push(MapLine { start_z_m: pts[0].1, end_z_m: pts[pts.len() - 1].1, points: pts, confidence: l.confidence, dashed: l.dashed, paint: l.paint });
    }
    let mut map = GroundMap { plane: *plane, lines: out, lane: None, nearest_left_m: None, nearest_right_m: None, note: cal.note().to_string() };
    if map.lines.is_empty() {
        map.note = format!("no lines found on the ground; {}", cal.note());
        return Ok(map);
    }
    let z_ref = map.lines.iter().map(|l| l.start_z_m).fold(0.0f32, f32::max);
    let xs: Vec<f32> = map.lines.iter().filter_map(|l| x_at(l, z_ref)).collect();
    map.nearest_left_m = xs.iter().copied().filter(|x| *x < 0.0).fold(None, |a: Option<f32>, x| Some(a.map_or(x, |b| b.max(x))));
    map.nearest_right_m = xs.iter().copied().filter(|x| *x >= 0.0).fold(None, |a: Option<f32>, x| Some(a.map_or(x, |b| b.min(x))));
    match (map.nearest_left_m, map.nearest_right_m) {
        (Some(a), Some(b)) => {
            map.lane = Some(Lane { left_x_m: a, right_x_m: b, width_m: b - a, camera_offset_m: -(a + b) / 2.0, at_z_m: z_ref });
        }
        _ => map.note = format!("only one side has a line, so there is no lane centre; {}", cal.note()),
    }
    Ok(map)
}

/// Where a marked box is on the map: x right of the camera, z ahead (metres), from the box's middle column and its distance.
pub fn object_position(bbox: &[f32; 4], distance_mm: f32, cal: &Calibration, w: usize) -> Result<(f32, f32), String> {
    let f = cal.focal_px(w)?;
    let z = distance_mm / 1000.0;
    let u = (bbox[0] + bbox[2]) / 2.0 * w as f32;
    Ok(((u - w as f32 / 2.0) * z / f, z))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disparity::{match_pair, MatchParams};
    use crate::lines::{find_lines, LineParams};
    use crate::synth::{Road, RoadLine};
    use crate::Focal;

    fn cal() -> Calibration {
        Calibration { focal: Focal::Pixels(300.0), baseline_mm: 120.0, calibrated: true }
    }

    fn pipeline(lines: Vec<RoadLine>) -> (Plane, GroundMap) {
        let (l, r) = Road { w: 320, h: 240, focal_px: 300.0, baseline_m: 0.12, cam_h_m: 1.0, lines }.render();
        let c = cal();
        let p = MatchParams::for_range(&c, 320, 2500.0, 20000.0).unwrap();
        let m = match_pair(&l.gray(), &r.gray(), &p).unwrap();
        let plane = fit_plane(&m, &c, &GroundParams::default()).unwrap();
        let found = find_lines(&l, &LineParams::default());
        let map = ground_map(&plane, &found, &c, 320, 240, 20.0).unwrap();
        (plane, map)
    }

    #[test]
    fn the_ground_plane_is_found_with_the_camera_height_within_ten_centimetres() {
        let (plane, _) = pipeline(vec![RoadLine::white(-1.8), RoadLine::white(1.8)]);
        assert!((plane.height_m - 1.0).abs() < 0.1, "{plane:?}");
        assert!(plane.slope_x.abs() < 0.05 && plane.slope_z.abs() < 0.05, "{plane:?}");
        assert!(plane.inliers * 2 > plane.candidates);
    }

    #[test]
    fn a_straight_lane_gives_its_width_and_the_cameras_offset_within_thirty_centimetres() {
        // lines at -1.2 and +2.3: 3.5 m apart, centre at +0.55, so the camera is 0.55 m LEFT of the centre (offset -0.55)
        let (_, map) = pipeline(vec![RoadLine::white(-1.2), RoadLine::white(2.3)]);
        let lane = map.lane.expect("a lane");
        assert!((lane.width_m - 3.5).abs() < 0.3, "{lane:?}");
        assert!((lane.camera_offset_m + 0.55).abs() < 0.3, "{lane:?}");
        assert_eq!(map.lines.len(), 2);
        assert!(map.note.contains("calibrated"), "{}", map.note);
        // and a line's far end is on the map as a distance
        assert!(map.lines.iter().all(|l| l.end_z_m > 8.0 && l.start_z_m < 5.0), "{:?}", map.lines.iter().map(|l| (l.start_z_m, l.end_z_m)).collect::<Vec<_>>());
    }

    #[test]
    fn a_bending_lane_bends_on_the_map_the_right_way() {
        let (_, map) = pipeline(vec![RoadLine::white(-1.5).bent(0.004), RoadLine::white(1.5).bent(0.004)]);
        assert_eq!(map.lines.len(), 2);
        for l in &map.lines {
            let near = l.points[0];
            let far = *l.points.last().unwrap();
            assert!(far.0 - near.0 > 0.35, "the line moves right with distance: {near:?} -> {far:?}");
        }
    }

    #[test]
    fn one_edge_only_has_no_lane_and_says_so_and_no_lines_gives_an_empty_map() {
        let (_, one) = pipeline(vec![RoadLine::white(1.4)]);
        assert!(one.lane.is_none() && one.nearest_right_m.is_some() && one.nearest_left_m.is_none());
        assert!((one.nearest_right_m.unwrap() - 1.4).abs() < 0.25, "{:?}", one.nearest_right_m);
        assert!(one.note.contains("only one side"));
        let (_, none) = pipeline(vec![]);
        assert!(none.lines.is_empty() && none.lane.is_none() && none.note.contains("no lines found"));
    }

    #[test]
    fn without_ground_in_view_no_plane_is_claimed() {
        // a fronto-parallel wall, not a road
        let (l, r) = crate::synth::Scene::plane(320, 240, 20.0).render();
        let c = cal();
        let m = match_pair(&l, &r, &MatchParams { max_disp: 40, ..MatchParams::default() }).unwrap();
        assert!(fit_plane(&m, &c, &GroundParams::default()).is_err());
    }

    #[test]
    fn an_object_is_placed_by_its_distance_and_its_column() {
        let (x, z) = object_position(&[0.75, 0.4, 0.85, 0.6], 4000.0, &cal(), 320).unwrap();
        // middle column 0.8 * 320 = 256: 96 px right of centre, 4 m ahead, f = 300: x = 96 * 4 / 300 = 1.28
        assert!((x - 1.28).abs() < 0.01 && (z - 4.0).abs() < 1e-4);
    }
}
