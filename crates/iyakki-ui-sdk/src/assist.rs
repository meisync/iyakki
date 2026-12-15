//! The ASSISTANT port of Dictate (F-SDK-3607): the person's own model proposes a revised text (Shorter, Formal, Translate, or a typed instruction) and nothing changes
//! until the person presses Apply. The app never talks to a model or a server (the core rule): it sends words and takes proposals back with [`AssistPort::poll`]. A model on a
//! machine the person has not agreed to yet asks first ([`crate::voice::Consent`]). [`MemAssist`] is the in-memory port: a scripted reviser, a failure on request and a
//! record of every ask. Clones share one state.

use std::cell::RefCell;
use std::rc::Rc;

pub use crate::voice::Consent;

/// The most characters of a typed instruction.
pub const MAX_INSTRUCTION: usize = 400;
/// The most revisions kept for Undo (in memory only, cleared with the transcript).
pub const UNDO_DEPTH: usize = 20;

/// What the person asked the model to do with the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Revise {
    Shorter,
    Formal,
    /// Translate into this language (its English name).
    Translate(String),
    /// The person's own words, e.g. "make it sound polite".
    Say(String),
}

impl Revise {
    /// A short name for the card and the log.
    pub fn label(&self) -> String {
        match self {
            Revise::Shorter => "Shorter".into(),
            Revise::Formal => "Formal".into(),
            Revise::Translate(l) => format!("Translate to {l}"),
            Revise::Say(s) => format!("Your instruction: {s}"),
        }
    }
}

/// What came back since the last poll.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssistEvent {
    /// The model's proposal for the text that was sent.
    Proposal(String),
    /// One spoken instruction was heard (F-SDK-7701): its words, for the instruction line. Nothing is sent to the model until the person presses Send.
    Heard(String),
    /// The model could not be used: the sentence to show (the text stays as it is).
    Failed(String),
}

pub trait AssistPort {
    /// The languages Translate offers (English names).
    fn languages(&mut self) -> Vec<String>;
    /// The card to show before the text is sent, when the model is on a machine the person has not agreed to yet.
    fn consent(&mut self) -> Option<Consent>;
    fn allow_server(&mut self, server: &str) -> Result<(), String>;
    /// Send this text with this instruction; the answer comes with `poll`. `Err` is the sentence (no model set up, the Voice right missing, one ask already running).
    fn ask(&mut self, what: &Revise, text: &str) -> Result<(), String>;
    fn poll(&mut self) -> Vec<AssistEvent>;
    /// A spoken instruction (F-SDK-7701): this assistant can listen for ONE instruction with the microphone and turn it into text. The default is no.
    fn can_listen(&mut self) -> bool {
        false
    }
    /// Start listening for one instruction: the person's own act. The microphone is the one dictation uses (refused in words while it records); the words come with
    /// `poll` as [`AssistEvent::Heard`] when the speaker pauses or `stop_listening` is called. The instruction is never sent to the model by this.
    fn listen(&mut self) -> Result<(), String> {
        Err("Spoken instructions are not available here.".into())
    }
    fn listening(&mut self) -> bool {
        false
    }
    /// End the listening now and keep what was heard.
    fn stop_listening(&mut self) {}
}

struct Mem {
    langs: Vec<String>,
    consent: Option<Consent>,
    agreed: Vec<String>,
    queue: Vec<AssistEvent>,
    asked: Vec<(Revise, String)>,
    fails: Option<String>,
    no_model: bool,
    busy: bool,
    hold: bool,
    /// Spoken instruction: what the microphone will hear (None: this assistant cannot listen), whether it listens now, and how often it was asked to.
    voice: Option<String>,
    listening: bool,
    listens: usize,
}

#[derive(Clone)]
pub struct MemAssist(Rc<RefCell<Mem>>);

impl Default for MemAssist {
    fn default() -> Self {
        MemAssist::new()
    }
}

impl MemAssist {
    pub fn new() -> MemAssist {
        MemAssist(Rc::new(RefCell::new(Mem { langs: vec!["English".into(), "French".into(), "German".into(), "Tamil".into()], consent: None, agreed: Vec::new(), queue: Vec::new(), asked: Vec::new(), fails: None, no_model: false, busy: false, hold: false, voice: None, listening: false, listens: 0 })))
    }
    /// An assistant that can listen for one instruction: the microphone will hear `words` (empty: nothing is heard).
    pub fn with_voice(words: &str) -> MemAssist {
        let m = MemAssist::new();
        m.0.borrow_mut().voice = Some(words.into());
        m
    }
    /// The speaker paused: the listening ends and the words (or the sentence that nothing was heard) come with the next poll.
    pub fn finish(&self) {
        let mut m = self.0.borrow_mut();
        MemAssist::end_listening(&mut m);
    }
    /// How many times the page asked it to listen.
    pub fn listens(&self) -> usize {
        self.0.borrow().listens
    }
    fn end_listening(m: &mut Mem) {
        if !m.listening {
            return;
        }
        m.listening = false;
        let words = m.voice.clone().unwrap_or_default();
        if words.trim().is_empty() {
            m.queue.push(AssistEvent::Failed("I did not hear an instruction. Press Say an instruction and try again.".into()));
        } else {
            m.queue.push(AssistEvent::Heard(words));
        }
    }
    pub fn no_model() -> MemAssist {
        let m = MemAssist::new();
        m.0.borrow_mut().no_model = true;
        m
    }
    pub fn needs_consent(server: &str) -> MemAssist {
        let m = MemAssist::new();
        m.0.borrow_mut().consent = Some(Consent { server: server.into(), text: format!("Your text will be sent to {server} to be revised.") });
        m
    }
    /// The next ask fails with this sentence.
    pub fn fails(&self, why: &str) {
        self.0.borrow_mut().fails = Some(why.into());
    }
    /// The model answers only after `release`, so a test can look at the waiting state.
    pub fn hold(&self, on: bool) {
        self.0.borrow_mut().hold = on;
    }
    pub fn release(&self) {
        let mut m = self.0.borrow_mut();
        m.hold = false;
        MemAssist::answer(&mut m);
    }
    pub fn asked(&self) -> Vec<(Revise, String)> {
        self.0.borrow().asked.clone()
    }

