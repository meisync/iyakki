//! The real ports of the `voice` Settings area (Voice, Wake phrase, Gemini voice, Alexa): the area crate's traits over the machine's settings, the voice
//! services and the consent files, through the same old port objects and functions the classic pages use (`Env::voice` is the old Voice page port). The
//! panel writes the audit line of what the person did; the adapter writes none of its own.
//!
//! The consent to send sound to Google or Amazon is the person's own answer on the card: the adapter writes it only when the panel calls `give_consent`,
//! which only a tap on the form's Yes does, and never as part of a settings change. A key travels as a [`Secret`](p::Secret) and is read once, in the call that
//! stores it. The microphone and the speaker are opened only by a test the person starts, as a job on a [`Worker`](super::jobs::Worker).
//!
//! The speech engines found on this computer, the reading engine and voice chooser, the test sentence and the voice helper in the browser go through the
//! old Voice page's host speech handle (`Env::voice.host_tts()`), the same one the classic page scans with.

use std::time::Duration;

use iyakki_app_settings_voice::ports as p;
use iyakki_app_settings_voice::Ports;
use iyakki_shared::hostengines;
use iyakki_shared::hostvoice::{self, HostVoice};
use iyakki_shared::voice::{self, SpeechEngine};

use super::jobs::Worker;
use super::Env;

/// The four real ports of the area, for this person.
pub(crate) fn ports(env: &Env) -> Ports {
    Ports { voice: Box::new(RealVoice::new(env)), wake: Box::new(RealWake { env: env.clone() }), geminivoice: Box::new(RealGeminiVoice { env: env.clone() }), alexa: Box::new(RealAlexa { env: env.clone() }) }
}

macro_rules! area_port {
    ($t:ty) => {
        impl p::AreaPort for $t {
            fn is_admin(&self) -> bool {
                self.env.admin
            }
            fn audit(&self, action: &str, detail: &str) {
                self.env.audit(action, detail);
            }
        }
    };
}

/// How long a microphone test listens.
const TEST_MS: u64 = 2000;

// ---- Voice ----------------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealVoice {
    env: Env,
    job: Worker<Result<String, String>>,
    /// The look for speech-to-text servers on this computer: one short-timeout loopback call per fixed port, on a thread of its own.
    detect: Worker<Vec<p::SttFound>>,
}

area_port!(RealVoice);

impl RealVoice {
    pub(crate) fn new(env: &Env) -> RealVoice {
        RealVoice { env: env.clone(), job: Worker::default(), detect: Worker::default() }
    }
}

impl p::JobPort for RealVoice {
    fn busy(&self) -> Option<String> {
        self.job.busy()
    }
    fn take_done(&self) -> Option<Result<String, String>> {
        self.job.take().map(|r| r.and_then(|x| x))
    }
}

impl RealVoice {
    /// The language tag of the language shown (an index into the area's list).
    fn tag(lang: usize) -> &'static str {
        hostvoice::lang_tag(p::SPEECH_LANGS[lang % p::SPEECH_LANGS.len()])
    }

    /// The engine that reads: the chosen one, else the best found on this computer, else the browser voice of the screen.
    fn reading_engine(&self, tag: &str) -> Option<SpeechEngine> {
        let v = self.env.voice.voice_ops().voice_settings();
        let auto = if v.tts.is_none() { self.env.voice.host_tts().auto_engine(Some(tag)) } else { None };
        iyakki_shared::storyvoice::effective_engine_auto(&v, &HostVoice::current(), auto.as_ref())
    }

    /// The voices of the engine in use for the language: (id, name); the whole list when none fits the language.
    fn voices_of(&self, tag: &str) -> Vec<(String, String)> {
        let Some(SpeechEngine::Host { engine, .. }) = self.reading_engine(tag) else { return Vec::new() };
        let Some(report) = self.env.voice.host_tts().report() else { return Vec::new() };
        let Some(e) = hostengines::Kind::from_id(&engine).and_then(|k| report.get(k)) else { return Vec::new() };
        let mut mine: Vec<&hostengines::HVoice> = e.voices.iter().filter(|v| v.fit(tag) > 0).collect();
        if mine.is_empty() {
            mine = e.voices.iter().collect();
        }
        mine.into_iter().take(60).map(|v| (v.id.clone(), v.name.clone())).collect()
    }

    fn set_tts(&self, e: Option<SpeechEngine>, what: &str) -> Result<String, String> {
        if let Some(e) = &e {
            e.validate()?;
        }
        self.env.settings_update(&mut |st| st.voice.tts = e.clone())?;
        Ok(format!("Text to speech: {what}."))
    }
}

