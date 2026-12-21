//! The drawing helpers the phone's two browsers share (F-MOB-181, F-MOB-188): a header with a wrapping row of buttons, a title and a status
//! line, a scrolling list of rows that stops at the bottom of the pane (so no control ever leaves it), and wrapped text with a scroll. Only the
//! SDK's own widgets, theme colours and metric tokens: no styling numbers.

use iyakki_ui_sdk::canvas::{fit, Canvas, TextStyle};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

/// What `Seen::Asking` says.
pub use crate::remote::ASKING;

/// Buttons (wrapping), then a bold title, then one status line (empty: none). Returns the y the content starts at.
pub fn header(c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, buttons: &[ButtonSpec], title: &str, status: &str) -> f32 {
    let sm = m.gap(Space::Sm);
    let mut y = area.y;
    if !buttons.is_empty() {
        y = widgets::button_flow(c, th, m, area, buttons).bottom + m.gap(Space::Xs);
    }
    let size = m.size(TypeRole::Body);
    let t = fit(c, size, title, TextStyle::Bold, area.w);
    c.text(area.x, y, size, th.text, &t, TextStyle::Bold);
    y += m.leading(size) + sm;
    if !status.is_empty() {
        let s = m.size(TypeRole::Label);
        // a sentence of the computer is wrapped, never cut: it is what the person must read
        for l in wrap(c, s, status, area.w) {
            c.text(area.x, y, s, th.text, &l, TextStyle::Regular);
            y += m.leading(s);
        }
        y += sm;
    }
    y
}

/// Rows from `scroll` on, each at least a touch target high, as many as fit above the bottom of `area`; returns how many were drawn.
/// `rows` are (text, action). A row's action of `NONE` is drawn as plain text (nothing to press).
pub const NONE: u32 = u32::MAX;

pub fn list(c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, y: f32, rows: &[(String, u32)], scroll: usize) -> usize {
    let (h, gap) = (m.min_target(), m.gap(Space::Xs));
    let mut y = y;
    let mut shown = 0;
    for (text, action) in rows.iter().skip(scroll) {
        if y + h > area.bottom() {
            break;
        }
        let r = Rect::new(area.x, y, area.w, h);
        if *action == NONE {
            let size = m.size(TypeRole::Label);
            let t = fit(c, size, text, TextStyle::Regular, area.w);
            c.text(r.x, r.y + ((h - size) / 2.0).max(0.0), size, th.text, &t, TextStyle::Regular);
        } else {
            widgets::row(c, th, m, r, text, false, *action);
        }
        y += h + gap;
        shown += 1;
    }
    shown
}

/// How many rows of the list fit under `y` (so a screen can keep the scroll in range).
pub fn fits(m: &Metrics, area: Rect, y: f32) -> usize {
    let step = m.min_target() + m.gap(Space::Xs);
    (((area.bottom() - y) / step).floor().max(1.0)) as usize
}

/// `text` broken into lines no wider than `w` at `size`, at spaces; a word wider than the line is cut. Line breaks in the text stay.
pub fn wrap(c: &mut dyn Canvas, size: f32, text: &str, w: f32) -> Vec<String> {
    let mut out = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split(' ') {
            let joined = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if c.measure(size, &joined, TextStyle::Regular) <= w {
                line = joined;
                continue;
            }
            if !line.is_empty() {
                out.push(std::mem::take(&mut line));
            }
            let mut rest = word.to_string();
            while c.measure(size, &rest, TextStyle::Regular) > w && rest.chars().count() > 1 {
                let mut cut = rest.chars().count() - 1;
                while cut > 1 && c.measure(size, &rest.chars().take(cut).collect::<String>(), TextStyle::Regular) > w {
                    cut -= 1;
                }
                out.push(rest.chars().take(cut).collect());
                rest = rest.chars().skip(cut).collect();
            }
            line = rest;
        }
        out.push(line);
    }
    out
}

/// Lines from `scroll` on that fit in `area` under `y`; returns how many were drawn.
pub fn lines(c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, y: f32, lines: &[String], scroll: usize) -> usize {
    let size = m.size(TypeRole::Label);
    let step = m.leading(size);
    let mut y = y;
    let mut shown = 0;
    for l in lines.iter().skip(scroll) {
        if y + step > area.bottom() {
            break;
        }
        c.text(area.x, y, size, th.text, l, TextStyle::Regular);
        y += step;
        shown += 1;
    }
    shown
}

/// How many text lines fit under `y`.
pub fn line_room(m: &Metrics, area: Rect, y: f32) -> usize {
    let step = m.leading(m.size(TypeRole::Label));
    (((area.bottom() - y) / step).floor().max(1.0)) as usize
}
