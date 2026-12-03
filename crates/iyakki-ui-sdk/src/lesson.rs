//! The LESSON port: what the LEARN app needs to show, write and question the written lesson of one day of a study plan (F-SDK-1041), and nothing else. The
//! lesson is the pure study model's (`iyakki_study_model::studylesson`: sections, pictures, questions asked), so the older tile, the chat's study tools and this
//! app keep one saved file. The writer is the model the person chose (the same model-and-chat port TALES writes its stories with): it is given no tools and
//! can only write; the code strips markup and caps every size; a finished lesson is saved by the core next to the plan, so opening it again needs no model.
//!
//! Everything is asked and answered without waiting: the app starts a write or a question and takes what the model has written so far with
//! [`LessonPort::poll`] on its heartbeat (the same app runs where there is no thread: a browser tab, a WASM tile). Starting a write is the person's own act
//! (a button, or a chat tool that asks first); opening a page never sends anything to a model.
//!
//! [`MemLessons`] is the in-memory port for tests and the preview: a scripted model that streams a lesson over several polls (or holds), refuses when no
//! model is set up, fails on request, answers questions, a reader that says whether it is reading, and a record of every ask. Clones share one state.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

pub use iyakki_study_model::studylesson::{goals, Lesson, Parsed, Picture, Qa, Section, MAX_QUESTION};

/// A picture of a lesson, decoded for the canvas.
#[derive(Clone, Debug)]
pub struct LessonPicture {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<Vec<u8>>,
}

/// Which picture is asked for: one of the lesson being written (by its number) or one of a saved lesson (by its file).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PicRef {
    Live(usize),
    Saved { plan: String, n: usize, file: String },
}

/// What finished since the last poll, in order.
#[derive(Clone, Debug)]
pub enum LessonEvent {
    /// The text so far.
    Text(Parsed),
    /// A plain sentence about what is being done now.
    Phase(String),
    /// The lesson is written and saved (or the sentence that says why not).
    Done(Result<Lesson, String>),
    /// The answer so far.
    Answer(String),
    /// The answer is finished and saved with the lesson (or the sentence that says why not).
    AskDone(Result<String, String>),
}

/// What the LEARN app asks of the rest of the system for lessons. The port knows who is signed in; every refusal is a sentence.
pub trait LessonPort {
    /// The saved lesson of session `n` (1-based) of a plan, when there is one.
    fn saved(&mut self, plan: &str, n: usize) -> Option<Lesson>;
    /// A writing model is set up (`Err` is the sentence that says what to do).
    fn model_ready(&mut self) -> Result<(), String>;
    /// Start writing the lesson of session `n` of a plan at `level` (-1 simpler, 0 normal, 1 deeper): the person's own act. The model gets no tools.
    fn write(&mut self, plan: &str, n: usize, level: i32) -> Result<(), String>;
    /// Start answering a question about the saved lesson; the exchange is saved with it.
    fn ask(&mut self, plan: &str, n: usize, question: &str) -> Result<(), String>;
    /// Stop the write or the answer; what came so far stays on the page and is not saved.
    fn cancel(&mut self);
    /// What finished since the last call.
    fn poll(&mut self) -> Vec<LessonEvent>;
    /// A picture decoded to at most `max_w` pixels wide, when it is there.
    fn picture(&mut self, which: &PicRef, max_w: f32) -> Option<LessonPicture>;
    /// Start reading `text` aloud (the voice the person chose): how many parts, or the sentence that says why not.
    fn read_aloud(&mut self, text: &str) -> Result<usize, String>;
    /// Is the voice reading now?
    fn reading(&mut self) -> bool;
    fn stop_reading(&mut self);
    /// Write the lesson as a PDF in the person's Downloads under their file rules: the sentence to show.
    fn export_pdf(&mut self, plan: &str, n: usize) -> Result<String, String>;
    /// Take the lesson as the person's next one to be done (tick the session): the same as the plan page's tick; `Err` is the sentence to show.
    fn set_done(&mut self, plan: &str, n: usize, done: bool) -> Result<(), String>;
    /// The card to show before a write or a question is sent, when the writing model is on a machine the person has not agreed to yet (F-SDK-3602). `None`: the model
    /// is on this computer, or the person already agreed.
    fn consent(&mut self) -> Option<crate::voice::Consent> {
        None
    }
    /// The person said yes to sending the day's topic (and a question) to this machine.
    fn allow_server(&mut self, _server: &str) -> Result<(), String> {
        Ok(())
    }
    /// Put a text in the person's copy slot (the part of the lesson they selected).
    fn copy(&mut self, _text: &str) {}
}

