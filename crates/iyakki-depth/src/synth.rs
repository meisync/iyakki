//! Synthetic stereo pairs for tests and for the fake core: exact by construction (a rectified pair whose true disparity is known), no
//! camera. Pictures are deterministic (a hash, no random number generator).

use crate::{Gray, Rgb};

fn hash(seed: u32, x: i32, y: i32) -> u32 {
    let mut h = seed.wrapping_mul(0x9E37_79B1) ^ (x as u32).wrapping_mul(0x85EB_CA6B) ^ (y as u32).wrapping_mul(0xC2B2_AE35);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

/// A texture value 20..235 at a real-valued x (linear between whole pixels), so a fractional shift is exact.
fn tex(seed: u32, x: f32, y: i32) -> f32 {
    let x0 = x.floor();
    let t = x - x0;
    let a = (hash(seed, x0 as i32, y) % 216) as f32 + 20.0;
    let b = (hash(seed, x0 as i32 + 1, y) % 216) as f32 + 20.0;
    a + (b - a) * t
}

/// A flat rectangle at a known disparity (pixels, left picture coordinates; right edges exclusive).
#[derive(Clone, Debug)]
pub struct Rect {
    pub x0: usize,
    pub y0: usize,
    pub x1: usize,
    pub y1: usize,
    pub disparity: f32,
    pub seed: u32,
}

/// A background plane at one disparity with rectangles in front of it (painted in order, later ones nearer).
#[derive(Clone, Debug)]
pub struct Scene {
    pub w: usize,
    pub h: usize,
    pub background: f32,
    pub rects: Vec<Rect>,
}

impl Scene {
    pub fn plane(w: usize, h: usize, disparity: f32) -> Scene {
        Scene { w, h, background: disparity, rects: Vec::new() }
    }
    pub fn with_rect(mut self, x0: usize, y0: usize, x1: usize, y1: usize, disparity: f32) -> Scene {
        let seed = 100 + self.rects.len() as u32;
        self.rects.push(Rect { x0, y0, x1, y1, disparity, seed });
        self
    }
    /// The left and right pictures.
    pub fn render(&self) -> (Gray, Gray) {
        let (w, h) = (self.w, self.h);
        let mut l = Gray::new(w, h);
        let mut r = Gray::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let mut v = tex(1, x as f32, y as i32);
                for q in &self.rects {
                    if x >= q.x0 && x < q.x1 && y >= q.y0 && y < q.y1 {
                        v = tex(q.seed, x as f32, y as i32);
                    }
                }
                l.px[y * w + x] = v.round() as u8;
                // right pixel x sees the left picture at x + d
                let mut rv = tex(1, x as f32 + self.background, y as i32);
                for q in &self.rects {
                    let xl = x as f32 + q.disparity;
                    if xl >= q.x0 as f32 && xl < q.x1 as f32 && y >= q.y0 && y < q.y1 {
                        rv = tex(q.seed, xl, y as i32);
                    }
                }
                r.px[y * w + x] = rv.round() as u8;
            }
        }
        (l, r)
    }
}

/// Add up to `amp` grey levels of deterministic noise either way.
pub fn add_noise(g: &mut Gray, amp: u8, seed: u32) {
    for (i, p) in g.px.iter_mut().enumerate() {
        let n = (hash(seed, i as i32, 7) % (2 * amp as u32 + 1)) as i32 - amp as i32;
        *p = (*p as i32 + n).clamp(0, 255) as u8;
    }
}

/// One painted line on the ground: lateral position `x0_m` (right of the camera is positive) at 0 m ahead, bending by `bend` (X = x0 + bend * Z^2),
/// `width_m` wide, optionally dashed (`dash` = painted metres, gap metres), in a colour.
#[derive(Clone, Debug)]
pub struct RoadLine {
    pub x0_m: f32,
    pub bend: f32,
    pub width_m: f32,
    pub dash: Option<(f32, f32)>,
    pub colour: [u8; 3],
    /// Paint only up to this distance ahead (a line that ends); None: all the way.
    pub until_m: Option<f32>,
}

impl RoadLine {
    pub fn white(x0_m: f32) -> RoadLine {
        RoadLine { x0_m, bend: 0.0, width_m: 0.15, dash: None, colour: [235, 235, 235], until_m: None }
    }
    pub fn yellow(x0_m: f32) -> RoadLine {
        RoadLine { x0_m, bend: 0.0, width_m: 0.15, dash: None, colour: [230, 190, 40], until_m: None }
    }
    pub fn dashed(mut self, on: f32, off: f32) -> RoadLine {
        self.dash = Some((on, off));
        self
    }
    pub fn bent(mut self, bend: f32) -> RoadLine {
        self.bend = bend;
        self
    }
    pub fn until(mut self, z: f32) -> RoadLine {
        self.until_m = Some(z);
        self
    }
}

/// A flat road seen by a camera `cam_h_m` above it, looking along it (no tilt), principal point in the middle of the picture.
#[derive(Clone, Debug)]
pub struct Road {
    pub w: usize,
    pub h: usize,
    pub focal_px: f32,
    pub baseline_m: f32,
    pub cam_h_m: f32,
    pub lines: Vec<RoadLine>,
}

impl Road {
    pub fn new(lines: Vec<RoadLine>) -> Road {
        Road { w: 640, h: 480, focal_px: 600.0, baseline_m: 0.12, cam_h_m: 1.0, lines }
    }
    fn colour_at(&self, x: f32, z: f32) -> [u8; 3] {
        for l in &self.lines {
            if let Some(u) = l.until_m {
                if z > u {
                    continue;
                }
            }
            let cx = l.x0_m + l.bend * z * z;
            if (x - cx).abs() <= l.width_m / 2.0 {
                let painted = match l.dash {
                    None => true,
                    Some((on, off)) => (z % (on + off)) < on,
                };
                if painted {
                    return l.colour;
                }
            }
        }
        // asphalt: 6 cm cells of grey 60..120
        let g = 60 + hash(9, (x / 0.06).floor() as i32, (z / 0.06).floor() as i32) % 60;
        [g as u8, g as u8, g as u8]
    }
    fn eye(&self, eye_offset_m: f32) -> Rgb {
        let mut img = Rgb::new(self.w, self.h);
        let (cx, cy) = (self.w as f32 / 2.0, self.h as f32 / 2.0);
        for v in 0..self.h {
            for u in 0..self.w {
                let dv = v as f32 + 0.5 - cy;
                let c = if dv < 3.0 {
                    [180, 190, 205] // sky: plain
                } else {
                    let z = self.focal_px * self.cam_h_m / dv;
                    let x = (u as f32 + 0.5 - cx) * z / self.focal_px + eye_offset_m;
                    self.colour_at(x, z)
                };
                img.set(u, v, c);
            }
        }
        img
    }
    /// The left and right pictures (the right eye is `baseline_m` to the right).
    pub fn render(&self) -> (Rgb, Rgb) {
        // the right eye sees world X relative to its own position: X_world = X_eye + baseline
        (self.eye(0.0), self.eye(self.baseline_m))
    }
}
