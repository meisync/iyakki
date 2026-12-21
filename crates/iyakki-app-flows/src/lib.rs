//! FLOWS as an SDK app, slice 1 (owner decision 2026-11-26: every app on the UI SDK; moved from the native tile `iyakki-tile-flows`, F-SDK-926): the
//! account's flows, its runs and one run's page. The editor with its graph, the board, the defaults, the hooks and the assistant beside the flow
//! are the next slices (rows F-SDK-1161 and F-SDK-1162); the old tile keeps them until then.
//!
//! Written only against `iyakki-ui-sdk`: everything comes through a [`FlowsPort`] (the shell's over the account's flows jobs; [`MemFlows`] in
//! tests and in the browser preview). The three lists (flows, runs, the steps of a run) are `ListView`s; the lines of a step are a scroll region
//! of their own, so the wheel, a trackpad and a finger go to the region under the pointer (`ScrollRoute`). Stop, Skip and Run from here ask
//! first in the Material dialog. Colours come from the Look and every size from the skin's tokens.
//!
//! * Home: the tabs Flows and Runs. "Run" starts the chosen flow's published version, "Run draft" its draft; Enter or a tap on a flow shows its
//!   runs; Enter or a tap on a run opens it; `/` or a tap on Search puts the keys in the filter; Esc clears it, then leaves.
//! * A run: the steps (a tap or Enter chooses one, again for the whole run), the tabs Output, Input, Log and Attempts for the choice, and the
//!   buttons that fit the run and the chosen step: Stop run, Run again, Retry, Skip, Run from here, Approve, Reject. Both screens read again
//!   every two seconds of the host's clock.

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::assistant::{AssistantPort, ContextItem, ContextKind, SessionConfig, ToolSpec};
use iyakki_ui_sdk::chatview::ChatView;
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::cards::{badge, Tone};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
pub use iyakki_ui_sdk::flows::MemFlows;
use iyakki_ui_sdk::flows::{StepPicture, LIVE_STEP, FlowMeta, MAX_CARDS, FixCard, FlowRow, FlowsPort, RunPage, RunRow, RunStatus, StepDetail, StepState, MAX_EXPORT, MAX_FLOWS, MAX_LINES, MAX_RUNS, MAX_STEPS};
use iyakki_ui_sdk::graph::{GEdge, GNode};
use iyakki_ui_sdk::graphview::{GraphEvent, GraphView};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::{Item, ListView, Select};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::scrollroute::ScrollRoute;
use iyakki_ui_sdk::size::{Metrics, SizeClass, TypeRole};
use iyakki_ui_sdk::tabs::TabStrip;
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

mod editor;
#[cfg(all(target_arch = "wasm32", feature = "tile"))]
mod guest;
mod manage;
#[cfg(test)]
mod account_tests;
mod tools;
mod waterfall;
use editor::{Editor, Out};
use manage::{Kind, Manage, Out as MOut};

/// `tile.wasm`: the wasm32 build of this app (`cargo build --release --lib --target wasm32-unknown-unknown -p iyakki-app-flows --features tile`, recorded in
/// `tile.wasm.sha256`), the module a browser tile host serves as the FLOWS tile (F-SDK-1163). `tests/wasm32_guest.rs` builds it again and checks it behaves.
#[cfg(not(target_arch = "wasm32"))]
pub const TILE_WASM: &[u8] = include_bytes!("../tile.wasm");

/// The capabilities the tile asks for (the same as `tile_caps` in `app.toml`): the `flows` domain (the wire is `iyakki_sdk_tile::flows`) and the dock.
pub const TILE_CAPS: [&str; 3] = ["flows", "assistant", "dock"];

/// F-SDK-3021: the lanes of the Board, in the old tile's order.
const LANES: [&str; 5] = ["Scheduled", "Running", "Needs you", "Failed", "Done"];

/// F-SDK-3021: the lane a run of this status sits in.
fn lane_of(st: RunStatus) -> usize {
    match st {
        RunStatus::Scheduled | RunStatus::Queued => 0,
        RunStatus::Running | RunStatus::Retrying | RunStatus::Healing => 1,
        RunStatus::Blocked => 2,
        RunStatus::Failed => 3,
        RunStatus::Succeeded | RunStatus::Cancelled => 4,
    }
}

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "flows";

/// The colour of the FLOWS tile (the older tile's own violet; the Look may move it for contrast).
pub const ACCENT: [u8; 4] = iyakki_ui_sdk::themecolours::FLOWS;

/// One line of key help for the header.
pub const HINT: &str = "Enter open · e edit · / filter · on a run: c stop · r retry · s skip · R run from here · y approve · n reject · Esc back";
/// The lines of the help popup.
pub const HELP: [&str; 7] = [
    "Flows and Runs are the two tabs (Left and Right change them). Up, Down and Enter choose and open; a tap does the same.",
    "Run starts the chosen flow's published version, Run draft its draft. The new run opens by itself.",
    "On a run: choose a step to see its output, input, log and attempts; choose it again to see the whole run.",
    "c stops the run, r retries the chosen step, s skips it, R runs again from it, y approves and n rejects a step that waits for you.",
    "Stop, Skip and Run from here ask first. Up, Down and the wheel scroll the lines under the pointer.",
    "/ puts the keys in the filter of the list; Esc clears it, then leaves.",
    "e (or Edit) opens the chosen flow's draft: a step list and the settings of the chosen step. a adds, c changes, d deletes, k and j move, u undoes, r redoes, s saves, p publishes (it asks first); Left and Right switch between the lists.",
];

const A_BACK: u32 = 1;
const A_REFRESH: u32 = 2;
const A_RUN: u32 = 3;
const A_RUN_DRAFT: u32 = 4;
const A_ALL_RUNS: u32 = 5;
/// F-SDK-3021 (2026-12-02): the Board tab's flow button (all flows, then each flow in turn). To remove the Board: delete this, `LANES`, `lane_of`, the third tab, the
/// `selected() == 2` arms, `board_items`, `board_flow_label`, `next_board_flow` and board_tests.rs.
const A_BOARD_FLOW: u32 = 24;
/// F-SDK-3022 .. 3025 (2026-12-02, lane A2): Settings, Step updates, Assistant, the failure card's three buttons, Pictures and QA report. To remove them: delete these
/// constants, the buttons in `buttons`, the arms in `action`, `Screen::Assist`, `FixCard` handling in `read_run`, and account_tests.rs.
const A_SETTINGS: u32 = 25;
const A_UPDATES: u32 = 26;
const A_ASSIST: u32 = 27;
const A_FIX_ASK: u32 = 28;
const A_FIX_OK: u32 = 29;
const A_FIX_NO: u32 = 30;
const A_PICS: u32 = 31;
const A_QA: u32 = 32;
/// F-SDK-7601: the Board's Next runs button and the Runs tab's Table button.
const A_NEXT: u32 = 33;
const A_TABLE: u32 = 34;
/// The assistant page's own action numbers (the chat view takes a block from here).
const CHAT_BASE: u32 = 5200;
const A_STOP: u32 = 6;
const A_AGAIN: u32 = 7;
const A_RETRY: u32 = 8;
const A_SKIP: u32 = 9;
const A_RERUN: u32 = 10;
const A_APPROVE: u32 = 11;
const A_REJECT: u32 = 12;
const A_EDIT: u32 = 13;
const A_VIEW_GRAPH: u32 = 14;
const A_VIEW_TIMING: u32 = 15;
const A_VIEW_STEPS: u32 = 16;
const A_NEW: u32 = 17;
const A_TEMPLATE: u32 = 18;
const A_IMPORT: u32 = 19;
const A_EXPORT: u32 = 20;
const A_HISTORY: u32 = 21;
const A_HOOKS: u32 = 22;
const A_DELETE: u32 = 23;
/// The form of the home screen (new flow, import) and the run graph's own numbers.
const HOME_FORM_BASE: u32 = 700;
const RUN_GRAPH_BASE: u32 = 4000;
const WATER_BASE: u32 = 4700;
/// The tab strips, the dialog and the three lists own the action numbers from here.
const TABS_BASE: u32 = 200;
const DETAIL_BASE: u32 = 240;
const DLG_BASE: u32 = 280;
const FLOWS_BASE: u32 = 1000;
const RUNS_BASE: u32 = 1100;
const STEPS_BASE: u32 = 1200;

/// The scroll regions: the list of the screen and the lines of a step.
const REGION_LIST: u8 = 0;
const REGION_LINES: u8 = 1;

/// How often the open screen is read again, in milliseconds of the host's clock.
const REFRESH_MS: u64 = 2000;
/// A line of text is this many text heights high.
pub(crate) const ROW_EM: f32 = 1.4;
/// F-SDK-9601: the live picture takes at most this share of the room under the heading of the lines, and is at most this many design units high.
const LIVE_SHARE: f32 = 0.45;
const LIVE_MAX_H: f32 = 180.0;
/// The buttons may take this share of the pane's height before the least needed are left out.
pub(crate) const BUTTON_SHARE: f32 = 0.45;
/// The steps list takes this share of the width when the page has two columns, and of the height when it is stacked.
pub(crate) const STEPS_SHARE: f32 = 0.38;
pub(crate) const STEPS_STACK_SHARE: f32 = 0.4;
/// The list needs room for the search field, one row and the count line, in smallest targets; the lines of a step need this many text rows.
const LIST_TARGETS: f32 = 3.0;
const LINES_ROWS: f32 = 3.0;
/// Rows of an error and of the banner.
pub(crate) const ERROR_ROWS: usize = 2;
const BANNER_ROWS: usize = 3;
pub(crate) const ERROR_CHARS: usize = 300;
/// The detail tabs, in the order of the strip.
const DETAIL_TABS: [&str; 4] = ["Output", "Input", "Log", "Attempts"];

