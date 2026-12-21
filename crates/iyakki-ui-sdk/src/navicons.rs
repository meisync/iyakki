//! The extra glyphs of the Settings navigation (the left list, alpha.14 lane `set-nav`): small line drawings in a unit box, in the same style and
//! drawn the same way as [`crate::icons`] (strokes of 7.5 percent of the side, a few filled dots, one colour from the caller's theme). They are
//! reached by name through [`crate::icons::shapes`] and `Canvas::icon`; the names are in [`NAV_NAMES`]. Drawn in-house; no icon set or font.

use crate::icons::{arc, circle, closed, curve, dot, open, rrect, Shape};
use crate::path::Seg;

/// The names this file adds (also answered by `icons::shapes`).
pub const NAV_NAMES: [&str; 39] = [
    "wifi", "network", "bluetooth", "display", "battery", "windows", "palette", "apps", "cloud", "share", "heart", "mouse", "keyboard", "printer", "access", "shield", "clock", "refresh", "archive", "info", "list", "key", "chip", "spark", "wave", "globe",
    "folder", "link", "wall", "hand", "usb", "sliders", "download", "moon",
    "skip-back", "skip-forward", "gauge", "save", "pdf",
];

fn line(a: (f32, f32), b: (f32, f32)) -> Shape {
    open(&[a, b])
}

