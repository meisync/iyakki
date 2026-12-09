//! RAG as an SDK app (migration of the native tile to the UI SDK, owner decision 2026-11-26): search the person's documents, or ask the model a question grounded in
//! what was found, with the bounded research loop on by default. Three pages: the **search** page (a question box, the model's answer, the passages it found),
//! the **Documents** page (what the assistant can search; delete the ones you do not need, samples are marked) and the **Evidence** page (what a research run did,
//! line by line, and the runs kept before). As `UiApp` over a [`RagPort`]; it does what the RAG tile (`iyakki-tile-rag`) does.
//!
//! * The app never reads a file, the knowledge base or a model: it starts a job on the port and takes the finished ones on every beat; a refusal or a failure is a
//!   sentence. One question runs at a time. Searching and indexing are the port's threads, so a slow remote model never freezes the screen.
//! * A delete is asked in a Material dialog first (y or Enter confirms, n or Esc cancels); only the person's own documents, or a shared one for an administrator.
//! * A tap on a passage copies its text; the answer has a Copy button and part of it can be selected with the pointer.
//!
//! Selecting part of the answer with the pointer is `selecttext::SelectableText` (F-SDK-1001). Not in this app: the chat tools of the page beyond the ones
//! the agent already has (`rag_search`, `rag_research`, `rag_collections`), and a WASM tile. Every colour is the Look's, every size the skin's.

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::hitclip::HitClip;
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::multiline::{EnterMode, MultiLine, Outcome};
use iyakki_ui_sdk::rag::{Answered, DocRow, HitRow, MemRag, RagPort, RunView};
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::selecttext::{SelEvent, SelectableText};
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::{Radius, Space};
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

#[cfg(feature = "tile")]
pub mod core_port;
#[cfg(all(target_arch = "wasm32", feature = "tile"))]
mod guest;

/// `tile.wasm`: the wasm32 build of this app (`cargo build --release --lib --target wasm32-unknown-unknown -p iyakki-app-rag --features tile`, recorded in
/// `tile.wasm.sha256`), the module the browser host serves as the RAG tile (F-SDK-2601). `tests/wasm32_guest.rs` builds it again and checks it behaves.
#[cfg(not(target_arch = "wasm32"))]
pub const TILE_WASM: &[u8] = include_bytes!("../tile.wasm");

/// The capabilities the tile asks for (the same as `tile_caps` in `app.toml`): the browser tile host serves the `rag` domain (`tilerag.rs`) and the dock.
pub const TILE_CAPS: [&str; 2] = ["rag", "dock"];

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "rag";

/// The colour of the tile: the Look's "ok" (the older tile's green), so no colour is written here.
pub fn accent(th: &Theme) -> [u8; 4] {
    th.ok
}

pub const HINT: &str = "Enter run · Tab search/ask · Ctrl+O your documents · Ctrl+E evidence · Ctrl+G agentic · tap a passage to copy it · Esc back";

/// Every key and click, one per line (the help popup).
pub const HELP: [&str; 8] = [
    "RAG searches your documents (and any external backends Settings switches on), or asks the model a question grounded in what was found.",
    "Enter · run the question      Tab · switch between Search and Ask      Esc · back",
    "Ctrl+G · Agentic on or off (ask mode runs the bounded research loop: plan, search, grade, rewrite, cite)",
    "Ctrl+E · the evidence page: what the last run did, line by line;  Left / Right there pick another run, Up / Down scroll",
    "Ctrl+O · your documents: choose one with Up / Down, d deletes it (asks first), Esc goes back to the search",
    "A tap on a passage copies its text; Copy answer copies the model's answer. Drag with the mouse over the answer (a long press on a touch screen) to select part of it, Ctrl+C copies the selection, Esc or a tap clears it.",
    "Each person searches their own documents and the shared ones; a shared one is deleted by an administrator only.",
    "Samples that IYAKKI put there are marked SAMPLE.",
];

// ---- action numbers (a hit region's action)
const A_QUERY: u32 = 20;
const A_DOCS: u32 = 40;
const A_EVIDENCE: u32 = 41;
const A_AGENTIC: u32 = 42;
const A_MODE: u32 = 43;
const A_RUN: u32 = 44;
const A_COPY_ANSWER: u32 = 45;
const A_BACK: u32 = 46;
const A_DELETE: u32 = 47;
const A_OLDER: u32 = 48;
const A_NEWER: u32 = 49;
const A_DISMISS: u32 = 65;
const A_SCROLL: u32 = 70;
const A_CONFIRM: u32 = 2000;
/// A passage of the result list is `A_HIT + i`; a document of the documents list is `A_DOC + i`.
const A_HIT: u32 = 100;
const A_DOC: u32 = 1000;

// ---- named proportions
const BOTH_SIDES: f32 = 2.0;
/// The lines of one passage that are shown.
const HIT_LINES: usize = 3;
/// The most lines of a warning list and of an error that are shown.
const WARN_LINES: usize = 2;
/// The question box grows to this many lines.
const QUERY_ROWS: usize = 3;
/// The width of the coloured bar at the left of a row, in text sizes.
const BAR_EM: f32 = 0.3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Search,
    Documents,
    Evidence,
}

