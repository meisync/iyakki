//! The settings group of the Settings pages (owner inspiration 2026-12-06, the Ubuntu Settings Dock page): a bold heading, then ONE rounded group per section;
//! each row is a bold title with a one-line quiet subtitle at the left and ONE control at the right: a switch, a choice (the value and a chevron that opens the
//! chooser), a number with its minus and plus, or a chevron that opens a sub-page. Thin dividers sit between the rows. A switch may sit on the heading itself
//! (the sub-rows follow it). Use it for plain settings; use the cards of [`crate::cards`] for things that have a state of their own (accounts, installs,
//! devices). The rows are sized from the skin's tokens, never smaller than the skin's smallest target, and the words wrap at 360 wide and at 3x text.
//!
//! The whole row is the control for a switch, a choice and a chevron (a finger finds it); its name is the title, so a test and a screen reader find
//! `Auto-hide the Dock`. The number's two buttons are named `Decrease <title>` and `Increase <title>`.

use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::tokens::{Line, Radius, Space};
use iyakki_ui_sdk::settingrows::{slider_control, Slider, Track};
use iyakki_ui_sdk::widgets;

use crate::cards::{Ink, Tone};

/// The one control at the right of a row.
#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    /// On or off.
    Switch(bool),
    /// The value in words and a chevron down; the tap opens the chooser.
    Choice(String),
    /// A number with its words (`48`, `3 minutes`) and the two buttons `(less, more)` actions.
    Number(String, u32, u32),
    /// A chevron right: opens a sub-page, a form or a chooser.
    Chevron,
    /// Words only (a state that nothing changes here).
    Value(String),
    /// A slider (the SDK's [`Slider`]: value in words, a draggable track of role `Slider`, minus and plus). The row's `action` is not used.
    Slider(Slider),
}

/// One row. `action` is the tap of the whole row (flip, open); `0` for a [`Control::Value`] or a [`Control::Number`].
#[derive(Clone, Debug)]
pub struct Row {
    pub title: String,
    pub subtitle: String,
    pub control: Control,
    pub action: u32,
    pub tone: Tone,
}

impl Row {
    pub fn new(title: &str, subtitle: &str, control: Control, action: u32) -> Row {
        Row { title: title.into(), subtitle: subtitle.into(), control, action, tone: Tone::Muted }
    }
    pub fn tone(mut self, t: Tone) -> Row {
        self.tone = t;
        self
    }
}

/// A heading and the rows under it; `switch` puts a switch on the heading itself (its action).
#[derive(Clone, Debug)]
pub struct Group {
    pub heading: String,
    pub switch: Option<(bool, u32)>,
    pub rows: Vec<Row>,
    /// The row the keyboard is on (a ring is drawn round it).
    pub focus: Option<usize>,
}

impl Group {
    pub fn new(heading: &str, rows: Vec<Row>) -> Group {
        Group { heading: heading.into(), switch: None, rows, focus: None }
    }
    pub fn with_focus(mut self, row: Option<usize>) -> Group {
        self.focus = row;
        self
    }
    pub fn with_switch(mut self, on: bool, action: u32) -> Group {
        self.switch = Some((on, action));
        self
    }
}

pub fn less_name(title: &str) -> String {
    format!("Decrease {title}")
}
pub fn more_name(title: &str) -> String {
    format!("Increase {title}")
}

fn switch_at(ink: Ink, c: &mut dyn Canvas, r: Rect, on: bool) {
    let m = ink.m;
    let th = r.h * 0.62;
    let track = Rect::new(r.x, r.y + (r.h - th) / 2.0, r.w, th);
    c.rrect(track, th / 2.0, if on { ink.th.accent } else { ink.th.border });
    let k = th - 2.0 * m.gap(Space::Xxs);
    let kx = if on { track.x + track.w - k - m.gap(Space::Xxs) } else { track.x + m.gap(Space::Xxs) };
    c.rrect(Rect::new(kx, track.y + m.gap(Space::Xxs), k, k), k / 2.0, ink.th.card);
}

fn small_button(ink: Ink, c: &mut dyn Canvas, r: Rect, label: &str, name: String, action: u32) {
    let rad = widgets::surface(c, ink.th, ink.m, r, ink.th.card, Radius::Sm, false);
    c.outline(r, rad, ink.m.line(Line::Normal), ink.th.border);
    let size = ink.m.size(TypeRole::Label);
    let tw = c.measure(size, label, TextStyle::Bold);
    c.text(r.x + ((r.w - tw) / 2.0).max(0.0), r.y + ((r.h - size) / 2.0).max(0.0), size, ink.th.text, label, TextStyle::Bold);
    c.hit(r, Hit::new(action, name, Role::Button));
}

/// Draw a group at `(x, y)`, `w` wide; returns the y below it.
pub fn draw(ink: Ink, c: &mut dyn Canvas, x: f32, y: f32, w: f32, g: &Group) -> f32 {
    draw_tracks(ink, c, x, y, w, g, &mut Vec::new())
}

