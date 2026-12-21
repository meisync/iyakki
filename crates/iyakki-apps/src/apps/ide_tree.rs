//! The AI IDE's WORKSPACE pane: the file tree of the project folder. Folders expand and collapse, build output and
//! dependency folders stay hidden (unless asked for), files that are open are marked, and everything the tree does
//! (create, rename, delete) goes through `iyakki_shared::workspace`, which never leaves the workspace root.
//!
//! F-SDK-229t: the rows are drawn by the SDK `TreeView` through the bridge `crate::gfx_tree` (the indent, the guide lines, the arrows and the spacing of every SDK tree);
//! this model keeps what is open, the cursor and the disk, and a tap on a row is the tree's own action (`Tree::row_of_action`). Keys stay here (they also create,
//! rename and delete).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use iyakki_shared::workspace::{Entry};
use iyakki_shared::workspace::{self};

use crate::fx::{self, with_alpha};
use crate::gfx_tree::GfxTree;
use iyakki_ui_sdk::treeview::Node;
use crate::gfx::{Face, Gfx};
#[cfg(test)]
use crate::gfx::rgb;
use crate::ui::{Event, Key, Nav, R};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Path below the root, with `/`.
    pub rel: String,
    pub name: String,
    pub depth: usize,
    pub is_dir: bool,
    pub open: bool,
    pub escapes: bool,
    pub heavy: bool,
}

/// What a key in the tree asks the IDE to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TreeAct {
    None,
    Open(String),
    NewFile(String),
    NewDir(String),
    Rename(String),
    Delete(String),
    /// Move the focus to the name filter.
    Filter,
}

pub struct Tree {
    pub root: PathBuf,
    pub expanded: BTreeSet<String>,
    pub rows: Vec<Row>,
    pub sel: usize,
    pub show_heavy: bool,
    /// Rows found by the name filter instead of the tree.
    pub found: Option<Vec<String>>,
    seen: Vec<(Option<std::time::SystemTime>, usize)>,
    visible_rows: usize,
    /// The SDK tree that draws the rows and says where each went.
    view: GfxTree,
    /// A short state text per folder (a git repository: `main ↑1 ✎3`), drawn at the right of the row.
    pub badges: std::collections::HashMap<String, String>,
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() { name.to_string() } else { format!("{dir}/{name}") }
}

impl Tree {
    pub fn new(root: &Path) -> Tree {
        let mut t = Tree { root: root.into(), expanded: BTreeSet::new(), rows: vec![], sel: 0, show_heavy: false, found: None, seen: vec![], visible_rows: 20, view: GfxTree::new(TREE_ROW as u32), badges: Default::default() };
        t.refresh();
        t
    }

    /// Modification times of the root and every expanded folder: a folder's time changes when something is
    /// created, renamed or deleted in it, which is all the tree shows.
    fn stamps(&self) -> Vec<(Option<std::time::SystemTime>, usize)> {
        // the entry count catches changes inside one coarse timestamp tick
        let mtime = |p: PathBuf| (std::fs::metadata(&p).and_then(|m| m.modified()).ok(), std::fs::read_dir(&p).map_or(0, |d| d.count()));
        std::iter::once(mtime(self.root.clone())).chain(self.expanded.iter().map(|e| mtime(self.root.join(e)))).collect()
    }

    /// Called about once a second: rebuild the rows when the disk changed behind the tree's back (the agent or the
    /// terminal wrote a file). Expanded folders, the selection and open files are kept. True when rows changed.
    pub fn poll(&mut self) -> bool {
        if self.stamps() == self.seen {
            return false;
        }
        let before = self.rows.clone();
        self.refresh();
        self.rows != before
    }