// ---------------------------------------------------------------------------------------------------------------------
// the in-memory port
// ---------------------------------------------------------------------------------------------------------------------

struct Mem {
    saved: Vec<Lesson>,
    ready: Result<(), String>,
    /// What the scripted model writes (each part arrives on one poll), and what it answers.
    script: Vec<Section>,
    pictures: usize,
    fail_with: Option<String>,
    hold: bool,
    queue: Vec<LessonEvent>,
    /// The parts of the lesson being written still to come.
    coming: Vec<LessonEvent>,
    writing: bool,
    asked: Vec<String>,
    reading: bool,
    read_fail: Option<String>,
    read_log: Vec<String>,
    exported: Vec<(String, usize)>,
    done: Vec<(String, usize, bool)>,
    cancels: usize,
    clock: i64,
    pending: Option<(String, usize, i32)>,
    consent: Option<crate::voice::Consent>,
    agreed: Vec<String>,
    copied: Vec<String>,
}

/// The in-memory port.
#[derive(Clone)]
pub struct MemLessons(Rc<RefCell<Mem>>);

impl Default for MemLessons {
    fn default() -> Self {
        MemLessons::new()
    }
}

fn sec(title: &str, text: &str) -> Section {
    Section { title: title.into(), text: text.into(), pics: Vec::new() }
}

impl MemLessons {
    /// A model is set up, nothing is saved; the scripted lesson has three sections and one picture.
    pub fn new() -> MemLessons {
        let mut s1 = sec("Explanation", "A variable is a name for a value. You can read it and change it.");
        s1.pics = vec![0];
        MemLessons(Rc::new(RefCell::new(Mem {
            saved: Vec::new(),
            ready: Ok(()),
            script: vec![s1, sec("Worked example", "Let count be 1, then add 2: the count is 3."), sec("Recap", "A variable holds a value under a name.")],
            pictures: 1,
            fail_with: None,
            hold: false,
            queue: Vec::new(),
            coming: Vec::new(),
            writing: false,
            asked: Vec::new(),
            reading: false,
            read_fail: None,
            read_log: Vec::new(),
            exported: Vec::new(),
            done: Vec::new(),
            cancels: 0,
            clock: 100,
            pending: None,
            consent: None,
            agreed: Vec::new(),
            copied: Vec::new(),
        })))
    }

    /// No writing model is set up: `write` and `ask` refuse with this sentence.
    pub fn no_model(why: &str) -> MemLessons {
        let m = MemLessons::new();
        m.0.borrow_mut().ready = Err(why.into());
        m
    }

    /// The writing model is on this machine, which the person has not agreed to yet: `consent` offers the card until `allow_server` is told yes.
    pub fn needs_consent(server: &str) -> MemLessons {
        let m = MemLessons::new();
        m.0.borrow_mut().consent = Some(crate::voice::Consent { server: server.into(), text: format!("The day's topic goes to {server} to have the lesson written.") });
        m
    }

    /// The machines the person said yes to.
    pub fn agreed(&self) -> Vec<String> {
        self.0.borrow().agreed.clone()
    }

    /// Every text put in the copy slot.
    pub fn copied(&self) -> Vec<String> {
        self.0.borrow().copied.clone()
    }

