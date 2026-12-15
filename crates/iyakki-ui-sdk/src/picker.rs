//! `Picker`: a select / dropdown with a search (F-SDK-600). The closed picker is one field that shows the chosen option; pressing it opens a modal
//! panel over the pane with a title, a [`crate::listview::ListView`] (single choice, search field, wheel, finger drag) and Cancel. It replaces the
//! stand-in the apps had: a `ListView` inside a `Dialog`.
//!
//! ```text
//! let mut p = Picker::new(700, "Model");  p.set_options(vec![Item::new("a", "Alpha"), ..]);  p.set_value("a");
//! event(Action): if p.owns(a) { if let PickerEvent::Chosen(id) = p.action(a) { .. } }
//! event(Key):    if p.is_open() { match p.key(k) { PickerEvent::Chosen(id) => .., _ => {} } return }  else Enter/Space/Down open it
//! event(Text):   p.text(&t)        event(Wheel): p.wheel(n)        event(Gesture): p.gesture(&g)
//! view:          let used = p.draw(c, th, &metrics, field_rect, pane_rect)   // draw it last: the open panel covers the pane
//! ```
//!
//! The search field is shown only when there are more than [`SEARCH_FROM`] options (`search_from` changes that). While the panel is open it takes
//! every key: Up and Down move, Enter chooses, typing filters, Esc clears the filter and then closes. A tap on the backdrop closes it. The panel
//! keeps the cursor on the chosen option when it opens. A disabled picker draws dimmed and never opens.
//!
//! Option groups (2026-12-02): an item made with `Item::with_heading` labels the options after it and is never a choice. The cursor steps over it,
//! Enter and a tap on it do nothing (the panel stays open) and `set_value` refuses its id.

use std::cell::RefCell;
use std::rc::Rc;

use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
use crate::chatview::wrap;
use crate::event::{Gesture, UiKey};
use crate::geom::Rect;
use crate::listview::{self, Item, ListView, Select};
use crate::modal::{panel_width, scrim};
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::{Line, Radius, Space};
use crate::widgets;

/// With this many options or fewer the panel has no search field.
pub const SEARCH_FROM: usize = 7;
/// The most option rows the panel asks room for before it scrolls.
const WANT_ROWS: usize = 8;
/// F-SDK-7800: a many-choice picker names up to this many chosen options in its closed field and counts them beyond.
const MULTI_NAMED: usize = 2;
const A_FIELD: u32 = 0;
const A_BACKDROP: u32 = 1;
const A_CANCEL: u32 = 2;
const A_LIST: u32 = 8;
/// How many action numbers a picker uses from its base.
pub const ACTIONS: u32 = A_LIST + listview::ACTIONS;

/// What a key, a tap or a finger on a picker meant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickerEvent {
    None,
    /// The panel opened.
    Opened,
    /// The panel closed without a choice.
    Closed,
    /// The option with this id was chosen (the panel is closed and the value is now this one).
    Chosen(String),
}

/// A select with a searchable panel.
pub struct Picker {
    base: u32,
    /// The name the screen reader says (and the panel's title).
    pub label: String,
    /// Shown in the closed field when nothing is chosen.
    pub placeholder: String,
    /// The search field shows when there are more options than this.
    pub search_from: usize,
    /// Draw as dimmed and never open.
    pub disabled: bool,
    /// Draw the closed field with the focus ring (the app owns the focus).
    pub focused: bool,
    /// F-SDK-7800: draw the open list as a drop-down under the field (above it when there is no room below) instead of the modal panel; a tap outside it
    /// or Esc closes it and it has no Cancel button. To remove: delete this field and `draw_dropdown`.
    pub dropdown: bool,
    multi: bool,
    open: bool,
    /// Shared: the open panel is drawn at the end of the frame by a closure (`Canvas::defer`) that holds the same list (F-SDK-1260).
    list: Rc<RefCell<ListView>>,
    value: Option<String>,
    changed: bool,
}

impl Picker {
    pub fn new(action_base: u32, label: &str) -> Picker {
        Picker {
            base: action_base,
            label: label.into(),
            placeholder: "Choose".into(),
            search_from: SEARCH_FROM,
            disabled: false,
            focused: false,
            dropdown: false,
            multi: false,
            open: false,
            list: Rc::new(RefCell::new(ListView::new(action_base + A_LIST, Select::Single))),
            value: None,
            changed: false,
        }
    }

