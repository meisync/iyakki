//! Skin effects (F-SDK-806): glow, gradient fills, soft shadows and eased transitions, kept as **data in the skin** so a skin file can
//! restyle a control in a state (`button.primary:hover { glow: 0.6; fill: linear(accent+10, accent-10); }`).
//!
//! * A [`Rule`] is a selector (a widget [`Class`], an optional [`Variant`] and a [`State`]) and a [`StateStyle`] (glow, shadow, radius, fill).
//!   A skin holds up to [`MAX_RULES`] of them. [`Rules::resolve`] cascades `class`, `class.variant`, `class:state`, `class.variant:state`
//!   (later wins, field by field).
//! * Colours are never written as free numbers in a drawing: a [`Tone`] names a theme colour (`accent`, `card`, `panel`...) with an optional
//!   shade in percent (`accent+12` lighter, `card-8` darker), or a `#rrggbb` of the skin file, and [`check_skin`] holds every filled surface to
//!   the text contrast of the SDK (4.5 to 1) for the theme it is drawn in.
//! * **Degrades on its own**: with no rule (the classic and compact skins) nothing here draws anything the plain canvas did not; a canvas
//!   without blur or shadow ignores what it cannot do; in the High contrast theme every effect is off ([`live`]) and a gradient is the plain colour.
//! * **Motion** is a pure function of the host's time ([`Transitions::level`]): no thread, no sleep, no timer of its own. The duration is the
//!   skin's `transitions` switch and the Look's motion setting ([`motion_ms`]); reduced motion and High contrast give 0 (the state jumps).

use iyakki_uikit::theme::{Theme, ThemeId};
use iyakki_uikit::usertheme::contrast;

use crate::canvas::Canvas;
use crate::geom::{Color, Rect};
use crate::size::Metrics;
use crate::skin::{Class, Skin, MAX_GLOW};
use crate::tokens::{Line, Radius, Speed};

/// The most rules a skin holds.
pub const MAX_RULES: usize = 16;
/// The largest shadow multiple and radius (in pixels) a skin file may ask for.
pub const MAX_SHADOW: f32 = 4.0;
pub const MAX_RADIUS_PX: f32 = 32.0;
/// Text on a filled surface must read at least this well at both ends of the fill.
pub const TEXT_CONTRAST: f64 = 4.5;
/// How many focus widths a glow spreads, its strength, the unit of a shadow multiple and its strength.
const GLOW_SPREAD: f32 = 3.0;
const GLOW_ALPHA: u8 = 70;
const SHADOW_UNIT: f32 = 6.0;
/// The edge of a glowing card: how far from the first accent colour to the second, and the weakest alpha (at no glow).
const CARD_EDGE_MIX: f32 = 0.35;
const CARD_EDGE_MIN: u8 = 90;
const SHADOW_ALPHA: u8 = 90;
/// Most simultaneous transitions one [`Transitions`] keeps.
const MAX_SLOTS: usize = 64;

// ------------------------------------------------------------------------------------------------------------ tones and fills

/// Which colour a [`Tone`] starts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Base {
    Page,
    Card,
    CardHover,
    CardSel,
    Panel,
    Field,
    Well,
    Button,
    ButtonHot,
    Accent,
    Cyan,
    Magenta,
    Ok,
    Err,
    Amber,
    /// The colour the widget itself would have used (a bar's own colour): only a bar fill may name it.
    Own,
    Hex([u8; 3]),
}

const NAMES: [(&str, Base); 16] = [
    ("page", Base::Page),
    ("card", Base::Card),
    ("card_hover", Base::CardHover),
    ("card_sel", Base::CardSel),
    ("panel", Base::Panel),
    ("field", Base::Field),
    ("well", Base::Well),
    ("button", Base::Button),
    ("button_hot", Base::ButtonHot),
    ("accent", Base::Accent),
    ("cyan", Base::Cyan),
    ("magenta", Base::Magenta),
    ("ok", Base::Ok),
    ("err", Base::Err),
    ("amber", Base::Amber),
    ("self", Base::Own),
];