/// What a confirmation dialog is about to do.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Confirm {
    Stop,
    Skip(String),
    RerunFrom(String),
    Delete(String),
    /// F-SDK-3024: ask the assistant to look at the failed run; approve a proposed fix (the card's id).
    AskFix,
    ApproveFix(String),
}

enum Screen {
    Home,
    Run,
    Edit,
    Manage,
    /// F-SDK-3024: the assistant beside (next to) a flow, as a page of its own.
    Assist,
}

/// How a run's steps are shown: the list, the graph with its arrows, or the timing bars.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RunView {
    Steps,
    Graph,
    Timing,
}

/// What the form of the home screen is for.
enum HomeForm {
    New,
    Import,
}

pub struct FlowsApp {
    port: Box<dyn FlowsPort>,
    tabs: TabStrip,
    detail_tabs: TabStrip,
    flows: Vec<FlowRow>,
    runs: Vec<RunRow>,
    flow_list: ListView,
    run_list: ListView,
    step_list: ListView,
    /// The runs of this flow only (None: all).
    only_flow: Option<String>,
    screen: Screen,
    page: Option<RunPage>,
    /// The run on screen (its id stays when a read fails).
    run_id: String,
    /// The chosen step of the run (None: the whole run).
    step: Option<String>,
    detail: StepDetail,
    scroll: usize,
    error: String,
    now: u64,
    due: u64,
    filter_focus: bool,
    dialog: Option<(Dialog, Confirm)>,
    /// F-SDK-811b: the answered card, drawn until its exit is over.
    fading: Option<Dialog>,
    route: ScrollRoute,
    editor: Option<Editor>,
    manage: Option<Manage>,
    run_view: RunView,
    run_graph: GraphView,
    water: waterfall::Waterfall,
    form: Option<(ModalForm, HomeForm)>,
    notice: String,
    /// F-SDK-3024: the fixes proposed for the open failed run, the assistant's conversation (when the host gave a port) and the flow it is about.
    fixes: Vec<FixCard>,
    /// F-SDK-9601: the live picture of the open run's browser session, asked again at every read of a run that goes on.
    live: Option<StepPicture>,
    chat: Option<ChatView>,
    assist_flow: String,
    /// A page around a flow (pictures, the QA report) was opened from a run: leaving it goes back to the run.
    manage_from_run: bool,
    /// F-SDK-1544: the flow whose editor the open page came from (history from the editor); leaving the page opens that editor again.
    manage_from_edit: Option<String>,
}

pub(crate) fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

impl FlowsApp {
    /// The app over a port; it reads the lists at once.
    pub fn new(port: Box<dyn FlowsPort>) -> FlowsApp {
        let mut app = FlowsApp::deferred(port);
        app.refresh();
        app
    }

    /// The app over a port that is not asked yet: the first heartbeat asks. A WASM tile starts like this, because its door to the core opens with the first
    /// event, not while the module is being made.
    pub fn deferred(port: Box<dyn FlowsPort>) -> FlowsApp {
        FlowsApp {
            port,
            tabs: TabStrip::tabs(TABS_BASE, &["Flows", "Runs", "Board"]),
            detail_tabs: TabStrip::tabs(DETAIL_BASE, &DETAIL_TABS),
            flows: Vec::new(),
            runs: Vec::new(),
            flow_list: ListView::new(FLOWS_BASE, Select::Single),
            run_list: ListView::new(RUNS_BASE, Select::Single),
            step_list: ListView::new(STEPS_BASE, Select::Single),
            only_flow: None,
            screen: Screen::Home,
            page: None,
            run_id: String::new(),
            step: None,
            detail: StepDetail::default(),
            scroll: 0,
            error: String::new(),
            now: 0,
            due: 0,
            filter_focus: false,
            dialog: None,
            fading: None,
            route: ScrollRoute::new(),
            editor: None,
            manage: None,
            run_view: RunView::Steps,
            run_graph: {
                let mut g = GraphView::new(RUN_GRAPH_BASE);
                g.movable(false);
                g
            },
            water: waterfall::Waterfall::new(WATER_BASE),
            form: None,
            notice: String::new(),
            fixes: Vec::new(),
            live: None,
            chat: None,
            assist_flow: String::new(),
            manage_from_run: false,
            manage_from_edit: None,
        }
    }

    /// F-SDK-3024: the assistant beside the flow: the host hands it a port for a conversation of its own named `flows`. Without it the Assistant button is not offered.
    pub fn with_assistant(mut self, port: Box<dyn AssistantPort>) -> FlowsApp {
        let cfg = SessionConfig { conversation: "flows".into(), title: "FLOWS".into(), ..SessionConfig::default() };
        self.chat = Some(ChatView::new(port, cfg, CHAT_BASE));
        self
    }
    /// F-SDK-8400: whether the host gave the app an assistant port (the Assistant button is offered only then). To remove: delete with the tests of F-SDK-8400.
    pub fn has_assistant(&self) -> bool {
        self.chat.is_some()
    }

    /// F-SDK-3024: give the assistant's input the keys (a tap on it does the same).
    pub fn assistant_focus(&mut self) {
        if let Some(c) = self.chat.as_mut() {
            c.focused = true;
        }
    }

    /// An app over a port that does not answer: what a host shows before it has the core (it says so in words).
    pub fn empty() -> FlowsApp {
        let p = MemFlows::new();
        p.fail_next("The flows are not available now.");
        FlowsApp::new(Box::new(p))
    }

