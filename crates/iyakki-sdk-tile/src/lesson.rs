//! The written lessons of LEARN in a tile (F-SDK-3603): the SDK's [`LessonPort`] over a tile's one door (`call("learn", "lesson_<method>", json)`, the same `learn`
//! domain and capability as the plans and quizzes), and the other side of the same wire, [`serve`], which answers a call from any [`LessonPort`].
//!
//! The wire is JSON text; a refusal is `{"error": sentence}`. A lesson, its sections, pictures and questions travel as the study model's serde shapes.
//!
//! * `lesson_saved {plan, n}` -> `{lesson: Lesson | null}`; `lesson_model_ready`; `lesson_write {plan, n, level}`; `lesson_ask {plan, n, question}`; `lesson_cancel`;
//! * `lesson_poll` -> `{events: [{kind: text, sections, pictures} | {kind: phase, text} | {kind: done, lesson?, failure?} | {kind: answer, text} | {kind: ask_done, text?, failure?}]}`;
//! * `lesson_picture {plan?, n?, file?, live?, max_w}` -> `{picture: null | {width, height, data}}` (RGBA bytes in base64);
//! * `lesson_read_aloud {text}` -> `{n}`; `lesson_reading` -> `{yes}`; `lesson_stop_reading`; `lesson_export_pdf {plan, n}` -> `{message}`; `lesson_set_done {plan, n, done}`.
//!
//! A host that does not know the domain refuses each call and the port answers with a sentence. [`serve`] is what the `learn` domain of the browser tile host calls with
//! the person's lesson port; the tests here run the two ends against each other over the in-memory port.

use iyakki_tile_kit::Source;
use iyakki_ui_sdk::lesson::{Lesson, LessonEvent, LessonPicture, LessonPort, Parsed, PicRef};
use iyakki_ui_sdk::list::{b64_decode, b64_encode};
use serde_json::{json, Value};

use crate::ports::Shared;

const SENTENCE_CHARS: usize = 300;
const GONE: &str = "Written lessons are not available here.";

/// Is this a method of the lesson wire (the learn domain also carries the plans and the quizzes)?
pub fn is_lesson_method(method: &str) -> bool {
    method.starts_with("lesson_")
}

