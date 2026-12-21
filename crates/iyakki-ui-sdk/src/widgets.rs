//! A few shared widgets over `Canvas`, so every app looks the same and every control has a name, a role and a large enough target.
//! Each one draws inside the rectangle it is given (never outside it, at any size class or text size) and returns what it used.
//! Radii, borders, gaps, shadows, glass and text sizes all come from the skin's tokens through `Metrics` (`m.tokens`, `m.gap`,
//! `m.size`): this file has no number of its own for them (a test scans for that).

use iyakki_uikit::theme::Theme;
use iyakki_uikit::wallpaper;

use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
use crate::chatview::wrap;
use crate::geom::{Color, Rect};
use crate::size::{Metrics, TypeRole};
use crate::skin::{ButtonStyle, Class, FieldStyle};
use crate::tokens::{Line, Radius, Space};

/// The strength of the accent glow behind a raised surface and of the luminous edge (a skin with glow only).
const GLOW_ALPHA: u8 = 70;
const EDGE_ALPHA: u8 = 170;
/// How many focus widths the glow spreads.
const GLOW_SPREAD: f32 = 3.0;

/// The preferred width of a wallpaper swatch.
const SWATCH_W: f32 = 120.0;
/// The alpha of a glass surface (a translucent fill over what is behind).
const GLASS_ALPHA: u8 = 200;

/// A fill as the skin wants it: translucent when the skin has glass, else the plain colour.
pub fn glass_fill(m: &Metrics, c: Color) -> Color {
    if m.tokens.glass { [c[0], c[1], c[2], c[3].min(GLASS_ALPHA)] } else { c }
}

/// The colour a button face really shows: `fill` as the skin draws it (a glass skin makes it see-through) mixed over the panel the button sits on.
/// The label of a button is chosen against this, not against the opaque colour (2026-12-04: a glass skin gave Save a label chosen for a face it did not have).
pub fn face_seen(m: &Metrics, th: &Theme, fill: Color) -> Color {
    let f = glass_fill(m, fill);
    let mixed = iyakki_uikit::fx::mix(th.panel, [f[0], f[1], f[2], th.panel[3]], f32::from(f[3]) / f32::from(u8::MAX));
    iyakki_uikit::fx::with_alpha(mixed, u8::MAX)
}

/// The veil of a state layer (F-SDK-814) in `ink` over a control's face: the skin's hover strength while the pointer is over the control with this
/// `action`, its press strength while the mouse holds it down (a ripple grows from the point of the press over the host clock), its focus strength
/// when `focused`. Draws nothing for a skin with no layers (what the widgets always drew), in High contrast, or when the pointer is unknown (a
/// touch screen has no hover; its press still shows). With reduced motion the ripple is whole at once, with no growth. Returns the strongest alpha drawn.
#[allow(clippy::too_many_arguments)]
pub fn state_layer(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, rad: f32, action: u32, ink: Color, focused: bool) -> u8 {
    let l = m.skin.layers;
    if !l.any() || !crate::effects::live(th) {
        return 0;
    }
    let veil = |pct: u8| (u16::from(pct) * 255 / 100) as u8;
    let (hover, pressed) = (m.pointer.hover == Some(action), m.pointer.pressed == Some(action));
    // the control the keyboard walk is on has the focus veil without the caller saying so
    let mut base = if focused || m.pointer.focus == Some(action) { l.focus } else { 0 };
    if !hover && !pressed && m.pointer.left == Some(action) {
        // the pointer just left: the hover veil fades out over the same time it grew in (gone at once with reduced motion and in High contrast)
        let dur = crate::effects::motion_ms(m, th);
        if dur > 0 {
            let t = (m.pointer.now_ms.saturating_sub(m.pointer.left_ms) as f32 / dur as f32).clamp(0.0, 1.0);
            let k = 1.0 - t * t;
            base = base.max((f32::from(l.hover) * k).round() as u8);
        }
    }
    if hover || pressed {
        // the veil grows over the skin's fast motion time from the moment the pointer came over (whole at once when the host does not say, with
        // reduced motion and in High contrast: `motion_ms` is 0 then)
        let dur = crate::effects::motion_ms(m, th);
        let k = match (m.pointer.hover_ms, dur) {
            (Some(t0), d) if d > 0 => (m.pointer.now_ms.saturating_sub(t0) as f32 / d as f32).clamp(0.0, 1.0),
            _ => 1.0,
        };
        // eased out, as the ripple is
        let k = 1.0 - (1.0 - k) * (1.0 - k);
        let grown = (f32::from(l.hover) * k).round() as u8;
        base = base.max(if pressed { l.hover } else { grown });
    }
    if base > 0 {
        c.rrect(r, rad, [ink[0], ink[1], ink[2], veil(base)]);
    }
    let mut shown = veil(base);
    if pressed && l.press > 0 {
        let dur = crate::effects::motion_ms(m, th) * 2;
        let t = if dur == 0 { 1.0 } else { (m.pointer.now_ms.saturating_sub(m.pointer.press_ms) as f32 / dur as f32).clamp(0.0, 1.0) };
        // the ripple: a rounded rectangle that grows from the point of the press to cover the control, easing out
        let k = 1.0 - (1.0 - t) * (1.0 - t);
        let (px, py) = m.pointer.press_at.map_or((r.x + r.w / 2.0, r.y + r.h / 2.0), |(x, y)| (x.clamp(r.x, r.right()), y.clamp(r.y, r.bottom())));
        let start = r.h * RIPPLE_START;
        let (w, h) = (start + (r.w - start) * k, start + (r.h - start) * k);
        let g = Rect::new((px - w / 2.0).clamp(r.x, (r.right() - w).max(r.x)), (py - h / 2.0).clamp(r.y, (r.bottom() - h).max(r.y)), w.min(r.w), h.min(r.h));
        let a = veil(l.press);
        c.rrect(g, rad.min(g.h / 2.0), [ink[0], ink[1], ink[2], a]);
        shown = shown.max(a);
    }
    shown
}

