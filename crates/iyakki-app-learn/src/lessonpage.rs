//! The written lesson of one day of a plan, on the UI SDK (F-SDK-1041). The page shows what the day will teach (made by the code from the plan, so it is never
//! empty), a saved lesson at once with no model, and the lesson the model writes while it streams in under it, section by section, with its pictures. The person
//! starts a write (Write lesson, Simpler, Deeper, Write again after a question: a lesson that is saved is replaced only after a yes), stops it, asks a question about
//! the saved lesson (the answer streams in and is kept with it), has the lesson read aloud, saves it as a PDF and marks the day done. The model gets no tools and
//! can only write; opening a page never sends anything to a model. All of it is the [`LessonPort`]'s (the model and chat port the Chat app and TALES use); this
//! file is the page, its keys and its words.

use std::collections::HashMap;

use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Image, ImageFormat, Role, TextStyle};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::hitclip::HitClip;
use iyakki_ui_sdk::lesson::{LessonEvent, LessonPicture, LessonPort, PicRef, MAX_QUESTION};
use iyakki_ui_sdk::lesson::{Lesson, Parsed};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::selecttext::{SelEvent, SelectableText};
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

use super::{para, BOTH_SIDES, MESSAGE_LINES, TEXT_MAIN, TEXT_MUTED};

// ---- action numbers (a block of their own, clear of the plans and quizzes and of the other views)
pub const A_L_BACK: u32 = 6001;
const A_L_WRITE: u32 = 6002;
const A_L_SIMPLER: u32 = 6003;
const A_L_DEEPER: u32 = 6004;
const A_L_READ: u32 = 6005;
const A_L_ASK: u32 = 6006;
const A_L_PDF: u32 = 6007;
const A_L_DONE: u32 = 6008;
const A_L_PREV: u32 = 6009;
const A_L_NEXT: u32 = 6010;
const A_L_STOP: u32 = 6011;
const A_L_DISMISS: u32 = 6012;
const A_L_DLG: u32 = 6100;
const A_L_FORM: u32 = 6200;
const A_L_SCROLL: u32 = 6300;
/// The heading of section `i` is `A_L_SEC + i`: a click on it jumps to that section (F-SDK-3602).
const A_L_SEC: u32 = 6400;
/// The most section headings that are controls.
const MAX_SECTION_HITS: usize = 40;

/// The most pictures a lesson shows (the model's cap).
const MAX_SHOWN_PICTURES: usize = 8;
/// The widest a picture is asked for, as a multiple of the body size.
const PICTURE_EM: f32 = 30.0;

/// An answered card or form that is only finishing its exit.
enum Fading {
    Card(Box<Dialog>),
    Form(Box<ModalForm>),
}

enum Modal {
    None,
    /// Write again over a saved lesson: the level to write at.
    Regen(Box<Dialog>, i32),
    Ask(Box<ModalForm>),
    /// The writing model is on a machine the person has not agreed to yet (F-SDK-3602): the card, the machine, and what waits for the yes.
    Consent(Box<Dialog>, String, Then),
}

/// What waits for the answer to the consent card.
#[derive(Clone, Debug)]
enum Then {
    Write(i32),
    Ask(String),
}

/// What the page asks the app to do next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    Stay,
    Close,
    /// Open the lesson of this other day (1-based) of the same plan.
    Day(usize),
}

pub struct LessonPage {
    /// The host clock of the last frame (set by the app before `draw`), for the dialogs' transition.
    pub now_ms: u64,
    /// F-SDK-811b: the card or form after its answer, drawn until its exit is over.
    fading: Option<Fading>,
    pub plan: String,
    /// 1-based day.
    pub n: usize,
    pub sessions: usize,
    pub topic: String,
    pub title: String,
    pub goals: Vec<String>,
    pub done: bool,
    saved: Option<Lesson>,
    live: Option<Parsed>,
    writing: bool,
    asking: bool,
    phase: String,
    fail: Option<String>,
    msg: Option<(String, bool)>,
    question: String,
    answer: Option<String>,
    reading: bool,
    modal: Modal,
    scroll: ScrollArea,
    pics: HashMap<String, Image>,
    pic_w: f32,
    seq: u64,
    room: Rect,
    /// Selecting and copying the lesson's words with the pointer (F-SDK-3602).
    sel: SelectableText,
    /// Where each section's heading was in the content in the last frame, for a click on a heading.
    tops: Vec<f32>,
}

fn pic_key(r: &PicRef, w: f32) -> String {
    format!("{r:?}@{}", w.round() as i64)
}

fn tool_json(props: &str, required: &str) -> String {
    format!("{{\"type\":\"object\",\"properties\":{{{props}}},\"required\":[{required}]}}")
}

