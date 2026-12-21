//! RUNS as an SDK app (owner decision 2026-11-26: every app on the UI SDK; moved from the web tile `iyakki-tile-runs`, F-WEB-55): the list of the
//! person's runs and, when one is opened, its lines (what was said, what the tools answered), the questions that wait for the person with
//! Approve and Deny, and Stop for a run that goes on. It changes nothing but through those three taps, and each is the person's own: there is no
//! key for Stop, Approve or Deny.
//!
//! Written only against `iyakki-ui-sdk`: everything comes through a [`RunsPort`] (the shell's over the run store, the waiting questions and the
//! stop of a live run; [`MemRuns`] in tests and in the browser preview). The list of runs is a `ListView` (search filter, one chosen row,
//! Up/Down/Enter, the wheel). Colours come from the Look and every size from the skin's tokens.
//!
//! * List: Enter or a tap on a row opens the run; `r` or "Refresh" reads again; `/` or a tap on Search puts the keys in the filter (a printable
//!   key is only a filter key after that; Esc clears the filter, then gives the keys back); Esc leaves.
//! * A run: "Back" or Esc returns to the list; `r` or "Refresh" reads the run again; "Stop" (only while it goes on); "Approve" and "Deny" answer the
//!   first waiting question; Up, Down, the wheel and "Up"/"Down" buttons scroll the lines when they do not fit.
//! * Both screens read again every three seconds of the host's clock (a run that goes on shows its new lines).
//!
//! The older tile (`crates/iyakki-tile-runs`) stays until the parity list in docs/development/SDK-MIGRATION-RUNS-NOTES.md is closed.

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::{Item, ListView, Select};
use iyakki_ui_sdk::runs::{state_of, Pending, RunRow, RunState, RunsPort, MAX_LINES, MAX_PENDING, MAX_RUNS, MAX_SUMMARY};
pub use iyakki_ui_sdk::runs::MemRuns;
use iyakki_ui_sdk::selecttext::{SelEvent, SelectableText};
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets;

mod chat_tools;
pub use chat_tools::tool_specs;
#[cfg(feature = "tile")]
pub mod core_port;
#[cfg(all(target_arch = "wasm32", feature = "tile"))]
mod guest;

/// `tile.wasm`: the wasm32 build of this app (`cargo build --release --lib --target wasm32-unknown-unknown -p iyakki-app-runs --features tile`, recorded in
/// `tile.wasm.sha256`), the module the browser host serves as the RUNS tile built on the SDK (F-SDK-283). `tests/wasm32_guest.rs` builds it again and checks it behaves.
#[cfg(not(target_arch = "wasm32"))]
pub const TILE_WASM: &[u8] = include_bytes!("../tile.wasm");

/// The capabilities the tile asks for (the same as `tile_caps` in `app.toml`): the browser tile host serves the `runs` domain (`tiles.rs`, `runs_call`) and the dock.
pub const TILE_CAPS: [&str; 2] = ["runs", "dock"];

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "runs";

/// The colour of the RUNS tile (the older tile's own blue; the Look may move it for contrast).
pub const ACCENT: [u8; 4] = iyakki_ui_sdk::themecolours::RUNS;

/// One line of key help for the header.
pub const HINT: &str = "Enter open · r read again · / filter · Esc back";
/// The lines of the help popup.
pub const HELP: [&str; 5] = [
    "Up, Down, Enter · choose and open a run; a tap on a row opens it too.",
    "r · read again (both screens also read again every three seconds).",
    "/ · type in the filter of the list (or tap Search); Esc clears it and gives the keys back.",
    "On a run: Stop, Approve and Deny are buttons only, so every answer is the person's own tap. Up, Down and the wheel scroll the lines.",
    "Esc · back to the list, then out of the app.",
];

