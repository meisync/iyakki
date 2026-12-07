//! Desktop widgets on the home screen (Q-HARI-WIDGETS): a column of glass cards at the right edge, drawn ONLY when the person switched them
//! on in Settings -> Desktop widgets (off by default; with both switches off this file draws and reserves nothing, so every existing frame is
//! unchanged). The card drawing (glass, analogue clock, month, today, quote rows) is ported from the sign-in scene of 1fbd65979 (the original author)
//! ; the data is not: the shell never reaches the network. The quotes come from the core as one JSON text
//! (`ServicesHandle::stock_bar_json`), and the switches are read from the person's settings file (`iyakki_shared::quotes`).
//! To remove the feature: delete this file, its `mod`, the `wid` field of `Shell`, and the two calls in `draw_launcher` and `sync_look`.

use super::*;
use iyakki_shared::quotes as q;

/// The column's width at the base scale, including the gap to the screen edge.
pub(super) const COLUMN: f32 = 300.0;
/// Narrower screens show no widgets (the icons come first).
pub(super) const MIN_WIDTH: u32 = 1000;
const RED: [u8; 4] = [255, 84, 72, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];
const GREY: [u8; 4] = [168, 172, 184, 255];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/// The cards, in the order they are drawn down the column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Card {
    Clock,
    Today,
    Calendar,
    Stocks,
}

impl Card {
    /// The height at the base scale (the stock panel's is its minimum: it takes what is left, up to [`STOCKS_MAX`]).
    fn height(self) -> f32 {
        match self {
            Card::Clock => 168.0,
            Card::Today => 108.0,
            Card::Calendar => 176.0,
            Card::Stocks => 200.0,
        }
    }
}
const STOCKS_MAX: f32 = 340.0;
const GAP: f32 = 12.0;

/// Which cards fit in `room` (base-scale height), and how tall each is. The stock bar is kept first when it is on, then the clock, today and the
/// calendar; the result is in drawing order. Pure.
pub(super) fn plan(room: f32, board: bool, bar: bool) -> Vec<(Card, f32)> {
    let mut want: Vec<Card> = Vec::new();
    if bar {
        want.push(Card::Stocks);
    }
    if board {
        want.extend([Card::Clock, Card::Today, Card::Calendar]);
    }
    let mut used = 0.0;
    let mut kept: Vec<Card> = Vec::new();
    for c in want {
        let need = c.height() + if kept.is_empty() { 0.0 } else { GAP };
        if used + need <= room + 0.5 {
            used += need;
            kept.push(c);
        }
    }
    let mut out: Vec<(Card, f32)> = [Card::Clock, Card::Today, Card::Calendar, Card::Stocks].into_iter().filter(|c| kept.contains(c)).map(|c| (c, c.height())).collect();
    // the stock panel is the one that grows into the room that is left
    if let Some(st) = out.iter_mut().find(|(c, _)| *c == Card::Stocks) {
        st.1 = (st.1 + (room - used).max(0.0)).min(STOCKS_MAX);
    }
    out
}

/// What the core said about the bar, parsed from its JSON text.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Bar {
    pub state: String,
    pub line: String,
    pub rows: Vec<(String, Option<(f64, f64, f64)>)>,
}

pub(super) fn parse_bar(text: &str) -> Bar {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else { return Bar::default() };
    let rows = v["rows"].as_array().map(|a| a.iter().map(|r| (r["symbol"].as_str().unwrap_or("").to_string(), r["price"].as_f64().map(|p| (p, r["change"].as_f64().unwrap_or(0.0), r["pct"].as_f64().unwrap_or(0.0))))).collect()).unwrap_or_default();
    Bar { state: v["state"].as_str().unwrap_or("off").to_string(), line: v["line"].as_str().unwrap_or("").to_string(), rows }
}

/// The remembered answers: the person's switches (read from their file about once a second) and the bar (asked of the core every few seconds).
#[derive(Default)]
pub(super) struct Cache {
    person: Option<(u64, String, q::Person)>,
    bar: Option<(u64, Bar)>,
}

impl Shell {
    /// The person's switches; read again when a second has passed or the person changed.
    fn wid_person(&self) -> q::Person {
        let Some(user) = self.session.as_ref().map(|s| s.user.clone()) else { return q::Person::default() };
        let mut c = self.wid.borrow_mut();
        let stale = c.person.as_ref().is_none_or(|(at, u, _)| *u != user || self.tick.saturating_sub(*at) >= 30);
        if stale {
            c.person = Some((self.tick, user.clone(), q::person(self.env.services.dir(), &user)));
        }
        c.person.as_ref().map(|p| p.2.clone()).unwrap_or_default()
    }