    pub fn owns(&self, a: u32) -> bool {
        (self.base..self.base + ACTIONS).contains(&a)
    }

    /// Replace the options. A value that is no longer among them is dropped.
    pub fn set_options(&mut self, items: Vec<Item>) {
        self.list.borrow_mut().set_items(items);
        if let Some(v) = &self.value {
            if !self.list.borrow().items().iter().any(|i| &i.id == v) {
                self.value = None;
                self.changed = true;
            }
        }
        let searchable = self.list.borrow().items().len() > self.search_from;
        self.list.borrow_mut().pick.searchable = searchable;
    }

    /// A copy of the options (the list is shared with the open panel, so a borrow of it cannot be handed out).
    pub fn options(&self) -> Vec<Item> {
        self.list.borrow().items().to_vec()
    }

    /// Choose `id` without the panel (a saved value). False when no option has that id.
    pub fn set_value(&mut self, id: &str) -> bool {
        if !self.list.borrow().items().iter().any(|i| i.id == id && !i.heading) {
            return false;
        }
        if self.value.as_deref() != Some(id) {
            self.value = Some(id.to_string());
            self.changed = true;
        }
        self.list.borrow_mut().select(id);
        true
    }

    /// F-SDK-7800: make this a many-choice picker: a tap flips an option (a check mark shows on each chosen one), the panel stays open, and Done closes it.
    /// `values` says what is chosen. To remove: delete the many-choice methods, the `multi` field and the Done label.
    pub fn set_multi(&mut self, on: bool) {
        self.multi = on;
        self.list.borrow_mut().pick.mode = if on { Select::Multi } else { Select::Single };
        self.value = None;
    }

    /// The chosen ids: all of them in a many-choice picker (in the order of the options), the one value in the other kind.
    pub fn values(&self) -> Vec<String> {
        if self.multi {
            self.list.borrow().selection()
        } else {
            self.value.iter().cloned().collect()
        }
    }

    /// Choose exactly these ids in a many-choice picker (an id that is no option, or a heading, is skipped).
    pub fn set_values(&mut self, ids: &[String]) {
        if !self.multi {
            return;
        }
        self.list.borrow_mut().pick.clear_choice();
        for id in ids {
            if self.list.borrow().items().iter().any(|i| &i.id == id && !i.heading) {
                self.list.borrow_mut().select(id);
            }
        }
        self.list.borrow_mut().take_changed();
        self.changed = true;
    }

    pub fn value(&self) -> Option<&str> {
        self.value.as_deref()
    }

    /// The label of the chosen option, or empty.
    pub fn value_label(&self) -> String {
        if self.multi {
            let list = self.list.borrow();
            let ids = list.selection();
            return if ids.len() > MULTI_NAMED {
                format!("{} chosen", ids.len())
            } else {
                ids.iter().filter_map(|id| list.items().iter().find(|i| &i.id == id)).map(|i| i.label.clone()).collect::<Vec<_>>().join(", ")
            };
        }
        let list = self.list.borrow();
        self.value.as_deref().and_then(|v| list.items().iter().find(|i| i.id == v)).map(|i| i.label.clone()).unwrap_or_default()
    }

    /// Did the value change since the last call (by the person or by `set_options`)?
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The filter text typed in the open panel.
    pub fn filter(&self) -> String {
        self.list.borrow().pick.filter().to_string()
    }

    /// The labels of the options the filter keeps now (for tests and screen readers).
    pub fn shown(&self) -> Vec<String> {
        self.list.borrow().shown()
    }

    /// Open the panel: the filter is empty and the cursor is on the chosen option.
    pub fn open(&mut self) -> PickerEvent {
        if self.disabled || self.open {
            return PickerEvent::None;
        }
        self.open = true;
        self.list.borrow_mut().set_filter("");
        let at = self.value.as_deref().and_then(|v| self.list.borrow().rows().iter().position(|&i| self.list.borrow().items()[i].id == v));
        self.list.borrow_mut().pick.cursor = at.unwrap_or(0);
        let n = self.list.borrow().rows().len();
        self.list.borrow_mut().pick.step(0, n);
        self.settle(1);
        PickerEvent::Opened
    }

