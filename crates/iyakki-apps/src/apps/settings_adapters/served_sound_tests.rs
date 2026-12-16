//! KI-21202: Settings > Voice > Test speech to text (and the microphone test) on a screen whose sound stays in the core: the core's words come back, the
//! sentence "The sound stays in the core" never reaches the person.

use std::time::Duration;

use iyakki_shared::voicedesk::{Capture, Mic, Recorders};

use super::voice::{mic_test, stt_test};

/// A recording of the core, as the screen sees it: no sound, only words (or nothing) at the end.
struct Served(Result<String, String>);
impl Capture for Served {
    fn level(&self) -> f32 {
        0.4
    }
    fn elapsed(&self) -> Duration {
        Duration::from_secs(1)
    }
    fn is_full(&self) -> bool {
        false
    }
    fn is_alive(&mut self) -> bool {
        true
    }
    fn keeps_sound(&self) -> bool {
        false
    }
    fn stop(self: Box<Self>) -> Result<Vec<i16>, String> {
        Err("The sound stays in the core: this screen is given words, not a recording.".into())
    }
    fn stop_words(self: Box<Self>, _t: &dyn Fn(&[i16]) -> Result<String, String>) -> Result<String, String> {
        self.0
    }
    fn cancel(self: Box<Self>) {}
}

struct ServedRecs(Result<String, String>);
impl Recorders for ServedRecs {
    fn mics(&self) -> Vec<Mic> {
        Vec::new()
    }
    fn product(&self) -> String {
        String::new()
    }
    fn keeps_sound(&self) -> bool {
        false
    }
    fn start(&self, _c: &str, _m: usize) -> Result<Box<dyn Capture>, String> {
        Ok(Box::new(Served(self.0.clone())))
    }
}

const SENTENCE: &str = "The sound stays in the core";

#[test]
fn test_speech_to_text_shows_the_words_the_core_heard() {
    let r = stt_test(&ServedRecs(Ok("add milk and eggs".into())), "arecord", Duration::from_millis(1), &|_| unreachable!("the screen has no sound to transcribe"));
    assert_eq!(r.unwrap(), "Heard: \u{201C}add milk and eggs\u{201D}");
}

#[test]
fn test_speech_to_text_with_no_words_is_a_plain_line_not_the_served_sound_sentence() {
    let e = stt_test(&ServedRecs(Err(iyakki_shared::voicedesk::NO_SPEECH.into())), "arecord", Duration::from_millis(1), &|_| unreachable!()).unwrap_err();
    assert!(!e.contains(SENTENCE), "{e}");
    assert!(!e.is_empty());
}

#[test]
fn the_microphone_test_on_a_served_recorder_never_shows_the_served_sound_sentence() {
    let r = mic_test(&ServedRecs(Ok(String::new())), "arecord", Duration::from_millis(1));
    let line = match r {
        Ok(l) | Err(l) => l,
    };
    assert!(!line.contains(SENTENCE), "{line}");
}
