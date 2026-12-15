//! The few drawing helpers the three pages share: wrapped paragraphs, a tappable paragraph that says whether it is on, a wrapping row of buttons and the
//! status line. Everything is sized from the skin's tokens and coloured from the theme (no number or colour of its own). A paragraph is a `Text`
//! hit region, so a screen reader hears it; a tappable one is a button (checked when on).

use iyakki_ui_sdk::canvas::{Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::geom::{Color, Rect};
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;

/// The theme and the metrics of one frame.
#[derive(Clone, Copy)]
pub struct Ink<'a> {
    pub th: &'a Theme,
    pub m: &'a Metrics,
}

/// The colour of a line of words: plain, quiet, a warning, a good or a bad answer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Muted,
    Good,
    Bad,
    Info,
}

impl Ink<'_> {
    pub fn color(&self, t: Tone) -> Color {
        match t {
            Tone::Muted => self.th.muted,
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
