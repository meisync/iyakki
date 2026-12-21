//! The `learn` domain of the browser tile host (F-SDK-2487): what the LEARN tile (`iyakki-app-learn`, the wire is written in its `core_port.rs`) asks of the core,
//! answered over the SDK's `LearnPort`: the person's study store, the calendar and the PDF export under the person's file rules. The real port is
//! [`ServicesLearn`], over the same study and calendar stores the chat's `study_*` tools use, so a plan made in the chat is in the tile and a session ticked in the
//! tile is seen by the chat. Plans and quizzes travel as the study model's own serde shapes.

use super::tiledomain::{args, clean, counted, done, lock, num, text, TileDomain};
use crate::services::Services;
use iyakki_sec::policy::Policy;
use iyakki_ui_sdk::learn::{Export, LearnPort};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

/// Run one call of the tile on a port; the text is the JSON `CoreLearn` decodes.
pub fn call_on(port: &mut dyn LearnPort, audit: &dyn Fn(&str, &str), method: &str, json: &str) -> Result<String, String> {
    let a = args(json)?;
    let picks = |v: &Value| -> Vec<Option<usize>> { v.get("picks").and_then(Value::as_array).map(|l| l.iter().map(|x| x.as_u64().map(|n| n as usize)).collect()).unwrap_or_default() };
    Ok(match method {
        "plans" => json!({ "plans": port.plans() }).to_string(),
        "quizzes" => json!({ "quizzes": port.quizzes() }).to_string(),
        "record_attempt" => done(port.record_attempt(text(&a, "quiz"), &picks(&a))),
        "flag_question" => done(port.flag_question(text(&a, "quiz"), num(&a, "q") as usize, a["flagged"].as_bool().unwrap_or(false))),
        "set_done" => done(port.set_done(text(&a, "plan"), num(&a, "n") as usize, a["done"].as_bool().unwrap_or(false))),
        "delete_quiz" => done(port.delete_quiz(text(&a, "id"))),
        "delete_plan" => done(port.delete_plan(text(&a, "id")).map(|_| ())),
        "to_calendar" => counted(port.to_calendar(text(&a, "id")), "n"),
        "calendar_remove" => counted(port.calendar_remove(text(&a, "id")), "n"),
        "export_pdf" => {
            let item = if a["quiz"].is_string() { Export::Quiz { id: text(&a, "quiz").to_string(), key: a["key"].as_bool().unwrap_or(false) } } else { Export::Plan(text(&a, "plan").to_string()) };
            match port.export_pdf(&item) {
                Ok(m) => json!({ "message": m }).to_string(),
                Err(e) => json!({ "error": e }).to_string(),
            }
        }
        "audit" => {
            audit(&clean(text(&a, "action")), &clean(text(&a, "subject")));
            json!({}).to_string()
        }
        _ => return Err("unknown method".into()),
    })
}

/// The sentence of a machine that does not write lessons for the browser tile.
pub const NO_LESSONS: &str = "This computer does not write lessons in the browser yet.";

/// One person's LEARN domain over a port, and over a lesson port when the machine has one (the written lessons travel as `lesson_*` calls of the same domain,
/// `iyakki_sdk_tile::lesson`; without a lesson port each of them is refused in words).
pub struct LearnDomain(Mutex<Box<dyn LearnPort + Send>>, Option<Mutex<Box<dyn iyakki_ui_sdk::lesson::LessonPort + Send>>>);

impl LearnDomain {
    pub fn new(port: Box<dyn LearnPort + Send>) -> LearnDomain {
        LearnDomain(Mutex::new(port), None)
    }

    /// The same domain with the written lessons answered by `lessons`.
    pub fn with_lessons(mut self, lessons: Box<dyn iyakki_ui_sdk::lesson::LessonPort + Send>) -> LearnDomain {
        self.1 = Some(Mutex::new(lessons));
        self
    }
}

impl TileDomain for LearnDomain {
    fn call(&self, method: &str, json: &str, audit: &dyn Fn(&str, &str)) -> Result<String, String> {
        if iyakki_sdk_tile::lesson::is_lesson_method(method) {
            return match &self.1 {
                Some(l) => iyakki_sdk_tile::lesson::serve(&mut **lock(l), method, json),
                None => Ok(json!({ "error": NO_LESSONS }).to_string()),
            };
        }
        call_on(&mut **lock(&self.0), audit, method, json)
    }
}

/// The person's study files, the calendar and the PDF export, over the machine's services. Mirrors the shell's `CoreLearnPort`, which is over the same stores.
pub struct ServicesLearn {
    pub svc: Arc<Services>,
    pub user: String,
    pub policy: Policy,
    pub audit: Arc<dyn Fn(&str, &str) + Send + Sync>,
}

impl ServicesLearn {
    fn calendar(&self) -> iyakki_agent_api::StudyOverCalendar {
        iyakki_agent_api::StudyOverCalendar { study: self.svc.study.clone(), calendar: self.svc.calendar.clone() }
    }
}

impl LearnPort for ServicesLearn {
    fn plans(&mut self) -> Vec<iyakki_ui_sdk::learn::Plan> {
        self.svc.study.plans(&self.user)
    }

