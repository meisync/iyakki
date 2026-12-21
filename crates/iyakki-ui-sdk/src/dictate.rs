//! The DICTATE port: what the VOICE app needs to listen to a microphone and turn what was said into text (F-SDK-1051): choose the microphone, start and stop, the
//! level of the sound, the five minute limit, keep listening after a pause, and "Correct my wording" (the person's own model tidies each chunk in the background). The
//! app never opens a sound device, never starts a speech engine and never talks to a server (the core rule): the port is the core's. Recording starts only when the person
//! asks (a button, or a chat tool that asks first), never by itself, and a card asks first when the speech or the corrected wording would go to a machine the person has
//! not agreed to yet ([`crate::voice::Consent`]).
//!
//! Everything is asked and answered without waiting: [`DictatePort::poll`] on the heartbeat returns the level of the sound, why the recording ended and the text
//! (and its correction when it comes). [`MemDictate`] is the in-memory port for tests and the preview: a made-up microphone, a scripted speech engine, a clock the test
//! moves, a corrector that fails on request, and a record of every ask. Clones share one state.

use std::cell::RefCell;
use std::rc::Rc;

pub use crate::voice::Consent;

/// A recording is ended by the port after this many seconds (five minutes), whatever is being said.
pub const MAX_RECORD_SECS: u32 = 300;
/// With Keep listening, this many recordings in a row with no words end it (a noisy room must not loop for ever).
pub const EMPTY_LIMIT: u32 = 5;
/// The most characters of a transcript the app keeps.
pub const MAX_TRANSCRIPT: usize = 20_000;
/// The words shown when the recording is stopped for hearing noise only.
pub const NOISE_STOP: &str = "Stopped listening: I kept hearing noise but no words. Check the microphone level or press Record to start again";

/// A microphone the person may choose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mic {
    pub id: String,
    pub name: String,
}

/// Why a recording ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndReason {
    /// The person pressed Stop.
    Stop,
    /// The speaker paused (the person chose to end on a pause).
    Pause,
    /// The five minute limit.
    Limit,
    /// Only noise was heard for a long time.
    Noise,
}

/// What finished since the last poll, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum DictateEvent {
    /// The sound now: the level and the recent peak (0 to 1) and the seconds recorded.
    Level { level: f32, peak: f32, secs: u32 },
    /// The recording ended and the sound is being turned into text.
    Ended(EndReason),
    /// The words as heard; `n` numbers the chunk (the correction of this chunk arrives as `Fixed` with the same number).
    Text { n: usize, text: String },
    /// The recording had no words in it.
    NoWords,
    /// The speech engine failed: the sentence to show.
    Failed(String),
    /// The corrected wording of chunk `n`.
    Fixed { n: usize, text: String },
    /// The corrector could not be used for chunk `n` (the words as heard stay): the sentence to show.
    FixFailed { n: usize, why: String },
    /// Seamless dictation: chunk `n` is with the speech engine now (the recording goes on); its words are provisional until `Text` comes.
    Working { n: usize },
    /// Seamless dictation: this many chunks wait for the speech engine ("catching up"); 0 says it caught up.
    Behind { queued: usize },
    /// Seamless dictation: the engine could not read chunk `n` (marked `[not understood]`); the recording goes on.
    NotUnderstood { n: usize, why: String },
    /// A seamless recording ended and every chunk has been answered (nothing more will come from it).
    Settled,
}

/// The mark written in the transcript for a chunk the engine could not read.
pub const NOT_UNDERSTOOD: &str = "[not understood]";
/// The pause that ends a chunk unless the person chose another, milliseconds (Fast 400, Normal 600, Patient 1000).
pub const DEFAULT_CHUNK_PAUSE_MS: u32 = 600;
/// The choices of the pause, in milliseconds, with their names.
pub const PAUSE_CHOICES: [(&str, u32); 3] = [("Fast", 400), ("Normal", 600), ("Patient", 1000)];