impl p::VoicePort for RealVoice {
    fn state(&self) -> p::VoiceState {
        let svc = self.env.voice.voice_ops();
        let v = svc.voice_settings();
        let hv = iyakki_shared::hostvoice::HostVoice::current();
        let auto = if v.tts.is_none() { self.env.voice.host_tts().auto_engine(None) } else { None };
        let engine = iyakki_shared::storyvoice::effective_engine_auto(&v, &hv, auto.as_ref());
        let may_use = self.env.voice.may_use_voice();
        let (status, ready) = match (&engine, may_use || self.env.admin) {
            (Some(e), true) => (format!("Reading aloud with {}.", e.label()), true),
            (_, false) => ("Voice is not enabled for your account.".to_string(), false),
            (None, true) => ("No speech engine is ready. Choose a text-to-speech engine below, or use the engines of this computer in the classic Settings.".to_string(), false),
        };
        p::VoiceState {
            status,
            ready,
            stt: v.stt.as_ref().map_or("none".into(), |e| e.label()),
            tts: v.tts.as_ref().map_or("automatic".into(), |e| e.label()),
            auto_send: v.auto_send,
            auto_stop: v.auto_stop,
            keep_listening: v.keep_listening,
            fix_wording: v.fix_wording,
            speak_replies: v.speak_replies,
            align_words: v.align_words,
            pause_ms: v.pause_ms,
            speed_pct: v.speed_pct,
            highlight: v.highlight.label().to_string(),
            record_cmd: v.record_cmd.clone(),
            play_cmd: v.play_cmd.clone(),
            mic: if v.mic.is_empty() { "automatic".into() } else { v.mic.clone() },
            may_use,
        }
    }

    fn toggle(&self, what: p::VoiceSwitch) -> Result<bool, String> {
        self.env.need_admin()?;
        if what == p::VoiceSwitch::FixWording {
            let on = !self.env.voice.voice_ops().voice_settings().fix_wording;
            self.env.voice.dict_fix_set(on)?;
            return Ok(self.env.voice.voice_ops().voice_settings().fix_wording);
        }
        self.env.settings_update(&mut |s| match what {
            p::VoiceSwitch::AutoSend => s.voice.auto_send = !s.voice.auto_send,
            p::VoiceSwitch::AutoStop => s.voice.auto_stop = !s.voice.auto_stop,
            p::VoiceSwitch::KeepListening => s.voice.keep_listening = !s.voice.keep_listening,
            p::VoiceSwitch::SpeakReplies => s.voice.speak_replies = !s.voice.speak_replies,
            p::VoiceSwitch::AlignWords => s.voice.align_words = !s.voice.align_words,
            p::VoiceSwitch::FixWording => {}
        })?;
        let v = self.env.voice.voice_ops().voice_settings();
        Ok(match what {
            p::VoiceSwitch::AutoSend => v.auto_send,
            p::VoiceSwitch::AutoStop => v.auto_stop,
            p::VoiceSwitch::KeepListening => v.keep_listening,
            p::VoiceSwitch::SpeakReplies => v.speak_replies,
            p::VoiceSwitch::AlignWords => v.align_words,
            p::VoiceSwitch::FixWording => v.fix_wording,
        })
    }

    fn step(&self, what: p::VoiceStep) -> Result<String, String> {
        use iyakki_shared::voice::Highlight;
        self.env.need_admin()?;
        let v = self.env.voice.voice_ops().voice_settings();
        match what {
            p::VoiceStep::Pause => {
                let next = [1000u32, 1500, 2000, 3000].iter().copied().find(|pl| *pl > v.pause_ms).unwrap_or(1000);
                self.env.settings_update(&mut |s| s.voice.pause_ms = next)?;
                Ok(next.to_string())
            }
            p::VoiceStep::Speed => {
                let next = [75u32, 100, 125, 150, 200].iter().copied().find(|s| *s > v.speed_pct).unwrap_or(75);
                self.env.settings_update(&mut |s| s.voice.speed_pct = next)?;
                Ok(next.to_string())
            }
            p::VoiceStep::Highlight => {
                let next = Highlight::ALL[(Highlight::ALL.iter().position(|h| *h == v.highlight).unwrap_or(0) + 1) % Highlight::ALL.len()];
                self.env.settings_update(&mut |s| s.voice.highlight = next)?;
                Ok(next.label().to_string())
            }
        }
    }

