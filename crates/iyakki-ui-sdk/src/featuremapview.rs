//! `FeatureMapView`: the feature map of the AI IDE as a read-only component an SDK app places in its layout (F-SDK-7411, lane LC).
//! The open rows of FEATURES.md grouped by their `depends on` links, in the order to do them: each group is a branch of a tree, each row a
//! leaf with its status word and what it waits for. A tap or Enter on a row selects it; nothing is written.
//!
//! What the app does, in four lines:
//! ```text
//! event(Tick):   map.tick()                                 (asks the port once)
//! event(Action): if map.owns(a) { map.action(a) }           event(Key): if map.key(k) { return }   event(Wheel): map.wheel(n)
//! view:          map.draw(c, th, &metrics, rect)            what the person picked: map.selected()
//! ```
//! The port is a [`FeaturesPort`]; its `groups` answers the rows already grouped (the planner runs in the shell adapter, never in the app).
//! Rows that wait for each other (a loop, F-SDK-9945) are marked `in a loop` and listed under a `Loops` branch; nothing loops over them.
//! The Reload button asks the port again. A port that is not there says so in a sentence.
//!
//! WHY a view over a port: the app never reads FEATURES.md; the core binds the person and decides what the port may give.
//! HOW TO REMOVE: delete this file, its test file, the two `featuremapview` lines in `lib.rs` and the `groups` method in `features.rs`.

use crate::canvas::{fit, Canvas, TextStyle};
use crate::event::UiKey;
use crate::features::{FeatureGroup, FeaturesError, FeaturesPort};
use crate::geom::Rect;
use crate::listview::Select;
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::Space;
use crate::treeview::{Node, TreeView};
use crate::widgets::{self, ButtonSpec};

/// The action of the Reload button, counted from the view's base action number.
pub const RELOAD: u32 = 0;
/// The tree's action numbers start after the button.
const TREE_BASE: u32 = 1;
/// How many action numbers the view uses (the button and the tree).
pub const ACTIONS: u32 = TREE_BASE + crate::listview::ACTIONS;

pub struct FeatureMapView {
    port: Box<dyn FeaturesPort>,
    base: u32,
    tree: TreeView,
    rows: Vec<FeatureGroup>,
    /// The sentence for the person when the port could not answer (not available, or refused).
    error: Option<String>,
    /// The row the person last chose by a tap or Enter (never a group).
    selected: Option<String>,
}

impl FeatureMapView {
    /// A map that asks `port` for its groups; `action_base` is the first of [`ACTIONS`] action numbers the view uses.
    pub fn new(port: Box<dyn FeaturesPort>, action_base: u32) -> FeatureMapView {
        FeatureMapView { port, base: action_base, tree: TreeView::new(action_base + TREE_BASE, Select::None), rows: Vec::new(), error: None, selected: None }
    }

    /// True for an action number this view uses.
    pub fn owns(&self, action: u32) -> bool {
        (self.base..self.base + ACTIONS).contains(&action)
    }

    /// Asks the port for the groups (once at the start; the Reload button asks again).
    pub fn tick(&mut self) {
        self.load();
    }

    fn load(&mut self) {
        match self.port.groups() {
            Ok(rows) => {
                self.error = None;
                self.tree.set_roots(tree_of(&rows));
                self.tree.expand_all();
                self.rows = rows;
            }
            Err(FeaturesError::Unavailable) => {
                self.rows.clear();
                self.error = Some("The feature map is not available on this computer.".into());
            }
            Err(FeaturesError::Refused(why)) => {
                self.rows.clear();
                self.error = Some(why);
            }
        }
    }

    /// Runs one of the view's actions: Reload asks the port again; a tree action is a tap on a row (or a branch).
    pub fn action(&mut self, a: u32) -> bool {
        if !self.owns(a) {
            return false;
        }
        if a == self.base + RELOAD {
            self.load();
            return true;
        }
        let took = self.tree.action(a);
        self.take_chosen();
        took
    }

    /// Keys for the tree (arrows, Enter). True when the view used the key.
    pub fn key(&mut self, k: UiKey) -> bool {
        let took = self.tree.key(k);
        self.take_chosen();
        took
    }

    /// The mouse wheel over the tree.
    pub fn wheel(&mut self, n: i32) {
        self.tree.wheel(n);
    }

    /// Moves the cursor to a row, opening its group (a way for an app to point at a feature). False when no such row is shown.
    pub fn cursor_to(&mut self, id: &str) -> bool {
        self.tree.cursor_to(id)
    }

    /// The row the person last chose, if any.
    pub fn selected(&self) -> Option<String> {
        self.selected.clone()
    }