    /// The flows on the list now.
    pub fn flows(&self) -> &[FlowRow] {
        &self.flows
    }
    /// The runs on the list now.
    pub fn runs(&self) -> &[RunRow] {
        &self.runs
    }
    /// The red line of the last failed call (empty when the last call worked).
    pub fn error(&self) -> &str {
        &self.error
    }
    /// The id of the open run, if one is open.
    pub fn open_run(&self) -> Option<&str> {
        matches!(self.screen, Screen::Run).then_some(self.run_id.as_str())
    }
    /// The open run's page.
    pub fn page(&self) -> Option<&RunPage> {
        self.page.as_ref()
    }
    /// How the editor shows the flow now (`steps`, `graph` or `text`); empty when no editor is open.
    pub fn editor_view(&self) -> &'static str {
        match self.editor.as_ref().filter(|_| matches!(self.screen, Screen::Edit)).map(Editor::mode) {
            Some(editor::Mode::Steps) => "steps",
            Some(editor::Mode::Graph) => "graph",
            Some(editor::Mode::Text) => "text",
            None => "",
        }
    }
    /// The red line of the open page around a flow (history, templates, webhooks, export).
    pub fn page_error(&self) -> &str {
        self.manage.as_ref().map_or("", Manage::error)
    }
    /// The green line of the open page around a flow.
    pub fn page_notice(&self) -> &str {
        self.manage.as_ref().map_or("", Manage::notice)
    }
    /// The versions the open history page lists, newest first, as `(version, running now)`.
    pub fn page_versions(&self) -> Vec<(u32, bool)> {
        self.manage.as_ref().map(|m| m.versions().iter().map(|v| (v.version, v.current)).collect()).unwrap_or_default()
    }
    /// The lines of the exported text the open export page shows.
    pub fn page_lines(&self) -> Vec<String> {
        self.manage.as_ref().map(|m| m.lines().to_vec()).unwrap_or_default()
    }
    /// How the open run's steps are shown now.
    pub fn run_view(&self) -> &'static str {
        match self.run_view {
            RunView::Steps => "steps",
            RunView::Graph => "graph",
            RunView::Timing => "timing",
        }
    }
    /// The green line of the last change on the home screen (a flow made, imported, deleted).
    pub fn notice(&self) -> &str {
        &self.notice
    }
    /// The page around a flow that is open (history, templates, webhooks, export), by its name.
    pub fn page_kind(&self) -> Option<&'static str> {
        self.manage.as_ref().filter(|_| matches!(self.screen, Screen::Manage)).map(|m| match m.kind() {
            Kind::History(..) => "history",
            Kind::Templates => "templates",
            Kind::Hooks => "webhooks",
            Kind::Export(_) => "export",
            Kind::Settings => "settings",
            Kind::Updates(..) => "updates",
            Kind::HookLines(_) => "hooklines",
            Kind::Pictures(..) => "pictures",
            Kind::Report(_) => "report",
            Kind::Next => "next",
            Kind::RunTable => "runtable",
        })
        .or(matches!(self.screen, Screen::Assist).then_some("assistant"))
    }
    /// The chosen step of the open run.
    pub fn step(&self) -> Option<&str> {
        self.step.as_deref()
    }
    /// The tab on screen (`Flows` or `Runs`) of the home screen.
    pub fn tab(&self) -> &str {
        self.tabs.selected_label().unwrap_or("")
    }
    /// A confirmation is on screen.
    pub fn asking(&self) -> bool {
        self.dialog.is_some() || self.editor.as_ref().is_some_and(Editor::asking) || self.manage.as_ref().is_some_and(Manage::asking)
    }
    /// The id of the flow open in the editor.
    pub fn editing(&self) -> Option<&str> {
        self.editor.as_ref().filter(|_| matches!(self.screen, Screen::Edit)).map(|e| e.draft().id.as_str())
    }
    /// The editor has changes not saved.
    pub fn edit_dirty(&self) -> bool {
        self.editor.as_ref().is_some_and(Editor::dirty)
    }
    /// The editor's last red sentence.
    pub fn edit_error(&self) -> &str {
        self.editor.as_ref().map_or("", Editor::error)
    }
    /// The editor's last green sentence.
    pub fn edit_notice(&self) -> &str {
        self.editor.as_ref().map_or("", Editor::notice)
    }
    /// F-SDK-8404 meta (tests and screen readers): the triggers, inputs and outputs the editor holds.
    pub fn draft_meta(&self) -> FlowMeta {
        self.editor.as_ref().map(|e| e.draft().meta.clone()).unwrap_or_default()
    }
    /// The arrows the editor holds (tests).
    pub fn draft_edges(&self) -> Vec<iyakki_ui_sdk::flows::EditEdge> {
        self.editor.as_ref().map(|e| e.draft().edges.clone()).unwrap_or_default()
    }
    /// The ids of the steps in the editor's order (tests).
    pub fn draft_order(&self) -> Vec<String> {
        self.editor.as_ref().map(|e| e.draft().steps.iter().map(|s| s.id.clone()).collect()).unwrap_or_default()
    }
    /// The step the editor has chosen.
    pub fn edit_step(&self) -> Option<&str> {
        self.editor.as_ref().and_then(Editor::chosen)
    }

    fn fail(&mut self, sentence: &str) {
        self.error = cut(sentence, ERROR_CHARS);
        self.notice.clear();
    }

    /// F-SDK-3021: the runs in the old board's five lanes: a heading with the count, then the runs of that lane in the order the port gave them.
    fn board_items(&self) -> Vec<Item> {
        let all = self.only_flow.is_none();
        let mut items = Vec::new();
        for (i, name) in LANES.iter().enumerate() {
            let mine: Vec<&RunRow> = self.runs.iter().filter(|r| lane_of(r.status) == i).collect();
            items.push(Item::new(&format!("lane-{i}"), &format!("{name} · {}", mine.len())).with_heading());
            for r in mine {
                let label = if all { format!("{} · {}", r.id, r.flow_name) } else { r.id.clone() };
                items.push(Item::new(&r.id, &label).with_detail(&format!("{} · v{} · {}", r.status.label(), r.version, r.when)));
            }
        }
        items
    }

    /// F-SDK-3021: the words of the Board's flow button: the flow it shows, or all.
    fn board_flow_label(&self) -> String {
        match self.only_flow.as_ref().and_then(|id| self.flows.iter().find(|f| &f.id == id)) {
            Some(f) => format!("Flow: {}", f.name),
            None => "Flow: all flows".to_string(),
        }
    }

    /// F-SDK-3021: all flows, then each flow in turn, then all again.
    fn next_board_flow(&mut self) {
        let at = self.only_flow.as_ref().and_then(|id| self.flows.iter().position(|f| &f.id == id));
        self.only_flow = match at {
            None => self.flows.first().map(|f| f.id.clone()),
            Some(i) => self.flows.get(i + 1).map(|f| f.id.clone()),
        };
        self.read_lists();
    }

    fn sync_lists(&mut self) {
        self.flow_list.set_items(self.flows.iter().map(|f| Item::new(&f.id, &f.name).with_detail(&f.detail)).collect());
        let all = self.only_flow.is_none();
        if self.tabs.selected() == 2 {
            self.run_list.set_items(self.board_items());
            return;
        }
        self.run_list.set_items(
            self.runs
                .iter()
                .map(|r| {
                    let label = if all { format!("{} · {}", r.id, r.flow_name) } else { r.id.clone() };
                    Item::new(&r.id, &label).with_detail(&format!("{} · v{} · {}", r.status.label(), r.version, r.when))
                })
                .collect(),
        );
    }

    fn set_run_view(&mut self, v: RunView) {
        self.run_view = v;
        if v == RunView::Graph {
            self.run_graph.fit();
        }
    }

    /// The run's steps as boxes and arrows: boxes coloured by how the step stands, an arrow dashed (and moving) while work goes along it.
    fn sync_run_graph(&mut self) {
        let Some(p) = &self.page else { return };
        let tone = |s: StepState| match s {
            StepState::Done => Tone::Ok,
            StepState::Failed => Tone::Err,
            StepState::Running | StepState::Retrying => Tone::Accent,
            StepState::Waiting => Tone::Warn,
            _ => Tone::Neutral,
        };
        let mut nodes: Vec<GNode> = p
            .steps
            .iter()
            .map(|s| {
                let sub = if s.attempts.is_empty() { s.state.label().to_string() } else { format!("{} · {}", s.state.label(), s.attempts) };
                GNode { tone: tone(s.state), ..GNode::new(&s.id, &s.title, &sub, s.x, s.y) }
            })
            .collect();
        let pairs: Vec<(String, String)> = if p.edges.is_empty() { p.steps.windows(2).map(|w| (w[0].id.clone(), w[1].id.clone())).collect() } else { p.edges.iter().map(|e| (e.from.clone(), e.to.clone())).collect() };
        let state_of = |id: &str| p.steps.iter().find(|s| s.id == id).map(|s| s.state);
        let edges: Vec<GEdge> = pairs
            .iter()
            .map(|(a, b)| GEdge { live: state_of(a) == Some(StepState::Done) && matches!(state_of(b), Some(StepState::Running | StepState::Retrying | StepState::Waiting)), ..GEdge::new(a, b) })
            .collect();
        let first_look = self.run_graph.graph.nodes.is_empty();
        if let Err(e) = self.run_graph.set(nodes.clone(), edges.clone()) {
            self.error = cut(&e, ERROR_CHARS);
            return;
        }
        if self.run_graph.graph.stacked() {
            for (id, x, y) in self.run_graph.graph.tidy() {
                if let Some(n) = nodes.iter_mut().find(|n| n.id == id) {
                    n.x = x;
                    n.y = y;
                }
            }
            let _ = self.run_graph.set(nodes, edges);
        }
        if first_look {
            self.run_graph.fit();
        }
        let chosen = self.step.clone();
        self.run_graph.select(chosen.as_deref());
    }

    /// The rows of the timing view.
    fn timing_rows(&self) -> Vec<waterfall::Row> {
        self.page.as_ref().map(|p| p.steps.iter().map(|s| waterfall::Row { id: s.id.clone(), title: s.title.clone(), state: s.state, began_ms: s.began_ms, took_ms: s.took_ms }).collect()).unwrap_or_default()
    }

    fn draw_steps(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, a: Rect) {
        match self.run_view {
            RunView::Steps => {
                self.step_list.pick.filter_ring = false;
                self.step_list.draw(c, th, m, a);
            }
            RunView::Graph => self.run_graph.draw(c, th, m, a),
            RunView::Timing => {
                let rows = self.timing_rows();
                self.water.draw(c, th, m, a, &rows, self.step.as_deref());
            }
        }
    }

    fn sync_steps(&mut self) {
        let items = match &self.page {
            Some(p) => p
                .steps
                .iter()
                .map(|s| {
                    let d = if s.attempts.is_empty() { s.state.label().to_string() } else { format!("{} · {}", s.state.label(), s.attempts) };
                    Item::new(&s.id, &s.title).with_detail(&d)
                })
                .collect(),
            None => Vec::new(),
        };
        self.step_list.set_items(items);
    }

    fn read_lists(&mut self) {
        match self.port.flows() {
            Ok(v) => {
                self.error.clear();
                self.flows = v.into_iter().take(MAX_FLOWS).collect();
            }
            Err(e) => self.fail(e.sentence()),
        }
        match self.port.runs(self.only_flow.as_deref()) {
            Ok(v) => self.runs = v.into_iter().take(MAX_RUNS).collect(),
            Err(e) => self.fail(e.sentence()),
        }
        self.sync_lists();
    }

    fn read_run(&mut self) {
        let id = self.run_id.clone();
        match self.port.run(&id) {
            Ok(mut p) => {
                self.error.clear();
                p.steps.truncate(MAX_STEPS);
                if self.step.as_ref().is_some_and(|s| !p.steps.iter().any(|x| &x.id == s)) {
                    self.step = None;
                }
                // F-SDK-3024: a failed run has the assistant's proposed fixes; any other run has none
                self.fixes = if p.status == RunStatus::Failed { self.port.fix_cards(&id).unwrap_or_default() } else { Vec::new() };
                // F-SDK-9601: the live picture of the browser session of a run that is going on, asked again at every read (a finished run has none)
                self.live = if p.status == RunStatus::Running { self.port.pictures(&id, LIVE_STEP).ok().and_then(|v| v.into_iter().next()) } else { None };
                self.page = Some(p);
                self.sync_steps();
                self.sync_run_graph();
                if let Some(s) = self.step.clone() {
                    self.step_list.select(&s);
                }
            }
            Err(e) => {
                self.fail(e.sentence());
                return;
            }
        }
        match self.port.detail(&id, self.step.as_deref()) {
            Ok(mut d) => {
                for v in [&mut d.output, &mut d.input, &mut d.log, &mut d.attempts] {
                    v.truncate(MAX_LINES);
                }
                self.detail = d;
            }
            Err(e) => self.fail(e.sentence()),
        }
    }

    fn refresh(&mut self) {
        self.due = self.now + REFRESH_MS;
        // KI-41401: the beat reads the lists again; a refusal the person has not yet seen the end of (a flow with a run going on was not deleted) stays
        // until they do something else, unless this very read fails and says its own sentence
        let standing = std::mem::take(&mut self.error);
        match self.screen {
            Screen::Home => self.read_lists(),
            Screen::Run => self.read_run(),
            Screen::Edit | Screen::Manage | Screen::Assist => {}
        }
        if self.error.is_empty() {
            self.error = standing;
        }
    }

    fn open_manage(&mut self, kind: Kind, text: Option<&str>) {
        let mut m = match Manage::open(&mut *self.port, kind) {
            Ok(m) => m,
            Err(s) => {
                self.fail(&s);
                return;
            }
        };
        if let Some(t) = text {
            m.set_text(t);
        }
        // F-SDK-3022: a New webhook is made for the flow chosen on the home screen
        let for_flow = self.flow_choice().map(|id| (self.flows.iter().find(|f| f.id == id).map(|f| f.name.clone()).unwrap_or_else(|| id.clone()), id));
        m.set_hook_flow(for_flow.map(|(name, id)| (id, name)));
        self.error.clear();
        self.manage_from_run = matches!(self.screen, Screen::Run);
        self.manage = Some(m);
        self.screen = Screen::Manage;
        self.filter_focus = false;
    }

    fn leave_manage(&mut self) {
        self.manage = None;
        if let Some(flow) = self.manage_from_edit.take() {
            self.screen = Screen::Home;
            self.open_edit_flow(&flow);
            return;
        }
        // F-SDK-3025: pictures and the QA report come from a run and go back to it
        if self.manage_from_run {
            self.manage_from_run = false;
            self.screen = Screen::Run;
            self.read_run();
            return;
        }
        self.screen = Screen::Home;
        self.refresh();
    }

    /// F-SDK-3024: open the assistant page for the chosen flow, giving it the flow's name and steps as what the person is looking at.
    fn open_assist(&mut self) {
        let Some(flow) = self.flow_choice() else {
            self.fail("Choose a flow first.");
            return;
        };
        let name = self.flows.iter().find(|f| f.id == flow).map(|f| f.name.clone()).unwrap_or_else(|| flow.clone());
        self.open_assist_of(&flow, &name);
    }

    /// F-SDK-3024: the assistant page of this flow (by id and name), given the flow's steps.
    fn open_assist_of(&mut self, flow: &str, name: &str) {
        let steps = match self.port.draft(flow) {
            Ok(d) => d.steps.iter().enumerate().map(|(i, s)| format!("{}. {} ({})", i + 1, s.title(), s.kind)).collect::<Vec<_>>().join("\n"),
            Err(_) => String::new(),
        };
        if let Some(c) = self.chat.as_mut() {
            c.set_context(vec![ContextItem::new(ContextKind::Document, &format!("Flow {name}"), &format!("{name}\n{steps}"))]);
        }
        self.assist_flow = name.to_string();
        self.error.clear();
        self.screen = Screen::Assist;
        self.filter_focus = false;
    }

    /// A flow was made or imported: show it in the list and open its editor.
    fn made(&mut self, flow: &str, said: &str) {
        self.read_lists();
        self.flow_list.select(flow);
        self.notice = said.to_string();
        self.manage = None;
        self.screen = Screen::Home;
        self.open_edit_flow(flow);
    }

    fn open_edit(&mut self) {
        let Some(flow) = self.flow_choice() else {
            self.fail("Choose a flow first.");
            return;
        };
        self.open_edit_flow(&flow);
    }

    fn open_edit_flow(&mut self, flow: &str) {
        match Editor::open(&mut *self.port, flow) {
            Ok(e) => {
                self.error.clear();
                self.editor = Some(e);
                self.screen = Screen::Edit;
                self.filter_focus = false;
            }
            Err(s) => self.fail(&s),
        }
    }

    fn open_new(&mut self) {
        self.form = Some((ModalForm::new(HOME_FORM_BASE, "New flow").with_submit("Make the flow").text("Name", "", "what the flow is for").required(), HomeForm::New));
    }

    fn open_import(&mut self) {
        self.form = Some((ModalForm::new(HOME_FORM_BASE, "Import a flow").with_submit("Import").text("Text", "", "the exported text of a flow").required(), HomeForm::Import));
    }

    fn submit_home_form(&mut self) {
        let Some((form, what)) = self.form.take() else { return };
        let text = form.value(0);
        match what {
            HomeForm::New => match self.port.new_flow(&text) {
                Ok(id) => self.made(&id, &format!("Made {id}. It is a draft: publish it when it is ready.")),
                Err(e) => self.fail(e.sentence()),
            },
            HomeForm::Import => {
                if text.chars().count() > MAX_EXPORT {
                    self.fail("That text is too long to be a flow.");
                    return;
                }
                match self.port.import(&text) {
                    Ok(id) => self.made(&id, &format!("Imported as {id}. It is a draft.")),
                    Err(e) => self.fail(e.sentence()),
                }
            }
        }
    }

    fn home_form_event(&mut self, ev: &UiEvent) {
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
            FormEvent::Submit => self.submit_home_form(),
            FormEvent::Cancel => self.form = None,
            _ => {}
        }
    }

    fn leave_edit(&mut self) {
        self.editor = None;
        self.screen = Screen::Home;
        self.refresh();
    }

    fn open_run_page(&mut self, id: &str) {
        self.screen = Screen::Run;
        self.run_view = RunView::Steps;
        self.run_graph = {
            let mut g = GraphView::new(RUN_GRAPH_BASE);
            g.movable(false);
            g
        };
        self.run_id = id.to_string();
        self.page = None;
        self.step = None;
        self.detail = StepDetail::default();
        self.scroll = 0;
        self.filter_focus = false;
        self.detail_tabs.set_selected(0);
        self.refresh();
    }

    fn back(&mut self) {
        if matches!(self.screen, Screen::Run) {
            self.screen = Screen::Home;
            self.filter_focus = false;
            self.refresh();
        }
    }

    fn choose_step(&mut self, id: String) {
        self.step = if self.step.as_deref() == Some(id.as_str()) { None } else { Some(id) };
        if self.step.is_none() {
            self.step_list.pick.clear_choice();
        }
        self.scroll = 0;
        self.read_run();
    }

    /// The flow the Run buttons use: the chosen one, else the one under the cursor.
    fn flow_choice(&self) -> Option<String> {
        self.flow_list.selection().into_iter().next().or_else(|| self.flow_list.cursor_id().map(str::to_string))
    }

    fn start(&mut self, draft: bool) {
        let Some(flow) = self.flow_choice() else {
            self.fail("Choose a flow first.");
            return;
        };
        match self.port.start(&flow, draft) {
            Ok(id) => {
                self.error.clear();
                self.open_run_page(&id);
            }
            Err(e) => self.fail(e.sentence()),
        }
    }

    fn run_again(&mut self) {
        let Some(flow) = self.page.as_ref().map(|p| p.flow_id.clone()) else { return };
        match self.port.start(&flow, false) {
            Ok(id) => {
                self.error.clear();
                self.open_run_page(&id);
            }
            Err(e) => self.fail(e.sentence()),
        }
    }

    fn step_state(&self) -> Option<StepState> {
        let id = self.step.as_ref()?;
        self.page.as_ref()?.steps.iter().find(|s| &s.id == id).map(|s| s.state)
    }

    fn can_stop(&self) -> bool {
        self.page.as_ref().is_some_and(|p| !p.status.is_terminal())
    }

    fn can_retry(&self) -> bool {
        matches!(self.step_state(), Some(StepState::Failed | StepState::Interrupted))
    }

    fn can_skip(&self) -> bool {
        matches!(self.step_state(), Some(StepState::Failed | StepState::Interrupted | StepState::Waiting))
    }

    fn can_rerun(&self) -> bool {
        matches!(self.step_state(), Some(s) if s != StepState::Pending)
    }

    fn can_decide(&self) -> bool {
        self.step_state() == Some(StepState::Waiting)
    }

    fn ask(&mut self, what: Confirm) {
        let (title, text, label, danger) = match &what {
            Confirm::Stop => ("Stop this run?", format!("Run {} stops now; the steps that already ran stay as they are.", self.run_id), "Stop run", true),
            Confirm::Skip(s) => ("Skip this step?", format!("The run goes on without step {s}; its output stays empty."), "Skip", false),
            Confirm::RerunFrom(s) => ("Run again from this step?", format!("Step {s} and every step after it run again."), "Run again from here", false),
            Confirm::Delete(f) => {
                let name = self.flows.iter().find(|x| &x.id == f).map(|x| x.name.clone()).unwrap_or_else(|| f.clone());
                ("Delete this flow?", format!("{name} goes with all its versions and its runs. This cannot be undone."), "Delete the flow", true)
            }
            Confirm::AskFix => ("Ask the assistant to fix this run?", format!("The assistant is given the failure of run {}: the step, the error and the last lines of its log, never the values you typed. It changes nothing by itself: every change it proposes asks you first.", self.run_id), "Ask the assistant", false),
            Confirm::ApproveFix(_) => ("Approve this fix?", "Approving changes the flow and runs the failed step again. The change is written down in the audit log.".to_string(), "Approve the fix", false),
        };
        self.dialog = Some((Dialog::ask(DLG_BASE, title, &text, label, danger), what));
    }

    fn confirmed(&mut self, what: Confirm) {
        let run = self.run_id.clone();
        let res = match &what {
            Confirm::AskFix => {
                match self.port.ask_fix(&run) {
                    Ok(request) => {
                        // the assistant page opens on the run's flow and the failure is the first thing it is told
                        let flow = self.page.as_ref().map(|p| p.flow_id.clone()).unwrap_or_default();
                        let name = self.page.as_ref().map(|p| p.flow_name.clone()).unwrap_or_default();
                        self.open_assist_of(&flow, &name);
                        if let Some(c) = self.chat.as_mut() {
                            c.send(&request);
                        }
                        self.notice = format!("The assistant was given the failure of {run}: the step, the error and the last log lines, never the values you typed.");
                    }
                    Err(e) => self.fail(e.sentence()),
                }
                return;
            }
            Confirm::ApproveFix(card) => self.port.decide_fix(&run, card, true),
            Confirm::Stop => self.port.cancel(&run),
            Confirm::Skip(s) => self.port.skip(&run, s),
            Confirm::RerunFrom(s) => self.port.rerun_from(&run, s),
            Confirm::Delete(f) => {
                let r = self.port.delete_flow(f);
                if r.is_ok() {
                    self.notice = format!("Deleted {f}.");
                    self.error.clear();
                    self.read_lists();
                    return;
                }
                r
            }
        };
        match res {
            Ok(()) => {
                self.error.clear();
                self.read_run();
            }
            Err(e) => self.fail(e.sentence()),
        }
    }

    fn step_call(&mut self, a: u32) {
        let (Some(step), run) = (self.step.clone(), self.run_id.clone()) else {
            self.fail("Choose a step first.");
            return;
        };
        let res = match a {
            A_RETRY => self.port.retry(&run, &step),
            A_APPROVE => self.port.decide(&run, &step, true),
            _ => self.port.decide(&run, &step, false),
        };
        match res {
            Ok(()) => {
                self.error.clear();
                self.read_run();
            }
            Err(e) => self.fail(e.sentence()),
        }
    }

    /// A button or a key of the run page (the same function either way).
    fn run_action(&mut self, a: u32) {
        match a {
            A_STOP if self.can_stop() => self.ask(Confirm::Stop),
            A_AGAIN if self.page.as_ref().is_some_and(|p| p.status.is_terminal()) => self.run_again(),
            A_RETRY if self.can_retry() => self.step_call(a),
            A_APPROVE | A_REJECT if self.can_decide() => self.step_call(a),
            A_SKIP if self.can_skip() => {
                if let Some(s) = self.step.clone() {
                    self.ask(Confirm::Skip(s));
                }
            }
            A_RERUN if self.can_rerun() => {
                if let Some(s) = self.step.clone() {
                    self.ask(Confirm::RerunFrom(s));
                }
            }
            _ => {}
        }
    }

    fn activated(&mut self) {
        match self.screen {
            Screen::Edit | Screen::Manage | Screen::Assist => {}
            Screen::Run => {
                if let Some(id) = self.step_list.take_activated() {
                    self.choose_step(id);
                }
            }
            Screen::Home => {
                if self.tabs.selected() == 0 {
                    if let Some(id) = self.flow_list.take_activated() {
                        self.only_flow = Some(id);
                        self.tabs.set_selected(1);
                        self.read_lists();
                    }
                } else if let Some(id) = self.run_list.take_activated() {
                    self.open_run_page(&id);
                }
            }
        }
    }

    fn active_list(&mut self) -> &mut ListView {
        match self.screen {
            Screen::Run | Screen::Edit | Screen::Manage | Screen::Assist => &mut self.step_list,
            Screen::Home if self.tabs.selected() == 0 => &mut self.flow_list,
            Screen::Home => &mut self.run_list,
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
        if let Some((d, what)) = self.dialog.take() {
            // a host with no running clock (0) has no exit to show: the card is dropped at once
            if self.now > 0 {
                d.dismiss(self.now);
                self.fading = Some(d);
            }
            if sure {
                self.confirmed(what);
            }
        }
    }

    fn key(&mut self, k: UiKey) -> Flow {
        if matches!(self.screen, Screen::Run) {
            match k {
                UiKey::Esc => self.back(),
                UiKey::Char('c') => self.run_action(A_STOP),
                UiKey::Char('r') => self.run_action(A_RETRY),
                UiKey::Char('s') => self.run_action(A_SKIP),
                UiKey::Char('R') => self.run_action(A_RERUN),
                UiKey::Char('y') => self.run_action(A_APPROVE),
                UiKey::Char('n') => self.run_action(A_REJECT),
                UiKey::Char('a') => self.run_action(A_AGAIN),
                UiKey::Char('g') => self.set_run_view(RunView::Graph),
                UiKey::Char('w') => self.set_run_view(RunView::Timing),
                UiKey::Char('l') => self.set_run_view(RunView::Steps),
                UiKey::Char(c) if self.run_view == RunView::Graph && matches!(c, '+' | '=' | '-' | '0') => {
                    let _ = self.run_graph.key(k);
                }
                UiKey::Tab if self.run_view == RunView::Graph => {
                    if let GraphEvent::Select(id) = self.run_graph.key(k) {
                        self.choose_step(id);
                    }
                }
                UiKey::Up | UiKey::Down if self.run_view == RunView::Graph => {
                    if let GraphEvent::Select(id) = self.run_graph.key(k) {
                        self.choose_step(id);
                    }
                }
                UiKey::Up | UiKey::Down if self.run_view == RunView::Timing => {
                    self.water.wheel(if k == UiKey::Up { 1 } else { -1 });
                }
                UiKey::PageUp | UiKey::PageDown if self.run_view == RunView::Timing => self.water.page(k == UiKey::PageDown),
                UiKey::Left | UiKey::Right => {
                    self.detail_tabs.key(k);
                    self.scroll = 0;
                }
                UiKey::Up | UiKey::Down | UiKey::Enter => {
                    self.step_list.key(k);
                    self.activated();
                }
                UiKey::PageUp => self.scroll = self.scroll.saturating_sub(1),
                UiKey::PageDown => self.scroll += 1,
                _ => {}
            }
            return Flow::Stay;
        }
        if self.filter_focus {
            match k {
                UiKey::Esc if self.active_list().pick.filter().is_empty() => self.filter_focus = false,
                other => {
                    self.active_list().key(other);
                    self.activated();
                }
            }
            return Flow::Stay;
        }
        match k {
            UiKey::Esc => {
                if self.only_flow.take().is_some() {
                    self.read_lists();
                } else {
                    return Flow::Back;
                }
            }
            UiKey::Left | UiKey::Right => {
                self.tabs.key(k);
                self.tab_changed();
            }
            UiKey::Up | UiKey::Down | UiKey::Enter => {
                self.active_list().key(k);
                self.activated();
            }
            UiKey::Char('r') => self.refresh(),
            UiKey::Char('e') if self.tabs.selected() == 0 => self.open_edit(),
            UiKey::Char('n') if self.tabs.selected() == 0 => self.open_new(),
            UiKey::Char('h') if self.tabs.selected() == 0 => self.action(A_HISTORY),
            UiKey::Char('/') => self.filter_focus = true,
            _ => {}
        }
        Flow::Stay
    }

    fn tab_changed(&mut self) {
        if self.tabs.take_changed().is_some() {
            self.filter_focus = false;
            // F-SDK-3021: the Runs and the Board tabs show the same runs in a different order, so the list is made again
            self.sync_lists();
        }
    }

    fn action(&mut self, a: u32) {
        if self.tabs.owns(a) {
            self.tabs.action(a);
            self.tab_changed();
            return;
        }
        if self.detail_tabs.owns(a) {
            self.detail_tabs.action(a);
            self.scroll = 0;
            return;
        }
        if matches!(self.screen, Screen::Run) {
            if self.run_graph.owns(a) {
                if let GraphEvent::Select(id) = self.run_graph.action(a) {
                    self.choose_step(id);
                }
                return;
            }
            if self.water.owns(a) {
                if let Some(id) = self.water.step_of(a).map(str::to_string) {
                    self.choose_step(id);
                }
                return;
            }
        }
        let list_a = match self.screen {
            Screen::Run | Screen::Edit | Screen::Manage | Screen::Assist => self.step_list.owns(a) && self.run_view == RunView::Steps,
            Screen::Home => (self.flow_list.owns(a) && self.tabs.selected() == 0) || (self.run_list.owns(a) && self.tabs.selected() >= 1),
        };
        if list_a {
            let base = match self.screen {
                Screen::Run | Screen::Edit | Screen::Manage | Screen::Assist => STEPS_BASE,
                Screen::Home if self.tabs.selected() == 0 => FLOWS_BASE,
                Screen::Home => RUNS_BASE,
            };
            if a == base {
                self.filter_focus = matches!(self.screen, Screen::Home);
            } else {
                self.active_list().action(a);
                self.activated();
            }
            return;
        }
        match a {
            A_BACK => self.back(),
            A_REFRESH => self.refresh(),
            A_RUN => self.start(false),
            A_RUN_DRAFT => self.start(true),
            A_EDIT => self.open_edit(),
            A_NEW => self.open_new(),
            A_IMPORT => self.open_import(),
            A_TEMPLATE => self.open_manage(Kind::Templates, None),
            A_SETTINGS => self.open_manage(Kind::Settings, None),
            A_UPDATES => match self.flow_choice() {
                Some(id) => {
                    let name = self.flows.iter().find(|f| f.id == id).map(|f| f.name.clone()).unwrap_or_else(|| id.clone());
                    self.open_manage(Kind::Updates(id, name), None);
                }
                None => self.fail("Choose a flow first."),
            },
            A_ASSIST => self.open_assist(),
            A_FIX_ASK => self.ask(Confirm::AskFix),
            A_FIX_OK => {
                if let Some(c) = self.fixes.first().map(|c| c.id.clone()) {
                    self.ask(Confirm::ApproveFix(c));
                }
            }
            A_FIX_NO => {
                if let Some(c) = self.fixes.first().map(|c| c.id.clone()) {
                    let run = self.run_id.clone();
                    match self.port.decide_fix(&run, &c, false) {
                        Ok(()) => {
                            self.error.clear();
                            self.read_run();
                        }
                        Err(e) => self.fail(e.sentence()),
                    }
                }
            }
            A_PICS => match self.step.clone() {
                Some(step) => {
                    let run = self.run_id.clone();
                    self.open_manage(Kind::Pictures(run, step), None);
                }
                None => self.fail("Choose a step first."),
            },
            A_NEXT => self.open_manage(Kind::Next, None),
            A_TABLE => self.open_manage(Kind::RunTable, None),
            A_QA => {
                let run = self.run_id.clone();
                self.open_manage(Kind::Report(run), None);
            }
            A_HOOKS => self.open_manage(Kind::Hooks, None),
            A_HISTORY | A_EXPORT => match self.flow_choice() {
                Some(id) => {
                    let name = self.flows.iter().find(|f| f.id == id).map(|f| f.name.clone()).unwrap_or_else(|| id.clone());
                    if a == A_HISTORY {
                        self.open_manage(Kind::History(id, name), None);
                    } else {
                        match self.port.export(&id) {
                            Ok(t) => self.open_manage(Kind::Export(name), Some(&t)),
                            Err(e) => self.fail(e.sentence()),
                        }
                    }
                }
                None => self.fail("Choose a flow first."),
            },
            A_DELETE => match self.flow_choice() {
                Some(id) => self.ask(Confirm::Delete(id)),
                None => self.fail("Choose a flow first."),
            },
            A_VIEW_GRAPH => self.set_run_view(RunView::Graph),
            A_VIEW_TIMING => self.set_run_view(RunView::Timing),
            A_VIEW_STEPS => self.set_run_view(RunView::Steps),
            A_ALL_RUNS => {
                self.only_flow = None;
                self.read_lists();
            }
            A_BOARD_FLOW => self.next_board_flow(),
            other => self.run_action(other),
        }
    }
}

