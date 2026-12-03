//! The written lessons of LEARN on the UI SDK, the shell's side (F-SDK-1041): the app's `LessonPort` over the services the usual LEARN screen uses (`learn_port.rs`):
//! the model the person chose writes and answers (the chat backend, no tools; the same writer, `sl::generate` and `sl::ask`, the chat's study tools and the older
//! tile call), the study files keep the lesson and its pictures, the picture decoders draw them, the person's voice reads them, and the PDF export and the audit log
//! are the same code. The port starts a write only when the app asks (a button, or a chat tool that asked first); it writes the audit lines `learn.lesson` and
//! `learn.ask` and judges the person's rights exactly as the older screen does. A write runs on its own thread and the app takes what it has written with `poll`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};

use iyakki_shared::studylesson::{Lesson, Parsed};
use iyakki_shared::studypdf::Item;
use iyakki_tile_learn::{LearnPort as OldPort, WriteEvent};
use iyakki_ui_sdk::lesson::{LessonEvent, LessonPicture, LessonPort, PicRef};

use super::learn_port::{CxPort, VoiceSlot};
use super::AppCx;
use crate::gfx::Gfx;

/// What the background run sends the port.
enum Msg {
    Text(Parsed),
    Pic(usize, Vec<u8>),
    Phase(String),
    Done(Result<Lesson, String>),
    Answer(String),
    AskDone(Result<String, String>),
}

struct Run {
    rx: Receiver<Msg>,
    stop: Arc<AtomicBool>,
}

pub struct CoreLessonPort {
    cx: AppCx,
    voice: VoiceSlot,
    run: Option<Run>,
    /// The bytes of the pictures of the lesson being written, by number.
    live: Vec<Option<Vec<u8>>>,
    pics: Arc<Mutex<super::chatpic::PicCache>>,
    gfx: Gfx,
    /// The speech kit whose chat model writes the lessons (the shell's own; a test hands in a scripted one): it says whether that model is on another machine.
    kit: Option<Arc<dyn iyakki_agent_api::SpeechKit>>,
}

fn id_of(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for b in bytes.iter().take(256) {
        h = (h ^ u64::from(*b)).wrapping_mul(0x100000001b3);
    }
    (h ^ bytes.len() as u64).wrapping_mul(0x100000001b3)
}

impl CoreLessonPort {
    pub fn new(cx: &AppCx) -> CoreLessonPort {
        CoreLessonPort { cx: cx.clone(), voice: VoiceSlot::default(), run: None, live: Vec::new(), pics: Arc::new(Mutex::new(Default::default())), gfx: Gfx::new(64, 64), kit: None }
    }

    /// The same port over another speech kit (tests).
    pub fn with_kit(mut self, kit: Arc<dyn iyakki_agent_api::SpeechKit>) -> CoreLessonPort {
        self.kit = Some(kit);
        self
    }

    fn kit(&self) -> Arc<dyn iyakki_agent_api::SpeechKit> {
        self.kit.clone().unwrap_or_else(|| self.cx.services.speech_kit())
    }

    fn user(&self) -> String {
        self.cx.session.user.clone()
    }

    fn port(&self) -> CxPort<'_> {
        CxPort { cx: &self.cx, voice: &self.voice }
    }

    fn plan(&self, id: &str) -> Result<iyakki_shared::study::Plan, String> {
        self.cx.study().plans(&self.user()).into_iter().find(|p| p.id == id).ok_or_else(|| "There is no such plan.".to_string())
    }

    fn stop_run(&mut self) {
        if let Some(r) = self.run.take() {
            r.stop.store(true, Ordering::SeqCst);
        }
    }
}

impl Drop for CoreLessonPort {
    fn drop(&mut self) {
        // the app is closed: what is written and what is read stops
        self.stop_run();
        OldPort::stop_reading(&self.port());
    }
}

impl LessonPort for CoreLessonPort {
    fn saved(&mut self, plan: &str, n: usize) -> Option<Lesson> {
        self.cx.study().lesson(&self.user(), plan, n)
    }

