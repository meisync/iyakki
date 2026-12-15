//! LEARN as an SDK app (migration of the native tile to the UI SDK, owner decision 2026-11-26): the study plans and quizzes the chat makes (`docs/STUDY.md`), as a
//! `UiApp` over a [`LearnPort`]. It does what the LEARN tile (`iyakki-tile-learn`) does for plans and quizzes; the written lessons are the row F-SDK-1041.
//!
//! * Two tabs, Plans and Quizzes, over the store the chat's `study_*` and `quiz_*` tools use: a plan made in the chat is here (the app looks again every two
//!   seconds), and a session ticked here is seen by the chat.
//! * A plan: its sessions with date, time and length; tick a session done, put the whole plan in the calendar (and take it out again), save it as a PDF, delete it
//!   (asked first, in a Material dialog).
//! * A quiz, one question at a time: **the answer key is never drawn before the person has answered that question.** The port's rule scores (`score`); a question the
//!   person reports as wrong stops counting and the percent is worked out over the rest. The result lists every question; a PDF may carry the key on a page of its own.
//! * The app reads no file, reaches no calendar and writes no PDF itself: all of it is the port's.
//!
//! Keys: Left / Right change tab, Up / Down choose, Enter opens or picks, Space ticks a session, a-f or 1-6 pick an option, n or Enter goes on, r reports a question,
//! c calendar, p PDF, k the answer key page, x delete, Esc goes back. Every colour is the Look's, every size the skin's; every list scrolls by wheel, trackpad, a finger
//! and keys.

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::hitclip::HitClip;
use iyakki_ui_sdk::learn::{last_line, plan_line, score, Export, LearnPort, MemLearn, Plan, Quiz};
use iyakki_ui_sdk::lesson::LessonPort;
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::tabs::TabStrip;
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::{Radius, Space};
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

mod lessonpage;
pub use lessonpage::{tool_specs as lesson_tool_specs, LessonPage, Out as LessonOut};

#[cfg(feature = "tile")]
pub mod core_port;
#[cfg(all(target_arch = "wasm32", feature = "tile"))]
mod guest;

/// `tile.wasm`: the wasm32 build of this app (`cargo build --release --lib --target wasm32-unknown-unknown -p iyakki-app-learn --features tile`, recorded in
/// `tile.wasm.sha256`), the module the browser host serves as the LEARN tile (F-SDK-2487). `tests/wasm32_guest.rs` builds it again and checks it behaves.
#[cfg(not(target_arch = "wasm32"))]
pub const TILE_WASM: &[u8] = include_bytes!("../tile.wasm");

/// The capabilities the tile asks for (the same as `tile_caps` in `app.toml`): the browser tile host serves the `learn` domain (`tilelearn.rs`) and the dock.
pub const TILE_CAPS: [&str; 2] = ["learn", "dock"];

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "learn";

/// The colour of the tile: the Look's amber (the older tile's yellow), so no colour is written here.
pub fn accent(th: &Theme) -> [u8; 4] {
    th.amber
}

pub const HINT: &str = "←→ tab · ↑↓ choose · Enter open · p PDF · x delete · Esc back";

/// Every key and click, one per line (the help popup).
pub const HELP: [&str; 5] = [
    "LEARN holds your study plans and quizzes. Ask the assistant in the chat to make them (\"plan 21 days to learn programming basics\", \"quiz me with 10 questions on the solar system\"); they appear here, and what you tick or answer here the chat knows too.",
    "Plans: Enter opens a plan. p saves the plan (syllabus and day list) as a PDF in Downloads. In a plan, Space ticks the chosen session done; c adds the whole plan to the calendar, or takes it out again; x asks, then deletes it and its calendar events.",
    "Quizzes: Enter starts. Pick an option with a to f, 1 to 6, the arrows and Enter, or a tap. You see right or wrong and why, then Next. The answers are not shown before you answer.",
    "The score is worked out by the program, not by the assistant. If a question or its answer looks wrong, press r (Report a wrong question): it stops counting, and the percent is worked out over the rest.",
    "Written lessons: open a plan, choose a day and press l (Open the lesson). Write lesson sends the day's topic to the writing model you chose; the lesson is kept so it opens again with no model. Ask a question about it, have it read aloud, save it as a PDF, mark the day done.",
];

// ---- action numbers (a hit region's action)
const A_BACK: u32 = 1;
const A_CAL: u32 = 2;
const A_UNCAL: u32 = 3;
const A_DELETE: u32 = 4;
const A_PDF: u32 = 5;
const A_PDF_KEY: u32 = 6;
const A_START: u32 = 7;
const A_NEXT: u32 = 8;
const A_REPORT: u32 = 9;
const A_AGAIN: u32 = 10;
const A_STOP: u32 = 11;
const A_DISMISS: u32 = 12;
const A_TICK: u32 = 13;
const A_LESSON: u32 = 14;
const A_TABS: u32 = 100;
const A_SCROLL: u32 = 120;
const A_DIALOG: u32 = 140;
/// Row `i` of a list is `A_ROW + i`; session `i` of a plan `A_SESS + i`; option `i` of a question `A_OPT + i`; question `i` of a result `A_RES + i`.
const A_ROW: u32 = 1000;
const A_SESS: u32 = 2000;
const A_OPT: u32 = 3000;
const A_RES: u32 = 4000;

// ---- named proportions
const BOTH_SIDES: f32 = 2.0;
/// The most lines of a message under the tabs.
const MESSAGE_LINES: usize = 3;
/// How often the store is looked at again (the chat may have changed it), in the host's milliseconds.
const REFRESH_MS: u64 = 2000;
/// The largest option number a key picks (1 to 6, a to f).
const MAX_KEY_OPTIONS: usize = 6;

/// A quiz being taken.
#[derive(Clone, Debug)]
pub struct Run {
    pub id: String,
    pub idx: usize,
    pub picks: Vec<Option<usize>>,
    /// The highlighted option (keys Up / Down, Enter picks it).
    pub cursor: usize,
    /// The current question has been answered: the key and the explanation are shown.
    pub answered: bool,
}

/// What the page shows.
#[derive(Clone, Debug)]
pub enum View {
    List,
    Plan(String),
    Quiz(Run),
    /// The result of the latest attempt at a quiz, with the row chosen for reporting.
    Result(String, usize),
}

/// What the dialog asks.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Confirm {
    Plan(String),
    Quiz(String),
}

/// A button of a page: its words, action, whether it is the main one, whether it destroys, and its key.
struct Btn {
    label: String,
    action: u32,
    primary: bool,
    danger: bool,
    key: Option<&'static str>,
}

fn btn(label: &str, action: u32, primary: bool, key: Option<&'static str>) -> Btn {
    Btn { label: label.into(), action, primary, danger: false, key }
}