/// A colour of the theme with a shade, or a fixed colour of the skin file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tone {
    pub base: Base,
    /// -100 (black) to 100 (white): how far towards black or white, in percent.
    pub shade: i8,
}

impl Tone {
    pub const fn of(base: Base) -> Tone {
        Tone { base, shade: 0 }
    }

    pub const fn shaded(base: Base, shade: i8) -> Tone {
        Tone { base, shade }
    }

    /// The colour in a theme (`own` is what [`Base::Own`] means here).
    pub fn resolve(&self, th: &Theme, own: Color) -> Color {
        let c = match self.base {
            Base::Page => th.bg_top,
            Base::Card => th.card,
            Base::CardHover => th.card_hover,
            Base::CardSel => th.card_sel,
            Base::Panel => th.panel,
            Base::Field => th.field,
            Base::Well => th.well,
            Base::Button => th.button,
            Base::ButtonHot => th.button_hot,
            Base::Accent => th.accent,
            Base::Cyan => th.cyan,
            Base::Magenta => th.magenta,
            Base::Ok => th.ok,
            Base::Err => th.err,
            Base::Amber => th.amber,
            Base::Own => own,
            Base::Hex(h) => [h[0], h[1], h[2], 255],
        };
        shade(c, self.shade)
    }

    /// `accent`, `accent+12`, `card-8`, `#aabbcc`.
    pub fn parse(v: &str) -> Result<Tone, String> {
        let v = v.trim();
        if let Some(h) = v.strip_prefix('#') {
            if h.len() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err(format!("`{v}` is not a colour: write #rrggbb"));
            }
            let n = u32::from_str_radix(h, 16).map_err(|_| format!("`{v}` is not a colour"))?;
            return Ok(Tone::of(Base::Hex([(n >> 16) as u8, (n >> 8) as u8, n as u8])));
        }
        let (name, sh) = match v.find(['+', '-']) {
            Some(i) => {
                let n: i8 = v[i..].parse().map_err(|_| format!("`{}` is not a shade: write +12 or -8", &v[i..]))?;
                if !(-100..=100).contains(&n) {
                    return Err("a shade is from -100 to 100 percent".into());
                }
                (&v[..i], n)
            }
            None => (v, 0),
        };
        let base = NAMES.iter().find(|(k, _)| *k == name).map(|(_, b)| *b).ok_or_else(|| format!("`{name}` is not a colour of the theme ({}) or #rrggbb", NAMES.iter().map(|(k, _)| *k).collect::<Vec<_>>().join(", ")))?;
        Ok(Tone { base, shade: sh })
    }

    pub fn text(&self) -> String {
        let name = match self.base {
            Base::Hex(h) => return format!("#{:02x}{:02x}{:02x}", h[0], h[1], h[2]),
            b => NAMES.iter().find(|(_, x)| *x == b).map_or("accent", |(k, _)| *k),
        };
        match self.shade {
            0 => name.to_string(),
            s if s > 0 => format!("{name}+{s}"),
            s => format!("{name}{s}"),
        }
    }
}

/// Mix towards white (`p` > 0) or black (`p` < 0) by `p` percent.
fn shade(c: Color, p: i8) -> Color {
    if p == 0 {
        return c;
    }
    let (to, k) = if p > 0 { (255.0, f32::from(p) / 100.0) } else { (0.0, f32::from(-p) / 100.0) };
    let f = |v: u8| (f32::from(v) + (to - f32::from(v)) * k).round().clamp(0.0, 255.0) as u8;
    [f(c[0]), f(c[1]), f(c[2]), c[3]]
}

/// The colour `t` (0 to 1) of the way from `a` to `b`: a meter's bars between the two ends of the accent pair.
pub fn blend(a: Color, b: Color, t: f32) -> Color {
    lerp(a, b, t)
}

fn lerp(a: Color, b: Color, t: f32) -> Color {
    let f = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round().clamp(0.0, 255.0) as u8;
    [f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2]), f(a[3], b[3])]
}

