//! The ports of the `voice` Settings area (plan `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`, 2.2 and 2.4): what the Voice, Wake phrase, Gemini voice and
//! Alexa pages ask of the machine, and an in-memory fake of each. The crate never touches the machine: the real implementation of each trait is the shell
//! adapter's, over the machine's settings, the voice services and the consent files.
//!
//! An API key travels only as a [`Secret`]: stars in `Debug`, overwritten when dropped, never in an audit line, a sentence or a drawn frame. The microphone and
//! the speaker are only touched by a test the person starts (a job: started with one call and read with the polled [`JobPort::take_done`]). The consent to send
//! sound to Google or Amazon is the person's own: no call here gives it for them.

use std::sync::{Arc, Mutex};

/// A typed secret: stars in `Debug`, overwritten when dropped.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(s: &str) -> Secret {
        Secret(s.to_string())
    }
    /// The words, for the one call that needs them.
    pub fn expose(&self) -> &str {
        &self.0
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn chars(&self) -> usize {
        self.0.chars().count()
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(****)")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        let mut b = std::mem::take(&mut self.0).into_bytes();
        for x in b.iter_mut() {
            *x = 0;
        }
    }
}

/// What every page of the area asks: who the person is and the audit log.
pub trait AreaPort {
    /// The person is an administrator.
    fn is_admin(&self) -> bool;
    /// One line of the audit log (the action name and what was done; never a secret).
    fn audit(&self, action: &str, detail: &str);
}

/// A job that runs on the machine: what is running now, and the result of the one that ended (once).
pub trait JobPort {
    /// What is running now, in words.
    fn busy(&self) -> Option<String>;
    /// The sentence of the job that ended (good or the reason it failed), once.
    fn take_done(&self) -> Option<Result<String, String>>;
}

/// A shared list of audit lines (the fakes keep them here).
pub type AuditLog = Arc<Mutex<Vec<(String, String)>>>;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

// ---- the in-memory machinery every fake shares ----------------------------------------------------------------------------------------------

#[derive(Default)]
struct JobSlot {
    busy: Option<String>,
    done: Option<Result<String, String>>,
}

/// The person, the audit list and one job slot of a fake.
#[derive(Clone)]
pub struct MemCore {
    admin: bool,
    audit: AuditLog,
    job: Arc<Mutex<JobSlot>>,
}

impl MemCore {
    pub fn new(admin: bool) -> MemCore {
        MemCore { admin, audit: Default::default(), job: Default::default() }
    }
    /// Start a job; refused while another runs.
    pub fn start(&self, words: &str) -> Result<(), String> {
        let mut j = lock(&self.job);
        if let Some(w) = &j.busy {
            return Err(format!("Wait until \u{201C}{w}\u{201D} has finished."));
        }
        j.busy = Some(words.to_string());
        Ok(())
    }
    /// End the running job with this answer (a test does this when it wants the job to finish).
    pub fn finish(&self, r: Result<String, String>) {
        let mut j = lock(&self.job);
        j.busy = None;
        j.done = Some(r);
    }
    pub fn audited(&self) -> Vec<(String, String)> {
        lock(&self.audit).clone()
    }
}

macro_rules! mem_common {
    ($t:ty) => {
        impl AreaPort for $t {
            fn is_admin(&self) -> bool {
                self.core.admin
            }
            fn audit(&self, a: &str, d: &str) {
                lock(&self.core.audit).push((a.into(), d.into()));
            }
        }
        impl JobPort for $t {
            fn busy(&self) -> Option<String> {
                lock(&self.core.job).busy.clone()
            }
            fn take_done(&self) -> Option<Result<String, String>> {
                lock(&self.core.job).done.take()
            }
        }
        impl $t {
            /// The audit lines the panel wrote.
            pub fn audited(&self) -> Vec<(String, String)> {
                self.core.audited()
            }
            /// End the running job with this answer.
            pub fn finish(&self, r: Result<String, String>) {
                self.core.finish(r)
            }
            /// Make the next change refuse with this reason (None: no refusal).
            pub fn refuse(&self, why: Option<&str>) {
                *lock(&self.refusal) = why.map(String::from);
            }
        }
    };
}

fn refused(r: &Mutex<Option<String>>) -> Result<(), String> {
    match lock(r).clone() {
        Some(e) => Err(e),
        None => Ok(()),
    }
}


// ---- Voice ------------------------------------------------------------------------------------------------------------------------------

/// What the Voice page shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoiceState {
    /// "Reading aloud with X." or why it does not.
    pub status: String,
    pub ready: bool,
    /// The speech-to-text and text-to-speech engines in words ("none" when not chosen).
    pub stt: String,
    pub tts: String,
    pub auto_send: bool,
    pub auto_stop: bool,
    pub keep_listening: bool,
    pub fix_wording: bool,
    pub speak_replies: bool,
    pub align_words: bool,
    /// How long a pause ends a dictation, in milliseconds.
    pub pause_ms: u32,
    pub speed_pct: u32,
    /// What is lit while reading aloud, in words.
    pub highlight: String,
    pub record_cmd: String,
    pub play_cmd: String,
    /// The microphone chosen, in words ("automatic" when none).
    pub mic: String,
    /// The account may use the microphone and the speaker.
    pub may_use: bool,
}

