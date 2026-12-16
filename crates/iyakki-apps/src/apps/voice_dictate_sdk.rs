//! Dictate on the UI SDK, the shell's side (F-SDK-1051): the VOICE app's `DictatePort` over the same services the usual VOICE screen dictates with (`voice_port.rs`):
//! the person's Voice right, the recorders (the machine's microphone, or the browser's in a browser session), the speech-to-text engine of the voice desk and its consent
//! card, the pause detector, the "Correct my wording" corrector and the audit log. A recording starts only when the app asks; the sound is turned into text on a thread
//! of its own and the app takes the answers with `poll`. Nothing is written to disk.

use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;

use super::voice_types::{Fixer, VoicePort as Old};
use iyakki_ui_sdk::dictate::{Consent, DictateEvent, DictatePort, EndReason, Mic, MAX_RECORD_SECS};
use iyakki_voice_model::dictfix;
use iyakki_voice_model::voicedesk::{self as vd, Capture, PauseDetector, Recorders};

use super::voice_port::CxPort;
use super::AppCx;

type Heard = Result<String, String>;

pub struct CoreDictatePort {
    cx: AppCx,
    recorders: Arc<dyn Recorders>,
    mic: Option<String>,
    cap: Option<Box<dyn Capture>>,
    pause: Option<PauseDetector>,
    peak: f32,
    ended: Option<EndReason>,
    heard: Vec<Receiver<Heard>>,
    fixes: Vec<(usize, Receiver<dictfix::Fixed>)>,
    own: Vec<DictateEvent>,
    chunks: usize,
    earlier: String,
    /// The Assistant pane's port (F-SDK-7480): the person's own model proposes revisions of the transcript.
    assist: super::voice_assist_sdk::CoreAssistPort,
    /// The one microphone, held while a dictation records (F-SDK-7481: the recorder never runs together with it).
    lock: Option<super::voice_rec_sdk::MicLock>,
}

impl CoreDictatePort {
    pub fn new(cx: &AppCx) -> CoreDictatePort {
        let rig = CxPort(cx).rig();
        let saved = cx.voice_settings().mic;
        CoreDictatePort { cx: cx.clone(), recorders: rig.recorders, mic: Some(saved).filter(|m| !m.is_empty()), cap: None, pause: None, peak: 0.0, ended: None, heard: Vec::new(), fixes: Vec::new(), own: Vec::new(), chunks: 0, earlier: String::new(), assist: super::voice_assist_sdk::CoreAssistPort::new(cx), lock: None }
    }

    fn port(&self) -> CxPort<'_> {
        CxPort(&self.cx)
    }

    /// The recording is over: the sound is turned into text on a thread of its own.
    fn end(&mut self, why: EndReason, keep: bool) {
        let Some(cap) = self.cap.take() else { return };
        self.pause = None;
        // the microphone is let go for the recorder
        self.lock = None;
        if !keep {
            // Cancel recording, Back, a sign-out: the capture is TOLD (the core's one closes the microphone only then), not just dropped (KI-21201)
            cap.cancel();
            return;
        }
        // a capture whose sound stays in the core is turned into words by the core's own engine: this program needs none (and has no sound to give one)
        let engine = self.port().voicedesk().stt_engine();
        if engine.is_none() && cap.keeps_sound() {
            self.own.push(DictateEvent::Failed("No speech-to-text is set up.".into()));
            return;
        }
        let desk = self.port().voicedesk();
        let (tx, rx) = channel();
        crate::tab::spawn(move || {
            let r = cap.stop_words(&|pcm| match &engine {
                Some(e) => desk.transcribe(e, pcm),
                None => Err("No speech-to-text is set up.".to_string()),
            });
            let _ = tx.send(r);
        });
        self.heard.push(rx);
        self.ended = Some(why);
        self.own.push(DictateEvent::Ended(why));
    }

    fn start_fix(&mut self, n: usize, raw: &str) {
        if !self.cx.voice_settings().fix_wording {
            return;
        }
        let fixer: Fixer = self.port().dict_fixer();
        let mut ctx = dictfix::Context::new();
        ctx.earlier = self.earlier.clone();
        let raw = raw.to_string();
        let (tx, rx) = channel();
        crate::tab::spawn(move || {
            let _ = tx.send(fixer(&raw, &ctx));
        });
        self.fixes.push((n, rx));
    }
}