/// The action numbers are the older tile's (`Back` 1, `Refresh` 2, `Up` 3, `Down` 4, `Approve` 7, `Deny` 8, `Stop` 9).
const A_BACK: u32 = 1;
const A_REFRESH: u32 = 2;
const A_UP: u32 = 3;
const A_DOWN: u32 = 4;
const A_APPROVE: u32 = 7;
const A_DENY: u32 = 8;
const A_STOP: u32 = 9;
/// The list owns this many action numbers from here (`ListView::ACTIONS`).
const LIST_BASE: u32 = 100;

/// How often the open screen is read again, in milliseconds of the host's clock (the older tile's three seconds).
const REFRESH_MS: u64 = 3000;
/// A line of text is this many text heights high.
const ROW_EM: f32 = 1.4;
/// The title takes at most this share of the width for the run's id.
const ID_SHARE: f32 = 0.6;
/// A button is this many label heights high (at least the smallest target for the pointer in use).
const BUTTON_EM: f32 = 2.1;
/// The list needs room for the search field, one row and the count line, in smallest targets.
const LIST_TARGETS: f32 = 3.0;
/// Rows of the waiting question and of an error line.
const QUESTION_ROWS: usize = 3;
const ERROR_ROWS: usize = 2;
/// Longest error sentence kept (characters).
const ERROR_CHARS: usize = 300;

enum Screen {
    List,
    Run { id: String, status: String, lines: Vec<String>, pending: Vec<Pending> },
}

pub struct RunsApp {
    port: Box<dyn RunsPort>,
    /// KI-36000: the words of the open run the person selects (a drag, Ctrl+A, Ctrl+C, the shell's right-click menu). To remove: this field and the code marked KI-36000.
    sel: SelectableText,
    rows: Vec<RunRow>,
    list: ListView,
    screen: Screen,
    /// The first row (of the wrapped lines) on the screen.
    scroll: usize,
    /// How many rows of lines the last frame showed (a page for the Up and Down buttons).
    page: usize,
    error: String,
    /// The host's clock at the last event, and when the open screen is read again.
    now: u64,
    due: u64,
    /// The keys go to the filter of the list.
    filter_focus: bool,
}

fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

impl RunsApp {
    /// The app over a port; it reads the list at once.
    pub fn new(port: Box<dyn RunsPort>) -> RunsApp {
        let mut app = RunsApp::deferred(port);
        app.refresh();
        app
    }

    /// The app over a port that is not asked yet: the first heartbeat reads the list. A WASM tile starts like this, because its door to the core opens with the
    /// first event, not while the module is being made.
    pub fn deferred(port: Box<dyn RunsPort>) -> RunsApp {
        let list = ListView::new(LIST_BASE, Select::Single);
        RunsApp { port, sel: SelectableText::new(), rows: Vec::new(), list, screen: Screen::List, scroll: 0, page: 1, error: String::new(), now: 0, due: 0, filter_focus: false }
    }

    /// An app over a port that does not answer: what a host shows before it has the core (it says so in words).
    pub fn empty() -> RunsApp {
        let p = MemRuns::new();
        p.fail_next("The runs are not available now.");
        RunsApp::new(Box::new(p))
    }

    /// The runs on the list now.
    pub fn runs(&self) -> &[RunRow] {
        &self.rows
    }

    /// The labels the list shows now (after the filter).
    pub fn shown(&self) -> Vec<String> {
        self.list.shown()
    }

    /// The red line of the last failed call (empty when the last call worked).
    pub fn error(&self) -> &str {
        &self.error
    }

    /// The id of the open run, if one is open.
    pub fn open_run(&self) -> Option<&str> {
        match &self.screen {
            Screen::Run { id, .. } => Some(id),
            Screen::List => None,
        }
    }

    /// The status of the open run (empty before the first read).
    pub fn status(&self) -> Option<&str> {
        match &self.screen {
            Screen::Run { status, .. } => Some(status),
            Screen::List => None,
        }
    }

    /// The lines of the open run.
    pub fn lines(&self) -> &[String] {
        match &self.screen {
            Screen::Run { lines, .. } => lines,
            Screen::List => &[],
        }
    }

