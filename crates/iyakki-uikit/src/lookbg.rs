//! The background of a Look: one wallpaper per Look.
//!
//! **Main route (owner, 2026-11-29 08:00): a picture made for the Look.** The shell decodes the Look's picture (a 2560x1600 master drawn once
//! by the repository's own generator code (no image model), see `docs/legal/BACKGROUNDS.md`) and hands it over with [`set_master`]. [`render_from_master`] covers the screen
//! with it (a focal point decides what is cropped on wide and tall screens), softens it towards the Look's own ground and then **guarantees**
//! the text, muted, dim and accent colours of the palette keep their contrast on every pixel, whatever the picture holds.
//!
//! **Fallback: drawn, below.** With no picture (a custom Look, a picture that cannot be decoded) the same Look gets the procedural
//! background described next; [`state`] says which one is showing so the UI can say it.
//!
//! The procedural one: made from the Look's own palette, at the size of the screen.
//!
//! Owner request 2026-11-29: "generate one background image for each theme, user can override it". Nothing is downloaded, hosted or drawn
//! by a model: a few passes of integer-seeded arithmetic over the palette make the picture, the same one every time for the same palette,
//! style and size (the goldens in `lookbg_tests.rs` keep that true).
//!
//! * **Style** follows what the Look is (see [`style_for`]): glass is soft glows, the Material chrome is layered hills, sharp heavy edges
//!   are a blueprint grid, pill corners with reduced motion are gentle waves, airy and flat is paper grain, anything else layered hills.
//! * **Colours** are only the Look's palette (`top`, `bottom`, accent, tint, border). Every layer is mixed in at a low strength, so the
//!   text, muted and dim colours of the palette keep 4.5:1 on every pixel of the picture (a test checks it for the eight shipped Looks).
//! * **Cost**: drawn once per size, cached in the person's data folder (`<data>/backgrounds/<person>/<style>.bg`, one file per style, so at
//!   most five files, rewritten when the size or the palette changes) and in [`crate::fx::background`]'s one-buffer cache; a frame only copies.
//!   A screen over [`MAX_PIXELS`] is generated at a whole fraction of its size and enlarged (the pictures are soft, nobody sees it).
//! * **Override**: this is what [`crate::wallpaper::Id::Theme`] ("Theme default") draws while a Look is chosen. [`crate::wallpaper::Id::Plain`],
//!   a picture and the four drawn wallpapers replace it, and a Look change never replaces the person's own choice.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use crate::gfx::Gfx;
use crate::safeclamp::SafeClamp;
use crate::look::{Chrome, Edge, Elevation, Look, Motion, Shape, Spacing};
use crate::theme::Theme;

/// Bumped when the drawing changes, so a cached picture of an older release is not used.
pub const GEN_VERSION: u32 = 1;
/// The most pixels generated in one go (about 34 MB of RGBA); a bigger screen is generated smaller and enlarged.
pub const MAX_PIXELS: usize = 4096 * 2304;

/// What the picture is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// Three soft hills over a gradient and two faint glows (Material and the default).
    Layered,
    /// A deep gradient with four soft glows (glass).
    Glows,
    /// Fine grid lines with a stronger line every fifth (blueprint).
    Grid,
    /// Gentle wave bands (calm).
    Waves,
    /// Paper grain: fine noise, faint fibres and a soft vignette (paper).
    Grain,
}

impl Style {
    pub const ALL: [Style; 5] = [Style::Layered, Style::Glows, Style::Grid, Style::Waves, Style::Grain];

    pub fn key(self) -> &'static str {
        match self {
            Style::Layered => "layered",
            Style::Glows => "glows",
            Style::Grid => "grid",
            Style::Waves => "waves",
            Style::Grain => "grain",
        }
    }

    pub fn describe(self) -> &'static str {
        match self {
            Style::Layered => "soft layered hills",
            Style::Glows => "a deep gradient with soft glows",
            Style::Grid => "a blueprint grid",
            Style::Waves => "gentle waves",
            Style::Grain => "paper grain",
        }
    }
}

