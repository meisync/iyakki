//! BOARD on the UI SDK (owner decision 2026-11-26: every app uses the SDK; moved from the native tile `iyakki-tile-board`): a project's features file as a
//! board. This is the first slice: the rows by status (a strip of statuses with their counts, a search), one row in full (title, status, phase, priority,
//! progress, why, what blocks it, the tests and the acceptance lines), a row moved to another status (a comment is asked for when it moves to partial or
//! blocked and says nothing yet) and one step back. Adding, deleting and editing rows, the phases and graph views, the review cards, test and coverage
//! results and the agents' strip are planned rows (F-SDK-966, F-SDK-1220 to F-SDK-1224).
//!
//! Written only against `iyakki-ui-sdk`: everything comes through a [`BoardPort`] (the shell's over the person's first workspace; [`MemBoard`] in tests and
//! in the browser preview). Two levels: the list of rows and one row. A wide pane keeps the list on the left; a narrow one shows one level at a time.
//!
//! * Up and Down choose a row, Enter opens it, Esc goes back one level and out of the app from the list.
//! * Left and Right change the status strip on the list; on an open row they move it to the previous or next status.
//! * `/` or a tap on Search puts the keys in the search of the list; Esc clears it. `r` reads the file again, `u` goes back one step.
//! * The wheel, a trackpad, a finger and the bar scroll the list and the open row; the wheel goes to the one under the pointer.

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::board::{AgentDetail, AgentInfo, AssignTarget, BoardPort, HostAct, Member, RunPlan, Row, RowEdit, Snapshot, TestReport};
use iyakki_ui_sdk::boardplus::{GraphView, SortKey, PhaseLine};
pub use iyakki_ui_sdk::board::MemBoard;
use iyakki_ui_sdk::canvas::{fit, Canvas, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::{Item, ListView, Select};
mod views;
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::scrollroute::ScrollRoute;
use iyakki_ui_sdk::size::{Metrics, SizeClass, TypeRole};
use iyakki_ui_sdk::tabs::TabStrip;
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

/// The app id (the AI IDE's Board tab is the same feature; the id is the app's own).
pub const ID: &str = "board";

/// One line of key help for the header.
pub const HINT: &str = "Enter open · Esc back · / search · Left/Right status · r read again · u undo";

/// The lines of the help popup.
pub const HELP: [&str; 8] = [
    "Up, Down · choose a row. Enter opens it; Esc goes back one level and out of the app from the list.",
    "Left, Right · on the list, change the status shown (All, planned, partial ...). On an open row, move it to the previous or next status.",
    "/ · type in the search of the list (or tap Search); Esc clears it and gives the keys back.",
    "A row that moves to partial or blocked and says nothing yet asks you why first.",
    "r · read the file again. u · go back one step (the last move).",
    "c · columns by status. t · table (s changes the column it is sorted by, d reverses it). p · phases. g · dependency graph with the critical path. v · rows waiting for your OK.",
    "a · agents and the rows ready to start. e · test results and coverage (on an open row, e edits it). n · add a row. x · on an open row, delete it (it asks first; u goes back).",
    "An edit asks again when another program wrote the file while the form was open.",
];

/// How far an arrow key or a wheel step moves the graph (pane units).
const GRAPH_STEP: f32 = 40.0;
const A_BACK: u32 = 1;
const A_REFRESH: u32 = 2;
const A_UNDO: u32 = 3;
const A_TABS: u32 = 10;
const A_SCROLL: u32 = 60;
const A_FORM: u32 = 70;
/// The scroll area of the views other than the list and the open row.
const A_SCROLL2: u32 = 62;
/// The buttons that choose a view, a sort column, and the row's own actions (each range is wide enough for its use).
const A_VIEW: u32 = 400;
const A_SORT: u32 = 430;
const A_TABLE: u32 = 500;
const A_ACT: u32 = 600;
const A_CARD: u32 = 1000;
const A_NODE: u32 = 1600;
const A_REVIEW: u32 = 2200;
const A_OPEN_FILE: u32 = 3000;
const A_HOST: u32 = 3100;
const A_MORE: u32 = A_ACT + 11;
/// F-SDK-5950: the Assign to Copilot button of an open row.
const A_COPILOT: u32 = A_ACT + 12;
/// F-SDK-5950: the Assign to the Copilot cloud agent button of an open row.
const A_CLOUD: u32 = A_ACT + 13;
/// The most lines of buttons an open row gives to its actions before they go behind one Actions button.
const MAX_BUTTON_LINES: usize = 5;
/// The most cards, graph nodes and review cards that take a tap (the rest is said in words).
const MAX_HITS: usize = 500;
const A_MOVE: u32 = 200;
const LIST_BASE: u32 = 300;

/// The scroll regions of the page (`ScrollRoute`).
const REGION_LIST: u8 = 1;
/// How often the file is looked at again while the app is on screen, so a change made by another program shows (milliseconds).
const POLL_MS: u64 = 2000;

const REGION_ROW: u8 = 2;

/// A line of text is this many text heights high.
const ROW_EM: f32 = 1.4;
/// The share of the width the list takes on a wide pane (at most `LIST_EM` text heights).
const LIST_SHARE: f32 = 0.4;
const LIST_EM: f32 = 34.0;
/// The most characters of a title a list row keeps.
const LABEL_CHARS: usize = 120;
/// The list needs room for the search field, one row and the count line: this many control heights and the panel's padding twice.
const LIST_CONTROLS: f32 = 3.0;
/// The label of the strip entry that shows every row.
const ALL: &str = "All";

/// The two levels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    List,
    Row,
    /// The rows in columns by status (the Kanban view).
    Columns,
    Table,
    Phases,
    Graph,
    /// The rows waiting for a person's OK, as cards with a Mark done button.
    Review,
    Agents,
    Tests,
    /// One agent's own panel (the agent is `BoardApp::agent_key`).
    Agent,
}

