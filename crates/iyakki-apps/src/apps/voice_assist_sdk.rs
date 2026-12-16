//! The Assistant pane of Dictate on the UI SDK, the shell's side (F-SDK-7480): the VOICE app's `AssistPort` over the same pieces the older tile's pane uses
//! (`iyakki-tile-voice::voice_assist`): the speech kit's revise call (the person's own chat model, which proposes a text and never applies it), its consent
//! card for a model on another machine, the Voice right and the audit line. The model is called on a thread of its own; the app takes the answer with `poll`.
//! WHY: the pane code and the port trait were written first; without this the pane did not show on a device. HOW TO REMOVE: delete this file, its `pub mod`
//! line in `mod.rs` and the `assist` field and method of `CoreDictatePort`; the pane then hides itself (`DictatePort::assist` defaults to `None`).

use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;

use iyakki_agent_api::SpeechKit;
use super::voice_types::VoicePort as Old;
use iyakki_ui_sdk::assist::{AssistEvent, AssistPort, Consent, Revise};
use iyakki_voice_model::dictfix::Target;
use iyakki_voice_model::revise::{self, Kind, Proposal};
use iyakki_voice_model::facets::VoiceDeskFacet;
use iyakki_voice_model::voicedesk::{self as vd, Capture, PauseDetector, Recorders};

use super::voice_port::CxPort;
use super::voice_rec_sdk::MicLock;
use super::AppCx;

/// The longest a spoken instruction is listened for (seconds); it ends sooner on a pause.
const MAX_INSTRUCTION_SECS: usize = 30;

/// What listening for one spoken instruction needs (F-SDK-7701): the microphones, the speech engine of the voice desk, the capture that runs, the pause detector, the
/// answer of the speech engine on its way, and the one microphone's lock. The sound is never kept.
struct Listen {
    recorders: Arc<dyn Recorders>,
    /// The voice desk (None: the shell's own; a test hands in a scripted one).
    desk: Option<Arc<dyn VoiceDeskFacet>>,
    cap: Option<(Box<dyn Capture>, MicLock)>,
    pause: Option<PauseDetector>,
    heard: Option<Receiver<Result<String, String>>>,
    own: Vec<AssistEvent>,
}

pub struct CoreAssistPort {
    cx: AppCx,
    /// The speech kit that revises (the shell's own; a test hands in a scripted one).
    kit: Arc<dyn SpeechKit>,
    /// The revision on its way (one at a time, as the older pane allows).
    running: Option<Receiver<Proposal>>,
    /// Spoken instructions (None: this port cannot listen).
    listen: Option<Listen>,
}

impl CoreAssistPort {
    pub fn new(cx: &AppCx) -> CoreAssistPort {
        let kit = CxPort(cx).speech_kit();
        let recorders = CxPort(cx).rig().recorders;
        CoreAssistPort::with_kit(cx, kit).with_listen(recorders, None)
    }

    /// The same port over another speech kit (tests); it cannot listen until `with_listen`.
    pub fn with_kit(cx: &AppCx, kit: Arc<dyn SpeechKit>) -> CoreAssistPort {
        CoreAssistPort { cx: cx.clone(), kit, running: None, listen: None }
    }

    /// The same port able to listen for one spoken instruction with these microphones and this voice desk (None: the shell's own).
    pub fn with_listen(mut self, recorders: Arc<dyn Recorders>, desk: Option<Arc<dyn VoiceDeskFacet>>) -> CoreAssistPort {
        self.listen = Some(Listen { recorders, desk, cap: None, pause: None, heard: None, own: Vec::new() });
        self
    }

