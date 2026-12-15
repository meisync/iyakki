//! `ListView`: a list of items as a component an SDK app places in its layout, with a search filter and selection (none, one, or many).
//! [`crate::treeview::TreeView`] is the same thing for nested items and shares the parts below ([`Pick`], [`draw_search`], [`item_row`]).
//!
//! The app keeps a `ListView`, gives it a base action number and a rectangle, and does four things:
//! ```text
//! event(Action): if list.owns(a) { list.action(a) }     event(Key): if list.key(k) { return }      event(Text(t)): list.text(&t)
//! event(Wheel):  list.wheel(n)
//! view:          list.draw(c, th, &metrics, rect)       what the person chose: list.selection(), list.take_activated()
//! ```
//! Items have an id (the app's own key, unique), a label and an optional detail shown dimmed at the right. The filter keeps the items whose
//! label or detail holds every word typed (case does not matter). The selection is kept by id, so it survives typing in the filter, a new
//! item list and scrolling; an id that is no longer in the list is dropped when the list is replaced.
//!
//! Keys: Up and Down move the cursor, Enter activates the item under it (and selects it when one choice is asked for), Space toggles it
//! when many choices are asked for and the filter is empty, other printable keys go into the filter, Backspace takes one off, Esc clears
//! the filter (and is left to the app when it is already empty).

use std::collections::BTreeSet;

use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
use crate::event::{Gesture, UiKey};
use crate::geom::Rect;
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::{Line, Radius, Space};
use crate::widgets;

/// How many items the person may choose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Select {
    /// Items can be activated but not chosen.
    None,
    Single,
    Multi,
}

/// How a list draws itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListStyle {
    /// A panel of plain rows: the label, the detail at the right.
    #[default]
    Rows,
    /// A panel with a small heading and bold rows whose chosen one is tinted and ringed in the accent (a list of categories with counts).
    Nav,
    /// No panel: every item is a card of its own (the number or the level display, the bold label, the second line, the detail at the right),
    /// and the item under the cursor shows the list's row buttons.
    Cards,
    /// No panel: every item is a tile of a grid (two to five columns by the width): the icon, the label, the second line, the detail as a coloured status chip
    /// and the first of the item's buttons as the one primary action (F-SDK-8620). A heading item takes a line of its own. Up and Down move by a line of tiles
    /// (to the same column), Left and Right by one tile.
    Tiles,
}

/// A finger's drag over a tile grid moves a line once it is this share of a line's pitch.
const TILE_DRAG_SLOP: f32 = 0.125;

/// The longest filter text.
pub const MAX_FILTER: usize = 120;
/// The most rows drawn at once (a row has the action `base + A_ROW0 + i`).
pub const MAX_ROWS: u32 = 64;

const A_SEARCH: u32 = 0;
const A_CLEAR: u32 = 1;
const A_ALL: u32 = 2;
const A_NONE: u32 = 3;
pub(crate) const A_ROW0: u32 = 8;
/// The buttons an item may carry (`Item::buttons`), at most this many: row `r` on screen, slot `s` sends `base + A_BTN0 + r * MAX_ROW_BUTTONS + s`.
pub const MAX_ROW_BUTTONS: usize = 3;
const A_BTN0: u32 = A_ROW0 + MAX_ROWS;
/// How many action numbers a list or tree uses, from the base the app gave it: 8 control ids and 64 rows. It is the range every composite widget (the picker,
/// the path field) and every app counted on, so it does NOT grow with the row buttons: a list whose rows carry buttons also owns the
/// [`BUTTON_ACTIONS`] ids that follow it, and only while a row has one (see [`ListView::owns`]); keep those ids free in an app that shows row buttons.
pub const ACTIONS: u32 = A_BTN0;
/// The ids a list takes after [`ACTIONS`] while its rows carry buttons: [`MAX_ROWS`] rows times [`MAX_ROW_BUTTONS`] slots.
pub const BUTTON_ACTIONS: u32 = MAX_ROWS * MAX_ROW_BUTTONS as u32;

/// The narrowest the search field may get beside its buttons, in text sizes; under it the buttons go on a row below.
const FIELD_MIN_EM: f32 = 6.0;

/// One item of a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub label: String,
    /// Dimmed text at the right (a size, a date, a count); may be empty.
    pub detail: String,
    /// A second line under the label in the [`ListStyle::Cards`] style (an address); searched by the filter like the detail. May be empty.
    pub sub: String,
    /// A short number in the left gutter of a card ("02"); may be empty.
    pub number: String,
    /// The card is the one that is on (playing): its label takes the "ok" colour and a small level display replaces the number.
    pub active: bool,
    /// The item stays in the list whatever the filter says (an entry that is not one of the things searched, like "My stations" among languages).
    pub pinned: bool,
    /// The item is a heading over the cards that follow it (a group): drawn quiet, bold in the accent, with no row buttons; a tap or Enter still activates it
    /// (the app folds or opens the group).
    pub heading: bool,
    /// A small coloured mark before a heading's label or a card's label (a group's colour, a connection's test dot): 0 for none, `n` for the `n`th colour of [`swatch_color`].
    pub swatch: u8,
    /// Buttons on this row of a [`ListStyle::Cards`] list, left to right (at most [`MAX_ROW_BUTTONS`]); each sends its own action, which the app
    /// reads with [`ListView::take_button`]. Every row shows its own, not only the one under the cursor.
    pub buttons: Vec<String>,
    /// A spinner in the left gutter of a card, turning with the list's clock ([`ListView::clock_ms`]) unless [`ListView::still`] is set.
    pub spin: bool,
    /// The icon of a tile ([`ListStyle::Tiles`]; a name of `icons::NAMES`, empty for the Apps icon).
    pub icon: String,
    /// The status of a tile: the colour of its chip (the words are `detail`); `None` is a plain chip.
    pub state: Option<crate::storetile::TileStatus>,
}

impl Item {
    pub fn new(id: &str, label: &str) -> Item {
        Item { id: id.into(), label: label.into(), detail: String::new(), sub: String::new(), number: String::new(), active: false, pinned: false, heading: false, swatch: 0, buttons: Vec::new(), spin: false, icon: String::new(), state: None }
    }

    /// A tile's icon and status (the words of the chip are the detail).
    pub fn with_tile(mut self, icon: &str, state: crate::storetile::TileStatus) -> Item {
        self.icon = icon.into();
        self.state = Some(state);
        self
    }

    /// The buttons of this row, left to right (the first is the leftmost; at most [`MAX_ROW_BUTTONS`] are drawn).
    pub fn with_buttons(mut self, labels: &[&str]) -> Item {
        self.buttons = labels.iter().take(MAX_ROW_BUTTONS).map(|l| l.to_string()).collect();
        self
    }

    /// A spinner in the gutter of the card (it turns while this is on and the list is not still).
    pub fn with_spin(mut self, spin: bool) -> Item {
        self.spin = spin;
        self
    }

    /// A coloured mark before a heading's label (`n` from 1; 0 for none).
    pub fn with_swatch(mut self, n: u8) -> Item {
        self.swatch = n;
        self
    }

    /// Make the item a heading over the cards after it.
    pub fn with_heading(mut self) -> Item {
        self.heading = true;
        self
    }

    /// Keep the item in the list whatever the filter says.
    pub fn with_pinned(mut self, pinned: bool) -> Item {
        self.pinned = pinned;
        self
    }

    /// The second line of a card.
    pub fn with_sub(mut self, sub: &str) -> Item {
        self.sub = sub.into();
        self
    }

    /// The number in the left gutter of a card.
    pub fn with_number(mut self, number: &str) -> Item {
        self.number = number.into();
        self
    }

    /// Mark the item as the one that is on.
    pub fn with_active(mut self, active: bool) -> Item {
        self.active = active;
        self
    }

    pub fn with_detail(mut self, detail: &str) -> Item {
        self.detail = detail.into();
        self
    }
}

/// Does `label` + `detail` hold every word of `filter`? An empty filter keeps everything.
pub fn matches(filter: &str, label: &str, detail: &str) -> bool {
    let hay = format!("{label} {detail}").to_lowercase();
    filter.split_whitespace().all(|w| hay.contains(&w.to_lowercase()))
}

