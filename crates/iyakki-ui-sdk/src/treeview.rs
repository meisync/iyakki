//! `TreeView`: nested items (folders, groups, outlines) as a component an SDK app places in its layout, with a search filter, expanding and
//! collapsing, and selection (none, one, or many). The same shape as [`crate::listview::ListView`] and the same parts underneath.
//!
//! ```text
//! event(Action): if tree.owns(a) { tree.action(a) }     event(Key): if tree.key(k) { return }      event(Text(t)): tree.text(&t)
//! event(Wheel):  tree.wheel(n)
//! view:          tree.draw(c, th, &metrics, rect)       what the person chose: tree.selection(), tree.take_activated()
//! ```
//! Every node has an id (the app's own key, unique in the tree: when two share one, the first is used), a label, an optional detail, and
//! children. A tap on a branch's arrow, Right and Left open and close it; a tap on the row, or Enter, activates it. With a filter, a
//! node is shown when it or anything below it matches, and the branches on the way are shown open (what the person had open is kept and
//! comes back when the filter is cleared). In a many-choice tree a node is chosen on its own: choosing a branch does not choose what is
//! below it.

use std::collections::BTreeSet;

use crate::canvas::{fit, Canvas, TextStyle};
use crate::event::UiKey;
use crate::geom::Rect;
use crate::listview::{count_line, draw_foot, draw_search, empty_line, item_row, matches, Pick, RowLook, Select, A_ROW0, ACTIONS, MAX_ROWS};
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::Space;
use crate::widgets;

/// The deepest nesting that is drawn and followed (a guard against a tree that loops through a bug).
pub const MAX_DEPTH: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub id: String,
    pub label: String,
    pub detail: String,
    /// Words the filter also reads but the row does not show (the search finds a page by what it is about, not only by its name).
    pub keywords: String,
    pub children: Vec<Node>,
    /// F-SDK-8701: a pinned root stays in the tree whatever the filter says (closed when nothing below it matches), as `Item::pinned` does in a `ListView`.
    pub pinned: bool,
}

impl Node {
    pub fn leaf(id: &str, label: &str) -> Node {
        Node { id: id.into(), label: label.into(), detail: String::new(), keywords: String::new(), children: Vec::new(), pinned: false }
    }

    pub fn branch(id: &str, label: &str, children: Vec<Node>) -> Node {
        Node { id: id.into(), label: label.into(), detail: String::new(), keywords: String::new(), children, pinned: false }
    }

    /// Words the filter reads but the row does not draw.
    pub fn with_keywords(mut self, words: &str) -> Node {
        self.keywords = words.into();
        self
    }

    /// F-SDK-8701: keep this node in the tree under any filter.
    pub fn pinned(mut self) -> Node {
        self.pinned = true;
        self
    }

    pub fn with_detail(mut self, detail: &str) -> Node {
        self.detail = detail.into();
        self
    }
}

/// One row now shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub label: String,
    pub detail: String,
    pub depth: usize,
    /// None for a leaf; Some(open) for a branch.
    pub branch: Option<bool>,
    /// The id of the row's parent (empty at the top).
    pub parent: String,
}

pub struct TreeView {
    base: u32,
    roots: Vec<Node>,
    open: BTreeSet<String>,
    pub pick: Pick,
    /// The filter reads only the labels (F-SDK-5702): the detail (a count) and the hidden keywords are not searched, as `ListView::name_only` does.
    /// Off by default, so every tree that exists keeps what it had.
    pub name_only: bool,
    /// The name of the search field for a screen reader (F-SDK-5701 names it `Filter chats`); `Search` until an app sets it.
    pub search_label: String,
    /// The action of the row the pointer is over, when the app knows (`UiCx::hovering`): that row is drawn lit.
    pub hover_action: Option<u32>,
    /// F-SDK-8701: a small heading over the rows ("LANGUAGES"); empty for none. To remove: this field and its three uses in `draw`.
    pub heading: String,
    /// F-SDK-8701: a button at the foot of the panel, above the foot text: its label and the action it sends (the app's own, not one the tree owns).
    pub foot_button: Option<(String, u32)>,
    /// F-SDK-8701: the foot text instead of the count line (`3 of 40`); None keeps the count.
    pub foot_text: Option<String>,
    /// F-SDK-8701: the detail of the chosen row (a count) is read in the muted ink, which reads at 4.5 to 1 on the chosen row's fill in every Material flavour. Off by default so every
    /// tree that exists keeps its picture. To remove: this field and its use in `draw`.
    pub chosen_detail_muted: bool,
}