pub struct LearnApp {
    /// The port has been asked for the store (a deferred app does it at its first heartbeat).
    loaded: bool,
    port: Box<dyn LearnPort>,
    plans: Vec<Plan>,
    quizzes: Vec<Quiz>,
    tabs: TabStrip,
    view: View,
    /// The row chosen in each tab's list.
    sel: [usize; 2],
    sel_session: usize,
    msg: Option<(String, bool)>,
    dlg: Option<Dialog>,
    /// F-SDK-811b: the delete card after its answer, drawn until its exit is over; `now` is the host clock of the last event or frame.
    fading: Option<Dialog>,
    now: u64,
    confirm: Option<Confirm>,
    /// Put the answer key on its own page in a quiz PDF (off until switched on).
    pdf_key: bool,
    scroll: ScrollArea,
    /// Where each row was drawn last frame (top, height) in content coordinates, so a key can keep the chosen one in view.
    tops: Vec<(f32, f32)>,
    last_ms: Option<u64>,
    /// The port of the written lessons (a host that has none shows plans and quizzes only) and the lesson page that is open.
    lessons: Option<Box<dyn LessonPort>>,
    lesson: Option<LessonPage>,
}

impl LearnApp {
    /// The app over a port; the store is read once now.
    pub fn new(port: Box<dyn LearnPort>) -> LearnApp {
        let mut app = LearnApp::deferred(port);
        app.load();
        app
    }

    /// Read the plans and the quizzes now.
    fn load(&mut self) {
        self.loaded = true;
        self.plans = self.port.plans();
        self.quizzes = self.port.quizzes();
    }

    /// The app over a port that is not asked yet: the first heartbeat reads the store. A WASM tile starts like this, because its door to the core opens
    /// with the first event, not while the module is being made.
    pub fn deferred(port: Box<dyn LearnPort>) -> LearnApp {
        LearnApp {
            loaded: false,
            port,
            plans: Vec::new(),
            quizzes: Vec::new(),
            tabs: TabStrip::tabs(A_TABS, &["Plans", "Quizzes"]),
            view: View::List,
            sel: [0; 2],
            sel_session: 0,
            msg: None,
            dlg: None,
            fading: None,
            now: 0,
            confirm: None,
            pdf_key: false,
            scroll: ScrollArea::new(A_SCROLL),
            tops: Vec::new(),
            last_ms: None,
            lessons: None,
            lesson: None,
        }
    }

    /// The same app with the written lessons: the port that writes them with the person's model and keeps them.
    pub fn with_lessons(mut self, port: Box<dyn LessonPort>) -> LearnApp {
        self.lessons = Some(port);
        self
    }

    /// The lesson page that is open, for a test.
    pub fn lesson_page(&self) -> Option<&LessonPage> {
        self.lesson.as_ref()
    }

    /// Whether this app writes lessons (it was given a lesson port).
    pub fn has_lessons(&self) -> bool {
        self.lessons.is_some()
    }

    /// Open the lesson page of day `n` (1-based) of a plan; nothing is written until the person asks.
    pub fn open_lesson(&mut self, plan: &str, n: usize) -> Result<(), String> {
        let Some(port) = self.lessons.as_mut() else { return Err("This LEARN has no written lessons.".into()) };
        let Some(p) = self.plans.iter().find(|p| p.id == plan) else { return Err("There is no such plan.".into()) };
        if n == 0 || n > p.sessions.len() {
            return Err(format!("This plan has days 1 to {}.", p.sessions.len()));
        }
        let s = &p.sessions[n - 1];
        let goals = iyakki_ui_sdk::lesson::goals(p, n);
        let page = LessonPage::open(port.as_mut(), plan, n, p.sessions.len(), &p.topic, &s.title, goals, s.done);
        self.lesson = Some(page);
        self.dlg = None;
        self.confirm = None;
        Ok(())
    }

    /// What a lesson page's event decided: close it, or go to another day.
    fn lesson_out(&mut self, out: LessonOut) {
        match out {
            LessonOut::Stay => {}
            LessonOut::Close => {
                self.lesson = None;
                self.reload();
            }
            LessonOut::Day(n) => {
                let plan = self.lesson.as_ref().map(|l| l.plan.clone()).unwrap_or_default();
                if let Err(e) = self.open_lesson(&plan, n) {
                    self.say(e, false);
                }
            }
        }
    }