/// What a form on screen is for.
#[derive(Clone, Debug)]
enum Kind {
    /// A comment before a move: the id and the status it moves to.
    Comment(String, String),
    Add,
    /// An edit of this row, opened when the file had this version, with the row as it was.
    Edit(String, u64, Row),
    /// An edit of the row's tests, files and acceptance lines.
    EditLists(String, u64, Row),
    Delete(String),
    /// The choice of a view (a phone shows one button for them).
    Views,
    /// The file changed while an edit was open: the change to keep or drop.
    Conflict(String, RowEdit),
    /// Start an agent on these rows.
    Assign(Vec<String>),
    /// F-SDK-5950: hand these rows to this named coding agent (its id), after the person has seen the task.
    AssignTo(Vec<String>, String),
    /// The row's other actions as a choice (a phone shows one button for them): the action number of each choice.
    Actions(Vec<u32>),
    /// Stop this agent (asked first).
    StopAgent(String),
    /// A message to this agent.
    Message(String),
    /// The core's card for a run of the tests (`true`: coverage): the exact line it will start; yes starts it, a no tells the core (F-SDK-6201).
    RunTests(bool, RunPlan),
}

struct Dialog {
    kind: Kind,
    form: ModalForm,
}

pub struct BoardApp {
    port: Box<dyn BoardPort>,
    snap: Snapshot,
    screen: Screen,
    tabs: TabStrip,
    list: ListView,
    /// The id of the open row.
    open: Option<String>,
    scroll: ScrollArea,
    /// A form on screen: the comment before a move, add, edit, delete, the conflict, assign.
    dialog: Option<Dialog>,
    /// F-SDK-811b: the form after its answer, drawn until its exit is over.
    fading: Option<ModalForm>,
    sort: (SortKey, bool),
    table: ListView,
    vscroll: ScrollArea,
    report: Option<TestReport>,
    agents: Vec<AgentInfo>,
    /// F-SDK-5950: the coding agents a row can be handed to (read with the agents).
    targets: Vec<AssignTarget>,
    members: Vec<Member>,
    status: Option<(String, bool)>,
    filter_focus: bool,
    route: ScrollRoute,
    now_ms: u64,
    last_read: Option<u64>,
    /// The graph's zoom and pan, the fit asked for at the next draw, the window it was last drawn in, a drag or pinch in progress, the agent chosen on the chips
    /// (its key) and whether only the critical path is lit.
    gview: GraphView,
    gfit: bool,
    gwin: Rect,
    gdrag: Option<(f32, f32)>,
    gpinch: Option<f32>,
    gagent: Option<String>,
    gcrit: bool,
    /// A wide pane opens on the columns instead of the list (set by the person), once.
    columns_first: bool,
    opened: bool,
    wide: bool,
    /// The agent whose panel is open, what it holds, and what happens to rows that become ready.
    agent_key: Option<String>,
    detail: AgentDetail,
    policy: String,
}

fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

impl BoardApp {
    /// The app over a port; it reads the file at once.
    pub fn new(port: Box<dyn BoardPort>) -> BoardApp {
        let mut app = BoardApp {
            port,
            snap: Snapshot::default(),
            screen: Screen::List,
            tabs: TabStrip::segmented(A_TABS, &[ALL]),
            list: ListView::new(LIST_BASE, Select::Single),
            open: None,
            scroll: ScrollArea::new(A_SCROLL),
            dialog: None,
            fading: None,
            sort: (SortKey::Id, false),
            table: ListView::new(A_TABLE, Select::Single),
            vscroll: ScrollArea::new(A_SCROLL2),
            report: None,
            agents: Vec::new(),
            targets: Vec::new(),
            members: Vec::new(),
            status: None,
            filter_focus: false,
            route: ScrollRoute::new(),
            now_ms: 0,
            last_read: None,
            gview: GraphView::default(),
            gfit: true,
            gwin: Rect::new(0.0, 0.0, 0.0, 0.0),
            gdrag: None,
            gpinch: None,
            gagent: None,
            gcrit: false,
            columns_first: false,
            opened: false,
            wide: false,
            agent_key: None,
            detail: AgentDetail::default(),
            policy: "ask".into(),
        };
        app.columns_first = app.port.first_view().unwrap_or(false);
        app.reload();
        app
    }

    /// A wide pane opens on the columns (the older tile's default) instead of the list; a narrow pane keeps the list. The person's choice (the tool
    /// `board_default_view`).
    pub fn with_columns_first(mut self, on: bool) -> BoardApp {
        self.columns_first = on;
        self
    }

    /// An app over a port that does not answer: what a host shows before it has the core (it says so in words).
    pub fn empty() -> BoardApp {
        let p = MemBoard::new();
        p.fail_next("The board is not available now.");
        BoardApp::new(Box::new(p))
    }