/// What a list and a tree share: the filter text, the chosen ids, the cursor, the scroll and what happened since the app last asked.
#[derive(Clone, Debug)]
pub struct Pick {
    pub mode: Select,
    /// Show the search field.
    pub searchable: bool,
    /// Draw the search field as the one that has the keys (the focus ring). An app that gives the filter keys only after a key or a tap
    /// (because it has one-letter commands) sets this to whether it has done so; the default is on.
    pub filter_ring: bool,
    filter: String,
    chosen: BTreeSet<String>,
    /// The cursor, as a row number among the rows now shown.
    pub cursor: usize,
    pub(crate) scroll: usize,
    pub(crate) visible_rows: usize,
    /// Where the rows were drawn last (pane coordinates) and how far apart they are: a finger dragging there scrolls them.
    pub(crate) area: Rect,
    pub(crate) pitch: f32,
    /// The lines of a tile grid as the last draw laid them out: `(first row, how many)` of each, and how many lines show; empty for rows and cards.
    pub(crate) lines: Vec<(usize, usize)>,
    pub(crate) vlines: usize,
    /// The cursor moved by a key in a tile grid: the next draw (which knows the real heights) scrolls it into view.
    pub(crate) reveal_pending: bool,
    drag_from: Option<usize>,
    activated: Option<String>,
    changed: bool,
}

impl Pick {
    pub fn new(mode: Select) -> Pick {
        Pick { mode, searchable: true, filter_ring: true, filter: String::new(), chosen: BTreeSet::new(), cursor: 0, scroll: 0, visible_rows: 8, area: Rect::default(), pitch: 1.0, lines: Vec::new(), vlines: 1, reveal_pending: false, drag_from: None, activated: None, changed: false }
    }

    pub fn filter(&self) -> &str {
        &self.filter
    }

    /// Set the filter text (cut to [`MAX_FILTER`]); the cursor goes to the first row.
    pub fn set_filter(&mut self, text: &str) {
        let t: String = text.chars().filter(|c| !c.is_control()).take(MAX_FILTER).collect();
        if t != self.filter {
            self.filter = t;
            self.cursor = 0;
            self.scroll = 0;
        }
    }

    pub fn is_chosen(&self, id: &str) -> bool {
        self.chosen.contains(id)
    }

    pub fn chosen(&self) -> &BTreeSet<String> {
        &self.chosen
    }

    /// Choose `id` (one choice replaces the earlier one; none does nothing). Returns whether the choice changed.
    pub fn choose(&mut self, id: &str) -> bool {
        match self.mode {
            Select::None => false,
            Select::Single => {
                if self.chosen.len() == 1 && self.chosen.contains(id) {
                    return false;
                }
                self.chosen.clear();
                self.chosen.insert(id.to_string());
                self.changed = true;
                true
            }
            Select::Multi => {
                let added = self.chosen.insert(id.to_string());
                self.changed |= added;
                added
            }
        }
    }

    /// Flip `id` in a many-choice list (a single choice list chooses it).
    pub fn toggle(&mut self, id: &str) -> bool {
        match self.mode {
            Select::None => false,
            Select::Single => self.choose(id),
            Select::Multi => {
                if !self.chosen.remove(id) {
                    self.chosen.insert(id.to_string());
                }
                self.changed = true;
                true
            }
        }
    }

    pub fn clear_choice(&mut self) {
        if !self.chosen.is_empty() {
            self.chosen.clear();
            self.changed = true;
        }
    }

    /// Choose all of `ids` (only in a many-choice list).
    pub fn choose_all<'a>(&mut self, ids: impl Iterator<Item = &'a str>) {
        if self.mode == Select::Multi {
            for id in ids {
                self.choose(id);
            }
        }
    }

    /// Keep only the ids `keep` says exist (after the items were replaced).
    pub fn retain(&mut self, keep: &dyn Fn(&str) -> bool) {
        let before = self.chosen.len();
        self.chosen.retain(|id| keep(id));
        if self.chosen.len() != before {
            self.changed = true;
        }
    }

    pub(crate) fn activate(&mut self, id: &str) {
        if self.mode == Select::Single {
            self.choose(id);
        }
        self.activated = Some(id.to_string());
    }

    /// The id the person activated (Enter, or a tap on a row) since the last call.
    pub fn take_activated(&mut self) -> Option<String> {
        self.activated.take()
    }

    /// Did the choice change since the last call?
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// Keys that edit the filter. Returns whether it was one (the caller handles the rest: movement, Enter, Space).
    pub(crate) fn filter_key(&mut self, k: UiKey) -> bool {
        if !self.searchable {
            return false;
        }
        match k {
            UiKey::Char(c) if !c.is_control() && !(c == ' ' && self.filter.is_empty()) => {
                let mut t = self.filter.clone();
                t.push(c);
                self.set_filter(&t);
                true
            }
            UiKey::Backspace if !self.filter.is_empty() => {
                let mut t = self.filter.clone();
                t.pop();
                self.set_filter(&t);
                true
            }
            UiKey::Esc if !self.filter.is_empty() => {
                self.set_filter("");
                true
            }
            _ => false,
        }
    }

    /// Move the cursor by `d` rows among `n` and keep it in view.
    pub(crate) fn step(&mut self, d: i64, n: usize) {
        if n == 0 {
            self.cursor = 0;
            return;
        }
        self.cursor = (self.cursor as i64 + d).clamp(0, n as i64 - 1) as usize;
        self.reveal(n);
    }

    /// Home, End, Page Up and Page Down: the cursor jumps and the list follows. False for any other key. (The host gives these keys only to an app
    /// that says `UiApp::wants_all_keys`.)
    pub(crate) fn jump(&mut self, k: UiKey, n: usize) -> bool {
        let page = self.visible_rows.max(1) as i64;
        match k {
            UiKey::Home => self.step(i64::MIN / 2, n),
            UiKey::End => self.step(i64::MAX / 2, n),
            UiKey::PageUp => self.step(-page, n),
            UiKey::PageDown => self.step(page, n),
            _ => return false,
        }
        true
    }

    pub(crate) fn reveal(&mut self, n: usize) {
        if !self.lines.is_empty() {
            self.reveal_pending = true;
            let (cl, sl, v) = (self.line_of(self.cursor), self.line_of(self.scroll), self.vlines.max(1));
            if cl < sl {
                self.scroll = self.lines[cl].0;
            } else if cl >= sl + v {
                self.scroll = self.lines[cl + 1 - v].0;
            }
            self.scroll = self.scroll.min(self.max_scroll(n));
            return;
        }
        let rows = self.visible_rows.max(1);
        if self.cursor < self.scroll {
            self.scroll = self.cursor;
        } else if self.cursor >= self.scroll + rows {
            self.scroll = self.cursor + 1 - rows;
        }
        self.scroll = self.scroll.min(n.saturating_sub(rows));
    }

    /// The line of a tile grid that holds the row `pos` (the last line for one past the end).
    pub(crate) fn line_of(&self, pos: usize) -> usize {
        self.lines.iter().position(|&(s, l)| pos >= s && pos < s + l).unwrap_or(self.lines.len().saturating_sub(1))
    }

    /// The furthest the first shown row may be: the start of a line, so a grid never starts in the middle of a line of tiles.
    pub(crate) fn max_scroll(&self, n: usize) -> usize {
        if self.lines.is_empty() {
            return n.saturating_sub(self.visible_rows.max(1));
        }
        let last = self.lines.len().saturating_sub(self.vlines.max(1));
        self.lines[last].0
    }

    /// Scroll a tile grid by `d` lines (negative goes up).
    pub(crate) fn scroll_lines(&mut self, d: i64, n: usize) {
        if self.lines.is_empty() {
            return;
        }
        let at = (self.line_of(self.scroll) as i64 + d).clamp(0, self.lines.len() as i64 - 1) as usize;
        self.scroll = self.lines[at].0.min(self.max_scroll(n));
    }

    /// Up or Down in a tile grid: the same column of the line above or below (the last tile of a shorter line).
    pub(crate) fn step_line(&mut self, d: i64, n: usize) {
        if self.lines.is_empty() {
            return self.step(d, n);
        }
        if n == 0 {
            self.cursor = 0;
            return;
        }
        let at = self.line_of(self.cursor);
        let col = self.cursor - self.lines[at].0;
        let to = (at as i64 + d).clamp(0, self.lines.len() as i64 - 1) as usize;
        let (s, l) = self.lines[to];
        self.cursor = (s + col.min(l.saturating_sub(1))).min(n - 1);
        self.reveal(n);
    }

    /// Keep the cursor and the scroll inside `n` rows. The scroll is not moved to the cursor here (the wheel may have scrolled away from it);
    /// moving the cursor with a key does that ([`Pick::step`]).
    pub(crate) fn clamp(&mut self, n: usize) {
        self.cursor = self.cursor.min(n.saturating_sub(1));
        self.scroll = self.scroll.min(self.max_scroll(n));
        if !self.lines.is_empty() {
            self.scroll = self.lines[self.line_of(self.scroll)].0;
        }
    }

    /// A finger dragging over the rows: they follow it (pulling up shows the later rows). True when the gesture was the list's. A drag that
    /// starts on a row is a scroll, never a tap, because the recogniser makes no tap of a drag.
    pub(crate) fn drag(&mut self, g: &Gesture, n: usize) -> bool {
        match *g {
            Gesture::DragStart { x, y } => {
                // a list that shows all its rows has nothing to scroll: the finger is the page's (a list inside a page)
                self.drag_from = (self.area.contains(x, y) && n > self.visible_rows.max(1)).then_some(self.scroll);
                self.drag_from.is_some()
            }
            Gesture::Drag { dy, .. } | Gesture::DragEnd { dy, .. } => match self.drag_from {
                Some(from) => {
                    let q = -dy / self.pitch.max(1.0);
                    let rows = if self.lines.is_empty() {
                        q.round() as i64
                    } else if q.abs() < TILE_DRAG_SLOP {
                        0
                    } else {
                        // a line of tiles is tall: a drag of a part of one moves one (the next whole line is the next step)
                        (q.signum() * q.abs().ceil()) as i64
                    };
                    if self.lines.is_empty() {
                        let max = n.saturating_sub(self.visible_rows.max(1));
                        self.scroll = (from as i64 + rows).clamp(0, max as i64) as usize;
                    } else {
                        self.scroll = from;
                        self.scroll_lines(rows, n);
                    }
                    if matches!(g, Gesture::DragEnd { .. }) {
                        self.drag_from = None;
                    }
                    true
                }
                None => false,
            },
            _ => false,
        }
    }

    pub(crate) fn scroll_by(&mut self, wheel: i32, n: usize) {
        if !self.lines.is_empty() {
            return self.scroll_lines(-(wheel as i64), n);
        }
        let max = n.saturating_sub(self.visible_rows.max(1));
        self.scroll = (self.scroll as i64 - wheel as i64).clamp(0, max as i64) as usize;
    }
}