pub struct RagApp {
    port: Box<dyn RagPort>,
    /// The port has been asked to read the documents folders (a deferred app does it at its first heartbeat).
    loaded: bool,
    page: Page,
    query: MultiLine,
    ask_mode: bool,
    agentic: bool,
    indexing: bool,
    searching: bool,
    researching: bool,
    info: String,
    hits: Vec<HitRow>,
    hit_tags: Vec<String>,
    warnings: Vec<String>,
    answer: Option<String>,
    error: Option<String>,
    ledger: Option<RunView>,
    runs: Vec<RunView>,
    lrun: usize,
    docs: Vec<DocRow>,
    deletable: Vec<bool>,
    dsel: usize,
    status: Option<(String, bool)>,
    confirm: Option<(DocRow, Dialog)>,
    /// F-SDK-811b: the delete card after its answer, drawn until its exit is over; `now` is the host clock of the last event or frame.
    fading: Option<Dialog>,
    now: u64,
    scroll: ScrollArea,
    dscroll: ScrollArea,
    lscroll: ScrollArea,
    /// Where each document row was drawn last frame (top, height).
    dtops: Vec<(f32, f32)>,
    /// The selection in the model's answer (pointer drag, long press, Ctrl+C).
    sel: SelectableText,
}

impl RagApp {
    /// The app over a port; the documents folders are read in the background at once.
    pub fn new(port: Box<dyn RagPort>) -> RagApp {
        let mut app = RagApp::deferred(port);
        app.load();
        app
    }

    /// The documents folders are read now (a deferred app does it at its first heartbeat).
    fn load(&mut self) {
        self.loaded = true;
        self.indexing = true;
        self.port.start_index();
    }

    /// The app over a port that is not asked yet: the first heartbeat reads the documents folders. A WASM tile starts like this, because its door to the
    /// core opens with the first heartbeat, not while the module is being made.
    pub fn deferred(port: Box<dyn RagPort>) -> RagApp {
        let mut query = MultiLine::new(A_QUERY, "Search your documents");
        query.placeholder = "Search your documents…".into();
        query.enter = EnterMode::Send;
        query.min_rows = 1;
        query.max_rows = QUERY_ROWS;
        query.set_focus(true);
        RagApp {
            port,
            loaded: false,
            page: Page::Search,
            query,
            ask_mode: false,
            agentic: true,
            indexing: false,
            searching: false,
            researching: false,
            info: String::new(),
            hits: vec![],
            hit_tags: vec![],
            warnings: vec![],
            answer: None,
            error: None,
            ledger: None,
            runs: vec![],
            lrun: 0,
            docs: vec![],
            deletable: vec![],
            dsel: 0,
            status: None,
            confirm: None,
            fading: None,
            now: 0,
            scroll: ScrollArea::new(A_SCROLL),
            dscroll: ScrollArea::new(A_SCROLL + 2),
            lscroll: ScrollArea::new(A_SCROLL + 4),
            dtops: Vec::new(),
            sel: SelectableText::new(),
        }
    }

    /// An app over an empty knowledge base: what a host shows before it has the core.
    pub fn empty() -> RagApp {
        RagApp::new(Box::new(MemRag::empty()))
    }

    // ---- what a test reads
    pub fn page(&self) -> Page {
        self.page
    }
    pub fn results(&self) -> &[HitRow] {
        &self.hits
    }
    pub fn answer(&self) -> Option<&str> {
        self.answer.as_deref()
    }
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
    pub fn is_waiting(&self) -> bool {
        self.indexing || self.searching || self.researching
    }
    pub fn is_agentic(&self) -> bool {
        self.agentic
    }
    pub fn is_asking(&self) -> bool {
        self.ask_mode
    }
    pub fn ledger(&self) -> Option<&RunView> {
        self.ledger.as_ref()
    }
    pub fn hit_tags(&self) -> &[String] {
        &self.hit_tags
    }
    pub fn info(&self) -> &str {
        &self.info
    }
    pub fn docs(&self) -> &[DocRow] {
        &self.docs
    }
    pub fn chosen_doc(&self) -> usize {
        self.dsel
    }
    pub fn status(&self) -> Option<&(String, bool)> {
        self.status.as_ref()
    }
    pub fn confirming(&self) -> Option<&DocRow> {
        self.confirm.as_ref().map(|c| &c.0)
    }
    pub fn run_index(&self) -> usize {
        self.lrun
    }
    pub fn run_count(&self) -> usize {
        self.runs.len()
    }
    pub fn query_text(&self) -> String {
        self.query.text()
    }
    pub fn type_query(&mut self, t: &str) {
        self.query.set(t);
    }

    fn say(&mut self, text: impl Into<String>, ok: bool) {
        self.status = Some((text.into(), ok));
    }