/// How big the ripple of a press is when it starts, as a share of the control's height.
const RIPPLE_START: f32 = 0.4;

/// A raised surface: the skin's soft shadow (none when flat), then the fill. Returns the radius used.
pub fn surface(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, fill: Color, radius: Radius, raised: bool) -> f32 {
    surface_class(c, th, m, r, fill, radius, raised, Class::Card)
}

/// [`surface`] of a widget class: the skin's override of the class (radius, border, glow) and its panel alpha apply. With the classic skin the
/// result is what `surface` always drew.
#[allow(clippy::too_many_arguments)]
pub fn surface_class(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, fill: Color, radius: Radius, raised: bool, class: Class) -> f32 {
    let st = m.skin.class(class);
    let rad = m.tokens.radius_for(st.radius.unwrap_or(radius), r.h.min(r.w));
    if raised && m.tokens.shadow_spread() > 0.0 {
        c.shadow(r, rad, m.tokens.shadow_spread(), [0, 0, 0, m.tokens.shadow_alpha()]);
    }
    let glow = if raised { m.skin.glow_of(class) } else { 0.0 };
    if glow > 0.0 {
        c.shadow(r, rad, glow * m.tokens.focus_width() * GLOW_SPREAD, [th.accent[0], th.accent[1], th.accent[2], GLOW_ALPHA]);
    }
    if m.tokens.glass {
        // frost what lies behind the translucent fill (a canvas without blur ignores it)
        c.blur(r, m.tokens.blur);
    }
    let panel_like = matches!(class, Class::Dialog | Class::Toast | Class::Picker | Class::Menu);
    let fill = if m.tokens.glass && panel_like && m.skin.panel_alpha < 255 { [fill[0], fill[1], fill[2], fill[3].min(m.skin.panel_alpha)] } else { glass_fill(m, fill) };
    crate::effects::fill_class(c, m, th, r, rad, fill, class);
    if let Some(l) = st.line {
        c.outline(r, rad, m.line(l), th.border);
    } else if m.tokens.glass {
        c.outline(r, rad, m.line(Line::Hair), th.border);
    }
    if glow > 0.0 {
        // the thin luminous edge
        c.outline(r, rad, m.line(Line::Hair), [th.accent[0], th.accent[1], th.accent[2], EDGE_ALPHA]);
    }
    rad
}

/// The three weights of a Material-style button (F-SDK-811): a `Text` button is the label alone in the accent colour, a `Tonal` one sits on the
/// button face, a `Filled` one is filled with the accent (or the error colour for a destructive one). Colours come from the theme, the shape from the skin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonVariant {
    Text,
    Tonal,
    Filled,
}