    /// Rebuild the rows from the disk (expanded folders that vanished are forgotten).
    pub fn refresh(&mut self) {
        let keep = self.rows.get(self.sel).map(|r| r.rel.clone());
        let mut rows = Vec::new();
        let mut gone = Vec::new();
        self.walk("", 0, &mut rows, &mut gone);
        for g in gone {
            self.expanded.remove(&g);
        }
        // folders that vanished behind the tree's back are forgotten
        let root = self.root.clone();
        self.expanded.retain(|e| root.join(e).is_dir());
        self.rows = rows;
        if let Some(k) = keep {
            if let Some(i) = self.rows.iter().position(|r| r.rel == k) {
                self.sel = i;
            }
        }
        self.sel = self.sel.min(self.rows.len().saturating_sub(1));
        self.seen = self.stamps();
    }

    fn walk(&self, dir: &str, depth: usize, out: &mut Vec<Row>, gone: &mut Vec<String>) {
        let Ok(entries) = workspace::list_dir(&self.root, dir, self.show_heavy) else {
            gone.push(dir.to_string());
            return;
        };
        for Entry { name, is_dir, escapes, heavy } in entries {
            let rel = join(dir, &name);
            let open = is_dir && self.expanded.contains(&rel);
            out.push(Row { rel: rel.clone(), name, depth, is_dir, open, escapes, heavy });
            if open && depth < 24 {
                self.walk(&rel, depth + 1, out, gone);
            }
        }
    }

    pub fn selected(&self) -> Option<&Row> {
        self.rows.get(self.sel)
    }

    /// The folder new files go into: the selected folder, or the selected file's folder, or the root.
    pub fn target_dir(&self) -> String {
        match self.selected() {
            Some(r) if r.is_dir => r.rel.clone(),
            Some(r) => r.rel.rsplit_once('/').map_or(String::new(), |x| x.0.to_string()),
            None => String::new(),
        }
    }

    pub fn toggle(&mut self, i: usize) {
        let Some(r) = self.rows.get(i).cloned() else { return };
        if !r.is_dir {
            return;
        }
        if !self.expanded.remove(&r.rel) {
            self.expanded.insert(r.rel.clone());
        }
        self.refresh();
    }

    pub fn expand_to(&mut self, rel: &str) {
        let mut acc = String::new();
        let parts: Vec<&str> = rel.split('/').collect();
        for p in &parts[..parts.len().saturating_sub(1)] {
            acc = join(&acc, p);
            self.expanded.insert(acc.clone());
        }
        self.refresh();
        if let Some(i) = self.rows.iter().position(|r| r.rel == rel) {
            self.sel = i;
        }
    }

    pub fn set_filter(&mut self, q: &str) {
        self.found = if q.trim().is_empty() { None } else { Some(workspace::find_files(&self.root, q.trim(), 200)) };
        self.sel = 0;
        self.view.tv.scroll_to_top();
    }

    fn len(&self) -> usize {
        self.found.as_ref().map_or(self.rows.len(), |f| f.len())
    }

    /// A wheel step moves the rows by three (the SDK tree keeps the scroll).
    pub fn scroll_by(&mut self, d: i32) {
        self.view.tv.wheel(d * 3);
    }

    /// The place among the rows of the row a tap action (`Event::Row`) of the last drawing stands for.
    pub fn row_of_action(&self, action: u32) -> Option<usize> {
        self.view.row_of(action as usize)
    }

    /// A tap on a row: select the row the action stands for. False when the action is not one of the tree's rows.
    pub fn select_action(&mut self, action: u32) -> bool {
        match self.row_of_action(action) {
            Some(i) => {
                self.select(i);
                true
            }
            None => false,
        }
    }

    /// Select row `i` (a click).
    pub fn select(&mut self, i: usize) {
        if i < self.len() {
            self.sel = i;
        }
    }