    fn engine_form(&self, stt: bool) -> p::EngineForm {
        let st = self.env.settings_get();
        let cur = if stt { st.voice.stt.clone() } else { st.voice.tts.clone() };
        // speech to text has no guessed address (the look at this computer fills it); reading aloud keeps its usual one
        let default_url = if stt { "" } else { "http://127.0.0.1:8000/v1/audio/speech" };
        match cur {
            Some(SpeechEngine::Http { url, model, voice, language, key_ref }) => p::EngineForm { kind: 0, target: url, model, extra: if stt { language.unwrap_or_default() } else { voice.unwrap_or_default() }, has_key: key_ref.is_some() },
            Some(SpeechEngine::Command { command }) => p::EngineForm { kind: 1, target: command, model: String::new(), extra: String::new(), has_key: false },
            Some(SpeechEngine::Browser) => p::EngineForm { kind: 2, target: String::new(), model: String::new(), extra: String::new(), has_key: false },
            _ => p::EngineForm { kind: 0, target: default_url.into(), model: String::new(), extra: String::new(), has_key: false },
        }
    }

    fn start_detect_stt(&self) -> Result<(), String> {
        self.env.need_admin()?;
        self.detect.start("looking for speech-to-text servers", || {
            iyakki_shared::sttdetect::detect(&iyakki_shared::sttdetect::Loopback).into_iter().map(|s| p::SttFound { name: s.name, base: s.base, models: s.models }).collect()
        })
    }

    fn take_detected_stt(&self) -> Option<Vec<p::SttFound>> {
        // a look that failed to run is "found nothing": the page then says so and offers the free-text form
        self.detect.take().map(|r| r.unwrap_or_default())
    }

    fn save_engine(&self, d: &p::EngineDraft) -> Result<String, String> {
        self.env.need_admin()?;
        let key_name = if d.stt { "stt-key" } else { "tts-key" };
        let word = if d.stt { "speech-to-text" } else { "text-to-speech" };
        let prev_key = {
            let st = self.env.settings_get();
            match if d.stt { &st.voice.stt } else { &st.voice.tts } {
                Some(SpeechEngine::Http { key_ref, .. }) => key_ref.clone(),
                _ => None,
            }
        };
        if !d.stt && d.kind == 2 {
            self.env.settings_update(&mut |st| st.voice.tts = Some(SpeechEngine::Browser))?;
            return Ok(format!("Saved the {word} engine."));
        }
        let opt = |s: &str| if s.is_empty() { None } else { Some(s.to_string()) };
        let engine = if d.kind == 0 {
            let key_ref = if !d.key.is_empty() { Some(format!("vault:{key_name}")) } else { prev_key };
            SpeechEngine::Http { url: d.target.clone(), model: d.model.clone(), key_ref, voice: if d.stt { None } else { opt(&d.extra) }, language: if d.stt { opt(&d.extra) } else { None } }
        } else {
            SpeechEngine::Command { command: d.target.clone() }
        };
        engine.validate()?;
        if d.kind == 0 && !d.key.is_empty() {
            self.env.vault.system_set(key_name, d.key.expose()).map_err(|e| match e {
                iyakki_shared::vault::VaultError::Locked => "The system vault is locked. Sign in as an administrator who has access to it.".to_string(),
                other => other.to_string(),
            })?;
        }
        self.env.settings_update(&mut |st| if d.stt { st.voice.stt = Some(engine.clone()) } else { st.voice.tts = Some(engine.clone()) })?;
        Ok(format!("Saved the {word} engine."))
    }

    fn clear_engine(&self, stt: bool) -> Result<String, String> {
        self.env.need_admin()?;
        self.env.settings_update(&mut |s| if stt { s.voice.stt = None } else { s.voice.tts = None })?;
        Ok(format!("{} cleared.", if stt { "Speech-to-text" } else { "Text-to-speech" }))
    }