/// The search row: the field and, when many choices are asked for, "All" and "None". Each button is as wide as its label at the person's text
/// size; when the field would be left narrower than [`FIELD_MIN_EM`] text sizes the buttons go on a row under it (KI-1071). Returns the space
/// below it.
pub(crate) fn draw_search(c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, p: &Pick, base: u32, extra: Option<(&str, u32)>, label: &str) -> f32 {
    let t = m.control_h();
    let sm = m.gap(Space::Sm);
    let multi = p.mode == Select::Multi;
    let clear = !p.filter.is_empty();
    let (all_w, none_w, clear_w) = (widgets::button_width(c, m, "All"), widgets::button_width(c, m, "None"), widgets::button_width(c, m, "Clear"));
    let extra_w = extra.map_or(0.0, |(l, _)| widgets::button_width(c, m, l));
    let beside = (if multi { all_w + none_w + 2.0 * sm } else { 0.0 }) + (if clear { clear_w + sm } else { 0.0 }) + (if extra.is_some() { extra_w + sm } else { 0.0 });
    let stacked = area.w - beside < m.em(FIELD_MIN_EM);
    let mut w = area.w;
    let mut bx = area.right();
    let mut by = area.y;
    let mut used = t;
    if stacked {
        // the field alone on its row, the buttons right-aligned on the next
        by = area.y + t + sm;
        used = 2.0 * t + sm;
    }
    let mut put = |c: &mut dyn Canvas, label: &str, bw: f32, action: u32, w: &mut f32| {
        let bw = bw.min(area.w);
        if stacked {
            widgets::button(c, th, m, Rect::new(bx - bw, by, bw, t), label, action, false);
            bx -= bw + sm;
        } else {
            widgets::button(c, th, m, Rect::new(area.x + *w - bw, area.y, bw, t), label, action, false);
            *w -= bw + sm;
        }
    };
    if let Some((label, action)) = extra {
        put(c, label, extra_w, action, &mut w);
    }
    if multi {
        put(c, "None", none_w, base + A_NONE, &mut w);
        put(c, "All", all_w, base + A_ALL, &mut w);
    }
    if clear {
        put(c, "Clear", clear_w, base + A_CLEAR, &mut w);
    }
    let fw = if stacked { area.w } else { w.max(0.0) };
    widgets::field(c, th, m, Rect::new(area.x, area.y, fw, t), label, &p.filter, p.filter_ring, base + A_SEARCH);
    used + sm
}

/// What one row shows besides its label.
pub(crate) struct RowLook<'a> {
    pub label: &'a str,
    pub detail: &'a str,
    /// The screen reader's name when the label is shortened (empty: the label).
    pub access: &'a str,
    /// Levels of nesting (a tree).
    pub depth: usize,
    /// None: a leaf. Some(open): a branch, open or closed.
    pub branch: Option<bool>,
    /// A check box is drawn (many choices); the bool is whether it is checked.
    pub check: Option<bool>,
    pub chosen: bool,
    pub cursor: bool,
    pub action: u32,
    /// The pointer is over this row (an app that knows draws the lit row; F-SDK-5701 lights the rows of the tree of chats this way).
    pub hover: bool,
    /// F-SDK-8701: on the chosen row the detail is read in the muted ink (the dim one is 4.1 to 1 on the chosen row's fill in the light Material flavour). Off for every list that
    /// exists, so their pictures stay as they were; a tree turns it on with `TreeView::chosen_detail_muted`.
    pub detail_muted: bool,
    /// F-SDK-MP1 (lane mp1): the label keeps its whole width on one line and the detail is left out when the two do not both fit. Off for every list
    /// that exists (their pictures stay as they were); the model chooser turns it on through `TreeView::name_first`.
    pub name_first: bool,
}

/// D-TREE-SPACING-1: the indent of one level of a tree, from tokens: one and a half label heights plus the small gap, so a child's arrow starts a clear
/// step right of its parent's arrow at every text size and in every skin (a child's label sits under the parent's label's start plus this).
pub(crate) fn tree_indent(m: &Metrics) -> f32 {
    m.em(1.5) + m.gap(Space::Sm)
}

/// One row: a tint when chosen, a ring at the cursor, an indent and a disclosure mark for a tree, a check box for many choices, the
/// label, the dimmed detail at the right. Registers one hit region with the state bits the screen reader needs.
pub(crate) fn item_row(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, look: &RowLook) {
    let r = Rect::new(r.x, r.y, r.w, r.h.max(m.control_h()));
    let rad = widgets::surface_class(c, th, m, r, if look.chosen { th.card_sel } else if look.hover { th.card_hover } else { th.card }, Radius::Sm, false, crate::skin::Class::Row);
    widgets::state_layer(c, th, m, r, rad, look.action, th.text, look.cursor);
    if look.cursor {
        c.outline(r, rad, m.tokens.focus_width(), th.accent);
    }
    let size = m.size(TypeRole::Label);
    let pad = m.gap(Space::Md);
    let step = tree_indent(m);
    let mut x = r.x + pad + step * look.depth as f32;
    // the disclosure mark: a chevron that points right when closed and down when open
    let mark = size / 2.0;
    let cy = r.y + r.h / 2.0;
    match look.branch {
        Some(open) => {
            let w = m.line(Line::Thick);
            if open {
                c.line(x, cy - mark / 2.0, x + mark / 2.0, cy + mark / 2.0, w, th.muted);
                c.line(x + mark / 2.0, cy + mark / 2.0, x + mark, cy - mark / 2.0, w, th.muted);
            } else {
                c.line(x + mark / 2.0, cy - mark, x + mark, cy, w, th.muted);
                c.line(x + mark, cy, x + mark / 2.0, cy + mark, w, th.muted);
            }
        }
        None => {}
    }
    x += step;
    if let Some(on) = look.check {
        let b = Rect::new(x, cy - mark, mark * 2.0, mark * 2.0);
        let brad = m.tokens.radius_for(Radius::Sm, b.h);
        c.outline(b, brad, m.line(Line::Normal), th.border);
        if on {
            c.rrect(b.inset(m.line(Line::Thick)), brad, th.accent);
        }
        x += b.w + m.gap(Space::Sm);
    }
    let right = r.right() - pad;
    let mut label_w = (right - x).max(0.0);
    if !look.detail.is_empty() {
        let dsize = m.size(TypeRole::Small);
        let want = c.measure(dsize, look.detail, TextStyle::Regular);
        // F-SDK-MP1: with `name_first` the name is measured first; the detail is left out when name and detail do not both fit on the line
        let dropped = look.name_first && c.measure(size, look.label, TextStyle::Regular) + want + m.gap(Space::Sm) > label_w;
        if !dropped {
            let dw = want.min(label_w / 2.0);
            let dt = fit(c, dsize, look.detail, TextStyle::Regular, dw);
            c.text(right - dw, r.y + ((r.h - dsize) / 2.0).max(0.0), dsize, if look.chosen && look.detail_muted { th.muted } else { th.dim }, &dt, TextStyle::Regular);
            label_w = (label_w - dw - m.gap(Space::Sm)).max(0.0);
        }
    }
    let t = fit(c, size, look.label, TextStyle::Regular, label_w);
    c.text(x, r.y + ((r.h - size) / 2.0).max(0.0), size, th.text, &t, TextStyle::Regular);
    let mut state = 0;
    if look.chosen {
        state |= Hit::SELECTED;
    }
    if look.check == Some(true) {
        state |= Hit::CHECKED;
    }
    if look.branch == Some(true) {
        state |= Hit::EXPANDED;
    }
    c.hit(r, Hit { action: look.action, name: if look.access.is_empty() { look.label.to_string() } else { look.access.to_string() }, role: Role::ListItem, state, value: look.detail.to_string() });
}