    pub fn key(&mut self, k: &Key) -> TreeAct {
        let n = self.len();
        match k {
            Key::Up => self.sel = self.sel.saturating_sub(1),
            Key::Down => self.sel = (self.sel + 1).min(n.saturating_sub(1)),
            Key::PageUp => self.sel = self.sel.saturating_sub(self.visible_rows.max(1)),
            Key::PageDown => self.sel = (self.sel + self.visible_rows.max(1)).min(n.saturating_sub(1)),
            Key::Home => self.sel = 0,
            Key::End => self.sel = n.saturating_sub(1),
            Key::Right => {
                if let Some(r) = self.selected().cloned().filter(|r| r.is_dir && !r.open && self.found.is_none()) {
                    self.toggle(self.sel);
                    let _ = r;
                } else if self.selected().is_some_and(|r| r.is_dir && r.open) {
                    self.sel = (self.sel + 1).min(n.saturating_sub(1));
                }
            }
            Key::Left => {
                if let Some(r) = self.selected().cloned() {
                    if r.is_dir && r.open {
                        self.toggle(self.sel);
                    } else if let Some((parent, _)) = r.rel.rsplit_once('/') {
                        if let Some(i) = self.rows.iter().position(|x| x.rel == parent) {
                            self.sel = i;
                        }
                    }
                }
            }
            Key::Enter | Key::Char(' ') => {
                if let Some(rel) = self.found.as_ref().and_then(|f| f.get(self.sel)).cloned() {
                    return TreeAct::Open(rel);
                }
                if let Some(r) = self.selected().cloned() {
                    if r.is_dir {
                        self.toggle(self.sel);
                    } else if !r.escapes {
                        return TreeAct::Open(r.rel);
                    }
                }
            }
            Key::Char('n') => return TreeAct::NewFile(self.target_dir()),
            Key::Char('N') => return TreeAct::NewDir(self.target_dir()),
            Key::F(2) | Key::Char('r') => {
                if let Some(r) = self.selected() {
                    return TreeAct::Rename(r.rel.clone());
                }
            }
            Key::Delete | Key::Char('d') => {
                if let Some(r) = self.selected() {
                    return TreeAct::Delete(r.rel.clone());
                }
            }
            Key::Char('/') => return TreeAct::Filter,
            Key::Char('h') => {
                self.show_heavy = !self.show_heavy;
                self.refresh();
            }
            Key::Esc if self.found.is_some() => {
                self.found = None;
                self.sel = 0;
            }
            Key::Nav { nav: Nav::Up, .. } => self.sel = self.sel.saturating_sub(1),
            Key::Nav { nav: Nav::Down, .. } => self.sel = (self.sel + 1).min(n.saturating_sub(1)),
            _ => {}
        }
        TreeAct::None
    }

    /// The row under a pointer position of the last drawing.
    pub fn row_at(&self, x: i32, y: i32) -> Option<usize> {
        self.view.rects().iter().find(|(r, _)| r.contains(x, y)).map(|(_, i)| *i)
    }

    /// The rows as the SDK tree's nodes: nested by depth, a closed folder a branch with one hidden row (so it has an arrow to open), the state of a
    /// repository and the marks of an open file (a filled dot: unsaved, a ring: saved) in the detail, a found list flat and named by the path.
    pub fn nodes(&self, mark: &dyn Fn(&str) -> Option<bool>) -> Vec<Node> {
        let dot = |rel: &str| match mark(rel) {
            Some(true) => "\u{25CF}",
            Some(false) => "\u{25CB}",
            None => "",
        };
        if let Some(found) = &self.found {
            return found.iter().map(|rel| Node::leaf(rel, rel).with_detail(dot(rel))).collect();
        }
        fn level(t: &Tree, i: &mut usize, depth: usize, dot: &dyn Fn(&str) -> &'static str) -> Vec<Node> {
            let mut out = Vec::new();
            while *i < t.rows.len() && t.rows[*i].depth == depth {
                let r = &t.rows[*i];
                *i += 1;
                let label = if r.escapes { format!("{}  (link leaves the workspace)", r.name) } else { r.name.clone() };
                let kids = if r.open { level(t, i, depth + 1, dot) } else if r.is_dir { vec![Node::leaf(&format!("{}/\u{0}", r.rel), "")] } else { Vec::new() };
                let badge = if r.is_dir { t.badges.get(&r.rel).cloned().unwrap_or_default() } else { String::new() };
                let detail = [badge.as_str(), dot(&r.rel)].iter().filter(|x| !x.is_empty()).copied().collect::<Vec<_>>().join(" ");
                out.push(Node::branch(&r.rel, &label, kids).with_detail(&detail));
            }
            out
        }
        let mut i = 0;
        level(self, &mut i, 0, &dot)
    }