/// What the VOICE app asks of the rest of the system for dictation. The port knows who is signed in; every refusal is a sentence.
pub trait DictatePort {
    /// The microphones that can be used now.
    fn mics(&mut self) -> Vec<Mic>;
    /// Use this microphone (`None`: the first one found).
    fn choose_mic(&mut self, id: Option<&str>) -> Result<(), String>;
    /// Dictation can start: a microphone, a speech-to-text engine and the Voice right (`Err` is the sentence that says what to do).
    fn ready(&mut self) -> Result<(), String>;
    /// The card to show before recording, when the speech (or the corrected wording) would go to a machine the person has not agreed to yet.
    fn consent(&mut self) -> Option<Consent>;
    /// The person said yes to sending speech or text to this machine.
    fn allow_server(&mut self, server: &str) -> Result<(), String>;
    /// Start recording: the person's own act. Another recording (the recorder) may hold the microphone: refused in words.
    fn start(&mut self) -> Result<(), String>;
    /// Stop recording: `keep` turns what was said into text, else it is thrown away and nothing is kept.
    fn stop(&mut self, keep: bool);
    /// Is the microphone being recorded now?
    fn recording(&mut self) -> bool;
    /// What finished since the last call.
    fn poll(&mut self) -> Vec<DictateEvent>;
    /// Listen again at once after a pause (the person's setting).
    fn keep_listening(&mut self) -> bool;
    fn set_keep_listening(&mut self, on: bool) -> Result<(), String>;
    /// Correct my wording: each chunk is tidied by the person's own model in the background; the words as heard are always kept.
    fn fix_wording(&mut self) -> bool;
    fn set_fix_wording(&mut self, on: bool) -> Result<(), String>;
    /// How long a pause of quiet ends a chunk that is turned into words while the microphone stays on, milliseconds (Fast 400, Normal 600, Patient 1000).
    fn pause_ms(&mut self) -> u32 {
        DEFAULT_CHUNK_PAUSE_MS
    }
    fn set_pause_ms(&mut self, _ms: u32) -> Result<(), String> {
        Err("The pause cannot be changed on this computer.".into())
    }
    /// Put a text in the person's copy slot.
    fn copy_text(&mut self, text: &str);
    /// The model that corrects the wording and answers the Assistant pane, as the core names it (`provider/model`); the default is the chat model of Settings
    /// (`None`). When `model_supported` is false this host cannot say or change it, and the page shows no model line and no model button.
    fn model_supported(&mut self) -> bool {
        false
    }
    /// The model set for this page (None: the chat model of Settings).
    fn model_id(&mut self) -> Option<String> {
        None
    }
    /// The models the picker offers (the core's list, with the zone labels of `model_zone`).
    fn model_choices(&mut self) -> Vec<crate::assistant::Choice> {
        Vec::new()
    }
    /// Where a model runs, for the picker's locality chips (this computer, the network, the internet).
    fn model_zone(&mut self, _id: &str) -> Option<crate::modelpickercfg::Zone> {
        None
    }
    /// Remember the person's choice for this page (`None`: back to the chat model). The consent card for a model on another machine is the Assistant port's, unchanged.
    fn set_model(&mut self, _id: Option<&str>) -> Result<(), String> {
        Err("This host cannot change the model of this page.".into())
    }
    /// The Assistant pane's port (F-SDK-3607): the person's own model proposes revisions. `None`: this host has none and the pane is not shown.
    fn assist(&mut self) -> Option<&mut dyn crate::assist::AssistPort> {
        None
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// the in-memory port
// ---------------------------------------------------------------------------------------------------------------------

struct Mem {
    mics: Vec<Mic>,
    chosen: Option<String>,
    stt: bool,
    allowed: bool,
    consent: Option<Consent>,
    agreed: Vec<String>,
    recording: bool,
    secs: u32,
    level: f32,
    peak: f32,
    queue: Vec<DictateEvent>,
    will_say: Vec<String>,
    chunks: usize,
    keep: bool,
    fix: bool,
    fix_fails: Option<String>,
    stt_fails: Option<String>,
    asked: Vec<String>,
    copied: Vec<String>,
    held_by_recorder: bool,
    noise_only: bool,
    pause_ms: u32,
    streamed: bool,
    assist: Option<crate::assist::MemAssist>,
    model_ok: bool,
    model: Option<String>,
    models: Vec<(String, String)>,
}

/// The in-memory port.
#[derive(Clone)]
pub struct MemDictate(Rc<RefCell<Mem>>, Option<crate::assist::MemAssist>);

impl Default for MemDictate {
    fn default() -> Self {
        MemDictate::new()
    }
}

impl MemDictate {
    /// Two microphones, a speech engine on this machine, the Voice right, keep listening and correct wording off.
    pub fn new() -> MemDictate {
        MemDictate(Rc::new(RefCell::new(Mem {
            mics: vec![Mic { id: "hw:0".into(), name: "Built-in microphone".into() }, Mic { id: "hw:1".into(), name: "USB headset".into() }],
            chosen: None,
            stt: true,
            allowed: true,
            consent: None,
            agreed: Vec::new(),
            recording: false,
            secs: 0,
            level: 0.0,
            peak: 0.0,
            queue: Vec::new(),
            will_say: vec!["hello world this is a test".into()],
            chunks: 0,
            keep: false,
            fix: false,
            fix_fails: None,
            stt_fails: None,
            asked: Vec::new(),
            copied: Vec::new(),
            held_by_recorder: false,
            noise_only: false,
            pause_ms: DEFAULT_CHUNK_PAUSE_MS,
            streamed: false,
            assist: None,
            model_ok: false,
            model: None,
            models: Vec::new(),
        })), None)
    }

    /// The same port with a model setting: the one now set (None: the chat model) and the models offered as (id, label).
    pub fn with_models(self, current: Option<&str>, models: &[(&str, &str)]) -> MemDictate {
        {
            let mut m = self.0.borrow_mut();
            m.model_ok = true;
            m.model = current.map(str::to_string);
            m.models = models.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        }
        self
    }

    /// The model set now.
    pub fn model_id(&self) -> Option<String> {
        self.0.borrow().model.clone()
    }

    /// The same port with the Assistant pane over this in-memory model.
    pub fn with_assist(self, a: crate::assist::MemAssist) -> MemDictate {
        self.0.borrow_mut().assist = Some(a);
        self
    }

    pub fn no_mic() -> MemDictate {
        let m = MemDictate::new();
        m.0.borrow_mut().mics.clear();
        m
    }

    pub fn no_engine() -> MemDictate {
        let m = MemDictate::new();
        m.0.borrow_mut().stt = false;
        m
    }

    /// The person's rights do not include Voice.
    pub fn forbidden() -> MemDictate {
        let m = MemDictate::new();
        m.0.borrow_mut().allowed = false;
        m
    }

    /// The speech goes to this machine, which the person has not agreed to yet.
    pub fn needs_consent(server: &str) -> MemDictate {
        let m = MemDictate::new();
        m.0.borrow_mut().consent = Some(Consent { server: server.into(), text: format!("Your speech will be sent to {server} to be turned into text.") });
        m
    }

    /// The recorder holds the microphone.
    pub fn hold_by_recorder(&self, on: bool) {
        self.0.borrow_mut().held_by_recorder = on;
    }

    /// What the next recordings will contain, one text per recording (the last one repeats).
    pub fn will_say(&self, texts: &[&str]) {
        self.0.borrow_mut().will_say = texts.iter().map(|t| t.to_string()).collect();
    }

    /// The sound level the next polls report (0 to 1).
    pub fn hear(&self, level: f32) {
        self.0.borrow_mut().level = level;
    }

    /// Seconds pass while recording: at five minutes the port ends the recording by itself.
    pub fn elapse(&self, secs: u32) {
        let mut m = self.0.borrow_mut();
        if m.recording {
            m.secs += secs;
        }
    }

    /// The speaker paused: the recording ends (as the person chose).
    pub fn pause_now(&self) {
        self.end(EndReason::Pause);
    }

    /// Only noise is heard: the recording ends with the noise sentence.
    pub fn noise_now(&self) {
        self.0.borrow_mut().noise_only = true;
        self.end(EndReason::Noise);
    }

    /// Seamless dictation: a phrase is turned into words while the recording goes on (the port stays recording).
    pub fn phrase(&self, text: &str) {
        let mut m = self.0.borrow_mut();
        m.streamed = true;
        m.chunks += 1;
        let n = m.chunks;
        m.queue.push(DictateEvent::Working { n });
        m.queue.push(DictateEvent::Text { n, text: text.into() });
    }

    /// Seamless dictation: chunk is with the engine and has not come back yet (the newest chunk is provisional).
    pub fn working(&self) {
        let mut m = self.0.borrow_mut();
        let n = m.chunks + 1;
        m.queue.push(DictateEvent::Working { n });
    }

    /// The corrected wording of chunk `n` comes now (the recording goes on).
    pub fn fixed_later(&self, n: usize, text: &str) {
        self.0.borrow_mut().queue.push(DictateEvent::Fixed { n, text: text.into() });
    }

    /// Seamless dictation: the engine falls behind.
    pub fn behind(&self, queued: usize) {
        self.0.borrow_mut().queue.push(DictateEvent::Behind { queued });
    }

    /// Seamless dictation: a chunk could not be read.
    pub fn unreadable(&self, why: &str) {
        let mut m = self.0.borrow_mut();
        m.chunks += 1;
        let n = m.chunks;
        m.queue.push(DictateEvent::NotUnderstood { n, why: why.into() });
    }

    /// The next corrections fail with this sentence.
    pub fn fix_fails(&self, why: &str) {
        self.0.borrow_mut().fix_fails = Some(why.into());
    }

    /// The next speech to text fails with this sentence (a provider's answer).
    pub fn stt_fails(&self, why: &str) {
        self.0.borrow_mut().stt_fails = Some(why.into());
    }

    pub fn asked(&self) -> Vec<String> {
        self.0.borrow().asked.clone()
    }

    pub fn copied(&self) -> Vec<String> {
        self.0.borrow().copied.clone()
    }

    pub fn chosen(&self) -> Option<String> {
        self.0.borrow().chosen.clone()
    }

    fn end(&self, why: EndReason) {
        let mut m = self.0.borrow_mut();
        if !m.recording {
            return;
        }
        m.recording = false;
        m.asked.push(format!("ended {why:?}"));
        m.queue.push(DictateEvent::Ended(why));
        MemDictate::transcribe(&mut m);
    }

    fn transcribe(m: &mut Mem) {
        if std::mem::take(&mut m.streamed) {
            // seamless: every phrase already came while recording; nothing is left to turn into words
            m.queue.push(DictateEvent::Settled);
            return;
        }
        if let Some(why) = m.stt_fails.take() {
            m.queue.push(DictateEvent::Failed(why));
            return;
        }
        if m.noise_only {
            m.noise_only = false;
            m.queue.push(DictateEvent::NoWords);
            return;
        }
        let i = m.chunks.min(m.will_say.len().saturating_sub(1));
        let text = m.will_say.get(i).cloned().unwrap_or_default();
        if text.trim().is_empty() {
            m.queue.push(DictateEvent::NoWords);
            return;
        }
        m.chunks += 1;
        let n = m.chunks;
        m.queue.push(DictateEvent::Text { n, text: text.clone() });
        if m.fix {
            match m.fix_fails.take() {
                Some(why) => m.queue.push(DictateEvent::FixFailed { n, why }),
                None => {
                    // a made-up correction: a capital letter and a full stop
                    let mut c = text.trim().to_string();
                    if let Some(f) = c.get(..1) {
                        c = format!("{}{}", f.to_uppercase(), &c[1..]);
                    }
                    if !c.ends_with('.') {
                        c.push('.');
                    }
                    m.queue.push(DictateEvent::Fixed { n, text: c });
                }
            }
        }
    }
}

impl DictatePort for MemDictate {
    fn mics(&mut self) -> Vec<Mic> {
        self.0.borrow().mics.clone()
    }

    fn choose_mic(&mut self, id: Option<&str>) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        m.asked.push(format!("mic {}", id.unwrap_or("auto")));
        if let Some(i) = id {
            if !m.mics.iter().any(|x| x.id == i) {
                return Err("That microphone is not connected.".into());
            }
        }
        m.chosen = id.map(str::to_string);
        Ok(())
    }

    fn ready(&mut self) -> Result<(), String> {
        let m = self.0.borrow();
        if !m.allowed {
            return Err("Your account does not include Voice.".into());
        }
        if m.mics.is_empty() {
            return Err("No microphone was found. Connect one, then press Record again.".into());
        }
        if !m.stt {
            return Err("No speech-to-text is set up. Install Whisper with Settings -> Models or set one in Settings -> Voice.".into());
        }
        Ok(())
    }

    fn consent(&mut self) -> Option<Consent> {
        let m = self.0.borrow();
        m.consent.clone().filter(|c| !m.agreed.contains(&c.server))
    }

    fn allow_server(&mut self, server: &str) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        m.asked.push(format!("allow {server}"));
        m.agreed.push(server.to_string());
        Ok(())
    }

