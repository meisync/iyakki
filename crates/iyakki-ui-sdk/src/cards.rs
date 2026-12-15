//! Small display parts of a settings or status page (F-SDK-364): a stat card and a grid of them, badges and chips, a progress bar, a chart legend, an
//! empty state and a section title. Each is a function that draws inside the rectangle it is given, never outside it, and returns what it used; the
//! page puts the next thing below. They keep no state (a chip's choice is the app's).
//!
//! Every part that says something is a hit region of role `Text` named by its words (so a screen reader reads the page), with the longer line
//! as its value; every part a person presses (a chip, a card given an action, the empty state's button) has role `Button` and is at least the smallest target
//! high. Colours are the theme's (`Tone` picks one of them); sizes and gaps are the tokens'.

use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
use crate::chatview::wrap;
use crate::geom::{Color, Rect};
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::{Line, Radius, Space};
use crate::widgets;

/// What a badge, a bar or a card value means, as one of the theme's colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Accent,
    Ok,
    Warn,
    Err,
}

/// The theme's colour for a tone (the ink of a value, the fill of a bar or a badge).
pub fn tone_color(th: &Theme, t: Tone) -> Color {
    match t {
        Tone::Neutral => th.muted,
        Tone::Accent => th.accent,
        Tone::Ok => th.ok,
        Tone::Warn => th.amber,
        Tone::Err => th.err,
    }
}

/// The narrowest a stat card is, in text sizes; the most columns of a grid; the width of the empty state's button in text sizes.
const EM_CARD: f32 = 10.0;
const MAX_COLS: usize = 4;
const EM_BUTTON: f32 = 10.0;
/// The widest the words of an empty state are, in text sizes.
const EM_PANEL: f32 = 30.0;

fn text_hit(c: &mut dyn Canvas, r: Rect, name: &str, value: &str) {
    c.hit(r, Hit::new(0, name, Role::Text).with_value(value));
}

/// A section title: the words and a hair line under them. Returns the height used.
pub fn section_title(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, text: &str) -> f32 {
    let size = m.size(TypeRole::Large);
    let t = fit(c, size, text, TextStyle::Bold, r.w);
    c.text(r.x, r.y, size, th.text, &t, TextStyle::Bold);
    let h = m.leading(size) + m.gap(Space::Xs);
    c.rect(Rect::new(r.x, r.y + h - m.line(Line::Hair), r.w, m.line(Line::Hair)), th.border);
    text_hit(c, Rect::new(r.x, r.y, r.w, h), text, "");
    h
}

/// The width a badge needs for `text` (so a row of badges can wrap before one that does not fit, instead of running off the edge).
pub fn badge_width(c: &mut dyn Canvas, m: &Metrics, text: &str) -> f32 {
    c.measure(m.size(TypeRole::Small), text, TextStyle::Bold) + 2.0 * m.gap(Space::Md)
}

/// A small pill with a short word (a state, a count): `max_w` limits its width. Returns the rectangle it used (its top-left corner is `at`).
pub fn badge(c: &mut dyn Canvas, th: &Theme, m: &Metrics, at: (f32, f32), max_w: f32, text: &str, tone: Tone) -> Rect {
    let size = m.size(TypeRole::Small);
    let pad = m.gap(Space::Md);
    let t = fit(c, size, text, TextStyle::Bold, (max_w - 2.0 * pad).max(0.0));
    let w = c.measure(size, &t, TextStyle::Bold) + 2.0 * pad;
    let r = Rect::new(at.0, at.1, w.min(max_w.max(0.0)), size + 2.0 * m.gap(Space::Xs));
    let (fill, ink) = if tone == Tone::Neutral { (th.card_sel, th.text) } else { (tone_color(th, tone), iyakki_uikit::skins::label_on(th, tone_color(th, tone))) };
    c.rrect(r, r.h / 2.0, fill);
    c.text(r.x + pad, r.y + m.gap(Space::Xs), size, ink, &t, TextStyle::Bold);
    text_hit(c, r, text, "");
    r
}

/// A chip a person presses (a filter, a suggestion): at least the smallest target high; `selected` fills it and rings it in the accent.
/// Returns the rectangle used (its top-left corner is `at`, its width is as wide as its words up to `max_w`).
#[allow(clippy::too_many_arguments)]
pub fn chip(c: &mut dyn Canvas, th: &Theme, m: &Metrics, at: (f32, f32), max_w: f32, text: &str, selected: bool, action: u32) -> Rect {
    let size = m.size(TypeRole::Label);
    let pad = m.gap(Space::Lg);
    let t = fit(c, size, text, TextStyle::Regular, (max_w - 2.0 * pad).max(0.0));
    let w = (c.measure(size, &t, TextStyle::Regular) + 2.0 * pad).min(max_w.max(0.0));
    let r = Rect::new(at.0, at.1, w, m.control_h().max(size + 2.0 * m.gap(Space::Sm)));
    let rad = widgets::surface(c, th, m, r, if selected { th.card_sel } else { th.card }, Radius::Lg, false).min(r.h / 2.0);
    c.outline(r, rad, if selected { m.tokens.focus_width() } else { m.line(Line::Normal) }, if selected { th.accent } else { th.border });
    c.text(r.x + pad, r.y + ((r.h - size) / 2.0).max(0.0), size, th.text, &t, TextStyle::Regular);
    c.hit(r, Hit::new(action, text, Role::Button).with_state(if selected { Hit::SELECTED } else { 0 }));
    r
}

