//! DASH as an SDK app (migration of the native tile `iyakki-tile-dash` to the UI SDK, owner decision 2026-11-26), the read slice: the list of boards, one board with its
//! panels (line, area, bars, stat, gauge, table) over a time range, one panel enlarged, and the data sources with how each stands. As `UiApp` over a [`DashPort`].
//!
//! * The app runs no query, opens no data source, reads no file or clock: the port knows the person, their boards and sources; a panel that is still asking shows
//!   `Loading`, one that failed shows the data source's sentence, the others show their chart. The panels' pictures are the SDK's chart widget (`iyakki_ui_sdk::chart`).
//! * Pages instead of the old board with a chat beside it: **Boards**, **Board** (the panels in a scroll area; a wide pane keeps the 24-column grid of the old tile,
//!   a narrow one stacks them), **Panel** (one enlarged) and **Sources**.
//!
//! The editing side (F-SDK-1241): an editor page ([`edit`]) for a board's panels and variables (add, edit in a form with the query as text, duplicate, remove, move,
//! resize, undo, save), a new board (empty or from a template), import and export of a board and the CSV of a panel, delete. The rest of the old screen (F-SDK-1242): the
//! enlarged panel shows a hover tooltip and zooms into a window of time by dragging, stacked bars, pie, donut and heatmap pictures, a second axis, thresholds, a table
//! that sorts and pages, the state of each data source on request, a banner that leads to the data sources when a panel failed, and sharing a board with other accounts.
//! Not here: the assistant beside the board, adding a data source and the query box with a multiline editor and completion (new rows, see FEATURES.md). Every colour is
//! the Look's, every size the skin's; the board, the lists and the enlarged panel scroll by wheel, trackpad, a finger and keys.

#[cfg(feature = "tile")]
pub mod core_port;
#[cfg(all(target_arch = "wasm32", feature = "tile"))]
mod guest;

/// `tile.wasm`: the wasm32 build of this app (`cargo build --release --lib --target wasm32-unknown-unknown -p iyakki-app-dash --features tile`, recorded in
/// `tile.wasm.sha256`), the module the browser host serves as the DASH tile (F-SDK-2107). `tests/wasm32_guest.rs` builds it again and checks it behaves.
#[cfg(not(target_arch = "wasm32"))]
pub const TILE_WASM: &[u8] = include_bytes!("../tile.wasm");

/// The capabilities the tile asks for (the same as `tile_caps` in `app.toml`): the browser tile host serves the `dash` domain (`tiledash.rs`) and the dock.
pub const TILE_CAPS: [&str; 3] = ["dash", "assistant", "dock"];

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::chart;
use iyakki_ui_sdk::assistant::{AssistantPort, ContextItem, ContextKind, SessionConfig};
use iyakki_ui_sdk::chatview::{wrap, ChatView};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::dash::{Board, BoardRow, DashPort, MemDash, PanelState, PanelView, ShareRow, SourceDraft, SourceFieldKind, SourceKind, SourceRepair, SourceRow, SourceState, TemplateRow, Visual, RANGES};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::{Item, ListView, Select};
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::tabs::TabStrip;
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::{Radius, Space};
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

mod chat_tools;
mod edit;
pub use chat_tools::tool_specs;

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "dash";

/// The colour of the tile: the Look's accent (the older tile's sky blue), so no colour is written here.
pub fn accent(th: &Theme) -> [u8; 4] {
    th.accent
}

pub const HINT: &str = "↑↓ choose · Enter open · s sources · r refresh · Esc back";

/// Every key and click, one per line (the help popup).
pub const HELP: [&str; 7] = [
    "DASH shows dashboards: graphs and tables over the data sources of this computer and of the lab.",
    "Boards · Up / Down choose a board, Enter opens it, s lists the data sources, r reads the list again",
    "Board · Left / Right choose the time range, 1 to 9 enlarge a panel, Up / Down / Page Up / Page Down scroll, r runs every panel again, Esc goes back",
    "Panel · r runs it again, Esc goes back to the board",
    "A panel says Loading while its query runs and gives the data source's own sentence when it fails; the other panels stay.",
    "This screen only reads. Editing a board, the query box, sharing and the assistant are the usual DASH screen's for now.",
    "The time axis is in UTC.",
];

// ---- action numbers (a hit region's action)
const A_TABS: u32 = 10;
const A_BACK: u32 = 40;
const A_REFRESH: u32 = 41;
const A_SOURCES: u32 = 42;
const A_NEW: u32 = 43;
const A_TEMPLATES: u32 = 44;
const A_IMPORT: u32 = 45;
const A_EDIT: u32 = 46;
const A_DELETE: u32 = 47;
const A_SHARE: u32 = 48;
const A_EXPORT: u32 = 49;
const A_CSV: u32 = 50;
const A_RESET: u32 = 51;
const A_TEST: u32 = 52;
const A_TEST_ALL: u32 = 53;
const A_MAKE: u32 = 54;
const A_SORT: u32 = 55;
const A_NEXT_ROWS: u32 = 56;
const A_PREV_ROWS: u32 = 57;
/// F-SDK-3033 (2026-12-02): the Sources page's "Use cluster address" button. To remove: delete this, `repairs`, `refresh_repairs`, `ask_repair`, `Ask::Repair` and the button.
const A_REPAIR: u32 = 58;
/// F-SDK-7497 (2026-12-02): "Install <name>" and "Remove this source" on the Sources page. To remove: delete these two, `plans`, `request`, `ask_remove_source`, `Ask::RemoveSource` and the buttons.
const A_INSTALL: u32 = 59;
const A_REMOVE_SRC: u32 = 60;
/// F-SDK-3032 (2026-12-02): "Add data source" and "Edit data source" on the Sources page. To remove: delete these, `src_kinds`, `open_source_form`, `source_fields_form`,
/// `submit_source`, `HomeForm::SourceKind`, `HomeForm::SourceFields` and the two buttons.
const A_ADD_SRC: u32 = 61;
const A_EDIT_SRC: u32 = 62;
const A_FORM: u32 = 8000;
const A_DLG: u32 = 8100;
const A_TPL: u32 = 210_000;
const A_TEXT: u32 = 220_000;
const A_SCROLL: u32 = 70;
/// F-SDK-3031 (2026-12-02, lane A2): the Assistant button of the open board and the chat view's action numbers. To remove: delete these, `Page::Assist`, the `chat` field,
/// `with_assistant`, `open_assist`, `assist_context` and assistant_tests.rs.
const A_ASSIST: u32 = 72;
const CHAT_BASE: u32 = 400_000;
const A_DISMISS: u32 = 71;
const A_LIST: u32 = 200_000;
const A_PANEL: u32 = 300_000;

// ---- named proportions
/// How tall one row of the board's grid is, in body text sizes.
const ROW_EM: f32 = 2.4;
/// The smallest a card is, in body text sizes, so a one-row panel is still readable.
const MIN_CARD_EM: f32 = 9.0;
/// A pane at least this many label sizes wide keeps the grid's columns.
const WIDE_EM: f32 = 48.0;
/// The grid has this many columns (the old tile's).
const COLS: i32 = 24;
/// A card shows a data source's first notice only when it has this many text rows of room.
const NOTE_ROWS: usize = 3;
/// The most rows of a sentence the status line takes.
const SAY_ROWS: usize = 2;
/// The host's heartbeat milliseconds between two readings of the open board, and of the list of boards.
const BOARD_MS: u64 = 500;
/// The buttons of a page may take this share of the pane's height; the least needed (the last of the list) are left out when they do not fit.
const BUTTON_SHARE: f32 = 0.2;
/// The banner over a board that has a failed panel needs this many control heights of room under it, or it is left out (each failed card says its own sentence).
const BANNER_ROOM: f32 = 13.0;
/// A table panel shows this many rows on a page.
const TABLE_ROWS: usize = 20;
/// A drag shorter than this many smallest targets is a tap, not a zoom.
const ZOOM_MIN_DRAG: f32 = 0.5;
/// The lines of an exported text the page shows, and the longest line.
const TEXT_LINES: usize = 2000;
const TEXT_CHARS: usize = 200;
/// The tooltip is at most this many text sizes wide.
const TIP_WIDTH_EM: f32 = 22.0;
/// How strong the colour of the window being dragged is (out of 255).
const SELECT_ALPHA: u8 = 70;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Boards,
    Board,
    Panel,
    Sources,
    /// The editor of one board (F-SDK-1241).
    Edit,
    /// The templates to make a board from.
    Templates,
    /// An exported text (a board, a panel's CSV), line by line.
    Text,
    /// F-SDK-3031: the assistant beside the open board.
    Assist,
}

enum HomeForm {
    New,
    Import,
    FromTemplate(String),
    Share(String),
    /// F-SDK-3032: step one of adding a source (its name and kind).
    SourceKind,
    /// F-SDK-3032: the fields of a kind (the draft it started from, so the id and the untouched values stay).
    SourceFields(SourceDraft),
}

enum Ask {
    Delete(String),
    Share(String, Vec<ShareRow>),
    /// F-SDK-3033: change this source's address to the cluster's (id).
    Repair(String),
    /// F-SDK-7497: take this source away (id, its name for the sentence).
    RemoveSource(String, String),
}

/// How the table of the enlarged panel is sorted and paged: the column and whether it runs down, and the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TableView {
    pub sort: Option<(usize, bool)>,
    pub page: usize,
}

/// The rows of a table as one page of them, sorted: a number sorts as a number (a trailing `%` or unit word is ignored), anything else as text. Returns the page's rows
/// and the number of rows in all.
pub fn table_page(rows: &[Vec<String>], view: TableView, per: usize) -> (Vec<Vec<String>>, usize) {
    let mut v: Vec<Vec<String>> = rows.to_vec();
    if let Some((col, desc)) = view.sort {
        let num = |s: &str| s.trim().trim_end_matches(|c: char| !c.is_ascii_digit() && c != '.').trim().replace(',', "").parse::<f64>().ok();
        v.sort_by(|a, b| {
            let (x, y) = (a.get(col).map(String::as_str).unwrap_or(""), b.get(col).map(String::as_str).unwrap_or(""));
            let o = match (num(x), num(y)) {
                (Some(p), Some(q)) => p.partial_cmp(&q).unwrap_or(std::cmp::Ordering::Equal),
                _ => x.cmp(y),
            };
            if desc {
                o.reverse()
            } else {
                o
            }
        });
    }
    let total = v.len();
    let first = (view.page * per.max(1)).min(total.saturating_sub(1) / per.max(1) * per.max(1));
    (v.into_iter().skip(first).take(per.max(1)).collect(), total)
}