    // ---- what a test or the shell may read
    pub fn screen(&self) -> Screen {
        self.screen
    }
    /// The status the strip shows now (`All` or a lane).
    pub fn shown_status(&self) -> String {
        self.lane_of(self.tabs.selected()).unwrap_or_default()
    }
    /// The ids on the list now (after the strip and the search).
    pub fn shown(&self) -> Vec<String> {
        let items = self.list.items();
        self.list.rows().into_iter().filter_map(|i| items.get(i)).map(|i| i.id.clone()).collect()
    }
    pub fn row_ids(&self) -> Vec<String> {
        self.snap.rows.iter().map(|r| r.id.clone()).collect()
    }
    pub fn open_id(&self) -> Option<&str> {
        self.open.as_deref()
    }
    pub fn row(&self, id: &str) -> Option<&Row> {
        self.snap.rows.iter().find(|r| r.id == id)
    }
    pub fn status(&self) -> Option<&(String, bool)> {
        self.status.as_ref()
    }
    pub fn asking_comment(&self) -> bool {
        matches!(self.dialog, Some(Dialog { kind: Kind::Comment(..), .. }))
    }
    /// A form is on screen (any kind).
    pub fn asking(&self) -> bool {
        self.dialog.is_some()
    }
    pub fn sort(&self) -> (SortKey, bool) {
        self.sort
    }
    pub fn report(&self) -> Option<&TestReport> {
        self.report.as_ref()
    }
    pub fn agents(&self) -> &[AgentInfo] {
        &self.agents
    }
    /// The graph's zoom (1 is the size of the text) and where its top left is.
    pub fn graph_zoom(&self) -> f32 {
        self.gview.zoom
    }

    pub fn graph_pan(&self) -> (f32, f32) {
        self.gview.pan
    }

    /// The ids the graph draws dimmed now (the agent chosen on the chips, the critical path only).
    pub fn graph_dimmed(&self) -> Vec<String> {
        let g = self.graph();
        let crit = g.critical_path();
        let only = self.graph_agent_rows();
        g.connected().into_iter().filter(|id| iyakki_ui_sdk::boardplus::dimmed(id, only.as_deref(), self.gcrit, &crit)).collect()
    }

    pub fn labels(&self) -> Vec<String> {
        self.tabs.labels().to_vec()
    }

    fn say(&mut self, text: &str, good: bool) {
        self.status = Some((cut(text, 300), good));
    }

    /// `None` for the All entry, the lane for the others.
    fn lane_of(&self, tab: usize) -> Option<String> {
        if tab == 0 {
            Some(String::new())
        } else {
            self.snap.lanes.get(tab - 1).cloned()
        }
    }

    // ---- reading and listing
    /// Read the file again and keep what the person had chosen when it is still there.
    pub fn reload(&mut self) {
        match self.port.read() {
            Ok(s) => {
                self.status = None;
                self.adopt(s);
                self.refresh_extras();
            }
            Err(e) => {
                self.say(&e, false);
                self.refresh_views();
            }
        }
    }

    fn adopt(&mut self, s: Snapshot) {
        self.snap = s;
        self.refresh_views();
    }

    /// What the second layer shows: the fleet chips, the test results, the agents. A port that cannot say leaves them empty.
    fn refresh_extras(&mut self) {
        self.members = self.port.members();
        self.report = self.port.test_report().ok();
        self.agents = self.port.agents().unwrap_or_default();
        self.targets = self.port.assign_targets();
        // the agent chosen on the graph's chips may be gone: let go of it, or every node would stay dimmed with no chip lit
        if self.gagent.as_ref().is_some_and(|k| !self.agents.iter().any(|a| &a.key == k)) {
            self.gagent = None;
        }
        self.policy = self.port.ready_policy();
        if let Some(k) = self.agent_key.clone() {
            match self.port.agent_detail(&k) {
                Ok(d) => self.detail = d,
                Err(e) => {
                    self.agent_key = None;
                    self.detail = AgentDetail::default();
                    if self.screen == Screen::Agent {
                        self.screen = Screen::Agents;
                        self.say(&e, false);
                    }
                }
            }
        }
    }

    fn refresh_views(&mut self) {
        if self.open.as_ref().is_some_and(|id| self.row(id).is_none()) {
            self.open = None;
            self.screen = Screen::List;
        }
        self.fill_tabs();
        self.fill_list();
        self.fill_table();
    }

    /// Look at the file again now and then: when another program wrote it the screen shows the new rows and says so.
    fn poll_file(&mut self) {
        let now = self.now_ms;
        let Some(last) = self.last_read else {
            self.last_read = Some(now);
            return;
        };
        if now.saturating_sub(last) < POLL_MS {
            return;
        }
        self.last_read = Some(now);
        if let Ok(s) = self.port.read() {
            if s != self.snap {
                self.adopt(s);
                self.refresh_extras();
                self.say("The file changed and was read again.", true);
            }
        }
    }

    fn fill_tabs(&mut self) {
        let keep = self.tabs.selected();
        let mut labels = vec![format!("{ALL} {}", self.snap.rows.len())];
        for l in &self.snap.lanes {
            labels.push(format!("{l} {}", self.snap.rows.iter().filter(|r| &r.status == l).count()));
        }
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        self.tabs.set_labels(&refs);
        self.tabs.set_selected(keep.min(labels.len() - 1));
    }