fn any_match(n: &Node, filter: &str, depth: usize, name_only: bool) -> bool {
    let own = if name_only { matches(filter, &n.label, "") } else { matches(filter, &n.label, &format!("{} {}", n.detail, n.keywords)) };
    own || (depth < MAX_DEPTH && n.children.iter().any(|c| any_match(c, filter, depth + 1, name_only)))
}

fn count(n: &Node, depth: usize) -> usize {
    1 + if depth < MAX_DEPTH { n.children.iter().map(|c| count(c, depth + 1)).sum() } else { 0 }
}

impl TreeView {
    pub fn new(action_base: u32, mode: Select) -> TreeView {
        TreeView { base: action_base, roots: Vec::new(), open: BTreeSet::new(), pick: Pick::new(mode), name_only: false, search_label: "Search".into(), hover_action: None, heading: String::new(), foot_button: None, foot_text: None, chosen_detail_muted: false }
    }

    pub fn owns(&self, action: u32) -> bool {
        (self.base..self.base + ACTIONS).contains(&action)
    }

    /// Replace the tree. Chosen and open ids that are gone are dropped.
    pub fn set_roots(&mut self, roots: Vec<Node>) {
        self.roots = roots;
        let mut ids = BTreeSet::new();
        fn walk(n: &Node, ids: &mut BTreeSet<String>, d: usize) {
            ids.insert(n.id.clone());
            if d < MAX_DEPTH {
                n.children.iter().for_each(|c| walk(c, ids, d + 1));
            }
        }
        self.roots.iter().for_each(|r| walk(r, &mut ids, 0));
        self.pick.retain(&|id| ids.contains(id));
        self.open.retain(|id| ids.contains(id));
        let n = self.rows().len();
        self.pick.clamp(n);
    }

    pub fn total(&self) -> usize {
        self.roots.iter().map(|r| count(r, 0)).sum()
    }

    pub fn is_open(&self, id: &str) -> bool {
        self.open.contains(id)
    }

    pub fn expand(&mut self, id: &str) {
        self.open.insert(id.to_string());
        let n = self.rows().len();
        self.pick.clamp(n);
    }

    pub fn collapse(&mut self, id: &str) {
        self.open.remove(id);
        let n = self.rows().len();
        self.pick.clamp(n);
    }

    /// Open every branch.
    pub fn expand_all(&mut self) {
        fn walk(n: &Node, open: &mut BTreeSet<String>, d: usize) {
            if !n.children.is_empty() {
                open.insert(n.id.clone());
            }
            if d < MAX_DEPTH {
                n.children.iter().for_each(|c| walk(c, open, d + 1));
            }
        }
        let mut open = std::mem::take(&mut self.open);
        self.roots.iter().for_each(|r| walk(r, &mut open, 0));
        self.open = open;
    }

    pub fn collapse_all(&mut self) {
        self.open.clear();
        self.pick.clamp(self.rows().len());
    }

    /// The rows now shown: the open branches' children, or with a filter the nodes that match and the branches above them.
    pub fn rows(&self) -> Vec<Row> {
        let filter = self.pick.filter();
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        fn walk(t: &TreeView, n: &Node, depth: usize, parent: &str, filter: &str, out: &mut Vec<Row>, seen: &mut BTreeSet<String>) {
            let hit = filter.is_empty() || any_match(n, filter, depth, t.name_only);
            // a pinned root stays whatever the filter says (F-SDK-8701)
            if !hit && !(n.pinned && depth == 0) {
                return;
            }
            if !seen.insert(n.id.clone()) {
                return;
            }
            let has = !n.children.is_empty();
            // with a filter the branches that lead to a match are open, whatever the person had open
            let open = has && (if filter.is_empty() { t.open.contains(&n.id) } else { hit });
            out.push(Row { id: n.id.clone(), label: n.label.clone(), detail: n.detail.clone(), depth, branch: has.then_some(open), parent: parent.to_string() });
            if open && depth < MAX_DEPTH {
                for c in &n.children {
                    walk(t, c, depth + 1, &n.id, filter, out, seen);
                }
            }
        }
        for r in &self.roots {
            walk(self, r, 0, "", filter, &mut out, &mut seen);
        }
        out
    }

    /// The labels now shown, indented two spaces per level, for tests and screen readers.
    pub fn shown(&self) -> Vec<String> {
        self.rows().into_iter().map(|r| format!("{}{}", "  ".repeat(r.depth), r.label)).collect()
    }