    fn save_commands(&self, record: &str, play: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let (rec, pl) = (record.to_string(), play.to_string());
        self.env.settings_update(&mut |st| {
            st.voice.record_cmd = rec.clone();
            st.voice.play_cmd = pl.clone();
        })?;
        Ok("Saved the microphone and speaker commands.".into())
    }

    fn host_speech(&self, lang: usize) -> p::HostSpeech {
        let tts = self.env.voice.host_tts();
        let tag = Self::tag(lang);
        let l = p::SPEECH_LANGS[lang % p::SPEECH_LANGS.len()];
        let enabled = tts.is_enabled();
        let cur = self.env.settings_get().voice.tts;
        let chosen_id = match &cur {
            Some(SpeechEngine::Host { engine, .. }) => Some(engine.clone()),
            _ => None,
        };
        let mut engines = Vec::new();
        if let Some(r) = tts.report() {
            for e in &r.engines {
                let speaks = if e.speaks(tag) { format!("speaks {}", hostengines::lang_name(tag)) } else { format!("no {} voice", hostengines::lang_name(tag)) };
                let line = match &e.problem {
                    None => format!("{} voices \u{b7} {speaks} \u{b7} {}{}", e.voices.len(), if e.kind.can_file() { "can save audio" } else { "play only" }, if e.kind.can_speak() { "" } else { " \u{b7} needs a sound player" }),
                    Some(why) => why.clone(),
                };
                engines.push(p::HostEngine { id: e.kind.id().to_string(), label: e.kind.label().to_string(), usable: e.usable(), line, chosen: chosen_id.as_deref() == Some(e.kind.id()) });
            }
            for (k, why) in &r.missing {
                engines.push(p::HostEngine { id: k.id().to_string(), label: k.label().to_string(), usable: false, line: why.clone(), chosen: false });
            }
        }
        let engine = match (&cur, self.reading_engine(tag)) {
            (None, Some(e)) => format!("automatic: {}", e.label()),
            (None, None) => "none".to_string(),
            (Some(c), _) => c.label(),
        };
        let voices = self.voices_of(tag);
        let voice = match &cur {
            Some(SpeechEngine::Host { voice: Some(v), .. }) => voices.iter().find(|(id, _)| id == v).map_or_else(|| v.clone(), |(_, n)| n.clone()),
            _ => "automatic".to_string(),
        };
        let helper = enabled.then(|| match tts.helper_state() {
            Some(iyakki_shared::voicehelper::HelperState::Waiting) => "waiting for the browser".to_string(),
            Some(iyakki_shared::voicehelper::HelperState::Connected) => "connected".to_string(),
            _ => "not open".to_string(),
        });
        p::HostSpeech { enabled, scanning: enabled && tts.scanning(), engines, lang: l.to_string(), engine, voice, voices: voices.len(), sentence: hostengines::sample_sentence(tag).to_string(), helper }
    }

    fn recheck_engines(&self) -> Result<String, String> {
        let tts = self.env.voice.host_tts();
        if !tts.is_enabled() {
            return Err("Looking for speech engines is switched off in this build.".into());
        }
        tts.recheck();
        Ok("Looking for speech engines again.".into())
    }

    fn cycle_engine(&self, lang: usize) -> Result<String, String> {
        self.env.need_admin()?;
        let tts = self.env.voice.host_tts();
        let mut seq: Vec<(Option<SpeechEngine>, String)> = vec![(None, "automatic".into())];
        if let Some(r) = tts.report() {
            for e in r.engines.iter().filter(|e| e.usable()) {
                seq.push((Some(hostengines::engine_setting(e)), e.kind.label().to_string()));
            }
        }
        if HostVoice::current().is_ready() {
            seq.push((Some(SpeechEngine::Browser), "browser voice".into()));
        }
        let _ = lang;
        let cur = self.env.settings_get().voice.tts;
        let same = |a: &Option<SpeechEngine>, b: &Option<SpeechEngine>| match (a, b) {
            (Some(SpeechEngine::Host { engine: x, .. }), Some(SpeechEngine::Host { engine: y, .. })) => x == y,
            (a, b) => a == b,
        };
        let at = seq.iter().position(|(e, _)| same(e, &cur)).unwrap_or(0);
        let (next, name) = seq[(at + 1) % seq.len()].clone();
        self.set_tts(next, &name)
    }