    // ---- the jobs
    /// Run the question in the box (one at a time; an empty box asks nothing).
    pub fn submit(&mut self) {
        let q = self.query.text().trim().to_string();
        if q.is_empty() || self.searching || self.researching {
            return;
        }
        self.error = None;
        self.answer = None;
        self.hit_tags.clear();
        self.ledger = None;
        if self.ask_mode && self.agentic {
            self.hits.clear();
            self.warnings.clear();
            self.researching = true;
            self.port.start_research(&q);
            return;
        }
        self.searching = true;
        self.port.start_search(&q, self.ask_mode);
    }

    /// Take the jobs that finished.
    pub fn poll(&mut self) {
        for a in self.port.answers() {
            match a {
                Answered::Indexed(m) => {
                    self.info = m;
                    self.indexing = false;
                }
                Answered::Search(r) => {
                    self.searching = false;
                    match r {
                        Ok((a, hits, w)) => {
                            self.answer = a;
                            self.hits = hits;
                            self.warnings = w;
                        }
                        Err(e) => {
                            self.hits.clear();
                            self.error = Some(e);
                        }
                    }
                    self.scroll.to_top();
                }
                Answered::Research(l) => {
                    self.researching = false;
                    self.show_ledger(l);
                    self.scroll.to_top();
                }
            }
        }
    }

    /// The result rows of a finished run: its kept passages, each with where it came from.
    pub fn show_ledger(&mut self, l: RunView) {
        self.hits = l.hits();
        self.hit_tags = l.tags();
        self.warnings = l.warnings.clone();
        self.answer = Some(l.answer.clone());
        self.error = None;
        self.ledger = Some(l);
    }

    fn copy_hit(&mut self, i: usize) {
        if let Some(h) = self.hits.get(i) {
            let t = h.text.clone();
            self.port.copy(&t);
            self.say("Copied the passage.", true);
        }
    }

    fn copy_answer(&mut self) {
        if let Some(a) = self.answer.clone() {
            self.port.copy(&a);
            self.say("Copied the answer.", true);
        }
    }

    // ---- the pages
    pub fn open_documents(&mut self) {
        self.page = Page::Documents;
        self.status = None;
        self.query.set_focus(false);
        self.load_docs();
        self.dscroll.to_top();
    }

    pub fn load_docs(&mut self) {
        let mut v = self.port.docs();
        v.sort_by(|a, b| (a.ns != "shared", &a.title).cmp(&(b.ns != "shared", &b.title)));
        self.deletable = v.iter().map(|d| self.port.can_delete(d)).collect();
        self.docs = v;
        self.dsel = self.dsel.min(self.docs.len().saturating_sub(1));
    }

    pub fn open_evidence(&mut self) {
        let kept = self.port.runs();
        self.runs = self.ledger.iter().cloned().chain(kept.into_iter().filter(|k| self.ledger.as_ref().is_none_or(|l| l.run_id != k.run_id))).collect();
        self.lrun = 0;
        if self.runs.is_empty() {
            self.error = Some("No research has been run yet. Ask a question with Agentic on.".into());
            return;
        }
        self.page = Page::Evidence;
        self.query.set_focus(false);
        self.lscroll.to_top();
    }

    pub fn back_to_search(&mut self) {
        self.page = Page::Search;
        self.query.set_focus(true);
    }

    pub fn choose_doc(&mut self, i: usize) {
        self.dsel = i.min(self.docs.len().saturating_sub(1));
        if let Some(&(top, h)) = self.dtops.get(self.dsel) {
            self.dscroll.ensure_visible(top, h);
        }
    }

    pub fn ask_delete(&mut self) {
        let Some(d) = self.docs.get(self.dsel).cloned() else { return };
        if !self.deletable.get(self.dsel).copied().unwrap_or(false) {
            self.say("Only an administrator can delete shared documents.", false);
            return;
        }
        let dlg = Dialog::ask(A_CONFIRM, "Delete this document?", &format!("Delete \u{201c}{}\u{201d} from your documents?", d.title), "Delete", true);
        self.confirm = Some((d, dlg));
    }

    /// The card is answered: start its exit and keep it until `view` finds it closed.
    fn fade(&mut self, d: Dialog) {
        d.dismiss(self.now);
        self.fading = Some(d);
    }

    pub fn run_delete(&mut self) {
        let Some((d, dlg)) = self.confirm.take() else { return };
        self.fade(dlg);
        if !self.port.can_delete(&d) {
            self.say("You may not delete that document.", false);
            return;
        }
        match self.port.delete_doc(&d) {
            Ok(()) => {
                self.say(format!("Deleted {}.", d.title), true);
                self.load_docs();
            }
            Err(e) => self.say(format!("Could not remove it: {e}"), false),
        }
    }

    fn step_run(&mut self, d: i32) {
        let n = self.runs.len();
        self.lrun = (self.lrun as i32 + d).clamp(0, n.saturating_sub(1) as i32) as usize;
        self.lscroll.to_top();
    }