/// Wrap `text` into at most `max` rows; a cut last row ends in an ellipsis.
pub(crate) fn block(c: &mut dyn Canvas, size: f32, text: &str, width: f32, max: usize) -> Vec<String> {
    let mut rows = wrap(c, size, TextStyle::Regular, text, width);
    if rows.len() > max {
        rows.truncate(max);
        if let Some(last) = rows.last_mut() {
            *last = fit(c, size, &format!("{last}…"), TextStyle::Regular, width);
        }
    }
    rows
}

/// One button of a bar: the words, the action, whether it is the main one or a danger, and how much it matters (the least needed go first).
pub(crate) struct Btn {
    pub label: String,
    pub action: u32,
    pub primary: bool,
    pub danger: bool,
    pub rank: u8,
}

pub(crate) fn btn(label: &str, action: u32, rank: u8) -> Btn {
    Btn { label: label.to_string(), action, primary: false, danger: false, rank }
}

/// The height the bar takes at this width (rows of control height with the gap between), without drawing it.
fn bar_height(c: &mut dyn Canvas, m: &Metrics, width: f32, items: &[&Btn]) -> f32 {
    let (h, gap) = (m.control_h().max(m.min_target()), m.gap(Space::Xs));
    let (mut x, mut rows) = (0.0f32, 0usize);
    for b in items {
        let w = widgets::button_width(c, m, &b.label).min(width);
        if rows == 0 || (x > 0.0 && x + w > width + 0.5) {
            rows += 1;
            x = 0.0;
        }
        x += w + gap;
    }
    if rows == 0 {
        0.0
    } else {
        rows as f32 * h + (rows - 1) as f32 * gap
    }
}

