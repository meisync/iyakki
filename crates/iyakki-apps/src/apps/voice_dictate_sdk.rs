//! Dictate on the UI SDK, the shell's side (F-SDK-1051): the VOICE app's `DictatePort` over the same services the usual VOICE screen dictates with (`voice_port.rs`):
//! the person's Voice right, the recorders (the machine's microphone, or the browser's in a browser session), the speech-to-text engine of the voice desk and its consent
//! card, the pause detector, the "Correct my wording" corrector and the audit log. A recording starts only when the app asks; the sound is turned into text on a thread
//! of its own and the app takes the answers with `poll`. Nothing is written to disk.

use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;

use super::voice_types::{Fixer, VoicePort as Old};
use iyakki_ui_sdk::dictate::{Consent, DictateEvent, DictatePort, EndReason, Mic, MAX_RECORD_SECS};
use iyakki_voice_model::dictfix;
use iyakki_voice_model::dictstream::{self, StreamCfg, StreamEvent, Streamer};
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
    /// Seamless dictation: the last words of recordings that were ended (read from the capture on a thread of its own), and the number the current recording's chunks count from.
    finals: Vec<Receiver<Result<Vec<StreamEvent>, String>>>,
    base: usize,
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
        CoreDictatePort { cx: cx.clone(), recorders: rig.recorders, mic: Some(saved).filter(|m| !m.is_empty()), cap: None, pause: None, peak: 0.0, ended: None, heard: Vec::new(), fixes: Vec::new(), finals: Vec::new(), base: 0, own: Vec::new(), chunks: 0, earlier: String::new(), assist: super::voice_assist_sdk::CoreAssistPort::new(cx), lock: None }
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
        // seamless: the words came while it recorded; the last phrase is cut and read on a thread of its own and the page is told when everything is answered
        if cap.streams() {
            let (tx, rx) = channel();
            crate::tab::spawn(move || {
                let _ = tx.send(cap.finish_words());
            });
            self.finals.push(rx);
            self.ended = Some(why);
            self.own.push(DictateEvent::Ended(why));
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

    /// Wrap a capture that holds its sound so it is read while it goes on; the capture comes back as it was when there is no engine.
    fn stream(&self, cap: Box<dyn Capture>, pause_ms: u32) -> Result<Box<dyn Capture>, Box<dyn Capture>> {
        let Some(engine) = self.port().voicedesk().stt_engine() else { return Err(cap) };
        let desk = std::sync::Mutex::new(self.port().voicedesk());
        let transcribe: dictstream::Transcribe = Arc::new(move |pcm: &[i16]| desk.lock().unwrap_or_else(std::sync::PoisonError::into_inner).transcribe(&engine, pcm));
        Ok(Box::new(Streamer::new(cap, StreamCfg { pause_ms, max_secs: MAX_RECORD_SECS, ..StreamCfg::default() }, transcribe).spawn()))
    }

    /// What the seamless recording said since the last look, as the page's events (the numbers go on across recordings).
    fn convert(&mut self, events: Vec<StreamEvent>, out: &mut Vec<DictateEvent>) {
        for e in events {
            match e {
                StreamEvent::Working { n } => out.push(DictateEvent::Working { n: self.base + n }),
                StreamEvent::Behind { queued } => out.push(DictateEvent::Behind { queued }),
                StreamEvent::NotUnderstood { n, why } => {
                    self.chunks = self.chunks.max(self.base + n);
                    out.push(DictateEvent::NotUnderstood { n: self.base + n, why });
                }
                StreamEvent::Text { n, text } => {
                    let n = self.base + n;
                    self.chunks = self.chunks.max(n);
                    out.push(DictateEvent::Text { n, text: text.clone() });
                    self.start_fix(n, &text);
                    self.earlier.push_str(&text);
                    self.earlier.push(' ');
                }
            }
        }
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
        match self.recorders.start_streaming(&cmd, MAX_RECORD_SECS as usize) {
            Ok(c) => {
                // a recording that keeps its sound is cut at the person's pauses and read phrase by phrase on its own threads (the core's own recording does that itself)
                let c = if c.keeps_sound() && !c.streams() { self.stream(c, v.chunk_pause_ms).unwrap_or_else(|c| c) } else { c };
                self.base = self.chunks;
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
        if self.cap.is_some() {
            let (alive, full, secs, level, ms, streams, words) = {
                let c = self.cap.as_mut().expect("held");
                let streams = c.streams();
                let words = if streams { c.take_words() } else { Vec::new() };
                (c.is_alive(), c.is_full(), c.elapsed().as_secs(), c.level(), c.elapsed().as_millis() as u64, streams, words)
            };
            self.peak = level.max(self.peak * 0.97);
            out.push(DictateEvent::Level { level, peak: self.peak, secs: secs as u32 });
            self.convert(words, &mut out);
            // a seamless recording goes on through any silence: only Stop, the limit or the microphone ending end it
            let paused = alive && !streams && self.pause.as_mut().is_some_and(|p| p.tick(level, ms));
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
        // the last words of seamless recordings that were ended
        let mut i = 0;
        while i < self.finals.len() {
            match self.finals[i].try_recv() {
                Ok(r) => {
                    self.finals.remove(i);
                    match r {
                        Ok(events) => {
                            self.convert(events, &mut out);
                            out.push(DictateEvent::Settled);
                        }
                        Err(e) => out.push(DictateEvent::Failed(e)),
                    }
                }
                Err(TryRecvError::Empty) => i += 1,
                Err(TryRecvError::Disconnected) => {
                    self.finals.remove(i);
                    out.push(DictateEvent::Failed("The speech engine stopped without an answer.".into()));
                }
            }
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

    fn pause_ms(&mut self) -> u32 {
        self.cx.voice_settings().chunk_pause_ms
    }

    fn set_pause_ms(&mut self, ms: u32) -> Result<(), String> {
        if !(dictstream::MIN_PAUSE_MS..=dictstream::MAX_PAUSE_MS).contains(&ms) {
            return Err("The pause must be between 0.3 and 3 seconds.".into());
        }
        self.port().update_voice(&mut |v| v.chunk_pause_ms = ms)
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

    // The model of the page is the tidy model of Settings -> Models (`tidy`): `dictfix::target` and the revise call already use it before the chat model, so the
    // correction and the Assistant pane share it, and the consent card for a model on another machine is unchanged.
    fn model_supported(&mut self) -> bool {
        true
    }

    fn model_id(&mut self) -> Option<String> {
        let sref = self.cx.settings();
        let g = sref.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let st = g.get();
        st.tidy.clone().filter(|t| st.provider(&t.provider).is_some_and(|p| p.enabled)).map(|t| format!("{}/{}", t.provider, t.model))
    }

    fn model_choices(&mut self) -> Vec<iyakki_ui_sdk::assistant::Choice> {
        let sref = self.cx.settings();
        let g = sref.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut out = Vec::new();
        for p in g.get().providers.iter().filter(|p| p.enabled) {
            for m in &p.models {
                let id = format!("{}/{}", p.id, m);
                if !out.iter().any(|c: &iyakki_ui_sdk::assistant::Choice| c.id == id) {
                    let mut c = iyakki_ui_sdk::assistant::Choice::new(&id, &id);
                    c.provider = p.id.clone();
                    c.name = m.clone();
                    out.push(c);
                }
            }
        }
        out
    }

    fn set_model(&mut self, id: Option<&str>) -> Result<(), String> {
        let choice = match id {
            None => None,
            Some(i) => {
                let (p, m) = i.split_once('/').ok_or("A model is named provider/model.")?;
                if !self.model_choices().iter().any(|c| c.id == i) {
                    return Err(format!("There is no enabled model {i}. Add it in Settings -> Models."));
                }
                Some(iyakki_shared::settings::ModelChoice { provider: p.into(), model: m.into() })
            }
        };
        let sref = self.cx.settings();
        sref.lock().unwrap_or_else(std::sync::PoisonError::into_inner).update(|s| s.tidy = choice.clone()).map_err(|e| e.to_string())?;
        // the audit line names the model, never any text
        crate::apps::voice_port::CxPort(&self.cx).record("voice.dictate_model", &choice.as_ref().map_or("chat model".to_string(), |c| format!("{}/{}", c.provider, c.model)));
        Ok(())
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

    /// A recording that turns the sound into words while it goes on (the core's, seen from the screen): the words that came, and the rest at the end.
    struct Streaming {
        came: Arc<std::sync::Mutex<Vec<iyakki_voice_model::dictstream::StreamEvent>>>,
        rest: Vec<iyakki_voice_model::dictstream::StreamEvent>,
        quiet: bool,
        secs: u64,
    }
    impl Capture for Streaming {
        fn level(&self) -> f32 {
            if self.quiet { 0.0 } else { 0.4 }
        }
        fn elapsed(&self) -> std::time::Duration {
            std::time::Duration::from_secs(self.secs)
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
        fn streams(&self) -> bool {
            true
        }
        fn take_words(&mut self) -> Vec<iyakki_voice_model::dictstream::StreamEvent> {
            std::mem::take(&mut *self.came.lock().unwrap())
        }
        fn finish_words(self: Box<Self>) -> Result<Vec<iyakki_voice_model::dictstream::StreamEvent>, String> {
            Ok(self.rest)
        }
        fn stop(self: Box<Self>) -> Result<Vec<i16>, String> {
            Err("words only".into())
        }
    }

    fn streaming(came: &Arc<std::sync::Mutex<Vec<iyakki_voice_model::dictstream::StreamEvent>>>, rest: Vec<iyakki_voice_model::dictstream::StreamEvent>) -> Box<Streaming> {
        Box::new(Streaming { came: came.clone(), rest, quiet: true, secs: 1 })
    }

    fn wait_settled(p: &mut CoreDictatePort) -> Vec<DictateEvent> {
        let mut all = Vec::new();
        iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || {
            all.append(&mut p.poll());
            all.iter().any(|e| matches!(e, DictateEvent::Settled | DictateEvent::Failed(_)))
        });
        all
    }

    #[test]
    fn words_that_come_while_recording_reach_the_page_and_the_microphone_stays_on_through_a_long_silence() {
        use iyakki_voice_model::dictstream::StreamEvent as S;
        let cx = cx_with_admin_store("dictate-sdk-stream-live");
        let mut p = CoreDictatePort::new(&cx);
        let came = Arc::new(std::sync::Mutex::new(Vec::new()));
        p.cap = Some(streaming(&came, vec![]));
        p.pause = PauseDetector::from_auto(true, 500); // the old pause that ended a whole recording must not end a seamless one
        came.lock().unwrap().extend([S::Working { n: 1 }, S::Text { n: 1, text: "buy milk".into() }, S::Behind { queued: 3 }, S::NotUnderstood { n: 2, why: "no answer".into() }]);
        let ev = p.poll();
        assert!(ev.contains(&DictateEvent::Working { n: 1 }) && ev.contains(&DictateEvent::Text { n: 1, text: "buy milk".into() }) && ev.contains(&DictateEvent::Behind { queued: 3 }) && ev.contains(&DictateEvent::NotUnderstood { n: 2, why: "no answer".into() }), "{ev:?}");
        for _ in 0..50 {
            assert!(!p.poll().iter().any(|e| matches!(e, DictateEvent::Ended(_))), "silence never ends a seamless recording");
        }
        assert!(p.recording());
    }

    #[test]
    fn stop_reads_the_last_phrase_and_settles_without_a_no_words_message() {
        use iyakki_voice_model::dictstream::StreamEvent as S;
        let cx = cx_with_admin_store("dictate-sdk-stream-stop");
        let mut p = CoreDictatePort::new(&cx);
        let came = Arc::new(std::sync::Mutex::new(Vec::new()));
        p.cap = Some(streaming(&came, vec![S::Text { n: 2, text: "and eggs".into() }]));
        came.lock().unwrap().push(S::Text { n: 1, text: "buy milk".into() });
        let first = p.poll();
        assert!(first.contains(&DictateEvent::Text { n: 1, text: "buy milk".into() }));
        p.stop(true);
        assert!(!p.recording(), "the microphone is let go at once");
        let ev = wait_settled(&mut p);
        assert_eq!(ev[0], DictateEvent::Ended(EndReason::Stop));
        assert!(ev.contains(&DictateEvent::Text { n: 2, text: "and eggs".into() }), "{ev:?}");
        assert!(ev.contains(&DictateEvent::Settled) && !ev.contains(&DictateEvent::NoWords), "{ev:?}");
    }

    #[test]
    fn the_numbers_of_phrases_go_on_across_recordings_so_a_correction_finds_its_phrase() {
        use iyakki_voice_model::dictstream::StreamEvent as S;
        let cx = cx_with_admin_store("dictate-sdk-stream-numbers");
        let mut p = CoreDictatePort::new(&cx);
        let came = Arc::new(std::sync::Mutex::new(Vec::new()));
        p.cap = Some(streaming(&came, vec![]));
        came.lock().unwrap().push(S::Text { n: 1, text: "first recording".into() });
        p.poll();
        p.stop(true);
        wait_settled(&mut p);
        p.base = p.chunks; // what `start` does
        p.cap = Some(streaming(&came, vec![]));
        came.lock().unwrap().push(S::Text { n: 1, text: "second recording".into() });
        let ev = p.poll();
        assert!(ev.contains(&DictateEvent::Text { n: 2, text: "second recording".into() }), "{ev:?}");
    }

    #[test]
    fn a_seamless_recording_that_is_cancelled_keeps_nothing_and_tells_the_capture() {
        let cx = cx_with_admin_store("dictate-sdk-stream-cancel");
        let mut p = CoreDictatePort::new(&cx);
        let told = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        p.cap = Some(Box::new(Told(told.clone())));
        p.stop(false);
        assert_eq!(told_count(&told), 1);
    }

    #[test]
    fn the_pause_is_a_voice_setting_with_a_default_of_0_6_seconds_and_a_refused_value_changes_nothing() {
        let cx = cx_with_admin_store("dictate-sdk-pause");
        let mut p = CoreDictatePort::new(&cx);
        assert_eq!(p.pause_ms(), 600, "the old pause that ended a whole dictation was 1500");
        p.set_pause_ms(400).expect("Fast");
        assert_eq!((p.pause_ms(), cx.voice_settings().chunk_pause_ms), (400, 400), "the setting is the one the core reads");
        assert!(p.set_pause_ms(100).is_err() && p.set_pause_ms(5000).is_err());
        assert_eq!(p.pause_ms(), 400);
        p.set_pause_ms(600).unwrap();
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