/// [`draw`], and the tracks of the slider rows are added to `tracks` (for `iyakki_ui_sdk::settingrows::SliderDrag`), in the coordinates drawn in.
pub fn draw_tracks(ink: Ink, c: &mut dyn Canvas, x: f32, y: f32, w: f32, g: &Group, tracks: &mut Vec<Track>) -> f32 {
    let m = ink.m;
    let mt = m.min_target();
    let pad = m.gap(Space::Md);
    let gap = m.gap(Space::Sm);
    let hsize = m.size(TypeRole::Large);
    // the heading, with its switch at the right
    let sw = if g.switch.is_some() { mt * 1.7 } else { 0.0 };
    let hw = (w - sw - if sw > 0.0 { gap } else { 0.0 }).max(0.0);
    let hl: Vec<String> = wrap(c, hsize, TextStyle::Bold, &g.heading, hw).into_iter().take(3).collect();
    let hh = (hl.len() as f32 * m.leading(hsize)).max(if sw > 0.0 { mt } else { 0.0 });
    let mut ty = y + (hh - hl.len() as f32 * m.leading(hsize)) / 2.0;
    for l in &hl {
        c.text(x, ty, hsize, ink.th.text, l, TextStyle::Bold);
        ty += m.leading(hsize);
    }
    if !g.heading.is_empty() {
        c.hit(Rect::new(x, y, hw, hh), Hit::new(0, g.heading.clone(), Role::Text));
    }
    if let Some((on, act)) = g.switch {
        let r = Rect::new(x + w - sw, y, sw, mt.max(hh));
        switch_at(ink, c, r, on);
        c.hit(r, Hit::new(act, g.heading.clone(), Role::Switch).with_state(if on { Hit::CHECKED } else { 0 }).with_value(if on { "on" } else { "off" }));
    }
    let top = y + hh + if hh > 0.0 { m.gap(Space::Xs) } else { 0.0 };
    // measure the rows, then draw the group's rounded box, then the rows
    let rows_h: Vec<f32> = g.rows.iter().map(|r| row(ink, c, x, 0.0, w, r, false, &mut Vec::new())).collect();
    let total: f32 = rows_h.iter().sum();
    let box_r = Rect::new(x, top, w, total.max(1.0));
    widgets::surface(c, ink.th, ink.m, box_r, ink.th.card, Radius::Md, false);
    let mut ry = top;
    for (i, r) in g.rows.iter().enumerate() {
        if i > 0 {
            c.rect(Rect::new(x + pad, ry, (w - 2.0 * pad).max(0.0), m.line(Line::Hair)), ink.th.border);
        }
        row(ink, c, x, ry, w, r, true, tracks);
        if g.focus == Some(i) {
            c.outline(Rect::new(x, ry, w, rows_h[i]), ink.m.tokens.radius_for(Radius::Sm, rows_h[i].min(w)), ink.m.tokens.focus_width(), ink.th.accent);
        }
        ry += rows_h[i];
    }
    top + total + m.gap(Space::Xxl)
}