    pub fn close(&mut self) -> PickerEvent {
        if !self.open {
            return PickerEvent::None;
        }
        self.open = false;
        PickerEvent::Closed
    }

    /// Is the row at this place of the shown rows a group heading?
    fn heading_row(&self, row: usize) -> bool {
        self.list.borrow().rows().get(row).is_some_and(|&i| self.list.borrow().items()[i].heading)
    }

    /// Move the cursor off a group heading, in `dir` (+1 down, -1 up); at the end of the list it turns back. Stays on a heading only when every
    /// shown row is one.
    fn settle(&mut self, mut dir: i64) {
        let n = self.list.borrow().rows().len();
        for _ in 0..=n {
            if !self.heading_row(self.list.borrow().pick.cursor) {
                return;
            }
            let before = self.list.borrow().pick.cursor;
            self.list.borrow_mut().pick.step(dir, n);
            if self.list.borrow().pick.cursor == before {
                dir = -dir;
            }
        }
    }

    fn pick(&mut self) -> PickerEvent {
        let activated = self.list.borrow_mut().take_activated();
        match activated {
            Some(id) if self.list.borrow().items().iter().any(|i| i.id == id && i.heading) => {
                // a group heading is a label, not a choice: the panel stays open with the cursor on an option
                self.settle(1);
                PickerEvent::None
            }
            Some(_) if self.multi => PickerEvent::None,
            Some(id) => {
                self.open = false;
                if self.value.as_deref() != Some(id.as_str()) {
                    self.value = Some(id.clone());
                    self.changed = true;
                }
                PickerEvent::Chosen(id)
            }
            None => PickerEvent::None,
        }
    }

    pub fn action(&mut self, a: u32) -> PickerEvent {
        if !self.owns(a) {
            return PickerEvent::None;
        }
        match a - self.base {
            A_FIELD => {
                if self.open {
                    self.close()
                } else {
                    self.open()
                }
            }
            A_BACKDROP | A_CANCEL => self.close(),
            _ => {
                if !self.open {
                    return PickerEvent::None;
                }
                self.list.borrow_mut().action(a);
                if self.multi && self.list.borrow_mut().take_changed() {
                    self.changed = true;
                }
                self.pick()
            }
        }
    }

    /// A key. The open panel takes every key; the closed picker answers Enter, Space, Up and Down by opening (the app decides who has the focus).
    pub fn key(&mut self, k: UiKey) -> PickerEvent {
        if !self.open {
            return match k {
                UiKey::Enter | UiKey::Char(' ') | UiKey::Down | UiKey::Up => self.open(),
                _ => PickerEvent::None,
            };
        }
        match k {
            UiKey::Esc => {
                if self.list.borrow().pick.filter().is_empty() {
                    self.close()
                } else {
                    self.list.borrow_mut().key(UiKey::Esc);
                    PickerEvent::None
                }
            }
            UiKey::Enter if self.multi => {
                let at = self.list.borrow().cursor_id().map(str::to_string);
                if let Some(id) = at {
                    if !self.list.borrow().items().iter().any(|i| i.id == id && i.heading) {
                        self.list.borrow_mut().pick.toggle(&id);
                        self.list.borrow_mut().take_changed();
                        self.changed = true;
                    }
                }
                PickerEvent::None
            }
            UiKey::Enter => {
                self.list.borrow_mut().key(UiKey::Enter);
                self.pick()
            }
            UiKey::Home => {
                self.list.borrow_mut().pick.cursor = 0;
                let n = self.list.borrow().rows().len();
                self.list.borrow_mut().pick.step(0, n);
                self.settle(1);
                PickerEvent::None
            }
            UiKey::End => {
                let n = self.list.borrow().rows().len();
                self.list.borrow_mut().pick.cursor = n.saturating_sub(1);
                self.list.borrow_mut().pick.step(0, n);
                self.settle(-1);
                PickerEvent::None
            }
            UiKey::PageUp | UiKey::PageDown => {
                let n = self.list.borrow().rows().len();
                let d = self.list.borrow().pick.visible_rows.max(1) as i64;
                self.list.borrow_mut().pick.step(if k == UiKey::PageUp { -d } else { d }, n);
                self.settle(if k == UiKey::PageUp { -1 } else { 1 });
                PickerEvent::None
            }
            other => {
                self.list.borrow_mut().key(other);
                if self.multi && self.list.borrow_mut().take_changed() {
                    self.changed = true;
                }
                self.settle(if other == UiKey::Up { -1 } else { 1 });
                PickerEvent::None
            }
        }
    }