    fn cycle_voice(&self, lang: usize) -> Result<String, String> {
        self.env.need_admin()?;
        let tag = Self::tag(lang);
        let Some(SpeechEngine::Host { engine, program, voice }) = self.reading_engine(tag) else {
            return Err("The voice is part of the engine's own settings; choose an engine of this computer (Engine) to pick its voices.".into());
        };
        let voices = self.voices_of(tag);
        if voices.is_empty() {
            return Err("This engine lists no voices.".into());
        }
        let at = voice.as_ref().and_then(|cur| voices.iter().position(|(id, _)| id == cur));
        let next = match at {
            None => Some(0),
            Some(i) if i + 1 < voices.len() => Some(i + 1),
            Some(_) => None,
        };
        let (new_voice, name) = match next {
            Some(i) => (Some(voices[i].0.clone()), voices[i].1.clone()),
            None => (None, "automatic".to_string()),
        };
        self.set_tts(Some(SpeechEngine::Host { engine, program, voice: new_voice }), &format!("voice {name}"))
    }

    fn start_speak_test(&self, lang: usize) -> Result<(), String> {
        if !self.env.voice.may_use_voice() && !self.env.admin {
            return Err("Voice is not enabled for your account.".into());
        }
        let svc = self.env.voice.voice_ops();
        let v = svc.voice_settings();
        let tag = Self::tag(lang);
        let speed = v.speed_pct as f32 / 100.0;
        let hv = HostVoice::current();
        let agent = self.env.voice.agent_arc();
        let core = self.env.core.clone();
        let tts = self.env.voice.host_tts();
        let Some(engine) = self.reading_engine(tag) else {
            return Err(if tts.is_enabled() && tts.report().is_none() {
                "Still looking for speech engines on this computer; try again in a moment."
            } else {
                "No speech engine is ready. Install one (see the list above), press Look again, or open the voice helper in your browser."
            }
            .to_string());
        };
        self.job.start("speaking", move || {
            let sample = hostengines::sample_sentence(tag);
            match &engine {
                SpeechEngine::Host { engine: id, program, voice } => agent.host_engines().test_speak(id, program.as_deref(), voice.as_deref(), tag, speed, &v.play_cmd),
                SpeechEngine::Browser => {
                    let id = hv.speak(sample, None, Some(tag), speed)?;
                    let t = std::time::Instant::now();
                    loop {
                        match hv.state(id) {
                            hostvoice::UttState::Ended => break,
                            hostvoice::UttState::Failed(m) => return Err(m),
                            _ if t.elapsed() > Duration::from_secs(30) => return Err("the browser did not finish speaking".into()),
                            _ => std::thread::sleep(Duration::from_millis(40)),
                        }
                    }
                    Ok(format!("Spoke a sentence in {} with the browser voice.", hostengines::lang_name(tag)))
                }
                other => {
                    let wav = svc.synthesize_with_opts(sample, &voice::SpeakOpts { voice: None, speed, lang: Some(tag.to_string()) })?;
                    // the core's mixer plays it (the UI program has no speaker); a second press stops it
                    match crate::soundtest::press(core.mixer(), "Voice test", &wav, Duration::from_secs(20))? {
                        crate::soundtest::Pressed::Stopped => Ok("Stopped the test sentence.".to_string()),
                        crate::soundtest::Pressed::Started => Ok(format!("Synthesised a sentence with {} and played it.", other.label())),
                    }
                }
            }
        })
    }

    fn toggle_helper(&self) -> Result<String, String> {
        if !self.env.voice.may_use_voice() && !self.env.admin {
            return Err("Voice is not enabled for your account.".into());
        }
        let tts = self.env.voice.host_tts();
        if !tts.is_enabled() {
            return Err("This build has no voice helper.".into());
        }
        if matches!(tts.helper_state(), Some(iyakki_shared::voicehelper::HelperState::Waiting | iyakki_shared::voicehelper::HelperState::Connected)) {
            tts.helper_stop();
            return Ok("Voice helper disconnected.".into());
        }
        tts.helper_open(HostVoice::current(), None).map(|_| "Opening the voice helper in your browser. Click the button on that page once to allow sound.".to_string())
    }