    /// A lesson already saved for session `n` of a plan.
    pub fn save(&self, plan: &str, n: usize, sections: &[(&str, &str)]) {
        let l = Lesson { plan: plan.into(), session: n, level: 0, created: 1, sections: sections.iter().map(|(t, x)| sec(t, x)).collect(), pictures: Vec::new(), qa: Vec::new() };
        self.0.borrow_mut().saved.retain(|x| !(x.plan == plan && x.session == n));
        self.0.borrow_mut().saved.push(l);
    }

    /// The next write fails after its first part with this sentence.
    pub fn fail_next(&self, why: &str) {
        self.0.borrow_mut().fail_with = Some(why.into());
    }

    /// While held, a started write or question does not answer.
    pub fn hold(&self, on: bool) {
        self.0.borrow_mut().hold = on;
    }

    pub fn reading_fails(&self, why: &str) {
        self.0.borrow_mut().read_fail = Some(why.into());
    }

    /// Everything the app asked, in order (`write p1 2 level 0`, `ask p1 2 what is a loop`, `cancel` ...).
    pub fn asked(&self) -> Vec<String> {
        self.0.borrow().asked.clone()
    }

    pub fn read_log(&self) -> Vec<String> {
        self.0.borrow().read_log.clone()
    }

    pub fn exported(&self) -> Vec<(String, usize)> {
        self.0.borrow().exported.clone()
    }

    pub fn ticks(&self) -> Vec<(String, usize, bool)> {
        self.0.borrow().done.clone()
    }

    pub fn cancels(&self) -> usize {
        self.0.borrow().cancels
    }

    pub fn saved_of(&self, plan: &str, n: usize) -> Option<Lesson> {
        self.0.borrow().saved.iter().find(|l| l.plan == plan && l.session == n).cloned()
    }

    /// The made-up picture: a flat colour of the width asked for.
    fn flat(max_w: f32) -> LessonPicture {
        let w = max_w.clamp(8.0, 400.0) as u32;
        let h = w / 2;
        LessonPicture { width: w, height: h, rgba: Arc::new(vec![180; (w * h * 4) as usize]) }
    }
}

impl LessonPort for MemLessons {
    fn saved(&mut self, plan: &str, n: usize) -> Option<Lesson> {
        self.saved_of(plan, n)
    }

    fn model_ready(&mut self) -> Result<(), String> {
        self.0.borrow().ready.clone()
    }

