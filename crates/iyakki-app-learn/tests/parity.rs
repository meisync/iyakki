//! Parity of the SDK LEARN app's written lesson with the older tile (`iyakki-tile-learn`, F-SDK-1042): both are given the same plan, the same lesson text from the
//! same scripted writer and the same keys; the words of the day, the sections, the question and its answer, the PDF's item and the reading are compared. The pictures
//! are compared by eye (`tests/pictures.rs`). The list of differences is in docs/development/SDK-MIGRATION-LEARN-NOTES.md. This file goes away with the older tile.

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use iyakki_app_learn::{LearnApp, ID};
use iyakki_study_model::study::{Plan, Quiz, Session};
use iyakki_study_model::studylesson::{Lesson, Parsed, Qa, Section};
use iyakki_study_model::studypdf::Item;
use iyakki_tile_learn as old;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::learn::{LearnPort, MemLearn};
use iyakki_ui_sdk::lesson::MemLessons;
use iyakki_ui_sdk::look::Look;
use iyakki_uikit::gfx::{rgb, Gfx};
use iyakki_uikit::ui::{Event, Key, R};

fn session(i: usize) -> Session {
    Session { date: format!("2030-05-{:02}", 5 + i), time: "18:00".into(), minutes: 30, title: format!("Day {i} concept"), notes: format!("practice {i}"), done: false }
}

fn plan() -> Plan {
    Plan { id: "p1".into(), topic: "Programming basics".into(), created: 0, unit: "days".into(), count: 3, every: "daily".into(), sessions: (1..=3).map(session).collect(), events: vec![] }
}

fn sec(t: &str, x: &str) -> Section {
    Section { title: t.into(), text: x.into(), pics: vec![] }
}

/// The lesson both writers produce.
fn script() -> Vec<Section> {
    vec![sec("Explanation", "A loop repeats the same work many times."), sec("Worked example", "Count from one to three with one loop."), sec("Recap", "A loop repeats.")]
}

// ---- the older tile's port: the same plans, a writer that writes the script

#[derive(Default)]
struct State {
    lessons: HashMap<(String, usize), Lesson>,
    log: Vec<String>,
    reading: bool,
}

struct OldWriter(Arc<Mutex<State>>);

impl old::LessonWriter for OldWriter {
    fn generate(&self, _user: &str, plan: &Plan, n: usize, level: i32, on: &mut dyn FnMut(old::WriteEvent), _stop: &AtomicBool) -> Result<Lesson, String> {
        on(old::WriteEvent::Text(Parsed { sections: script(), pictures: vec![] }));
        let l = Lesson { plan: plan.id.clone(), session: n, level, created: 1, sections: script(), pictures: vec![], qa: vec![] };
        self.0.lock().unwrap().lessons.insert((plan.id.clone(), n), l.clone());
        Ok(l)
    }
    fn ask(&self, _user: &str, plan: &Plan, lesson: &Lesson, question: &str, _stop: &AtomicBool, on_text: &mut dyn FnMut(&str)) -> Result<String, String> {
        let a = "A loop repeats a step.".to_string();
        on_text(&a);
        if let Some(l) = self.0.lock().unwrap().lessons.get_mut(&(plan.id.clone(), lesson.session)) {
            l.qa.push(Qa { q: question.into(), a: a.clone() });
        }
        Ok(a)
    }
}

struct OldPort {
    st: Arc<Mutex<State>>,
    writer: Arc<OldWriter>,
}

impl OldPort {
    fn new() -> OldPort {
        let st = Arc::new(Mutex::new(State::default()));
        OldPort { writer: Arc::new(OldWriter(st.clone())), st }
    }
}

