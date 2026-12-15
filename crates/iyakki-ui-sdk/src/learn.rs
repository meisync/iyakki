//! The LEARN port: what an SDK app needs of the person's study plans and quizzes, and nothing else. The app never opens a file, never reaches the calendar and
//! never writes a PDF itself (the core rule): it is handed a [`LearnPort`], and the port is the core's. The data types and the scoring rule are the pure model
//! crate's (`iyakki-study-model`: `Plan`, `Quiz`, `score`), re-exported here, so the SDK app, the older LEARN tile and the chat's `study_*` and `quiz_*` tools
//! share one model and one rule: a plan made in the chat is in the app, a session ticked in the app is seen by the chat, and the code scores, never the app.
//!
//! The port knows who is signed in (the app never names a person), writes the audit lines (the PDF's, as the chat's tool does) and refuses with a sentence. Lessons (written by the assistant, with
//! pictures, read aloud) are not part of this port yet: the row F-SDK-1041 plans them.
//!
//! [`MemLearn`] is the in-memory port for tests and the browser preview. Clones share one state, so a test keeps a handle, hands the other to the app and reads
//! every call (`calls()`) and every PDF asked for (`exports()`); `set_down` makes every change refuse.

use std::cell::RefCell;
use std::rc::Rc;

pub use iyakki_study_model::study::{score, Attempt, ItemResult, Plan, Question, Quiz, Scored, Session};

/// What a PDF is made of (the same choice the older tile and the chat's `study_export_pdf` offer).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Export {
    /// A plan: its syllabus and the day list.
    Plan(String),
    /// A quiz; with `key` the answer key is on a page of its own.
    Quiz { id: String, key: bool },
}

/// What the LEARN app asks of the rest of the system. Every call that changes something is the person's own act, done by the core under their account; an
/// `Err` is the sentence to show.
pub trait LearnPort {
    /// The person's plans, newest first as the store keeps them.
    fn plans(&mut self) -> Vec<Plan>;
    /// The person's quizzes.
    fn quizzes(&mut self) -> Vec<Quiz>;
    /// Keep the answers of one pass through a quiz (the port stamps the time).
    fn record_attempt(&mut self, quiz: &str, picks: &[Option<usize>]) -> Result<(), String>;
    /// Report (or take back the report of) question `q` of a quiz.
    fn flag_question(&mut self, quiz: &str, q: usize, flagged: bool) -> Result<(), String>;
    /// Tick (or untick) session `n` (1-based) of a plan.
    fn set_done(&mut self, plan: &str, n: usize, done: bool) -> Result<(), String>;
    /// Delete a quiz.
    fn delete_quiz(&mut self, id: &str) -> Result<(), String>;
    /// Delete a plan and the calendar events it made.
    fn delete_plan(&mut self, id: &str) -> Result<(), String>;
    /// Put the plan's sessions in the calendar: how many events were made.
    fn to_calendar(&mut self, id: &str) -> Result<usize, String>;
    /// Take the plan's events out of the calendar: how many were removed.
    fn calendar_remove(&mut self, id: &str) -> Result<usize, String>;
    /// Write the item as a PDF in the person's Downloads, under their file rules: the sentence to show.
    fn export_pdf(&mut self, item: &Export) -> Result<String, String>;
}

/// The words of a quiz's latest attempt, for the lists ("last score 3 of 4 = 75% (2 attempts)" or "not taken yet").
pub fn last_line(q: &Quiz) -> String {
    match q.attempts.last() {
        Some(a) => {
            let s = score(q, &a.answers);
            format!("last score {} of {} = {}% ({} attempt{})", s.correct, s.counted, s.percent, q.attempts.len(), if q.attempts.len() == 1 { "" } else { "s" })
        }
        None => "not taken yet".into(),
    }
}

/// The words of a plan for the lists ("3 of 21 done · next: 2026-12-04 Functions · in the calendar").
pub fn plan_line(p: &Plan) -> String {
    let next = p.next_index().map_or("all done".to_string(), |n| format!("next: {} {}", p.sessions[n].date, p.sessions[n].title));
    format!("{} of {} done · {}{}", p.done_count(), p.sessions.len(), next, if p.events.is_empty() { "" } else { " · in the calendar" })
}

#[derive(Default)]
struct Mem {
    plans: Vec<Plan>,
    quizzes: Vec<Quiz>,
    calls: Vec<String>,
    exports: Vec<Export>,
    down: Option<String>,
    clock: i64,
}

/// The in-memory port.
#[derive(Clone)]
pub struct MemLearn(Rc<RefCell<Mem>>);

fn session(date: &str, title: &str, done: bool) -> Session {
    Session { date: date.into(), time: "18:00".into(), minutes: 30, title: title.into(), notes: format!("Read and try: {title}."), done }
}

fn question(text: &str, options: &[&str], answer: usize, why: &str) -> Question {
    Question { text: text.into(), options: options.iter().map(|s| s.to_string()).collect(), answer, explanation: why.into(), flagged: false }
}