pub struct DashApp {
    port: Box<dyn DashPort>,
    page: Page,
    boards: Vec<BoardRow>,
    list: ListView,
    sources: Vec<SourceRow>,
    /// F-SDK-3033: the cluster address each failed source could use instead: (id, address now, cluster address). Asked of the port when the page loads or a source is tried, never per frame.
    repairs: Vec<(String, String, String)>,
    /// F-SDK-7497: the other plans of the failed sources (not installed, cluster cannot be asked), by source id.
    plans: Vec<(String, SourceRepair)>,
    /// F-SDK-3032: the kinds the Add form offers, asked when the Sources page loads.
    src_kinds: Vec<SourceKind>,
    /// F-SDK-7497: a hand-over to another app (Store -> Setup) that the shell takes with `take_request`.
    request: Option<(String, String)>,
    src_list: ListView,
    board: Option<Board>,
    panel: Option<String>,
    tabs: TabStrip,
    scroll: ScrollArea,
    status: Option<(String, bool)>,
    last_board: Option<u64>,
    editor: Option<edit::Editor>,
    form: Option<(ModalForm, HomeForm)>,
    dialog: Option<(Dialog, Ask)>,
    /// F-SDK-811b: the card after its answer, drawn until its exit is over; `now` is the host clock of the last event or frame.
    fading: Option<Dialog>,
    now: u64,
    templates: Vec<TemplateRow>,
    tpl_list: ListView,
    text: Option<(String, ListView)>,
    table: TableView,
    /// The plot of the enlarged panel as last drawn: its rectangle and the times at its left and right edge (the drag that zooms is read against it).
    zoom_map: Option<(Rect, i64, i64)>,
    drag_from: Option<f32>,
    drag_to: f32,
    text_from: Page,
    /// F-SDK-3031: the assistant's conversation, when the host gave a port.
    chat: Option<ChatView>,
    /// F-SDK-2107: the person's time zone, minutes east of UTC, read from the port when a board opens; the time axis and the tooltips use it.
    zone: i32,
    /// The boards are not read yet (a WASM tile: its door to the core opens with the first beat, not while the module is made).
    lazy: bool,
}

/// The buttons that fit in `room` high at this width: the list is in order of need, and the last are left out first (never the first two).
pub(crate) fn fit_buttons<'a>(c: &mut dyn Canvas, m: &Metrics, width: f32, mut specs: Vec<ButtonSpec<'a>>, room: f32) -> Vec<ButtonSpec<'a>> {
    let (h, gap) = (m.control_h(), m.gap(Space::Xs));
    loop {
        let (mut x, mut rows) = (0.0f32, 0usize);
        for b in &specs {
            let w = widgets::button_width(c, m, b.label).min(width);
            if rows == 0 || (x > 0.0 && x + w > width + 0.5) {
                rows += 1;
                x = 0.0;
            }
            x += w + gap;
        }
        let height = if rows == 0 { 0.0 } else { rows as f32 * h + (rows - 1) as f32 * gap };
        if height <= room || specs.len() <= 2 {
            return specs;
        }
        specs.pop();
    }
}

impl DashApp {
    /// F-SDK-3031: the assistant beside the open board: the host hands it a port for a conversation of its own named `dash`. Without it the Assistant button is not offered.
    pub fn with_assistant(mut self, port: Box<dyn AssistantPort>) -> DashApp {
        let cfg = SessionConfig { conversation: "dash".into(), title: "DASH".into(), ..SessionConfig::default() };
        self.chat = Some(ChatView::new(port, cfg, CHAT_BASE));
        self
    }

    /// F-SDK-8400: whether the host gave the app an assistant port (the Assistant button is offered only then). To remove: delete with the tests of F-SDK-8400.
    pub fn has_assistant(&self) -> bool {
        self.chat.is_some()
    }

    /// F-SDK-3031: give the assistant's input the keys (a tap on it does the same).
    pub fn assistant_focus(&mut self) {
        if let Some(c) = self.chat.as_mut() {
            c.focused = true;
        }
    }

    /// F-SDK-3031: what the model is shown: the board, each panel with its query and the numbers it shows now (the last value of each line, a stat, a gauge, a bar).
    /// The model reads it as untrusted data; it changes nothing by itself.
    fn assist_context(&self) -> Vec<ContextItem> {
        use iyakki_ui_sdk::dash::Body;
        let Some(b) = self.board.as_ref() else { return Vec::new() };
        let mut t = format!("{} (range {})\n", b.title, b.range);
        for p in &b.panels {
            let nums = match &p.body {
                Body::Lines(ls) => ls.iter().filter_map(|l| l.points.last().map(|(_, v)| format!("{} {:.1}", l.name, v))).collect::<Vec<_>>().join(", "),
                Body::Stat { value, caption } => format!("{caption} {value:.1}"),
                Body::Gauge { value, .. } => format!("{value:.1}"),
                Body::Bars(bars) => bars.iter().map(|(n, v)| format!("{n} {v:.1}")).collect::<Vec<_>>().join(", "),
                _ => String::new(),
            };
            t.push_str(&format!("- {} [{}]: {}\n", p.title, p.unit.label(), nums));
        }
        vec![ContextItem::new(ContextKind::Document, &format!("Dashboard {}", b.title), &t)]
    }

    /// F-SDK-3031: open the assistant page for the open board.
    fn open_assist(&mut self) {
        let ctx = self.assist_context();
        if let Some(c) = self.chat.as_mut() {
            c.set_context(ctx);
            self.page = Page::Assist;
        }
    }

    /// The app over a port; the boards are read once now.
    pub fn new(port: Box<dyn DashPort>) -> DashApp {
        let mut a = DashApp {
            port,
            page: Page::Boards,
            boards: Vec::new(),
            list: ListView::new(A_LIST, Select::Single),
            sources: Vec::new(),
            repairs: Vec::new(),
            plans: Vec::new(),
            src_kinds: Vec::new(),
            request: None,
            src_list: ListView::new(A_LIST, Select::Single),
            board: None,
            panel: None,
            tabs: TabStrip::segmented(A_TABS, &RANGES),
            scroll: ScrollArea::new(A_SCROLL),
            status: None,
            last_board: None,
            editor: None,
            form: None,
            dialog: None,
            fading: None,
            now: 0,
            templates: Vec::new(),
            tpl_list: ListView::new(A_TPL, Select::Single),
            text: None,
            table: TableView::default(),
            zoom_map: None,
            drag_from: None,
            drag_to: 0.0,
            text_from: Page::Boards,
            chat: None,
            zone: 0,
            lazy: false,
        };
        a.reload_boards();
        a
    }

    /// The app over a port that is not asked yet: the first beat reads the boards. A WASM tile starts like this.
    pub fn deferred(port: Box<dyn DashPort>) -> DashApp {
        let mut a = DashApp::new(Box::new(MemDash::default()));
        a.port = port;
        a.boards.clear();
        a.list.set_items(Vec::new());
        a.lazy = true;
        a
    }

    /// An app over the demo boards: what a host shows before it has the core.
    pub fn empty() -> DashApp {
        DashApp::new(Box::new(MemDash::demo()))
    }

