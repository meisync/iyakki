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
}

impl<'a> ButtonSpec<'a> {
    pub fn new(label: &'a str, action: u32, primary: bool) -> ButtonSpec<'a> {
        ButtonSpec { label, action, primary, danger: false, enabled: true, key_hint: None, hit: true, variant: None }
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
    let ink = match v {
        _ if !b.enabled => th.dim,
        Some(ButtonVariant::Text) => tone,
        Some(ButtonVariant::Tonal) => th.text,
        Some(ButtonVariant::Filled) => iyakki_uikit::skins::label_on(th, fill),
        None => match style {
            ButtonStyle::Solid | ButtonStyle::Pill if b.primary || b.danger => iyakki_uikit::skins::label_on(th, fill),
            ButtonStyle::Text => tone,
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
    let t = fit(c, size, b.label, TextStyle::Bold, avail);
    let w = c.measure(size, &t, TextStyle::Bold);
    let (x, y) = (r.x + ((r.w - w) / 2.0).max(0.0), r.y + ((r.h - size) / 2.0).max(0.0));
    c.text(x, y, size, ink, &t, TextStyle::Bold);
    if let Some(k) = b.key_hint {
        // the hint only when the label and it fit side by side without touching
        let sc = m.size(TypeRole::Caption);
        let kw = c.measure(sc, k, TextStyle::Regular);
        let kx = r.right() - m.gap(Space::Md) - kw;
        if kx > x + w + m.gap(Space::Md) {
            c.text(kx, r.y + ((r.h - sc) / 2.0).max(0.0), sc, if b.enabled { th.muted } else { th.dim }, k, TextStyle::Regular);
        }
    }
    let mut hit = Hit { action: b.action, name: b.label.to_string(), role: Role::Button, ..Default::default() };
    if !b.enabled {
        hit.state = Hit::DISABLED;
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

/// A tool bar that wraps: the buttons left to right at their own width, to a second row when the next does not fit (KI-1071), so no label
/// is cut at a large text size or on a phone. Each row is `control_h` high. Returns where it ended; `FlowEnd.bottom == area.y` when empty.
pub fn button_flow(c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, buttons: &[ButtonSpec]) -> FlowEnd {
    let (h, gap) = (m.control_h(), m.gap(Space::Xs));
    let (mut x, mut y) = (area.x, area.y);
    let mut end = FlowEnd { bottom: area.y, right: area.x, row_y: area.y };
    for b in buttons {
        let w = button_width(c, m, b.label).min(area.w);
        if x > area.x && x + w > area.right() + 0.5 {
            x = area.x;
            y += h + gap;
        }
        button_with(c, th, m, Rect::new(x, y, w, h), b);
        end = FlowEnd { bottom: y + h, right: x + w, row_y: y };
        x += w + gap;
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
    c.hit(r, Hit { action, name: label.to_string(), role: Role::Field, state: 0, value: value.to_string() });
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