/// Keep the buttons that fit in `room`, dropping the least needed first; draws them when `draw`. Returns the bottom of the bar.
#[allow(clippy::too_many_arguments)]
pub(crate) fn bar(c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, width: f32, room: f32, all: &[Btn], draw: bool) -> f32 {
    let mut keep: Vec<&Btn> = all.iter().collect();
    while keep.len() > 1 && bar_height(c, m, width, &keep) > room {
        let worst = keep.iter().map(|b| b.rank).max().unwrap_or(0);
        if let Some(i) = keep.iter().rposition(|b| b.rank == worst) {
            keep.remove(i);
        }
    }
    if draw {
        let specs: Vec<ButtonSpec> = keep
            .iter()
            .map(|b| {
                let mut s = ButtonSpec::new(&b.label, b.action, b.primary);
                s.danger = b.danger;
                s
            })
            .collect();
        widgets::button_flow(c, th, m, Rect::new(x, y, width, room.max(0.0)), &specs).bottom
    } else {
        y + bar_height(c, m, width, &keep)
    }
}

fn status_tone(s: RunStatus) -> Tone {
    match s {
        RunStatus::Succeeded => Tone::Ok,
        RunStatus::Failed => Tone::Err,
        RunStatus::Blocked | RunStatus::Retrying | RunStatus::Healing => Tone::Warn,
        RunStatus::Running => Tone::Accent,
        RunStatus::Scheduled | RunStatus::Queued | RunStatus::Cancelled => Tone::Neutral,
    }
}