    /// Typed, pasted or composed text goes to the search while the panel is open.
    pub fn text(&mut self, t: &str) {
        if self.open {
            self.list.borrow_mut().text(t);
        }
    }

    pub fn wheel(&mut self, n: i32) {
        if self.open {
            self.list.borrow_mut().wheel(n);
        }
    }

    /// A finger dragging over the option rows scrolls them. True when it was used.
    pub fn gesture(&mut self, g: &Gesture) -> bool {
        self.open && self.list.borrow_mut().gesture(g)
    }

    /// Draw the closed field in `field` (its height is at least the smallest target) and, when open, the panel over `pane`. Returns the field's
    /// rectangle. Draw the picker after the rest of the pane: the open panel covers it.
    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, field: Rect, pane: Rect) -> Rect {
        let used = self.draw_field(c, th, m, field);
        if self.open && self.dropdown {
            self.draw_dropdown(c, th, m, used, pane);
        } else if self.open {
            self.draw_panel(c, th, m, pane);
        }
        used
    }

    fn draw_field(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, field: Rect) -> Rect {
        let r = Rect::new(field.x, field.y, field.w, field.h.max(m.min_target()));
        let ring = self.focused || self.open;
        widgets::input_box(c, th, m, r, ring);
        let size = m.size(TypeRole::Label);
        let pad = m.gap(Space::Md) + m.gap(Space::Xxs);
        let chev = size * 0.8;
        let max_w = (r.w - 2.0 * pad - chev - m.gap(Space::Sm)).max(0.0);
        let shown = self.value_label();
        let (text, ink) = if shown.is_empty() { (self.placeholder.as_str(), th.dim) } else { (shown.as_str(), if self.disabled { th.dim } else { th.text }) };
        let t = fit(c, size, text, TextStyle::Regular, max_w);
        c.text(r.x + pad, r.y + ((r.h - size) / 2.0).max(0.0), size, ink, &t, TextStyle::Regular);
        // the chevron: down when closed, up when open
        let (cx, cy, w) = (r.right() - pad - chev / 2.0, r.y + r.h / 2.0, m.line(Line::Thick));
        let k = chev / 4.0;
        if self.open {
            c.line(cx - chev / 2.0, cy + k, cx, cy - k, w, th.muted);
            c.line(cx, cy - k, cx + chev / 2.0, cy + k, w, th.muted);
        } else {
            c.line(cx - chev / 2.0, cy - k, cx, cy + k, w, th.muted);
            c.line(cx, cy + k, cx + chev / 2.0, cy - k, w, th.muted);
        }
        let mut state = 0;
        if self.open {
            state |= Hit::EXPANDED;
        }
        if self.disabled {
            state |= Hit::DISABLED;
        }
        let name = if self.label.trim().is_empty() { "Choose".to_string() } else { self.label.clone() };
        c.hit(r, Hit { action: self.base + A_FIELD, name, role: Role::Button, state, value: shown });
        r
    }

    /// F-SDK-7800: the open list under the field (above it when there is not room below), as wide as the field. A transparent backdrop over the pane takes a tap
    /// outside the list and closes the picker. A many-choice picker has a Done button at the bottom of it.
    fn draw_dropdown(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, field: Rect, pane: Rect) {
        c.hit(pane, Hit::new(self.base + A_BACKDROP, "Behind the dialog", Role::Button));
        let (md, sm, xs) = (m.gap(Space::Md), m.gap(Space::Sm), m.gap(Space::Xs));
        let row_h = m.control_h();
        let rows = self.list.borrow().items().len().clamp(2, WANT_ROWS);
        let search = if self.list.borrow().pick.searchable { m.control_h() + sm } else { 0.0 };
        let foot = m.size(TypeRole::Caption) + xs;
        let done_h = if self.multi { m.control_h() + sm } else { 0.0 };
        let want = 2.0 * md + search + rows as f32 * (row_h + xs) + foot + done_h;
        let below = (pane.bottom() - field.bottom() - xs).max(0.0);
        let above = (field.y - pane.y - xs).max(0.0);
        let (h, y) = if want <= below || below >= above { (want.min(below), field.bottom() + xs) } else { (want.min(above), field.y - xs - want.min(above)) };
        let outer = Rect::new(field.x, y, field.w.min(pane.w), h);
        let list_h = (outer.h - done_h).max(0.0);
        self.list.borrow_mut().draw(c, th, m, Rect::new(outer.x, outer.y, outer.w, list_h));
        if self.multi && outer.h >= done_h {
            let bh = m.control_h();
            widgets::button(c, th, m, Rect::new(outer.x + md, outer.bottom() - bh - xs, (outer.w - 2.0 * md).max(0.0), bh), "Done", self.base + A_CANCEL, true);
        }
    }

    /// The modal panel over `pane`. When `pane` is the whole canvas it is drawn last on the app's whole surface (`Canvas::defer`, as the dialogs are),
    /// outside every clip and offset of the pane that holds the field, and its backdrop and rows are the top layer for a tap (F-SDK-1260).
    fn draw_panel(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, pane: Rect) {
        let panel = Panel { list: Rc::clone(&self.list), base: self.base, label: self.label.clone(), multi: self.multi };
        if crate::modal::is_whole(c, pane) {
            let (th, m) = (*th, *m);
            c.defer(Box::new(move |root| {
                let (w, h) = root.size();
                panel.draw(root, &th, &m, Rect::new(0.0, 0.0, w, h));
            }));
        } else {
            panel.draw(c, th, m, pane);
        }
    }
}