/// The footer line: "3 of 120", "3 of 120 · 2 chosen".
pub(crate) fn count_line(shown: usize, total: usize, chosen: usize, mode: Select) -> String {
    let mut s = format!("{shown} of {total}");
    if mode != Select::None && chosen > 0 {
        s.push_str(&format!(" · {chosen} chosen"));
    }
    s
}

/// The sentence when there are no rows.
pub(crate) fn empty_line(filter: &str, total: usize) -> String {
    if total == 0 {
        "Nothing here yet.".to_string()
    } else {
        format!("Nothing matches \"{filter}\".")
    }
}

/// Draw the footer and the empty sentence; returns nothing. Shared by the list and the tree.
pub(crate) fn draw_foot(c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, text: &str) {
    let size = m.size(TypeRole::Caption);
    let t = fit(c, size, text, TextStyle::Regular, area.w);
    c.text(area.x, area.y + ((area.h - size) / 2.0).max(0.0), size, th.dim, &t, TextStyle::Regular);
}

pub struct ListView {
    base: u32,
    items: Vec<Item>,
    pub pick: Pick,
    /// How the list draws itself (plain rows by default).
    pub style: ListStyle,
    /// A small heading over the rows of a [`ListStyle::Nav`] list ("LANGUAGES"); empty for none.
    pub heading: String,
    /// A button at the foot of the panel of a [`ListStyle::Nav`] list: its label and the action it sends (the app handles the action).
    pub foot_button: Option<(String, u32)>,
    /// A button at the right end of the search row: its label and the action it sends.
    pub top_button: Option<(String, u32)>,
    /// Buttons on the item under the cursor in a [`ListStyle::Cards`] list, the first at the right end: each a label and the action it sends.
    pub row_buttons: Vec<(String, u32)>,
    /// The host's clock in milliseconds, for the level display of the active card (0 draws it still).
    pub clock_ms: u64,
    /// Reduced motion: the spinners of the cards stand still.
    pub still: bool,
    /// The row button the person tapped last, as its item's id and the slot (`take_button` reads it).
    pending_button: Option<(String, usize)>,
    /// The name and placeholder of the search field ("Search"); a page with two lists names each field for what it searches.
    pub search_label: String,
    /// The filter looks only at the label, as one piece of text (case does not matter), not at the detail or the second line.
    pub name_only: bool,
    /// The line at the foot in place of the count the list makes ("3 of 12").
    pub foot_text: Option<String>,
    /// Rows can be put in another place by a finger: a long press picks a row up, the finger carries it (a mark shows where it would land), lifting drops it
    /// ([`ListView::take_dropped`]). A quick drag still scrolls. Off by default.
    pub reorder: bool,
    carry: Option<Carry>,
    /// F-SDK-8623: where each shown tile of a tile grid was drawn last: (row among the rows now shown, rectangle); a carried tile is aimed with these.
    tile_rects: Vec<(usize, Rect)>,
    dropped: Option<(String, String)>,
}

/// A row picked up by a long press: its id, where the finger went down and where it is now (pane coordinates).
struct Carry {
    from: String,
    start: (f32, f32),
    at: (f32, f32),
}

/// The alpha of the accent tint behind a chosen row of a nav list, and of the ring of the card under the cursor.
const TINT_ALPHA: u8 = 46;
const RING_ALPHA: u8 = 160;
/// The bars of the level display on the active card, and the height of the lowest, in tenths of the label size.
const ICON_BARS: usize = 4;
const ICON_LOW: f32 = 0.35;
/// The speed of the level display: radians per millisecond and the phase step between bars.
const ICON_SPEED: f32 = 0.004;
const ICON_PHASE: f32 = 1.7;
/// The spinner: its dots, how long the head takes to move one dot, and how much each dot behind the head fades (and the least it fades to).
const SPIN_DOTS: usize = 8;
const SPIN_STEP_MS: u64 = 100;
const SPIN_FADE: u8 = 28;
const SPIN_FLOOR: u8 = 40;

impl ListView {
    pub fn new(action_base: u32, mode: Select) -> ListView {
        ListView {
            base: action_base,
            items: Vec::new(),
            pick: Pick::new(mode),
            style: ListStyle::Rows,
            heading: String::new(),
            foot_button: None,
            top_button: None,
            row_buttons: Vec::new(),
            clock_ms: 0,
            still: false,
            pending_button: None,
            search_label: "Search".into(),
            name_only: false,
            foot_text: None,
            reorder: false,
            carry: None,
            tile_rects: Vec::new(),
            dropped: None,
        }
    }

    pub fn owns(&self, action: u32) -> bool {
        (self.base..self.base + ACTIONS).contains(&action) || (self.items.iter().any(|i| !i.buttons.is_empty()) && (self.base + A_BTN0..self.base + A_BTN0 + BUTTON_ACTIONS).contains(&action))
    }

    /// The row button that was tapped since the last call: the id of its item and the slot (its place in `Item::buttons`). The row becomes the cursor row.
    pub fn take_button(&mut self) -> Option<(String, usize)> {
        self.pending_button.take()
    }

