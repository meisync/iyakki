//! `ContextMenu`: a popup of named items (F-SDK-621, shared widget W11). It opens at a point (a right click, a long press, a button) and
//! stays inside the area it is drawn in: it opens below the point when there is room, else above it, else it is pushed up; it is as wide as its
//! longest label and as high as its items need. A menu with more items than the area has room for shows a window of them that follows the
//! cursor, the wheel and a finger drag.
//!
//! ```text
//! let mut m = ContextMenu::new(600);
//! event(Gesture):  if m.open_on_long_press(&g, area, vec![MenuItem::new("copy", "Copy"), MenuItem::new("del", "Delete").danger()]) { return }
//! event(Action):   if m.owns(a) { match m.action(a) { MenuEvent::Picked(id) => .., MenuEvent::Closed => .., MenuEvent::None => {} } }
//! event(Key):      if m.is_open() { match m.key(k) { .. } return }        // an open menu takes every key
//! view:            m.set_hover(cx.hover.action); m.draw(c, th, &metrics, area);     // last, over everything else
//! ```
//!
//! The menu only reports which item the person chose (the item's id); it never does anything itself. A disabled item is drawn dimmed, is named in
//! the screen reader's tree with the `DISABLED` state and does nothing when it is tapped or reached by the keyboard; a danger item is drawn in the
//! error colour. The tap on the backdrop (the whole area behind the menu) closes it, and does not reach the controls under it.
//!
//! Separators and sub-menus (F-SDK-624, 2026-12-02): `MenuItem::separated()` draws a thin line above the item (it is not a row, so the keyboard and
//! the window do not see it); `MenuItem::submenu(children)` makes an item that opens a list of its own in the same popup (a touch screen has no
//! room for a second popup beside it): the list starts with a `Back` item, Right or Enter (or a tap) on the item goes in, Left, Esc or `Back` goes
//! back up (Esc at the top closes), a chosen leaf reports its own id and closes the whole menu, and the menu reports nothing when a sub-menu opens.
//! A sub-menu with no children is an ordinary item; the depth is at most [`MAX_DEPTH`] (a deeper one is not entered).
//!
//! Keys: Down and Tab move to the next enabled item, Up to the one before (they wrap); Home and End go to the first and last; a letter goes to the
//! next enabled item that starts with it; Enter and Space choose the item the keyboard is on; Esc closes. A menu that is open takes every key.

use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
use crate::event::{Gesture, UiKey};
use crate::geom::Rect;
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::{Radius, Space};
use crate::widgets;

/// The most items a menu keeps, and how many action numbers it uses from its base: the backdrop, then one per item.
pub const MAX_ITEMS: usize = 32;
pub const ACTIONS: u32 = MAX_ITEMS as u32 + 1;
const A_BACKDROP: u32 = 0;
const A_ITEM0: u32 = 1;
/// The narrowest a menu is, in text sizes.
const EM_MIN: f32 = 10.0;
/// The longest label and id kept.
const MAX_LABEL: usize = 120;
/// F-SDK-624: how many sub-menus deep a menu goes.
pub const MAX_DEPTH: usize = 3;
/// F-SDK-624: the id of the item that goes back up one level (a real id never holds a NUL).
const BACK_ID: &str = "\u{0}back";

/// One entry of the menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuItem {
    /// What the app is told when the item is chosen.
    pub id: String,
    pub label: String,
    pub enabled: bool,
    /// Drawn in the error colour: the item destroys something.
    pub danger: bool,
    /// F-SDK-624: a thin line is drawn above the item (a group boundary).
    pub separated: bool,
    /// F-SDK-624: the items of the sub-menu this item opens (empty: an ordinary item).
    pub children: Vec<MenuItem>,
}

impl MenuItem {
    pub fn new(id: &str, label: &str) -> MenuItem {
        MenuItem { id: id.chars().take(MAX_LABEL).collect(), label: label.chars().filter(|c| !c.is_control()).take(MAX_LABEL).collect(), enabled: true, danger: false, separated: false, children: Vec::new() }
    }

    pub fn disabled(mut self) -> MenuItem {
        self.enabled = false;
        self
    }

    pub fn danger(mut self) -> MenuItem {
        self.danger = true;
        self
    }

    /// F-SDK-624: draw a thin line above this item.
    pub fn separated(mut self) -> MenuItem {
        self.separated = true;
        self
    }

    /// F-SDK-624: make this item open a sub-menu of `children` (at most [`MAX_ITEMS`] minus the `Back` item).
    pub fn submenu(mut self, children: Vec<MenuItem>) -> MenuItem {
        self.children = children.into_iter().take(MAX_ITEMS - 1).collect();
        self
    }