    fn confirm_event(&mut self, ev: &UiEvent) {
        match ev {
            UiEvent::Key(UiKey::Char('y')) | UiEvent::Key(UiKey::Enter) => return self.run_delete(),
            UiEvent::Key(UiKey::Char('n')) => {
                if let Some((_, d)) = self.confirm.take() {
                    self.fade(d);
                }
                return;
            }
            _ => {}
        }
        let r = match (ev, self.confirm.as_mut().map(|c| &mut c.1)) {
            (UiEvent::Action(a), Some(d)) if d.owns(*a) => d.action(*a),
            (UiEvent::Key(k), Some(d)) => d.key(*k),
            (UiEvent::KeyMod(k, m), Some(d)) => d.key_mod(*k, m.shift),
            (UiEvent::Pointer(p), Some(d)) => {
                d.pointer(p);
                DialogEvent::None
            }
            _ => DialogEvent::None,
        };
        match r {
            DialogEvent::Answer(id) if id == "confirm" => self.run_delete(),
            DialogEvent::Answer(_) | DialogEvent::Cancel => {
                if let Some((_, d)) = self.confirm.take() {
                    self.fade(d);
                }
            }
            _ => {}
        }
    }

    fn docs_event(&mut self, ev: &UiEvent) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc) | UiEvent::Action(A_BACK) => self.back_to_search(),
            UiEvent::KeyMod(UiKey::Char('o'), m) if m.ctrl => self.back_to_search(),
            UiEvent::Action(A_DELETE) | UiEvent::Key(UiKey::Char('d')) | UiEvent::Key(UiKey::Delete) => self.ask_delete(),
            UiEvent::Action(A_DISMISS) => self.status = None,
            UiEvent::Action(a) if (A_DOC..A_DOC + self.docs.len() as u32).contains(a) => self.choose_doc((*a - A_DOC) as usize),
            UiEvent::Key(UiKey::Up) => self.choose_doc(self.dsel.saturating_sub(1)),
            UiEvent::Key(UiKey::Down) => self.choose_doc(self.dsel + 1),
            UiEvent::Key(UiKey::PageUp) => self.choose_doc(self.dsel.saturating_sub(10)),
            UiEvent::Key(UiKey::PageDown) => self.choose_doc(self.dsel + 10),
            UiEvent::Key(UiKey::Home) => self.choose_doc(0),
            UiEvent::Key(UiKey::End) => self.choose_doc(usize::MAX),
            other => {
                self.dscroll.event(other);
            }
        }
        Flow::Stay
    }

    fn evidence_event(&mut self, ev: &UiEvent) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc) | UiEvent::Action(A_BACK) => self.back_to_search(),
            UiEvent::KeyMod(UiKey::Char('e'), m) if m.ctrl => self.back_to_search(),
            UiEvent::Action(A_OLDER) | UiEvent::Key(UiKey::Right) => self.step_run(1),
            UiEvent::Action(A_NEWER) | UiEvent::Key(UiKey::Left) => self.step_run(-1),
            other => {
                self.lscroll.event(other);
            }
        }
        Flow::Stay
    }

    /// The pointer and the keyboard of a selection in the answer: a drag with the mouse, a long press on a touch screen, Ctrl+C, a tap or Esc to clear it.
    /// Ctrl+A stays the question box's.
    fn selection_event(&mut self, ev: &UiEvent) -> bool {
        if matches!(ev, UiEvent::KeyMod(UiKey::Char(c), m) if m.ctrl && c.eq_ignore_ascii_case(&'a')) {
            return false;
        }
        match self.sel.event(ev) {
            SelEvent::None => false,
            SelEvent::Copy(t) => {
                let n = t.chars().count();
                self.port.copy(&t);
                self.say(format!("Copied {n} characters of the answer."), true);
                true
            }
            SelEvent::Changed | SelEvent::Selected { .. } => true,
        }
    }

    fn search_event(&mut self, ev: &UiEvent) -> Flow {
        if self.selection_event(ev) {
            return Flow::Stay;
        }
        match ev {
            UiEvent::KeyMod(UiKey::Char('o'), m) if m.ctrl => self.open_documents(),
            UiEvent::KeyMod(UiKey::Char('e'), m) if m.ctrl => self.open_evidence(),
            UiEvent::KeyMod(UiKey::Char('g'), m) if m.ctrl => self.toggle_agentic(),
            UiEvent::Action(A_DOCS) => self.open_documents(),
            UiEvent::Action(A_EVIDENCE) => self.open_evidence(),
            UiEvent::Action(A_AGENTIC) => self.toggle_agentic(),
            UiEvent::Action(A_MODE) | UiEvent::Key(UiKey::Tab) => self.ask_mode = !self.ask_mode,
            UiEvent::Action(A_RUN) => self.submit(),
            UiEvent::Action(A_COPY_ANSWER) => self.copy_answer(),
            UiEvent::Action(A_DISMISS) => self.status = None,
            UiEvent::Action(a) if (A_HIT..A_HIT + self.hits.len() as u32).contains(a) => self.copy_hit((*a - A_HIT) as usize),
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Key(UiKey::Up | UiKey::Down | UiKey::PageUp | UiKey::PageDown) | UiEvent::Wheel(_) | UiEvent::Gesture(_) | UiEvent::Pointer(_) => {
                self.scroll.event(ev);
            }
            UiEvent::Action(a) if self.scroll.owns(*a) => {
                self.scroll.event(ev);
            }
            other => match self.query.event(other) {
                Outcome::Submit(_) => self.submit(),
                Outcome::Copy(s) | Outcome::Cut(s) => self.port.copy(&s),
                _ => {}
            },
        }
        Flow::Stay
    }

    fn toggle_agentic(&mut self) {
        self.agentic = !self.agentic;
        if self.agentic {
            self.ask_mode = true;
        }
    }
}

