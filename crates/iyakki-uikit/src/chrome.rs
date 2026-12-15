//! The Material family in the pixel toolkit (F-SDK-815, F-SDK-816): ONE painter for the shell's chrome (top bar, dock, launcher, cards, lock and
//! sign-in screens) and for every dialog drawn with `Gfx` (the consent popup, approval cards, `render_confirm`, the tile modals). It is keyed on the
//! active Look (`chrome = material`, [`on`]); the shared helpers in [`crate::fx`] ask it first, so a screen that draws with `fx::card`, `fx::modal`,
//! `fx::pill`, `fx::tile`, `fx::chrome_button` or `Gfx::button` changes with the flavour and no screen carries its own branch. With any other
//! Look nothing here runs and the old drawing is untouched.
//!
//! What it draws, from the tokens of the chosen flavour (`theme::current()`: the surface, the containers, `accent` as the primary, `button` as the
//! secondary container, `border` as the outline, `err`): surfaces and containers instead of glass and neon, rounded shapes (a dialog 28 px, a card
//! 16 px), a soft shadow instead of a glow (elevation 1 to 3), a scrim behind dialogs, a filled main button, a tonal button, and a plain text button
//! for Cancel. The flavour colours are final: the painters draw them inside [`theme::with_raw`] so the palette mapping of colours written in the Dark palette does not
//! run a second time. A label colour is handed back as a Dark-palette token (`DARK.text`, `DARK.bg_top`, `DARK.accent`), which the mapping turns into
//! exactly that flavour colour when the caller draws the text.

use crate::fx::{mix, with_alpha};
use crate::gfx::Gfx;
use crate::theme::{self, Theme, DARK};
use crate::ui::R;

/// The scrim behind a dialog: the same strength as the SDK dialog's `dialog.scrim_alpha` of `Skin::material()` (a test in iyakki-ui-sdk holds them equal).
pub const SCRIM_ALPHA: u8 = 130;
/// The dialog corner, in px before scaling (the SDK's `dialog.radius` of the family).
pub const DIALOG_RADIUS: f32 = 28.0;
/// The corner of a card and of a launcher tile.
pub const CARD_RADIUS: f32 = 16.0;
/// The ink of a shadow and of the scrim (a shadow is dark in every flavour).
const SHADOW_INK: [u8; 3] = [0, 0, 0];

/// True while a Material flavour is chosen.
pub fn on() -> bool {
    crate::look_registry::material_chrome()
}

fn tk() -> &'static Theme {
    theme::current()
}

fn raw<T>(f: impl FnOnce() -> T) -> T {
    theme::with_raw(f)
}

fn shade(a: u8) -> [u8; 4] {
    [SHADOW_INK[0], SHADOW_INK[1], SHADOW_INK[2], a]
}

/// Which of the two ink tokens of the flavour reads better on `fill`, as a Dark-palette token (see the module note).
pub fn ink_on(t: &Theme, fill: [u8; 4]) -> [u8; 4] {
    if crate::fx::contrast(t.bg_top, fill) > crate::fx::contrast(t.text, fill) {
        DARK.bg_top
    } else {
        DARK.text
    }
}

/// The colour a token maps to on screen (for tests and the previews).
pub fn resolved(token: [u8; 4]) -> [u8; 4] {
    theme::themed(token)
}

/// A soft shadow under `r`: `level` 1 (a card), 2 (a raised tile, the dock) or 3 (a dialog).
pub fn shadow(g: &mut Gfx, r: R, rad: f32, level: u8, s: f32) {
    let (spread, drop, a) = match level {
        0 => return,
        1 => (4.0, 2.0, 34u8),
        2 => (8.0, 4.0, 44),
        _ => (16.0, 8.0, 60),
    };
    raw(|| g.rrect_glow(r.x, r.y + drop * s, r.w, r.h, rad, spread * s, shade(a)));
}

/// A tonal surface: `fill` with the shadow of `level`, and the thin outline of the flavour when `edge` (the outline is always on in High contrast).
pub fn surface(g: &mut Gfx, r: R, rad: f32, fill: [u8; 4], level: u8, edge: bool, s: f32) {
    shadow(g, r, rad, level, s);
    raw(|| {
        g.rrect(r.x, r.y, r.w, r.h, rad, fill);
        if edge || theme::is_high_contrast() {
            g.rrect_outline(r.x, r.y, r.w, r.h, rad, 1.0 * s.max(0.8), with_alpha(tk().border, if theme::is_high_contrast() { 255 } else { 120 }));
        }
    });
}

/// A card: container colour, soft shadow, rounded. `glow` (a playing player, a chosen card) only raises it one step.
pub fn card(g: &mut Gfx, r: R, s: f32, glow: f32) {
    let t = tk();
    surface(g, r, CARD_RADIUS * s, if glow > 0.5 { t.card_sel } else { t.card }, if glow > 0.02 { 2 } else { 1 }, true, s);
}