    /// Replace the items. Chosen ids that are gone are dropped; the cursor stays on its row number.
    pub fn set_items(&mut self, items: Vec<Item>) {
        self.items = items;
        let ids: BTreeSet<&str> = self.items.iter().map(|i| i.id.as_str()).collect();
        self.pick.retain(&|id| ids.contains(id));
        let n = self.rows().len();
        self.pick.clamp(n);
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// The indexes of the items the filter keeps, in order.
    pub fn rows(&self) -> Vec<usize> {
        (0..self.items.len())
            .filter(|&i| {
                let it = &self.items[i];
                if it.heading {
                    // a heading shows over the whole list, not over what a search found
                    self.pick.filter().trim().is_empty()
                } else if it.pinned {
                    true
                } else if self.name_only {
                    let f = self.pick.filter().trim().to_lowercase();
                    f.is_empty() || it.label.to_lowercase().contains(&f)
                } else if it.sub.is_empty() { matches(self.pick.filter(), &it.label, &it.detail) } else { matches(self.pick.filter(), &it.label, &format!("{} {}", it.detail, it.sub)) }
            })
            .collect()
    }

    /// The labels now shown, for tests and screen readers.
    pub fn shown(&self) -> Vec<String> {
        self.rows().into_iter().map(|i| self.items[i].label.clone()).collect()
    }

    pub fn set_filter(&mut self, text: &str) {
        self.pick.set_filter(text);
    }

    /// The chosen ids, in the order of the items.
    pub fn selection(&self) -> Vec<String> {
        self.items.iter().filter(|i| self.pick.is_chosen(&i.id)).map(|i| i.id.clone()).collect()
    }

    /// The id of the row a row action (a tap, or the end of a drag) belongs to: the row as drawn now, counted from the first shown row.
    pub fn row_id(&self, action: u32) -> Option<String> {
        if !self.owns(action) || action - self.base < A_ROW0 {
            return None;
        }
        let row = self.pick.scroll + (action - self.base - A_ROW0) as usize;
        self.rows().get(row).map(|&i| self.items[i].id.clone())
    }

    /// Put the cursor on the row of this id, when it is shown (a list that was rebuilt keeps the cursor on the item that moved).
    pub fn cursor_to(&mut self, id: &str) -> bool {
        let rows = self.rows();
        match rows.iter().position(|&i| self.items[i].id == id) {
            Some(r) => {
                self.pick.cursor = r;
                true
            }
            None => false,
        }
    }

    pub fn select(&mut self, id: &str) -> bool {
        self.items.iter().any(|i| i.id == id) && self.pick.choose(id)
    }

    pub fn select_all_shown(&mut self) {
        let ids: Vec<String> = self.rows().into_iter().map(|i| self.items[i].id.clone()).collect();
        self.pick.choose_all(ids.iter().map(String::as_str));
    }

    /// The id under the cursor.
    pub fn cursor_id(&self) -> Option<&str> {
        let rows = self.rows();
        rows.get(self.pick.cursor).map(|&i| self.items[i].id.as_str())
    }

    pub fn take_activated(&mut self) -> Option<String> {
        self.pick.take_activated()
    }

    pub fn take_changed(&mut self) -> bool {
        self.pick.take_changed()
    }

    /// Typed or pasted text goes to the filter.
    pub fn text(&mut self, t: &str) {
        if self.pick.searchable {
            let f = format!("{}{}", self.pick.filter(), t);
            self.pick.set_filter(&f);
        }
    }

    pub fn wheel(&mut self, n: i32) {
        let len = self.rows().len();
        self.pick.scroll_by(n, len);
    }

    /// The wheel, and the steps the rows could not use: a list too short to scroll, or at the end the wheel turns towards, gives them back, so the
    /// page the list sits in can take them (zero: the list used them all).
    pub fn wheel_rest(&mut self, n: i32) -> i32 {
        let at = |p: &Pick| if p.lines.is_empty() { p.scroll as i64 } else { p.line_of(p.scroll) as i64 };
        let before = at(&self.pick);
        self.wheel(n);
        let moved = before - at(&self.pick);
        (n as i64 - moved).clamp(i32::MIN as i64, i32::MAX as i64) as i32
    }

    /// Where the rows were drawn last, in the coordinates of the canvas the list was drawn on (a list inside a scrolled page is in the page's).
    pub fn rows_area(&self) -> Rect {
        self.pick.area
    }

    /// A finger's gesture: a drag over the rows scrolls them; on a reorderable list a long press picks a row up and the held finger carries it. True when it was used.
    pub fn gesture(&mut self, g: &Gesture) -> bool {
        if self.reorder {
            if let Some(used) = self.carry_gesture(g) {
                return used;
            }
        }
        let n = self.rows().len();
        self.pick.drag(g, n)
    }

    /// The place (counted from the first row of the filtered list) of the row under a point of the rows' area; the leftover below the last whole row counts as that row.
    fn row_at(&self, x: f32, y: f32) -> Option<usize> {
        let a = self.pick.area;
        if self.style == ListStyle::Tiles {
            // F-SDK-8623: a tile grid is aimed by the rectangles the last draw gave each tile and heading
            return self.tile_rects.iter().find(|(_, r)| r.contains(x, y)).map(|(k, _)| *k);
        }
        if !a.contains(x, y) || self.pick.pitch <= 0.0 || !self.pick.lines.is_empty() {
            return None;
        }
        let shown = (((y - a.y) / self.pick.pitch).floor() as usize).min(self.pick.visible_rows.max(1) - 1);
        let k = self.pick.scroll + shown;
        (k < self.rows().len()).then_some(k)
    }

    fn carry_gesture(&mut self, g: &Gesture) -> Option<bool> {
        match *g {
            Gesture::LongPress { x, y } => {
                let rows = self.rows();
                let item = &self.items[*rows.get(self.row_at(x, y)?)?];
                if item.heading {
                    return None;
                }
                self.carry = Some(Carry { from: item.id.clone(), start: (x, y), at: (x, y) });
                Some(true)
            }
            Gesture::HeldDrag { dx, dy } => {
                let c = self.carry.as_mut()?;
                c.at = (c.start.0 + dx, c.start.1 + dy);
                let y = c.at.1;
                // at the edge of the rows the list goes on by a row for each move, so a row out of sight can be the target
                let (a, edge) = (self.pick.area, self.pick.pitch / 2.0);
                if self.style == ListStyle::Tiles {
                    // F-SDK-8623: in a tile grid the list goes on by a whole line
                    let first = self.pick.line_of(self.pick.scroll);
                    if y < a.y + edge && first > 0 {
                        self.pick.scroll = self.pick.lines[first - 1].0;
                    } else if y > a.bottom() - edge && first + 1 < self.pick.lines.len() {
                        self.pick.scroll = self.pick.lines[first + 1].0;
                    }
                    return Some(true);
                }
                let max = self.rows().len().saturating_sub(self.pick.visible_rows.max(1));
                if y < a.y + edge && self.pick.scroll > 0 {
                    self.pick.scroll -= 1;
                } else if y > a.bottom() - edge && self.pick.scroll < max {
                    self.pick.scroll += 1;
                }
                Some(true)
            }
            Gesture::HeldDragEnd { dx, dy } => {
                let mut c = self.carry.take()?;
                c.at = (c.start.0 + dx, c.start.1 + dy);
                let to = self.target_of(&c);
                if let Some(to) = to {
                    self.dropped = Some((c.from, to));
                }
                Some(true)
            }
            _ => None,
        }
    }

    fn target_of(&self, c: &Carry) -> Option<String> {
        let k = self.row_at(c.at.0, c.at.1)?;
        let id = &self.items[*self.rows().get(k)?].id;
        (*id != c.from).then(|| id.clone())
    }

    /// The place of the first row drawn (counted from the first row the filter keeps) and how many rows the last draw had room for.
    pub fn first_row(&self) -> usize {
        self.pick.scroll
    }
    pub fn rows_that_fit(&self) -> usize {
        self.pick.visible_rows
    }

    /// The id of the row a finger carries now (a long press picked it up), if any.
    pub fn carrying(&self) -> Option<&str> {
        self.carry.as_ref().map(|c| c.from.as_str())
    }

    /// The id of the row the carried one would land on (before it, or in it when it is a heading), if the finger is over another row.
    pub fn drop_target(&self) -> Option<String> {
        self.carry.as_ref().and_then(|c| self.target_of(c))
    }

    /// The row that was carried and the row it was lifted over: given once, at the lift.
    pub fn take_dropped(&mut self) -> Option<(String, String)> {
        self.dropped.take()
    }

    pub fn action(&mut self, a: u32) -> bool {
        if !self.owns(a) {
            return false;
        }
        match a - self.base {
            A_SEARCH => {}
            A_CLEAR => self.pick.set_filter(""),
            A_ALL => self.select_all_shown(),
            A_NONE => self.pick.clear_choice(),
            r if r >= A_BTN0 => {
                let k = (r - A_BTN0) as usize;
                let row = self.pick.scroll + k / MAX_ROW_BUTTONS;
                let rows = self.rows();
                if let Some(&i) = rows.get(row) {
                    self.pick.cursor = row;
                    self.pending_button = Some((self.items[i].id.clone(), k % MAX_ROW_BUTTONS));
                }
            }
            r if r >= A_ROW0 => {
                let row = self.pick.scroll + (r - A_ROW0) as usize;
                let rows = self.rows();
                if let Some(&i) = rows.get(row) {
                    self.pick.cursor = row;
                    let id = self.items[i].id.clone();
                    if self.pick.mode == Select::Multi {
                        self.pick.toggle(&id);
                    } else {
                        self.pick.activate(&id);
                    }
                }
            }
            _ => {}
        }
        true
    }

    /// Returns whether the key was used.
    pub fn key(&mut self, k: UiKey) -> bool {
        if k == UiKey::Esc && self.carry.is_some() {
            // Esc puts a carried row down where it was
            self.carry = None;
            return true;
        }
        let rows = self.rows();
        match k {
            UiKey::Up => self.pick.step_line(-1, rows.len()),
            UiKey::Down => self.pick.step_line(1, rows.len()),
            UiKey::Left if self.style == ListStyle::Tiles => self.pick.step(-1, rows.len()),
            UiKey::Right if self.style == ListStyle::Tiles => self.pick.step(1, rows.len()),
            UiKey::Home | UiKey::End | UiKey::PageUp | UiKey::PageDown => return self.pick.jump(k, rows.len()),
            UiKey::Enter => {
                let Some(&i) = rows.get(self.pick.cursor) else { return false };
                let id = self.items[i].id.clone();
                self.pick.activate(&id);
            }
            UiKey::Char(' ') if self.pick.filter().is_empty() && self.pick.mode == Select::Multi => {
                let Some(&i) = rows.get(self.pick.cursor) else { return false };
                let id = self.items[i].id.clone();
                self.pick.toggle(&id);
            }
            other => {
                if !self.pick.filter_key(other) {
                    return false;
                }
                let n = self.rows().len();
                self.pick.clamp(n);
            }
        }
        true
    }

    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let style = self.style;
        if style != ListStyle::Cards {
            widgets::panel(c, th, m, area);
        }
        let (xs, sm, md) = (m.gap(Space::Xs), m.gap(Space::Sm), m.gap(Space::Md));
        let inner = if style == ListStyle::Cards { area } else { area.inset(md) };
        let mut top = inner.y;
        if !self.heading.is_empty() {
            let cap = m.size(TypeRole::Caption);
            let t = fit(c, cap, &self.heading, TextStyle::Bold, inner.w);
            c.text(inner.x + sm, top, cap, th.dim, &t, TextStyle::Bold);
            top += cap + md;
        }
        if self.pick.searchable {
            let extra = self.top_button.as_ref().map(|(l, a)| (l.as_str(), *a));
            top += draw_search(c, th, m, Rect::new(inner.x, top, inner.w, inner.h), &self.pick, self.base, extra, &self.search_label);
        }
        let foot = m.size(TypeRole::Caption) + xs;
        let mut bottom = inner.bottom() - foot;
        let foot_button = if style == ListStyle::Nav { self.foot_button.clone() } else { None };
        if foot_button.is_some() {
            bottom -= m.control_h() + sm;
        }
        let list = Rect::new(inner.x, top, inner.w, (bottom - top).max(0.0));
        let rows = self.rows();
        if style == ListStyle::Tiles {
            self.draw_tiles(c, th, m, list, &rows);
            return;
        }
        let row_h = if style == ListStyle::Cards { card_height(m) } else { m.control_h() };
        let gap = if style == ListStyle::Cards { sm } else { xs };
        self.pick.visible_rows = ((list.h / (row_h + gap)).floor() as usize).max(1);
        self.pick.visible_rows = self.pick.visible_rows.min(MAX_ROWS as usize);
        self.pick.area = list;
        self.pick.pitch = row_h + gap;
        let n = rows.len();
        self.pick.clamp(n);
        if n == 0 {
            let size = m.size(TypeRole::Body);
            let t = fit(c, size, &empty_line(self.pick.filter(), self.items.len()), TextStyle::Regular, list.w);
            c.text(list.x, list.y + xs, size, th.dim, &t, TextStyle::Regular);
        }
        let only_pinned = !self.pick.filter().is_empty() && n > 0 && rows.iter().all(|&i| self.items[i].pinned) && self.items.iter().any(|i| !i.pinned);
        let mut y = list.y;
        for (k, &i) in rows.iter().enumerate().skip(self.pick.scroll).take(self.pick.visible_rows) {
            let it = &self.items[i];
            let action = self.base + A_ROW0 + (k - self.pick.scroll) as u32;
            let (chosen, cursor) = (self.pick.is_chosen(&it.id), k == self.pick.cursor);
            let r = Rect::new(list.x, y, list.w, row_h);
            match style {
                ListStyle::Rows => {
                    let look = RowLook { label: &it.label, detail: &it.detail, access: "", depth: 0, branch: None, check: (self.pick.mode == Select::Multi).then_some(chosen), chosen, cursor, action, hover: false, detail_muted: false, name_first: false };
                    item_row(c, th, m, r, &look);
                }
                ListStyle::Nav => nav_row(c, th, m, r, it, chosen, action),
                // a tile grid is drawn by `draw_tiles`, never row by row
                ListStyle::Tiles => {}
                ListStyle::Cards => {
                    let mut buttons: Vec<(String, u32)> = if cursor { self.row_buttons.clone() } else { Vec::new() };
                    if !it.buttons.is_empty() {
                        // the first label is the leftmost; card_row places the first of its list at the right end
                        let screen = (k - self.pick.scroll) * MAX_ROW_BUTTONS;
                        buttons = it.buttons.iter().enumerate().map(|(s, l)| (l.clone(), self.base + A_BTN0 + (screen + s) as u32)).rev().collect();
                    }
                    let spin = it.spin && !self.still;
                    card_row(c, th, m, r, it, (chosen, cursor), action, &buttons, self.clock_ms, spin);
                }
            }
            y += row_h + gap;
        }
        self.draw_carry(c, th, m, list, row_h, gap);
        if only_pinned && y + m.size(TypeRole::Body) <= list.bottom() {
            // everything the filter looks at is hidden: say so under the entries that stay
            let size = m.size(TypeRole::Body);
            let t = fit(c, size, &empty_line(self.pick.filter(), self.items.len()), TextStyle::Regular, list.w);
            c.text(list.x + m.gap(Space::Sm), y + xs, size, th.dim, &t, TextStyle::Regular);
        }
        if let Some((label, action)) = foot_button {
            let w = widgets::button_width(c, m, &label).min(inner.w);
            widgets::button(c, th, m, Rect::new(inner.x, inner.bottom() - foot - m.control_h(), w, m.control_h()), &label, action, false);
        }
        if style != ListStyle::Cards {
            let text = if let Some(t) = &self.foot_text {
                t.clone()
            } else if style == ListStyle::Nav && n > self.pick.visible_rows {
                format!("{}\u{2013}{} of {}", self.pick.scroll + 1, (self.pick.scroll + self.pick.visible_rows).min(n), n)
            } else {
                count_line(n, self.items.len(), self.pick.chosen().len(), self.pick.mode)
            };
            draw_foot(c, th, m, Rect::new(inner.x, inner.bottom() - foot, inner.w, foot), &text);
        }
    }
}