impl FlowsApp {
    fn banner(&self) -> (String, bool) {
        let Some(p) = &self.page else { return (String::new(), false) };
        let bad = p.status == RunStatus::Failed;
        let text = match p.status {
            RunStatus::Succeeded => format!("Succeeded: {}. The result is in each step's Output tab.", p.progress),
            RunStatus::Failed => format!("Failed: {}. {}", if p.error.is_empty() { "the run failed" } else { &p.error }, p.progress),
            RunStatus::Cancelled => "Stopped before it finished.".to_string(),
            RunStatus::Blocked => format!("Waiting for you. {}", p.blocked),
            RunStatus::Scheduled => "Scheduled. It starts by itself at its time.".to_string(),
            other => format!("{}: {}. Choose a step to look at it.", other.label(), p.progress),
        };
        (text, bad)
    }

    /// The buttons of the screen, each with how much it matters.
    fn buttons(&self) -> Vec<Btn> {
        let mut v = Vec::new();
        match self.screen {
            Screen::Home => {
                v.push(btn("Refresh", A_REFRESH, 9));
                if self.tabs.selected() == 0 {
                    v.insert(0, Btn { primary: true, ..btn("Run", A_RUN, 1) });
                    v.insert(1, btn("Run draft", A_RUN_DRAFT, 2));
                    v.insert(2, btn("Edit", A_EDIT, 3));
                    v.push(btn("New flow", A_NEW, 4));
                    v.push(btn("Templates", A_TEMPLATE, 6));
                    v.push(btn("Import", A_IMPORT, 7));
                    v.push(btn("History", A_HISTORY, 5));
                    v.push(btn("Export", A_EXPORT, 7));
                    v.push(btn("Webhooks", A_HOOKS, 8));
                    v.push(btn("Settings", A_SETTINGS, 9));
                    v.push(btn("Step updates", A_UPDATES, 8));
                    if self.chat.is_some() {
                        v.push(btn("Assistant", A_ASSIST, 6));
                    }
                    v.push(Btn { danger: true, ..btn("Delete flow", A_DELETE, 8) });
                } else if self.tabs.selected() == 2 {
                    // F-SDK-3021: the Board's flow filter is one button that goes round (all, each flow)
                    v.insert(0, btn(&self.board_flow_label(), A_BOARD_FLOW, 2));
                    v.push(btn("Next runs", A_NEXT, 4));
                } else if self.only_flow.is_some() {
                    v.insert(0, btn("All runs", A_ALL_RUNS, 3));
                    v.push(btn("Table", A_TABLE, 4));
                } else {
                    v.push(btn("Table", A_TABLE, 4));
                }
            }
            Screen::Edit | Screen::Manage | Screen::Assist => {}
            Screen::Run => {
                v.push(btn("Back", A_BACK, 0));
                if self.run_view != RunView::Graph {
                    v.push(btn("Graph", A_VIEW_GRAPH, 6));
                }
                if self.run_view != RunView::Timing {
                    v.push(btn("Timing", A_VIEW_TIMING, 7));
                }
                if self.run_view != RunView::Steps {
                    v.push(btn("Steps", A_VIEW_STEPS, 6));
                }
                if self.can_decide() {
                    v.push(Btn { primary: true, ..btn("Approve", A_APPROVE, 1) });
                    v.push(btn("Reject", A_REJECT, 1));
                }
                if self.can_stop() {
                    v.push(Btn { danger: true, ..btn("Stop run", A_STOP, 2) });
                }
                if self.page.as_ref().is_some_and(|p| p.status.is_terminal()) {
                    v.push(Btn { primary: true, ..btn("Run again", A_AGAIN, 2) });
                }
                if self.can_retry() {
                    v.push(btn("Retry", A_RETRY, 3));
                }
                // F-SDK-3024 and F-SDK-3025
                if self.chat.is_some() && self.page.as_ref().is_some_and(|p| p.status == RunStatus::Failed) {
                    v.push(btn("Ask the assistant to fix it", A_FIX_ASK, 3));
                }
                if !self.fixes.is_empty() {
                    v.push(Btn { primary: true, ..btn("Approve the fix", A_FIX_OK, 2) });
                    v.push(btn("Reject the fix", A_FIX_NO, 3));
                }
                if self.step.is_some() {
                    v.push(btn("Pictures", A_PICS, 8));
                }
                v.push(btn("QA report", A_QA, 8));
                if self.can_skip() {
                    v.push(btn("Skip", A_SKIP, 4));
                }
                if self.can_rerun() {
                    v.push(btn("Run from here", A_RERUN, 5));
                }
                v.push(btn("Refresh", A_REFRESH, 9));
            }
        }
        v
    }