    /// The waiting questions of the open run.
    pub fn pending(&self) -> &[Pending] {
        match &self.screen {
            Screen::Run { pending, .. } => pending,
            Screen::List => &[],
        }
    }

    fn sync_list(&mut self) {
        let items = self
            .rows
            .iter()
            .map(|r| {
                let label = if r.prompt.trim().is_empty() { "(no request text)" } else { r.prompt.as_str() };
                Item::new(&r.id, label).with_detail(&r.status)
            })
            .collect();
        self.list.set_items(items);
    }

    fn refresh(&mut self) {
        self.due = self.now + REFRESH_MS;
        let id = match &self.screen {
            Screen::List => None,
            Screen::Run { id, .. } => Some(id.clone()),
        };
        match id {
            None => match self.port.list() {
                Ok(rows) => {
                    self.error.clear();
                    self.rows = rows.into_iter().take(MAX_RUNS).collect();
                    self.sync_list();
                }
                Err(e) => self.error = cut(e.sentence(), ERROR_CHARS),
            },
            Some(id) => match self.port.get(&id) {
                Ok(v) => {
                    self.error.clear();
                    if let Screen::Run { status, lines, pending, .. } = &mut self.screen {
                        *status = v.status;
                        let skip = v.lines.len().saturating_sub(MAX_LINES);
                        *lines = v.lines.into_iter().skip(skip).collect();
                        *pending = v.pending.into_iter().filter(|p| !p.call.is_empty()).take(MAX_PENDING).map(|p| Pending { summary: cut(&p.summary, MAX_SUMMARY), ..p }).collect();
                    }
                }
                Err(e) => self.error = cut(e.sentence(), ERROR_CHARS),
            },
        }
    }

    /// A tool changed this run: read again what the screen shows, so the screen and the answer agree.
    fn refresh_open_run(&mut self, id: &str) {
        if self.open_run().map_or(true, |open| open == id) {
            self.refresh();
        }
    }

    fn open(&mut self, id: String) {
        self.screen = Screen::Run { id, status: String::new(), lines: Vec::new(), pending: Vec::new() };
        self.scroll = 0;
        self.sel.clear();
        self.filter_focus = false;
        self.refresh();
    }

    fn back_to_list(&mut self) {
        if matches!(self.screen, Screen::Run { .. }) {
            self.screen = Screen::List;
            self.scroll = 0;
            self.sel.clear();
            self.refresh();
        }
    }

    /// Stop the open run, only while it goes on.
    fn stop(&mut self) {
        let Screen::Run { id, status, .. } = &self.screen else { return };
        if state_of(status) != RunState::Running {
            return;
        }
        let id = id.clone();
        match self.port.stop(&id) {
            Ok(()) => {
                self.error.clear();
                self.refresh();
            }
            Err(e) => self.error = cut(e.sentence(), ERROR_CHARS),
        }
    }

    /// Answer the first waiting question of the open run, once.
    fn decide(&mut self, approve: bool) {
        let Screen::Run { id, pending, .. } = &self.screen else { return };
        let Some(p) = pending.first() else { return };
        let (run, call) = (id.clone(), p.call.clone());
        match self.port.decide(&run, &call, approve) {
            Ok(()) => {
                self.error.clear();
                self.refresh();
            }
            Err(e) => self.error = cut(e.sentence(), ERROR_CHARS),
        }
    }

    fn open_activated(&mut self) {
        if let Some(id) = self.list.take_activated() {
            self.open(id);
        }
    }

    fn key(&mut self, k: UiKey) -> Flow {
        if matches!(self.screen, Screen::Run { .. }) {
            match k {
                UiKey::Esc => self.back_to_list(),
                UiKey::Char('r') => self.refresh(),
                UiKey::Down => self.scroll += 1,
                UiKey::Up => self.scroll = self.scroll.saturating_sub(1),
                _ => {}
            }
            return Flow::Stay;
        }
        if self.filter_focus {
            match k {
                UiKey::Esc if self.list.pick.filter().is_empty() => self.filter_focus = false,
                other => {
                    self.list.key(other);
                    self.open_activated();
                }
            }
            return Flow::Stay;
        }
        match k {
            UiKey::Esc => return Flow::Back,
            UiKey::Up | UiKey::Down | UiKey::Enter => {
                self.list.key(k);
                self.open_activated();
            }
            UiKey::Char('r') => self.refresh(),
            UiKey::Char('/') => self.filter_focus = true,
            _ => {}
        }
        Flow::Stay
    }

