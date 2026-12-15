//! The tile of the STORE (row F-SDK-8620): one thing the Store offers or holds (a building block of Setup, an installed item, a driver, a catalog entry) as a rounded card with
//! an icon, its name, one line of what it is, a coloured status chip and ONE primary action. Everything else the thing can do (details, remove, its extra buttons) is on its
//! Details page; pressing the tile itself opens it.
//!
//! The status vocabulary is one list ([`TileStatus`]) so every page says the same words in the same colours: installed is green, not installed is neutral, an update is
//! amber, firmware missing and failed are red, installing is the accent colour with a progress bar. The colours are the theme's ([`Tone`]); the sizes are the tokens'.
//! A grid ([`tile_cols`], [`tile_grid`]) puts two to five tiles side by side by the width (one when even two do not fit at the person's text size).
//!
//! Every tile has two named regions: the whole card, named `Details <title>` (a button: the screen reader and `dev input click` reach it), and the primary button, named
//! `<label> <title>` ("Install Kokoro"); the visible label of the button is the short one.

use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
use crate::cards::{badge, progress_bar, tone_color, Tone};
use crate::geom::Rect;
use crate::icons;
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::{Line, Radius, Space};
use crate::widgets::{self, ButtonSpec, ButtonVariant};

/// How a thing stands, in the words every Store page shares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileStatus {
    Installed,
    NotInstalled,
    UpdateAvailable,
    /// A job runs; the fraction (0 to 1) of it when the words carry a percentage.
    Installing,
    /// A firmware pack is missing (a driver that cannot work yet).
    NeedsFirmware,
    Failed,
}

impl TileStatus {
    /// The colour of the chip: installed green, not installed neutral, update amber, firmware and failure red, installing the accent.
    pub fn tone(self) -> Tone {
        match self {
            TileStatus::Installed => Tone::Ok,
            TileStatus::NotInstalled => Tone::Neutral,
            TileStatus::UpdateAvailable => Tone::Warn,
            TileStatus::Installing => Tone::Accent,
            TileStatus::NeedsFirmware | TileStatus::Failed => Tone::Err,
        }
    }

    /// The words when the port gave none.
    pub fn words(self) -> &'static str {
        match self {
            TileStatus::Installed => "Installed",
            TileStatus::NotInstalled => "Not installed",
            TileStatus::UpdateAvailable => "Update available",
            TileStatus::Installing => "Installing",
            TileStatus::NeedsFirmware => "Firmware missing",
            TileStatus::Failed => "Failed",
        }
    }
}

/// The status a Setup card is in: its chip words, its tone and the newer version found (when any).
pub fn status_of_setup(chip: &str, tone: crate::setup::SetupTone, update: &str) -> TileStatus {
    use crate::setup::SetupTone;
    if !update.is_empty() {
        return TileStatus::UpdateAvailable;
    }
    match tone {
        SetupTone::Good => TileStatus::Installed,
        SetupTone::Warn => TileStatus::UpdateAvailable,
        SetupTone::Busy => TileStatus::Installing,
        SetupTone::Bad if chip.to_lowercase().contains("firmware") => TileStatus::NeedsFirmware,
        SetupTone::Bad => TileStatus::Failed,
        SetupTone::Plain => TileStatus::NotInstalled,
    }
}

/// The status a driver row is in, from the words the core gave ("driver loaded", "no driver", "firmware missing", "Installed", "Not installed").
pub fn status_of_driver(words: &str, installed: bool) -> TileStatus {
    let w = words.to_lowercase();
    if w.contains("firmware") && (w.contains("missing") || w.contains("needs")) {
        TileStatus::NeedsFirmware
    } else if w.contains("fail") || w.contains("error") {
        TileStatus::Failed
    } else if installed || w.contains("loaded") || w == "installed" {
        TileStatus::Installed
    } else {
        TileStatus::NotInstalled
    }
}

/// The fraction of a job's words ("Installing 40 %" is 0.4); `None` when there is no percentage.
pub fn progress_of(words: &str) -> Option<f32> {
    let at = words.find('%')?;
    let digits: String = words[..at].chars().rev().skip_while(|c| c.is_whitespace()).take_while(|c| c.is_ascii_digit() || *c == '.').collect::<Vec<_>>().into_iter().rev().collect();
    let v: f32 = digits.parse().ok()?;
    v.is_finite().then(|| (v / 100.0).clamp(0.0, 1.0))
}

/// The one primary action of a tile in a state: the port's own button words, none while a job runs (the progress bar says it) or when the port offers none.
pub fn primary_for(status: TileStatus, button: &str) -> Option<&str> {
    if status == TileStatus::Installing || button.is_empty() {
        None
    } else {
        Some(button)
    }
}

