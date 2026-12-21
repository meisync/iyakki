//! Splitting the side-by-side frame and turning the eyes the right way up.
use crate::Image;

/// Why a frame cannot be split.
#[derive(Debug, PartialEq, Eq)]
pub enum FrameError {
    /// The width is odd or zero: there is no middle column.
    OddWidth(usize),
}

/// Clockwise turn of a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rotation {
    R0,
    R90,
    R180,
    R270,
}

impl Rotation {
    /// 0, 90, 180, 270 (also negative and above 360); `None` for any other angle.
    pub fn from_degrees(d: i32) -> Option<Rotation> {
        match d.rem_euclid(360) {
            0 => Some(Rotation::R0),
            90 => Some(Rotation::R90),
            180 => Some(Rotation::R180),
            270 => Some(Rotation::R270),
            _ => None,
        }
    }
}

/// What the person can flip for one camera (F-STEREO-01): swap the eyes, turn each eye, mirror each eye.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EyeSettings {
    pub swap_eyes: bool,
    pub rotate: Rotation,
    pub mirror: bool,
}

/// The left half and the right half of a frame.
pub fn split_side_by_side(frame: &Image) -> Result<(Image, Image), FrameError> {
    if frame.w == 0 || !frame.w.is_multiple_of(2) {
        return Err(FrameError::OddWidth(frame.w));
    }
    let half = frame.w / 2;
    let row = half * frame.channels;
    let mut l = Vec::with_capacity(row * frame.h);
    let mut r = Vec::with_capacity(row * frame.h);
    for line in frame.data.chunks_exact(row * 2) {
        l.extend_from_slice(&line[..row]);
        r.extend_from_slice(&line[row..]);
    }
    let mk = |data| Image { w: half, h: frame.h, channels: frame.channels, data };
    Ok((mk(l), mk(r)))
}

/// Turns a picture clockwise.
pub fn rotate(img: &Image, by: Rotation) -> Image {
    let (w, h, c) = (img.w, img.h, img.channels);
    let (nw, nh) = match by {
        Rotation::R0 | Rotation::R180 => (w, h),
        Rotation::R90 | Rotation::R270 => (h, w),
    };
    let mut out = Image::new(nw, nh, c);
    for y in 0..nh {
        for x in 0..nw {
            let (sx, sy) = match by {
                Rotation::R0 => (x, y),
                Rotation::R90 => (y, h - 1 - x),
                Rotation::R180 => (w - 1 - x, h - 1 - y),
                Rotation::R270 => (w - 1 - y, x),
            };
            let si = (sy * w + sx) * c;
            let di = (y * nw + x) * c;
            out.data[di..di + c].copy_from_slice(&img.data[si..si + c]);
        }
    }
    out
}

/// Mirror left to right.
pub fn flip_horizontal(img: &Image) -> Image {
    let c = img.channels;
    let mut out = img.clone();
    for (dst, src) in out.data.chunks_exact_mut(img.w * c).zip(img.data.chunks_exact(img.w * c)) {
        for (d, s) in dst.chunks_exact_mut(c).zip(src.chunks_exact(c).rev()) {
            d.copy_from_slice(s);
        }
    }
    out
}

/// Mirror top to bottom.
pub fn flip_vertical(img: &Image) -> Image {
    let row = img.w * img.channels;
    let mut out = img.clone();
    for (dst, src) in out.data.chunks_exact_mut(row).zip(img.data.chunks_exact(row).rev()) {
        dst.copy_from_slice(src);
    }
    out
}

/// Exchanges the two eyes.
pub fn swap_eyes(pair: (Image, Image)) -> (Image, Image) {
    (pair.1, pair.0)
}

/// Split, then rotate, mirror and order the eyes by the settings.
pub fn eyes_from_frame(frame: &Image, s: &EyeSettings) -> Result<(Image, Image), FrameError> {
    let (l, r) = split_side_by_side(frame)?;
    let fix = |e: Image| {
        let e = rotate(&e, s.rotate);
        if s.mirror {
            flip_horizontal(&e)
        } else {
            e
        }
    };
    let pair = (fix(l), fix(r));
    Ok(if s.swap_eyes { swap_eyes(pair) } else { pair })
}