/// The tools of the lesson page. A read is free; moving between days and stopping change nothing of the person's and do not ask; writing (it sends the day's
/// topic to the writing model), asking a question, reading aloud, saving a PDF and ticking the day ask.
pub fn tool_specs() -> Vec<ToolSpec> {
    let none = "{\"type\":\"object\",\"properties\":{}}";
    let plan_day = "\"plan\":{\"type\":\"string\"},\"day\":{\"type\":\"integer\"}";
    vec![
        ToolSpec::new("learn_lesson_status", "Say which lesson page is open in LEARN, whether it is written or being written, and what it holds", none, false),
        ToolSpec::new("learn_lesson_open", "Open the lesson page of day N (one-based) of a study plan; nothing is written until it is asked", &tool_json(plan_day, "\"plan\",\"day\""), false),
        ToolSpec::new("learn_lesson_write", "Have the writing model write the open lesson; level is simpler, normal or deeper. This sends the day's topic to the model", &tool_json("\"level\":{\"type\":\"string\"},\"replace\":{\"type\":\"boolean\"}", ""), true),
        ToolSpec::new("learn_lesson_stop", "Stop the lesson that is being written, or the answer that is being written", none, false),
        ToolSpec::new("learn_lesson_ask", "Ask the model a question about the saved lesson; the answer is kept with the lesson", &tool_json("\"question\":{\"type\":\"string\"}", "\"question\""), true),
        ToolSpec::new("learn_lesson_read", "Read the open lesson aloud, or stop reading (on is true or false)", &tool_json("\"on\":{\"type\":\"boolean\"}", ""), true),
        ToolSpec::new("learn_lesson_pdf", "Save the open lesson as a PDF in the person's Downloads", none, true),
        ToolSpec::new("learn_lesson_done", "Mark the open day done or not done (done true or false)", &tool_json("\"done\":{\"type\":\"boolean\"}", "\"done\""), true),
        ToolSpec::new("learn_lesson_day", "Go to the previous or the next day's lesson (which is previous or next)", &tool_json("\"which\":{\"type\":\"string\"}", "\"which\""), false),
    ]
}

impl LessonPage {
    /// The page of day `n` of a plan: a saved lesson is shown at once.
    pub fn open(port: &mut dyn LessonPort, plan: &str, n: usize, sessions: usize, topic: &str, title: &str, goals: Vec<String>, done: bool) -> LessonPage {
        let saved = port.saved(plan, n);
        let fail = if saved.is_none() { port.model_ready().err() } else { None };
        LessonPage {
            now_ms: 0,
            fading: None,
            plan: plan.into(),
            n,
            sessions,
            topic: topic.into(),
            title: title.into(),
            goals,
            done,
            saved,
            live: None,
            writing: false,
            asking: false,
            phase: String::new(),
            fail,
            msg: None,
            question: String::new(),
            answer: None,
            reading: false,
            modal: Modal::None,
            scroll: ScrollArea::new(A_L_SCROLL),
            pics: HashMap::new(),
            pic_w: 0.0,
            seq: 0,
            room: Rect::default(),
            sel: SelectableText::new(),
            tops: Vec::new(),
        }
    }

    // ---- what a test or a tool reads
    pub fn is_saved(&self) -> bool {
        self.saved.is_some()
    }
    pub fn is_writing(&self) -> bool {
        self.writing
    }
    pub fn is_asking(&self) -> bool {
        self.asking
    }
    pub fn message(&self) -> Option<&(String, bool)> {
        self.msg.as_ref()
    }
    pub fn failure(&self) -> Option<&str> {
        self.fail.as_deref()
    }
    pub fn answer(&self) -> Option<&str> {
        self.answer.as_deref()
    }
    pub fn saved_lesson(&self) -> Option<&Lesson> {
        self.saved.as_ref()
    }
    pub fn in_dialog(&self) -> bool {
        !matches!(self.modal, Modal::None)
    }
    /// Where the lesson's scrolling area was drawn in the last frame.
    pub fn scroll_area(&self) -> Rect {
        self.room
    }
    pub fn is_reading(&self) -> bool {
        self.reading
    }
    /// How far the lesson is scrolled (a test).
    pub fn scrolled(&self) -> f32 {
        self.scroll.offset()
    }
    /// The sections on the page now: the stream while it is written, else the saved lesson.
    pub fn sections(&self) -> Vec<(String, String)> {
        match (&self.live, &self.saved) {
            (Some(p), _) if self.writing => p.sections.iter().map(|s| (s.title.clone(), s.text.clone())).collect(),
            (_, Some(l)) => l.sections.iter().map(|s| (s.title.clone(), s.text.clone())).collect(),
            _ => Vec::new(),
        }
    }