/// A linear fill: top to bottom (`linear(a, b)`, what it always was) or, with `across` (F-SDK-807, `linear(to right, a, b)`), left to right.
/// For an `across` fill `top` is the left colour and `bottom` the right one (the names stay so the rules of the contrast check read the same).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fill {
    pub top: Tone,
    pub bottom: Tone,
    pub across: bool,
    /// F-SDK-807 (lane W6-1): `radial(centre, edge)`; `top` is the centre colour and `bottom` the edge colour. Never set together with `across`.
    pub radial: bool,
}

impl Fill {
    pub fn parse(v: &str) -> Result<Fill, String> {
        if let Some(inner) = v.trim().strip_prefix("radial(").and_then(|r| r.strip_suffix(')')) {
            let (a, b) = inner.split_once(',').ok_or("radial needs two colours: radial(centre, edge)")?;
            if b.contains(',') {
                return Err("radial takes two colours: radial(centre, edge)".into());
            }
            return Ok(Fill { top: Tone::parse(a)?, bottom: Tone::parse(b)?, across: false, radial: true });
        }
        let inner = v.trim().strip_prefix("linear(").and_then(|r| r.strip_suffix(')')).ok_or("write linear(top, bottom), linear(to right, left, right) or radial(centre, edge)")?;
        let (across, inner) = match inner.trim_start().strip_prefix("to ") {
            Some(rest) => {
                let (dir, colours) = rest.split_once(',').ok_or("write linear(to right, left, right)")?;
                match dir.trim() {
                    "right" => (true, colours),
                    "bottom" => (false, colours),
                    _ => return Err("a fill runs `to right` or `to bottom`".into()),
                }
            }
            None => (false, inner),
        };
        let (a, b) = inner.split_once(',').ok_or("linear needs two colours: linear(top, bottom)")?;
        Ok(Fill { top: Tone::parse(a)?, bottom: Tone::parse(b)?, across, radial: false })
    }

    pub fn text(&self) -> String {
        if self.radial {
            return format!("radial({}, {})", self.top.text(), self.bottom.text());
        }
        let to = if self.across { "to right, " } else { "" };
        format!("linear({to}{}, {})", self.top.text(), self.bottom.text())
    }
}

// ------------------------------------------------------------------------------------------------------------ rules

/// A state a control is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Rest,
    Hover,
    Press,
    Focus,
    Selected,
}

impl State {
    pub const ALL: [State; 5] = [State::Rest, State::Hover, State::Press, State::Focus, State::Selected];

    pub fn key(self) -> &'static str {
        match self {
            State::Rest => "rest",
            State::Hover => "hover",
            State::Press => "press",
            State::Focus => "focus",
            State::Selected => "selected",
        }
    }

    pub fn from_key(k: &str) -> Option<State> {
        State::ALL.iter().copied().find(|s| s.key() == k)
    }
}

/// The weight of a button (or `Any` for every widget of the class).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    Any,
    Primary,
    Danger,
}

impl Variant {
    pub fn key(self) -> &'static str {
        match self {
            Variant::Any => "",
            Variant::Primary => "primary",
            Variant::Danger => "danger",
        }
    }

    pub fn from_key(k: &str) -> Option<Variant> {
        [Variant::Primary, Variant::Danger].into_iter().find(|v| v.key() == k)
    }
}

/// A corner radius: a step of the skin's shape scale, or pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RadiusSpec {
    Token(Radius),
    Px(f32),
}

/// What one rule sets; `None` keeps what the cascade (or the widget) had.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StateStyle {
    /// The glow, as a multiple of the focus width (0 to [`MAX_GLOW`]).
    pub glow: Option<f32>,
    /// The soft shadow, as a multiple of a shadow step (0 to [`MAX_SHADOW`]).
    pub shadow: Option<f32>,
    pub radius: Option<RadiusSpec>,
    pub fill: Option<Fill>,
}

impl StateStyle {
    /// `self`, then `o` on top field by field.
    pub fn over(self, o: StateStyle) -> StateStyle {
        StateStyle { glow: o.glow.or(self.glow), shadow: o.shadow.or(self.shadow), radius: o.radius.or(self.radius), fill: o.fill.or(self.fill) }
    }