    /// The tools of the lesson page (they are listed always; a call with no page open says so).
    fn lesson_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        if tool == "learn_lesson_open" {
            let plan = args.str("plan").ok_or("the plan's id is needed")?.to_string();
            let day = args.uint("day").ok_or("the day is needed")?;
            self.open_lesson(&plan, usize::try_from(day).unwrap_or(0))?;
            return Ok(format!("The lesson page of day {day} is open."));
        }
        if tool == "learn_lesson_day" {
            let (n, sessions) = self.lesson.as_ref().map(|l| (l.n, l.sessions)).ok_or("No lesson page is open.")?;
            let to = match args.str("which").map(|w| w.trim().to_lowercase()).as_deref() {
                Some("next") if n < sessions => n + 1,
                Some("previous") if n > 1 => n - 1,
                Some("next" | "previous") => return Err(format!("This plan has days 1 to {sessions}.")),
                _ => return Err("which is previous or next".into()),
            };
            self.lesson_out(LessonOut::Day(to));
            return Ok(format!("The lesson page of day {to} is open."));
        }
        let (Some(page), Some(port)) = (self.lesson.as_mut(), self.lessons.as_mut()) else { return Err("No lesson page is open: open one of a plan's days first.".into()) };
        page.tool(port.as_mut(), tool, &args)
    }

    /// An app over the in-memory store with nothing in it: what a host shows before it has the core.
    pub fn empty() -> LearnApp {
        LearnApp::new(Box::new(MemLearn::empty()))
    }

    // ---- what a test reads
    pub fn view_state(&self) -> &View {
        &self.view
    }
    pub fn plans(&self) -> &[Plan] {
        &self.plans
    }
    pub fn quizzes(&self) -> &[Quiz] {
        &self.quizzes
    }
    pub fn tab(&self) -> usize {
        self.tabs.selected()
    }
    pub fn selected(&self) -> usize {
        self.sel[self.tabs.selected()]
    }
    pub fn selected_session(&self) -> usize {
        self.sel_session
    }
    pub fn message(&self) -> Option<&(String, bool)> {
        self.msg.as_ref()
    }
    pub fn asking_to_delete(&self) -> bool {
        self.confirm.is_some()
    }
    pub fn pdf_key(&self) -> bool {
        self.pdf_key
    }

    fn say(&mut self, m: impl Into<String>, ok: bool) {
        self.msg = Some((m.into(), ok));
    }

    fn plan(&self, id: &str) -> Option<&Plan> {
        self.plans.iter().find(|p| p.id == id)
    }

    fn quiz(&self, id: &str) -> Option<&Quiz> {
        self.quizzes.iter().find(|q| q.id == id)
    }

    /// Read the store again: the chat may have made or changed things since.
    pub fn reload(&mut self) {
        self.plans = self.port.plans();
        self.quizzes = self.port.quizzes();
        self.sel[0] = self.sel[0].min(self.plans.len().saturating_sub(1));
        self.sel[1] = self.sel[1].min(self.quizzes.len().saturating_sub(1));
        // what the open page shows may be gone (deleted from the chat)
        let gone = match &self.view {
            View::Plan(id) => self.plan(id).is_none(),
            View::Quiz(r) => self.quiz(&r.id).is_none_or(|q| r.idx >= q.questions.len()),
            View::Result(id, _) => self.quiz(id).is_none(),
            View::List => false,
        };
        if self.lesson.as_ref().is_some_and(|l| self.plan(&l.plan).is_none()) {
            self.lesson = None;
        }
        if gone {
            self.view = View::List;
            self.dlg = None;
            self.confirm = None;
            self.say("That item was deleted.", false);
        }
    }

    fn go_list(&mut self) {
        self.view = View::List;
        self.scroll.to_top();
    }

    fn set_tab(&mut self, i: usize) {
        self.tabs.set_selected(i);
        self.view = View::List;
        self.scroll.to_top();
    }

    fn tab_changed(&mut self) {
        if let Some(i) = self.tabs.take_changed() {
            self.set_tab(i);
        }
    }

    // ---- opening

    fn open_selected(&mut self) {
        self.scroll.to_top();
        if self.tabs.selected() == 0 {
            if let Some(p) = self.plans.get(self.sel[0]) {
                self.sel_session = p.next_index().unwrap_or(0);
                self.view = View::Plan(p.id.clone());
            }
        } else {
            self.start_quiz();
        }
    }

    fn start_quiz(&mut self) {
        if let Some(q) = self.quizzes.get(self.sel[1]) {
            self.scroll.to_top();
            self.view = View::Quiz(Run { id: q.id.clone(), idx: 0, picks: vec![None; q.questions.len()], cursor: 0, answered: false });
        }
    }

    // ---- the quiz

    fn pick(&mut self, opt: usize) {
        let View::Quiz(r) = &mut self.view else { return };
        let Some(q) = self.quizzes.iter().find(|q| q.id == r.id) else { return };
        let Some(qu) = q.questions.get(r.idx) else { return };
        if r.answered || opt >= qu.options.len() {
            return;
        }
        r.picks[r.idx] = Some(opt);
        r.cursor = opt;
        r.answered = true;
    }

    fn next(&mut self) {
        let View::Quiz(r) = &mut self.view else { return };
        if !r.answered {
            return;
        }
        let Some(total) = self.quizzes.iter().find(|q| q.id == r.id).map(|q| q.questions.len()) else { return };
        self.scroll.to_top();
        if r.idx + 1 < total {
            r.idx += 1;
            r.cursor = 0;
            r.answered = false;
            return;
        }
        let (id, picks) = (r.id.clone(), r.picks.clone());
        match self.port.record_attempt(&id, &picks) {
            Ok(()) => {
                self.reload();
                self.view = View::Result(id, 0);
            }
            Err(e) => self.say(e, false),
        }
    }

    /// Report (or take back the report of) question `q` of quiz `id`.
    fn report(&mut self, id: &str, q: usize) {
        let Some(was) = self.quiz(id).and_then(|x| x.questions.get(q)).map(|x| x.flagged) else { return };
        match self.port.flag_question(id, q, !was) {
            Ok(()) => {
                self.reload();
                self.say(if was { "Report taken back: the question counts again." } else { "Reported. This question no longer counts in the score." }, true);
            }
            Err(e) => self.say(e, false),
        }
    }

    // ---- plans

    fn toggle_session(&mut self, i: usize) {
        let View::Plan(id) = &self.view else { return };
        let id = id.clone();
        let Some(done) = self.plan(&id).and_then(|p| p.sessions.get(i)).map(|s| s.done) else { return };
        self.sel_session = i;
        if let Err(e) = self.port.set_done(&id, i + 1, !done) {
            self.say(e, false);
        }
        self.reload();
    }

    fn calendar(&mut self, add: bool) {
        let View::Plan(id) = &self.view else { return };
        let id = id.clone();
        let r = if add { self.port.to_calendar(&id).map(|n| format!("Added {n} sessions to the calendar.")) } else { self.port.calendar_remove(&id).map(|n| format!("Removed {n} events from the calendar.")) };
        match r {
            Ok(m) => self.say(m, true),
            Err(e) => self.say(e, false),
        }
        self.reload();
    }

    /// Write the open plan, quiz result or the chosen row of a list as a PDF in the person's Downloads, with the same code the chat's `study_export_pdf` uses.
    pub fn export_pdf(&mut self) {
        let item = match &self.view {
            View::Plan(id) => Some(Export::Plan(id.clone())),
            View::Result(id, _) => Some(Export::Quiz { id: id.clone(), key: self.pdf_key }),
            // while a quiz is being taken the key must not leave the page
            View::Quiz(_) => None,
            View::List if self.tabs.selected() == 0 => self.plans.get(self.sel[0]).map(|p| Export::Plan(p.id.clone())),
            View::List => self.quizzes.get(self.sel[1]).map(|q| Export::Quiz { id: q.id.clone(), key: self.pdf_key }),
        };
        let Some(item) = item else {
            self.say("There is nothing to put in a PDF here yet.", false);
            return;
        };
        match self.port.export_pdf(&item) {
            Ok(m) => self.say(m, true),
            Err(e) => self.say(e, false),
        }
    }

    fn toggle_pdf_key(&mut self) {
        self.pdf_key = !self.pdf_key;
        self.say(if self.pdf_key { "Quiz PDFs will have the answer key on a page of their own." } else { "Quiz PDFs will not show the answers." }, true);
    }

    // ---- deleting

    /// Ask before deleting the open plan, or the chosen plan or quiz of a list.
    pub fn ask_delete(&mut self) {
        let (c, what, name) = match (&self.view, self.tabs.selected()) {
            (View::Plan(id), _) => match self.plan(id) {
                Some(p) => (Confirm::Plan(id.clone()), "plan", p.topic.clone()),
                None => return,
            },
            (View::List, 0) => match self.plans.get(self.sel[0]) {
                Some(p) => (Confirm::Plan(p.id.clone()), "plan", p.topic.clone()),
                None => return,
            },
            (View::List, _) => match self.quizzes.get(self.sel[1]) {
                Some(q) => (Confirm::Quiz(q.id.clone()), "quiz", q.topic.clone()),
                None => return,
            },
            (View::Result(id, _), _) => match self.quiz(id) {
                Some(q) => (Confirm::Quiz(id.clone()), "quiz", q.topic.clone()),
                None => return,
            },
            _ => return,
        };
        let more = if what == "plan" { " Its events leave the calendar too." } else { " Its scores go with it." };
        self.dlg = Some(Dialog::ask(A_DIALOG, &format!("Delete this {what}?"), &format!("Delete the {what} \"{name}\"?{more}"), "Delete", true));
        self.confirm = Some(c);
    }

    /// The card is answered: start its exit and keep it until `view` finds it closed.
    fn fade_dialog(&mut self) {
        if let Some(d) = self.dlg.take() {
            // no running clock (0): no transition, the card is dropped at once
            if self.now > 0 {
                d.dismiss(self.now);
                self.fading = Some(d);
            }
        }
    }

    fn cancel_confirm(&mut self) {
        self.confirm = None;
        self.fade_dialog();
    }

    /// The person said yes to the question.
    pub fn run_confirmed(&mut self) {
        self.fade_dialog();
        let r = match self.confirm.take() {
            Some(Confirm::Plan(id)) => self.port.delete_plan(&id).map(|_| "Plan deleted."),
            Some(Confirm::Quiz(id)) => self.port.delete_quiz(&id).map(|_| "Quiz deleted."),
            None => return,
        };
        match r {
            Ok(m) => {
                self.go_list();
                self.reload();
                self.say(m, true);
            }
            Err(e) => self.say(e, false),
        }
    }

    fn dialog_event(&mut self, ev: &UiEvent) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Char('y')) => {
                self.run_confirmed();
                return Flow::Stay;
            }
            UiEvent::Key(UiKey::Char('n')) => {
                self.cancel_confirm();
                return Flow::Stay;
            }
            _ => {}
        }
        let r = match (ev, self.dlg.as_mut()) {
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
            DialogEvent::Answer(id) if id == "confirm" => self.run_confirmed(),
            DialogEvent::Answer(_) | DialogEvent::Cancel => self.cancel_confirm(),
            _ => {}
        }
        Flow::Stay
    }

    // ---- selection

    fn select_row(&mut self, i: usize) {
        let t = self.tabs.selected();
        let n = if t == 0 { self.plans.len() } else { self.quizzes.len() };
        self.sel[t] = i.min(n.saturating_sub(1));
        self.keep_in_view(self.sel[t]);
    }

    fn select_session(&mut self, i: usize) {
        let n = match &self.view {
            View::Plan(id) => self.plan(id).map_or(0, |p| p.sessions.len()),
            _ => 0,
        };
        self.sel_session = i.min(n.saturating_sub(1));
        self.keep_in_view(self.sel_session);
    }

    fn select_result(&mut self, i: usize) {
        let n = match &self.view {
            View::Result(id, _) => self.quiz(id).map_or(0, |q| q.questions.len()),
            _ => 0,
        };
        let i = i.min(n.saturating_sub(1));
        if let View::Result(_, sel) = &mut self.view {
            *sel = i;
        }
        self.keep_in_view(i);
    }

    fn keep_in_view(&mut self, i: usize) {
        if let Some(&(top, h)) = self.tops.get(i) {
            self.scroll.ensure_visible(top, h);
        }
    }

    // ---- events

    fn list_event(&mut self, ev: &UiEvent) -> Flow {
        let quizzes = self.tabs.selected() == 1;
        let empty = if quizzes { self.quizzes.is_empty() } else { self.plans.is_empty() };
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Action(a) if self.tabs.owns(*a) => {
                self.tabs.action(*a);
                self.tab_changed();
            }
            UiEvent::Key(k @ (UiKey::Left | UiKey::Right)) => {
                self.tabs.key(*k);
                self.tab_changed();
            }
            UiEvent::Key(UiKey::Up) => self.select_row(self.selected().saturating_sub(1)),
            UiEvent::Key(UiKey::Down) => self.select_row(self.selected() + 1),
            UiEvent::Key(UiKey::Enter) | UiEvent::Action(A_START) => self.open_selected(),
            UiEvent::Action(a) if (A_ROW..A_ROW + self.rows() as u32).contains(a) => {
                self.select_row((*a - A_ROW) as usize);
                self.open_selected();
            }
            UiEvent::Action(A_PDF) | UiEvent::Key(UiKey::Char('p')) if !empty => self.export_pdf(),
            UiEvent::Action(A_PDF_KEY) | UiEvent::Key(UiKey::Char('k')) if quizzes => self.toggle_pdf_key(),
            UiEvent::Action(A_DELETE) | UiEvent::Key(UiKey::Char('x')) if !empty => self.ask_delete(),
            other => {
                self.scroll.event(other);
            }
        }
        Flow::Stay
    }

    fn rows(&self) -> usize {
        if self.tabs.selected() == 0 {
            self.plans.len()
        } else {
            self.quizzes.len()
        }
    }

    fn plan_event(&mut self, ev: &UiEvent) -> Flow {
        let has_events = match &self.view {
            View::Plan(id) => self.plan(id).is_some_and(|p| !p.events.is_empty()),
            _ => false,
        };
        let n = match &self.view {
            View::Plan(id) => self.plan(id).map_or(0, |p| p.sessions.len()),
            _ => 0,
        };
        match ev {
            UiEvent::Key(UiKey::Esc) | UiEvent::Action(A_BACK) => self.go_list(),
            UiEvent::Key(UiKey::Up) => self.select_session(self.sel_session.saturating_sub(1)),
            UiEvent::Key(UiKey::Down) => self.select_session(self.sel_session + 1),
            UiEvent::Key(UiKey::Char(' ')) | UiEvent::Action(A_TICK) => self.toggle_session(self.sel_session),
            UiEvent::Action(a) if (A_SESS..A_SESS + n as u32).contains(a) => self.select_session((*a - A_SESS) as usize),
            UiEvent::Key(UiKey::Char('l')) | UiEvent::Action(A_LESSON) if self.lessons.is_some() => {
                if let View::Plan(id) = self.view.clone() {
                    if let Err(e) = self.open_lesson(&id, self.sel_session + 1) {
                        self.say(e, false);
                    }
                }
            }
            UiEvent::Key(UiKey::Char('p')) | UiEvent::Action(A_PDF) => self.export_pdf(),
            UiEvent::Key(UiKey::Char('c')) => self.calendar(!has_events),
            UiEvent::Action(A_CAL) => self.calendar(true),
            UiEvent::Action(A_UNCAL) => self.calendar(false),
            UiEvent::Key(UiKey::Char('x')) | UiEvent::Action(A_DELETE) => self.ask_delete(),
            other => {
                self.scroll.event(other);
            }
        }
        Flow::Stay
    }

    fn quiz_event(&mut self, ev: &UiEvent) -> Flow {
        let (id, idx, cursor, answered, n_opts) = match &self.view {
            View::Quiz(r) => (r.id.clone(), r.idx, r.cursor, r.answered, self.quiz(&r.id).and_then(|q| q.questions.get(r.idx)).map_or(0, |q| q.options.len())),
            _ => return Flow::Stay,
        };
        let set_cursor = |s: &mut LearnApp, c: usize| {
            if let View::Quiz(r) = &mut s.view {
                r.cursor = c;
            }
        };
        match ev {
            UiEvent::Key(UiKey::Esc) | UiEvent::Action(A_BACK | A_STOP) => self.go_list(),
            UiEvent::Key(UiKey::Up) if !answered => set_cursor(self, cursor.saturating_sub(1)),
            UiEvent::Key(UiKey::Down) if !answered => set_cursor(self, (cursor + 1).min(n_opts.saturating_sub(1))),
            UiEvent::Key(UiKey::Enter) if !answered => self.pick(cursor),
            UiEvent::Key(UiKey::Enter | UiKey::Right | UiKey::Char('n')) | UiEvent::Action(A_NEXT) if answered => self.next(),
            UiEvent::Key(UiKey::Char('r')) | UiEvent::Action(A_REPORT) if answered => self.report(&id, idx),
            UiEvent::Action(a) if (A_OPT..A_OPT + n_opts as u32).contains(a) => self.pick((*a - A_OPT) as usize),
            UiEvent::Key(UiKey::Char(c)) if !answered => {
                let o = match c.to_ascii_lowercase() {
                    d @ '1'..='6' => d as usize - '1' as usize,
                    l @ 'a'..='f' => l as usize - 'a' as usize,
                    _ => return Flow::Stay,
                };
                if o < MAX_KEY_OPTIONS {
                    self.pick(o);
                }
            }
            other => {
                self.scroll.event(other);
            }
        }
        Flow::Stay
    }

    fn result_event(&mut self, ev: &UiEvent) -> Flow {
        let (id, sel) = match &self.view {
            View::Result(id, sel) => (id.clone(), *sel),
            _ => return Flow::Stay,
        };
        let n = self.quiz(&id).map_or(0, |q| q.questions.len());
        match ev {
            UiEvent::Key(UiKey::Esc | UiKey::Enter) | UiEvent::Action(A_BACK) => self.go_list(),
            UiEvent::Key(UiKey::Up) => self.select_result(sel.saturating_sub(1)),
            UiEvent::Key(UiKey::Down) => self.select_result(sel + 1),
            UiEvent::Action(a) if (A_RES..A_RES + n as u32).contains(a) => self.select_result((*a - A_RES) as usize),
            UiEvent::Key(UiKey::Char('r')) | UiEvent::Action(A_REPORT) => self.report(&id, sel),
            UiEvent::Key(UiKey::Char('p')) | UiEvent::Action(A_PDF) => self.export_pdf(),
            UiEvent::Key(UiKey::Char('k')) | UiEvent::Action(A_PDF_KEY) => self.toggle_pdf_key(),
            UiEvent::Key(UiKey::Char('a')) | UiEvent::Action(A_AGAIN) => {
                if let Some(i) = self.quizzes.iter().position(|q| q.id == id) {
                    self.sel[1] = i;
                }
                self.start_quiz();
            }
            UiEvent::Key(UiKey::Char('x')) | UiEvent::Action(A_DELETE) => self.ask_delete(),
            other => {
                self.scroll.event(other);
            }
        }
        Flow::Stay
    }

    /// Open what the shell or the chat names: `plan:ID` or `quiz:ID` (a `lesson:ID:N` opens its plan).
    pub fn open(&mut self, item: &str) {
        self.reload();
        self.cancel_confirm();
        self.scroll.to_top();
        if let Some(r) = item.strip_prefix("lesson:") {
            if let Some((plan, n)) = r.rsplit_once(':') {
                if self.lessons.is_some() && self.open_lesson(plan, n.trim().parse().unwrap_or(0)).is_ok() {
                    return;
                }
            }
        }
        let item = item.strip_prefix("lesson:").map_or(item.to_string(), |r| format!("plan:{}", r.rsplit_once(':').map_or(r, |(p, _)| p)));
        if let Some(id) = item.strip_prefix("quiz:") {
            self.set_tab(1);
            if let Some(i) = self.quizzes.iter().position(|q| q.id == id) {
                self.sel[1] = i;
            }
        } else if let Some(id) = item.strip_prefix("plan:") {
            self.set_tab(0);
            if let Some(i) = self.plans.iter().position(|p| p.id == id) {
                self.sel[0] = i;
                self.open_selected();
            }
        }
    }
}