/// The microphones the app shows: the recorder's own, and when the program holds no recorder (the UI program: the core owns the microphone) the ones the core
/// lists. A list that is empty while the machine has a microphone made "Mic missing" on a Legion Pro 5.
fn mics_to_show(recorder: &[vd::Mic], host: &[vd::Mic]) -> Vec<vd::Mic> {
    if recorder.is_empty() { host.to_vec() } else { recorder.to_vec() }
}

/// What to tell the person when the recorder lists no microphone: when the core lists one, the truth (it is there, this screen cannot record from it), else
/// the usual words (`default`).
fn no_recorder_words(recorder: &[vd::Mic], host: &[vd::Mic], default: String) -> String {
    if !recorder.is_empty() || host.is_empty() {
        return default;
    }
    let names: Vec<&str> = host.iter().map(|m| m.label.as_str()).collect();
    format!("This computer has a microphone ({}) but this screen cannot record from it yet: the sound stays in the core and Dictate is not connected to it. Nothing was recorded.", names.join(", "))
}

impl Drop for CoreDictatePort {
    fn drop(&mut self) {
        // the app is closed: the microphone is let go, and the capture is told so (KI-21201)
        if let Some(cap) = self.cap.take() {
            cap.cancel();
        }
    }
}

impl DictatePort for CoreDictatePort {
    fn mics(&mut self) -> Vec<Mic> {
        let host = crate::hostdev::mics(self.cx.core.host());
        mics_to_show(&self.recorders.mics(), &host).into_iter().map(|m| Mic { id: m.id, name: m.label }).collect()
    }

    fn choose_mic(&mut self, id: Option<&str>) -> Result<(), String> {
        if let Some(i) = id {
            let host = crate::hostdev::mics(self.cx.core.host());
            if !mics_to_show(&self.recorders.mics(), &host).iter().any(|m| m.id == i) {
                return Err("That microphone is not connected.".into());
            }
        }
        self.port().set_voice_mic(id.unwrap_or(""))?;
        self.mic = id.map(str::to_string);
        Ok(())
    }

    fn ready(&mut self) -> Result<(), String> {
        let p = self.port();
        if !p.voice_allowed() {
            p.record("voice.refused", "dictate");
            return Err("Your account does not include Voice.".into());
        }
        let mics = self.recorders.mics();
        if mics.is_empty() {
            let host = crate::hostdev::mics(self.cx.core.host());
            return Err(no_recorder_words(&mics, &host, p.no_mic_text(&self.recorders.product(), p.t2_mic_hidden())));
        }
        if p.voicedesk().stt_engine().is_none() {
            return Err("No speech-to-text is set up. Install Whisper with Settings -> Models (Lemonade) or set one in Settings -> Voice.".into());
        }
        Ok(())
    }

    fn consent(&mut self) -> Option<Consent> {
        let p = self.port();
        if let Some(engine) = p.voicedesk().stt_engine() {
            if let Some((dest, text)) = p.voicedesk().consent_text(&engine, true) {
                return Some(Consent { server: dest.server, text });
            }
        }
        if p.voice_settings().fix_wording {
            if let dictfix::Target::NeedsConsent(_, server, text) = p.dict_target() {
                return Some(Consent { server, text });
            }
        }
        None
    }

    fn allow_server(&mut self, server: &str) -> Result<(), String> {
        let p = self.port();
        p.record("voice.remote_ok", server);
        p.allow_speech_server(server)
    }

