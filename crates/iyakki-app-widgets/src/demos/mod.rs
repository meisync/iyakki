//! The sample of each component: a [`Demo`] draws the component live with realistic data in the area it is given and takes the events the app routes to
//! it. Demos are rebuilt when the tester switches the state (empty, one item, many items, long text, disabled, error, busy), so every state starts clean.

use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::cx::{Hover, UiCx};
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::Item;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets;

use crate::model::{BUSY, DISABLED, EMPTY, ERROR, LONG, MANY, ONE};

mod anatomy;
mod diag;
mod dialogs;
mod feedback;
mod forms;
mod lists;
mod pickers;
mod scroll;
mod tables;
mod text;
mod views;

/// The first action number a demo may use: everything the bench itself draws has a smaller one.
pub const BASE: u32 = 10_000;

/// What a demo is told besides the event: the line it may add to the event log (what the component said about the event) and the clock.
#[derive(Default)]
pub struct Ctx {
    /// The semantic lines the demo added (`activated: b`), put in the log after the raw event.
    pub said: Vec<String>,
    pub now_ms: u64,
    pub hover: Hover,
    /// Text the sample asked to put on the copy slot (the app hands it to its port).
    pub copy: Option<String>,
    /// A link of a rich dialog body the person pressed (F-SDK-3904): the app asks the core through its port; the demo opens nothing.
    pub link: Option<iyakki_ui_sdk::modal::DialogLink>,
}

impl Ctx {
    pub fn say(&mut self, s: impl Into<String>) {
        self.said.push(s.into());
    }
}

pub trait Demo {
    /// One event (everything but the heartbeat is logged by the app before it comes here). True when the component used it.
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool;
    /// The heartbeat (30 a second): toasts, tooltips, players.
    fn tick(&mut self, _cx: &mut Ctx) {}
    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, hover: Hover, cx: &UiCx);
    /// A text field of the sample has the keys now: the host shows the on-screen keyboard.
    fn wants_keyboard(&self) -> bool {
        false
    }
    /// The sample uses Esc itself now (an open list, a dialog, a field): Esc does not go back to the list of components.
    fn uses_esc(&self) -> bool {
        false
    }
    /// The sample draws a hover or a tip and wants the pointer's moves.
    fn wants_hover(&self) -> bool {
        false
    }
    /// The sample reads every key (Ctrl, Alt, Home, End, F-keys).
    fn wants_all_keys(&self) -> bool {
        false
    }
    /// The sample's characters may be shown in the event log (only the diagnostic pages say yes; a secret field must never reach the log).
    fn shows_text(&self) -> bool {
        false
    }
    /// A line about what the component holds now (for the header and the report).
    fn note(&self) -> String {
        String::new()
    }
    /// The host's refresh of the port named `bench` arrived (the refresh page only).
    fn refresh(&mut self, _cx: &mut Ctx) {}
    /// How often the page asks the host to refresh its port, in milliseconds (the refresh page only).
    fn refresh_every(&self) -> Option<u32> {
        None
    }
}

/// Make the demo of component `id` in state `state` (an index into the component's states).
pub fn make(id: &str, state: &str) -> Option<Box<dyn Demo>> {
    lists::make(id, state).or_else(|| scroll::make(id, state)).or_else(|| forms::make(id, state)).or_else(|| dialogs::make(id, state)).or_else(|| pickers::make(id, state)).or_else(|| text::make(id, state)).or_else(|| feedback::make(id, state)).or_else(|| tables::make(id, state)).or_else(|| views::make(id, state)).or_else(|| diag::make(id, state))
}

// ---- sample data -------------------------------------------------------------------------------------------------------------------------

const WORDS: [&str; 12] = ["Invoice", "Holiday photos", "Meeting notes", "Budget", "Recipe", "Travel plan", "Tax return", "Backup", "Playlist", "Resume", "Manual", "Draft"];

