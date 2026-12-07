//! The chart widget (additive, F-SDK-1240, F-SDK-1242): draws a panel's [`Body`] into a rectangle with colours from the Theme and sizes from the Metrics, so a Look or a
//! skin restyles every chart. Line and area (a time axis, a value axis with round ticks, a second axis on the right for the series that ask for it, a legend), stacked
//! bars, bars (named values), pie and donut, a heatmap, a stat (one big number), a gauge and a text table, and a block of words. Steps (thresholds) colour a stat, a
//! gauge and each bar by the step its value is in. [`tip_at`] says what is under a point (the hover tooltip) and [`time_at`] what time a point of a line chart is (zoom by
//! dragging); both use the same geometry as the drawing.
//! It draws pictures only: no hit regions (the card around a chart owns the tap), no clock, no scrolling.
//!
//! The arithmetic that is not drawing ([`nice_ticks`], [`clock_label`], [`thin`]) is public so a test or another widget reads one rule.

use crate::canvas::{fit, Canvas, TextStyle};
use crate::dash::{tone_for, Body, DashTone, Line, Step, Unit, Visual};
use crate::chatview::wrap;
use crate::geom::{Color, Rect};
use crate::path::Seg;
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::{Line as Rule, Radius, Space};
use crate::widgets::series_color;

/// How many value-axis ticks the chart aims at.
const TICKS: usize = 4;
/// The fraction of an area's colour under its line (out of 255).
const AREA_ALPHA: u8 = 70;
/// The most legend rows under a chart.
const LEGEND_ROWS: usize = 3;
/// How many text sizes tall a gauge's bar is.
const GAUGE_BAR_EM: f32 = 1.0;

/// Round tick values from `lo` to `hi` (about `target` of them, steps of 1, 2, 5 times a power of ten); `[lo, hi]` when the range is empty.
pub fn nice_ticks(lo: f64, hi: f64, target: usize) -> Vec<f64> {
    if !(lo.is_finite() && hi.is_finite()) || hi <= lo || target < 2 {
        return vec![lo, hi];
    }
    let raw = (hi - lo) / (target as f64 - 1.0);
    let mag = 10f64.powf(raw.log10().floor());
    let f = raw / mag;
    let step = mag * if f <= 1.0 { 1.0 } else if f <= 2.0 { 2.0 } else if f <= 5.0 { 5.0 } else { 10.0 };
    let mut v = (lo / step).floor() * step;
    let mut out = Vec::new();
    while v <= hi + step * 0.5 && out.len() < 3 * target {
        out.push(v);
        v += step;
    }
    out
}

/// `HH:MM` (UTC) of a time in milliseconds since the epoch; the port gives the app no zone, so a chart's time axis is in UTC.
pub fn clock_label(ms: i64) -> String {
    clock_label_in(ms, 0)
}

/// F-SDK-2107: `HH:MM` of a time in a zone: `offset_min` minutes east of UTC (kept under a day either way). `clock_label` is this with 0.
pub fn clock_label_in(ms: i64, offset_min: i32) -> String {
    let secs = ms.div_euclid(1000) + i64::from(offset_min.clamp(-1439, 1439)) * 60;
    let day = secs.rem_euclid(86_400);
    format!("{:02}:{:02}", day / 3600, (day % 3600) / 60)
}

/// At most `max` points of `points`, evenly picked, first and last kept.
pub fn thin(points: &[(i64, f64)], max: usize) -> Vec<(i64, f64)> {
    if points.len() <= max || max < 2 {
        return points.to_vec();
    }
    (0..max).map(|i| points[i * (points.len() - 1) / (max - 1)]).collect()
}

fn alpha(mut c: [u8; 4], a: u8) -> [u8; 4] {
    c[3] = a;
    c
}

/// The colour of a tone in the Look.
pub fn tone_color(th: &Theme, t: DashTone) -> Color {
    match t {
        DashTone::Ok => th.ok,
        DashTone::Warn => th.amber,
        DashTone::Err => th.err,
        DashTone::Accent => th.accent,
    }
}

/// Draw one panel body into `r` (nothing is drawn outside it).
pub fn draw(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, visual: Visual, unit: Unit, body: &Body) {
    draw_with(c, th, m, r, visual, unit, body, &[]);
}

/// Draw one panel body with thresholds: a stat, a gauge and every bar take the colour of the step their value is in.
#[allow(clippy::too_many_arguments)]
pub fn draw_with(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, visual: Visual, unit: Unit, body: &Body, steps: &[Step]) {
    draw_in(c, th, m, r, visual, unit, body, steps, 0);
}

/// F-SDK-2107: [`draw_with`] with the time axis in a zone (`offset_min` minutes east of UTC).
#[allow(clippy::too_many_arguments)]
pub fn draw_in(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, visual: Visual, unit: Unit, body: &Body, steps: &[Step], zone: i32) {
    c.clipped(r, &mut |c| match body {
        Body::Lines(lines) => match visual {
            Visual::StackedBar => stacked_chart(c, th, m, r, unit, lines, zone),
            Visual::Heatmap => heatmap_chart(c, th, m, r, unit, lines),
            _ => lines_chart(c, th, m, r, matches!(visual, Visual::Area), unit, lines, zone),
        },
        Body::Bars(bars) => match visual {
            Visual::Pie | Visual::Donut => pie_chart(c, th, m, r, unit, bars, visual == Visual::Donut),
            _ => bars_chart(c, th, m, r, unit, bars, steps),
        },
        Body::Stat { value, caption } => stat(c, th, m, r, unit, *value, caption, tone_for(steps, *value)),
        Body::Gauge { value, min, max } => gauge(c, th, m, r, unit, *value, *min, *max, tone_for(steps, *value)),
        Body::Table { columns, rows } => table(c, th, m, r, columns, rows),
        Body::Text(t) => {
            let size = m.size(TypeRole::Body);
            let mut y = r.y;
            for row in wrap(c, size, TextStyle::Regular, t, r.w) {
                if y + size > r.bottom() {
                    break;
                }
                c.text(r.x, y, size, th.text, &row, TextStyle::Regular);
                y += m.leading(size);
            }
        }
        Body::Empty => {
            let size = m.size(TypeRole::Small);
            c.text(r.x, r.y, size, th.dim, "No data in this time range.", TextStyle::Regular);
        }
    });
}

/// How a line chart is laid out in `r`: the plot rectangle and the time and value spans of its two axes. The drawing, [`tip_at`] and [`time_at`] all use this.
struct Plot {
    plot: Rect,
    t0: i64,
    t1: i64,
    lo: f64,
    hi: f64,
    /// The span of the right axis (the series that ask for it), none when no series does.
    right: Option<(f64, f64)>,
    ticks: Vec<f64>,
    labels: Vec<String>,
    right_ticks: Vec<f64>,
    right_labels: Vec<String>,
    label_w: f32,
    right_w: f32,
    legend_h: f32,
    pts: Vec<Vec<(i64, f64)>>,
}