/// The languages the voice test and the voice list can be shown for (the old Voice page's list).
pub const SPEECH_LANGS: [&str; 5] = ["English", "Tamil", "Hindi", "Telugu", "Malayalam"];

/// One speech engine of this computer (a program found on it, such as Piper or espeak).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostEngine {
    pub id: String,
    pub label: String,
    /// It can speak now (found and working).
    pub usable: bool,
    /// What the page says of it: the voices, whether it speaks the language shown, whether it can save audio; or why it cannot be used.
    pub line: String,
    /// It is the one chosen for reading aloud.
    pub chosen: bool,
}

/// The speech engines found on this computer and how the reading voice is set, for one language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostSpeech {
    /// Looking for engines is allowed in this build.
    pub enabled: bool,
    /// The look is still running.
    pub scanning: bool,
    pub engines: Vec<HostEngine>,
    /// The language shown (an entry of [`SPEECH_LANGS`]).
    pub lang: String,
    /// The engine that reads now, in words ("automatic: Piper", "browser voice", "none").
    pub engine: String,
    /// The voice of that engine ("automatic" or its name) and how many voices it has for the language.
    pub voice: String,
    pub voices: usize,
    /// The sentence the speaker test says in this language.
    pub sentence: String,
    /// The voice helper in the browser: None when this build has none, else "not open", "waiting for the browser" or "connected".
    pub helper: Option<String>,
}

/// The switches of the Voice page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceSwitch {
    AutoSend,
    AutoStop,
    KeepListening,
    FixWording,
    SpeakReplies,
    AlignWords,
}

/// The values that go round a short list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceStep {
    Pause,
    Speed,
    Highlight,
}

/// A hardware test the person starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceTest {
    Mic,
    Speaker,
    Stt,
}

impl VoiceTest {
    pub fn key(self) -> char {
        match self {
            VoiceTest::Mic => 'm',
            VoiceTest::Speaker => 'p',
            VoiceTest::Stt => 't',
        }
    }
}

/// A speech-to-text server found on this computer: its name, its API base (`http://127.0.0.1:13305/api/v1`, with the prefix that server uses) and the ids of
/// its transcription models (none: it answers but has no speech model).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SttFound {
    pub name: String,
    pub base: String,
    pub models: Vec<String>,
}

impl SttFound {
    /// The address the transcription call goes to.
    pub fn url(&self) -> String {
        format!("{}/audio/transcriptions", self.base)
    }
}

/// What an engine form starts from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineForm {
    /// 0 HTTP endpoint, 1 local command, 2 the browser's voice (text to speech only).
    pub kind: usize,
    pub target: String,
    pub model: String,
    /// The language hint (speech to text) or the voice (text to speech).
    pub extra: String,
    pub has_key: bool,
}

/// What the person typed on an engine form.
#[derive(Clone, Debug)]
pub struct EngineDraft {
    /// Speech to text (true) or text to speech (false).
    pub stt: bool,
    pub kind: usize,
    pub target: String,
    pub model: String,
    pub extra: String,
    /// Empty: keep the stored key.
    pub key: Secret,
}

pub trait VoicePort: AreaPort + JobPort {
    fn state(&self) -> VoiceState;
    /// Flip a switch; the value it has now.
    fn toggle(&self, what: VoiceSwitch) -> Result<bool, String>;
    /// Go to the next value of a short list; what it is now (the pause in milliseconds, the speed in percent, the highlight in words).
    fn step(&self, what: VoiceStep) -> Result<String, String>;
    fn engine_form(&self, stt: bool) -> EngineForm;
    /// Check the engine, keep the key in the vault and save it.
    fn save_engine(&self, d: &EngineDraft) -> Result<String, String>;
    fn clear_engine(&self, stt: bool) -> Result<String, String>;
    fn save_commands(&self, record: &str, play: &str) -> Result<String, String>;
    /// Test the microphone, the speaker or speech-to-text (a job).
    fn start_test(&self, t: VoiceTest) -> Result<(), String>;
    /// The speech engines found on this computer and the reading voice, for the language `lang` (an index into [`SPEECH_LANGS`]).
    fn host_speech(&self, lang: usize) -> HostSpeech;
    /// Look for the speech engines again.
    fn recheck_engines(&self) -> Result<String, String>;
    /// Go to the next reading engine: automatic, each engine found that works, then the browser's voice. An administrator's.
    fn cycle_engine(&self, lang: usize) -> Result<String, String>;
    /// Go to the next voice of the engine that reads (automatic first). An administrator's.
    fn cycle_voice(&self, lang: usize) -> Result<String, String>;
    /// Say the test sentence of `lang` with the engine that reads (a job; the account must be allowed to use voice).
    fn start_speak_test(&self, lang: usize) -> Result<(), String>;
    /// Open the voice helper in the person's browser, or disconnect it when it is open.
    fn toggle_helper(&self) -> Result<String, String>;
    /// Start looking for speech-to-text servers on this computer (a short fixed list of local ports, asked through the core). Never blocks: the answer is read with
    /// [`VoicePort::take_detected_stt`] on the heartbeat. A port that cannot look says so by answering an empty list at once.
    fn start_detect_stt(&self) -> Result<(), String> {
        Ok(())
    }
    /// The servers found, once the look has finished (None: still looking, or no look was started).
    fn take_detected_stt(&self) -> Option<Vec<SttFound>> {
        Some(Vec::new())
    }
}

