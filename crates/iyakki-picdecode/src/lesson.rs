//! A picture file made small and flat for a lesson page: straight (not premultiplied) RGBA at most `max_w` wide, for the tile wire (F-SDK-7705).
//! Only the picture's own bytes are read, nothing is fetched, and no new image format goes on the wire: the answer is plain pixels. SVG text is not drawn here
//! (the fonts belong to the UI toolkit); a drawing with words shows its shapes only.

use crate::pixmap::{bitmap_pixmap, to_pixmap};
use iyakki_web::image::{self, Kind};
use tiny_skia::Pixmap;

/// The tallest a lesson picture is drawn, in pixels.
pub const MAX_H: u32 = 520;

/// Straight RGBA pixels and their size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Flat {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// The size of the picture file itself, before it was made smaller (a drawing: the size it was drawn at).
    pub original: (u32, u32),
}

/// The smallest width a drawing is given (it is vector, so tiny ones are enlarged).
const MIN_SVG_W: f64 = 160.0;

/// Box-filter `pm` to `nw` x `nh`.
fn box_resize(pm: &Pixmap, nw: u32, nh: u32) -> Option<Pixmap> {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let mut out = Pixmap::new(nw, nh)?;
    let src = pm.data();
    let (sx, sy) = (w as f32 / nw as f32, h as f32 / nh as f32);
    let dst = out.data_mut();
    for y in 0..nh as usize {
        let y0 = ((y as f32 * sy) as usize).min(h - 1);
        let y1 = (((y + 1) as f32 * sy).ceil() as usize).clamp(y0 + 1, h);
        for x in 0..nw as usize {
            let x0 = ((x as f32 * sx) as usize).min(w - 1);
            let x1 = (((x + 1) as f32 * sx).ceil() as usize).clamp(x0 + 1, w);
            let mut acc = [0u32; 4];
            let mut n = 0u32;
            for yy in y0..y1 {
                for xx in x0..x1 {
                    let o = (yy * w + xx) * 4;
                    for c in 0..4 {
                        acc[c] += src[o + c] as u32;
                    }
                    n += 1;
                }
            }
            let o = (y * nw as usize + x) * 4;
            for c in 0..4 {
                dst[o + c] = (acc[c] / n.max(1)) as u8;
            }
        }
    }
    Some(out)
}

/// Premultiplied pixmap data back to straight RGBA (the canvas takes straight pixels).
fn unpremultiply(pm: &Pixmap) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(pm.data().len());
    for px in pm.data().chunks_exact(4) {
        let a = u32::from(px[3]);
        let un = |c: u8| if a == 0 { 0 } else { ((u32::from(c) * 255 + a / 2) / a).min(255) as u8 };
        rgba.extend_from_slice(&[un(px[0]), un(px[1]), un(px[2]), px[3]]);
    }
    rgba
}

/// A picture file (PNG, JPEG, GIF, WebP or SVG) as straight RGBA no wider than `max_w` and no taller than [`MAX_H`], never enlarged (a drawing may be). `Err` is the
/// sentence of why it is not a picture the machine can draw.
pub fn flat(bytes: &[u8], max_w: f32) -> Result<Flat, String> {
    flat_within(bytes, max_w, MAX_H)
}

