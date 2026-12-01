//! The core-backed LEARN port of the WASM tile (row F-SDK-2486): the app's [`LearnPort`] over the tile's one door, `call("learn", method, json)`. The host checks the
//! manifest's capability (`learn`) before a call reaches the core; the core owns the person's study store, the calendar and the PDF export (under the person's file
//! rules), scores quizzes with the study model's one rule and writes the audit lines. A host that does not know the domain refuses each call and the port says so in words.
//!
//! The wire, one JSON object each way (a refusal is `{"error": "..."}` and is the sentence shown). Plans and quizzes are the study model's own serde shapes:
//!
//! * `plans` → `{"plans": [Plan]}`; `quizzes` → `{"quizzes": [Quiz]}`;
//! * `record_attempt` `{"quiz", "picks": [null | 0, 1, ..]}`; `flag_question` `{"quiz", "q", "flagged"}`; `set_done` `{"plan", "n", "done"}`;
//! * `delete_quiz` `{"id"}`; `delete_plan` `{"id"}`; `to_calendar` `{"id"}` and `calendar_remove` `{"id"}` → `{"n": 3}`;
//! * `export_pdf` `{"plan": "p1"}` or `{"quiz": "q1", "key": true}` → `{"message": "..."}`.
//!
//! Not carried: the written lessons (F-SDK-1041).

use iyakki_sdk_tile::kit::Source;
use iyakki_sdk_tile::ports::Shared;
use iyakki_ui_sdk::learn::{Export, LearnPort, Plan, Quiz};
use serde_json::{json, Value};

/// The door refused or did not answer.
const UNAVAILABLE: &str = "The core did not answer the Learn call.";

pub struct CoreLearn<S: Source> {
    door: Shared<S>,
}

impl<S: Source> CoreLearn<S> {
    pub fn new(door: Shared<S>) -> CoreLearn<S> {
        CoreLearn { door }
    }

    fn call(&mut self, method: &str, args: Value) -> Result<Value, String> {
        let v = self.door.call("learn", method, &args).map_err(|_| UNAVAILABLE.to_string())?;
        match v.get("error").and_then(Value::as_str) {
            Some(e) => Err(e.to_string()),
            None => Ok(v),
        }
    }

    fn done(&mut self, method: &str, args: Value) -> Result<(), String> {
        self.call(method, args).map(|_| ())
    }

    fn count(&mut self, method: &str, id: &str) -> Result<usize, String> {
        self.call(method, json!({ "id": id })).map(|v| v.get("n").and_then(Value::as_u64).unwrap_or(0) as usize)
    }
}

fn many<T: serde::de::DeserializeOwned>(v: &Value, k: &str) -> Vec<T> {
    v.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(|x| serde_json::from_value(x.clone()).ok()).collect()).unwrap_or_default()
}

impl<S: Source> LearnPort for CoreLearn<S> {
    fn plans(&mut self) -> Vec<Plan> {
        self.call("plans", json!({})).map(|v| many(&v, "plans")).unwrap_or_default()
    }

    fn quizzes(&mut self) -> Vec<Quiz> {
        self.call("quizzes", json!({})).map(|v| many(&v, "quizzes")).unwrap_or_default()
    }

    fn record_attempt(&mut self, quiz: &str, picks: &[Option<usize>]) -> Result<(), String> {
        self.done("record_attempt", json!({ "quiz": quiz, "picks": picks }))
    }

    fn flag_question(&mut self, quiz: &str, q: usize, flagged: bool) -> Result<(), String> {
        self.done("flag_question", json!({ "quiz": quiz, "q": q, "flagged": flagged }))
    }

    fn set_done(&mut self, plan: &str, n: usize, done: bool) -> Result<(), String> {
        self.done("set_done", json!({ "plan": plan, "n": n, "done": done }))
    }

    fn delete_quiz(&mut self, id: &str) -> Result<(), String> {
        self.done("delete_quiz", json!({ "id": id }))
    }

    fn delete_plan(&mut self, id: &str) -> Result<(), String> {
        self.done("delete_plan", json!({ "id": id }))
    }

    fn to_calendar(&mut self, id: &str) -> Result<usize, String> {
        self.count("to_calendar", id)
    }

    fn calendar_remove(&mut self, id: &str) -> Result<usize, String> {
        self.count("calendar_remove", id)
    }

