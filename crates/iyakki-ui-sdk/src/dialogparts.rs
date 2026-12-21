//! The parts a dialog is built from (F-SDK-801), public so that an app or a new component builds on the same ones: [`FooterButton`] and the
//! [`Footer`] presets, the [`Header`] (title, subtitle, icon, close button), the [`ButtonRow`] (a footer's buttons laid out, drawn and
//! focus-ringed), and the [`bar_rule`] / [`bar_band`] strokes the skin's header and footer styles use. `modal::Dialog` is made of exactly these.
//!
//! ## The convention, stated once
//!
//! * **Order**: the cancel or secondary button is on the left, the destructive one next, the primary on the right (a stacked footer, when
//!   the row is too narrow, puts the primary on top). [`Footer::Custom`] is put in that order (the sort is stable) so no app has to know it.
//! * **Enter** presses the button the keyboard is on. That is the primary button, except when the primary is `Danger`: then the keyboard
//!   starts on the safe (secondary) button, so a stray Enter never destroys anything. **Esc** answers with the first enabled secondary button
//!   (the cancel, or the "No"), or with the only button of a notice, and with the dialog's own cancel when there is neither. **Tab**, Right and
//!   Down walk to the next enabled button (Shift+Tab, Left and Up back); a disabled button is skipped.
//! * **Touch**: every button is at least the smallest target of the pointer in use. **Screen reader**: each button is named by its label,
//!   its key hint is its value, a disabled button says so, the close button is named "Close".
//! * **Busy**: every footer button is disabled, Enter, Esc and the close button do nothing (the work in progress is not abandoned by a key).

use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
use crate::chatview::wrap;
use crate::geom::Rect;
use crate::modal::lay_buttons;
use crate::size::{Metrics, TypeRole};
use crate::skin::BarStyle;
use crate::theme::Theme;
use crate::tokens::{Line, Radius, Space};
use crate::skin::ButtonStyle;
use crate::widgets::{self, ButtonSpec, ButtonVariant};

/// The weight of a footer button: how it is drawn and what Enter and Esc mean.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FooterRole {
    Primary,
    Secondary,
    /// Destroys something: drawn in the error colour and never the default.
    Danger,
}

/// One button of a footer: what it says, the id the app gets back, its weight, whether it can be pressed and the key that presses it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FooterButton {
    pub label: String,
    pub id: String,
    pub role: FooterRole,
    pub enabled: bool,
    pub key_hint: Option<String>,
    /// The Material weight (text, tonal, filled); `None` is the one the role and the skin give ([`FooterButton::variant_in`]).
    pub variant: Option<ButtonVariant>,
}

impl FooterButton {
    pub fn new(label: &str, id: &str, role: FooterRole) -> FooterButton {
        FooterButton { label: label.into(), id: id.into(), role, enabled: true, key_hint: None, variant: None }
    }

    /// Choose the weight of this button (a tonal middle action, a filled secondary one).
    pub fn with_variant(mut self, v: ButtonVariant) -> FooterButton {
        self.variant = Some(v);
        self
    }

    /// The weight this button is drawn with: its own, else by role (cancel is text, the main button is filled, a destructive one is filled in the
    /// error colour). A skin with its own button styles (the futuristic one: outline and pill) keeps them unless the button chose a weight.
    pub fn variant_in(&self, m: &Metrics) -> Option<ButtonVariant> {
        self.variant.or_else(|| {
            if m.skin.button != ButtonStyle::Solid || m.skin.primary != ButtonStyle::Solid {
                return None;
            }
            Some(match self.role {
                FooterRole::Secondary => ButtonVariant::Text,
                FooterRole::Primary | FooterRole::Danger => ButtonVariant::Filled,
            })
        })
    }

    pub fn disabled(mut self) -> FooterButton {
        self.enabled = false;
        self
    }

    pub fn with_key_hint(mut self, hint: &str) -> FooterButton {
        self.key_hint = Some(hint.into());
        self
    }
}

/// The footers dialogs have; each preset's ids are listed on the variant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Footer {
    /// One button, `ok`.
    Ok,
    /// `no` (secondary), `yes` (primary).
    YesNo,
    /// `cancel` (secondary), `save` (primary).
    SaveCancel,
    /// `cancel` (secondary), `confirm` (primary).
    ConfirmCancel,
    /// One button, `close`.
    CloseOnly,
    /// Up to [`crate::modal::MAX_BUTTONS`] buttons of the app's own.
    Custom(Vec<FooterButton>),
}