/// What a button is for and what state it is in.
#[derive(Clone, Copy, Debug)]
pub struct ButtonSpec<'a> {
    pub label: &'a str,
    pub action: u32,
    pub primary: bool,
    /// A button that destroys something: drawn in the error colour (never the one the keyboard starts on).
    pub danger: bool,
    pub enabled: bool,
    /// The key that presses it (shown small when the button is wide enough, and the screen reader's value).
    pub key_hint: Option<&'a str>,
    /// Register the hit region (false draws a picture of the button, for a gallery that shows how a skin looks).
    pub hit: bool,
    /// A Material weight; `None` keeps the skin's own button styles.
    pub variant: Option<ButtonVariant>,
    /// An icon (by name, see `icons::NAMES`) drawn before the label; `None`: the words only.
    pub icon: Option<&'a str>,
    /// Draw the icon alone (the label stays the name for the screen reader); needs `icon`.
    pub compact: bool,
    /// A switch: `Some(on)` draws a small switch (track and knob) before the label and sets the checked state of the hit; the label has no ": on" or ": off".
    pub toggle: Option<bool>,
    /// The name the screen reader and `dev input click` use when it is not the drawn label (a switch keeps its older "Label: on" name).
    pub name: Option<&'a str>,
}

impl<'a> ButtonSpec<'a> {
    pub fn new(label: &'a str, action: u32, primary: bool) -> ButtonSpec<'a> {
        ButtonSpec { label, action, primary, danger: false, enabled: true, key_hint: None, hit: true, variant: None, icon: None, compact: false, toggle: None, name: None }
    }
}

/// A button as the skin wants it (solid, outline, ghost or pill), with the states of [`ButtonSpec`]. [`button`] is this with the defaults.
pub fn button_with(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, b: &ButtonSpec) -> Rect {
    let r = Rect::new(r.x, r.y, r.w, r.h.max(m.min_target()));
    let tone = if b.danger { th.err } else { th.accent };
    let v = b.variant;
    let style = match v {
        Some(ButtonVariant::Text) => ButtonStyle::Ghost,
        Some(ButtonVariant::Tonal) => ButtonStyle::Solid,
        Some(ButtonVariant::Filled) if m.skin.primary == ButtonStyle::Pill => ButtonStyle::Pill,
        Some(ButtonVariant::Filled) => ButtonStyle::Solid,
        None => m.skin.button_style(Class::Button, b.primary || b.danger),
    };
    let fill = match v {
        _ if !b.enabled => th.well,
        Some(ButtonVariant::Filled) => tone,
        Some(_) => th.button,
        None if b.danger || b.primary => tone,
        None => th.button,
    };
    let size = m.size(TypeRole::Label);
    let raised = match v {
        Some(ButtonVariant::Filled) => b.enabled,
        Some(_) => false,
        None => (b.primary || b.danger) && b.enabled,
    };
    let seen = face_seen(m, th, fill);
    let ink = match v {
        _ if !b.enabled => th.dim,
        Some(ButtonVariant::Text) => tone,
        Some(ButtonVariant::Tonal) => iyakki_uikit::skins::legible(th.text, seen),
        Some(ButtonVariant::Filled) => iyakki_uikit::skins::label_on(th, seen),
        None => match style {
            ButtonStyle::Solid | ButtonStyle::Pill if b.primary || b.danger => iyakki_uikit::skins::label_on(th, seen),
            ButtonStyle::Text => tone,
            ButtonStyle::Solid | ButtonStyle::Pill | ButtonStyle::Tonal => iyakki_uikit::skins::legible(th.text, seen),
            _ => th.text,
        },
    };
    match style {
        ButtonStyle::Solid => {
            surface_class(c, th, m, r, fill, Radius::Md, raised, Class::Button);
        }
        ButtonStyle::Pill => {
            if raised && m.skin.glow_of(Class::Button) > 0.0 {
                c.shadow(r, r.h / 2.0, m.skin.glow_of(Class::Button) * m.tokens.focus_width() * GLOW_SPREAD, [tone[0], tone[1], tone[2], GLOW_ALPHA]);
            }
            c.rrect(r, r.h / 2.0, glass_fill(m, fill));
        }
        ButtonStyle::Outline => {
            let rad = m.tokens.radius_for(m.skin.class(Class::Button).radius.unwrap_or(Radius::Md), r.h);
            let edge = if !b.enabled { th.border } else if b.danger || b.primary { tone } else { th.border };
            c.outline(r, rad, m.line(Line::Normal), edge);
        }
        ButtonStyle::Ghost | ButtonStyle::Text => {}
        ButtonStyle::Tonal => c.rrect(r, r.h / 2.0, glass_fill(m, fill)),
    }
    if b.enabled {
        let rad = match style {
            ButtonStyle::Solid | ButtonStyle::Outline | ButtonStyle::Ghost => m.tokens.radius_for(m.skin.class(Class::Button).radius.unwrap_or(Radius::Md), r.h),
            ButtonStyle::Pill | ButtonStyle::Text | ButtonStyle::Tonal => r.h / 2.0,
        };
        state_layer(c, th, m, r, rad, b.action, ink, false);
    }
    let avail = (r.w - 2.0 * m.gap(Space::Lg) - 2.0 * m.gap(Space::Xxs)).max(0.0);
    let glyph = glyph_width(m, b);
    let alone = glyph > 0.0 && b.compact;
    let side = glyph_side(m);
    let room = (avail - if glyph > 0.0 { glyph + m.gap(Space::Xs) } else { 0.0 }).max(0.0);
    // a switch whose words do not fit one line keeps them whole on more lines (a phone at a large text size)
    let lines = if b.toggle.is_some() && !alone { toggle_lines(c, m, b.label, room) } else { vec![b.label.to_string()] };
    if lines.len() > 1 {
        let (gy, step) = (r.y + (r.h - side) / 2.0, m.leading(size));
        draw_switch(c, th, m, Rect::new(r.x + m.gap(Space::Xs), gy, glyph, side), b.toggle == Some(true), b.enabled, ink);
        let tx = r.x + m.gap(Space::Xs) + glyph + m.gap(Space::Xs);
        let mut ly = r.y + ((r.h - step * lines.len() as f32) / 2.0).max(0.0);
        for l in &lines {
            c.text(tx, ly, size, ink, l, TextStyle::Bold);
            ly += step;
        }
        return finish_button(c, b, r);
    }
    let t = if alone { String::new() } else { fit(c, size, b.label, TextStyle::Bold, room) };
    let w = if t.is_empty() { 0.0 } else { c.measure(size, &t, TextStyle::Bold) };
    let whole = if glyph > 0.0 && w > 0.0 { glyph + m.gap(Space::Xs) + w } else { glyph + w };
    let (mut x, y) = (r.x + ((r.w - whole) / 2.0).max(0.0), r.y + ((r.h - size) / 2.0).max(0.0));
    if glyph > 0.0 {
        let gy = r.y + (r.h - side) / 2.0;
        if let Some(on) = b.toggle {
            draw_switch(c, th, m, Rect::new(x, gy, glyph, side), on, b.enabled, ink);
        } else if let Some(name) = b.icon {
            c.icon_weighted(name, Rect::new(x, gy, glyph, side), ink, m.skin.icon_weight);
        }
        x += glyph + m.gap(Space::Xs);
    }
    if !t.is_empty() {
        c.text(x, y, size, ink, &t, TextStyle::Bold);
    }
    let w = whole;
    let x = r.x + ((r.w - whole) / 2.0).max(0.0);
    if let Some(k) = b.key_hint {
        // the hint only when the label and it fit side by side without touching
        let sc = m.size(TypeRole::Caption);
        let kw = c.measure(sc, k, TextStyle::Regular);
        let kx = r.right() - m.gap(Space::Md) - kw;
        if kx > x + w + m.gap(Space::Md) {
            c.text(kx, r.y + ((r.h - sc) / 2.0).max(0.0), sc, if b.enabled { th.muted } else { th.dim }, k, TextStyle::Regular);
        }
    }
    finish_button(c, b, r)
}

/// The hint of a button and its hit region (shared by the one-line and the wrapped face).
fn finish_button(c: &mut dyn Canvas, b: &ButtonSpec, r: Rect) -> Rect {
    let mut hit = Hit { action: b.action, name: b.name.unwrap_or(b.label).to_string(), role: Role::Button, ..Default::default() };
    if !b.enabled {
        hit.state = Hit::DISABLED;
    }
    if b.toggle == Some(true) {
        hit.state |= Hit::CHECKED;
    }
    if let Some(k) = b.key_hint {
        hit.value = k.to_string();
    }
    if b.hit {
        c.hit(r, hit);
    }
    r
}

/// Where a [`button_flow`] ended: the bottom of the last row, the right edge of its last button and the top of that row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlowEnd {
    pub bottom: f32,
    pub right: f32,
    pub row_y: f32,
}