    fn start_test(&self, t: p::VoiceTest) -> Result<(), String> {
        let svc = self.env.voice.voice_ops();
        let v = svc.voice_settings();
        let agent = self.env.voice.agent();
        let core = self.env.core.clone();
        let rec_cmd = {
            let mics = crate::hostdev::mics(crate::host());
            agent.voicedesk_record_cmd_for(&v.record_cmd, iyakki_shared::voicedesk::pick_mic(&mics, &v.mic))
        };
        match t {
            p::VoiceTest::Mic => self.job.start("listening to the microphone", move || mic_test(&*crate::recorders(), &rec_cmd, Duration::from_millis(TEST_MS))),
            p::VoiceTest::Speaker => self.job.start("playing a test tone", move || {
                (|| {
                    let wav = voice::encode_wav(&voice::tone(660.0, 700), voice::SAMPLE_RATE);
                    match crate::soundtest::press(core.mixer(), "Speaker test", &wav, Duration::from_secs_f32(crate::soundtest::MAX_TONE_SECS))? {
                        crate::soundtest::Pressed::Stopped => Ok("Stopped the test tone.".to_string()),
                        crate::soundtest::Pressed::Started => Ok("Played a test tone through the speaker.".to_string()),
                    }
                })()
            }),
            p::VoiceTest::Stt => self.job.start("say something", move || stt_test(&*crate::recorders(), &rec_cmd, Duration::from_millis(TEST_MS * 2), &|pcm| svc.transcribe_samples(pcm))),
        }
    }
}

/// Test speech to text: listen for `wait`, then give the words the speech engine heard. A recorder whose sound stays in the core turns it into words itself
/// (`stop_words`), so the screen never asks for the recording.
pub(crate) fn stt_test(recorders: &dyn iyakki_shared::voicedesk::Recorders, cmd: &str, wait: Duration, transcribe: &dyn Fn(&[i16]) -> Result<String, String>) -> Result<String, String> {
    recorders.person_asked("dictation")?;
    let rec = recorders.start(cmd, iyakki_shared::voicedesk::MAX_RECORD_SECS)?;
    std::thread::sleep(wait);
    match rec.stop_words(transcribe) {
        Ok(t) if t.trim().is_empty() => Err(iyakki_shared::voicedesk::NO_SPEECH.to_string()),
        Ok(text) => Ok(format!("Heard: \u{201C}{text}\u{201D}")),
        Err(e) => Err(e),
    }
}

/// Test the microphone: listen for `wait` and say how loud it got (a recording that stays in the core is watched through its level meter).
pub(crate) fn mic_test(recorders: &dyn iyakki_shared::voicedesk::Recorders, cmd: &str, wait: Duration) -> Result<String, String> {
    recorders.person_asked("dictation")?;
    let rec = recorders.start(cmd, iyakki_shared::voicedesk::MAX_RECORD_SECS)?;
    let pk = iyakki_shared::voicedesk::listen_peak(rec, wait)?;
    if pk < 150 {
        Err(format!("Microphone opened but it is silent (peak {pk}). Check the input volume and mute switch."))
    } else {
        Ok(format!("Microphone works: {:.1} s listened, peak level {pk} of 32767.", wait.as_secs_f32()))
    }
}

// ---- Wake phrase ----------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealWake {
    env: Env,
}

area_port!(RealWake);

impl RealWake {
    #[cfg(test)]
    pub(crate) fn new(env: &Env) -> RealWake {
        RealWake { env: env.clone() }
    }
}

impl p::WakePort for RealWake {
    fn state(&self) -> p::WakeState {
        let svc = self.env.voice.voice_ops();
        let v = svc.voice_settings();
        p::WakeState {
            wake_on: v.my_wake,
            my_on: v.my_on,
            muted: v.my_muted,
            no_model: svc.wake_no_model_text(),
            paused: iyakki_shared::wakeshare::why_paused().map(|s| s.to_string()),
            sensitivity: v.my_wake_sens.min(2),
            confirm_on: v.my_wake_confirm,
            counts: svc.wake_stats_line(),
            cloud_stream: v.my_cloud_stream,
            spoken_approvals: v.spoken_approvals,
            confirm_voice: match v.confirm_voice {
                iyakki_shared::voice::ConfirmVoice::Off => 0,
                iyakki_shared::voice::ConfirmVoice::Low => 1,
                iyakki_shared::voice::ConfirmVoice::All => 2,
            },
            echo_cancel: v.echo_cancel,
            idle_s: v.my_idle_s,
            idle_never_ok: v.my_idle_never_ok,
        }
    }

