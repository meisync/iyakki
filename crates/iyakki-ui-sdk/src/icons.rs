//! Icons as SDK paths (F-SDK-365): the 41 icons of the older toolkit (`iyakki-uikit` `gfx.rs` `Icon`, drawn there with its own pixel code) and a few
//! small ones for buttons, each a list of shapes in a unit box, drawn with [`Canvas::path`], so every canvas (the pixels of the device, a recorded display
//! list for a browser or a client, a test) draws them the same way with no new operation. An app asks by name:
//!
//! ```text
//! c.icon("settings", Rect::new(x, y, 24.0, 24.0), th.text);                      // the default of Canvas::icon draws the paths
//! icons::icon_button(c, th, &m, rect, "chat", "Open Chat", action);               // a button with an icon and a name for a screen reader
//! ```
//!
//! An icon is a line drawing (strokes and a few filled dots) in one colour, in the largest square that fits the rectangle, centred; the stroke is
//! 7.5 percent of the side, never thinner than a point and a half. A name that is not in [`NAMES`] draws nothing (and [`draw`] says so). The volume icon
//! has five states: `volume-0` (muted, a cross), `volume-1` to `volume-3` (one to three waves) and `volume-4` (no sound output, slashed); `volume` is `volume-3`.
//! The shapes are plain data ([`shapes`]), so a renderer without paths, or a test, can read them.

use crate::canvas::Canvas;
use crate::geom::{Color, Rect};
use crate::path::Seg;

/// One drawn piece of an icon, in a box from (0, 0) to (1, 1): a stroked line or a filled shape.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub segs: Vec<Seg>,
    pub fill: bool,
}

/// Every icon name. The first 45 are the older toolkit's 41 icons (its volume icon has five states, so here it is `volume-0` to `volume-4`); the next seven are small ones for buttons and the next twelve are for the Voice toolbars (record, stop, copy, trash, undo, translate, send, play, pause, shorten, formal, chevron-left) the next five for the Lab (picture, eye, video, screen, compare) and `newspaper` for the News icon of the Stocks widget (lane stocksnews).
pub const NAMES: [&str; 70] = [
    "chat", "rag", "mcp", "cli", "users", "lock", "power", "logout", "settings", "clipboard", "mic", "speaker", "runs", "edit", "browser", "camera", "mesh", "k8s", "radio", "scan", "skills", "usage", "calendar", "system", "media", "ide", "bell", "data", "tales",
    "store", "dash", "flows", "devices", "disks", "lab", "git", "doctor", "checkup", "learn", "home", "volume-0", "volume-1", "volume-2", "volume-3", "volume-4", "close", "check", "plus", "minus", "search", "chevron-right", "chevron-down",
    "record", "stop", "copy", "trash", "undo", "translate", "send", "play", "pause", "shorten", "formal", "chevron-left",
    "picture", "eye", "video", "screen", "compare",
    "newspaper",
];

/// The stroke as a share of the side, and the thinnest stroke.
const STROKE_K: f32 = 0.075;
const MIN_STROKE: f32 = 1.5;
/// A circle as four cubic curves: the distance of the control points from the ends, in radii.
const KAPPA: f32 = 0.5523;
const TAU: f32 = std::f32::consts::TAU;
/// The step of an arc (in turns), the teeth of a gear, the spokes of the wheel, the points of a star.
const ARC_STEP: f32 = 0.04;
const GEAR_TEETH: usize = 8;
const WHEEL_SPOKES: usize = 7;
const STAR_POINTS: usize = 5;

pub(crate) fn open(pts: &[(f32, f32)]) -> Shape {
    let mut segs = vec![Seg::Move(pts[0].0, pts[0].1)];
    segs.extend(pts[1..].iter().map(|p| Seg::Line(p.0, p.1)));
    Shape { segs, fill: false }
}

pub(crate) fn closed(pts: &[(f32, f32)]) -> Shape {
    let mut s = open(pts);
    s.segs.push(Seg::Close);
    s
}

pub(crate) fn circle(cx: f32, cy: f32, r: f32) -> Shape {
    let k = r * KAPPA;
    Shape {
        segs: vec![
            Seg::Move(cx + r, cy),
            Seg::Cubic(cx + r, cy + k, cx + k, cy + r, cx, cy + r),
            Seg::Cubic(cx - k, cy + r, cx - r, cy + k, cx - r, cy),
            Seg::Cubic(cx - r, cy - k, cx - k, cy - r, cx, cy - r),
            Seg::Cubic(cx + k, cy - r, cx + r, cy - k, cx + r, cy),
            Seg::Close,
        ],
        fill: false,
    }
}