struct VoiceInner {
    detected: Vec<SttFound>,
    detect_hold: bool,
    detect_started: u32,
    detect_pending: bool,
    drafts: Vec<(bool, usize, String, String)>,
    st: VoiceState,
    keys: Vec<String>,
    tests: Vec<VoiceTest>,
    speech: HostSpeechMem,
}

/// What the fake knows of the speech engines of the made-up computer.
#[derive(Clone, Debug, Default)]
pub struct HostSpeechMem {
    /// (id, usable) in order; the voices of each engine are `voices`.
    pub engines: Vec<(String, bool)>,
    pub voices: Vec<String>,
    /// The engine chosen (None: automatic) and its voice (None: automatic).
    pub chosen: Option<String>,
    pub voice: Option<String>,
    pub helper: Option<String>,
    pub rechecks: u32,
    pub spoken: Vec<String>,
}

/// The in-memory Voice port: a few engines named, every switch off.
#[derive(Clone)]
pub struct MemVoice {
    core: MemCore,
    inner: Arc<Mutex<VoiceInner>>,
    refusal: Arc<Mutex<Option<String>>>,
}

impl MemVoice {
    pub fn new(admin: bool) -> MemVoice {
        let st = VoiceState { status: "Reading aloud with Piper.".into(), ready: true, stt: "none".into(), tts: "Piper (this computer)".into(), auto_send: false, auto_stop: true, keep_listening: false, fix_wording: false, speak_replies: false, align_words: false, pause_ms: 1500, speed_pct: 100, highlight: "Sentence + word".into(), record_cmd: "arecord -q -f S16_LE -r 16000 -c 1 -t raw".into(), play_cmd: "aplay -q".into(), mic: "automatic".into(), may_use: true };
        let speech = HostSpeechMem { engines: vec![("piper".into(), true), ("espeak".into(), true), ("festival".into(), false)], voices: vec!["amy".into(), "ryan".into()], chosen: None, voice: None, helper: Some("not open".into()), rechecks: 0, spoken: vec![] };
        MemVoice { core: MemCore::new(admin), inner: Arc::new(Mutex::new(VoiceInner { detected: vec![], detect_hold: false, detect_started: 0, detect_pending: false, drafts: vec![], st, keys: vec![], tests: vec![], speech })), refusal: Default::default() }
    }
    /// The servers the made-up computer answers with when asked for speech-to-text ones.
    pub fn set_detected(&self, d: Vec<SttFound>) {
        lock(&self.inner).detected = d;
    }
    /// The look stays unfinished until [`MemVoice::release_detect`] (a slow local port).
    pub fn hold_detect(&self) {
        lock(&self.inner).detect_hold = true;
    }
    pub fn release_detect(&self) {
        lock(&self.inner).detect_hold = false;
    }
    /// How many looks were started.
    pub fn detects(&self) -> u32 {
        lock(&self.inner).detect_started
    }
    /// The engines saved: (speech to text, kind, target, model).
    pub fn drafts(&self) -> Vec<(bool, usize, String, String)> {
        lock(&self.inner).drafts.clone()
    }
    /// The person's account has no voice permission.
    pub fn forbid_use(&self) {
        lock(&self.inner).st.may_use = false;
    }
    pub fn now(&self) -> VoiceState {
        lock(&self.inner).st.clone()
    }
    pub fn keys(&self) -> Vec<String> {
        lock(&self.inner).keys.clone()
    }
    pub fn tests(&self) -> Vec<VoiceTest> {
        lock(&self.inner).tests.clone()
    }
    /// What the made-up computer's speech engines are doing.
    pub fn speech(&self) -> HostSpeechMem {
        lock(&self.inner).speech.clone()
    }
}

mem_common!(MemVoice);

