//! The full RUNS screen on the UI SDK (owner decision 2026-11-26: every app uses the SDK; moved from the native tile `iyakki-tile-runlog`): what the
//! person's agents did, one run at a time, step by step (what the model asked for, what the person approved or denied, what each tool returned), with
//! the check of the record against its hash chain, delete (it asks first), the link to the task and the row on the board, Copy transcript, and the
//! detached jobs (progress, last line, a log you can follow, Stop and Dismiss).
//!
//! Written only against `iyakki-ui-sdk`: everything comes through a [`RunLogPort`] (the shell's over the person's run store, jobs, audit log and copy
//! slot; [`MemRunLog`] in tests and in the browser preview). The runs and the jobs are each a `ListView` with the cursor as the chosen row.
//!
//! * Runs: Up and Down choose a run (it opens at once), `/` or a tap on Search puts the keys in the search filter (a printable key is only a filter key
//!   after that; Esc clears the filter, then gives the keys back), Left and Right (a page) and the wheel scroll the record, `r` reads again, `f` cycles the
//!   filter by agent or task, `g` and `b` show the run's task or row in the IDE, `c` copies the transcript, `d` asks to delete (`y` or the Delete button
//!   deletes, anything else cancels), `j` shows the jobs, Esc leaves.
//! * Jobs: Up and Down choose a job, Log opens its log (Esc closes it; Left, Right and the wheel scroll it), Stop and Dismiss are buttons
//!   only (a stop is the person's own tap), `j` goes back to the runs, Esc leaves.
//!
//! The older tile (`crates/iyakki-tile-runlog`) stays until the parity list in docs/development/SDK-MIGRATION-RUNLOG-NOTES.md is closed.

use std::collections::BTreeSet;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::ctxmenu::{ContextMenu, MenuEvent, MenuItem};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey, SECONDARY};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::look::Motion;
use iyakki_ui_sdk::selecttext::{SelEvent, SelectableText};
use iyakki_ui_sdk::listview::{card_pitch, Item, ListStyle, ListView, Select};
pub use iyakki_ui_sdk::runlog::MemRunLog;
use iyakki_ui_sdk::runlog::{fmt_duration, fmt_time, one_line, timeline, transcript, Integrity, Job, JobState, LineKind, RunLog, RunLogPort, RunMeta, LOG_BYTES, QUIET_AFTER_SECS};
use iyakki_ui_sdk::size::{Metrics, SizeClass, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::{Radius, Space};
use iyakki_ui_sdk::widgets;

/// The app id of this screen (the shell's own id for RUNS is `runs`; this crate's manifest and host use `runlog`).
pub const ID: &str = "runlog";

#[cfg(feature = "tile")]
pub mod core_port;
#[cfg(all(target_arch = "wasm32", feature = "tile"))]
mod guest;

/// `tile.wasm`: the wasm32 build of this app (`cargo build --release --lib --target wasm32-unknown-unknown -p iyakki-app-runlog --features tile`, recorded in
/// `tile.wasm.sha256`), the module the browser host serves as the full RUNS tile (F-SDK-329). `tests/wasm32_guest.rs` builds it again and checks it behaves.
#[cfg(not(target_arch = "wasm32"))]
pub const TILE_WASM: &[u8] = include_bytes!("../tile.wasm");

/// The capabilities the tile asks for (the same as `tile_caps` in `app.toml`): the browser tile host serves the `runlog` domain (`tilerunlog.rs`), the person's copy slot (`clipboard`) and the dock.
pub const TILE_CAPS: [&str; 3] = ["runlog", "clipboard", "dock"];

/// The colour of the RUNS tile (the older tile's own amber; the Look may move it for contrast).
pub const ACCENT: [u8; 4] = iyakki_ui_sdk::themecolours::RUNLOG;

/// One line of key help for the header (the older tile's words for the runs; the jobs have their own).
pub const HINT: &str = "click a run · c copy transcript · d delete · f filter by agent or task · g task · b row · Left/Right scroll · / search · j detached jobs";
/// The hint while the jobs are shown.
pub const HINT_JOBS: &str = "choose a job · Log opens its log · Esc closes the log · wheel and Left/Right scroll it · j back to the runs";
/// The hint while a delete is being asked.
pub const HINT_CONFIRM: &str = "y delete · Esc cancel";

/// The lines of the help popup.
pub const HELP: [&str; 8] = [
    "Up, Down · choose a run; it opens at once. Left, Right and the wheel scroll the record.",
    "/ · type in the search of the list (or tap Search); Esc clears it and gives the keys back.",
    "r · read the list again. f · filter by agent or task (each press goes to the next, then back to all).",
    "g · show the run's task in the IDE. b · show its row on the board.",
    "c · copy the transcript. d · delete the run: y deletes, anything else cancels (or tap Delete or Cancel).",
    "j · switch between the runs and the detached jobs.",
    "Jobs: Up, Down choose, Log opens the log, Stop and Dismiss are buttons only so every stop is your own tap.",
    "Esc · close the job log, then back, then out of the app.",
];

const A_TAB_RUNS: u32 = 1;
const A_TAB_JOBS: u32 = 2;
const A_REFRESH: u32 = 3;
const A_FILTER: u32 = 4;
const A_SHOW_TASK: u32 = 5;
const A_SHOW_ROW: u32 = 6;
const A_COPY: u32 = 7;
const A_DELETE: u32 = 8;
const A_YES: u32 = 9;
const A_NO: u32 = 10;
const A_LOG: u32 = 11;
const A_ACT: u32 = 12;
const A_FOLLOW: u32 = 13;
const A_CLOSE_LOG: u32 = 14;
const A_COPY_LOG: u32 = 15;
const A_UP: u32 = 16;
const A_DOWN: u32 = 17;
const A_LIST: u32 = 18;
/// The runs list owns this many action numbers from here (`ListView::ACTIONS`), the jobs list from its own base.
const RUNS_BASE: u32 = 100;
const JOBS_BASE: u32 = 400;
/// F-SDK-7908: the right-click menu owns this many action numbers from here (`ContextMenu::ACTIONS`).
const MENU_BASE: u32 = 600;

/// A line of text is this many text heights high.
const ROW_EM: f32 = 1.4;
/// A button is this many label heights high (at least the smallest target for the pointer in use).
const BUTTON_EM: f32 = 2.1;
/// The list needs room for the search field, one row and the count line, in smallest targets.
const LIST_TARGETS: f32 = 3.0;
/// The share of the width the list of runs takes (at most `LIST_EM` text heights), and of the jobs list.
const LIST_SHARE: f32 = 0.34;
const JOBS_SHARE: f32 = 0.4;
const LIST_EM: f32 = 28.0;
/// The jobs list is a little wider than the runs list: a row holds its label, its state and two buttons.
const JOBS_EM: f32 = 40.0;
/// The share of the height a list takes when the panes are stacked.
const STACK_SHARE: f32 = 0.4;
/// A page of the record or of a log for PageUp and PageDown, and a turn of the wheel, in rows.
const PAGE_ROWS: usize = 12;
const WHEEL_ROWS: usize = 3;
/// F-SDK-7908: a drag held at an edge of the text scrolls a line every this many ticks.
const EDGE_EVERY: u32 = 2;
/// How often the jobs are read again, in milliseconds of the host's clock: with something to show, and with nothing.
const JOBS_BUSY_MS: u64 = 1000;
const JOBS_IDLE_MS: u64 = 3000;
/// A percentage is out of this many.
const PERCENT: f32 = 100.0;
/// The fraction of a bar a still segment (no percentage) fills.
const SEGMENT: f32 = 0.3;
/// The sliding bar: half a period is the way across the track (in milliseconds).
const BAR_HALF_MS: u64 = 800;
const BAR_PERIOD_MS: u64 = BAR_HALF_MS * 2;
/// The prompt of a run in the list is cut to this many characters.
const PROMPT_CHARS: usize = 80;
/// Rows of the status line, of the banner and of the meta line.
const STATUS_ROWS: usize = 2;
const BANNER_ROWS: usize = 2;
const META_ROWS: usize = 2;

/// What is shown: the recorded runs, or the detached jobs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Runs,
    Jobs,
}

