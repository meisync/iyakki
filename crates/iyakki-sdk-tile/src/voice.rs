//! VOICE in a tile (F-SDK-6006): the SDK's [`VoicePort`] (Read aloud) over the host's `voice` domain and its [`DictatePort`] (Dictate) over the host's `dictation` domain, both
//! through the tile's one door. The tile is the page: it never opens a microphone, never hears a sound and never holds audio. The host (the core) judges the person's Voice
//! right, asks the person on a card at every start of the microphone, shows the red sign while it is open, closes it at the limit or when the tile is left, writes the audit
//! line (seconds and outcome, never the words) and hands the page WORDS as text. This end only asks and takes words and sentences back.
//!
//! What Dictate does not have here, said in words and not drawn as a broken control: a choice of microphone (the computer's own is used), Keep listening and Correct my wording
//! (they are settings at the computer), and the Assistant pane. A card for sending speech to another machine is the person's at the computer: the host refuses to start
//! until it was agreed there, and the sentence says so.
//! To remove: this file and its `pub mod` line; the VOICE tile (`iyakki-app-voice`'s `guest.rs`) goes with it.

use iyakki_tile_kit::Source;
use iyakki_ui_sdk::dictate::{Consent as DictateConsent, DictateEvent, DictatePort, EndReason, Mic};
use iyakki_ui_sdk::voice::{Consent, ReadState, VoiceChoice, VoicePort};
use serde_json::{json, Value};

use crate::ports::Shared;

/// The sentence for a call the host did not answer.
const SILENT: &str = "The computer did not answer.";

fn flag(v: &Value, fallback: &str) -> Result<(), String> {
    if v["ok"] == true {
        Ok(())
    } else {
        Err(v["error"].as_str().filter(|e| !e.is_empty()).unwrap_or(fallback).to_string())
    }
}

/// Read aloud through the host's `voice` door: the voice right, the sound output, the reading voices and the card for a voice that sends text away are the host's.
pub struct CoreVoice<S: Source> {
    door: Shared<S>,
}

impl<S: Source> CoreVoice<S> {
    pub fn new(door: Shared<S>) -> CoreVoice<S> {
        CoreVoice { door }
    }

    fn ask(&self, method: &str) -> Result<(), String> {
        let v = self.door.call("voice", method, &json!({}))?;
        flag(&v, "The voice did not answer.")
    }
}

impl<S: Source> VoicePort for CoreVoice<S> {
    fn allowed(&mut self) -> bool {
        self.ask("allowed").is_ok()
    }

    fn voices(&mut self) -> Vec<VoiceChoice> {
        let Ok(v) = self.door.call("voice", "voices", &json!({})) else { return Vec::new() };
        v["voices"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| Some(VoiceChoice { id: r["id"].as_str()?.into(), label: r["label"].as_str().unwrap_or("").into(), source: r["source"].as_str().unwrap_or("").into(), takes_speed: r["takes_speed"] == true }))
            .collect()
    }

    fn sound_output(&mut self) -> Result<(), String> {
        self.ask("sound_output")
    }

    fn consent(&mut self, voice: &str) -> Option<Consent> {
        let v = self.door.call("voice", "consent", &json!({ "voice": voice })).ok()?;
        let c = &v["consent"];
        Some(Consent { server: c["server"].as_str()?.into(), text: c["text"].as_str().unwrap_or("").into() })
    }

    fn allow_server(&mut self, _server: &str) -> Result<(), String> {
        // agreeing to send text to another machine is the person's, at the computer; a page never agrees for them
        Err("Agree to that in VOICE at the computer first.".into())
    }

    fn read_start(&mut self, text: &str, voice: &str, speed: f32, from: usize) -> Result<usize, String> {
        let v = self.door.call("voice", "read_start", &json!({ "text": text, "voice": voice, "speed": speed, "from": from }))?;
        flag(&v, "The voice could not read.").map(|()| v["pieces"].as_u64().unwrap_or(0) as usize)
    }