impl VoicePort for MemVoice {
    fn state(&self) -> VoiceState {
        lock(&self.inner).st.clone()
    }
    fn toggle(&self, what: VoiceSwitch) -> Result<bool, String> {
        refused(&self.refusal)?;
        let mut i = lock(&self.inner);
        let f = match what {
            VoiceSwitch::AutoSend => &mut i.st.auto_send,
            VoiceSwitch::AutoStop => &mut i.st.auto_stop,
            VoiceSwitch::KeepListening => &mut i.st.keep_listening,
            VoiceSwitch::FixWording => &mut i.st.fix_wording,
            VoiceSwitch::SpeakReplies => &mut i.st.speak_replies,
            VoiceSwitch::AlignWords => &mut i.st.align_words,
        };
        *f = !*f;
        Ok(*f)
    }
    fn step(&self, what: VoiceStep) -> Result<String, String> {
        refused(&self.refusal)?;
        let mut i = lock(&self.inner);
        Ok(match what {
            VoiceStep::Pause => {
                i.st.pause_ms = [1000, 1500, 2000, 3000].iter().copied().find(|p| *p > i.st.pause_ms).unwrap_or(1000);
                i.st.pause_ms.to_string()
            }
            VoiceStep::Speed => {
                i.st.speed_pct = [75, 100, 125, 150, 200].iter().copied().find(|p| *p > i.st.speed_pct).unwrap_or(75);
                i.st.speed_pct.to_string()
            }
            VoiceStep::Highlight => {
                let all = ["Sentence + word", "Sentence only", "Off"];
                let at = all.iter().position(|a| *a == i.st.highlight).unwrap_or(0);
                i.st.highlight = all[(at + 1) % 3].into();
                i.st.highlight.clone()
            }
        })
    }
    fn engine_form(&self, stt: bool) -> EngineForm {
        // speech to text has no guessed address: nothing is prefilled until a server was found or the person types one
        EngineForm { kind: 0, target: if stt { String::new() } else { "http://127.0.0.1:8000/v1/audio/speech".into() }, model: String::new(), extra: String::new(), has_key: false }
    }
    fn start_detect_stt(&self) -> Result<(), String> {
        refused(&self.refusal)?;
        let mut i = lock(&self.inner);
        i.detect_started += 1;
        i.detect_pending = true;
        Ok(())
    }
    fn take_detected_stt(&self) -> Option<Vec<SttFound>> {
        let mut i = lock(&self.inner);
        if !i.detect_pending || i.detect_hold {
            return None;
        }
        i.detect_pending = false;
        Some(i.detected.clone())
    }
    fn save_engine(&self, d: &EngineDraft) -> Result<String, String> {
        refused(&self.refusal)?;
        if d.kind < 2 && d.target.trim().is_empty() {
            return Err("Type the engine's address or command.".into());
        }
        if d.kind == 0 && !d.target.starts_with("http") {
            return Err("The address must start with http:// or https://".into());
        }
        let mut i = lock(&self.inner);
        if !d.key.is_empty() {
            i.keys.push(d.key.expose().to_string());
        }
        i.drafts.push((d.stt, d.kind, d.target.clone(), d.model.clone()));
        let words = ["HTTP endpoint", "local command", "browser voice"][d.kind.min(2)].to_string();
        if d.stt {
            i.st.stt = words;
        } else {
            i.st.tts = words;
        }
        Ok(format!("{} engine saved.", if d.stt { "Speech-to-text" } else { "Text-to-speech" }))
    }
    fn clear_engine(&self, stt: bool) -> Result<String, String> {
        refused(&self.refusal)?;
        let mut i = lock(&self.inner);
        if stt {
            i.st.stt = "none".into();
        } else {
            i.st.tts = "none".into();
        }
        Ok(format!("{} cleared.", if stt { "Speech-to-text" } else { "Text-to-speech" }))
    }
    fn save_commands(&self, record: &str, play: &str) -> Result<String, String> {
        refused(&self.refusal)?;
        if record.trim().is_empty() || play.trim().is_empty() {
            return Err("Both commands are needed.".into());
        }
        let mut i = lock(&self.inner);
        i.st.record_cmd = record.into();
        i.st.play_cmd = play.into();
        Ok("Saved the microphone and speaker commands.".into())
    }
    fn start_test(&self, t: VoiceTest) -> Result<(), String> {
        refused(&self.refusal)?;
        self.core.start(match t {
            VoiceTest::Mic => "listening to the microphone",
            VoiceTest::Speaker => "playing a test tone",
            VoiceTest::Stt => "say something",
        })?;
        lock(&self.inner).tests.push(t);
        Ok(())
    }
    fn host_speech(&self, lang: usize) -> HostSpeech {
        let i = lock(&self.inner);
        let s = &i.speech;
        let l = SPEECH_LANGS[lang % SPEECH_LANGS.len()];
        let engines = s
            .engines
            .iter()
            .map(|(id, ok)| HostEngine { id: id.clone(), label: id.clone(), usable: *ok, line: if *ok { format!("{} voices \u{b7} speaks {l} \u{b7} can save audio", s.voices.len()) } else { "not installed".into() }, chosen: s.chosen.as_deref() == Some(id.as_str()) })
            .collect();
        HostSpeech {
            enabled: true,
            scanning: false,
            engines,
            lang: l.into(),
            engine: s.chosen.clone().map_or("automatic".into(), |c| c),
            voice: s.voice.clone().unwrap_or_else(|| "automatic".into()),
            voices: s.voices.len(),
            sentence: format!("This is a test sentence in {l}."),
            helper: s.helper.clone(),
        }
    }
    fn recheck_engines(&self) -> Result<String, String> {
        refused(&self.refusal)?;
        lock(&self.inner).speech.rechecks += 1;
        Ok("Looking for speech engines again.".into())
    }
    fn cycle_engine(&self, _lang: usize) -> Result<String, String> {
        refused(&self.refusal)?;
        if !self.is_admin() {
            return Err("Only an administrator changes the voice engines.".into());
        }
        let mut i = lock(&self.inner);
        let usable: Vec<String> = i.speech.engines.iter().filter(|e| e.1).map(|e| e.0.clone()).collect();
        let next = match &i.speech.chosen {
            None => usable.first().cloned(),
            Some(c) => usable.iter().position(|u| u == c).and_then(|p| usable.get(p + 1).cloned()),
        };
        i.speech.chosen = next.clone();
        i.speech.voice = None;
        Ok(format!("Text to speech: {}.", next.unwrap_or_else(|| "automatic".into())))
    }
    fn cycle_voice(&self, _lang: usize) -> Result<String, String> {
        refused(&self.refusal)?;
        if !self.is_admin() {
            return Err("Only an administrator changes the voice engines.".into());
        }
        let mut i = lock(&self.inner);
        if i.speech.chosen.is_none() {
            return Err("The voice is part of the engine's own settings; choose an engine of this computer (Engine) to pick its voices.".into());
        }
        let voices = i.speech.voices.clone();
        let next = match &i.speech.voice {
            None => voices.first().cloned(),
            Some(c) => voices.iter().position(|u| u == c).and_then(|p| voices.get(p + 1).cloned()),
        };
        i.speech.voice = next.clone();
        Ok(format!("Text to speech: voice {}.", next.unwrap_or_else(|| "automatic".into())))
    }
    fn start_speak_test(&self, lang: usize) -> Result<(), String> {
        refused(&self.refusal)?;
        let l = SPEECH_LANGS[lang % SPEECH_LANGS.len()];
        if !lock(&self.inner).st.may_use && !self.is_admin() {
            return Err("Voice is not enabled for your account.".into());
        }
        self.core.start("speaking")?;
        lock(&self.inner).speech.spoken.push(l.into());
        Ok(())
    }
    fn toggle_helper(&self) -> Result<String, String> {
        refused(&self.refusal)?;
        let mut i = lock(&self.inner);
        let Some(h) = i.speech.helper.clone() else { return Err("This build has no voice helper.".into()) };
        if h == "not open" {
            i.speech.helper = Some("waiting for the browser".into());
            Ok("Opening the voice helper in your browser. Click the button on that page once to allow sound.".into())
        } else {
            i.speech.helper = Some("not open".into());
            Ok("Voice helper disconnected.".into())
        }
    }
}

