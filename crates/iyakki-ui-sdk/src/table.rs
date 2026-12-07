//! `Table`: rows of cells under a header row of columns, with a sort toggle on each header, row selection and buttons on each row
//! (F-SDK-622, shared widget W13). It is the list of [`crate::listview`] (the same [`Pick`]: selection kept by id, cursor, whole-row scroll,
//! drag and wheel) with columns, so a page of rules, headers, roles or machines does not draw its own grid.
//!
//! ```text
//! let mut t = Table::new(700, Select::Single, vec![Column::weight("name", "Name", 3.0).priority(0), Column::fixed("port", "Port", 5.0).right().priority(2),
//!                                                    Column::weight("note", "Note", 2.0).priority(1)]);
//! t.set_rows(vec![Row::new("r1", &["web", "443", "main site"]).action("edit", "Edit").danger_action("del", "Delete")]);
//! event(Action): if t.owns(a) { t.action(a) }    event(Key): if t.key(k) { return }    event(Wheel): t.wheel(n)    event(Gesture): t.gesture(&g);
//! view:          t.draw(c, th, &metrics, rect);
//! app:           t.take_activated()  t.take_row_action() -> (row id, action id)  t.take_sorted()  t.selection()
//! ```
//!
//! Columns. A column is `fixed` (a width in text sizes) or `weight` (a share of what is left after the fixed ones), has a smallest width (`min`),
//! a priority (0 is never dropped, a larger number goes first) and can be sorted or not. When the pane is too narrow for the smallest widths
//! of all of them, the columns with the largest priority number (the right-most among equals) are left out one by one until the rest fit; at
//! least one column always stays, and the footer says how many are hidden. A hidden column is still part of what a screen reader hears for the row.
//!
//! Sorting. A tap on a header (or S with the column picked by Left and Right) sorts by that column, ascending, and again for descending. Cells that
//! are both numbers compare as numbers, else the text compares without regard to case; equal cells keep the order the rows were given in. The table
//! sorts its own rows and also reports the choice (`take_sorted`) so an app that keeps the order elsewhere can follow.
//!
//! Several keys (2026-12-02, F-SDK-622): `sort_by_keys(&[("name", Asc), ("port", Desc)])` sorts by the first and breaks its ties by the next (three
//! keys at most, a column once); `sort_keys` says them. A tap on a header or `sort_by` starts a single key again. `hidden_cells(row_id)` gives the
//! title and cell of each hidden column of a row, for a detail dialog the app draws.
//!
//! Row buttons. Each row may carry up to [`MAX_ROW_ACTIONS`] buttons, drawn at its right, at least the smallest target high. When they do not fit
//! beside the cells (more than half the width) they are drawn one under the other and the rows grow. The key 1, 2 or 3 presses the cursor row's
//! first, second or third button. A tap on a row's button is the button only, never the row.
//!
//! Keys: Up, Down, Page Up, Page Down, Home and End move the cursor row; Enter activates it; Space flips it in a many-choice table; Left and Right
//! pick a header; S sorts by the picked header.

use std::cmp::Ordering;
use std::collections::BTreeSet;

use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
use crate::event::{Gesture, UiKey};
use crate::geom::Rect;
use crate::listview::{count_line, draw_foot, empty_line, Pick, Select, MAX_ROWS};
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::{Line, Radius, Space};
use crate::widgets;

/// The most columns, the most buttons on a row, the most rows kept and the longest cell and label kept.
pub const MAX_COLUMNS: usize = 16;
pub const MAX_ROW_ACTIONS: usize = 3;
pub const MAX_TABLE_ROWS: usize = 10_000;
const MAX_CELL: usize = 400;

const A_HEAD0: u32 = 0;
const A_ROW0: u32 = MAX_COLUMNS as u32;
const A_ACT0: u32 = A_ROW0 + MAX_ROWS;
/// How many action numbers a table uses from its base.
pub const ACTIONS: u32 = A_ACT0 + MAX_ROWS * MAX_ROW_ACTIONS as u32;

/// The narrowest a row button is, in text sizes, and the share of the width the buttons may take before they are stacked.
const EM_BUTTON: f32 = 4.0;
const BUTTON_SHARE: f32 = 0.5;
/// The smallest a weighted column is until `min` says otherwise, in text sizes.
const EM_WEIGHT_MIN: f32 = 4.0;
/// The width of the check box column of a many-choice table, in text sizes.
const EM_CHECK: f32 = 2.0;
/// F-SDK-7803: the narrowest and the widest a person may set a column, in text sizes.
pub const MIN_SET_EM: f32 = 2.0;
pub const MAX_SET_EM: f32 = 80.0;
/// F-SDK-7803: how close to the right edge of a header a finger must come down to resize that column, in text sizes.
const EM_GRIP: f32 = 0.6;

/// How wide a column is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ColWidth {
    /// This many text sizes.
    Fixed(f32),
    /// A share of what the fixed columns leave, by weight.
    Weight(f32),
}