// ---- drawing

/// The top of the content: the words under the buttons use these two text kinds.
const TEXT_MAIN: u8 = 0;
const TEXT_MUTED: u8 = 1;

/// The letter of option `i` (a, b, c ...).
fn letter(i: usize) -> char {
    (b'A' + (i as u8).min(25)) as char
}

fn text_color(th: &Theme, k: u8) -> [u8; 4] {
    if k == TEXT_MUTED {
        th.muted
    } else {
        th.text
    }
}

/// Wrapped text drawn at `x, y` in `w`: the new `y`.
#[allow(clippy::too_many_arguments)]
fn para(c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, w: f32, role: TypeRole, kind: u8, style: TextStyle, text: &str) -> f32 {
    let size = m.size(role);
    let mut y = y;
    for l in wrap(c, size, style, text, w) {
        c.text(x, y, size, text_color(th, kind), &l, style);
        y += m.leading(size);
    }
    y
}

/// The height of wrapped text in `w`.
fn para_h(c: &mut dyn Canvas, m: &Metrics, w: f32, role: TypeRole, style: TextStyle, text: &str) -> f32 {
    let size = m.size(role);
    wrap(c, size, style, text, w).len() as f32 * m.leading(size)
}

impl LearnApp {
    fn buttons_for(&self) -> Vec<Btn> {
        let mut v = Vec::new();
        match &self.view {
            View::List => {
                if self.tabs.selected() == 0 {
                    if !self.plans.is_empty() {
                        v.push(btn("Open", A_START, true, Some("Enter")));
                        v.push(btn("Save as PDF", A_PDF, false, Some("p")));
                        v.push(Btn { danger: true, ..btn("Delete", A_DELETE, false, Some("x")) });
                    }
                } else if !self.quizzes.is_empty() {
                    v.push(btn("Start", A_START, true, Some("Enter")));
                    v.push(btn("Save as PDF", A_PDF, false, Some("p")));
                    v.push(btn(if self.pdf_key { "Answer key page: on" } else { "Answer key page: off" }, A_PDF_KEY, false, Some("k")));
                    v.push(Btn { danger: true, ..btn("Delete", A_DELETE, false, Some("x")) });
                }
            }
            View::Plan(id) => {
                let in_cal = self.plan(id).is_some_and(|p| !p.events.is_empty());
                if in_cal {
                    v.push(btn("Take out of the calendar", A_UNCAL, false, Some("c")));
                } else {
                    v.push(btn("Add to the calendar", A_CAL, true, Some("c")));
                }
                if self.lessons.is_some() {
                    v.push(btn("Open the lesson", A_LESSON, false, Some("l")));
                }
                v.push(btn("Save as PDF", A_PDF, false, Some("p")));
                v.push(Btn { danger: true, ..btn("Delete", A_DELETE, false, Some("x")) });
            }
            View::Quiz(r) => {
                if r.answered {
                    let last = self.quiz(&r.id).is_some_and(|q| r.idx + 1 >= q.questions.len());
                    v.push(btn(if last { "Finish" } else { "Next" }, A_NEXT, true, Some("Enter")));
                    let flagged = self.quiz(&r.id).and_then(|q| q.questions.get(r.idx)).is_some_and(|q| q.flagged);
                    v.push(btn(if flagged { "Take back the report" } else { "Report a wrong question" }, A_REPORT, false, Some("r")));
                }
                v.push(Btn { danger: true, ..btn("Stop", A_STOP, false, Some("Esc")) });
            }
            View::Result(id, sel) => {
                v.push(btn("Take it again", A_AGAIN, true, Some("a")));
                v.push(btn("Save as PDF", A_PDF, false, Some("p")));
                v.push(btn(if self.pdf_key { "Answer key page: on" } else { "Answer key page: off" }, A_PDF_KEY, false, Some("k")));
                let flagged = self.quiz(id).and_then(|q| q.questions.get(*sel)).is_some_and(|q| q.flagged);
                v.push(btn(if flagged { "Take back the report" } else { "Report a wrong question" }, A_REPORT, false, Some("r")));
                v.push(Btn { danger: true, ..btn("Delete", A_DELETE, false, Some("x")) });
            }
        }
        v
    }

