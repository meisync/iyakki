//! Plain settings as one rounded group per section (owner 2026-12-06, the look of a modern settings page): a bold heading, then ONE rounded group, and in
//! it one row per setting: the title (bold) and a one-line grey subtitle at the left and ONE control at the right (a switch, a value with a chevron that
//! picks, or a chevron that opens a sub-page), with thin dividers between the rows. A switch can sit on the heading itself (it switches the whole
//! section; the rows below are its details). Things that have a state of their own (an account, an install, a tunnel) stay agent-style cards (`cards`).
//!
//! Each row is ONE hit region over the whole row (a finger never misses): role `Switch` (with the checked state and the value `on` or `off`) for a switch,
//! role `Button` (with the value as its text) for the other two. Words wrap inside the left side; the control never shrinks below the smallest target; at
//! 360 wide or 3x text the subtitle simply takes more lines. Colours and sizes come from the theme and the tokens.

use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
use crate::chatview::wrap;
use crate::geom::Rect;
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::{Line, Radius, Space};
use crate::widgets;

/// The one control at the right of a row.
#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    /// No control: a row that only says something (a status, a reason).
    None,
    /// A switch, on or off.
    Switch(bool),
    /// The value now chosen, with a chevron down: pressing opens the choice (or goes to the next value).
    Value(String),
    /// A chevron right: pressing opens a sub-page.
    Chevron,
    /// One option of an open choice: a tick at the right when it is the chosen one (role `Button`, checked when chosen).
    Check(bool),
    /// A slider: the value in words, a track to drag and a minus and a plus as the fallback (F-SET-31). The row's own `action` is not used.
    Slider(Slider),
}

/// A slider's state and its action numbers. `track` is the action of the track (the page drags on it, see [`SliderDrag`]); `less` and `more` are the
/// buttons `Decrease <title>` and `Increase <title>`.
#[derive(Clone, Debug, PartialEq)]
pub struct Slider {
    /// The value in words, shown next to the track (`55 %`).
    pub text: String,
    /// Where the knob stands, 0 to 1 ([`value_to_fraction`]).
    pub fraction: f32,
    pub less: u32,
    pub more: u32,
    pub track: u32,
}

/// Where a track was drawn, in the coordinates the group was drawn in: what a page keeps from [`group_tracks`] to answer the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Track {
    pub action: u32,
    pub rect: Rect,
}

/// The value at a fraction of the track, snapped to `step` and kept between `min` and `max`.
pub fn fraction_to_value(f: f32, min: f64, max: f64, step: f64) -> f64 {
    let f = f64::from(f.clamp(0.0, 1.0));
    let raw = min + f * (max - min);
    let v = if step > 0.0 { min + ((raw - min) / step).round() * step } else { raw };
    v.clamp(min, max)
}

/// Where a value stands on the track, 0 to 1.
pub fn value_to_fraction(v: f64, min: f64, max: f64) -> f32 {
    if max <= min {
        return 0.0;
    }
    (((v - min) / (max - min)).clamp(0.0, 1.0)) as f32
}

/// The new value a key gives a focused slider (`None`: the key is not for a slider, or the value would not change): Left and Right one step, Home and End the
/// ends, Page Up and Page Down ten steps.
pub fn slider_key(k: crate::event::UiKey, v: f64, min: f64, max: f64, step: f64) -> Option<f64> {
    use crate::event::UiKey;
    let big = 10.0 * step;
    let n = match k {
        UiKey::Left | UiKey::Down => v - step,
        UiKey::Right | UiKey::Up => v + step,
        UiKey::PageDown => v - big,
        UiKey::PageUp => v + big,
        UiKey::Home => min,
        UiKey::End => max,
        _ => return None,
    };
    let n = n.clamp(min, max);
    (n != v).then_some(n)
}

/// The drag of a slider's track by a pointer or a finger: a press on a track starts it, moves carry on (also outside the track), the lift ends it. Give it the
/// pointer in the same coordinates as the tracks (a scrolling page adds its offset first) and use the fraction it returns with [`fraction_to_value`]. While
/// [`SliderDrag::active`] the page must not scroll with the same finger.
#[derive(Clone, Copy, Debug, Default)]
pub struct SliderDrag {
    held: Option<Track>,
}

impl SliderDrag {
    pub fn active(&self) -> bool {
        self.held.is_some()
    }