fn plot_of(c: &mut dyn Canvas, m: &Metrics, r: Rect, area: bool, unit: Unit, lines: &[Line]) -> Option<Plot> {
    let small = m.size(TypeRole::Caption);
    let pts: Vec<Vec<(i64, f64)>> = lines.iter().map(|l| thin(&l.points, crate::dash::MAX_POINTS.min(r.w.max(2.0) as usize))).collect();
    let all = || pts.iter().flatten();
    let (t0, t1) = (all().map(|p| p.0).min()?, all().map(|p| p.0).max()?);
    let span = |right: bool| {
        let v = || pts.iter().zip(lines).filter(move |(_, l)| l.right == right).flat_map(|(p, _)| p.iter().map(|q| q.1));
        let (mut lo, hi) = (v().fold(f64::INFINITY, f64::min), v().fold(f64::NEG_INFINITY, f64::max));
        if !lo.is_finite() {
            return None;
        }
        if area || lo > 0.0 && lo < hi * 0.5 {
            lo = lo.min(0.0);
        }
        let ticks = nice_ticks(lo, hi, TICKS);
        Some((ticks.first().copied().unwrap_or(lo), ticks.last().copied().unwrap_or(hi), ticks))
    };
    let (lo, hi, ticks) = span(false).or_else(|| span(true))?;
    let right = if lines.iter().any(|l| !l.right) { span(true) } else { None };
    let (right_ticks, right_span) = match right {
        Some((a, b, t)) => (t, Some((a, b))),
        None => (Vec::new(), None),
    };
    let labels: Vec<String> = ticks.iter().map(|t| unit.format(*t)).collect();
    let right_labels: Vec<String> = right_ticks.iter().map(|t| unit.format(*t)).collect();
    let label_w = labels.iter().map(|l| c.measure(small, l, TextStyle::Regular)).fold(0.0, f32::max);
    let right_w = right_labels.iter().map(|l| c.measure(small, l, TextStyle::Regular)).fold(0.0, f32::max);
    let lead = m.leading(small);
    let legend_h = if lines.len() > 1 { lines.len().min(LEGEND_ROWS) as f32 * lead } else { 0.0 };
    let right_room = if right_span.is_some() { right_w + m.gap(Space::Sm) } else { 0.0 };
    let plot = Rect::new(r.x + label_w + m.gap(Space::Sm), r.y + small / 2.0, (r.w - label_w - m.gap(Space::Sm) - right_room).max(1.0), (r.h - small / 2.0 - lead - legend_h - m.gap(Space::Xs)).max(1.0));
    Some(Plot { plot, t0, t1, lo, hi, right: right_span, ticks, labels, right_ticks, right_labels, label_w, right_w, legend_h, pts })
}

/// What is under the point `(x, y)` of a chart drawn into `r`, in words (the hover tooltip): the time and every series' value for a line, an area or stacked bars;
/// the name and value of a bar; the slice of a pie; the cell of a heatmap. None when the point is outside the picture or there is nothing to say.
#[allow(clippy::too_many_arguments)]
pub fn tip_at(c: &mut dyn Canvas, m: &Metrics, r: Rect, visual: Visual, unit: Unit, body: &Body, x: f32, y: f32) -> Option<String> {
    tip_in(c, m, r, visual, unit, body, x, y, 0)
}

/// F-SDK-2107: [`tip_at`] with the time in a zone.
#[allow(clippy::too_many_arguments)]
pub fn tip_in(c: &mut dyn Canvas, m: &Metrics, r: Rect, visual: Visual, unit: Unit, body: &Body, x: f32, y: f32, zone: i32) -> Option<String> {
    if !r.contains(x, y) {
        return None;
    }
    match body {
        Body::Lines(lines) if matches!(visual, Visual::Line | Visual::Area | Visual::StackedBar) => {
            let p = plot_of(c, m, r, matches!(visual, Visual::Area), unit, lines)?;
            if !p.plot.contains(x, y) {
                return None;
            }
            let t = p.t0 + (((x - p.plot.x) / p.plot.w) as f64 * (p.t1 - p.t0).max(1) as f64) as i64;
            let mut parts = vec![clock_label_in(t, zone)];
            for (l, pts) in lines.iter().zip(&p.pts) {
                let near = pts.iter().min_by_key(|q| (q.0 - t).abs())?;
                parts.push(format!("{} {}", l.name, unit.format(near.1)));
            }
            Some(parts.join(" · "))
        }
        Body::Lines(lines) if visual == Visual::Heatmap => {
            let (cols, rows) = heat_grid(r, lines, c, m);
            let cell_w = r.w / cols.max(1) as f32;
            let row_h = heat_row_h(m);
            let (ri, ci) = (((y - r.y) / row_h) as usize, (((x - heat_left(c, m, lines, r)) / cell_w).max(0.0)) as usize);
            let l = lines.get(ri).filter(|_| ri < rows)?;
            let v = l.points.get(ci * l.points.len().max(1) / cols.max(1)).map(|q| q.1)?;
            Some(format!("{} · {}", l.name, unit.format(v)))
        }
        Body::Bars(bars) if visual == Visual::Pie || visual == Visual::Donut => {
            let total: f64 = bars.iter().map(|b| b.1.max(0.0)).sum();
            let g = pie_geom(r, m);
            let (dx, dy) = (x - g.0, y - g.1);
            if total <= 0.0 || (dx * dx + dy * dy).sqrt() > g.2 {
                return None;
            }
            let mut ang = dy.atan2(dx) + std::f32::consts::FRAC_PI_2;
            if ang < 0.0 {
                ang += std::f32::consts::TAU;
            }
            let mut acc = 0.0f64;
            for (n, v) in bars {
                acc += v.max(0.0);
                if (acc / total) as f32 * std::f32::consts::TAU >= ang {
                    return Some(format!("{} · {} ({}%)", n, unit.format(*v), (v.max(0.0) / total * 100.0).round() as i64));
                }
            }
            None
        }
        Body::Bars(bars) => {
            let size = m.size(TypeRole::Small);
            let row_h = m.leading(size) + m.gap(Space::Xs);
            let i = ((y - r.y) / row_h) as usize;
            bars.get(i).map(|(n, v)| format!("{} · {}", n, unit.format(*v)))
        }
        _ => None,
    }
}