/// A row or a small tile of a list: the container at rest, the hover layer, the selected container.
pub fn row(g: &mut Gfx, x: f32, y: f32, w: f32, h: f32, rad: f32, selected: bool, hot: bool) {
    let t = tk();
    let fill = if selected { t.card_sel } else if hot { t.card_hover } else { t.card };
    raw(|| {
        g.rrect(x, y, w, h, rad, fill);
        if selected || theme::is_high_contrast() {
            g.rrect_outline(x, y, w, h, rad, 1.5, if selected { t.accent } else { t.border });
        }
    });
}

/// A darker container (a code box, a side list).
pub fn panel(g: &mut Gfx, r: R, s: f32) {
    let t = tk();
    surface(g, r, CARD_RADIUS * s, t.panel, 0, true, s);
}

/// A recessed well inside a card.
pub fn well(g: &mut Gfx, r: R, s: f32) {
    let t = tk();
    raw(|| g.rrect(r.x, r.y, r.w, r.h, 8.0 * s, t.well));
}

/// A launcher tile: a raised card, the selected container with the accent edge when chosen.
pub fn tile(g: &mut Gfx, r: R, s: f32, selected: bool, hot: bool, allowed: bool) {
    let t = tk();
    let rad = 20.0 * s;
    shadow(g, r, rad, if selected || hot { 2 } else { 1 }, s);
    raw(|| {
        g.rrect(r.x, r.y, r.w, r.h, rad, if selected { t.card_sel } else if hot { t.card_hover } else { t.card });
        if selected {
            g.rrect_outline(r.x, r.y, r.w, r.h, rad, 2.0 * s, if allowed { t.accent } else { t.dim });
        }
    });
}

/// The top bar: the panel container across the screen, one rule under it and a soft shadow (no bevel, no tint line).
pub fn top_bar(g: &mut Gfx, w: f32, bh: f32, s: f32) {
    let t = tk();
    raw(|| {
        g.rect(0.0, bh, w, 3.0 * s, shade(28));
        g.rect(0.0, bh, w, 1.0, shade(24));
        g.rect(0.0, 0.0, w, bh, t.panel);
        g.rect(0.0, bh - 1.0, w, 1.0, with_alpha(t.border, 200));
    });
}

/// The disc behind an app's icon in the bar: the secondary container.
pub fn icon_disc(g: &mut Gfx, cx: f32, cy: f32, rad: f32) {
    let t = tk();
    raw(|| g.circle(cx, cy, rad, t.button));
}

/// A panel a screen draws itself (a popover, a card, a consent body): the panel container with elevation 2 and the flavour's thin outline.
pub fn popover(g: &mut Gfx, r: R, rad: f32, s: f32) {
    let t = tk();
    surface(g, r, rad, t.panel, 2, true, s);
}

/// The dock and the Home plate: a rounded container with elevation 2.
pub fn plate(g: &mut Gfx, r: R, rad: f32, s: f32) {
    let t = tk();
    surface(g, r, rad, t.card, 2, true, s);
}

/// A small round or rounded button of the bar (clipboard, camera, help, back): the tonal container at rest, a darker step under the pointer.
pub fn chrome_button(g: &mut Gfx, r: R, s: f32, hot: bool) {
    let t = tk();
    raw(|| {
        g.rrect(r.x, r.y, r.w, r.h, r.h / 2.0, if hot { t.button_hot } else { t.button });
        if theme::is_high_contrast() {
            g.rrect_outline(r.x, r.y, r.w, r.h, r.h / 2.0, 1.2 * s.max(0.8), t.border);
        }
    });
}

/// What a chip of the sign-in bar and the tenant strip stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChipKind {
    /// A choice that is not the one in force: outlined, a state layer under the pointer.
    Plain,
    /// The choice in force: the secondary container.
    Selected,
    /// A destructive choice (Power, Close tenant): the container tinted with the error colour and an error outline.
    Danger,
}

/// A chip (the Material filter chip, fully round): the label is drawn by the caller in the text token.
pub fn chip(g: &mut Gfx, r: R, s: f32, kind: ChipKind, hot: bool) {
    let t = tk();
    let rad = r.h / 2.0;
    raw(|| {
        let veil = if hot { 0.10 } else { 0.0 };
        match kind {
            ChipKind::Selected => g.rrect(r.x, r.y, r.w, r.h, rad, mix(t.card_sel, t.text, veil)),
            ChipKind::Danger => {
                g.rrect(r.x, r.y, r.w, r.h, rad, mix(mix(t.card, t.err, 0.16), t.text, veil));
                g.rrect_outline(r.x, r.y, r.w, r.h, rad, 1.0 * s.max(0.8), t.err);
            }
            ChipKind::Plain => {
                if hot {
                    g.rrect(r.x, r.y, r.w, r.h, rad, mix(t.panel, t.text, 0.10));
                }
                g.rrect_outline(r.x, r.y, r.w, r.h, rad, 1.0 * s.max(0.8), t.border);
            }
        }
    });
}