    /// The track action and the fraction under the pointer, or `None` when the event is not the slider's.
    pub fn pointer(&mut self, p: &crate::event::Pointer, tracks: &[Track]) -> Option<(u32, f32)> {
        use crate::event::Phase;
        let at = |t: &Track| (t.action, ((p.x - t.rect.x) / t.rect.w.max(1.0)).clamp(0.0, 1.0));
        match p.phase {
            Phase::Down => {
                let t = tracks.iter().find(|t| t.rect.contains(p.x, p.y)).copied()?;
                self.held = Some(t);
                Some(at(&t))
            }
            Phase::Move => self.held.as_ref().map(at),
            Phase::Up | Phase::Cancel => {
                self.held = None;
                None
            }
        }
    }
}

/// One setting.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub title: String,
    pub subtitle: Option<String>,
    pub control: Control,
    /// The action of the whole row (0: the row is shown but does nothing, drawn quiet).
    pub action: u32,
    /// The row has the keyboard focus (an accent ring).
    pub focused: bool,
    /// The name a screen reader and a test know the row's control by, when it is not the title (an option is `<row>: <option>`).
    pub name: Option<String>,
    /// A colour chip at the left of the words (the wallpaper row shows the colours of the picture); the words move right to make room.
    pub chip: Option<crate::geom::Color>,
}

impl Row {
    pub fn new(title: &str, subtitle: Option<&str>, control: Control, action: u32) -> Row {
        Row { title: title.to_string(), subtitle: subtitle.map(str::to_string), control, action, focused: false, name: None, chip: None }
    }
    /// The name of the row's control when it is not the title.
    pub fn named(mut self, name: &str) -> Row {
        self.name = Some(name.to_string());
        self
    }
    /// A small rounded colour chip before the title (a swatch of what the row chooses).
    pub fn with_chip(mut self, color: crate::geom::Color) -> Row {
        self.chip = Some(color);
        self
    }
    pub fn focused(mut self, on: bool) -> Row {
        self.focused = on;
        self
    }
    /// A switch row with its one grey line.
    pub fn switch(title: &str, subtitle: &str, on: bool, action: u32) -> Row {
        Row::new(title, Some(subtitle), Control::Switch(on), action)
    }
    /// A row that only says something (no control): the title and its grey line.
    pub fn say(title: &str, subtitle: &str) -> Row {
        Row::new(title, Some(subtitle), Control::None, 0)
    }
    /// A row with the value now chosen and a chevron down.
    pub fn pick(title: &str, subtitle: &str, value: &str, action: u32) -> Row {
        Row::new(title, Some(subtitle), Control::Value(value.to_string()), action)
    }
    /// A row that opens a sub-page.
    pub fn go(title: &str, subtitle: &str, action: u32) -> Row {
        Row::new(title, Some(subtitle), Control::Chevron, action)
    }
    /// One option of an open choice (ticked when it is the chosen one).
    pub fn option(title: &str, chosen: bool, action: u32) -> Row {
        Row::new(title, None, Control::Check(chosen), action)
    }
}

/// A section: its heading, an optional switch on the heading, and its rows.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub heading: String,
    /// The switch on the heading: on or off and its action.
    pub toggle: Option<(bool, u32)>,
    pub rows: Vec<Row>,
}

impl Group {
    pub fn new(heading: &str, rows: Vec<Row>) -> Group {
        Group { heading: heading.to_string(), toggle: None, rows }
    }
    pub fn with_toggle(mut self, on: bool, action: u32) -> Group {
        self.toggle = Some((on, action));
        self
    }
}

fn switch(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, on: bool) {
    let th_h = r.h * 0.62;
    let track = Rect::new(r.x, r.y + (r.h - th_h) / 2.0, r.w, th_h);
    c.rrect(track, th_h / 2.0, if on { th.accent } else { th.border });
    let k = th_h - 2.0 * m.gap(Space::Xxs);
    let kx = if on { track.x + track.w - k - m.gap(Space::Xxs) } else { track.x + m.gap(Space::Xxs) };
    c.rrect(Rect::new(kx, track.y + m.gap(Space::Xxs), k, k), k / 2.0, th.card);
}

fn chevron(c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, cy: f32, down: bool) -> f32 {
    let size = m.size(TypeRole::Label);
    let glyph = if down { "\u{2304}" } else { "\u{203a}" };
    let w = c.measure(size, glyph, TextStyle::Bold);
    c.text(x, cy - size / 2.0, size, th.muted, glyph, TextStyle::Bold);
    w
}