impl Footer {
    /// The buttons in the order they are drawn, left to right (secondary, danger, primary; stable), at most the most a dialog has.
    pub fn buttons(&self) -> Vec<FooterButton> {
        let mut v = match self {
            Footer::Ok => vec![FooterButton::new("OK", "ok", FooterRole::Primary).with_key_hint("Enter")],
            Footer::YesNo => vec![
                FooterButton::new("No", "no", FooterRole::Secondary).with_key_hint("Esc"),
                FooterButton::new("Yes", "yes", FooterRole::Primary).with_key_hint("Enter"),
            ],
            Footer::SaveCancel => vec![
                FooterButton::new("Cancel", "cancel", FooterRole::Secondary).with_key_hint("Esc"),
                FooterButton::new("Save", "save", FooterRole::Primary).with_key_hint("Enter"),
            ],
            Footer::ConfirmCancel => vec![
                FooterButton::new("Cancel", "cancel", FooterRole::Secondary).with_key_hint("Esc"),
                FooterButton::new("Confirm", "confirm", FooterRole::Primary).with_key_hint("Enter"),
            ],
            Footer::CloseOnly => vec![FooterButton::new("Close", "close", FooterRole::Primary).with_key_hint("Esc")],
            Footer::Custom(b) => b.clone(),
        };
        v.truncate(crate::modal::MAX_BUTTONS);
        if v.is_empty() {
            v.push(FooterButton::new("OK", "ok", FooterRole::Primary));
        }
        let rank = |r: FooterRole| match r {
            FooterRole::Secondary => 0,
            FooterRole::Danger => 1,
            FooterRole::Primary => 2,
        };
        v.sort_by_key(|b| rank(b.role));
        v
    }
}

/// Where the keyboard starts: the primary button, unless it is a `Danger` one or cannot be pressed (then the first enabled secondary one, else the
/// first enabled one, else the first).
pub fn default_focus(b: &[FooterButton]) -> usize {
    let primary = b.iter().rposition(|x| x.role == FooterRole::Primary && x.enabled);
    if let Some(i) = primary {
        return i;
    }
    b.iter().position(|x| x.role == FooterRole::Secondary && x.enabled).or_else(|| b.iter().position(|x| x.enabled && x.role != FooterRole::Danger)).or_else(|| b.iter().position(|x| x.enabled)).unwrap_or(0)
}

/// The button Esc answers with: the first enabled secondary one, or the only button; `None` when there is neither.
pub fn escape_button(b: &[FooterButton]) -> Option<usize> {
    b.iter().position(|x| x.role == FooterRole::Secondary && x.enabled).or_else(|| if b.len() == 1 && b[0].enabled { Some(0) } else { None })
}

/// The next enabled button from `from` in the direction `step` (+1 or -1), wrapping; `from` when none else can be pressed.
pub fn step_focus(b: &[FooterButton], from: usize, step: isize) -> usize {
    let n = b.len() as isize;
    for k in 1..=n {
        let i = (from as isize + step * k).rem_euclid(n.max(1)) as usize;
        if b.get(i).is_some_and(|x| x.enabled) {
            return i;
        }
    }
    from
}

// ------------------------------------------------------------------------------------------------------------ the header

/// The top of a panel: a title (wrapped, cut with an ellipsis after `max_title` lines; the full text stays the name of its hit region for
/// hover, long-press and the screen reader), an optional subtitle, an optional icon and an optional close button.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Header {
    pub title: String,
    pub subtitle: String,
    pub icon: Option<String>,
    pub closable: bool,
    /// The icon sits centred above the title and the title is centred (an alert), not at the left of it.
    pub icon_top: bool,
}

/// A header planned for a width.
#[derive(Clone, Debug)]
pub struct HeaderLay {
    pub title: Vec<String>,
    /// The title did not fit and was cut.
    pub cut: bool,
    pub sub: Vec<String>,
    /// Where the text starts, after the icon.
    pub indent: f32,
    pub text_w: f32,
    pub h: f32,
    /// The height of the icon above the title and the gap under it (0 unless the icon is on top).
    pub top_h: f32,
}

impl Header {
    pub fn new(title: &str) -> Header {
        Header { title: title.into(), ..Default::default() }
    }