fn text(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

fn num(v: &Value, k: &str) -> u64 {
    v.get(k).and_then(Value::as_u64).unwrap_or(0)
}

fn event_json(e: &LessonEvent) -> Value {
    match e {
        LessonEvent::Text(p) => json!({"kind": "text", "sections": p.sections, "pictures": p.pictures}),
        LessonEvent::Phase(t) => json!({"kind": "phase", "text": t}),
        LessonEvent::Done(Ok(l)) => json!({"kind": "done", "lesson": l}),
        LessonEvent::Done(Err(e)) => json!({"kind": "done", "failure": e}),
        LessonEvent::Answer(t) => json!({"kind": "answer", "text": t}),
        LessonEvent::AskDone(Ok(t)) => json!({"kind": "ask_done", "text": t}),
        LessonEvent::AskDone(Err(e)) => json!({"kind": "ask_done", "failure": e}),
    }
}

fn event_of(v: &Value) -> Option<LessonEvent> {
    let failure = v.get("failure").and_then(Value::as_str).map(str::to_string);
    Some(match text(v, "kind").as_str() {
        "text" => LessonEvent::Text(Parsed { sections: serde_json::from_value(v.get("sections").cloned().unwrap_or(Value::Null)).unwrap_or_default(), pictures: serde_json::from_value(v.get("pictures").cloned().unwrap_or(Value::Null)).unwrap_or_default() }),
        "phase" => LessonEvent::Phase(text(v, "text")),
        "done" => LessonEvent::Done(match failure {
            Some(e) => Err(e),
            None => serde_json::from_value::<Lesson>(v.get("lesson").cloned().unwrap_or(Value::Null)).map_err(|_| "The lesson was not readable.".to_string()),
        }),
        "answer" => LessonEvent::Answer(text(v, "text")),
        "ask_done" => LessonEvent::AskDone(match failure {
            Some(e) => Err(e),
            None => Ok(text(v, "text")),
        }),
        _ => return None,
    })
}

fn picref_json(p: &PicRef) -> Value {
    match p {
        PicRef::Live(i) => json!({"live": i}),
        PicRef::Saved { plan, n, file } => json!({"plan": plan, "n": n, "file": file}),
    }
}

fn picref_of(v: &Value) -> PicRef {
    match v.get("live").and_then(Value::as_u64) {
        Some(i) => PicRef::Live(i as usize),
        None => PicRef::Saved { plan: text(v, "plan"), n: num(v, "n") as usize, file: text(v, "file") },
    }
}

// ---------------------------------------------------------------- the tile's side

/// The lessons port over the tile's door.
pub struct CoreLessons<S: Source>(Shared<S>);

impl<S: Source> CoreLessons<S> {
    pub fn new(s: Shared<S>) -> CoreLessons<S> {
        CoreLessons(s)
    }

    fn req(&mut self, method: &str, args: Value) -> Result<Value, String> {
        match self.0.call("learn", &format!("lesson_{method}"), &args) {
            Ok(Value::Null) => Err(GONE.into()),
            Ok(v) => match v.get("error").and_then(Value::as_str) {
                Some(e) => Err(e.chars().take(SENTENCE_CHARS).collect()),
                None => Ok(v),
            },
            Err(e) if e.trim().is_empty() => Err(GONE.into()),
            Err(e) => Err(e.chars().take(SENTENCE_CHARS).collect()),
        }
    }

    fn done(&mut self, method: &str, args: Value) -> Result<(), String> {
        self.req(method, args).map(|_| ())
    }
}

impl<S: Source> LessonPort for CoreLessons<S> {
    fn saved(&mut self, plan: &str, n: usize) -> Option<Lesson> {
        let v = self.req("saved", json!({"plan": plan, "n": n})).ok()?;
        serde_json::from_value(v.get("lesson")?.clone()).ok()
    }

    fn model_ready(&mut self) -> Result<(), String> {
        self.done("model_ready", json!({}))
    }

    fn write(&mut self, plan: &str, n: usize, level: i32) -> Result<(), String> {
        self.done("write", json!({"plan": plan, "n": n, "level": level}))
    }

    fn ask(&mut self, plan: &str, n: usize, question: &str) -> Result<(), String> {
        self.done("ask", json!({"plan": plan, "n": n, "question": question}))
    }

    fn cancel(&mut self) {
        let _ = self.done("cancel", json!({}));
    }

    fn poll(&mut self) -> Vec<LessonEvent> {
        match self.req("poll", json!({})) {
            Ok(v) => v.get("events").and_then(Value::as_array).into_iter().flatten().filter_map(event_of).collect(),
            Err(_) => Vec::new(),
        }
    }

    fn picture(&mut self, which: &PicRef, max_w: f32) -> Option<LessonPicture> {
        let mut args = picref_json(which);
        args["max_w"] = json!(max_w);
        let v = self.req("picture", args).ok()?;
        let p = v.get("picture").filter(|p| p.is_object())?;
        let (w, h) = (num(p, "width") as u32, num(p, "height") as u32);
        let data = b64_decode(p.get("data").and_then(Value::as_str).unwrap_or(""))?;
        // a picture whose bytes do not fit its size is never handed on
        (data.len() as u64 == w as u64 * h as u64 * 4 && w > 0 && h > 0).then(|| LessonPicture { width: w, height: h, rgba: std::sync::Arc::new(data) })
    }

    fn read_aloud(&mut self, text_: &str) -> Result<usize, String> {
        Ok(num(&self.req("read_aloud", json!({"text": text_}))?, "n") as usize)
    }

    fn reading(&mut self) -> bool {
        self.req("reading", json!({})).is_ok_and(|v| v.get("yes").and_then(Value::as_bool).unwrap_or(false))
    }

    fn stop_reading(&mut self) {
        let _ = self.done("stop_reading", json!({}));
    }

    fn export_pdf(&mut self, plan: &str, n: usize) -> Result<String, String> {
        Ok(text(&self.req("export_pdf", json!({"plan": plan, "n": n}))?, "message"))
    }

    fn set_done(&mut self, plan: &str, n: usize, done: bool) -> Result<(), String> {
        self.done("set_done", json!({"plan": plan, "n": n, "done": done}))
    }
}

// ---------------------------------------------------------------- the host's side

/// Answer one `lesson_*` call of the `learn` domain from a lesson port: the text is the JSON [`CoreLessons`] reads. A call that is not JSON or names no method is an
/// error of the call; a refusal of the port is the answer `{"error": sentence}`.
pub fn serve(port: &mut dyn LessonPort, method: &str, json_args: &str) -> Result<String, String> {
    let a: Value = serde_json::from_str(json_args).map_err(|_| "the arguments are not JSON".to_string())?;
    let s = |k: &str| text(&a, k);
    let (plan, n) = (s("plan"), num(&a, "n") as usize);
    let ok = |r: Result<(), String>| r.map(|()| json!({}));
    let out: Result<Value, String> = match method.strip_prefix("lesson_").unwrap_or("") {
        "saved" => Ok(json!({"lesson": port.saved(&plan, n)})),
        "model_ready" => ok(port.model_ready()),
        "write" => ok(port.write(&plan, n, a.get("level").and_then(Value::as_i64).unwrap_or(0) as i32)),
        "ask" => ok(port.ask(&plan, n, &s("question"))),
        "cancel" => {
            port.cancel();
            Ok(json!({}))
        }
        "poll" => Ok(json!({"events": port.poll().iter().map(event_json).collect::<Vec<_>>()})),
        "picture" => {
            let max_w = a.get("max_w").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            Ok(json!({"picture": port.picture(&picref_of(&a), max_w).map(|p| json!({"width": p.width, "height": p.height, "data": b64_encode(&p.rgba)}))}))
        }
        "read_aloud" => port.read_aloud(&s("text")).map(|n| json!({"n": n})),
        "reading" => Ok(json!({"yes": port.reading()})),
        "stop_reading" => {
            port.stop_reading();
            Ok(json!({}))
        }
        "export_pdf" => port.export_pdf(&plan, n).map(|m| json!({"message": m})),
        "set_done" => ok(port.set_done(&plan, n, a.get("done").and_then(Value::as_bool).unwrap_or(false))),
        _ => return Err("unknown method".into()),
    };
    Ok(match out {
        Ok(v) => v.to_string(),
        Err(e) => json!({"error": e}).to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_ui_sdk::lesson::MemLessons;

    struct Host {
        port: MemLessons,
        mode: &'static str,
    }

    impl Source for Host {
        fn call(&mut self, domain: &str, method: &str, json: &str) -> Result<String, String> {
            assert_eq!(domain, "learn");
            assert!(is_lesson_method(method), "{method}");
            match self.mode {
                "gone" => Err("unknown service".into()),
                "silent" => Ok(String::new()),
                _ => serve(&mut self.port, method, json),
            }
        }
    }

    fn rig(mode: &'static str) -> (CoreLessons<Host>, MemLessons) {
        let mem = MemLessons::new();
        (CoreLessons::new(Shared::new(Host { port: mem.clone(), mode })), mem)
    }

    #[test]
    fn a_lesson_is_written_through_the_wire_event_by_event_and_comes_back_saved() {
        let (mut p, mut mem) = rig("");
        assert!(p.model_ready().is_ok());
        assert!(p.saved("plan1", 1).is_none());
        p.write("plan1", 1, 0).unwrap();
        let mut done = None;
        let mut texts = 0;
        for _ in 0..30 {
            for e in p.poll() {
                match e {
                    LessonEvent::Text(_) => texts += 1,
                    LessonEvent::Done(r) => done = Some(r),
                    _ => {}
                }
            }
            if done.is_some() {
                break;
            }
        }
        let lesson = done.expect("the lesson ends").expect("a lesson");
        assert!(texts >= 1 && !lesson.sections.is_empty());
        assert_eq!(p.saved("plan1", 1), mem.saved("plan1", 1));
        assert!(p.saved("plan1", 1).is_some());
    }

    #[test]
    fn a_question_the_reading_the_pdf_and_the_tick_reach_the_port() {
        let (mut p, mem) = rig("");
        p.write("plan1", 1, 1).unwrap();
        for _ in 0..30 {
            p.poll();
        }
        p.ask("plan1", 1, "What is a variable?").unwrap();
        let mut answered = false;
        for _ in 0..30 {
            if p.poll().iter().any(|e| matches!(e, LessonEvent::AskDone(Ok(_)))) {
                answered = true;
                break;
            }
        }
        assert!(answered);
        assert!(p.read_aloud("A variable is a name.").unwrap() >= 1);
        assert_eq!(p.reading(), mem.clone().reading());
        p.stop_reading();
        assert!(!p.export_pdf("plan1", 1).unwrap().is_empty());
        p.set_done("plan1", 1, true).unwrap();
        p.cancel();
        assert!(p.saved("plan1", 1).is_some());
        // a picture whose bytes are not there is no picture, never a broken one
        assert!(p.picture(&PicRef::Saved { plan: "plan1".into(), n: 1, file: "none.png".into() }, 200.0).is_none_or(|g| g.rgba.len() as u32 == g.width * g.height * 4));
    }

    #[test]
    fn a_host_that_does_not_know_the_domain_or_a_call_that_is_not_understood_gives_a_sentence_and_nothing_crashes() {
        let (mut gone, _) = rig("gone");
        assert_eq!(gone.model_ready().unwrap_err(), "unknown service");
        assert!(gone.poll().is_empty() && !gone.reading() && gone.saved("p", 1).is_none());
        let (mut silent, _) = rig("silent");
        assert_eq!(silent.export_pdf("p", 1).unwrap_err(), GONE);
        let mut m = MemLessons::new();
        assert!(serve(&mut m, "lesson_poll", "not json").is_err());
        assert!(serve(&mut m, "lesson_nonsense", "{}").is_err());
        assert!(serve(&mut m, "plans", "{}").is_err(), "the plans are not a lesson call");
        assert!(is_lesson_method("lesson_poll") && !is_lesson_method("plans"));
    }

    #[test]
    fn every_wire_word_of_a_lesson_event_reads_back_as_itself() {
        for e in [LessonEvent::Phase("Writing".into()), LessonEvent::Answer("It is".into()), LessonEvent::AskDone(Err("no model".into())), LessonEvent::AskDone(Ok("done".into())), LessonEvent::Done(Err("stopped".into()))] {
            let back = event_of(&event_json(&e)).expect("known kind");
            assert_eq!(format!("{back:?}"), format!("{e:?}"));
        }
        assert!(event_of(&json!({"kind": "weird"})).is_none());
        let r = PicRef::Saved { plan: "p".into(), n: 2, file: "f.png".into() };
        assert_eq!(picref_of(&picref_json(&r)), r);
        assert_eq!(picref_of(&picref_json(&PicRef::Live(3))), PicRef::Live(3));
    }
}