impl ListView {
    /// The lines of a tile grid: a heading is a line of its own, the tiles between headings go `cols` to a line.
    fn tile_lines(&self, rows: &[usize], cols: usize) -> Vec<(usize, usize)> {
        let mut lines = Vec::new();
        let mut k = 0;
        while k < rows.len() {
            if self.items[rows[k]].heading {
                lines.push((k, 1));
                k += 1;
                continue;
            }
            let mut len = 0;
            while len < cols && k + len < rows.len() && !self.items[rows[k + len]].heading {
                len += 1;
            }
            lines.push((k, len));
            k += len;
        }
        lines
    }

    /// The [`ListStyle::Tiles`] draw: the lines that fit from the scroll, each tile with the first of its buttons as the primary action.
    fn draw_tiles(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, list: Rect, rows: &[usize]) {
        use crate::storetile::{draw_store_tile, progress_of, tile_cols, tile_height, tile_width, StoreTile, TilePrimary, TileStatus};
        let (xs, gap) = (m.gap(Space::Xs), m.gap(Space::Md));
        let cols = tile_cols(m, list.w);
        let (tw, tile_h, head_h) = (tile_width(m, list.w, cols), tile_height(m), m.control_h());
        self.pick.lines = self.tile_lines(rows, cols);
        let n = rows.len();
        self.pick.pitch = tile_h + gap;
        self.pick.area = list;
        let height_of = |lines: &[(usize, usize)], li: usize, items: &[Item]| if items[rows[lines[li].0]].heading { head_h } else { tile_h };
        // how many lines fit from line `first` (at least one), and how many rows they hold (at most MAX_ROWS)
        let fit_from = |lines: &[(usize, usize)], first: usize, items: &[Item]| -> (usize, usize) {
            let (mut used, mut v, mut shown) = (0.0f32, 0usize, 0usize);
            while first + v < lines.len() {
                let li = first + v;
                let h = height_of(lines, li, items);
                let more = lines[li].1;
                if v > 0 && (used + h > list.h + 0.5 || shown + more > MAX_ROWS as usize) {
                    break;
                }
                used += h + gap;
                shown += more;
                v += 1;
            }
            (v, shown)
        };
        self.pick.scroll = self.pick.scroll.min(n.saturating_sub(1));
        if std::mem::take(&mut self.pick.reveal_pending) && n > 0 {
            // a key moved the cursor: bring its line into view with the heights as they are drawn
            let cl = self.pick.line_of(self.pick.cursor.min(n - 1));
            let mut first = self.pick.line_of(self.pick.scroll);
            if cl < first {
                first = cl;
            } else {
                while first < cl && cl >= first + fit_from(&self.pick.lines, first, &self.items).0 {
                    first += 1;
                }
            }
            self.pick.scroll = self.pick.lines[first].0;
        }
        let first = self.pick.line_of(self.pick.scroll);
        let (v, shown) = fit_from(&self.pick.lines, first, &self.items);
        self.pick.vlines = v.max(1);
        self.pick.visible_rows = shown.max(1);
        self.pick.clamp(n);
        if n == 0 {
            let size = m.size(TypeRole::Body);
            let t = fit(c, size, &empty_line(self.pick.filter(), self.items.len()), TextStyle::Regular, list.w);
            c.text(list.x, list.y + xs, size, th.dim, &t, TextStyle::Regular);
            return;
        }
        let first = self.pick.line_of(self.pick.scroll);
        let mut y = list.y;
        self.tile_rects.clear();
        for li in first..(first + self.pick.vlines).min(self.pick.lines.len()) {
            let (start, len) = self.pick.lines[li];
            let h = height_of(&self.pick.lines, li, &self.items);
            for j in 0..len {
                let k = start + j;
                let it = &self.items[rows[k]];
                let screen = k - self.pick.scroll;
                let action = self.base + A_ROW0 + screen as u32;
                let (chosen, cursor) = (self.pick.is_chosen(&it.id), k == self.pick.cursor);
                let r = Rect::new(list.x + j as f32 * (tw + gap), y, if it.heading { list.w } else { tw }, h);
                self.tile_rects.push((k, r));
                if it.heading {
                    heading_row(c, th, m, r, it, (chosen, cursor), action);
                    continue;
                }
                let state = it.state.unwrap_or(TileStatus::NotInstalled);
                let mut tile = StoreTile::new(&it.label, state, action);
                tile.icon = if it.icon.is_empty() { "apps" } else { &it.icon };
                tile.about = &it.sub;
                tile.status = &it.detail;
                tile.no_chip = it.state.is_none() && it.detail.is_empty();
                tile.progress = if state == TileStatus::Installing { progress_of(&it.detail) } else { None };
                tile.open_name = &it.label;
                tile.open_role = Role::ListItem;
                tile.chosen = chosen;
                tile.cursor = cursor;
                let name = it.buttons.first().map(|b| format!("{b} {}", it.label)).unwrap_or_default();
                if let Some(b) = it.buttons.first().filter(|_| state != TileStatus::Installing) {
                    tile.primary = Some(TilePrimary { label: b, name: &name, action: self.base + A_BTN0 + (screen * MAX_ROW_BUTTONS) as u32, enabled: true });
                }
                draw_store_tile(c, th, m, r, &tile);
            }
            y += h + gap;
        }
        if self.reorder {
            self.draw_carry_tiles(c, th, m, gap);
        }
    }