    fn write(&mut self, plan: &str, n: usize, level: i32) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        m.asked.push(format!("write {plan} {n} level {level}"));
        m.ready.clone()?;
        if m.writing {
            return Err("A lesson is already being written.".into());
        }
        m.writing = true;
        m.queue.clear();
        m.coming.clear();
        m.pending = Some((plan.to_string(), n, level));
        m.queue.push(LessonEvent::Phase("Writing the lesson…".into()));
        // one part per poll: the sections so far, then the end (or the failure after the first part)
        let script = m.script.clone();
        let (pics, fails) = (m.pictures, m.fail_with.is_some());
        for k in 1..=script.len() {
            m.coming.push(LessonEvent::Text(Parsed { sections: script[..k].to_vec(), pictures: (0..pics).map(|i| Picture { caption: format!("Picture {}", i + 1), brief: "a picture".into(), file: String::new(), how: "placeholder".into() }).collect() }));
            if k == 1 && fails {
                break;
            }
        }
        Ok(())
    }

    fn ask(&mut self, plan: &str, n: usize, question: &str) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        m.asked.push(format!("ask {plan} {n} {question}"));
        m.ready.clone()?;
        if question.trim().is_empty() {
            return Err("Type a question first.".into());
        }
        if !m.saved.iter().any(|l| l.plan == plan && l.session == n) {
            return Err("Write the lesson first; a question is about a saved lesson.".into());
        }
        m.coming.clear();
        m.queue.clear();
        m.coming.push(LessonEvent::Answer("A loop repeats".into()));
        m.coming.push(LessonEvent::Answer("A loop repeats a step.".into()));
        m.coming.push(LessonEvent::AskDone(Ok(format!("A loop repeats a step. ({})", question.trim()))));
        m.pending = Some((plan.to_string(), n, i32::MIN));
        Ok(())
    }

    fn cancel(&mut self) {
        let mut m = self.0.borrow_mut();
        m.asked.push("cancel".into());
        m.cancels += 1;
        m.coming.clear();
        m.writing = false;
        m.pending = None;
    }

    fn poll(&mut self) -> Vec<LessonEvent> {
        let mut m = self.0.borrow_mut();
        if m.hold {
            return Vec::new();
        }
        let mut out = std::mem::take(&mut m.queue);
        if m.coming.is_empty() {
            return out;
        }
        let next = m.coming.remove(0);
        // a finished answer is saved with the lesson
        if let LessonEvent::AskDone(Ok(a)) = &next {
            if let Some((plan, n, _)) = m.pending.clone() {
                let q = m.asked.iter().rev().find(|s| s.starts_with(&format!("ask {plan} {n} "))).map(|s| s[format!("ask {plan} {n} ").len()..].to_string()).unwrap_or_default();
                if let Some(l) = m.saved.iter_mut().find(|l| l.plan == plan && l.session == n) {
                    l.qa.push(Qa { q, a: a.clone() });
                }
            }
            m.pending = None;
        }
        out.push(next);
        if m.coming.is_empty() && m.writing {
            // the end of a write: the failure, or the saved lesson
            m.writing = false;
            let (plan, n, level) = m.pending.take().unwrap_or_default();
            if let Some(why) = m.fail_with.take() {
                out.push(LessonEvent::Done(Err(why)));
            } else {
                m.clock += 1;
                let sections = m.script.clone();
                let pictures: Vec<Picture> = (0..m.pictures).map(|i| Picture { caption: format!("Picture {}", i + 1), brief: "a picture".into(), file: format!("pic{}.svg", i + 1), how: "placeholder".into() }).collect();
                let l = Lesson { plan: plan.clone(), session: n, level, created: m.clock, sections, pictures, qa: Vec::new() };
                m.saved.retain(|x| !(x.plan == plan && x.session == n));
                m.saved.push(l.clone());
                out.push(LessonEvent::Done(Ok(l)));
            }
        }
        out
    }

    fn picture(&mut self, _which: &PicRef, max_w: f32) -> Option<LessonPicture> {
        Some(MemLessons::flat(max_w))
    }

    fn read_aloud(&mut self, text: &str) -> Result<usize, String> {
        let mut m = self.0.borrow_mut();
        if let Some(e) = m.read_fail.clone() {
            return Err(e);
        }
        if text.trim().is_empty() {
            return Err("There is no lesson to read yet.".into());
        }
        m.reading = true;
        m.read_log.push(text.to_string());
        Ok(text.split(". ").count())
    }

    fn reading(&mut self) -> bool {
        self.0.borrow().reading
    }

    fn stop_reading(&mut self) {
        self.0.borrow_mut().reading = false;
    }

    fn export_pdf(&mut self, plan: &str, n: usize) -> Result<String, String> {
        let mut m = self.0.borrow_mut();
        if !m.saved.iter().any(|l| l.plan == plan && l.session == n) {
            return Err("Write the lesson first; there is nothing to save as a PDF yet.".into());
        }
        m.exported.push((plan.to_string(), n));
        Ok(format!("Saved the lesson as lesson-{plan}-{n}.pdf in Downloads."))
    }

    fn set_done(&mut self, plan: &str, n: usize, done: bool) -> Result<(), String> {
        self.0.borrow_mut().done.push((plan.to_string(), n, done));
        Ok(())
    }

    fn consent(&mut self) -> Option<crate::voice::Consent> {
        let m = self.0.borrow();
        m.consent.clone().filter(|c| !m.agreed.contains(&c.server))
    }

    fn allow_server(&mut self, server: &str) -> Result<(), String> {
        self.0.borrow_mut().agreed.push(server.to_string());
        Ok(())
    }

    fn copy(&mut self, text: &str) {
        self.0.borrow_mut().copied.push(text.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drain(p: &mut MemLessons, polls: usize) -> Vec<LessonEvent> {
        (0..polls).flat_map(|_| p.poll()).collect()
    }

    #[test]
    fn a_write_streams_the_sections_one_by_one_and_ends_with_the_saved_lesson() {
        let mut p = MemLessons::new();
        p.write("p1", 2, 0).unwrap();
        let ev = drain(&mut p, 5);
        let texts: Vec<usize> = ev.iter().filter_map(|e| if let LessonEvent::Text(t) = e { Some(t.sections.len()) } else { None }).collect();
        assert_eq!(texts, vec![1, 2, 3], "the page grows part by part");
        let Some(LessonEvent::Done(Ok(l))) = ev.last() else { panic!("{ev:?}") };
        assert_eq!((l.plan.as_str(), l.session, l.sections.len()), ("p1", 2, 3));
        assert_eq!(p.saved("p1", 2).unwrap().sections.len(), 3, "kept for the next time");
    }

    #[test]
    fn a_model_that_is_not_set_up_refuses_in_words_and_a_second_write_is_refused_while_one_runs() {
        let mut p = MemLessons::no_model("No writing model is set up: add one in Settings.");
        assert!(p.write("p1", 1, 0).unwrap_err().contains("No writing model"));
        assert!(p.ask("p1", 1, "why").is_err());
        let mut q = MemLessons::new();
        q.write("p1", 1, 0).unwrap();
        assert!(q.write("p1", 1, 0).unwrap_err().contains("already"));
    }

    #[test]
    fn a_failed_write_says_why_and_saves_nothing() {
        let mut p = MemLessons::new();
        p.fail_next("The model did not answer.");
        p.write("p1", 1, 0).unwrap();
        let ev = drain(&mut p, 4);
        assert!(matches!(ev.last(), Some(LessonEvent::Done(Err(e))) if e == "The model did not answer."), "{ev:?}");
        assert!(p.saved("p1", 1).is_none());
    }

    #[test]
    fn a_question_needs_a_saved_lesson_and_the_answer_is_saved_with_it() {
        let mut p = MemLessons::new();
        assert!(p.ask("p1", 1, "what is a loop?").unwrap_err().contains("Write the lesson first"));
        p.save("p1", 1, &[("Explanation", "text")]);
        assert!(p.ask("p1", 1, "  ").is_err());
        p.ask("p1", 1, "what is a loop?").unwrap();
        let ev = drain(&mut p, 4);
        assert!(matches!(ev.last(), Some(LessonEvent::AskDone(Ok(a))) if a.contains("A loop repeats")), "{ev:?}");
        assert_eq!(p.saved("p1", 1).unwrap().qa.len(), 1);
        assert_eq!(p.saved("p1", 1).unwrap().qa[0].q, "what is a loop?");
    }

    #[test]
    fn cancel_stops_what_is_coming_and_a_held_port_does_not_answer() {
        let mut p = MemLessons::new();
        p.hold(true);
        p.write("p1", 1, 1).unwrap();
        assert!(p.poll().is_empty());
        p.hold(false);
        p.poll();
        p.cancel();
        assert!(p.poll().is_empty() && p.saved("p1", 1).is_none());
        assert_eq!(p.cancels(), 1);
        assert!(p.write("p1", 1, 0).is_ok(), "a new write may start after a cancel");
    }

    #[test]
    fn reading_and_the_pdf_follow_their_rules() {
        let mut p = MemLessons::new();
        assert!(p.read_aloud(" ").is_err());
        assert_eq!(p.read_aloud("One. Two. Three.").unwrap(), 3);
        assert!(p.reading());
        p.stop_reading();
        assert!(!p.reading());
        p.reading_fails("No sound output.");
        assert_eq!(p.read_aloud("x").unwrap_err(), "No sound output.");
        assert!(p.export_pdf("p1", 1).is_err());
        p.save("p1", 1, &[("a", "b")]);
        assert!(p.export_pdf("p1", 1).unwrap().contains("Downloads"));
        assert_eq!(p.exported(), vec![("p1".to_string(), 1)]);
    }
}