/// The open log of one job: its tail as lines, scrolled up from the end (0 follows the end).
struct OpenLog {
    id: String,
    label: String,
    state: JobState,
    lines: Vec<String>,
    seen_len: u64,
    scroll: usize,
}

pub struct RunLogApp {
    /// Pointer selection of the record and of the job log (F-SDK-326): a drag, Ctrl+A, Ctrl+C (the copy slot, through the port).
    sel: SelectableText,
    log_sel: SelectableText,
    /// F-SDK-7908: the ticks a drag has been held at an edge (scrolls every `EDGE_EVERY`).
    edge_ticks: u32,
    /// F-SDK-7908: the menu a right click over the record or the open log opens (Copy, Select all). To remove: this field and the code marked F-SDK-7908.
    menu: ContextMenu,
    /// A deferred app has not asked the port for the runs yet (the first heartbeat does).
    lazy: bool,
    port: Box<dyn RunLogPort>,
    mode: Mode,
    // ---- the runs
    all: Vec<RunMeta>,
    runs: Vec<RunMeta>,
    list: ListView,
    /// Only the runs whose agent (`Agent 2`) or task id is this (the Filter button cycles).
    filter: Option<String>,
    detail: Option<(RunLog, Integrity)>,
    lines: Vec<(String, LineKind)>,
    meta: Option<RunMeta>,
    scroll: usize,
    page: usize,
    confirm: bool,
    status: Option<(String, bool)>,
    request: Option<(String, String)>,
    /// The keys go to the search of the runs list.
    filter_focus: bool,
    /// On a pane too short for both, the record is shown instead of the list (a tap or Enter on a row, Back to list).
    detail_focus: bool,
    /// The last frame drew the record alone (the pane was too short for both): the record offers a way back to the list.
    single: bool,
    // ---- the jobs
    jobs: Vec<Job>,
    jlist: ListView,
    open_log: Option<OpenLog>,
    stopping: BTreeSet<String>,
    /// The host's clock at the last event, when the jobs are read again, and the port's wall clock at the last read.
    now: u64,
    jobs_due: Option<u64>,
    wall: u64,
}

fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

impl RunLogApp {
    /// The app over a port; it reads the runs at once and opens the first.
    pub fn new(port: Box<dyn RunLogPort>) -> RunLogApp {
        let mut app = RunLogApp::deferred(port);
        app.lazy = false;
        app.reload();
        app
    }

    /// The app over a port that is not asked yet: the first heartbeat reads the runs. A WASM tile starts like this, because its door to the core opens with
    /// the first event, not while the module is being made.
    pub fn deferred(port: Box<dyn RunLogPort>) -> RunLogApp {
        let mut jlist = ListView::new(JOBS_BASE, Select::Single);
        jlist.pick.searchable = false;
        jlist.style = ListStyle::Cards;
        RunLogApp {
            port,
            mode: Mode::Runs,
            all: Vec::new(),
            runs: Vec::new(),
            list: ListView::new(RUNS_BASE, Select::Single),
            filter: None,
            detail: None,
            lines: Vec::new(),
            meta: None,
            scroll: 0,
            page: 1,
            confirm: false,
            status: None,
            request: None,
            filter_focus: false,
            detail_focus: false,
            single: false,
            jobs: Vec::new(),
            jlist,
            open_log: None,
            stopping: BTreeSet::new(),
            now: 0,
            jobs_due: None,
            wall: 0,
            lazy: true,
            sel: SelectableText::new(),
            log_sel: SelectableText::new(),
            edge_ticks: 0,
            menu: ContextMenu::new(MENU_BASE),
        }
    }

    /// An app over a port that does not answer: what a host shows before it has the core (it says so in words).
    pub fn empty() -> RunLogApp {
        let p = MemRunLog::new();
        p.fail_next("The runs are not available now.");
        RunLogApp::new(Box::new(p))
    }

    // ---- what a test or the shell may read
    /// The runs on the list now (after the agent or task filter).
    pub fn runs(&self) -> &[RunMeta] {
        &self.runs
    }
    /// The labels the runs list shows now (after the search).
    pub fn shown(&self) -> Vec<String> {
        self.list.shown()
    }
    /// The id of the chosen run (the one open on the right).
    pub fn chosen(&self) -> Option<&str> {
        self.detail.as_ref().map(|d| d.0.id.as_str())
    }
    pub fn integrity(&self) -> Option<&Integrity> {
        self.detail.as_ref().map(|d| &d.1)
    }
    /// The last word to the person (text, true when it is good news).
    pub fn status(&self) -> Option<&(String, bool)> {
        self.status.as_ref()
    }
    pub fn filter(&self) -> Option<&str> {
        self.filter.as_deref()
    }
    pub fn mode(&self) -> Mode {
        self.mode
    }
    pub fn confirming(&self) -> bool {
        self.confirm
    }
    /// How far the record is scrolled, in rows.
    pub fn scroll(&self) -> usize {
        self.scroll
    }
    /// The record as one text (what Copy transcript copies).
    pub fn transcript(&self) -> String {
        self.detail.as_ref().map(|(l, _)| transcript(l)).unwrap_or_default()
    }
    /// The jobs as the engine listed them at the last read (running first).
    pub fn jobs(&self) -> &[Job] {
        &self.jobs
    }
    /// The id of the job whose log is open.
    pub fn open_log_id(&self) -> Option<&str> {
        self.open_log.as_ref().map(|o| o.id.as_str())
    }
    /// The open log as text.
    pub fn log_text(&self) -> String {
        self.open_log.as_ref().map(|o| o.lines.join("\n")).unwrap_or_default()
    }
    /// How far the open log is scrolled up, in lines (0 follows the end).
    pub fn log_scroll(&self) -> usize {
        self.open_log.as_ref().map_or(0, |o| o.scroll)
    }
    pub fn log_following(&self) -> bool {
        self.open_log.as_ref().is_some_and(|o| o.scroll == 0)
    }
    /// The id of the job under the cursor of the jobs list.
    pub fn chosen_job(&self) -> Option<&str> {
        self.jlist.cursor_id()
    }

    // ---- the runs
    fn say(&mut self, text: &str, good: bool) {
        self.status = Some((cut(text, 300), good));
    }

    /// Read the list again, keep the cursor on its row number, and open the chosen run.
    pub fn reload(&mut self) {
        match self.port.list() {
            Ok(rows) => self.all = rows.into_iter().take(iyakki_ui_sdk::runlog::MAX_RUNS).collect(),
            Err(e) => self.say(&e, false),
        }
        self.apply_filter();
        self.open_selected();
    }

    fn apply_filter(&mut self) {
        self.runs = match &self.filter {
            None => self.all.clone(),
            Some(f) => self.all.iter().filter(|m| m.agent.as_deref() == Some(f.as_str()) || m.task_id.as_deref() == Some(f.as_str())).cloned().collect(),
        };
        let items = self
            .runs
            .iter()
            .map(|r| {
                let label = if r.prompt.trim().is_empty() { "(no request text)".to_string() } else { one_line(&r.prompt, PROMPT_CHARS) };
                Item::new(&r.id, &label).with_detail(&r.status)
            })
            .collect();
        self.list.set_items(items);
    }

