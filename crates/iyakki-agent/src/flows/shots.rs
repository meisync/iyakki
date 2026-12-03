//! F-SDK-8401: the pictures a browser-run step made, read for the UI SDK's Pictures page. The engine keeps a step's screenshots as PNG files named in the step's
//! `artifacts`; the screen program may not read the core's files, so the core reads them here (only the files the run itself names, only `.png`), decodes them and
//! makes each one small enough for the SDK image limits (a box average by a whole factor, at most `MAX_SIDE` pixels on the long side), and hands plain RGBA over
//! the `FlowsRuns::step_pictures` call. To remove: delete this file, its `mod` line and the `step_pictures` methods of the flows jobs.

use iyakki_flow::report::StepShot;
use iyakki_shared::qaimage::decode_png;

/// The longest side of a picture handed over (the SDK takes up to 4096, but a picture crosses the core socket as plain bytes).
pub const MAX_SIDE: u32 = 480;
/// The most pictures one call hands over.
pub const MAX_SHOTS: usize = 6;
/// The largest PNG file read (a bigger one is left out).
pub const MAX_FILE: usize = 8 * 1024 * 1024;

/// Make a picture at most `MAX_SIDE` on its long side by averaging whole blocks of pixels.
fn shrink(w: u32, h: u32, rgba: &[u8]) -> (u32, u32, Vec<u8>) {
    let f = w.max(h).div_ceil(MAX_SIDE).max(1);
    if f == 1 {
        return (w, h, rgba.to_vec());
    }
    let (nw, nh) = ((w / f).max(1), (h / f).max(1));
    let mut out = Vec::with_capacity(nw as usize * nh as usize * 4);
    for y in 0..nh {
        for x in 0..nw {
            let mut sum = [0u32; 4];
            let mut n = 0u32;
            for dy in 0..f {
                for dx in 0..f {
                    let (sx, sy) = (x * f + dx, y * f + dy);
                    if sx < w && sy < h {
                        let i = (sy as usize * w as usize + sx as usize) * 4;
                        for (c, s) in sum.iter_mut().enumerate() {
                            *s += rgba[i + c] as u32;
                        }
                        n += 1;
                    }
                }
            }
            out.extend(sum.iter().map(|s| (s / n.max(1)) as u8));
        }
    }
    (nw, nh, out)
}

/// The pictures of the `.png` files in `paths`, read through `read` (a file's bytes or the reason it could not be read). A file that cannot be read, is too big or
/// is not a PNG is left out; the name is the file's own name.
pub fn shots_of(paths: &[String], read: &dyn Fn(&str) -> Result<Vec<u8>, String>) -> Vec<StepShot> {
    let mut out = Vec::new();
    for p in paths.iter().filter(|p| p.ends_with(".png")) {
        if out.len() >= MAX_SHOTS {
            break;
        }
        let Ok(bytes) = read(p) else { continue };
        if bytes.len() > MAX_FILE {
            continue;
        }
        let Ok(img) = decode_png(&bytes) else { continue };
        let (width, height, rgba) = shrink(img.w, img.h, &img.rgba);
        out.push(StepShot { name: p.rsplit('/').next().unwrap_or(p).to_string(), width, height, rgba });
    }
    out
}

/// F-SDK-9601: the newest frame of a run's browser session as one picture, named by the address the session is on (the page shows it as `Browser session · live · <address>`).
/// Only the frame file the engine's own session record names is read, only a `.png`, nothing when there is no frame yet, it cannot be read or it is not a picture.
/// To remove: this function and the `@live` arm of `step_pictures` in `flowspanel.rs`.
pub fn live_shot(info: &iyakki_flow::host::BrowserSessionInfo, read: &dyn Fn(&str) -> Result<Vec<u8>, String>) -> Vec<StepShot> {
    let Some(path) = info.preview.as_deref() else { return Vec::new() };
    let mut v = shots_of(&[path.to_string()], read);
    v.truncate(1);
    for s in &mut v {
        s.name = info.url.clone();
    }
    v
}

/// The reserved step name of the live picture (the same as `iyakki_ui_sdk::flows::LIVE_STEP`, which the screen program asks with).
pub const LIVE: &str = "@live";

#[cfg(test)]
#[path = "shots_tests.rs"]
mod tests;
