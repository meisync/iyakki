//! The shared parts of the VOICE pages (2026-12-17 redesign): a page heading with its one-line purpose, a card whose height is found before it is drawn, a status
//! line with an icon and plain words, the big primary button, a level meter, and a small bar of icon buttons. Every colour is the Look's, every size the skin's.
//! The checklist these follow is `docs/development/UX-CHECKLIST.md`.

use iyakki_ui_sdk::canvas::{Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::cards::{tone_color, Tone};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::geom::{Color, Rect};
use iyakki_ui_sdk::scrollarea::OffsetCanvas;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::{Line, Radius, Space};
use iyakki_ui_sdk::widgets::{self, ButtonSpec, ButtonVariant};

const BOTH_SIDES: f32 = 2.0;
/// The widest the big primary button is, in text sizes (it fills a narrow pane).
const EM_BIG: f32 = 16.0;
/// The most lines of a status sentence.
const STATUS_LINES: usize = 8;
/// A share as a percent.
const PERCENT: f32 = 100.0;
/// The icon of a status line is this many times a glyph.
const ICON_K: f32 = 1.5;

/// A canvas that measures like the real one and draws nothing: a card is run once on it to learn its height, then drawn for real.
pub struct Dry<'a>(pub &'a mut dyn Canvas);

impl Canvas for Dry<'_> {
    fn size(&self) -> (f32, f32) {
        self.0.size()
    }
    fn rect(&mut self, _r: Rect, _c: Color) {}
    fn rrect(&mut self, _r: Rect, _radius: f32, _c: Color) {}
    fn outline(&mut self, _r: Rect, _radius: f32, _width: f32, _c: Color) {}
    fn line(&mut self, _x0: f32, _y0: f32, _x1: f32, _y1: f32, _width: f32, _c: Color) {}
    fn gradient(&mut self, _r: Rect, _top: Color, _bottom: Color) {}
    fn shadow(&mut self, _r: Rect, _radius: f32, _spread: f32, _c: Color) {}
    fn text(&mut self, _x: f32, _y: f32, size: f32, _c: Color, s: &str, style: TextStyle) -> f32 {
        self.0.measure(size, s, style)
    }
    fn measure(&mut self, size: f32, s: &str, style: TextStyle) -> f32 {
        self.0.measure(size, s, style)
    }
    fn clipped(&mut self, _r: Rect, f: &mut dyn FnMut(&mut dyn Canvas)) {
        f(self)
    }
    fn layer(&mut self, _alpha: f32, f: &mut dyn FnMut(&mut dyn Canvas)) {
        f(self)
    }
    fn hit(&mut self, _r: Rect, _hit: Hit) {}
    fn defer(&mut self, _f: Box<dyn FnOnce(&mut dyn Canvas)>) {}
}

/// The inner padding of a card.
pub fn pad(m: &Metrics) -> f32 {
    m.gap(Space::Md)
}

/// The gap between two cards.
pub fn between(m: &Metrics) -> f32 {
    m.gap(Space::Lg)
}

/// A card at `x, y` `w` wide: `f` draws what is in it with its own corner at (0, 0) and the inner width it is given, and returns the height it used; the card takes that
/// height plus its padding. `f` is run once on a [`Dry`] canvas to learn the height, then once for real, so it must not depend on being run once. Returns the bottom of the card.
pub fn card<S>(s: &mut S, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, w: f32, f: &dyn Fn(&mut S, &mut dyn Canvas, f32) -> f32) -> f32 {
    let (p, iw) = (pad(m), (w - BOTH_SIDES * pad(m)).max(0.0));
    let inner = f(s, &mut Dry(&mut *c), iw).max(0.0);
    let h = inner + BOTH_SIDES * p;
    widgets::surface(c, th, m, Rect::new(x, y, w, h), th.card, Radius::Md, false);
    let (cw, ch) = c.size();
    let mut o = OffsetCanvas { inner: &mut *c, dx: x + p, dy: y + p, w: cw, h: ch };
    f(s, &mut o, iw);
    y + h
}