/// The shapes of a navigation glyph, or `None` for a name that is not one.
pub fn shapes(name: &str) -> Option<Vec<Shape>> {
    let v = match name {
        "wifi" => vec![arc(0.5, 0.8, 0.2, -0.375, -0.125), arc(0.5, 0.8, 0.38, -0.375, -0.125), arc(0.5, 0.8, 0.56, -0.375, -0.125), dot(0.5, 0.8, 0.05)],
        "network" => vec![
            rrect(0.34, 0.1, 0.32, 0.24, 0.04),
            rrect(0.06, 0.66, 0.32, 0.24, 0.04),
            rrect(0.62, 0.66, 0.32, 0.24, 0.04),
            line((0.5, 0.34), (0.5, 0.5)),
            line((0.22, 0.5), (0.78, 0.5)),
            line((0.22, 0.5), (0.22, 0.66)),
            line((0.78, 0.5), (0.78, 0.66)),
        ],
        "bluetooth" => vec![open(&[(0.3, 0.3), (0.7, 0.7), (0.5, 0.88), (0.5, 0.12), (0.7, 0.3), (0.3, 0.7)])],
        "display" => vec![rrect(0.1, 0.18, 0.8, 0.52, 0.06), line((0.5, 0.7), (0.5, 0.82)), line((0.3, 0.84), (0.7, 0.84))],
        "battery" => vec![rrect(0.08, 0.3, 0.76, 0.4, 0.06), line((0.9, 0.43), (0.9, 0.57)), Shape { fill: true, ..closed(&[(0.17, 0.39), (0.55, 0.39), (0.55, 0.61), (0.17, 0.61)]) }],
        "windows" => vec![rrect(0.12, 0.34, 0.54, 0.5, 0.06), open(&[(0.32, 0.34), (0.32, 0.18), (0.88, 0.18), (0.88, 0.66), (0.66, 0.66)])],
        "palette" => vec![circle(0.5, 0.5, 0.38), dot(0.35, 0.4, 0.05), dot(0.55, 0.3, 0.05), dot(0.68, 0.5, 0.05), dot(0.4, 0.66, 0.05)],
        "apps" => vec![rrect(0.14, 0.14, 0.3, 0.3, 0.05), rrect(0.56, 0.14, 0.3, 0.3, 0.05), rrect(0.14, 0.56, 0.3, 0.3, 0.05), rrect(0.56, 0.56, 0.3, 0.3, 0.05)],
        "cloud" => vec![{
            let mut s = curve(vec![
                Seg::Move(0.25, 0.75),
                Seg::Line(0.72, 0.75),
                Seg::Cubic(0.92, 0.75, 0.92, 0.45, 0.7, 0.45),
                Seg::Cubic(0.68, 0.22, 0.35, 0.22, 0.33, 0.45),
                Seg::Cubic(0.08, 0.45, 0.08, 0.75, 0.25, 0.75),
                Seg::Close,
            ]);
            s.fill = false;
            s
        }],
        "share" => vec![dot(0.24, 0.5, 0.09), dot(0.76, 0.24, 0.09), dot(0.76, 0.76, 0.09), line((0.24, 0.5), (0.76, 0.24)), line((0.24, 0.5), (0.76, 0.76))],
        "heart" => vec![curve(vec![
            Seg::Move(0.5, 0.85),
            Seg::Cubic(0.1, 0.55, 0.15, 0.2, 0.35, 0.2),
            Seg::Cubic(0.45, 0.2, 0.5, 0.28, 0.5, 0.32),
            Seg::Cubic(0.5, 0.28, 0.55, 0.2, 0.65, 0.2),
            Seg::Cubic(0.85, 0.2, 0.9, 0.55, 0.5, 0.85),
            Seg::Close,
        ])],
        "mouse" => vec![rrect(0.28, 0.1, 0.44, 0.8, 0.22), line((0.5, 0.1), (0.5, 0.38))],
        "keyboard" => vec![
            rrect(0.06, 0.25, 0.88, 0.5, 0.06),
            line((0.2, 0.4), (0.28, 0.4)),
            line((0.38, 0.4), (0.46, 0.4)),
            line((0.56, 0.4), (0.64, 0.4)),
            line((0.74, 0.4), (0.8, 0.4)),
            line((0.3, 0.6), (0.7, 0.6)),
        ],
        "printer" => vec![open(&[(0.28, 0.4), (0.28, 0.14), (0.72, 0.14), (0.72, 0.4)]), rrect(0.1, 0.4, 0.8, 0.32, 0.06), closed(&[(0.28, 0.62), (0.72, 0.62), (0.72, 0.88), (0.28, 0.88)])],
        "access" => vec![dot(0.5, 0.2, 0.07), line((0.2, 0.4), (0.8, 0.4)), line((0.5, 0.4), (0.5, 0.62)), line((0.5, 0.62), (0.34, 0.88)), line((0.5, 0.62), (0.66, 0.88))],
        "shield" => vec![
            curve(vec![Seg::Move(0.5, 0.1), Seg::Line(0.85, 0.22), Seg::Line(0.85, 0.5), Seg::Cubic(0.85, 0.72, 0.65, 0.85, 0.5, 0.92), Seg::Cubic(0.35, 0.85, 0.15, 0.72, 0.15, 0.5), Seg::Line(0.15, 0.22), Seg::Close]),
            open(&[(0.35, 0.5), (0.46, 0.62), (0.66, 0.38)]),
        ],
        "clock" => vec![circle(0.5, 0.5, 0.4), open(&[(0.5, 0.25), (0.5, 0.5), (0.68, 0.6)])],
        "refresh" => vec![arc(0.5, 0.5, 0.32, 0.05, 0.8), open(&[(0.62, 0.08), (0.6, 0.2), (0.74, 0.24)])],
        "archive" => vec![rrect(0.1, 0.14, 0.8, 0.2, 0.04), open(&[(0.16, 0.34), (0.16, 0.86), (0.84, 0.86), (0.84, 0.34)]), line((0.4, 0.5), (0.6, 0.5))],
        "info" => vec![circle(0.5, 0.5, 0.4), dot(0.5, 0.31, 0.05), line((0.5, 0.45), (0.5, 0.72))],
        "list" => vec![line((0.35, 0.28), (0.88, 0.28)), line((0.35, 0.5), (0.88, 0.5)), line((0.35, 0.72), (0.88, 0.72)), dot(0.16, 0.28, 0.045), dot(0.16, 0.5, 0.045), dot(0.16, 0.72, 0.045)],
        "key" => vec![circle(0.3, 0.5, 0.18), line((0.48, 0.5), (0.9, 0.5)), line((0.74, 0.5), (0.74, 0.66)), line((0.87, 0.5), (0.87, 0.62))],
        "chip" => {
            let mut v = vec![rrect(0.25, 0.25, 0.5, 0.5, 0.05)];
            for p in [0.4, 0.6] {
                v.push(line((p, 0.1), (p, 0.25)));
                v.push(line((p, 0.75), (p, 0.9)));
                v.push(line((0.1, p), (0.25, p)));
                v.push(line((0.75, p), (0.9, p)));
            }
            v
        }
        "spark" => vec![closed(&[(0.5, 0.1), (0.6, 0.4), (0.9, 0.5), (0.6, 0.6), (0.5, 0.9), (0.4, 0.6), (0.1, 0.5), (0.4, 0.4)])],
        "wave" => vec![line((0.2, 0.4), (0.2, 0.6)), line((0.35, 0.25), (0.35, 0.75)), line((0.5, 0.15), (0.5, 0.85)), line((0.65, 0.3), (0.65, 0.7)), line((0.8, 0.42), (0.8, 0.58))],
        "globe" => vec![circle(0.5, 0.5, 0.4), curve(vec![Seg::Move(0.5, 0.1), Seg::Cubic(0.72, 0.25, 0.72, 0.75, 0.5, 0.9), Seg::Cubic(0.28, 0.75, 0.28, 0.25, 0.5, 0.1)]), line((0.1, 0.5), (0.9, 0.5))],
        "folder" => vec![closed(&[(0.1, 0.25), (0.4, 0.25), (0.48, 0.35), (0.9, 0.35), (0.9, 0.8), (0.1, 0.8)])],
        "link" => vec![rrect(0.08, 0.36, 0.5, 0.28, 0.14), rrect(0.42, 0.36, 0.5, 0.28, 0.14)],
        "wall" => vec![
            rrect(0.1, 0.15, 0.8, 0.7, 0.04),
            line((0.1, 0.38), (0.9, 0.38)),
            line((0.1, 0.62), (0.9, 0.62)),
            line((0.4, 0.15), (0.4, 0.38)),
            line((0.65, 0.38), (0.65, 0.62)),
            line((0.4, 0.62), (0.4, 0.85)),
        ],
        "hand" => vec![rrect(0.25, 0.45, 0.5, 0.45, 0.15), line((0.32, 0.45), (0.32, 0.15)), line((0.44, 0.45), (0.44, 0.1)), line((0.56, 0.45), (0.56, 0.12)), line((0.68, 0.45), (0.68, 0.22)), line((0.25, 0.64), (0.12, 0.5))],
        "usb" => vec![
            line((0.5, 0.12), (0.5, 0.82)),
            circle(0.5, 0.88, 0.05),
            open(&[(0.5, 0.62), (0.25, 0.48), (0.25, 0.38)]),
            circle(0.25, 0.33, 0.05),
            open(&[(0.5, 0.46), (0.75, 0.34), (0.75, 0.3)]),
            rrect(0.7, 0.18, 0.1, 0.12, 0.01),
        ],
        "sliders" => vec![line((0.12, 0.3), (0.88, 0.3)), line((0.12, 0.7), (0.88, 0.7)), circle(0.35, 0.3, 0.09), circle(0.65, 0.7, 0.09)],
        "download" => vec![line((0.5, 0.12), (0.5, 0.62)), open(&[(0.3, 0.45), (0.5, 0.65), (0.7, 0.45)]), open(&[(0.15, 0.75), (0.15, 0.88), (0.85, 0.88), (0.85, 0.75)])],
        "moon" => vec![curve(vec![Seg::Move(0.65, 0.12), Seg::Cubic(0.3, 0.15, 0.15, 0.45, 0.3, 0.7), Seg::Cubic(0.45, 0.9, 0.75, 0.88, 0.88, 0.65), Seg::Cubic(0.55, 0.7, 0.45, 0.35, 0.65, 0.12), Seg::Close])],
        // lane talesui (2026-12-16): the Tales toolbar (previous and next sentence, speed, save, PDF)
        "skip-back" => vec![line((0.25, 0.2), (0.25, 0.8)), closed(&[(0.8, 0.2), (0.8, 0.8), (0.38, 0.5)])],
        "skip-forward" => vec![line((0.75, 0.2), (0.75, 0.8)), closed(&[(0.2, 0.2), (0.2, 0.8), (0.62, 0.5)])],
        "gauge" => vec![arc(0.5, 0.65, 0.4, -0.5, 0.0), line((0.5, 0.65), (0.7, 0.4)), dot(0.5, 0.65, 0.05)],
        "save" => vec![rrect(0.14, 0.14, 0.72, 0.72, 0.06), rrect(0.3, 0.14, 0.4, 0.24, 0.02), rrect(0.3, 0.56, 0.4, 0.3, 0.02)],
        "pdf" => vec![
            closed(&[(0.22, 0.1), (0.62, 0.1), (0.82, 0.3), (0.82, 0.9), (0.22, 0.9)]),
            open(&[(0.62, 0.1), (0.62, 0.3), (0.82, 0.3)]),
            line((0.34, 0.55), (0.7, 0.55)),
            line((0.34, 0.72), (0.7, 0.72)),
        ],
        _ => return None,
    };
    Some(v)
}