pub(crate) fn dot(cx: f32, cy: f32, r: f32) -> Shape {
    Shape { fill: true, ..circle(cx, cy, r) }
}

pub(crate) fn rrect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Shape {
    Shape {
        segs: vec![
            Seg::Move(x + r, y),
            Seg::Line(x + w - r, y),
            Seg::Quad(x + w, y, x + w, y + r),
            Seg::Line(x + w, y + h - r),
            Seg::Quad(x + w, y + h, x + w - r, y + h),
            Seg::Line(x + r, y + h),
            Seg::Quad(x, y + h, x, y + h - r),
            Seg::Line(x, y + r),
            Seg::Quad(x, y, x + r, y),
            Seg::Close,
        ],
        fill: false,
    }
}

/// A point on a circle: `t` in turns, 0 at the right, a quarter turn at the bottom (the y axis points down).
fn at(cx: f32, cy: f32, r: f32, t: f32) -> (f32, f32) {
    (cx + r * (t * TAU).cos(), cy + r * (t * TAU).sin())
}

/// An open arc of a circle from turn `t0` to turn `t1`.
pub(crate) fn arc(cx: f32, cy: f32, r: f32, t0: f32, t1: f32) -> Shape {
    let n = (((t1 - t0).abs() / ARC_STEP).ceil() as usize).max(2);
    let pts: Vec<(f32, f32)> = (0..=n).map(|i| at(cx, cy, r, t0 + (t1 - t0) * i as f32 / n as f32)).collect();
    open(&pts)
}

pub(crate) fn curve(segs: Vec<Seg>) -> Shape {
    Shape { segs, fill: false }
}