/// The style a Look gets: read from what the Look is, not from its name, so a person's edited copy of a Look keeps its picture.
pub fn style_for(l: &Look) -> Style {
    let s = &l.surface;
    if s.glass {
        Style::Glows
    } else if s.chrome == Chrome::Material {
        Style::Layered
    } else if s.shape == Shape::Sharp && s.edge == Edge::Heavy {
        Style::Grid
    } else if s.shape == Shape::Pill && l.motion == Motion::Reduced {
        Style::Waves
    } else if s.spacing == Spacing::Airy && s.elevation == Elevation::Flat {
        Style::Grain
    } else {
        Style::Layered
    }
}

// ------------------------------------------------------------------------------------------------------------ the source

/// Where the Theme-default background comes from while a Look is chosen: its style, and the folder the finished picture is kept in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub style: Style,
    pub dir: PathBuf,
    pub user: String,
}

thread_local! {
    static SOURCE: RefCell<Option<Source>> = const { RefCell::new(None) };
}

/// The shell says a Look is chosen (`Some`) or not (`None`: the sign-in screen, no Look chosen, High contrast). Same thread as the shell,
/// like the theme and the wallpaper choices. A change makes the next frame draw the background again.
pub fn set_source(s: Option<Source>) {
    let changed = SOURCE.with(|c| {
        let mut c = c.borrow_mut();
        if *c == s {
            false
        } else {
            *c = s;
            true
        }
    });
    if changed {
        crate::wallpaper::touch();
    }
}

// ---------------------------------------------------------------------------------------------------------- the picture

/// The Looks that have a picture made for them (the shipped skins), in the order of the contact sheet.
pub const PICTURE_KEYS: [&str; 8] = ["material-light", "material-dark", "material-green", "material-gold", "blueprint", "calm", "glass-night", "paper"];

/// The key of the picture made for this Look: its own key when it is a shipped one, else the shipped Look whose palette and style it has (a
/// person's edited copy of a Look keeps the picture), else none (the drawn background is used).
pub fn picture_key_for(l: &Look) -> Option<&'static str> {
    let key = l.key();
    if let Some(k) = PICTURE_KEYS.iter().find(|k| **k == key) {
        return Some(k);
    }
    let same = |a: &Theme, b: &Theme| a.bg_top == b.bg_top && a.bg_bottom == b.bg_bottom && a.accent == b.accent && a.text == b.text && a.card == b.card;
    let style = style_for(l);
    crate::skins::shipped().into_iter().find_map(|(k, r)| {
        let sk = r.ok()?.look;
        let key = PICTURE_KEYS.iter().find(|p| **p == k)?;
        (same(&sk.theme, &l.theme) && style_for(&sk) == style).then_some(*key)
    })
}

/// The point of a Look's picture that stays in view when the screen is not the picture's shape (0 to 1 across and down): chosen by looking at
/// each picture, so a tall or an ultra-wide screen crops the quiet edge and keeps what the picture is about.
pub fn focal_for(key: &str) -> (f32, f32) {
    match key {
        // the aurora rays come from the top right and the glow sits low in the middle
        "material-light" => (0.58, 0.42),
        // the sun of the dawn is right of the middle, the ridges fill the lower half
        "material-green" => (0.62, 0.5),
        // the horizon, the sun and its reflection
        "calm" => (0.56, 0.56),
        // the drawing sits in the corners and the quiet middle is the same on any crop
        "blueprint" => (0.5, 0.52),
        _ => (0.5, 0.5),
    }
}

/// Is a picture held now?
pub fn has_master() -> bool {
    MASTER.with(|c| c.borrow().is_some())
}

/// A Look's picture, decoded: opaque RGBA, and the point of it that stays in view when the screen is not its shape (0 to 1 across and down).
pub struct Master {
    /// Tells pictures apart in the cache (a hash of the file the shell decoded).
    pub id: u64,
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
    pub focal: (f32, f32),
}

/// What the Theme-default background is made of now, for the UI to say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// No Look is chosen (or High contrast): the theme's own background.
    Off,
    /// The picture made for the Look (its key).
    Picture(String),
    /// Drawn from the Look's palette: no picture exists for this Look.
    Drawn,
    /// Drawn from the Look's palette because its picture could not be used (the reason).
    Fallback(String),
}

thread_local! {
    static MASTER: RefCell<Option<std::rc::Rc<Master>>> = const { RefCell::new(None) };
    static STATE: RefCell<State> = const { RefCell::new(State::Off) };
}

