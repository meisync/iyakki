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

use crate::canvas::{fit, Canvas, Role, TextStyle};
use crate::event::UiKey;
use crate::geom::Rect;
use crate::listview::{tree_indent, count_line, draw_foot, draw_search, empty_line, item_row, matches, Pick, RowLook, Select, A_ROW0, ACTIONS, MAX_ROWS};
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::{Line, Space};
use crate::widgets;

/// D-TREE-SPACING-1: the extra vertical gap above row `k`, so an open parent and the end of its family do not run into the rows around them: above an open
/// branch (not the first row) and above the first row after a family ends (the row before is deeper). Added to the plain row gap, once.
pub(crate) fn group_gap(rows: &[Row], k: usize, m: &Metrics) -> f32 {
    if k > 0 && (rows[k].branch == Some(true) || rows[k - 1].depth > rows[k].depth) {
        m.gap(Space::Sm)
    } else {
        0.0
    }
}

/// The rows from `scroll` down that fit in `list`, each with its top: the plain row gap and the extra gap of [`group_gap`] between them. At least one row.
fn layout_rows(rows: &[Row], scroll: usize, list: Rect, row_h: f32, m: &Metrics) -> Vec<(usize, f32)> {
    let mut pos: Vec<(usize, f32)> = Vec::new();
    let mut y = list.y;
    for k in scroll..rows.len() {
        if k > scroll {
            y += row_h + m.gap(Space::Xs) + group_gap(rows, k, m);
        }
        if !pos.is_empty() && y + row_h > list.bottom() + 0.5 {
            break;
        }
        pos.push((k, y));
        if pos.len() >= MAX_ROWS as usize {
            break;
        }
    }
    pos
}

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
    /// At most this many children are shown while the branch is open; the rest sit behind one "More (n)" row that opens and closes. None
    /// (the default) shows every child. Set with [`Node::with_limit`]. A filter always shows its matches, so the limit is off while filtering.
    pub limit: Option<usize>,
    /// F-SDK-MP3: a section heading (a folder whose own words are not searched: it shows only while one of its rows matches, so a section with no
    /// match disappears). False by default; set with [`Node::section`].
    pub section: bool,
    /// The name of a drawn icon (`Canvas::icon`) shown before the label when the tree is a side navigation ([`TreeView::side_nav`]); empty for none.
    pub icon: String,
    /// The full words of a row whose label is shortened: the screen reader's name for the row (empty: the label). Set with [`Node::with_access`].
    pub access: String,
}

impl Node {
    pub fn leaf(id: &str, label: &str) -> Node {
        Node { id: id.into(), label: label.into(), detail: String::new(), keywords: String::new(), children: Vec::new(), pinned: false, limit: None, section: false, icon: String::new(), access: String::new() }
    }

    pub fn branch(id: &str, label: &str, children: Vec<Node>) -> Node {
        Node { id: id.into(), label: label.into(), detail: String::new(), keywords: String::new(), children, pinned: false, limit: None, section: false, icon: String::new(), access: String::new() }
    }

    /// Show at most `n` children of this branch; the rest sit behind a row "More (k)" that opens and closes (see [`Node::limit`]). The row
    /// is built from the branch's id, so it never clashes with a node's id. Small and general: a list of many pages, a long folder.
    /// F-SDK-MP3: this branch is a section heading (see [`Node::section`]).
    pub fn section(mut self) -> Node {
        self.section = true;
        self
    }

    /// The icon drawn before this row's label in a side navigation (see [`Node::icon`]).
    pub fn with_icon(mut self, name: &str) -> Node {
        self.icon = name.into();
        self
    }