// ---- Wake phrase ------------------------------------------------------------------------------------------------------------------------

/// What the wake phrase page shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WakeState {
    pub wake_on: bool,
    /// My IYAKKI is on (nothing listens otherwise).
    pub my_on: bool,
    pub muted: bool,
    /// Why no wake model is there (None: there is one).
    pub no_model: Option<String>,
    /// Why the listener is paused right now (None: it listens).
    pub paused: Option<String>,
    /// 0 low, 1 normal, 2 high.
    pub sensitivity: u8,
    pub confirm_on: bool,
    /// The counts of the second check, in words.
    pub counts: String,
    pub cloud_stream: bool,
    pub spoken_approvals: bool,
    /// Confirm by voice: 0 off, 1 low-risk actions only (the default), 2 all ordinary actions.
    pub confirm_voice: u8,
    pub echo_cancel: bool,
    /// Stop listening after being idle for this many seconds (0 never) and whether "never" was confirmed once.
    pub idle_s: u32,
    pub idle_never_ok: bool,
}

/// The switches of the wake phrase page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WakeSwitch {
    Wake,
    Confirm,
    CloudStream,
    SpokenApprovals,
    EchoCancel,
}

pub trait WakePort: AreaPort {
    fn state(&self) -> WakeState;
    /// Set a switch; the reason it is refused (no wake model, My IYAKKI off ...).
    fn set(&self, what: WakeSwitch, on: bool) -> Result<(), String>;
    /// Go to the next sensitivity (low, normal, high); the new number.
    fn next_sensitivity(&self) -> Result<u8, String>;
    /// Go round Confirm by voice (low-risk only, all ordinary, off); the new number (0 off, 1 low, 2 all).
    fn next_confirm_voice(&self) -> Result<u8, String> {
        Err("Confirm by voice cannot be changed here.".into())
    }
    /// Go round the idle timeout (30 seconds, 1 minute, 5 minutes, never); the new seconds (0 = never). "Never" is refused with [`NEEDS_CONFIRM`] until
    /// `confirmed` (or an earlier confirmation was saved).
    fn next_idle(&self, _confirmed: bool) -> Result<u32, String> {
        Err("The idle timeout cannot be changed here.".into())
    }
}