/// Hand over the picture of the Look in force (`None`: draw from the palette). A zero size, a short buffer or a side over 16384 is refused
/// (and counts as no picture). Returns whether a picture is held.
pub fn set_master(m: Option<Master>) -> bool {
    let ok = m.filter(|m| m.w > 0 && m.h > 0 && m.w <= 16384 && m.h <= 16384 && m.rgba.len() == m.w as usize * m.h as usize * 4);
    let held = ok.is_some();
    MASTER.with(|c| *c.borrow_mut() = ok.map(std::rc::Rc::new));
    crate::wallpaper::touch();
    held
}

/// The shell says what it made of the Look's picture (shown by Settings and by the assistant).
pub fn set_state(s: State) {
    STATE.with(|c| *c.borrow_mut() = s);
}

pub fn state() -> State {
    STATE.with(|c| c.borrow().clone())
}

fn lin_table() -> [f32; 256] {
    let mut t = [0.0f32; 256];
    for (i, v) in t.iter_mut().enumerate() {
        let c = i as f32 / 255.0;
        *v = if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    }
    t
}

fn lum_of(t: &[f32; 256], p: [u8; 3]) -> f32 {
    0.2126 * t[p[0] as usize] + 0.7152 * t[p[1] as usize] + 0.0722 * t[p[2] as usize]
}

/// How far a picture is softened towards the Look's ground before the guarantee: the picture stays the picture, quieter.
const SOFTEN: f32 = 0.30;

