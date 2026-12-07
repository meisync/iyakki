//! The small drawing helpers both panels share: wrapped lines in the colours of the Look, and a row of buttons that wraps and never leaves the
//! pane. Nothing here knows a firewall or a share.

use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets;

/// What a line of text says about itself (the colour is the Look's).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    Text,
    Muted,
    Good,
    Bad,
    Warn,
}

pub(crate) fn ink(th: &Theme, i: Ink) -> [u8; 4] {
    match i {
        Ink::Text => th.text,
        Ink::Muted => th.muted,
        Ink::Good => th.ok,
        Ink::Bad => th.err,
        Ink::Warn => th.amber,
    }
}

/// Draw wrapped lines from the top of `r`, as many as fit; returns the height used.
pub(crate) fn text_block(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, lines: &[(String, Ink)], role: TypeRole) -> f32 {
    let size = m.size(role);
    let (row, gap) = (size * 1.35, m.gap(Space::Xs));
    let mut y = 0.0;
    for (text, i) in lines {
        for l in wrap(c, size, TextStyle::Regular, text, r.w) {
            if y + row > r.h + 0.5 {
                return y;
            }
            c.text(r.x, r.y + y, size, ink(th, *i), &l, TextStyle::Regular);
            y += row;
        }
        y += gap;
    }
    y
}

/// A button: its label, the action it sends and whether it is the main one.
#[derive(Clone, Debug)]
pub(crate) struct Btn {
    pub label: String,
    pub action: u32,
    pub primary: bool,
}

pub(crate) fn btn(label: &str, action: u32, primary: bool) -> Btn {
    Btn { label: label.into(), action, primary }
}

fn lay(c: &mut dyn Canvas, m: &Metrics, w: f32, b: &[Btn]) -> (Vec<(usize, Rect)>, f32) {
    let lab = m.size(TypeRole::Label);
    let bh = m.min_target().max(lab * 2.1);
    let gap = m.gap(Space::Sm);
    let (mut x, mut y) = (0.0, 0.0);
    let mut out = Vec::new();
    for (i, bt) in b.iter().enumerate() {
        let bw = (c.measure(lab, &bt.label, TextStyle::Bold) + 2.0 * m.gap(Space::Xl)).min(w);
        if x > 0.0 && x + bw > w {
            x = 0.0;
            y += bh + gap;
        }
        out.push((i, Rect::new(x, y, bw, bh)));
        x += bw + gap;
    }
    (out, if b.is_empty() { 0.0 } else { y + bh })
}

/// The height the buttons need in a row `w` wide.
pub(crate) fn buttons_height(c: &mut dyn Canvas, m: &Metrics, w: f32, b: &[Btn]) -> f32 {
    lay(c, m, w, b).1
}

/// Draw the buttons in `r` (wrapping); a button that would leave `r` is not drawn. Returns the height used.
pub(crate) fn draw_buttons(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, b: &[Btn]) -> f32 {
    let (rects, _) = lay(c, m, r.w, b);
    let mut used = 0.0f32;
    for (i, q) in rects {
        if q.bottom() > r.h + 0.5 {
            continue;
        }
        widgets::button(c, th, m, Rect::new(r.x + q.x, r.y + q.y, q.w, q.h), &b[i].label, b[i].action, b[i].primary);
        used = used.max(q.bottom());
    }
    used
}

/// "ends in 2 h 5 min"-style words for seconds left.
pub(crate) fn left_text(secs: i64) -> String {
    match secs {
        s if s >= 86400 => format!("{} d {} h left", s / 86400, s % 86400 / 3600),
        s if s >= 3600 => format!("{} h {} min left", s / 3600, s % 3600 / 60),
        s => format!("{} min left", s.max(60) / 60),
    }
}