impl RagApp {
    fn mode_word(&self) -> &'static str {
        if self.ask_mode {
            if self.agentic {
                "Ask the model (agentic)"
            } else {
                "Ask the model"
            }
        } else {
            "Search"
        }
    }

    fn draw_bar(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, at: (f32, f32, f32), tone: [u8; 4]) {
        c.rect(Rect::new(at.0, at.1 + m.gap(Space::Xs), m.em(BAR_EM), at.2 - BOTH_SIDES * m.gap(Space::Xs)), tone);
        let _ = th;
    }

    fn hit_height(&self, c: &mut dyn Canvas, m: &Metrics, h: &HitRow, w: f32) -> (f32, Vec<String>) {
        let (small, body) = (m.size(TypeRole::Small), m.size(TypeRole::Body));
        let pad = m.gap(Space::Md);
        let flat = h.text.replace('\n', " ");
        let lines: Vec<String> = wrap(c, small, TextStyle::Regular, &flat, (w - BOTH_SIDES * pad).max(0.0)).into_iter().take(HIT_LINES).collect();
        ((BOTH_SIDES * pad + m.leading(body) + lines.len() as f32 * m.leading(small)).max(m.min_target()), lines)
    }

    fn draw_main(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let (small, body) = (m.size(TypeRole::Small), m.size(TypeRole::Body));
        let (pad, gap) = (m.gap(Space::Md), m.gap(Space::Xs));
        let mut scroll = std::mem::replace(&mut self.scroll, ScrollArea::new(A_SCROLL));
        let mut sel = std::mem::take(&mut self.sel);
        let me: &RagApp = self;
        let mut empty_msg: Option<String> = None;
        if me.hits.is_empty() && me.error.is_none() && !me.searching && !me.researching && !me.indexing && me.answer.is_none() {
            empty_msg = Some("Type a question or keywords. Documents come from the documents folders (.txt, .md, …) and from external backends enabled in Settings.".to_string());
        }
        let folders = if empty_msg.is_some() { Some(me_folders(&mut *self.port)) } else { None };
        let me: &RagApp = self;
        let (hits, tags) = (me.hits.clone(), me.hit_tags.clone());
        scroll.draw(c, th, m, area, &mut |cc0, view| {
            let mut cc = HitClip::over(cc0, view, m.min_target());
            let c: &mut dyn Canvas = &mut cc;
            let mut y = 0.0;
            sel.begin((area.x, area.y - view.top), m);
            if me.searching || me.researching {
                let word = if me.researching { "researching…" } else if me.ask_mode { "thinking…" } else { "searching…" };
                c.text(0.0, y, small, th.cyan, word, TextStyle::Bold);
                y += m.leading(small) + gap;
            }
            if let Some(l) = &me.ledger {
                let t = fit(c, small, &l.summary, TextStyle::Regular, view.w);
                c.text(0.0, y, small, if l.agentic { accent(th) } else { th.amber }, &t, TextStyle::Regular);
                c.hit(Rect::new(0.0, y, view.w, m.leading(small)), Hit::new(0, "Run summary", Role::Text).with_value(l.summary.clone()));
                y += m.leading(small) + gap;
            }
            if let Some(e) = &me.error {
                for l in wrap(c, body, TextStyle::Regular, e, view.w).iter().take(WARN_LINES + 1) {
                    c.text(0.0, y, body, th.err, l, TextStyle::Regular);
                    y += m.leading(body);
                }
                c.hit(Rect::new(0.0, y - m.leading(body), view.w, m.leading(body)), Hit::new(0, "Problem", Role::Text).with_value(e.clone()));
                y += gap;
            }
            for w in me.warnings.iter().take(WARN_LINES) {
                let t = fit(c, small, &format!("⚠ {w}"), TextStyle::Regular, view.w);
                c.text(0.0, y, small, th.amber, &t, TextStyle::Regular);
                y += m.leading(small);
            }
            if let Some(a) = &me.answer {
                let lines = wrap(c, body, TextStyle::Regular, a, (view.w - BOTH_SIDES * pad).max(0.0));
                let h = BOTH_SIDES * pad + lines.len() as f32 * m.leading(body);
                let r = Rect::new(0.0, y, view.w, h);
                widgets::surface(c, th, m, r, th.card, Radius::Md, false);
                c.outline(r, m.radius(Radius::Md), m.tokens.focus_width(), accent(th));
                // a line that continues the one before it (a wrapped one) is copied with a space, a new paragraph with a line break
                let mut soft = Vec::new();
                for para in a.split('\n') {
                    soft.extend((0..wrap(c, body, TextStyle::Regular, para, (view.w - BOTH_SIDES * pad).max(0.0)).len()).map(|k| k > 0));
                }
                for (i, l) in lines.iter().enumerate() {
                    let at = (pad, y + pad + i as f32 * m.leading(body));
                    sel.line(c, th, at, body, TextStyle::Regular, l, soft.get(i).copied().unwrap_or(false));
                    c.text(at.0, at.1, body, th.text, l, TextStyle::Regular);
                }
                c.hit(r, Hit::new(0, "Answer", Role::Text).with_value(a.clone()));
                y += h + gap;
                let spec = ButtonSpec::new("Copy answer", A_COPY_ANSWER, false);
                let bw = widgets::button_width(c, m, spec.label);
                widgets::button_with(c, th, m, Rect::new(0.0, y, bw.min(view.w), m.control_h()), &spec);
                y += m.control_h() + gap;
            }
            for (i, h) in hits.iter().enumerate() {
                let (rh, lines) = me.hit_height(c, m, h, view.w);
                let r = Rect::new(0.0, y, view.w, rh);
                if y + rh >= view.top && y <= view.top + view.h {
                    widgets::surface(c, th, m, r, th.card, Radius::Sm, false);
                    me.draw_bar(c, th, m, (r.x, r.y, r.h), if h.ns.starts_with("ext:") { th.magenta } else { accent(th) });
                    let origin = if let Some(e) = h.ns.strip_prefix("ext:") { e.to_string() } else { "local".to_string() };
                    let tag = match tags.get(i) {
                        Some(t) => t.clone(),
                        None => format!("{origin} · keyword {:.1} · vector {:.2}", h.bm25, h.vector),
                    };
                    let src = if h.source.is_empty() { &h.title } else { &h.source };
                    let tw = c.measure(small, &tag, TextStyle::Regular).min(view.w / BOTH_SIDES);
                    let title = fit(c, body, &format!("[{}] {}", i + 1, src), TextStyle::Bold, (view.w - BOTH_SIDES * pad - tw - pad).max(0.0));
                    c.text(pad, r.y + pad, body, accent(th), &title, TextStyle::Bold);
                    let tagf = fit(c, small, &tag, TextStyle::Regular, tw);
                    c.text(r.right() - pad - tw, r.y + pad + (m.leading(body) - small) / BOTH_SIDES, small, if origin == "local" { th.ok } else { th.magenta }, &tagf, TextStyle::Regular);
                    for (k, l) in lines.iter().enumerate() {
                        c.text(pad, r.y + pad + m.leading(body) + k as f32 * m.leading(small), small, if k == 0 { th.text } else { th.muted }, l, TextStyle::Regular);
                    }
                    c.hit(r, Hit::new(A_HIT + i as u32, format!("Passage {} from {src}", i + 1), Role::ListItem).with_value(h.text.clone()));
                }
                y += rh + gap;
            }
            if let (Some(msg), Some(folders)) = (&empty_msg, &folders) {
                for l in wrap(c, body, TextStyle::Regular, msg, view.w) {
                    c.text(0.0, y, body, th.dim, &l, TextStyle::Regular);
                    y += m.leading(body);
                }
                let t = fit(c, small, folders, TextStyle::Regular, view.w);
                c.text(0.0, y + gap, small, th.muted, &t, TextStyle::Regular);
                y += m.leading(small) + gap;
            }
            y
        });
        self.scroll = scroll;
        self.sel = sel;
    }

    fn draw_docs(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let (small, body) = (m.size(TypeRole::Small), m.size(TypeRole::Body));
        let (pad, gap) = (m.gap(Space::Md), m.gap(Space::Xs));
        let rh = (BOTH_SIDES * pad + m.leading(body) + m.leading(small)).max(m.min_target());
        let mut dscroll = std::mem::replace(&mut self.dscroll, ScrollArea::new(A_SCROLL + 2));
        let mut tops = Vec::new();
        if self.docs.is_empty() {
            c.text(area.x, area.y, body, th.dim, "No documents yet. Put .txt or .md files in the documents folder and open RAG again.", TextStyle::Regular);
        }
        let me: &RagApp = self;
        dscroll.draw(c, th, m, area, &mut |cc0, view| {
            let mut cc = HitClip::over(cc0, view, m.min_target());
            let c: &mut dyn Canvas = &mut cc;
            let mut y = 0.0;
            for (i, d) in me.docs.iter().enumerate() {
                tops.push((y, rh));
                if y + rh >= view.top && y <= view.top + view.h {
                    let on = i == me.dsel;
                    let r = Rect::new(0.0, y, view.w, rh);
                    widgets::surface(c, th, m, r, if on { th.card_sel } else { th.card }, Radius::Sm, false);
                    if on {
                        c.outline(r, m.radius(Radius::Sm), m.tokens.focus_width(), th.accent);
                    }
                    me.draw_bar(c, th, m, (r.x, r.y, r.h), if d.ns == "shared" { th.cyan } else { accent(th) });
                    let tag = format!("{}{} · {} passage{}", if d.is_sample() { "SAMPLE · " } else { "" }, if d.ns == "shared" { "shared" } else { "mine" }, d.chunks, if d.chunks == 1 { "" } else { "s" });
                    let title = fit(c, body, &d.title, TextStyle::Bold, (view.w - BOTH_SIDES * pad).max(0.0));
                    c.text(pad, r.y + pad, body, th.text, &title, TextStyle::Bold);
                    c.text(pad, r.y + pad + m.leading(body), small, if d.is_sample() { th.amber } else { th.muted }, &tag, TextStyle::Regular);
                    c.hit(r, Hit::new(A_DOC + i as u32, d.title.clone(), Role::ListItem).with_state(if on { Hit::SELECTED } else { 0 }).with_value(tag));
                }
                y += rh + gap;
            }
            y
        });
        self.dscroll = dscroll;
        self.dtops = tops;
    }

    fn draw_evidence(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let Some(l) = self.runs.get(self.lrun).cloned() else { return };
        let (small, body) = (m.size(TypeRole::Small), m.size(TypeRole::Body));
        let mut y = area.y;
        let t = fit(c, small, &l.summary, TextStyle::Bold, area.w);
        c.text(area.x, y, small, if l.agentic { accent(th) } else { th.amber }, &t, TextStyle::Bold);
        c.hit(Rect::new(area.x, y, area.w, m.leading(small)), Hit::new(0, "Run summary", Role::Text).with_value(l.summary.clone()));
        y += m.leading(small) + m.gap(Space::Sm);
        let room = Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0));
        let mut lscroll = std::mem::replace(&mut self.lscroll, ScrollArea::new(A_SCROLL + 4));
        lscroll.draw(c, th, m, room, &mut |cc0, view| {
            let mut cc = HitClip::over(cc0, view, m.min_target());
            let c: &mut dyn Canvas = &mut cc;
            let mut y = 0.0;
            for (i, line) in l.lines.iter().enumerate() {
                // the question and the summary are shown above, so they are skipped here
                if i == 0 {
                    continue;
                }
                let head = !line.starts_with(' ') && !line.starts_with('[') && !line.starts_with("note");
                for r in wrap(c, body, TextStyle::Regular, line, view.w) {
                    if y + m.leading(body) >= view.top && y <= view.top + view.h {
                        c.text(0.0, y, body, if head { th.text } else { th.muted }, &r, if head { TextStyle::Bold } else { TextStyle::Regular });
                    }
                    y += m.leading(body);
                }
            }
            c.hit(Rect::new(0.0, 0.0, view.w, y.max(m.leading(body))), Hit::new(0, format!("Evidence of run {}", l.run_id), Role::Text).with_value(l.lines.join("\n")));
            y
        });
        self.lscroll = lscroll;
    }
}

