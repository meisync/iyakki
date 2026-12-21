//! F-CAM-26: stereo depth in plain Rust (std only, no third-party code). Everything here is pure computation on pictures handed in: no
//! camera, file or socket (the core owns those; see `iyakki-core-api::stereo`).
//!
//! * [`disparity`]: block matching (SAD) on a rectified pair, sub-pixel refinement, uniqueness and left-right masking.
//! * [`Calibration`]: focal length (pixels or field of view) and baseline; distance = focal_px * baseline / disparity. Distances are
//!   estimates until the person has calibrated ([`Calibration::note`] says so).
//! * [`marks`]: the median distance inside a box, and blobs of equal distance as boxes.
//! * [`lines`] and [`ground`]: lane and track lines in the left picture, a ground plane from the depth points, and a top-down map.
//!
//! Nothing here claims an accuracy: the tests state what they assert on synthetic pairs; a real camera run is a separate check
//! (KNOWN-ISSUES, "real stereo camera").

pub mod disparity;
pub mod ground;
pub mod lines;
pub mod marks;
pub mod synth;

pub use disparity::{colour_map, match_pair, DisparityMap, MatchParams, INVALID};

/// An 8-bit grey picture, row after row.
#[derive(Clone, Debug, PartialEq)]
pub struct Gray {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl Gray {
    pub fn new(w: usize, h: usize) -> Gray {
        Gray { w, h, px: vec![0; w * h] }
    }
    pub fn at(&self, x: usize, y: usize) -> u8 {
        self.px[y * self.w + x]
    }
}

/// An 8-bit colour picture (red, green, blue per pixel).
#[derive(Clone, Debug, PartialEq)]
pub struct Rgb {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl Rgb {
    pub fn new(w: usize, h: usize) -> Rgb {
        Rgb { w, h, px: vec![0; w * h * 3] }
    }
    pub fn at(&self, x: usize, y: usize) -> [u8; 3] {
        let i = (y * self.w + x) * 3;
        [self.px[i], self.px[i + 1], self.px[i + 2]]
    }
    pub fn set(&mut self, x: usize, y: usize, c: [u8; 3]) {
        let i = (y * self.w + x) * 3;
        self.px[i..i + 3].copy_from_slice(&c);
    }
    /// The grey picture (Rec. 601 weights, integer maths).
    pub fn gray(&self) -> Gray {
        let px = self.px.chunks_exact(3).map(|c| ((c[0] as u32 * 299 + c[1] as u32 * 587 + c[2] as u32 * 114) / 1000) as u8).collect();
        Gray { w: self.w, h: self.h, px }
    }
    /// RGBA bytes (alpha ignored) to RGB.
    pub fn from_rgba(w: usize, h: usize, rgba: &[u8]) -> Result<Rgb, String> {
        if rgba.len() != w * h * 4 || w == 0 || h == 0 {
            return Err("the picture size does not match its bytes".into());
        }
        let mut px = Vec::with_capacity(w * h * 3);
        for c in rgba.chunks_exact(4) {
            px.extend_from_slice(&c[..3]);
        }
        Ok(Rgb { w, h, px })
    }
}

/// The plain default: a 70 degree field of view across each eye and a 60 mm baseline (a common size for a small USB stereo camera). Only
/// a starting point: until [`Calibration::calibrated`] is true every distance is an estimate.
pub const DEFAULT_FOV_DEG: f32 = 70.0;
pub const DEFAULT_BASELINE_MM: f32 = 60.0;
/// A disparity error (pixels) the reliability figure assumes for a clean, textured match (the tests show what block matching reaches on
/// synthetic pairs; a real camera may be worse).
pub const ASSUMED_DISPARITY_ERROR_PX: f32 = 0.5;

/// The focal length of one eye.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Focal {
    /// Pixels at the width of the eye's picture.
    Pixels(f32),
    /// Horizontal field of view in degrees (the focal length follows from the picture width).
    FovDeg(f32),
}

/// What turns a disparity into a distance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Calibration {
    pub focal: Focal,
    pub baseline_mm: f32,
    /// The person set or measured the values; false: the plain default.
    pub calibrated: bool,
}