/// The floating button of the screen (the on-screen keyboard's): the tonal container with elevation 3 and a state layer under the pointer.
pub fn fab(g: &mut Gfx, r: R, s: f32, hot: bool) {
    let t = tk();
    let rad = r.h / 3.0;
    shadow(g, r, rad, 3, s);
    raw(|| {
        g.rrect(r.x, r.y, r.w, r.h, rad, mix(t.button, t.text, if hot { 0.10 } else { 0.0 }));
        if theme::is_high_contrast() {
            g.rrect_outline(r.x, r.y, r.w, r.h, rad, 1.2 * s.max(0.8), t.border);
        }
    });
}

/// How a button weighs: the main button is filled, a danger button is filled in the error colour, a Cancel is a plain text button, a tonal one sits on the secondary container.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Filled,
    Danger,
    Text,
    Tonal,
}

/// A button body of `weight`. Returns the colour the label is drawn in (a Dark-palette token, see the module note).
pub fn button(g: &mut Gfx, r: R, s: f32, weight: Weight, hot: bool, enabled: bool) -> [u8; 4] {
    let t = tk();
    let rad = r.h / 2.0;
    if !enabled {
        raw(|| g.rrect(r.x, r.y, r.w, r.h, rad, mix(t.card, t.text, 0.12)));
        return DARK.dim;
    }
    let (fill, label) = match weight {
        Weight::Filled => (Some(t.accent), ink_on(t, t.accent)),
        Weight::Danger => (Some(t.err), ink_on(t, t.err)),
        Weight::Tonal => (Some(t.button), DARK.text),
        Weight::Text => (None, DARK.accent),
    };
    raw(|| match fill {
        Some(f) => {
            let layer = if hot { 0.10 } else { 0.0 };
            let ink = if weight == Weight::Tonal { t.text } else if ink_on(t, f) == DARK.bg_top { t.bg_top } else { t.text };
            g.rrect(r.x, r.y, r.w, r.h, rad, mix(f, ink, layer));
        }
        None => {
            if hot {
                g.rrect(r.x, r.y, r.w, r.h, rad, with_alpha(t.accent, 36));
            }
        }
    });
    if theme::is_high_contrast() {
        raw(|| g.rrect_outline(r.x, r.y, r.w, r.h, rad, 1.2 * s.max(0.8), t.border));
    }
    label
}

/// A floating message (the snackbar): a raised container, rounded.
pub fn toast(g: &mut Gfx, r: R, s: f32, ok: bool) {
    let t = tk();
    surface(g, r, 12.0 * s, t.card_hover, 3, true, s);
    raw(|| g.circle(r.x + 20.0 * s, r.y + r.h / 2.0, 4.0 * s, if ok { t.ok } else { t.err }));
}

/// The scrim over the page behind a dialog.
pub fn scrim(g: &mut Gfx, area: R) {
    raw(|| g.rect(area.x, area.y, area.w, area.h, shade(SCRIM_ALPHA)));
}

/// A dialog panel: large corners, the container colour, elevation 3. `danger` only changes the buttons a caller draws, not the panel.
pub fn dialog(g: &mut Gfx, r: R, s: f32) {
    let t = tk();
    surface(g, r, DIALOG_RADIUS * s, t.card, 3, false, s);
}

/// The frame of a filled text field: the field container with a rule under it that thickens and takes the accent when it has the keyboard.
pub fn field(g: &mut Gfx, r: R, s: f32, focused: bool) {
    let t = tk();
    raw(|| {
        g.rrect(r.x, r.y, r.w, r.h, 6.0 * s, t.field);
        let th = if focused { 2.0 * s } else { 1.0 };
        g.rect(r.x + 3.0 * s, r.y + r.h - th, r.w - 6.0 * s, th, if focused { t.accent } else { t.muted });
    });
}

#[cfg(test)]
#[path = "chrome_tests.rs"]
mod tests;

/// A banner that asks for attention (the collapsed approval strip): a raised container that takes an accent edge while it pulses (`danger`: the error colour).
pub fn banner(g: &mut Gfx, r: R, rad: f32, s: f32, danger: bool, pulse: f32) {
    let t = tk();
    surface(g, r, rad, t.card_sel, 2, false, s);
    let edge = if danger { t.err } else { t.accent };
    raw(|| g.rrect_outline(r.x, r.y, r.w, r.h, rad, 1.6 * s, with_alpha(edge, (120.0 + 135.0 * pulse.clamp(0.0, 1.0)) as u8)));
}
