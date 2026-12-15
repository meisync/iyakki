//! The text and the ground it is really drawn on, read back from a display list (F-SDK-817): a test of a picture asks for every text with the opaque
//! fill that lies under it, so the contrast of what a person sees is checked, not only the contrast of the palette on paper.

use crate::geom::Color;
use crate::list::{DisplayList, Op};

/// WCAG AA for normal text.
pub const AA_TEXT: f64 = 4.5;
/// WCAG AA for large text (18 px and over, or 14 px bold and over) and for the parts of a control.
pub const AA_LARGE: f64 = 3.0;
/// A text is large from this size (logical units) on.
pub const LARGE_SIZE: f32 = 18.0;

/// One text of a picture with the ground it sits on.
#[derive(Clone, Debug, PartialEq)]
pub struct TextPair {
    pub text: String,
    pub size: f32,
    pub bold: bool,
    pub ink: Color,
    pub ground: Color,
    pub ratio: f64,
}

impl TextPair {
    /// The ratio this text needs: 3:1 when it is large, else 4.5:1.
    pub fn needs(&self) -> f64 {
        if self.size >= LARGE_SIZE || (self.bold && self.size >= 14.0) { AA_LARGE } else { AA_TEXT }
    }
}

fn mid(a: Color, b: Color) -> Color {
    [((u16::from(a[0]) + u16::from(b[0])) / 2) as u8, ((u16::from(a[1]) + u16::from(b[1])) / 2) as u8, ((u16::from(a[2]) + u16::from(b[2])) / 2) as u8, 255]
}

fn over(top: Color, under: Color) -> Color {
    let a = u32::from(top[3]);
    let m = |t: u8, u: u8| ((u32::from(t) * a + u32::from(u) * (255 - a)) / 255) as u8;
    [m(top[0], under[0]), m(top[1], under[1]), m(top[2], under[2]), 255]
}

fn lum(c: Color) -> f64 {
    let f = |v: u8| {
        let s = f64::from(v) / 255.0;
        if s <= 0.03928 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
}

/// WCAG contrast ratio of two colours.
pub fn ratio(a: Color, b: Color) -> f64 {
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

impl DisplayList {
    /// Every text with the colour that lies under its first letter (the last fill drawn over that point, see-through fills blended over what was
    /// there; `page` where nothing was drawn).
    pub fn text_pairs(&self, page: Color) -> Vec<TextPair> {
        let mut fills: Vec<(crate::geom::Rect, Color)> = Vec::new();
        let mut out = Vec::new();
        for op in &self.ops {
            match op {
                Op::Rect(r, c) | Op::RoundRect(r, _, c) => fills.push((*r, *c)),
                Op::Gradient(r, a, b) => fills.push((*r, mid(*a, *b))),
                Op::Text { x, y, size, color, style, text } | Op::TextEx { x, y, size, color, style, text, .. } | Op::TextC { x, y, size, color, style, text, .. } => {
                    if text.trim().is_empty() || color[3] == 0 {
                        continue;
                    }
                    let (px, py) = (*x + size * 0.3, *y + size * 0.5);
                    let mut ground = page;
                    for (r, c) in &fills {
                        if r.contains(px, py) {
                            ground = if c[3] == 255 { *c } else { over(*c, ground) };
                        }
                    }
                    let ink = if color[3] == 255 { *color } else { over(*color, ground) };
                    out.push(TextPair { text: text.clone(), size: *size, bold: matches!(style, crate::canvas::TextStyle::Bold), ink, ground, ratio: ratio(ink, ground) });
                }
                _ => {}
            }
        }
        out
    }

    /// The texts that fall short of WCAG AA on the ground they are drawn on, as one plain sentence each.
    pub fn text_contrast_problems(&self, page: Color) -> Vec<String> {
        self.text_pairs(page).into_iter().filter(|p| p.ratio < p.needs()).map(|p| format!("`{}` ({} px) is {:.2}:1 on its ground and needs {:.1}:1 (ink {:?} on {:?})", p.text, p.size, p.ratio, p.needs(), p.ink, p.ground)).collect()
    }
}