impl MemLearn {
    /// No plans and no quizzes.
    pub fn empty() -> MemLearn {
        MemLearn(Rc::new(RefCell::new(Mem { clock: 1_000, ..Mem::default() })))
    }

    /// One plan of five sessions (one done) in the calendar's first week, a plan of three sessions already in the calendar, a quiz of three questions not taken
    /// and a quiz taken once (two right of three).
    pub fn demo() -> MemLearn {
        let m = MemLearn::empty();
        {
            let mut s = m.0.borrow_mut();
            s.plans.push(Plan {
                id: "p1".into(),
                topic: "Programming basics".into(),
                created: 1,
                unit: "days".into(),
                count: 5,
                every: "daily".into(),
                sessions: vec![session("2026-12-01", "Variables and types", true), session("2026-12-02", "Loops and conditions", false), session("2026-12-03", "Functions", false), session("2026-12-04", "Lists and maps", false), session("2026-12-05", "A small project", false)],
                events: vec![],
            });
            s.plans.push(Plan {
                id: "p2".into(),
                topic: "Basic Spanish greetings".into(),
                created: 2,
                unit: "days".into(),
                count: 3,
                every: "daily".into(),
                sessions: vec![session("2026-12-01", "Hello and goodbye", true), session("2026-12-02", "Please and thank you", true), session("2026-12-03", "Introducing yourself", false)],
                events: vec!["e1".into(), "e2".into(), "e3".into()],
            });
            s.quizzes.push(Quiz {
                id: "q1".into(),
                topic: "The solar system".into(),
                created: 3,
                questions: vec![
                    question("Which planet is closest to the sun?", &["Venus", "Mercury", "Mars", "Earth"], 1, "Mercury orbits closest, at about 58 million kilometres."),
                    question("Which planet has the most moons?", &["Saturn", "Earth", "Mars"], 0, "Saturn has the most known moons."),
                    question("What is the sun?", &["A planet", "A moon", "A star", "A comet"], 2, "The sun is a star."),
                ],
                attempts: vec![],
                progress: vec![],
            });
            s.quizzes.push(Quiz {
                id: "q2".into(),
                topic: "Capital cities".into(),
                created: 4,
                questions: vec![
                    question("Capital of France?", &["Lyon", "Paris", "Nice"], 1, "Paris is the capital of France."),
                    question("Capital of Japan?", &["Kyoto", "Osaka", "Tokyo"], 2, "Tokyo is the capital of Japan."),
                    question("Capital of Canada?", &["Toronto", "Ottawa", "Montreal"], 1, "Ottawa, not Toronto, is the capital."),
                ],
                attempts: vec![Attempt { taken: 5, answers: vec![Some(1), Some(2), Some(0)] }],
                progress: vec![],
            });
        }
        m
    }

    fn s(&self) -> std::cell::RefMut<'_, Mem> {
        self.0.borrow_mut()
    }

    fn change(&self, call: String) -> Result<std::cell::RefMut<'_, Mem>, String> {
        let mut s = self.0.borrow_mut();
        s.calls.push(call);
        match s.down.clone() {
            Some(e) => Err(e),
            None => Ok(s),
        }
    }

    /// Replace the plans (the chat made or changed one).
    pub fn set_plans(&self, plans: Vec<Plan>) {
        self.s().plans = plans;
    }
    /// Replace the quizzes.
    pub fn set_quizzes(&self, quizzes: Vec<Quiz>) {
        self.s().quizzes = quizzes;
    }
    /// Every change refuses with this sentence (`None`: works again).
    pub fn set_down(&self, why: Option<&str>) {
        self.s().down = why.map(str::to_string);
    }
    /// Every call the app made, in order (`plans`, `set_done p1 2 true` ...).
    pub fn calls(&self) -> Vec<String> {
        self.0.borrow().calls.clone()
    }
    /// Every PDF asked for.
    pub fn exports(&self) -> Vec<Export> {
        self.0.borrow().exports.clone()
    }
    /// The plan as the store keeps it now.
    pub fn plan(&self, id: &str) -> Option<Plan> {
        self.0.borrow().plans.iter().find(|p| p.id == id).cloned()
    }
    /// The quiz as the store keeps it now.
    pub fn quiz(&self, id: &str) -> Option<Quiz> {
        self.0.borrow().quizzes.iter().find(|q| q.id == id).cloned()
    }
}

impl LearnPort for MemLearn {
    fn plans(&mut self) -> Vec<Plan> {
        let mut s = self.s();
        s.calls.push("plans".into());
        s.plans.clone()
    }

    fn quizzes(&mut self) -> Vec<Quiz> {
        let mut s = self.s();
        s.calls.push("quizzes".into());
        s.quizzes.clone()
    }