fn me_folders(port: &mut dyn RagPort) -> String {
    port.docs_folders()
}

impl UiApp for RagApp {
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "RAG".into()
    }

    fn hint(&self) -> String {
        match self.page {
            Page::Search => HINT.into(),
            Page::Documents => "↑↓ choose · d delete (asks first) · Esc back to the search".into(),
            Page::Evidence => "← → other runs · ↑↓ scroll · Esc back to the search".into(),
        }
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    /// F-SDK-7495: F6 and Ctrl+Tab walk the buttons (the plain Tab belongs to the field or the page here).
    fn wants_walk_keys(&self) -> bool {
        true
    }

    fn wants_keyboard(&self) -> bool {
        self.page == Page::Search && self.confirm.is_none() && self.query.wants_keyboard()
    }

    fn wants_all_keys(&self) -> bool {
        true
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.now = cx.now_ms;
        if !self.loaded && matches!(ev, UiEvent::Tick) {
            self.load();
        }
        if matches!(ev, UiEvent::Tick) {
            self.poll();
            self.query.event(ev);
            return Flow::Stay;
        }
        let flow = if self.confirm.is_some() {
            self.confirm_event(ev);
            Flow::Stay
        } else {
            match self.page {
                Page::Search => self.search_event(ev),
                Page::Documents => self.docs_event(ev),
                Page::Evidence => self.evidence_event(ev),
            }
        };
        self.poll();
        flow
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = cx.colors_with_accent(accent(cx.colors()));
        let m = cx.metrics();
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        let g = m.gutter();
        let (x, width) = (g, (w - 2.0 * g).max(0.0));
        let gap = m.gap(Space::Md);
        let (small, large) = (m.size(TypeRole::Small), m.size(TypeRole::Large));
        let mut y = gap;
        match self.page {
            Page::Search => {
                let ext = self.port.external_backends();
                let info = if self.indexing { "indexing documents…".to_string() } else { self.info.clone() };
                let info = format!("{info}{}   mode: {}", if ext > 0 { format!(" · {ext} external backend(s)") } else { String::new() }, self.mode_word());
                let t = fit(c, small, &info, TextStyle::Regular, width);
                c.text(x, y, small, th.muted, &t, TextStyle::Regular);
                c.hit(Rect::new(x, y, width, m.leading(small)), Hit::new(0, "Status", Role::Text).with_value(info));
                y += m.leading(small) + m.gap(Space::Xs);
                let top = vec![
                    ButtonSpec { key_hint: Some("Ctrl+O"), ..ButtonSpec::new("Documents", A_DOCS, false) },
                    ButtonSpec { key_hint: Some("Ctrl+E"), ..ButtonSpec::new("Evidence", A_EVIDENCE, false) },
                    ButtonSpec { key_hint: Some("Ctrl+G"), ..ButtonSpec::new(if self.agentic { "Agentic: on" } else { "Agentic: off" }, A_AGENTIC, self.agentic) },
                ];
                y = widgets::button_flow(c, &th, &m, Rect::new(x, y, width, h), &top).bottom + gap;
                let qh = self.query.height(c, &m, width);
                self.query.draw(c, &th, &m, Rect::new(x, y, width, qh));
                y += qh + m.gap(Space::Xs);
                let mode = if self.ask_mode { "⇄ Search" } else { "⇄ Ask" };
                let bottom = vec![
                    ButtonSpec { enabled: !self.searching && !self.researching, key_hint: Some("Enter"), ..ButtonSpec::new(if self.ask_mode { "Ask" } else { "Search" }, A_RUN, true) },
                    ButtonSpec { key_hint: Some("Tab"), ..ButtonSpec::new(mode, A_MODE, false) },
                ];
                y = widgets::button_flow(c, &th, &m, Rect::new(x, y, width, h), &bottom).bottom + gap;
                if let Some((text, good)) = self.status.clone() {
                    let t = fit(c, small, &text, TextStyle::Regular, width);
                    c.text(x, y, small, if good { th.ok } else { th.err }, &t, TextStyle::Regular);
                    c.hit(Rect::new(x, y, width, m.leading(small).max(m.min_target())), Hit::new(A_DISMISS, "Dismiss message", Role::Button).with_value(text));
                    y += m.leading(small) + gap;
                }
                self.draw_main(c, &th, &m, Rect::new(x, y, width, (h - y - g).max(0.0)));
            }
            Page::Documents => {
                let t = format!("Your documents ({})", self.docs.len());
                c.text(x, y, large, th.text, &t, TextStyle::Bold);
                y += m.leading(large) + m.gap(Space::Xs);
                let t = fit(c, small, "These are what the assistant can search. Delete the ones you do not need; samples are marked.", TextStyle::Regular, width);
                c.text(x, y, small, th.muted, &t, TextStyle::Regular);
                y += m.leading(small) + gap;
                let can = self.deletable.get(self.dsel).copied().unwrap_or(false);
                let specs = vec![ButtonSpec { enabled: !self.docs.is_empty(), danger: true, key_hint: Some("d"), ..ButtonSpec::new("Delete", A_DELETE, false) }, ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Back to search", A_BACK, true) }];
                let _ = can;
                y = widgets::button_flow(c, &th, &m, Rect::new(x, y, width, h), &specs).bottom + gap;
                if let Some((text, good)) = self.status.clone() {
                    let t = fit(c, small, &text, TextStyle::Regular, width);
                    c.text(x, y, small, if good { th.ok } else { th.err }, &t, TextStyle::Regular);
                    c.hit(Rect::new(x, y, width, m.leading(small).max(m.min_target())), Hit::new(A_DISMISS, "Dismiss message", Role::Button).with_value(text));
                    y += m.leading(small) + gap;
                }
                self.draw_docs(c, &th, &m, Rect::new(x, y, width, (h - y - g).max(0.0)));
            }
            Page::Evidence => {
                let t = format!("Evidence ledger · run {} of {}", self.lrun + 1, self.runs.len());
                c.text(x, y, large, th.text, &t, TextStyle::Bold);
                y += m.leading(large) + m.gap(Space::Xs);
                let specs = vec![
                    ButtonSpec { enabled: self.lrun + 1 < self.runs.len(), key_hint: Some("→"), ..ButtonSpec::new("Older", A_OLDER, false) },
                    ButtonSpec { enabled: self.lrun > 0, key_hint: Some("←"), ..ButtonSpec::new("Newer", A_NEWER, false) },
                    ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Back", A_BACK, true) },
                ];
                y = widgets::button_flow(c, &th, &m, Rect::new(x, y, width, h), &specs).bottom + gap;
                self.draw_evidence(c, &th, &m, Rect::new(x, y, width, (h - y - g).max(0.0)));
            }
        }
        if let Some((_, d)) = &self.confirm {
            d.run(cx.now_ms);
            d.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h));
        }
        self.now = cx.now_ms;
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
mod tests;