    fn quizzes(&mut self) -> Vec<iyakki_ui_sdk::learn::Quiz> {
        self.svc.study.quizzes(&self.user)
    }

    fn record_attempt(&mut self, quiz: &str, picks: &[Option<usize>]) -> Result<(), String> {
        self.svc.study.record_attempt(&self.user, quiz, picks, crate::clock::now_unix()).map(|_| ())
    }

    fn flag_question(&mut self, quiz: &str, q: usize, flagged: bool) -> Result<(), String> {
        self.svc.study.flag_question(&self.user, quiz, q, flagged)
    }

    fn set_done(&mut self, plan: &str, n: usize, done: bool) -> Result<(), String> {
        self.svc.study.set_done(&self.user, plan, n, done).map(|_| ())
    }

    fn delete_quiz(&mut self, id: &str) -> Result<(), String> {
        self.svc.study.delete_quiz(&self.user, id)
    }

    fn delete_plan(&mut self, id: &str) -> Result<(), String> {
        use iyakki_agent_api::StudyCalendarApi;
        self.calendar().delete_plan(&self.user, id).map(|_| ())
    }

    fn to_calendar(&mut self, id: &str) -> Result<usize, String> {
        use iyakki_agent_api::StudyCalendarApi;
        self.calendar().to_calendar(&self.user, id, &iyakki_clock::Zone::system())
    }

    fn calendar_remove(&mut self, id: &str) -> Result<usize, String> {
        use iyakki_agent_api::StudyCalendarApi;
        self.calendar().calendar_remove(&self.user, id)
    }

    fn export_pdf(&mut self, item: &Export) -> Result<String, String> {
        let it = match item {
            Export::Plan(id) => iyakki_shared::studypdf::Item::Plan(id.clone()),
            Export::Quiz { id, key } => iyakki_shared::studypdf::Item::Quiz { id: id.clone(), key: *key },
        };
        let m = crate::studypdf::export(&self.svc.study, &self.policy, &self.user, self.svc.dir(), &it, iyakki_pdf::PageSize::A4, None)?;
        (self.audit)("learn.pdf", &format!("{it:?}"));
        Ok(m)
    }
}

/// The sentence of a machine whose browser tile cannot write or read aloud: the writing model, the voice and the PDF belong to the LEARN app on the computer itself.
pub const LESSONS_AT_THE_COMPUTER: &str = "Writing, questions, reading aloud and PDFs of a lesson are done in the LEARN app on the computer. Here you can read the lessons that are saved and tick the day.";

/// The saved lessons of the person's study files for the browser tile (F-SDK-6005): the same files the LEARN app on the computer, the older tile and the chat's study
/// tools keep, so a lesson written there is read here with no model. Reading aloud and the PDF are refused in words ([`LESSONS_AT_THE_COMPUTER`]). With a writer ([`StudyLessons::with_writer`], F-SDK-7704) a lesson is
/// written and a question answered by the chat model the person chose, on a thread of its own, as the desktop app does; without one a write is refused in words too.
/// Pictures are drawn through the leaf decoder `iyakki-picdecode` (F-SDK-7705): PNG, JPEG, GIF, WebP and SVG without its text.
/// To remove: delete this type and the `with_lessons` call in `real.rs`; the browser then refuses every lesson call in words as before.
pub struct StudyLessons {
    study: Arc<dyn iyakki_agent_api::StudyApi>,
    user: String,
    audit: Arc<dyn Fn(&str, &str) + Send + Sync>,
    /// The writing model (F-SDK-7704): the chat the person chose, the files the lesson is kept in and the speech kit that says whether that model is on another machine.
    writer: Option<LessonWriter>,
    run: Option<Run>,
    /// The bytes of the pictures of the lesson being written, by number (drawn on request by `picture`, F-SDK-7705).
    live: Vec<Option<Vec<u8>>>,
}

/// What writing a lesson needs besides the study files.
struct LessonWriter {
    chat: Arc<dyn crate::chat::ChatBackend>,
    host: Arc<dyn iyakki_shared::studylesson::LessonHost>,
    kit: Arc<dyn iyakki_agent_api::SpeechKit>,
}

/// What the thread that writes sends back.
enum Msg {
    Text(iyakki_ui_sdk::lesson::Parsed),
    Pic(usize, Vec<u8>),
    Phase(String),
    Done(Result<iyakki_ui_sdk::lesson::Lesson, String>),
    Answer(String),
    AskDone(Result<String, String>),
}

struct Run {
    rx: std::sync::mpsc::Receiver<Msg>,
    stop: Arc<std::sync::atomic::AtomicBool>,
}