/// The picture at exactly `w` by `h`: covered over the screen around its focal point (bilinear, a box average first when it shrinks a lot),
/// softened towards the Look's ground, and then every pixel is held to the contrast the palette's ink needs: text 7:1, muted and dim 4.5:1,
/// the accent 3:1. A pixel that would break one is pulled towards the ground until it does not, so no picture can make the screen unreadable.
pub fn render_from_master(m: &Master, t: &Theme, w: u32, h: u32) -> Vec<u8> {
    let (w, h) = (w.max(1) as usize, h.max(1) as usize);
    let (mut sw, mut sh) = (m.w as usize, m.h as usize);
    let mut src: std::borrow::Cow<[u8]> = std::borrow::Cow::Borrowed(&m.rgba);
    // a picture much bigger than the screen is halved (box average) until it is within twice its size: no aliasing, less to sample
    while sw >= 2 * w && sh >= 2 * h && sw >= 2 && sh >= 2 {
        let (nw, nh) = (sw / 2, sh / 2);
        let mut out = vec![255u8; nw * nh * 4];
        for y in 0..nh {
            for x in 0..nw {
                for c in 0..3 {
                    let at = |dx: usize, dy: usize| src[((2 * y + dy) * sw + 2 * x + dx) * 4 + c] as u32;
                    out[(y * nw + x) * 4 + c] = ((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8;
                }
            }
        }
        src = std::borrow::Cow::Owned(out);
        (sw, sh) = (nw, nh);
    }
    let k = (w as f32 / sw as f32).max(h as f32 / sh as f32);
    let (cw, ch) = (w as f32 / k, h as f32 / k);
    let x0 = (sw as f32 - cw).max(0.0) * m.focal.0.clamp(0.0, 1.0);
    let y0 = (sh as f32 - ch).max(0.0) * m.focal.1.clamp(0.0, 1.0);

    let lt = lin_table();
    let pal = pal_of(Style::Layered, t);
    let ground = [t.bg_top[0], t.bg_top[1], t.bg_top[2]];
    let ground_lum = lum_of(&lt, ground);
    // the luminance range a pixel may have, from every ink that has to read on it
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for (ink, ratio) in [(t.text, 7.0f32), (t.muted, 4.5), (t.dim, 4.5), (t.accent, 3.0)] {
        let li = lum_of(&lt, [ink[0], ink[1], ink[2]]);
        if li > ground_lum {
            hi = hi.min((li + 0.05) / ratio - 0.05);
        } else {
            lo = lo.max(ratio * (li + 0.05) - 0.05);
        }
    }
    let rgb = |c: C3| [c[0].clamp(0.0, 255.0).round() as u8, c[1].clamp(0.0, 255.0).round() as u8, c[2].clamp(0.0, 255.0).round() as u8];
    let mut out = vec![255u8; w * h * 4];
    for y in 0..h {
        let v = y as f32 / h as f32;
        let fy = (y0 + (y as f32 + 0.5) / k - 0.5).clamp_safe(0.0, sh as f32 - 1.0);
        let (iy, ty) = (fy as usize, fy - fy.floor());
        let iy1 = (iy + 1).min(sh - 1);
        for x in 0..w {
            let u = x as f32 / w as f32;
            let fx = (x0 + (x as f32 + 0.5) / k - 0.5).clamp_safe(0.0, sw as f32 - 1.0);
            let (ix, tx) = (fx as usize, fx - fx.floor());
            let ix1 = (ix + 1).min(sw - 1);
            let px = |xx: usize, yy: usize, c: usize| src[(yy * sw + xx) * 4 + c] as f32;
            let mut c: C3 = [0.0; 3];
            for (ci, slot) in c.iter_mut().enumerate() {
                let a = px(ix, iy, ci) + (px(ix1, iy, ci) - px(ix, iy, ci)) * tx;
                let b = px(ix, iy1, ci) + (px(ix1, iy1, ci) - px(ix, iy1, ci)) * tx;
                *slot = a + (b - a) * ty;
            }
            let mut c = mix(c, base(&pal, u, v), SOFTEN);
            let l = lum_of(&lt, rgb(c));
            if l < lo || l > hi {
                // pull towards the ground (which reads by the theme's own rules) as little as it takes
                let (mut a, mut b) = (0.0f32, 1.0f32);
                for _ in 0..8 {
                    let mid = (a + b) / 2.0;
                    let lm = lum_of(&lt, rgb(mix(c, pal.top, mid)));
                    if lm < lo || lm > hi {
                        a = mid;
                    } else {
                        b = mid;
                    }
                }
                c = mix(c, pal.top, b);
            }
            let o = (y * w + x) * 4;
            out[o..o + 3].copy_from_slice(&rgb(c));
        }
    }
    out
}

/// The style drawn for the Theme default now, if a Look is chosen.
pub fn active() -> Option<Style> {
    SOURCE.with(|c| c.borrow().as_ref().map(|s| s.style))
}

/// Paint the generated background over the whole of `g`. False (nothing painted) when no Look is chosen.
pub fn draw(g: &mut Gfx) -> bool {
    let Some(src) = SOURCE.with(|c| c.borrow().clone()) else { return false };
    let (w, h) = (g.width(), g.height());
    let master = MASTER.with(|c| c.borrow().clone());
    let px = load_or_render_with(&src, crate::theme::current(), w, h, master.as_deref());
    let dst = g.pm.data_mut();
    if dst.len() == px.len() {
        dst.copy_from_slice(&px);
        true
    } else {
        false
    }
}

// ------------------------------------------------------------------------------------------------------------- the cache

fn who(user: &str) -> String {
    user.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')).collect()
}

/// The file the picture of a style is kept in for a person.
pub fn cache_path(dir: &Path, user: &str, style: Style) -> PathBuf {
    dir.join("backgrounds").join(who(user)).join(format!("{}.bg", style.key()))
}

/// A number that changes when any colour the picture uses changes (FNV-1a over the palette and the generator version).
pub fn palette_hash(style: Style, t: &Theme) -> u64 {
    hash_with(style, t, 0)
}

/// [`palette_hash`] with the identity of the picture the background is made from (0: none).
pub fn hash_with(style: Style, t: &Theme, picture: u64) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |b: u8| {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    };
    for b in GEN_VERSION.to_le_bytes().into_iter().chain(style.key().bytes()).chain(picture.to_le_bytes().into_iter().filter(|_| picture != 0)) {
        eat(b);
    }
    for c in [t.bg_top, t.bg_bottom, t.accent, t.card_sel, t.border, t.cyan, t.magenta] {
        for b in c {
            eat(b);
        }
    }
    h
}

const MAGIC: &[u8; 4] = b"IYBG";
const HEAD: usize = 4 + 4 + 8 + 4 + 4;

fn read_cache(path: &Path, hash: u64, w: u32, h: u32) -> Option<Vec<u8>> {
    let raw = std::fs::read(path).ok()?;
    if raw.len() != HEAD + w as usize * h as usize * 3 || &raw[..4] != MAGIC {
        return None;
    }
    let u32_at = |i: usize| u32::from_le_bytes(raw[i..i + 4].try_into().unwrap());
    if u32_at(4) != GEN_VERSION || u64::from_le_bytes(raw[8..16].try_into().unwrap()) != hash || u32_at(16) != w || u32_at(20) != h {
        return None;
    }
    let mut out = Vec::with_capacity(w as usize * h as usize * 4);
    for p in raw[HEAD..].chunks_exact(3) {
        out.extend_from_slice(&[p[0], p[1], p[2], 255]);
    }
    Some(out)
}

fn write_cache(path: &Path, hash: u64, w: u32, h: u32, rgba: &[u8]) {
    let mut raw = Vec::with_capacity(HEAD + rgba.len() / 4 * 3);
    raw.extend_from_slice(MAGIC);
    raw.extend_from_slice(&GEN_VERSION.to_le_bytes());
    raw.extend_from_slice(&hash.to_le_bytes());
    raw.extend_from_slice(&w.to_le_bytes());
    raw.extend_from_slice(&h.to_le_bytes());
    for p in rgba.chunks_exact(4) {
        raw.extend_from_slice(&p[..3]);
    }
    if let Some(parent) = path.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            return;
        }
    }
    let tmp = path.with_extension("tmp");
    // a folder that cannot be written only costs the next first use a new drawing; the picture itself is never missing
    if std::fs::write(&tmp, raw).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