    fn answer(m: &mut Mem) {
        if !m.busy {
            return;
        }
        m.busy = false;
        if let Some(why) = m.fails.take() {
            m.queue.push(AssistEvent::Failed(why));
            return;
        }
        let Some((what, text)) = m.asked.last().cloned() else { return };
        let words: Vec<&str> = text.split_whitespace().collect();
        let out = match what {
            Revise::Shorter => words[..words.len().div_ceil(2)].join(" "),
            Revise::Formal => format!("Dear reader, {text}"),
            Revise::Translate(l) => format!("[{l}] {text}"),
            Revise::Say(s) => format!("{text} ({s})"),
        };
        m.queue.push(AssistEvent::Proposal(out));
    }
}

impl AssistPort for MemAssist {
    fn languages(&mut self) -> Vec<String> {
        self.0.borrow().langs.clone()
    }
    fn consent(&mut self) -> Option<Consent> {
        let m = self.0.borrow();
        m.consent.clone().filter(|c| !m.agreed.contains(&c.server))
    }
    fn allow_server(&mut self, server: &str) -> Result<(), String> {
        self.0.borrow_mut().agreed.push(server.to_string());
        Ok(())
    }
    fn ask(&mut self, what: &Revise, text: &str) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        if m.no_model {
            return Err("No chat model is set up. Choose one in Settings -> Models.".into());
        }
        if m.busy {
            return Err("The assistant is still working on the last ask.".into());
        }
        m.asked.push((what.clone(), text.to_string()));
        m.busy = true;
        if !m.hold {
            MemAssist::answer(&mut m);
        }
        Ok(())
    }
    fn poll(&mut self) -> Vec<AssistEvent> {
        std::mem::take(&mut self.0.borrow_mut().queue)
    }
    fn can_listen(&mut self) -> bool {
        self.0.borrow().voice.is_some()
    }
    fn listen(&mut self) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        if m.voice.is_none() {
            return Err("Spoken instructions are not available here.".into());
        }
        if m.listening {
            return Err("It is already listening for an instruction.".into());
        }
        m.listening = true;
        m.listens += 1;
        Ok(())
    }
    fn listening(&mut self) -> bool {
        self.0.borrow().listening
    }
    fn stop_listening(&mut self) {
        let mut m = self.0.borrow_mut();
        MemAssist::end_listening(&mut m);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_gets_a_proposal_for_the_text_it_was_sent() {
        let mut p = MemAssist::new();
        p.ask(&Revise::Shorter, "one two three four").unwrap();
        assert_eq!(p.poll(), vec![AssistEvent::Proposal("one two".into())]);
        p.ask(&Revise::Formal, "hi").unwrap();
        assert_eq!(p.poll(), vec![AssistEvent::Proposal("Dear reader, hi".into())]);
        p.ask(&Revise::Translate("French".into()), "hi").unwrap();
        assert_eq!(p.poll(), vec![AssistEvent::Proposal("[French] hi".into())]);
        p.ask(&Revise::Say("polite".into()), "hi").unwrap();
        assert_eq!(p.poll(), vec![AssistEvent::Proposal("hi (polite)".into())]);
        assert_eq!(p.asked().len(), 4);
    }

    #[test]
    fn a_missing_model_a_busy_model_and_a_failure_are_sentences() {
        assert!(MemAssist::no_model().ask(&Revise::Formal, "x").unwrap_err().contains("No chat model"));
        let mut p = MemAssist::new();
        p.hold(true);
        p.ask(&Revise::Formal, "x").unwrap();
        assert!(p.poll().is_empty());
        assert!(p.ask(&Revise::Formal, "y").unwrap_err().contains("still working"));
        p.release();
        assert_eq!(p.poll().len(), 1);
        p.fails("The model did not answer.");
        p.ask(&Revise::Formal, "x").unwrap();
        assert_eq!(p.poll(), vec![AssistEvent::Failed("The model did not answer.".into())]);
    }

    #[test]
    fn a_remote_model_asks_first_and_the_answer_is_kept() {
        let mut p = MemAssist::needs_consent("llm.example");
        assert_eq!(p.consent().unwrap().server, "llm.example");
        p.allow_server("llm.example").unwrap();
        assert!(p.consent().is_none());
        assert_eq!(Revise::Translate("Tamil".into()).label(), "Translate to Tamil");
    }
}