/// The width a button needs for its label at the person's text size: the label, the skin's side padding, and at least a target wide.
pub fn button_width(c: &mut dyn Canvas, m: &Metrics, label: &str) -> f32 {
    (c.measure(m.size(TypeRole::Label), label, TextStyle::Bold) + 2.0 * m.gap(Space::Lg) + 2.0 * m.gap(Space::Xxs) + m.line(Line::Normal)).max(m.control_h())
}

/// The side of the icon or switch in a button: a little more than the label's line, so the picture reads at the person's text size.
fn glyph_side(m: &Metrics) -> f32 {
    m.size(TypeRole::Label) * GLYPH_K
}
const GLYPH_K: f32 = 1.3;
/// A switch is this many sides wide.
const SWITCH_W: f32 = 1.8;

/// The width of the picture in a button (its icon or its switch), or 0 when the button has none.
fn glyph_width(m: &Metrics, b: &ButtonSpec) -> f32 {
    if b.toggle.is_some() {
        glyph_side(m) * SWITCH_W
    } else if b.icon.is_some() {
        glyph_side(m)
    } else {
        0.0
    }
}

/// [`button_width`] for a whole spec: its icon or switch and a gap when it has one; a compact button is a square target. 
pub fn spec_width(c: &mut dyn Canvas, m: &Metrics, b: &ButtonSpec) -> f32 {
    let g = glyph_width(m, b);
    if g > 0.0 && b.compact {
        return if b.toggle.is_some() { m.control_h().max(g + 2.0 * m.gap(Space::Xs)) } else { m.control_h() };
    }
    let base = button_width(c, m, b.label);
    if g > 0.0 { base + g + m.gap(Space::Xs) } else { base }
}