    /// The lines of the chosen tab.
    fn lines(&self) -> &[String] {
        match self.detail_tabs.selected() {
            0 => &self.detail.output,
            1 => &self.detail.input,
            2 => &self.detail.log,
            _ => &self.detail.attempts,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_lines(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, step_title: &str) {
        let body = m.size(TypeRole::Body);
        let cap = m.size(TypeRole::Caption);
        let row_h = body * ROW_EM;
        let mut y = area.y;
        let need = self.detail_tabs.height(c, m, area.w) + m.gap(Space::Sm) + cap * ROW_EM + m.gap(Space::Xs) + row_h;
        if area.h < need {
            return;
        }
        let used = self.detail_tabs.draw(c, th, m, area);
        y += used + m.gap(Space::Sm);
        let head = fit(c, cap, step_title, TextStyle::Bold, area.w);
        c.text(area.x, y, cap, th.muted, &head, TextStyle::Bold);
        y += cap * ROW_EM + m.gap(Space::Xs);
        // F-SDK-9601: the live picture of the run's browser session above the lines, in proportion, at most LIVE_SHARE of the room and LIVE_MAX_H high
        if let Some(p) = &self.live {
            let side = ((area.bottom() - y) * LIVE_SHARE).min(m.font(LIVE_MAX_H));
            if side >= m.min_target() && p.image.width > 0 && p.image.height > 0 {
                let cap_t = fit(c, cap, &format!("Browser session \u{b7} live \u{b7} {}", p.label), TextStyle::Bold, area.w);
                c.text(area.x, y, cap, th.text, &cap_t, TextStyle::Bold);
                y += cap * ROW_EM + m.gap(Space::Xs);
                let ratio = p.image.width as f32 / p.image.height as f32;
                let (iw, ih) = if side * ratio <= area.w { (side * ratio, side) } else { (area.w, area.w / ratio) };
                c.image(Rect::new(area.x, y, iw, ih), &p.image);
                y += ih + m.gap(Space::Sm);
            }
        }
        let room = (area.bottom() - y).max(0.0);
        let lines_area = Rect::new(area.x, y, area.w, room);
        if room < row_h {
            return;
        }
        self.route.region(REGION_LINES, lines_area);
        let mut rows: Vec<(String, bool)> = Vec::new();
        for l in self.lines() {
            let parts = wrap(c, body, TextStyle::Regular, l, area.w);
            let n = parts.len();
            rows.extend(parts.into_iter().enumerate().map(|(j, p)| (p, j + 1 == n)));
        }
        if rows.is_empty() {
            c.text(area.x, y, body, th.muted, "Nothing recorded yet.", TextStyle::Regular);
            return;
        }
        let fitting = ((room / row_h).floor() as usize).max(1);
        let first = self.scroll.min(rows.len().saturating_sub(fitting));
        self.scroll = first;
        let mut ly = y;
        for (text, _) in rows.iter().skip(first) {
            if ly + row_h > y + room {
                break;
            }
            c.text(area.x, ly, body, th.text, text, TextStyle::Regular);
            let name = if text.trim().is_empty() { "blank line".to_string() } else { text.clone() };
            c.hit(Rect::new(area.x, ly, area.w, row_h), Hit::new(0, name, Role::Text));
            ly += row_h;
        }
    }
}

/// The tools of the app for the person's assistant, for the run page's three changes the agent's flow tools do not have: retry a step, skip a step and run
/// again from a step. Each one asks every time (the asking card of the tool takes the place of the screen's question) and calls the port function its button
/// calls; the port's own refusal is the answer in words.
pub fn tool_specs() -> Vec<ToolSpec> {
    let step = r#"{"type":"object","properties":{"run":{"type":"string","description":"the run's id"},"step":{"type":"string","description":"the step's id"}},"required":["run","step"]}"#;
    vec![
        ToolSpec::new("flows_step_retry", "Retry a step of a run that failed or was interrupted", step, true),
        ToolSpec::new("flows_step_skip", "Skip a step of a run that failed, was interrupted or waits for the person; the run goes on without it", step, true),
        ToolSpec::new("flows_step_rerun_from", "Run a run again from one of its steps: that step and every step after it run again", step, true),
    ]
}

impl FlowsApp {
    /// Run one of the app's tools (what the person's assistant asked); the answer is a sentence.
    pub fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        if !matches!(tool, "flows_step_retry" | "flows_step_skip" | "flows_step_rerun_from") {
            return self.run_flow_tool(tool, args_json);
        }
        let args = Args::parse(args_json)?;
        let run = args.str("run").map(str::trim).filter(|s| !s.is_empty()).ok_or("the run's id is needed")?.to_string();
        let step = args.str("step").map(str::trim).filter(|s| !s.is_empty()).ok_or("the step's id is needed")?.to_string();
        let (res, what) = match tool {
            "flows_step_retry" => (self.port.retry(&run, &step), "is retried"),
            "flows_step_skip" => (self.port.skip(&run, &step), "is skipped"),
            _ => (self.port.rerun_from(&run, &step), "and the steps after it run again"),
        };
        res.map_err(|e| e.sentence().to_string())?;
        if self.run_id == run && matches!(self.screen, Screen::Run) {
            self.read_run();
        }
        Ok(format!("Step {step} of run {run} {what}."))
    }
}

impl UiApp for FlowsApp {
    fn tool_specs(&self) -> Vec<iyakki_ui_sdk::assistant::ToolSpec> {
        let mut v = tool_specs();
        v.extend(tools::tool_specs());
        v
    }
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        FlowsApp::run_tool(self, tool, args_json)
    }
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Flows".into()
    }

    fn hint(&self) -> String {
        HINT.into()
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    /// F-SDK-7495: F6 and Ctrl+Tab walk the buttons (the plain Tab belongs to the field or the page here).
    fn wants_walk_keys(&self) -> bool {
        true
    }

    fn wants_keyboard(&self) -> bool {
        (self.filter_focus && matches!(self.screen, Screen::Home)) || (matches!(self.screen, Screen::Assist) && self.chat.as_ref().is_some_and(ChatView::wants_keyboard)) || self.form.is_some() || self.editor.as_ref().is_some_and(|e| e.in_form() && matches!(self.screen, Screen::Edit))
    }

    fn wants_hover(&self) -> bool {
        matches!(self.screen, Screen::Run | Screen::Edit | Screen::Manage | Screen::Assist)
    }

    /// The graph (the editor's, a run's) takes drags and pinches of a finger; any other screen does not.
    fn wants_touch(&self) -> bool {
        (matches!(self.screen, Screen::Edit) && self.editor.as_ref().is_some_and(Editor::graph_mode)) || (matches!(self.screen, Screen::Run) && self.run_view == RunView::Graph)
    }

    /// KI-41400: and the mouse's drags of the same graph (pan, move a box, join by the handle), as the same gestures.
    fn wants_mouse_drag(&self) -> bool {
        self.wants_touch()
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.now = cx.now_ms;
        self.route.track(ev, cx.hover.at);
        if self.form.is_some() {
            self.home_form_event(ev);
            return Flow::Stay;
        }
        if matches!(self.screen, Screen::Assist) {
            self.assist_event(ev);
            return Flow::Stay;
        }
        if matches!(self.screen, Screen::Manage) {
            if let Some(mg) = self.manage.as_mut() {
                match mg.event(ev, cx, &mut *self.port) {
                    MOut::Stay => {}
                    MOut::Leave => self.leave_manage(),
                    MOut::Made(id) => self.made(&id, &format!("Made {id} from the template. Its schedule is off until you turn it on.")),
                }
            }
            return Flow::Stay;
        }
        if matches!(self.screen, Screen::Edit) {
            if let Some(ed) = self.editor.as_mut() {
                match ed.event(ev, cx, &mut *self.port) {
                    Out::Leave => self.leave_edit(),
                    // F-SDK-1544: the history of the flow being edited; Back from it returns to the editor
                    Out::History => {
                        let flow = ed.draft().id.clone();
                        let name = self.flows.iter().find(|f| f.id == flow).map(|f| f.name.clone()).unwrap_or_else(|| flow.clone());
                        self.leave_edit();
                        self.open_manage(Kind::History(flow.clone(), name), None);
                        self.manage_from_edit = Some(flow);
                    }
                    Out::Stay => {}
                }
            }
            return Flow::Stay;
        }
        if self.dialog.is_some() {
            self.dialog_event(ev);
            return Flow::Stay;
        }
        match ev {
            UiEvent::Tick => {
                self.run_graph.tick(self.now);
                if self.now >= self.due {
                    self.refresh();
                }
            }
            UiEvent::Key(k) => return self.key(*k),
            UiEvent::Action(a) => self.action(*a),
            UiEvent::Wheel(n) => match self.route.wheel_target() {
                Some(REGION_LINES) => self.scroll = if *n >= 0 { self.scroll.saturating_sub(*n as usize) } else { self.scroll + n.unsigned_abs() as usize },
                _ if matches!(self.screen, Screen::Run) && self.run_view == RunView::Graph => self.run_graph.wheel(*n),
                _ if matches!(self.screen, Screen::Run) && self.run_view == RunView::Timing => self.water.wheel(*n),
                _ => self.active_list().wheel(*n),
            },
            UiEvent::Gesture(g) if matches!(self.screen, Screen::Run) && self.run_view == RunView::Graph => {
                if let GraphEvent::Select(id) = self.run_graph.gesture(*g) {
                    self.choose_step(id);
                }
            }
            UiEvent::Text(t) => {
                if self.filter_focus && matches!(self.screen, Screen::Home) {
                    self.active_list().text(t);
                }
            }
            _ => {}
        }
        Flow::Stay
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = cx.colors_with_accent(ACCENT);
        let m = cx.metrics();
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        if let Some((form, _)) = &self.form {
            form.run(cx.now_ms);
            form.draw(c, &th, &cx.metrics(), Rect::new(0.0, 0.0, w, h));
            return;
        }
        if matches!(self.screen, Screen::Manage) {
            if let Some(mg) = self.manage.as_mut() {
                mg.now_ms = cx.now_ms;
                mg.view(c, &th, &cx.metrics(), w, h);
            }
            return;
        }
        if matches!(self.screen, Screen::Assist) {
            self.assist_view(c, &th, &cx.metrics(), w, h);
            return;
        }
        if matches!(self.screen, Screen::Edit) {
            if let Some(ed) = self.editor.as_mut() {
                let m = cx.metrics();
                ed.view(c, cx, &th, &m, w, h);
            }
            return;
        }
        self.route.begin_frame();
        let g = m.gutter();
        let (x, width) = (g, (w - 2.0 * g).max(0.0));
        let gap = m.gap(Space::Md);
        let body = m.size(TypeRole::Body);
        let cap = m.size(TypeRole::Caption);
        let row_h = body * ROW_EM;
        let mut y = gap;

        // the title: FLOWS, or the open run with its flow and its status
        let tsize = m.size(TypeRole::Large);
        match (&self.screen, &self.page) {
            (Screen::Run, Some(p)) => {
                let head = fit(c, tsize, &format!("{} · {}", p.flow_name, p.id), TextStyle::Bold, width);
                c.text(x, y, tsize, th.text, &head, TextStyle::Bold);
                y += tsize * ROW_EM + m.gap(Space::Xs);
                let b = badge(c, &th, &m, (x, y), width, p.status.label(), status_tone(p.status));
                let line = format!("v{} · {} · {}", p.version, p.trigger, p.timing);
                let t = fit(c, cap, &line, TextStyle::Regular, (width - b.w - gap).max(0.0));
                c.text(x + b.w + gap, y + (b.h - cap * ROW_EM) / 2.0, cap, th.muted, &t, TextStyle::Regular);
                y += b.h + gap;
            }
            (Screen::Run, None) => {
                let head = fit(c, tsize, &self.run_id, TextStyle::Bold, width);
                c.text(x, y, tsize, th.text, &head, TextStyle::Bold);
                y += tsize * ROW_EM + gap;
            }
            (Screen::Home | Screen::Edit | Screen::Manage | Screen::Assist, _) => {
                let t = fit(c, tsize, "FLOWS", TextStyle::Bold, width);
                c.text(x, y, tsize, th.text, &t, TextStyle::Bold);
                y += tsize * ROW_EM + gap;
                y += self.tabs.draw(c, &th, &m, Rect::new(x, y, width, h)) + gap;
            }
        }

        // the buttons, the error and the banner
        let buttons = self.buttons();
        let room = (h * BUTTON_SHARE).max(m.min_target());
        let bottom = bar(c, &th, &m, x, y, width, room, &buttons, true);
        y = bottom + gap;
        if !self.error.is_empty() {
            for r in block(c, cap, &self.error, width, ERROR_ROWS) {
                c.text(x, y, cap, th.err, &r, TextStyle::Regular);
                y += cap * ROW_EM;
            }
        }
        if self.error.is_empty() && !self.notice.is_empty() && matches!(self.screen, Screen::Home | Screen::Run) {
            let t = fit(c, cap, &self.notice, TextStyle::Regular, width);
            c.text(x, y, cap, th.ok, &t, TextStyle::Regular);
            y += cap * ROW_EM;
        }
        if matches!(self.screen, Screen::Run) {
            let (text, bad) = self.banner();
            if !text.is_empty() {
                for r in block(c, body, &text, width, BANNER_ROWS) {
                    c.text(x, y, body, if bad { th.err } else { th.muted }, &r, TextStyle::Regular);
                    y += row_h;
                }
                y += m.gap(Space::Xs);
            }
            // F-SDK-3024: the failure card: which step failed, and each fix the assistant proposed
            if let Some(p) = self.page.as_ref().filter(|p| p.status == RunStatus::Failed) {
                let at = p.steps.iter().find(|s| s.state == StepState::Failed).map(|s| s.title.clone()).unwrap_or_else(|| "the run".into());
                let t = fit(c, body, &format!("Failed at {at}"), TextStyle::Bold, width);
                c.text(x, y, body, th.err, &t, TextStyle::Bold);
                y += row_h;
                for f in self.fixes.iter().take(MAX_CARDS) {
                    for r in block(c, cap, &format!("Proposed fix: {} {}", f.diagnosis, f.proposal), width, ERROR_ROWS) {
                        c.text(x, y, cap, th.text, &r, TextStyle::Regular);
                        y += cap * ROW_EM;
                    }
                }
                y += m.gap(Space::Xs);
            }
        }

        // the content
        let avail = (h - y - g).max(0.0);
        let min_list = m.control_h().max(m.min_target()) * LIST_TARGETS + 2.0 * m.gap(Space::Md) + cap;
        match self.screen {
            Screen::Home => {
                let flows_tab = self.tabs.selected() == 0;
                let empty = if flows_tab { self.flows.is_empty() } else { self.runs.is_empty() };
                if empty {
                    if self.error.is_empty() {
                        let t = if flows_tab { "No flows yet." } else { "No runs yet." };
                        c.text(x, y, body, th.muted, t, TextStyle::Regular);
                    }
                } else if avail >= min_list {
                    let area = Rect::new(x, y, width, avail);
                    self.route.region(REGION_LIST, area);
                    let focus = self.filter_focus;
                    let list = if flows_tab { &mut self.flow_list } else { &mut self.run_list };
                    list.pick.filter_ring = focus;
                    list.draw(c, &th, &m, area);
                }
            }
            Screen::Edit | Screen::Manage | Screen::Assist => {}
            Screen::Run => {
                let Some(page) = self.page.clone() else { return self.finish(c, &th, &m, w, h) };
                let title = match &self.step {
                    Some(s) => {
                        let st = page.steps.iter().find(|x| &x.id == s);
                        format!("{} · {}", st.map(|x| x.title.as_str()).unwrap_or(s), st.map(|x| x.state.label()).unwrap_or(""))
                    }
                    None => "Whole run (choose a step)".to_string(),
                };
                let stacked = cx.size_class() == SizeClass::Compact;
                if stacked {
                    let list_h = (avail * STEPS_STACK_SHARE).max(min_list).min(avail);
                    let list_area = Rect::new(x, y, width, list_h);
                    self.route.region(REGION_LIST, list_area);
                    if avail >= min_list {
                        self.draw_steps(c, &th, &m, list_area);
                    }
                    let rest = avail - list_h - gap;
                    if rest >= row_h * LINES_ROWS {
                        self.draw_lines(c, &th, &m, Rect::new(x, y + list_h + gap, width, rest), &title);
                    }
                } else {
                    let list_w = width * STEPS_SHARE;
                    let list_area = Rect::new(x, y, list_w, avail);
                    self.route.region(REGION_LIST, list_area);
                    if avail >= min_list {
                        self.draw_steps(c, &th, &m, list_area);
                    }
                    let dx = x + list_w + gap;
                    self.draw_lines(c, &th, &m, Rect::new(dx, y, (x + width - dx).max(0.0), avail), &title);
                }
            }
        }
        self.finish(c, &th, &m, w, h);
    }
}