impl StudyLessons {
    pub fn new(study: Arc<dyn iyakki_agent_api::StudyApi>, user: &str, audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> StudyLessons {
        StudyLessons { study, user: user.to_string(), audit, writer: None, run: None, live: Vec::new() }
    }

    /// The same port able to write lessons and answer questions with this chat model (F-SDK-7704). The day's topic is sent only when the speech kit says the model is on this
    /// computer or one the person agreed to; a model on another machine is agreed to once in the LEARN app on the computer.
    pub fn with_writer(mut self, chat: Arc<dyn crate::chat::ChatBackend>, host: Arc<dyn iyakki_shared::studylesson::LessonHost>, kit: Arc<dyn iyakki_agent_api::SpeechKit>) -> StudyLessons {
        self.writer = Some(LessonWriter { chat, host, kit });
        self
    }

    /// Can the model be used now (`Err` is the sentence)?
    fn check_model(&self) -> Result<&LessonWriter, String> {
        let w = self.writer.as_ref().ok_or_else(|| LESSONS_AT_THE_COMPUTER.to_string())?;
        match w.kit.revise_target(&iyakki_shared::revise::Context::default()) {
            iyakki_shared::dictfix::Target::NoModel => Err("No chat model is set up. Choose one in Settings -> Models.".into()),
            iyakki_shared::dictfix::Target::NeedsConsent(..) => Err("The writing model is on another machine you have not agreed to yet. Agree to it once in the LEARN app on the computer, then write here.".into()),
            iyakki_shared::dictfix::Target::Ready(_) => Ok(w),
        }
    }

    fn plan(&self, id: &str) -> Result<iyakki_shared::study::Plan, String> {
        self.study.plan(&self.user, id)
    }
}

impl iyakki_ui_sdk::lesson::LessonPort for StudyLessons {
    fn saved(&mut self, plan: &str, n: usize) -> Option<iyakki_ui_sdk::lesson::Lesson> {
        self.study.lesson(&self.user, plan, n)
    }
    fn model_ready(&mut self) -> Result<(), String> {
        self.check_model().map(|_| ())
    }
    fn write(&mut self, plan: &str, n: usize, level: i32) -> Result<(), String> {
        if self.run.is_some() {
            return Err("The model is already writing.".into());
        }
        let (chat, host) = {
            let w = self.check_model()?;
            (w.chat.clone(), w.host.clone())
        };
        let p = self.plan(plan)?;
        if n == 0 || n > p.sessions.len() {
            return Err(format!("This plan has days 1 to {}.", p.sessions.len()));
        }
        (self.audit)("learn.lesson", &format!("plan {plan} day {n} level {level}"));
        let (tx, rx) = std::sync::mpsc::channel();
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (stop2, user) = (stop.clone(), self.user.clone());
        std::thread::Builder::new()
            .name("iyakki-lesson".into())
            .spawn(move || {
                let cell = std::cell::RefCell::new(tx.clone());
                let mut on_text = |t: &iyakki_ui_sdk::lesson::Parsed| {
                    let _ = cell.borrow().send(Msg::Text(t.clone()));
                };
                let mut on_pic = |i: usize, _ext: &str, b: &[u8]| {
                    let _ = cell.borrow().send(Msg::Pic(i, b.to_vec()));
                };
                let mut on_phase = |s: &str| {
                    let _ = cell.borrow().send(Msg::Phase(s.to_string()));
                };
                let r = iyakki_shared::studylesson::generate(chat.as_ref(), host.as_ref(), &user, &p, n, level, &mut iyakki_shared::studylesson::Hooks { on_text: &mut on_text, on_pic: &mut on_pic, on_phase: &mut on_phase, stop: &stop2 });
                let _ = tx.send(Msg::Done(r));
            })
            .map_err(|e| format!("the lesson could not be started: {e}"))?;
        self.live.clear();
        self.run = Some(Run { rx, stop });
        Ok(())
    }
    fn ask(&mut self, plan: &str, n: usize, question: &str) -> Result<(), String> {
        if self.run.is_some() {
            return Err("The model is already writing.".into());
        }
        let (chat, host) = {
            let w = self.check_model()?;
            (w.chat.clone(), w.host.clone())
        };
        let p = self.plan(plan)?;
        let lesson = self.study.lesson(&self.user, plan, n).ok_or("Write the lesson first; a question is about a saved lesson.")?;
        (self.audit)("learn.ask", &format!("plan {plan} day {n} question {} chars", question.chars().count()));
        let (tx, rx) = std::sync::mpsc::channel();
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (stop2, user, q) = (stop.clone(), self.user.clone(), question.to_string());
        std::thread::Builder::new()
            .name("iyakki-lesson-ask".into())
            .spawn(move || {
                let t = tx.clone();
                let r = iyakki_shared::studylesson::ask(chat.as_ref(), host.as_ref(), &user, &p, &lesson, &q, &stop2, &mut |a| {
                    let _ = t.send(Msg::Answer(a.to_string()));
                });
                let _ = tx.send(Msg::AskDone(r));
            })
            .map_err(|e| format!("the question could not be sent: {e}"))?;
        self.run = Some(Run { rx, stop });
        Ok(())
    }
    fn cancel(&mut self) {
        if let Some(r) = self.run.take() {
            r.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }
    fn poll(&mut self) -> Vec<iyakki_ui_sdk::lesson::LessonEvent> {
        use iyakki_ui_sdk::lesson::LessonEvent;
        use std::sync::mpsc::TryRecvError;
        let mut out = Vec::new();
        let mut ended = false;
        if let Some(r) = &self.run {
            loop {
                match r.rx.try_recv() {
                    Ok(Msg::Text(p)) => out.push(LessonEvent::Text(p)),
                    Ok(Msg::Pic(i, b)) => {
                        if self.live.len() <= i {
                            self.live.resize(i + 1, None);
                        }
                        self.live[i] = Some(b);
                    }
                    Ok(Msg::Phase(s)) => out.push(LessonEvent::Phase(s)),
                    Ok(Msg::Done(d)) => {
                        out.push(LessonEvent::Done(d));
                        ended = true;
                    }
                    Ok(Msg::Answer(a)) => out.push(LessonEvent::Answer(a)),
                    Ok(Msg::AskDone(d)) => {
                        out.push(LessonEvent::AskDone(d));
                        ended = true;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        if !ended {
                            out.push(LessonEvent::Done(Err("The lesson writer stopped without an answer.".into())));
                        }
                        ended = true;
                        break;
                    }
                }
            }
        }
        if ended {
            self.run = None;
        }
        out
    }
    fn picture(&mut self, which: &iyakki_ui_sdk::lesson::PicRef, max_w: f32) -> Option<iyakki_ui_sdk::lesson::LessonPicture> {
        use iyakki_ui_sdk::lesson::{LessonPicture, PicRef};
        // the bytes of the saved file (the study store refuses a name that leaves the lesson's folder) or of the lesson being written
        let bytes = match which {
            PicRef::Live(i) => self.live.get(*i).cloned().flatten()?,
            PicRef::Saved { plan, n, file } => self.study.lesson_image(&self.user, plan, *n, file)?,
        };
        // the leaf decoder draws it to plain straight RGBA (F-SDK-7705, D-1202-3); no new image format is put on the wire
        let f = iyakki_picdecode::lesson::flat(&bytes, max_w).ok()?;
        Some(LessonPicture { width: f.width, height: f.height, rgba: Arc::new(f.rgba) })
    }
    fn read_aloud(&mut self, _text: &str) -> Result<usize, String> {
        Err(LESSONS_AT_THE_COMPUTER.into())
    }
    fn reading(&mut self) -> bool {
        false
    }
    fn stop_reading(&mut self) {}
    fn export_pdf(&mut self, _plan: &str, _n: usize) -> Result<String, String> {
        Err(LESSONS_AT_THE_COMPUTER.into())
    }
    fn set_done(&mut self, plan: &str, n: usize, done: bool) -> Result<(), String> {
        self.study.set_done(&self.user, plan, n, done).map(|_| ())?;
        (self.audit)("learn.done", &format!("plan {plan} day {n} {done}"));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_ui_sdk::learn::MemLearn;

    fn j(r: Result<String, String>) -> Value {
        serde_json::from_str(&r.unwrap()).unwrap()
    }

    #[test]
    fn plans_and_quizzes_leave_as_the_models_own_shapes_and_a_change_reaches_the_port_or_is_refused_in_words() {
        let audit = |_: &str, _: &str| {};
        let mut m = MemLearn::demo();
        let plans = j(call_on(&mut m, &audit, "plans", "{}"));
        assert_eq!(plans["plans"].as_array().unwrap().len(), 2);
        assert_eq!(plans["plans"][0]["topic"], "Programming basics");
        let back: Vec<iyakki_ui_sdk::learn::Plan> = serde_json::from_value(plans["plans"].clone()).unwrap();
        assert_eq!(back[0].sessions.len(), 5, "the tile can read what was sent");
        assert_eq!(j(call_on(&mut m, &audit, "quizzes", "{}"))["quizzes"].as_array().unwrap().len(), 2);
        assert_eq!(j(call_on(&mut m, &audit, "set_done", r#"{"plan":"p1","n":2,"done":true}"#)), json!({}));
        assert!(m.plan("p1").unwrap().sessions[1].done, "the tick reached the port");
        assert!(j(call_on(&mut m, &audit, "set_done", r#"{"plan":"nope","n":2,"done":true}"#))["error"].is_string() || m.plan("nope").is_none());
        assert_eq!(j(call_on(&mut m, &audit, "record_attempt", r#"{"quiz":"q1","picks":[1,null,2]}"#)), json!({}));
        assert!(j(call_on(&mut m, &audit, "to_calendar", r#"{"id":"p1"}"#))["n"].as_u64().is_some());
        assert!(j(call_on(&mut m, &audit, "export_pdf", r#"{"quiz":"q1","key":true}"#))["message"].is_string());
        assert!(j(call_on(&mut m, &audit, "export_pdf", r#"{"plan":"p1"}"#)).get("message").is_some());
        m.set_down(Some("The study files are not available."));
        assert!(j(call_on(&mut m, &audit, "delete_quiz", r#"{"id":"q1"}"#))["error"].is_string(), "a refusal is the sentence the person reads");
    }

    #[test]
    fn the_audit_line_is_cleaned_and_a_call_that_is_not_understood_is_refused() {
        let lines = Arc::new(Mutex::new(Vec::<String>::new()));
        let l2 = lines.clone();
        let audit = move |a: &str, s: &str| l2.lock().unwrap().push(format!("{a}|{s}"));
        let mut m = MemLearn::demo();
        call_on(&mut m, &audit, "audit", &json!({ "action": "learn.open\nfake", "subject": "x".repeat(500) }).to_string()).unwrap();
        let l = lines.lock().unwrap();
        assert!(!l[0].contains('\n') && l[0].len() < 260, "{l:?}");
        assert!(call_on(&mut m, &audit, "nope", "{}").is_err());
        assert!(call_on(&mut m, &audit, "plans", "not json").is_err());
    }

    #[test]
    fn the_written_lessons_travel_in_the_same_domain_and_a_machine_without_a_lesson_port_refuses_them_in_words_while_the_plans_still_answer() {
        let d = LearnDomain::new(Box::new(Bare));
        let audit = |_: &str, _: &str| {};
        let v = j(d.call("lesson_saved", r#"{"plan":"p1","n":1}"#, &audit));
        assert_eq!(v["error"], NO_LESSONS);
        let v = j(d.call("lesson_write", r#"{"plan":"p1","n":1,"level":0}"#, &audit));
        assert_eq!(v["error"], NO_LESSONS, "nothing is written without a lesson port");
        assert!(j(d.call("plans", "{}", &audit)).get("plans").is_some());
    }

    /// F-SDK-6005 (test first): the browser tile reads a saved lesson from the machine's study files, ticks the day, and is told in words that a write or a question
    /// is done in the LEARN app on the computer.
    #[test]
    fn the_browser_reads_a_saved_lesson_ticks_the_day_and_a_write_is_refused_in_words() {
        use iyakki_shared::studylesson::{Lesson, Section};
        use iyakki_ui_sdk::lesson::LessonPort;
        let dir = crate::testdir::unique("iyakki-learn-lessons", "read");
        let st = Arc::new(iyakki_shared::study::StudyStore::new(&dir.join("study")));
        let spec = iyakki_shared::study::PlanSpec { topic: "Loops".into(), unit: "days".into(), count: 1, start: Some("2026-10-15".into()), sessions: vec![("Day one".into(), "notes".into())], ..Default::default() };
        let plan = st.create_plan("amy", &spec, 1_792_000_000, &iyakki_clock::Zone::utc()).unwrap();
        let lesson = Lesson { plan: plan.id.clone(), session: 1, level: 0, created: 1, sections: vec![Section { title: "Explanation".into(), text: "A loop repeats.".into(), pics: vec![] }], pictures: vec![], qa: vec![] };
        st.save_lesson("amy", &plan.id, 1, &lesson, &[]).unwrap();
        let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(|_, _| {});
        let mut p = StudyLessons::new(st.clone(), "amy", audit);
        assert_eq!(p.saved(&plan.id, 1).unwrap().sections[0].text, "A loop repeats.");
        assert!(p.saved(&plan.id, 2).is_none(), "a day with no lesson has none");
        p.set_done(&plan.id, 1, true).unwrap();
        assert!(st.plans("amy")[0].sessions[0].done, "the tick reached the same study files the chat reads");
        for e in [p.model_ready().unwrap_err(), p.write(&plan.id, 1, 0).unwrap_err(), p.ask(&plan.id, 1, "why?").unwrap_err(), p.read_aloud("x").unwrap_err(), p.export_pdf(&plan.id, 1).unwrap_err()] {
            assert!(e.contains("LEARN app on the computer"), "{e}");
        }
        // through the domain, as the browser asks
        let d = LearnDomain::new(Box::new(Bare)).with_lessons(Box::new(p));
        let a = |_: &str, _: &str| {};
        let v = j(d.call("lesson_saved", &format!(r#"{{"plan":"{}","n":1}}"#, plan.id), &a));
        assert!(v.to_string().contains("A loop repeats."), "{v}");
        assert!(j(d.call("lesson_write", &format!(r#"{{"plan":"{}","n":1,"level":0}}"#, plan.id), &a))["error"].as_str().unwrap().contains("LEARN app on the computer"));
    }

    /// F-SDK-3603 (whole wire over real study files, 2026-12-20): the tile's end (`CoreLessons`, what the WASM tile carries) and the host's end (`LearnDomain` over the real
    /// `StudyLessons` and a real `StudyStore` on disk) are joined by the wire's text only. A saved lesson written in the study files crosses to the page, a tick of a day
    /// reaches the same file the chat reads, a write and a question are refused in the words the person reads, and an unknown plan or day is none. Nothing is made up
    /// but the empty plan port beside it. To remove: delete this test.
    #[test]
    fn the_tiles_end_reads_a_saved_lesson_and_ticks_a_day_through_the_wire_over_the_real_study_files() {
        use iyakki_sdk_tile::kit::Source;
        use iyakki_sdk_tile::lesson::CoreLessons;
        use iyakki_sdk_tile::ports::Shared;
        use iyakki_shared::studylesson::{Lesson, Section};
        use iyakki_ui_sdk::lesson::LessonPort;
        struct Wire(LearnDomain);
        impl Source for Wire {
            fn call(&mut self, domain: &str, method: &str, json: &str) -> Result<String, String> {
                assert_eq!(domain, "learn");
                self.0.call(method, json, &|_: &str, _: &str| {})
            }
        }
        let dir = crate::testdir::unique("iyakki-learn-lessons", "wire");
        let st = Arc::new(iyakki_shared::study::StudyStore::new(&dir.join("study")));
        let spec = iyakki_shared::study::PlanSpec { topic: "Loops".into(), unit: "days".into(), count: 1, start: Some("2026-10-15".into()), sessions: vec![("Day one".into(), "notes".into())], ..Default::default() };
        let plan = st.create_plan("amy", &spec, 1_792_000_000, &iyakki_clock::Zone::utc()).unwrap();
        let lesson = Lesson { plan: plan.id.clone(), session: 1, level: 0, created: 1, sections: vec![Section { title: "Explanation".into(), text: "A loop repeats.".into(), pics: vec![] }], pictures: vec![], qa: vec![] };
        st.save_lesson("amy", &plan.id, 1, &lesson, &[]).unwrap();
        let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(|_, _| {});
        let host = LearnDomain::new(Box::new(Bare)).with_lessons(Box::new(StudyLessons::new(st.clone(), "amy", audit)));
        let mut tile = CoreLessons::new(Shared::new(Wire(host)));
        let got = tile.saved(&plan.id, 1).expect("the saved lesson crosses the wire");
        assert_eq!((got.sections.len(), got.sections[0].text.as_str()), (1, "A loop repeats."));
        assert!(tile.saved(&plan.id, 2).is_none() && tile.saved("no-such-plan", 1).is_none(), "a day or a plan that is not there is none");
        tile.set_done(&plan.id, 1, true).unwrap();
        assert!(st.plans("amy")[0].sessions[0].done, "the tick reached the study file the chat reads");
        tile.set_done(&plan.id, 1, false).unwrap();
        assert!(!st.plans("amy")[0].sessions[0].done, "and back");
        for e in [tile.model_ready().unwrap_err(), tile.write(&plan.id, 1, 0).unwrap_err(), tile.ask(&plan.id, 1, "why?").unwrap_err()] {
            assert!(e.contains("LEARN app on the computer"), "{e}");
        }
        assert!(tile.poll().is_empty(), "nothing is being written");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// F-SDK-7705 (test first): the pictures of a saved lesson are drawn by the web service (through the leaf decoder `iyakki-picdecode`), the pixels travel as plain RGBA
    /// on the existing `lesson_picture` call (no new image format), a picture of a lesson that is not there, a name that leaves the lesson's folder and bytes that are no
    /// picture are none, and a picture of the lesson being written (not saved yet) is drawn too.
    #[test]
    fn the_pictures_of_a_saved_lesson_are_drawn_for_the_browser_as_plain_pixels() {
        use iyakki_shared::studylesson::{Lesson, Section};
        use iyakki_ui_sdk::lesson::{LessonPort, PicRef};
        let dir = crate::testdir::unique("iyakki-learn-lessons", "pictures");
        let st = Arc::new(iyakki_shared::study::StudyStore::new(&dir.join("study")));
        let spec = iyakki_shared::study::PlanSpec { topic: "Loops".into(), unit: "days".into(), count: 1, start: Some("2026-10-15".into()), sessions: vec![("Day one".into(), "notes".into())], ..Default::default() };
        let plan = st.create_plan("amy", &spec, 1_792_000_000, &iyakki_clock::Zone::utc()).unwrap();
        // the store keeps only the picture files the lesson lists, so both are listed
        let pics = ["pic1.png", "bad.png"].map(|f| iyakki_shared::studylesson::Picture { caption: "c".into(), brief: "b".into(), file: f.into(), how: "placeholder".into() });
        let lesson = Lesson { plan: plan.id.clone(), session: 1, level: 0, created: 1, sections: vec![Section { title: "Explanation".into(), text: "A loop repeats.".into(), pics: vec![] }], pictures: pics.to_vec(), qa: vec![] };
        let mut pm = tiny_skia::Pixmap::new(400, 200).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(10, 200, 30, 255));
        let png = pm.encode_png().unwrap();
        st.save_lesson("amy", &plan.id, 1, &lesson, &[("pic1.png".to_string(), png.clone()), ("bad.png".to_string(), b"not a picture".to_vec())]).unwrap();
        let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(|_, _| {});
        let mut p = StudyLessons::new(st.clone(), "amy", audit);
        let saved = |file: &str| PicRef::Saved { plan: plan.id.clone(), n: 1, file: file.to_string() };
        let pic = p.picture(&saved("pic1.png"), 100.0).expect("a saved picture is drawn");
        assert_eq!((pic.width, pic.height), (100, 50), "made to fit the column the tile asked for");
        assert_eq!(&pic.rgba[0..4], &[10, 200, 30, 255]);
        assert!(p.picture(&saved("pic9.png"), 100.0).is_none(), "a picture that is not there is none");
        assert!(p.picture(&saved("../../secret.png"), 100.0).is_none(), "a name that leaves the lesson folder is none");
        assert!(p.picture(&saved("bad.png"), 100.0).is_none(), "bytes that are no picture are none");
        assert!(p.picture(&PicRef::Live(3), 100.0).is_none(), "no picture of a lesson that is not being written");
        p.live = vec![None, Some(png)];
        assert_eq!(p.picture(&PicRef::Live(1), 100.0).unwrap().width, 100, "a picture of the lesson being written is drawn too");
        // through the domain, as the browser asks: the answer is plain pixels on the existing call
        let d = LearnDomain::new(Box::new(Bare)).with_lessons(Box::new(p));
        let a = |_: &str, _: &str| {};
        let v = j(d.call("lesson_picture", &format!(r#"{{"plan":"{}","n":1,"file":"pic1.png","max_w":100}}"#, plan.id), &a));
        assert_eq!(v["picture"]["width"], 100, "{v}");
    }

    /// F-SDK-7704 (test first): the browser tile writes a lesson with the person's chat model through the web service and keeps a question, but never sends the day's topic to a
    /// model on a machine the person has not agreed to (that is agreed once in the LEARN app on the computer).
    mod writing {
        use super::*;
        use iyakki_agent_api::SpeechKit;
        use iyakki_shared::chat::{ChatBackend, Message};
        use iyakki_shared::studylesson::LessonHost;
        use iyakki_ui_sdk::lesson::{LessonEvent, LessonPort};
        use iyakki_shared::dictfix::Target;

        struct Chat;
        impl ChatBackend for Chat {
            fn complete(&self, _h: &[Message]) -> Result<String, String> {
                Ok("## Explanation\nA **loop** repeats work.\n## Recap\nLoops repeat.".to_string())
            }
        }

        struct Host(Arc<iyakki_shared::study::StudyStore>);
        impl LessonHost for Host {
            fn study(&self) -> &iyakki_shared::study::StudyStore {
                &self.0
            }
            fn has_image_model(&self) -> bool {
                false
            }
            fn generate_image(&self, _p: &str, _s: &str) -> Result<Vec<u8>, String> {
                Err("no picture model".into())
            }
        }

        struct Kit(Target);
        impl SpeechKit for Kit {
            fn revise_target(&self, _c: &iyakki_shared::revise::Context) -> Target {
                self.0.clone()
            }
        }

        fn port(tag: &str, target: Target) -> (StudyLessons, String, Arc<iyakki_shared::study::StudyStore>) {
            let dir = crate::testdir::unique("iyakki-learn-write", tag);
            let st = Arc::new(iyakki_shared::study::StudyStore::new(&dir.join("study")));
            let spec = iyakki_shared::study::PlanSpec { topic: "Loops".into(), unit: "days".into(), count: 1, start: Some("2026-10-15".into()), sessions: vec![("Day one".into(), "notes".into())], ..Default::default() };
            let plan = st.create_plan("amy", &spec, 1_792_000_000, &iyakki_clock::Zone::utc()).unwrap();
            let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(|_, _| {});
            let p = StudyLessons::new(st.clone(), "amy", audit).with_writer(Arc::new(Chat), Arc::new(Host(st.clone())), Arc::new(Kit(target)));
            (p, plan.id, st)
        }

        fn ready() -> Target {
            Target::Ready(crate::settings::ModelChoice { provider: "local".into(), model: "m".into() })
        }

        fn events(p: &mut StudyLessons, until: impl Fn(&LessonEvent) -> bool) -> Vec<LessonEvent> {
            let mut got = Vec::new();
            iyakki_testkit::wait_until(std::time::Duration::from_secs(20), || {
                got.extend(p.poll());
                got.iter().any(&until)
            });
            got
        }

        #[test]
        fn a_lesson_is_written_with_the_chat_model_saved_and_a_question_is_kept_with_it() {
            let (mut p, plan, st) = port("write", ready());
            assert!(p.model_ready().is_ok());
            p.write(&plan, 1, 0).unwrap();
            assert!(p.write(&plan, 1, 0).unwrap_err().contains("already"), "one at a time");
            let got = events(&mut p, |e| matches!(e, LessonEvent::Done(_)));
            let Some(LessonEvent::Done(Ok(l))) = got.iter().find(|e| matches!(e, LessonEvent::Done(_))) else { panic!("{got:?}") };
            assert_eq!(l.sections[0].text, "A loop repeats work.");
            assert!(got.iter().any(|e| matches!(e, LessonEvent::Text(_))), "the text came section by section");
            assert_eq!(st.lesson("amy", &plan, 1).unwrap().sections.len(), 2, "the lesson is the saved file the chat and the desktop app read");
            p.ask(&plan, 1, "why?").unwrap();
            let got = events(&mut p, |e| matches!(e, LessonEvent::AskDone(_)));
            assert!(got.iter().any(|e| matches!(e, LessonEvent::AskDone(Ok(_)))), "{got:?}");
            assert_eq!(st.lesson("amy", &plan, 1).unwrap().qa.len(), 1, "the question is kept with the lesson");
        }

        /// F-SDK-7704 (real chat backend over a real socket, 2026-12-20): the same lesson writer, but its chat is the services' REAL chat backend talking HTTP over a real loopback
        /// socket to a model server (the loopback model is the true edge: a model is not on this computer). The request that reaches the socket names the plan's topic, the
        /// answer grows into the lesson and is saved as the real study file; a question is a second request and is kept with the lesson. To remove: delete this test.
        #[test]
        fn a_lesson_is_written_and_a_question_answered_by_the_real_chat_backend_over_a_real_socket_and_kept_in_the_real_study_files() {
            use crate::providers::{Kind, ProviderCfg};
            let dir = crate::testdir::unique("iyakki-learn-write", "real-socket");
            let st = Arc::new(iyakki_shared::study::StudyStore::new(&dir.join("study")));
            let spec = iyakki_shared::study::PlanSpec { topic: "Loops".into(), unit: "days".into(), count: 1, start: Some("2026-10-15".into()), sessions: vec![("Day one".into(), "notes".into())], ..Default::default() };
            let plan = st.create_plan("amy", &spec, 1_792_000_000, &iyakki_clock::Zone::utc()).unwrap();
            let quick: Arc<dyn iyakki_proxy::Upstream> = Arc::new(iyakki_proxy::https::UreqUpstream::with_timeout(std::time::Duration::from_secs(10)));
            let svc = crate::services::Services::open(&dir.join("svc"), quick.clone(), quick).unwrap();
            let (url, seen) = crate::testfix::loopback_model("## Explanation\nA **loop** repeats work.\n## Recap\nLoops repeat.");
            {
                let mut cfg = svc.settings.lock().unwrap();
                let mut pc = ProviderCfg::new("local", Kind::Compat);
                pc.base_url = Some(url);
                pc.models = vec!["m".into()];
                cfg.upsert_provider(pc).unwrap();
                cfg.set_chat(Some(crate::settings::ModelChoice { provider: "local".into(), model: "m".into() })).unwrap();
            }
            let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(|_, _| {});
            let mut p = StudyLessons::new(st.clone(), "amy", audit).with_writer(svc.chat_backend(), Arc::new(Host(st.clone())), Arc::new(Kit(ready())));
            let plan_id = plan.id.clone();
            p.write(&plan_id, 1, 0).unwrap();
            let got = events(&mut p, |e| matches!(e, LessonEvent::Done(_)));
            let Some(LessonEvent::Done(Ok(l))) = got.iter().find(|e| matches!(e, LessonEvent::Done(_))) else { panic!("{got:?}") };
            assert_eq!(l.sections[0].text, "A loop repeats work.");
            assert_eq!(st.lesson("amy", &plan_id, 1).unwrap().sections.len(), 2, "the lesson is the real file of the study folder");
            {
                let s = seen.lock().unwrap();
                assert_eq!(s.len(), 1, "one request to the model");
                assert!(s[0].0.starts_with("POST /v1/chat/completions") && s[0].1.contains("Loops"), "{:?}", s[0]);
            }
            p.ask(&plan_id, 1, "why does it stop?").unwrap();
            let got = events(&mut p, |e| matches!(e, LessonEvent::AskDone(_)));
            assert!(got.iter().any(|e| matches!(e, LessonEvent::AskDone(Ok(_)))), "{got:?}");
            assert_eq!(seen.lock().unwrap().len(), 2, "the question is a second request");
            assert!(seen.lock().unwrap()[1].1.contains("why does it stop?"));
            assert_eq!(st.lesson("amy", &plan_id, 1).unwrap().qa.len(), 1, "the question is kept with the lesson");
        }

        #[test]
        fn a_model_on_another_machine_or_no_model_is_refused_in_words_and_sends_nothing() {
            let far = Target::NeedsConsent(crate::settings::ModelChoice { provider: "far".into(), model: "m".into() }, "llm.example".into(), "The topic goes to llm.example.".into());
            let (mut p, plan, st) = port("far", far);
            let e = p.write(&plan, 1, 0).unwrap_err();
            assert!(e.contains("another machine") && e.contains("LEARN app on the computer"), "{e}");
            assert!(p.model_ready().unwrap_err().contains("another machine"));
            assert!(p.poll().is_empty() && st.lesson("amy", &plan, 1).is_none(), "nothing was sent or written");
            let (mut none, plan, _) = port("none", Target::NoModel);
            assert!(none.write(&plan, 1, 0).unwrap_err().contains("No chat model"));
        }
    }

    /// A port with nothing in it that is `Send` (the made-up port of the SDK is not).
    struct Bare;

    impl LearnPort for Bare {
        fn plans(&mut self) -> Vec<iyakki_ui_sdk::learn::Plan> {
            Vec::new()
        }
        fn quizzes(&mut self) -> Vec<iyakki_ui_sdk::learn::Quiz> {
            Vec::new()
        }
        fn record_attempt(&mut self, _: &str, _: &[Option<usize>]) -> Result<(), String> {
            Err("no".into())
        }
        fn flag_question(&mut self, _: &str, _: usize, _: bool) -> Result<(), String> {
            Err("no".into())
        }
        fn set_done(&mut self, _: &str, _: usize, _: bool) -> Result<(), String> {
            Err("no".into())
        }
        fn delete_quiz(&mut self, _: &str) -> Result<(), String> {
            Err("no".into())
        }
        fn delete_plan(&mut self, _: &str) -> Result<(), String> {
            Err("no".into())
        }
        fn to_calendar(&mut self, _: &str) -> Result<usize, String> {
            Err("no".into())
        }
        fn calendar_remove(&mut self, _: &str) -> Result<usize, String> {
            Err("no".into())
        }
        fn export_pdf(&mut self, _: &iyakki_ui_sdk::learn::Export) -> Result<String, String> {
            Err("no".into())
        }
    }
}