    /// F-SDK-8623: while a tile is carried it is tinted, the tile under the finger gets a line on its left edge (the carried one lands before it) and a heading
    /// an outline (it lands last in that group).
    fn draw_carry_tiles(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, gap: f32) {
        let Some(carry) = &self.carry else { return };
        let rows = self.rows();
        let rect_of = |id: &str| -> Option<(Rect, bool)> {
            let k = rows.iter().position(|&i| self.items[i].id == id)?;
            let (_, r) = self.tile_rects.iter().find(|(kk, _)| *kk == k)?;
            Some((*r, self.items[rows[k]].heading))
        };
        if let Some((r, _)) = rect_of(&carry.from) {
            c.rrect(r, m.tokens.radius_for(Radius::Md, r.h), [th.accent[0], th.accent[1], th.accent[2], TINT_ALPHA]);
        }
        let Some(to) = self.target_of(carry) else { return };
        let Some((r, heading)) = rect_of(&to) else { return };
        if heading {
            c.outline(r, m.tokens.radius_for(Radius::Md, r.h), m.line(Line::Thick), th.accent);
        } else {
            let x = r.x - gap / 2.0;
            c.line(x, r.y, x, r.bottom(), m.line(Line::Thick), th.accent);
        }
    }
}

impl ListView {
    /// While a row is carried: the carried row is tinted, and the row under the finger is marked, a line on its top edge (the carried row lands before it) or an
    /// outline round a heading (it lands last in that group).
    fn draw_carry(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, list: Rect, row_h: f32, gap: f32) {
        let Some(carry) = &self.carry else { return };
        let rows = self.rows();
        let rect_of = |k: usize| -> Option<Rect> {
            let shown = k.checked_sub(self.pick.scroll).filter(|s| *s < self.pick.visible_rows)?;
            Some(Rect::new(list.x, list.y + shown as f32 * (row_h + gap), list.w, row_h))
        };
        if let Some(k) = rows.iter().position(|&i| self.items[i].id == carry.from) {
            if let Some(r) = rect_of(k) {
                c.rrect(r, m.tokens.radius_for(Radius::Md, r.h), [th.accent[0], th.accent[1], th.accent[2], TINT_ALPHA]);
            }
        }
        let Some(to) = self.target_of(carry) else { return };
        let Some(k) = rows.iter().position(|&i| self.items[i].id == to) else { return };
        let Some(r) = rect_of(k) else { return };
        if self.items[rows[k]].heading {
            c.outline(r, m.tokens.radius_for(Radius::Md, r.h), m.line(Line::Thick), th.accent);
        } else {
            let y = r.y - gap / 2.0;
            c.line(r.x, y, r.right(), y, m.line(Line::Thick), th.accent);
        }
    }
}

/// The height of a line of text as a multiple of its size.
const CARD_LINE: f32 = 1.35;
/// The width of the gutter of a card (the number or the level display), in text sizes.
const CARD_GUTTER_EM: f32 = 3.0;

/// The height of a card: two lines of text and the padding, never under a finger.
/// The height one card of a [`ListStyle::Cards`] list takes with its gap: what an app counts when it gives a cards list its room.
pub fn card_pitch(m: &Metrics) -> f32 {
    card_height(m) + m.gap(Space::Sm)
}

fn card_height(m: &Metrics) -> f32 {
    let text = m.size(TypeRole::Body) * CARD_LINE + m.size(TypeRole::Small) * CARD_LINE;
    (text + 2.0 * m.gap(Space::Sm)).max(m.min_target() + 2.0 * m.gap(Space::Xs)).max(m.control_h())
}

/// Whether the skin marks the chosen row with a filled tonal container and no glow (the Material family), instead of a tint of the accent and a ring.
fn selection_is_tonal(m: &Metrics) -> bool {
    use crate::effects::{State, Variant};
    use crate::skin::Class;
    let s = m.skin.rules().resolve(Class::Row, Variant::Any, State::Selected);
    s.fill.is_some() && s.glow.is_none()
}

/// A row of a nav list: the bold label, the count at the right; the chosen one is tinted and ringed in the accent.
fn nav_row(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, it: &Item, chosen: bool, action: u32) {
    let rad = m.tokens.radius_for(Radius::Md, r.h);
    if chosen {
        if selection_is_tonal(m) {
            // a tonal container (Material): the skin's selected-row fill, no ring; the label and count read in the accent on it
            widgets::surface_class(c, th, m, r, th.card_sel, Radius::Md, false, crate::skin::Class::Row);
        } else {
            c.rrect(r, rad, [th.accent[0], th.accent[1], th.accent[2], TINT_ALPHA]);
            c.outline(r, rad, m.tokens.focus_width(), th.accent);
        }
    }
    let size = m.size(TypeRole::Label);
    let pad = m.gap(Space::Md) + m.gap(Space::Xxs);
    let ink = if chosen { th.accent } else { th.text };
    let mut right = r.right() - pad;
    if !it.detail.is_empty() {
        let dsize = m.size(TypeRole::Small);
        let dw = c.measure(dsize, &it.detail, TextStyle::Regular);
        c.text(right - dw, r.y + ((r.h - dsize) / 2.0).max(0.0), dsize, if chosen { th.accent } else { th.dim }, &it.detail, TextStyle::Regular);
        right -= dw + m.gap(Space::Sm);
    }
    let t = fit(c, size, &it.label, TextStyle::Bold, (right - r.x - pad).max(0.0));
    c.text(r.x + pad, r.y + ((r.h - size) / 2.0).max(0.0), size, ink, &t, TextStyle::Bold);
    c.hit(r, Hit { action, name: it.label.clone(), role: Role::ListItem, state: if chosen { Hit::SELECTED } else { 0 }, value: it.detail.clone() });
}