/// RGB to gray (Rec. 601 weights, integer); a gray picture is returned unchanged.
pub fn to_gray(img: &Image) -> Image {
    if img.channels == 1 {
        return img.clone();
    }
    let c = img.channels;
    let data = img
        .data
        .chunks_exact(c)
        .map(|p| {
            let (r, g, b) = if c >= 3 { (p[0] as u32, p[1] as u32, p[2] as u32) } else { (p[0] as u32, p[0] as u32, p[0] as u32) };
            ((r * 77 + g * 150 + b * 29 + 128) >> 8) as u8
        })
        .collect();
    Image { w: img.w, h: img.h, channels: 1, data }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture whose every pixel value tells where it came from.
    fn label(w: usize, h: usize, ch: usize) -> Image {
        let mut im = Image::new(w, h, ch);
        for y in 0..h {
            for x in 0..w {
                for c in 0..ch {
                    im.data[(y * w + x) * ch + c] = (y * 31 + x * 7 + c * 3) as u8;
                }
            }
        }
        im
    }

    #[test]
    fn a_frame_splits_into_two_exact_halves() {
        let f = label(1600, 600, 1);
        let (l, r) = split_side_by_side(&f).unwrap();
        assert_eq!((l.w, l.h, r.w, r.h), (800, 600, 800, 600));
        for &(x, y) in &[(0, 0), (799, 0), (0, 599), (799, 599), (400, 300), (13, 211)] {
            assert_eq!(l.at(x, y), f.at(x, y));
            assert_eq!(r.at(x, y), f.at(x + 800, y));
        }
    }

    #[test]
    fn a_colour_frame_splits_with_all_channels() {
        let f = label(10, 4, 3);
        let (l, r) = split_side_by_side(&f).unwrap();
        assert_eq!(l.channels, 3);
        assert_eq!(l.px(2, 3), f.px(2, 3));
        assert_eq!(r.px(2, 3), f.px(7, 3));
    }

    #[test]
    fn an_odd_width_is_refused() {
        assert_eq!(split_side_by_side(&label(7, 3, 1)), Err(FrameError::OddWidth(7)));
    }

    #[test]
    fn a_quarter_turn_moves_every_pixel_where_clockwise_says() {
        let a = label(5, 3, 1);
        let r = rotate(&a, Rotation::R90);
        assert_eq!((r.w, r.h), (3, 5));
        // clockwise: the top-left pixel goes to the top-right, the bottom-left to the top-left
        assert_eq!(r.at(2, 0), a.at(0, 0));
        assert_eq!(r.at(0, 0), a.at(0, 2));
        assert_eq!(r.at(2, 4), a.at(4, 0));
        assert_eq!(r.at(0, 4), a.at(4, 2));
        let l = rotate(&a, Rotation::R270);
        assert_eq!((l.w, l.h), (3, 5));
        assert_eq!(l.at(0, 4), a.at(0, 0));
        assert_eq!(l.at(2, 0), a.at(4, 2));
    }

    #[test]
    fn four_quarter_turns_and_two_half_turns_come_back() {
        for ch in [1, 3] {
            let a = label(9, 4, ch);
            let mut b = a.clone();
            for _ in 0..4 {
                b = rotate(&b, Rotation::R90);
            }
            assert_eq!(a, b);
            assert_eq!(rotate(&rotate(&a, Rotation::R180), Rotation::R180), a);
            assert_eq!(rotate(&rotate(&a, Rotation::R90), Rotation::R270), a);
            assert_eq!(rotate(&a, Rotation::R0), a);
        }
    }

    #[test]
    fn a_half_turn_is_both_mirrors() {
        let a = label(6, 5, 3);
        assert_eq!(rotate(&a, Rotation::R180), flip_vertical(&flip_horizontal(&a)));
    }

    #[test]
    fn mirrors_move_the_right_pixels_and_undo_themselves() {
        let a = label(6, 5, 3);
        let h = flip_horizontal(&a);
        assert_eq!(h.px(0, 2), a.px(5, 2));
        assert_eq!(flip_horizontal(&h), a);
        let v = flip_vertical(&a);
        assert_eq!(v.px(3, 0), a.px(3, 4));
        assert_eq!(flip_vertical(&v), a);
    }

    #[test]
    fn swapping_exchanges_the_eyes() {
        let (a, b) = (label(3, 3, 1), label(4, 2, 1));
        let (x, y) = swap_eyes((a.clone(), b.clone()));
        assert_eq!((x, y), (b, a));
    }

    #[test]
    fn the_owners_camera_gives_two_upright_600_by_800_eyes() {
        // 1600x600, each eye an 800x600 picture turned 90 degrees: turn each back by 270 (or 90 the other way)
        let f = label(1600, 600, 1);
        let s = EyeSettings { swap_eyes: false, rotate: Rotation::R270, mirror: false };
        let (l, r) = eyes_from_frame(&f, &s).unwrap();
        assert_eq!((l.w, l.h), (600, 800));
        assert_eq!(l.at(0, 799), f.at(0, 0));
        assert_eq!(r.at(0, 799), f.at(800, 0));
        let s2 = EyeSettings { swap_eyes: true, ..s };
        let (l2, r2) = eyes_from_frame(&f, &s2).unwrap();
        assert_eq!((l2, r2), (r, l));
    }

    #[test]
    fn mirror_is_applied_after_the_turn() {
        let f = label(20, 6, 1);
        let s = EyeSettings { swap_eyes: false, rotate: Rotation::R90, mirror: true };
        let (l, _) = eyes_from_frame(&f, &s).unwrap();
        let (l0, _) = split_side_by_side(&f).unwrap();
        assert_eq!(l, flip_horizontal(&rotate(&l0, Rotation::R90)));
    }

    #[test]
    fn angles_are_parsed() {
        assert_eq!(Rotation::from_degrees(90), Some(Rotation::R90));
        assert_eq!(Rotation::from_degrees(-90), Some(Rotation::R270));
        assert_eq!(Rotation::from_degrees(450), Some(Rotation::R90));
        assert_eq!(Rotation::from_degrees(45), None);
    }

    #[test]
    fn gray_conversion_keeps_gray_and_weighs_colours() {
        let g = label(4, 4, 1);
        assert_eq!(to_gray(&g), g);
        let rgb = Image::from_vec(3, 1, 3, vec![255, 0, 0, 0, 255, 0, 255, 255, 255]).unwrap();
        let o = to_gray(&rgb);
        assert_eq!(o.channels, 1);
        assert!((o.at(0, 0) as i32 - 76).abs() <= 1);
        assert!((o.at(1, 0) as i32 - 150).abs() <= 1);
        assert_eq!(o.at(2, 0), 255);
    }
}