    /// The agents and tasks that have runs, for the filter to cycle through.
    pub fn filter_values(&self) -> Vec<String> {
        let mut v: Vec<String> = Vec::new();
        for m in &self.all {
            for x in [&m.agent, &m.task_id].into_iter().flatten() {
                if !v.contains(x) {
                    v.push(x.clone());
                }
            }
        }
        v.sort();
        v
    }

    fn cycle_filter(&mut self) {
        let vals = self.filter_values();
        self.filter = match &self.filter {
            None => vals.first().cloned(),
            Some(f) => vals.iter().position(|x| x == f).and_then(|i| vals.get(i + 1)).cloned(),
        };
        self.list.set_filter("");
        self.apply_filter();
        self.put_cursor(0);
        self.open_selected();
    }

    /// Open the run under the cursor of the list (a broken chain is audited by the port).
    fn open_selected(&mut self) {
        self.scroll = 0;
        let id = self.list.cursor_id().map(str::to_string);
        self.detail = id.as_deref().and_then(|id| self.port.load(id));
        self.meta = id.and_then(|id| self.runs.iter().find(|m| m.id == id).cloned());
        self.lines = self.detail.as_ref().map(|(l, _)| timeline(l)).unwrap_or_default();
    }

    /// Delete the chosen run (the person confirmed), say so, and read the list again.
    fn delete_selected(&mut self) {
        let Some(m) = self.meta.clone() else { return };
        match self.port.delete(&m.id) {
            Ok(()) => self.say("Run deleted.", true),
            Err(e) => self.say(&e, false),
        }
        self.reload();
    }

    fn copy_transcript(&mut self) {
        if self.detail.is_some() {
            let t = self.transcript();
            self.port.copy(&t);
        }
    }

    /// A task's run or its row in the IDE kept aside (the older tile's `g` and `b`).
    fn link(&mut self, row: bool) {
        let Some(m) = &self.meta else { return };
        let item = match (row, &m.task_id, &m.row) {
            (false, Some(t), _) => Some(format!("task:{t}")),
            (true, _, Some(r)) => Some(format!("row:{r}")),
            _ => None,
        };
        if let Some(i) = item {
            self.request = Some(("ide".into(), i));
        }
    }

    /// The cursor of the runs list on this row, in view.
    fn put_cursor(&mut self, row: usize) {
        self.list.wheel(i32::MAX);
        self.list.pick.cursor = 0;
        for _ in 0..row {
            self.list.key(UiKey::Down);
        }
    }

    /// The runs list took a key or a tap: open what the cursor is on.
    fn list_moved(&mut self) {
        self.open_selected();
        let _ = self.list.take_activated();
    }

    // ---- the jobs
    fn show_jobs(&mut self) {
        self.mode = Mode::Jobs;
        self.confirm = false;
        self.poll_jobs(true);
    }

    fn show_runs(&mut self) {
        self.mode = Mode::Runs;
        self.open_log = None;
    }

    /// Read the jobs again (every second with something to show, every three without); `force` reads now.
    fn poll_jobs(&mut self, force: bool) {
        if !force && self.jobs_due.is_some_and(|d| self.now < d) {
            return;
        }
        self.wall = self.port.now_ms();
        let mut list = match self.port.jobs() {
            Ok(l) => l,
            Err(e) => {
                self.jobs_due = Some(self.now + JOBS_IDLE_MS);
                self.say(&e, false);
                return;
            }
        };
        // the running ones first, each group as the engine listed them
        list.sort_by_key(|j| !j.running());
        self.jobs = list;
        let jobs = &self.jobs;
        self.stopping.retain(|id| jobs.iter().any(|j| &j.id == id && j.running()));
        self.sync_job_items();
        self.refresh_log();
        self.jobs_due = Some(self.now + if self.jobs.is_empty() && self.open_log.is_none() { JOBS_IDLE_MS } else { JOBS_BUSY_MS });
    }

    /// The rows of the jobs list from the jobs and the stops in progress.
    fn sync_job_items(&mut self) {
        let items = self.jobs.iter().map(|j| job_item(j, self.stopping.contains(&j.id), self.wall)).collect();
        self.jlist.set_items(items);
    }

    fn refresh_log(&mut self) {
        let Some(o) = self.open_log.as_mut() else { return };
        let len = self.port.job_log_len(&o.id);
        let state = self.jobs.iter().find(|j| j.id == o.id).map(|j| j.state.clone()).unwrap_or(o.state.clone());
        if len == o.seen_len && state == o.state {
            return;
        }
        let Ok(text) = self.port.job_log(&o.id, LOG_BYTES) else { return };
        o.seen_len = len;
        o.state = state;
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        // reading older output (scrolled up) keeps its place while new lines arrive at the bottom
        if o.scroll > 0 {
            o.scroll += lines.len().saturating_sub(o.lines.len());
        }
        o.lines = lines;
    }

    fn toggle_log(&mut self) {
        if let Some(id) = self.chosen_job().map(str::to_string) {
            self.toggle_log_of(&id);
        }
    }

    /// Open the log of the job with this id, or close it when it is the open one.
    fn toggle_log_of(&mut self, id: &str) {
        let Some(j) = self.jobs.iter().find(|j| j.id == id).cloned() else { return };
        if self.open_log.as_ref().is_some_and(|o| o.id == j.id) {
            self.open_log = None;
            return;
        }
        self.open_log = Some(OpenLog { id: j.id, label: j.label, state: j.state, lines: Vec::new(), seen_len: u64::MAX, scroll: 0 });
        self.refresh_log();
    }

    /// Stop the job under the cursor while it runs (once), or remove it from the list once it ended.
    fn stop_or_dismiss(&mut self) {
        if let Some(id) = self.chosen_job().map(str::to_string) {
            self.stop_or_dismiss_of(&id);
        }
    }

    /// The same for the job with this id (a button on its row).
    fn stop_or_dismiss_of(&mut self, id: &str) {
        let Some(j) = self.jobs.iter().find(|j| j.id == id).cloned() else { return };
        if j.running() {
            if !self.stopping.insert(j.id.clone()) {
                return;
            }
            self.sync_job_items();
            if let Err(e) = self.port.stop_job(&j.id) {
                self.stopping.remove(&j.id);
                self.sync_job_items();
                self.say(&e, false);
            }
        } else {
            if let Err(e) = self.port.dismiss_job(&j.id) {
                self.say(&e, false);
            }
            if self.open_log.as_ref().is_some_and(|o| o.id == j.id) {
                self.open_log = None;
            }
            self.poll_jobs(true);
        }
    }

    fn scroll_log(&mut self, up: isize) {
        if let Some(o) = self.open_log.as_mut() {
            o.scroll = (o.scroll as isize + up).clamp(0, o.lines.len() as isize) as usize;
        }
    }

    /// The shell's link from a notification (`jobs`) or from the board (`run:<id>`).
    fn open_target(&mut self, item: &str) {
        if item == "jobs" {
            self.show_jobs();
        } else if let Some(id) = item.strip_prefix("run:") {
            self.show_runs();
            self.filter = None;
            self.list.set_filter("");
            self.reload();
            match self.runs.iter().position(|m| m.id == id) {
                Some(i) => {
                    self.put_cursor(i);
                    self.open_selected();
                    self.detail_focus = true;
                }
                None => self.say("That run is not recorded (yet).", false),
            }
        }
    }

    // ---- keys
    fn key(&mut self, k: UiKey) -> Flow {
        if self.confirm {
            if k == UiKey::Char('y') {
                self.confirm = false;
                self.delete_selected();
            } else {
                self.confirm = false;
            }
            return Flow::Stay;
        }
        if k == UiKey::Char('j') && !(self.mode == Mode::Runs && self.filter_focus) {
            match self.mode {
                Mode::Runs => self.show_jobs(),
                Mode::Jobs => self.show_runs(),
            }
            return Flow::Stay;
        }
        match self.mode {
            Mode::Jobs => self.key_jobs(k),
            Mode::Runs => self.key_runs(k),
        }
    }