/// Which way a column is sorted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortDir {
    Asc,
    Desc,
}

impl SortDir {
    pub fn name(self) -> &'static str {
        match self {
            SortDir::Asc => "ascending",
            SortDir::Desc => "descending",
        }
    }
}

/// The spec of one column.
#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    pub id: String,
    pub title: String,
    pub width: ColWidth,
    /// The smallest width in text sizes (a fixed column is never narrower than its own width).
    pub min_em: f32,
    /// 0 is never dropped on a narrow pane; larger goes first.
    pub priority: u8,
    pub sortable: bool,
    /// Cells are set against the right edge (numbers).
    pub right: bool,
}

fn clean(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(max).collect()
}

impl Column {
    fn make(id: &str, title: &str, width: ColWidth, min_em: f32) -> Column {
        Column { id: clean(id, MAX_CELL), title: clean(title, MAX_CELL), width, min_em, priority: 1, sortable: true, right: false }
    }

    pub fn fixed(id: &str, title: &str, em: f32) -> Column {
        let em = if em.is_finite() { em.max(1.0) } else { 1.0 };
        Column::make(id, title, ColWidth::Fixed(em), em)
    }

    pub fn weight(id: &str, title: &str, weight: f32) -> Column {
        let weight = if weight.is_finite() { weight.max(0.1) } else { 1.0 };
        Column::make(id, title, ColWidth::Weight(weight), EM_WEIGHT_MIN)
    }

    pub fn min(mut self, em: f32) -> Column {
        if em.is_finite() {
            self.min_em = em.max(1.0);
        }
        self
    }

    pub fn priority(mut self, p: u8) -> Column {
        self.priority = p;
        self
    }

    pub fn unsortable(mut self) -> Column {
        self.sortable = false;
        self
    }

    pub fn right(mut self) -> Column {
        self.right = true;
        self
    }
}

/// A button on a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowAction {
    pub id: String,
    pub label: String,
    pub danger: bool,
}

/// What a row says about itself by the colour of its text (F-SDK-2101): the Look's own colours, never a colour the app chooses. The words of the
/// cells still say the same thing, so a person who cannot tell the colours loses nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    /// The text colour of the Look.
    #[default]
    Normal,
    /// Healthy, running, ready (the Look's `ok`).
    Good,
    /// Needs a look (the Look's amber).
    Warn,
    /// Failed or broken (the Look's `err`).
    Bad,
    /// Idle, finished, not in use (the Look's muted text).
    Dim,
}

impl Tone {
    /// The colour of this tone in a Look.
    pub fn colour(self, th: &Theme) -> [u8; 4] {
        match self {
            Tone::Normal => th.text,
            Tone::Good => th.ok,
            Tone::Warn => th.amber,
            Tone::Bad => th.err,
            Tone::Dim => th.muted,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Tone::Normal => "normal",
            Tone::Good => "good",
            Tone::Warn => "warning",
            Tone::Bad => "bad",
            Tone::Dim => "idle",
        }
    }
}

/// One row: the app's own id (unique), one text per column (missing ones are empty), the tone of its text and its buttons.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub cells: Vec<String>,
    pub actions: Vec<RowAction>,
    pub tone: Tone,
}

impl Row {
    pub fn new(id: &str, cells: &[&str]) -> Row {
        Row { id: clean(id, MAX_CELL), cells: cells.iter().take(MAX_COLUMNS).map(|c| clean(c, MAX_CELL)).collect(), actions: Vec::new(), tone: Tone::Normal }
    }

    /// The colour the text of this row is drawn in (see [`Tone`]).
    pub fn tone(mut self, tone: Tone) -> Row {
        self.tone = tone;
        self
    }

    pub fn action(mut self, id: &str, label: &str) -> Row {
        if self.actions.len() < MAX_ROW_ACTIONS {
            self.actions.push(RowAction { id: clean(id, MAX_CELL), label: clean(label, MAX_CELL), danger: false });
        }
        self
    }

    pub fn danger_action(mut self, id: &str, label: &str) -> Row {
        if self.actions.len() < MAX_ROW_ACTIONS {
            self.actions.push(RowAction { id: clean(id, MAX_CELL), label: clean(label, MAX_CELL), danger: true });
        }
        self
    }
}