/// An icon name of [`icons::NAMES`] for a thing, by its id, its section or its kind; "apps" when nothing fits.
pub fn tile_icon(id: &str, section: &str, kind: &str) -> &'static str {
    let hay = format!("{id} {section} {kind}").to_lowercase();
    const TABLE: [(&[&str], &str); 18] = [
        (&["kokoro", "voice", "whisper", "speech", "tts", "speaker", "sound", "audio"], "speaker"),
        (&["mic"], "mic"),
        (&["gitea", "git "], "git"),
        (&["matrix", "chat"], "chat"),
        (&["duckdb", "elastic", "opensearch", "prometheus", "postgres", "data", "registry"], "data"),
        (&["k3s", "k8s", "cluster", "kube"], "k8s"),
        (&["claude", "copilot", "agent", "ollama", "lemonade", "model", "llm", "ai "], "spark"),
        (&["camera", "webcam"], "camera"),
        (&["wifi", "wi-fi", "wireless"], "wifi"),
        (&["bluetooth"], "bluetooth"),
        (&["gpu", "nvidia", "amd", "graphics", "display"], "display"),
        (&["firmware", "fw-", "driver", "chip"], "chip"),
        (&["python", "node", "rust", "runtime", "toolkit", "cli"], "cli"),
        (&["skill"], "skills"),
        (&["mcp"], "mcp"),
        (&["extension", "browser"], "browser"),
        (&["flow"], "flows"),
        (&["store"], "store"),
    ];
    for (words, icon) in TABLE {
        if words.iter().any(|w| hay.contains(w)) {
            return icon;
        }
    }
    "apps"
}

/// The primary button of a tile.
#[derive(Clone, Copy, Debug)]
pub struct TilePrimary<'a> {
    /// What the button says (short).
    pub label: &'a str,
    /// The name a screen reader and `dev input click` use ("Install Kokoro"); empty is the label.
    pub name: &'a str,
    pub action: u32,
    pub enabled: bool,
}

/// One tile.
#[derive(Clone, Copy, Debug)]
pub struct StoreTile<'a> {
    pub icon: &'a str,
    pub title: &'a str,
    /// One line of what it is (shortened to fit).
    pub about: &'a str,
    /// The words of the status chip.
    pub status: &'a str,
    pub state: TileStatus,
    pub progress: Option<f32>,
    pub primary: Option<TilePrimary<'a>>,
    /// Pressing the card opens its page: the action and the name (`Details <title>`; empty is that).
    pub open: u32,
    pub open_name: &'a str,
    pub chosen: bool,
    pub cursor: bool,
    /// The role of the card's region: a button (Setup) or a list item (a list of tiles).
    pub open_role: Role,
    /// No status chip at all (a catalog entry whose words say nothing about it).
    pub no_chip: bool,
}