    pub fn is_empty(&self) -> bool {
        *self == StateStyle::default()
    }
}

/// One selector and what it sets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule {
    pub class: Class,
    pub variant: Variant,
    pub state: State,
    pub style: StateStyle,
}

/// The rules of a skin (a fixed array, so a skin stays plain `Copy` data).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules {
    n: usize,
    items: [Rule; MAX_RULES],
}

impl Default for Rules {
    fn default() -> Rules {
        Rules { n: 0, items: [Rule { class: Class::Dialog, variant: Variant::Any, state: State::Rest, style: StateStyle::default() }; MAX_RULES] }
    }
}

impl Rules {
    pub fn all(&self) -> &[Rule] {
        &self.items[..self.n]
    }

    /// Add what a selector sets (merged field by field into an earlier rule of the same selector).
    pub fn merge(&mut self, class: Class, variant: Variant, state: State, style: StateStyle) -> Result<(), String> {
        if let Some(r) = self.items[..self.n].iter_mut().find(|r| r.class == class && r.variant == variant && r.state == state) {
            r.style = r.style.over(style);
            return Ok(());
        }
        if self.n == MAX_RULES {
            return Err(format!("a skin has at most {MAX_RULES} rules"));
        }
        self.items[self.n] = Rule { class, variant, state, style };
        self.n += 1;
        Ok(())
    }

    /// The cascade for a widget in a state.
    pub fn resolve(&self, class: Class, variant: Variant, state: State) -> StateStyle {
        let mut out = StateStyle::default();
        let order = [(Variant::Any, State::Rest), (variant, State::Rest), (Variant::Any, state), (variant, state)];
        for (i, (v, s)) in order.iter().enumerate() {
            if order[..i].contains(&(*v, *s)) {
                continue;
            }
            if let Some(r) = self.items[..self.n].iter().find(|r| r.class == class && r.variant == *v && r.state == *s) {
                out = out.over(r.style);
            }
        }
        out
    }
}

/// The accent pair of a skin (a meter's two ends, a dial's two hues), resolved in a theme. The default is the theme's cyan and magenta.
pub fn accent_pair(m: &Metrics, th: &Theme) -> (Color, Color) {
    let (a, b) = m.skin.pair();
    (readable(&a, th), readable(&b, th))
}

/// The contrast an end of the pair keeps against the surfaces it is drawn on (a word such as ON AIR is set in it): WCAG AA for text.
const PAIR_INK_CONTRAST: f64 = 4.5;
/// How far towards the text colour one step moves an end of the pair.
const PAIR_INK_STEP: f32 = 0.05;

/// A tone of the pair in a theme. An end that is a shade of the accent (the Material pair: a lighter step for the second end) is moved towards the
/// theme's text colour until it reads on the card, the panel and the selected card, so a shade that suits a dark flavour cannot wash out on a light one.
fn readable(t: &Tone, th: &Theme) -> Color {
    let c = t.resolve(th, th.accent);
    if t.base != Base::Accent || t.shade == 0 {
        return c;
    }
    let grounds = [th.card, th.panel, th.card_sel];
    let worst = |c: Color| grounds.iter().map(|g| contrast(c, *g)).fold(f64::MAX, f64::min);
    let mut k = 0.0f32;
    let mut out = c;
    while worst(out) < PAIR_INK_CONTRAST && k < 1.0 {
        k += PAIR_INK_STEP;
        out = lerp(c, th.text, k);
    }
    out
}

// ------------------------------------------------------------------------------------------------------------ contrast

/// A rule whose fill makes text unreadable, or whose numbers are out of range.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub class: Class,
    pub variant: Variant,
    pub state: State,
    pub what: String,
}

impl Problem {
    /// The selector as written in a skin file.
    pub fn selector(&self) -> String {
        let mut s = self.class.key().to_string();
        if self.variant != Variant::Any {
            s.push('.');
            s.push_str(self.variant.key());
        }
        if self.state != State::Rest {
            s.push(':');
            s.push_str(self.state.key());
        }
        s
    }
}

