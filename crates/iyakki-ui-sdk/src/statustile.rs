//! The compact STATUS TILE (row F-SDK-8630): one thing a page lists (a coding agent, an account) as a rounded card with its icon, its name, ONE status chip
//! (a plain word in a colour) and at most ONE primary button. Everything else the thing can do is in the dialog its tile opens. The look is the Store tile's
//! (`storetile`: card surface, tinted icon square, chip, tonal or filled button) drawn as a compact card (icon at the left, name and chip beside it, the button under them; about 13 text sizes wide and 110 to 140 px high at normal text), so a page of agents and a page of apps read alike; the
//! two will be folded into one widget when the Store lane has merged.
//!
//! Two named regions per tile: the whole card, named `Details <title>` (a button), and the primary button, named `<label> <title>` ("Sign in Claude Code"); the
//! visible label of the button is the short one. A grid ([`status_cols`], [`status_grid`]) puts up to eight tiles side by side by the width (one when even two do
//! not fit at the person's text size); every cell is the height of the tile's content ([`status_cell_h`]), so the grid wraps and scales with the text size (KI-9167).

use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
use crate::cards::{badge, progress_bar, tone_color, Tone};
use crate::geom::Rect;
use crate::icons;
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::{Line, Radius, Space};
use crate::widgets::{self, ButtonSpec, ButtonVariant};

/// The primary button of a tile.
#[derive(Clone, Copy, Debug)]
pub struct TileButton<'a> {
    /// What the button says (short).
    pub label: &'a str,
    /// The name a screen reader and `dev input click` use ("Sign in Claude Code").
    pub name: &'a str,
    pub action: u32,
    /// Drawn filled (the step the person needs to take) or tonal.
    pub filled: bool,
}

/// One tile.
#[derive(Clone, Copy, Debug)]
pub struct StatusTile<'a> {
    pub icon: &'a str,
    pub title: &'a str,
    /// The one word of the chip.
    pub chip: &'a str,
    pub tone: Tone,
    /// A running job: the fraction (0 to 1) drawn as a bar instead of the chip.
    pub progress: Option<f32>,
    pub primary: Option<TileButton<'a>>,
    /// Pressing the card: the action; the name is `open_name`, or `Details <title>` when that is empty.
    pub open: u32,
    pub open_name: &'a str,
    /// The keyboard is on this tile.
    pub cursor: bool,
}

impl<'a> StatusTile<'a> {
    pub fn new(title: &'a str, chip: &'a str, tone: Tone, open: u32) -> StatusTile<'a> {
        StatusTile { icon: "apps", title, chip, tone, progress: None, primary: None, open, open_name: "", cursor: false }
    }
}

/// The narrowest a tile is, in text sizes, and the most and fewest columns of a grid.
const EM_TILE: f32 = 13.0;
pub const MIN_COLS: usize = 2;
pub const MAX_COLS: usize = 8;
const EM_ICON: f32 = 3.5;
const ICON_SHARE: f32 = 0.6;

/// How many tiles go side by side in `width`: two to four; one when not even two fit at the person's text size.
pub fn status_cols(m: &Metrics, width: f32) -> usize {
    let gap = m.gap(Space::Md);
    let fit = ((width + gap) / (m.em(EM_TILE) + gap)).floor() as usize;
    if fit < MIN_COLS {
        1
    } else {
        fit.min(MAX_COLS)
    }
}

/// The width of one tile of a grid of `cols` in `width`.
pub fn status_cell_w(m: &Metrics, width: f32, cols: usize) -> f32 {
    let cols = cols.max(1);
    ((width - m.gap(Space::Md) * (cols - 1) as f32) / cols as f32).max(0.0)
}

fn bar_height(m: &Metrics) -> f32 {
    m.leading(m.size(TypeRole::Small)) + m.gap(Space::Xxs) + m.gap(Space::Md)
}

/// The height of the top row of a card: the icon square beside the name and the chip (or bar) under it.
fn top_h(m: &Metrics) -> f32 {
    let chip = bar_height(m).max(m.size(TypeRole::Small) + 2.0 * m.gap(Space::Xs));
    m.em(EM_ICON).max(m.leading(m.size(TypeRole::Body)) + m.gap(Space::Xxs) + chip)
}