/// What the open panel needs to draw itself after the frame: the shared list and the few fields it reads.
struct Panel {
    list: Rc<RefCell<ListView>>,
    base: u32,
    label: String,
    multi: bool,
}

impl Panel {
    fn draw(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, pane: Rect) {
        scrim(c, th, pane, self.base + A_BACKDROP);
        let (st, margin, pad, sm, xs) = (m.size(TypeRole::Title), m.gap(Space::Md), m.gap(Space::Lg), m.gap(Space::Sm), m.gap(Space::Xs));
        let w = panel_width(m, pane);
        let iw = (w - 2.0 * pad).max(0.0);
        let lt = m.leading(st);
        let bh = m.control_h().max(m.size(TypeRole::Label) + 2.0 * sm);
        let row_h = m.control_h();
        let rows = self.list.borrow().items().len().clamp(2, WANT_ROWS);
        let search = if self.list.borrow().pick.searchable { m.control_h() + sm } else { 0.0 };
        let foot = m.size(TypeRole::Caption) + xs;
        let list_want = 2.0 * m.gap(Space::Md) + search + rows as f32 * (row_h + xs) + foot;
        let list_min = 2.0 * m.gap(Space::Md) + search + row_h + xs + foot;
        let avail = (pane.h - 2.0 * margin).max(0.0);
        // the title is the first to go when the pane is small
        let title_h = |on: bool| if on { lt + sm } else { 0.0 };
        let chrome = |on: bool| 2.0 * pad + title_h(on) + sm + bh;
        let show_title = chrome(true) + list_min <= avail;
        let h = (chrome(show_title) + list_want).min(avail);
        let outer = Rect::new(pane.x + (pane.w - w) / 2.0, pane.y + (pane.h - h) / 2.0, w, h);
        widgets::surface_class(c, th, m, outer, th.panel, Radius::Lg, true, crate::skin::Class::Picker);
        let (x, mut y) = (outer.x + pad, outer.y + pad);
        if show_title {
            let title = wrap(c, st, TextStyle::Bold, &self.label, iw).into_iter().next().unwrap_or_default();
            let title = fit(c, st, &title, TextStyle::Bold, iw);
            c.text(x, y, st, th.text, &title, TextStyle::Bold);
            y += title_h(true);
        }
        let list_h = (outer.bottom() - pad - bh - sm - y).max(0.0);
        self.list.borrow_mut().draw(c, th, m, Rect::new(x, y, iw, list_h));
        let by = outer.bottom() - pad - bh;
        widgets::button(c, th, m, Rect::new(x, by, iw, bh), if self.multi { "Done" } else { "Cancel" }, self.base + A_CANCEL, self.multi);
    }
}