    /// The buttons at the top of the content: the bottom.
    fn draw_buttons(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, w: f32) -> f32 {
        let list = self.buttons_for();
        if list.is_empty() {
            return y;
        }
        let specs: Vec<ButtonSpec> = list.iter().map(|b| ButtonSpec { danger: b.danger, key_hint: b.key, ..ButtonSpec::new(&b.label, b.action, b.primary) }).collect();
        widgets::button_flow(c, th, m, Rect::new(0.0, y, w, 0.0), &specs).bottom + m.gap(Space::Md)
    }

    /// A card with a selected look, drawn at (0, y) and `w` wide; the hit region is the whole card.
    #[allow(clippy::too_many_arguments)]
    fn card(c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, w: f32, h: f32, on: bool, hit: Option<Hit>) -> Rect {
        let r = Rect::new(0.0, y, w, h);
        widgets::surface(c, th, m, r, if on { th.card_sel } else { th.card }, Radius::Md, false);
        if on {
            c.outline(r, m.radius(Radius::Md), m.tokens.focus_width(), th.accent);
        }
        if let Some(h) = hit {
            c.hit(r, h);
        }
        r
    }

    /// A list row of a tab: the topic and a line under it.
    #[allow(clippy::too_many_arguments)]
    fn draw_list_row(c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, w: f32, i: usize, topic: &str, line: &str, on: bool) -> f32 {
        let (body, small) = (m.size(TypeRole::Body), m.size(TypeRole::Small));
        let pad = m.gap(Space::Md);
        let h = (BOTH_SIDES * pad + m.leading(body) + m.leading(small)).max(m.min_target());
        let hit = Hit::new(A_ROW + i as u32, topic.to_string(), Role::ListItem).with_state(if on { Hit::SELECTED } else { 0 }).with_value(line.to_string());
        Self::card(c, th, m, y, w, h, on, Some(hit));
        let inner = (w - BOTH_SIDES * pad).max(0.0);
        let t = fit(c, body, topic, TextStyle::Bold, inner);
        c.text(pad, y + (h - m.leading(body) - m.leading(small)) / 2.0, body, th.text, &t, TextStyle::Bold);
        let l = fit(c, small, line, TextStyle::Regular, inner);
        c.text(pad, y + (h - m.leading(body) - m.leading(small)) / 2.0 + m.leading(body), small, th.muted, &l, TextStyle::Regular);
        h
    }