/// The colour of swatch `n` (from 1) of the look: its accent, ok, amber, error, cyan, magenta, text and muted colours in turn.
pub fn swatch_color(th: &Theme, n: u8) -> [u8; 4] {
    match (n.max(1) - 1) % SWATCHES {
        0 => th.accent,
        1 => th.ok,
        2 => th.amber,
        3 => th.err,
        4 => th.cyan,
        5 => th.magenta,
        6 => th.text,
        _ => th.muted,
    }
}

/// How many colours a swatch has.
pub const SWATCHES: u8 = 8;

/// A heading row of a cards list: no card, the number (a fold mark) and the bold accent label, the detail (a count) at the right; the cursor rings it.
fn heading_row(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, it: &Item, (chosen, cursor): (bool, bool), action: u32) {
    let rad = m.tokens.radius_for(Radius::Md, r.h);
    c.hit(r, Hit { action, name: it.label.clone(), role: Role::ListItem, state: if chosen { Hit::SELECTED } else { 0 }, value: it.detail.clone() });
    if cursor {
        c.outline(r, rad, m.line(Line::Normal), [th.accent[0], th.accent[1], th.accent[2], RING_ALPHA]);
    }
    let (body, small) = (m.size(TypeRole::Label), m.size(TypeRole::Small));
    let pad = m.gap(Space::Lg);
    let mut x = r.x + pad + m.em(CARD_GUTTER_EM);
    if !it.number.is_empty() {
        c.text(r.x + pad, r.y + (r.h - small) / 2.0, small, th.dim, &it.number, TextStyle::Mono);
    }
    if it.swatch > 0 {
        let d = m.gap(Space::Md);
        c.rrect(Rect::new(x, r.y + (r.h - d) / 2.0, d, d), d / 2.0, swatch_color(th, it.swatch));
        x += d + m.gap(Space::Sm);
    }
    let mut right = r.right() - pad;
    if !it.detail.is_empty() {
        let dw = c.measure(small, &it.detail, TextStyle::Regular).min((right - x).max(0.0) / 2.0);
        let t = fit(c, small, &it.detail, TextStyle::Regular, dw);
        c.text(right - dw, r.y + (r.h - small) / 2.0, small, th.dim, &t, TextStyle::Regular);
        right -= dw + m.gap(Space::Sm);
    }
    let t = fit(c, body, &it.label, TextStyle::Bold, (right - x).max(0.0));
    c.text(x, r.y + (r.h - body) / 2.0, body, th.accent, &t, TextStyle::Bold);
}

/// A spinner: dots on a ring, the head bright and the tail fading behind it. The head is where the clock puts it (one step every `SPIN_STEP_MS`).
fn spinner(c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, clock_ms: u64) {
    let size = m.size(TypeRole::Body);
    let dot = m.gap(Space::Xxs).max(1.0);
    let radius = (size - dot) / 2.0;
    let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
    let head = (clock_ms / SPIN_STEP_MS) as usize % SPIN_DOTS;
    for k in 0..SPIN_DOTS {
        let behind = (k + SPIN_DOTS - head) % SPIN_DOTS;
        let fade = (u8::MAX as usize).saturating_sub(behind * SPIN_FADE as usize).max(SPIN_FLOOR as usize) as u8;
        let a = (k as f32 / SPIN_DOTS as f32) * std::f32::consts::TAU;
        let (x, y) = (cx + radius * a.cos() - dot / 2.0, cy + radius * a.sin() - dot / 2.0);
        c.rrect(Rect::new(x, y, dot, dot), dot / 2.0, [th.accent[0], th.accent[1], th.accent[2], fade]);
    }
}

/// One card: the number (or the level display when it is the active one), the bold label, the second line, the detail, and under the cursor the
/// row buttons at the right end. `(chosen, cursor)` says whether the card is chosen and whether the cursor is on it.
#[allow(clippy::too_many_arguments)]
fn card_row(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, it: &Item, (chosen, cursor): (bool, bool), action: u32, buttons: &[(String, u32)], clock_ms: u64, spin: bool) {
    if it.heading {
        heading_row(c, th, m, r, it, (chosen, cursor), action);
        return;
    }
    let rad = widgets::surface_class(c, th, m, r, if chosen || cursor { th.card_sel } else { th.card }, Radius::Md, false, crate::skin::Class::Row);
    widgets::state_layer(c, th, m, r, rad, action, th.text, false);
    // the card's own region first: the buttons drawn on it after are on top of it (the last region under a point wins)
    c.hit(r, Hit { action, name: it.label.clone(), role: Role::ListItem, state: if chosen { Hit::SELECTED } else { 0 }, value: it.detail.clone() });
    if cursor {
        c.outline(r, rad, m.line(Line::Normal), [th.accent[0], th.accent[1], th.accent[2], RING_ALPHA]);
    }
    let (body, small) = (m.size(TypeRole::Body), m.size(TypeRole::Small));
    let pad = m.gap(Space::Lg);
    let gutter = m.em(CARD_GUTTER_EM);
    // the number, or the level display of the card that is on
    let (a, b) = crate::effects::accent_pair(m, th);
    if it.active {
        let bw = m.gap(Space::Xs);
        let step = bw + m.gap(Space::Xxs);
        let base = r.y + r.h / 2.0 + body / 2.0;
        for k in 0..ICON_BARS {
            let wave = ((clock_ms as f32 * ICON_SPEED) + k as f32 * ICON_PHASE).sin().abs();
            let h = body * (ICON_LOW + (1.0 - ICON_LOW) * wave);
            let col = crate::effects::blend(a, b, k as f32 / (ICON_BARS - 1) as f32);
            crate::effects::bar(c, m, th, Rect::new(r.x + pad + k as f32 * step, base - h, bw, h), m.radius(Radius::Sm), col);
        }
    } else if spin {
        spinner(c, th, m, Rect::new(r.x + pad, r.y, gutter, r.h), clock_ms);
    } else if !it.number.is_empty() {
        c.text(r.x + pad, r.y + (r.h - small) / 2.0, small, th.dim, &it.number, TextStyle::Mono);
    }
    let mut x = r.x + pad + gutter;
    let mut right = r.right() - pad;
    // the card's mark before the label, when it has one (a connection's test dot, F-SDK-4801): the same round swatch a heading draws
    if it.swatch > 0 {
        let d = m.gap(Space::Md);
        c.rrect(Rect::new(x, r.y + (r.h - d) / 2.0, d, d), d / 2.0, swatch_color(th, it.swatch));
        x += d + m.gap(Space::Sm);
    }
    // the buttons, the first at the right end
    for (label, act) in buttons {
        let bh = m.min_target().min(r.h - m.gap(Space::Xs));
        let bw = widgets::button_width(c, m, label).min((right - x).max(0.0));
        widgets::button(c, th, m, Rect::new(right - bw, r.y + (r.h - bh) / 2.0, bw, bh), label, *act, false);
        right -= bw + m.gap(Space::Sm);
    }
    // the detail (what the person should know about it) beside them, when there is room
    if !it.detail.is_empty() {
        let dw = c.measure(small, &it.detail, TextStyle::Regular).min((right - x).max(0.0) / 2.0);
        if dw > 0.0 {
            let t = fit(c, small, &it.detail, TextStyle::Regular, dw);
            c.text(right - dw, r.y + (r.h - small) / 2.0, small, th.dim, &t, TextStyle::Regular);
            right -= dw + m.gap(Space::Sm);
        }
    }
    let avail = (right - x).max(0.0);
    let line = body * CARD_LINE;
    let top = r.y + (r.h - line - small * CARD_LINE) / 2.0;
    let name = fit(c, body, &it.label, TextStyle::Bold, avail);
    c.text(x, top, body, if it.active { th.ok } else { th.text }, &name, TextStyle::Bold);
    if !it.sub.is_empty() {
        let sub = fit(c, small, &it.sub, TextStyle::Regular, avail);
        c.text(x, top + line, small, th.dim, &sub, TextStyle::Regular);
    }
}