    /// The listening is over: the sound is turned into text on a thread of its own and its words come with `poll`. The sound is dropped when it was not kept.
    fn end_listening(&mut self) {
        let desk = self.listen.as_ref().and_then(|l| l.desk.clone()).unwrap_or_else(|| CxPort(&self.cx).voicedesk());
        let Some(l) = self.listen.as_mut() else { return };
        let Some((cap, _lock)) = l.cap.take() else { return };
        l.pause = None;
        let engine = desk.stt_engine();
        if engine.is_none() && cap.keeps_sound() {
            l.own.push(AssistEvent::Failed("No speech-to-text is set up.".into()));
            return;
        }
        let (tx, rx) = channel();
        crate::tab::spawn(move || {
            // a capture whose sound stays in the core asks the core for words (stop_words) and never calls the closure
            let r = cap.stop_words(&|pcm| match &engine {
                Some(e) => desk.transcribe(e, pcm),
                None => Err("No speech-to-text is set up.".to_string()),
            });
            let _ = tx.send(r);
        });
        l.heard = Some(rx);
    }

    /// What the microphone and the speech engine finished: the pause or the limit ends the listening, the speech engine's words become the instruction.
    fn poll_listening(&mut self) -> Vec<AssistEvent> {
        let ended = match self.listen.as_mut() {
            Some(Listen { cap: Some((c, _)), pause, .. }) => {
                let (alive, full, secs, level, ms) = (c.is_alive(), c.is_full(), c.elapsed().as_secs(), c.level(), c.elapsed().as_millis() as u64);
                let paused = alive && pause.as_mut().is_some_and(|p| p.tick(level, ms));
                paused || !alive || full || secs >= MAX_INSTRUCTION_SECS as u64
            }
            _ => false,
        };
        if ended {
            self.end_listening();
        }
        let Some(l) = self.listen.as_mut() else { return Vec::new() };
        let mut out = std::mem::take(&mut l.own);
        if let Some(rx) = &l.heard {
            let got = match rx.try_recv() {
                Ok(r) => Some(r),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err("The speech engine stopped without an answer.".to_string())),
            };
            if let Some(r) = got {
                l.heard = None;
                let none = "I did not hear an instruction. Press Say an instruction and try again.";
                out.push(match r {
                    Ok(t) if !t.trim().is_empty() => AssistEvent::Heard(t.trim().to_string()),
                    Ok(_) => AssistEvent::Failed(none.into()),
                    Err(e) if vd::is_no_words(&e) => AssistEvent::Failed(none.into()),
                    Err(e) => AssistEvent::Failed(e),
                });
            }
        }
        out
    }

    /// The kind of revision the older pane sends for what the SDK app asked.
    fn kind(what: &Revise) -> Kind {
        match what {
            Revise::Shorter => Kind::Shorter,
            Revise::Formal => Kind::Formal,
            Revise::Translate(l) => Kind::Translate(l.clone()),
            Revise::Say(s) => Kind::Free(s.chars().take(revise::MAX_INSTRUCTION_CHARS).collect()),
        }
    }
}

impl AssistPort for CoreAssistPort {
    fn languages(&mut self) -> Vec<String> {
        vd::language_names().into_iter().map(str::to_string).collect()
    }

    fn consent(&mut self) -> Option<Consent> {
        match self.kit.revise_target(&revise::Context::default()) {
            Target::NeedsConsent(_, server, text) => Some(Consent { server, text }),
            _ => None,
        }
    }

    fn allow_server(&mut self, server: &str) -> Result<(), String> {
        let p = CxPort(&self.cx);
        p.record("voice.remote_ok", server);
        p.allow_speech_server(server)
    }

    fn ask(&mut self, what: &Revise, text: &str) -> Result<(), String> {
        let p = CxPort(&self.cx);
        if !p.voice_allowed() {
            p.record("voice.refused", "revise");
            return Err("Your account does not include Voice.".into());
        }
        if self.running.is_some() {
            return Err("The assistant is still working on the last ask.".into());
        }
        match self.kit.revise_target(&revise::Context::default()) {
            Target::NoModel => return Err("No chat model is set up. Choose one in Settings -> Models.".into()),
            // the app shows the card first; a call that comes without the yes is refused here too, so nothing leaves the machine
            Target::NeedsConsent(..) => return Err("The assistant is on another machine you have not agreed to yet.".into()),
            Target::Ready(_) => {}
        }
        let kind = CoreAssistPort::kind(what);
        // the audit line names the kind of change, never the words
        p.record(revise::AUDIT, kind.label());
        let (tx, rx) = channel();
        let (kit, text) = (self.kit.clone(), text.to_string());
        crate::tab::spawn(move || {
            let _ = tx.send(kit.revise(&text, &kind, &revise::Context::default()));
        });
        self.running = Some(rx);
        Ok(())
    }