/// Hold every rule of a skin to the SDK's limits in a theme: the ranges of its numbers, and the text on its fills (the theme's text, or the
/// label colour of a button's fill) at 4.5 to 1 at both ends. Returns every problem; empty means the skin is safe in this theme.
pub fn check_skin(skin: &Skin, th: &Theme) -> Vec<Problem> {
    let mut out = Vec::new();
    for r in skin.rules().all() {
        let mut bad = |what: String| out.push(Problem { class: r.class, variant: r.variant, state: r.state, what });
        let s = r.style;
        if s.glow.is_some_and(|g| !(0.0..=MAX_GLOW).contains(&g)) {
            bad(format!("glow is from 0 to {MAX_GLOW}"));
        }
        if s.shadow.is_some_and(|g| !(0.0..=MAX_SHADOW).contains(&g)) {
            bad(format!("shadow is from 0 to {MAX_SHADOW}"));
        }
        if matches!(s.radius, Some(RadiusSpec::Px(p)) if !(0.0..=MAX_RADIUS_PX).contains(&p)) {
            bad(format!("radius is from 0 to {MAX_RADIUS_PX} pixels"));
        }
        let Some(f) = s.fill else { continue };
        if r.class == Class::Bar {
            continue; // a bar carries no text
        }
        if f.top.base == Base::Own || f.bottom.base == Base::Own {
            bad("`self` is the colour of a bar: only a bar may fill with it".into());
            continue;
        }
        let (a, b) = (f.top.resolve(th, th.accent), f.bottom.resolve(th, th.accent));
        let weighty = r.class == Class::Button && r.variant != Variant::Any;
        let ink = if weighty { iyakki_uikit::skins::label_on(th, lerp(a, b, 0.5)) } else { th.text };
        for (end, c) in [("top", a), ("bottom", b)] {
            let k = contrast(ink, c);
            if k < TEXT_CONTRAST {
                bad(format!("the {end} of the fill reads {k:.1} to 1 with its text; at least {TEXT_CONTRAST} is needed"));
            }
        }
    }
    out
}

// ------------------------------------------------------------------------------------------------------------ drawing

/// Whether effects draw in this theme: High contrast draws plain colours, no glow of a rule, no gradient, no motion.
pub fn live(th: &Theme) -> bool {
    th.id != ThemeId::HighContrast
}

/// Milliseconds a state change takes: the skin's `transitions` switch, the Look's motion (reduced gives 0) and the theme (High contrast gives 0).
pub fn motion_ms(m: &Metrics, th: &Theme) -> u32 {
    if m.skin.animate && live(th) { m.tokens.duration_ms(Speed::Fast) } else { 0 }
}

/// What a control looks like in one state, resolved in a theme (colours, not tones).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Visual {
    pub glow: f32,
    pub shadow: f32,
    pub radius: Option<f32>,
    pub fill: Option<[Color; 2]>,
    /// The fill runs left to right (F-SDK-807) instead of top to bottom.
    pub across: bool,
    /// The fill is radial (F-SDK-807, lane W6-1): `fill[0]` at the middle, `fill[1]` at the edge.
    pub radial: bool,
}

/// The look of `class` (and `variant`) in `state`. `own` is the colour the widget would draw; `base_glow` the glow it has without a rule
/// (usually `m.skin.glow_of(class)`).
pub fn visual(m: &Metrics, th: &Theme, class: Class, variant: Variant, state: State, own: Color, base_glow: f32) -> Visual {
    if !live(th) {
        return Visual { glow: base_glow, shadow: 0.0, radius: None, fill: None, across: false, radial: false };
    }
    let s = m.skin.rules().resolve(class, variant, state);
    let radius = s.radius.map(|r| match r {
        RadiusSpec::Token(t) => m.tokens.radius(t),
        RadiusSpec::Px(p) => p,
    });
    Visual { glow: s.glow.unwrap_or(base_glow), shadow: s.shadow.unwrap_or(0.0), radius, fill: s.fill.map(|f| [f.top.resolve(th, own), f.bottom.resolve(th, own)]), across: s.fill.is_some_and(|f| f.across), radial: s.fill.is_some_and(|f| f.radial) }
}