/// The refusal that means "ask the person once, then call again with `confirmed`".
pub const NEEDS_CONFIRM: &str = "needs confirmation";

/// The idle timeout that follows `s` in the circle 30, 60, 300, never.
pub fn idle_after(s: u32) -> u32 {
    match s {
        30 => 60,
        60 => 300,
        300 => 0,
        _ => 30,
    }
}

/// The in-memory wake port: everything off.
#[derive(Clone)]
pub struct MemWake {
    core: MemCore,
    inner: Arc<Mutex<WakeState>>,
    refusal: Arc<Mutex<Option<String>>>,
}

impl MemWake {
    pub fn new(admin: bool) -> MemWake {
        let st = WakeState { wake_on: false, my_on: true, muted: false, no_model: None, paused: None, sensitivity: 1, confirm_on: false, counts: "0 wakes checked".into(), cloud_stream: false, spoken_approvals: false, confirm_voice: 1, echo_cancel: false, idle_s: 60, idle_never_ok: false };
        MemWake { core: MemCore::new(admin), inner: Arc::new(Mutex::new(st)), refusal: Default::default() }
    }
    pub fn now(&self) -> WakeState {
        lock(&self.inner).clone()
    }
    pub fn edit(&self, f: impl FnOnce(&mut WakeState)) {
        f(&mut lock(&self.inner));
    }
    pub fn audited(&self) -> Vec<(String, String)> {
        self.core.audited()
    }
    pub fn refuse(&self, why: Option<&str>) {
        *lock(&self.refusal) = why.map(String::from);
    }
}

impl AreaPort for MemWake {
    fn is_admin(&self) -> bool {
        self.core.admin
    }
    fn audit(&self, a: &str, d: &str) {
        lock(&self.core.audit).push((a.into(), d.into()));
    }
}

impl WakePort for MemWake {
    fn state(&self) -> WakeState {
        lock(&self.inner).clone()
    }
    fn set(&self, what: WakeSwitch, on: bool) -> Result<(), String> {
        refused(&self.refusal)?;
        let mut i = lock(&self.inner);
        if what == WakeSwitch::Wake && on {
            if let Some(why) = &i.no_model {
                return Err(why.clone());
            }
            if !i.my_on {
                return Err("Turn on My IYAKKI first (Voice tile, Assistant tab).".into());
            }
        }
        match what {
            WakeSwitch::Wake => i.wake_on = on,
            WakeSwitch::Confirm => i.confirm_on = on,
            WakeSwitch::CloudStream => i.cloud_stream = on,
            WakeSwitch::SpokenApprovals => i.spoken_approvals = on,
            WakeSwitch::EchoCancel => i.echo_cancel = on,
        }
        Ok(())
    }
    fn next_sensitivity(&self) -> Result<u8, String> {
        refused(&self.refusal)?;
        let mut i = lock(&self.inner);
        i.sensitivity = (i.sensitivity.min(2) + 1) % 3;
        Ok(i.sensitivity)
    }
    fn next_confirm_voice(&self) -> Result<u8, String> {
        refused(&self.refusal)?;
        let mut i = lock(&self.inner);
        i.confirm_voice = match i.confirm_voice {
            1 => 2,
            2 => 0,
            _ => 1,
        };
        Ok(i.confirm_voice)
    }
    fn next_idle(&self, confirmed: bool) -> Result<u32, String> {
        refused(&self.refusal)?;
        let mut i = lock(&self.inner);
        let n = idle_after(i.idle_s);
        if n == 0 && !i.idle_never_ok && !confirmed {
            return Err(NEEDS_CONFIRM.into());
        }
        if n == 0 {
            i.idle_never_ok = true;
        }
        i.idle_s = n;
        Ok(n)
    }
}

// ---- Gemini voice -----------------------------------------------------------------------------------------------------------------------

/// The person's yes to sending the microphone to Google.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LiveConsent {
    Given(String),
    OtherTier(String),
    Missing,
}

