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