impl Visual {
    /// Between two looks: `t` is 0 for `a` and 1 for `b` (a fill that only one has switches at the half).
    pub fn mix(a: &Visual, b: &Visual, t: f32) -> Visual {
        let t = t.clamp(0.0, 1.0);
        let l = |x: f32, y: f32| x + (y - x) * t;
        Visual {
            glow: l(a.glow, b.glow),
            shadow: l(a.shadow, b.shadow),
            radius: match (a.radius, b.radius) {
                (Some(x), Some(y)) => Some(l(x, y)),
                (x, y) => if t < 0.5 { x } else { y },
            },
            fill: match (a.fill, b.fill) {
                (Some(x), Some(y)) => Some([lerp(x[0], y[0], t), lerp(x[1], y[1], t)]),
                (x, y) => if t < 0.5 { x } else { y },
            },
            across: if t < 0.5 { a.across } else { b.across },
            radial: if t < 0.5 { a.radial } else { b.radial },
        }
    }
}

/// A rounded rectangle filled from `top` to `bottom`: caps of the end colours at the corners and a gradient between them (the canvas has a
/// gradient of plain rectangles). Falls back to a flat fill when the rectangle is too small to shade.
pub fn rrect_gradient(c: &mut dyn Canvas, r: Rect, rad: f32, top: Color, bottom: Color) {
    let rad = rad.clamp(0.0, (r.h / 2.0).max(0.0));
    if r.h <= 0.0 || rad * 2.0 >= r.h || top == bottom {
        c.rrect(r, rad, lerp(top, bottom, 0.5));
        return;
    }
    let k = rad / r.h;
    let (cap_top, cap_bottom) = (lerp(top, bottom, k), lerp(top, bottom, 1.0 - k));
    c.clipped(Rect::new(r.x, r.y, r.w, rad), &mut |cc| cc.rrect(r, rad, cap_top));
    c.clipped(Rect::new(r.x, r.bottom() - rad, r.w, rad), &mut |cc| cc.rrect(r, rad, cap_bottom));
    c.gradient(Rect::new(r.x, r.y + rad, r.w, r.h - 2.0 * rad), cap_top, cap_bottom);
}

/// How many strips an across fill is cut into (a colour step each; enough to look smooth at a button's width, few enough to stay cheap).
const ACROSS_STRIPS: usize = 24;

/// A rounded rectangle filled from `left` to `right` (F-SDK-807): the canvas has only a vertical gradient, so the rectangle is cut into strips, each a
/// clipped rounded rectangle of one colour (the corners stay round because every strip is clipped from the same rounded rectangle). Two equal colours
/// are one flat fill. To remove: this function and the `across` field of `Fill` and `Visual`.
pub fn rrect_gradient_across(c: &mut dyn Canvas, r: Rect, rad: f32, left: Color, right: Color) {
    let rad = rad.clamp(0.0, (r.h / 2.0).max(0.0));
    if r.w <= 0.0 || left == right {
        c.rrect(r, rad, lerp(left, right, 0.5));
        return;
    }
    let n = ACROSS_STRIPS.min((r.w / 2.0).floor().max(1.0) as usize);
    let w = r.w / n as f32;
    for i in 0..n {
        let t = (i as f32 + 0.5) / n as f32;
        let col = lerp(left, right, t);
        // a strip is a little wider than its step so no seam of the page shows between two of them; the last one ends at the edge
        let x = r.x + w * i as f32;
        let sw = if i + 1 == n { r.x + r.w - x } else { w + 0.5 };
        c.clipped(Rect::new(x, r.y, sw, r.h), &mut |cc| cc.rrect(r, rad, col));
    }
}

/// How many rings a radial fill is cut into (a colour step each).
const RADIAL_RINGS: usize = 12;

