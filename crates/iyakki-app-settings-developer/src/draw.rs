//! The few drawing helpers the three pages share: wrapped paragraphs, a tappable paragraph that says whether it is on, a wrapping row of buttons and the
//! status line. Everything is sized from the skin's tokens and coloured from the theme (no number or colour of its own). A paragraph is a `Text`
//! hit region, so a screen reader hears it; a tappable one is a button (checked when on).

use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::geom::{Color, Rect};
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets;

/// The quiet zone round a QR code, in modules (the standard asks for four; two keeps it on a phone and scans on a phone camera).
const QR_QUIET: f32 = 2.0;

/// The theme and the metrics of one frame.
#[derive(Clone, Copy)]
pub struct Ink<'a> {
    pub th: &'a Theme,
    pub m: &'a Metrics,
}

/// The colour of a line of words: plain, quiet, a warning, a good or a bad answer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Text,
    Muted,
    Warn,
    Good,
    Bad,
}

impl Ink<'_> {
    pub fn color(&self, t: Tone) -> Color {
        match t {
            Tone::Text => self.th.text,
            Tone::Muted => self.th.muted,
            Tone::Warn => self.th.amber,
            Tone::Good => self.th.ok,
            Tone::Bad => self.th.err,
        }
    }

    /// A wrapped paragraph at `(x, y)` `w` wide; returns the y below it (with a small gap). Each paragraph is one `Text` region for a screen reader.
    pub fn para(&self, c: &mut dyn Canvas, x: f32, y: f32, w: f32, text: &str, role: TypeRole, tone: Tone, style: TextStyle) -> f32 {
        let size = self.m.size(role);
        let lead = self.m.leading(size);
        let top = y;
        let mut y = y;
        for l in wrap(c, size, style, text, w) {
            c.text(x, y, size, self.color(tone), &l, style);
            y += lead;
        }
        if y > top {
            c.hit(Rect::new(x, top, w, y - top), Hit::new(0, text.to_string(), Role::Text));
        }
        y + self.m.gap(Space::Xs)
    }

    /// A paragraph that is also a button for `action`; `checked` puts a tick box in front of it and sets the state a screen reader hears.
    #[allow(clippy::too_many_arguments)]
    pub fn tap(&self, c: &mut dyn Canvas, x: f32, y: f32, w: f32, text: &str, tone: Tone, action: u32, checked: Option<bool>) -> f32 {
        let size = self.m.size(TypeRole::Small);
        let lead = self.m.leading(size);
        let pad = self.m.gap(Space::Sm);
        let lines = wrap(c, size, TextStyle::Regular, text, (w - 2.0 * pad).max(0.0));
        let h = (lines.len() as f32 * lead + 2.0 * pad).max(self.m.min_target());
        let r = Rect::new(x, y, w, h);
        widgets::surface(c, self.th, self.m, r, self.th.card, iyakki_ui_sdk::tokens::Radius::Sm, false);
        let mut ty = y + (h - lines.len() as f32 * lead) / 2.0;
        for l in &lines {
            c.text(x + pad, ty, size, self.color(tone), l, TextStyle::Regular);
            ty += lead;
        }
        let state = match checked {
            Some(true) => Hit::CHECKED,
            _ => 0,
        };
        c.hit(r, Hit::new(action, text.to_string(), Role::Button).with_state(state));
        y + h + self.m.gap(Space::Xs)
    }

    /// Buttons side by side, wrapping to the next line; `(label, action, primary)`. Returns the y below them.
    pub fn buttons(&self, c: &mut dyn Canvas, x: f32, y: f32, w: f32, items: &[(String, u32, bool)]) -> f32 {
        let size = self.m.size(TypeRole::Label);
        let h = self.m.min_target().max(size * 2.0);
        let gap = self.m.gap(Space::Sm);
        let (mut bx, mut by) = (x, y);
        for (label, action, primary) in items {
            let bw = (c.measure(size, label, TextStyle::Bold) + 2.0 * self.m.gap(Space::Xl)).min(w);
            if bx > x && bx + bw > x + w {
                bx = x;
                by += h + gap;
            }
            widgets::button(c, self.th, self.m, Rect::new(bx, by, bw, h), label, *action, *primary);
            bx += bw + gap;
        }
        by + h + gap
    }

    /// A one-line row (a computer, a key, a check) that can be chosen.
    pub fn pick(&self, c: &mut dyn Canvas, x: f32, y: f32, w: f32, text: &str, selected: bool, action: u32) -> f32 {
        let h = widgets::row(c, self.th, self.m, Rect::new(x, y, w, self.m.min_target()), text, selected, action).h;
        y + h + self.m.gap(Space::Xs)
    }

    /// A heading with a rule under it.
    pub fn section(&self, c: &mut dyn Canvas, x: f32, y: f32, w: f32, text: &str) -> f32 {
        let h = iyakki_ui_sdk::cards::section_title(c, self.th, self.m, Rect::new(x, y, w, 0.0), text);
        y + h + self.m.gap(Space::Sm)
    }

    /// A short single line, shortened with an ellipsis.
    pub fn line(&self, c: &mut dyn Canvas, x: f32, y: f32, w: f32, text: &str, tone: Tone, style: TextStyle) -> f32 {
        let size = self.m.size(TypeRole::Small);
        let t = fit(c, size, text, style, w);
        c.text(x, y, size, self.color(tone), &t, style);
        c.hit(Rect::new(x, y, w, self.m.leading(size)), Hit::new(0, text.to_string(), Role::Text));
        y + self.m.leading(size) + self.m.gap(Space::Xxs)
    }

    /// A QR code at `(x, y)`: dark modules on a light square with a quiet zone, whole modules so every edge stays sharp, as large as `w` and the
    /// target size allow; one named picture for a screen reader. Returns the y below it (the same y when there is no room for even one-pixel modules).
    pub fn qr(&self, c: &mut dyn Canvas, x: f32, y: f32, w: f32, q: &crate::ports::Qr, name: &str) -> f32 {
        let luma = |c: [u8; 4]| 0.299 * f32::from(c[0]) + 0.587 * f32::from(c[1]) + 0.114 * f32::from(c[2]);
        let (dark, light) = if luma(self.th.text) < luma(self.th.bg_top) { (self.th.text, self.th.bg_top) } else { (self.th.bg_top, self.th.text) };
        let cells = q.size as f32 + 2.0 * QR_QUIET;
        let module = (w / cells).min(self.m.min_target() / 2.0).floor();
        if module < 1.0 {
            return y;
        }
        let side = cells * module;
        c.rect(Rect::new(x, y, side, side), light);
        for qy in 0..q.size {
            for qx in 0..q.size {
                if q.bits.get(qy * q.size + qx).copied().unwrap_or(false) {
                    c.rect(Rect::new(x + (qx as f32 + QR_QUIET) * module, y + (qy as f32 + QR_QUIET) * module, module, module), dark);
                }
            }
        }
        c.hit(Rect::new(x, y, side, side), Hit::new(0, name.to_string(), Role::Image));
        y + side + self.m.gap(Space::Xs)
    }

    /// The answer of the last change: good news in the good colour, a refusal in the bad one.
    pub fn status(&self, c: &mut dyn Canvas, x: f32, y: f32, w: f32, s: &Option<(bool, String)>) -> f32 {
        match s {
            Some((ok, t)) => self.para(c, x, y, w, t, TypeRole::Body, if *ok { Tone::Good } else { Tone::Bad }, TextStyle::Bold),
            // the line stays reserved while there is no answer, so the buttons do not move down when one arrives (KI-1056)
            None => y + self.m.leading(self.m.size(TypeRole::Body)) + self.m.gap(Space::Xs),
        }
    }
}

/// The words of an automatic switch-off time in hours (0: stays on until switched off).
pub fn hours_text(h: u32) -> String {
    if h == 0 {
        "never (until switched off)".into()
    } else {
        format!("after {h} h")
    }
}