    fn draw_list(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, view_w: f32) -> f32 {
        let gap = m.gap(Space::Sm);
        let mut y = self.draw_buttons(c, th, m, 0.0, view_w);
        let t = self.tabs.selected();
        let n = self.rows();
        if n == 0 {
            let words = if t == 0 {
                "No study plans yet. Ask the assistant in the chat, for example \"plan 21 days to learn programming basics\"; the plan appears here."
            } else {
                "No quizzes yet. Ask the assistant in the chat, for example \"quiz me with 10 questions on the solar system\"; the quiz appears here."
            };
            self.tops.clear();
            return para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, words);
        }
        let mut tops = Vec::new();
        for i in 0..n {
            let (topic, line) = if t == 0 { (self.plans[i].topic.clone(), plan_line(&self.plans[i])) } else { (self.quizzes[i].topic.clone(), format!("{} questions · {}", self.quizzes[i].questions.len(), last_line(&self.quizzes[i]))) };
            let h = Self::draw_list_row(c, th, m, y, view_w, i, &topic, &line, i == self.sel[t]);
            tops.push((y, h));
            y += h + gap;
        }
        self.tops = tops;
        y
    }

    fn draw_plan(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, view_w: f32, id: &str) -> f32 {
        let Some(p) = self.plan(id).cloned() else { return 0.0 };
        let (body, small) = (m.size(TypeRole::Body), m.size(TypeRole::Small));
        let (pad, gap) = (m.gap(Space::Md), m.gap(Space::Sm));
        let mut y = self.draw_buttons(c, th, m, 0.0, view_w);
        let head = format!("{} of {} sessions done · {} {} · {}", p.done_count(), p.sessions.len(), p.count, p.unit, p.every);
        y = para(c, th, m, 0.0, y, view_w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, &head) + gap;
        let mut tops = Vec::new();
        let dot = m.gap(Space::Lg);
        for (i, s) in p.sessions.iter().enumerate() {
            let on = i == self.sel_session;
            let tx = pad + dot + pad;
            let inner = (view_w - tx - pad).max(m.em(1.0));
            let when = format!("{}. {} {} · {} min", i + 1, s.date, s.time, s.minutes);
            let notes = if on && !s.notes.is_empty() { wrap(c, small, TextStyle::Regular, &s.notes, inner) } else { Vec::new() };
            let btn_h = if on { m.control_h() + gap } else { 0.0 };
            let h = (BOTH_SIDES * pad + m.leading(body) + m.leading(small) + notes.len() as f32 * m.leading(small) + btn_h).max(m.min_target());
            let hit = Hit::new(A_SESS + i as u32, format!("Session {}: {}", i + 1, s.title), Role::ListItem).with_state((if on { Hit::SELECTED } else { 0 }) | if s.done { Hit::CHECKED } else { 0 }).with_value(format!("{}, {}", when, if s.done { "done" } else { "not done" }));
            Self::card(c, th, m, y, view_w, h, on, Some(hit));
            let cy = y + pad + (m.leading(body) + m.leading(small) - dot) / 2.0;
            if s.done {
                c.rrect(Rect::new(pad, cy, dot, dot), dot / 2.0, th.ok);
            } else {
                c.outline(Rect::new(pad, cy, dot, dot), dot / 2.0, m.tokens.focus_width(), th.muted);
            }
            let t = fit(c, body, &s.title, TextStyle::Bold, inner);
            c.text(tx, y + pad, body, if s.done { th.muted } else { th.text }, &t, TextStyle::Bold);
            let wn = fit(c, small, &when, TextStyle::Regular, inner);
            c.text(tx, y + pad + m.leading(body), small, th.muted, &wn, TextStyle::Regular);
            let mut ny = y + pad + m.leading(body) + m.leading(small);
            for l in &notes {
                c.text(tx, ny, small, th.text, l, TextStyle::Regular);
                ny += m.leading(small);
            }
            if on {
                let label = if s.done { "Mark not done" } else { "Mark done" };
                let bw = widgets::button_width(c, m, label).min(inner);
                let spec = ButtonSpec { key_hint: Some("Space"), ..ButtonSpec::new(label, A_TICK, !s.done) };
                widgets::button_with(c, th, m, Rect::new(tx, ny + gap, bw, m.control_h()), &spec);
            }
            tops.push((y, h));
            y += h + gap;
        }
        self.tops = tops;
        y
    }

    fn draw_quiz(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, view_w: f32, run: &Run) -> f32 {
        let Some(q) = self.quiz(&run.id).cloned() else { return 0.0 };
        let Some(qu) = q.questions.get(run.idx) else { return 0.0 };
        let (pad, gap) = (m.gap(Space::Md), m.gap(Space::Sm));
        let mut y = self.draw_buttons(c, th, m, 0.0, view_w);
        y = para(c, th, m, 0.0, y, view_w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, &format!("Question {} of {}", run.idx + 1, q.questions.len())) + gap;
        y = para(c, th, m, 0.0, y, view_w, TypeRole::Large, TEXT_MAIN, TextStyle::Bold, &qu.text) + gap;
        let body = m.size(TypeRole::Body);
        let badge = m.min_target().min(m.gap(Space::Xl) * BOTH_SIDES);
        let mut tops = Vec::new();
        for (i, o) in qu.options.iter().enumerate() {
            let inner = (view_w - BOTH_SIDES * pad - badge - pad).max(m.em(1.0));
            let lines = wrap(c, body, TextStyle::Regular, o, inner);
            let h = (BOTH_SIDES * pad + lines.len() as f32 * m.leading(body)).max(m.min_target());
            let on = !run.answered && i == run.cursor;
            let mut state = if on { Hit::SELECTED } else { 0 };
            if run.answered {
                state |= Hit::DISABLED;
            }
            let hit = Hit::new(A_OPT + i as u32, format!("{}) {}", letter(i), o), Role::Button).with_state(state);
            let r = Self::card(c, th, m, y, view_w, h, on, Some(hit));
            if run.answered {
                // the key is drawn only now that the question is answered
                if i == qu.answer {
                    c.outline(r, m.radius(Radius::Md), m.tokens.focus_width(), th.ok);
                } else if run.picks[run.idx] == Some(i) {
                    c.outline(r, m.radius(Radius::Md), m.tokens.focus_width(), th.err);
                }
            }
            c.text(pad, y + (h - m.leading(body)) / 2.0, body, th.accent, &letter(i).to_string(), TextStyle::Bold);
            let mut ty = y + (h - lines.len() as f32 * m.leading(body)) / 2.0;
            for l in &lines {
                c.text(pad + badge, ty, body, th.text, l, TextStyle::Regular);
                ty += m.leading(body);
            }
            tops.push((y, h));
            y += h + gap;
        }
        self.tops = tops;
        if run.answered {
            let right = run.picks[run.idx] == Some(qu.answer);
            let verdict = if qu.flagged {
                "Reported: this question does not count.".to_string()
            } else if right {
                "Right.".to_string()
            } else {
                format!("Not quite. The answer is {}) {}", letter(qu.answer), qu.options.get(qu.answer).cloned().unwrap_or_default())
            };
            y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_MAIN, TextStyle::Bold, &verdict);
            if !qu.explanation.is_empty() {
                y = para(c, th, m, 0.0, y, view_w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, &qu.explanation);
            }
            y += gap;
        }
        y
    }

    fn draw_result(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, view_w: f32, id: &str, sel: usize) -> f32 {
        let Some(q) = self.quiz(id).cloned() else { return 0.0 };
        let Some(a) = q.attempts.last() else { return 0.0 };
        let s = score(&q, &a.answers);
        let (body, small) = (m.size(TypeRole::Body), m.size(TypeRole::Small));
        let (pad, gap) = (m.gap(Space::Md), m.gap(Space::Sm));
        let mut y = self.draw_buttons(c, th, m, 0.0, view_w);
        let big = format!("{}: {} of {} = {}%", q.topic, s.correct, s.counted, s.percent);
        let size = m.size(TypeRole::Title);
        let big = fit(c, size, &big, TextStyle::Bold, view_w);
        c.text(0.0, y, size, if s.percent >= 50 { th.ok } else { th.err }, &big, TextStyle::Bold);
        y += m.leading(size);
        if s.flagged > 0 {
            y = para(c, th, m, 0.0, y, view_w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, &format!("{} reported question{} not counted.", s.flagged, if s.flagged == 1 { " is" } else { "s are" }));
        }
        y += gap;
        let mut tops = Vec::new();
        for (i, qu) in q.questions.iter().enumerate() {
            let item = &s.items[i];
            let on = i == sel;
            let inner = (view_w - BOTH_SIDES * pad).max(m.em(1.0));
            let word = if item.flagged { "Reported" } else if item.right { "Right" } else if item.picked.is_none() { "Skipped" } else { "Wrong" };
            let col = if item.flagged { th.amber } else if item.right { th.ok } else { th.err };
            let ww = c.measure(small, word, TextStyle::Bold);
            let title = format!("{}. {}", i + 1, qu.text);
            let mut lines: Vec<(String, u8)> = Vec::new();
            if on {
                let yours = match item.picked.and_then(|p| qu.options.get(p)) {
                    Some(o) => format!("Your answer: {o}"),
                    None => "You did not answer.".to_string(),
                };
                lines.push((yours, TEXT_MAIN));
                lines.push((format!("Right answer: {}", qu.options.get(qu.answer).cloned().unwrap_or_default()), TEXT_MAIN));
                if !qu.explanation.is_empty() {
                    lines.push((qu.explanation.clone(), TEXT_MUTED));
                }
            }
            let mut extra = 0.0;
            for (t, _) in &lines {
                extra += para_h(c, m, inner, TypeRole::Small, TextStyle::Regular, t);
            }
            let h = (BOTH_SIDES * pad + m.leading(body) + extra).max(m.min_target());
            let hit = Hit::new(A_RES + i as u32, format!("Question {}: {}", i + 1, qu.text), Role::ListItem).with_state(if on { Hit::SELECTED } else { 0 }).with_value(word);
            Self::card(c, th, m, y, view_w, h, on, Some(hit));
            c.text(view_w - pad - ww, y + pad, small, col, word, TextStyle::Bold);
            let t = fit(c, body, &title, TextStyle::Bold, (inner - ww - pad).max(0.0));
            c.text(pad, y + pad, body, th.text, &t, TextStyle::Bold);
            let mut ny = y + pad + m.leading(body);
            for (t, k) in &lines {
                ny = para(c, th, m, pad, ny, inner, TypeRole::Small, *k, TextStyle::Regular, t);
            }
            tops.push((y, h));
            y += h + gap;
        }
        self.tops = tops;
        y
    }
}