    fn set(&self, what: p::WakeSwitch, on: bool) -> Result<(), String> {
        self.env.need_admin()?;
        match what {
            p::WakeSwitch::Wake => self.env.voice.voice_ops().wake_set_opt_in(on).map(|_| ()),
            p::WakeSwitch::Confirm => self.env.settings_update(&mut |s| s.voice.my_wake_confirm = on),
            p::WakeSwitch::CloudStream => self.env.settings_update(&mut |s| s.voice.my_cloud_stream = on),
            p::WakeSwitch::SpokenApprovals => self.env.settings_update(&mut |s| s.voice.spoken_approvals = on),
            p::WakeSwitch::EchoCancel => self.env.settings_update(&mut |s| s.voice.echo_cancel = on),
        }
    }

    fn next_idle(&self, confirmed: bool) -> Result<u32, String> {
        self.env.need_admin()?;
        let v = self.env.voice.voice_ops().voice_settings();
        let next = p::idle_after(v.my_idle_s);
        if next == 0 && !v.my_idle_never_ok && !confirmed {
            return Err(p::NEEDS_CONFIRM.into());
        }
        self.env.settings_update(&mut |s| {
            s.voice.my_idle_s = next;
            if next == 0 {
                s.voice.my_idle_never_ok = true;
            }
        })?;
        Ok(next)
    }

    fn next_confirm_voice(&self) -> Result<u8, String> {
        self.env.need_admin()?;
        use iyakki_shared::voice::ConfirmVoice as C;
        let next = match self.env.voice.voice_ops().voice_settings().confirm_voice {
            C::Low => C::All,
            C::All => C::Off,
            C::Off => C::Low,
        };
        // the older switch would keep forcing "all ordinary": the new choice replaces it
        self.env.settings_update(&mut |s| {
            s.voice.confirm_voice = next;
            s.voice.spoken_approvals = false;
        })?;
        Ok(match next {
            C::Off => 0,
            C::Low => 1,
            C::All => 2,
        })
    }

    fn next_sensitivity(&self) -> Result<u8, String> {
        self.env.need_admin()?;
        let next = (self.env.voice.voice_ops().voice_settings().my_wake_sens.min(2) + 1) % 3;
        self.env.voice.voice_ops().wake_set_sensitivity(next)?;
        Ok(next)
    }
}

// ---- Gemini voice ---------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealGeminiVoice {
    env: Env,
}

area_port!(RealGeminiVoice);

impl RealGeminiVoice {
    #[cfg(test)]
    pub(crate) fn new(env: &Env) -> RealGeminiVoice {
        RealGeminiVoice { env: env.clone() }
    }
}

impl p::GeminiVoicePort for RealGeminiVoice {
    fn state(&self) -> p::GvState {
        use iyakki_shared::gemini::{self, ConsentState};
        use iyakki_shared::geminilive as gl;
        let c = gemini::load(&self.env.dir).voice;
        let today = iyakki_clock::today();
        p::GvState {
            enabled: c.enabled,
            consent: match gemini::live_consent_state(&self.env.dir, &self.env.user) {
                ConsentState::Given { date } => p::LiveConsent::Given(date),
                ConsentState::OtherTier { date, .. } => p::LiveConsent::OtherTier(date),
                ConsentState::Missing => p::LiveConsent::Missing,
            },
            gemini_speaks: c.voice_out != gl::VoiceOut::Local,
            session_secs: c.max_session_secs,
            idle_secs: c.idle_secs,
            day_cap_secs: c.day_cap_secs,
            spoken_cap_chars: c.spoken_cap_chars,
            language: c.language.clone(),
            shortcut: c.key.clone(),
            wake_handoff: c.wake_handoff,
            key_stored: self.env.models.secret_has_ref(gemini::KEY_REF),
            session_open: gl::mic_open(),
            meter: format!("{} {}", gl::latency_text(), gl::meter_text(&c, &today)),
            card: gl::consent_card_live(gemini::load(&self.env.dir).tier),
        }
    }

