//! USAGE as an SDK app (pilot of moving the native tiles onto the UI SDK, owner decision 2026-11-26): how many tokens each model has used, as a
//! stacked bar chart you can switch between the last day, week, month, three months and year. Counts are the provider's own when it reports
//! them, otherwise estimates (about four characters per token), of what was sent to a model and what came back. Only totals are kept.
//!
//! Written only against `iyakki-ui-sdk`: the numbers come through a [`UsagePort`] (the core's, in the shell and in a tile; `MemUsage` in tests and
//! in the browser preview), the colours from the Look, every size from the skin's tokens. The same source is the shell's USAGE tile, an app in the
//! browser preview and, with feature `tile`, a WASM tile (`src/guest.rs`).
//!
//! * Keys 1 to 5 or Left and Right pick the range; a tap or click on a range does too. `e` (or the Everyone button) switches an administrator
//!   between their own usage and everyone's; the port refuses anyone else and the button is not drawn for them.
//! * A tap or click on a bar (or the pointer over it, where the host sends moves) shows its figures under the chart; again clears it.
//!
//! The older tile (`crates/iyakki-tile-usage`) stays until the parity list in docs/development/SDK-MIGRATION-TEMPLATE.md is closed.

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::scrollroute::steps;
use iyakki_ui_sdk::size::{Metrics, SizeClass, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::{Line, Radius, Space};
use iyakki_ui_sdk::usage::{fmt_tokens, grid_lines, label_every, nice_max, range_index, MemUsage, Range, Scope, Series, UsageError, UsagePort};
use iyakki_ui_sdk::widgets::{self, series_color};

mod chat_tools;
pub use chat_tools::tool_specs;

#[cfg(all(target_arch = "wasm32", feature = "tile"))]
mod guest;

/// `tile.wasm`: the wasm32 build of this app (`cargo build --release --lib --target wasm32-unknown-unknown -p iyakki-app-usage --features tile`, recorded in
/// `tile.wasm.sha256`), the module the browser host serves as the USAGE tile (F-SDK-2360). `tests/wasm32_guest.rs` builds it again and checks it behaves.
#[cfg(not(target_arch = "wasm32"))]
pub const TILE_WASM: &[u8] = include_bytes!("../tile.wasm");

/// The capabilities the tile asks for (the same as `tile_caps` in `app.toml`): the browser tile host serves the `usage` domain (`tileusage.rs`) and the dock.
pub const TILE_CAPS: [&str; 2] = ["usage", "dock"];

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "usage";

/// One line of key help for the header, and the lines of the help popup (the words of the older tile, but for the pointer line).
pub const HINT: &str = "1-5 or ←→ day · week · month · 3 months · year · e everyone's usage (administrators) · Esc back";
pub const HELP: [&str; 5] = [
    "Each bar is a stretch of time (an hour, a day, a week or a month); its colours are the models that used the tokens.",
    "1 · last 24 hours   2 · last 7 days   3 · last 30 days   4 · last 13 weeks   5 · last 12 months   (or Left / Right)",
    "Click or tap a bar to see its figures; again to clear them.",
    "e · administrators switch between their own usage and everyone's.",
    "Counts are the provider's own when it reports them, otherwise estimates (about four characters per token), of what was sent to a model and what came back. Only totals are kept, for a year, never what was said.",
];

/// A range button is `A_RANGE + index`; a bar is `A_BAR + index`.
const A_RANGE: u32 = 1;
const A_EVERYONE: u32 = 10;
const A_BAR: u32 = 100;
/// How often the numbers are asked for again while the app is open, in milliseconds of the host's clock.
const POLL_MS: u64 = 60_000;
/// Proportions, in text sizes: the legend is at least this wide, at most that wide, and the chart keeps at least this much beside it.
const LEGEND_MIN_EM: f32 = 11.0;
const LEGEND_MAX_EM: f32 = 20.0;
const CHART_MIN_EM: f32 = 20.0;
/// A chart panel shorter than this many caption heights is not drawn (a small pane at a large text size shows the ranges and the figures only).
const MIN_PANEL_CAPS: f32 = 6.0;
/// The most models the legend lists (more than any screen has room for).
const MAX_LEGEND_ROWS: usize = 64;
/// A share is written in percent.
const PERCENT: f32 = 100.0;

pub struct UsageApp {
    port: Box<dyn UsagePort>,
    range: Range,
    everyone: bool,
    can_all: bool,
    series: Series,
    /// The sentence the port last refused with, shown under the chart in place of the figures line.
    refused: Option<&'static str>,
    next_poll_ms: u64,
    /// Whether the port has been asked at all (a deferred app asks at its first heartbeat).
    loaded: bool,
    /// The bar the person tapped, and the bar under the pointer.
    picked: Option<usize>,
    hover: Option<usize>,
    /// The cells of the bars in the last frame (for the pointer).
    bars: Vec<Rect>,
    /// The first model shown in the legend, and how many places the last frame had for models (the wheel, a trackpad and a finger's steps move it).
    legend_top: usize,
    legend_fit: usize,
}

fn empty_series() -> Series {
    Series { models: Vec::new(), buckets: Vec::new(), totals: Vec::new(), input: 0, output: 0, calls: 0 }
}

impl UsageApp {
    /// The app over a port; it asks the port for the week at once. Before the core is bound a host hands it `MemUsage::empty()`.
    pub fn new(port: Box<dyn UsagePort>) -> UsageApp {
        let mut app = UsageApp::deferred(port);
        app.load();
        app
    }

    /// The app over a port that is not asked yet: the first heartbeat asks. A WASM tile starts like this, because its door to the core opens
    /// with the first event, not while the module is being made.
    pub fn deferred(port: Box<dyn UsagePort>) -> UsageApp {
        UsageApp { port, range: Range::Week, everyone: false, can_all: false, series: empty_series(), refused: None, next_poll_ms: 0, loaded: false, picked: None, hover: None, bars: Vec::new(), legend_top: 0, legend_fit: MAX_LEGEND_ROWS }
    }

    fn load(&mut self) {
        self.loaded = true;
        self.next_poll_ms = POLL_MS;
        self.can_all = self.port.can_see_everyone();
        self.refresh();
    }

    /// An app over an in-memory port with no calls: what a host shows before it has the core.
    pub fn empty() -> UsageApp {
        UsageApp::new(Box::new(MemUsage::empty()))
    }

    pub fn range(&self) -> Range {
        self.range
    }

    /// Whether the chart shows everyone's usage (only ever true for a person the port lets).
    pub fn everyone(&self) -> bool {
        self.everyone && self.can_all
    }

    /// The numbers on the screen now.
    pub fn series(&self) -> &Series {
        &self.series
    }

    /// The sentence of the last refusal, if the port refused.
    pub fn refusal(&self) -> Option<&'static str> {
        self.refused
    }

    /// Ask the port again for the range and the person's choice; a refusal is kept as a sentence and everyone's usage falls back to the person's own.
    fn refresh(&mut self) {
        let scope = if self.everyone() { Scope::Everyone } else { Scope::Mine };
        match self.port.series(self.range, scope) {
            Ok(s) => {
                self.series = s;
                self.refused = None;
            }
            Err(UsageError::Denied) => {
                self.everyone = false;
                self.can_all = false;
                self.refused = Some(UsageError::Denied.sentence());
                self.series = self.port.series(self.range, Scope::Mine).unwrap_or_else(|_| empty_series());
            }
            Err(e) => {
                self.refused = Some(e.sentence());
                self.series = empty_series();
            }
        }
        if self.picked.is_some_and(|i| i >= self.series.buckets.len()) {
            self.picked = None;
        }
    }

    fn set_range(&mut self, r: Range) {
        if r != self.range {
            self.range = r;
            self.picked = None;
            self.hover = None;
            self.refresh();
        }
    }

    fn toggle_everyone(&mut self) {
        if self.can_all {
            self.everyone = !self.everyone;
            self.picked = None;
            self.refresh();
        }
    }

    fn step(&mut self, back: bool) {
        let i = range_index(self.range);
        self.set_range(Range::ALL[if back { i.saturating_sub(1) } else { (i + 1).min(Range::ALL.len() - 1) }]);
    }

    #[allow(clippy::too_many_arguments)]
    fn header(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, w: f32, limit: f32) -> f32 {
        let lab = m.size(TypeRole::Label);
        let h = m.min_target().max(lab * 2.1);
        let gap = m.gap(Space::Sm);
        let (mut px, mut py) = (x, y);
        let cur = range_index(self.range);
        for (i, r) in Range::ALL.iter().enumerate() {
            let tw = (c.measure(lab, r.label(), TextStyle::Bold) + lab * 1.7).min(w);
            if px > x && px + tw > x + w {
                px = x;
                py += h + gap;
            }
            // a pane too short for another row at this text size keeps the keys (1 to 5) and leaves the button out
            if py + h <= limit {
                tab(c, th, m, Rect::new(px, py, tw, h), r.label(), i == cur, A_RANGE + i as u32);
            }
            px += tw + gap;
        }
        if self.can_all {
            let label = if self.everyone { "Everyone" } else { "Only me" };
            let bw = (c.measure(lab, label, TextStyle::Bold) + 2.0 * m.gap(Space::Xl)).min(w);
            if x + w - bw < px {
                py += h + gap;
            }
            if py + h <= limit {
                widgets::button(c, th, m, Rect::new(x + w - bw, py, bw, h), label, A_EVERYONE, self.everyone);
            }
        }
        (py + h).min(limit.max(y))
    }

    #[allow(clippy::too_many_arguments)]
    fn cards(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, ser: &Series, x: f32, y: f32, w: f32, room: f32) -> f32 {
        let (cap, big) = (m.size(TypeRole::Caption), m.size(TypeRole::Title));
        let pad = m.gap(Space::Md) + m.gap(Space::Xxs);
        let gap = m.gap(Space::Md);
        let h = 2.0 * pad + cap + m.gap(Space::Xs) + big * 1.2;
        let cards: [(&str, String); 5] = [
            ("TOKENS", fmt_tokens(ser.input + ser.output)),
            ("SENT", fmt_tokens(ser.input)),
            ("RECEIVED", fmt_tokens(ser.output)),
            ("CALLS", ser.calls.to_string()),
            ("TOP MODEL", ser.models.first().cloned().unwrap_or_else(|| "–".into())),
        ];
        // a narrow pane puts the cards in two columns (the last one alone, the whole width)
        let cols: usize = if m.class == SizeClass::Compact { 2 } else { cards.len() };
        let rows = cards.len().div_ceil(cols);
        if rows as f32 * h + (rows - 1) as f32 * gap > room {
            return y - gap;
        }
        let cw = (w - gap * (cols - 1) as f32) / cols as f32;
        let mut bottom = y;
        for (i, (k, v)) in cards.iter().enumerate() {
            let (col, row) = (i % cols, i / cols);
            let rw = if cols < cards.len() && i == cards.len() - 1 && col == 0 { w } else { cw };
            let r = Rect::new(x + col as f32 * (cw + gap), y + row as f32 * (h + gap), rw, h);
            let rad = widgets::surface(c, th, m, r, th.card, Radius::Lg, false);
            c.outline(r, rad, m.line(Line::Hair), th.border);
            let inner = (rw - 2.0 * pad).max(0.0);
            let kt = fit(c, cap, k, TextStyle::Bold, inner);
            c.text(r.x + pad, r.y + pad, cap, th.muted, &kt, TextStyle::Bold);
            let vt = fit(c, big, v, TextStyle::Bold, inner);
            c.text(r.x + pad, r.y + pad + cap + m.gap(Space::Xs), big, th.text, &vt, TextStyle::Bold);
            c.hit(r, Hit::new(0, format!("{k}: {v}"), Role::Text));
            bottom = bottom.max(r.bottom());
        }
        bottom
    }

    fn chart(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, ser: &Series, area: Rect) {
        self.bars.clear();
        let (cap, body) = (m.size(TypeRole::Caption), m.size(TypeRole::Body));
        let (gap, pad) = (m.gap(Space::Md), m.gap(Space::Lg));
        let line_h = body * 1.4;
        let panel_h = area.h - line_h - gap;
        if panel_h < cap * MIN_PANEL_CAPS {
            return;
        }
        let legend_w = (area.w * 0.26).clamp(m.em(LEGEND_MIN_EM), m.em(LEGEND_MAX_EM));
        // a pane too narrow for the chart and the legend side by side gives the whole width to the chart (the figures line names the models)
        let legend_on = area.w - legend_w - pad >= m.em(CHART_MIN_EM);
        let chart = Rect::new(area.x, area.y, if legend_on { area.w - legend_w - pad } else { area.w }, panel_h);
        let rad = widgets::surface(c, th, m, chart, th.panel, Radius::Lg, false);
        c.outline(chart, rad, m.line(Line::Hair), th.border);
        let peak = ser.buckets.iter().map(|b| b.total()).max().unwrap_or(0);
        let top = nice_max(peak);
        let (pt, pb) = (pad, cap + 2.0 * pad);
        let plot_h = (chart.h - pt - pb).max(0.0);
        // as many grid lines as the height leaves room for the numbers beside them
        let ticks = grid_lines(plot_h, cap * 2.0);
        let labels: Vec<String> = (0..=ticks).map(|i| fmt_tokens(top * i / ticks)).collect();
        let widest = labels.iter().map(|t| c.measure(cap, t, TextStyle::Regular)).fold(0.0f32, f32::max);
        let pl = widest + pad + m.gap(Space::Sm);
        let plot = Rect::new(chart.x + pl, chart.y + pt, (chart.w - pl - pad).max(0.0), plot_h);
        if plot.h >= cap * 2.0 && plot.w > 0.0 {
            for (i, t) in labels.iter().enumerate() {
                let gy = plot.bottom() - plot.h * i as f32 / ticks as f32;
                c.line(plot.x, gy, plot.right(), gy, m.line(Line::Hair), th.border);
                let tw = c.measure(cap, t, TextStyle::Regular);
                c.text(plot.x - tw - gap, gy - cap * 0.6, cap, th.muted, t, TextStyle::Regular);
            }
            let n = ser.buckets.len().max(1);
            let slot = plot.w / n as f32;
            let bar_w = (slot * 0.68).max(m.line(Line::Normal) * 2.0);
            let every = label_every(self.range);
            let focus = self.picked.or(self.hover);
            let can_hit = plot.h >= m.min_target();
            for (i, b) in ser.buckets.iter().enumerate() {
                let bx = plot.x + i as f32 * slot + (slot - bar_w) / 2.0;
                let cell = Rect::new(plot.x + i as f32 * slot, plot.y, slot, plot.h);
                self.bars.push(cell);
                if focus == Some(i) {
                    c.rect(cell, th.card_hover);
                }
                let mut by = plot.bottom();
                for (mi, v) in b.by_model.iter().enumerate() {
                    if *v == 0 {
                        continue;
                    }
                    let bh = (plot.h * *v as f32 / top as f32).max(m.line(Line::Hair));
                    by -= bh;
                    c.rect(Rect::new(bx, by, bar_w, bh), series_color(th, mi));
                }
                if i % every == 0 {
                    let lw = c.measure(cap, &b.label, TextStyle::Regular);
                    if lw <= slot * every as f32 + m.line(Line::Normal) {
                        c.text(cell.x + (slot - lw) / 2.0, plot.bottom() + gap, cap, th.muted, &b.label, TextStyle::Regular);
                    }
                }
                if can_hit {
                    let name = format!("{}: {} tokens", b.full, fmt_tokens(b.total()));
                    c.hit(cell, Hit::new(A_BAR + i as u32, name, Role::Button).with_state(if self.picked == Some(i) { Hit::SELECTED } else { 0 }));
                }
            }
            if peak == 0 {
                let title = "No usage in this range";
                let hint = "Ask the assistant something, or pick a longer range.";
                let ty = (plot.y + (plot.h - body - cap) / 2.0).max(plot.y);
                let t = fit(c, body, title, TextStyle::Bold, plot.w);
                let tw = c.measure(body, &t, TextStyle::Bold);
                c.text(plot.x + (plot.w - tw) / 2.0, ty, body, th.text, &t, TextStyle::Bold);
                let hn = fit(c, cap, hint, TextStyle::Regular, plot.w);
                let hw = c.measure(cap, &hn, TextStyle::Regular);
                c.text(plot.x + (plot.w - hw) / 2.0, ty + body + m.gap(Space::Xs), cap, th.muted, &hn, TextStyle::Regular);
            }
        }
        self.figures_line(c, th, m, ser, Rect::new(area.x, chart.bottom() + gap, area.w, line_h));
        if legend_on {
            self.legend(c, th, m, ser, Rect::new(chart.right() + pad, area.y, legend_w, panel_h));
        }
    }

    /// The line under the chart: the refusal, else the figures of the picked or hovered bar, else what to do.
    fn figures_line(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, ser: &Series, r: Rect) {
        let body = m.size(TypeRole::Body);
        if let Some(s) = self.refused {
            let t = fit(c, body, s, TextStyle::Regular, r.w);
            c.text(r.x, r.y, body, th.err, &t, TextStyle::Regular);
            return;
        }
        match self.picked.or(self.hover).and_then(|i| ser.buckets.get(i)) {
            Some(b) if b.total() > 0 => {
                let parts: Vec<String> = b.by_model.iter().enumerate().filter(|(_, v)| **v > 0).map(|(i, v)| format!("{} {}", ser.models.get(i).map(String::as_str).unwrap_or("?"), fmt_tokens(*v))).collect();
                let t = format!("{}   ·   {} tokens   ·   {}", b.full, fmt_tokens(b.total()), parts.join("   ·   "));
                let t = fit(c, body, &t, TextStyle::Regular, r.w);
                c.text(r.x, r.y, body, th.text, &t, TextStyle::Regular);
            }
            Some(b) => {
                let t = fit(c, body, &format!("{}   ·   no usage", b.full), TextStyle::Regular, r.w);
                c.text(r.x, r.y, body, th.muted, &t, TextStyle::Regular);
            }
            None => {
                let t = fit(c, body, "Tap a bar for its figures.", TextStyle::Regular, r.w);
                c.text(r.x, r.y, body, th.muted, &t, TextStyle::Regular);
            }
        }
    }

    fn legend(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, ser: &Series, r: Rect) {
        let (cap, body) = (m.size(TypeRole::Caption), m.size(TypeRole::Body));
        let pad = m.gap(Space::Lg);
        let rad = widgets::surface(c, th, m, r, th.card, Radius::Lg, false);
        c.outline(r, rad, m.line(Line::Hair), th.border);
        let title = fit(c, cap, "MODELS", TextStyle::Bold, (r.w - 2.0 * pad).max(0.0));
        c.text(r.x + pad, r.y + pad, cap, th.muted, &title, TextStyle::Bold);
        let y0 = r.y + pad + cap + pad;
        if ser.models.is_empty() {
            c.text(r.x + pad, y0, body, th.muted, "none yet", TextStyle::Regular);
            return;
        }
        let row_h = body + cap + m.gap(Space::Lg);
        let fits = (((r.bottom() - pad - y0) / row_h).floor().max(0.0) as usize).min(MAX_LEGEND_ROWS);
        // when not every model fits, the last place says how many are left out
        // the wheel moves the first model shown; the place after the last one says how many are left below
        self.legend_fit = fits.max(1);
        self.legend_top = self.legend_top.min(ser.models.len().saturating_sub(self.legend_fit));
        let top = self.legend_top;
        let shown = if ser.models.len() - top > fits { fits.saturating_sub(1) } else { fits };
        let total: u64 = ser.totals.iter().sum();
        let text_x = r.x + pad + cap + m.gap(Space::Sm);
        let text_w = (r.right() - pad - text_x).max(0.0);
        for (i, name) in ser.models.iter().enumerate().skip(top).take(shown) {
            let ry = y0 + (i - top) as f32 * row_h;
            let sw = Rect::new(r.x + pad, ry + (body - cap) / 2.0, cap, cap);
            c.rrect(sw, m.tokens.radius_for(Radius::Sm, cap), series_color(th, i));
            let n = fit(c, body, name, TextStyle::Bold, text_w);
            c.text(text_x, ry, body, th.text, &n, TextStyle::Bold);
            let tokens = ser.totals.get(i).copied().unwrap_or(0);
            let pct = if total == 0 { 0.0 } else { tokens as f32 * PERCENT / total as f32 };
            let sub = fit(c, cap, &format!("{} tokens · {pct:.0}%", fmt_tokens(tokens)), TextStyle::Regular, text_w);
            c.text(text_x, ry + body + m.gap(Space::Xxs), cap, th.muted, &sub, TextStyle::Regular);
        }
        if ser.models.len() > top + shown && fits > 0 {
            c.text(r.x + pad, y0 + shown as f32 * row_h, cap, th.muted, &format!("+{} more", ser.models.len() - top - shown), TextStyle::Regular);
        }
    }
}