    fn key_jobs(&mut self, k: UiKey) -> Flow {
        match k {
            UiKey::Esc if self.open_log.is_some() => self.open_log = None,
            UiKey::Esc => return Flow::Back,
            UiKey::Up | UiKey::Down => {
                self.jlist.key(k);
                // the log follows the job under the cursor
                if self.open_log.as_ref().is_some_and(|o| self.jlist.cursor_id() != Some(o.id.as_str())) {
                    self.open_log = None;
                }
            }
            UiKey::Enter => self.toggle_log(),
            UiKey::Left | UiKey::PageUp => self.scroll_log(PAGE_ROWS as isize),
            UiKey::Right | UiKey::PageDown => self.scroll_log(-(PAGE_ROWS as isize)),
            UiKey::End | UiKey::Home => {
                // End follows the end of the log (what the Follow button does); Home goes to the oldest line
                if let Some(o) = self.open_log.as_mut() {
                    o.scroll = if k == UiKey::End { 0 } else { o.lines.len() };
                }
            }
            _ => {}
        }
        Flow::Stay
    }

    fn key_runs(&mut self, k: UiKey) -> Flow {
        if self.filter_focus {
            match k {
                UiKey::Esc if self.list.pick.filter().is_empty() => self.filter_focus = false,
                other => {
                    if self.list.key(other) {
                        self.list_moved();
                    }
                }
            }
            return Flow::Stay;
        }
        match k {
            UiKey::Esc if self.single => self.detail_focus = false,
            UiKey::Esc => return Flow::Back,
            UiKey::Up | UiKey::Down => {
                self.list.key(k);
                self.list_moved();
            }
            UiKey::Enter => self.detail_focus = true,
            UiKey::Left | UiKey::PageUp => self.scroll = self.scroll.saturating_sub(PAGE_ROWS),
            UiKey::Right | UiKey::PageDown => self.scroll += PAGE_ROWS,
            UiKey::Home => self.scroll = 0,
            UiKey::End => self.scroll = usize::MAX / 2,
            UiKey::Char('/') => self.filter_focus = true,
            UiKey::Char('r') => self.reload(),
            UiKey::Char('f') => self.cycle_filter(),
            UiKey::Char('g') => self.link(false),
            UiKey::Char('b') => self.link(true),
            UiKey::Char('d') if !self.runs.is_empty() => self.confirm = true,
            UiKey::Char('c') => self.copy_transcript(),
            _ => {}
        }
        Flow::Stay
    }

    fn action(&mut self, a: u32) {
        if self.confirm {
            match a {
                A_YES => {
                    self.confirm = false;
                    self.delete_selected();
                }
                A_NO => self.confirm = false,
                _ => {}
            }
            return;
        }
        if self.mode == Mode::Runs && self.list.owns(a) {
            if a == RUNS_BASE {
                // a tap on the Search field puts the keys there
                self.filter_focus = true;
            } else if self.list.action(a) {
                self.list_moved();
                self.detail_focus = true;
            }
            return;
        }
        if self.mode == Mode::Jobs && self.jlist.owns(a) {
            self.jlist.action(a);
            // a button on a row acts on that row's job
            if let Some((id, slot)) = self.jlist.take_button() {
                match self.jlist.items().iter().find(|i| i.id == id).and_then(|i| i.buttons.get(slot)).map(String::as_str) {
                    Some("Log") => self.toggle_log_of(&id),
                    Some("Stop") | Some("Dismiss") => self.stop_or_dismiss_of(&id),
                    _ => {}
                }
                return;
            }
            let _ = self.jlist.take_activated();
            if let Some(o) = &self.open_log {
                if self.chosen_job() != Some(o.id.as_str()) {
                    self.open_log = None;
                }
            }
            return;
        }
        match a {
            A_TAB_RUNS => self.show_runs(),
            A_TAB_JOBS => self.show_jobs(),
            A_REFRESH => self.reload(),
            A_FILTER => self.cycle_filter(),
            A_SHOW_TASK => self.link(false),
            A_SHOW_ROW => self.link(true),
            A_COPY => self.copy_transcript(),
            A_DELETE if !self.runs.is_empty() => self.confirm = true,
            A_LOG => self.toggle_log(),
            A_ACT => self.stop_or_dismiss(),
            A_FOLLOW => {
                if let Some(o) = self.open_log.as_mut() {
                    o.scroll = 0;
                }
            }
            A_CLOSE_LOG => self.open_log = None,
            A_COPY_LOG => {
                let t = self.log_text();
                self.port.copy(&t);
            }
            A_LIST => self.detail_focus = false,
            A_UP => self.page_by(true),
            A_DOWN => self.page_by(false),
            _ => {}
        }
    }

    fn page_by(&mut self, up: bool) {
        if self.mode == Mode::Jobs {
            self.scroll_log(if up { PAGE_ROWS as isize } else { -(PAGE_ROWS as isize) });
        } else if up {
            self.scroll = self.scroll.saturating_sub(self.page.max(1));
        } else {
            self.scroll += self.page.max(1);
        }
    }
}

/// Where the still segment of a bar without a percentage sits along its track at `now_ms`: it runs from the left end to the right end and back once
/// every `BAR_PERIOD_MS`.
pub(crate) fn bar_slide(now_ms: u64, track: f32, seg: f32) -> f32 {
    let span = (track - seg).max(0.0);
    let p = now_ms % BAR_PERIOD_MS;
    let back = if p < BAR_HALF_MS { p } else { BAR_PERIOD_MS - p };
    span * back as f32 / BAR_HALF_MS as f32
}

/// The row of one job in the jobs list: its state, its buttons (Log, and Stop while it runs, Dismiss once it ended; Log only while it stops) and a spinner
/// while it shows signs of work.
fn job_item(j: &Job, stopping: bool, wall: u64) -> Item {
    let buttons: &[&str] = match (j.running(), stopping) {
        (true, false) => &["Log", "Stop"],
        (true, true) => &["Log"],
        (false, _) => &["Log", "Dismiss"],
    };
    let detail = if stopping { "Stopping…".to_string() } else { j.state.label() };
    let working = j.running() && !stopping && j.quiet_secs(wall) < QUIET_AFTER_SECS;
    Item::new(&j.id, &j.label).with_detail(&detail).with_buttons(buttons).with_spin(working)
}

// ---- drawing helpers

/// Wrap `text` into at most `max` rows; a cut last row ends in an ellipsis.
fn block(c: &mut dyn Canvas, size: f32, text: &str, width: f32, max: usize) -> Vec<String> {
    let mut rows = wrap(c, size, TextStyle::Regular, text, width);
    if rows.len() > max {
        rows.truncate(max);
        if let Some(last) = rows.last_mut() {
            *last = fit(c, size, &format!("{last}…"), TextStyle::Regular, width);
        }
    }
    rows
}

type Btn = (String, u32, bool);

/// Lay the buttons out left to right, a new row when one does not fit; draws them when `draw`. Returns the bottom of the last row.
/// A button whose row would end below `limit` is not drawn (what does not fit is left out, never drawn outside the pane).
fn buttons(c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, width: f32, items: &[Btn], limit: Option<f32>) -> f32 {
    if items.is_empty() {
        return y;
    }
    let lab = m.size(TypeRole::Label);
    let bh = m.min_target().max(lab * BUTTON_EM);
    let gap = m.gap(Space::Md);
    let (mut px, mut py) = (x, y);
    for (label, action, primary) in items {
        let bw = (c.measure(lab, label, TextStyle::Bold) + 2.0 * m.gap(Space::Xl)).min(width);
        if px > x && px + bw > x + width {
            px = x;
            py += bh + gap;
        }
        if limit.is_some_and(|l| py + bh <= l) {
            widgets::button(c, th, m, Rect::new(px, py, bw, bh), label, *action, *primary);
        }
        px += bw + gap;
    }
    py + bh
}