    fn is_back(&self) -> bool {
        self.id == BACK_ID
    }
}

/// What a tap or a key on the menu meant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuEvent {
    None,
    /// The item with this id was chosen; the menu is closed.
    Picked(String),
    /// The person turned the menu down (Esc or a tap outside); it is closed.
    Closed,
}

#[derive(Clone, Debug)]
pub struct ContextMenu {
    base: u32,
    items: Vec<MenuItem>,
    open: Option<(f32, f32)>,
    cursor: usize,
    /// The first item in the window and how many the last drawing showed.
    top: usize,
    shown: usize,
    hover: Option<u32>,
    /// Where the menu was drawn last, for a finger dragging over it.
    placed: Rect,
    row_h: f32,
    drag_from: Option<usize>,
    /// Just opened: the first drawing puts the cursor in view.
    fresh: bool,
    /// F-SDK-624: the levels above the one shown: their items and where the cursor was.
    stack: Vec<(Vec<MenuItem>, usize)>,
}

impl ContextMenu {
    pub fn new(action_base: u32) -> ContextMenu {
        ContextMenu { base: action_base, items: Vec::new(), open: None, cursor: 0, top: 0, shown: 1, hover: None, placed: Rect::default(), row_h: 1.0, drag_from: None, fresh: false, stack: Vec::new() }
    }

