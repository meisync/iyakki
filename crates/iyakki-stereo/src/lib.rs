//! Stereo camera maths, std only. See docs/development/STEREO-PLAN.md and STEREO-CAMERA-LENOVO.md.
//!
//! * [`frame`]: split a side-by-side frame, rotate, mirror, swap the eyes.
//! * [`rectify`]: apply a calibration, giving eyes whose rows line up.
//! * [`calib`]: find a printed checkerboard and solve both lenses and the pair.
//! * [`session`]: a folder of left and right pictures in, one calibration and a report out (the `stereo-calib` tool).
//! * [`matching`]: block matching and semi-global matching to a disparity map.
//! * [`depth`]: disparity to metres, a point query, a ruler.
#![forbid(unsafe_code)]

pub mod calib;
pub mod depth;
pub mod frame;
pub mod guide;
mod linalg;
/// Pictures rendered from a known camera, for tests (this crate's and the calibration tool's). Not part of the product.
#[cfg(any(test, feature = "synth"))]
#[doc(hidden)]
pub mod synth;
pub mod session;
pub mod matching;
pub mod rectify;

/// A picture: `channels` bytes per pixel (1 = gray, 3 = RGB), rows top to bottom, no padding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub w: usize,
    pub h: usize,
    pub channels: usize,
    pub data: Vec<u8>,
}

impl Image {
    /// A black picture.
    pub fn new(w: usize, h: usize, channels: usize) -> Image {
        Image { w, h, channels, data: vec![0; w * h * channels] }
    }
    /// Wraps a buffer; `None` when its length is not `w * h * channels`.
    pub fn from_vec(w: usize, h: usize, channels: usize, data: Vec<u8>) -> Option<Image> {
        (data.len() == w * h * channels && channels > 0).then_some(Image { w, h, channels, data })
    }
    /// A gray picture from a function of (x, y).
    pub fn gray_from_fn(w: usize, h: usize, mut f: impl FnMut(usize, usize) -> u8) -> Image {
        let mut data = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                data.push(f(x, y));
            }
        }
        Image { w, h, channels: 1, data }
    }
    /// The channel values of one pixel.
    pub fn px(&self, x: usize, y: usize) -> &[u8] {
        let i = (y * self.w + x) * self.channels;
        &self.data[i..i + self.channels]
    }
    /// Gray value of channel 0 (for gray pictures).
    pub fn at(&self, x: usize, y: usize) -> u8 {
        self.data[(y * self.w + x) * self.channels]
    }
}

/// A disparity map in pixels of the left eye; NaN where there is no answer.
#[derive(Clone, Debug)]
pub struct DisparityMap {
    pub w: usize,
    pub h: usize,
    pub data: Vec<f32>,
}

impl DisparityMap {
    pub fn new(w: usize, h: usize) -> DisparityMap {
        DisparityMap { w, h, data: vec![f32::NAN; w * h] }
    }
    pub fn get(&self, x: usize, y: usize) -> f32 {
        self.data[y * self.w + x]
    }
    pub fn valid_count(&self) -> usize {
        self.data.iter().filter(|v| v.is_finite()).count()
    }
}