/// What the Gemini voice page shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GvState {
    pub enabled: bool,
    pub consent: LiveConsent,
    /// Gemini speaks (true) or this computer's voice does (false).
    pub gemini_speaks: bool,
    pub session_secs: u32,
    pub idle_secs: u32,
    pub day_cap_secs: u32,
    pub spoken_cap_chars: u32,
    /// The language code ("" automatic).
    pub language: String,
    /// The start shortcut as a name (`Super+V`).
    pub shortcut: String,
    pub wake_handoff: bool,
    /// The Gemini key is stored (the Models page keeps it).
    pub key_stored: bool,
    /// A session is open now (the microphone is open).
    pub session_open: bool,
    /// Latency and cost guide, in words.
    pub meter: String,
    /// The text of the consent card.
    pub card: String,
}

/// One change of the Gemini voice assistant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GvChange {
    Enabled(bool),
    GeminiSpeaks(bool),
    SessionSecs(u32),
    IdleSecs(u32),
    DayCap(u32),
    SpokenCap(u32),
    Language(String),
    Shortcut(String),
    WakeHandoff(bool),
}

pub trait GeminiVoicePort: AreaPort {
    fn state(&self) -> GvState;
    /// The languages Gemini may be told: (code, name).
    fn languages(&self) -> Vec<(String, String)>;
    /// The start shortcuts offered, as names.
    fn shortcuts(&self) -> Vec<String>;
    /// The key that really starts a session (on an Apple keyboard the stored default `Super+V` is `Ctrl+Alt+V`).
    fn key_in_force(&self) -> String {
        self.state().shortcut
    }
    /// The words under the Start key row: the key in force and, on an Apple keyboard, why it is not Super+V.
    fn key_help(&self) -> String {
        "Starts a session; Esc ends it.".to_string()
    }
    fn apply(&self, c: &GvChange) -> Result<(), String>;
    /// The person's yes to sending the microphone to Google while a session is open.
    fn give_consent(&self) -> Result<String, String>;
    fn revoke_consent(&self) -> Result<String, String>;
    /// Close the microphone and any open session at once; whether one was open.
    fn stop_now(&self) -> bool;
}

/// The in-memory Gemini voice port: off, no yes.
#[derive(Clone)]
pub struct MemGeminiVoice {
    core: MemCore,
    inner: Arc<Mutex<GvState>>,
    refusal: Arc<Mutex<Option<String>>>,
    stops: Arc<Mutex<u32>>,
    mac: Arc<Mutex<bool>>,
}

impl MemGeminiVoice {
    pub fn new(admin: bool) -> MemGeminiVoice {
        let st = GvState { enabled: false, consent: LiveConsent::Missing, gemini_speaks: false, session_secs: 300, idle_secs: 20, day_cap_secs: 1800, spoken_cap_chars: 600, language: String::new(), shortcut: "Super+V".into(), wake_handoff: false, key_stored: true, session_open: false, meter: "No session today.".into(), card: "While a session is open your microphone goes to Google. Google may use it according to its terms.".into() };
        MemGeminiVoice { core: MemCore::new(admin), inner: Arc::new(Mutex::new(st)), refusal: Default::default(), stops: Default::default(), mac: Default::default() }
    }
    /// Pretend an Apple keyboard is the one in use (the real port reads the input profile).
    pub fn set_mac_keyboard(&self, on: bool) {
        *lock(&self.mac) = on;
    }
    pub fn now(&self) -> GvState {
        lock(&self.inner).clone()
    }
    pub fn edit(&self, f: impl FnOnce(&mut GvState)) {
        f(&mut lock(&self.inner));
    }
    pub fn stops(&self) -> u32 {
        *lock(&self.stops)
    }
    pub fn audited(&self) -> Vec<(String, String)> {
        self.core.audited()
    }
    pub fn refuse(&self, why: Option<&str>) {
        *lock(&self.refusal) = why.map(String::from);
    }
}

impl AreaPort for MemGeminiVoice {
    fn is_admin(&self) -> bool {
        self.core.admin
    }
    fn audit(&self, a: &str, d: &str) {
        lock(&self.core.audit).push((a.into(), d.into()));
    }
}