impl FlowsApp {
    /// F-SDK-3024: the keys, the text, the taps and the wheel of the assistant page. Esc leaves unless the input has the keys (then the chat view takes it first).
    fn assist_event(&mut self, ev: &UiEvent) {
        let Some(c) = self.chat.as_mut() else {
            self.screen = Screen::Home;
            return;
        };
        match ev {
            UiEvent::Tick => {
                c.tick();
            }
            UiEvent::Key(k) if c.focused || c.pending_approval().is_some() => {
                c.key(*k);
            }
            UiEvent::Key(UiKey::Esc) => self.leave_assist(),
            UiEvent::Text(t) => {
                c.text(t);
            }
            UiEvent::Action(A_BACK) => self.leave_assist(),
            UiEvent::Action(a) if c.owns(*a) => {
                c.action(*a);
            }
            UiEvent::Wheel(n) => {
                c.wheel(*n);
            }
            _ => {}
        }
    }

    fn leave_assist(&mut self) {
        self.screen = Screen::Home;
        self.refresh();
    }

    /// F-SDK-3024: the page: its title, a Back button and the chat view under them.
    fn assist_view(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32, h: f32) {
        let g = m.gutter();
        let (x, width) = (g, (w - 2.0 * g).max(0.0));
        let gap = m.gap(Space::Md);
        let tsize = m.size(TypeRole::Large);
        let mut y = gap;
        let t = fit(c, tsize, &format!("Assistant · {}", self.assist_flow), TextStyle::Bold, width);
        c.text(x, y, tsize, th.text, &t, TextStyle::Bold);
        y += tsize * ROW_EM + gap;
        y = bar(c, th, m, x, y, width, (h * BUTTON_SHARE).max(m.min_target()), &[btn("Back", A_BACK, 0)], true) + gap;
        let area = Rect::new(x, y, width, (h - y - g).max(0.0));
        self.route.region(REGION_LIST, area);
        if let Some(chat) = self.chat.as_mut() {
            chat.draw(c, th, m, area);
        }
    }

    /// The confirmation, over everything.
    fn finish(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32, h: f32) {
        if let Some((d, _)) = &self.dialog {
            d.run(self.now);
            d.draw(c, th, m, Rect::new(0.0, 0.0, w, h));
        }
        if let Some(d) = &self.fading {
            d.run(self.now);
            if d.is_closed(m) {
                self.fading = None;
            } else {
                d.draw_closing(c, th, m, Rect::new(0.0, 0.0, w, h));
            }
        }
    }
}

#[cfg(test)]
mod editor_tests;
#[cfg(test)]
mod slice_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod board_tests;
#[cfg(test)]
mod board_more_tests;
#[cfg(test)]
mod palette_tests;
#[cfg(test)]
mod settings_edit_tests;
#[cfg(test)]
mod nested_edit_tests;
#[cfg(test)]
mod meta_edit_tests;
#[cfg(test)]
mod live_tests;
#[cfg(test)]
mod tools_more_tests;