    pub fn layout(&self, c: &mut dyn Canvas, m: &Metrics, w: f32, max_title: usize, max_sub: usize) -> HeaderLay {
        let (st, ss) = (m.size(TypeRole::Title), m.size(TypeRole::Small));
        let close = if self.closable { m.control_h() + m.gap(Space::Sm) } else { 0.0 };
        let top = self.icon_top && self.icon.is_some();
        let indent = if self.icon.is_some() && !top { m.tokens.glyph() + m.gap(Space::Md) } else { 0.0 };
        let top_h = if top { m.tokens.glyph() * ICON_TOP_SCALE + m.gap(Space::Md) } else { 0.0 };
        let text_w = (w - close - indent).max(0.0);
        let mut title = wrap(c, st, TextStyle::Bold, &self.title, text_w);
        let cut = title.len() > max_title.max(1);
        if cut {
            title.truncate(max_title.max(1));
            if let Some(l) = title.last_mut() {
                l.push('\u{2026}');
            }
        }
        let mut sub = if self.subtitle.is_empty() || max_sub == 0 { Vec::new() } else { wrap(c, ss, TextStyle::Regular, &self.subtitle, text_w) };
        if sub.len() > max_sub {
            sub.truncate(max_sub);
            if let Some(l) = sub.last_mut() {
                l.push('\u{2026}');
            }
        }
        let mut h = top_h + title.len() as f32 * m.leading(st);
        if !sub.is_empty() {
            h += m.gap(Space::Xxs) + sub.len() as f32 * m.leading(ss);
        }
        if self.closable {
            h = h.max(m.control_h());
        }
        HeaderLay { title, cut, sub, indent, text_w, h, top_h }
    }

    /// Draw at (`x`, `y`) `w` wide. `close_action` is the action of the close button; `text_action` names the title region when it was cut.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, w: f32, lay: &HeaderLay, close_action: u32, text_action: u32) {
        let (st, ss) = (m.size(TypeRole::Title), m.size(TypeRole::Small));
        let centred = lay.top_h > 0.0;
        if let Some(icon) = &self.icon {
            if centred {
                let g = m.tokens.glyph() * ICON_TOP_SCALE;
                c.icon_weighted(icon, Rect::new(x + (w - g) / 2.0, y, g, g), th.accent, m.skin.icon_weight);
            } else {
                let g = m.tokens.glyph();
                c.icon_weighted(icon, Rect::new(x, y + ((m.leading(st) - g) / 2.0).max(0.0), g, g), th.accent, m.skin.icon_weight);
            }
        }
        let tx = x + lay.indent;
        let mut ty = y + lay.top_h;
        // a centred line starts half of what is left of the width in from the left
        let at = |c: &mut dyn Canvas, size: f32, st: TextStyle, s: &str| if centred { tx + ((lay.text_w - c.measure(size, s, st)) / 2.0).max(0.0) } else { tx };
        for l in &lay.title {
            let l = fit(c, st, l, TextStyle::Bold, lay.text_w);
            let lx = at(c, st, TextStyle::Bold, &l);
            c.text(lx, ty, st, th.text, &l, TextStyle::Bold);
            ty += m.leading(st);
        }
        if lay.cut {
            c.hit(Rect::new(tx, y + lay.top_h, lay.text_w, ty - y - lay.top_h), Hit::new(text_action, self.title.clone(), Role::Text));
        }
        if !lay.sub.is_empty() {
            ty += m.gap(Space::Xxs);
            for l in &lay.sub {
                let l = fit(c, ss, l, TextStyle::Regular, lay.text_w);
                let lx = at(c, ss, TextStyle::Regular, &l);
                c.text(lx, ty, ss, th.muted, &l, TextStyle::Regular);
                ty += m.leading(ss);
            }
        }
        if self.closable {
            let t = m.control_h();
            let r = Rect::new(x + w - t, y, t, t);
            let pad = t * CLOSE_INSET;
            let wgt = m.line(Line::Thick) * m.skin.icon_weight;
            c.line(r.x + pad, r.y + pad, r.right() - pad, r.bottom() - pad, wgt, th.muted);
            c.line(r.right() - pad, r.y + pad, r.x + pad, r.bottom() - pad, wgt, th.muted);
            c.hit(r, Hit::new(close_action, "Close", Role::Button));
        }
    }
}

/// How much larger than a small icon the icon above an alert's title is.
const ICON_TOP_SCALE: f32 = 1.5;
/// How far the mark of the close button is from the edge of its target, as a share of the target.
const CLOSE_INSET: f32 = 0.32;
/// The strength of the tint of a header band.
const BAND_ALPHA: u8 = 34;

/// A thin rule across `x0..x1` at `y` (the line between a bar and the body).
pub fn bar_rule(c: &mut dyn Canvas, th: &Theme, m: &Metrics, x0: f32, x1: f32, y: f32) {
    let w = m.line(Line::Hair);
    c.rect(Rect::new(x0, y - w / 2.0, (x1 - x0).max(0.0), w), th.border);
}