    fn fill_list(&mut self) {
        let lane = self.lane_of(self.tabs.selected()).unwrap_or_default();
        let items: Vec<Item> = self
            .snap
            .rows
            .iter()
            .filter(|r| lane.is_empty() || r.status == lane)
            .map(|r| {
                let pct = r.progress.map(|p| format!(" {p}%")).unwrap_or_default();
                Item::new(&r.id, &format!("{}  {}", r.id, cut(&r.title, LABEL_CHARS))).with_detail(&format!("{}{pct}", r.status))
            })
            .collect();
        self.list.set_items(items);
    }

    fn change_tab(&mut self) {
        self.filter_focus = false;
        self.fill_list();
    }

    fn pick_tab(&mut self, i: usize) {
        if i < self.tabs.len() {
            self.tabs.set_selected(i);
            self.change_tab();
        }
    }

    fn open_row(&mut self, id: &str) {
        if self.row(id).is_none() {
            return;
        }
        self.open = Some(id.to_string());
        // the List highlights the row whose details are shown, whichever view the press came from (KI-49810); a row the filter hides leaves it where it was
        self.list.cursor_to(id);
        // inside the AI IDE the IDE's own board model follows the row, so its Board tab's menu and keys act on it (F-SDK-6200); outside, nobody is told
        if self.snap.hosted {
            let _ = self.port.hand_off(&HostAct::Select(id.to_string()));
        }
        self.screen = Screen::Row;
        self.filter_focus = false;
        self.scroll.to_top();
    }

    // ---- moving a row
    /// Move a row to a status, asking for the comment first when the row needs one.
    pub fn move_to(&mut self, id: &str, status: &str) {
        let Some(row) = self.row(id).cloned() else { return };
        if row.status == status {
            return;
        }
        if self.snap.read_only {
            self.say("This workspace is open read-only, so nothing can be changed here.", false);
            return;
        }
        if row.needs_comment(status) {
            let form = ModalForm::new(A_FORM, &format!("Why is {id} {status}?"))
                .with_submit("Move")
                .text("Comment", "", if status == "blocked" { "what blocks it (required)" } else { "what is left to do (required)" })
                .required();
            self.dialog = Some(Dialog { kind: Kind::Comment(id.to_string(), status.to_string()), form });
            return;
        }
        self.do_move(id, status, "");
    }

    fn do_move(&mut self, id: &str, status: &str, comment: &str) {
        let r = self.port.move_row(id, status, comment);
        self.finish_write(r);
    }

    fn step_row(&mut self, dir: i32) {
        let Some(row) = self.open.as_deref().and_then(|id| self.row(id)).cloned() else { return };
        let i = self.snap.lanes.iter().position(|l| *l == row.status).unwrap_or(0) as i32;
        let j = (i + dir).clamp(0, self.snap.lanes.len() as i32 - 1) as usize;
        if j as i32 != i {
            let to = self.snap.lanes[j].clone();
            self.move_to(&row.id, &to);
        }
    }

    pub fn undo(&mut self) {
        let r = self.port.undo();
        self.finish_write(r);
    }