/// Draw (or, with `draw` false, only measure) the group at `r.x`, `r.y`, `r.w` wide; returns the height used, with a gap below.
pub fn group(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, g: &Group) -> f32 {
    lay(c, th, m, r, g, true, &mut Vec::new())
}

/// [`group`], and the tracks of its slider rows are added to `tracks` (for [`SliderDrag`]).
pub fn group_tracks(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, g: &Group, tracks: &mut Vec<Track>) -> f32 {
    lay(c, th, m, r, g, true, tracks)
}

/// The height [`group`] would use.
pub fn group_height(c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32, g: &Group) -> f32 {
    lay(c, th, m, Rect::new(0.0, 0.0, w, 0.0), g, false, &mut Vec::new())
}

fn lay(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, g: &Group, draw: bool, tracks: &mut Vec<Track>) -> f32 {
    let mt = m.control_h();
    let pad = m.gap(Space::Md);
    let gap = m.gap(Space::Sm);
    let lsize = m.size(TypeRole::Label);
    let ssize = m.size(TypeRole::Small);
    let mut y = r.y;
    // the heading, with its switch at the right
    let sw = mt * 1.7;
    let head_w = if g.toggle.is_some() { (r.w - sw - gap).max(0.0) } else { r.w };
    let hlines: Vec<String> = wrap(c, m.size(TypeRole::Large), TextStyle::Bold, &g.heading, head_w).into_iter().take(2).collect();
    // a group without a heading has no heading line and no gap under it
    let hh = if g.heading.is_empty() { 0.0 } else { (hlines.len() as f32 * m.leading(m.size(TypeRole::Large))).max(mt) };
    if draw && hh > 0.0 {
        let mut ty = y + (hh - hlines.len() as f32 * m.leading(m.size(TypeRole::Large))) / 2.0;
        for l in &hlines {
            c.text(r.x, ty, m.size(TypeRole::Large), th.text, l, TextStyle::Bold);
            ty += m.leading(m.size(TypeRole::Large));
        }
        match g.toggle {
            Some((on, act)) => {
                let sr = Rect::new(r.x + r.w - sw, y, sw, mt);
                switch(c, th, m, sr, on);
                c.hit(Rect::new(r.x, y, r.w, hh), Hit::new(act, &format!("{} switch", g.heading), Role::Switch).with_state(if on { Hit::CHECKED } else { 0 }).with_value(if on { "on" } else { "off" }));
            }
            None => c.hit(Rect::new(r.x, y, head_w, hh), Hit::new(0, &g.heading, Role::Text)),
        }
    }
    y += hh + if hh > 0.0 { m.gap(Space::Xs) } else { 0.0 };
    if g.rows.is_empty() {
        return y - r.y;
    }
    // the rows: measure first, so the rounded group can be drawn under them
    struct Lay {
        title: Vec<String>,
        sub: Vec<String>,
        value: Option<String>,
        h: f32,
        /// A slider row whose control sits on its own line under the words (a narrow area or large text).
        stack: bool,
        /// The width of a slider's control when it sits at the right.
        side: f32,
        /// A value too long for the right side: its lines under the words, in full (nothing is cut with an ellipsis).
        vlines: Vec<String>,
    }
    let inner = (r.w - 2.0 * pad).max(0.0);
    let mut rows: Vec<Lay> = Vec::new();
    for row in &g.rows {
        let (cw, value) = match &row.control {
            Control::None => (0.0, None),
            Control::Switch(_) => (sw, None),
            Control::Chevron => (mt.min(inner / 4.0), None),
            Control::Check(_) => (mt.min(inner / 4.0), None),
            Control::Slider(_) => {
                let stacked = inner < m.em(36.0);
                let side = if stacked { 0.0 } else { (inner * 0.55).min(m.em(20.0)) };
                (side, None)
            }
            Control::Value(v) => {
                let cap = inner * 0.45;
                if c.measure(lsize, v, TextStyle::Regular) + gap + mt / 2.0 <= cap {
                    (c.measure(lsize, v, TextStyle::Regular) + gap + mt / 2.0, Some(v.clone()))
                } else {
                    // too long for the right side: the chevron stays at the right and the whole value is wrapped under the words
                    (mt.min(inner / 4.0), None)
                }
            }
        };
        let chip_w = if row.chip.is_some() { mt * 0.8 + gap } else { 0.0 };
        let left = (if cw == 0.0 { inner } else { (inner - cw - gap).max(0.0) } - chip_w).max(0.0);
        let title: Vec<String> = wrap(c, lsize, TextStyle::Bold, &row.title, left).into_iter().take(3).collect();
        let sub: Vec<String> = row.subtitle.as_deref().map(|s| wrap(c, ssize, TextStyle::Regular, s, left)).unwrap_or_default();
        let vlines: Vec<String> = match (&row.control, &value) {
            (Control::Value(v), None) => wrap(c, lsize, TextStyle::Regular, v, left),
            _ => Vec::new(),
        };
        let text_h = title.len() as f32 * m.leading(lsize) + sub.len() as f32 * m.leading(ssize) + vlines.len() as f32 * m.leading(lsize);
        let mut h = (text_h + 2.0 * m.gap(Space::Sm)).max(mt + m.gap(Space::Sm));
        let (stack, side) = match &row.control {
            Control::Slider(_) => (cw == 0.0, cw),
            _ => (false, 0.0),
        };
        if stack {
            h = text_h + 3.0 * m.gap(Space::Sm) + mt;
        }
        rows.push(Lay { title, sub, value, h, stack, side, vlines });
    }
    let total: f32 = rows.iter().map(|l| l.h).sum();
    if draw {
        widgets::surface(c, th, m, Rect::new(r.x, y, r.w, total), th.card, Radius::Md, false);
    }
    let mut ry = y;
    for (i, (row, l)) in g.rows.iter().zip(rows.iter()).enumerate() {
        if draw {
            let rr = Rect::new(r.x, ry, r.w, l.h);
            if i > 0 {
                c.rect(Rect::new(r.x + pad, ry, (r.w - 2.0 * pad).max(0.0), m.line(Line::Hair)), th.border);
            }
            let text_h = l.title.len() as f32 * m.leading(lsize) + l.sub.len() as f32 * m.leading(ssize) + l.vlines.len() as f32 * m.leading(lsize);
            let mut ty = ry + (l.h - text_h) / 2.0;
            let tx = if row.chip.is_some() { r.x + pad + mt * 0.8 + gap } else { r.x + pad };
            if let Some(col) = row.chip {
                let side = mt * 0.8;
                c.rrect(Rect::new(r.x + pad, ry + (l.h - side) / 2.0, side, side), m.radius(Radius::Sm), col);
            }
            let ink = if row.action == 0 { th.muted } else { th.text };
            for t in &l.title {
                c.text(tx, ty, lsize, ink, t, TextStyle::Bold);
                ty += m.leading(lsize);
            }
            for t in &l.sub {
                c.text(tx, ty, ssize, th.muted, t, TextStyle::Regular);
                ty += m.leading(ssize);
            }
            for t in &l.vlines {
                c.text(tx, ty, lsize, th.text, t, TextStyle::Regular);
                ty += m.leading(lsize);
            }
            let right = r.x + r.w - pad;
            let cy = ry + l.h / 2.0;
            let cname = row.name.clone().unwrap_or_else(|| row.title.clone());
            let mut hit = Hit::new(row.action, &cname, Role::Button);
            match &row.control {
                Control::Switch(on) => {
                    switch(c, th, m, Rect::new(right - sw, ry + (l.h - mt) / 2.0, sw, mt), *on);
                    hit = Hit::new(row.action, &cname, Role::Switch).with_state(if *on { Hit::CHECKED } else { 0 }).with_value(if *on { "on" } else { "off" });
                }
                Control::None => {}
                Control::Slider(sl) => {
                    let ctl = if l.stack { Rect::new(r.x + pad, ry + l.h - m.gap(Space::Sm) - mt, inner, mt) } else { Rect::new(right - l.side, ry + (l.h - mt) / 2.0, l.side, mt) };
                    slider_control(c, th, m, ctl, &row.title, sl, tracks);
                }
                Control::Check(on) => {
                    if *on {
                        let cw = c.measure(lsize, "\u{2713}", TextStyle::Bold);
                        c.text(right - cw, cy - lsize / 2.0, lsize, th.accent, "\u{2713}", TextStyle::Bold);
                    }
                    hit = Hit::new(row.action, &cname, Role::Button).with_state(if *on { Hit::CHECKED } else { 0 });
                }
                Control::Chevron => {
                    let cw = c.measure(lsize, "\u{203a}", TextStyle::Bold);
                    chevron(c, th, m, right - cw, cy, false);
                }
                Control::Value(_) => {
                    let t = l.value.clone().unwrap_or_default();
                    let cw0 = c.measure(lsize, "\u{2304}", TextStyle::Bold);
                    let cw = chevron(c, th, m, right - cw0, cy, true);
                    let tw = c.measure(lsize, &t, TextStyle::Regular);
                    c.text(right - cw - gap - tw, cy - lsize / 2.0, lsize, th.text, &t, TextStyle::Regular);
                    hit = hit.with_value(match &row.control {
                        Control::Value(v) => v.clone(),
                        _ => String::new(),
                    });
                }
            }
            let is_slider = matches!(row.control, Control::Slider(_));
            if row.action != 0 && row.control != Control::None && !is_slider {
                widgets::state_layer(c, th, m, rr, 0.0, row.action, th.text, false);
            }
            if row.focused {
                c.outline(rr, 0.0, m.tokens.focus_width(), th.accent);
            }
            if row.control == Control::None {
                c.hit(rr, Hit::new(0, &row.title, Role::Text).with_value(row.subtitle.clone().unwrap_or_default()));
            } else if is_slider {
                // the words are text; the track and the two buttons are the controls
                let tw = if l.stack { inner } else { (inner - l.side - gap).max(0.0) };
                let th_ = if l.stack { l.h - 3.0 * m.gap(Space::Sm) - mt + m.gap(Space::Sm) } else { l.h };
                c.hit(Rect::new(r.x + pad, ry, tw, th_.max(1.0)), Hit::new(0, &format!("{}: {}", row.title, row.subtitle.clone().unwrap_or_default()), Role::Text));
            } else {
                c.hit(rr, hit);
            }
        }
        ry += l.h;
    }
    y + total + m.gap(Space::Xxl) - r.y
}