    /// Keeps a chosen row (a group is only opened or closed, never chosen).
    fn take_chosen(&mut self) {
        if let Some(id) = self.tree.take_activated() {
            if !id.starts_with("group-") && !id.starts_with("loop") {
                self.selected = Some(id);
            }
        }
    }

    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        widgets::panel(c, th, m, area);
        let inner = area.inset(m.gap(Space::Md));
        let xs = m.gap(Space::Xs);
        let bar = widgets::button_flow(c, th, m, Rect::new(inner.x, inner.y, inner.w, inner.h), &[ButtonSpec::new("Reload", self.base + RELOAD, false)]);
        let mut top = bar.bottom + xs;
        let body = m.size(TypeRole::Body);
        c.text(inner.x, top, body, th.text, &format!("Feature map ({} open rows)", self.rows.len()), TextStyle::Bold);
        top += m.leading(body) + xs;
        let caption = m.size(TypeRole::Caption);
        if let Some(e) = self.error.clone() {
            let t = fit(c, caption, &e, TextStyle::Regular, inner.w);
            c.text(inner.x, top, caption, th.err, &t, TextStyle::Regular);
            return;
        }
        if let Some(id) = self.selected.clone() {
            let title = self.rows.iter().find(|r| r.id == id).map(|r| r.title.clone()).unwrap_or_default();
            let t = fit(c, caption, &format!("Selected {id}: {title}. Read only."), TextStyle::Regular, inner.w);
            c.text(inner.x, top, caption, th.text, &t, TextStyle::Regular);
            top += m.leading(caption) + xs;
        }
        if self.rows.is_empty() {
            let t = fit(c, caption, "No open rows to group.", TextStyle::Regular, inner.w);
            c.text(inner.x, top, caption, th.muted, &t, TextStyle::Regular);
            return;
        }
        let rest = Rect::new(inner.x, top, inner.w, (inner.y + inner.h - top).max(0.0));
        self.tree.draw(c, th, m, rest);
    }
}

/// The id of a row in a waits-for phrase (`F-A-03 (planned)` gives `F-A-03`).
fn waited_id(phrase: &str) -> &str {
    phrase.split_whitespace().next().unwrap_or("")
}

/// The loops among the rows shown (F-SDK-9945): each set of rows that can reach each other by their waits-for links, ids sorted, the sets in
/// the order of their first id. A row that waits for itself is a loop of one. Only links between rows shown count; nothing loops over: a
/// reachability set per row, one pass each.
fn loops_of(rows: &[FeatureGroup]) -> Vec<Vec<String>> {
    let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
    let n = ids.len();
    let edges: Vec<Vec<usize>> = rows.iter().map(|r| r.waits_for.iter().filter_map(|w| ids.iter().position(|i| *i == waited_id(w))).collect()).collect();
    let reach = |start: usize| -> Vec<bool> {
        let mut seen = vec![false; n];
        let mut stack: Vec<usize> = edges[start].clone();
        while let Some(i) = stack.pop() {
            if !seen[i] {
                seen[i] = true;
                stack.extend(edges[i].iter().copied());
            }
        }
        seen
    };
    let reached: Vec<Vec<bool>> = (0..n).map(reach).collect();
    let mut taken = vec![false; n];
    let mut out: Vec<Vec<String>> = Vec::new();
    for i in 0..n {
        if taken[i] || !reached[i][i] {
            continue;
        }
        let members: Vec<usize> = (0..n).filter(|&j| j == i || (reached[i][j] && reached[j][i])).collect();
        for &m in &members {
            taken[m] = true;
        }
        let mut names: Vec<String> = members.iter().map(|&m| ids[m].to_string()).collect();
        names.sort();
        names.dedup();
        out.push(names);
    }
    out.sort();
    out
}

/// The tree of the groups: one branch per group number (in order), one leaf per row with its status word and what it waits for; then, when
/// rows wait for each other, one `Loops` branch with a line per loop.
fn tree_of(rows: &[FeatureGroup]) -> Vec<Node> {
    let loops = loops_of(rows);
    let in_loop = |id: &str| loops.iter().any(|l| l.iter().any(|m| m == id));
    let mut groups: Vec<(usize, Vec<Node>)> = Vec::new();
    for r in rows {
        let waits = if r.waits_for.is_empty() { "waits for nothing open".to_string() } else { format!("waits for {}", r.waits_for.join(", ")) };
        let mark = if in_loop(&r.id) { "  in a loop" } else { "" };
        let leaf = Node::leaf(&r.id, &format!("{}  {}{mark}", r.id, r.status)).with_detail(&format!("{}; {waits}", r.title));
        match groups.iter_mut().find(|(g, _)| *g == r.group) {
            Some((_, kids)) => kids.push(leaf),
            None => groups.push((r.group, vec![leaf])),
        }
    }
    groups.sort_by_key(|(g, _)| *g);
    let mut tree: Vec<Node> = groups
        .into_iter()
        .map(|(g, kids)| {
            let n = kids.len();
            Node::branch(&format!("group-{g}"), &format!("Group {g} ({n} row{})", if n == 1 { "" } else { "s" }), kids)
        })
        .collect();
    if !loops.is_empty() {
        let lines: Vec<Node> = loops
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let words = if l.len() == 1 { format!("{} waits for itself", l[0]) } else { format!("{} wait for each other", l.join(", ")) };
                Node::leaf(&format!("loop-{}", i + 1), &words)
            })
            .collect();
        tree.push(Node::branch("loops", &format!("Loops ({})", loops.len()), lines));
    }
    tree
}