    fn form_event(&mut self, ev: &UiEvent) {
        let Some(d) = self.dialog.as_mut() else { return };
        let form = &mut d.form;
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
            FormEvent::Cancel => self.cancel_dialog(),
            FormEvent::Submit => {
                if let Some(d) = self.dialog.take() {
                    self.submit_dialog(d);
                }
            }
            _ => {}
        }
    }

    fn back(&mut self) -> Flow {
        self.filter_focus = false;
        if self.screen == Screen::Agent {
            self.screen = Screen::Agents;
            self.agent_key = None;
            return Flow::Stay;
        }
        if self.screen != Screen::List {
            self.screen = Screen::List;
            return Flow::Stay;
        }
        Flow::Back
    }

    // ---- keys
    fn key(&mut self, k: UiKey) -> Flow {
        if self.filter_focus {
            match k {
                UiKey::Esc if self.list.pick.filter().is_empty() => self.filter_focus = false,
                other => {
                    self.list.key(other);
                }
            }
            return Flow::Stay;
        }
        if let UiKey::Char(c) = k {
            if self.view_key(c) {
                return Flow::Stay;
            }
        }
        match (self.screen, k) {
            (_, UiKey::Esc) => return self.back(),
            (Screen::Table, UiKey::Up | UiKey::Down | UiKey::PageUp | UiKey::PageDown | UiKey::Home | UiKey::End) => {
                self.table.key(k);
            }
            (Screen::Graph, UiKey::Up) => self.gview.pan_by(0.0, GRAPH_STEP),
            (Screen::Graph, UiKey::Down) => self.gview.pan_by(0.0, -GRAPH_STEP),
            (Screen::Graph, UiKey::Left) => self.gview.pan_by(GRAPH_STEP, 0.0),
            (Screen::Graph, UiKey::Right) => self.gview.pan_by(-GRAPH_STEP, 0.0),
            (Screen::Graph, UiKey::Home) => self.gfit = true,
            (Screen::Table, UiKey::Enter) => {
                if let Some(id) = self.table.cursor_id().map(str::to_string) {
                    self.open_row(&id);
                }
            }
            (Screen::Columns | Screen::Phases | Screen::Review | Screen::Agents | Screen::Tests | Screen::Agent, UiKey::Up | UiKey::Down | UiKey::PageUp | UiKey::PageDown | UiKey::Home | UiKey::End) => {
                self.vscroll.key(k);
            }
            (Screen::List, UiKey::Left | UiKey::Right) => {
                if self.tabs.key(k) {
                    let _ = self.tabs.take_changed();
                    self.change_tab();
                }
            }
            (Screen::Row, UiKey::Left) => self.step_row(-1),
            (Screen::Row, UiKey::Right) => self.step_row(1),
            (Screen::List, UiKey::Up | UiKey::Down) => {
                self.list.key(k);
            }
            (Screen::Row, UiKey::Up | UiKey::Down | UiKey::PageUp | UiKey::PageDown | UiKey::Home | UiKey::End) => {
                self.scroll.key(k);
            }
            (Screen::List, UiKey::Enter) => {
                if let Some(id) = self.list.cursor_id().map(str::to_string) {
                    self.open_row(&id);
                }
            }
            (Screen::List, UiKey::Char('/')) => self.filter_focus = true,
            (_, UiKey::Char('r')) => self.reload(),
            (_, UiKey::Char('u')) => self.undo(),
            (Screen::List, UiKey::Char(c @ '1'..='9')) => self.pick_tab(c as usize - '1' as usize),
            _ => {}
        }
        Flow::Stay
    }

    fn action(&mut self, a: u32) -> Flow {
        if self.view_action(a) {
            return Flow::Stay;
        }
        if self.list.owns(a) {
            if a == LIST_BASE {
                // a tap on the Search field puts the keys there
                self.filter_focus = true;
                self.screen = Screen::List;
            } else {
                self.list.action(a);
                if let Some(id) = self.list.take_activated() {
                    self.open_row(&id);
                }
            }
            return Flow::Stay;
        }
        if self.tabs.owns(a) {
            if self.tabs.action(a) {
                let _ = self.tabs.take_changed();
                self.change_tab();
            }
            return Flow::Stay;
        }
        if self.scroll.owns(a) {
            self.scroll.action(a);
            return Flow::Stay;
        }
        if (A_MOVE..A_MOVE + self.snap.lanes.len() as u32).contains(&a) {
            let to = self.snap.lanes[(a - A_MOVE) as usize].clone();
            if let Some(id) = self.open.clone() {
                self.move_to(&id, &to);
            }
            return Flow::Stay;
        }
        match a {
            A_BACK => return self.back(),
            A_REFRESH => self.reload(),
            A_UNDO => self.undo(),
            _ => {}
        }
        Flow::Stay
    }
}

// ---- drawing

impl BoardApp {
    /// The buttons of the top row.
    fn top_buttons(&self, class: SizeClass) -> Vec<(&'static str, u32, bool)> {
        let mut v = Vec::new();
        if self.screen != Screen::List && (class == SizeClass::Compact || self.screen != Screen::Row) {
            v.push(("Back", A_BACK, true));
        }
        v.push(("Refresh", A_REFRESH, true));
        v.push(("Undo", A_UNDO, self.snap.can_undo));
        if class == SizeClass::Compact {
            v.push(("Views", A_ACT + 9, true));
        }
        if self.snap.hosted {
            v.push(("Full screen", A_HOST, true));
            v.push(("Close board", A_HOST + 1, true));
        }
        v
    }

    /// The least height a list is worth drawing at (what does not fit is left out, never drawn outside the pane).
    fn list_need(&self, m: &Metrics) -> f32 {
        m.control_h() * LIST_CONTROLS + 2.0 * m.gap(Space::Md)
    }