fn kind_color(th: &Theme, k: LineKind) -> [u8; 4] {
    match k {
        LineKind::Plain => th.text,
        LineKind::Ask => th.accent,
        LineKind::Wait => th.amber,
        LineKind::Added | LineKind::Good => th.ok,
        LineKind::Bad => th.err,
        LineKind::Quiet => th.muted,
    }
}

fn job_color(th: &Theme, s: &JobState) -> [u8; 4] {
    match s {
        JobState::Running => th.cyan,
        JobState::Succeeded => th.ok,
        JobState::Failed(_) | JobState::Lost => th.err,
        JobState::Stopped => th.muted,
    }
}

/// The measures a panel is drawn from.
struct Measures<'a> {
    th: &'a Theme,
    m: &'a Metrics,
    body: f32,
    cap: f32,
    row_h: f32,
    gap: f32,
}

impl<'a> Measures<'a> {
    fn new(th: &'a Theme, m: &'a Metrics) -> Measures<'a> {
        let body = m.size(TypeRole::Body);
        Measures { th, m, body, cap: m.size(TypeRole::Caption), row_h: body * ROW_EM, gap: m.gap(Space::Md) }
    }
    fn cap_h(&self) -> f32 {
        self.cap * ROW_EM
    }
    /// The least height a record or job panel is worth drawing at: its padding, a banner, a caption, one row of buttons and one line.
    fn detail_min(&self) -> f32 {
        let bh = self.m.min_target().max(self.m.size(TypeRole::Label) * BUTTON_EM);
        2.0 * self.gap + BANNER_ROWS as f32 * self.row_h + META_ROWS as f32 * self.cap_h() + self.gap + bh + self.gap + self.row_h
    }
}

impl RunLogApp {
    /// The buttons of the run panel, giving up (from `level` 1 on) Refresh, the filter, Show row, Show task; `paged` adds Up and Down.
    fn run_buttons(&self, level: usize, paged: bool) -> Vec<Btn> {
        let mut v: Vec<Btn> = Vec::new();
        if self.single {
            v.push(("List".into(), A_LIST, false));
        }
        if let Some(m) = &self.meta {
            if m.task_id.is_some() && level < 4 {
                v.push(("Show task".into(), A_SHOW_TASK, false));
            }
            if m.row.is_some() && level < 3 {
                v.push(("Show row".into(), A_SHOW_ROW, false));
            }
        }
        if self.detail.is_some() {
            v.push(("Copy transcript".into(), A_COPY, false));
        }
        if !self.runs.is_empty() {
            v.push(("Delete run".into(), A_DELETE, false));
        }
        if level < 1 {
            v.push(("Refresh".into(), A_REFRESH, false));
        }
        if level < 2 {
            v.push((format!("Filter: {}", self.filter.clone().unwrap_or_else(|| "all".into())), A_FILTER, false));
        }
        if paged {
            v.push(("Up".into(), A_UP, false));
            v.push(("Down".into(), A_DOWN, false));
        }
        v
    }

    fn view_runs(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, class: SizeClass) {
        // the lines of the last frame are forgotten; the record registers the ones it draws now
        self.sel.begin((0.0, 0.0), m);
        let lk = Measures::new(th, m);
        if self.all.is_empty() {
            let t = fit(c, lk.body, "No agent runs yet", TextStyle::Bold, area.w);
            c.text(area.x, area.y, lk.body, th.text, &t, TextStyle::Bold);
            let rows = block(c, lk.body, "Turn on Agent mode in Chat (Ctrl+G) and ask for something.", area.w, STATUS_ROWS);
            for (i, r) in rows.iter().enumerate() {
                c.text(area.x, area.y + (i as f32 + 1.0) * lk.row_h, lk.body, th.muted, r, TextStyle::Regular);
            }
            return;
        }
        let mt = m.min_target();
        let gap = lk.gap;
        if class == SizeClass::Compact {
            let both = area.h >= mt * LIST_TARGETS + gap + lk.detail_min();
            self.single = !both && self.detail_focus;
            if both {
                let lh = (area.h * STACK_SHARE).max(mt * LIST_TARGETS).min(area.h - gap - lk.detail_min());
                self.list.pick.filter_ring = self.filter_focus;
                self.list.draw(c, th, m, Rect::new(area.x, area.y, area.w, lh));
                self.draw_run(c, &lk, Rect::new(area.x, area.y + lh + gap, area.w, area.h - lh - gap));
            } else if self.detail_focus {
                self.draw_run(c, &lk, area);
            } else if area.h >= mt * LIST_TARGETS {
                self.list.pick.filter_ring = self.filter_focus;
                self.list.draw(c, th, m, area);
            }
        } else {
            self.single = false;
            let lw = (area.w * LIST_SHARE).min(lk.body * LIST_EM);
            self.list.pick.filter_ring = self.filter_focus;
            self.list.draw(c, th, m, Rect::new(area.x, area.y, lw, area.h));
            self.draw_run(c, &lk, Rect::new(area.x + lw + gap, area.y, (area.w - lw - gap).max(0.0), area.h));
        }
    }