/// One row; with `draw` false it only measures. Returns its height.
#[allow(clippy::too_many_arguments)]
fn row(ink: Ink, c: &mut dyn Canvas, x: f32, y: f32, w: f32, r: &Row, draw: bool, tracks: &mut Vec<Track>) -> f32 {
    let m = ink.m;
    let mt = m.control_h();
    let pad = m.gap(Space::Md);
    let gap = m.gap(Space::Sm);
    let (ix, iw) = (x + pad, (w - 2.0 * pad).max(0.0));
    let tsize = m.size(TypeRole::Label);
    let ssize = m.size(TypeRole::Small);
    // the control at the right
    let cw = match &r.control {
        Control::Switch(_) => mt * 1.7,
        Control::Choice(v) => {
            let want = c.measure(tsize, v, TextStyle::Bold) + mt;
            if want > iw * 0.45 {
                mt
            } else {
                want
            }
        }
        Control::Number(v, _, _) => (c.measure(tsize, v, TextStyle::Bold) + 2.0 * mt + 2.0 * gap).min(iw * 0.6),
        Control::Chevron => mt,
        Control::Value(v) => {
            let want = c.measure(tsize, v, TextStyle::Regular);
            if want > iw * 0.45 {
                0.0
            } else {
                want
            }
        }
        Control::Slider(_) => {
            if iw < m.em(36.0) {
                0.0
            } else {
                (iw * 0.55).min(m.em(20.0))
            }
        }
    };
    let stack = matches!(r.control, Control::Slider(_)) && cw == 0.0;
    let tw = if cw == 0.0 { iw } else { (iw - cw - gap).max(iw * 0.3) };
    let tl = wrap(c, tsize, TextStyle::Bold, &r.title, tw);
    let sl = if r.subtitle.is_empty() { Vec::new() } else { wrap(c, ssize, TextStyle::Regular, &r.subtitle, tw) };
    // a value too long for the right side is wrapped in full under the words (nothing is cut with an ellipsis)
    let vlines: Vec<String> = match &r.control {
        Control::Choice(v) if c.measure(tsize, v, TextStyle::Bold) + mt > iw * 0.45 => wrap(c, tsize, TextStyle::Regular, v, tw),
        Control::Value(v) if !v.is_empty() && c.measure(tsize, v, TextStyle::Regular) > iw * 0.45 => wrap(c, tsize, TextStyle::Regular, v, tw),
        _ => Vec::new(),
    };
    let text_h = tl.len() as f32 * m.leading(tsize) + sl.len() as f32 * m.leading(ssize) + vlines.len() as f32 * m.leading(tsize);
    let h = if stack { text_h + 3.0 * gap + mt } else { (text_h + 2.0 * gap).max(mt + gap) };
    if !draw {
        return h;
    }
    let mut ty = y + (h - text_h) / 2.0;
    for l in &tl {
        c.text(ix, ty, tsize, ink.th.text, l, TextStyle::Bold);
        ty += m.leading(tsize);
    }
    for l in &sl {
        c.text(ix, ty, ssize, ink.color(r.tone), l, TextStyle::Regular);
        ty += m.leading(ssize);
    }
    for l in &vlines {
        c.text(ix, ty, tsize, ink.th.text, l, TextStyle::Regular);
        ty += m.leading(tsize);
    }
    let cr = if stack { Rect::new(ix, y + h - gap - mt, iw, mt) } else { Rect::new(x + w - pad - cw, y + (h - mt) / 2.0, cw, mt) };
    let whole = Rect::new(x, y, w, h);
    match &r.control {
        Control::Switch(on) => {
            switch_at(ink, c, cr, *on);
            c.hit(whole, Hit::new(r.action, r.title.clone(), Role::Switch).with_state(if *on { Hit::CHECKED } else { 0 }).with_value(if *on { "on" } else { "off" }));
        }
        Control::Choice(v) => {
            if vlines.is_empty() {
                let t = fit(c, tsize, v, TextStyle::Bold, (cw - mt * 0.6).max(0.0));
                c.text(cr.x, cr.y + (mt - tsize) / 2.0, tsize, ink.th.text, &t, TextStyle::Bold);
            }
            c.text(cr.x + cr.w - mt * 0.5, cr.y + (mt - tsize) / 2.0, tsize, ink.th.muted, "\u{2304}", TextStyle::Bold);
            c.hit(whole, Hit::new(r.action, r.title.clone(), Role::Button).with_value(v.as_str()).on_release());
        }
        Control::Chevron => {
            c.text(cr.x + (cr.w - tsize * 0.5) / 2.0, cr.y + (mt - tsize) / 2.0, tsize, ink.th.muted, "\u{203a}", TextStyle::Bold);
            c.hit(whole, Hit::new(r.action, r.title.clone(), Role::Button));
        }
        Control::Value(v) => {
            let t = if vlines.is_empty() { fit(c, tsize, v, TextStyle::Regular, cw) } else { String::new() };
            c.text(cr.x, cr.y + (mt - tsize) / 2.0, tsize, ink.color(r.tone), &t, TextStyle::Regular);
            if r.action != 0 {
                // a row of an open list of choices: the whole row is the button
                c.hit(Rect::new(x, y, w, h), Hit::new(r.action, r.title.clone(), Role::Button).with_value(v.as_str()));
            } else {
                c.hit(Rect::new(x, y, w, h), Hit::new(0, if v.is_empty() { r.title.clone() } else { format!("{}: {v}", r.title) }, Role::Text));
            }
        }
        Control::Slider(sl) => {
            slider_control(c, ink.th, ink.m, cr, &r.title, sl, tracks);
            let wtext = if stack { iw } else { (iw - cw - gap).max(0.0) };
            let wh = if stack { (h - 2.0 * gap - mt).max(1.0) } else { h };
            c.hit(Rect::new(ix, y, wtext, wh), Hit::new(0, format!("{}: {}", r.title, r.subtitle), Role::Text));
        }
        Control::Number(v, less, more) => {
            let b = Rect::new(cr.x, cr.y, mt, mt);
            small_button(ink, c, b, "\u{2212}", less_name(&r.title), *less);
            let b2 = Rect::new(cr.x + cr.w - mt, cr.y, mt, mt);
            small_button(ink, c, b2, "+", more_name(&r.title), *more);
            let mid = (cr.w - 2.0 * mt).max(0.0);
            let t = fit(c, tsize, v, TextStyle::Bold, mid);
            let vw = c.measure(tsize, &t, TextStyle::Bold);
            c.text(cr.x + mt + (mid - vw) / 2.0, cr.y + (mt - tsize) / 2.0, tsize, ink.th.text, &t, TextStyle::Bold);
            c.hit(Rect::new(ix, y, (cr.x - ix - gap).max(0.0), h), Hit::new(0, format!("{}: {v}", r.title), Role::Text));
        }
    }
    h
}