    fn draw_list(&mut self, c: &mut dyn Canvas, cx: &UiCx, area: Rect) {
        let (th, m) = (*cx.colors(), cx.metrics());
        let body = m.size(TypeRole::Body);
        let mut y = area.y;
        let cap = m.size(TypeRole::Caption);
        if !self.snap.name.is_empty() {
            let one = format!("{} \u{b7} {}", self.snap.name, self.snap.totals);
            if c.measure(cap, &one, TextStyle::Regular) <= area.w || self.snap.totals.is_empty() {
                let t = fit(c, cap, &one, TextStyle::Regular, area.w);
                c.text(area.x, y, cap, th.muted, &t, TextStyle::Regular);
                y += cap * ROW_EM;
            } else {
                // KI-48261: too long for one line: the name takes a line and the totals flow over the next ones, whole parts at a time (the Impl and Test numbers
                // are the end of it and are never the part that is cut off)
                let mut lines = vec![self.snap.name.clone()];
                let mut cur = String::new();
                for part in self.snap.totals.split(" \u{b7} ") {
                    let next = if cur.is_empty() { part.to_string() } else { format!("{cur} \u{b7} {part}") };
                    if !cur.is_empty() && c.measure(cap, &next, TextStyle::Regular) > area.w {
                        lines.push(std::mem::replace(&mut cur, part.to_string()));
                    } else {
                        cur = next;
                    }
                }
                lines.push(cur);
                for line in &lines {
                    let t = fit(c, cap, line, TextStyle::Regular, area.w);
                    c.text(area.x, y, cap, th.muted, &t, TextStyle::Regular);
                    y += cap * ROW_EM;
                }
            }
        }
        y += m.gap(Space::Xs);
        if y + self.tabs.height(c, &m, area.w) <= area.bottom() {
            y += self.tabs.draw(c, &th, &m, Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0))) + m.gap(Space::Md);
        }
        let room = Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0));
        if self.snap.rows.is_empty() {
            widgets::panel(c, &th, &m, room);
            let inner = room.inset(m.gap(Space::Md));
            let t = fit(c, body, "No rows on this board yet.", TextStyle::Bold, inner.w);
            c.text(inner.x, inner.y, body, th.text, &t, TextStyle::Bold);
            let t = fit(c, body, "Add one to the project's features file, or ask in chat.", TextStyle::Regular, inner.w);
            c.text(inner.x, inner.y + body * ROW_EM, body, th.muted, &t, TextStyle::Regular);
            return;
        }
        if room.h < self.list_need(&m) {
            return;
        }
        self.list.pick.filter_ring = self.filter_focus;
        self.list.draw(c, &th, &m, room);
        self.route.region(REGION_LIST, room);
    }

    fn tone(th: &Theme, status: &str) -> iyakki_ui_sdk::geom::Color {
        match status {
            "done" => th.ok,
            "partial" => th.amber,
            "blocked" => th.err,
            "planned" => th.accent,
            _ => th.muted,
        }
    }

    /// How many lines these buttons take in a width of `w` (a button is its label and the gap).
    fn button_lines(c: &mut dyn Canvas, m: &Metrics, w: f32, buttons: &[(String, u32, bool)]) -> usize {
        let (mut lines, mut used) = (1usize, 0.0f32);
        for (label, _, _) in buttons {
            let bw = widgets::button_width(c, m, label) + m.gap(Space::Sm);
            if used > 0.0 && used + bw > w {
                lines += 1;
                used = 0.0;
            }
            used += bw;
        }
        lines
    }

    fn draw_row(&mut self, c: &mut dyn Canvas, cx: &UiCx, area: Rect) {
        let (th, m) = (*cx.colors(), cx.metrics());
        let Some(row) = self.open.as_deref().and_then(|id| self.row(id)).cloned() else { return };
        let mut y = area.y;
        let all = self.row_actions(&row);
        let labels: Vec<(String, u32, bool)> = if Self::button_lines(c, &m, area.w, &all) <= MAX_BUTTON_LINES { all } else { vec![("Actions".to_string(), A_MORE, true)] };
        let specs: Vec<ButtonSpec> = labels
            .iter()
            .map(|(l, a, on)| {
                let mut b = ButtonSpec::new(l, *a, false);
                b.enabled = *on;
                b
            })
            .collect();
        y = widgets::button_flow(c, &th, &m, Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0)), &specs).bottom + m.gap(Space::Md);
        let room = Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0));
        if room.h < m.control_h() {
            return;
        }
        let (large, body, cap) = (m.size(TypeRole::Large), m.size(TypeRole::Body), m.size(TypeRole::Caption));
        let mut meta = format!("{} \u{b7} {} \u{b7} priority {}", row.status, row.phase, row.priority);
        if let Some(p) = row.progress {
            meta.push_str(&format!(" \u{b7} {p}%"));
        }
        let mut blocks: Vec<(String, f32, TextStyle, iyakki_ui_sdk::geom::Color)> = vec![(format!("{}  {}", row.id, row.title), large, TextStyle::Bold, th.text), (meta, body, TextStyle::Regular, Self::tone(&th, &row.status))];
        if !row.started.is_empty() || !row.finished.is_empty() {
            let t = match (row.started.is_empty(), row.finished.is_empty()) {
                (false, false) => format!("started {} \u{b7} done {}", row.started, row.finished),
                (false, true) => format!("started {}", row.started),
                _ => format!("done {}", row.finished),
            };
            blocks.push((t, cap, TextStyle::Regular, th.muted));
        }
        blocks.extend(self.row_extra_blocks(&row, &th, cap, body));
        if !row.notes.is_empty() {
            blocks.push(("Why".into(), cap, TextStyle::Bold, th.dim));
            blocks.push((row.notes.clone(), body, TextStyle::Regular, th.text));
        }
        if !row.blockers.is_empty() {
            blocks.push(("Blocked by".into(), cap, TextStyle::Bold, th.dim));
            blocks.push((row.blockers.clone(), body, TextStyle::Regular, th.err));
        }
        if !row.criteria.is_empty() {
            blocks.push(("Acceptance".into(), cap, TextStyle::Bold, th.dim));
            for s in &row.criteria {
                blocks.push((format!("\u{2022} {s}"), body, TextStyle::Regular, th.text));
            }
        }
        if !row.tests.is_empty() {
            blocks.push((format!("Tests ({})", row.tests.len()), cap, TextStyle::Bold, th.dim));
            for s in &row.tests {
                blocks.push((s.clone(), cap, TextStyle::Mono, th.muted));
            }
        }
        let gap = m.gap(Space::Sm);
        let mut scroll = std::mem::replace(&mut self.scroll, ScrollArea::new(A_SCROLL));
        scroll.draw(c, &th, &m, room, &mut |cc, view| {
            let mut y = 0.0;
            for (text, size, style, col) in &blocks {
                let lines = wrap(cc, *size, *style, text, view.w);
                let h = lines.len() as f32 * size * ROW_EM;
                if y + h >= view.top && y <= view.top + view.h {
                    for (i, l) in lines.iter().enumerate() {
                        let ly = y + i as f32 * size * ROW_EM;
                        if ly + size * ROW_EM >= view.top && ly <= view.top + view.h {
                            cc.text(0.0, ly, *size, *col, l, *style);
                        }
                    }
                }
                y += h + gap;
            }
            y
        });
        self.scroll = scroll;
        self.route.region(REGION_ROW, room);
    }
}

