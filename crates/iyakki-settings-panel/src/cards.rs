//! The one card of the Settings pages (a shared copy of the Agents card, so the Models, Browser, Developer, Sound and Voice pages draw the same card; `progress` is the bar of a running job).
//! One card per profile or tunnel, shared by Settings, VPN and Settings, SSH tunnels (and any page that lists things the person switches on and off):
//! the name at the left, small badges (the kind, the mode), one line in words for the state, an on/off switch, the card's own buttons and a "⋮" menu at
//! the right. Every control carries the action of ITS card (the page registers one action per control), so nothing depends on a "chosen row": a tap
//! on the switch of the second card changes the second card. Touching the name or the state line opens the details (`expanded`), Enter or Right does
//! the same from the keyboard.
//!
//! The page-level header ("+ Add" at the left, "Logs" at the right) is [`header`]. Everything is sized from the skin's tokens; a control is never
//! smaller than the skin's smallest target; the words wrap and the controls wrap to a second line at 360 wide and at 3x text.

use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::cards::{badge, badge_width, Tone as BadgeTone};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::tokens::{Radius, Space};
use iyakki_ui_sdk::widgets;

use iyakki_ui_sdk::geom::Color;
use iyakki_ui_sdk::size::Metrics;
use iyakki_ui_sdk::theme::Theme;

/// The theme and the metrics of one frame.
#[derive(Clone, Copy)]
pub struct Ink<'a> {
    pub th: &'a Theme,
    pub m: &'a Metrics,
}

/// The colour of a line of words.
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
}

/// What one card shows. The `u32`s are the actions the page registered for this card's controls.
#[derive(Clone, Debug)]
pub struct CardSpec {
    pub name: String,
    pub badges: Vec<(String, BadgeTone)>,
    /// The state in words, in the tone of the state.
    pub state: String,
    pub tone: Tone,
    /// The switch: on or off and its action (None: the card has no switch).
    pub switch: Option<(bool, u32)>,
    /// Touching the name or the state opens or closes the details.
    pub body: u32,
    /// The card's own buttons: label, action, and whether it is the main one.
    pub buttons: Vec<(String, u32, bool)>,
    /// The "⋮" action, and the items it holds (shown under the card while the menu is open): label, action, dangerous.
    pub menu: u32,
    pub menu_items: Vec<(String, u32, bool)>,
    pub menu_open: bool,
    pub expanded: bool,
    pub focused: bool,
    /// The lines shown while expanded.
    pub details: Vec<(String, Tone)>,
    /// A running job: the label, the fraction (none: no bar, only the line) and the words at the right of the bar.
    pub progress: Option<(String, Option<f32>, String)>,
}

/// The name of a control of a card: what the screen reader says and what a test looks for.
pub fn control_name(label: &str, card: &str) -> String {
    format!("{label} ({card})")
}

/// The name of the switch of a card.
pub fn switch_name(card: &str) -> String {
    format!("{card} on/off")
}

/// The name of the "⋮" control of a card.
pub fn menu_name(card: &str) -> String {
    control_name("More", card)
}

/// The header of a page of cards: "+ Add" at the left, "Logs" at the right (one row, even at 360 wide). Returns the y below it.
pub fn header(ink: Ink, c: &mut dyn Canvas, x: f32, y: f32, w: f32, add: u32, logs: u32, logs_label: &str) -> f32 {
    let size = ink.m.size(TypeRole::Label);
    let h = ink.m.min_target().max(size * 2.0);
    let pad = 2.0 * ink.m.gap(Space::Xl);
    let aw = (c.measure(size, "+ Add", TextStyle::Bold) + pad).min(w / 2.0);
    let lw = (c.measure(size, logs_label, TextStyle::Bold) + pad).min(w / 2.0);
    widgets::button(c, ink.th, ink.m, Rect::new(x, y, aw, h), "+ Add", add, true);
    widgets::button(c, ink.th, ink.m, Rect::new(x + w - lw, y, lw, h), logs_label, logs, false);
    y + h + ink.m.gap(Space::Sm)
}

/// Draw a card at `(x, y)`, `w` wide; returns the y below it (with a small gap).
pub fn draw(ink: Ink, c: &mut dyn Canvas, x: f32, y: f32, w: f32, s: &CardSpec) -> f32 {
    draw_with(ink, c, x, y, w, s, None)
}

/// A card with a small "\u{00d7}" at its top right instead of the "\u{22ee}" menu (a tile that is removed, not configured): `remove` is the action of the
/// "\u{00d7}" and `name` what a screen reader and a test call it (for example `Remove (Maria's phone)`). The card's own menu is not drawn.
pub fn draw_closable(ink: Ink, c: &mut dyn Canvas, x: f32, y: f32, w: f32, s: &CardSpec, remove: u32, name: &str) -> f32 {
    let mut own = s.clone();
    own.menu = remove;
    own.menu_items = Vec::new();
    own.menu_open = false;
    draw_with(ink, c, x, y, w, &own, Some(("\u{00d7}", name.to_string())))
}