/// The picture for this source at this size: the cached file when it matches (size, palette, generator), else drawn now and kept.
pub fn load_or_render(src: &Source, t: &Theme, w: u32, h: u32) -> Vec<u8> {
    load_or_render_with(src, t, w, h, None)
}

/// [`load_or_render`] from the Look's picture when there is one.
pub fn load_or_render_with(src: &Source, t: &Theme, w: u32, h: u32, master: Option<&Master>) -> Vec<u8> {
    let hash = hash_with(src.style, t, master.map_or(0, |m| m.id | 1));
    let path = cache_path(&src.dir, &src.user, src.style);
    if let Some(px) = read_cache(&path, hash, w, h) {
        return px;
    }
    let px = match master {
        Some(m) => render_from_master(m, t, w, h),
        None => render_capped(src.style, t, w, h, MAX_PIXELS),
    };
    write_cache(&path, hash, w, h, &px);
    px
}

// ------------------------------------------------------------------------------------------------------------ the drawing

type C3 = [f32; 3];

struct Pal {
    top: C3,
    bottom: C3,
    accent: C3,
    tint: C3,
    edge: C3,
    cyan: C3,
    magenta: C3,
    seed: u64,
}

fn c3(c: [u8; 4]) -> C3 {
    [c[0] as f32, c[1] as f32, c[2] as f32]
}

fn mix(a: C3, b: C3, t: f32) -> C3 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Sine of `t` turns, from a polynomial: the same answer on every machine (the standard library's may differ in the last bit).
fn sin(t: f32) -> f32 {
    let t = t - t.floor();
    let x = if t < 0.5 { t } else { t - 1.0 };
    let s = 8.0 * x * (1.0 - 2.0 * x.abs());
    0.775 * s + 0.225 * s * s.abs()
}

/// A small deterministic random stream.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
}

fn hash2(x: u32, y: u32, seed: u64) -> u32 {
    let mut v = (x as u64).wrapping_mul(0x9E37_79B1) ^ (y as u64).wrapping_mul(0x85EB_CA77) ^ seed;
    v ^= v >> 15;
    v = v.wrapping_mul(0x2C1B_3C6D);
    v ^= v >> 12;
    v = v.wrapping_mul(0x297A_2D39);
    v ^= v >> 15;
    v as u32
}

fn pal_of(style: Style, t: &Theme) -> Pal {
    Pal {
        top: c3(t.bg_top),
        bottom: c3(t.bg_bottom),
        accent: c3(t.accent),
        tint: c3(t.card_sel),
        edge: c3(t.border),
        cyan: c3(t.cyan),
        magenta: c3(t.magenta),
        seed: palette_hash(style, t) | 1,
    }
}

fn base(p: &Pal, u: f32, v: f32) -> C3 {
    mix(p.top, p.bottom, (0.82 * v + 0.18 * u).clamp(0.0, 1.0))
}

/// A soft round glow: 1 at the centre, 0 at the radius.
fn glow(u: f32, v: f32, aspect: f32, cx: f32, cy: f32, r: f32) -> f32 {
    let (dx, dy) = ((u - cx) * aspect, v - cy);
    let d = (dx * dx + dy * dy).sqrt() / r;
    let k = (1.0 - d).clamp(0.0, 1.0);
    k * k
}