    fn read_state(&mut self) -> ReadState {
        ReadState::idle()
    }

    fn read_pause(&mut self) {}

    fn read_resume(&mut self) {}

    fn read_stop(&mut self) {
        let _ = self.door.call("voice", "read_stop", &json!({}));
    }
}

/// How many polls after the end are still taken for the words (the core turns the last recording into text after the microphone closed).
const TAIL_POLLS: u32 = 40;

/// Dictate through the host's `dictation` door (`available`, `start`, `stop`, `state`, `words`, nothing else).
pub struct CoreDictate<S: Source> {
    door: Shared<S>,
    /// The microphone is open (the host said "listening" at the last look).
    listening: bool,
    /// Polls left to take words after the end.
    tail: u32,
    /// The chunks numbered so far.
    chunks: usize,
    /// The end of the recording is not yet said to the page.
    end_due: bool,
}

impl<S: Source> CoreDictate<S> {
    pub fn new(door: Shared<S>) -> CoreDictate<S> {
        CoreDictate { door, listening: false, tail: 0, chunks: 0, end_due: false }
    }

    fn words(&mut self) -> String {
        self.door.call("dictation", "words", &json!({})).ok().and_then(|v| v["words"].as_str().map(str::to_string)).unwrap_or_default()
    }
}

impl<S: Source> DictatePort for CoreDictate<S> {
    fn mics(&mut self) -> Vec<Mic> {
        Vec::new()
    }

    fn choose_mic(&mut self, _id: Option<&str>) -> Result<(), String> {
        Err("The microphone is chosen at the computer.".into())
    }

    fn ready(&mut self) -> Result<(), String> {
        // the host says no in words when it has no microphone door or the person's account has no Voice
        let v = self.door.call("dictation", "available", &json!({})).map_err(|e| if e.is_empty() { SILENT.to_string() } else { e })?;
        flag(&v, SILENT)
    }

    fn consent(&mut self) -> Option<DictateConsent> {
        None
    }

    fn allow_server(&mut self, _server: &str) -> Result<(), String> {
        Err("Agree to that in Voice at the computer first.".into())
    }

    fn start(&mut self) -> Result<(), String> {
        // the host asks the person on a card first (at every start); until they said yes the answer is a sentence and nothing listens
        let v = self.door.call("dictation", "start", &json!({})).map_err(|e| if e.is_empty() { SILENT.to_string() } else { e })?;
        flag(&v, "The microphone could not be used.")?;
        self.listening = true;
        self.end_due = false;
        self.tail = 0;
        Ok(())
    }

    fn stop(&mut self, keep: bool) {
        let _ = self.door.call("dictation", "stop", &json!({}));
        self.listening = false;
        if keep {
            // what was said until now is still turned into text by the core and handed out by `words`
            self.end_due = true;
            self.tail = TAIL_POLLS;
        } else {
            // Esc while recording keeps nothing: the words the core already has are taken and thrown away
            let _ = self.words();
            self.end_due = false;
            self.tail = 0;
        }
    }

    fn recording(&mut self) -> bool {
        self.listening
    }

    fn poll(&mut self) -> Vec<DictateEvent> {
        let mut out = Vec::new();
        if !self.listening && self.tail == 0 && !self.end_due {
            return out;
        }
        if self.listening {
            let v = self.door.call("dictation", "state", &json!({}));
            match v.as_ref().ok().and_then(|v| v["state"].as_str()) {
                Some("listening") => {}
                Some("failed") => {
                    self.listening = false;
                    self.tail = TAIL_POLLS;
                    let why = v.as_ref().ok().and_then(|v| v["error"].as_str()).filter(|e| !e.is_empty()).unwrap_or("Dictation stopped.");
                    out.push(DictateEvent::Failed(why.to_string()));
                }
                // the host closed the microphone (the limit, or this page was quiet too long), or did not answer: the recording is over
                _ => {
                    self.listening = false;
                    self.tail = TAIL_POLLS;
                    self.end_due = true;
                }
            }
        } else if self.tail > 0 {
            self.tail -= 1;
        }
        if self.end_due {
            self.end_due = false;
            out.push(DictateEvent::Ended(EndReason::Stop));
        }
        let w = self.words();
        if !w.trim().is_empty() {
            self.chunks += 1;
            out.push(DictateEvent::Text { n: self.chunks, text: w.trim().to_string() });
        }
        out
    }

