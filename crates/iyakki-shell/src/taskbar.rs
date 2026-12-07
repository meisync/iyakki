//! The drawn task bar (F-SDK-7412): a slim bar at the bottom of the screen of an app in front. It does not cover the app all the time: like an autohiding
//! dock it comes out when the pointer touches the bottom edge, and stays out while an app in the background waits for the person. It has a "Send to background" button and one chip for each
//! app in the background (the ones that wait for the person first, marked with an amber dot); a tap on a chip brings that app back.
//!
//! WHAT: [`layout`] (pure: where every chip is, at any size, wrapping into rows from the bottom up so sixteen chips stay inside a phone-wide screen and never
//! cover each other) and [`render`] (draws the layout and registers the click regions). The shell decides WHEN the bar shows and what a tap does
//! (`shell_background.rs`); the list and the words are the SDK registry's (`iyakki_ui_sdk::background`).
//!
//! HOW TO REMOVE: delete this file, its `pub mod` line in lib.rs, the `taskbar_*` calls in `shell_background.rs` / `shell.rs` and `shell_taskbar_tests.rs`.

use crate::fx;
use crate::safeclamp::SafeClamp;
use crate::gfx::{Face, Gfx};
use crate::ui::{Event, BORDER, CARD, MUTED, R, TEXT};

/// Click regions: the send button, then one chip for each background app in the order of the list.
pub const MINIMIZE: usize = 1_370_001;
pub const APP0: usize = 1_370_100;
/// How tall the strip at the bottom edge is that brings the bar out (before scaling).
pub const HOT_STRIP: f32 = 14.0;
/// The most chips (the registry keeps at most sixteen apps).
pub const MAX_CHIPS: usize = 16;

/// Is `n` one of this bar's click regions?
pub fn is_click(n: usize) -> bool {
    n == MINIMIZE || (APP0..APP0 + MAX_CHIPS).contains(&n)
}

/// What the bar is told about one background app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// The words on the chip.
    pub label: String,
    /// The app waits for the person.
    pub waiting: bool,
}

/// One chip placed on the screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Chip {
    pub id: usize,
    pub text: String,
    pub waiting: bool,
    pub rect: R,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub bar: R,
    pub chips: Vec<Chip>,
}

/// The chips of the bar in a `w` x `h` screen at scale `s`: the send button first (when `minimize`), then the items in order. Rows fill from the bottom up.
pub fn layout(g: &mut Gfx, w: f32, h: f32, s: f32, minimize: bool, items: &[Item]) -> Option<Layout> {
    let n = usize::from(minimize) + items.len().min(MAX_CHIPS);
    if n == 0 {
        return None;
    }
    let (size, chip_h, gap, pad, margin) = (12.5 * s, 30.0 * s, 6.0 * s, 6.0 * s, 8.0 * s);
    let avail = (w - 2.0 * margin - 2.0 * pad).max(40.0);
    let (min_w, max_w) = ((56.0 * s).min(avail), (170.0 * s).min(avail));
    let mut wanted: Vec<(usize, String, bool, f32)> = Vec::new();
    if minimize {
        let t = "Minimize".to_string();
        wanted.push((MINIMIZE, t.clone(), false, (g.text_width(size, &t, Face::Bold) + 24.0 * s).clamp_safe(min_w, max_w)));
    }
    for (i, it) in items.iter().take(MAX_CHIPS).enumerate() {
        let dot = if it.waiting { 14.0 * s } else { 0.0 };
        let cw = (g.text_width(size, &it.label, Face::Bold) + 24.0 * s + dot).clamp_safe(min_w, max_w);
        wanted.push((APP0 + i, it.label.clone(), it.waiting, cw));
    }
    // rows: as many chips as fit, then the next row (above)
    let mut rows: Vec<Vec<(usize, String, bool, f32)>> = vec![Vec::new()];
    let mut used = 0.0f32;
    for c in wanted {
        if used > 0.0 && used + gap + c.3 > avail {
            rows.push(Vec::new());
            used = 0.0;
        }
        used += if used > 0.0 { gap } else { 0.0 } + c.3;
        rows.last_mut().unwrap().push(c);
    }
    let total_h = rows.len() as f32 * chip_h + (rows.len() as f32 - 1.0) * gap + 2.0 * pad;
    let bottom = h - margin;
    let top = (bottom - total_h).max(0.0);
    let mut chips = Vec::new();
    let (mut lo, mut hi) = (w, 0.0f32);
    for (ri, row) in rows.iter().enumerate() {
        let rw: f32 = row.iter().map(|c| c.3).sum::<f32>() + (row.len() as f32 - 1.0) * gap;
        let mut x = ((w - rw) / 2.0).max(0.0);
        let y = top + pad + ri as f32 * (chip_h + gap);
        lo = lo.min(x);
        for (id, text, waiting, cw) in row {
            let cw = cw.min((w - x).max(1.0));
            chips.push(Chip { id: *id, text: text.clone(), waiting: *waiting, rect: R::new(x, y, cw, chip_h.min(h - y).max(1.0)) });
            x += cw + gap;
        }
        hi = hi.max(x - gap);
    }
    let bx = (lo - pad).max(0.0);
    let bar = R::new(bx, top, (hi + pad - bx).min(w - bx), (bottom - top).min(h - top));
    Some(Layout { bar, chips })
}

/// Draw the bar and register its click regions. `hit_name(chip)` gives the words a screen reader and the tests read for a chip.
pub fn render(g: &mut Gfx, w: u32, h: u32, s: f32, minimize: bool, items: &[Item], hit_name: &dyn Fn(&Chip) -> String) -> Option<R> {
    let l = layout(g, w as f32, h as f32, s, minimize, items)?;
    let size = 12.5 * s;
    // the bar takes the clicks under it, so a tap between two chips never reaches the app below
    g.hit(l.bar, Event::Tick, "task bar");
    g.rrect(l.bar.x, l.bar.y + 2.0 * s, l.bar.w, l.bar.h, 14.0 * s, [0, 0, 0, 40]);
    g.rrect(l.bar.x, l.bar.y, l.bar.w, l.bar.h, 14.0 * s, [CARD[0], CARD[1], CARD[2], 235]);
    g.rrect_outline(l.bar.x, l.bar.y, l.bar.w, l.bar.h, 14.0 * s, 1.0 * s, BORDER);
    for c in &l.chips {
        let hot = g.hovered(c.rect);
        g.rrect(c.rect.x, c.rect.y, c.rect.w, c.rect.h, c.rect.h / 2.0, if hot { crate::ui::CARD_HOVER } else { crate::ui::CARD_SEL });
        let dot = if c.waiting { 14.0 * s } else { 0.0 };
        if c.waiting {
            g.circle(c.rect.x + 14.0 * s, c.rect.y + c.rect.h / 2.0, 4.0 * s, fx::AMBER);
        }
        let room = (c.rect.w - 16.0 * s - dot).max(4.0);
        let shown = g.fit(size, &c.text, Face::Bold, room);
        let ink = if c.id == MINIMIZE { MUTED } else { TEXT };
        g.text(c.rect.x + 8.0 * s + dot, c.rect.y + (c.rect.h - g.line_height(size, Face::Bold)) / 2.0, size, ink, &shown, Face::Bold);
        g.hit(c.rect, Event::Tab(c.id), &hit_name(c));
    }
    Some(l.bar)
}