/// A rounded rectangle filled from `centre` outwards to `edge` (F-SDK-807, lane W6-1): the canvas has no radial gradient, so the rectangle is drawn
/// as nested rounded rectangles, the whole one in the edge colour and each next one smaller (shrunk evenly from every side) and nearer the centre
/// colour. Two equal colours or a rectangle too small to shade are one flat fill; an empty rectangle draws nothing. To remove: this function, and
/// the `radial` field of `Fill` and `Visual`.
pub fn rrect_gradient_radial(c: &mut dyn Canvas, r: Rect, rad: f32, centre: Color, edge: Color) {
    if r.w <= 0.0 || r.h <= 0.0 {
        return;
    }
    let rad = rad.clamp(0.0, (r.h.min(r.w) / 2.0).max(0.0));
    let half = r.w.min(r.h) / 2.0;
    if centre == edge || half < 2.0 {
        c.rrect(r, rad, lerp(centre, edge, 0.5));
        return;
    }
    let n = RADIAL_RINGS.min((half / 1.5).floor().max(2.0) as usize);
    for i in 0..n {
        let k = i as f32 / n as f32; // 0 at the outside, nearly 1 in the middle
        let inset = half * k;
        let ring = Rect::new(r.x + inset, r.y + inset, r.w - 2.0 * inset, r.h - 2.0 * inset);
        // a ring keeps the corner's roundness shrunk by what was cut off, but never a negative radius
        c.rrect(ring, (rad - inset).max(0.0).min(ring.h.min(ring.w) / 2.0), lerp(edge, centre, k / (1.0 - 1.0 / n as f32).max(0.01)));
    }
}

/// Draw a [`Visual`]: its soft shadow, its glow in `tone`, then the fill (`plain` when the look has none). Returns the radius used.
pub fn paint(c: &mut dyn Canvas, m: &Metrics, v: &Visual, tone: Color, r: Rect, rad: f32, plain: Color) -> f32 {
    let rad = v.radius.unwrap_or(rad).clamp(0.0, (r.h / 2.0).max(0.0));
    if v.shadow > 0.0 {
        c.shadow(r, rad, v.shadow * SHADOW_UNIT, [0, 0, 0, SHADOW_ALPHA]);
    }
    if v.glow > 0.0 {
        c.shadow(r, rad, v.glow * m.tokens.focus_width() * GLOW_SPREAD, [tone[0], tone[1], tone[2], GLOW_ALPHA]);
    }
    match v.fill {
        Some([a, b]) if v.radial => rrect_gradient_radial(c, r, rad, [a[0], a[1], a[2], plain[3]], [b[0], b[1], b[2], plain[3]]),
        Some([a, b]) if v.across => rrect_gradient_across(c, r, rad, [a[0], a[1], a[2], plain[3]], [b[0], b[1], b[2], plain[3]]),
        Some([a, b]) => rrect_gradient(c, r, rad, [a[0], a[1], a[2], plain[3]], [b[0], b[1], b[2], plain[3]]),
        None => c.rrect(r, rad, plain),
    }
    rad
}

/// The fill of a surface at rest, as the skin's rules for `class` want it: a gradient when there is one (and effects are live), else exactly
/// `c.rrect(r, rad, fill)`, so a skin without rules draws what it always drew.
pub fn fill_class(c: &mut dyn Canvas, m: &Metrics, th: &Theme, r: Rect, rad: f32, fill: Color, class: Class) {
    if m.skin.rules().all().is_empty() {
        c.rrect(r, rad, fill);
        return;
    }
    let v = visual(m, th, class, Variant::Any, State::Rest, fill, 0.0);
    match v.fill {
        Some([a, b]) if v.radial => rrect_gradient_radial(c, r, v.radius.unwrap_or(rad), [a[0], a[1], a[2], fill[3]], [b[0], b[1], b[2], fill[3]]),
        Some([a, b]) if v.across => rrect_gradient_across(c, r, v.radius.unwrap_or(rad), [a[0], a[1], a[2], fill[3]], [b[0], b[1], b[2], fill[3]]),
        Some([a, b]) => rrect_gradient(c, r, v.radius.unwrap_or(rad), [a[0], a[1], a[2], fill[3]], [b[0], b[1], b[2], fill[3]]),
        None => c.rrect(r, v.radius.unwrap_or(rad), fill),
    }
}