    fn action(&mut self, a: u32) {
        if self.list.owns(a) && matches!(self.screen, Screen::List) {
            if a == LIST_BASE {
                // a tap on the Search field puts the keys there
                self.filter_focus = true;
            } else {
                self.list.action(a);
                self.open_activated();
            }
            return;
        }
        match a {
            A_BACK => self.back_to_list(),
            A_REFRESH => self.refresh(),
            A_UP => self.scroll = self.scroll.saturating_sub(self.page.max(1)),
            A_DOWN => self.scroll += self.page.max(1),
            A_STOP => self.stop(),
            A_APPROVE => self.decide(true),
            A_DENY => self.decide(false),
            _ => {}
        }
    }
}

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

/// Lay the buttons out left to right, a new row when one does not fit; draws them when `draw`. Returns the bottom of the last row.
#[allow(clippy::too_many_arguments)]
fn buttons(c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, width: f32, items: &[(&str, u32, bool)], draw: bool) -> f32 {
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
        if draw {
            widgets::button(c, th, m, Rect::new(px, py, bw, bh), label, *action, *primary);
        }
        px += bw + gap;
    }
    py + bh
}

/// What a frame's header is made of: the buttons, the error rows and the waiting question.
struct Frame {
    items: Vec<(&'static str, u32, bool)>,
    question: Vec<String>,
    /// Where the content starts.
    top: f32,
}

/// The measures a header is laid out from.
struct Plan<'a> {
    x: f32,
    y: f32,
    width: f32,
    gap: f32,
    body: f32,
    row_h: f32,
    cap_h: f32,
    error_rows: &'a [String],
    run: bool,
    running: bool,
    ask: Option<String>,
}

impl Plan<'_> {
    /// The header with or without Refresh and the paging buttons, the question cut to `qmax` rows.
    fn lay(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, refresh: bool, paged: bool, qmax: usize) -> Frame {
        let mut items: Vec<(&'static str, u32, bool)> = Vec::new();
        if self.run {
            items.push(("Back", A_BACK, false));
        }
        if refresh {
            items.push(("Refresh", A_REFRESH, false));
        }
        if self.running {
            items.push(("Stop", A_STOP, false));
        }
        if self.ask.is_some() {
            items.push(("Approve", A_APPROVE, true));
            items.push(("Deny", A_DENY, false));
        }
        if paged {
            items.push(("Up", A_UP, false));
            items.push(("Down", A_DOWN, false));
        }
        let bottom = buttons(c, th, m, self.x, self.y, self.width, &items, false);
        let question = match &self.ask {
            Some(t) => block(c, self.body, t, self.width, qmax),
            None => Vec::new(),
        };
        let top = bottom + self.gap + self.error_rows.len() as f32 * self.cap_h + question.len() as f32 * self.row_h + if question.is_empty() { 0.0 } else { self.gap };
        Frame { items, question, top }
    }
}