/// The picture at exactly `w` by `h`: opaque RGBA, row after row.
pub fn render(style: Style, t: &Theme, w: u32, h: u32) -> Vec<u8> {
    let (wu, hu) = (w.max(1) as usize, h.max(1) as usize);
    let p = pal_of(style, t);
    let mut rng = Rng(p.seed);
    let aspect = wu as f32 / hu as f32;
    let (wf, hf) = (wu as f32, hu as f32);
    let edge_px = (hf * 0.012).max(1.5);

    // per-column ridges, worked out once
    let ridges = |count: usize, rng: &mut Rng, y0: f32, y1: f32, amp: f32, freq: f32| -> Vec<(Vec<f32>, f32)> {
        (0..count)
            .map(|i| {
                let f = i as f32 / (count.max(2) - 1) as f32;
                let (phase, ph2) = (rng.next(), rng.next());
                let fr = freq * (0.8 + 0.5 * rng.next());
                let a = amp * (0.7 + 0.6 * rng.next());
                let at = y0 + (y1 - y0) * f;
                let col: Vec<f32> = (0..wu).map(|x| (at + a * (sin(x as f32 / wf * fr + phase) + 0.35 * sin(x as f32 / wf * fr * 2.3 + ph2))) * hf).collect();
                (col, f)
            })
            .collect()
    };

    let mut out = vec![255u8; wu * hu * 4];
    let mut put = |x: usize, y: usize, c: C3| {
        let o = (y * wu + x) * 4;
        out[o] = c[0].clamp(0.0, 255.0).round() as u8;
        out[o + 1] = c[1].clamp(0.0, 255.0).round() as u8;
        out[o + 2] = c[2].clamp(0.0, 255.0).round() as u8;
    };

    match style {
        Style::Layered => {
            let hills = ridges(3, &mut rng, 0.50, 0.78, 0.07, 1.1);
            let g1 = (rng.next() * 0.5 + 0.1, rng.next() * 0.4 + 0.05);
            let g2 = (rng.next() * 0.4 + 0.5, rng.next() * 0.4 + 0.45);
            let (layer, amount) = ([p.tint, p.edge, p.accent], [0.30, 0.16, 0.08]);
            for y in 0..hu {
                let v = y as f32 / hf;
                for x in 0..wu {
                    let u = x as f32 / wf;
                    let mut c = base(&p, u, v);
                    c = mix(c, p.accent, 0.07 * glow(u, v, aspect, g1.0, g1.1, 0.55));
                    c = mix(c, p.tint, 0.20 * glow(u, v, aspect, g2.0, g2.1, 0.60));
                    for (i, (col, _)) in hills.iter().enumerate() {
                        let cover = smooth(0.0, edge_px, y as f32 - col[x]);
                        c = mix(c, layer[i], amount[i] * cover);
                    }
                    put(x, y, c);
                }
            }
        }
        Style::Glows => {
            let spots: Vec<(f32, f32, f32, C3, f32)> = [(p.accent, 0.20), (p.cyan, 0.15), (p.magenta, 0.14), (p.tint, 0.24)]
                .into_iter()
                .map(|(col, k)| (rng.next(), rng.next(), 0.5 + 0.3 * rng.next(), col, k))
                .collect();
            for y in 0..hu {
                let v = y as f32 / hf;
                for x in 0..wu {
                    let u = x as f32 / wf;
                    let mut c = base(&p, u, v);
                    for (cx, cy, r, col, k) in &spots {
                        c = mix(c, *col, k * glow(u, v, aspect, *cx, *cy, *r));
                    }
                    let (dx, dy) = (u - 0.5, v - 0.5);
                    c = mix(c, p.bottom, 0.5 * (dx * dx + dy * dy).min(0.5));
                    put(x, y, c);
                }
            }
        }
        Style::Grid => {
            let step = (hu / 45).max(12);
            let thick = (hu / 1080).max(1);
            let line = |n: usize| -> f32 {
                let m = n % step;
                if m < thick {
                    if (n / step) % 5 == 0 {
                        0.14
                    } else {
                        0.06
                    }
                } else {
                    0.0
                }
            };
            let (cx, cy) = (rng.next() * 0.3 + 0.35, rng.next() * 0.3 + 0.35);
            for y in 0..hu {
                let v = y as f32 / hf;
                let ly = line(y);
                for x in 0..wu {
                    let u = x as f32 / wf;
                    let mut c = base(&p, u, v);
                    c = mix(c, p.accent, 0.06 * glow(u, v, aspect, cx, cy, 0.7));
                    let k = line(x).max(ly);
                    if k > 0.0 {
                        c = mix(c, p.accent, k);
                    }
                    put(x, y, c);
                }
            }
        }
        Style::Waves => {
            let waves = ridges(6, &mut rng, 0.30, 0.88, 0.035, 1.4);
            let tone = [p.tint, p.accent, p.edge, p.tint, p.accent, p.edge];
            let amount = [0.30, 0.07, 0.20, 0.30, 0.07, 0.20];
            let band = hf * 0.075;
            let soft = (hf * 0.02).max(2.0);
            for y in 0..hu {
                let v = y as f32 / hf;
                for x in 0..wu {
                    let u = x as f32 / wf;
                    let mut c = base(&p, u, v);
                    for (i, (col, _)) in waves.iter().enumerate() {
                        let d = y as f32 - col[x];
                        let cover = smooth(0.0, soft, d) * (1.0 - smooth(band, band + soft, d));
                        c = mix(c, tone[i], amount[i] * cover);
                    }
                    put(x, y, c);
                }
            }
        }
        Style::Grain => {
            let seed = p.seed;
            for y in 0..hu {
                let v = y as f32 / hf;
                for x in 0..wu {
                    let u = x as f32 / wf;
                    let mut c = base(&p, u, v);
                    let fine = (hash2(x as u32, y as u32, seed) & 255) as f32 / 255.0 - 0.5;
                    let fibre = (hash2((x / 14) as u32, y as u32, seed ^ 0x55) & 255) as f32 / 255.0 - 0.5;
                    let n = fine * 7.0 + fibre * 5.0;
                    let (dx, dy) = (u - 0.5, v - 0.5);
                    c = mix(c, p.edge, 0.45 * (dx * dx + dy * dy).min(0.5));
                    put(x, y, [c[0] + n, c[1] + n, c[2] + n]);
                }
            }
        }
    }
    out
}