    /// The panel of the chosen run: the verdict on its record, when it ran, the buttons (or the delete question), then the record.
    fn draw_run(&mut self, c: &mut dyn Canvas, lk: &Measures, r: Rect) {
        let (th, m) = (lk.th, lk.m);
        widgets::panel(c, th, m, r);
        let inner = r.inset(lk.gap);
        let Some((_, integrity)) = self.detail.as_ref() else {
            c.text(inner.x, inner.y, lk.body, th.muted, "Choose a run.", TextStyle::Regular);
            return;
        };
        let (banner, bcol) = match integrity {
            Integrity::Verified => ("✓ record verified (hash chain intact)".to_string(), th.ok),
            Integrity::Tampered(why) => (format!("⚠ NOT TRUSTWORTHY: {why}"), th.err),
        };
        let mut y = inner.y;
        // a pane too short for the whole panel gives the verdict and the time one row each
        let tight = inner.h < lk.detail_min();
        for row in block(c, lk.body, &banner, inner.w, if tight { 1 } else { BANNER_ROWS }) {
            if y + lk.row_h <= inner.bottom() {
                c.text(inner.x, y, lk.body, bcol, &row, TextStyle::Bold);
            }
            y += lk.row_h;
        }
        if let Some(mm) = &self.meta {
            let mut t = format!("{} UTC · {} tool call{}", fmt_time(mm.started), mm.tool_calls, if mm.tool_calls == 1 { "" } else { "s" });
            let tl = mm.task_label();
            if !tl.is_empty() {
                t = format!("{t} · {tl}");
            }
            for row in block(c, lk.cap, &t, inner.w, if tight { 1 } else { META_ROWS }) {
                if y + lk.cap_h() <= inner.bottom() {
                    c.text(inner.x, y, lk.cap, th.muted, &row, TextStyle::Regular);
                }
                y += lk.cap_h();
            }
        }
        y += lk.gap;
        // the record, wrapped (a pane that cannot hold it all scrolls by rows)
        // a line that starts with spaces (a decision, a line of the change) keeps its indent: the spaces are measured, not drawn
        let space = c.measure(lk.body, " ", TextStyle::Regular);
        let mut wrapped: Vec<(String, usize, LineKind, bool, f32)> = Vec::new();
        for (i, (t, k)) in self.lines.iter().enumerate() {
            let lead = t.chars().take_while(|ch| *ch == ' ').count();
            let indent = (lead as f32 * space).min(inner.w / 2.0);
            let parts = wrap(c, lk.body, TextStyle::Regular, t.trim_start_matches(' '), inner.w - indent);
            let n = parts.len();
            wrapped.extend(parts.into_iter().enumerate().map(|(j, p)| (p, i, *k, j + 1 == n, indent)));
        }
        let need = lk.row_h;
        // the buttons, giving up what does not fit; the delete question takes their place
        let confirm_rows = if self.confirm { block(c, lk.body, "Delete this run and its record?", inner.w, STATUS_ROWS) } else { Vec::new() };
        let confirm_items: Vec<Btn> = vec![("Delete".into(), A_YES, false), ("Cancel".into(), A_NO, false)];
        let room_after = |bottom: f32| inner.bottom() - bottom;
        let mut level = 0;
        let mut items = self.run_buttons(level, false);
        let place = |c: &mut dyn Canvas, items: &[Btn], confirm_rows: &[String]| -> f32 {
            if confirm_rows.is_empty() {
                buttons(c, th, m, inner.x, y, inner.w, items, None)
            } else {
                buttons(c, th, m, inner.x, y + confirm_rows.len() as f32 * lk.row_h, inner.w, &confirm_items, None)
            }
        };
        let mut bottom = place(c, &items, &confirm_rows);
        while room_after(bottom + lk.gap) < need && level < 4 && !self.confirm {
            level += 1;
            items = self.run_buttons(level, false);
            bottom = place(c, &items, &confirm_rows);
        }
        let total: f32 = wrapped.iter().map(|w| lk.row_h + if w.3 { lk.gap / 2.0 } else { 0.0 }).sum();
        let mut paged = false;
        if !self.confirm && total > room_after(bottom + lk.gap).max(0.0) {
            let with = self.run_buttons(level, true);
            let b2 = buttons(c, th, m, inner.x, y, inner.w, &with, None);
            if room_after(b2 + lk.gap) >= need {
                items = with;
                bottom = b2;
                paged = true;
            }
        }
        if self.confirm {
            for row in &confirm_rows {
                if y + lk.row_h <= inner.bottom() {
                    c.text(inner.x, y, lk.body, th.amber, row, TextStyle::Regular);
                }
                y += lk.row_h;
            }
            bottom = buttons(c, th, m, inner.x, y, inner.w, &confirm_items, Some(inner.bottom()));
        } else {
            bottom = bottom.max(buttons(c, th, m, inner.x, y, inner.w, &items, Some(inner.bottom())));
        }
        let top = bottom + lk.gap;
        let foot = if paged { lk.cap_h() } else { 0.0 };
        let avail = (inner.bottom() - top - foot).max(0.0);
        if self.lines.is_empty() {
            return;
        }
        let (mut used, mut fitting) = (0.0, 0usize);
        for w in wrapped.iter().rev() {
            used += lk.row_h + if w.3 { lk.gap / 2.0 } else { 0.0 };
            if used > avail {
                break;
            }
            fitting += 1;
        }
        let first = self.scroll.min(wrapped.len().saturating_sub(fitting.max(1)));
        self.scroll = first;
        self.page = fitting.max(1);
        // F-SDK-7908: the lines drawn now are the lines `first...` of the record, in this window (a drag held at its edge scrolls it)
        self.sel.begin_window((0.0, 0.0), m, first, Rect::new(inner.x, top, inner.w, avail));
        let mut ly = top;
        let mut spans: Vec<(usize, f32, f32)> = Vec::new();
        let mut last_shown = first;
        for (n, w) in wrapped.iter().enumerate().skip(first) {
            if ly + lk.row_h > top + avail {
                break;
            }
            // a wrapped line continues the one before it: a copy joins them with a space
            let soft = n > 0 && wrapped[n - 1].1 == w.1;
            self.sel.line(c, th, (inner.x + w.4, ly), lk.body, TextStyle::Regular, &w.0, soft);
            c.text(inner.x + w.4, ly, lk.body, kind_color(th, w.2), &w.0, TextStyle::Regular);
            if !spans.last().is_some_and(|s| s.0 == w.1) {
                spans.push((w.1, ly, ly));
            }
            if let Some(s) = spans.last_mut() {
                s.2 = ly + lk.row_h;
            }
            ly += lk.row_h + if w.3 { lk.gap / 2.0 } else { 0.0 };
            last_shown = n + 1;
        }
        for (i, y0, y1) in spans {
            let name = if self.lines[i].0.trim().is_empty() { "blank line".to_string() } else { self.lines[i].0.clone() };
            c.hit(Rect::new(inner.x, y0, inner.w, y1 - y0), Hit::new(0, name, Role::Text));
        }
        if paged {
            let t = format!("{}–{} of {} lines", first + 1, last_shown, wrapped.len());
            let shown = fit(c, lk.cap, &t, TextStyle::Regular, inner.w);
            c.text(inner.x, inner.bottom() - lk.cap_h(), lk.cap, th.dim, &shown, TextStyle::Regular);
        }
    }

    fn view_jobs(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, class: SizeClass) {
        let lk = Measures::new(th, m);
        if self.jobs.is_empty() {
            let t = fit(c, lk.body, "No detached jobs", TextStyle::Bold, area.w);
            c.text(area.x, area.y, lk.body, th.text, &t, TextStyle::Bold);
            let rows = block(c, lk.body, "When the assistant or Claude Code starts a long command with job_start, it shows here with its progress, a Log and a Stop button.", area.w, STATUS_ROWS + 1);
            for (i, r) in rows.iter().enumerate() {
                c.text(area.x, area.y + (i as f32 + 1.0) * lk.row_h, lk.body, th.muted, r, TextStyle::Regular);
            }
            return;
        }
        let mt = m.min_target();
        let gap = lk.gap;
        let logging = self.open_log.is_some();
        if class == SizeClass::Compact {
            if logging || area.h < mt * LIST_TARGETS + gap + lk.detail_min() {
                if area.h >= lk.detail_min() {
                    self.draw_job(c, &lk, area);
                }
            } else {
                // the cards, then the foot line the list keeps under them
                let foot = m.size(TypeRole::Caption) + m.gap(Space::Xs);
                let rows = (self.jobs.len() as f32 * card_pitch(m)).min(area.h * STACK_SHARE).max(mt * LIST_TARGETS) + foot;
                self.jlist.pick.filter_ring = self.filter_focus;
                self.jlist.draw(c, th, m, Rect::new(area.x, area.y, area.w, rows));
                self.draw_job(c, &lk, Rect::new(area.x, area.y + rows + gap, area.w, area.h - rows - gap));
            }
        } else {
            // a row keeps its label beside its state and two buttons
            let lw = (area.w * JOBS_SHARE).min(lk.body * JOBS_EM);
            self.jlist.pick.filter_ring = self.filter_focus;
            self.jlist.draw(c, th, m, Rect::new(area.x, area.y, lw, area.h));
            self.draw_job(c, &lk, Rect::new(area.x + lw + gap, area.y, (area.w - lw - gap).max(0.0), area.h));
        }
    }