impl GeminiVoicePort for MemGeminiVoice {
    fn state(&self) -> GvState {
        lock(&self.inner).clone()
    }
    fn languages(&self) -> Vec<(String, String)> {
        [("en-US", "English (US)"), ("hi-IN", "Hindi"), ("ta-IN", "Tamil")].iter().map(|(c, n)| (c.to_string(), n.to_string())).collect()
    }
    fn key_in_force(&self) -> String {
        let s = lock(&self.inner).shortcut.clone();
        if *lock(&self.mac) && s == "Super+V" { "Ctrl+Alt+V".to_string() } else { s }
    }
    fn key_help(&self) -> String {
        let key = self.key_in_force();
        let note = if !*lock(&self.mac) { "" } else if lock(&self.inner).shortcut == "Super+V" { " On Mac keyboards Command is Super; Super+V is paste there, so the default is Ctrl+Alt+V (Control+Option+V). Pick another name to change it." } else { " On Mac keyboards Command is Super and Command+V is paste, so a Super-only name does nothing there; Ctrl+Alt+V is the default." };
        format!("{key} starts a session; Esc ends it. Press K for the next name.{note}")
    }
    fn shortcuts(&self) -> Vec<String> {
        ["Super+V", "Super+G", "Ctrl+Alt+V"].iter().map(|s| s.to_string()).collect()
    }
    fn apply(&self, c: &GvChange) -> Result<(), String> {
        refused(&self.refusal)?;
        let mut i = lock(&self.inner);
        match c {
            GvChange::Enabled(v) => i.enabled = *v,
            GvChange::GeminiSpeaks(v) => i.gemini_speaks = *v,
            GvChange::SessionSecs(v) => i.session_secs = *v,
            GvChange::IdleSecs(v) => i.idle_secs = *v,
            GvChange::DayCap(v) => i.day_cap_secs = *v,
            GvChange::SpokenCap(v) => i.spoken_cap_chars = *v,
            GvChange::Language(v) => i.language = v.clone(),
            GvChange::Shortcut(v) => i.shortcut = v.clone(),
            GvChange::WakeHandoff(v) => i.wake_handoff = *v,
        }
        Ok(())
    }
    fn give_consent(&self) -> Result<String, String> {
        refused(&self.refusal)?;
        lock(&self.inner).consent = LiveConsent::Given("2026-11-27".into());
        Ok("Your yes is kept.".into())
    }
    fn revoke_consent(&self) -> Result<String, String> {
        refused(&self.refusal)?;
        lock(&self.inner).consent = LiveConsent::Missing;
        Ok("Your yes is taken back.".into())
    }
    fn stop_now(&self) -> bool {
        *lock(&self.stops) += 1;
        let mut i = lock(&self.inner);
        let was = i.session_open;
        i.session_open = false;
        was
    }
}

// ---- Alexa ------------------------------------------------------------------------------------------------------------------------------

/// What the Alexa page shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlexaState {
    /// The owner has put an Alexa Voice Service product on this computer.
    pub configured: bool,
    pub enabled: bool,
    /// The date of the person's yes (None: not given).
    pub consent: Option<String>,
    /// The status in words.
    pub status: String,
    /// The text of the consent card.
    pub card: String,
}

pub trait AlexaPort: AreaPort {
    fn state(&self) -> AlexaState;
    fn set_enabled(&self, on: bool) -> Result<(), String>;
    /// The person's yes to sending their voice to Amazon during a turn they start; refused when nothing is configured.
    fn give_consent(&self) -> Result<(), String>;
    fn revoke_consent(&self) -> Result<(), String>;
}

/// The in-memory Alexa port: configured, off, no yes.
#[derive(Clone)]
pub struct MemAlexa {
    core: MemCore,
    inner: Arc<Mutex<AlexaState>>,
    refusal: Arc<Mutex<Option<String>>>,
}

impl MemAlexa {
    pub fn new(admin: bool) -> MemAlexa {
        let st = AlexaState { configured: true, enabled: false, consent: None, status: "Off. Nothing is sent to Amazon.".into(), card: "During an Alexa turn your voice goes to Amazon. Amazon's assistant is not IYAKKI's.".into() };
        MemAlexa { core: MemCore::new(admin), inner: Arc::new(Mutex::new(st)), refusal: Default::default() }
    }
    pub fn now(&self) -> AlexaState {
        lock(&self.inner).clone()
    }
    pub fn edit(&self, f: impl FnOnce(&mut AlexaState)) {
        f(&mut lock(&self.inner));
    }
    pub fn audited(&self) -> Vec<(String, String)> {
        self.core.audited()
    }
    pub fn refuse(&self, why: Option<&str>) {
        *lock(&self.refusal) = why.map(String::from);
    }
}

impl AreaPort for MemAlexa {
    fn is_admin(&self) -> bool {
        self.core.admin
    }
    fn audit(&self, a: &str, d: &str) {
        lock(&self.core.audit).push((a.into(), d.into()));
    }
}

impl AlexaPort for MemAlexa {
    fn state(&self) -> AlexaState {
        lock(&self.inner).clone()
    }
    fn set_enabled(&self, on: bool) -> Result<(), String> {
        refused(&self.refusal)?;
        lock(&self.inner).enabled = on;
        Ok(())
    }
    fn give_consent(&self) -> Result<(), String> {
        refused(&self.refusal)?;
        let mut i = lock(&self.inner);
        if !i.configured {
            return Err("Alexa is not available: the owner has not put an Alexa Voice Service product on this computer.".into());
        }
        i.consent = Some("2026-11-27".into());
        Ok(())
    }
    fn revoke_consent(&self) -> Result<(), String> {
        refused(&self.refusal)?;
        lock(&self.inner).consent = None;
        Ok(())
    }
}
