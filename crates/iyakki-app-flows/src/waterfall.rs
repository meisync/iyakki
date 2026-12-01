//! The timing view of a run (F-SDK-1160): one row for each step, a bar from when the step began to when it ended, drawn on one scale so the slow step and
//! the steps that waited for another show at a glance. A row is a hit region named like the step (a tap chooses it, as in the list and the graph); the
//! rows scroll by wheel and keys when there are more than fit. The view holds no clock: the port gives each step's start and length in milliseconds.

use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::cards::{tone_color, Tone};
use iyakki_ui_sdk::flows::StepState;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::{Radius, Space};

/// The number of rows a base can name.
const MAX_ROWS: u32 = 256;
/// The share of the width the names take.
const NAME_SHARE: f32 = 0.38;
/// The share of the width the length in words takes, at the right.
const TIME_SHARE: f32 = 0.2;

/// One row: the step, how it stands and when it ran.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Row {
    pub id: String,
    pub title: String,
    pub state: StepState,
    pub began_ms: u64,
    pub took_ms: u64,
}

/// `12 ms`, `3.4 s`, `2 min 5 s`.
pub(crate) fn span(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else if ms < 60_000 {
        format!("{}.{} s", ms / 1000, (ms % 1000) / 100)
    } else {
        format!("{} min {} s", ms / 60_000, (ms % 60_000) / 1000)
    }
}

fn tone(s: StepState) -> Tone {
    match s {
        StepState::Done => Tone::Ok,
        StepState::Failed => Tone::Err,
        StepState::Running | StepState::Retrying => Tone::Accent,
        StepState::Waiting => Tone::Warn,
        _ => Tone::Neutral,
    }
}

pub(crate) struct Waterfall {
    base: u32,
    first: usize,
    ids: Vec<String>,
    fitting: usize,
}

impl Waterfall {
    pub(crate) fn new(base: u32) -> Waterfall {
        Waterfall { base, first: 0, ids: Vec::new(), fitting: 1 }
    }

    pub(crate) fn owns(&self, a: u32) -> bool {
        a >= self.base && a < self.base + MAX_ROWS
    }

    /// The step a row's action names, from the last draw.
    pub(crate) fn step_of(&self, a: u32) -> Option<&str> {
        self.ids.get((a - self.base) as usize).map(String::as_str)
    }

    pub(crate) fn wheel(&mut self, n: i32) {
        self.first = if n >= 0 { self.first.saturating_sub(n as usize) } else { self.first + n.unsigned_abs() as usize };
    }

    pub(crate) fn page(&mut self, down: bool) {
        self.first = if down { self.first + self.fitting } else { self.first.saturating_sub(self.fitting) };
    }

    /// Draw the rows in `area`; `chosen` is the step the person has chosen.
    pub(crate) fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, rows: &[Row], chosen: Option<&str>) {
        c.rrect(area, m.radius(Radius::Md), th.well);
        self.ids = rows.iter().take(MAX_ROWS as usize).map(|r| r.id.clone()).collect();
        let row_h = m.control_h().max(m.min_target());
        let pad = m.gap(Space::Sm);
        let inner = area.inset(pad);
        let cap = m.size(TypeRole::Caption);
        if rows.is_empty() || inner.h < row_h {
            return;
        }
        self.fitting = ((inner.h / row_h).floor() as usize).max(1);
        self.first = self.first.min(rows.len().saturating_sub(self.fitting));
        let end = rows.iter().map(|r| r.began_ms + r.took_ms).max().unwrap_or(0).max(1) as f32;
        let (name_w, time_w) = (inner.w * NAME_SHARE, inner.w * TIME_SHARE);
        let track = Rect::new(inner.x + name_w + pad, 0.0, (inner.w - name_w - time_w - 2.0 * pad).max(0.0), 0.0);
        let body = m.size(TypeRole::Body);
        let mut y = inner.y;
        for (i, r) in rows.iter().enumerate().skip(self.first).take(self.fitting) {
            let row = Rect::new(inner.x, y, inner.w, row_h);
            if chosen == Some(r.id.as_str()) {
                c.rrect(row, m.radius(Radius::Sm), th.card_sel);
            }
            let t = fit(c, body, &r.title, TextStyle::Regular, (name_w - pad).max(0.0));
            c.text(row.x + pad, y + (row_h - body) / 2.0, body, th.text, &t, TextStyle::Regular);
            if track.w > 0.0 {
                let x0 = track.x + track.w * (r.began_ms as f32 / end);
                let w = (track.w * (r.took_ms as f32 / end)).max(m.gap(Space::Xs));
                let bar_h = (row_h - 2.0 * m.gap(Space::Sm)).max(m.gap(Space::Xs));
                c.rrect(Rect::new(track.x, y + (row_h - bar_h) / 2.0, track.w, bar_h), m.radius(Radius::Sm), th.panel);
                c.rrect(Rect::new(x0, y + (row_h - bar_h) / 2.0, w.min(track.right() - x0), bar_h), m.radius(Radius::Sm), tone_color(th, tone(r.state)));
            }
            let words = if r.took_ms == 0 && matches!(r.state, StepState::Running | StepState::Retrying | StepState::Waiting) { r.state.label().to_string() } else { span(r.took_ms) };
            let tw = fit(c, cap, &words, TextStyle::Regular, time_w);
            c.text(inner.right() - time_w, y + (row_h - cap) / 2.0, cap, th.muted, &tw, TextStyle::Regular);
            let mut h = Hit::new(self.base + i as u32, format!("Step {}", r.title), Role::Button).with_value(format!("{} · began at {} · {words}", r.state.label(), span(r.began_ms)));
            if chosen == Some(r.id.as_str()) {
                h = h.with_state(Hit::SELECTED);
            }
            c.hit(row, h);
            y += row_h;
        }
    }
}