    fn start(&mut self) -> Result<(), String> {
        self.ready()?;
        if self.cap.is_some() {
            return Err("It is already recording.".into());
        }
        let lock = super::voice_rec_sdk::MicLock::take(false)?;
        // the person pressed Dictate: that is the answer to the microphone card of a recorder that keeps one (the core's); a listener never calls this
        self.recorders.person_asked("dictation")?;
        let mics = self.recorders.mics();
        let saved = self.mic.clone().unwrap_or_default();
        let mic = vd::pick_mic(&mics, &saved);
        let v = self.cx.voice_settings();
        let cmd = self.port().record_cmd_for(&v.record_cmd, mic);
        match self.recorders.start(&cmd, MAX_RECORD_SECS as usize) {
            Ok(c) => {
                self.cap = Some(c);
                self.lock = Some(lock);
                self.pause = PauseDetector::from_auto(v.auto_stop, v.pause_ms);
                self.peak = 0.0;
                self.ended = None;
                self.port().record("voice.record", "");
                Ok(())
            }
            Err(e) => Err(format!("The microphone could not be opened: {e}")),
        }
    }

    fn stop(&mut self, keep: bool) {
        self.end(EndReason::Stop, keep);
    }

    fn recording(&mut self) -> bool {
        self.cap.is_some()
    }

    fn poll(&mut self) -> Vec<DictateEvent> {
        let mut out = std::mem::take(&mut self.own);
        // the microphone
        if let Some(c) = self.cap.as_mut() {
            let (alive, full, secs, level, ms) = (c.is_alive(), c.is_full(), c.elapsed().as_secs(), c.level(), c.elapsed().as_millis() as u64);
            self.peak = level.max(self.peak * 0.97);
            out.push(DictateEvent::Level { level, peak: self.peak, secs: secs as u32 });
            let paused = alive && self.pause.as_mut().is_some_and(|p| p.tick(level, ms));
            if paused {
                self.end(EndReason::Pause, true);
            } else if !alive {
                // the program ended by itself (no device, busy): what it said is the error, anything it did capture is used
                self.end(EndReason::Stop, true);
            } else if full || secs >= u64::from(MAX_RECORD_SECS) {
                self.end(EndReason::Limit, true);
            }
            out.append(&mut self.own);
        }
        // the speech that was turned into text
        let mut i = 0;
        while i < self.heard.len() {
            match self.heard[i].try_recv() {
                Ok(Ok(raw)) => {
                    self.heard.remove(i);
                    self.chunks += 1;
                    let n = self.chunks;
                    out.push(DictateEvent::Text { n, text: raw.clone() });
                    self.start_fix(n, &raw);
                    self.earlier.push_str(&raw);
                    self.earlier.push(' ');
                }
                Ok(Err(e)) => {
                    self.heard.remove(i);
                    out.push(if vd::is_no_words(&e) { DictateEvent::NoWords } else { DictateEvent::Failed(e) });
                }
                Err(TryRecvError::Empty) => i += 1,
                Err(TryRecvError::Disconnected) => {
                    self.heard.remove(i);
                    out.push(DictateEvent::Failed("The speech engine stopped without an answer.".into()));
                }
            }
        }
        // the corrections
        let mut i = 0;
        while i < self.fixes.len() {
            let n = self.fixes[i].0;
            match self.fixes[i].1.try_recv() {
                Ok(f) => {
                    self.fixes.remove(i);
                    match f.kept_because {
                        Some(why) => out.push(DictateEvent::FixFailed { n, why }),
                        None if f.needs_consent.is_some() => out.push(DictateEvent::FixFailed { n, why: "the assistant is on another machine you have not agreed to yet".into() }),
                        None => out.push(DictateEvent::Fixed { n, text: f.text }),
                    }
                }
                Err(TryRecvError::Empty) => i += 1,
                Err(TryRecvError::Disconnected) => {
                    self.fixes.remove(i);
                    out.push(DictateEvent::FixFailed { n, why: "the corrector stopped without an answer".into() });
                }
            }
        }
        out
    }

    fn keep_listening(&mut self) -> bool {
        self.cx.voice_settings().keep_listening
    }

    fn set_keep_listening(&mut self, on: bool) -> Result<(), String> {
        self.port().update_voice(&mut |v| v.keep_listening = on)
    }

    fn fix_wording(&mut self) -> bool {
        self.cx.voice_settings().fix_wording
    }

    fn set_fix_wording(&mut self, on: bool) -> Result<(), String> {
        self.port().dict_set_enabled(on)
    }