    fn start(&mut self) -> Result<(), String> {
        self.ready()?;
        let mut m = self.0.borrow_mut();
        m.asked.push("start".into());
        if m.held_by_recorder {
            return Err("The recorder is using the microphone. Stop it first.".into());
        }
        if m.recording {
            return Err("It is already recording.".into());
        }
        m.recording = true;
        m.secs = 0;
        m.peak = 0.0;
        Ok(())
    }

    fn stop(&mut self, keep: bool) {
        let mut m = self.0.borrow_mut();
        m.asked.push(format!("stop keep={keep}"));
        if !m.recording {
            return;
        }
        m.recording = false;
        if keep {
            m.queue.push(DictateEvent::Ended(EndReason::Stop));
            MemDictate::transcribe(&mut m);
        }
    }

    fn recording(&mut self) -> bool {
        self.0.borrow().recording
    }

    fn poll(&mut self) -> Vec<DictateEvent> {
        if self.0.borrow().recording && self.0.borrow().secs >= MAX_RECORD_SECS {
            self.end(EndReason::Limit);
        }
        let mut m = self.0.borrow_mut();
        let mut out = Vec::new();
        if m.recording {
            m.peak = m.peak.max(m.level);
            out.push(DictateEvent::Level { level: m.level, peak: m.peak, secs: m.secs });
        }
        out.append(&mut m.queue);
        out
    }