    /// Put the cursor on the first row that is not a branch (the first match while filtering: Enter then opens it, not its area).
    pub fn cursor_to_first_leaf(&mut self) {
        let rows = self.rows();
        if let Some(i) = rows.iter().position(|r| r.branch.is_none()) {
            self.pick.cursor = i;
            self.pick.reveal(rows.len());
        }
    }

    /// Put the cursor on the row with this id when it is shown (a closed group hides its rows). False: it is not shown.
    pub fn cursor_to(&mut self, id: &str) -> bool {
        let rows = self.rows();
        match rows.iter().position(|r| r.id == id) {
            Some(i) => {
                self.pick.cursor = i;
                self.pick.reveal(rows.len());
                true
            }
            None => false,
        }
    }

    pub fn set_filter(&mut self, text: &str) {
        self.pick.set_filter(text);
    }

    /// F-SDK-8701: put the cursor on the row at this place among the shown rows (past the end: the last one).
    pub fn cursor_to_row(&mut self, row: usize) {
        let n = self.rows().len();
        self.pick.cursor = row.min(n.saturating_sub(1));
        self.pick.reveal(n);
    }

    /// The chosen ids, in the order of the tree.
    pub fn selection(&self) -> Vec<String> {
        let mut out = Vec::new();
        fn walk(n: &Node, p: &Pick, out: &mut Vec<String>, d: usize) {
            if p.is_chosen(&n.id) && !out.contains(&n.id) {
                out.push(n.id.clone());
            }
            if d < MAX_DEPTH {
                n.children.iter().for_each(|c| walk(c, p, out, d + 1));
            }
        }
        self.roots.iter().for_each(|r| walk(r, &self.pick, &mut out, 0));
        out
    }

    pub fn select(&mut self, id: &str) -> bool {
        self.rows_all_ids().contains(id) && self.pick.choose(id)
    }

    fn rows_all_ids(&self) -> BTreeSet<String> {
        fn walk(n: &Node, ids: &mut BTreeSet<String>, d: usize) {
            ids.insert(n.id.clone());
            if d < MAX_DEPTH {
                n.children.iter().for_each(|c| walk(c, ids, d + 1));
            }
        }
        let mut ids = BTreeSet::new();
        self.roots.iter().for_each(|r| walk(r, &mut ids, 0));
        ids
    }

    pub fn select_all_shown(&mut self) {
        let ids: Vec<String> = self.rows().into_iter().map(|r| r.id).collect();
        self.pick.choose_all(ids.iter().map(String::as_str));
    }

    /// The id under the cursor.
    pub fn cursor_id(&self) -> Option<String> {
        self.rows().get(self.pick.cursor).map(|r| r.id.clone())
    }

    pub fn take_activated(&mut self) -> Option<String> {
        self.pick.take_activated()
    }

    pub fn take_changed(&mut self) -> bool {
        self.pick.take_changed()
    }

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

    /// Where the rows were drawn last, in the coordinates of the canvas the tree was drawn on.
    pub fn rows_area(&self) -> Rect {
        self.pick.area
    }

    fn flip(&mut self, id: &str) {
        if !self.open.remove(id) {
            self.open.insert(id.to_string());
        }
    }

    /// A finger's gesture: a drag over the rows scrolls them. True when it was used.
    pub fn gesture(&mut self, g: &crate::event::Gesture) -> bool {
        let n = self.rows().len();
        self.pick.drag(g, n)
    }

    /// A tap: on a branch with no filter it opens or closes; every tap also moves the cursor and chooses (many: flips) or activates.
    pub fn action(&mut self, a: u32) -> bool {
        if !self.owns(a) {
            return false;
        }
        match a - self.base {
            0 => {}
            1 => self.pick.set_filter(""),
            2 => self.select_all_shown(),
            3 => self.pick.clear_choice(),
            r if r >= A_ROW0 => {
                let rows = self.rows();
                let row = self.pick.scroll + (r - A_ROW0) as usize;
                if let Some(x) = rows.get(row) {
                    self.pick.cursor = row;
                    if x.branch.is_some() && self.pick.filter().is_empty() {
                        self.flip(&x.id);
                    }
                    if self.pick.mode == Select::Multi {
                        self.pick.toggle(&x.id);
                    } else {
                        self.pick.activate(&x.id);
                    }
                    let n = self.rows().len();
                    self.pick.clamp(n);
                }
            }
            _ => {}
        }
        true
    }