/// The set-apart look of a bar of a panel `outer` whose bar covers `y0..y1`: nothing, a rule at `y1`, or a soft tint fading out under the bar and
/// a rule. The panel's corners are left alone (the band is kept inside them).
pub fn draw_bar(c: &mut dyn Canvas, th: &Theme, m: &Metrics, style: BarStyle, outer: Rect, y0: f32, y1: f32, rule_at_bottom: bool) {
    let rad = m.tokens.radius_for(Radius::Lg, outer.h.min(outer.w));
    let band = Rect::new(outer.x + rad, y0.max(outer.y), (outer.w - 2.0 * rad).max(0.0), (y1 - y0).max(0.0));
    if style == BarStyle::Band && band.h > 0.0 {
        let a = th.accent;
        c.gradient(band, [a[0], a[1], a[2], BAND_ALPHA], [a[0], a[1], a[2], 0]);
    }
    if style != BarStyle::Plain {
        let y = if rule_at_bottom { y1 } else { y0 };
        bar_rule(c, th, m, outer.x + rad, outer.right() - rad, y);
    }
}

// ------------------------------------------------------------------------------------------------------------ the panel

/// The panel of a dialog: where it is and where its content goes. [`Panel::centered`] places a panel of `content_h` inside the padding in the middle
/// of an area (at most the area less a margin high and `w` wide); [`Panel::paint`] draws its surface as the skin wants it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panel {
    pub outer: Rect,
    /// The padded rectangle the header, the body and the footer go in.
    pub inner: Rect,
}

impl Panel {
    pub fn centered(m: &Metrics, area: Rect, w: f32, content_h: f32) -> Panel {
        let (margin, pad) = (m.gap(Space::Md), m.gap(Space::Lg));
        let w = w.min(area.w - 2.0 * margin).max(0.0);
        let h = (content_h + 2.0 * pad).min((area.h - 2.0 * margin).max(0.0));
        let outer = Rect::new(area.x + (area.w - w) / 2.0, area.y + (area.h - h) / 2.0, w, h);
        Panel { outer, inner: Rect::new(outer.x + pad, outer.y + pad, (w - 2.0 * pad).max(0.0), (h - 2.0 * pad).max(0.0)) }
    }

    pub fn paint(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics) {
        let rad = widgets::surface_class(c, th, m, self.outer, th.panel, Radius::Lg, true, crate::skin::Class::Dialog);
        // the thin border line (owner 2026-12-08): inside the box, following its corners, in the theme's border colour; the skin's own line (or the
        // glass hairline) is already drawn by the surface, so this only fills the gap; High contrast draws it thicker
        if m.skin.class(crate::skin::Class::Dialog).line.is_none() && !m.tokens.glass {
            let weight = if m.tokens.high_contrast() { Line::Thick } else { Line::Hair };
            c.outline(self.outer, rad, m.line(weight), th.border);
        }
    }
}

// ------------------------------------------------------------------------------------------------------------ the button row

/// A footer's buttons laid out in a box `w` wide (the top-left corner is (0, 0)).
#[derive(Clone, Debug)]
pub struct ButtonRow {
    pub rects: Vec<Rect>,
    pub h: f32,
}

impl ButtonRow {
    /// Side by side with the primary at the right when they fit, else stacked with the primary on top.
    pub fn layout(c: &mut dyn Canvas, m: &Metrics, w: f32, buttons: &[FooterButton]) -> ButtonRow {
        let labels: Vec<String> = buttons.iter().map(|b| b.label.clone()).collect();
        let (rects, h) = lay_buttons(c, m, w, &labels);
        ButtonRow { rects, h }
    }

    /// Draw the buttons at (`x`, `y`). The action of button `i` is `first_action + i`; `focus` gets the ring; `all_disabled` is a busy dialog.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, buttons: &[FooterButton], first_action: u32, focus: Option<usize>, all_disabled: bool) {
        self.paint(c, th, m, x, y, buttons, first_action, focus, all_disabled, true);
    }

    /// The row as a picture, with no hit regions and no ring: for a gallery that shows how a theme and a skin make every footer look.
    pub fn draw_picture(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, buttons: &[FooterButton]) {
        self.paint(c, th, m, x, y, buttons, 0, None, false, false);
    }

    #[allow(clippy::too_many_arguments)]
    fn paint(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, buttons: &[FooterButton], first_action: u32, focus: Option<usize>, all_disabled: bool, hit: bool) {
        for (i, b) in buttons.iter().enumerate() {
            let r = Rect::new(x + self.rects[i].x, y + self.rects[i].y, self.rects[i].w, self.rects[i].h);
            let spec = ButtonSpec {
                label: &b.label,
                action: first_action + i as u32,
                primary: b.role == FooterRole::Primary,
                danger: b.role == FooterRole::Danger,
                enabled: b.enabled && !all_disabled,
                key_hint: b.key_hint.as_deref(),
                hit,
                variant: b.variant_in(m),
                ..ButtonSpec::new("", 0, false)
            };
            let r = widgets::button_with(c, th, m, r, &spec);
            if focus == Some(i) && spec.enabled {
                c.outline(r, m.tokens.radius_for(Radius::Md, r.h), m.tokens.focus_width(), th.accent);
            }
        }
    }
}
