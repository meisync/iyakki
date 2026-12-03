//! Dictation for the Chat on the UI SDK, the shell's side (F-SDK-7418): the `DictationPort` the Chat app is handed, over the same door the VOICE app's dictation
//! uses (`voice_dictate_sdk.rs`): the person's Voice right, the machine's microphone through the core's own recorders, the in-house speech engine of the voice
//! desk, its consent card and the audit log. The Chat app gets WORDS only: it never opens a microphone, never hears a sound and never names a device.
//!
//! The rules (the core's, in this one file):
//! * The microphone opens only when the person asks (the chip, or the tool that asks every time) and only if the account has Voice: a refusal is one sentence and
//!   an audit line `dictation.denied` says so (names only).
//! * When the words would be recognised on another machine that the person has not agreed to yet, nothing records: the sentence says so and where to agree
//!   (Voice). The Chat never agrees for the person.
//! * A pause or the five minute limit ends one recording; while the person has dictation on, the next one starts at once, so dictation goes on until it is turned off.
//! * `dictation.start` and `dictation.stop` are written to the audit log with the word `chat`; what was said is never in a line.
//! * The microphone is let go when the port goes away (the chat is closed).

use iyakki_ui_sdk::dictate::{DictateEvent, DictatePort, EndReason};
use iyakki_ui_sdk::dictation::{Dictating, DictationPort};

use super::voice_dictate_sdk::CoreDictatePort;
use super::AppCx;

type Audit = Box<dyn Fn(&str, &str)>;

pub struct ChatDictation<D: DictatePort> {
    inner: D,
    audit: Audit,
    /// The person has dictation on (a recording that ended on a pause is followed by the next one).
    on: bool,
    pending: Vec<String>,
    failed: Option<String>,
}

impl<D: DictatePort> ChatDictation<D> {
    pub fn new(inner: D, audit: Audit) -> ChatDictation<D> {
        ChatDictation { inner, audit, on: false, pending: Vec::new(), failed: None }
    }

    /// Take what the recorder and the speech engine finished: words go to the pending text, a pause starts the next recording, a failure is its sentence.
    fn pump(&mut self) {
        for ev in self.inner.poll() {
            match ev {
                DictateEvent::Text { text, .. } if !text.trim().is_empty() => self.pending.push(text.trim().to_string()),
                DictateEvent::Failed(why) => {
                    self.on = false;
                    self.failed = Some(why);
                }
                DictateEvent::Ended(EndReason::Pause | EndReason::Limit) if self.on => {
                    if let Err(why) = self.inner.start() {
                        self.on = false;
                        self.failed = Some(why);
                    }
                }
                _ => {}
            }
        }
    }
}

impl<D: DictatePort> DictationPort for ChatDictation<D> {
    fn start(&mut self) -> Result<(), String> {
        if self.on {
            return Ok(());
        }
        let refuse = |me: &Self, why: String| {
            (me.audit)("dictation.denied", "chat");
            Err(why)
        };
        if let Err(why) = self.inner.ready() {
            return refuse(self, why);
        }
        // the words would be recognised on a machine the person has not agreed to yet: nothing records, and the Chat never agrees for the person
        if let Some(c) = self.inner.consent() {
            return refuse(self, format!("Your speech would be sent to {} to be turned into text. Agree to that in Voice first.", c.server));
        }
        if let Err(why) = self.inner.start() {
            return refuse(self, why);
        }
        self.on = true;
        self.failed = None;
        (self.audit)("dictation.start", "chat");
        Ok(())
    }

    fn stop(&mut self) {
        if self.on || self.inner.recording() {
            // what was said until now is still turned into text and handed out by `words`
            self.inner.stop(true);
            (self.audit)("dictation.stop", "chat");
        }
        self.on = false;
    }

    fn state(&mut self) -> Dictating {
        self.pump();
        match (&self.failed, self.on) {
            (Some(why), _) => Dictating::Failed(why.clone()),
            (None, true) => Dictating::Listening,
            (None, false) => Dictating::Idle,
        }
    }

    fn words(&mut self) -> String {
        self.pump();
        self.pending.drain(..).collect::<Vec<_>>().join(" ")
    }
}

/// The real port for the signed-in person: the VOICE app's dictation over the core's recorders and speech engine, audited as the person.
pub fn for_cx(cx: &AppCx) -> ChatDictation<CoreDictatePort> {
    let (audit, user) = (cx.audit.clone(), cx.session.user.clone());
    ChatDictation::new(CoreDictatePort::new(cx), Box::new(move |event, detail| audit.record(&user, event, detail)))
}

/// Does the signed-in person's account have Voice (so the Chat may offer dictation)?
pub fn offered(cx: &AppCx) -> bool {
    cx.session.policy.voice
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_ui_sdk::dictate::MemDictate;
    use std::cell::RefCell;
    use std::rc::Rc;

    fn port(d: MemDictate) -> (ChatDictation<MemDictate>, Rc<RefCell<Vec<String>>>) {
        let log = Rc::new(RefCell::new(Vec::new()));
        let l2 = log.clone();
        (ChatDictation::new(d, Box::new(move |e, d| l2.borrow_mut().push(format!("{e} {d}")))), log)
    }

    #[test]
    fn it_listens_after_the_start_hands_out_words_only_and_audits_names() {
        let mem = MemDictate::new();
        mem.will_say(&["buy milk", "and eggs"]);
        let (mut p, log) = port(mem.clone());
        assert_eq!(p.state(), Dictating::Idle);
        p.start().unwrap();
        assert_eq!(p.state(), Dictating::Listening);
        // a pause ends one recording, its words arrive and the next one starts at once
        mem.pause_now();
        assert_eq!(p.words(), "buy milk");
        assert_eq!(p.state(), Dictating::Listening);
        mem.pause_now();
        assert_eq!(p.words(), "and eggs");
        assert_eq!(p.words(), "", "handed out once");
        p.stop();
        assert_eq!(p.state(), Dictating::Idle);
        assert_eq!(*log.borrow(), ["dictation.start chat", "dictation.stop chat"], "names only, never what was said");
    }

    #[test]
    fn a_refusal_is_one_sentence_nothing_records_and_the_chat_never_agrees_for_the_person() {
        for (mem, sentence) in [
            (MemDictate::forbidden(), "does not include Voice"),
            (MemDictate::no_mic(), "No microphone"),
            (MemDictate::no_engine(), "No speech-to-text"),
            (MemDictate::needs_consent("far.example"), "Agree to that in Voice first"),
        ] {
            let (mut p, log) = port(mem.clone());
            let e = p.start().unwrap_err();
            assert!(e.contains(sentence), "{e}");
            assert_eq!(p.state(), Dictating::Idle);
            assert!(!mem.asked().iter().any(|a| a == "start" || a.starts_with("allow")), "{:?}", mem.asked());
            assert_eq!(*log.borrow(), ["dictation.denied chat"]);
        }
    }

    #[test]
    fn the_microphone_busy_with_the_recorder_is_a_sentence_and_stopping_twice_is_harmless() {
        let mem = MemDictate::new();
        mem.hold_by_recorder(true);
        let (mut p, _) = port(mem.clone());
        assert!(p.start().unwrap_err().contains("recorder"));
        mem.hold_by_recorder(false);
        p.start().unwrap();
        // stopping when nothing listens is harmless
        p.stop();
        p.stop();
        assert_eq!(p.state(), Dictating::Idle);
    }
}