    /// Draw the pane. `mark` tells, for a path below the root, whether it is open in the editor and whether it has unsaved changes.
    pub fn draw(&mut self, g: &mut Gfx, r: R, s: f32, _focused: bool, accent: [u8; 4], mark: &dyn Fn(&str) -> Option<bool>) {
        let m = super::ide_chrome::cur();
        let pad = m.pad * s;
        let title = if self.found.is_some() { "SEARCH RESULTS" } else { "WORKSPACE" };
        let head = super::ide_chrome::pane_head(g, r, s, title);
        // the small actions at the top right: new file, new folder, refresh. They give way (are not drawn) when the pane is
        // too narrow to hold them next to the title, so nothing overlaps
        let tsz = m.font_title * s;
        let title_w = g.text_width(tsz, title, Face::Bold);
        let bsz = (head.h - 5.0 * s).max(18.0);
        let mut bx = r.x + r.w - pad - bsz + 2.0 * s;
        let room_left = r.x + pad + 2.0 * s + title_w + 10.0 * s;
        for (label, glyph, key) in [("refresh", "⟳", Key::Char('R')), ("new folder", "▣", Key::Char('N')), ("new file", "+", Key::Char('n'))] {
            if bx < room_left {
                break;
            }
            let b = R::new(bx, r.y + (head.h - bsz) / 2.0, bsz, bsz);
            let hot = g.hovered(b);
            if hot {
                g.rrect(b.x, b.y, b.w, b.h, 4.0 * s, crate::ui::CARD_SEL);
            }
            let gsz = m.font_ui * s;
            let gw = g.text_width(gsz, glyph, Face::Bold);
            g.text(b.x + (b.w - gw) / 2.0, b.y + (b.h - g.line_height(gsz, Face::Bold)) / 2.0, gsz, if hot { accent } else { super::ide_chrome::muted() }, glyph, Face::Bold);
            g.hit(b, Event::Sub(TREE_SUB, key), label);
            bx -= bsz + 2.0 * s;
        }
        let list = R::new(r.x, r.y + head.h + 2.0 * s, r.w, (r.h - head.h - 4.0 * s).max(0.0));
        let fsz = m.font_ui * s;
        let total = self.len();
        if total == 0 {
            // KI-48361: the SDK tree would add its own "Nothing here yet." over this sentence: forget the rows, draw only ours
            self.view.clear();
            let msg = if self.found.is_some() { "No file matches." } else { "This folder is empty. Press n to add a file." };
            let t = g.fit(fsz, msg, Face::Sans, list.w - 2.0 * pad);
            g.text(list.x + pad + 4.0 * s, list.y + 6.0 * s, fsz, super::ide_chrome::dim(), &t, Face::Sans);
            return;
        }
        let nodes = self.nodes(mark);
        let expanded = &self.expanded;
        self.view.draw(g, list, s, nodes, &|id| expanded.contains(id), self.sel);
        self.visible_rows = self.view.tv.rows_fitting().max(1);
        fx::scrollbar(g, R::new(r.x + r.w - 5.0 * s, list.y, 5.0 * s, list.h), s, self.view.tv.first_row(), self.visible_rows, total, accent);
    }
}

/// The first action number of the SDK tree that draws the rows (its rows are `TREE_ROW + 8 + k`, below the 100 000 the other panes start at).
pub const TREE_ROW: usize = 60_000;

/// The `Event::Sub` code the tree's header buttons use (the IDE routes it to the tree).
pub const TREE_SUB: u8 = 21;