    fn model_ready(&mut self) -> Result<(), String> {
        // the writer is the chat's model, chosen in Settings; a model that is not there answers with its own sentence when a write starts
        Ok(())
    }

    fn write(&mut self, plan: &str, n: usize, level: i32) -> Result<(), String> {
        if self.run.is_some() {
            return Err("The model is already writing.".into());
        }
        let user = self.user();
        let p = self.plan(plan)?;
        if n == 0 || n > p.sessions.len() {
            return Err(format!("This plan has days 1 to {}.", p.sessions.len()));
        }
        let writer = self.port().writer();
        self.port().audit(&user, "learn.lesson", &format!("plan {plan} day {n} level {level}"));
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        crate::tab::spawn_named("iyakki-lesson", None, move || {
                let t = tx.clone();
                let mut on = move |e: WriteEvent| {
                    let _ = t.send(match e {
                        WriteEvent::Text(p) => Msg::Text(p),
                        WriteEvent::Pic(i, b) => Msg::Pic(i, b),
                        WriteEvent::Phase(s) => Msg::Phase(s),
                    });
                };
                let r = writer.generate(&user, &p, n, level, &mut on, &stop2);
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
        let user = self.user();
        let p = self.plan(plan)?;
        let lesson = self.cx.study().lesson(&user, plan, n).ok_or("Write the lesson first; a question is about a saved lesson.")?;
        let writer = self.port().writer();
        self.port().audit(&user, "learn.ask", &format!("plan {plan} day {n} question {} chars", question.chars().count()));
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (stop2, q) = (stop.clone(), question.to_string());
        crate::tab::spawn_named("iyakki-lesson-ask", None, move || {
                let t = tx.clone();
                let r = writer.ask(&user, &p, &lesson, &q, &stop2, &mut |a| {
                    let _ = t.send(Msg::Answer(a.to_string()));
                });
                let _ = tx.send(Msg::AskDone(r));
            })
            .map_err(|e| format!("the question could not be sent: {e}"))?;
        self.run = Some(Run { rx, stop });
        Ok(())
    }

    fn cancel(&mut self) {
        self.stop_run();
    }

    fn poll(&mut self) -> Vec<LessonEvent> {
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
                        // the thread ended without an answer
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

    fn picture(&mut self, which: &PicRef, max_w: f32) -> Option<LessonPicture> {
        let bytes = match which {
            PicRef::Live(i) => self.live.get(*i).cloned().flatten()?,
            PicRef::Saved { plan, n, file } => self.cx.study().lesson_image(&self.user(), plan, *n, file)?,
        };
        let r = self.pics.lock().unwrap_or_else(std::sync::PoisonError::into_inner).draw_bytes(&mut self.gfx, id_of(&bytes), &bytes, max_w, 1.0).ok()?;
        let pm = r.pm;
        let (w, h) = (pm.width(), pm.height());
        // the canvas takes straight (not premultiplied) pixels
        let mut rgba = Vec::with_capacity(pm.data().len());
        for px in pm.data().chunks_exact(4) {
            let a = u32::from(px[3]);
            let un = |c: u8| if a == 0 { 0 } else { ((u32::from(c) * 255 + a / 2) / a).min(255) as u8 };
            rgba.extend_from_slice(&[un(px[0]), un(px[1]), un(px[2]), px[3]]);
        }
        Some(LessonPicture { width: w, height: h, rgba: Arc::new(rgba) })
    }

    fn read_aloud(&mut self, text: &str) -> Result<usize, String> {
        let user = self.user();
        let n = OldPort::read_aloud(&self.port(), text)?;
        self.port().audit(&user, "learn.read", &format!("{} chars", text.chars().count()));
        Ok(n)
    }

    fn reading(&mut self) -> bool {
        OldPort::reading(&self.port())
    }

    fn stop_reading(&mut self) {
        OldPort::stop_reading(&self.port());
    }

    fn export_pdf(&mut self, plan: &str, n: usize) -> Result<String, String> {
        if self.cx.study().lesson(&self.user(), plan, n).is_none() {
            return Err("Write the lesson first; there is nothing to save as a PDF yet.".into());
        }
        OldPort::export_pdf(&self.port(), &self.user(), &Item::Lesson { plan: plan.to_string(), n })
    }

    fn set_done(&mut self, plan: &str, n: usize, done: bool) -> Result<(), String> {
        self.cx.study().set_done(&self.user(), plan, n, done).map(|_| ())
    }

    /// The writer is the chat's model the person chose in Settings: when it is on another machine the person has not agreed to yet, the page asks first (F-SDK-3602).
    fn consent(&mut self) -> Option<iyakki_ui_sdk::voice::Consent> {
        match self.kit().revise_target(&iyakki_voice_model::revise::Context::default()) {
            iyakki_voice_model::dictfix::Target::NeedsConsent(_, server, text) => Some(iyakki_ui_sdk::voice::Consent { server, text }),
            _ => None,
        }
    }

    fn allow_server(&mut self, server: &str) -> Result<(), String> {
        self.port().audit(&self.user(), "voice.remote_ok", server);
        self.cx.services.allow_speech_server(server)
    }

    fn copy(&mut self, text: &str) {
        crate::ui::clipboard::copy(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::tests::cx_with_admin_store;
    use iyakki_shared::studylesson::{Picture, Section};

    fn plan_in(cx: &AppCx) -> String {
        let spec = iyakki_shared::study::PlanSpec { topic: "Rivers".into(), unit: "days".into(), count: 2, start: Some("2026-12-01".into()), time: Some("18:00".into()), minutes: Some(30), every: Some("daily".into()), sessions: vec![("Sources".into(), "Where rivers begin.".into()), ("Mouths".into(), "Where rivers end.".into())] };
        cx.study().create_plan(&cx.session.user, &spec, 1_000, &iyakki_clock::Zone::system()).expect("the plan is kept").id
    }

    fn saved_lesson(cx: &AppCx, plan: &str) {
        let l = Lesson { plan: plan.into(), session: 1, level: 0, created: 5, sections: vec![Section { title: "Explanation".into(), text: "A river starts at a spring.".into(), pics: vec![0] }], pictures: vec![Picture { caption: "A spring".into(), brief: "a spring".into(), file: "pic1.svg".into(), how: "placeholder".into() }], qa: vec![] };
        let svg = b"<svg xmlns='http://www.w3.org/2000/svg' width='40' height='20'><rect width='40' height='20' fill='blue'/></svg>".to_vec();
        cx.study().save_lesson(&cx.session.user, plan, 1, &l, &[("pic1.svg".to_string(), svg)]).expect("the lesson is kept");
    }

    #[test]
    fn the_port_reads_a_saved_lesson_and_its_picture_and_has_nothing_for_an_unwritten_day() {
        let cx = cx_with_admin_store("lesson-sdk-saved");
        let plan = plan_in(&cx);
        let mut p = CoreLessonPort::new(&cx);
        assert!(p.saved(&plan, 1).is_none(), "no lesson is written yet");
        assert!(p.export_pdf(&plan, 1).unwrap_err().contains("Write the lesson first"));
        assert!(p.ask(&plan, 1, "why?").unwrap_err().contains("Write the lesson first"));
        saved_lesson(&cx, &plan);
        let l = p.saved(&plan, 1).expect("the saved lesson");
        assert_eq!(l.sections[0].text, "A river starts at a spring.");
        let pic = p.picture(&PicRef::Saved { plan: plan.clone(), n: 1, file: "pic1.svg".into() }, 200.0).expect("the picture is drawn");
        assert!(pic.width > 0 && pic.height > 0 && pic.rgba.len() == (pic.width * pic.height * 4) as usize);
        assert!(p.picture(&PicRef::Saved { plan, n: 1, file: "nope.svg".into() }, 200.0).is_none());
        assert!(p.picture(&PicRef::Live(3), 200.0).is_none());
    }

    #[test]
    fn a_write_runs_on_its_own_thread_is_audited_and_ends_with_a_sentence_when_no_model_answers() {
        let cx = cx_with_admin_store("lesson-sdk-write");
        let plan = plan_in(&cx);
        let mut p = CoreLessonPort::new(&cx);
        assert!(p.write("nope", 1, 0).is_err());
        assert!(p.write(&plan, 9, 0).unwrap_err().contains("days 1 to 2"));
        p.write(&plan, 1, 0).expect("a write starts");
        assert!(p.write(&plan, 1, 0).unwrap_err().contains("already"), "one at a time");
        let wall = std::time::Instant::now();
        let mut ended: Option<Result<Lesson, String>> = None;
        while wall.elapsed() < std::time::Duration::from_secs(60) && ended.is_none() {
            for e in p.poll() {
                if let LessonEvent::Done(d) = e {
                    ended = Some(d);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let ended = ended.expect("the run ended");
        // the test machine has no writing model: the writer says so in words, or the fake chat wrote something; either way the run ends and nothing breaks
        if let Err(e) = &ended {
            assert!(!e.is_empty());
        }
        let log = std::fs::read_to_string(cx.audit.path_buf()).unwrap();
        assert!(log.contains("learn.lesson") && log.contains(&format!("plan {plan} day 1 level 0")), "{log}");
        assert!(p.poll().is_empty(), "nothing is left over");
        p.write(&plan, 2, 1).expect("a new write may start after the first ended");
        p.cancel();
        assert!(p.write(&plan, 2, 0).is_ok(), "and after a cancel");
    }

    /// F-SDK-3602: the writer is the chat's model; a model on another machine asks first, a model on this computer does not.
    #[test]
    fn a_writing_model_on_another_machine_offers_the_card_and_one_on_this_computer_does_not() {
        use iyakki_voice_model::dictfix::Target;
        struct Kit(Target);
        impl iyakki_agent_api::SpeechKit for Kit {
            fn revise_target(&self, _c: &iyakki_voice_model::revise::Context) -> Target {
                self.0.clone()
            }
        }
        let cx = cx_with_admin_store("lesson-sdk-consent");
        let choice = iyakki_story_model::ModelChoice { provider: "far".into(), model: "m".into() };
        let mut far = CoreLessonPort::new(&cx).with_kit(Arc::new(Kit(Target::NeedsConsent(choice.clone(), "llm.example".into(), "The day's topic goes to llm.example.".into()))));
        let c = far.consent().expect("the card is offered");
        assert_eq!((c.server.as_str(), c.text.as_str()), ("llm.example", "The day's topic goes to llm.example."));
        let mut near = CoreLessonPort::new(&cx).with_kit(Arc::new(Kit(Target::Ready(choice))));
        assert!(near.consent().is_none(), "a model on this computer or one the person agreed to sends nothing that needs asking");
        let mut none = CoreLessonPort::new(&cx).with_kit(Arc::new(Kit(Target::NoModel)));
        assert!(none.consent().is_none());
    }

    #[test]
    fn ticking_a_day_here_is_seen_by_the_plan_store_the_chat_reads() {
        let cx = cx_with_admin_store("lesson-sdk-tick");
        let plan = plan_in(&cx);
        let mut p = CoreLessonPort::new(&cx);
        p.set_done(&plan, 1, true).expect("the day is ticked");
        assert!(cx.study().plans(&cx.session.user).iter().find(|x| x.id == plan).unwrap().sessions[0].done);
        p.set_done(&plan, 1, false).unwrap();
        assert!(!cx.study().plans(&cx.session.user).iter().find(|x| x.id == plan).unwrap().sessions[0].done);
        assert!(p.set_done("nope", 1, true).is_err());
    }
}