/// The height a compact card needs: the icon beside the name and the chip, then the button (KI-9167).
pub fn status_content_h(m: &Metrics) -> f32 {
    let (pad, sm) = (m.gap(Space::Md), m.gap(Space::Sm));
    2.0 * pad + top_h(m) + 3.0 * sm + m.min_target()
}

/// The height of a cell: a compact card, the same for every tile of a grid; it follows the text size.
pub fn status_cell_h(m: &Metrics, _cell_w: f32) -> f32 {
    status_content_h(m)
}

/// Draw one tile in `r`. Returns `r`.
pub fn draw_status_tile(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, t: &StatusTile) -> Rect {
    let rad = widgets::surface(c, th, m, r, if t.cursor { th.card_sel } else { th.card }, Radius::Md, true);
    widgets::state_layer(c, th, m, r, rad, t.open, th.text, false);
    // the card's own region first: the button drawn after it is on top (the last region under a point wins)
    let open_name = if t.open_name.is_empty() { format!("Details {}", t.title) } else { t.open_name.to_string() };
    c.hit(r, Hit { action: t.open, name: open_name, role: Role::Button, state: if t.cursor { Hit::SELECTED } else { 0 }, value: t.chip.to_string() });
    if t.cursor {
        c.outline(r, rad, m.line(Line::Normal), th.accent);
    }
    let (pad, sm) = (m.gap(Space::Md), m.gap(Space::Sm));
    let w = (r.w - 2.0 * pad).max(0.0);
    let body = m.size(TypeRole::Body);
    let ink = if t.tone == Tone::Neutral { th.muted } else { tone_color(th, t.tone) };
    // the icon in a tinted square at the left, the name and the chip (or the bar of a running job) beside it
    let side = m.em(EM_ICON);
    let square = Rect::new(r.x + pad, r.y + pad, side, side);
    c.rrect(square, m.tokens.radius_for(Radius::Sm, side), th.card_sel);
    let inner = side * ICON_SHARE;
    icons::draw(c, t.icon, Rect::new(square.x + (side - inner) / 2.0, square.y + (side - inner) / 2.0, inner, inner), ink);
    let tx = square.right() + sm;
    let tw = (r.right() - pad - tx).max(0.0);
    let mut y = r.y + pad + (side - m.leading(body) - m.gap(Space::Xxs) - bar_height(m)).max(0.0) / 2.0;
    let name = fit(c, body, t.title, TextStyle::Bold, tw);
    c.text(tx, y, body, th.text, &name, TextStyle::Bold);
    y += m.leading(body) + m.gap(Space::Xxs);
    match t.progress {
        _ if t.chip.is_empty() => {}
        Some(f) => {
            progress_bar(c, th, m, Rect::new(tx, y, tw, bar_height(m)), t.chip, f, &format!("{} %", (f * 100.0).round() as u32), Tone::Accent);
        }
        None => {
            badge(c, th, m, (tx, y), tw, t.chip, t.tone);
        }
    }
    // the button sits at the bottom of the tile
    if let Some(p) = &t.primary {
        let bh = m.min_target();
        let b = Rect::new(r.x + pad, r.bottom() - pad - bh, w, bh);
        let spec = ButtonSpec { hit: false, variant: Some(if p.filled { ButtonVariant::Filled } else { ButtonVariant::Tonal }), ..ButtonSpec::new(p.label, p.action, p.filled) };
        widgets::button_with(c, th, m, b, &spec);
        c.hit(b, Hit { action: p.action, name: if p.name.is_empty() { p.label.to_string() } else { p.name.to_string() }, role: Role::Button, state: 0, value: String::new() });
    }
    r
}

/// Tiles in a grid (squares, `status_cols` side by side). Returns the height used. Nothing is left out: the page the grid sits in scrolls.
pub fn status_grid(c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, tiles: &[StatusTile]) -> f32 {
    if tiles.is_empty() {
        return 0.0;
    }
    let gap = m.gap(Space::Md);
    let cols = status_cols(m, area.w);
    let tw = status_cell_w(m, area.w, cols);
    let th_ = status_cell_h(m, tw);
    let mut used = 0.0f32;
    for (i, t) in tiles.iter().enumerate() {
        let (col, row) = (i % cols, i / cols);
        let r = Rect::new(area.x + col as f32 * (tw + gap), area.y + row as f32 * (th_ + gap), tw, th_);
        draw_status_tile(c, th, m, r, t);
        used = r.bottom() - area.y;
    }
    used
}