/// A progress bar with its label at the left above it and `text` ("40 %", "3 of 8") at the right; `fraction` is limited to 0..=1 (a number that is
/// not a number is 0). Returns the rectangle used. A screen reader hears the label with `text` as its value.
pub fn progress_bar(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, label: &str, fraction: f32, text: &str, tone: Tone) -> Rect {
    let size = m.size(TypeRole::Small);
    let f = if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 0.0 };
    let tw = c.measure(size, text, TextStyle::Bold);
    let l = fit(c, size, label, TextStyle::Regular, (r.w - tw - m.gap(Space::Md)).max(0.0));
    c.text(r.x, r.y, size, th.muted, &l, TextStyle::Regular);
    c.text((r.right() - tw).max(r.x), r.y, size, th.text, text, TextStyle::Bold);
    let bar_h = m.gap(Space::Md);
    let y = r.y + m.leading(size) + m.gap(Space::Xxs);
    let rail = Rect::new(r.x, y, r.w, bar_h);
    c.rrect(rail, bar_h / 2.0, th.border);
    if f > 0.0 {
        // never narrower than the bar is high, so a small share is still a rounded stub
        c.rrect(Rect::new(r.x, y, (r.w * f).max(bar_h.min(r.w)), bar_h), bar_h / 2.0, tone_color(th, if tone == Tone::Neutral { Tone::Accent } else { tone }));
    }
    let used = Rect::new(r.x, r.y, r.w, y + bar_h - r.y);
    text_hit(c, used, label, text);
    used
}

/// The height of a stat card.
pub fn stat_card_height(m: &Metrics) -> f32 {
    2.0 * m.gap(Space::Md) + m.leading(m.size(TypeRole::Small)) + m.leading(m.size(TypeRole::Display)) + m.leading(m.size(TypeRole::Caption))
}

/// One number of a page: what it is, its value, a dimmed line under it.
#[derive(Clone, Copy, Debug)]
pub struct Stat<'a> {
    pub label: &'a str,
    pub value: &'a str,
    pub detail: &'a str,
    pub tone: Tone,
    /// Pressing the card (to open the page it summarises): an action number; `None` for a card that only shows.
    pub action: Option<u32>,
}

/// A card with a stat: the label, the value in large type (in the tone's colour), the dimmed detail. Lines that do not fit `r` are left out; a line wider
/// than the card is shortened with an ellipsis.
pub fn stat_card(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, s: &Stat) -> Rect {
    let r = Rect::new(r.x, r.y, r.w, if s.action.is_some() { r.h.max(m.min_target()) } else { r.h });
    widgets::surface(c, th, m, r, th.card, Radius::Md, true);
    let (sl, sv, sc) = (m.size(TypeRole::Small), m.size(TypeRole::Display), m.size(TypeRole::Caption));
    let (pad, w) = (m.gap(Space::Md), (r.w - 2.0 * m.gap(Space::Md)).max(0.0));
    let mut y = r.y + pad;
    let ink = if s.tone == Tone::Neutral { th.text } else { tone_color(th, s.tone) };
    for (size, text, color, style) in [(sl, s.label, th.muted, TextStyle::Regular), (sv, s.value, ink, TextStyle::Bold), (sc, s.detail, th.dim, TextStyle::Regular)] {
        if text.is_empty() || y + m.leading(size) > r.bottom() + 0.5 {
            continue;
        }
        let t = fit(c, size, text, style, w);
        c.text(r.x + pad, y, size, color, &t, style);
        y += m.leading(size);
    }
    let name = format!("{}: {}", s.label, s.value);
    match s.action {
        Some(a) => c.hit(r, Hit::new(a, name, Role::Button).with_value(s.detail)),
        None => text_hit(c, r, &name, s.detail),
    }
    r
}

/// Cards in a grid: as many columns as fit (at most four, each at least ten text sizes wide), rows of [`stat_card_height`]. Rows that do not fit
/// `area` are left out. Returns the height used.
pub fn stat_grid(c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, stats: &[Stat]) -> f32 {
    if stats.is_empty() {
        return 0.0;
    }
    let gap = m.gap(Space::Md);
    let cols = (((area.w + gap) / (m.em(EM_CARD) + gap)).floor() as usize).clamp(1, MAX_COLS).min(stats.len());
    let cw = (area.w - gap * (cols - 1) as f32) / cols as f32;
    let ch = stat_card_height(m);
    let mut used = 0.0f32;
    for (i, s) in stats.iter().enumerate() {
        let (col, row) = (i % cols, i / cols);
        let r = Rect::new(area.x + col as f32 * (cw + gap), area.y + row as f32 * (ch + gap), cw, ch);
        if r.bottom() > area.bottom() + 0.5 {
            break;
        }
        stat_card(c, th, m, r, s);
        used = used.max(r.bottom() - area.y);
    }
    used
}