/// The time (milliseconds since the epoch) at the horizontal point `x` of a line, area or stacked chart drawn into `r`; none outside the plot or for another kind.
pub fn time_at(c: &mut dyn Canvas, m: &Metrics, r: Rect, visual: Visual, unit: Unit, body: &Body, x: f32) -> Option<i64> {
    let Body::Lines(lines) = body else { return None };
    if !matches!(visual, Visual::Line | Visual::Area | Visual::StackedBar) {
        return None;
    }
    let p = plot_of(c, m, r, matches!(visual, Visual::Area), unit, lines)?;
    if x < p.plot.x || x > p.plot.right() {
        return None;
    }
    Some(p.t0 + (((x - p.plot.x) / p.plot.w) as f64 * (p.t1 - p.t0).max(1) as f64) as i64)
}

/// The rectangle of the plot of a line chart in `r` (the part a drag over it zooms), none when the chart has no line to plot.
pub fn plot_rect(c: &mut dyn Canvas, m: &Metrics, r: Rect, visual: Visual, unit: Unit, body: &Body) -> Option<Rect> {
    let Body::Lines(lines) = body else { return None };
    if !matches!(visual, Visual::Line | Visual::Area | Visual::StackedBar) {
        return None;
    }
    plot_of(c, m, r, matches!(visual, Visual::Area), unit, lines).map(|p| p.plot)
}

#[allow(clippy::too_many_arguments)]
fn lines_chart(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, area: bool, unit: Unit, lines: &[Line], zone: i32) {
    let small = m.size(TypeRole::Caption);
    let Some(p) = plot_of(c, m, r, area, unit, lines) else {
        c.text(r.x, r.y, m.size(TypeRole::Small), th.dim, "No data in this time range.", TextStyle::Regular);
        return;
    };
    let plot = p.plot;
    let lead = m.leading(small);
    let span_t = (p.t1 - p.t0).max(1) as f64;
    let x_of = |t: i64| plot.x + ((t - p.t0) as f64 / span_t) as f32 * plot.w;
    let y_of = |v: f64, right: bool| {
        let (lo, hi) = if right { p.right.unwrap_or((p.lo, p.hi)) } else { (p.lo, p.hi) };
        plot.bottom() - ((v - lo) / (hi - lo).max(f64::EPSILON)) as f32 * plot.h
    };
    let hair = m.line(Rule::Hair);
    for (t, l) in p.ticks.iter().zip(&p.labels) {
        let y = y_of(*t, false);
        c.line(plot.x, y, plot.right(), y, hair, th.border);
        c.text(r.x, y - small / 2.0, small, th.dim, l, TextStyle::Regular);
    }
    if let Some((rlo, rhi)) = p.right {
        for (t, l) in p.right_ticks.iter().zip(&p.right_labels) {
            let y = plot.bottom() - ((t - rlo) / (rhi - rlo).max(f64::EPSILON)) as f32 * plot.h;
            c.text(plot.right() + m.gap(Space::Sm), y - small / 2.0, small, th.dim, l, TextStyle::Regular);
        }
    }
    // the time axis: first, middle and last
    let ax_y = plot.bottom() + m.gap(Space::Xs);
    for (i, t) in [p.t0, p.t0 + (p.t1 - p.t0) / 2, p.t1].into_iter().enumerate() {
        let s = clock_label_in(t, zone);
        let w = c.measure(small, &s, TextStyle::Regular);
        let x = match i {
            0 => plot.x,
            1 => plot.x + (plot.w - w) / 2.0,
            _ => plot.right() - w,
        };
        c.text(x, ax_y, small, th.dim, &s, TextStyle::Regular);
    }
    for (i, pts) in p.pts.iter().enumerate() {
        if pts.len() < 2 {
            continue;
        }
        let right = lines[i].right;
        let col = series_color(th, i);
        if area {
            let mut segs = vec![Seg::Move(x_of(pts[0].0), plot.bottom())];
            segs.extend(pts.iter().map(|q| Seg::Line(x_of(q.0), y_of(q.1, right))));
            segs.push(Seg::Line(x_of(pts[pts.len() - 1].0), plot.bottom()));
            segs.push(Seg::Close);
            c.path(Some(alpha(col, AREA_ALPHA)), None, &segs);
        }
        for w in pts.windows(2) {
            c.line(x_of(w[0].0), y_of(w[0].1, right), x_of(w[1].0), y_of(w[1].1, right), m.line(Rule::Thick), col);
        }
    }
    legend(c, th, m, r, ax_y + lead, lines);
    let _ = (p.label_w, p.right_w, p.legend_h);
}

/// The legend under a chart: a swatch and the name of each of the first few series (the right axis ones say so).
fn legend(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, top: f32, lines: &[Line]) {
    if lines.len() < 2 {
        return;
    }
    let small = m.size(TypeRole::Caption);
    let lead = m.leading(small);
    let mut y = top;
    for (i, l) in lines.iter().take(LEGEND_ROWS).enumerate() {
        let sw = small * 0.8;
        c.rrect(Rect::new(r.x, y + (lead - sw) / 2.0, sw, sw), m.radius(Radius::Sm), series_color(th, i));
        let name = if l.right { format!("{} (right axis)", l.name) } else { l.name.clone() };
        let t = fit(c, small, &name, TextStyle::Regular, (r.w - sw - m.gap(Space::Sm)).max(0.0));
        c.text(r.x + sw + m.gap(Space::Sm), y, small, th.muted, &t, TextStyle::Regular);
        y += lead;
    }
}

/// Columns for the time buckets of a stacked chart and a heatmap: at most one for every this many text sizes of width.
const BUCKET_EM: f32 = 0.6;

/// Each series cut to `n` buckets (the first point of each equal slice); every series is read at the same index so the columns line up.
fn buckets(lines: &[Line], n: usize) -> Vec<Vec<f64>> {
    lines
        .iter()
        .map(|l| {
            let len = l.points.len();
            (0..n.min(len.max(1))).map(|i| l.points.get(i * len / n.min(len.max(1))).map_or(0.0, |p| p.1)).collect()
        })
        .collect()
}