/// [`render`], but a size over `max_pixels` is drawn at a whole fraction of itself and enlarged by repeating pixels.
pub fn render_capped(style: Style, t: &Theme, w: u32, h: u32, max_pixels: usize) -> Vec<u8> {
    let (w, h) = (w.max(1), h.max(1));
    let mut f = 1u32;
    while ((w / f).max(1) as usize) * ((h / f).max(1) as usize) > max_pixels && f < 64 {
        f += 1;
    }
    if f == 1 {
        return render(style, t, w, h);
    }
    let (sw, sh) = ((w / f).max(1), (h / f).max(1));
    let small = render(style, t, sw, sh);
    let mut out = vec![255u8; w as usize * h as usize * 4];
    for y in 0..h as usize {
        let sy = (y / f as usize).min(sh as usize - 1);
        for x in 0..w as usize {
            let sx = (x / f as usize).min(sw as usize - 1);
            let (o, s) = ((y * w as usize + x) * 4, (sy * sw as usize + sx) * 4);
            out[o..o + 4].copy_from_slice(&small[s..s + 4]);
        }
    }
    out
}

// -------------------------------------------------------------------------------------------------------------- PNG out

/// A PNG file of opaque RGBA (stored blocks, no compression: for the contact sheet and for people who want to look at a background).
pub fn to_png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    fn crc(data: &[u8]) -> u32 {
        let mut c = 0xffff_ffffu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc(&body).to_be_bytes());
    }
    let mut raw = Vec::with_capacity((w as usize * 3 + 1) * h as usize);
    for row in rgba.chunks_exact(w as usize * 4).take(h as usize) {
        raw.push(0);
        for p in row.chunks_exact(4) {
            raw.extend_from_slice(&p[..3]);
        }
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (i, b) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        z.extend_from_slice(&(b.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(b.len() as u16)).to_le_bytes());
        z.extend_from_slice(b);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

#[cfg(test)]
#[path = "lookbg_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "lookbg_master_tests.rs"]
mod master_tests;