/// A page heading: the title and, under it, one line saying what the page is for. Returns the bottom.
pub fn head(c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, w: f32, title: &str, purpose: &str) -> f32 {
    let (big, small) = (m.size(TypeRole::Large), m.size(TypeRole::Small));
    let mut y = y;
    let t = iyakki_ui_sdk::canvas::fit(c, big, title, TextStyle::Bold, w);
    c.text(x, y, big, th.text, &t, TextStyle::Bold);
    c.hit(Rect::new(x, y, w, m.leading(big)), Hit::new(0, title, Role::Text));
    y += m.leading(big);
    for l in wrap(c, small, TextStyle::Regular, purpose, w).iter().take(STATUS_LINES) {
        c.text(x, y, small, th.muted, l, TextStyle::Regular);
        y += m.leading(small);
    }
    y + m.gap(Space::Md)
}

/// A small label in a card (muted, bold) with, when given, a value at the right edge (a count, a time). Returns the bottom.
#[allow(clippy::too_many_arguments)]
pub fn label_row(c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, w: f32, left: &str, right: &str) -> f32 {
    let small = m.size(TypeRole::Small);
    let shown = iyakki_ui_sdk::canvas::fit(c, small, left, TextStyle::Bold, w);
    c.text(x, y, small, th.muted, &shown, TextStyle::Bold);
    if !right.is_empty() {
        let rw = c.measure(small, right, TextStyle::Regular);
        let lw = c.measure(small, left, TextStyle::Bold);
        if lw + rw + m.gap(Space::Md) <= w {
            c.text(x + w - rw, y, small, th.muted, right, TextStyle::Regular);
            c.hit(Rect::new(x + w - rw, y, rw, m.leading(small)), Hit::new(0, right, Role::Text));
        }
    }
    y + m.leading(small) + m.gap(Space::Xs)
}

/// The tone a status shows in: its icon and, for an error or a warning, a ring in the same colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status<'a> {
    pub icon: &'a str,
    pub tone: Tone,
    pub words: &'a str,
    /// A second, smaller line (what to do next).
    pub hint: &'a str,
    /// Pressing the whole line puts it away (the action) and names it for the screen reader.
    pub dismiss: Option<u32>,
}

/// A status: an icon in the tone's colour and plain words beside it, in a card of its own. Returns the bottom.
pub fn status(c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, w: f32, s: &Status) -> f32 {
    let (body, small) = (m.size(TypeRole::Body), m.size(TypeRole::Small));
    let p = pad(m);
    let side = ICON_K * m.font(m.tokens.glyph());
    let tw = (w - BOTH_SIDES * p - side - m.gap(Space::Md)).max(0.0);
    let words = wrap(c, body, TextStyle::Bold, s.words, tw);
    let hint = if s.hint.is_empty() { Vec::new() } else { wrap(c, small, TextStyle::Regular, s.hint, tw) };
    let lines = words.len().min(STATUS_LINES);
    let text_h = lines as f32 * m.leading(body) + hint.len().min(STATUS_LINES) as f32 * m.leading(small);
    let h = text_h.max(side) + BOTH_SIDES * p;
    let r = Rect::new(x, y, w, h);
    widgets::surface(c, th, m, r, th.card, Radius::Md, false);
    let col = tone_color(th, s.tone);
    if matches!(s.tone, Tone::Err | Tone::Warn) {
        c.outline(r, m.radius(Radius::Md), m.line(Line::Normal), col);
    }
    c.icon(s.icon, Rect::new(x + p, y + p, side, side), col);
    let tx = x + p + side + m.gap(Space::Md);
    let mut ty = y + p;
    for l in words.iter().take(STATUS_LINES) {
        c.text(tx, ty, body, th.text, l, TextStyle::Bold);
        ty += m.leading(body);
    }
    for l in hint.iter().take(STATUS_LINES) {
        c.text(tx, ty, small, th.muted, l, TextStyle::Regular);
        ty += m.leading(small);
    }
    let name = if s.dismiss.is_some() { "Dismiss message" } else { s.words };
    let hit = Hit::new(s.dismiss.unwrap_or(0), name, if s.dismiss.is_some() { Role::Button } else { Role::Text }).with_value(if s.dismiss.is_some() { s.words.to_string() } else { s.hint.to_string() });
    c.hit(Rect::new(x, y, w, h.max(m.min_target())), hit);
    y + h.max(m.min_target())
}