impl Default for Calibration {
    fn default() -> Calibration {
        Calibration { focal: Focal::FovDeg(DEFAULT_FOV_DEG), baseline_mm: DEFAULT_BASELINE_MM, calibrated: false }
    }
}

impl Calibration {
    /// The focal length in pixels for an eye `width` pixels wide; refuses what cannot be a camera.
    pub fn focal_px(&self, width: usize) -> Result<f32, String> {
        let f = match self.focal {
            Focal::Pixels(p) => p,
            Focal::FovDeg(d) => {
                if !(d.is_finite() && d > 1.0 && d < 179.0) {
                    return Err("a field of view is between 1 and 179 degrees".into());
                }
                (width as f32 / 2.0) / (d.to_radians() / 2.0).tan()
            }
        };
        if !(f.is_finite() && f > 0.0) {
            return Err("a focal length is more than zero pixels".into());
        }
        Ok(f)
    }
    pub fn check(&self) -> Result<(), String> {
        self.focal_px(640)?;
        if !(self.baseline_mm.is_finite() && self.baseline_mm >= 1.0 && self.baseline_mm <= 2000.0) {
            return Err("a baseline (the distance between the two lenses) is 1 to 2000 mm".into());
        }
        Ok(())
    }
    /// `f * B / d` in millimetres; None for a disparity that is not above zero.
    pub fn distance_mm(&self, disparity_px: f32, width: usize) -> Option<f32> {
        if !(disparity_px.is_finite() && disparity_px > 0.05) {
            return None;
        }
        Some(self.focal_px(width).ok()? * self.baseline_mm / disparity_px)
    }
    /// The disparity of a distance (the other way round).
    pub fn disparity_px(&self, distance_mm: f32, width: usize) -> Option<f32> {
        if !(distance_mm.is_finite() && distance_mm > 0.0) {
            return None;
        }
        Some(self.focal_px(width).ok()? * self.baseline_mm / distance_mm)
    }
    /// How far off a distance may be from the matching alone: `z^2 / (f * B) * err` (the standard stereo error, linear in the disparity error).
    pub fn error_mm(&self, distance_mm: f32, width: usize) -> f32 {
        match self.focal_px(width) {
            Ok(f) => distance_mm * distance_mm / (f * self.baseline_mm) * ASSUMED_DISPARITY_ERROR_PX,
            Err(_) => f32::INFINITY,
        }
    }
    /// The sentence that goes with every number.
    pub fn note(&self) -> &'static str {
        if self.calibrated {
            "calibrated by the person: the error shown is the matching error only; a wrong focal length or baseline shifts every distance the same way"
        } else {
            "estimate only: the camera is not calibrated yet (a default field of view and baseline are used)"
        }
    }
    /// Calibrate with a known object: the focal length (pixels, at this eye width) that makes a measured disparity read `known_mm`.
    pub fn from_known_distance(&self, measured_disparity_px: f32, known_mm: f32, width: usize) -> Result<Calibration, String> {
        if !(measured_disparity_px.is_finite() && measured_disparity_px > 0.5) {
            return Err("the marked object has no usable depth: mark a textured object (not a plain wall or a window)".into());
        }
        if !(known_mm.is_finite() && known_mm >= 100.0 && known_mm <= 100_000.0) {
            return Err("the known distance is 0.1 to 100 metres".into());
        }
        let _ = width;
        // keep the baseline, solve the focal length: f = d * Z / B
        let f = measured_disparity_px * known_mm / self.baseline_mm;
        let c = Calibration { focal: Focal::Pixels(f), baseline_mm: self.baseline_mm, calibrated: true };
        c.check()?;
        Ok(c)
    }
}
