//! The DICTATION port: what an SDK app needs to put what the person says into a line of text, and nothing else (F-SDK-3503). The app never opens a microphone,
//! never starts a recogniser and never hears sound: it is handed a [`DictationPort`] that gives it WORDS only. The port is the core's: it knows who is signed
//! in, judges the person's microphone right, shows the card when the words would be recognised on another machine, writes the audit line for every start and
//! every refusal, and stops the microphone when the app asks or goes away.
//!
//! [`MemDictation`] is the in-memory port for tests and the browser preview. Clones share one state, so a test keeps a handle, hands the other to the app,
//! says what was "heard" with `hear` and reads every call and audit line.

use std::cell::RefCell;
use std::rc::Rc;

/// How the dictation stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dictating {
    Idle,
    /// The microphone is open (in the core) and words arrive through [`DictationPort::words`].
    Listening,
    /// It stopped by itself: the sentence to show.
    Failed(String),
}

pub trait DictationPort {
    /// Start listening. The port judges the person's microphone right, asks for a consent that is needed and writes the audit line; a refusal is one
    /// sentence for the person and nothing is listening.
    fn start(&mut self) -> Result<(), String>;
    /// Stop listening (the microphone is closed by the core). Safe to call when nothing is listening.
    fn stop(&mut self);
    /// How it stands now.
    fn state(&mut self) -> Dictating;
    /// The words heard since the last call (text only), empty when there are none.
    fn words(&mut self) -> String;
}

#[derive(Default)]
struct Mem {
    allowed: bool,
    listening: bool,
    heard: Vec<String>,
    failed: Option<String>,
    calls: Vec<String>,
    audit: Vec<(String, String)>,
}

/// The in-memory dictation port (see the module text).
#[derive(Clone)]
pub struct MemDictation(Rc<RefCell<Mem>>);

impl MemDictation {
    /// A machine where the person may use the microphone.
    pub fn demo() -> MemDictation {
        MemDictation(Rc::new(RefCell::new(Mem { allowed: true, ..Default::default() })))
    }

    pub fn set_allowed(&self, on: bool) {
        self.0.borrow_mut().allowed = on;
    }

    /// The made-up recogniser heard these words (kept until the app reads them; nothing is kept while nobody listens).
    pub fn hear(&self, text: &str) {
        let mut m = self.0.borrow_mut();
        if m.listening {
            m.heard.push(text.to_string());
        }
    }

    /// Listening stops by itself with this sentence.
    pub fn fail(&self, why: &str) {
        let mut m = self.0.borrow_mut();
        m.listening = false;
        m.failed = Some(why.to_string());
    }

    pub fn listening(&self) -> bool {
        self.0.borrow().listening
    }

    pub fn calls(&self) -> Vec<String> {
        self.0.borrow().calls.clone()
    }

    pub fn audit(&self) -> Vec<(String, String)> {
        self.0.borrow().audit.clone()
    }
}

impl DictationPort for MemDictation {
    fn start(&mut self) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        m.calls.push("start".into());
        if !m.allowed {
            m.audit.push(("dictation.denied".into(), "start".into()));
            return Err("You have not allowed the microphone for this account.".into());
        }
        m.failed = None;
        m.listening = true;
        m.audit.push(("dictation.start".into(), "microphone".into()));
        Ok(())
    }

    fn stop(&mut self) {
        let mut m = self.0.borrow_mut();
        m.calls.push("stop".into());
        if m.listening {
            m.audit.push(("dictation.stop".into(), "microphone".into()));
        }
        m.listening = false;
    }

    fn state(&mut self) -> Dictating {
        let m = self.0.borrow();
        match (&m.failed, m.listening) {
            (Some(why), _) => Dictating::Failed(why.clone()),
            (None, true) => Dictating::Listening,
            (None, false) => Dictating::Idle,
        }
    }

    fn words(&mut self) -> String {
        let mut m = self.0.borrow_mut();
        let t = m.heard.join(" ");
        m.heard.clear();
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_memory_port_listens_only_after_a_yes_and_hands_out_words_once() {
        let mut d = MemDictation::demo();
        d.hear("lost");
        assert_eq!(d.words(), "", "nothing is kept while nobody listens");
        d.start().unwrap();
        d.hear("hello");
        d.hear("world");
        assert_eq!((d.state(), d.words().as_str(), d.words().as_str()), (Dictating::Listening, "hello world", ""));
        d.stop();
        assert_eq!(d.state(), Dictating::Idle);
        assert_eq!(d.audit().iter().map(|a| a.0.as_str()).collect::<Vec<_>>(), ["dictation.start", "dictation.stop"]);
    }

    #[test]
    fn a_denied_account_is_refused_with_a_sentence_and_audited_and_a_failure_is_its_sentence() {
        let mut d = MemDictation::demo();
        d.set_allowed(false);
        assert!(d.start().unwrap_err().contains("allowed the microphone"));
        assert!(!d.listening());
        assert_eq!(d.audit(), [("dictation.denied".to_string(), "start".to_string())]);
        d.set_allowed(true);
        d.start().unwrap();
        d.fail("The microphone was unplugged.");
        assert_eq!(d.state(), Dictating::Failed("The microphone was unplugged.".into()));
    }
}