/// The shapes of an icon, or `None` for a name that is not one.
pub fn shapes(name: &str) -> Option<Vec<Shape>> {
    let v = match name {
        "chat" => vec![rrect(0.1, 0.15, 0.8, 0.55, 0.12), open(&[(0.3, 0.7), (0.25, 0.88), (0.5, 0.7)]), dot(0.33, 0.43, 0.04), dot(0.5, 0.43, 0.04), dot(0.67, 0.43, 0.04)],
        "rag" => vec![closed(&[(0.18, 0.1), (0.52, 0.1), (0.68, 0.26), (0.68, 0.78), (0.18, 0.78)]), open(&[(0.28, 0.36), (0.48, 0.36)]), open(&[(0.28, 0.5), (0.56, 0.5)]), circle(0.68, 0.68, 0.14), open(&[(0.78, 0.78), (0.92, 0.92)])],
        "mcp" => {
            let nodes = [(0.18, 0.2), (0.82, 0.2), (0.18, 0.8), (0.82, 0.8)];
            let mut v = vec![dot(0.5, 0.5, 0.08)];
            for (x, y) in nodes {
                v.push(open(&[(0.5, 0.5), (x, y)]));
                v.push(circle(x, y, 0.07));
            }
            v
        }
        "cli" => vec![rrect(0.08, 0.15, 0.84, 0.7, 0.1), open(&[(0.25, 0.38), (0.4, 0.5), (0.25, 0.62)]), open(&[(0.5, 0.65), (0.7, 0.65)])],
        "users" => vec![
            circle(0.35, 0.32, 0.12),
            curve(vec![Seg::Move(0.12, 0.82), Seg::Quad(0.12, 0.55, 0.35, 0.55), Seg::Quad(0.58, 0.55, 0.58, 0.82)]),
            circle(0.7, 0.35, 0.1),
            curve(vec![Seg::Move(0.66, 0.58), Seg::Quad(0.88, 0.58, 0.88, 0.82)]),
        ],
        "lock" => vec![rrect(0.2, 0.45, 0.6, 0.4, 0.08), curve(vec![Seg::Move(0.32, 0.45), Seg::Line(0.32, 0.35), Seg::Cubic(0.32, 0.12, 0.68, 0.12, 0.68, 0.35), Seg::Line(0.68, 0.45)]), dot(0.5, 0.65, 0.05)],
        "power" => vec![arc(0.5, 0.55, 0.32, -0.1667, 0.6667), open(&[(0.5, 0.12), (0.5, 0.5)])],
        "logout" => vec![open(&[(0.45, 0.15), (0.15, 0.15), (0.15, 0.85), (0.45, 0.85)]), open(&[(0.35, 0.5), (0.85, 0.5)]), open(&[(0.65, 0.3), (0.85, 0.5), (0.65, 0.7)])],
        "settings" => {
            let mut pts = Vec::new();
            for k in 0..GEAR_TEETH {
                let a = k as f32 / GEAR_TEETH as f32;
                for (dt, r) in [(-0.034, 0.3), (-0.022, 0.42), (0.022, 0.42), (0.034, 0.3)] {
                    pts.push(at(0.5, 0.5, r, a + dt));
                }
            }
            vec![closed(&pts), circle(0.5, 0.5, 0.13)]
        }
        "clipboard" => vec![rrect(0.2, 0.15, 0.6, 0.75, 0.08), rrect(0.38, 0.08, 0.24, 0.12, 0.04), open(&[(0.32, 0.45), (0.68, 0.45)]), open(&[(0.32, 0.6), (0.68, 0.6)]), open(&[(0.32, 0.75), (0.55, 0.75)])],
        "mic" => vec![rrect(0.38, 0.1, 0.24, 0.45, 0.12), arc(0.5, 0.45, 0.25, 0.0, 0.5), open(&[(0.5, 0.7), (0.5, 0.88)]), open(&[(0.35, 0.88), (0.65, 0.88)])],
        "speaker" => vec![closed(&[(0.15, 0.4), (0.3, 0.4), (0.5, 0.22), (0.5, 0.78), (0.3, 0.6), (0.15, 0.6)]), arc(0.5, 0.5, 0.2, -0.125, 0.125), arc(0.5, 0.5, 0.33, -0.125, 0.125)],
        "runs" => vec![circle(0.5, 0.5, 0.38), closed(&[(0.42, 0.32), (0.42, 0.68), (0.7, 0.5)])],
        "edit" => vec![closed(&[(0.22, 0.78), (0.28, 0.58), (0.66, 0.2), (0.8, 0.34), (0.42, 0.72)]), open(&[(0.58, 0.28), (0.72, 0.42)]), open(&[(0.2, 0.88), (0.5, 0.88)])],
        "browser" => vec![
            circle(0.5, 0.5, 0.38),
            open(&[(0.12, 0.5), (0.88, 0.5)]),
            curve(vec![Seg::Move(0.5, 0.12), Seg::Cubic(0.25, 0.3, 0.25, 0.7, 0.5, 0.88)]),
            curve(vec![Seg::Move(0.5, 0.12), Seg::Cubic(0.75, 0.3, 0.75, 0.7, 0.5, 0.88)]),
        ],
        "camera" => vec![rrect(0.1, 0.3, 0.8, 0.55, 0.08), closed(&[(0.35, 0.3), (0.4, 0.18), (0.6, 0.18), (0.65, 0.3)]), circle(0.5, 0.58, 0.15)],
        "mesh" => vec![closed(&[(0.5, 0.18), (0.15, 0.8), (0.85, 0.8)]), dot(0.5, 0.18, 0.08), dot(0.15, 0.8, 0.08), dot(0.85, 0.8, 0.08)],
        "k8s" => {
            let mut v = vec![circle(0.5, 0.5, 0.33), circle(0.5, 0.5, 0.08)];
            for k in 0..WHEEL_SPOKES {
                let t = k as f32 / WHEEL_SPOKES as f32 - 0.25;
                v.push(open(&[at(0.5, 0.5, 0.08, t), at(0.5, 0.5, 0.43, t)]));
            }
            v
        }
        "radio" => vec![rrect(0.1, 0.35, 0.8, 0.5, 0.08), open(&[(0.3, 0.35), (0.75, 0.12)]), circle(0.35, 0.6, 0.1), open(&[(0.55, 0.55), (0.78, 0.55)]), open(&[(0.55, 0.68), (0.78, 0.68)])],
        "scan" => vec![
            open(&[(0.15, 0.35), (0.15, 0.15), (0.35, 0.15)]),
            open(&[(0.65, 0.15), (0.85, 0.15), (0.85, 0.35)]),
            open(&[(0.85, 0.65), (0.85, 0.85), (0.65, 0.85)]),
            open(&[(0.35, 0.85), (0.15, 0.85), (0.15, 0.65)]),
            open(&[(0.15, 0.5), (0.85, 0.5)]),
        ],
        "skills" => {
            let mut pts = Vec::new();
            for k in 0..STAR_POINTS * 2 {
                let r = if k % 2 == 0 { 0.42 } else { 0.18 };
                pts.push(at(0.5, 0.55, r, k as f32 / (STAR_POINTS * 2) as f32 - 0.25));
            }
            vec![closed(&pts)]
        }
        "usage" => vec![open(&[(0.12, 0.86), (0.88, 0.86)]), rrect(0.2, 0.5, 0.14, 0.32, 0.02), rrect(0.43, 0.3, 0.14, 0.52, 0.02), rrect(0.66, 0.14, 0.14, 0.68, 0.02)],
        "calendar" => vec![
            rrect(0.12, 0.2, 0.76, 0.68, 0.08),
            open(&[(0.12, 0.42), (0.88, 0.42)]),
            open(&[(0.32, 0.1), (0.32, 0.28)]),
            open(&[(0.68, 0.1), (0.68, 0.28)]),
            dot(0.32, 0.58, 0.04),
            dot(0.5, 0.58, 0.04),
            dot(0.68, 0.58, 0.04),
            dot(0.32, 0.74, 0.04),
            dot(0.5, 0.74, 0.04),
        ],
        "system" => vec![rrect(0.1, 0.15, 0.8, 0.55, 0.06), open(&[(0.5, 0.7), (0.5, 0.85)]), open(&[(0.3, 0.85), (0.7, 0.85)])],
        "media" => vec![rrect(0.1, 0.2, 0.8, 0.6, 0.1), closed(&[(0.43, 0.35), (0.43, 0.65), (0.68, 0.5)])],
        "ide" => vec![open(&[(0.35, 0.25), (0.12, 0.5), (0.35, 0.75)]), open(&[(0.65, 0.25), (0.88, 0.5), (0.65, 0.75)]), open(&[(0.56, 0.2), (0.44, 0.8)])],
        "bell" => vec![
            curve(vec![Seg::Move(0.2, 0.75), Seg::Line(0.28, 0.75), Seg::Cubic(0.28, 0.5, 0.3, 0.25, 0.5, 0.22), Seg::Cubic(0.7, 0.25, 0.72, 0.5, 0.72, 0.75), Seg::Line(0.8, 0.75), Seg::Close]),
            open(&[(0.5, 0.12), (0.5, 0.22)]),
            arc(0.5, 0.78, 0.08, 0.0, 0.5),
        ],
        "data" => vec![
            curve(vec![Seg::Move(0.2, 0.25), Seg::Cubic(0.2, 0.08, 0.8, 0.08, 0.8, 0.25), Seg::Cubic(0.8, 0.42, 0.2, 0.42, 0.2, 0.25), Seg::Close]),
            curve(vec![Seg::Move(0.2, 0.25), Seg::Line(0.2, 0.75), Seg::Cubic(0.2, 0.92, 0.8, 0.92, 0.8, 0.75), Seg::Line(0.8, 0.25)]),
            curve(vec![Seg::Move(0.2, 0.5), Seg::Cubic(0.2, 0.67, 0.8, 0.67, 0.8, 0.5)]),
        ],
        "tales" => vec![closed(&[(0.15, 0.2), (0.5, 0.28), (0.85, 0.2), (0.85, 0.78), (0.5, 0.86), (0.15, 0.78)]), open(&[(0.5, 0.28), (0.5, 0.86)])],
        "store" => vec![open(&[(0.12, 0.4), (0.18, 0.15), (0.82, 0.15), (0.88, 0.4), (0.12, 0.4)]), rrect(0.16, 0.4, 0.68, 0.45, 0.02), rrect(0.42, 0.58, 0.16, 0.27, 0.02)],
        "dash" => vec![rrect(0.12, 0.12, 0.34, 0.4, 0.05), rrect(0.54, 0.12, 0.34, 0.22, 0.05), rrect(0.12, 0.6, 0.34, 0.26, 0.05), rrect(0.54, 0.42, 0.34, 0.44, 0.05)],
        "flows" => vec![
            rrect(0.08, 0.4, 0.22, 0.2, 0.04),
            rrect(0.7, 0.15, 0.22, 0.2, 0.04),
            rrect(0.7, 0.65, 0.22, 0.2, 0.04),
            open(&[(0.3, 0.5), (0.5, 0.5), (0.5, 0.25), (0.7, 0.25)]),
            open(&[(0.5, 0.5), (0.5, 0.75), (0.7, 0.75)]),
        ],
        "devices" => vec![rrect(0.06, 0.2, 0.62, 0.45, 0.05), open(&[(0.37, 0.65), (0.37, 0.8)]), open(&[(0.22, 0.8), (0.52, 0.8)]), rrect(0.76, 0.38, 0.18, 0.42, 0.04)],
        "disks" => vec![rrect(0.1, 0.3, 0.8, 0.4, 0.08), dot(0.76, 0.5, 0.04), open(&[(0.22, 0.5), (0.5, 0.5)])],
        "lab" => vec![closed(&[(0.4, 0.12), (0.4, 0.42), (0.14, 0.82), (0.86, 0.82), (0.6, 0.42), (0.6, 0.12)]), open(&[(0.33, 0.12), (0.67, 0.12)]), open(&[(0.28, 0.64), (0.72, 0.64)])],
        "git" => vec![
            open(&[(0.3, 0.27), (0.3, 0.73)]),
            curve(vec![Seg::Move(0.3, 0.6), Seg::Cubic(0.3, 0.45, 0.7, 0.55, 0.7, 0.42)]),
            circle(0.3, 0.2, 0.07),
            circle(0.3, 0.8, 0.07),
            circle(0.7, 0.35, 0.07),
        ],
        "doctor" => vec![rrect(0.1, 0.3, 0.8, 0.55, 0.1), open(&[(0.38, 0.3), (0.38, 0.18), (0.62, 0.18), (0.62, 0.3)]), open(&[(0.5, 0.45), (0.5, 0.7)]), open(&[(0.38, 0.58), (0.62, 0.58)])],
        "checkup" => vec![rrect(0.2, 0.15, 0.6, 0.75, 0.08), rrect(0.38, 0.08, 0.24, 0.12, 0.04), open(&[(0.33, 0.55), (0.46, 0.68), (0.68, 0.4)])],
        "learn" => vec![
            closed(&[(0.5, 0.2), (0.92, 0.4), (0.5, 0.6), (0.08, 0.4)]),
            open(&[(0.25, 0.5), (0.25, 0.68)]),
            curve(vec![Seg::Move(0.25, 0.68), Seg::Quad(0.5, 0.86, 0.75, 0.68)]),
            open(&[(0.75, 0.5), (0.75, 0.68)]),
            open(&[(0.92, 0.4), (0.92, 0.66)]),
        ],
        "home" => vec![open(&[(0.12, 0.48), (0.5, 0.15), (0.88, 0.48)]), open(&[(0.22, 0.42), (0.22, 0.85), (0.78, 0.85), (0.78, 0.42)]), rrect(0.42, 0.55, 0.16, 0.3, 0.02)],
        "volume" | "volume-3" | "volume-2" | "volume-1" | "volume-0" | "volume-4" => {
            let level = match name {
                "volume-0" => 0,
                "volume-1" => 1,
                "volume-2" => 2,
                "volume-4" => 4,
                _ => 3,
            };
            let mut v = vec![closed(&[(0.1, 0.4), (0.25, 0.4), (0.45, 0.22), (0.45, 0.78), (0.25, 0.6), (0.1, 0.6)])];
            match level {
                0 => {
                    v.push(open(&[(0.6, 0.4), (0.85, 0.65)]));
                    v.push(open(&[(0.85, 0.4), (0.6, 0.65)]));
                }
                4 => v.push(open(&[(0.15, 0.15), (0.85, 0.85)])),
                n => {
                    for i in 1..=n {
                        v.push(arc(0.45, 0.5, 0.12 * i as f32 + 0.03, -0.1, 0.1));
                    }
                }
            }
            v
        }
        "close" => vec![open(&[(0.22, 0.22), (0.78, 0.78)]), open(&[(0.78, 0.22), (0.22, 0.78)])],
        "check" => vec![open(&[(0.2, 0.55), (0.42, 0.75), (0.8, 0.28)])],
        "plus" => vec![open(&[(0.5, 0.2), (0.5, 0.8)]), open(&[(0.2, 0.5), (0.8, 0.5)])],
        "minus" => vec![open(&[(0.2, 0.5), (0.8, 0.5)])],
        "search" => vec![circle(0.43, 0.43, 0.26), open(&[(0.62, 0.62), (0.85, 0.85)])],
        "chevron-right" => vec![open(&[(0.35, 0.2), (0.65, 0.5), (0.35, 0.8)])],
        "chevron-down" => vec![open(&[(0.2, 0.35), (0.5, 0.65), (0.8, 0.35)])],
        "chevron-left" => vec![open(&[(0.65, 0.2), (0.35, 0.5), (0.65, 0.8)])],
        // the Voice toolbars (lane voiceicons): a recording dot in its ring, a stop square, two sheets, a bin, an arrow turning back, a letter and a
        // foreign sign, an arrow in flight, a play triangle, two bars, a line that is cut short, a tie
        "record" => vec![circle(0.5, 0.5, 0.38), dot(0.5, 0.5, 0.2)],
        "stop" => vec![Shape { fill: true, ..rrect(0.22, 0.22, 0.56, 0.56, 0.06) }],
        "copy" => vec![rrect(0.34, 0.34, 0.52, 0.56, 0.06), open(&[(0.24, 0.66), (0.14, 0.66), (0.14, 0.1), (0.6, 0.1), (0.6, 0.34)])],
        "trash" => vec![open(&[(0.14, 0.26), (0.86, 0.26)]), open(&[(0.38, 0.26), (0.38, 0.14), (0.62, 0.14), (0.62, 0.26)]), open(&[(0.24, 0.26), (0.28, 0.88), (0.72, 0.88), (0.76, 0.26)]), open(&[(0.42, 0.42), (0.42, 0.72)]), open(&[(0.58, 0.42), (0.58, 0.72)])],
        "undo" => vec![open(&[(0.3, 0.16), (0.14, 0.34), (0.32, 0.5)]), curve(vec![Seg::Move(0.14, 0.34), Seg::Line(0.55, 0.34), Seg::Cubic(0.88, 0.34, 0.88, 0.84, 0.55, 0.84), Seg::Line(0.3, 0.84)])],
        "translate" => vec![open(&[(0.1, 0.22), (0.58, 0.22)]), open(&[(0.34, 0.12), (0.34, 0.22)]), open(&[(0.18, 0.22), (0.3, 0.46), (0.5, 0.58)]), open(&[(0.5, 0.22), (0.34, 0.46), (0.14, 0.58)]), open(&[(0.5, 0.88), (0.66, 0.42), (0.82, 0.88)]), open(&[(0.56, 0.72), (0.76, 0.72)])],
        "send" => vec![closed(&[(0.1, 0.5), (0.9, 0.14), (0.7, 0.86)]), open(&[(0.1, 0.5), (0.46, 0.56), (0.9, 0.14)])],
        "play" => vec![Shape { fill: true, ..closed(&[(0.28, 0.16), (0.8, 0.5), (0.28, 0.84)]) }],
        "pause" => vec![Shape { fill: true, ..rrect(0.24, 0.18, 0.18, 0.64, 0.04) }, Shape { fill: true, ..rrect(0.58, 0.18, 0.18, 0.64, 0.04) }],
        "shorten" => vec![open(&[(0.12, 0.24), (0.88, 0.24)]), open(&[(0.12, 0.5), (0.7, 0.5)]), open(&[(0.12, 0.76), (0.46, 0.76)])],
        "formal" => vec![closed(&[(0.3, 0.16), (0.7, 0.16), (0.5, 0.34)]), closed(&[(0.5, 0.34), (0.38, 0.5), (0.5, 0.86), (0.62, 0.5)])],
        // the Lab toolbars (lane labcam): a picture with a sun and hills, an eye, a film camera, a monitor on a stand, two pictures side by side
        "picture" => vec![rrect(0.1, 0.18, 0.8, 0.64, 0.08), dot(0.33, 0.4, 0.07), open(&[(0.14, 0.76), (0.4, 0.52), (0.58, 0.68), (0.7, 0.58), (0.86, 0.74)])],
        "eye" => vec![curve(vec![Seg::Move(0.08, 0.5), Seg::Quad(0.5, 0.08, 0.92, 0.5), Seg::Quad(0.5, 0.92, 0.08, 0.5), Seg::Close]), circle(0.5, 0.5, 0.14)],
        "video" => vec![rrect(0.08, 0.26, 0.56, 0.48, 0.07), closed(&[(0.64, 0.46), (0.92, 0.3), (0.92, 0.7), (0.64, 0.54)])],
        "screen" => vec![rrect(0.08, 0.15, 0.84, 0.56, 0.07), open(&[(0.5, 0.71), (0.5, 0.85)]), open(&[(0.3, 0.86), (0.7, 0.86)])],
        "compare" => vec![rrect(0.08, 0.2, 0.36, 0.6, 0.05), rrect(0.56, 0.2, 0.36, 0.6, 0.05), open(&[(0.46, 0.5), (0.54, 0.5)])],
        // the News icon of the Stocks widget (lane stocksnews): a sheet, a picture block, two short lines at its right and one long line under both
        "newspaper" => vec![rrect(0.1, 0.16, 0.8, 0.68, 0.06), Shape { fill: true, ..rrect(0.22, 0.3, 0.2, 0.2, 0.02) }, open(&[(0.52, 0.34), (0.78, 0.34)]), open(&[(0.52, 0.5), (0.78, 0.5)]), open(&[(0.22, 0.68), (0.78, 0.68)])],
        // the Settings navigation's extra glyphs (navicons.rs)
        _ => return crate::navicons::shapes(name),
    };
    Some(v)
}