/// The lines of a switch's label: one when it fits `room`, else the words wrapped (never cut).
fn toggle_lines(c: &mut dyn Canvas, m: &Metrics, label: &str, room: f32) -> Vec<String> {
    let size = m.size(TypeRole::Label);
    if c.measure(size, label, TextStyle::Bold) <= room || room <= 0.0 {
        return vec![label.to_string()];
    }
    wrap(c, size, TextStyle::Bold, label, room)
}

/// A small switch: a track (the accent when on, outlined when off) with a knob at the end that tells the state.
fn draw_switch(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, on: bool, enabled: bool, ink: crate::geom::Color) {
    let lw = m.line(Line::Normal);
    let rad = r.h / 2.0;
    let pad = lw.max(r.h / SWITCH_PAD);
    let knob = r.h - 2.0 * pad;
    if on {
        let fill = if enabled { th.accent } else { th.dim };
        c.rrect(r, rad, fill);
        c.rrect(Rect::new(r.right() - pad - knob, r.y + pad, knob, knob), knob / 2.0, iyakki_uikit::skins::label_on(th, fill));
    } else {
        c.outline(r, rad, lw, if enabled { th.border } else { th.dim });
        c.rrect(Rect::new(r.x + pad, r.y + pad, knob, knob), knob / 2.0, ink);
    }
}
const SWITCH_PAD: f32 = 6.0;

/// A tool bar that wraps: the buttons left to right at their own width, to a second row when the next does not fit (KI-1071), so no label
/// is cut at a large text size or on a phone. Each row is `control_h` high. Returns where it ended; `FlowEnd.bottom == area.y` when empty.
pub fn button_flow(c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, buttons: &[ButtonSpec]) -> FlowEnd {
    let (h, gap) = (m.control_h(), m.gap(Space::Xs));
    let (mut x, mut y) = (area.x, area.y);
    let mut row_h = h;
    let mut end = FlowEnd { bottom: area.y, right: area.x, row_y: area.y };
    for b in buttons {
        // an icon button that would not fit the row with its words is drawn as the picture alone (its name is unchanged)
        let mut b = *b;
        if !b.compact && b.icon.is_some() && spec_width(c, m, &b) > area.w {
            b.compact = true;
        }
        let b = &b;
        let w = spec_width(c, m, b).min(area.w);
        // a switch whose words do not fit a row of its own keeps them on several lines, in a taller row
        let lines = if b.toggle.is_some() && !b.compact {
            let room = (w - 2.0 * m.gap(Space::Lg) - 2.0 * m.gap(Space::Xxs) - glyph_width(m, b) - m.gap(Space::Xs)).max(0.0);
            toggle_lines(c, m, b.label, room).len()
        } else {
            1
        };
        let bh = h + (lines - 1) as f32 * m.leading(m.size(TypeRole::Label));
        if (x > area.x && x + w > area.right() + 0.5) || (lines > 1 && x > area.x) {
            x = area.x;
            y += row_h + gap;
            row_h = h;
        }
        row_h = row_h.max(bh);
        button_with(c, th, m, Rect::new(x, y, w, bh), b);
        end = FlowEnd { bottom: y + bh, right: x + w, row_y: y };
        x += w + gap;
        if lines > 1 {
            x = area.right() + 1.0;
        }
    }
    end
}

/// A panel or card of the skin (large corners, raised, glass when the skin has it).
pub fn panel(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect) {
    surface(c, th, m, r, th.panel, Radius::Lg, true);
}

/// A button. Its height is at least the smallest target for the pointer in use. Returns the rectangle drawn.
pub fn button(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, label: &str, action: u32, primary: bool) -> Rect {
    button_with(c, th, m, r, &ButtonSpec::new(label, action, primary))
}