fn stacked_chart(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, unit: Unit, lines: &[Line], zone: i32) {
    let small = m.size(TypeRole::Caption);
    if lines.iter().all(|l| l.points.is_empty()) {
        c.text(r.x, r.y, m.size(TypeRole::Small), th.dim, "No data in this time range.", TextStyle::Regular);
        return;
    }
    let n = ((r.w / m.em(BUCKET_EM)) as usize).clamp(1, 120);
    let cols = buckets(lines, n);
    let count = cols.iter().map(Vec::len).max().unwrap_or(0);
    let sums: Vec<f64> = (0..count).map(|i| cols.iter().map(|c| c.get(i).copied().unwrap_or(0.0).max(0.0)).sum()).collect();
    let ticks = nice_ticks(0.0, sums.iter().copied().fold(0.0, f64::max), TICKS);
    let hi = ticks.last().copied().unwrap_or(1.0).max(f64::EPSILON);
    let labels: Vec<String> = ticks.iter().map(|t| unit.format(*t)).collect();
    let label_w = labels.iter().map(|l| c.measure(small, l, TextStyle::Regular)).fold(0.0, f32::max);
    let lead = m.leading(small);
    let legend_h = if lines.len() > 1 { lines.len().min(LEGEND_ROWS) as f32 * lead } else { 0.0 };
    let plot = Rect::new(r.x + label_w + m.gap(Space::Sm), r.y + small / 2.0, (r.w - label_w - m.gap(Space::Sm)).max(1.0), (r.h - small / 2.0 - lead - legend_h - m.gap(Space::Xs)).max(1.0));
    for (t, l) in ticks.iter().zip(&labels) {
        let y = plot.bottom() - (*t / hi) as f32 * plot.h;
        c.line(plot.x, y, plot.right(), y, m.line(Rule::Hair), th.border);
        c.text(r.x, y - small / 2.0, small, th.dim, l, TextStyle::Regular);
    }
    let w = plot.w / count.max(1) as f32;
    for i in 0..count {
        let mut y = plot.bottom();
        for (k, col) in cols.iter().enumerate() {
            let v = col.get(i).copied().unwrap_or(0.0).max(0.0);
            let h = (v / hi) as f32 * plot.h;
            if h > 0.0 {
                c.rect(Rect::new(plot.x + i as f32 * w, y - h, (w - m.line(Rule::Hair)).max(1.0), h), series_color(th, k));
                y -= h;
            }
        }
    }
    let (t0, t1) = lines.iter().flat_map(|l| l.points.iter().map(|p| p.0)).fold((i64::MAX, i64::MIN), |a, t| (a.0.min(t), a.1.max(t)));
    let ax_y = plot.bottom() + m.gap(Space::Xs);
    c.text(plot.x, ax_y, small, th.dim, &clock_label_in(t0, zone), TextStyle::Regular);
    let end = clock_label_in(t1, zone);
    let ew = c.measure(small, &end, TextStyle::Regular);
    c.text(plot.right() - ew, ax_y, small, th.dim, &end, TextStyle::Regular);
    legend(c, th, m, r, ax_y + lead, lines);
}

/// The height of a heatmap row.
fn heat_row_h(m: &Metrics) -> f32 {
    m.leading(m.size(TypeRole::Caption)) + m.gap(Space::Xs)
}

fn heat_left(c: &mut dyn Canvas, m: &Metrics, lines: &[Line], r: Rect) -> f32 {
    let small = m.size(TypeRole::Caption);
    r.x + lines.iter().map(|l| c.measure(small, &l.name, TextStyle::Regular)).fold(0.0, f32::max).min(r.w * 0.4) + m.gap(Space::Sm)
}

/// How many columns and rows a heatmap in `r` shows.
fn heat_grid(r: Rect, lines: &[Line], c: &mut dyn Canvas, m: &Metrics) -> (usize, usize) {
    let left = heat_left(c, m, lines, r);
    let cols = (((r.right() - left) / m.em(BUCKET_EM)) as usize).clamp(1, 120);
    let rows = ((r.h / heat_row_h(m)) as usize).min(lines.len());
    (cols, rows)
}

fn heatmap_chart(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, unit: Unit, lines: &[Line]) {
    let small = m.size(TypeRole::Caption);
    if lines.iter().all(|l| l.points.is_empty()) {
        c.text(r.x, r.y, m.size(TypeRole::Small), th.dim, "No data in this time range.", TextStyle::Regular);
        return;
    }
    let left = heat_left(c, m, lines, r);
    let (n, rows) = heat_grid(r, lines, c, m);
    let cols = buckets(lines, n);
    let all = || cols.iter().flatten().copied();
    let (lo, hi) = (all().fold(f64::INFINITY, f64::min), all().fold(f64::NEG_INFINITY, f64::max));
    let span = (hi - lo).max(f64::EPSILON);
    let w = (r.right() - left) / n.max(1) as f32;
    let row_h = heat_row_h(m);
    for (ri, (l, vals)) in lines.iter().zip(&cols).take(rows).enumerate() {
        let y = r.y + ri as f32 * row_h;
        let name = fit(c, small, &l.name, TextStyle::Regular, left - r.x - m.gap(Space::Sm));
        c.text(r.x, y, small, th.muted, &name, TextStyle::Regular);
        for (ci, v) in vals.iter().enumerate() {
            let f = ((v - lo) / span).clamp(0.0, 1.0) as f32;
            let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * f) as u8;
            let col = [mix(th.well[0], th.accent[0]), mix(th.well[1], th.accent[1]), mix(th.well[2], th.accent[2]), 255];
            c.rect(Rect::new(left + ci as f32 * w, y, (w - m.line(Rule::Hair)).max(1.0), row_h - m.line(Rule::Hair)), col);
        }
    }
    let note = format!("{} to {}", unit.format(lo), unit.format(hi));
    if r.h > rows as f32 * row_h + small {
        c.text(left, r.y + rows as f32 * row_h, small, th.dim, &note, TextStyle::Regular);
    }
}

/// The centre and the radius of a pie in `r`: the pie takes the left part of a wide chart and the top of a tall one, the legend the rest.
fn pie_geom(r: Rect, m: &Metrics) -> (f32, f32, f32) {
    let wide = r.w >= r.h * 1.4;
    let side = if wide { r.h.min(r.w * 0.5) } else { r.w.min(r.h - m.leading(m.size(TypeRole::Small)) * 3.0).max(r.h * 0.4) };
    let rad = (side / 2.0).max(1.0);
    (r.x + rad, r.y + rad, rad)
}

