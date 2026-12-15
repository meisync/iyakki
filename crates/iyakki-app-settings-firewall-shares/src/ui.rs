//! The small drawing helpers both panels share: wrapped lines in the colours of the Look, and a row of buttons that wraps and never leaves the
//! pane. Nothing here knows a firewall or a share.

use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;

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

/// A button: its label and the action it sends.
#[derive(Clone, Debug)]
pub(crate) struct Btn {
    pub label: String,
    pub action: u32,
}

pub(crate) fn btn(label: &str, action: u32) -> Btn {
    Btn { label: label.into(), action }
}

/// "ends in 2 h 5 min"-style words for seconds left.
pub(crate) fn left_text(secs: i64) -> String {
    match secs {
        s if s >= 86400 => format!("{} d {} h left", s / 86400, s % 86400 / 3600),
        s if s >= 3600 => format!("{} h {} min left", s / 3600, s % 3600 / 60),
        s => format!("{} min left", s.max(60) / 60),
    }
}