/// Which columns show and how wide, for the room `avail` between the cells' left and right edges: (column number, width) in column order.
/// Columns are left out by priority (largest number first, right-most among equals) until the smallest widths and the gaps fit; one stays always.
pub fn plan_columns(cols: &[Column], avail: f32, m: &Metrics) -> Vec<(usize, f32)> {
    let gap = m.gap(Space::Sm);
    let min_w = |c: &Column| m.em(c.min_em);
    let mut keep: Vec<usize> = (0..cols.len()).collect();
    let need = |keep: &[usize]| keep.iter().map(|&i| min_w(&cols[i])).sum::<f32>() + gap * keep.len().saturating_sub(1) as f32;
    while keep.len() > 1 && need(&keep) > avail + 0.001 {
        let worst = keep.iter().copied().max_by(|&a, &b| cols[a].priority.cmp(&cols[b].priority).then(a.cmp(&b))).expect("a column");
        keep.retain(|&i| i != worst);
    }
    let fixed_sum: f32 = keep.iter().map(|&i| if let ColWidth::Fixed(e) = cols[i].width { m.em(e) } else { min_w(&cols[i]) }).sum();
    let weights: f32 = keep.iter().map(|&i| if let ColWidth::Weight(w) = cols[i].width { w } else { 0.0 }).sum();
    let extra = (avail - fixed_sum - gap * keep.len().saturating_sub(1) as f32).max(0.0);
    keep.iter()
        .map(|&i| {
            let w = match cols[i].width {
                ColWidth::Fixed(e) => m.em(e),
                ColWidth::Weight(wt) => min_w(&cols[i]) + if weights > 0.0 { extra * wt / weights } else { 0.0 },
            };
            (i, if keep.len() == 1 { w.min(avail.max(0.0)) } else { w })
        })
        .collect()
}

/// F-SDK-7803: the plan of a table that scrolls sideways: every column is kept. When the smallest widths all fit it is [`plan_columns`]; when they do not,
/// each column has its smallest width and the plan lists the run that starts at column `first` and fits in `avail` (the last of the run may be cut short).
pub fn plan_sideways(cols: &[Column], avail: f32, m: &Metrics, first: usize) -> Vec<(usize, f32)> {
    let gap = m.gap(Space::Sm);
    let min_w = |c: &Column| m.em(c.min_em);
    let need: f32 = cols.iter().map(min_w).sum::<f32>() + gap * cols.len().saturating_sub(1) as f32;
    if need <= avail + 0.001 {
        return plan_columns(cols, avail, m);
    }
    let width_of = |c: &Column| if let ColWidth::Fixed(e) = c.width { m.em(e) } else { min_w(c) };
    let mut out = Vec::new();
    let mut x = 0.0;
    for (i, c) in cols.iter().enumerate().skip(first.min(cols.len().saturating_sub(1))) {
        let w = width_of(c);
        if x + w <= avail + 0.001 {
            out.push((i, w));
            x += w + gap;
        } else {
            // the first column of the run is always shown (cut to the room); a later one shows only when at least two text sizes of it are
            let left = avail - x;
            if out.is_empty() {
                out.push((i, w.min(avail.max(0.0))));
            } else if left >= m.em(MIN_SET_EM) {
                out.push((i, left));
            }
            break;
        }
    }
    out
}

/// How two cells compare: as numbers when both are, else as text without regard to case.
pub fn compare_cells(a: &str, b: &str) -> Ordering {
    match (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
        (Ok(x), Ok(y)) if x.is_finite() && y.is_finite() => x.partial_cmp(&y).unwrap_or(Ordering::Equal),
        _ => a.to_lowercase().cmp(&b.to_lowercase()),
    }
}

pub struct Table {
    base: u32,
    cols: Vec<Column>,
    rows: Vec<Row>,
    /// The row numbers in the order shown (sorted).
    order: Vec<usize>,
    sort: Option<(usize, SortDir)>,
    /// Keys that break the ties of `sort` (at most two more), set by `sort_by_keys`.
    then_by: Vec<(usize, SortDir)>,
    sorted_event: Option<(String, SortDir)>,
    row_action: Option<(String, String)>,
    head_cursor: usize,
    head_ring: bool,
    hidden: Vec<String>,
    /// F-SDK-7803: scroll sideways instead of dropping columns; the first column shown; the widths the person set (id, text sizes); the columns drawn last
    /// time; where their headers were; the size of a text size in pixels; a column being resized (number, its width when the finger came down);
    /// the first column when a sideways drag began.
    sideways: bool,
    first_col: usize,
    widths: Vec<(String, f32)>,
    vis: Vec<usize>,
    head_rects: Vec<(usize, Rect)>,
    em_px: f32,
    resizing: Option<(usize, f32)>,
    pan_from: Option<usize>,
    pub pick: Pick,
}

impl Table {
    pub fn new(action_base: u32, mode: Select, columns: Vec<Column>) -> Table {
        let mut pick = Pick::new(mode);
        pick.searchable = false;
        Table { base: action_base, cols: columns.into_iter().take(MAX_COLUMNS).collect(), rows: Vec::new(), order: Vec::new(), sort: None, then_by: Vec::new(), sorted_event: None, row_action: None, head_cursor: 0, head_ring: false, hidden: Vec::new(), sideways: false, first_col: 0, widths: Vec::new(), vis: Vec::new(), head_rects: Vec::new(), em_px: 0.0, resizing: None, pan_from: None, pick }
    }

    // ---- F-SDK-7803: sideways scroll and the widths the person sets (to remove: these methods, the fields `sideways`, `first_col`, `widths`, `vis`,
    // `head_rects`, `em_px`, `resizing`, `pan_from`, the `effective` plan in `draw`, the grips, the key + and - and the sideways drag in `gesture`) ----