    /// The panel of the chosen job: its state and time, a bar, its last line and the buttons; below, the log when it is open.
    fn draw_job(&mut self, c: &mut dyn Canvas, lk: &Measures, r: Rect) {
        let (th, m) = (lk.th, lk.m);
        widgets::panel(c, th, m, r);
        let inner = r.inset(lk.gap);
        let Some(j) = self.chosen_job().and_then(|id| self.jobs.iter().find(|j| j.id == id)).cloned() else {
            c.text(inner.x, inner.y, lk.body, th.muted, "Choose a job.", TextStyle::Regular);
            return;
        };
        let quiet = j.quiet_secs(self.wall);
        let stalled = j.running() && quiet >= QUIET_AFTER_SECS;
        let col = if stalled { th.amber } else { job_color(th, &j.state) };
        let mut y = inner.y;
        let room = |y: f32, h: f32| y + h <= inner.bottom();
        if room(y, lk.row_h) {
            let t = fit(c, lk.body, &j.label, TextStyle::Bold, inner.w);
            c.text(inner.x, y, lk.body, th.text, &t, TextStyle::Bold);
        }
        y += lk.row_h;
        let state = if self.stopping.contains(&j.id) { "stopping…".to_string() } else { j.state.label() };
        let line = format!("{state} · {}", fmt_duration(j.elapsed_secs(self.wall)));
        if room(y, lk.cap_h()) {
            let shown = fit(c, lk.cap, &line, TextStyle::Bold, inner.w);
            c.text(inner.x, y, lk.cap, col, &shown, TextStyle::Bold);
        }
        y += lk.cap_h();
        // the bar: filled to the percentage when the output gives one, else a still segment
        let bh = lk.cap;
        let bar = Rect::new(inner.x, y + lk.gap / 2.0, inner.w, bh);
        if room(bar.y, bh) {
            c.rrect(bar, bh / 2.0, th.well);
            let frac = match j.progress {
                Some(p) => (p / PERCENT).clamp(0.0, 1.0),
                None if j.running() => SEGMENT,
                None => 0.0,
            };
            if frac > 0.0 || j.progress.is_some() {
                // without a percentage the segment slides while the job shows work (a quiet job or reduced motion keeps it still)
                let seg = (bar.w * frac).max(bh);
                let slides = j.progress.is_none() && !stalled && !self.jlist.still && !self.stopping.contains(&j.id);
                let x = if slides { bar.x + bar_slide(self.jlist.clock_ms, bar.w, seg) } else { bar.x };
                c.rrect(Rect::new(x, bar.y, seg, bh), bh / 2.0, col);
            }
        }
        y += bh + lk.gap;
        let mut last = if j.last_line.is_empty() { "(no output yet)".to_string() } else { j.last_line.clone() };
        if stalled {
            last = format!("no activity for {} · {last}", fmt_duration(quiet));
        }
        for row in block(c, lk.cap, &last, inner.w, META_ROWS) {
            if room(y, lk.cap_h()) {
                c.text(inner.x, y, lk.cap, th.dim, &row, TextStyle::Mono);
            }
            y += lk.cap_h();
        }
        y += lk.gap / 2.0;
        // the buttons are on the rows of the list (Log, Stop or Dismiss on every row); the panel shows the job under the cursor
        if self.open_log.is_some() {
            let top = y + lk.gap;
            if inner.bottom() - top >= m.min_target() * 2.0 {
                self.draw_log(c, lk, Rect::new(inner.x, top, inner.w, inner.bottom() - top));
            }
        }
    }

    /// The log view: a header with the job and its state, Follow, Copy log and Close, then the tail of the text.
    fn draw_log(&mut self, c: &mut dyn Canvas, lk: &Measures, r: Rect) {
        let (th, m) = (lk.th, lk.m);
        self.log_sel.begin((0.0, 0.0), m);
        let Some(o) = self.open_log.as_ref() else { return };
        c.outline(r, m.radius(Radius::Sm), m.line(iyakki_ui_sdk::tokens::Line::Normal), th.cyan);
        let inner = r.inset(m.gap(Space::Sm));
        let head = fit(c, lk.cap, &format!("Log · {} · {}", o.label, o.state.label()), TextStyle::Bold, inner.w);
        c.text(inner.x, inner.y, lk.cap, th.text, &head, TextStyle::Bold);
        let mut y = inner.y + lk.cap_h() + lk.gap / 2.0;
        let mut items: Vec<Btn> = Vec::new();
        if o.scroll > 0 {
            items.push(("Follow".into(), A_FOLLOW, false));
        }
        items.push(("Copy log".into(), A_COPY_LOG, false));
        items.push(("Close".into(), A_CLOSE_LOG, false));
        let following = o.scroll == 0;
        let b = buttons(c, th, m, inner.x, y, inner.w, &items, Some(inner.bottom()));
        y = b + lk.gap / 2.0;
        if following {
            let w = c.measure(lk.cap, "Following", TextStyle::Regular);
            c.text(inner.right() - w, inner.y, lk.cap, th.dim, "Following", TextStyle::Regular);
        }
        let avail = (inner.bottom() - y).max(0.0);
        if o.lines.is_empty() {
            if avail >= lk.cap_h() {
                c.text(inner.x, y, lk.cap, th.dim, "(no output yet)", TextStyle::Regular);
            }
            return;
        }
        let rows = ((avail / lk.cap_h()).floor() as usize).max(0);
        let n = o.lines.len();
        let end = n.saturating_sub(o.scroll.min(n.saturating_sub(1)));
        let start = end.saturating_sub(rows);
        let (name_w, ly0) = (inner.w, y);
        // F-SDK-7908: the lines drawn now are the lines `start...` of the log, in this window (a drag held at its edge scrolls it)
        self.log_sel.begin_window((0.0, 0.0), m, start, Rect::new(inner.x, ly0, inner.w, rows as f32 * lk.cap_h()));
        for (i, line) in o.lines[start..end].iter().enumerate() {
            let t = fit(c, lk.cap, line, TextStyle::Mono, name_w);
            self.log_sel.line(c, th, (inner.x, ly0 + i as f32 * lk.cap_h()), lk.cap, TextStyle::Mono, &t, false);
            c.text(inner.x, ly0 + i as f32 * lk.cap_h(), lk.cap, th.muted, &t, TextStyle::Mono);
        }
    }
}