    fn keep_listening(&mut self) -> bool {
        self.0.borrow().keep
    }

    fn set_keep_listening(&mut self, on: bool) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        m.asked.push(format!("keep {on}"));
        m.keep = on;
        Ok(())
    }

    fn fix_wording(&mut self) -> bool {
        self.0.borrow().fix
    }

    fn set_fix_wording(&mut self, on: bool) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        m.asked.push(format!("fix {on}"));
        m.fix = on;
        Ok(())
    }

    fn pause_ms(&mut self) -> u32 {
        self.0.borrow().pause_ms
    }

    fn set_pause_ms(&mut self, ms: u32) -> Result<(), String> {
        if !(300..=3000).contains(&ms) {
            return Err("The pause must be between 0.3 and 3 seconds.".into());
        }
        let mut m = self.0.borrow_mut();
        m.asked.push(format!("pause {ms}"));
        m.pause_ms = ms;
        Ok(())
    }

    fn model_supported(&mut self) -> bool {
        self.0.borrow().model_ok
    }
    fn model_id(&mut self) -> Option<String> {
        self.0.borrow().model.clone()
    }
    fn model_choices(&mut self) -> Vec<crate::assistant::Choice> {
        self.0.borrow().models.iter().map(|(i, l)| crate::assistant::Choice::new(i, l)).collect()
    }
    fn set_model(&mut self, id: Option<&str>) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        if let Some(i) = id {
            if !m.models.iter().any(|(x, _)| x == i) {
                return Err(format!("There is no model {i} in the list."));
            }
        }
        m.asked.push(format!("model {}", id.unwrap_or("chat")));
        m.model = id.map(str::to_string);
        Ok(())
    }

    fn copy_text(&mut self, text: &str) {
        self.0.borrow_mut().copied.push(text.to_string());
    }

    fn assist(&mut self) -> Option<&mut dyn crate::assist::AssistPort> {
        // the in-memory model is a handle on shared state: a second handle is kept inside the port so a reference can be returned
        if self.1.is_none() {
            self.1 = self.0.borrow().assist.clone();
        }
        self.1.as_mut().map(|a| a as &mut dyn crate::assist::AssistPort)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_reports_the_level_and_ends_on_stop_with_the_text() {
        let mut p = MemDictate::new();
        p.start().unwrap();
        p.hear(0.6);
        let ev = p.poll();
        assert_eq!(ev, vec![DictateEvent::Level { level: 0.6, peak: 0.6, secs: 0 }]);
        p.hear(0.2);
        assert!(matches!(p.poll()[0], DictateEvent::Level { level, peak, .. } if (level - 0.2).abs() < 1e-6 && (peak - 0.6).abs() < 1e-6), "the peak stays");
        p.stop(true);
        let ev = p.poll();
        assert_eq!(ev[0], DictateEvent::Ended(EndReason::Stop));
        assert!(matches!(&ev[1], DictateEvent::Text { n: 1, text } if text.starts_with("hello")));
        assert!(!p.recording());
    }

    #[test]
    fn five_minutes_end_the_recording_by_itself() {
        let mut p = MemDictate::new();
        p.start().unwrap();
        p.elapse(299);
        assert!(p.recording() && matches!(p.poll()[0], DictateEvent::Level { secs: 299, .. }));
        p.elapse(1);
        let ev = p.poll();
        assert_eq!(ev[0], DictateEvent::Ended(EndReason::Limit));
        assert!(!p.recording());
    }

    #[test]
    fn stop_without_keeping_throws_the_sound_away() {
        let mut p = MemDictate::new();
        p.start().unwrap();
        p.stop(false);
        assert!(p.poll().is_empty() && !p.recording());
    }

    #[test]
    fn it_refuses_in_words_when_nothing_can_record() {
        assert!(MemDictate::no_mic().start().unwrap_err().contains("No microphone"));
        assert!(MemDictate::no_engine().start().unwrap_err().contains("No speech-to-text"));
        assert!(MemDictate::forbidden().start().unwrap_err().contains("Voice"));
        let mut p = MemDictate::new();
        p.hold_by_recorder(true);
        assert!(p.start().unwrap_err().contains("recorder"));
        p.hold_by_recorder(false);
        p.start().unwrap();
        assert!(p.start().unwrap_err().contains("already"));
    }

    #[test]
    fn a_remote_engine_asks_first_and_the_answer_is_kept() {
        let mut p = MemDictate::needs_consent("stt.example");
        assert_eq!(p.consent().unwrap().server, "stt.example");
        p.allow_server("stt.example").unwrap();
        assert!(p.consent().is_none());
    }

    #[test]
    fn correct_wording_sends_the_fixed_chunk_after_the_heard_one_and_a_failure_keeps_the_heard_words() {
        let mut p = MemDictate::new();
        p.set_fix_wording(true).unwrap();
        p.start().unwrap();
        p.stop(true);
        let ev = p.poll();
        assert!(matches!(&ev[2], DictateEvent::Fixed { n: 1, text } if text == "Hello world this is a test."), "{ev:?}");
        p.fix_fails("The model did not answer.");
        p.start().unwrap();
        p.stop(true);
        let ev = p.poll();
        assert!(matches!(&ev[2], DictateEvent::FixFailed { n: 2, why } if why.contains("did not answer")), "{ev:?}");
    }

    #[test]
    fn a_microphone_is_chosen_by_id_and_an_unknown_one_is_refused() {
        let mut p = MemDictate::new();
        assert_eq!(p.mics().len(), 2);
        p.choose_mic(Some("hw:1")).unwrap();
        assert_eq!(p.chosen().as_deref(), Some("hw:1"));
        assert!(p.choose_mic(Some("hw:9")).is_err());
        p.choose_mic(None).unwrap();
        assert!(p.chosen().is_none());
    }

    #[test]
    fn noise_ends_with_no_words_and_an_empty_speech_is_no_words() {
        let mut p = MemDictate::new();
        p.start().unwrap();
        p.noise_now();
        let ev = p.poll();
        assert_eq!(ev, vec![DictateEvent::Ended(EndReason::Noise), DictateEvent::NoWords]);
        p.will_say(&["  "]);
        p.start().unwrap();
        p.stop(true);
        assert_eq!(p.poll(), vec![DictateEvent::Ended(EndReason::Stop), DictateEvent::NoWords]);
    }

    #[test]
    fn the_pause_that_ends_a_chunk_is_0_6_seconds_with_three_choices_and_bounds() {
        let mut p = MemDictate::new();
        assert_eq!(p.pause_ms(), 600);
        assert_eq!(PAUSE_CHOICES, [("Fast", 400), ("Normal", 600), ("Patient", 1000)]);
        p.set_pause_ms(400).unwrap();
        assert_eq!(p.pause_ms(), 400);
        assert!(p.set_pause_ms(50).is_err() && p.set_pause_ms(9000).is_err());
        assert_eq!(p.pause_ms(), 400, "a refused pause changes nothing");
    }

    #[test]
    fn phrases_arrive_while_the_recording_stays_on() {
        let mut p = MemDictate::new();
        p.start().unwrap();
        p.phrase("buy milk");
        p.working();
        p.behind(3);
        let ev = p.poll();
        assert!(p.recording(), "no stop between phrases");
        assert!(ev.contains(&DictateEvent::Text { n: 1, text: "buy milk".into() }) && ev.contains(&DictateEvent::Working { n: 2 }) && ev.contains(&DictateEvent::Behind { queued: 3 }), "{ev:?}");
        p.unreadable("The speech server did not answer.");
        assert!(matches!(p.poll().last(), Some(DictateEvent::NotUnderstood { n: 2, .. })));
    }
}