    /// Scroll sideways instead of dropping columns (off by default: a narrow pane drops the columns of the largest priority number as before).
    pub fn set_sideways(&mut self, on: bool) {
        self.sideways = on;
        if !on {
            self.first_col = 0;
        }
    }

    /// The number of the first column shown (0 unless the table scrolls sideways).
    pub fn first_column(&self) -> usize {
        self.first_col
    }

    /// Move the first column shown by `n` columns (negative: back), within the table. Does nothing when the table does not scroll sideways.
    pub fn scroll_columns(&mut self, n: i32) {
        if self.sideways {
            self.first_col = (self.first_col as i64 + n as i64).clamp(0, self.cols.len().saturating_sub(1) as i64) as usize;
        }
    }

    /// The titles of the columns shown by the last drawing, left to right.
    pub fn visible_columns(&self) -> Vec<String> {
        self.vis.iter().filter_map(|&i| self.cols.get(i)).map(|c| c.title.clone()).collect()
    }

    /// Set the width of a column in text sizes (never below [`MIN_SET_EM`] and never above [`MAX_SET_EM`]); false when no column has that id.
    pub fn set_column_width(&mut self, id: &str, em: f32) -> bool {
        if !em.is_finite() || !self.cols.iter().any(|c| c.id == id) {
            return false;
        }
        let em = em.clamp(MIN_SET_EM, MAX_SET_EM);
        match self.widths.iter_mut().find(|(k, _)| k == id) {
            Some(w) => w.1 = em,
            None => self.widths.push((id.to_string(), em)),
        }
        true
    }

    /// The width the person set for a column, in text sizes (None: nobody resized it).
    pub fn column_width(&self, id: &str) -> Option<f32> {
        self.widths.iter().find(|(k, _)| k == id).map(|(_, w)| *w)
    }

    /// The width a column has now, in text sizes: the one set, else its fixed width, else what the last drawing gave it.
    fn current_em(&self, ci: usize) -> f32 {
        let col = &self.cols[ci];
        if let Some(w) = self.column_width(&col.id) {
            return w;
        }
        if let ColWidth::Fixed(e) = col.width {
            return e;
        }
        let px = self.head_rects.iter().find(|(i, _)| *i == ci).map_or(0.0, |(_, r)| r.w);
        if self.em_px > 0.0 && px > 0.0 { px / self.em_px } else { col.min_em }
    }

    /// The columns as they are planned now: the ones the person resized are fixed at their width.
    fn effective(&self) -> Vec<Column> {
        self.cols
            .iter()
            .map(|c| match self.column_width(&c.id) {
                Some(em) => Column { width: ColWidth::Fixed(em), min_em: em, ..c.clone() },
                None => c.clone(),
            })
            .collect()
    }

    pub fn owns(&self, a: u32) -> bool {
        a >= self.base && a < self.base + ACTIONS
    }