impl UiApp for RunsApp {
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Runs".into()
    }

    fn hint(&self) -> String {
        HINT.into()
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    fn tool_specs(&self) -> Vec<iyakki_ui_sdk::assistant::ToolSpec> {
        tool_specs()
    }

    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        RunsApp::run_tool(self, tool, args_json)
    }

    fn wants_keyboard(&self) -> bool {
        self.filter_focus && matches!(self.screen, Screen::List)
    }

    /// Tab and Shift+Tab walk the buttons, Enter or Space use the focused one: Stop, Approve and Deny have no key of their own, but the keyboard alone can reach
    /// them (F-SDK-284); the host asks the person's own press on the named control, never a letter.
    fn wants_walk(&self) -> bool {
        true
    }

    /// KI-36000: Ctrl+A and Ctrl+C reach the app (the shell's menu carries Select all and Copy out as those keys).
    fn wants_all_keys(&self) -> bool {
        true
    }

    /// KI-36000: the mouse selects the words of an open run.
    fn wants_text_select(&self) -> bool {
        true
    }

    /// KI-36000: the shell's right-click menu offers Select all, and Copy while words are selected, over the lines of an open run (it carries them out as Ctrl+A and
    /// Ctrl+C); the list has no text to select. To remove: this method.
    fn text_selected(&self) -> Option<bool> {
        match self.screen {
            Screen::Run { .. } => Some(self.sel.has_selection()),
            Screen::List => None,
        }
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.now = cx.now_ms;
        // KI-36000: a drag over the lines of an open run selects, Ctrl+A selects all, Ctrl+C copies, Esc clears
        if matches!(self.screen, Screen::Run { .. }) {
            match self.sel.event(ev) {
                SelEvent::Copy(text) => {
                    self.port.copy(&text);
                    return Flow::Stay;
                }
                SelEvent::Changed | SelEvent::Selected { .. } => return Flow::Stay,
                SelEvent::None => {}
            }
        }
        match ev {
            UiEvent::Tick => {
                if self.now >= self.due {
                    self.refresh();
                }
            }
            UiEvent::Key(k) => return self.key(*k),
            UiEvent::Action(a) => self.action(*a),
            UiEvent::Wheel(n) => match self.screen {
                Screen::List => self.list.wheel(*n),
                // positive = towards older content, which is up
                Screen::Run { .. } => self.scroll = if *n >= 0 { self.scroll.saturating_sub(*n as usize) } else { self.scroll + n.unsigned_abs() as usize },
            },
            UiEvent::Text(t) => {
                if self.filter_focus && matches!(self.screen, Screen::List) {
                    self.list.text(t);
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
        let body = m.size(TypeRole::Body);
        let row_h = body * ROW_EM;
        let para_gap = m.gap(Space::Sm);
        let mut y = gap;

        // the title: RUNS, or the open run's id and its status
        let tsize = m.size(TypeRole::Large);
        match &self.screen {
            Screen::List => {
                let t = fit(c, tsize, "RUNS", TextStyle::Bold, width);
                c.text(x, y, tsize, th.text, &t, TextStyle::Bold);
            }
            Screen::Run { id, status, .. } => {
                let idt = fit(c, tsize, id, TextStyle::Bold, width * ID_SHARE);
                let iw = c.text(x, y, tsize, th.text, &idt, TextStyle::Bold);
                let color = match state_of(status) {
                    RunState::Failed => th.err,
                    RunState::Running => th.accent,
                    RunState::Done => th.ok,
                };
                let st = fit(c, tsize, status, TextStyle::Regular, (width - iw - gap).max(0.0));
                c.text(x + iw + gap, y, tsize, color, &st, TextStyle::Regular);
            }
        }
        y += tsize * ROW_EM + gap;

        // what sits between the buttons and the content: the error line and the waiting question
        let run = matches!(self.screen, Screen::Run { .. });
        let cap = m.size(TypeRole::Caption);
        let error_rows = if self.error.is_empty() { Vec::new() } else { block(c, cap, &self.error, width, ERROR_ROWS) };
        let ask = self.pending().first().map(|p| {
            let head = if self.pending().len() > 1 { format!("asks (1 of {}): ", self.pending().len()) } else { "asks: ".to_string() };
            format!("{head}{}", p.summary)
        });
        let running = matches!(&self.screen, Screen::Run { status, .. } if state_of(status) == RunState::Running);
        let k = Plan { x, y, width, gap, body, row_h, cap_h: cap * ROW_EM, error_rows: &error_rows, run, running, ask };

        // the lines of an open run, wrapped (a pane that cannot hold them all scrolls by rows)
        let mut wrapped: Vec<(String, usize, bool)> = Vec::new();
        if let Screen::Run { lines, .. } = &self.screen {
            for (i, l) in lines.iter().enumerate() {
                let parts = wrap(c, body, TextStyle::Regular, l, width);
                let n = parts.len();
                wrapped.extend(parts.into_iter().enumerate().map(|(j, p)| (p, i, j + 1 == n)));
            }
        }
        let height_of = |last: bool| row_h + if last { para_gap } else { 0.0 };
        let total: f32 = wrapped.iter().map(|r| height_of(r.2)).sum();

        // a short pane (a phone at the largest text) gives up, in this order: rows of the question, then Refresh, and only then the paging buttons
        let need = if run { row_h } else { m.min_target() * LIST_TARGETS };
        let room = |f: &Frame| h - f.top - g;
        let (mut refresh, mut qmax) = (true, QUESTION_ROWS);
        let mut f = k.lay(c, &th, &m, refresh, false, qmax);
        if room(&f) < need {
            qmax = 1;
            f = k.lay(c, &th, &m, refresh, false, qmax);
        }
        if room(&f) < need {
            refresh = false;
            f = k.lay(c, &th, &m, refresh, false, qmax);
        }
        if run && total > room(&f).max(0.0) {
            let paged = k.lay(c, &th, &m, refresh, true, qmax);
            if room(&paged) >= need {
                f = paged;
            }
        }
        let top = f.top;
        let btn_bottom = buttons(c, &th, &m, x, y, width, &f.items, true);
        let mut ey = btn_bottom + gap;
        for r in &error_rows {
            c.text(x, ey, cap, th.err, r, TextStyle::Regular);
            ey += k.cap_h;
        }
        for r in &f.question {
            c.text(x, ey, body, th.amber, r, TextStyle::Regular);
            ey += row_h;
        }

        let avail = (h - top - g).max(0.0);
        match &self.screen {
            Screen::List => {
                if self.rows.is_empty() {
                    if self.error.is_empty() {
                        c.text(x, top, body, th.muted, "No runs yet.", TextStyle::Regular);
                    }
                } else if avail >= m.min_target() * LIST_TARGETS {
                    self.list.pick.filter_ring = self.filter_focus;
                    self.list.draw(c, &th, &m, Rect::new(x, top, width, avail));
                }
            }
            Screen::Run { lines, .. } => {
                if lines.is_empty() && self.error.is_empty() {
                    c.text(x, top, body, th.muted, "Nothing recorded yet.", TextStyle::Regular);
                }
                let (mut used, mut fitting) = (0.0, 0usize);
                for r in wrapped.iter().rev() {
                    used += height_of(r.2);
                    if used > avail {
                        break;
                    }
                    fitting += 1;
                }
                let first = self.scroll.min(wrapped.len().saturating_sub(fitting.max(1)));
                self.scroll = first;
                self.page = fitting.max(1);
                let mut ly = top;
                let mut spans: Vec<(usize, f32, f32)> = Vec::new();
                self.sel.begin_window((0.0, 0.0), &m, first, Rect::new(x, top, width, avail));
                for (n, r) in wrapped.iter().enumerate().skip(first) {
                    if ly + row_h > top + avail {
                        break;
                    }
                    let soft = n > 0 && wrapped[n - 1].1 == r.1;
                    self.sel.line(c, &th, (x, ly), body, TextStyle::Regular, &r.0, soft);
                    c.text(x, ly, body, th.text, &r.0, TextStyle::Regular);
                    if !spans.last().is_some_and(|s| s.0 == r.1) {
                        spans.push((r.1, ly, ly));
                    }
                    if let Some(s) = spans.last_mut() {
                        s.2 = ly + row_h;
                    }
                    ly += height_of(r.2);
                }
                for (i, y0, y1) in spans {
                    let name = if lines[i].trim().is_empty() { "blank line".to_string() } else { lines[i].clone() };
                    c.hit(Rect::new(x, y0, width, y1 - y0), Hit::new(0, name, Role::Text));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