/// The control of a slider row inside `r` (one smallest target high): the value in words, `-`, the track with its knob, `+`. The track is a hit region of role
/// `Slider` (value: the words) and is added to `tracks`; the two buttons are `Decrease <title>` and `Increase <title>`.
pub fn slider_control(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, title: &str, s: &Slider, tracks: &mut Vec<Track>) {
    let lsize = m.size(TypeRole::Label);
    let gap = m.gap(Space::Sm);
    let btn = r.h;
    let tw = c.measure(lsize, &s.text, TextStyle::Bold).min(r.w * 0.3);
    let text = fit(c, lsize, &s.text, TextStyle::Bold, tw);
    c.text(r.x, r.y + (r.h - lsize) / 2.0, lsize, th.text, &text, TextStyle::Bold);
    let minus = Rect::new(r.x + tw + gap, r.y, btn, r.h);
    let plus = Rect::new((r.right() - btn).max(minus.right()), r.y, btn, r.h);
    let track = Rect::new(minus.right() + gap / 2.0, r.y, (plus.x - gap / 2.0 - minus.right() - gap / 2.0).max(0.0), r.h);
    for (b, label, name, act) in [(minus, "\u{2212}", format!("Decrease {title}"), s.less), (plus, "+", format!("Increase {title}"), s.more)] {
        let rad = widgets::surface(c, th, m, b, th.card, Radius::Sm, false);
        c.outline(b, rad, m.line(Line::Normal), th.border);
        let gw = c.measure(lsize, label, TextStyle::Bold);
        c.text(b.x + (b.w - gw) / 2.0, b.y + (b.h - lsize) / 2.0, lsize, th.text, label, TextStyle::Bold);
        c.hit(b, Hit::new(act, name, Role::Button));
    }
    let bar_h = (r.h * 0.18).max(2.0);
    let bar = Rect::new(track.x, r.y + (r.h - bar_h) / 2.0, track.w, bar_h);
    c.rrect(bar, bar_h / 2.0, th.border);
    let f = s.fraction.clamp(0.0, 1.0);
    c.rrect(Rect::new(bar.x, bar.y, bar.w * f, bar_h), bar_h / 2.0, th.accent);
    let kd = r.h * 0.55;
    let kx = (bar.x + bar.w * f - kd / 2.0).clamp(bar.x - kd / 2.0, bar.x + bar.w - kd / 2.0);
    c.rrect(Rect::new(kx, r.y + (r.h - kd) / 2.0, kd, kd), kd / 2.0, th.accent);
    c.hit(track, Hit::new(s.track, title, Role::Slider).with_value(s.text.as_str()));
    tracks.push(Track { action: s.track, rect: track });
}