    fn record_attempt(&mut self, quiz: &str, picks: &[Option<usize>]) -> Result<(), String> {
        let mut s = self.change(format!("record_attempt {quiz} {picks:?}"))?;
        s.clock += 1;
        let taken = s.clock;
        let q = s.quizzes.iter_mut().find(|q| q.id == quiz).ok_or("That quiz is gone.")?;
        q.attempts.push(Attempt { taken, answers: picks.to_vec() });
        Ok(())
    }

    fn flag_question(&mut self, quiz: &str, q: usize, flagged: bool) -> Result<(), String> {
        let mut s = self.change(format!("flag_question {quiz} {q} {flagged}"))?;
        let qu = s.quizzes.iter_mut().find(|x| x.id == quiz).ok_or("That quiz is gone.")?;
        qu.questions.get_mut(q).ok_or("That question is gone.")?.flagged = flagged;
        Ok(())
    }

    fn set_done(&mut self, plan: &str, n: usize, done: bool) -> Result<(), String> {
        let mut s = self.change(format!("set_done {plan} {n} {done}"))?;
        let p = s.plans.iter_mut().find(|p| p.id == plan).ok_or("That plan is gone.")?;
        p.sessions.get_mut(n.wrapping_sub(1)).ok_or("That session is gone.")?.done = done;
        Ok(())
    }

    fn delete_quiz(&mut self, id: &str) -> Result<(), String> {
        let mut s = self.change(format!("delete_quiz {id}"))?;
        // deleting what is not there is refused in words, as the real store does (found by the conformance contract)
        let n = s.quizzes.len();
        s.quizzes.retain(|q| q.id != id);
        if s.quizzes.len() == n {
            return Err("That quiz is gone.".into());
        }
        Ok(())
    }

    fn delete_plan(&mut self, id: &str) -> Result<(), String> {
        let mut s = self.change(format!("delete_plan {id}"))?;
        let n = s.plans.len();
        s.plans.retain(|p| p.id != id);
        if s.plans.len() == n {
            return Err("That plan is gone.".into());
        }
        Ok(())
    }

    fn to_calendar(&mut self, id: &str) -> Result<usize, String> {
        let mut s = self.change(format!("to_calendar {id}"))?;
        let p = s.plans.iter_mut().find(|p| p.id == id).ok_or("That plan is gone.")?;
        p.events = (0..p.sessions.len()).map(|i| format!("event{i}")).collect();
        Ok(p.events.len())
    }

    fn calendar_remove(&mut self, id: &str) -> Result<usize, String> {
        let mut s = self.change(format!("calendar_remove {id}"))?;
        let p = s.plans.iter_mut().find(|p| p.id == id).ok_or("That plan is gone.")?;
        let n = p.events.len();
        p.events.clear();
        Ok(n)
    }

    fn export_pdf(&mut self, item: &Export) -> Result<String, String> {
        let mut s = self.change(format!("export_pdf {item:?}"))?;
        s.exports.push(item.clone());
        Ok("Saved the PDF in Downloads.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_demo_machine_holds_two_plans_and_two_quizzes_and_a_change_is_kept() {
        let mut m = MemLearn::demo();
        assert_eq!((m.plans().len(), m.quizzes().len()), (2, 2));
        m.set_done("p1", 2, true).unwrap();
        assert_eq!(m.plan("p1").unwrap().done_count(), 2);
        assert_eq!(m.to_calendar("p1").unwrap(), 5);
        assert_eq!(m.calendar_remove("p1").unwrap(), 5);
        m.record_attempt("q1", &[Some(1), None, Some(2)]).unwrap();
        let q = m.quiz("q1").unwrap();
        assert_eq!(score(&q, &q.attempts[0].answers).correct, 2);
        m.flag_question("q1", 1, true).unwrap();
        assert_eq!(score(&m.quiz("q1").unwrap(), &q.attempts[0].answers).counted, 2, "a reported question stops counting");
    }

    #[test]
    fn a_port_that_is_down_refuses_with_its_sentence_and_changes_nothing() {
        let mut m = MemLearn::demo();
        m.set_down(Some("The study store is not available now."));
        assert_eq!(m.set_done("p1", 2, true).unwrap_err(), "The study store is not available now.");
        assert_eq!(m.delete_plan("p1").unwrap_err(), "The study store is not available now.");
        assert_eq!(m.plans().len(), 2);
        assert!(!m.plan("p1").unwrap().sessions[1].done);
    }

    #[test]
    fn the_lines_for_the_lists_read_like_the_older_tile() {
        let m = MemLearn::demo();
        assert_eq!(plan_line(&m.plan("p2").unwrap()), "2 of 3 done · next: 2026-12-03 Introducing yourself · in the calendar");
        assert_eq!(last_line(&m.quiz("q1").unwrap()), "not taken yet");
        assert_eq!(last_line(&m.quiz("q2").unwrap()), "last score 2 of 3 = 67% (1 attempt)");
    }
}