    fn export_pdf(&mut self, item: &Export) -> Result<String, String> {
        let args = match item {
            Export::Plan(id) => json!({ "plan": id }),
            Export::Quiz { id, key } => json!({ "quiz": id, "key": key }),
        };
        self.call("export_pdf", args).map(|v| v.get("message").and_then(Value::as_str).unwrap_or_default().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_ui_sdk::learn::MemLearn;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// A door that answers from a script and keeps what it was asked.
    struct Script(Rc<RefCell<Vec<String>>>, fn(&str, &Value) -> Result<Value, String>);

    impl Source for Script {
        fn call(&mut self, domain: &str, method: &str, json: &str) -> Result<String, String> {
            self.0.borrow_mut().push(format!("{domain}.{method} {json}"));
            let a: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
            (self.1)(method, &a).map(|v| v.to_string())
        }
    }

    fn port(f: fn(&str, &Value) -> Result<Value, String>) -> (CoreLearn<Script>, Rc<RefCell<Vec<String>>>) {
        let log = Rc::new(RefCell::new(Vec::new()));
        (CoreLearn::new(Shared::new(Script(log.clone(), f))), log)
    }

    fn the_core(m: &str, a: &Value) -> Result<Value, String> {
        // the store's own shapes, written by the model's serde, so the test cannot drift from them
        let demo = MemLearn::demo();
        Ok(match m {
            "plans" => json!({ "plans": serde_json::to_value(demo.plan("p1").into_iter().chain(demo.plan("p2")).collect::<Vec<_>>()).unwrap() }),
            "quizzes" => json!({ "quizzes": serde_json::to_value(demo.quiz("q1").into_iter().chain(demo.quiz("q2")).collect::<Vec<_>>()).unwrap() }),
            "set_done" if a["n"] == 9 => json!({ "error": "That session does not exist." }),
            "to_calendar" => json!({ "n": 5 }),
            "calendar_remove" => json!({ "n": 3 }),
            "export_pdf" if a["quiz"].is_string() => json!({ "message": format!("Saved {}.pdf with the key: {}", a["quiz"].as_str().unwrap_or(""), a["key"]) }),
            "export_pdf" => json!({ "message": "Saved the plan." }),
            _ => json!({}),
        })
    }

    #[test]
    fn the_store_is_read_and_a_plan_and_a_quiz_arrive_as_the_model_wrote_them() {
        let (mut p, _log) = port(the_core);
        let plans = p.plans();
        assert_eq!((plans.len(), plans[0].topic.as_str(), plans[0].sessions.len(), plans[1].events.len()), (2, "Programming basics", 5, 3));
        let quizzes = p.quizzes();
        assert_eq!((quizzes.len(), quizzes[1].topic.as_str(), quizzes[1].attempts.len(), quizzes[0].questions[0].options.len()), (2, "Capital cities", 1, 4));
        assert_eq!(quizzes[1].attempts[0].answers, vec![Some(1), Some(2), Some(0)]);
    }

    #[test]
    fn changes_are_encoded_for_the_core_and_its_refusals_are_the_sentences_shown() {
        let (mut p, log) = port(the_core);
        assert!(p.record_attempt("q1", &[Some(1), None, Some(2)]).is_ok());
        assert!(p.flag_question("q1", 2, true).is_ok() && p.delete_quiz("q1").is_ok() && p.delete_plan("p1").is_ok());
        assert_eq!(p.set_done("p1", 9, true).unwrap_err(), "That session does not exist.");
        assert!(p.set_done("p1", 2, true).is_ok());
        assert_eq!((p.to_calendar("p1").unwrap(), p.calendar_remove("p1").unwrap()), (5, 3));
        assert_eq!(p.export_pdf(&Export::Plan("p1".into())).unwrap(), "Saved the plan.");
        assert_eq!(p.export_pdf(&Export::Quiz { id: "q1".into(), key: true }).unwrap(), "Saved q1.pdf with the key: true");
        let l = log.borrow();
        assert!(l.iter().any(|x| x.contains("learn.record_attempt") && x.contains("[1,null,2]")), "{l:?}");
        assert!(l.iter().any(|x| x.contains("learn.set_done") && x.contains("\"n\":2") && x.contains("\"done\":true")));
        assert!(l.iter().any(|x| x.contains("learn.flag_question") && x.contains("\"q\":2")));
    }

    #[test]
    fn a_closed_door_gives_an_empty_store_and_words_for_every_change() {
        let (mut p, _) = port(|_, _| Err("unknown domain".into()));
        assert!(p.plans().is_empty() && p.quizzes().is_empty());
        assert_eq!(p.record_attempt("q", &[]).unwrap_err(), UNAVAILABLE);
        assert_eq!(p.to_calendar("p").unwrap_err(), UNAVAILABLE);
        assert_eq!(p.export_pdf(&Export::Plan("p".into())).unwrap_err(), UNAVAILABLE);
        assert_eq!(p.delete_plan("p").unwrap_err(), UNAVAILABLE);
    }
}