fn pie_chart(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, unit: Unit, bars: &[(String, f64)], donut: bool) {
    let size = m.size(TypeRole::Small);
    let total: f64 = bars.iter().map(|b| b.1.max(0.0)).sum();
    if bars.is_empty() || total <= 0.0 {
        c.text(r.x, r.y, size, th.dim, "No data in this time range.", TextStyle::Regular);
        return;
    }
    let (cx, cy, rad) = pie_geom(r, m);
    let hole = if donut { rad * 0.55 } else { 0.0 };
    let mut from = -std::f32::consts::FRAC_PI_2;
    for (i, (_, v)) in bars.iter().enumerate() {
        let sweep = (v.max(0.0) / total) as f32 * std::f32::consts::TAU;
        if sweep <= 0.0 {
            continue;
        }
        let steps = ((sweep / std::f32::consts::TAU * 64.0).ceil() as usize).max(2);
        let at = |a: f32, rr: f32| (cx + rr * a.cos(), cy + rr * a.sin());
        let mut segs = Vec::new();
        let (x0, y0) = at(from, rad);
        segs.push(Seg::Move(x0, y0));
        for k in 1..=steps {
            let (x, y) = at(from + sweep * k as f32 / steps as f32, rad);
            segs.push(Seg::Line(x, y));
        }
        if donut {
            for k in (0..=steps).rev() {
                let (x, y) = at(from + sweep * k as f32 / steps as f32, hole);
                segs.push(Seg::Line(x, y));
            }
        } else {
            segs.push(Seg::Line(cx, cy));
        }
        segs.push(Seg::Close);
        c.path(Some(series_color(th, i)), Some((th.card, m.line(Rule::Hair))), &segs);
        from += sweep;
    }
    // the legend: beside a wide chart, under a tall one
    let wide = r.w >= r.h * 1.4;
    let lead = m.leading(size);
    let (x, mut y, w) = if wide { (r.x + rad * 2.0 + m.gap(Space::Md), r.y, r.w - rad * 2.0 - m.gap(Space::Md)) } else { (r.x, r.y + rad * 2.0 + m.gap(Space::Sm), r.w) };
    let sw = size * 0.8;
    for (i, (n, v)) in bars.iter().enumerate() {
        if y + lead > r.bottom() {
            break;
        }
        c.rrect(Rect::new(x, y + (lead - sw) / 2.0, sw, sw), m.radius(Radius::Sm), series_color(th, i));
        let t = fit(c, size, &format!("{n} {} ({}%)", unit.format(*v), (v.max(0.0) / total * 100.0).round() as i64), TextStyle::Regular, (w - sw - m.gap(Space::Sm)).max(0.0));
        c.text(x + sw + m.gap(Space::Sm), y, size, th.text, &t, TextStyle::Regular);
        y += lead;
    }
}

fn bars_chart(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, unit: Unit, bars: &[(String, f64)], steps: &[Step]) {
    let size = m.size(TypeRole::Small);
    if bars.is_empty() {
        c.text(r.x, r.y, size, th.dim, "No data in this time range.", TextStyle::Regular);
        return;
    }
    let label_w = bars.iter().map(|b| c.measure(size, &b.0, TextStyle::Regular)).fold(0.0, f32::max).min(r.w * 0.4);
    let val_w = bars.iter().map(|b| c.measure(size, &unit.format(b.1), TextStyle::Regular)).fold(0.0, f32::max);
    let max = bars.iter().map(|b| b.1).fold(0.0f64, f64::max).max(f64::EPSILON);
    let row_h = m.leading(size) + m.gap(Space::Xs);
    let track = Rect::new(r.x + label_w + m.gap(Space::Sm), 0.0, (r.w - label_w - val_w - 2.0 * m.gap(Space::Sm)).max(1.0), size);
    let mut y = r.y;
    for (i, (name, v)) in bars.iter().enumerate() {
        if y + size > r.bottom() {
            break;
        }
        let n = fit(c, size, name, TextStyle::Regular, label_w);
        c.text(r.x, y, size, th.muted, &n, TextStyle::Regular);
        let w = ((v.max(0.0) / max) as f32 * track.w).max(m.line(Rule::Normal));
        let col = tone_for(steps, *v).map_or_else(|| series_color(th, i), |t| tone_color(th, t));
        c.rrect(Rect::new(track.x, y, w, track.h), m.radius(Radius::Sm), col);
        c.text(track.x + track.w + m.gap(Space::Sm), y, size, th.text, &unit.format(*v), TextStyle::Regular);
        y += row_h;
    }
}

#[allow(clippy::too_many_arguments)]
fn stat(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, unit: Unit, value: f64, caption: &str, tone: Option<DashTone>) {
    let big = m.size(TypeRole::Display);
    let text = fit(c, big, &unit.format(value), TextStyle::Bold, r.w);
    let w = c.measure(big, &text, TextStyle::Bold);
    let small = m.size(TypeRole::Small);
    let total = big + if caption.is_empty() { 0.0 } else { small + m.gap(Space::Xs) };
    let y = r.y + ((r.h - total) / 2.0).max(0.0);
    c.text(r.x + (r.w - w) / 2.0, y, big, tone.map_or(th.accent, |t| tone_color(th, t)), &text, TextStyle::Bold);
    if !caption.is_empty() {
        let cap = fit(c, small, caption, TextStyle::Regular, r.w);
        let cw = c.measure(small, &cap, TextStyle::Regular);
        c.text(r.x + (r.w - cw) / 2.0, y + big + m.gap(Space::Xs), small, th.muted, &cap, TextStyle::Regular);
    }
}