    /// Up and Down move; Right opens a branch (or goes to its first child), Left closes it (or goes to the parent); Enter activates; Space
    /// flips the choice in a many-choice tree when the filter is empty; other printable keys go into the filter.
    pub fn key(&mut self, k: UiKey) -> bool {
        let rows = self.rows();
        let cur = rows.get(self.pick.cursor).cloned();
        match k {
            UiKey::Up => self.pick.step(-1, rows.len()),
            UiKey::Down => self.pick.step(1, rows.len()),
            UiKey::Home | UiKey::End | UiKey::PageUp | UiKey::PageDown => return self.pick.jump(k, rows.len()),
            UiKey::Right => {
                let Some(r) = cur else { return false };
                match r.branch {
                    Some(false) => self.expand(&r.id),
                    Some(true) => self.pick.step(1, rows.len()),
                    None => return false,
                }
            }
            UiKey::Left => {
                let Some(r) = cur else { return false };
                if r.branch == Some(true) && self.pick.filter().is_empty() {
                    self.collapse(&r.id);
                } else if let Some(p) = rows.iter().position(|x| x.id == r.parent && !r.parent.is_empty()) {
                    self.pick.cursor = p;
                    self.pick.reveal(rows.len());
                } else {
                    return false;
                }
            }
            UiKey::Enter => {
                let Some(r) = cur else { return false };
                self.pick.activate(&r.id);
            }
            UiKey::Char(' ') if self.pick.filter().is_empty() && self.pick.mode == Select::Multi => {
                let Some(r) = cur else { return false };
                self.pick.toggle(&r.id);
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
        widgets::panel(c, th, m, area);
        let (xs, md) = (m.gap(Space::Xs), m.gap(Space::Md));
        let inner = area.inset(md);
        let mut top = inner.y;
        if !self.heading.is_empty() {
            let cap = m.size(TypeRole::Caption);
            let t = fit(c, cap, &self.heading, TextStyle::Bold, inner.w);
            c.text(inner.x + m.gap(Space::Sm), top, cap, th.dim, &t, TextStyle::Bold);
            top += cap + md;
        }
        if self.pick.searchable {
            top += draw_search(c, th, m, Rect::new(inner.x, top, inner.w, inner.h), &self.pick, self.base, None, &self.search_label);
        }
        let foot = m.size(TypeRole::Caption) + xs;
        let mut bottom = inner.bottom() - foot;
        if self.foot_button.is_some() {
            bottom -= m.control_h() + m.gap(Space::Sm);
        }
        let list = Rect::new(inner.x, top, inner.w, (bottom - top).max(0.0));
        let rows = self.rows();
        let row_h = m.control_h();
        self.pick.visible_rows = ((list.h / (row_h + xs)).floor() as usize).clamp(1, MAX_ROWS as usize);
        self.pick.area = list;
        self.pick.pitch = row_h + xs;
        let n = rows.len();
        self.pick.clamp(n);
        if n == 0 {
            let size = m.size(TypeRole::Body);
            let t = fit(c, size, &empty_line(self.pick.filter(), self.total()), TextStyle::Regular, list.w);
            c.text(list.x, list.y + xs, size, th.dim, &t, TextStyle::Regular);
        }
        let mut y = list.y;
        for (k, r) in rows.iter().enumerate().skip(self.pick.scroll).take(self.pick.visible_rows) {
            let look = RowLook {
                label: &r.label,
                detail: &r.detail,
                depth: r.depth,
                branch: r.branch,
                check: (self.pick.mode == Select::Multi).then(|| self.pick.is_chosen(&r.id)),
                chosen: self.pick.is_chosen(&r.id),
                cursor: k == self.pick.cursor,
                action: self.base + A_ROW0 + (k - self.pick.scroll) as u32,
                hover: self.hover_action == Some(self.base + A_ROW0 + (k - self.pick.scroll) as u32),
                detail_muted: self.chosen_detail_muted,
            };
            item_row(c, th, m, Rect::new(list.x, y, list.w, row_h), &look);
            y += row_h + xs;
        }
        if let Some((label, action)) = self.foot_button.clone() {
            let w = widgets::button_width(c, m, &label).min(inner.w);
            widgets::button(c, th, m, Rect::new(inner.x, inner.bottom() - foot - m.control_h(), w, m.control_h()), &label, action, false);
        }
        let text = self.foot_text.clone().unwrap_or_else(|| count_line(n, self.total(), self.pick.chosen().len(), self.pick.mode));
        draw_foot(c, th, m, Rect::new(inner.x, inner.bottom() - foot, inner.w, foot), &text);
    }
}