    /// Forget what was read (a test, or the page just changed a switch).
    #[allow(dead_code)]
    pub(super) fn wid_forget(&self) {
        *self.wid.borrow_mut() = Cache::default();
    }

    /// Whether any widget is wanted and the screen is wide enough for the column.
    pub(super) fn wid_cards(&self, w: u32, h: u32, s: f32) -> Vec<(Card, f32)> {
        if w < MIN_WIDTH || self.session.is_none() || !matches!(self.screen, Screen::Launcher) || crate::theme::is_high_contrast() {
            return Vec::new();
        }
        let p = self.wid_person();
        if !p.widgets && !p.stock_bar {
            return Vec::new();
        }
        let _ = s;
        let (top, bottom) = self.wid_band(h, s);
        plan((bottom - top) / launcher::dock_scale(s), p.widgets, p.stock_bar)
    }

    /// The vertical band of the column: from under the top bar to above the page dots.
    fn wid_band(&self, h: u32, s: f32) -> (f32, f32) {
        let r = launcher::machine_rect(w_of(self), h, s);
        (r.y, r.y + r.h)
    }

    /// The width reserved at the right edge of the launcher (0 when nothing is shown), at the base scale, for the launcher's inset.
    pub(super) fn wid_reserved(&self) -> f32 {
        let (w, h) = self.size;
        let s = scale_for(w, h);
        if self.wid_cards(w, h, s).is_empty() {
            0.0
        } else {
            COLUMN
        }
    }

    /// Ask the core for the bar every five seconds while it is on (a background round is the core's, never ours).
    fn wid_bar(&self) -> Bar {
        let Some(user) = self.session.as_ref().map(|s| s.user.clone()) else { return Bar::default() };
        let mut c = self.wid.borrow_mut();
        if c.bar.as_ref().is_none_or(|(at, _)| self.tick.saturating_sub(*at) >= 150) {
            let b = parse_bar(&self.env.services.stock_bar_json(&user));
            c.bar = Some((self.tick, b));
        }
        c.bar.as_ref().map(|b| b.1.clone()).unwrap_or_default()
    }

    /// Draw the column (nothing when no card is wanted or fits).
    pub(super) fn draw_widgets(&self, g: &mut Gfx, s: f32) {
        let (w, h) = (g.width(), g.height());
        let cards = self.wid_cards(w, h, s);
        if cards.is_empty() {
            return;
        }
        let d = launcher::dock_scale(s);
        let (top, _) = self.wid_band(h, s);
        let right = w as f32 - look_impl::params_for(&self.look, self.dock_apps().len()).inset_r * d;
        let cw = (COLUMN - 20.0) * d;
        let x = right - cw - 16.0 * d;
        let now = self.clock.local();
        let mut y = top;
        crate::theme::with_raw(|| {
            for (card, hh) in &cards {
                let r = R::new(x, y, cw, hh * d);
                glass(g, r, s);
                match card {
                    Card::Clock => w_clock(g, r, s, &now),
                    Card::Today => w_today(g, r, s, &now),
                    Card::Calendar => w_calendar(g, r, s, &now),
                    Card::Stocks => draw_stocks(g, r, s, &self.wid_bar()),
                }
                y += hh * d + GAP * d;
            }
        });
    }
}

fn w_of(sh: &Shell) -> u32 {
    sh.size.0
}

/// Glass of a card: a dark rounded rectangle, a faint sheen and a rim (from the original `widget_glass`).
fn glass(g: &mut Gfx, r: R, s: f32) {
    let rad = 22.0 * s;
    g.rrect(r.x, r.y + 3.0 * s, r.w, r.h, rad, [0, 0, 0, 26]);
    g.rrect(r.x, r.y, r.w, r.h, rad, [12, 14, 22, 92]);
    g.rrect(r.x, r.y, r.w, r.h, rad, [255, 255, 255, 14]);
    g.rrect_gradient(r.x, r.y, r.w, r.h * 0.45, rad, &[(0.0, [255, 255, 255, 30]), (1.0, [255, 255, 255, 0])]);
    g.rrect_outline(r.x, r.y, r.w, r.h, rad, 1.0 * s, [255, 255, 255, 64]);
}

fn centred(g: &mut Gfx, cx: f32, y: f32, size: f32, c: [u8; 4], t: &str, face: Face) {
    let tw = g.text_width(size, t, face);
    g.text(cx - tw / 2.0, y, size, c, t, face);
}