pub fn folder_icon(g: &mut Gfx, cx: f32, cy: f32, s: f32, c: [u8; 4]) {
    let (w, h) = (14.0 * s, 10.0 * s);
    g.rrect(cx - w / 2.0, cy - h / 2.0 - 1.0 * s, w * 0.45, 3.0 * s, 1.5 * s, with_alpha(c, 200));
    g.rrect(cx - w / 2.0, cy - h / 2.0 + 1.5 * s, w, h - 1.5 * s, 2.0 * s, with_alpha(c, 220));
}

/// A small coloured tab for a file, by its kind.
pub fn file_color(name: &str) -> ([u8; 4], &'static str) {
    let ext = name.rsplit_once('.').map(|x| x.1.to_lowercase()).unwrap_or_default();
    match (name, ext.as_str()) {
        (_, "rs") => (iyakki_uikit::legacy_ink::INK_FF965A, "rs"),
        (_, "py") => (iyakki_uikit::legacy_ink::INK_6EBEFF, "py"),
        (_, "js" | "mjs" | "jsx") => (iyakki_uikit::legacy_ink::INK_FFDC5A, "js"),
        (_, "ts" | "tsx") => (iyakki_uikit::legacy_ink::INK_5AA0FF, "ts"),
        (_, "go") => (iyakki_uikit::legacy_ink::INK_5ADCE6, "go"),
        (_, "c" | "h") => (iyakki_uikit::legacy_ink::INK_96AAFF, "c"),
        (_, "cpp" | "cc" | "hpp") => (iyakki_uikit::legacy_ink::INK_9696FF, "c+"),
        (_, "md" | "txt") => (iyakki_uikit::legacy_ink::INK_BEC8E1, "md"),
        (_, "toml" | "yaml" | "yml" | "json" | "ini" | "conf") => (iyakki_uikit::legacy_ink::INK_FF78BE, "{}"),
        (_, "sh" | "bash") => (iyakki_uikit::legacy_ink::INK_82E68C, "sh"),
        (_, "html" | "css") => (iyakki_uikit::legacy_ink::INK_FF7878, "<>"),
        (_, "png" | "jpg" | "jpeg" | "svg" | "gif" | "webp") => (iyakki_uikit::legacy_ink::INK_C88CFF, "im"),
        (_, "lock") => (iyakki_uikit::legacy_ink::INK_828CAA, "lk"),
        ("Dockerfile", _) | ("Makefile", _) => (iyakki_uikit::legacy_ink::INK_78C8FF, "mk"),
        _ => (iyakki_uikit::legacy_ink::INK_96A0BE, ""),
    }
}