impl UiApp for RunLogApp {
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Runs".into()
    }

    fn hint(&self) -> String {
        match (self.mode, self.confirm) {
            (_, true) => HINT_CONFIRM.into(),
            (Mode::Jobs, _) => HINT_JOBS.into(),
            _ => HINT.into(),
        }
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    fn wants_keyboard(&self) -> bool {
        self.filter_focus && self.mode == Mode::Runs
    }

    fn open_item(&mut self, item: &str) {
        self.open_target(item);
    }

    fn take_request(&mut self) -> Option<(String, String)> {
        self.request.take()
    }

    /// Page Up, Page Down, Home and End page the record and the job log (the older tile's keys, F-SDK-325).
    fn wants_all_keys(&self) -> bool {
        true
    }

    /// The spinner and the sliding bar move only while a job runs on the jobs list.
    fn wants_frames(&self) -> bool {
        self.mode == Mode::Jobs && self.jobs.iter().any(|j| j.running())
    }

    /// F-SDK-7908: a right click over the record or the open job log (the text region has no picture, so the shell is asked for it here).
    fn wants_secondary(&self) -> bool {
        true
    }

    /// KI-36000: the shell's right-click menu (what a real mouse and `dev input rightclick` open) never sends the right button to the app, it asks the app for
    /// entries; over the record or the open log it offers Select all and, while words are selected, Copy (carried out as Ctrl+A and Ctrl+C). The jobs list has
    /// no text to select and adds nothing. To remove: this method.
    fn text_selected(&self) -> Option<bool> {
        match (self.mode, self.open_log.is_some()) {
            (Mode::Runs, _) => Some(self.sel.has_selection()),
            (Mode::Jobs, true) => Some(self.log_sel.has_selection()),
            (Mode::Jobs, false) => None,
        }
    }

    /// The keyboard walk (F-SDK-284, F-SDK-7495): Tab and Shift+Tab move a focus ring over the buttons and tabs of RUNLOG, Enter or Space press the focused one.
    /// The screen uses no Tab key of its own, and the host does not offer the walk while a text field is in focus ([`UiApp::wants_keyboard`]), so its letter and
    /// Enter keys still work as before. Remove this method (and the test `the_keyboard_walk_reaches_every_button_and_tab`) to turn the walk off.
    fn wants_walk(&self) -> bool {
        true
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.now = cx.now_ms;
        if self.lazy && matches!(ev, UiEvent::Tick) {
            self.lazy = false;
            self.reload();
        }
        // F-SDK-7908: an open menu takes the actions, keys and wheel; a right click over the text opens one
        if let Some(f) = self.menu_event(ev) {
            return f;
        }
        // F-SDK-7908: a drag held at the top or the bottom edge of the record or the open log scrolls it, a line every few ticks, and the selection follows
        if matches!(ev, UiEvent::Tick) && !self.confirm {
            self.edge_scroll();
        }
        // pointer selection first: a drag over the record or the open log selects, Ctrl+C copies it, Ctrl+A selects all, Esc or a tap clears it
        if !self.confirm && !(self.mode == Mode::Runs && self.filter_focus) {
            let sel = match (self.mode, self.open_log.is_some()) {
                (Mode::Runs, _) => Some(&mut self.sel),
                (Mode::Jobs, true) => Some(&mut self.log_sel),
                (Mode::Jobs, false) => None,
            };
            if let Some(sel) = sel {
                match sel.event(ev) {
                    SelEvent::Copy(text) => {
                        self.port.copy(&text);
                        self.status = Some(("Copied the selection.".into(), true));
                        return Flow::Stay;
                    }
                    SelEvent::Changed | SelEvent::Selected { .. } => return Flow::Stay,
                    SelEvent::None => {}
                }
            }
        }
        match ev {
            UiEvent::Tick => {
                if self.mode == Mode::Jobs {
                    self.poll_jobs(false);
                }
            }
            UiEvent::Key(k) => return self.key(*k),
            UiEvent::Action(a) => self.action(*a),
            UiEvent::Wheel(n) => match (self.mode, self.confirm) {
                (_, true) => {}
                // positive = towards older content, which is up
                (Mode::Runs, _) => self.scroll = if *n >= 0 { self.scroll.saturating_sub(*n as usize * WHEEL_ROWS) } else { self.scroll + n.unsigned_abs() as usize * WHEEL_ROWS },
                (Mode::Jobs, _) => {
                    if self.open_log.is_some() {
                        self.scroll_log(*n as isize * WHEEL_ROWS as isize);
                    } else {
                        self.jlist.wheel(*n);
                    }
                }
            },
            UiEvent::Text(t) => {
                if self.filter_focus && self.mode == Mode::Runs && !self.confirm {
                    self.list.text(t);
                    self.list_moved();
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
        let g = m.gutter();
        let (x, width) = (g, (w - 2.0 * g).max(0.0));
        let gap = m.gap(Space::Md);
        let mut y = gap;
        // the switch between the recorded runs and the detached jobs
        let n = self.jobs.iter().filter(|j| j.running()).count();
        let jobs_label = if n > 0 { format!("Jobs ({n} running)") } else { "Jobs".to_string() };
        let tabs: Vec<Btn> = vec![("Runs".into(), A_TAB_RUNS, self.mode == Mode::Runs), (jobs_label, A_TAB_JOBS, self.mode == Mode::Jobs)];
        y = buttons(c, &th, &m, x, y, width, &tabs, Some(h)) + gap;
        if let Some((text, good)) = self.status.clone() {
            let cap = m.size(TypeRole::Caption);
            for row in block(c, cap, &text, width, STATUS_ROWS) {
                c.text(x, y, cap, if good { th.ok } else { th.err }, &row, TextStyle::Regular);
                y += cap * ROW_EM;
            }
            y += gap / 2.0;
        }
        let area = Rect::new(x, y, width, (h - y - g).max(0.0));
        // the spinners turn with the host's clock, and stand still under reduced motion
        self.jlist.clock_ms = cx.now_ms;
        self.jlist.still = cx.look().motion == Motion::Reduced;
        match self.mode {
            Mode::Runs => self.view_runs(c, &th, &m, area, cx.size_class()),
            Mode::Jobs => self.view_jobs(c, &th, &m, area, cx.size_class()),
        }
        // F-SDK-7908: the menu is drawn last, over everything
        self.menu.set_hover(cx.hover.action);
        self.menu.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h));
    }
}

impl RunLogApp {
    /// F-SDK-7908: the pane of text a right click would select now: the record on the runs screen, the open log on the jobs screen.
    fn text_pane(&mut self) -> Option<&mut SelectableText> {
        match (self.mode, self.open_log.is_some()) {
            (Mode::Runs, _) => Some(&mut self.sel),
            (Mode::Jobs, true) => Some(&mut self.log_sel),
            (Mode::Jobs, false) => None,
        }
    }

    /// F-SDK-7908: what the menu does with an event: `Some(flow)` when it took the event (an open menu takes the keys, so Esc closes it and does not leave the
    /// app), `None` when the event is the app's. A right click lifts over the text: Copy (only when something is selected) and Select all.
    fn menu_event(&mut self, ev: &UiEvent) -> Option<Flow> {
        if self.menu.is_open() {
            let r = match ev {
                UiEvent::Action(a) if self.menu.owns(*a) => self.menu.action(*a),
                UiEvent::Key(k) => self.menu.key(*k),
                UiEvent::Wheel(n) => {
                    self.menu.wheel(*n);
                    MenuEvent::None
                }
                UiEvent::Gesture(g) => {
                    self.menu.gesture(g);
                    MenuEvent::None
                }
                _ => return None,
            };
            if let MenuEvent::Picked(id) = r {
                self.menu_picked(&id);
            }
            return Some(Flow::Stay);
        }
        let UiEvent::Pointer(p) = ev else { return None };
        if p.id != SECONDARY || p.phase != Phase::Up || self.confirm || (self.mode == Mode::Runs && self.filter_focus) {
            return None;
        }
        let (x, y) = (p.x, p.y);
        let sel = self.text_pane()?;
        if !sel.over_text(x, y) {
            return None;
        }
        let items = vec![MenuItem::new("copy", "Copy"), MenuItem::new("all", "Select all")];
        let items = if sel.has_selection() { items } else { vec![MenuItem::new("copy", "Copy").disabled(), items[1].clone()] };
        self.menu.open_at(x, y, items);
        Some(Flow::Stay)
    }

    /// F-SDK-7908: one tick of a drag that is held at an edge of the text: every `EDGE_EVERY` ticks the record or the log moves a line towards the edge (older lines
    /// above, newer below; nothing past the ends) and the selection takes the line that comes into view.
    fn edge_scroll(&mut self) {
        let e = self.text_pane().map_or(0, |s| s.edge());
        if e == 0 {
            self.edge_ticks = 0;
            return;
        }
        self.edge_ticks += 1;
        if self.edge_ticks % EDGE_EVERY != 0 {
            return;
        }
        match self.mode {
            Mode::Runs => self.scroll = if e < 0 { self.scroll.saturating_sub(1) } else { self.scroll + 1 },
            Mode::Jobs => self.scroll_log(-(e as isize)),
        }
        if let Some(s) = self.text_pane() {
            s.follow_edge();
        }
    }

    fn menu_picked(&mut self, id: &str) {
        let Some(sel) = self.text_pane() else { return };
        match id {
            "all" => sel.select_all(),
            "copy" => {
                if let Some(text) = sel.selected_text() {
                    self.port.copy(&text);
                    self.status = Some(("Copied the selection.".into(), true));
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