/// Draw the icon `name` in the largest square that fits `r` (centred), in colour `c`, with [`Canvas::path`]. Returns whether the name is one.
pub fn draw<C: Canvas + ?Sized>(canvas: &mut C, name: &str, r: Rect, c: Color) -> bool {
    draw_weighted(canvas, name, r, c, 1.0)
}

/// [`draw`] with the stroke scaled by `weight` (the skin's `icon_weight`, 1 is the usual stroke; kept between 0.5 and 2, never thinner than a point and a half).
pub fn draw_weighted<C: Canvas + ?Sized>(canvas: &mut C, name: &str, r: Rect, c: Color, weight: f32) -> bool {
    let weight = if weight.is_finite() { weight.clamp(0.5, 2.0) } else { 1.0 };
    let Some(list) = shapes(name) else { return false };
    let side = r.w.min(r.h);
    if side <= 0.0 {
        return true;
    }
    let (x0, y0) = (r.x + (r.w - side) / 2.0, r.y + (r.h - side) / 2.0);
    let stroke = (side * STROKE_K * weight).max(MIN_STROKE);
    for s in list {
        let segs: Vec<Seg> = s
            .segs
            .iter()
            .map(|g| match *g {
                Seg::Move(x, y) => Seg::Move(x0 + x * side, y0 + y * side),
                Seg::Line(x, y) => Seg::Line(x0 + x * side, y0 + y * side),
                Seg::Quad(a, b, x, y) => Seg::Quad(x0 + a * side, y0 + b * side, x0 + x * side, y0 + y * side),
                Seg::Cubic(a, b, cc, d, x, y) => Seg::Cubic(x0 + a * side, y0 + b * side, x0 + cc * side, y0 + d * side, x0 + x * side, y0 + y * side),
                Seg::Close => Seg::Close,
            })
            .collect();
        if s.fill {
            canvas.path(Some(c), None, &segs);
        } else {
            canvas.path(None, Some((c, stroke)), &segs);
        }
    }
    true
}

/// A button with an icon in it: the face of the skin, the icon centred in the colour of the text, and `label` as the name a screen reader reads
/// (the button has no visible words). At least the smallest target high and wide. Returns the rectangle drawn.
#[cfg(feature = "uikit")]
pub fn icon_button(c: &mut dyn Canvas, th: &crate::theme::Theme, m: &crate::size::Metrics, r: Rect, icon: &str, label: &str, action: u32) -> Rect {
    use crate::canvas::{Hit, Role};
    use crate::tokens::Radius;
    let t = m.control_h();
    let r = Rect::new(r.x, r.y, r.w.max(t), r.h.max(t));
    crate::widgets::surface(c, th, m, r, th.button, Radius::Md, false);
    let side = m.font(m.tokens.glyph()).min(r.w).min(r.h);
    c.icon_weighted(icon, Rect::new(r.x + (r.w - side) / 2.0, r.y + (r.h - side) / 2.0, side, side), th.text, m.skin.icon_weight);
    c.hit(r, Hit::new(action, label, Role::Button));
    r
}
