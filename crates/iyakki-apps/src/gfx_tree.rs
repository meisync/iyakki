//! F-SDK-229t: the SDK `TreeView` on a page drawn with the pixel toolkit (`Gfx`), the bridge of `gfx_dialog.rs` for a tree. The tree is drawn through the SDK's pixel
//! canvas (`RasterCanvas`), so it has the indent, the guide lines, the arrows and the row spacing of every SDK tree; a tap on a row is an `Event::Row(action)` hit
//! whose action the tree knows (`TreeView::row_of_action`). The page keeps the rows (the model); this draws them and says where each row went.

use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::{Select, ACTIONS};
use iyakki_ui_sdk::raster::RasterCanvas;
use iyakki_ui_sdk::size::Metrics;
use iyakki_ui_sdk::skin::Skin;
use iyakki_ui_sdk::tokens::Tokens;
use iyakki_ui_sdk::treeview::{Node, TreeView};
use iyakki_uikit::gfx::Gfx;
use iyakki_uikit::ui::{Event, R};

/// A tree on a Gfx page: the SDK tree, the first action number it uses and where its rows went in the last drawing.
pub struct GfxTree {
    pub tv: TreeView,
    base: usize,
    rects: Vec<(R, usize)>,
}

impl GfxTree {
    /// A tree with no search field, no count line and no panel of its own; `base` is the first of the [`ACTIONS`] numbers it takes.
    pub fn new(base: u32) -> GfxTree {
        let mut tv = TreeView::new(base, Select::Single);
        tv.pick.searchable = false;
        tv.plain_surface = true;
        tv.foot_text = Some(String::new());
        GfxTree { tv, base: base as usize, rects: Vec::new() }
    }

    /// The row a hit action stands for, when it is one of this tree's rows.
    pub fn row_of(&self, action: usize) -> Option<usize> {
        if !(self.base..self.base + ACTIONS as usize).contains(&action) {
            return None;
        }
        self.tv.row_of_action(action as u32)
    }

    /// Where each shown row (its place among all the rows) was drawn last, in the page's pixels.
    pub fn rects(&self) -> &[(R, usize)] {
        &self.rects
    }

    /// Show `roots` with the open branches `open` and the cursor on row `cursor`, drawn into `area` (pixels) at scale `s`.
    /// Nothing to show: forget the rows and their rects without drawing the SDK tree's own empty sentence (the page says its own).
    pub fn clear(&mut self) {
        self.tv.set_roots(Vec::new());
        self.rects.clear();
    }

    pub fn draw(&mut self, g: &mut Gfx, area: R, s: f32, roots: Vec<Node>, open: &dyn Fn(&str) -> bool, cursor: usize) {
        // every branch is opened or closed as the page says (the page owns what is open: its rows are read from the disk as folders open)
        fn branches(n: &Node, out: &mut Vec<String>) {
            if !n.children.is_empty() {
                out.push(n.id.clone());
            }
            n.children.iter().for_each(|c| branches(c, out));
        }
        let mut ids = Vec::new();
        roots.iter().for_each(|r| branches(r, &mut ids));
        self.tv.set_roots(roots);
        for id in ids {
            if open(&id) {
                self.tv.expand(&id);
            } else {
                self.tv.collapse(&id);
            }
        }
        self.tv.cursor_to_row(cursor);
        let look = crate::gfx_dialog::look();
        let m = Metrics::new(area.w / s, area.h / s, 1.0, 1.0, false).with_tokens(Tokens::of(&look)).with_skin(Skin::of(&look));
        let before = g.hits.len();
        let mut c = RasterCanvas::new(g, area, s);
        self.tv.draw(&mut c as &mut dyn Canvas, &look.theme, &m, Rect::new(0.0, 0.0, area.w / s, area.h / s));
        c.finish_frame();
        self.rects = g.hits[before..].iter().filter_map(|h| if let Event::Row(n) = h.ev { self.row_of(n).map(|r| (h.rect, r)) } else { None }).collect();
    }
}