/// Items for a list in `state`.
pub fn items(state: &str) -> Vec<Item> {
    match state {
        s if s == EMPTY => Vec::new(),
        s if s == ONE => vec![Item::new("only", "The only item").with_detail("1 KB")],
        s if s == LONG => (0..6)
            .map(|i| Item::new(&format!("long{i}"), &format!("{} - {}", WORDS[i], "a very long name that goes on and on and on past the edge of any pane you may have, with a second sentence for good measure")).with_detail("a long detail too"))
            .collect(),
        _ => (0..60).map(|i| Item::new(&format!("item{i:02}"), &format!("{} {}", WORDS[i % WORDS.len()], i / WORDS.len() + 1)).with_detail(&format!("{} KB", 3 + i * 7 % 90))).collect(),
    }
}

/// True for the states that mean "has more than one row".
pub fn is_many(state: &str) -> bool {
    state == MANY
}

pub fn is_disabled(state: &str) -> bool {
    state == DISABLED
}

pub fn is_error(state: &str) -> bool {
    state == ERROR
}

pub fn is_busy(state: &str) -> bool {
    state == BUSY
}

pub fn is_long(state: &str) -> bool {
    state == LONG
}

pub fn is_empty(state: &str) -> bool {
    state == EMPTY
}

pub fn is_one(state: &str) -> bool {
    state == ONE
}

/// A long sentence for the long-text states.
pub const LONG_TEXT: &str = "This is a very long piece of text that has no reason to stop: it goes on across the whole width and then onto the next line and the one after that, with words of every length, including supercalifragilisticexpialidocious-and-then-some-more, to see where a widget cuts, wraps or breaks.";

// ---- drawing helpers shared by the demos -------------------------------------------------------------------------------------------------

/// Wrapped text lines in `area`, top down; returns the height used. Lines that do not fit are left out.
pub fn paragraph(c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, text: &str, role: TypeRole, dim: bool) -> f32 {
    let size = m.size(role);
    let lh = m.leading(size);
    let mut y = area.y;
    for para in text.split('\n') {
        for l in wrap(c, size, TextStyle::Regular, para, area.w) {
            if y + lh > area.bottom() + 0.5 {
                return y - area.y;
            }
            c.text(area.x, y, size, if dim { th.dim } else { th.text }, &l, TextStyle::Regular);
            y += lh;
        }
    }
    y - area.y
}

/// A row of buttons laid left to right, wrapping to the next line; returns the rectangle of each and the height used. Each button has its own
/// action; `labels` are the words.
pub fn button_row(c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, buttons: &[(&str, u32)]) -> f32 {
    let size = m.size(TypeRole::Label);
    let gap = m.gap(Space::Sm);
    let h = m.control_h().max(size * 1.9);
    let (mut x, mut y) = (area.x, area.y);
    for (label, action) in buttons {
        let w = (c.measure(size, label, TextStyle::Bold) + 2.0 * m.gap(Space::Lg) + 2.0 * m.gap(Space::Xxs)).max(m.control_h()).min(area.w);
        if x > area.x && x + w > area.right() + 0.5 {
            x = area.x;
            y += h + gap;
        }
        if y + h > area.bottom() + 0.5 {
            break;
        }
        widgets::button(c, th, m, Rect::new(x, y, w, h), label, *action, false);
        x += w + gap;
    }
    if x == area.x && y == area.y {
        0.0
    } else {
        y + h - area.y
    }
}

/// One dim caption line at the top of `area`, cut to the width; returns its height.
pub fn caption(c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, text: &str) -> f32 {
    let size = m.size(TypeRole::Caption);
    let t = fit(c, size, text, TextStyle::Regular, area.w);
    c.text(area.x, area.y, size, th.dim, &t, TextStyle::Regular);
    m.leading(size) + m.gap(Space::Xxs)
}

/// A named, non-pressable region for a screen reader (the label of a picture or a read-only line).
pub fn describe(c: &mut dyn Canvas, r: Rect, name: &str, value: &str) {
    c.hit(r, Hit::new(0, name, Role::Text).with_value(value));
}