pub fn file_icon(g: &mut Gfx, cx: f32, cy: f32, s: f32, name: &str) {
    let (c, tag) = file_color(name);
    let (w, h) = (16.0 * s, 13.0 * s);
    g.rrect(cx - w / 2.0, cy - h / 2.0, w, h, 3.0 * s, with_alpha(c, 70));
    g.rrect_outline(cx - w / 2.0, cy - h / 2.0, w, h, 3.0 * s, 1.0 * s, with_alpha(c, 200));
    if !tag.is_empty() {
        let sz = 8.0 * s;
        let tw = g.text_width(sz, tag, Face::Bold);
        g.text(cx - tw / 2.0, cy - g.line_height(sz, Face::Bold) / 2.0, sz, c, tag, Face::Bold);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fx::CYAN;

    fn world(tag: &str) -> PathBuf {
        let d = std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("iyakki-tree-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for dir in ["src/deep", "target/debug", "node_modules/x", ".git"] {
            std::fs::create_dir_all(d.join(dir)).unwrap();
        }
        std::fs::write(d.join("README.md"), "r").unwrap();
        std::fs::write(d.join("src/main.rs"), "m").unwrap();
        std::fs::write(d.join("src/deep/inner.rs"), "i").unwrap();
        d
    }

    #[test]
    fn poll_notices_files_written_behind_its_back_and_keeps_expansion() {
        let d = world("poll");
        let mut t = Tree::new(&d);
        t.expanded.insert("src".into());
        t.refresh();
        assert!(!t.poll(), "nothing changed");
        std::fs::write(d.join("Dockerfile"), "FROM node").unwrap();
        std::fs::write(d.join("src/app.js"), "x").unwrap();
        assert!(t.poll());
        let names: Vec<&str> = t.rows.iter().map(|r| r.rel.as_str()).collect();
        assert!(names.contains(&"Dockerfile") && names.contains(&"src/app.js"), "{names:?}");
        assert!(t.expanded.contains("src"), "expanded state stays");
        assert!(!t.poll(), "and it settles");
        std::fs::remove_file(d.join("Dockerfile")).unwrap();
        assert!(t.poll());
        assert!(t.rows.iter().all(|r| r.rel != "Dockerfile"));
    }

    #[test]
    fn expands_collapses_navigates_and_hides_heavy_folders() {
        let d = world("nav");
        let mut t = Tree::new(&d);
        assert_eq!(t.rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), vec!["src", "README.md"], "target, node_modules and .git are hidden");
        assert_eq!(t.key(&Key::Enter), TreeAct::None, "Enter on a folder expands it");
        assert_eq!(t.rows.len(), 4);
        assert!(t.rows[0].open && t.rows[1].depth == 1 && t.rows[1].name == "deep");
        t.key(&Key::Down);
        t.key(&Key::Right);
        assert!(t.rows.iter().any(|r| r.rel == "src/deep/inner.rs"));
        t.key(&Key::Down);
        assert_eq!(t.key(&Key::Enter), TreeAct::Open("src/deep/inner.rs".into()));
        t.key(&Key::Left);
        assert_eq!(t.selected().unwrap().rel, "src/deep", "Left goes to the parent");
        t.key(&Key::Left);
        assert!(!t.rows.iter().any(|r| r.rel == "src/deep/inner.rs"), "and collapses");
        t.key(&Key::Char('h'));
        assert!(t.rows.iter().any(|r| r.name == "target" && r.heavy));
        t.key(&Key::Char('h'));
        assert_eq!(t.key(&Key::Char('n')), TreeAct::NewFile("src/deep".into()), "new files go to the selected folder");
        t.sel = t.rows.iter().position(|r| r.rel == "README.md").unwrap();
        assert_eq!(t.key(&Key::Char('n')), TreeAct::NewFile(String::new()));
        assert_eq!(t.key(&Key::F(2)), TreeAct::Rename("README.md".into()));
        assert_eq!(t.key(&Key::Delete), TreeAct::Delete("README.md".into()));
        t.expand_to("src/deep/inner.rs");
        assert_eq!(t.selected().unwrap().rel, "src/deep/inner.rs");
        // a folder deleted behind its back is forgotten
        std::fs::remove_dir_all(d.join("src/deep")).unwrap();
        t.refresh();
        assert!(!t.expanded.contains("src/deep"));
    }

    #[test]
    fn symlinks_out_of_the_workspace_are_shown_but_not_opened_and_the_filter_finds_files() {
        let d = world("links");
        let outside = d.with_file_name(format!("{}-outside", d.file_name().unwrap().to_string_lossy()));
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("secret"), "s").unwrap();
        std::os::unix::fs::symlink(&outside, d.join("leak")).unwrap();
        std::os::unix::fs::symlink(outside.join("secret"), d.join("leakfile")).unwrap();
        let mut t = Tree::new(&d);
        let leak = t.rows.iter().position(|r| r.name == "leak").unwrap();
        assert!(t.rows[leak].escapes && !t.rows[leak].is_dir);
        t.sel = t.rows.iter().position(|r| r.name == "leakfile").unwrap();
        assert_eq!(t.key(&Key::Enter), TreeAct::None, "a link out is never opened");
        t.set_filter("inner");
        assert_eq!(t.found.as_ref().unwrap(), &vec!["src/deep/inner.rs".to_string()]);
        assert_eq!(t.key(&Key::Enter), TreeAct::Open("src/deep/inner.rs".into()));
        t.key(&Key::Esc);
        assert!(t.found.is_none());
    }

    /// The row hits of the SDK tree: (action, rect, label), top to bottom.
    fn tree_hits(g: &Gfx) -> Vec<(usize, R, String)> {
        g.hits.iter().filter_map(|h| if let Event::Row(n) = h.ev { (n >= TREE_ROW).then(|| (n, h.rect, h.label.clone())) } else { None }).collect()
    }

    fn drawn(t: &mut Tree, w: f32, h: f32) -> Gfx {
        let mut g = Gfx::new(w as u32, h as u32);
        g.clear(rgb(8, 11, 26));
        t.draw(&mut g, R::new(0.0, 0.0, w, h), 1.0, true, CYAN, &|_| None);
        g
    }

    #[test]
    fn the_rows_are_drawn_by_the_sdk_tree_view_and_a_tap_on_one_is_one_of_its_actions() {
        let d = world("draw");
        let mut t = Tree::new(&d);
        t.toggle(0);
        let mut g = Gfx::new(400, 400);
        g.clear(rgb(8, 11, 26));
        t.draw(&mut g, R::new(0.0, 0.0, 260.0, 400.0), 1.0, true, CYAN, &|rel| if rel == "src/main.rs" { Some(true) } else { None });
        let hits = tree_hits(&g);
        assert_eq!(hits.iter().map(|h| h.2.as_str()).collect::<Vec<_>>(), vec!["src", "deep", "main.rs", "README.md"], "the rows of the open tree, top to bottom: {hits:?}");
        assert!(g.hits.iter().any(|h| h.label == "new file"), "the header buttons stay");
        assert_eq!(t.row_of_action(hits[0].0 as u32), Some(0));
        assert_eq!(t.row_of_action(hits[2].0 as u32), Some(2));
        let (x, y) = (hits[1].1.x + 30.0, hits[1].1.y + hits[1].1.h / 2.0);
        assert_eq!(t.row_at(x as i32, y as i32), Some(1), "a point inside the second row finds it");
        assert!(g.hits.iter().all(|h| !matches!(h.ev, Event::Row(n) if n < TREE_ROW)), "no row of the old hand-drawn tree is left");
    }

    #[test]
    fn a_tapped_action_selects_its_row_and_a_wheel_moves_the_rows() {
        let d = world("tap");
        for i in 0..60 {
            std::fs::write(d.join(format!("f{i:02}.txt")), "x").unwrap();
        }
        let mut t = Tree::new(&d);
        let g = drawn(&mut t, 260.0, 240.0);
        let hits = tree_hits(&g);
        assert!(hits.len() >= 3 && hits.len() < 30, "only the rows that fit are drawn: {}", hits.len());
        assert!(t.select_action(hits[2].0 as u32));
        assert_eq!(t.sel, 2);
        assert!(!t.select_action(7), "an action that is not the tree's selects nothing");
        t.scroll_by(-1);
        let g = drawn(&mut t, 260.0, 240.0);
        let first = tree_hits(&g)[0].0;
        assert!(t.row_of_action(first as u32).is_some_and(|r| r > 0), "the wheel moved the first drawn row down");
    }

    #[test]
    fn the_rows_become_nodes_by_depth_with_the_marks_and_the_badge_in_the_detail() {
        let d = world("nodes");
        let mut t = Tree::new(&d);
        t.toggle(0);
        t.badges.insert("src".into(), "main \u{2191}1".into());
        let nodes = t.nodes(&|rel| match rel {
            "src/main.rs" => Some(true),
            "README.md" => Some(false),
            _ => None,
        });
        assert_eq!(nodes.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), vec!["src", "README.md"], "the top of the tree");
        let src = &nodes[0];
        assert_eq!(src.children.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), vec!["src/deep", "src/main.rs"], "an open folder holds its rows");
        assert!(src.detail.contains("main \u{2191}1"), "the repository state is the detail of the folder: {:?}", src.detail);
        assert!(src.children[1].detail.contains('\u{25CF}'), "an unsaved file has a filled dot: {:?}", src.children[1].detail);
        assert!(nodes[1].detail.contains('\u{25CB}'), "an open saved file has a ring");
        assert!(!src.children[0].children.is_empty(), "a closed folder is a branch (it has something to open), though its rows are not read yet");
    }

    #[test]
    fn a_found_list_is_flat_rows_named_by_their_path() {
        let d = world("found");
        let mut t = Tree::new(&d);
        t.set_filter("rs");
        let nodes = t.nodes(&|_| None);
        assert!(nodes.len() >= 2 && nodes.iter().all(|n| n.children.is_empty() && n.label == n.id), "{nodes:?}");
        let g = drawn(&mut t, 260.0, 240.0);
        assert_eq!(tree_hits(&g).len(), nodes.len());
    }

    #[test]
    fn a_folder_row_carries_the_repository_badge_inside_its_row_at_any_width() {
        let d = world("badge");
        let mut t = Tree::new(&d);
        t.badges.insert("src".into(), "main ↑1 ↓2 ✎3 +1".into());
        for w in [140.0f32, 260.0, 520.0] {
            let mut g = Gfx::new(600, 400);
            g.clear(rgb(8, 11, 26));
            t.draw(&mut g, R::new(0.0, 0.0, w, 400.0), 1.0, true, CYAN, &|_| None);
            for h in tree_hits(&g) {
                assert!(h.1.x + h.1.w <= w + 0.5, "row {} fits {w}", h.2);
            }
            assert!(tree_hits(&g).iter().any(|h| h.2 == "src"), "the folder row is there at width {w}");
        }
    }

    /// KI-48361 (test first): an empty workspace folder says ONE thing (the tree's own sentence); the SDK list's "Nothing here yet."
    /// is not drawn under or over it. Same for a search that matches nothing. Drawn at the real pane size (a 2560x1600 screen).
    #[test]
    fn an_empty_folder_and_an_empty_search_each_draw_exactly_one_empty_text() {
        let d = world("emptytext");
        let e = d.join("empty-ws");
        std::fs::create_dir_all(&e).unwrap();
        for (tag, search) in [("empty folder", false), ("no match", true)] {
            let mut t = Tree::new(if search { &d } else { &e });
            if search {
                t.set_filter("zzzz-no-such-file");
                assert!(t.found.as_ref().is_some_and(|f| f.is_empty()));
            }
            for (w, h, s) in [(560.0f32, 1500.0f32, 1.5f32), (260.0, 400.0, 1.0)] {
                let mut g = Gfx::new(w as u32, h as u32);
                g.clear(rgb(8, 11, 26));
                g.layout_log = Default::default();
                t.draw(&mut g, R::new(0.0, 0.0, w, h), s, true, CYAN, &|_| None);
                let empties: Vec<_> = g
                    .layout_log
                    .texts
                    .iter()
                    .filter(|x| x.3.contains("empty") || x.3.contains("Nothing") || x.3.contains("No file") || x.3.contains("matches"))
                    .collect();
                assert_eq!(empties.len(), 1, "{tag} at {w}x{h}: exactly one empty-state text, got {:?}", g.layout_log.texts.iter().map(|x| x.3.clone()).collect::<Vec<_>>());
                for a in &empties {
                    for b in &empties {
                        if a.0 != b.0 {
                            let (ra, rb) = (a.1, b.1);
                            assert!(ra.x + ra.w <= rb.x || rb.x + rb.w <= ra.x || ra.y + ra.h <= rb.y || rb.y + rb.h <= ra.y, "the texts overlap: {ra:?} {rb:?}");
                        }
                    }
                }
            }
        }
    }
}