fn draw_with(ink: Ink, c: &mut dyn Canvas, x: f32, y: f32, w: f32, s: &CardSpec, menu_look: Option<(&str, String)>) -> f32 {
    let h = lay(ink, c, x, y, w, s, false, &menu_look);
    let r = Rect::new(x, y, w, h);
    widgets::surface(c, ink.th, ink.m, r, ink.th.card, Radius::Md, false);
    if s.focused {
        c.outline(r, ink.m.tokens.radius_for(Radius::Md, h.min(w)), ink.m.tokens.focus_width(), ink.th.accent);
    }
    lay(ink, c, x, y, w, s, true, &menu_look);
    y + h + ink.m.gap(Space::Sm)
}

fn button_at(ink: Ink, c: &mut dyn Canvas, r: Rect, label: &str, name: String, action: u32, primary: bool, danger: bool) {
    let rad = widgets::surface(c, ink.th, ink.m, r, if primary { ink.th.card_sel } else { ink.th.card }, Radius::Sm, false);
    c.outline(r, rad, if primary { ink.m.tokens.focus_width() } else { ink.m.line(iyakki_ui_sdk::tokens::Line::Normal) }, if primary { ink.th.accent } else { ink.th.border });
    widgets::state_layer(c, ink.th, ink.m, r, rad, action, ink.th.text, false);
    let size = ink.m.size(TypeRole::Label);
    let tw = c.measure(size, label, TextStyle::Bold);
    c.text(r.x + ((r.w - tw) / 2.0).max(0.0), r.y + ((r.h - size) / 2.0).max(0.0), size, if danger { ink.th.err } else { ink.th.text }, label, TextStyle::Bold);
    c.hit(r, Hit::new(action, name, Role::Button));
}