/// The tools of the app for the person's assistant: reads and the view's own choice (the status shown, the search) are free because they change nothing
/// of the person's; going back one step changes the file and asks. Each one calls the function the screen calls.
pub fn tool_specs() -> Vec<ToolSpec> {
    let none = r#"{"type":"object","properties":{}}"#;
    let mut v = vec![
        ToolSpec::new("board_view_status", "Say which status the board shows, the search, how many rows match, the open row and what the last action said", none, false),
        ToolSpec::new(
            "board_view_filter",
            "Choose the status the board shows (All or a status of the file) and the words of its search; an empty search clears it",
            r#"{"type":"object","properties":{"status":{"type":"string","description":"All, or a status such as planned, partial, done"},"search":{"type":"string"}}}"#,
            false,
        ),
        ToolSpec::new("board_read_again", "Read the features file again now", none, false),
        ToolSpec::new("board_undo", "Go back one step: the last move of a row", none, true),
    ];
    v.extend(views::tools_more());
    v
}

impl BoardApp {
    /// Run one of the app's tools (what the person's assistant asked); the answer is a sentence.
    pub fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        match tool {
            "board_view_status" => {
                let search = self.list.pick.filter().to_string();
                let search = if search.is_empty() { "no search".to_string() } else { format!("search \"{search}\"") };
                let open = self.open.as_deref().map_or("no row open".to_string(), |id| format!("{id} open"));
                let last = self.status.as_ref().map_or(String::new(), |(t, _)| format!(" Last: {t}"));
                let shown = self.shown_status();
                let shown = if shown.is_empty() { ALL.to_string() } else { shown };
                Ok(format!("{}: showing {shown}, {search}, {} of {} rows, {open}.{last}", self.snap.name, self.shown().len(), self.snap.rows.len()))
            }
            "board_view_filter" => {
                if let Some(want) = args.str("status") {
                    let want = want.trim();
                    let tab = (0..self.tabs.len()).find(|&i| match self.lane_of(i) {
                        Some(l) if l.is_empty() => want.eq_ignore_ascii_case(ALL),
                        Some(l) => l.eq_ignore_ascii_case(want),
                        None => false,
                    });
                    let Some(tab) = tab else {
                        return Err(format!("the file has no status `{want}`; the statuses are All, {}", self.snap.lanes.join(", ")));
                    };
                    self.pick_tab(tab);
                }
                if let Some(text) = args.str("search") {
                    self.list.set_filter(text.trim());
                }
                self.screen = Screen::List;
                Ok(format!("The board shows {} of {} rows.", self.shown().len(), self.snap.rows.len()))
            }
            "board_read_again" => {
                self.reload();
                match &self.status {
                    Some((e, false)) => Err(e.clone()),
                    _ => Ok(format!("Read again: {} rows.", self.snap.rows.len())),
                }
            }
            "board_undo" => {
                self.undo();
                match &self.status {
                    Some((t, true)) => Ok(t.clone()),
                    Some((e, false)) => Err(e.clone()),
                    None => Err("Nothing was undone.".into()),
                }
            }
            other => self.run_tool_more(other, &args),
        }
    }
}