    pub fn columns(&self) -> &[Column] {
        &self.cols
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// The titles of the columns left out by the last drawing.
    pub fn hidden_columns(&self) -> &[String] {
        &self.hidden
    }

    /// The ids of the rows in the order shown.
    pub fn shown(&self) -> Vec<String> {
        self.order.iter().map(|&i| self.rows[i].id.clone()).collect()
    }

    pub fn sort_state(&self) -> Option<(&str, SortDir)> {
        self.sort.map(|(c, d)| (self.cols[c].id.as_str(), d))
    }

    /// Replace the rows (at most [`MAX_TABLE_ROWS`]; a later row with an id already used is dropped). Chosen ids that are gone are dropped.
    pub fn set_rows(&mut self, rows: Vec<Row>) {
        let mut seen = BTreeSet::new();
        self.rows = rows.into_iter().filter(|r| seen.insert(r.id.clone())).take(MAX_TABLE_ROWS).collect();
        for r in &mut self.rows {
            r.cells.resize(self.cols.len(), String::new());
            r.cells.truncate(self.cols.len());
        }
        self.pick.retain(&|id| seen.contains(id));
        self.resort();
        self.pick.clamp(self.order.len());
    }

    fn resort(&mut self) {
        self.order = (0..self.rows.len()).collect();
        if let Some((c, dir)) = self.sort {
            let rows = &self.rows;
            let then_by = &self.then_by;
            self.order.sort_by(|&a, &b| {
                let o = compare_cells(&rows[a].cells[c], &rows[b].cells[c]);
                let mut o = if dir == SortDir::Desc { o.reverse() } else { o };
                for &(k, d) in then_by {
                    if o != Ordering::Equal {
                        break;
                    }
                    let n = compare_cells(&rows[a].cells[k], &rows[b].cells[k]);
                    o = if d == SortDir::Desc { n.reverse() } else { n };
                }
                o.then(a.cmp(&b))
            });
        }
    }

    /// Sort by the column with this id from the app (nothing is queued for the app). An unknown or unsortable column does nothing.
    pub fn sort_by(&mut self, column_id: &str, dir: SortDir) -> bool {
        match self.cols.iter().position(|c| c.id == column_id && c.sortable) {
            Some(c) => {
                self.sort = Some((c, dir));
                self.then_by.clear();
                self.resort();
                true
            }
            None => false,
        }
    }

    /// Sort by up to three columns, the first the main one and each next breaking the ties of those before (a column named twice counts once).
    /// False, and nothing changes, when the list is empty or any column is unknown or unsortable.
    pub fn sort_by_keys(&mut self, keys: &[(&str, SortDir)]) -> bool {
        let mut chosen: Vec<(usize, SortDir)> = Vec::new();
        for (id, dir) in keys {
            match self.cols.iter().position(|c| c.id == *id && c.sortable) {
                Some(c) => {
                    if !chosen.iter().any(|(k, _)| *k == c) && chosen.len() < 3 {
                        chosen.push((c, *dir));
                    }
                }
                None => return false,
            }
        }
        let Some((&first, rest)) = chosen.split_first() else { return false };
        self.sort = Some(first);
        self.then_by = rest.to_vec();
        self.resort();
        true
    }

    /// The sort keys now in use, the main one first (empty when the rows are in the order they were given).
    pub fn sort_keys(&self) -> Vec<(String, SortDir)> {
        self.sort.iter().chain(self.then_by.iter()).map(|(c, d)| (self.cols[*c].id.clone(), *d)).collect()
    }

    /// The title and cell of each column the last drawing left out, for the row with this id (what a detail dialog lists). Empty when nothing is
    /// hidden or the row is not there.
    pub fn hidden_cells(&self, row_id: &str) -> Vec<(String, String)> {
        let Some(row) = self.rows.iter().find(|r| r.id == row_id) else { return Vec::new() };
        self.hidden.iter().filter_map(|title| self.cols.iter().position(|c| &c.title == title).map(|i| (title.clone(), row.cells[i].clone()))).collect()
    }

    fn toggle_sort(&mut self, c: usize) {
        if !self.cols.get(c).is_some_and(|c| c.sortable) {
            return;
        }
        let dir = match self.sort {
            Some((s, SortDir::Asc)) if s == c => SortDir::Desc,
            _ => SortDir::Asc,
        };
        self.sort = Some((c, dir));
        self.then_by.clear();
        self.sorted_event = Some((self.cols[c].id.clone(), dir));
        self.resort();
    }

    /// The chosen row ids, in the order shown.
    pub fn selection(&self) -> Vec<String> {
        self.order.iter().map(|&i| &self.rows[i].id).filter(|id| self.pick.is_chosen(id)).cloned().collect()
    }

    pub fn select(&mut self, id: &str) -> bool {
        self.rows.iter().any(|r| r.id == id) && self.pick.choose(id)
    }

    pub fn cursor_id(&self) -> Option<&str> {
        self.order.get(self.pick.cursor).map(|&i| self.rows[i].id.as_str())
    }

    pub fn take_activated(&mut self) -> Option<String> {
        self.pick.take_activated()
    }

    pub fn take_changed(&mut self) -> bool {
        self.pick.take_changed()
    }

    /// The (row id, button id) the person pressed since the last call.
    pub fn take_row_action(&mut self) -> Option<(String, String)> {
        self.row_action.take()
    }

    /// The (column id, direction) the person sorted by since the last call.
    pub fn take_sorted(&mut self) -> Option<(String, SortDir)> {
        self.sorted_event.take()
    }

    pub fn wheel(&mut self, n: i32) {
        self.pick.scroll_by(n, self.order.len());
    }

    /// The sideways wheel (F-KBD-9985), positive = towards the start (left), as [`crate::event::UiEvent::WheelX`]: moves the first column shown
    /// when the table scrolls sideways. True when it moved.
    pub fn wheel_x(&mut self, n: i32) -> bool {
        if !self.sideways || n == 0 {
            return false;
        }
        let before = self.first_col;
        self.scroll_columns(-n.clamp(-1000_i32, 1000_i32));
        self.first_col != before
    }

    pub fn gesture(&mut self, g: &Gesture) -> bool {
        // F-SDK-7803: a finger that comes down on the right edge of a header resizes that column; a drag over the rows that goes sideways scrolls the columns
        match *g {
            Gesture::DragStart { x, y } => {
                let grip = EM_GRIP * self.em_px.max(1.0);
                if let Some((ci, _)) = self.head_rects.iter().find(|(_, r)| y >= r.y && y <= r.bottom() && (x - r.right()).abs() <= grip) {
                    let ci = *ci;
                    self.resizing = Some((ci, self.current_em(ci)));
                    return true;
                }
                self.pan_from = (self.sideways && self.pick.area.contains(x, y)).then_some(self.first_col);
                let started = self.pick.drag(g, self.order.len());
                return self.pan_from.is_some() || started;
            }
            Gesture::Drag { dx, dy } | Gesture::DragEnd { dx, dy } => {
                let end = matches!(g, Gesture::DragEnd { .. });
                if let Some((ci, start)) = self.resizing {
                    let id = self.cols[ci].id.clone();
                    self.set_column_width(&id, start + dx / self.em_px.max(1.0));
                    if end {
                        self.resizing = None;
                    }
                    return true;
                }
                if let Some(from) = self.pan_from {
                    if dx.abs() > dy.abs() {
                        let avg = (self.head_rects.iter().map(|(_, r)| r.w).sum::<f32>() / self.head_rects.len().max(1) as f32).max(1.0);
                        self.first_col = (from as f32 - dx / avg).round().clamp(0.0, self.cols.len().saturating_sub(1) as f32) as usize;
                    }
                    if end {
                        self.pan_from = None;
                    }
                    if dx.abs() > dy.abs() {
                        return true;
                    }
                }
            }
            _ => {}
        }
        self.pick.drag(g, self.order.len())
    }

    fn press_row_button(&mut self, order_pos: usize, j: usize) {
        if let Some(&i) = self.order.get(order_pos) {
            if let Some(a) = self.rows[i].actions.get(j) {
                self.row_action = Some((self.rows[i].id.clone(), a.id.clone()));
            }
        }
    }

    pub fn action(&mut self, a: u32) -> bool {
        if !self.owns(a) {
            return false;
        }
        let r = a - self.base;
        if r < A_ROW0 {
            self.toggle_sort(r as usize);
            self.head_cursor = (r as usize).min(self.cols.len().saturating_sub(1));
        } else if r < A_ACT0 {
            let pos = self.pick.scroll + (r - A_ROW0) as usize;
            if let Some(&i) = self.order.get(pos) {
                self.pick.cursor = pos;
                let id = self.rows[i].id.clone();
                if self.pick.mode == Select::Multi {
                    self.pick.toggle(&id);
                } else {
                    self.pick.activate(&id);
                }
            }
        } else {
            let k = (r - A_ACT0) as usize;
            self.press_row_button(self.pick.scroll + k / MAX_ROW_ACTIONS, k % MAX_ROW_ACTIONS);
        }
        true
    }

    /// Returns whether the key was used.
    pub fn key(&mut self, k: UiKey) -> bool {
        let n = self.order.len();
        let page = self.pick.visible_rows.max(1) as i64;
        match k {
            UiKey::Up => self.pick.step(-1, n),
            UiKey::Down => self.pick.step(1, n),
            UiKey::PageUp => self.pick.step(-page, n),
            UiKey::PageDown => self.pick.step(page, n),
            UiKey::Home => self.pick.step(-(n as i64), n),
            UiKey::End => self.pick.step(n as i64, n),
            UiKey::Left => {
                self.head_ring = true;
                self.head_cursor = self.head_cursor.saturating_sub(1);
            }
            UiKey::Right => {
                self.head_ring = true;
                self.head_cursor = (self.head_cursor + 1).min(self.cols.len().saturating_sub(1));
            }
            UiKey::Char(d @ ('+' | '-')) if self.head_ring && !self.cols.is_empty() => {
                let ci = self.head_cursor.min(self.cols.len() - 1);
                let now = self.current_em(ci);
                let id = self.cols[ci].id.clone();
                self.set_column_width(&id, if d == '+' { now + 1.0 } else { now - 1.0 });
            }
            UiKey::Char('s') | UiKey::Char('S') => {
                if self.cols.is_empty() {
                    return false;
                }
                self.toggle_sort(self.head_cursor);
            }
            UiKey::Enter => {
                let Some(&i) = self.order.get(self.pick.cursor) else { return false };
                let id = self.rows[i].id.clone();
                self.pick.activate(&id);
            }
            UiKey::Char(' ') if self.pick.mode == Select::Multi => {
                let Some(&i) = self.order.get(self.pick.cursor) else { return false };
                let id = self.rows[i].id.clone();
                self.pick.toggle(&id);
            }
            UiKey::Char(d @ '1'..='3') => {
                let j = d as usize - '1' as usize;
                if self.order.get(self.pick.cursor).is_none_or(|&i| self.rows[i].actions.get(j).is_none()) {
                    return false;
                }
                self.press_row_button(self.pick.cursor, j);
            }
            _ => return false,
        }
        true
    }

    /// Draw the table in `area`: a panel, the header row, the rows that show and the footer line.
    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        widgets::panel(c, th, m, area);
        let (xs, sm, md) = (m.gap(Space::Xs), m.gap(Space::Sm), m.gap(Space::Md));
        let inner = area.inset(md);
        let sl = m.size(TypeRole::Label);
        let target = m.control_h();
        let head_h = target.max(sl + 2.0 * sm);
        let foot = m.size(TypeRole::Caption) + xs;
        // the buttons: side by side beside the cells when they take at most half the width, else stacked
        let bw = |c: &mut dyn Canvas, label: &str| m.em(EM_BUTTON).max(c.measure(sl, label, TextStyle::Bold) + 2.0 * m.gap(Space::Lg));
        let (mut natural, mut widest, mut most) = (0.0f32, 0.0f32, 0usize);
        for r in &self.rows {
            let ws: Vec<f32> = r.actions.iter().map(|a| bw(c, &a.label)).collect();
            natural = natural.max(ws.iter().sum::<f32>() + sm * ws.len().saturating_sub(1) as f32);
            widest = widest.max(ws.iter().copied().fold(0.0, f32::max));
            most = most.max(ws.len());
        }
        let cap = inner.w * BUTTON_SHARE;
        let stacked = most > 1 && natural > cap;
        let act_w = if most == 0 { 0.0 } else if stacked { widest.min(cap) } else { natural.min(cap) };
        let stack = if stacked { most } else { 1 };
        let row_h = target.max(sl + 2.0 * sm).max(stack as f32 * target + stack.saturating_sub(1) as f32 * m.gap(Space::Xxs) + 2.0 * m.gap(Space::Xxs));
        let check_w = if self.pick.mode == Select::Multi { m.em(EM_CHECK) } else { 0.0 };
        let cells_x = inner.x + check_w;
        let cells_w = (inner.w - check_w - if act_w > 0.0 { act_w + sm } else { 0.0 }).max(0.0);
        self.em_px = m.em(1.0);
        let eff = self.effective();
        let plan = if self.sideways {
            self.first_col = self.first_col.min(self.cols.len().saturating_sub(1));
            let mut p = plan_sideways(&eff, cells_w, m, self.first_col);
            // the picked header (Left and Right) is always on the screen: the run follows it
            while self.head_ring && self.head_cursor >= self.first_col && p.last().is_some_and(|(i, _)| *i < self.head_cursor) && self.first_col < self.head_cursor {
                self.first_col += 1;
                p = plan_sideways(&eff, cells_w, m, self.first_col);
            }
            if self.head_ring && self.head_cursor < self.first_col {
                self.first_col = self.head_cursor;
                p = plan_sideways(&eff, cells_w, m, self.first_col);
            }
            p
        } else {
            plan_columns(&eff, cells_w, m)
        };
        self.vis = plan.iter().map(|(i, _)| *i).collect();
        self.head_rects.clear();
        self.hidden = (0..self.cols.len()).filter(|i| !plan.iter().any(|(k, _)| k == i)).map(|i| self.cols[i].title.clone()).collect();
        if self.sideways {
            self.hidden.clear();
        }
        // the header
        let head = Rect::new(inner.x, inner.y, inner.w, head_h.min(inner.h));
        c.rrect(head, m.tokens.radius_for(Radius::Sm, head.h), th.well);
        let mut x = cells_x;
        for &(ci, w) in &plan {
            let col = &self.cols[ci];
            let r = Rect::new(x, head.y, w.min((head.right() - x).max(0.0)), head.h);
            self.head_rects.push((ci, r));
            // the grip: a thin line at the right edge, where a finger or the mouse takes hold to resize the column
            c.line(r.right() - 1.0, r.y + r.h * 0.25, r.right() - 1.0, r.bottom() - r.h * 0.25, m.line(Line::Normal), th.border);
            let mark = sl / 2.0;
            let sorted = self.sort.filter(|(s, _)| *s == ci).map(|(_, d)| d);
            let t = fit(c, sl, &col.title, TextStyle::Bold, (r.w - if sorted.is_some() { mark + sm } else { 0.0 } - sm).max(0.0));
            let tw = c.measure(sl, &t, TextStyle::Bold);
            let tx = if col.right { (r.right() - tw - sm - if sorted.is_some() { mark + sm } else { 0.0 }).max(r.x) } else { r.x + sm };
            c.text(tx, r.y + ((r.h - sl) / 2.0).max(0.0), sl, th.text, &t, TextStyle::Bold);
            if let Some(d) = sorted {
                let (ax, cy, wl) = (tx + tw + sm, r.y + r.h / 2.0, m.line(Line::Thick));
                if ax + mark <= r.right() {
                    let (a, b) = if d == SortDir::Asc { (cy + mark / 2.0, cy - mark / 2.0) } else { (cy - mark / 2.0, cy + mark / 2.0) };
                    c.line(ax, a, ax + mark / 2.0, b, wl, th.accent);
                    c.line(ax + mark / 2.0, b, ax + mark, a, wl, th.accent);
                }
            }
            if col.sortable && r.w > 0.0 {
                if self.head_ring && ci == self.head_cursor {
                    c.outline(r, m.tokens.radius_for(Radius::Sm, r.h), m.tokens.focus_width(), th.accent);
                }
                let mut h = Hit::new(self.base + A_HEAD0 + ci as u32, format!("Sort by {}", col.title), Role::Button);
                if let Some(d) = sorted {
                    h = h.with_state(Hit::SELECTED).with_value(d.name());
                }
                c.hit(r, h);
            }
            x += w + sm;
        }
        // the rows
        let list = Rect::new(inner.x, head.bottom() + xs, inner.w, (inner.bottom() - foot - head.bottom() - xs).max(0.0));
        self.pick.visible_rows = ((list.h / (row_h + xs)).floor() as usize).clamp(1, MAX_ROWS as usize);
        self.pick.area = list;
        self.pick.pitch = row_h + xs;
        let n = self.order.len();
        self.pick.clamp(n);
        if n == 0 {
            let size = m.size(TypeRole::Body);
            let t = fit(c, size, &empty_line("", self.rows.len()), TextStyle::Regular, list.w);
            c.text(list.x, list.y + xs, size, th.dim, &t, TextStyle::Regular);
        }
        let mut y = list.y;
        for (pos, &ri) in self.order.iter().enumerate().skip(self.pick.scroll).take(self.pick.visible_rows) {
            if y + row_h > list.bottom() + 0.5 {
                break;
            }
            let slot = (pos - self.pick.scroll) as u32;
            let row = &self.rows[ri];
            let chosen = self.pick.is_chosen(&row.id);
            let rr = Rect::new(list.x, y, list.w, row_h);
            let rad = widgets::surface(c, th, m, rr, if chosen { th.card_sel } else { th.card }, Radius::Sm, false);
            if pos == self.pick.cursor && !self.head_ring {
                c.outline(rr, rad, m.tokens.focus_width(), th.accent);
            }
            if self.pick.mode == Select::Multi {
                let mark = sl / 2.0;
                let b = Rect::new(rr.x + md, rr.y + rr.h / 2.0 - mark, mark * 2.0, mark * 2.0);
                let brad = m.tokens.radius_for(Radius::Sm, b.h);
                c.outline(b, brad, m.line(Line::Normal), th.border);
                if chosen {
                    c.rrect(b.inset(m.line(Line::Thick)), brad, th.accent);
                }
            }
            let ty = rr.y + ((rr.h - sl) / 2.0).max(0.0);
            let mut x = cells_x;
            for &(ci, w) in &plan {
                let w = w.min((rr.right() - x).max(0.0));
                let t = fit(c, sl, &row.cells[ci], TextStyle::Regular, (w - sm).max(0.0));
                let tw = c.measure(sl, &t, TextStyle::Regular);
                c.text(if self.cols[ci].right { (x + w - sm - tw).max(x) } else { x + sm }, ty, sl, row.tone.colour(th), &t, TextStyle::Regular);
                x += w + sm;
            }
            let name = if row.cells.first().is_some_and(|f| !f.is_empty()) { row.cells[0].clone() } else { row.id.clone() };
            let mut state = 0;
            if chosen {
                state |= Hit::SELECTED;
            }
            if self.pick.mode == Select::Multi && chosen {
                state |= Hit::CHECKED;
            }
            c.hit(rr, Hit { action: self.base + A_ROW0 + slot, name: name.clone(), role: Role::ListItem, state, value: row.cells.join("; ") });
            // the buttons, from the right edge
            let mut bx = rr.right() - sm;
            let acts = &row.actions;
            for (j, a) in acts.iter().enumerate().rev() {
                let w = if stacked { act_w } else { bw(c, &a.label).min(act_w) }.min((bx - rr.x).max(0.0));
                let r = if stacked {
                    Rect::new(bx - w, rr.y + m.gap(Space::Xxs) + j as f32 * (target + m.gap(Space::Xxs)), w, target)
                } else {
                    Rect::new(bx - w, rr.y + (rr.h - target) / 2.0, w, target)
                };
                let r = Rect::new(r.x, r.y.min((rr.bottom() - r.h).max(rr.y)), r.w, r.h);
                widgets::surface(c, th, m, r, th.button, Radius::Md, false);
                let t = fit(c, sl, &a.label, TextStyle::Bold, (r.w - 2.0 * m.gap(Space::Xxs)).max(0.0));
                let tw = c.measure(sl, &t, TextStyle::Bold);
                c.text(r.x + ((r.w - tw) / 2.0).max(0.0), r.y + ((r.h - sl) / 2.0).max(0.0), sl, if a.danger { th.err } else { th.text }, &t, TextStyle::Bold);
                c.hit(r, Hit::new(self.base + A_ACT0 + slot * MAX_ROW_ACTIONS as u32 + j as u32, format!("{} {}", a.label, name), Role::Button));
                if !stacked {
                    bx -= w + sm;
                }
            }
            y += row_h + xs;
        }
        let mut line = count_line(n, self.rows.len(), self.pick.chosen().len(), self.pick.mode);
        if self.sideways && self.vis.len() < self.cols.len() {
            let (a, b) = (self.vis.first().map_or(0, |i| i + 1), self.vis.last().map_or(0, |i| i + 1));
            line.push_str(&format!(" · columns {a}-{b} of {}: drag sideways or press Right", self.cols.len()));
        }
        if !self.hidden.is_empty() {
            line.push_str(&format!(" · {} column{} hidden", self.hidden.len(), if self.hidden.len() == 1 { "" } else { "s" }));
        }
        draw_foot(c, th, m, Rect::new(inner.x, inner.bottom() - foot, inner.w, foot), &line);
    }
}