#[allow(clippy::too_many_arguments)]
fn gauge(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, unit: Unit, value: f64, min: f64, max: f64, tone: Option<DashTone>) {
    let big = m.size(TypeRole::Large);
    let frac = if max > min { ((value - min) / (max - min)).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let text = unit.format(value);
    let w = c.measure(big, &text, TextStyle::Bold);
    let bar_h = m.size(TypeRole::Body) * GAUGE_BAR_EM;
    let y = r.y + ((r.h - big - bar_h - m.gap(Space::Sm)) / 2.0).max(0.0);
    c.text(r.x + (r.w - w) / 2.0, y, big, th.text, &text, TextStyle::Bold);
    let bar = Rect::new(r.x, y + big + m.gap(Space::Sm), r.w, bar_h);
    c.rrect(bar, m.radius(Radius::Sm), th.well);
    let col = tone.map_or_else(|| if frac > 0.9 { th.err } else if frac > 0.75 { th.amber } else { th.ok }, |t| tone_color(th, t));
    c.rrect(Rect::new(bar.x, bar.y, (bar.w * frac).max(0.0), bar.h), m.radius(Radius::Sm), col);
}

fn table(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, columns: &[String], rows: &[Vec<String>]) {
    let size = m.size(TypeRole::Small);
    if columns.is_empty() {
        return;
    }
    let col_w = r.w / columns.len() as f32;
    let row_h = m.leading(size) + m.gap(Space::Xs);
    let mut y = r.y;
    for (i, h) in columns.iter().enumerate() {
        let t = fit(c, size, h, TextStyle::Bold, col_w - m.gap(Space::Sm));
        c.text(r.x + i as f32 * col_w, y, size, th.muted, &t, TextStyle::Bold);
    }
    y += row_h;
    c.line(r.x, y - m.gap(Space::Xs) / 2.0, r.right(), y - m.gap(Space::Xs) / 2.0, m.line(Rule::Hair), th.border);
    for row in rows {
        if y + size > r.bottom() {
            break;
        }
        for (i, cell) in row.iter().take(columns.len()).enumerate() {
            let t = fit(c, size, cell, TextStyle::Regular, col_w - m.gap(Space::Sm));
            c.text(r.x + i as f32 * col_w, y, size, th.text, &t, TextStyle::Regular);
        }
        y += row_h;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_are_round_and_cover_the_range() {
        let t = nice_ticks(0.0, 97.0, 4);
        assert_eq!(t, vec![0.0, 50.0, 100.0]);
        let t = nice_ticks(3.0, 3.0, 4);
        assert_eq!(t, vec![3.0, 3.0]);
        assert!(nice_ticks(0.0, 1.0, 4).windows(2).all(|w| w[1] > w[0]));
    }

    #[test]
    fn the_clock_label_is_utc() {
        assert_eq!(clock_label(0), "00:00");
        assert_eq!(clock_label(13 * 3600_000 + 5 * 60_000), "13:05");
    }

    #[test]
    fn thinning_keeps_the_ends_and_the_order() {
        let p: Vec<(i64, f64)> = (0..100).map(|i| (i, i as f64)).collect();
        let t = thin(&p, 10);
        assert_eq!((t.len(), t[0], t[9]), (10, (0, 0.0), (99, 99.0)));
        assert_eq!(thin(&p[..5], 10).len(), 5);
    }

    // ---- the pictures of F-SDK-1242: stacked bars, pie, donut, heatmap, thresholds, the second axis, the tooltip and the time under a point

    use crate::list::{DisplayList, ListCanvas, Op};
    use crate::look::Look;

    fn two_lines() -> Body {
        Body::Lines(vec![
            Line { name: "user".into(), points: (0..30).map(|i| (1_700_000_000_000 + i * 60_000, 10.0 + (i % 5) as f64)).collect(), right: false },
            Line { name: "system".into(), points: (0..30).map(|i| (1_700_000_000_000 + i * 60_000, 4.0 + (i % 3) as f64)).collect(), right: false },
        ])
    }

    fn slices() -> Body {
        Body::Bars(vec![("one".into(), 50.0), ("two".into(), 30.0), ("three".into(), 20.0)])
    }

    fn drawn(visual: Visual, unit: Unit, body: &Body, steps: &[Step]) -> DisplayList {
        let th = Look::default().theme;
        let m = Metrics::new(400.0, 260.0, 1.0, 1.0, false);
        let mut c = ListCanvas::new(400.0, 260.0);
        draw_with(&mut c, &th, &m, Rect::new(0.0, 0.0, 400.0, 260.0), visual, unit, body, steps);
        c.finish()
    }

    fn paths(l: &DisplayList) -> usize {
        l.ops.iter().filter(|o| matches!(o, Op::Path { .. })).count()
    }

    fn rects(l: &DisplayList) -> usize {
        l.ops.iter().filter(|o| matches!(o, Op::Rect(..))).count()
    }

    /// Every kind of picture over every kind of body at three sizes and a corner that is not the origin: what is not under a clip stays inside the rectangle, and nothing panics
    /// (a value that is not a number, an empty body and a body of the wrong kind for the picture included). The test of F-SDK-1240's "clipped to its rectangle".
    #[test]
    fn every_picture_over_every_body_stays_inside_its_rectangle_or_under_a_clip_at_three_sizes() {
        let th = Look::default().theme;
        let nan_lines = Body::Lines(vec![Line { name: "x".into(), points: vec![(1000, f64::NAN), (2000, 5.0), (3000, f64::INFINITY), (4000, -3.0)], right: true }]);
        let bodies = [
            two_lines(),
            slices(),
            nan_lines,
            Body::Stat { value: 12.5, caption: "a long caption that has to be cut to the width it gets".into() },
            Body::Gauge { value: 40.0, min: 0.0, max: 100.0 },
            Body::Gauge { value: f64::NAN, min: 0.0, max: 0.0 },
            Body::Table { columns: vec!["Name".into(), "Value".into()], rows: vec![vec!["alpha".into(), "1".into()], vec!["beta".into(), "2".into()]] },
            Body::Text("some words that wrap inside the rectangle and never leave it ".repeat(6)),
            Body::Lines(vec![]),
            Body::Empty,
        ];
        for (w, h) in [(160.0f32, 100.0f32), (400.0, 260.0), (900.0, 500.0)] {
            let m = Metrics::new(w + 40.0, h + 60.0, 1.0, 1.0, false);
            let r = Rect::new(20.0, 30.0, w, h);
            for visual in Visual::ALL {
                for body in &bodies {
                    let mut c = ListCanvas::new(w + 40.0, h + 60.0);
                    draw_with(&mut c, &th, &m, r, visual, Unit::Percent, body, &[Step { value: 50.0, tone: DashTone::Warn }]);
                    let l = c.finish();
                    let mut clip = 0i32;
                    let inside = |x: f32, y: f32| x >= r.x - 1.0 && y >= r.y - 1.0 && x <= r.x + r.w + 1.0 && y <= r.y + r.h + 1.0;
                    for o in &l.ops {
                        match o {
                            Op::PushClip(_) => clip += 1,
                            Op::PopClip => clip -= 1,
                            Op::Rect(q, _) | Op::RoundRect(q, _, _) if clip == 0 => assert!(inside(q.x, q.y) && inside(q.x + q.w, q.y + q.h), "{visual:?} {w}x{h}: {q:?} outside {r:?}"),
                            Op::Text { x, y, .. } if clip == 0 => assert!(inside(*x, *y), "{visual:?} {w}x{h}: text at {x},{y} outside {r:?}"),
                            _ => {}
                        }
                    }
                    assert_eq!(clip, 0, "{visual:?}: every clip is closed");
                }
            }
        }
    }

    /// The tooltip and the time under a point are None on bodies that have no such point, and `plot_rect` is inside the chart's rectangle for the pictures that have a plot.
    #[test]
    fn a_picture_with_no_plot_has_no_tooltip_and_the_plot_of_a_line_chart_is_inside_the_chart() {
        let th = Look::default().theme;
        let _ = th;
        let m = Metrics::new(440.0, 300.0, 1.0, 1.0, false);
        let r = Rect::new(10.0, 10.0, 400.0, 260.0);
        let mut c = ListCanvas::new(440.0, 300.0);
        assert!(tip_at(&mut c, &m, r, Visual::Text, Unit::None, &Body::Text("words".into()), 50.0, 50.0).is_none());
        assert!(time_at(&mut c, &m, r, Visual::Gauge, Unit::None, &Body::Gauge { value: 1.0, min: 0.0, max: 2.0 }, 50.0).is_none());
        let plot = plot_rect(&mut c, &m, r, Visual::Line, Unit::Percent, &two_lines()).expect("a line chart has a plot");
        assert!(plot.x >= r.x && plot.y >= r.y && plot.x + plot.w <= r.x + r.w + 0.5 && plot.y + plot.h <= r.y + r.h + 0.5, "{plot:?} in {r:?}");
        let t0 = time_at(&mut c, &m, r, Visual::Line, Unit::Percent, &two_lines(), plot.x).expect("a time at the left edge");
        let t1 = time_at(&mut c, &m, r, Visual::Line, Unit::Percent, &two_lines(), plot.x + plot.w).expect("a time at the right edge");
        assert!(t0 < t1, "{t0} {t1}");
    }

    #[test]
    fn a_pie_has_a_slice_for_each_value_and_a_donut_the_same_with_a_hole_and_both_have_a_legend_with_percent() {
        let pie = drawn(Visual::Pie, Unit::None, &slices(), &[]);
        let donut = drawn(Visual::Donut, Unit::None, &slices(), &[]);
        assert_eq!((paths(&pie), paths(&donut)), (3, 3));
        let texts = pie.texts();
        assert!(texts.iter().any(|t| t.contains("one 50 (50%)")) && texts.iter().any(|t| t.contains("three 20 (20%)")), "{texts:?}");
        assert_ne!(format!("{pie:?}"), format!("{donut:?}"), "the donut has a hole");
        let empty = drawn(Visual::Pie, Unit::None, &Body::Bars(vec![("z".into(), 0.0)]), &[]);
        assert!(empty.texts().iter().any(|t| t.contains("No data")) && paths(&empty) == 0);
    }

    #[test]
    fn stacked_bars_stand_one_on_another_and_a_heatmap_colours_cells_by_value() {
        let stacked = drawn(Visual::StackedBar, Unit::Percent, &two_lines(), &[]);
        assert!(rects(&stacked) >= 30, "a column for each time bucket: {}", rects(&stacked));
        assert!(stacked.texts().iter().any(|t| t.ends_with('%')), "the axis speaks in the unit");
        let heat = drawn(Visual::Heatmap, Unit::None, &two_lines(), &[]);
        let colours: std::collections::BTreeSet<[u8; 4]> = heat.ops.iter().filter_map(|o| if let Op::Rect(_, c) = o { Some(*c) } else { None }).collect();
        assert!(colours.len() > 3, "cells of different values have different colours: {}", colours.len());
        assert!(heat.texts().iter().any(|t| *t == "user") && heat.texts().iter().any(|t| t.contains(" to ")), "{:?}", heat.texts());
        assert!(drawn(Visual::StackedBar, Unit::None, &Body::Lines(vec![]), &[]).texts().iter().any(|t| t.contains("No data")));
    }

    #[test]
    fn thresholds_colour_a_stat_a_gauge_and_each_bar_by_the_step_the_value_is_in() {
        let th = Look::default().theme;
        let steps = [Step { value: 50.0, tone: DashTone::Warn }, Step { value: 90.0, tone: DashTone::Err }];
        let colour_of = |l: &DisplayList, text: &str| l.ops.iter().find_map(|o| if let Op::Text { color, text: t, .. } = o { (t == text).then_some(*color) } else { None });
        assert_eq!(colour_of(&drawn(Visual::Stat, Unit::None, &Body::Stat { value: 95.0, caption: String::new() }, &steps), "95"), Some(th.err));
        assert_eq!(colour_of(&drawn(Visual::Stat, Unit::None, &Body::Stat { value: 60.0, caption: String::new() }, &steps), "60"), Some(th.amber));
        assert_eq!(colour_of(&drawn(Visual::Stat, Unit::None, &Body::Stat { value: 10.0, caption: String::new() }, &steps), "10"), Some(th.accent), "below every step: the plain colour");
        let g = drawn(Visual::Gauge, Unit::None, &Body::Gauge { value: 95.0, min: 0.0, max: 100.0 }, &[Step { value: 0.0, tone: DashTone::Ok }]);
        assert!(g.ops.iter().any(|o| matches!(o, Op::RoundRect(_, _, c) if *c == th.ok)), "a step that says green wins over the 90% rule");
        let bars = drawn(Visual::Bar, Unit::None, &Body::Bars(vec![("lo".into(), 10.0), ("hi".into(), 95.0)]), &steps);
        assert!(bars.ops.iter().any(|o| matches!(o, Op::RoundRect(_, _, c) if *c == th.err)), "the high bar is red");
    }

    #[test]
    fn a_series_on_the_right_axis_gets_its_own_scale_and_says_so_in_the_legend() {
        let body = Body::Lines(vec![
            Line { name: "cpu".into(), points: (0..10).map(|i| (i * 1000, i as f64)).collect(), right: false },
            Line { name: "bytes".into(), points: (0..10).map(|i| (i * 1000, 5000.0 + i as f64 * 100.0)).collect(), right: true },
        ]);
        let l = drawn(Visual::Line, Unit::None, &body, &[]);
        let t = l.texts();
        assert!(t.iter().any(|x| *x == "bytes (right axis)"), "{t:?}");
        assert!(t.iter().any(|x| x.starts_with("5") && x.len() == 4), "the right axis has its own numbers: {t:?}");
        assert!(t.iter().any(|x| *x == "0") && t.iter().any(|x| *x == "9" || *x == "10"), "{t:?}");
        let plain = drawn(Visual::Line, Unit::None, &Body::Lines(vec![Line { name: "cpu".into(), points: (0..10).map(|i| (i * 1000, i as f64)).collect(), right: false }]), &[]);
        assert!(!plain.texts().iter().any(|x| x.contains("right axis")));
    }

    #[test]
    fn a_text_panel_wraps_its_words_inside_its_rectangle() {
        let l = drawn(Visual::Text, Unit::None, &Body::Text("This is a long line of words that needs more than one row of the panel to be read in full.".into()), &[]);
        assert!(l.texts().len() >= 2, "{:?}", l.texts());
    }

    #[test]
    fn the_tooltip_says_what_is_under_the_point_and_nothing_outside_the_picture() {
        let m = Metrics::new(400.0, 260.0, 1.0, 1.0, false);
        let r = Rect::new(0.0, 0.0, 400.0, 260.0);
        let mut c = ListCanvas::new(400.0, 260.0);
        let lines = two_lines();
        let tip = tip_at(&mut c, &m, r, Visual::Line, Unit::Percent, &lines, 200.0, 100.0).unwrap();
        assert!(tip.contains(':') && tip.contains("user ") && tip.contains("system ") && tip.contains('%'), "{tip}");
        let left = tip_at(&mut c, &m, r, Visual::Line, Unit::Percent, &lines, 60.0, 100.0).unwrap();
        let right = tip_at(&mut c, &m, r, Visual::Line, Unit::Percent, &lines, 380.0, 100.0).unwrap();
        assert_ne!(left.split(' ').next(), right.split(' ').next(), "the time follows the pointer: {left} / {right}");
        assert!(tip_at(&mut c, &m, r, Visual::Line, Unit::None, &lines, 2.0, 100.0).is_none(), "over the axis labels there is nothing");
        assert!(tip_at(&mut c, &m, r, Visual::Line, Unit::None, &lines, 500.0, 5.0).is_none(), "outside the picture");
        let bars = tip_at(&mut c, &m, r, Visual::Bar, Unit::Percent, &Body::Bars(vec![("a".into(), 10.0), ("b".into(), 20.0)]), 40.0, 1.0).unwrap();
        assert_eq!(bars, "a · 10%");
        let pie = tip_at(&mut c, &m, r, Visual::Pie, Unit::None, &slices(), 60.0, 100.0);
        assert!(pie.is_some_and(|t| t.contains('%')));
        assert!(tip_at(&mut c, &m, r, Visual::Stat, Unit::None, &Body::Stat { value: 1.0, caption: String::new() }, 10.0, 10.0).is_none());
    }

    #[test]
    fn the_time_under_a_point_runs_from_the_first_to_the_last_point_and_only_a_line_chart_has_one() {
        let m = Metrics::new(400.0, 260.0, 1.0, 1.0, false);
        let r = Rect::new(0.0, 0.0, 400.0, 260.0);
        let mut c = ListCanvas::new(400.0, 260.0);
        let lines = two_lines();
        let plot = plot_rect(&mut c, &m, r, Visual::Line, Unit::None, &lines).unwrap();
        let (a, b) = (time_at(&mut c, &m, r, Visual::Line, Unit::None, &lines, plot.x).unwrap(), time_at(&mut c, &m, r, Visual::Line, Unit::None, &lines, plot.right()).unwrap());
        assert_eq!((a, b), (1_700_000_000_000, 1_700_000_000_000 + 29 * 60_000));
        let mid = time_at(&mut c, &m, r, Visual::Line, Unit::None, &lines, plot.x + plot.w / 2.0).unwrap();
        assert!(mid > a && mid < b);
        assert!(time_at(&mut c, &m, r, Visual::Line, Unit::None, &lines, plot.x - 5.0).is_none());
        assert!(time_at(&mut c, &m, r, Visual::Pie, Unit::None, &slices(), 100.0).is_none() && plot_rect(&mut c, &m, r, Visual::Bar, Unit::None, &slices()).is_none());
    }

    // ---- F-SDK-1240 at three sizes: an empty series says so (runs); every mark staying inside its rectangle (ignored: a known defect, see below)

    #[test]
    fn an_empty_series_says_no_data_at_three_sizes_for_every_series_chart() {
        for (w, hh) in [(360.0f32, 740.0f32), (800.0, 480.0), (1280.0, 720.0)] {
            let th = Look::default().theme;
            let m = Metrics::new(w, hh, 1.0, 1.0, false);
            let r = Rect::new(12.0, 12.0, w - 24.0, hh - 24.0);
            for visual in [Visual::Line, Visual::Area, Visual::StackedBar, Visual::Heatmap] {
                let mut e = ListCanvas::new(w, hh);
                draw_with(&mut e, &th, &m, r, visual, Unit::None, &Body::Lines(vec![]), &[]);
                assert!(e.finish().texts().iter().any(|t| t.contains("No data")), "{visual:?} with no series at {w}x{hh} says No data");
            }
        }
    }

    // FIXED 2026-12-02 (lane X): the plot height now leaves the half text size the plot starts below the top, so the legend ends inside. Was: KNOWN DEFECT (found 2026-12-01 by this test): the legend swatch of a line chart ends 2.7 units below the chart rectangle at 360x740 and at
    // 800x480 (a mark at y 721.1 of 728 and at y 461.1 of 468, size 9.6), so the "clipped to its rectangle" claim of F-SDK-1240 is not true
    // for the legend. It stays ignored until the legend is drawn inside the rectangle; it is not counted as a green run.
    #[test]
    fn every_kind_of_chart_draws_inside_its_rectangle_at_three_sizes() {
        let cases: Vec<(Visual, Body)> = vec![
            (Visual::Line, two_lines()),
            (Visual::Area, two_lines()),
            (Visual::Bar, slices()),
            (Visual::Stat, Body::Stat { value: 42.0, caption: "users".into() }),
            (Visual::Gauge, Body::Gauge { value: 42.0, min: 0.0, max: 100.0 }),
            (Visual::Table, Body::Table { columns: vec!["a".into(), "b".into()], rows: vec![vec!["1".into(), "2".into()]; 3] }),
            (Visual::StackedBar, two_lines()),
            (Visual::Pie, slices()),
            (Visual::Donut, slices()),
            (Visual::Heatmap, two_lines()),
            (Visual::Text, Body::Text("A line of words that wraps inside the panel because it is long enough to need more than one row.".into())),
        ];
        for (w, hh) in [(360.0f32, 740.0f32), (800.0, 480.0), (1280.0, 720.0)] {
            let th = Look::default().theme;
            let m = Metrics::new(w, hh, 1.0, 1.0, false);
            let r = Rect::new(12.0, 12.0, w - 24.0, hh - 24.0);
            let inside = |x: f32, y: f32| x >= r.x - 0.5 && y >= r.y - 0.5 && x <= r.x + r.w + 0.5 && y <= r.y + r.h + 0.5;
            for (i, (visual, body)) in cases.iter().enumerate() {
                let mut c = ListCanvas::new(w, hh);
                draw_with(&mut c, &th, &m, r, *visual, Unit::None, body, &[]);
                let l = c.finish();
                for op in &l.ops {
                    match op {
                        Op::Rect(q, _) | Op::RoundRect(q, _, _) => {
                            assert!(inside(q.x, q.y) && inside(q.x + q.w, q.y + q.h), "case {i} at {w}x{hh}: a mark {q:?} leaves {r:?}")
                        }
                        Op::Text { x, y, .. } => assert!(inside(*x, *y), "case {i} at {w}x{hh}: text at {x},{y} is outside {r:?}"),
                        _ => {}
                    }
                }
            }
        }
    }
}