    pub fn with_limit(mut self, n: usize) -> Node {
        self.limit = Some(n);
        self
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

    /// The full name a screen reader says for a row whose label is shortened.
    pub fn with_access(mut self, full: &str) -> Node {
        self.access = full.into();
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
    /// The full words a screen reader and a hover get when the label is shortened (empty: the label).
    pub access: String,
    pub depth: usize,
    /// None for a leaf; Some(open) for a branch.
    pub branch: Option<bool>,
    /// The id of the row's parent (empty at the top).
    pub parent: String,
    /// True for the "More (k)" row of a branch with a limit: it opens and closes the hidden children and chooses no node. Its `branch`
    /// says whether it is open; its id is `more:<branch id>`.
    pub more: bool,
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
    /// The node the app is showing; see [`TreeView::set_in_use`].
    in_use: Option<String>,
    /// F-SDK-MP1 (lane mp1): the name of a row keeps its whole width and the detail goes first (the model chooser). Off for every other tree.
    pub name_first: bool,
    /// F-SDK-MP1 (lane mp1): the tree is drawn with no panel of its own: the app that embeds it (the model chooser) draws the dialog's surface.
    pub plain_surface: bool,
    /// Alpha.14 (lane set-nav): draw the tree as a side navigation, as the Ubuntu Settings list is: no group rows (a thin line divides the groups), an icon
    /// before each page, the chosen page on a rounded highlight, only the icon when the panel is too narrow for the words, and Up and Down skip the
    /// group rows. Off by default so every tree that exists keeps its picture. To remove: this field and its uses in `rows_for_nav`, `key` and `draw`.
    pub side_nav: bool,
}

fn any_match(n: &Node, filter: &str, depth: usize, name_only: bool) -> bool {
    // F-SDK-MP3: a section heading is matched by its rows only
    let own = if n.section {
        false
    } else if name_only {
        matches(filter, &n.label, "")
    } else {
        matches(filter, &n.label, &format!("{} {}", n.detail, n.keywords))
    };
    own || (depth < MAX_DEPTH && n.children.iter().any(|c| any_match(c, filter, depth + 1, name_only)))
}

fn count(n: &Node, depth: usize) -> usize {
    1 + if depth < MAX_DEPTH { n.children.iter().map(|c| count(c, depth + 1)).sum() } else { 0 }
}

impl TreeView {
    pub fn new(action_base: u32, mode: Select) -> TreeView {
        TreeView { base: action_base, roots: Vec::new(), open: BTreeSet::new(), pick: Pick::new(mode), name_only: false, search_label: "Search".into(), hover_action: None, heading: String::new(), foot_button: None, foot_text: None, chosen_detail_muted: false, in_use: None, name_first: false, plain_surface: false, side_nav: false }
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
            // the open state of a More row is kept with its branch, like the branch's own
            if n.limit.is_some() {
                ids.insert(format!("more:{}", n.id));
            }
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

    /// The node the app is showing (its page in use). It is listed even when it sits behind a "More" row, and it is not counted in that row.
    /// None (the default) means no node is in use. Only the shown rows change; no node is chosen by this.
    pub fn set_in_use(&mut self, id: Option<&str>) {
        self.in_use = id.map(str::to_string);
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
            out.push(Row { id: n.id.clone(), label: n.label.clone(), detail: n.detail.clone(), access: n.access.clone(), depth, branch: has.then_some(open), parent: parent.to_string(), more: false });
            if open && depth < MAX_DEPTH {
                // a branch with a limit shows its first children; the rest follow a "More (k)" row, shown open when the person opened it.
                // With a filter the limit is off (every match is shown). The page in use is shown even when it sits behind the row.
                let limit = n.limit.filter(|_| filter.is_empty());
                let more_id = format!("more:{}", n.id);
                let more_open = t.open.contains(&more_id);
                let hidden = limit.map_or(0, |l| n.children.iter().skip(l).filter(|c| t.in_use.as_deref() != Some(c.id.as_str())).count());
                for (k, c) in n.children.iter().enumerate() {
                    let beyond = limit.is_some_and(|l| k >= l);
                    if beyond && limit == Some(k) && hidden > 0 {
                        out.push(Row { id: more_id.clone(), label: format!("More ({hidden})"), detail: String::new(), access: String::new(), depth: depth + 1, branch: Some(more_open), parent: n.id.clone(), more: true });
                    }
                    if !beyond || more_open || t.in_use.as_deref() == Some(c.id.as_str()) {
                        walk(t, c, depth + 1, &n.id, filter, out, seen);
                    }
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

    /// F-SDK-229t: the place among all the rows of the first row drawn, and how many rows the last drawing had room for (a host that draws a scroll bar beside the tree).
    pub fn first_row(&self) -> usize {
        self.pick.scroll
    }

    pub fn rows_fitting(&self) -> usize {
        self.pick.visible_rows
    }

    /// F-SDK-229t: show the rows from the first one again (a new list).
    pub fn scroll_to_top(&mut self) {
        self.pick.scroll = 0;
    }

    /// F-SDK-229t: the action a tap on shown row `row` (its place among all the rows) sends as drawn now, or None when that row is not on the screen. A
    /// host that draws the tree on a pixel canvas gets back the actions of the rows it tapped and needs the row they stand for.
    pub fn row_action(&self, row: usize) -> Option<u32> {
        let k = row.checked_sub(self.pick.scroll)?;
        (k < MAX_ROWS as usize && row < self.rows().len()).then(|| self.base + A_ROW0 + k as u32)
    }

    /// F-SDK-229t: the place among all the rows of the row a tap action stands for (the inverse of [`TreeView::row_action`]); None for an action that is
    /// not a row of this tree.
    pub fn row_of_action(&self, a: u32) -> Option<usize> {
        let r = a.checked_sub(self.base)?.checked_sub(A_ROW0)?;
        (r < MAX_ROWS).then(|| self.pick.scroll + r as usize).filter(|row| *row < self.rows().len())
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
                    if x.more {
                        // the More row opens and closes the hidden children; it chooses and activates nothing
                        self.flip(&x.id);
                    } else {
                        if x.branch.is_some() && self.pick.filter().is_empty() {
                            self.flip(&x.id);
                        }
                        if self.pick.mode == Select::Multi {
                            self.pick.toggle(&x.id);
                        } else {
                            self.pick.activate(&x.id);
                        }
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
            UiKey::Up if self.side_nav => self.nav_step(&rows, -1),
            UiKey::Down if self.side_nav => self.nav_step(&rows, 1),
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
                if r.more {
                    // Enter on a More row opens or closes it; no page is activated
                    self.flip(&r.id);
                } else {
                    self.pick.activate(&r.id);
                }
            }
            UiKey::Char(' ') if self.pick.filter().is_empty() && cur.as_ref().is_some_and(|r| r.more) => {
                if let Some(r) = &cur {
                    self.flip(&r.id);
                }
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

    /// A group row of a side navigation: it is not drawn as a row (a thin line stands for it) and the cursor never rests on it.
    fn is_group_row(r: &Row) -> bool {
        r.branch.is_some() && !r.more
    }

    /// Up and Down in a side navigation: to the next page (or More row) in that direction, skipping the group rows; at an end the cursor stays.
    fn nav_step(&mut self, rows: &[Row], d: i64) {
        let mut i = self.pick.cursor as i64;
        loop {
            i += d;
            if i < 0 || i >= rows.len() as i64 {
                return;
            }
            if !Self::is_group_row(&rows[i as usize]) {
                self.pick.cursor = i as usize;
                self.pick.reveal(rows.len());
                return;
            }
        }
    }

    /// The rows of a side navigation (see [`TreeView::side_nav`]): an icon, then the name (the icon alone when the panel is too narrow for words),
    /// the chosen or shown page on a rounded highlight, a thin line where a group ends. Rows keep their action numbers (`base + A_ROW0 + k - scroll`).
    fn draw_nav_rows(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, list: Rect, rows: &[Row], row_h: f32) {
        use crate::canvas::Hit;
        use crate::tokens::{Line, Radius};
        let (xs, sm, md) = (m.gap(Space::Xs), m.gap(Space::Sm), m.gap(Space::Md));
        let line_w = m.line(Line::Normal).clamp(1.0, 2.0);
        let size = m.size(TypeRole::Label);
        let icon_side = m.em(1.4);
        let icons_only = list.w < m.em(10.0);
        // the list never starts on its first group row (it draws nothing), so every step of the scroll changes the picture
        // with a filter each group row is drawn as a small heading naming the group (F-SET-142), so the list may start on it
        let filtering = !self.pick.filter().is_empty();
        if !filtering && self.pick.scroll == 0 && rows.first().is_some_and(Self::is_group_row) && rows.len() > 1 {
            self.pick.scroll = 1;
        }
        let mut y = list.y;
        for (k, r) in rows.iter().enumerate().skip(self.pick.scroll).take(MAX_ROWS as usize) {
            if Self::is_group_row(r) && filtering {
                // a filter: the group's name as a small dim heading (a letter on the icon rail), not selectable, above its matching pages
                let cap = m.size(TypeRole::Caption);
                let top = if k > self.pick.scroll { md / 2.0 } else { 0.0 };
                let h = cap + xs * 2.0;
                if y + top + h + row_h > list.bottom() + 0.5 {
                    break;
                }
                y += top;
                let rect = Rect::new(list.x, y, list.w, h);
                if icons_only {
                    let initial: String = r.label.chars().take(1).collect();
                    let tw = c.measure(cap, &initial, TextStyle::Bold);
                    c.text(rect.x + (rect.w - tw) / 2.0, rect.y + xs, cap, th.dim, &initial, TextStyle::Bold);
                } else {
                    let t = fit(c, cap, &r.label, TextStyle::Bold, (rect.w - 2.0 * md).max(0.0));
                    c.text(rect.x + md, rect.y + xs, cap, th.dim, &t, TextStyle::Bold);
                }
                c.hit(rect, Hit { action: 0, name: r.label.clone(), role: Role::Text, state: 0, value: String::new() });
                y += h;
                continue;
            }
            if Self::is_group_row(r) {
                // the group row is drawn as the thin line that divides it from the group above (none above the first row), so every step of the
                // scroll changes the picture
                if k > 0 {
                    y += md / 2.0;
                    if y + line_w > list.bottom() + 0.5 {
                        break;
                    }
                    c.rect(Rect::new(list.x + sm, y, (list.w - 2.0 * sm).max(0.0), line_w), th.border);
                    y += line_w + md / 2.0;
                }
                continue;
            }
            if y + row_h > list.bottom() + 0.5 {
                break;
            }
            let action = self.base + A_ROW0 + (k - self.pick.scroll) as u32;
            let rect = Rect::new(list.x, y, list.w, row_h);
            let chosen = self.pick.is_chosen(&r.id) || self.in_use.as_deref() == Some(r.id.as_str());
            let rad = m.tokens.radius_for(Radius::Md, row_h);
            if chosen {
                c.rrect(rect, rad, th.card_sel);
            } else if self.hover_action == Some(action) {
                c.rrect(rect, rad, th.card_hover);
            }
            widgets::state_layer(c, th, m, rect, rad, action, th.text, k == self.pick.cursor);
            if k == self.pick.cursor {
                c.outline(rect, rad, m.tokens.focus_width(), th.accent);
            }
            let cy = rect.y + row_h / 2.0;
            let ix = if icons_only { rect.x + (rect.w - icon_side) / 2.0 } else { rect.x + md };
            let name = if r.more { if r.branch == Some(true) { "chevron-down" } else { "chevron-right" } } else { self.icon_of(&r.id) };
            if !name.is_empty() {
                c.icon_weighted(name, Rect::new(ix, cy - icon_side / 2.0, icon_side, icon_side), if r.more { th.muted } else { th.text }, m.skin.icon_weight);
            }
            if !icons_only {
                let lx = ix + icon_side + md;
                let t = fit(c, size, &r.label, TextStyle::Regular, (rect.right() - md - lx).max(0.0));
                c.text(lx, rect.y + ((row_h - size) / 2.0).max(0.0), size, if r.more { th.muted } else { th.text }, &t, TextStyle::Regular);
            }
            let state = if chosen { Hit::SELECTED } else { 0 };
            c.hit(rect, Hit { action, name: r.label.clone(), role: Role::ListItem, state, value: String::new() });
            y += row_h + xs;
        }
    }

    fn icon_of(&self, id: &str) -> &str {
        fn find<'a>(n: &'a Node, id: &str, depth: usize) -> Option<&'a str> {
            if n.id == id {
                return Some(n.icon.as_str());
            }
            if depth < MAX_DEPTH {
                n.children.iter().find_map(|c| find(c, id, depth + 1))
            } else {
                None
            }
        }
        self.roots.iter().find_map(|r| find(r, id, 0)).unwrap_or("")
    }

    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        if !self.plain_surface {
            widgets::panel(c, th, m, area);
        }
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
        if self.side_nav {
            self.draw_nav_rows(c, th, m, list, &rows, row_h);
        }
        // D-TREE-SPACING-1: the rows from the scroll position down, each with the extra gap around an open parent, as far as the list is high
        let mut pos: Vec<(usize, f32)> = Vec::new();
        if !self.side_nav {
            // the rows that fit depend on the gaps, so the count is taken from the layout and the scroll is clamped again with it (the cursor stays in view)
            for _ in 0..4 {
                pos = layout_rows(&rows, self.pick.scroll, list, row_h, m);
                self.pick.visible_rows = pos.len().clamp(1, MAX_ROWS as usize);
                let before = self.pick.scroll;
                self.pick.clamp(n);
                if self.pick.scroll == before {
                    break;
                }
            }
            // the cursor row is always drawn: when the gaps leave room for fewer rows than the clamp counted, scroll on until it is in
            while self.pick.cursor < n && self.pick.scroll < self.pick.cursor && pos.last().is_some_and(|l| l.0 < self.pick.cursor) {
                self.pick.scroll += 1;
                pos = layout_rows(&rows, self.pick.scroll, list, row_h, m);
                self.pick.visible_rows = pos.len().clamp(1, MAX_ROWS as usize);
            }
        }
        for &(k, y) in &pos {
            let r = &rows[k];
            let look = RowLook {
                label: &r.label,
                detail: &r.detail,
                access: &r.access,
                depth: r.depth,
                branch: r.branch,
                check: (self.pick.mode == Select::Multi).then(|| self.pick.is_chosen(&r.id)),
                chosen: self.pick.is_chosen(&r.id),
                cursor: k == self.pick.cursor,
                action: self.base + A_ROW0 + (k - self.pick.scroll) as u32,
                hover: self.hover_action == Some(self.base + A_ROW0 + (k - self.pick.scroll) as u32),
                detail_muted: self.chosen_detail_muted,
                name_first: self.name_first,
            };
            item_row(c, th, m, Rect::new(list.x, y, list.w, row_h), &look);
        }
        // the guide lines: for each level above a row, one piece on the middle line of that ancestor's arrow, from where the row's cell starts (the gap above it
        // included) to where the next row of the same family starts, or to the middle of the row when it is the family's last
        let w = m.line(Line::Hair);
        let (pad, step, mark) = (m.gap(Space::Md), tree_indent(m), m.size(TypeRole::Label) / 2.0);
        for (i, &(k, y)) in pos.iter().enumerate() {
            let depth = rows[k].depth.min(MAX_DEPTH);
            let top = if i == 0 { y } else { y - xs - group_gap(&rows, k, m) };
            for level in 0..depth {
                let x = list.x + pad + step * level as f32 + mark / 2.0;
                let continues = rows.get(k + 1).is_some_and(|nx| nx.depth > level);
                let end = if continues { (y + row_h).min(list.bottom()) } else { y + row_h / 2.0 };
                if end > top {
                    c.line(x, top, x, end, w, th.border);
                }
            }
        }
        if let Some((label, action)) = self.foot_button.clone() {
            let w = widgets::button_width(c, m, &label).min(inner.w);
            widgets::button(c, th, m, Rect::new(inner.x, inner.bottom() - foot - m.control_h(), w, m.control_h()), &label, action, false);
        }
        let text = self.foot_text.clone().unwrap_or_else(|| count_line(n, self.total(), self.pick.chosen().len(), self.pick.mode));
        draw_foot(c, th, m, Rect::new(inner.x, inner.bottom() - foot, inner.w, foot), &text);
    }
}