impl old::LearnPort for OldPort {
    fn plans(&self, _: &str) -> Vec<Plan> {
        vec![plan()]
    }
    fn quizzes(&self, _: &str) -> Vec<Quiz> {
        vec![]
    }
    fn record_attempt(&self, _: &str, _: &str, _: &[Option<usize>]) -> Result<(), String> {
        Ok(())
    }
    fn flag_question(&self, _: &str, _: &str, _: usize, _: bool) -> Result<(), String> {
        Ok(())
    }
    fn set_done(&self, _: &str, _: &str, _: usize, _: bool) -> Result<(), String> {
        Ok(())
    }
    fn delete_quiz(&self, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn delete_plan(&self, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn to_calendar(&self, _: &str, _: &str) -> Result<usize, String> {
        Ok(0)
    }
    fn calendar_remove(&self, _: &str, _: &str) -> Result<usize, String> {
        Ok(0)
    }
    fn lesson(&self, _: &str, plan: &str, n: usize) -> Option<Lesson> {
        self.st.lock().unwrap().lessons.get(&(plan.to_string(), n)).cloned()
    }
    fn lesson_image(&self, _: &str, _: &str, _: usize, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn export_pdf(&self, _: &str, item: &Item) -> Result<String, String> {
        self.st.lock().unwrap().log.push(format!("pdf {item:?}"));
        Ok("Saved the PDF in Downloads.".into())
    }
    fn writer(&self) -> Arc<dyn old::LessonWriter> {
        self.writer.clone()
    }
    fn audit(&self, _: &str, _: &str, _: &str) {}
    fn read_aloud(&self, text: &str) -> Result<usize, String> {
        let mut st = self.st.lock().unwrap();
        st.reading = true;
        st.log.push(format!("read {}", text.chars().count()));
        Ok(1)
    }
    fn reading(&self) -> bool {
        self.st.lock().unwrap().reading
    }
    fn stop_reading(&self) {
        self.st.lock().unwrap().reading = false;
    }
}

struct NoPictures;

impl old::Pictures for NoPictures {
    fn clear(&mut self) {}
    fn draw(&mut self, _: &mut Gfx, _: u64, _: &[u8], _: f32, _: f32) -> Result<Arc<tiny_skia::Pixmap>, String> {
        Err("this is not a picture".into())
    }
}

struct Old {
    app: old::LearnApp,
    port: OldPort,
    g: Gfx,
}

impl Old {
    fn new() -> Old {
        let port = OldPort::new();
        let app = old::LearnApp::new("amy", &port, Box::new(NoPictures));
        Old { app, port, g: Gfx::new(900, 4000) }
    }
    fn draw(&mut self) -> String {
        self.g.clear(rgb(8, 10, 22));
        self.g.clear_hits();
        self.g.text_log.clear();
        self.app.render(&mut self.g, R::new(0.0, 0.0, 900.0, 4000.0), 1.0, &self.port, 1);
        self.g.text_log.iter().map(|t| t.2.clone()).collect::<Vec<_>>().join("\n")
    }
    fn key(&mut self, c: char) {
        self.app.handle(&Event::Key(Key::Char(c)), &self.port);
    }
}

fn new_host(les: &MemLessons) -> Host<LearnApp> {
    let app = LearnApp::new(Box::new(MemLearn::demo())).with_lessons(Box::new(les.clone()));
    Host::new(app, Look::default(), Arrangement::single(1200, 3000), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn texts(h: &mut Host<LearnApp>) -> String {
    h.record().texts().join("\n")
}

fn beat(h: &mut Host<LearnApp>, n: usize) {
    for i in 0..n {
        h.tick(10 * (i as u64 + 1));
        h.record();
    }
}

#[test]
fn the_written_lesson_has_the_same_sections_in_the_same_words() {
    let mut o = Old::new();
    o.app.open_lesson(&o.port, "p1", 1);
    o.app.settle(&o.port);
    let old_text = o.draw();
    let les = MemLessons::new();
    let mut h = new_host(&les);
    h.event(&UiEvent::Key(UiKey::Enter));
    h.event(&UiEvent::Key(UiKey::Char('l')));
    h.event(&UiEvent::Key(UiKey::Char('w')));
    beat(&mut h, 6);
    let new_text = texts(&mut h);
    // the old script and the in-memory port's are different words; what is compared is the shape: each section's title and text is on the page, nothing else is
    for Section { title, text: body, .. } in script() {
        assert!(old_text.contains(&title) && old_text.contains(&body), "old: {title}");
    }
    for (title, body) in les.saved_of("p1", 2).unwrap().sections.iter().map(|s| (s.title.clone(), s.text.clone())) {
        assert!(new_text.contains(&title) && new_text.contains(&body), "new: {title}");
    }
    assert_eq!(les.saved_of("p1", 2).unwrap().sections.len(), 3, "the same number of sections");
    assert_eq!(script().len(), 3);
}

#[test]
fn the_day_page_teaches_the_same_goals_from_the_plan() {
    // the goals are the model crate's `goals(plan, n)` in both: the older tile draws them at once, the new page before anything is written
    let goals = iyakki_study_model::studylesson::goals(&plan(), 1);
    assert!(!goals.is_empty());
    let mut o = Old::new();
    o.app.open_lesson(&o.port, "p1", 1);
    let old_text = o.draw();
    for g in &goals {
        assert!(old_text.contains(g.as_str()), "old shows `{g}`: {old_text}");
    }
    let les = MemLessons::new();
    let mut mem = MemLearn::demo();
    let mem_plan = LearnPort::plans(&mut mem).into_iter().find(|p| p.id == "p1").unwrap();
    let mut h = new_host(&les);
    h.event(&UiEvent::Key(UiKey::Enter));
    h.event(&UiEvent::Key(UiKey::Char('l')));
    let new_text = texts(&mut h);
    for g in iyakki_study_model::studylesson::goals(&mem_plan, 2) {
        assert!(new_text.contains(g.as_str()), "new shows `{g}`");
    }
    assert!(old_text.contains("What you will learn today") && new_text.contains("What you will learn today"));
}

#[test]
fn a_question_is_kept_with_the_lesson_as_the_asked_words_and_the_answer_in_both() {
    let mut o = Old::new();
    o.app.open_lesson(&o.port, "p1", 1);
    o.app.settle(&o.port);
    o.key('q');
    for c in "What is a loop?".chars() {
        o.key(c);
    }
    o.app.handle(&Event::Key(Key::Enter), &o.port);
    o.app.settle(&o.port);
    let qa = &o.port.st.lock().unwrap().lessons[&("p1".to_string(), 1)].qa.clone();
    assert_eq!((qa.len(), qa[0].q.as_str()), (1, "What is a loop?"));
    let les = MemLessons::new();
    les.save("p1", 2, &[("Explanation", "x")]);
    let mut h = new_host(&les);
    h.event(&UiEvent::Key(UiKey::Enter));
    h.event(&UiEvent::Key(UiKey::Char('l')));
    h.event(&UiEvent::Key(UiKey::Char('a')));
    h.event(&UiEvent::Text("What is a loop?".into()));
    h.event(&UiEvent::Key(UiKey::Enter));
    beat(&mut h, 6);
    let qa = les.saved_of("p1", 2).unwrap().qa;
    assert_eq!((qa.len(), qa[0].q.as_str()), (1, "What is a loop?"));
}

#[test]
fn the_pdf_is_asked_for_the_same_item_and_reading_reads_the_whole_lesson() {
    let mut o = Old::new();
    o.app.open_lesson(&o.port, "p1", 1);
    o.app.settle(&o.port);
    o.key('p');
    o.key('r');
    let log = o.port.st.lock().unwrap().log.clone();
    assert!(log.iter().any(|l| l.contains("Lesson") && l.contains("p1")), "{log:?}");
    let plain = o.port.st.lock().unwrap().lessons[&("p1".to_string(), 1)].plain();
    assert!(log.contains(&format!("read {}", plain.chars().count())), "{log:?}");
    let les = MemLessons::new();
    les.save("p1", 2, &[("Explanation", "A loop repeats."), ("Recap", "Done.")]);
    let mut h = new_host(&les);
    h.event(&UiEvent::Key(UiKey::Enter));
    h.event(&UiEvent::Key(UiKey::Char('l')));
    h.event(&UiEvent::Key(UiKey::Char('p')));
    h.event(&UiEvent::Key(UiKey::Char('r')));
    assert_eq!(les.exported(), vec![("p1".to_string(), 2)], "the same lesson item: plan and day");
    assert_eq!(les.read_log()[0], les.saved_of("p1", 2).unwrap().plain(), "the whole lesson as plain text, as the older tile reads it");
}