/// The legend of a chart: a swatch and a label for each item, one after another, going on to the next line when the width is used. `colors[i]` is the
/// swatch of item `i` (take them from [`widgets::series_color`] so the chart and the legend agree). Returns the height used.
pub fn legend(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, labels: &[&str], colors: &[Color]) -> f32 {
    let size = m.size(TypeRole::Small);
    let (sw, g, lh) = (size, m.gap(Space::Md), m.leading(size).max(size));
    let (mut x, mut y) = (r.x, r.y);
    for (i, label) in labels.iter().enumerate() {
        let max_w = (r.w - sw - m.gap(Space::Xs)).max(0.0);
        let t = fit(c, size, label, TextStyle::Regular, max_w);
        let item_w = sw + m.gap(Space::Xs) + c.measure(size, &t, TextStyle::Regular);
        if x > r.x && x + item_w > r.right() {
            x = r.x;
            y += lh + m.gap(Space::Xxs);
        }
        if y + lh > r.bottom() + 0.5 {
            break;
        }
        let color = colors.get(i).copied().unwrap_or_else(|| widgets::series_color(th, i));
        c.rrect(Rect::new(x, y + (lh - sw) / 2.0, sw, sw), m.tokens.radius_for(Radius::Sm, sw), color);
        c.text(x + sw + m.gap(Space::Xs), y + ((lh - size) / 2.0).max(0.0), size, th.text, &t, TextStyle::Regular);
        text_hit(c, Rect::new(x, y, item_w, lh), label, "");
        x += item_w + g;
    }
    (y + lh - r.y).max(0.0)
}

/// What to show instead of a list that has nothing in it: a title, a few words saying why or what to do, and optionally one button
/// (`(label, action)`), centred in `r`. When `r` is too small the words are shortened before the button is. Returns the rectangle used.
pub fn empty_state(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, title: &str, body: &str, button: Option<(&str, u32)>) -> Rect {
    let (st, sb) = (m.size(TypeRole::Large), m.size(TypeRole::Body));
    let (sm, w) = (m.gap(Space::Sm), r.w.min(m.em(EM_PANEL)));
    let bh = if button.is_some() { m.control_h() + m.gap(Space::Lg) } else { 0.0 };
    let mut tl = wrap(c, st, TextStyle::Bold, title, w);
    let mut bl: Vec<String> = if body.is_empty() { Vec::new() } else { wrap(c, sb, TextStyle::Regular, body, w) };
    let height = |tl: &Vec<String>, bl: &Vec<String>| tl.len() as f32 * m.leading(st) + if bl.is_empty() { 0.0 } else { sm + bl.len() as f32 * m.leading(sb) } + bh;
    while height(&tl, &bl) > r.h + 0.5 && !bl.is_empty() {
        bl.pop();
    }
    while height(&tl, &bl) > r.h + 0.5 && tl.len() > 1 {
        tl.pop();
    }
    let h = height(&tl, &bl);
    let x = r.x + (r.w - w) / 2.0;
    let mut y = r.y + ((r.h - h) / 2.0).max(0.0);
    let top = y;
    for l in &tl {
        let l = fit(c, st, l, TextStyle::Bold, w);
        let lw = c.measure(st, &l, TextStyle::Bold);
        c.text(x + (w - lw) / 2.0, y, st, th.text, &l, TextStyle::Bold);
        y += m.leading(st);
    }
    if !bl.is_empty() {
        y += sm;
    }
    for l in &bl {
        let lw = c.measure(sb, l, TextStyle::Regular);
        c.text(x + (w - lw) / 2.0, y, sb, th.muted, l, TextStyle::Regular);
        y += m.leading(sb);
    }
    text_hit(c, Rect::new(x, top, w, y - top), title, body);
    if let Some((label, action)) = button {
        let bw = m.em(EM_BUTTON).min(w);
        y += m.gap(Space::Lg);
        widgets::button(c, th, m, Rect::new(r.x + (r.w - bw) / 2.0, y, bw, m.control_h()), label, action, true);
        y += m.control_h();
    }
    Rect::new(x, top, w, y - top)
}

/// [`empty_state`] with an icon (one of [`crate::icons::NAMES`]) above the title, in the dimmed colour. The icon is twice the size of a glyph, centred, and
/// always inside `r`; the words are centred in what is left below it.
#[allow(clippy::too_many_arguments)]
pub fn empty_state_icon(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, icon: &str, title: &str, body: &str, button: Option<(&str, u32)>) -> Rect {
    let size = (2.0 * m.font(m.tokens.glyph())).min(r.h / 2.0).min(r.w);
    let below = size + m.gap(Space::Sm);
    let used = empty_state(c, th, m, Rect::new(r.x, r.y + below, r.w, (r.h - below).max(0.0)), title, body, button);
    let y = (used.y - below).max(r.y);
    c.icon_weighted(icon, Rect::new(r.x + (r.w - size) / 2.0, y, size, size), th.dim, m.skin.icon_weight);
    Rect::new(used.x, y, used.w, used.bottom() - y)
}
