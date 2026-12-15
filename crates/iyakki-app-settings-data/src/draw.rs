//! The few drawing helpers the three pages share: wrapped paragraphs, a tappable paragraph that says whether it is on, a wrapping row of buttons and the
//! status line. Everything is sized from the skin's tokens and coloured from the theme (no number or colour of its own). A paragraph is a `Text`
//! hit region, so a screen reader hears it; a tappable one is a button (checked when on).

use iyakki_ui_sdk::canvas::{Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::geom::{Color, Rect};
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets;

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
    Info,
}

impl Ink<'_> {
    pub fn color(&self, t: Tone) -> Color {
        match t {
            Tone::Text => self.th.text,
            Tone::Muted => self.th.muted,
            Tone::Warn => self.th.amber,
            Tone::Good => self.th.ok,
            Tone::Bad => self.th.err,
            Tone::Info => self.th.accent,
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

    /// Like [`Ink::tap`], but the words stand in two short lines (`first`, then `second`), each wrapped on its own: for a small window, where one long line would break
    /// at any place. A screen reader hears `name`.
    #[allow(clippy::too_many_arguments)]
    pub fn tap_two(&self, c: &mut dyn Canvas, x: f32, y: f32, w: f32, first: &str, second: &str, name: &str, tone: Tone, action: u32, checked: Option<bool>) -> f32 {
        let size = self.m.size(TypeRole::Small);
        let lead = self.m.leading(size);
        let pad = self.m.gap(Space::Sm);
        let inner = (w - 2.0 * pad).max(0.0);
        let mut lines = wrap(c, size, TextStyle::Bold, first, inner);
        lines.extend(wrap(c, size, TextStyle::Regular, second, inner));
        let first_n = wrap(c, size, TextStyle::Bold, first, inner).len();
        let h = (lines.len() as f32 * lead + 2.0 * pad).max(self.m.min_target());
        let r = Rect::new(x, y, w, h);
        widgets::surface(c, self.th, self.m, r, self.th.card, iyakki_ui_sdk::tokens::Radius::Sm, false);
        let mut ty = y + (h - lines.len() as f32 * lead) / 2.0;
        for (i, l) in lines.iter().enumerate() {
            c.text(x + pad, ty, size, self.color(tone), l, if i < first_n { TextStyle::Bold } else { TextStyle::Regular });
            ty += lead;
        }
        let state = match checked {
            Some(true) => Hit::CHECKED,
            _ => 0,
        };
        c.hit(r, Hit::new(action, name.to_string(), Role::Button).with_state(state));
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

    /// A heading with a rule under it.
    pub fn section(&self, c: &mut dyn Canvas, x: f32, y: f32, w: f32, text: &str) -> f32 {
        let h = iyakki_ui_sdk::cards::section_title(c, self.th, self.m, Rect::new(x, y, w, 0.0), text);
        y + h + self.m.gap(Space::Sm)
    }

    /// The answer of the last change: good news in the good colour, a refusal in the bad one.
    pub fn status(&self, c: &mut dyn Canvas, x: f32, y: f32, w: f32, s: &Option<(bool, String)>) -> f32 {
        match s {
            // lane settings-status-line: a progress line or a plain state is Info (accent), never the error colour
            Some((ok, t)) => {
                let tone = match iyakki_settings_panel::status::Status::from_pair(*ok, t).kind() {
                    iyakki_settings_panel::status::StatusKind::Info => Tone::Info,
                    iyakki_settings_panel::status::StatusKind::Ok => Tone::Good,
                    iyakki_settings_panel::status::StatusKind::Error => Tone::Bad,
                };
                self.para(c, x, y, w, t, TypeRole::Body, tone, TextStyle::Bold)
            }
            // the line stays reserved while there is no answer, so the buttons do not move down when one arrives (KI-1056)
            None => y + self.m.leading(self.m.size(TypeRole::Body)) + self.m.gap(Space::Xs),
        }
    }
}


impl Ink<'_> {
    /// A progress bar `frac` (0 to 1) full with a line of words under it; returns the y below. The bar is a `Text` region for a screen reader.
    pub fn bar(&self, c: &mut dyn Canvas, x: f32, y: f32, w: f32, frac: f32, words: &str) -> f32 {
        let h = self.m.gap(Space::Sm);
        c.rrect(Rect::new(x, y, w, h), h / 2.0, self.th.card);
        let f = frac.clamp(0.0, 1.0);
        if f > 0.0 {
            c.rrect(Rect::new(x, y, (w * f).max(h), h), h / 2.0, self.th.accent);
        }
        self.para(c, x, y + h + self.m.gap(Space::Xs), w, words, TypeRole::Small, Tone::Text, TextStyle::Regular)
    }
}