    fn copy_text(&mut self, text: &str) {
        crate::ui::clipboard::copy(text);
    }

    fn assist(&mut self) -> Option<&mut dyn iyakki_ui_sdk::assist::AssistPort> {
        Some(&mut self.assist)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::tests::cx_with_admin_store;
    use iyakki_voice_model::voicedesk::Capture;

    /// Owner bug 2026-12-04 (Lenovo Legion Pro 5, "Mic missing"): the Sound page listed the ALC287 microphone (the core's host facts) while Dictate said
    /// "No microphone was found" (the screen program holds no recorder: raw sound never crosses the socket). The words must say what is true.
    #[test]
    fn a_microphone_the_core_lists_but_the_screen_cannot_record_from_is_said_so_not_called_missing() {
        let host = vec![vd::Mic { id: "plughw:1,0".into(), label: "ALC287 Analog".into(), usb: false }];
        let none: Vec<vd::Mic> = Vec::new();
        let said = no_recorder_words(&none, &host, "the default words".into());
        assert!(said.contains("ALC287 Analog") && said.contains("this screen") && !said.contains("No microphone was found"), "{said}");
        // nothing listed anywhere: the usual words stand
        assert_eq!(no_recorder_words(&none, &none, "the default words".into()), "the default words");
        // a recorder that does list microphones is never second-guessed
        assert_eq!(no_recorder_words(&host, &host, "the default words".into()), "the default words");
        // the list the app shows is the recorder's, else the core's
        assert_eq!(mics_to_show(&none, &host).len(), 1);
        assert_eq!(mics_to_show(&host, &none).len(), 1);
        assert!(mics_to_show(&none, &none).is_empty());
    }

    /// A recording the core made: the screen has no sound, only a meter and, at the end, the words (KI-3990).
    struct InCore(&'static str);
    impl Capture for InCore {
        fn level(&self) -> f32 {
            0.4
        }
        fn elapsed(&self) -> std::time::Duration {
            std::time::Duration::from_secs(1)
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
            Err("the sound stays in the core".into())
        }
        fn stop_words(self: Box<Self>, _t: &dyn Fn(&[i16]) -> Result<String, String>) -> Result<String, String> {
            Ok(self.0.to_string())
        }
    }

    /// Polls until the port gives words, a failure or "no words", or until `budget` of wall-clock time has passed (a test of "nothing arrives" gives a short one).
    fn wait_events_for(p: &mut CoreDictatePort, budget: std::time::Duration) -> Vec<DictateEvent> {
        let mut all = Vec::new();
        let began = std::time::Instant::now();
        while began.elapsed() < budget {
            all.append(&mut p.poll());
            if all.iter().any(|e| matches!(e, DictateEvent::Text { .. } | DictateEvent::Failed(_) | DictateEvent::NoWords)) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        all
    }

    fn wait_events(p: &mut CoreDictatePort) -> Vec<DictateEvent> {
        wait_events_for(p, iyakki_testkit::BUDGET)
    }

    #[test]
    fn what_the_core_heard_arrives_as_words_without_the_screen_having_a_sound_or_an_engine() {
        let cx = cx_with_admin_store("dictate-sdk-incore");
        let mut p = CoreDictatePort::new(&cx);
        p.cap = Some(Box::new(InCore("buy milk and eggs")));
        assert!(p.recording());
        let live = p.poll();
        assert!(live.iter().any(|e| matches!(e, DictateEvent::Level { level, .. } if *level > 0.3)), "the meter shows what the core's microphone heard: {live:?}");
        p.stop(true);
        assert!(!p.recording(), "the microphone is let go at once");
        let ev = wait_events(&mut p);
        assert!(ev.iter().any(|e| matches!(e, DictateEvent::Text { text, .. } if text == "buy milk and eggs")), "{ev:?}");
    }

    /// A capture like the core's, seen from the screen (KI-21201): its microphone is let go only when the core is TOLD (cancel or words); a plain drop tells it nothing.
    struct Told(Arc<std::sync::atomic::AtomicUsize>);
    impl Capture for Told {
        fn level(&self) -> f32 {
            0.4
        }
        fn elapsed(&self) -> std::time::Duration {
            std::time::Duration::from_secs(1)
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
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Err("the sound stays in the core".into())
        }
        fn stop_words(self: Box<Self>, _t: &dyn Fn(&[i16]) -> Result<String, String>) -> Result<String, String> {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok("words".into())
        }
        fn cancel(self: Box<Self>) {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }

    fn told_count(n: &Arc<std::sync::atomic::AtomicUsize>) -> usize {
        n.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// KI-21201: Cancel recording (and Back, which cancels) must TELL the capture; a plain drop left `arecord` running for 80 s.
    #[test]
    fn a_cancelled_dictation_tells_the_capture_to_let_the_microphone_go() {
        let cx = cx_with_admin_store("dictate-sdk-ki21201-cancel");
        let mut p = CoreDictatePort::new(&cx);
        let told = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        p.cap = Some(Box::new(Told(told.clone())));
        p.stop(false);
        assert!(!p.recording());
        assert_eq!(told_count(&told), 1, "the capture was told to let go");
    }

    /// KI-21201: the app is closed, the person signs out or the screen goes while a recording runs: the port is dropped and the microphone must be let go.
    #[test]
    fn a_port_dropped_while_recording_tells_the_capture_to_let_the_microphone_go() {
        let cx = cx_with_admin_store("dictate-sdk-ki21201-drop");
        let told = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        {
            let mut p = CoreDictatePort::new(&cx);
            p.cap = Some(Box::new(Told(told.clone())));
            assert_eq!(told_count(&told), 0, "still recording");
        }
        assert_eq!(told_count(&told), 1, "the dropped port let the microphone go");
    }

    #[test]
    fn a_dictation_that_is_stopped_with_keep_off_keeps_nothing() {
        let cx = cx_with_admin_store("dictate-sdk-incore-drop");
        let mut p = CoreDictatePort::new(&cx);
        p.cap = Some(Box::new(InCore("secret")));
        p.stop(false);
        assert!(!p.recording());
        let ev = wait_events_for(&mut p, std::time::Duration::from_secs(2));
        assert!(!ev.iter().any(|e| matches!(e, DictateEvent::Text { .. })), "nothing was turned into words: {ev:?}");
    }

    #[test]
    fn the_port_judges_the_voice_right_lists_microphones_and_starts_nothing_by_itself() {
        let cx = cx_with_admin_store("dictate-sdk-port");
        let mut p = CoreDictatePort::new(&cx);
        assert!(!p.recording(), "nothing records until the app asks");
        assert!(p.poll().is_empty());
        // an unknown microphone is refused in words
        assert!(p.choose_mic(Some("no-such-mic")).is_err());
        // a test machine has no speech-to-text set up or no microphone: the refusal is a sentence, never a panic, and nothing records
        if let Err(e) = p.start() {
            assert!(!e.is_empty());
            assert!(!p.recording());
        } else {
            p.stop(false);
            assert!(!p.recording());
        }
        // stopping with nothing recording is harmless
        p.stop(true);
        assert!(p.poll().is_empty());
    }

    #[test]
    fn the_dictate_port_has_the_assistant_so_the_pane_shows_on_a_device() {
        // F-SDK-7480: before the wiring `assist()` was `None` and the Assistant pane stayed hidden
        let cx = cx_with_admin_store("dictate-sdk-assist");
        let mut p = CoreDictatePort::new(&cx);
        let a = p.assist().expect("the shell port offers the assistant");
        assert!(a.languages().iter().any(|l| l == "English"), "the language list comes from the voice desk");
    }

    #[test]
    fn the_settings_switches_are_the_voice_settings_the_usual_screen_reads() {
        let cx = cx_with_admin_store("dictate-sdk-settings");
        let mut p = CoreDictatePort::new(&cx);
        let before = p.keep_listening();
        p.set_keep_listening(!before).expect("the setting is saved");
        assert_eq!(p.keep_listening(), !before);
        assert_eq!(cx.voice_settings().keep_listening, !before, "the usual screen reads the same setting");
        p.set_keep_listening(before).unwrap();
    }
}