    // ---- what a test reads
    pub fn page(&self) -> Page {
        self.page
    }
    pub fn boards(&self) -> &[BoardRow] {
        &self.boards
    }
    pub fn board(&self) -> Option<&Board> {
        self.board.as_ref()
    }
    pub fn panel_id(&self) -> Option<&str> {
        self.panel.as_deref()
    }
    pub fn sources(&self) -> &[SourceRow] {
        &self.sources
    }
    pub fn status(&self) -> Option<&(String, bool)> {
        self.status.as_ref()
    }
    /// The board open in the editor.
    pub fn editing(&self) -> Option<&str> {
        self.editor.as_ref().filter(|_| self.page == Page::Edit).map(|e| e.spec().id.as_str())
    }
    /// The editor has changes not saved.
    pub fn edit_dirty(&self) -> bool {
        self.editor.as_ref().is_some_and(edit::Editor::dirty)
    }
    /// The editor's red line.
    pub fn edit_error(&self) -> &str {
        self.editor.as_ref().map_or("", edit::Editor::error)
    }
    /// The editor's green line.
    pub fn edit_notice(&self) -> &str {
        self.editor.as_ref().map_or("", edit::Editor::notice)
    }
    /// The panel the editor has chosen.
    pub fn edit_panel(&self) -> Option<&str> {
        self.editor.as_ref().and_then(edit::Editor::chosen)
    }
    /// The editor's board as it is now (its panels, variables and details).
    pub fn edit_spec(&self) -> Option<&iyakki_ui_sdk::dash::BoardSpec> {
        self.editor.as_ref().map(edit::Editor::spec)
    }
    /// Which list the editor shows: `panels` or `variables` (empty when no editor is open).
    pub fn edit_tab(&self) -> &'static str {
        match self.editor.as_ref().filter(|_| self.page == Page::Edit).map(edit::Editor::tab) {
            Some(edit::Tab::Panels) => "panels",
            Some(edit::Tab::Variables) => "variables",
            None => "",
        }
    }
    /// A form or a question is on screen.
    pub fn asking(&self) -> bool {
        self.dialog.is_some() || self.form.is_some() || self.editor.as_ref().is_some_and(|e| e.asking() || e.in_form())
    }
    /// The lines of the exported text page.
    pub fn text_lines(&self) -> Vec<String> {
        self.text.as_ref().map(|t| t.1.items().iter().map(|i| i.label.clone()).collect()).unwrap_or_default()
    }
    /// The templates on the templates page.
    pub fn templates(&self) -> &[TemplateRow] {
        &self.templates
    }
    /// How the open table panel is sorted and paged.
    pub fn table_view(&self) -> TableView {
        self.table
    }

    fn say(&mut self, text: impl Into<String>, ok: bool) {
        self.status = Some((text.into(), ok));
    }

    /// Ask the port for the list of boards and show it.
    pub fn reload_boards(&mut self) {
        match self.port.boards() {
            Ok(rows) => {
                let items = rows
                    .iter()
                    .map(|b| {
                        let detail = format!("{} panels{}", b.panels, if b.shared { " · shared with you" } else { "" });
                        Item::new(&b.id, &b.title).with_detail(&detail)
                    })
                    .collect();
                self.boards = rows;
                let keep = self.list.cursor_id().map(String::from);
                self.list.set_items(items);
                if let Some(k) = keep {
                    self.list.select(&k);
                }
            }
            Err(e) => {
                self.boards.clear();
                self.list.set_items(Vec::new());
                self.say(e.sentence(), false);
            }
        }
    }

    fn reload_sources(&mut self) {
        match self.port.sources() {
            Ok(rows) => {
                let items = rows
                    .iter()
                    .map(|s| {
                        let state = match &s.state {
                            SourceState::Ok => "Working".to_string(),
                            SourceState::Failed(why) => format!("Failed: {why}"),
                            SourceState::Unknown => "Not tried yet".to_string(),
                        };
                        let detail = format!("{} · {}{}", s.kind, state, if s.shared { " · shared" } else { "" });
                        Item::new(&s.id, &s.name).with_detail(&detail)
                    })
                    .collect();
                self.sources = rows;
                self.src_list.set_items(items);
                self.refresh_repairs();
                self.src_kinds = self.port.source_kinds().unwrap_or_default();
            }
            Err(e) => {
                self.sources.clear();
                self.src_list.set_items(Vec::new());
                self.say(e.sentence(), false);
            }
        }
    }

    /// F-SDK-3033: ask the port what could be done for each source that failed (only those; a source that works is not asked).
    fn refresh_repairs(&mut self) {
        let failed: Vec<String> = self.sources.iter().filter(|s| matches!(s.state, SourceState::Failed(_))).map(|s| s.id.clone()).collect();
        self.repairs.clear();
        self.plans.clear();
        for id in failed {
            match self.port.repair_plan(&id) {
                Ok(SourceRepair::UseCluster { from, to }) => self.repairs.push((id, from, to)),
                Ok(p @ (SourceRepair::NotInstalled { .. } | SourceRepair::NoCluster(_))) => self.plans.push((id, p)),
                _ => {}
            }
        }
    }

    /// F-SDK-3032: Add (no id) asks the name and the kind first; Edit opens the fields of the source under the cursor with its values.
    fn open_source_form(&mut self, edit: bool) {
        if self.src_kinds.is_empty() {
            self.say("Data sources cannot be added here.", false);
            return;
        }
        if !edit {
            let labels: Vec<String> = self.src_kinds.iter().map(|k| k.label.clone()).collect();
            let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
            let f = ModalForm::new(A_FORM, "Add a data source").with_submit("Next").text("Name", "", "what you call it in the list").required().choice("Kind", &refs, 0, "what it is");
            self.form = Some((f, HomeForm::SourceKind));
            return;
        }
        let Some(id) = self.src_list.cursor_id().map(str::to_string) else {
            self.say("Choose a data source first.", false);
            return;
        };
        match self.port.source_draft(&id) {
            Ok(d) => self.open_source_fields(d, false),
            Err(e) => self.say(e.sentence(), false),
        }
    }

    /// F-SDK-3032: the form of one kind, made from the kind's own field list. A secret field asks for the vault reference (the name it is kept under), never the secret.
    fn open_source_fields(&mut self, d: SourceDraft, focus_fields: bool) {
        let Some(kind) = self.src_kinds.iter().find(|k| k.kind == d.kind).cloned() else {
            self.say(format!("There is no kind of data source called {}.", d.kind), false);
            return;
        };
        let title = if d.id.is_empty() { format!("Add a {} data source", kind.label) } else { format!("Change {}", d.name) };
        let mut f = ModalForm::new(A_FORM, &title).with_submit("Save the data source").with_note(&kind.about).text("Name", &d.name, "what you call it in the list").required();
        for fld in &kind.fields {
            let have = |list: &[(String, String)]| list.iter().find(|x| x.0 == fld.key).map(|x| x.1.clone());
            let cur = have(&d.values).or_else(|| have(&d.secrets)).unwrap_or_else(|| fld.default.clone());
            let label = if fld.required { fld.label.clone() } else { format!("{} (optional)", fld.label) };
            f = match &fld.kind {
                SourceFieldKind::Bool => f.choice(&label, &["no", "yes"], usize::from(matches!(cur.as_str(), "true" | "yes" | "1")), &fld.help),
                SourceFieldKind::Choice(opts) => {
                    let refs: Vec<&str> = opts.iter().map(String::as_str).collect();
                    let at = opts.iter().position(|o| *o == cur).unwrap_or(0);
                    f.choice(&label, &refs, at, &fld.help)
                }
                SourceFieldKind::Number => f.number(&label, &cur, Some(0.0), None, &fld.help),
                SourceFieldKind::Path => f.path(&label, &cur, &fld.help),
                // F-SDK-7600: the reference field, and beside it a masked field for a NEW secret that goes to the vault (see `submit_source`)
                SourceFieldKind::Secret => f.text(&format!("{label} (vault reference)"), &cur, "a name in your vault, such as uvault:name").secret(&format!("{label} (new secret)"), "typed here it goes to your vault; this form keeps only its reference"),
                _ => f.text(&label, &cur, &fld.help),
            };
            if fld.required && !matches!(fld.kind, SourceFieldKind::Bool | SourceFieldKind::Choice(_)) {
                f = f.required();
            }
        }
        if focus_fields {
            f.set_focus(1);
        }
        self.form = Some((f, HomeForm::SourceFields(d)));
    }

    /// F-SDK-7600: the index of kind field `i` in the form (field 0 is the name; a secret field has a masked field after it).
    fn form_at(kind: &SourceKind, i: usize) -> usize {
        1 + i + kind.fields[..i].iter().filter(|f| f.kind == SourceFieldKind::Secret).count()
    }

    /// F-SDK-3032: read the form back into a draft (the secret fields into references) and hand it to the port; a refusal keeps the form open with the sentence on it.
    /// F-SDK-7600: a NEW secret typed in a masked field goes to the vault first (`DashPort::new_secret`) and the draft gets the reference it returns; the masked field
    /// is overwritten at once, whatever follows, and a later refusal keeps the reference (not the secret) in the reference field.
    fn submit_source(&mut self, mut form: ModalForm, from: SourceDraft) {
        let Some(kind) = self.src_kinds.iter().find(|k| k.kind == from.kind).cloned() else { return };
        let mut d = SourceDraft { id: from.id.clone(), kind: from.kind.clone(), name: form.value(0).trim().to_string(), values: Vec::new(), secrets: Vec::new() };
        for (i, fld) in kind.fields.iter().enumerate() {
            let at = Self::form_at(&kind, i);
            let mut v = match &fld.kind {
                SourceFieldKind::Bool => (if form.choice_of(at) == 1 { "true" } else { "false" }).to_string(),
                SourceFieldKind::Choice(opts) => opts.get(form.choice_of(at)).cloned().unwrap_or_default(),
                _ => form.value(at).trim().to_string(),
            };
            if fld.kind == SourceFieldKind::Secret {
                let mut typed = form.raw(at + 1);
                if !typed.is_empty() {
                    let made = self.port.new_secret(&format!("{} {}", kind.kind, fld.key), &typed);
                    // overwrite the typed secret everywhere it was held, whatever the answer
                    typed.replace_range(.., &"\0".repeat(typed.len()));
                    typed.clear();
                    form.clear_secrets();
                    match made {
                        Ok(r) => {
                            form.set_value(at, &r);
                            v = r;
                        }
                        Err(e) => {
                            form.set_error(Some(&e.sentence()));
                            self.form = Some((form, HomeForm::SourceFields(from)));
                            return;
                        }
                    }
                }
            }
            if v.is_empty() {
                continue;
            }
            if fld.kind == SourceFieldKind::Secret {
                d.secrets.push((fld.key.clone(), v));
            } else {
                d.values.push((fld.key.clone(), v));
            }
        }
        match self.port.save_source(&d) {
            Ok(id) => {
                self.reload_sources();
                self.src_list.select(&id);
                self.say(format!("{} was saved. Try it to see that it answers.", d.name), true);
            }
            Err(e) => {
                // keep what was typed: the person fixes the field and saves again. A sign-in field that does not hold a vault reference may hold the secret itself,
                // typed by mistake: it is emptied so the secret is not left drawn on the screen
                for (i, fld) in kind.fields.iter().enumerate() {
                    let at = Self::form_at(&kind, i);
                    let v = form.value(at);
                    if fld.kind == SourceFieldKind::Secret && !v.trim().is_empty() && !(v.trim().starts_with("uvault:") || v.trim().starts_with("vault:")) {
                        form.set_value(at, "");
                    }
                }
                form.set_error(Some(&e.sentence()));
                self.form = Some((form, HomeForm::SourceFields(from)));
            }
        }
    }

    /// F-SDK-7497: the plan of the source under the cursor, if it is one of the other outcomes.
    fn plan_under_cursor(&self) -> Option<(String, &SourceRepair)> {
        let id = self.src_list.cursor_id()?;
        self.plans.iter().find(|p| p.0 == id).map(|p| (p.0.clone(), &p.1))
    }

    /// F-SDK-7497: Install hands the person to Store -> Setup with the item chosen; the app changes nothing itself (the shell opens Store).
    fn install_under_cursor(&mut self) {
        if let Some((_, SourceRepair::NotInstalled { item: Some(item), .. })) = self.plan_under_cursor() {
            self.request = Some(("store".into(), format!("setup:{item}")));
        }
    }

    /// F-SDK-7497: removing a source asks first and names it; only the yes calls the port.
    fn ask_remove_source(&mut self) {
        let Some(id) = self.src_list.cursor_id().map(str::to_string) else { return };
        // KI-22002: any source can be removed (a `cluster://` one that cannot be tested included); the question names it and the engine audits it
        if !self.sources.iter().any(|s| s.id == id) {
            self.say("There is nothing to remove here.", false);
            return;
        }
        let name = self.sources.iter().find(|s| s.id == id).map(|s| s.name.clone()).unwrap_or_else(|| id.clone());
        let text = format!("{name} will be taken out of your data sources. Panels that use it show an error until you pick another. This is written down in the audit log.");
        self.dialog = Some((Dialog::ask(A_DLG, "Remove this data source?", &text, "Remove the source", true), Ask::RemoveSource(id, name)));
    }

    /// F-SDK-3033: the address of a source is about to change: ask, and say which source, from what and to what; nothing else about it changes.
    fn ask_repair(&mut self) {
        let Some(id) = self.src_list.cursor_id().map(str::to_string) else { return };
        let Some((_, from, to)) = self.repairs.iter().find(|r| r.0 == id).cloned() else {
            self.say("There is nothing to change for this data source.", false);
            return;
        };
        let name = self.sources.iter().find(|s| s.id == id).map(|s| s.name.clone()).unwrap_or_else(|| id.clone());
        let text = format!("{name} will use the address {to} instead of {from}. Its name, sign-in and options stay as they are. This is written down in the audit log.");
        self.dialog = Some((Dialog::ask(A_DLG, "Change this data source's address?", &text, "Change the address", false), Ask::Repair(id)));
    }

    /// Open a board of the list.
    pub fn open(&mut self, id: &str) {
        match self.port.open(id) {
            Ok(()) => {
                self.board = self.port.board();
                self.zone = self.port.zone_offset_min();
                self.sync_range();
                self.page = Page::Board;
                self.panel = None;
                self.scroll.to_top();
                self.status = None;
            }
            Err(e) => self.say(e.sentence(), false),
        }
    }

    fn sync_range(&mut self) {
        if let Some(b) = &self.board {
            if let Some(i) = RANGES.iter().position(|r| *r == b.range) {
                self.tabs.set_selected(i);
                let _ = self.tabs.take_changed();
            }
        }
    }

    fn close_board(&mut self) {
        self.port.close();
        self.board = None;
        self.panel = None;
        self.page = Page::Boards;
        self.reload_boards();
    }

    /// Enlarge the panel at `i` of the open board.
    pub fn open_panel(&mut self, i: usize) {
        if let Some(p) = self.board.as_ref().and_then(|b| b.panels.get(i)) {
            self.panel = Some(p.id.clone());
            self.page = Page::Panel;
            self.scroll.to_top();
        }
    }

    pub fn open_sources(&mut self) {
        self.reload_sources();
        self.page = Page::Sources;
        self.status = None;
    }

    fn reload_templates(&mut self) {
        match self.port.templates() {
            Ok(t) => {
                self.tpl_list.set_items(t.iter().map(|x| Item::new(&x.id, &x.title).with_detail(&format!("needs {} · {}", x.kind, x.about))).collect());
                self.templates = t;
            }
            Err(e) => {
                self.templates.clear();
                self.tpl_list.set_items(Vec::new());
                self.say(e.sentence(), false);
            }
        }
    }

    /// The board chosen on the list, else the open one.
    fn board_choice(&self) -> Option<String> {
        match self.page {
            Page::Boards => self.list.cursor_id().map(str::to_string),
            _ => self.board.as_ref().map(|b| b.id.clone()),
        }
    }

    fn open_editor(&mut self, id: &str) {
        match edit::Editor::open(&mut *self.port, id) {
            Ok(e) => {
                self.editor = Some(e);
                self.page = Page::Edit;
                self.status = None;
            }
            Err(s) => self.say(s, false),
        }
    }

    fn leave_edit(&mut self) {
        self.editor = None;
        self.page = Page::Boards;
        self.reload_boards();
    }

    /// Show an exported text line by line (long lines are cut for the row; more than the limit says how many were left out).
    fn show_text(&mut self, title: &str, text: &str) {
        let total = text.lines().count();
        let mut items: Vec<Item> = text
            .lines()
            .take(TEXT_LINES)
            .enumerate()
            .map(|(i, l)| {
                let label: String = if l.trim().is_empty() { "(blank line)".into() } else { l.chars().take(TEXT_CHARS).collect() };
                Item::new(&format!("l{i}"), &label)
            })
            .collect();
        if total > TEXT_LINES {
            items.push(Item::new("more", &format!("... and {} more lines", total - TEXT_LINES)));
        }
        let mut list = ListView::new(A_TEXT, Select::Single);
        list.pick.searchable = false;
        list.set_items(items);
        self.text = Some((title.to_string(), list));
        self.text_from = self.page;
        self.page = Page::Text;
        self.status = None;
    }

    fn open_new(&mut self) {
        self.form = Some((ModalForm::new(A_FORM, "New dashboard").with_submit("Make the dashboard").text("Title", "", "what it shows").required(), HomeForm::New));
    }

    fn open_import(&mut self) {
        self.form = Some((ModalForm::new(A_FORM, "Import a dashboard").with_submit("Import").text("Text", "", "the exported text of a dashboard").required(), HomeForm::Import));
    }

    fn open_template_form(&mut self) {
        let Some(id) = self.tpl_list.cursor_id().map(str::to_string) else {
            self.say("Choose a template first.", false);
            return;
        };
        let Some(t) = self.templates.iter().find(|t| t.id == id).cloned() else { return };
        let srcs: Vec<SourceRow> = self.port.sources().unwrap_or_default().into_iter().filter(|s| s.kind == t.kind).collect();
        if srcs.is_empty() {
            self.say(format!("This template needs a data source of the kind {}, and you have none.", t.kind), false);
            return;
        }
        let labels: Vec<String> = srcs.iter().map(|s| s.name.clone()).collect();
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let f = ModalForm::new(A_FORM, "Make a dashboard from the template").with_submit("Make the dashboard").text("Title", &t.title, "shown in the list").required().choice("Data source", &refs, 0, "the panels ask this one");
        // the source ids ride with the form: the choice is an index into the kind's sources
        self.form = Some((f, HomeForm::FromTemplate(format!("{id}\u{1}{}", srcs.iter().map(|s| s.id.clone()).collect::<Vec<_>>().join("\u{1}")))));
    }

    fn open_share_form(&mut self) {
        let Some(id) = self.board_choice() else { return };
        match self.port.shares(&id) {
            Ok(rows) => {
                let text = rows.iter().map(|r| format!("{}{}", r.name, if r.operator { "+" } else { "" })).collect::<Vec<_>>().join(", ");
                let f = ModalForm::new(A_FORM, "Share this dashboard").with_submit("Next").with_note("Names of accounts, separated by commas. A name with + after it may also run the panels' queries again; the others only look.").text("Accounts", &text, "ann, bob+");
                self.form = Some((f, HomeForm::Share(id)));
            }
            Err(e) => self.say(e.sentence(), false),
        }
    }

    fn parse_shares(text: &str) -> Vec<ShareRow> {
        text.split(',').map(str::trim).filter(|t| !t.is_empty()).map(|t| ShareRow { name: t.trim_end_matches('+').trim().to_string(), operator: t.ends_with('+') }).collect()
    }

    fn submit_form(&mut self) {
        let Some((form, what)) = self.form.take() else { return };
        match what {
            HomeForm::New => match self.port.create(form.value(0).trim(), None) {
                Ok(id) => {
                    self.reload_boards();
                    self.open_editor(&id);
                }
                Err(e) => self.say(e.sentence(), false),
            },
            HomeForm::Import => match self.port.import(&form.value(0)) {
                Ok(id) => {
                    self.reload_boards();
                    self.list.select(&id);
                    self.say(format!("Imported as {id}."), true);
                }
                Err(e) => self.say(e.sentence(), false),
            },
            HomeForm::FromTemplate(packed) => {
                let mut parts = packed.split('\u{1}');
                let tid = parts.next().unwrap_or("").to_string();
                let ids: Vec<&str> = parts.collect();
                let src = ids.get(form.choice_of(1)).copied().unwrap_or("");
                match self.port.create(form.value(0).trim(), Some((&tid, src))) {
                    Ok(id) => {
                        self.reload_boards();
                        self.open_editor(&id);
                    }
                    Err(e) => self.say(e.sentence(), false),
                }
            }
            HomeForm::SourceKind => {
                let Some(kind) = self.src_kinds.get(form.choice_of(1)).cloned() else { return };
                self.open_source_fields(SourceDraft { id: String::new(), kind: kind.kind, name: form.value(0).trim().to_string(), values: Vec::new(), secrets: Vec::new() }, true);
            }
            HomeForm::SourceFields(from) => self.submit_source(form, from),
            HomeForm::Share(id) => {
                let with = Self::parse_shares(&form.value(0));
                let title = self.boards.iter().find(|b| b.id == id).map(|b| b.title.clone()).or_else(|| self.board.as_ref().map(|b| b.title.clone())).unwrap_or_else(|| id.clone());
                let who = if with.is_empty() { "nobody (it stops being shared)".to_string() } else { with.iter().map(|w| format!("{} ({})", w.name, if w.operator { "may run the panels again" } else { "looks only" })).collect::<Vec<_>>().join(", ") };
                let text = format!("{title} will be shared with {who}. They see the numbers your data sources give for its panels.");
                self.dialog = Some((Dialog::ask(A_DLG, "Share this dashboard?", &text, "Share", false), Ask::Share(id, with)));
            }
        }
    }

    fn form_event(&mut self, ev: &UiEvent) {
        let Some((form, _)) = self.form.as_mut() else { return };
        let r = match ev {
            UiEvent::Action(a) if form.owns(*a) => form.action(*a),
            UiEvent::Key(k) => form.key(*k),
            UiEvent::KeyMod(k, m) => form.key_mod(*k, m.shift),
            UiEvent::Text(t) => form.text_in(t),
            UiEvent::Wheel(n) => {
                form.wheel(*n);
                FormEvent::None
            }
            _ => FormEvent::None,
        };
        match r {
            FormEvent::Submit => self.submit_form(),
            FormEvent::Cancel => self.form = None,
            _ => {}
        }
    }

    fn dialog_event(&mut self, ev: &UiEvent) {
        let Some((dlg, _)) = self.dialog.as_mut() else { return };
        let r = match ev {
            UiEvent::Action(a) if dlg.owns(*a) => dlg.action(*a),
            UiEvent::Key(k) => dlg.key(*k),
            UiEvent::Wheel(n) => {
                dlg.wheel(*n);
                DialogEvent::None
            }
            _ => DialogEvent::None,
        };
        let sure = match r {
            DialogEvent::None => return,
            DialogEvent::Answer(a) => a == "confirm",
            _ => false,
        };
        let Some((dlg, what)) = self.dialog.take() else { return };
        // the card is answered: its exit is seen until `view` finds it closed (no running clock, 0: dropped at once)
        if self.now > 0 {
            dlg.dismiss(self.now);
            self.fading = Some(dlg);
        }
        if !sure {
            return;
        }
        match what {
            Ask::Delete(id) => match self.port.delete(&id) {
                Ok(()) => {
                    if self.board.as_ref().is_some_and(|b| b.id == id) {
                        self.board = None;
                        self.page = Page::Boards;
                    }
                    self.reload_boards();
                    self.say(format!("Deleted {id}."), true);
                }
                Err(e) => self.say(e.sentence(), false),
            },
            Ask::RemoveSource(id, name) => match self.port.remove_source(&id) {
                Ok(()) => {
                    self.reload_sources();
                    self.say(format!("{name} was removed from the data sources."), true);
                }
                Err(e) => self.say(e.sentence(), false),
            },
            Ask::Repair(id) => match self.port.use_cluster_address(&id) {
                Ok(new) => {
                    self.reload_sources();
                    self.say(format!("The address is now {new}. Try the data source to see that it answers."), true);
                }
                Err(e) => self.say(e.sentence(), false),
            },
            Ask::Share(id, with) => match self.port.set_shares(&id, &with) {
                Ok(()) => self.say(if with.is_empty() { "The dashboard is not shared any more.".to_string() } else { format!("Shared with {}.", with.iter().map(|w| w.name.clone()).collect::<Vec<_>>().join(", ")) }, true),
                Err(e) => self.say(e.sentence(), false),
            },
        }
    }

    fn ask_delete(&mut self) {
        let Some(id) = self.board_choice() else {
            self.say("Choose a dashboard first.", false);
            return;
        };
        let title = self.boards.iter().find(|b| b.id == id).map(|b| b.title.clone()).unwrap_or_else(|| id.clone());
        self.dialog = Some((Dialog::ask(A_DLG, "Delete this dashboard?", &format!("{title} goes with its panels and variables. This cannot be undone."), "Delete the dashboard", true), Ask::Delete(id)));
    }

    fn export_board(&mut self) {
        let Some(id) = self.board_choice() else {
            self.say("Choose a dashboard first.", false);
            return;
        };
        match self.port.export(&id) {
            Ok(t) => {
                let title = self.boards.iter().find(|b| b.id == id).map(|b| b.title.clone()).unwrap_or(id);
                self.show_text(&format!("Exported · {title}"), &t);
            }
            Err(e) => self.say(e.sentence(), false),
        }
    }

    fn export_csv(&mut self) {
        let Some(id) = self.panel.clone() else { return };
        match self.port.panel_csv(&id) {
            Ok(t) => {
                let title = self.board.as_ref().and_then(|b| b.panels.iter().find(|p| p.id == id)).map(|p| p.title.clone()).unwrap_or(id);
                self.show_text(&format!("CSV · {title}"), &t);
            }
            Err(e) => self.say(e.sentence(), false),
        }
    }

    fn test_source(&mut self, all: bool) {
        let ids: Vec<String> = if all { self.sources.iter().map(|s| s.id.clone()).collect() } else { self.src_list.cursor_id().map(|s| vec![s.to_string()]).unwrap_or_default() };
        if ids.is_empty() {
            self.say("Choose a data source first.", false);
            return;
        }
        let mut failed = 0;
        for id in &ids {
            match self.port.test_source(id) {
                Ok(state) => {
                    if let Some(row) = self.sources.iter_mut().find(|s| &s.id == id) {
                        failed += usize::from(matches!(state, SourceState::Failed(_)));
                        row.state = state;
                    }
                }
                Err(e) => {
                    self.say(e.sentence(), false);
                    return;
                }
            }
        }
        self.rebuild_sources();
        self.refresh_repairs();
        self.say(if failed == 0 { format!("Tried {} data source{}: all answered.", ids.len(), if ids.len() == 1 { "" } else { "s" }) } else { format!("Tried {} data source{}: {failed} did not answer.", ids.len(), if ids.len() == 1 { "" } else { "s" }) }, failed == 0);
    }

    fn rebuild_sources(&mut self) {
        let keep = self.src_list.cursor_id().map(str::to_string);
        let items = self
            .sources
            .iter()
            .map(|s| {
                let state = match &s.state {
                    SourceState::Ok => "Working".to_string(),
                    SourceState::Failed(why) => format!("Failed: {why}"),
                    SourceState::Unknown => "Not tried yet".to_string(),
                };
                Item::new(&s.id, &s.name).with_detail(&format!("{} · {}{}", s.kind, state, if s.shared { " · shared" } else { "" }))
            })
            .collect();
        self.src_list.set_items(items);
        if let Some(k) = keep {
            self.src_list.select(&k);
        }
    }

    /// Sort the table of the open panel by the next column, then the other way, then no sort (the cycle of the Sort button).
    fn cycle_sort(&mut self) {
        let cols = self.board.as_ref().and_then(|b| b.panels.iter().find(|p| Some(&p.id) == self.panel.as_ref())).and_then(|p| if let iyakki_ui_sdk::dash::Body::Table { columns, .. } = &p.body { Some(columns.len()) } else { None }).unwrap_or(0);
        if cols == 0 {
            return;
        }
        self.table.sort = match self.table.sort {
            None => Some((0, false)),
            Some((c, false)) => Some((c, true)),
            Some((c, true)) if c + 1 < cols => Some((c + 1, false)),
            Some(_) => None,
        };
        self.table.page = 0;
    }

    fn table_rows(&self) -> usize {
        self.board.as_ref().and_then(|b| b.panels.iter().find(|p| Some(&p.id) == self.panel.as_ref())).and_then(|p| if let iyakki_ui_sdk::dash::Body::Table { rows, .. } = &p.body { Some(rows.len()) } else { None }).unwrap_or(0)
    }

    fn table_pages(&mut self, forward: bool) {
        let last = self.table_rows().saturating_sub(1) / TABLE_ROWS;
        self.table.page = if forward { (self.table.page + 1).min(last) } else { self.table.page.saturating_sub(1) };
    }

    /// Back to the time range the tabs show (leaves a window that was zoomed into).
    fn reset_window(&mut self) {
        let r = RANGES.get(self.tabs.selected()).copied().unwrap_or("1h");
        match self.port.set_range(r) {
            Ok(()) => self.board = self.port.board(),
            Err(e) => self.say(e.sentence(), false),
        }
    }

    fn zoomed(&self) -> bool {
        self.board.as_ref().is_some_and(|b| b.range == "custom")
    }

    fn range_changed(&mut self) {
        if let Some(i) = self.tabs.take_changed() {
            match self.port.set_range(RANGES[i.min(RANGES.len() - 1)]) {
                Ok(()) => self.board = self.port.board(),
                Err(e) => {
                    self.say(e.sentence(), false);
                    self.sync_range();
                }
            }
        }
    }

    fn refresh(&mut self) {
        match self.page {
            Page::Board | Page::Panel => {
                self.port.refresh();
                self.board = self.port.board();
            }
            Page::Sources => self.reload_sources(),
            Page::Boards => self.reload_boards(),
            Page::Templates => self.reload_templates(),
            Page::Edit | Page::Text | Page::Assist => {}
        }
    }

    // ---- events
    fn action(&mut self, a: u32) {
        match a {
            A_BACK => match self.page {
                Page::Board => self.close_board(),
                Page::Panel => self.page = Page::Board,
                Page::Text => self.page = self.text_from,
                Page::Assist => self.page = Page::Board,
                Page::Sources | Page::Templates if self.board.is_none() => self.page = Page::Boards,
                Page::Sources | Page::Templates => self.page = Page::Board,
                Page::Boards | Page::Edit => {}
            },
            A_REFRESH => self.refresh(),
            A_ASSIST => self.open_assist(),
            A_SOURCES => self.open_sources(),
            A_DISMISS => self.status = None,
            A_NEW => self.open_new(),
            A_IMPORT => self.open_import(),
            A_TEMPLATES => {
                self.reload_templates();
                self.page = Page::Templates;
                self.status = None;
            }
            A_EDIT => match self.board_choice() {
                Some(id) => self.open_editor(&id),
                None => self.say("Choose a dashboard first.", false),
            },
            A_DELETE => self.ask_delete(),
            A_SHARE => self.open_share_form(),
            A_EXPORT => self.export_board(),
            A_CSV => self.export_csv(),
            A_RESET => self.reset_window(),
            A_TEST => self.test_source(false),
            A_TEST_ALL => self.test_source(true),
            A_REPAIR => self.ask_repair(),
            A_INSTALL => self.install_under_cursor(),
            A_ADD_SRC => self.open_source_form(false),
            A_EDIT_SRC => self.open_source_form(true),
            A_REMOVE_SRC => self.ask_remove_source(),
            A_MAKE => self.open_template_form(),
            A_SORT => self.cycle_sort(),
            A_NEXT_ROWS => self.table_pages(true),
            A_PREV_ROWS => self.table_pages(false),
            a if self.tabs.owns(a) && self.page == Page::Board => {
                self.tabs.action(a);
                self.range_changed();
            }
            a if (A_PANEL..A_PANEL + 1000).contains(&a) && self.page == Page::Board => self.open_panel((a - A_PANEL) as usize),
            a if a >= A_LIST && a < A_PANEL && self.page == Page::Boards => {
                self.list.action(a);
                self.list_taken();
            }
            a if a >= A_LIST && a < A_PANEL && self.page == Page::Sources => {
                self.src_list.action(a);
                let _ = self.src_list.take_activated();
            }
            a if (A_TPL..A_TEXT).contains(&a) && self.page == Page::Templates => {
                self.tpl_list.action(a);
                if self.tpl_list.take_activated().is_some() {
                    self.open_template_form();
                }
            }
            a if a >= A_TEXT && a < A_TEXT + 100_000 && self.page == Page::Text => {
                if let Some((_, l)) = self.text.as_mut() {
                    l.action(a);
                    let _ = l.take_activated();
                }
            }
            _ => {
                self.scroll.action(a);
            }
        }
    }

    fn list_taken(&mut self) {
        if let Some(id) = self.list.take_activated() {
            self.open(&id);
        }
    }

    fn key(&mut self, k: UiKey) -> Flow {
        match self.page {
            // F-SDK-3031: the keys go to the chat's input while it has them; Esc then takes them back, and a second Esc returns to the board
            Page::Assist => match self.chat.as_mut() {
                Some(c) if c.focused || c.pending_approval().is_some() => {
                    c.key(k);
                }
                _ if k == UiKey::Esc => self.page = Page::Board,
                _ => {}
            },
            Page::Boards => match k {
                UiKey::Esc => return Flow::Back,
                UiKey::Char('s') => self.open_sources(),
                UiKey::Char('r') => self.refresh(),
                UiKey::Char('n') => self.open_new(),
                UiKey::Char('i') => self.open_import(),
                UiKey::Char('t') => self.action(A_TEMPLATES),
                UiKey::Char('e') => self.action(A_EDIT),
                UiKey::Char('x') => self.ask_delete(),
                _ => {
                    if self.list.key(k) {
                        self.list_taken();
                    }
                }
            },
            Page::Board => {
                if self.tabs.key(k) {
                    self.range_changed();
                    return Flow::Stay;
                }
                match k {
                    UiKey::Esc => self.close_board(),
                    UiKey::Char('r') => self.refresh(),
                    UiKey::Char('e') => self.action(A_EDIT),
                    UiKey::Char('w') => self.open_share_form(),
                    UiKey::Char('x') => self.export_board(),
                    UiKey::Char('z') if self.zoomed() => self.reset_window(),
                    UiKey::Char(d @ '1'..='9') => self.open_panel(d as usize - '1' as usize),
                    other => {
                        self.scroll.key(other);
                    }
                }
            }
            Page::Panel => match k {
                UiKey::Esc => self.page = Page::Board,
                UiKey::Char('r') => self.refresh(),
                UiKey::Char('c') => self.export_csv(),
                UiKey::Char('z') if self.zoomed() => self.reset_window(),
                UiKey::Char('o') => self.cycle_sort(),
                UiKey::Char('n') => self.table_pages(true),
                UiKey::Char('p') => self.table_pages(false),
                other => {
                    self.scroll.key(other);
                }
            },
            Page::Edit => {
                let out = match self.editor.as_mut() {
                    Some(e) => e.event(&UiEvent::Key(k), &mut *self.port),
                    None => edit::Out::Leave,
                };
                if out == edit::Out::Leave {
                    self.leave_edit();
                }
            }
            Page::Templates => match k {
                UiKey::Esc => self.page = if self.board.is_some() { Page::Board } else { Page::Boards },
                UiKey::Char('m') => self.open_template_form(),
                UiKey::Enter => self.open_template_form(),
                _ => {
                    let _ = self.tpl_list.key(k);
                }
            },
            Page::Text => match k {
                UiKey::Esc => self.action(A_BACK),
                _ => {
                    if let Some((_, l)) = self.text.as_mut() {
                        l.key(k);
                    }
                }
            },
            Page::Sources => match k {
                UiKey::Esc => self.page = if self.board.is_some() { Page::Board } else { Page::Boards },
                UiKey::Char('r') => self.refresh(),
                UiKey::Char('t') => self.test_source(false),
                UiKey::Char('a') => self.test_source(true),
                UiKey::Char('u') => self.ask_repair(),
                _ => {
                    if self.src_list.key(k) {
                        let _ = self.src_list.take_activated();
                    }
                }
            },
        }
        Flow::Stay
    }

    // ---- drawing
    fn draw_say(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, mut y: f32, width: f32) -> f32 {
        let small = m.size(TypeRole::Small);
        if let Some((text, good)) = self.status.clone() {
            let rows = wrap(c, small, TextStyle::Regular, &text, width);
            let top = y;
            for row in rows.iter().take(SAY_ROWS) {
                c.text(x, y, small, if good { th.ok } else { th.err }, row, TextStyle::Regular);
                y += m.leading(small);
            }
            c.hit(Rect::new(x, top, width, (y - top).max(m.min_target())), Hit::new(A_DISMISS, "Dismiss message", Role::Button).with_value(text));
            y += m.gap(Space::Sm);
        }
        y
    }

    fn view_boards(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, mut y: f32, width: f32, h: f32) {
        let mut specs = vec![ButtonSpec { key_hint: Some("s"), ..ButtonSpec::new("Data sources", A_SOURCES, false) }, ButtonSpec { key_hint: Some("r"), ..ButtonSpec::new("Refresh", A_REFRESH, false) }, ButtonSpec { key_hint: Some("n"), ..ButtonSpec::new("New dashboard", A_NEW, false) }];
        if self.list.cursor_id().is_some() {
            specs.push(ButtonSpec { key_hint: Some("e"), ..ButtonSpec::new("Edit", A_EDIT, false) });
            specs.push(ButtonSpec { key_hint: Some("x"), ..ButtonSpec::new("Delete", A_DELETE, false) });
        }
        specs.push(ButtonSpec { key_hint: Some("t"), ..ButtonSpec::new("Templates", A_TEMPLATES, false) });
        specs.push(ButtonSpec { key_hint: Some("i"), ..ButtonSpec::new("Import", A_IMPORT, false) });
        let specs = fit_buttons(c, m, width, specs, h * BUTTON_SHARE);
        let end = widgets::button_flow(c, th, m, Rect::new(x, y, width, h), &specs);
        y = end.bottom + m.gap(Space::Md);
        y = self.draw_say(c, th, m, x, y, width);
        if self.boards.is_empty() {
            if self.status.is_none() {
                c.text(x, y, m.size(TypeRole::Body), th.dim, "No dashboards yet.", TextStyle::Regular);
            }
            return;
        }
        self.list.draw(c, th, m, Rect::new(x, y, width, (h - y - m.gutter()).max(0.0)));
    }

    fn view_sources(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, mut y: f32, width: f32, h: f32) {
        // F-SDK-7497: the button's label names what would be installed; it must outlive the button list
        let plan = self.plan_under_cursor().map(|p| p.1.clone());
        let install_label = match &plan {
            Some(SourceRepair::NotInstalled { label, item: Some(_) }) => format!("Install {label}"),
            _ => String::new(),
        };
        let mut specs = vec![ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Back", A_BACK, false) }, ButtonSpec { key_hint: Some("r"), ..ButtonSpec::new("Refresh", A_REFRESH, false) }];
        if self.src_list.cursor_id().is_some() {
            specs.push(ButtonSpec { key_hint: Some("t"), ..ButtonSpec::new("Test", A_TEST, false) });
        }
        if !self.sources.is_empty() {
            specs.push(ButtonSpec { key_hint: Some("a"), ..ButtonSpec::new("Test all", A_TEST_ALL, false) });
        }
        // F-SDK-3033: offered only for the source under the cursor when the port has a plan for it
        if self.src_list.cursor_id().is_some_and(|id| self.repairs.iter().any(|r| r.0 == id)) {
            specs.push(ButtonSpec { key_hint: Some("u"), ..ButtonSpec::new("Use cluster address", A_REPAIR, false) });
        }
        // F-SDK-3032: add a source of any kind the port offers; change the one under the cursor
        if !self.src_kinds.is_empty() {
            specs.push(ButtonSpec::new("Add data source", A_ADD_SRC, false));
            if self.src_list.cursor_id().is_some() {
                specs.push(ButtonSpec::new("Edit data source", A_EDIT_SRC, false));
            }
        }
        // F-SDK-7497: the other outcomes of the plan for the source under the cursor
        let mut cluster_note = None;
        match plan {
            Some(SourceRepair::NotInstalled { item, .. }) => {
                if item.is_some() {
                    specs.push(ButtonSpec::new(&install_label, A_INSTALL, false));
                }
            }
            Some(SourceRepair::NoCluster(why)) => cluster_note = Some(format!("The cluster could not be asked ({why}). Start it in Store, then test again.")),
            _ => {}
        }
        // KI-22002: Remove is for every source under the cursor, whatever the plan says
        if self.src_list.cursor_id().is_some() {
            specs.push(ButtonSpec::new("Remove this source", A_REMOVE_SRC, false));
        }
        let specs = fit_buttons(c, m, width, specs, h * BUTTON_SHARE);
        let end = widgets::button_flow(c, th, m, Rect::new(x, y, width, h), &specs);
        let size = m.size(TypeRole::Body);
        c.text(x, end.bottom + m.gap(Space::Xs), size, th.text, "Data sources", TextStyle::Bold);
        let end_bottom = end.bottom + m.leading(size) + m.gap(Space::Xs);
        y = end_bottom + m.gap(Space::Md);
        y = self.draw_say(c, th, m, x, y, width);
        if let Some(note) = cluster_note {
            let t = fit(c, size, &note, TextStyle::Regular, width);
            c.text(x, y, size, th.dim, &t, TextStyle::Regular);
            y += m.leading(size) + m.gap(Space::Xs);
        }
        if self.sources.is_empty() {
            if self.status.is_none() {
                c.text(x, y, size, th.dim, "No data sources yet.", TextStyle::Regular);
            }
            return;
        }
        self.src_list.draw(c, th, m, Rect::new(x, y, width, (h - y - m.gutter()).max(0.0)));
    }

    /// Where each panel's card goes in a content column `width` wide: the 24-column grid on a wide pane, a stack in reading order on a narrow one. Returns
    /// the rectangles in the panels' order and the content height.
    fn layout(m: &Metrics, panels: &[PanelView], width: f32) -> (Vec<Rect>, f32) {
        let row = m.size(TypeRole::Body) * ROW_EM;
        let min_h = m.size(TypeRole::Body) * MIN_CARD_EM;
        let gap = m.gap(Space::Md);
        if width >= m.em(WIDE_EM) {
            let col = width / COLS as f32;
            let rects: Vec<Rect> = panels
                .iter()
                .map(|p| {
                    let (x, w) = (p.cell.x.clamp(0, COLS - 1) as f32 * col, p.cell.w.clamp(1, COLS) as f32 * col);
                    Rect::new(x, p.cell.y.max(0) as f32 * row, w.min(width - x).max(0.0), (p.cell.h.max(1) as f32 * row).max(min_h))
                })
                .collect();
            // a card that min_h made taller pushes nothing: the grid rows are the old tile's, the cards are inset by half a gap
            let rects: Vec<Rect> = rects.iter().map(|r| Rect::new(r.x, r.y, (r.w - gap).max(0.0), (r.h - gap).max(0.0))).collect();
            let h = rects.iter().map(|r| r.bottom()).fold(0.0, f32::max) + gap;
            return (rects, h);
        }
        let mut order: Vec<usize> = (0..panels.len()).collect();
        order.sort_by_key(|i| (panels[*i].cell.y, panels[*i].cell.x));
        let mut rects = vec![Rect::new(0.0, 0.0, 0.0, 0.0); panels.len()];
        let mut y = 0.0;
        for i in order {
            let h = (panels[i].cell.h.max(1) as f32 * row).max(min_h);
            rects[i] = Rect::new(0.0, y, width, h);
            y += h + gap;
        }
        (rects, y)
    }

    /// Draw one panel's card; the rectangle its chart was drawn in (none when the panel has no chart to show yet).
    fn draw_card(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, p: &PanelView, tap: Option<(usize, Rect)>, table: Option<TableView>, zone: i32) -> Option<Rect> {
        let mut chart_rect = None;
        widgets::surface(c, th, m, r, th.card, Radius::Md, false);
        let pad = m.gap(Space::Md);
        let label = m.size(TypeRole::Label);
        let title = fit(c, label, &p.title, TextStyle::Bold, (r.w - 2.0 * pad).max(0.0));
        c.text(r.x + pad, r.y + pad, label, th.text, &title, TextStyle::Bold);
        let top = r.y + pad + m.leading(label) + m.gap(Space::Xs);
        let body = Rect::new(r.x + pad, top, (r.w - 2.0 * pad).max(0.0), (r.bottom() - top - pad).max(0.0));
        let small = m.size(TypeRole::Small);
        match &p.state {
            PanelState::Loading => {
                c.text(body.x, body.y, small, th.dim, "Loading…", TextStyle::Regular);
            }
            PanelState::Failed(why) => {
                let mut y = body.y;
                for row in wrap(c, small, TextStyle::Regular, why, body.w).iter().take(SAY_ROWS + 2) {
                    c.text(body.x, y, small, th.err, row, TextStyle::Regular);
                    y += m.leading(small);
                }
            }
            PanelState::Ready => {
                let notes = p.notes.first().filter(|_| body.h > NOTE_ROWS as f32 * m.leading(small)).cloned();
                let chart_h = body.h - notes.as_ref().map_or(0.0, |_| m.leading(small));
                let shown = match (&p.body, table) {
                    (iyakki_ui_sdk::dash::Body::Table { columns, rows }, Some(tv)) => {
                        let (page, _) = table_page(rows, tv, TABLE_ROWS);
                        iyakki_ui_sdk::dash::Body::Table { columns: columns.clone(), rows: page }
                    }
                    _ => p.body.clone(),
                };
                let cr = Rect::new(body.x, body.y, body.w, chart_h.max(0.0));
                chart::draw_in(c, th, m, cr, p.visual, p.unit, &shown, &p.steps, zone);
                chart_rect = Some(cr);
                if let Some(n) = notes {
                    let t = fit(c, small, &n, TextStyle::Regular, body.w);
                    c.text(body.x, body.bottom() - small, small, th.muted, &t, TextStyle::Regular);
                }
            }
        }
        // the tap target is the part of the card inside the window (a card scrolled half out has no sliver to tap; the digit keys still open it)
        if let Some((i, window)) = tap {
            let (top, bottom) = (r.y.max(window.y), r.bottom().min(window.bottom()));
            if bottom - top >= m.min_target() {
                c.hit(Rect::new(r.x, top, r.w, bottom - top), Hit::new(A_PANEL + i as u32, format!("Panel {}", p.title), Role::Button));
            }
        }
        chart_rect
    }

    fn view_board(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, mut y: f32, width: f32, h: f32, hover: Option<(f32, f32)>) {
        let mut specs = vec![ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Back", A_BACK, false) }, ButtonSpec { key_hint: Some("r"), ..ButtonSpec::new("Refresh", A_REFRESH, false) }];
        if self.zoomed() {
            specs.push(ButtonSpec { key_hint: Some("z"), ..ButtonSpec::new("Back to the time range", A_RESET, true) });
        }
        specs.push(ButtonSpec { key_hint: Some("e"), ..ButtonSpec::new("Edit", A_EDIT, false) });
        if self.chat.is_some() {
            specs.push(ButtonSpec::new("Assistant", A_ASSIST, false));
        }
        specs.push(ButtonSpec { key_hint: Some("w"), ..ButtonSpec::new("Share", A_SHARE, false) });
        specs.push(ButtonSpec { key_hint: Some("x"), ..ButtonSpec::new("Export", A_EXPORT, false) });
        let specs = fit_buttons(c, m, width, specs, h * BUTTON_SHARE);
        let end = widgets::button_flow(c, th, m, Rect::new(x, y, width, h), &specs);
        y = end.bottom + m.gap(Space::Md);
        let Some(board) = self.board.clone() else { return };
        // a panel that could not ask its data source: say so and lead to the list of data sources
        let failed: Vec<&PanelView> = board.panels.iter().filter(|p| matches!(p.state, PanelState::Failed(_))).collect();
        if let Some(PanelView { state: PanelState::Failed(why), .. }) = failed.first().filter(|_| h - y >= m.control_h() * BANNER_ROOM) {
            let small = m.size(TypeRole::Small);
            let text = format!("{} panel{} could not get numbers: {why}", failed.len(), if failed.len() == 1 { "" } else { "s" });
            for row in wrap(c, small, TextStyle::Regular, &text, width).iter().take(SAY_ROWS) {
                c.text(x, y, small, th.err, row, TextStyle::Regular);
                y += m.leading(small);
            }
            let b = widgets::button_flow(c, th, m, Rect::new(x, y, width, h), &[ButtonSpec::new("Look at the data sources", A_SOURCES, false)]);
            y = b.bottom + m.gap(Space::Md);
        }
        let body = m.size(TypeRole::Body);
        let title = fit(c, body, &board.title, TextStyle::Bold, width);
        c.text(x, y, body, th.text, &title, TextStyle::Bold);
        y += m.leading(body) + m.gap(Space::Xs);
        y = self.draw_say(c, th, m, x, y, width);
        y += self.tabs.draw(c, th, m, Rect::new(x, y, width, h)) + m.gap(Space::Md);
        let area = Rect::new(x, y, width, (h - y - m.gutter()).max(0.0));
        if board.panels.is_empty() {
            c.text(area.x, area.y, m.size(TypeRole::Small), th.dim, "This dashboard has no panels.", TextStyle::Regular);
            return;
        }
        let zone = self.zone;
        let mut scroll = std::mem::replace(&mut self.scroll, ScrollArea::new(A_SCROLL));
        // F-SDK-3034: the chart rectangle of each card drawn, in content coordinates, with the card's index
        let mut charts: Vec<(usize, Rect)> = Vec::new();
        scroll.draw(c, th, m, area, &mut |cc, view| {
            let (rects, height) = Self::layout(m, &board.panels, view.w);
            for (i, (p, r)) in board.panels.iter().zip(&rects).enumerate() {
                if r.bottom() >= view.top && r.y <= view.top + view.h {
                    if let Some(cr) = Self::draw_card(cc, th, m, *r, p, Some((i, Rect::new(0.0, view.top, view.w, view.h))), None, zone) {
                        charts.push((i, cr));
                    }
                }
            }
            height
        });
        // F-SDK-3034: the tooltip of the card under the pointer: the content moved by the area's origin and the scroll offset gives the screen rectangle of each chart,
        // and only the part inside the window counts (a card scrolled half out has its chart cut by the window's edge)
        if let Some((hx, hy)) = hover {
            let off = scroll.offset();
            let window = Rect::new(area.x, area.y, area.w, area.h);
            if hx >= window.x && hx <= window.right() && hy >= window.y && hy <= window.bottom() {
                for (i, cr) in &charts {
                    let screen = Rect::new(cr.x + area.x, cr.y + area.y - off, cr.w, cr.h);
                    if let Some(p) = board.panels.get(*i) {
                        if let Some(tip) = chart::tip_in(c, m, screen, p.visual, p.unit, &p.body, hx, hy, self.zone) {
                            Self::draw_tip(c, th, m, window, (hx, hy), tip);
                            break;
                        }
                    }
                }
            }
        }
        self.scroll = scroll;
    }

    fn view_panel(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, mut y: f32, width: f32, h: f32, hover: Option<(f32, f32)>) {
        let found = self.board.as_ref().and_then(|b| b.panels.iter().find(|p| Some(&p.id) == self.panel.as_ref())).cloned();
        let mut specs = vec![ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Back", A_BACK, false) }, ButtonSpec { key_hint: Some("r"), ..ButtonSpec::new("Refresh", A_REFRESH, false) }];
        if found.as_ref().is_some_and(|p| !matches!(p.body, iyakki_ui_sdk::dash::Body::Empty | iyakki_ui_sdk::dash::Body::Text(_))) {
            specs.push(ButtonSpec { key_hint: Some("c"), ..ButtonSpec::new("Export CSV", A_CSV, false) });
        }
        if self.zoomed() {
            specs.push(ButtonSpec { key_hint: Some("z"), ..ButtonSpec::new("Back to the time range", A_RESET, true) });
        }
        let rows = self.table_rows();
        if found.as_ref().is_some_and(|p| p.visual == Visual::Table) && rows > 0 {
            specs.push(ButtonSpec { key_hint: Some("o"), ..ButtonSpec::new("Sort", A_SORT, false) });
            if rows > TABLE_ROWS {
                specs.push(ButtonSpec { key_hint: Some("n"), ..ButtonSpec::new("Next rows", A_NEXT_ROWS, false) });
                specs.push(ButtonSpec { key_hint: Some("p"), ..ButtonSpec::new("Previous rows", A_PREV_ROWS, false) });
            }
        }
        let specs = fit_buttons(c, m, width, specs, h * BUTTON_SHARE);
        let end = widgets::button_flow(c, th, m, Rect::new(x, y, width, h), &specs);
        y = end.bottom + m.gap(Space::Md);
        let Some(p) = found else {
            c.text(x, y, m.size(TypeRole::Body), th.dim, "This panel is gone.", TextStyle::Regular);
            return;
        };
        y = self.draw_say(c, th, m, x, y, width);
        if p.visual == Visual::Table && rows > 0 {
            let small = m.size(TypeRole::Small);
            let last = ((self.table.page + 1) * TABLE_ROWS).min(rows);
            let sort = match (self.table.sort, &p.body) {
                (Some((col, desc)), iyakki_ui_sdk::dash::Body::Table { columns, .. }) => format!(" · sorted by {} {}", columns.get(col).map(String::as_str).unwrap_or(""), if desc { "downwards" } else { "upwards" }),
                _ => String::new(),
            };
            c.text(x, y, small, th.muted, &format!("Rows {}-{} of {rows}{sort}", self.table.page * TABLE_ROWS + 1, last), TextStyle::Regular);
            y += m.leading(small) + m.gap(Space::Xs);
        }
        let card = Rect::new(x, y, width, (h - y - m.gutter()).max(0.0));
        let chart_rect = Self::draw_card(c, th, m, card, &p, None, Some(self.table), self.zone);
        self.zoom_map = None;
        if let Some(cr) = chart_rect {
            if let Some(plot) = chart::plot_rect(c, m, cr, p.visual, p.unit, &p.body) {
                let (t0, t1) = (chart::time_at(c, m, cr, p.visual, p.unit, &p.body, plot.x), chart::time_at(c, m, cr, p.visual, p.unit, &p.body, plot.right()));
                if let (Some(a), Some(b)) = (t0, t1) {
                    self.zoom_map = Some((plot, a, b));
                }
                if let Some(from) = self.drag_from {
                    let (lo, hi) = (from.min(self.drag_to).max(plot.x), from.max(self.drag_to).min(plot.right()));
                    let mut col = th.accent;
                    col[3] = SELECT_ALPHA;
                    c.rect(Rect::new(lo, plot.y, (hi - lo).max(0.0), plot.h), col);
                }
            }
            if let Some((hx, hy)) = hover.filter(|_| self.drag_from.is_none()) {
                if let Some(tip) = chart::tip_in(c, m, cr, p.visual, p.unit, &p.body, hx, hy, self.zone) {
                    Self::draw_tip(c, th, m, card, (hx, hy), tip);
                }
            }
        }
    }

    /// Draw the tooltip `tip` near the pointer, kept inside `bounds` (F-SDK-3034: shared by the enlarged panel and the cards of the board). To remove the board's
    /// tooltip: delete the call in `view_board`, the `hover` argument and `wants_hover`'s Board arm.
    fn draw_tip(c: &mut dyn Canvas, th: &Theme, m: &Metrics, bounds: Rect, at: (f32, f32), tip: String) {
        let (hx, hy) = at;
        let small = m.size(TypeRole::Small);
        let pad = m.gap(Space::Sm);
        let rows = wrap(c, small, TextStyle::Regular, &tip, m.em(TIP_WIDTH_EM) - 2.0 * pad);
        let w = rows.iter().map(|r| c.measure(small, r, TextStyle::Regular)).fold(0.0, f32::max) + 2.0 * pad;
        let hh = rows.len() as f32 * m.leading(small) + 2.0 * pad;
        let tx = (hx + m.gap(Space::Md)).min(bounds.right() - w).max(bounds.x);
        let ty = (hy + m.gap(Space::Md)).min(bounds.bottom() - hh).max(bounds.y);
        c.rrect(Rect::new(tx, ty, w, hh), m.radius(Radius::Sm), th.panel);
        c.outline(Rect::new(tx, ty, w, hh), m.radius(Radius::Sm), m.line(iyakki_ui_sdk::tokens::Line::Hair), th.border);
        for (i, r) in rows.iter().enumerate() {
            c.text(tx + pad, ty + pad + i as f32 * m.leading(small), small, th.text, r, TextStyle::Regular);
        }
        c.hit(Rect::new(tx, ty, w, hh), Hit::new(0, "Value under the pointer", Role::Text).with_value(tip));
    }

    fn view_edit(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, width: f32, h: f32, w: f32) {
        if let Some(e) = self.editor.as_mut() {
            e.view(c, th, m, x, y, width, h, w);
        }
    }

    /// F-SDK-3031: the board's name, a Back button and the chat view.
    fn view_assist(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, mut y: f32, width: f32, h: f32) {
        let tsize = m.size(TypeRole::Large);
        let name = self.board.as_ref().map(|b| b.title.clone()).unwrap_or_default();
        let t = fit(c, tsize, &format!("Assistant · {name}"), TextStyle::Bold, width);
        c.text(x, y, tsize, th.text, &t, TextStyle::Bold);
        y += m.leading(tsize) + m.gap(Space::Md);
        let specs = vec![ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Back", A_BACK, false) }];
        let end = widgets::button_flow(c, th, m, Rect::new(x, y, width, h), &specs);
        y = end.bottom + m.gap(Space::Md);
        if let Some(chat) = self.chat.as_mut() {
            chat.draw(c, th, m, Rect::new(x, y, width, (h - y - m.gutter()).max(0.0)));
        }
    }

    fn view_templates(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, mut y: f32, width: f32, h: f32) {
        let mut specs = vec![ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Back", A_BACK, false) }];
        if self.tpl_list.cursor_id().is_some() {
            specs.push(ButtonSpec { key_hint: Some("m"), ..ButtonSpec::new("Make a dashboard", A_MAKE, true) });
        }
        let end = widgets::button_flow(c, th, m, Rect::new(x, y, width, h), &specs);
        y = end.bottom + m.gap(Space::Md);
        y = self.draw_say(c, th, m, x, y, width);
        if self.templates.is_empty() {
            if self.status.is_none() {
                c.text(x, y, m.size(TypeRole::Body), th.dim, "There are no templates.", TextStyle::Regular);
            }
            return;
        }
        self.tpl_list.draw(c, th, m, Rect::new(x, y, width, (h - y - m.gutter()).max(0.0)));
    }

    fn view_text(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, mut y: f32, width: f32, h: f32) {
        let end = widgets::button_flow(c, th, m, Rect::new(x, y, width, h), &[ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Back", A_BACK, false) }]);
        y = end.bottom + m.gap(Space::Md);
        let Some((title, list)) = self.text.as_mut() else { return };
        let body = m.size(TypeRole::Body);
        let t = fit(c, body, title, TextStyle::Bold, width);
        c.text(x, y, body, th.text, &t, TextStyle::Bold);
        y += m.leading(body) + m.gap(Space::Xs);
        if list.items().is_empty() {
            c.text(x, y, body, th.dim, "There is nothing to show.", TextStyle::Regular);
            return;
        }
        list.pick.filter_ring = false;
        list.draw(c, th, m, Rect::new(x, y, width, (h - y - m.gutter()).max(0.0)));
    }
}

impl UiApp for DashApp {
    fn tool_specs(&self) -> Vec<iyakki_ui_sdk::assistant::ToolSpec> {
        chat_tools::tool_specs()
    }
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        DashApp::run_tool(self, tool, args_json)
    }
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "DASH".into()
    }

    fn hint(&self) -> String {
        match self.page {
            Page::Boards => HINT.into(),
            Page::Board => "Left / Right time range · 1-9 enlarge a panel · ↑↓ scroll · r run again · Esc back".into(),
            Page::Panel => "r run again · Esc back to the board".into(),
            Page::Sources => "↑↓ choose · t test it · a test all · r read again · Esc back".into(),
            Page::Edit => "a add · e edit · d duplicate · x remove · h j k l move · + - wider · v variables · u undo · s save · Esc back".into(),
            Page::Templates => "↑↓ choose · m make a dashboard · Esc back".into(),
            Page::Text => "↑↓ scroll · Esc back".into(),
            Page::Assist => "Type to ask · Esc back".into(),
        }
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    fn wants_all_keys(&self) -> bool {
        true
    }

    // F-SDK-7497: Install on the Sources page asks the shell to open Store -> Setup. To remove: delete this method and `request`.
    fn take_request(&mut self) -> Option<(String, String)> {
        self.request.take()
    }

    fn wants_keyboard(&self) -> bool {
        self.form.as_ref().is_some() || (self.page == Page::Assist && self.chat.as_ref().is_some_and(ChatView::wants_keyboard)) || self.editor.as_ref().is_some_and(|e| e.in_form() && self.page == Page::Edit)
    }

    fn wants_hover(&self) -> bool {
        // F-SDK-3034: the board's cards have a tooltip too
        matches!(self.page, Page::Panel | Page::Board)
    }

    /// The keyboard walk (F-SDK-284, F-SDK-7495): Tab and Shift+Tab move a focus ring over the buttons and tabs of DASH, Enter or Space press the focused one.
    /// The screen uses no Tab key of its own, and the host does not offer the walk while a text field is in focus ([`UiApp::wants_keyboard`]), so its letter and
    /// Enter keys still work as before. Remove this method (and the test `the_keyboard_walk_reaches_every_button_and_tab`) to turn the walk off.
    fn wants_walk(&self) -> bool {
        true
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.now = cx.now_ms;
        if let Some(e) = self.editor.as_mut() {
            e.now_ms = cx.now_ms;
        }
        if self.dialog.is_some() {
            self.dialog_event(ev);
            return Flow::Stay;
        }
        if self.form.is_some() {
            self.form_event(ev);
            return Flow::Stay;
        }
        if self.page == Page::Edit {
            let out = match self.editor.as_mut() {
                Some(e) => e.event(ev, &mut *self.port),
                None => edit::Out::Leave,
            };
            if out == edit::Out::Leave {
                self.leave_edit();
            }
            return Flow::Stay;
        }
        match ev {
            UiEvent::Tick if self.page == Page::Assist => {
                if let Some(c) = self.chat.as_mut() {
                    c.tick();
                }
                Flow::Stay
            }
            UiEvent::Text(t) if self.page == Page::Assist => {
                if let Some(c) = self.chat.as_mut() {
                    c.text(t);
                }
                Flow::Stay
            }
            UiEvent::Action(a) if self.page == Page::Assist && self.chat.as_ref().is_some_and(|c| c.owns(*a)) => {
                if let Some(c) = self.chat.as_mut() {
                    c.action(*a);
                }
                Flow::Stay
            }
            UiEvent::Wheel(n) if self.page == Page::Assist => {
                if let Some(c) = self.chat.as_mut() {
                    c.wheel(*n);
                }
                Flow::Stay
            }
            UiEvent::Tick => {
                if self.lazy {
                    self.lazy = false;
                    self.reload_boards();
                }
                if matches!(self.page, Page::Board | Page::Panel) && self.last_board.is_none_or(|t| cx.now_ms.saturating_sub(t) >= BOARD_MS) {
                    self.last_board = Some(cx.now_ms);
                    match self.port.board() {
                        Some(b) => self.board = Some(b),
                        None => {
                            self.board = None;
                            self.page = Page::Boards;
                        }
                    }
                }
                Flow::Stay
            }
            UiEvent::Key(k) => self.key(*k),
            UiEvent::Action(a) => {
                self.action(*a);
                Flow::Stay
            }
            UiEvent::Wheel(n) => {
                match self.page {
                    Page::Boards => self.list.wheel(*n),
                    Page::Sources => self.src_list.wheel(*n),
                    Page::Templates => self.tpl_list.wheel(*n),
                    Page::Text => {
                        if let Some((_, l)) = self.text.as_mut() {
                            l.wheel(*n);
                        }
                    }
                    _ => {
                        self.scroll.wheel(*n);
                    }
                }
                Flow::Stay
            }
            UiEvent::Gesture(g) => {
                use iyakki_ui_sdk::event::Gesture;
                match self.page {
                    Page::Boards => {
                        self.list.gesture(g);
                    }
                    Page::Sources => {
                        self.src_list.gesture(g);
                    }
                    Page::Templates => {
                        self.tpl_list.gesture(g);
                    }
                    Page::Text => {
                        if let Some((_, l)) = self.text.as_mut() {
                            l.gesture(g);
                        }
                    }
                    // a drag over the plot of the enlarged panel chooses a window of time to zoom into
                    Page::Panel if self.zoom_map.is_some() => match *g {
                        Gesture::DragStart { x, y } => {
                            if let Some((plot, ..)) = self.zoom_map.filter(|(p, ..)| p.contains(x, y)) {
                                self.drag_from = Some(x.clamp(plot.x, plot.right()));
                                self.drag_to = x.clamp(plot.x, plot.right());
                            }
                        }
                        Gesture::Drag { dx, .. } => {
                            if let (Some(from), Some((plot, ..))) = (self.drag_from, self.zoom_map) {
                                self.drag_to = (from + dx).clamp(plot.x, plot.right());
                            }
                        }
                        Gesture::DragEnd { dx, .. } => {
                            if let (Some(from), Some((plot, t0, t1))) = (self.drag_from.take(), self.zoom_map) {
                                let to = (from + dx).clamp(plot.x, plot.right());
                                if (to - from).abs() >= ZOOM_MIN_DRAG * cx.metrics().min_target() {
                                    let at = |x: f32| t0 + (((x - plot.x) / plot.w.max(1.0)) as f64 * (t1 - t0) as f64) as i64;
                                    let (a, b) = (at(from.min(to)), at(from.max(to)));
                                    match self.port.zoom(a, b) {
                                        Ok(()) => self.board = self.port.board(),
                                        Err(e) => self.say(e.sentence(), false),
                                    }
                                }
                            }
                        }
                        _ => {
                            self.scroll.gesture(g);
                        }
                    },
                    _ => {
                        self.scroll.gesture(g);
                    }
                }
                Flow::Stay
            }
            other => {
                if self.page == Page::Board {
                    self.scroll.event(other);
                }
                Flow::Stay
            }
        }
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = cx.colors_with_accent(accent(cx.colors()));
        let m = cx.metrics();
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        let g = m.gutter();
        let (x, width) = (g, (w - 2.0 * g).max(0.0));
        let y = m.gap(Space::Md);
        match self.page {
            Page::Boards => self.view_boards(c, &th, &m, x, y, width, h),
            Page::Board => self.view_board(c, &th, &m, x, y, width, h, cx.hover.at),
            Page::Panel => self.view_panel(c, &th, &m, x, y, width, h, cx.hover.at),
            Page::Sources => self.view_sources(c, &th, &m, x, y, width, h),
            Page::Edit => {
                if let Some(e) = self.editor.as_mut() {
                    e.now_ms = cx.now_ms;
                }
                self.view_edit(c, &th, &m, x, y, width, h, w)
            }
            Page::Templates => self.view_templates(c, &th, &m, x, y, width, h),
            Page::Text => self.view_text(c, &th, &m, x, y, width, h),
            Page::Assist => self.view_assist(c, &th, &m, x, y, width, h),
        }
        if let Some((form, _)) = &self.form {
            form.run(cx.now_ms);
            form.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h));
        }
        if let Some((d, _)) = &self.dialog {
            d.run(cx.now_ms);
            d.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h));
        }
        if let Some(d) = &self.fading {
            d.run(cx.now_ms);
            if d.is_closed(&m) {
                self.fading = None;
            } else {
                d.draw_closing(c, &th, &m, Rect::new(0.0, 0.0, w, h));
            }
        }
    }
}

#[cfg(test)]
mod edit_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod repair_tests;
#[cfg(test)]
mod card_tip_tests;
#[cfg(test)]
mod source_form_tests;
#[cfg(test)]
mod vault_form_tests;
#[cfg(test)]
mod assistant_tests;
#[cfg(test)]
mod complete_tests;
#[cfg(test)]
mod zone_tests;
#[cfg(test)]
mod zone_keep_tests;