    fn say(&mut self, t: impl Into<String>, ok: bool) {
        self.msg = Some((t.into(), ok));
    }

    // ---- acts

    /// Start writing at `level`; a saved lesson is replaced only after a yes (`confirmed`).
    pub fn write(&mut self, port: &mut dyn LessonPort, level: i32, confirmed: bool) -> Result<(), String> {
        if self.writing || self.asking {
            return Err("The model is already writing.".into());
        }
        if self.saved.is_some() && !confirmed {
            self.modal = Modal::Regen(Box::new(Dialog::ask(A_L_DLG, "Write this lesson again?", "The saved lesson is replaced by a new one and the questions asked about it are not kept. The day's topic goes to the writing model.", "Write again", false)), level);
            return Ok(());
        }
        if self.ask_consent(port, Then::Write(level)) {
            return Ok(());
        }
        port.write(&self.plan, self.n, level)?;
        self.writing = true;
        self.live = None;
        self.fail = None;
        self.answer = None;
        self.phase = "Writing the lesson…".into();
        self.msg = None;
        self.scroll.to_top();
        Ok(())
    }

    /// A writing model on a machine the person has not agreed to yet: show the card first and say so (true); nothing is sent until the yes.
    fn ask_consent(&mut self, port: &mut dyn LessonPort, then: Then) -> bool {
        let Some(c) = port.consent() else { return false };
        self.modal = Modal::Consent(Box::new(Dialog::ask(A_L_DLG, "Send this to another machine?", &c.text, "Send", false)), c.server, then);
        true
    }

    pub fn stop(&mut self, port: &mut dyn LessonPort) {
        if self.writing || self.asking {
            port.cancel();
            self.writing = false;
            self.asking = false;
            self.phase.clear();
            self.say("Stopped. What came so far stays on the page and is not saved.", true);
        }
    }

    pub fn ask(&mut self, port: &mut dyn LessonPort, question: &str) -> Result<(), String> {
        let q = question.trim();
        if q.is_empty() {
            return Err("Type a question first.".into());
        }
        if q.chars().count() > MAX_QUESTION {
            return Err(format!("A question is at most {MAX_QUESTION} characters."));
        }
        if self.saved.is_none() || self.writing {
            return Err("Write the lesson first; a question is about a saved lesson.".into());
        }
        if self.asking {
            return Err("The model is already answering.".into());
        }
        if self.ask_consent(port, Then::Ask(q.to_string())) {
            return Ok(());
        }
        port.ask(&self.plan, self.n, q)?;
        self.asking = true;
        self.question = q.to_string();
        self.answer = Some(String::new());
        self.fail = None;
        Ok(())
    }

    pub fn read(&mut self, port: &mut dyn LessonPort, on: bool) -> Result<String, String> {
        if !on {
            port.stop_reading();
            self.reading = false;
            return Ok("Reading stopped.".into());
        }
        let Some(l) = &self.saved else { return Err("There is no lesson to read yet.".into()) };
        let parts = port.read_aloud(&l.plain())?;
        self.reading = true;
        Ok(format!("Reading the lesson aloud ({parts} parts)."))
    }

    pub fn pdf(&mut self, port: &mut dyn LessonPort) -> Result<String, String> {
        port.export_pdf(&self.plan, self.n)
    }

    pub fn mark(&mut self, port: &mut dyn LessonPort, done: bool) -> Result<(), String> {
        port.set_done(&self.plan, self.n, done)?;
        self.done = done;
        Ok(())
    }

    /// One heartbeat: what the port finished, the reading's state and the pictures that arrived.
    pub fn tick(&mut self, port: &mut dyn LessonPort) {
        for ev in port.poll() {
            match ev {
                LessonEvent::Text(p) => self.live = Some(p),
                LessonEvent::Phase(s) => self.phase = s,
                LessonEvent::Done(Ok(l)) => {
                    self.saved = Some(l);
                    self.live = None;
                    self.writing = false;
                    self.phase.clear();
                    self.say("The lesson is written and saved.", true);
                }
                LessonEvent::Done(Err(e)) => {
                    self.writing = false;
                    self.phase.clear();
                    self.fail = Some(e);
                }
                LessonEvent::Answer(a) => self.answer = Some(a),
                LessonEvent::AskDone(Ok(_)) => {
                    self.asking = false;
                    self.answer = None;
                    self.saved = port.saved(&self.plan, self.n).or(self.saved.take());
                    self.say("The answer is kept with the lesson.", true);
                }
                LessonEvent::AskDone(Err(e)) => {
                    self.asking = false;
                    self.fail = Some(e);
                }
            }
        }
        if self.reading && !port.reading() {
            self.reading = false;
        }
        self.fetch_pictures(port);
    }