    fn poll(&mut self) -> Vec<AssistEvent> {
        let mut out = self.poll_listening();
        let Some(rx) = &self.running else { return out };
        let got = match rx.try_recv() {
            Ok(p) => p,
            Err(TryRecvError::Empty) => return out,
            Err(TryRecvError::Disconnected) => Proposal::kept("", "The assistant stopped without an answer."),
        };
        self.running = None;
        // a text kept as it was (the model failed, answered too short or too long, or changed nothing) is said in its words; the text stays
        out.push(match (got.kept_because, got.changed) {
            (Some(why), _) => AssistEvent::Failed(why),
            (None, false) => AssistEvent::Failed(got.note),
            (None, true) => AssistEvent::Proposal(got.text),
        });
        out
    }

    fn can_listen(&mut self) -> bool {
        self.listen.is_some()
    }

    fn listen(&mut self) -> Result<(), String> {
        let cx = self.cx.clone();
        let p = CxPort(&cx);
        let Some(l) = self.listen.as_mut() else { return Err("Spoken instructions are not available here.".into()) };
        if l.cap.is_some() || l.heard.is_some() {
            return Err("It is already listening for an instruction.".into());
        }
        if !p.voice_allowed() {
            p.record("voice.refused", "instruction");
            return Err("Your account does not include Voice.".into());
        }
        let mics = l.recorders.mics();
        if mics.is_empty() {
            return Err(p.no_mic_text(&l.recorders.product(), p.t2_mic_hidden()));
        }
        let desk = l.desk.clone().unwrap_or_else(|| p.voicedesk());
        // a recorder whose sound stays in the core is turned into words by the core's own engine: this screen needs none
        if desk.stt_engine().is_none() && l.recorders.keeps_sound() {
            return Err("No speech-to-text is set up. Install Whisper with Settings -> Models (Lemonade) or set one in Settings -> Voice.".into());
        }
        // the one microphone: a dictation or a recording holds it
        let lock = MicLock::take(false)?;
        let v = cx.voice_settings();
        let mic = vd::pick_mic(&mics, &v.mic);
        let cmd = p.record_cmd_for(&v.record_cmd, mic);
        match l.recorders.start(&cmd, MAX_INSTRUCTION_SECS) {
            Ok(c) => {
                l.cap = Some((c, lock));
                // an instruction ends on a pause whatever the dictation setting is
                l.pause = PauseDetector::from_auto(true, v.pause_ms);
                p.record("voice.assist.listen", "");
                Ok(())
            }
            Err(e) => Err(format!("The microphone could not be opened: {e}")),
        }
    }

    fn listening(&mut self) -> bool {
        self.listen.as_ref().is_some_and(|l| l.cap.is_some() || l.heard.is_some())
    }