/// Like [`flat`] with a height cap of its own (the LAB view is at most 512 on a side so it stays under the SDK's one-megabyte image limit as RGBA).
pub fn flat_within(bytes: &[u8], max_w: f32, max_h: u32) -> Result<Flat, String> {
    let max_h = max_h.clamp(16, 4096);
    let max_w = if max_w.is_finite() { max_w.clamp(16.0, 2048.0) } else { 560.0 };
    let mut original = (0, 0);
    let pm = if image::sniff(bytes) == Kind::Svg {
        let (nw, nh) = iyakki_web::svg::natural_size(bytes)?;
        let (nw, nh) = if nw.is_finite() && nh.is_finite() && nw > 0.0 && nh > 0.0 { (nw, nh) } else { (400.0, 300.0) };
        let mut w = nw.max(MIN_SVG_W);
        let mut h = w * nh / nw;
        let k = (f64::from(max_w) / w).min(f64::from(max_h) / h).min(1.0);
        w *= k;
        h *= k;
        let b = iyakki_web::svg::render(bytes, Some(((w.round() as u32).clamp(1, 4096), (h.round() as u32).clamp(1, 4096))))?;
        original = (b.width, b.height);
        bitmap_pixmap(b.width, b.height, &b.rgba)?
    } else {
        let pm = to_pixmap(bytes)?;
        let (iw, ih) = (pm.width() as f32, pm.height() as f32);
        original = (pm.width(), pm.height());
        let k = (max_w / iw).min(max_h as f32 / ih).min(1.0);
        if k < 1.0 {
            box_resize(&pm, (iw * k).round().max(1.0) as u32, (ih * k).round().max(1.0) as u32).ok_or("the picture has no size")?
        } else {
            pm
        }
    };
    Ok(Flat { width: pm.width(), height: pm.height(), rgba: unpremultiply(&pm), original })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_skia::{Color, Pixmap};

    fn png(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
        let mut pm = Pixmap::new(w, h).unwrap();
        pm.fill(Color::from_rgba8(rgba[0], rgba[1], rgba[2], rgba[3]));
        pm.encode_png().unwrap()
    }

    /// F-SDK-7705 (test first): a saved PNG comes out as straight pixels of the right size and colour, made smaller to the column and never enlarged.
    #[test]
    fn a_png_is_flattened_to_straight_pixels_made_smaller_to_the_column_and_never_enlarged() {
        let small = flat(&png(40, 20, [200, 30, 30, 255]), 560.0).unwrap();
        assert_eq!((small.width, small.height), (40, 20), "a small picture is not enlarged");
        assert_eq!(small.rgba.len(), 40 * 20 * 4);
        assert_eq!(&small.rgba[0..4], &[200, 30, 30, 255]);
        let wide = flat(&png(800, 400, [10, 20, 30, 255]), 200.0).unwrap();
        assert_eq!((wide.width, wide.height), (200, 100), "a wide picture is made to fit the column");
        assert_eq!(wide.rgba.len(), 200 * 100 * 4);
        let tall = flat(&png(100, 2000, [1, 2, 3, 255]), 560.0).unwrap();
        assert!(tall.height <= MAX_H, "a tall picture is made to fit the height cap: {}", tall.height);
    }

    /// F-SDK-6002 (test first): a height cap of its own keeps a LAB view inside 512 x 512, and the picture file's own size is kept.
    #[test]
    fn a_height_cap_of_its_own_is_kept_and_the_files_own_size_is_reported() {
        let f = flat_within(&png(1024, 1024, [9, 9, 9, 255]), 512.0, 512).unwrap();
        assert_eq!((f.width, f.height, f.original), (512, 512, (1024, 1024)));
        assert!(f.rgba.len() <= 1 << 20, "within the SDK's one-megabyte image limit");
        let small = flat(&png(40, 20, [1, 2, 3, 255]), 560.0).unwrap();
        assert_eq!(small.original, (40, 20));
    }

    /// F-SDK-7705 (test first): a half see-through pixel is handed on straight (not premultiplied), as the canvas wants it.
    #[test]
    fn a_see_through_pixel_is_handed_on_straight_not_premultiplied() {
        let f = flat(&png(2, 2, [200, 100, 50, 128]), 560.0).unwrap();
        let (r, g, b, a) = (f.rgba[0] as i32, f.rgba[1] as i32, f.rgba[2] as i32, f.rgba[3]);
        assert_eq!(a, 128);
        assert!((r - 200).abs() <= 3 && (g - 100).abs() <= 3 && (b - 50).abs() <= 3, "{r} {g} {b}");
    }

    /// F-SDK-7705 (test first): an SVG drawing is drawn to pixels, text-free, within the column; bytes that are no picture are refused in words, a bad width is clamped.
    #[test]
    fn a_drawing_is_drawn_and_a_file_that_is_no_picture_is_refused_in_words() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="300" height="200"><rect width="300" height="200" fill="#ff0000"/></svg>"##;
        let f = flat(svg, 150.0).unwrap();
        assert_eq!((f.width, f.height), (150, 100));
        assert_eq!(&f.rgba[0..4], &[255, 0, 0, 255]);
        assert!(flat(b"not a picture at all", 560.0).is_err());
        assert!(flat(&png(10, 10, [1, 1, 1, 255]), f32::NAN).is_ok(), "a width that is not a number falls back to the column");
        assert!(flat(&[], 100.0).is_err());
    }
}