    fn languages(&self) -> Vec<(String, String)> {
        iyakki_shared::geminilive::LANGUAGES.iter().map(|(c, n)| (c.to_string(), n.to_string())).collect()
    }

    fn key_in_force(&self) -> String {
        iyakki_shared::geminilive::effective_key(&iyakki_shared::gemini::load(&self.env.dir).voice.key, crate::inputprofile::resolved() == iyakki_shared::inputprofile::Resolved::Mac)
    }

    /// The same words the old page's row carried (`settings_geminivoice::key_row_text`): the key in force and, on an Apple keyboard, why.
    fn key_help(&self) -> String {
        crate::apps::settings::geminivoice_page::key_row_text(&iyakki_shared::gemini::load(&self.env.dir).voice.key, crate::inputprofile::resolved() == iyakki_shared::inputprofile::Resolved::Mac)
    }

    fn shortcuts(&self) -> Vec<String> {
        ["Super+V", "Super+G", "Ctrl+Alt+V", "Ctrl+Alt+G", "Super+Shift+V", "Ctrl+Shift+Space"].iter().map(|s| s.to_string()).collect()
    }

    fn apply(&self, c: &p::GvChange) -> Result<(), String> {
        use iyakki_shared::geminilive::{self as gl, LiveChange, VoiceOut};
        self.env.need_admin()?;
        let mut ch = LiveChange::default();
        match c {
            p::GvChange::Enabled(v) => ch.enabled = Some(*v),
            p::GvChange::GeminiSpeaks(v) => ch.voice_out = Some(if *v { VoiceOut::Gemini } else { VoiceOut::Local }),
            p::GvChange::SessionSecs(v) => ch.max_session_secs = Some(*v),
            p::GvChange::IdleSecs(v) => ch.idle_secs = Some(*v),
            p::GvChange::DayCap(v) => ch.day_cap_secs = Some(*v),
            p::GvChange::SpokenCap(v) => ch.spoken_cap_chars = Some(*v),
            p::GvChange::Language(v) => ch.language = Some(if v.is_empty() { "auto".to_string() } else { v.clone() }),
            p::GvChange::Shortcut(v) => ch.key = Some(v.clone()),
            p::GvChange::WakeHandoff(v) => ch.wake_handoff = Some(*v),
        }
        gl::apply(&self.env.dir, &ch).map(|_| ())
    }

    fn give_consent(&self) -> Result<String, String> {
        iyakki_shared::gemini::grant_live_on(&self.env.dir, &self.env.user, &iyakki_clock::today())?;
        Ok("Your yes is kept.".into())
    }

    fn revoke_consent(&self) -> Result<String, String> {
        iyakki_shared::gemini::revoke(&self.env.dir, &self.env.user).map(|_| "Your yes is taken back.".to_string())
    }

    fn stop_now(&self) -> bool {
        iyakki_shared::geminilive::request_stop()
    }
}

// ---- Alexa ----------------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealAlexa {
    env: Env,
}

area_port!(RealAlexa);

impl RealAlexa {
    #[cfg(test)]
    pub(crate) fn new(env: &Env) -> RealAlexa {
        RealAlexa { env: env.clone() }
    }
}

impl p::AlexaPort for RealAlexa {
    fn state(&self) -> p::AlexaState {
        use iyakki_shared::alexa;
        p::AlexaState { configured: alexa::configured(&self.env.dir), enabled: alexa::load(&self.env.dir).enabled, consent: alexa::consent_date(&self.env.dir, &self.env.user), status: alexa::status_text(&self.env.dir, &self.env.user), card: alexa::consent_card() }
    }

    fn set_enabled(&self, on: bool) -> Result<(), String> {
        self.env.need_admin()?;
        iyakki_shared::alexa::set_enabled(&self.env.dir, on)
    }

    fn give_consent(&self) -> Result<(), String> {
        if !iyakki_shared::alexa::configured(&self.env.dir) {
            return Err(iyakki_shared::alexa::NO_CLIENT_ID.to_string());
        }
        iyakki_shared::alexa::grant(&self.env.dir, &self.env.user, &iyakki_clock::today())
    }

    fn revoke_consent(&self) -> Result<(), String> {
        iyakki_shared::alexa::revoke(&self.env.dir, &self.env.user)
    }
}