    pub fn owns(&self, a: u32) -> bool {
        a >= self.base && a < self.base + ACTIONS
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn items(&self) -> &[MenuItem] {
        &self.items
    }

    /// F-SDK-624: how many sub-menus deep the shown list is (0 at the top).
    pub fn depth(&self) -> usize {
        self.stack.len()
    }

    /// The item the keyboard is on.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Open the menu at a point of the area (the corner nearest the point is where it grows from). No items, or none that can be chosen,
    /// opens nothing. Returns whether it opened.
    pub fn open_at(&mut self, x: f32, y: f32, items: Vec<MenuItem>) -> bool {
        let items: Vec<MenuItem> = items.into_iter().take(MAX_ITEMS).collect();
        let Some(first) = items.iter().position(|i| i.enabled) else {
            self.close();
            return false;
        };
        self.items = items;
        self.stack.clear();
        self.open = Some((if x.is_finite() { x } else { 0.0 }, if y.is_finite() { y } else { 0.0 }));
        self.cursor = first;
        self.top = 0;
        self.drag_from = None;
        self.fresh = true;
        true
    }

    /// A long press inside `area` opens the menu at the finger (what a touch screen does for a right click). Returns whether it did.
    pub fn open_on_long_press(&mut self, g: &Gesture, area: Rect, items: Vec<MenuItem>) -> bool {
        match *g {
            Gesture::LongPress { x, y } if area.contains(x, y) => self.open_at(x, y, items),
            _ => false,
        }
    }

    pub fn close(&mut self) {
        self.open = None;
        self.drag_from = None;
        self.stack.clear();
    }

    /// F-SDK-624: show the children of item `i` (with `Back` first). False when it has none, is disabled or the depth limit is reached.
    fn enter(&mut self, i: usize) -> bool {
        let Some(it) = self.items.get(i).filter(|it| it.enabled && !it.children.is_empty()) else { return false };
        if self.stack.len() >= MAX_DEPTH {
            return false;
        }
        let mut kids = vec![MenuItem::new(BACK_ID, "Back")];
        kids.extend(it.children.iter().cloned());
        let first = kids.iter().position(|k| k.enabled && !k.is_back()).unwrap_or(0);
        let parent = std::mem::replace(&mut self.items, kids);
        self.stack.push((parent, i));
        self.cursor = first;
        self.top = 0;
        self.drag_from = None;
        self.fresh = true;
        true
    }

    /// F-SDK-624: go up one level, the cursor back on the item that opened it. False at the top.
    fn back(&mut self) -> bool {
        let Some((items, at)) = self.stack.pop() else { return false };
        self.items = items;
        self.cursor = at.min(self.items.len().saturating_sub(1));
        self.top = 0;
        self.drag_from = None;
        self.fresh = true;
        true
    }

    /// The pointer's hit region (`cx.hover.action`) so the item under it is lit.
    pub fn set_hover(&mut self, action: Option<u32>) {
        self.hover = action;
    }

    fn next_enabled(&self, from: usize, step: i64) -> Option<usize> {
        let n = self.items.len() as i64;
        (1..=n).map(|k| (from as i64 + step * k).rem_euclid(n) as usize).find(|&i| self.items[i].enabled)
    }

    fn pick(&mut self, i: usize) -> MenuEvent {
        match self.items.get(i) {
            Some(it) if it.enabled && it.is_back() => {
                self.back();
                MenuEvent::None
            }
            Some(it) if it.enabled && !it.children.is_empty() && self.stack.len() < MAX_DEPTH => {
                self.enter(i);
                MenuEvent::None
            }
            Some(it) if it.enabled && !it.children.is_empty() => MenuEvent::None,
            Some(it) if it.enabled => {
                let id = it.id.clone();
                self.close();
                MenuEvent::Picked(id)
            }
            _ => MenuEvent::None,
        }
    }

    /// A tap on the backdrop or on an item.
    pub fn action(&mut self, a: u32) -> MenuEvent {
        if !self.owns(a) || self.open.is_none() {
            return MenuEvent::None;
        }
        if a == self.base + A_BACKDROP {
            self.close();
            return MenuEvent::Closed;
        }
        let i = (a - self.base - A_ITEM0) as usize;
        if i < self.items.len() {
            self.cursor = i;
        }
        self.pick(i)
    }

    /// Every key while the menu is open (a closed menu says `None` and the key is the app's).
    pub fn key(&mut self, k: UiKey) -> MenuEvent {
        if self.open.is_none() || self.items.is_empty() {
            return MenuEvent::None;
        }
        match k {
            UiKey::Esc => {
                if self.back() {
                    return MenuEvent::None;
                }
                self.close();
                return MenuEvent::Closed;
            }
            UiKey::Right => {
                self.enter(self.cursor);
                return MenuEvent::None;
            }
            UiKey::Left => {
                self.back();
                return MenuEvent::None;
            }
            UiKey::Enter | UiKey::Char(' ') => return self.pick(self.cursor),
            UiKey::Down | UiKey::Tab => self.cursor = self.next_enabled(self.cursor, 1).unwrap_or(self.cursor),
            UiKey::Up => self.cursor = self.next_enabled(self.cursor, -1).unwrap_or(self.cursor),
            UiKey::Home => self.cursor = self.items.iter().position(|i| i.enabled).unwrap_or(self.cursor),
            UiKey::End => self.cursor = self.items.iter().rposition(|i| i.enabled).unwrap_or(self.cursor),
            UiKey::Char(c) => {
                let c = c.to_lowercase().next().unwrap_or(c);
                let n = self.items.len();
                if let Some(i) = (1..=n).map(|k| (self.cursor + k) % n).find(|&i| self.items[i].enabled && self.items[i].label.to_lowercase().starts_with(c)) {
                    self.cursor = i;
                }
            }
            _ => {}
        }
        self.reveal();
        MenuEvent::None
    }

    fn reveal(&mut self) {
        let rows = self.shown.max(1);
        if self.cursor < self.top {
            self.top = self.cursor;
        } else if self.cursor >= self.top + rows {
            self.top = self.cursor + 1 - rows;
        }
        self.top = self.top.min(self.items.len().saturating_sub(rows));
    }

    /// The wheel moves the window of items (positive is towards the first). True when the menu is open.
    pub fn wheel(&mut self, n: i32) -> bool {
        if self.open.is_none() {
            return false;
        }
        let max = self.items.len().saturating_sub(self.shown.max(1));
        self.top = (self.top as i64 - n as i64).clamp(0, max as i64) as usize;
        true
    }

    /// A finger dragging over the menu moves the window of items. True when the gesture was the menu's.
    pub fn gesture(&mut self, g: &Gesture) -> bool {
        if self.open.is_none() {
            return false;
        }
        match *g {
            Gesture::DragStart { x, y } => {
                self.drag_from = self.placed.contains(x, y).then_some(self.top);
                self.drag_from.is_some()
            }
            Gesture::Drag { dy, .. } | Gesture::DragEnd { dy, .. } => match self.drag_from {
                Some(from) => {
                    let max = self.items.len().saturating_sub(self.shown.max(1));
                    self.top = (from as i64 + (-dy / self.row_h.max(1.0)).round() as i64).clamp(0, max as i64) as usize;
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

    /// Where the menu goes: its rectangle in `area` for an anchor point, the rows it shows and the height of a row.
    fn place(&self, c: &mut dyn Canvas, m: &Metrics, area: Rect, anchor: (f32, f32)) -> (Rect, usize, f32) {
        let (sl, margin, pad) = (m.size(TypeRole::Label), m.gap(Space::Md), m.gap(Space::Sm));
        let row_h = m.min_target().max(sl + 2.0 * m.gap(Space::Sm));
        let chev = m.em(1.0);
        let widest = self.items.iter().map(|i| c.measure(sl, &i.label, TextStyle::Regular) + if i.children.is_empty() { 0.0 } else { chev }).fold(0.0f32, f32::max);
        let room_w = (area.w - 2.0 * margin).max(0.0);
        let w = (widest + 2.0 * (m.gap(Space::Md) + pad)).max(m.em(EM_MIN)).min(room_w);
        let room_h = (area.h - 2.0 * margin).max(0.0);
        let fit_rows = (((room_h - 2.0 * pad) / row_h).floor() as usize).max(1);
        let rows = self.items.len().min(fit_rows).max(1);
        let h = (rows as f32 * row_h + 2.0 * pad).min(area.h);
        let x = anchor.0.clamp(area.x + margin, (area.right() - margin - w).max(area.x + margin)).min((area.right() - w).max(area.x));
        let ay = anchor.1;
        let y = if ay + h <= area.bottom() - margin {
            ay.max(area.y + margin)
        } else if ay - h >= area.y + margin {
            ay - h
        } else {
            (area.bottom() - margin - h).max(area.y)
        };
        let y = y.min((area.bottom() - h).max(area.y));
        (Rect::new(x, y, w, h), rows, row_h)
    }

    /// Draw the backdrop over the whole `area` and the menu where it was opened. Nothing when the menu is closed.
    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let Some(anchor) = self.open else { return };
        if self.items.is_empty() {
            return;
        }
        c.hit(area, Hit::new(self.base + A_BACKDROP, "Close menu", Role::Button));
        let (rect, rows, row_h) = self.place(c, m, area, anchor);
        self.placed = rect;
        self.shown = rows;
        self.row_h = row_h;
        if std::mem::take(&mut self.fresh) {
            self.reveal();
        }
        self.top = self.top.min(self.items.len().saturating_sub(rows));
        widgets::surface_class(c, th, m, rect, th.panel, Radius::Md, true, crate::skin::Class::Menu);
        let (sl, pad) = (m.size(TypeRole::Label), m.gap(Space::Sm));
        let inner_w = (rect.w - 2.0 * pad).max(0.0);
        let mut y = rect.y + pad;
        for i in self.top..(self.top + rows).min(self.items.len()) {
            let it = &self.items[i];
            let r = Rect::new(rect.x + pad, y, inner_w, row_h);
            let action = self.base + A_ITEM0 + i as u32;
            let lit = it.enabled && (i == self.cursor || self.hover == Some(action));
            if lit {
                let rad = m.tokens.radius_for(Radius::Sm, r.h);
                if m.skin.layers.any() {
                    // a skin with state layers lifts the item with its veil, not with a tint of its own
                    widgets::state_layer(c, th, m, r, rad, action, th.text, true);
                } else {
                    c.rrect(r, rad, th.card_sel);
                }
                if i == self.cursor {
                    c.outline(r, rad, m.tokens.focus_width(), th.accent);
                }
            }
            let ink = if !it.enabled {
                th.dim
            } else if it.danger {
                th.err
            } else {
                th.text
            };
            let sub = !it.children.is_empty();
            let room = (r.w - 2.0 * m.gap(Space::Md) - if sub { m.em(1.0) } else { 0.0 }).max(0.0);
            let t = fit(c, sl, &it.label, TextStyle::Regular, room);
            c.text(r.x + m.gap(Space::Md), r.y + ((r.h - sl) / 2.0).max(0.0), sl, ink, &t, TextStyle::Regular);
            if sub {
                // F-SDK-624: a chevron at the right edge says "opens a list"
                let (cx, cy, k) = (r.right() - m.gap(Space::Md) - m.em(0.25), r.y + r.h / 2.0, m.em(0.25));
                c.line(cx - k, cy - k, cx, cy, m.line(crate::tokens::Line::Thick), ink);
                c.line(cx, cy, cx - k, cy + k, m.line(crate::tokens::Line::Thick), ink);
            }
            if it.separated && i != self.top {
                // F-SDK-624: the group boundary: a thin line on the top edge of the row
                let hair = m.line(crate::tokens::Line::Hair);
                c.rect(Rect::new(r.x + m.gap(Space::Md), r.y - hair / 2.0, (r.w - 2.0 * m.gap(Space::Md)).max(0.0), hair), th.dim);
            }
            let name = if sub { format!("{}, submenu", it.label) } else { it.label.clone() };
            c.hit(r, Hit::new(action, name, Role::Button).with_state(if it.enabled { 0 } else { Hit::DISABLED }));
            y += row_h;
        }
    }
}
