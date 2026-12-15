//! The pictures of a frame are decoded and drawn again by the core (F-SDK-1752): what reaches the person's browser is a PNG this crate wrote, at
//! most [`MAX_SIDE`] pixels on a side. A picture that decodes badly, or is too large to decode safely, is refused; no byte of the fetched file (its
//! metadata, a trailing payload, a malformed chunk) is passed on.

/// The longest side a frame passes on; a larger picture is made smaller (the aspect stays).
pub const MAX_SIDE: u32 = 1600;
/// More pixels than this are refused after decoding (a picture made to use memory).
pub const MAX_PIXELS: u64 = 25_000_000;

/// Straight RGBA of a decoded picture.
struct Rgba {
    w: u32,
    h: u32,
    px: Vec<u8>,
}

fn decode(body: &[u8]) -> Result<Rgba, String> {
    if body.starts_with(&[0x89, b'P', b'N', b'G']) {
        let pm = tiny_skia::Pixmap::decode_png(body).map_err(|_| "That PNG picture could not be read.".to_string())?;
        let mut px = pm.data().to_vec();
        // the pixmap is premultiplied: straight values for the resize
        for p in px.chunks_exact_mut(4) {
            let a = p[3] as u32;
            if a != 0 && a != 255 {
                for c in &mut p[..3] {
                    *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        return Ok(Rgba { w: pm.width(), h: pm.height(), px });
    }
    let b = iyakki_web::image::decode(body).map_err(|e| format!("That picture could not be read: {e}"))?;
    Ok(Rgba { w: b.width, h: b.height, px: b.rgba })
}

/// Average of the source pixels that fall in each destination pixel (a box filter), computed on premultiplied values so a transparent edge does not bleed.
fn shrink(src: &Rgba, nw: u32, nh: u32) -> Rgba {
    let mut out = vec![0u8; nw as usize * nh as usize * 4];
    for y in 0..nh {
        let (y0, y1) = (y as u64 * src.h as u64 / nh as u64, ((y as u64 + 1) * src.h as u64 / nh as u64).max(y as u64 * src.h as u64 / nh as u64 + 1));
        for x in 0..nw {
            let (x0, x1) = (x as u64 * src.w as u64 / nw as u64, ((x as u64 + 1) * src.w as u64 / nw as u64).max(x as u64 * src.w as u64 / nw as u64 + 1));
            let (mut r, mut g, mut b, mut a, mut n) = (0u64, 0u64, 0u64, 0u64, 0u64);
            for sy in y0..y1.min(src.h as u64) {
                for sx in x0..x1.min(src.w as u64) {
                    let i = (sy as usize * src.w as usize + sx as usize) * 4;
                    let al = src.px[i + 3] as u64;
                    r += src.px[i] as u64 * al;
                    g += src.px[i + 1] as u64 * al;
                    b += src.px[i + 2] as u64 * al;
                    a += al;
                    n += 1;
                }
            }
            let o = (y as usize * nw as usize + x as usize) * 4;
            if a > 0 {
                out[o] = (r / a) as u8;
                out[o + 1] = (g / a) as u8;
                out[o + 2] = (b / a) as u8;
            }
            out[o + 3] = if n == 0 { 0 } else { (a / n) as u8 };
        }
    }
    Rgba { w: nw, h: nh, px: out }
}

/// The picture again: decoded, made smaller when a side is over [`MAX_SIDE`], and written as a new PNG. Gives the width and height and the bytes.
pub fn reencode(body: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let mut pic = decode(body)?;
    if pic.w == 0 || pic.h == 0 || pic.w as u64 * pic.h as u64 > MAX_PIXELS || pic.px.len() != pic.w as usize * pic.h as usize * 4 {
        return Err("That picture is too large for a frame to pass on.".into());
    }
    if pic.w.max(pic.h) > MAX_SIDE {
        let (nw, nh) = if pic.w >= pic.h { (MAX_SIDE, (pic.h as u64 * MAX_SIDE as u64 / pic.w as u64).max(1) as u32) } else { ((pic.w as u64 * MAX_SIDE as u64 / pic.h as u64).max(1) as u32, MAX_SIDE) };
        pic = shrink(&pic, nw, nh);
    }
    // premultiplied for the encoder, which writes straight values again
    let mut px = pic.px;
    for p in px.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a != 255 {
            for c in &mut p[..3] {
                *c = ((*c as u32 * a + 127) / 255) as u8;
            }
        }
    }
    let pm = tiny_skia::IntSize::from_wh(pic.w, pic.h).and_then(|s| tiny_skia::Pixmap::from_vec(px, s)).ok_or_else(|| "That picture has no size.".to_string())?;
    let png = pm.encode_png().map_err(|_| "That picture could not be written again.".to_string())?;
    Ok((pic.w, pic.h, png))
}