/// A range button: a pill of the skin's shape, the chosen one outlined in the accent.
fn tab(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, label: &str, on: bool, action: u32) {
    let rad = m.tokens.radius_for(Radius::Lg, r.h);
    c.rrect(r, rad, if on { th.card_sel } else { th.well });
    c.outline(r, rad, if on { m.tokens.focus_width() } else { m.line(Line::Normal) }, if on { th.accent } else { th.border });
    let size = m.size(TypeRole::Label);
    let t = fit(c, size, label, TextStyle::Bold, (r.w - m.gap(Space::Md)).max(0.0));
    let w = c.measure(size, &t, TextStyle::Bold);
    c.text(r.x + ((r.w - w) / 2.0).max(0.0), r.y + ((r.h - size) / 2.0).max(0.0), size, if on { th.text } else { th.muted }, &t, TextStyle::Bold);
    c.hit(r, Hit::new(action, label, Role::Tab).with_state(if on { Hit::SELECTED } else { 0 }));
}

impl UiApp for UsageApp {
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "USAGE".into()
    }

    fn hint(&self) -> String {
        HINT.into()
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    fn tool_specs(&self) -> Vec<iyakki_ui_sdk::assistant::ToolSpec> {
        tool_specs()
    }

    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        UsageApp::run_tool(self, tool, args_json)
    }

    /// Tab and Shift+Tab walk the range tabs, the Everyone button and the bars; Enter or Space press the focused one (F-SDK-284, F-SDK-3803). USAGE
    /// uses no Tab, Enter or Space of its own.
    fn wants_walk(&self) -> bool {
        true
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Action(a) if (A_RANGE..A_RANGE + Range::ALL.len() as u32).contains(a) => self.set_range(Range::ALL[(*a - A_RANGE) as usize]),
            UiEvent::Action(A_EVERYONE) => self.toggle_everyone(),
            UiEvent::Action(a) if *a >= A_BAR => {
                let i = (*a - A_BAR) as usize;
                self.picked = if self.picked == Some(i) { None } else { Some(i) };
            }
            // the wheel, a trackpad and a finger (as the shell's wheel steps) move the list of models when it does not all fit
            UiEvent::Wheel(n) => {
                let max = self.series.models.len().saturating_sub(self.legend_fit);
                self.legend_top = (self.legend_top as i64 - steps(*n)).clamp(0, max as i64) as usize;
            }
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Key(UiKey::Char(ch)) if ('1'..='5').contains(ch) => self.set_range(Range::ALL[*ch as usize - '1' as usize]),
            UiEvent::Key(UiKey::Char('e')) => self.toggle_everyone(),
            UiEvent::Key(UiKey::Left) => self.step(true),
            UiEvent::Key(UiKey::Right) => self.step(false),
            UiEvent::Pointer(p) if p.phase == Phase::Move => self.hover = self.bars.iter().position(|r| r.contains(p.x, p.y)),
            UiEvent::Tick if cx.now_ms >= self.next_poll_ms => {
                if self.loaded {
                    self.next_poll_ms = cx.now_ms + POLL_MS;
                    self.refresh();
                } else {
                    self.load();
                    self.next_poll_ms = cx.now_ms + POLL_MS;
                }
            }
            _ => {}
        }
        Flow::Stay
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = cx.colors();
        let m = cx.metrics();
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        let g = m.gutter();
        let (x, width) = (g, (w - 2.0 * g).max(0.0));
        let gap = m.gap(Space::Lg);
        let ser = self.series.clone();
        let mut y = self.header(c, th, &m, x, gap, width, h - gap) + gap;
        let cards_bottom = self.cards(c, th, &m, &ser, x, y, width, (h - y - gap).max(0.0));
        y = cards_bottom + gap;
        self.chart(c, th, &m, &ser, Rect::new(x, y, width, (h - y - gap).max(0.0)));
    }
}

#[cfg(test)]
mod tests;