impl UiApp for LearnApp {
    /// F-SDK-9967: a finger drags the findings, the sessions and the lesson page, and the bundle text in its dialog (the shell gives it the finger's drags).
    fn wants_touch(&self) -> bool {
        true
    }
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Learn".into()
    }

    fn hint(&self) -> String {
        match &self.view {
            View::List => HINT.into(),
            View::Plan(_) => "↑↓ choose · Space tick · c calendar · p PDF · x delete · Esc back".into(),
            View::Quiz(r) if r.answered => "Enter next · r report a wrong question · Esc stop".into(),
            View::Quiz(_) => "a-d or 1-4 pick · ↑↓ Enter · Esc stop".into(),
            View::Result(..) => "↑↓ choose · r report · a again · p PDF · Enter done".into(),
        }
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    fn open_item(&mut self, item: &str) {
        self.open(item);
    }

    fn tool_specs(&self) -> Vec<iyakki_ui_sdk::assistant::ToolSpec> {
        if self.lessons.is_some() {
            lesson_tool_specs()
        } else {
            Vec::new()
        }
    }

    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        if !self.lessons.is_some() || !lesson_tool_specs().iter().any(|t| t.name == tool) {
            return Err(format!("this app has no tool `{tool}`"));
        }
        self.lesson_tool(tool, args_json)
    }

    /// The keyboard walk (F-SDK-284, F-SDK-7495): Tab and Shift+Tab move a focus ring over the buttons and tabs of LEARN, Enter or Space press the focused one.
    /// The screen uses no Tab key of its own, and the host does not offer the walk while a text field is in focus ([`UiApp::wants_keyboard`]), so its letter and
    /// Enter keys still work as before. Remove this method (and the test `the_keyboard_walk_reaches_every_button_and_tab`) to turn the walk off.
    fn wants_walk(&self) -> bool {
        true
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.now = cx.now_ms;
        if !self.loaded && matches!(ev, UiEvent::Tick) {
            self.load();
        }
        if let (Some(page), Some(port)) = (self.lesson.as_mut(), self.lessons.as_mut()) {
            page.now_ms = cx.now_ms;
            let out = page.event(port.as_mut(), ev);
            if matches!(ev, UiEvent::Tick) {
                self.last_ms = Some(cx.now_ms);
            }
            self.lesson_out(out);
            return Flow::Stay;
        }
        if matches!(ev, UiEvent::Tick) {
            if self.last_ms.is_none_or(|t| cx.now_ms.saturating_sub(t) >= REFRESH_MS) {
                // the first beat only starts the clock: the store was read when the app was made
                if self.last_ms.is_some() && self.dlg.is_none() {
                    self.reload();
                }
                self.last_ms = Some(cx.now_ms);
            }
            return Flow::Stay;
        }
        if matches!(ev, UiEvent::Action(A_DISMISS)) {
            self.msg = None;
            return Flow::Stay;
        }
        if self.dlg.is_some() {
            return self.dialog_event(ev);
        }
        match self.view {
            View::List => self.list_event(ev),
            View::Plan(_) => self.plan_event(ev),
            View::Quiz(_) => self.quiz_event(ev),
            View::Result(..) => self.result_event(ev),
        }
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = cx.colors_with_accent(accent(cx.colors()));
        let m = cx.metrics();
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        if let Some(page) = self.lesson.as_mut() {
            page.now_ms = cx.now_ms;
            page.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h));
            return;
        }
        let g = m.gutter();
        let (x, width) = (g, (w - BOTH_SIDES * g).max(0.0));
        let gap = m.gap(Space::Md);
        let mut y = gap;

        // the head: the tabs of the lists, or Back and the name of what is open
        match &self.view {
            View::List => y += self.tabs.draw(c, &th, &m, Rect::new(x, y, width, h)) + gap,
            other => {
                let title = match other {
                    View::Plan(id) => self.plan(id).map(|p| p.topic.clone()),
                    View::Quiz(r) => self.quiz(&r.id).map(|q| q.topic.clone()),
                    View::Result(id, _) => self.quiz(id).map(|q| q.topic.clone()),
                    View::List => None,
                }
                .unwrap_or_default();
                let spec = ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Back", A_BACK, false) };
                let bw = widgets::button_width(c, &m, "Back").min(width);
                widgets::button_with(c, &th, &m, Rect::new(x, y, bw, m.control_h()), &spec);
                let big = m.size(TypeRole::Large);
                let tx = x + bw + gap;
                let t = fit(c, big, &title, TextStyle::Bold, (x + width - tx).max(0.0));
                c.text(tx, y + (m.control_h() - m.leading(big)) / 2.0, big, th.text, &t, TextStyle::Bold);
                c.hit(Rect::new(tx, y, (x + width - tx).max(0.0), m.control_h()), Hit::new(0, title, Role::Text));
                y += m.control_h() + gap;
            }
        }

        // the answer to the last action
        if let Some((text, good)) = self.msg.clone() {
            let cap = m.size(TypeRole::Small);
            let rows = wrap(c, cap, TextStyle::Regular, &text, width);
            let top = y;
            for row in rows.iter().take(MESSAGE_LINES) {
                c.text(x, y, cap, if good { th.ok } else { th.err }, row, TextStyle::Regular);
                y += m.leading(cap);
            }
            c.hit(Rect::new(x, top, width, (y - top).max(m.min_target())), Hit::new(A_DISMISS, "Dismiss message", Role::Button).with_value(text));
            y += gap;
        }

        // the page
        let room = Rect::new(x, y, width, (h - y - g).max(0.0));
        let mut scroll = std::mem::replace(&mut self.scroll, ScrollArea::new(A_SCROLL));
        let state = self.view.clone();
        scroll.draw(c, &th, &m, room, &mut |cc0, view| {
            let mut cc = HitClip::over(cc0, view, m.min_target());
            match &state {
                View::List => self.draw_list(&mut cc, &th, &m, view.w),
                View::Plan(id) => self.draw_plan(&mut cc, &th, &m, view.w, id),
                View::Quiz(r) => self.draw_quiz(&mut cc, &th, &m, view.w, r),
                View::Result(id, sel) => self.draw_result(&mut cc, &th, &m, view.w, id, *sel),
            }
        });
        self.scroll = scroll;
        if let Some(d) = &self.dlg {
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
mod tests;
#[cfg(test)]
mod lessontests;