    fn pictures(&self) -> Vec<(PicRef, String)> {
        match (&self.live, &self.saved) {
            (Some(p), _) if self.writing => p.pictures.iter().enumerate().take(MAX_SHOWN_PICTURES).map(|(i, x)| (PicRef::Live(i), x.caption.clone())).collect(),
            (_, Some(l)) => l.pictures.iter().take(MAX_SHOWN_PICTURES).map(|x| (PicRef::Saved { plan: self.plan.clone(), n: self.n, file: x.file.clone() }, x.caption.clone())).collect(),
            _ => Vec::new(),
        }
    }

    fn fetch_pictures(&mut self, port: &mut dyn LessonPort) {
        if self.pic_w <= 0.0 {
            return;
        }
        for (r, _) in self.pictures() {
            let key = pic_key(&r, self.pic_w);
            if self.pics.contains_key(&key) {
                continue;
            }
            if let Some(LessonPicture { width, height, rgba }) = port.picture(&r, self.pic_w) {
                self.seq += 1;
                self.pics.insert(key, Image { format: ImageFormat::Rgba, width, height, seq: self.seq, data: rgba });
            }
        }
    }

    // ---- events

    fn form_event(&mut self, port: &mut dyn LessonPort, ev: &UiEvent) {
        let Modal::Ask(form) = &mut self.modal else { return };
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
            FormEvent::Submit => {
                let q = form.value(0);
                match self.ask(port, &q) {
                    Ok(()) => self.close_modal(),
                    Err(e) => {
                        if let Modal::Ask(f) = &mut self.modal {
                            f.set_error(Some(&e));
                        }
                    }
                }
            }
            FormEvent::Cancel => self.close_modal(),
            _ => {}
        }
    }

    /// The card or form is answered: it leaves `modal` now, its exit is started and `draw` keeps it until it is closed.
    fn close_modal(&mut self) {
        if self.now_ms == 0 {
            // no running clock: no transition, the card is dropped at once
            self.modal = Modal::None;
            return;
        }
        match std::mem::replace(&mut self.modal, Modal::None) {
            Modal::Regen(d, _) | Modal::Consent(d, ..) => {
                d.dismiss(self.now_ms);
                self.fading = Some(Fading::Card(d));
            }
            Modal::Ask(f) => {
                f.dismiss(self.now_ms);
                self.fading = Some(Fading::Form(f));
            }
            Modal::None => {}
        }
    }

    fn consent_event(&mut self, port: &mut dyn LessonPort, ev: &UiEvent) {
        let Modal::Consent(d, server, then) = &mut self.modal else { return };
        let (server, then) = (server.clone(), then.clone());
        let r = match ev {
            UiEvent::Key(UiKey::Char('y')) => DialogEvent::Answer("confirm".into()),
            UiEvent::Key(UiKey::Char('n')) => DialogEvent::Cancel,
            UiEvent::Action(a) if d.owns(*a) => d.action(*a),
            UiEvent::Key(k) => d.key(*k),
            UiEvent::KeyMod(k, m) => d.key_mod(*k, m.shift),
            UiEvent::Pointer(p) => {
                d.pointer(p);
                DialogEvent::None
            }
            _ => DialogEvent::None,
        };
        match r {
            DialogEvent::Answer(id) if id == "confirm" => {
                self.close_modal();
                // the yes is kept by the port, so the next ask goes straight on; the write or the question the person began is sent now
                let go = port.allow_server(&server).and_then(|_| match then {
                    Then::Write(level) => self.write(port, level, true),
                    Then::Ask(q) => self.ask(port, &q),
                });
                if let Err(e) = go {
                    self.say(e, false);
                }
            }
            DialogEvent::Answer(_) | DialogEvent::Cancel => {
                self.close_modal();
                self.say("Nothing was sent. The writing model is on another machine; say yes when asked, or choose a model on this computer.", true);
            }
            _ => {}
        }
    }

    fn dialog_event(&mut self, port: &mut dyn LessonPort, ev: &UiEvent) {
        let Modal::Regen(d, level) = &mut self.modal else { return };
        let level = *level;
        let r = match ev {
            UiEvent::Key(UiKey::Char('y')) => DialogEvent::Answer("confirm".into()),
            UiEvent::Key(UiKey::Char('n')) => DialogEvent::Cancel,
            UiEvent::Action(a) if d.owns(*a) => d.action(*a),
            UiEvent::Key(k) => d.key(*k),
            UiEvent::KeyMod(k, m) => d.key_mod(*k, m.shift),
            UiEvent::Pointer(p) => {
                d.pointer(p);
                DialogEvent::None
            }
            _ => DialogEvent::None,
        };
        match r {
            DialogEvent::Answer(id) if id == "confirm" => {
                self.close_modal();
                if let Err(e) = self.write(port, level, true) {
                    self.say(e, false);
                }
            }
            DialogEvent::Answer(_) | DialogEvent::Cancel => self.close_modal(),
            _ => {}
        }
    }

    fn open_ask(&mut self) {
        if self.saved.is_none() || self.writing {
            self.say("Write the lesson first; a question is about a saved lesson.", false);
            return;
        }
        self.modal = Modal::Ask(Box::new(ModalForm::new(A_L_FORM, "Ask about this lesson").with_submit("Ask").text("Question", "", "your question about this lesson").required()));
    }

    fn start(&mut self, port: &mut dyn LessonPort, level: i32) {
        if let Err(e) = self.write(port, level, false) {
            self.say(e, false);
        }
    }

    /// One event of the page (the app has taken the heartbeat).
    pub fn event(&mut self, port: &mut dyn LessonPort, ev: &UiEvent) -> Out {
        if matches!(ev, UiEvent::Tick) {
            self.tick(port);
            return Out::Stay;
        }
        if matches!(ev, UiEvent::Action(A_L_DISMISS)) {
            self.msg = None;
            return Out::Stay;
        }
        match self.modal {
            Modal::Ask(_) => {
                self.form_event(port, ev);
                return Out::Stay;
            }
            Modal::Regen(..) => {
                self.dialog_event(port, ev);
                return Out::Stay;
            }
            Modal::Consent(..) => {
                self.consent_event(port, ev);
                return Out::Stay;
            }
            Modal::None => {}
        }
        // a click on a section heading jumps to the section
        if let UiEvent::Action(a) = ev {
            if (A_L_SEC..A_L_SEC + MAX_SECTION_HITS as u32).contains(a) {
                if let Some(top) = self.tops.get((*a - A_L_SEC) as usize) {
                    self.scroll.set_offset(*top);
                }
                return Out::Stay;
            }
        }
        // the pointer and the keys of a selection in the lesson's words: a drag, a long press, Ctrl+C, a tap or Esc to clear it
        match self.sel.event(ev) {
            SelEvent::None => {}
            SelEvent::Copy(t) => {
                let n = t.chars().count();
                port.copy(&t);
                self.say(format!("Copied {n} characters of the lesson."), true);
                return Out::Stay;
            }
            SelEvent::Changed | SelEvent::Selected { .. } => return Out::Stay,
        }
        match ev {
            UiEvent::Key(UiKey::Esc) | UiEvent::Action(A_L_BACK) => {
                self.stop(port);
                if self.reading {
                    port.stop_reading();
                    self.reading = false;
                }
                return Out::Close;
            }
            UiEvent::Key(UiKey::Char('w')) | UiEvent::Action(A_L_WRITE) => self.start(port, 0),
            UiEvent::Key(UiKey::Char('s')) | UiEvent::Action(A_L_SIMPLER) => self.start(port, -1),
            UiEvent::Key(UiKey::Char('d')) | UiEvent::Action(A_L_DEEPER) => self.start(port, 1),
            UiEvent::Action(A_L_STOP) => self.stop(port),
            UiEvent::Key(UiKey::Char('a')) | UiEvent::Action(A_L_ASK) => self.open_ask(),
            UiEvent::Key(UiKey::Char('r')) | UiEvent::Action(A_L_READ) => {
                let on = !self.reading;
                match self.read(port, on) {
                    Ok(m) => self.say(m, true),
                    Err(e) => self.say(e, false),
                }
            }
            UiEvent::Key(UiKey::Char('p')) | UiEvent::Action(A_L_PDF) => match self.pdf(port) {
                Ok(m) => self.say(m, true),
                Err(e) => self.say(e, false),
            },
            UiEvent::Key(UiKey::Char(' ')) | UiEvent::Action(A_L_DONE) => {
                let done = !self.done;
                match self.mark(port, done) {
                    Ok(()) => self.say(if done { "The day is marked done." } else { "The day is marked not done." }, true),
                    Err(e) => self.say(e, false),
                }
            }
            UiEvent::Key(UiKey::Char('[')) | UiEvent::Action(A_L_PREV) if self.n > 1 => return Out::Day(self.n - 1),
            UiEvent::Key(UiKey::Char(']')) | UiEvent::Action(A_L_NEXT) if self.n < self.sessions => return Out::Day(self.n + 1),
            other => {
                self.scroll.event(other);
            }
        }
        Out::Stay
    }

    /// The tools of the page; `Err` is the sentence for the assistant.
    pub fn tool(&mut self, port: &mut dyn LessonPort, tool: &str, args: &Args) -> Result<String, String> {
        match tool {
            "learn_lesson_status" => {
                let state = if self.writing {
                    "being written".to_string()
                } else if self.asking {
                    "a question is being answered".to_string()
                } else if self.saved.is_some() {
                    "written and saved".to_string()
                } else {
                    "not written yet".to_string()
                };
                let qa = self.saved.as_ref().map_or(0, |l| l.qa.len());
                Ok(format!("Lesson of day {} of {} (\"{}\"): {state}, {} sections, {qa} questions asked, {}.", self.n, self.sessions, self.title, self.sections().len(), if self.done { "day done" } else { "day not done" }))
            }
            "learn_lesson_write" => {
                let level = match args.str("level").map(|l| l.trim().to_lowercase()).as_deref() {
                    None | Some("") | Some("normal") => 0,
                    Some("simpler") => -1,
                    Some("deeper") => 1,
                    Some(_) => return Err("the level is simpler, normal or deeper".into()),
                };
                // the person said yes to the tool's card; a saved lesson is replaced only when `replace` is true
                let replace = args.bool("replace").unwrap_or(false);
                if self.saved.is_some() && !replace {
                    return Err("A lesson is already saved for this day; say replace true to write it again.".into());
                }
                self.write(port, level, true)?;
                if self.in_dialog() {
                    return Ok("The writing model is on another machine, so the page asks the person first; nothing is sent until they say yes.".into());
                }
                Ok("The model is writing the lesson; it appears on the page.".into())
            }
            "learn_lesson_stop" => {
                if !(self.writing || self.asking) {
                    return Err("The model is not writing.".into());
                }
                self.stop(port);
                Ok("Stopped.".into())
            }
            "learn_lesson_ask" => {
                let q = args.str("question").ok_or("a question is needed")?.to_string();
                self.ask(port, &q)?;
                if self.in_dialog() {
                    return Ok("The writing model is on another machine, so the page asks the person first; nothing is sent until they say yes.".into());
                }
                Ok("The model is answering; the answer appears on the page and is kept with the lesson.".into())
            }
            "learn_lesson_read" => {
                let on = args.bool("on").unwrap_or(true);
                self.read(port, on)
            }
            "learn_lesson_pdf" => self.pdf(port),
            "learn_lesson_done" => {
                let done = args.bool("done").ok_or("done is true or false")?;
                self.mark(port, done)?;
                Ok(if done { "The day is marked done.".into() } else { "The day is marked not done.".into() })
            }
            other => Err(format!("this page has no tool `{other}`")),
        }
    }

    // ---- drawing

    fn buttons(&self, port_reading: bool) -> Vec<ButtonSpec<'static>> {
        let mut v: Vec<ButtonSpec> = Vec::new();
        if self.writing || self.asking {
            v.push(ButtonSpec { danger: true, key_hint: Some("Esc"), ..ButtonSpec::new("Stop", A_L_STOP, true) });
            return v;
        }
        let have = self.saved.is_some();
        v.push(ButtonSpec { key_hint: Some("w"), ..ButtonSpec::new(if have { "Write again" } else { "Write lesson" }, A_L_WRITE, !have) });
        if have {
            v.push(ButtonSpec { key_hint: Some("s"), ..ButtonSpec::new("Simpler", A_L_SIMPLER, false) });
            v.push(ButtonSpec { key_hint: Some("d"), ..ButtonSpec::new("Deeper", A_L_DEEPER, false) });
            v.push(ButtonSpec { key_hint: Some("a"), ..ButtonSpec::new("Ask a question", A_L_ASK, false) });
            v.push(ButtonSpec { key_hint: Some("r"), ..ButtonSpec::new(if port_reading || self.reading { "Stop reading" } else { "Read aloud" }, A_L_READ, false) });
            v.push(ButtonSpec { key_hint: Some("p"), ..ButtonSpec::new("Save as PDF", A_L_PDF, false) });
        }
        v.push(ButtonSpec { key_hint: Some("Space"), ..ButtonSpec::new(if self.done { "Mark day not done" } else { "Mark day done" }, A_L_DONE, have && !self.done) });
        let mut prev = ButtonSpec::new("Previous day", A_L_PREV, false);
        prev.enabled = self.n > 1;
        let mut next = ButtonSpec::new("Next day", A_L_NEXT, false);
        next.enabled = self.n < self.sessions;
        v.push(prev);
        v.push(next);
        v
    }

    /// The whole pane: Back and the day's title, the answer to the last act, the buttons and the lesson in a scrolling area.
    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let g = m.gutter();
        let (x, width) = (area.x + g, (area.w - BOTH_SIDES * g).max(0.0));
        let gap = m.gap(Space::Md);
        let mut y = area.y + gap;
        let title = format!("Day {}: {}", self.n, self.title);
        let spec = ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Back", A_L_BACK, false) };
        let bw = widgets::button_width(c, m, "Back").min(width);
        widgets::button_with(c, th, m, Rect::new(x, y, bw, m.control_h()), &spec);
        let big = m.size(TypeRole::Large);
        let tx = x + bw + gap;
        let t = fit(c, big, &title, TextStyle::Bold, (x + width - tx).max(0.0));
        c.text(tx, y + (m.control_h() - m.leading(big)) / 2.0, big, th.text, &t, TextStyle::Bold);
        c.hit(Rect::new(tx, y, (x + width - tx).max(0.0), m.control_h()), Hit::new(0, title, Role::Text));
        y += m.control_h() + gap;
        if let Some((text, good)) = self.msg.clone() {
            let cap = m.size(TypeRole::Small);
            let top = y;
            for row in iyakki_ui_sdk::chatview::wrap(c, cap, TextStyle::Regular, &text, width).iter().take(MESSAGE_LINES) {
                c.text(x, y, cap, if good { th.ok } else { th.err }, row, TextStyle::Regular);
                y += m.leading(cap);
            }
            c.hit(Rect::new(x, top, width, (y - top).max(m.min_target())), Hit::new(A_L_DISMISS, "Dismiss message", Role::Button).with_value(text));
            y += gap;
        }
        let specs = self.buttons(false);
        y = widgets::button_flow(c, th, m, Rect::new(x, y, width, 0.0), &specs).bottom + gap;
        let room = Rect::new(x, y, width, (area.bottom() - y - g).max(0.0));
        self.room = room;
        self.pic_w = (width - m.min_target()).clamp(0.0, m.size(TypeRole::Body) * PICTURE_EM);
        let mut scroll = std::mem::replace(&mut self.scroll, ScrollArea::new(A_L_SCROLL));
        let mut sel = std::mem::take(&mut self.sel);
        scroll.draw(c, th, m, room, &mut |cc0, view| {
            let mut cc = HitClip::over(cc0, view, m.min_target());
            sel.begin((room.x, room.y - view.top), m);
            self.content(&mut cc, th, m, view.w, &mut sel)
        });
        self.scroll = scroll;
        self.sel = sel;
        match &self.modal {
            Modal::Ask(f) => {
                f.run(self.now_ms);
                f.draw(c, th, m, area)
            }
            Modal::Regen(d, _) | Modal::Consent(d, ..) => {
                d.run(self.now_ms);
                d.draw(c, th, m, area)
            }
            Modal::None => {}
        }
        if let Some(f) = &self.fading {
            let closed = match f {
                Fading::Card(d) => {
                    d.run(self.now_ms);
                    d.is_closed(m)
                }
                Fading::Form(f) => {
                    f.run(self.now_ms);
                    f.is_closed(m)
                }
            };
            if closed {
                self.fading = None;
            } else {
                match f {
                    Fading::Card(d) => d.draw_closing(c, th, m, area),
                    Fading::Form(f) => f.draw_closing(c, th, m, area),
                }
            }
        }
    }

    fn content(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32, sel: &mut SelectableText) -> f32 {
        let gap = m.gap(Space::Md);
        let mut y = 0.0;
        let sections = self.sections();
        if sections.is_empty() {
            y = para(c, th, m, 0.0, y, w, TypeRole::Title, TEXT_MAIN, TextStyle::Bold, "What you will learn today") + gap;
            for goal in &self.goals {
                y = para(c, th, m, 0.0, y, w, TypeRole::Body, TEXT_MAIN, TextStyle::Regular, &format!("• {goal}")) + m.gap(Space::Sm);
            }
            y += gap;
            let words = if self.writing {
                "The model is starting to write; the lesson appears here."
            } else if self.saved.is_none() {
                "No lesson is written for this day yet. Press Write lesson: the day's topic goes to the writing model you chose in Settings, and the lesson is kept so you can read it again with no model."
            } else {
                ""
            };
            if !words.is_empty() {
                y = para(c, th, m, 0.0, y, w, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, words) + gap;
            }
        }
        if let Some(e) = &self.fail {
            y = para(c, th, m, 0.0, y, w, TypeRole::Body, TEXT_MAIN, TextStyle::Bold, e) + gap;
        }
        if self.writing || self.asking {
            let p = if self.phase.is_empty() { "Writing…".to_string() } else { self.phase.clone() };
            y = para(c, th, m, 0.0, y, w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, &p) + gap;
        }
        let pics = self.pictures();
        let shown_pic: Vec<Vec<usize>> = match (&self.live, &self.saved) {
            (Some(p), _) if self.writing => p.sections.iter().map(|s| s.pics.clone()).collect(),
            (_, Some(l)) => l.sections.iter().map(|s| s.pics.clone()).collect(),
            _ => Vec::new(),
        };
        self.tops.clear();
        for (i, (head, text)) in sections.iter().enumerate() {
            self.tops.push(y);
            let head_top = y;
            y = para(c, th, m, 0.0, y, w, TypeRole::Title, TEXT_MAIN, TextStyle::Bold, head);
            // the heading is a control: a click jumps to the section (F-SDK-3602)
            if i < MAX_SECTION_HITS {
                c.hit(Rect::new(0.0, head_top, w, (y - head_top).max(m.min_target())), Hit::new(A_L_SEC + i as u32, format!("Jump to {head}"), Role::Button));
            }
            y = sel_para(c, th, m, sel, y, w, TypeRole::Body, TEXT_MAIN, TextStyle::Regular, text) + gap;
            for &pi in shown_pic.get(i).map(Vec::as_slice).unwrap_or(&[]) {
                let Some((r, caption)) = pics.get(pi) else { continue };
                match self.pics.get(&pic_key(r, self.pic_w)) {
                    Some(img) => {
                        let k = (w / img.width.max(1) as f32).min(1.0);
                        let (iw, ih) = (img.width as f32 * k, img.height as f32 * k);
                        c.image(Rect::new(0.0, y, iw, ih), img);
                        c.hit(Rect::new(0.0, y, iw, ih), Hit::new(0, if caption.is_empty() { "picture".to_string() } else { caption.clone() }, Role::Image));
                        y += ih + m.gap(Space::Sm);
                    }
                    None => {
                        y = para(c, th, m, 0.0, y, w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, "Drawing the picture…");
                    }
                }
                if !caption.is_empty() {
                    y = para(c, th, m, 0.0, y, w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, caption) + gap;
                }
            }
        }
        let qa = self.saved.as_ref().map(|l| l.qa.clone()).unwrap_or_default();
        if !qa.is_empty() || self.answer.is_some() {
            y = para(c, th, m, 0.0, y, w, TypeRole::Title, TEXT_MAIN, TextStyle::Bold, "Questions") + m.gap(Space::Sm);
            for q in &qa {
                y = para(c, th, m, 0.0, y, w, TypeRole::Body, TEXT_MAIN, TextStyle::Bold, &q.q);
                y = sel_para(c, th, m, sel, y, w, TypeRole::Body, TEXT_MAIN, TextStyle::Regular, &q.a) + gap;
            }
            if let Some(a) = &self.answer {
                y = para(c, th, m, 0.0, y, w, TypeRole::Body, TEXT_MAIN, TextStyle::Bold, &self.question);
                let t = if a.is_empty() { "The model is answering…" } else { a.as_str() };
                y = para(c, th, m, 0.0, y, w, TypeRole::Body, TEXT_MAIN, TextStyle::Regular, t) + gap;
            }
        }
        y
    }
}

/// Wrapped text like [`para`], whose lines the selection widget also knows (F-SDK-3602): the lesson's own words can be selected with the pointer and copied. A line that
/// continues the one before it (a wrapped one) is copied with a space, a new paragraph with a line break. To remove: use `para` again and drop the `sel` field.
#[allow(clippy::too_many_arguments)]
fn sel_para(c: &mut dyn Canvas, th: &Theme, m: &Metrics, sel: &mut SelectableText, y: f32, w: f32, role: TypeRole, kind: u8, style: TextStyle, text: &str) -> f32 {
    let size = m.size(role);
    let mut soft = Vec::new();
    for p in text.split('\n') {
        soft.extend((0..iyakki_ui_sdk::chatview::wrap(c, size, style, p, w).len()).map(|k| k > 0));
    }
    let mut y = y;
    for (i, l) in iyakki_ui_sdk::chatview::wrap(c, size, style, text, w).iter().enumerate() {
        sel.line(c, th, (0.0, y), size, style, l, soft.get(i).copied().unwrap_or(false));
        c.text(0.0, y, size, super::text_color(th, kind), l, style);
        y += m.leading(size);
    }
    y
}