/// The big primary button (Read aloud, Start recording, Talk): filled, tall, as wide as `EM_BIG` text sizes or the pane. Returns the bottom.
pub fn big_button(c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, w: f32, spec: &ButtonSpec) -> f32 {
    let h = m.control_h() + m.gap(Space::Lg);
    let bw = w.min(m.em(EM_BIG).max(widgets::spec_width(c, m, spec)));
    let spec = ButtonSpec { variant: Some(spec.variant.unwrap_or(ButtonVariant::Filled)), primary: true, ..*spec };
    widgets::button_with(c, th, m, Rect::new(x, y, bw, h), &spec);
    y + h.max(m.min_target())
}

/// A level meter: the rail, the fill, an optional peak line, named for the screen reader with its percent. Returns the bottom.
#[allow(clippy::too_many_arguments)]
pub fn meter(c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, w: f32, level: f32, peak: f32, action: u32, name: &str, live: bool) -> f32 {
    let small = m.size(TypeRole::Small);
    let bar = Rect::new(x, y, w, m.gap(Space::Md));
    c.rrect(bar, bar.h / 2.0, th.well);
    let f = level.clamp(0.0, 1.0);
    if f > 0.0 {
        c.rrect(Rect::new(bar.x, bar.y, (bar.w * f).max(bar.h), bar.h), bar.h / 2.0, if live { th.err } else { th.accent });
    }
    let pk = peak.clamp(0.0, 1.0);
    if pk > 0.0 {
        let lw = m.line(Line::Normal);
        c.rect(Rect::new(bar.x + (bar.w * pk - lw).max(0.0), bar.y, lw, bar.h), th.text);
    }
    c.hit(Rect::new(bar.x, bar.y, bar.w, bar.h.max(small)), Hit::new(action, name, Role::Text).with_value(format!("{} percent", (f * PERCENT).round())));
    bar.bottom().max(y + small) + m.gap(Space::Sm)
}

/// A row of buttons that wraps (the SDK's flow); icon-only ones carry their name for the hover hint and the screen reader. Returns the bottom.
pub fn toolbar(c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, w: f32, specs: &[ButtonSpec]) -> f32 {
    if specs.is_empty() {
        return y;
    }
    widgets::button_flow(c, th, m, Rect::new(x, y, w, 0.0), specs).bottom
}

/// A line of state inside a card: an icon in a colour and the words beside it in bold. Returns the bottom.
pub fn state_line(c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, w: f32, icon: &str, col: Color, words: &str) -> f32 {
    let body = m.size(TypeRole::Large);
    let side = ICON_K * m.font(m.tokens.glyph());
    let tw = (w - side - m.gap(Space::Md)).max(0.0);
    let lines = wrap(c, body, TextStyle::Bold, words, tw);
    let h = (lines.len().min(STATUS_LINES) as f32 * m.leading(body)).max(side);
    c.icon(icon, Rect::new(0.0, y + (h - side) / 2.0, side, side), col);
    let mut ty = y + (h - lines.len().min(STATUS_LINES) as f32 * m.leading(body)) / 2.0;
    for l in lines.iter().take(STATUS_LINES) {
        c.text(side + m.gap(Space::Md), ty, body, th.text, l, TextStyle::Bold);
        ty += m.leading(body);
    }
    c.hit(Rect::new(0.0, y, w, h), Hit::new(0, words, Role::Text));
    y + h + m.gap(Space::Sm)
}

/// "12 words · 80 characters" for a count line.
pub fn counts(text: &str) -> String {
    let (w, n) = (text.split_whitespace().count(), text.chars().count());
    format!("{} {} · {} {}", w, if w == 1 { "word" } else { "words" }, n, if n == 1 { "character" } else { "characters" })
}