impl<'a> StoreTile<'a> {
    pub fn new(title: &'a str, state: TileStatus, open: u32) -> StoreTile<'a> {
        StoreTile { icon: "apps", title, about: "", status: "", state, progress: None, primary: None, open, open_name: "", chosen: false, cursor: false, open_role: Role::Button, no_chip: false }
    }
}

/// The narrowest a tile is, in text sizes, and the most columns of a grid.
const EM_TILE: f32 = 11.0;
const MIN_COLS: usize = 2;
const MAX_COLS: usize = 5;
/// The icon's square, in text sizes.
const EM_ICON: f32 = 2.4;
/// The icon inside its square, as a share of it.
const ICON_SHARE: f32 = 0.62;

/// How many tiles go side by side in `width`: two to five, each at least eleven text sizes wide; one when not even two fit at the person's text size.
pub fn tile_cols(m: &Metrics, width: f32) -> usize {
    let gap = m.gap(Space::Md);
    let fit = ((width + gap) / (m.em(EM_TILE) + gap)).floor() as usize;
    if fit < MIN_COLS {
        1
    } else {
        fit.min(MAX_COLS)
    }
}

/// The width of one tile of a grid of `cols` in `width`.
pub fn tile_width(m: &Metrics, width: f32, cols: usize) -> f32 {
    let cols = cols.max(1);
    ((width - m.gap(Space::Md) * (cols - 1) as f32) / cols as f32).max(0.0)
}

/// The height of a tile: the icon and the name, the line, the chip (or the progress bar), the button; every tile of a grid is this high.
pub fn tile_height(m: &Metrics) -> f32 {
    let (pad, sm) = (m.gap(Space::Md), m.gap(Space::Sm));
    let head = m.em(EM_ICON).max(m.leading(m.size(TypeRole::Body)));
    let line = m.leading(m.size(TypeRole::Small));
    let chip = bar_height(m).max(m.size(TypeRole::Small) + 2.0 * m.gap(Space::Xs));
    2.0 * pad + head + sm + line + sm + chip + sm + m.min_target()
}

fn bar_height(m: &Metrics) -> f32 {
    m.leading(m.size(TypeRole::Small)) + m.gap(Space::Xxs) + m.gap(Space::Md)
}

/// Draw one tile in `r` (at least [`tile_height`] high is expected; a shorter one loses its lower lines). Returns `r`.
pub fn draw_store_tile(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, t: &StoreTile) -> Rect {
    let rad = widgets::surface(c, th, m, r, if t.chosen || t.cursor { th.card_sel } else { th.card }, Radius::Md, true);
    widgets::state_layer(c, th, m, r, rad, t.open, th.text, false);
    // the card's own region first: the button drawn after it is on top (the last region under a point wins)
    let open = if t.open_name.is_empty() { format!("Details {}", t.title) } else { t.open_name.to_string() };
    c.hit(r, Hit { action: t.open, name: open, role: t.open_role, state: if t.chosen { Hit::SELECTED } else { 0 }, value: t.status.to_string() });
    if t.cursor {
        c.outline(r, rad, m.line(Line::Normal), th.accent);
    }
    let (pad, sm) = (m.gap(Space::Md), m.gap(Space::Sm));
    let w = (r.w - 2.0 * pad).max(0.0);
    let (body, small) = (m.size(TypeRole::Body), m.size(TypeRole::Small));
    let tone = t.state.tone();
    let ink = if tone == Tone::Neutral { th.muted } else { tone_color(th, tone) };
    // the icon in a tinted square, then the name
    let side = m.em(EM_ICON);
    let square = Rect::new(r.x + pad, r.y + pad, side, side);
    c.rrect(square, m.tokens.radius_for(Radius::Sm, side), th.card_sel);
    let inner = side * ICON_SHARE;
    icons::draw(c, t.icon, Rect::new(square.x + (side - inner) / 2.0, square.y + (side - inner) / 2.0, inner, inner), ink);
    let name_x = square.right() + sm;
    let head = side.max(m.leading(body));
    let name = fit(c, body, t.title, TextStyle::Bold, (r.right() - pad - name_x).max(0.0));
    c.text(name_x, r.y + pad + (head - m.leading(body)) / 2.0, body, th.text, &name, TextStyle::Bold);
    let mut y = r.y + pad + head + sm;
    if !t.about.is_empty() && y + m.leading(small) <= r.bottom() + 0.5 {
        let line = fit(c, small, t.about, TextStyle::Regular, w);
        c.text(r.x + pad, y, small, th.dim, &line, TextStyle::Regular);
    }
    y += m.leading(small) + sm;
    let words = if t.status.is_empty() { t.state.words() } else { t.status };
    match (t.state, t.progress) {
        _ if t.no_chip => {}
        (TileStatus::Installing, Some(f)) => {
            progress_bar(c, th, m, Rect::new(r.x + pad, y, w, bar_height(m)), words, f, &format!("{} %", (f * 100.0).round() as u32), Tone::Accent);
        }
        _ => {
            badge(c, th, m, (r.x + pad, y), w, words, tone);
        }
    }
    y += bar_height(m).max(small + 2.0 * m.gap(Space::Xs)) + sm;
    if let Some(p) = &t.primary {
        let bh = m.min_target().min((r.bottom() - pad - y).max(0.0)).max(0.0);
        if bh > 0.0 {
            let b = Rect::new(r.x + pad, y, w, bh);
            let filled = matches!(t.state, TileStatus::NotInstalled | TileStatus::UpdateAvailable);
            // a picture of the button (the label fits the tile), then the region with the long name over it
            let spec = ButtonSpec { enabled: p.enabled, hit: false, variant: Some(if filled { ButtonVariant::Filled } else { ButtonVariant::Tonal }), ..ButtonSpec::new(p.label, p.action, filled) };
            widgets::button_with(c, th, m, b, &spec);
            let name = if p.name.is_empty() { p.label.to_string() } else { p.name.to_string() };
            if p.enabled {
                c.hit(b, Hit { action: p.action, name, role: Role::Button, state: 0, value: String::new() });
            } else {
                c.hit(b, Hit { action: 0, name, role: Role::Button, state: Hit::DISABLED, value: String::new() });
            }
        }
    }
    r
}

/// Tiles in a grid (`cols` side by side, each [`tile_height`] high). Returns the height used. Nothing is left out: the page the grid sits in scrolls.
pub fn tile_grid(c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, tiles: &[StoreTile]) -> f32 {
    if tiles.is_empty() {
        return 0.0;
    }
    let gap = m.gap(Space::Md);
    let cols = tile_cols(m, area.w);
    let tw = tile_width(m, area.w, cols);
    let th_ = tile_height(m);
    let mut used = 0.0f32;
    for (i, t) in tiles.iter().enumerate() {
        let (col, row) = (i % cols, i / cols);
        let r = Rect::new(area.x + col as f32 * (tw + gap), area.y + row as f32 * (th_ + gap), tw, th_);
        draw_store_tile(c, th, m, r, t);
        used = r.bottom() - area.y;
    }
    used
}