/// One bar of a meter: the colour `col`, with the skin's `Bar` rules (a shaded fill, a glow in its own colour). A skin without rules or glow
/// draws exactly `c.rrect(r, rad, col)`.
pub fn bar(c: &mut dyn Canvas, m: &Metrics, th: &Theme, r: Rect, rad: f32, col: Color) {
    let v = visual(m, th, Class::Bar, Variant::Any, State::Rest, col, m.skin.glow_of(Class::Bar));
    if v.glow <= 0.0 && v.shadow <= 0.0 && v.fill.is_none() && v.radius.is_none() {
        c.rrect(r, rad, col);
    } else {
        paint(c, m, &v, col, r, rad, col);
    }
}

/// A card that glows in the skin's accent pair: a soft halo outside, the panel, and a thin edge that blends the two accent colours. `glow` is
/// 0 to 1 (a player card breathes with the sound level). The halo is independent of the skin's rules, so the card glows in the classic skin too;
/// in High contrast there is no halo and the edge is solid. Returns the radius used.
pub fn glow_card(c: &mut dyn Canvas, m: &Metrics, th: &Theme, r: Rect, glow: f32) -> f32 {
    let (a, b) = accent_pair(m, th);
    let g = glow.clamp(0.0, 1.0);
    let rad = m.tokens.radius_for(Radius::Lg, r.h.min(r.w));
    if live(th) {
        c.shadow(r, rad, g * m.tokens.focus_width() * GLOW_SPREAD, [a[0], a[1], a[2], (f32::from(GLOW_ALPHA) * g) as u8]);
    }
    c.rrect(r, rad, th.panel);
    let edge = lerp(a, b, CARD_EDGE_MIX);
    let alpha = if live(th) { CARD_EDGE_MIN + (f32::from(u8::MAX - CARD_EDGE_MIN) * g) as u8 } else { u8::MAX };
    c.outline(r, rad, m.line(Line::Normal), [edge[0], edge[1], edge[2], alpha]);
    rad
}

// ------------------------------------------------------------------------------------------------------------ transitions

/// Eased levels (0 to 1) of things that turn on and off: a hover, a press, a selection. Pure: the level is a function of the host's time.
/// The caller holds one per widget and asks every frame; nothing here sleeps or starts a timer.
#[derive(Clone, Debug, Default)]
pub struct Transitions {
    slots: Vec<Slot>,
}

#[derive(Clone, Copy, Debug)]
struct Slot {
    key: u32,
    from: f32,
    to: f32,
    t0: u64,
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Slot {
    fn at(&self, now: u64, dur: u32) -> f32 {
        if dur == 0 {
            return self.to;
        }
        let t = now.saturating_sub(self.t0) as f32 / dur as f32;
        self.from + (self.to - self.from) * ease(t)
    }
}

impl Transitions {
    pub fn new() -> Transitions {
        Transitions::default()
    }

    /// The level of `key` now: it moves to 1 while `on` and to 0 while not, over `dur_ms` (0: at once). A key seen the first time starts at its
    /// target, so a page opened with something hovered does not fade in.
    pub fn level(&mut self, key: u32, on: bool, now_ms: u64, dur_ms: u32) -> f32 {
        let to = if on { 1.0 } else { 0.0 };
        match self.slots.iter().position(|s| s.key == key) {
            Some(i) => {
                if (self.slots[i].to - to).abs() > f32::EPSILON {
                    let from = self.slots[i].at(now_ms, dur_ms);
                    self.slots[i] = Slot { key, from, to, t0: now_ms };
                }
                self.slots[i].at(now_ms, dur_ms)
            }
            None => {
                if self.slots.len() == MAX_SLOTS {
                    self.slots.remove(0);
                }
                self.slots.push(Slot { key, from: to, to, t0: now_ms });
                to
            }
        }
    }

    /// Something is still moving at `now_ms`: the app asks the host for another frame.
    pub fn busy(&self, now_ms: u64, dur_ms: u32) -> bool {
        dur_ms > 0 && self.slots.iter().any(|s| (s.from - s.to).abs() > f32::EPSILON && now_ms.saturating_sub(s.t0) < u64::from(dur_ms))
    }
}
