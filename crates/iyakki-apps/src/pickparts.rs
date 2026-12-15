//! The two small parts the picker popups (Wi-Fi, Bluetooth) share, so the wording and the layout are the same in both: the "Forget" button at the
//! right of a saved or paired row, and the settings link at the right of the bottom line.

use crate::fx::CYAN;
use crate::gfx::{Face, Gfx};
use crate::ui::{Event, MUTED, R};

/// The wording of the button on a saved or paired row.
pub const FORGET: &str = "Forget";

/// Draws the Forget button of the row `r` just left of `right`, hit as `ev`; returns the new right edge for what is drawn after it.
pub fn forget_button(g: &mut Gfx, r: R, right: f32, s: f32, ev: Event) -> f32 {
    let fw = g.text_width(12.0 * s, FORGET, Face::Bold) + 20.0 * s;
    let fr = R::new(right - fw - 6.0 * s, r.y + (r.h - 26.0 * s) / 2.0, fw, 26.0 * s);
    crate::fx::chrome_button(g, fr, s, g.hovered(fr), CYAN);
    g.text(fr.x + 10.0 * s, fr.y + (fr.h - 12.0 * s) / 2.0 - s, 12.0 * s, MUTED, FORGET, Face::Bold);
    g.hit(fr, ev, FORGET);
    fr.x - 8.0 * s
}

/// Draws the link to the Settings page (`label`, for example "Bluetooth settings") at the right end of the bottom line of the panel `p`.
pub fn settings_link(g: &mut Gfx, p: R, pad: f32, by: f32, s: f32, label: &str, ev: Event) {
    let sw = g.text_width(13.0 * s, label, Face::Sans);
    g.button(p.x + p.w - pad - sw - 16.0 * s, by, 13.0 * s, label, MUTED, ev);
}