impl UiApp for BoardApp {
    fn tool_specs(&self) -> Vec<iyakki_ui_sdk::assistant::ToolSpec> {
        tool_specs()
    }
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        BoardApp::run_tool(self, tool, args_json)
    }
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Board".into()
    }

    fn hint(&self) -> String {
        if self.dialog.is_some() {
            return "Type · Tab next field · Enter submit · Esc cancel".into();
        }
        HINT.into()
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    fn wants_keyboard(&self) -> bool {
        self.filter_focus || self.dialog.is_some()
    }

    fn wants_hover(&self) -> bool {
        true
    }

    fn wants_touch(&self) -> bool {
        true
    }

    /// KI-41400: the mouse drags the graph as a finger does (pan, move a box, join by the handle).
    fn wants_mouse_drag(&self) -> bool {
        true
    }

    fn wants_all_keys(&self) -> bool {
        true
    }

    /// The keyboard walk (F-SDK-284, F-SDK-7495): Tab and Shift+Tab move a focus ring over the buttons and tabs of BOARD, Enter or Space press the focused one.
    /// The screen uses no Tab key of its own, and the host does not offer the walk while a text field is in focus ([`UiApp::wants_keyboard`]), so its letter and
    /// Enter keys still work as before. Remove this method (and the test `the_keyboard_walk_reaches_every_button_and_tab`) to turn the walk off.
    fn wants_walk(&self) -> bool {
        true
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.now_ms = cx.now_ms;
        if matches!(ev, UiEvent::Tick) {
            if self.dialog.is_none() {
                self.poll_file();
            }
            // what the AI IDE has to say about an agent it was asked to start (that it started, or why it could not) is shown, and the agents are read again
            if let Some((text, ok)) = self.port.take_said() {
                self.say(&text, ok);
                self.refresh_extras();
            }
            return Flow::Stay;
        }
        if self.dialog.is_some() {
            self.form_event(ev);
            return Flow::Stay;
        }
        self.route.track(ev, cx.hover.at);
        match ev {
            UiEvent::Key(k) => return self.key(*k),
            UiEvent::Action(a) => return self.action(*a),
            UiEvent::Text(t) => {
                if self.filter_focus {
                    self.list.text(t);
                }
            }
            UiEvent::Wheel(n) => {
                if *n != 0 {
                    match (self.route.wheel_target(), self.screen) {
                        (_, Screen::Graph) => self.gview.pan_by(0.0, *n as f32 * GRAPH_STEP),
                        (_, Screen::Columns | Screen::Phases | Screen::Review | Screen::Agents | Screen::Tests | Screen::Agent) => {
                            self.vscroll.wheel(*n);
                        }
                        (_, Screen::Table) => self.table.wheel(*n),
                        (Some(REGION_ROW), _) | (None, Screen::Row) => {
                            self.scroll.wheel(*n);
                        }
                        _ => self.list.wheel(*n),
                    }
                }
            }
            // KI-42401: a sideways step of a wheel or a trackpad moves the graph sideways, as the up and down step moves it up and down
            UiEvent::WheelX(n) if self.screen == Screen::Graph => self.gview.pan_by(*n as f32 * GRAPH_STEP, 0.0),
            UiEvent::Gesture(g) if self.screen == Screen::Graph => self.graph_gesture(g),
            UiEvent::Gesture(g) if matches!(self.screen, Screen::Columns | Screen::Phases | Screen::Review | Screen::Agents | Screen::Tests | Screen::Agent) => {
                self.vscroll.gesture(g);
            }
            UiEvent::Gesture(g) if self.screen == Screen::Table => {
                self.table.gesture(g);
            }
            UiEvent::Gesture(g) => match self.route.gesture_target(g) {
                Some(REGION_LIST) => {
                    self.list.gesture(g);
                }
                Some(REGION_ROW) => {
                    self.scroll.gesture(g);
                }
                _ => {}
            },
            UiEvent::Pointer(_) if self.screen == Screen::Row => {
                self.scroll.event(ev);
            }
            UiEvent::Pointer(_) if matches!(self.screen, Screen::Columns | Screen::Phases | Screen::Review | Screen::Agents | Screen::Tests | Screen::Agent) => {
                self.vscroll.event(ev);
            }
            _ => {}
        }
        Flow::Stay
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = *cx.colors();
        let m = cx.metrics();
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        self.route.begin_frame();
        let g = m.gutter();
        let (x, width) = (g, (w - 2.0 * g).max(0.0));
        let gap = m.gap(Space::Md);
        let class = cx.size_class();
        self.wide = class != SizeClass::Compact;
        if !self.opened {
            self.opened = true;
            if self.columns_first && self.wide && self.screen == Screen::List && self.open.is_none() {
                self.screen = Screen::Columns;
            }
        }
        let mut y = gap;
        let buttons = self.top_buttons(class);
        let specs: Vec<ButtonSpec> = buttons
            .iter()
            .map(|(l, a, on)| {
                let mut b = ButtonSpec::new(l, *a, false);
                b.enabled = *on;
                b
            })
            .collect();
        y = widgets::button_flow(c, &th, &m, Rect::new(x, y, width, (h - y).max(0.0)), &specs).bottom + gap;
        if class != SizeClass::Compact {
            y = self.draw_view_buttons(c, cx, Rect::new(x, y, width, (h - y).max(0.0)), class) + gap;
        }
        y = self.draw_members(c, cx, Rect::new(x, y, width, (h - y).max(0.0)));
        if let Some((text, good)) = self.status.clone() {
            let cap = m.size(TypeRole::Caption);
            let t = fit(c, cap, &text, TextStyle::Regular, width);
            c.text(x, y, cap, if good { th.ok } else { th.err }, &t, TextStyle::Regular);
            y += cap * ROW_EM + gap / 2.0;
        }
        let area = Rect::new(x, y, width, (h - y - g).max(0.0));
        if !matches!(self.screen, Screen::List | Screen::Row) {
            self.draw_screen(c, cx, area);
        } else if class == SizeClass::Compact {
            match self.screen {
                Screen::List => self.draw_list(c, cx, area),
                _ => self.draw_row(c, cx, area),
            }
        } else {
            let lw = (area.w * LIST_SHARE).min(m.size(TypeRole::Body) * LIST_EM);
            self.draw_list(c, cx, Rect::new(area.x, area.y, lw, area.h));
            let right = Rect::new(area.x + lw + gap, area.y, (area.w - lw - gap).max(0.0), area.h);
            match self.screen {
                Screen::List => {
                    let size = m.size(TypeRole::Body);
                    let t = fit(c, size, "Choose a row.", TextStyle::Regular, right.w);
                    c.text(right.x, right.y, size, th.muted, &t, TextStyle::Regular);
                }
                _ => self.draw_row(c, cx, right),
            }
        }
        if let Some(d) = &self.dialog {
            d.form.run(cx.now_ms);
            d.form.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h));
        }
        if let Some(f) = &self.fading {
            f.run(cx.now_ms);
            if f.is_closed(&m) {
                self.fading = None;
            } else {
                f.draw_closing(c, &th, &m, Rect::new(0.0, 0.0, w, h));
            }
        }
    }
}

#[cfg(test)]
mod tests;