fn days_in(year: i64, month: u32) -> u32 {
    match month {
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The analogue clock: a white face with its numbers, the hands, and a thin orange second hand (the original design).
fn w_clock(g: &mut Gfx, r: R, s: f32, t: &iyakki_clock::Local) {
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let rad = r.w.min(r.h) * 0.42;
    g.circle(cx, cy, rad, [250, 250, 252, 255]);
    for i in 0..60 {
        let a = i as f32 / 60.0 * std::f32::consts::TAU;
        let (inner, wd) = if i % 5 == 0 { (rad * 0.90, 1.6 * s) } else { (rad * 0.94, 1.0 * s) };
        g.line(cx + a.sin() * inner, cy - a.cos() * inner, cx + a.sin() * rad * 0.97, cy - a.cos() * rad * 0.97, wd, [70, 70, 78, if i % 5 == 0 { 255 } else { 120 }]);
    }
    let size = rad * 0.2;
    for n in 1..=12 {
        let a = n as f32 / 12.0 * std::f32::consts::TAU;
        let label = n.to_string();
        let tw = g.text_width(size, &label, Face::Bold);
        let lh = g.line_height(size, Face::Bold);
        g.text(cx + a.sin() * rad * 0.7 - tw / 2.0, cy - a.cos() * rad * 0.7 - lh / 2.0, size, [20, 20, 24, 255], &label, Face::Bold);
    }
    let sec = t.second as f32;
    let min = t.minute as f32 + sec / 60.0;
    let hour = (t.hour % 12) as f32 + min / 60.0;
    let hand = |g: &mut Gfx, frac: f32, len: f32, wd: f32, c: [u8; 4]| {
        let a = frac * std::f32::consts::TAU;
        g.line(cx - a.sin() * len * 0.12, cy + a.cos() * len * 0.12, cx + a.sin() * len, cy - a.cos() * len, wd, c);
    };
    hand(g, hour / 12.0, rad * 0.5, 4.2 * s, [18, 18, 22, 255]);
    hand(g, min / 60.0, rad * 0.78, 3.0 * s, [18, 18, 22, 255]);
    hand(g, sec / 60.0, rad * 0.86, 1.3 * s, [255, 149, 0, 255]);
    g.circle(cx, cy, 3.4 * s, [18, 18, 22, 255]);
    g.circle(cx, cy, 1.8 * s, [255, 149, 0, 255]);
}

/// This month: its name, the days of the week and the dates, today in a red disc (the original design).
fn w_calendar(g: &mut Gfx, r: R, s: f32, t: &iyakki_clock::Local) {
    let pad = r.w * 0.08;
    let month = MONTHS[(t.month.clamp(1, 12) - 1) as usize].to_uppercase();
    g.text(r.x + pad, r.y + pad * 0.9, 11.5 * s, RED, &month, Face::Bold);
    let cw = (r.w - pad * 2.0) / 7.0;
    let top = r.y + pad * 0.9 + 22.0 * s;
    let row_h = (r.h - (top - r.y) - pad * 0.7) / 7.0;
    let size = (row_h * 0.6).min(13.0 * s);
    for (i, d) in ["S", "M", "T", "W", "T", "F", "S"].iter().enumerate() {
        centred(g, r.x + pad + cw * (i as f32 + 0.5), top, size, GREY, d, Face::Bold);
    }
    let first = ((t.weekday as i64 - (t.day as i64 - 1)).rem_euclid(7)) as usize;
    for day in 1..=days_in(t.year, t.month) {
        let slot = first + day as usize - 1;
        let (col, row) = (slot % 7, slot / 7 + 1);
        let cx = r.x + pad + cw * (col as f32 + 0.5);
        let y = top + row_h * row as f32;
        let label = day.to_string();
        if day == t.day {
            let lh = g.line_height(size, Face::Bold);
            g.circle(cx, y + lh / 2.0, row_h * 0.5, RED);
            centred(g, cx, y, size, WHITE, &label, Face::Bold);
        } else {
            centred(g, cx, y, size, if col == 0 || col == 6 { GREY } else { WHITE }, &label, Face::Bold);
        }
    }
}

/// Today: the weekday in red, the date large, the month and year (the original design; the zone line is left out of the shorter card).
fn w_today(g: &mut Gfx, r: R, s: f32, t: &iyakki_clock::Local) {
    let pad = r.w * 0.08;
    g.text(r.x + pad, r.y + pad * 0.8, 11.5 * s, RED, &DAYS[(t.weekday % 7) as usize].to_uppercase(), Face::Bold);
    g.text(r.x + pad, r.y + pad * 0.8 + 14.0 * s, r.h * 0.38, WHITE, &t.day.to_string(), Face::Sans);
    let month = format!("{} {}", MONTHS[(t.month.clamp(1, 12) - 1) as usize], t.year);
    let month = g.fit(13.0 * s, &month, Face::Bold, r.w / 2.0 - pad);
    g.text(r.x + r.w / 2.0, r.y + r.h * 0.58, 13.0 * s, WHITE, &month, Face::Bold);
}

/// A price as "1,234.56".
pub(super) fn fmt_price(p: f64) -> String {
    let digits = (p.abs().trunc() as i64).to_string();
    let mut grouped = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    format!("{}{grouped}.{:02}", if p < 0.0 { "-" } else { "" }, ((p.abs().fract() * 100.0).round() as i64).min(99))
}

/// The stock panel: a title, one line that says what is going on (the core's words), then a row per symbol with the price and a green or red
/// percentage pill (the original design). With no key or no yes it says so in words and shows no rows.
/// How many symbol rows a stock panel of height `h` has room for (title, the sentence under it, then rows of 30), at scale `s` with `sub_lines` sentence lines.
/// Pure. (Owner bug 2026-12-04: a sixth symbol was added and never seen: the rows that did not fit were dropped with nothing said.)
pub(super) fn stock_rows_fit(h: f32, s: f32, sub_lines: usize) -> usize {
    let pad = 18.0 * s;
    let top = pad * 0.8 + 24.0 * s + sub_lines as f32 * 16.0 * s + 6.0 * s;
    let room = h - pad * 0.5 - top;
    if room <= 0.0 {
        0
    } else {
        (room / (30.0 * s)).floor() as usize
    }
}

/// Which rows are drawn and how many are left out: when not all fit, the last place says `+N more` instead of a row, so a symbol that is on the list but
/// has no room is counted, never hidden. Pure.
pub(super) fn clip_rows(total: usize, fit: usize) -> (usize, usize) {
    if total <= fit {
        (total, 0)
    } else if fit == 0 {
        (0, total)
    } else {
        (fit - 1, total - (fit - 1))
    }
}

pub(super) fn draw_stocks(g: &mut Gfx, r: R, s: f32, bar: &Bar) {
    let pad = 18.0 * s;
    g.text(r.x + pad, r.y + pad * 0.8, 17.0 * s, WHITE, "Stocks", Face::Bold);
    let sub = if bar.state == "live" { "Live from Finnhub".to_string() } else if bar.line.is_empty() { "Getting prices".to_string() } else { bar.line.clone() };
    let lines = g.wrap(12.0 * s, &sub, Face::Sans, r.w - pad * 2.0);
    let mut y = r.y + pad * 0.8 + 24.0 * s;
    for l in lines.iter().take(3) {
        g.text(r.x + pad, y, 12.0 * s, GREY, l, Face::Sans);
        y += 16.0 * s;
    }
    y += 6.0 * s;
    let row_h = 30.0 * s;
    let (shown, more) = clip_rows(bar.rows.len(), stock_rows_fit(r.h, s, lines.len().min(3)));
    for (sym, quote) in bar.rows.iter().take(shown) {
        g.rect(r.x + pad, y + row_h - 1.0, r.w - pad * 2.0, 1.0, [255, 255, 255, 24]);
        let ty = y + (row_h - g.line_height(14.0 * s, Face::Bold)) / 2.0;
        g.text(r.x + pad, ty, 14.0 * s, WHITE, sym, Face::Bold);
        match quote {
            Some((price, _chg, pct)) => {
                let up = *pct >= 0.0;
                let pill_w = 64.0 * s;
                let pill = R::new(r.x + r.w - pad - pill_w, y + 4.0 * s, pill_w, row_h - 8.0 * s);
                g.rrect(pill.x, pill.y, pill.w, pill.h, 7.0 * s, if up { [48, 209, 88, 230] } else { [255, 69, 58, 230] });
                centred(g, pill.x + pill.w / 2.0, pill.y + (pill.h - g.line_height(12.0 * s, Face::Bold)) / 2.0, 12.0 * s, WHITE, &format!("{}{:.2}%", if up { "+" } else { "" }, pct), Face::Bold);
                let p = fmt_price(*price);
                let pw = g.text_width(14.0 * s, &p, Face::Bold);
                g.text(pill.x - 10.0 * s - pw, ty, 14.0 * s, WHITE, &p, Face::Bold);
            }
            None => {
                g.text(r.x + r.w - pad - 14.0 * s, ty, 14.0 * s, GREY, "\u{2014}", Face::Sans);
            }
        }
        y += row_h;
    }
    if more > 0 {
        let t = format!("+{more} more on the list");
        g.text(r.x + pad, y + (row_h - g.line_height(12.0 * s, Face::Sans)) / 2.0, 12.0 * s, GREY, &t, Face::Sans);
    }
}