    fn stop_listening(&mut self) {
        self.end_listening();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::tests::cx_with_admin_store;
    use iyakki_story_model::ModelChoice;
    use iyakki_voice_model::facets::VoiceDeskFacet;
    use iyakki_voice_model::voicedesk::{Capture, Recorders};
    fn choice() -> ModelChoice {
        ModelChoice { provider: "local".into(), model: "m".into() }
    }
    use std::sync::Mutex;
    use std::time::Duration;

    /// A speech kit with a scripted answer: the target it reports and the proposal it gives; it keeps what it was asked.
    struct Kit {
        target: Target,
        out: Proposal,
        asked: Mutex<Vec<(String, Kind)>>,
    }

    impl SpeechKit for Kit {
        fn revise_target(&self, _c: &revise::Context) -> Target {
            self.target.clone()
        }
        fn revise(&self, text: &str, kind: &Kind, _c: &revise::Context) -> Proposal {
            self.asked.lock().unwrap().push((text.to_string(), kind.clone()));
            self.out.clone()
        }
    }

    fn ready() -> Target {
        Target::Ready(choice())
    }

    fn kit(target: Target, out: Proposal) -> Arc<Kit> {
        Arc::new(Kit { target, out, asked: Mutex::new(vec![]) })
    }

    fn changed(text: &str) -> Proposal {
        Proposal { text: text.into(), note: "Changed 1 word.".into(), changed: true, kept_because: None, needs_consent: None }
    }

    fn answer(p: &mut CoreAssistPort) -> Vec<AssistEvent> {
        let mut got = Vec::new();
        iyakki_testkit::wait_until(Duration::from_secs(10), || {
            got.extend(p.poll());
            !got.is_empty()
        });
        got
    }

    #[test]
    fn each_kind_of_ask_reaches_the_model_as_the_older_pane_sends_it_and_the_proposal_comes_back_unapplied() {
        let cx = cx_with_admin_store("assist-sdk-kinds");
        let k = kit(ready(), changed("A shorter text."));
        let mut p = CoreAssistPort::with_kit(&cx, k.clone());
        assert!(p.poll().is_empty(), "nothing is asked until the app asks");
        p.ask(&Revise::Shorter, "a long long text").unwrap();
        assert_eq!(answer(&mut p), vec![AssistEvent::Proposal("A shorter text.".into())]);
        p.ask(&Revise::Formal, "hi").unwrap();
        answer(&mut p);
        p.ask(&Revise::Translate("French".into()), "hi").unwrap();
        answer(&mut p);
        p.ask(&Revise::Say("make it polite".into()), "hi").unwrap();
        answer(&mut p);
        let kinds: Vec<Kind> = k.asked.lock().unwrap().iter().map(|a| a.1.clone()).collect();
        assert_eq!(kinds, vec![Kind::Shorter, Kind::Formal, Kind::Translate("French".into()), Kind::Free("make it polite".into())]);
        assert_eq!(k.asked.lock().unwrap()[0].0, "a long long text", "the model was sent the words the app sent");
    }

    #[test]
    fn a_missing_model_a_busy_model_and_a_model_on_another_machine_are_refused_in_words() {
        let cx = cx_with_admin_store("assist-sdk-refuse");
        let mut none = CoreAssistPort::with_kit(&cx, kit(Target::NoModel, Proposal::default()));
        assert!(none.ask(&Revise::Formal, "x").unwrap_err().contains("No chat model"));
        let k = kit(Target::NeedsConsent(choice(), "llm.example".into(), "Your text goes to llm.example.".into()), changed("y"));
        let mut far = CoreAssistPort::with_kit(&cx, k.clone());
        let c = far.consent().expect("the card is offered");
        assert_eq!(c.server, "llm.example");
        assert!(far.ask(&Revise::Formal, "x").unwrap_err().contains("not agreed"));
        assert!(k.asked.lock().unwrap().is_empty(), "nothing was sent to the other machine");
        // the busy refusal: the second ask while the first runs
        let mut busy = CoreAssistPort::with_kit(&cx, kit(ready(), changed("z")));
        busy.ask(&Revise::Formal, "x").unwrap();
        assert!(busy.ask(&Revise::Formal, "x").unwrap_err().contains("still working"));
        answer(&mut busy);
    }

    // ---- F-SDK-7701: one spoken instruction

    struct Cap(Vec<i16>);
    impl Capture for Cap {
        fn level(&self) -> f32 {
            0.5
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
        fn stop(self: Box<Self>) -> Result<Vec<i16>, String> {
            Ok(self.0.clone())
        }
    }

    struct Recs(Vec<vd::Mic>);
    impl Recorders for Recs {
        fn mics(&self) -> Vec<vd::Mic> {
            self.0.clone()
        }
        fn product(&self) -> String {
            "Test".into()
        }
        fn start(&self, _cmd: &str, _max: usize) -> Result<Box<dyn Capture>, String> {
            Ok(Box::new(Cap(iyakki_shared::voice::tone(300.0, 600))))
        }
    }

    struct Desk(Option<iyakki_shared::voice::SpeechEngine>, String);
    impl VoiceDeskFacet for Desk {
        fn stt_engine(&self) -> Option<iyakki_shared::voice::SpeechEngine> {
            self.0.clone()
        }
        fn transcribe(&self, _e: &iyakki_shared::voice::SpeechEngine, _pcm: &[i16]) -> Result<String, String> {
            Ok(self.1.clone())
        }
    }

    fn engine() -> Option<iyakki_shared::voice::SpeechEngine> {
        Some(iyakki_shared::voice::SpeechEngine::Command { command: "stt {wav}".into() })
    }

    fn listener(tag: &str, mics: usize, desk: Desk) -> CoreAssistPort {
        let cx = cx_with_admin_store(tag);
        let mics = (0..mics).map(|i| vd::Mic { id: format!("hw:{i}"), label: format!("Mic {i}"), usb: false }).collect();
        CoreAssistPort::with_kit(&cx, kit(ready(), changed("x"))).with_listen(Arc::new(Recs(mics)), Some(Arc::new(desk)))
    }

    #[test]
    fn one_spoken_instruction_is_listened_for_turned_into_words_and_never_sent_to_the_model() {
        // the one microphone is global to the process: the tests that hold it take turns
        let _turn = crate::apps::voice_rec_sdk::TEST_MIC_TURN.lock().unwrap_or_else(|e| e.into_inner());
        let mut p = listener("assist-sdk-listen", 1, Desk(engine(), "make it sound polite".into()));
        assert!(p.can_listen() && !p.listening());
        assert!(p.poll().is_empty(), "nothing is listened for until the app asks");
        p.listen().unwrap();
        assert!(p.listening());
        assert!(p.listen().unwrap_err().contains("already"));
        assert!(MicLock::take(false).unwrap_err().contains("Dictation"), "the microphone is held while it listens");
        p.stop_listening();
        assert_eq!(answer(&mut p), vec![AssistEvent::Heard("make it sound polite".into())]);
        assert!(!p.listening());
        assert!(MicLock::take(false).is_ok(), "the microphone is let go once it was heard");
    }

    /// A recording of the core (KI-9546, KI-21101): no sound on the screen; `stop()` is the served-sound sentence, `stop_words` the core's words.
    struct Served(Result<String, String>);
    impl Capture for Served {
        fn level(&self) -> f32 {
            0.5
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
            Err("The sound stays in the core: this screen is given words, not a recording.".into())
        }
        fn stop_words(self: Box<Self>, _t: &dyn Fn(&[i16]) -> Result<String, String>) -> Result<String, String> {
            self.0
        }
    }

    struct ServedRecs(Result<String, String>);
    impl Recorders for ServedRecs {
        fn mics(&self) -> Vec<vd::Mic> {
            vec![vd::Mic { id: "core".into(), label: "Core mic".into(), usb: false }]
        }
        fn product(&self) -> String {
            "Test".into()
        }
        fn keeps_sound(&self) -> bool {
            false
        }
        fn start(&self, _cmd: &str, _max: usize) -> Result<Box<dyn Capture>, String> {
            Ok(Box::new(Served(self.0.clone())))
        }
    }

    fn served_listener(tag: &str, said: Result<String, String>, engine: Option<iyakki_shared::voice::SpeechEngine>) -> CoreAssistPort {
        let cx = cx_with_admin_store(tag);
        CoreAssistPort::with_kit(&cx, kit(ready(), changed("x"))).with_listen(Arc::new(ServedRecs(said)), Some(Arc::new(Desk(engine, "never used".into()))))
    }

    /// KI-9546 / KI-21101: Say an instruction on a screen whose sound stays in the core fills the instruction line with the core's words, with or without an
    /// engine on the screen's side.
    #[test]
    fn a_spoken_instruction_on_a_served_recorder_arrives_as_the_cores_words() {
        let _turn = crate::apps::voice_rec_sdk::TEST_MIC_TURN.lock().unwrap_or_else(|e| e.into_inner());
        for (tag, eng) in [("assist-sdk-served-eng", engine()), ("assist-sdk-served-noeng", None)] {
            let mut p = served_listener(tag, Ok("make it sound polite".into()), eng);
            p.listen().unwrap();
            p.stop_listening();
            assert_eq!(answer(&mut p), vec![AssistEvent::Heard("make it sound polite".into())], "{tag}");
        }
    }

    /// KI-9546: Stop listening with nothing said is a plain sentence, never the served-sound one.
    #[test]
    fn stop_listening_on_a_served_recorder_with_nothing_said_is_a_plain_line() {
        let _turn = crate::apps::voice_rec_sdk::TEST_MIC_TURN.lock().unwrap_or_else(|e| e.into_inner());
        for said in [Err(vd::NO_SPEECH.to_string()), Ok(String::new())] {
            let mut p = served_listener("assist-sdk-served-silent", said, None);
            p.listen().unwrap();
            p.stop_listening();
            let got = answer(&mut p);
            assert!(matches!(&got[0], AssistEvent::Failed(e) if e.contains("did not hear an instruction") && !e.contains("stays in the core")), "{got:?}");
        }
    }

    #[test]
    fn no_microphone_no_engine_a_held_microphone_and_nothing_heard_are_sentences() {
        let _turn = crate::apps::voice_rec_sdk::TEST_MIC_TURN.lock().unwrap_or_else(|e| e.into_inner());
        let plain = CoreAssistPort::with_kit(&cx_with_admin_store("assist-sdk-nolisten"), kit(ready(), changed("x")));
        let mut plain = plain;
        assert!(!plain.can_listen(), "a port with no recorders cannot listen");
        assert!(plain.listen().unwrap_err().contains("not available"));
        let mut none = listener("assist-sdk-nomic", 0, Desk(engine(), "x".into()));
        assert!(!none.listen().unwrap_err().is_empty() && !none.listening());
        let mut no_engine = listener("assist-sdk-noengine", 1, Desk(None, "x".into()));
        assert!(no_engine.listen().unwrap_err().contains("No speech-to-text"));
        let mut held = listener("assist-sdk-held", 1, Desk(engine(), "x".into()));
        let busy = MicLock::take(true).unwrap();
        assert!(held.listen().unwrap_err().contains("recorder"), "one microphone, one holder");
        drop(busy);
        let mut silent = listener("assist-sdk-silent", 1, Desk(engine(), "  ".into()));
        silent.listen().unwrap();
        silent.stop_listening();
        let got = answer(&mut silent);
        assert!(matches!(&got[0], AssistEvent::Failed(e) if e.contains("did not hear an instruction")), "{got:?}");
    }

    #[test]
    fn a_kept_text_is_said_in_the_models_words_and_the_languages_come_from_the_voice_desk() {
        let cx = cx_with_admin_store("assist-sdk-kept");
        let mut p = CoreAssistPort::with_kit(&cx, kit(ready(), Proposal::kept("x", "The model did not answer")));
        p.ask(&Revise::Formal, "x").unwrap();
        assert_eq!(answer(&mut p), vec![AssistEvent::Failed("The model did not answer".into())]);
        let same = Proposal { text: "x".into(), note: "Nothing to change.".into(), changed: false, kept_because: None, needs_consent: None };
        let mut again = CoreAssistPort::with_kit(&cx, kit(ready(), same));
        again.ask(&Revise::Formal, "x").unwrap();
        assert_eq!(answer(&mut again), vec![AssistEvent::Failed("Nothing to change.".into())]);
        assert!(p.languages().iter().any(|l| l == "English"));
    }
}