/// One pass over the card: with `draw` false it only measures (the card's own box is drawn between the two passes).
fn lay(ink: Ink, c: &mut dyn Canvas, x: f32, y: f32, w: f32, s: &CardSpec, draw: bool, menu_look: &Option<(&str, String)>) -> f32 {
    let m = ink.m;
    let pad = m.gap(Space::Md);
    let gap = m.gap(Space::Sm);
    let mt = m.control_h();
    let (ix, iw) = (x + pad, (w - 2.0 * pad).max(0.0));
    let top = y + pad;
    let lsize = m.size(TypeRole::Label);
    // the header: the name, then the switch and the menu at the right
    let has_menu = s.menu != 0 || !s.menu_items.is_empty();
    let menu_w = if has_menu { mt } else { 0.0 };
    let menu_r = Rect::new(ix + iw - menu_w, top, menu_w, mt);
    let sw = if s.switch.is_some() { mt * 1.7 } else { 0.0 };
    let sw_r = Rect::new(menu_r.x - if has_menu { gap } else { 0.0 } - sw, top, sw, mt);
    let name_w = (if s.switch.is_some() { sw_r.x } else { menu_r.x } - gap - ix).max(0.0);
    let name_w = if s.switch.is_none() && !has_menu { iw } else { name_w };
    let name_lines = wrap(c, lsize, TextStyle::Bold, &s.name, name_w);
    let name_lines: Vec<String> = name_lines.into_iter().take(2).collect();
    let hh = mt.max(name_lines.len() as f32 * m.leading(lsize));
    if draw {
        let mut ty = top + (hh - name_lines.len() as f32 * m.leading(lsize)) / 2.0;
        for l in &name_lines {
            c.text(ix, ty, lsize, ink.th.text, l, TextStyle::Bold);
            ty += m.leading(lsize);
        }
        let body_state = (if s.focused { Hit::SELECTED } else { 0 }) | (if s.expanded { Hit::EXPANDED } else { 0 });
        c.hit(Rect::new(ix, top, name_w, hh), Hit::new(s.body, s.name.clone(), Role::Button).with_state(body_state));
        if let Some((on, act)) = s.switch {
            let th = sw_r.h * 0.62;
            let track = Rect::new(sw_r.x, sw_r.y + (sw_r.h - th) / 2.0, sw_r.w, th);
            c.rrect(track, th / 2.0, if on { ink.th.accent } else { ink.th.border });
            let k = th - 2.0 * m.gap(Space::Xxs);
            let kx = if on { track.x + track.w - k - m.gap(Space::Xxs) } else { track.x + m.gap(Space::Xxs) };
            c.rrect(Rect::new(kx, track.y + m.gap(Space::Xxs), k, k), k / 2.0, ink.th.card);
            c.hit(sw_r, Hit::new(act, switch_name(&s.name), Role::Switch).with_state(if on { Hit::CHECKED } else { 0 }).with_value(if on { "on" } else { "off" }));
        }
        if has_menu {
            match menu_look {
                Some((glyph, name)) => button_at(ink, c, menu_r, glyph, name.clone(), s.menu, false, true),
                None => button_at(ink, c, menu_r, "\u{22ee}", menu_name(&s.name), s.menu, false, false),
            }
        }
        // the "⋮" box says it is open with an accent ring
        if has_menu && s.menu_open {
            c.outline(menu_r, m.tokens.radius_for(Radius::Sm, mt), m.tokens.focus_width(), ink.th.accent);
        }
    }
    let mut cy = top + hh + m.gap(Space::Xs);
    // the badges, wrapping
    let bsize = m.size(TypeRole::Small);
    let bh = bsize + 2.0 * m.gap(Space::Xs);
    let mut bx = ix;
    let mut brow = 0;
    for (t, tone) in &s.badges {
        let bw = badge_width(c, m, t).min(iw);
        if bx > ix && bx + bw > ix + iw {
            bx = ix;
            cy += bh + m.gap(Space::Xs);
        }
        if draw {
            badge(c, ink.th, m, (bx, cy), iw, t, *tone);
        }
        bx += bw + m.gap(Space::Xs);
        brow = 1;
    }
    if brow == 1 {
        cy += bh + m.gap(Space::Xs);
    }
    // the state line in words (touching it opens the details too)
    let ssize = m.size(TypeRole::Small);
    let lines = wrap(c, ssize, TextStyle::Regular, &s.state, iw);
    let sh = lines.len() as f32 * m.leading(ssize);
    if draw {
        let mut ty = cy;
        for l in &lines {
            c.text(ix, ty, ssize, ink.color(s.tone), l, TextStyle::Regular);
            ty += m.leading(ssize);
        }
        c.hit(Rect::new(ix, cy, iw, (sh + m.gap(Space::Sm)).max(mt)), Hit::new(s.body, s.state.clone(), Role::Button).with_state(if s.expanded { Hit::EXPANDED } else { 0 }));
    }
    cy += (sh + m.gap(Space::Sm)).max(mt);
    // the bar of a running job
    if let Some((label, fraction, text)) = &s.progress {
        if let Some(f) = fraction {
            let used = if draw {
                widgets_bar(ink, c, Rect::new(ix, cy, iw, 0.0), label, *f, text)
            } else {
                m.leading(ssize) + m.gap(Space::Xxs) + m.gap(Space::Md)
            };
            cy += used + m.gap(Space::Sm);
        }
    }
    // the card's own buttons, then the open menu
    let bh = mt.max(lsize * 2.0);
    for (items, menu) in [(&s.buttons, false), (&s.menu_items, true)] {
        if items.is_empty() || (menu && !s.menu_open) {
            continue;
        }
        let mut bx = ix;
        for (label, act, extra) in items.iter() {
            let bw = (c.measure(lsize, label, TextStyle::Bold) + 2.0 * m.gap(Space::Xl)).min(iw);
            if bx > ix && bx + bw > ix + iw {
                bx = ix;
                cy += bh + gap;
            }
            if draw {
                button_at(ink, c, Rect::new(bx, cy, bw, bh), label, control_name(label, &s.name), *act, !menu && *extra, menu && *extra);
            }
            bx += bw + gap;
        }
        cy += bh + gap;
    }
    // the details
    if s.expanded {
        for (t, tone) in &s.details {
            let ls = wrap(c, ssize, TextStyle::Regular, t, iw);
            let hgt = ls.len() as f32 * m.leading(ssize);
            if draw {
                let mut ty = cy;
                for l in &ls {
                    let t = fit(c, ssize, l, TextStyle::Regular, iw);
                    c.text(ix, ty, ssize, ink.color(*tone), &t, TextStyle::Regular);
                    ty += m.leading(ssize);
                }
                c.hit(Rect::new(ix, cy, iw, hgt.max(1.0)), Hit::new(0, t.clone(), Role::Text));
            }
            cy += hgt + m.gap(Space::Xs);
        }
    }
    cy + pad - y
}

/// The bar of a job; returns the height it used.
fn widgets_bar(ink: Ink, c: &mut dyn Canvas, r: Rect, label: &str, f: f32, text: &str) -> f32 {
    iyakki_ui_sdk::cards::progress_bar(c, ink.th, ink.m, r, label, f, text, BadgeTone::Accent).h
}