    fn keep_listening(&mut self) -> bool {
        false
    }

    fn set_keep_listening(&mut self, _on: bool) -> Result<(), String> {
        Err("Keep listening is set at the computer.".into())
    }

    fn fix_wording(&mut self) -> bool {
        false
    }

    fn set_fix_wording(&mut self, _on: bool) -> Result<(), String> {
        Err("Correct my wording is set at the computer.".into())
    }

    fn copy_text(&mut self, text: &str) {
        let _ = self.door.call("clipboard", "copy", &json!({ "text": text }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// What the made-up host answers and what it was asked.
    #[derive(Default)]
    struct Host {
        log: Vec<String>,
        /// `listening`, `idle` or `failed`.
        state: &'static str,
        error: Option<String>,
        said: Vec<String>,
        available: Option<String>,
        start_refusal: Option<String>,
    }

    #[derive(Clone, Default)]
    struct Door(Rc<RefCell<Host>>);

    impl Source for Door {
        fn call(&mut self, domain: &str, method: &str, json: &str) -> Result<String, String> {
            let mut h = self.0.borrow_mut();
            h.log.push(format!("{domain}.{method}"));
            Ok(match (domain, method) {
                ("dictation", "available") => match &h.available {
                    None => json!({ "ok": true }),
                    Some(e) => json!({ "ok": false, "error": e }),
                },
                ("dictation", "start") => match h.start_refusal.clone() {
                    Some(e) => json!({ "ok": false, "error": e }),
                    None => {
                        h.state = "listening";
                        json!({ "ok": true })
                    }
                },
                ("dictation", "stop") => {
                    h.state = "idle";
                    json!({})
                }
                ("dictation", "state") => match h.state {
                    "failed" => json!({ "state": "failed", "error": h.error }),
                    s => json!({ "state": s }),
                },
                ("dictation", "words") => json!({ "words": h.said.drain(..).collect::<Vec<_>>().join(" ") }),
                ("clipboard", "copy") => {
                    let _ = json;
                    json!({ "ok": true })
                }
                ("voice", "allowed") => json!({ "ok": true }),
                ("voice", "voices") => json!({ "voices": [{ "id": "v1", "label": "Amy", "source": "this computer", "takes_speed": true }] }),
                ("voice", "read_start") => json!({ "ok": true, "pieces": 3 }),
                _ => json!({}),
            }
            .to_string())
        }
    }

    fn rig() -> (Door, CoreDictate<Door>) {
        let door = Door::default();
        let d = CoreDictate::new(Shared::new(door.clone()));
        (door, d)
    }

    #[test]
    fn the_host_saying_no_is_the_sentence_and_a_yes_lets_dictate_start() {
        let (door, mut d) = rig();
        assert!(d.ready().is_ok());
        door.0.borrow_mut().available = Some("Your account does not include Voice, so the microphone stays off.".into());
        assert!(d.ready().unwrap_err().contains("Voice"));
        door.0.borrow_mut().available = None;
        door.0.borrow_mut().start_refusal = Some("the person was asked in their page; try the same call again after they answer".into());
        assert!(d.start().unwrap_err().contains("asked in their page"));
        assert!(!d.recording());
        door.0.borrow_mut().start_refusal = None;
        d.start().unwrap();
        assert!(d.recording());
    }

    #[test]
    fn what_the_page_never_has_is_said_in_words_and_asks_the_host_for_nothing() {
        let (door, mut d) = rig();
        assert!(d.mics().is_empty() && d.consent().is_none());
        assert!(d.choose_mic(Some("x")).is_err() && d.allow_server("s").is_err() && d.set_keep_listening(true).is_err() && d.set_fix_wording(true).is_err());
        assert!(!d.keep_listening() && !d.fix_wording() && d.assist().is_none());
        assert!(door.0.borrow().log.is_empty(), "{:?}", door.0.borrow().log);
    }

    #[test]
    fn words_arrive_as_numbered_text_and_the_end_is_said_once_and_the_last_words_still_come() {
        let (door, mut d) = rig();
        d.start().unwrap();
        door.0.borrow_mut().said.push("buy milk".into());
        let ev = d.poll();
        assert!(ev.contains(&DictateEvent::Text { n: 1, text: "buy milk".into() }), "{ev:?}");
        assert!(!ev.iter().any(|e| matches!(e, DictateEvent::Ended(_))));
        // the host closes the microphone (the limit, or the person's stop elsewhere); the words that were still being turned into text arrive after
        door.0.borrow_mut().state = "idle";
        door.0.borrow_mut().said.push("and eggs".into());
        let ev = d.poll();
        assert_eq!(ev.iter().filter(|e| matches!(e, DictateEvent::Ended(EndReason::Stop))).count(), 1, "{ev:?}");
        assert!(ev.contains(&DictateEvent::Text { n: 2, text: "and eggs".into() }), "{ev:?}");
        assert!(!d.poll().iter().any(|e| matches!(e, DictateEvent::Ended(_))), "the end is said once");
        assert!(!d.recording());
    }

    #[test]
    fn a_failure_is_its_sentence_once_and_a_stop_without_keep_throws_the_words_away() {
        let (door, mut d) = rig();
        d.start().unwrap();
        {
            let mut h = door.0.borrow_mut();
            h.state = "failed";
            h.error = Some("The recogniser stopped.".into());
        }
        assert!(d.poll().contains(&DictateEvent::Failed("The recogniser stopped.".into())));
        assert!(!d.recording());
        // Esc while recording keeps nothing
        let (door, mut d) = rig();
        d.start().unwrap();
        door.0.borrow_mut().said.push("never mind".into());
        d.stop(false);
        assert!(d.poll().iter().all(|e| !matches!(e, DictateEvent::Text { .. })), "nothing kept");
        assert!(door.0.borrow().log.contains(&"dictation.stop".to_string()));
        // a stop that keeps hands the last words out
        let (door, mut d) = rig();
        d.start().unwrap();
        door.0.borrow_mut().said.push("keep this".into());
        d.stop(true);
        assert!(d.poll().contains(&DictateEvent::Text { n: 1, text: "keep this".into() }));
    }

    #[test]
    fn dictate_asks_the_host_for_the_five_names_and_the_copy_slot_and_nothing_else() {
        let (door, mut d) = rig();
        d.start().unwrap();
        d.poll();
        d.stop(true);
        d.poll();
        d.copy_text("hello");
        let log = door.0.borrow().log.clone();
        for l in &log {
            assert!(["dictation.available", "dictation.start", "dictation.stop", "dictation.state", "dictation.words", "clipboard.copy"].contains(&l.as_str()), "{l}");
        }
        assert!(log.contains(&"clipboard.copy".to_string()));
    }

    #[test]
    fn read_aloud_over_the_voice_door_is_the_hosts_voices_and_start() {
        let door = Door::default();
        let mut v = CoreVoice::new(Shared::new(door));
        assert!(v.allowed());
        assert_eq!(v.voices().len(), 1);
        assert_eq!(v.read_start("Hello there.", "v1", 1.0, 0), Ok(3));
        assert!(v.allow_server("other").is_err());
    }
}