/// Lane CT1 (owner, 2026-12-03): what a checkbox is for: its label (also its name for the screen reader), the action it sends, whether it is checked
/// and whether it can be used. Pure on/off switches go through [`check_with`]; they are not text buttons with "on" or "off" in the words.
#[derive(Clone, Copy, Debug)]
pub struct CheckSpec<'a> {
    pub label: &'a str,
    pub action: u32,
    pub checked: bool,
    pub enabled: bool,
}

impl<'a> CheckSpec<'a> {
    pub fn new(label: &'a str, action: u32, checked: bool) -> CheckSpec<'a> {
        CheckSpec { label, action, checked, enabled: true }
    }
}

/// Lane CT1: the width a checkbox needs for its label at the person's text size: the box, the gap, the label, and at least a target wide.
pub fn check_width(c: &mut dyn Canvas, m: &Metrics, label: &str) -> f32 {
    let side = check_side(m);
    // the measure made while a row is laid out is narrower than the glyphs the screen draws (about a fifth: seen on the real Lenovo, where the screen cut
    // every label), so the label asks for a fifth more
    (side + m.gap(Space::Xs) + c.measure(m.size(TypeRole::Label), label, TextStyle::Regular) * 1.2 + 2.0 * m.gap(Space::Xxs)).max(m.min_target())
}

/// The side of the box of a checkbox: the label's line, a little more, so the mark reads at a large text size too.
fn check_side(m: &Metrics) -> f32 {
    (m.size(TypeRole::Label) * 1.25).max(m.line(Line::Normal))
}

/// Lane CT1: a checkbox as the skin wants it: a box (the skin's button corner, filled with the accent and a mark when checked, outlined when not) and the
/// label beside it, the whole row one hit target of `spec.action` (never a second one for the box). It is at least a finger high and wide, and reads as
/// disabled when it cannot be used. Colours come from the theme, sizes and corners from the metrics and skin (no styling numbers here).
pub fn check_with(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, spec: &CheckSpec) -> Rect {
    let h = r.h.max(m.min_target());
    let r = Rect::new(r.x, r.y, r.w.max(m.min_target()), h);
    let rad_row = h / 2.0;
    let ink = if spec.enabled { th.text } else { th.dim };
    let side = check_side(m);
    let pad = m.gap(Space::Xxs);
    let bx = Rect::new(r.x + pad, r.y + (h - side) / 2.0, side, side);
    let corner = m.tokens.radius_for(m.skin.class(Class::Button).radius.unwrap_or(Radius::Sm), side);
    let lw = m.line(Line::Normal);
    if spec.checked {
        let fill = if spec.enabled { th.accent } else { th.dim };
        c.rrect(bx, corner, fill);
        // the mark: a tick drawn in the colour that reads on the fill
        let on = iyakki_uikit::skins::label_on(th, fill);
        let p = |fx: f32, fy: f32| (bx.x + fx * bx.w, bx.y + fy * bx.h);
        let (a, b, d) = (p(0.22, 0.52), p(0.42, 0.72), p(0.78, 0.30));
        c.line(a.0, a.1, b.0, b.1, lw, on);
        c.line(b.0, b.1, d.0, d.1, lw, on);
    } else {
        c.outline(bx, corner, lw, if spec.enabled { th.border } else { th.dim });
    }
    if spec.enabled {
        state_layer(c, th, m, r, rad_row, spec.action, th.text, false);
    }
    let size = m.size(TypeRole::Label);
    let x = bx.right() + m.gap(Space::Xs);
    let avail = (r.right() - pad - x).max(0.0);
    let t = fit(c, size, spec.label, TextStyle::Regular, avail);
    c.text(x, r.y + ((h - size) / 2.0).max(0.0), size, ink, &t, TextStyle::Regular);
    let mut hit = Hit { action: spec.action, name: spec.label.to_string(), role: Role::Button, ..Default::default() };
    hit.state = Hit::CHECKED * u8::from(spec.checked) | if spec.enabled { 0 } else { Hit::DISABLED };
    c.hit(r, hit);
    r
}

/// Lane CT1: [`check_with`] with the defaults (enabled), for the common switch.
pub fn check(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, label: &str, action: u32, checked: bool) -> Rect {
    check_with(c, th, m, r, &CheckSpec::new(label, action, checked))
}

/// One row of a list: the text, a tint when selected, a name for the screen reader.
pub fn row(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, text: &str, selected: bool, action: u32) -> Rect {
    let r = Rect::new(r.x, r.y, r.w, r.h.max(m.min_target()));
    let rad = surface_class(c, th, m, r, if selected { th.card_sel } else { th.card }, Radius::Sm, false, Class::Row);
    state_layer(c, th, m, r, rad, action, th.text, false);
    let size = m.size(TypeRole::Label);
    let pad = m.gap(Space::Md) + m.gap(Space::Xxs);
    let t = fit(c, size, text, TextStyle::Regular, (r.w - 2.0 * pad).max(0.0));
    c.text(r.x + pad, r.y + ((r.h - size) / 2.0).max(0.0), size, th.text, &t, TextStyle::Regular);
    c.hit(r, Hit { action, name: text.to_string(), role: Role::ListItem, state: if selected { Hit::SELECTED } else { 0 }, value: String::new() });
    r
}

/// The box of a text input as the skin draws it: the outlined box (a fill and a border that thickens and takes the accent colour with the keyboard), or
/// the Material filled box (the fill with a rule under it that does the same). Every text input of the SDK draws its box with this. Returns the radius.
pub fn input_box(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, focused: bool) -> f32 {
    let rad = m.tokens.radius_for(Radius::Sm, r.h);
    c.rrect(r, rad, glass_fill(m, th.field));
    let (w, col) = if focused { (m.tokens.focus_width(), th.accent) } else { (m.line(Line::Normal), th.border) };
    match m.skin.field {
        FieldStyle::Outlined => c.outline(r, rad, w, col),
        FieldStyle::Filled => {
            let col = if focused { th.accent } else { th.muted };
            c.rect(Rect::new(r.x + rad, r.bottom() - w, (r.w - 2.0 * rad).max(0.0), w), col);
        }
    }
    rad
}

/// A one-line text field showing `value` (or the `label` dimmed when empty), with a caret when focused.
pub fn field(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, label: &str, value: &str, focused: bool, action: u32) -> Rect {
    let r = Rect::new(r.x, r.y, r.w, r.h.max(m.min_target()));
    let rad = input_box(c, th, m, r, focused);
    state_layer(c, th, m, r, rad, action, th.text, false);
    let size = m.size(TypeRole::Label);
    let y = r.y + ((r.h - size) / 2.0).max(0.0);
    let pad = m.gap(Space::Md) + m.gap(Space::Xxs);
    let max_w = (r.w - 2.0 * pad).max(0.0);
    if value.is_empty() {
        let t = fit(c, size, label, TextStyle::Regular, max_w);
        c.text(r.x + pad, y, size, th.dim, &t, TextStyle::Regular);
        // an empty field that has the focus shows its caret at the start, before the hint (owner, on the real machines: "missing cursor on filter textbox")
        if focused {
            c.rect(Rect::new(r.x + pad, y, m.line(Line::Thick), size * 1.2), th.accent);
        }
    } else {
        // show the end of what was typed, so the caret is always visible
        let mut shown: String = value.to_string();
        while c.measure(size, &shown, TextStyle::Regular) > max_w - m.gap(Space::Sm) && shown.chars().count() > 1 {
            shown.remove(0);
        }
        let w = c.text(r.x + pad, y, size, th.text, &shown, TextStyle::Regular);
        if focused {
            c.rect(Rect::new(r.x + pad + w + m.line(Line::Normal), y, m.line(Line::Thick), size * 1.2), th.accent);
        }
    }
    // F-DEV-26: the focused field says so, for the focus line of `iyakki dev state`
    c.hit(r, Hit { action, name: label.to_string(), role: Role::Field, state: 0, value: value.to_string() }.focused(focused));
    r
}

/// The wallpaper picker: one swatch per wallpaper with its name; swatch `i` has the action `base + i`. The chosen one has a ring.
/// Wraps to more lines when the width is small. Returns the rectangle used.
pub fn wallpaper_picker(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, current: wallpaper::Id, base: u32) -> Rect {
    let h = m.control_h().max(m.size(TypeRole::Display) * 1.4);
    let per_row = ((r.w / SWATCH_W).floor() as usize).clamp(1, wallpaper::ALL.len());
    let cell_w = r.w / per_row as f32;
    let mut used = 0.0f32;
    for (i, id) in wallpaper::ALL.iter().enumerate() {
        let (col, line) = (i % per_row, i / per_row);
        let gap = m.gap(Space::Xxs);
        let cell = Rect::new(r.x + col as f32 * cell_w + gap, r.y + line as f32 * (h + m.gap(Space::Sm)), (cell_w - 2.0 * gap).max(0.0), h);
        if cell.bottom() > r.bottom() {
            break;
        }
        let rad = surface(c, th, m, cell, if *id == current { th.card_sel } else { th.card }, Radius::Md, false);
        if *id == current {
            c.outline(cell, rad, m.tokens.focus_width(), th.accent);
        }
        let size = m.size(TypeRole::Body);
        let t = fit(c, size, id.name(), TextStyle::Regular, (cell.w - m.gap(Space::Md) - m.gap(Space::Lg)).max(0.0));
        c.text(cell.x + m.gap(Space::Md), cell.y + ((cell.h - size) / 2.0).max(0.0), size, th.text, &t, TextStyle::Regular);
        c.hit(cell, Hit { action: base + i as u32, name: format!("Wallpaper {}", id.name()), role: Role::Button, ..Default::default() });
        used = used.max(cell.bottom() - r.y);
    }
    Rect::new(r.x, r.y, r.w, used)
}

/// The colour of series `i` of a chart (a model, a stack segment, a legend swatch): the theme's own hues in a fixed order, then the same hues
/// toned halfway towards the text colour, then round again. Never a colour of the app's own, so a Look or a skin restyles every chart.
pub fn series_color(th: &Theme, i: usize) -> Color {
    let hues = [th.accent, th.cyan, th.ok, th.amber, th.magenta, th.err];
    let base = hues[i % hues.len()];
    if (i / hues.len()) % 2 == 0 {
        base
    } else {
        let mix = |a: u8, b: u8| ((a as u16 + b as u16) / 2) as u8;
        [mix(base[0], th.text[0]), mix(base[1], th.text[1]), mix(base[2], th.text[2]), base[3]]
    }
}

/// How strong the dim behind the drop card is.
const DROP_SCRIM_ALPHA: u8 = 170;
/// The widest the drop card is, in text sizes, and how many text sizes tall.
const DROP_CARD_EM: f32 = 40.0;
/// The length of one dash of the card's dashed border, in text sizes (the gap is as long).
const DROP_DASH_EM: f32 = 1.0;

/// The overlay shown while files are dragged over the window (F-SDK-921): the pane dims and a card says where a drop will go and what it does. It is drawn over
/// the whole `area` and registers no control (the drag is the host's, the overlay only tells); `destination` is where an import lands, in words ("your Uploads folder").
/// Both lines wrap to the card, so nothing is cut at a narrow pane or a large text size; the card never grows past the pane.
pub fn drop_overlay(c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, destination: &str) {
    let ink = th.bg_top;
    c.rect(area, [ink[0] / 2, ink[1] / 2, ink[2] / 2, DROP_SCRIM_ALPHA]);
    let (title_size, sub_size) = (m.size(TypeRole::Body), m.size(TypeRole::Small));
    let pad = m.gap(Space::Lg);
    let w = (area.w - 2.0 * m.gutter()).min(m.em(DROP_CARD_EM)).max(0.0);
    let inner = (w - 2.0 * pad).max(0.0);
    let title = wrap(c, title_size, TextStyle::Bold, &format!("Drop to import into {destination}"), inner);
    let sub = wrap(c, sub_size, TextStyle::Regular, "Copied into your account; nothing on the computer changes. A folder can be linked read-only instead.", inner);
    let h = (2.0 * pad + title.len() as f32 * m.leading(title_size) + m.gap(Space::Sm) + sub.len() as f32 * m.leading(sub_size)).min(area.h);
    let card = Rect::new(area.x + (area.w - w) / 2.0, area.y + (area.h - h) / 2.0, w, h);
    surface(c, th, m, card, th.card, Radius::Lg, true);
    c.outline(card, m.radius(Radius::Lg), m.tokens.focus_width(), th.accent);
    // a dashed look: dashes along the top and the bottom edge, inside the border
    let (dash, thick) = (m.em(DROP_DASH_EM), m.line(Line::Hair));
    let inset = m.gap(Space::Sm);
    let mut x = card.x + pad;
    while x + dash <= card.right() - pad {
        c.rect(Rect::new(x, card.y + inset, dash, thick), th.accent);
        c.rect(Rect::new(x, card.bottom() - inset - thick, dash, thick), th.accent);
        x += 2.0 * dash;
    }
    let mut y = card.y + pad;
    for line in &title {
        let lw = c.measure(title_size, line, TextStyle::Bold);
        c.text(card.x + (w - lw) / 2.0, y, title_size, th.text, line, TextStyle::Bold);
        y += m.leading(title_size);
    }
    y += m.gap(Space::Sm);
    for line in &sub {
        let lw = c.measure(sub_size, line, TextStyle::Regular);
        c.text(card.x + (w - lw) / 2.0, y, sub_size, th.muted, line, TextStyle::Regular);
        y += m.leading(sub_size);
    }
}
