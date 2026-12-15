//! Motion for work in progress (F-SDK-327): a spinner that turns, a bar that slides, and the pace at which an app asks the host for a new frame while
//! something moves. Everything is a function of the host's clock (`UiCx::now_ms`), never of a thread or a timer of the app's own, so a test moves the clock
//! and compares pictures. Nothing moves in the High contrast theme or when the person's skin has motion reduced: the spinner is a still arc and the bar a still
//! segment, which say the same thing in a different way.
//!
//! An app that draws motion answers [`crate::app::UiApp::wants_frames`] (true while something moves, the shell then asks for frames), and an app that
//! paces its own redraws uses [`Pacer::due`]: true about ten times a second while something moves, never otherwise, so an idle screen stays idle.

use crate::canvas::Canvas;
use crate::geom::{Color, Rect};
use crate::size::Metrics;
use crate::theme::Theme;
use crate::tokens::Line;

/// A new frame is asked for this often while something moves, in milliseconds (about ten a second).
pub const FRAME_MS: u64 = 100;
/// One turn of the spinner, in milliseconds.
const TURN_MS: f32 = 1800.0;
/// The pieces the arc of the spinner is drawn in, how much of a turn it covers (in radians) and the least and most of its opacity (of 255).
const PIECES: usize = 10;
const SWEEP: f32 = 4.4;
const OPAQUE: f32 = 255.0;
const FADE_FROM: f32 = 60.0;
const FADE_SPAN: f32 = 190.0;
/// The share of the bar the sliding segment fills, and how long it takes to cross, in milliseconds.
const SEGMENT: f32 = 0.3;
const CROSS_MS: u64 = 1600;
/// The still segment of a bar that waits (a quiet job): its share of the bar.
const WAITING: f32 = 0.12;

/// Do things move at all: the skin's motion is on and the theme draws effects.
pub fn moves(th: &Theme, m: &Metrics) -> bool {
    m.tokens.animates() && crate::effects::live(th)
}

/// Asks for a frame about ten times a second while `active`, and not at all otherwise.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pacer {
    last: Option<u64>,
}

impl Pacer {
    pub fn new() -> Pacer {
        Pacer::default()
    }

    /// Is a new frame due at the host's `now_ms`? An inactive pacer says no and starts over the next time it is active (its first frame is at once).
    pub fn due(&mut self, now_ms: u64, active: bool) -> bool {
        if !active {
            self.last = None;
            return false;
        }
        match self.last {
            Some(l) if now_ms.saturating_sub(l) < FRAME_MS => false,
            _ => {
                self.last = Some(now_ms);
                true
            }
        }
    }
}

fn with_alpha(c: Color, a: f32) -> Color {
    [c[0], c[1], c[2], a.clamp(0.0, OPAQUE) as u8]
}

/// A spinner of radius `r` around (`cx`, `cy`): an arc whose tail fades, turning once in 1.8 seconds of the host's clock. `turning` false draws it still
/// (a job that has gone quiet, or a skin with motion off).
pub fn spinner(c: &mut dyn Canvas, th: &Theme, m: &Metrics, (cx, cy): (f32, f32), r: f32, now_ms: u64, turning: bool, col: Color) {
    let a0 = if turning && moves(th, m) { (now_ms as f32 / TURN_MS).fract() * std::f32::consts::TAU } else { 0.0 };
    let w = m.line(Line::Thick);
    let mut prev = (cx + a0.cos() * r, cy + a0.sin() * r);
    for k in 1..=PIECES {
        let t = k as f32 / PIECES as f32;
        let a = a0 + SWEEP * t;
        let p = (cx + a.cos() * r, cy + a.sin() * r);
        c.line(prev.0, prev.1, p.0, p.1, w, with_alpha(col, FADE_FROM + FADE_SPAN * t));
        prev = p;
    }
}

/// The segment of `bar` that is lit at `now_ms`: it enters at the left, crosses and leaves at the right, then starts again; still at the left when nothing
/// moves. Its width is a share of the bar.
pub fn slide(bar: Rect, now_ms: u64, moving: bool) -> Rect {
    let seg = bar.w * SEGMENT;
    if !moving {
        return Rect::new(bar.x, bar.y, bar.w * WAITING, bar.h);
    }
    let travel = bar.w + seg;
    let at = (now_ms % CROSS_MS) as f32 / CROSS_MS as f32 * travel - seg;
    Rect::new(bar.x + at, bar.y, seg, bar.h)
}

/// A bar of work whose size is not known: the track, and the segment that slides along it (clipped to the track). `moving` false (the job is quiet, or
/// the skin has motion off) draws a still short segment instead.
pub fn sliding_bar(c: &mut dyn Canvas, th: &Theme, m: &Metrics, bar: Rect, now_ms: u64, moving: bool, col: Color) {
    c.rrect(bar, bar.h / 2.0, th.well);
    let lit = slide(bar, now_ms, moving && moves(th, m));
    c.clipped(bar, &mut |c: &mut dyn Canvas| c.rrect(lit, bar.h / 2.0, col));
}
