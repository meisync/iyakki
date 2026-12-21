//! The core-owned audio objects of a connection (F-SDK-6710, F-SDK-6729, F-SDK-6731; design: docs/development/CORE-OWNED-AUDIO.md, settled 2026-12-01, D-CA2-5).
//!
//! Three objects, all per connection and all acting for the account signed in on it. The screen sends WORDS and short numbers; the core opens the
//! speaker and the microphone, picks the programs from its own saved settings and tells the screen only words and status. Never raw audio.
//!
//! * `CorePlayback` (root call `core_playback`): `speak(text, voice, speed, lang)` says a text on the core's speaker; status, pause, resume, stop.
//! * `CoreStoryReader` (root call `core_story_reader`): the reader of TALES, the lesson page and the chat answer reader. `start(chunks, from, open, voice,
//!   speed, lang)` replaces `StoryFacet::new_reader` + `command_sink` + `reading_synth` of the screen: the synth and the sink are built here from the
//!   core's own settings. The snapshot (status word, piece, word to highlight) comes from the core's clock.
//! * `CoreRecording` (root call `core_recording`): the microphone, behind the person's card. `start(purpose)` is refused unless the account's `voice` policy is
//!   on, the microphone is not muted, and the person answered the card (`approve(purpose)`) for that purpose in this session; `stop(id)` returns the TRANSCRIPT
//!   as words (the core runs the speech to text), never the recording.
//!
//! The rules, kept in this one file (the screen's own words are not trusted):
//! * Who: nobody signed in is refused in words; `voice` off in the account's policy is refused ("not allowed"); a reading or recording belongs to the account that
//!   started it and ends when that account is no longer the one of the connection, when the object is let go, or when the connection ends.
//! * One speaker, one microphone, machine-wide (D-CA-4 of CORE-OWNED-AUDIO.md): while another account's reading is active, or another account holds the
//!   microphone, a request is refused in words ("another account is using the speaker"). The same account taking the speaker again from a new connection
//!   takes it over (the old reading is stopped by its own object next time it is asked; the speaker is one).
//! * Words: the voice is a NAME (at most 64 characters of letters, digits and `. _ : -`, never a path), speed is clamped to 0.5 to 2.0 (a number that is not a
//!   number is 1.0), the language is a short tag, a text is at most 64 KiB, a list of pieces at most 4000 pieces and 1 MiB of text in all (also after `append`).
//! * The play command, the recording command and the engine are the core's saved settings; the screen cannot name one (`command_sink`'s argument is dropped).
//!   The browser voice is spoken by the screen itself (CORE-OWNED-AUDIO.md, question 6): the core answers in words that it is not its to speak.
//! * The card for the microphone: the screen shows it and reports the person's tap with `approve(purpose)` (the ticket pattern of served_login.rs: it does not
//!   make the screen trustworthy, it makes the approval a separate, audited, bounded act). `dictation`: kept until the object is let go (the session);
//!   `assistant`: ten minutes. Any other purpose is refused. A restart keeps nothing.
//! * Audit, one line per start and per stop, NAMES only: the account, the object, the engine id, the purpose word and the outcome. Never the text spoken, the
//!   transcript, a path, a key or a server address.
//!
//! How to remove: delete this file, its tests, the `audio` field of `ServedParts`, the root chain line in `served_person.rs` and the program's wiring of
//! `RemoteStoryFacet` in `agent_api.rs`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use iyakki_agent_api::{HelpersB7, StoryFacet};
use iyakki_shared::story::{Chunk, Sink, Snapshot, Status, StoryReader, Synth};
use iyakki_shared::voice::{SpeakOpts, SpeechEngine, VoiceSettings};
use iyakki_voice_model::dictstream::StreamEvent;
use iyakki_voice_model::voicedesk::{pick_mic, Capture};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE_PLAYBACK: &str = "CorePlayback";
const IFACE_READER: &str = "CoreStoryReader";
const IFACE_RECORDING: &str = "CoreRecording";

/// The most text one `speak` call takes.
pub const MAX_SPEAK_BYTES: usize = 64 * 1024;
/// The most pieces and the most text a reading holds in all.
pub const MAX_CHUNKS: usize = 4000;
pub const MAX_READ_BYTES: usize = 1024 * 1024;
/// The longest recording the core makes, seconds.
pub const MAX_RECORD_SECS: usize = 120;
/// How long the card of a purpose other than dictation holds.
pub const CARD_HOLD_MS: u64 = 10 * 60 * 1000;
/// The longest transcript the core hands back.
const MAX_TRANSCRIPT: usize = 64 * 1024;
const MAX_NOTE: usize = 2048;

const NOT_ALLOWED: &str = "Your account may not use voice.";
const BROWSER_VOICE: &str = "The browser voice is spoken by the screen itself; the core does not play it.";
const SPEAKER_BUSY: &str = "Another account is using the speaker.";
const MIC_BUSY: &str = "Another account is using the microphone.";
const MUTED: &str = "The microphone is muted. Unmute it in Settings > Voice first.";
const NO_CARD: &str = "The microphone card has not been answered for this purpose yet.";

// ---------------------------------------------------------------------------------------------------------------------------- what the core brings

/// The core's own services this file needs (the real ones are `ServicesHandle`; a test gives made-up ones).
pub trait AudioEnv: Send + Sync {
    /// The core's saved voice settings (the engine, the play command, the record command, the mute).
    fn voice_settings(&self) -> VoiceSettings;
    /// The synth of the core's engine for a choice of voice, speed and language.
    fn reading_synth(&self, opts: SpeakOpts) -> Arc<dyn Synth>;
    /// Speech to text of what was recorded (16 kHz mono).
    fn transcribe(&self, pcm: &[i16]) -> Result<String, String>;
}

/// The real thing: the core's services handle.
pub struct SvcEnv(pub Arc<dyn iyakki_agent_api::ServicesHandle>);

impl AudioEnv for SvcEnv {
    fn voice_settings(&self) -> VoiceSettings {
        self.0.voice_settings()
    }
    fn reading_synth(&self, opts: SpeakOpts) -> Arc<dyn Synth> {
        self.0.reading_synth(opts)
    }
    fn transcribe(&self, pcm: &[i16]) -> Result<String, String> {
        self.0.transcribe_samples(pcm)
    }
}

/// Who holds the one speaker and the one microphone of the machine (every connection shares one gate).
#[derive(Default)]
pub struct Gate {
    state: Mutex<GateState>,
}

#[derive(Default)]
struct GateState {
    next: u64,
    speaker: Option<Claim>,
    mic: Option<Claim>,
}

struct Claim {
    id: u64,
    account: String,
    /// Whether the holder still makes sound (a finished reading frees the speaker without being asked).
    active: Arc<dyn Fn() -> bool + Send + Sync>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Gate {
    /// Take the speaker for `account`. Refused in words while another account's reading is still active.
    pub fn claim_speaker(&self, account: &str, active: Arc<dyn Fn() -> bool + Send + Sync>) -> Result<u64, String> {
        let mut s = lock(&self.state);
        if let Some(c) = &s.speaker {
            if c.account != account && (c.active)() {
                return Err(SPEAKER_BUSY.into());
            }
        }
        s.next += 1;
        let id = s.next;
        s.speaker = Some(Claim { id, account: account.to_string(), active });
        Ok(id)
    }

    pub fn release_speaker(&self, id: u64) {
        let mut s = lock(&self.state);
        if s.speaker.as_ref().is_some_and(|c| c.id == id) {
            s.speaker = None;
        }
    }

    /// Take the microphone for `account` (one user at a time; a holder that is no longer recording gives way).
    pub fn claim_mic(&self, account: &str, active: Arc<dyn Fn() -> bool + Send + Sync>) -> Result<u64, String> {
        let mut s = lock(&self.state);
        if let Some(c) = &s.mic {
            if (c.active)() {
                return Err(if c.account == account { "You are already recording.".to_string() } else { MIC_BUSY.to_string() });
            }
        }
        s.next += 1;
        let id = s.next;
        s.mic = Some(Claim { id, account: account.to_string(), active });
        Ok(id)
    }

    pub fn release_mic(&self, id: u64) {
        let mut s = lock(&self.state);
        if s.mic.as_ref().is_some_and(|c| c.id == id) {
            s.mic = None;
        }
    }
}

/// What the composition root gives the core for the audio objects: the core's own services, the helpers that open the devices, the story reader factory and
/// the one gate. A made-up one is given by tests (`with_audio` of the roots).
#[derive(Clone)]
pub struct AudioOf {
    pub env: Arc<dyn AudioEnv>,
    pub helpers: Arc<dyn HelpersB7>,
    pub story: Arc<dyn StoryFacet>,
    pub gate: Arc<Gate>,
    /// The clock of the card's hold, milliseconds (a manual one in tests).
    pub now_ms: Arc<dyn Fn() -> u64 + Send + Sync>,
    /// Where a recording in progress is entered so that a sign-out cuts it (D-SESSION-END; the agent's `core-recording` hook stops this set). The
    /// process-wide one in the product, a private one in a test.
    pub recording_stops: &'static iyakki_shared::sessionend::StopSet,
}

impl AudioOf {
    pub fn new(env: Arc<dyn AudioEnv>, helpers: Arc<dyn HelpersB7>, story: Arc<dyn StoryFacet>) -> AudioOf {
        let t0 = Instant::now();
        AudioOf { env, helpers, story, gate: Arc::new(Gate::default()), now_ms: Arc::new(move || t0.elapsed().as_millis() as u64), recording_stops: &iyakki_shared::sessionend::CORE_RECORDING_STOPS }
    }

    /// Share the machine's one gate (the composition root gives every connection the same one).
    pub fn with_gate(mut self, gate: Arc<Gate>) -> AudioOf {
        self.gate = gate;
        self
    }
}

// ---------------------------------------------------------------------------------------------------------------------------- the words

/// A voice name as the core accepts it: letters, digits and `. _ : -`, at most 64, never a path. Empty is no choice.
pub fn clean_voice(w: &str) -> Result<Option<String>, String> {
    if w.is_empty() {
        return Ok(None);
    }
    if w.len() > 64 || w.contains("..") || !w.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '-')) {
        return Err("That is not a voice name.".into());
    }
    Ok(Some(w.to_string()))
}

/// A language tag as the core accepts it (`ta-IN`): letters, digits and `-`, at most 16. Empty is no choice.
pub fn clean_lang(w: &str) -> Result<Option<String>, String> {
    if w.is_empty() {
        return Ok(None);
    }
    if w.len() > 16 || !w.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("That is not a language tag.".into());
    }
    Ok(Some(w.to_string()))
}

/// A speed in the range the core allows; anything that is not a number is the normal speed.
pub fn clamp_speed(s: f32) -> f32 {
    if s.is_nan() {
        1.0
    } else {
        s.clamp(0.5, 2.0)
    }
}

/// The engine as a word for the audit (never an address or a command).
pub fn engine_id(e: Option<&SpeechEngine>) -> String {
    match e {
        None => "none".into(),
        Some(SpeechEngine::Http { .. }) => "http".into(),
        Some(SpeechEngine::Command { .. }) => "command".into(),
        Some(SpeechEngine::Browser) => "browser".into(),
        Some(SpeechEngine::Host { engine, .. }) => engine.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')).take(32).collect(),
        Some(SpeechEngine::Gemini { .. }) => "gemini".into(),
    }
}

/// A status as two words.
pub fn status_words(s: &Status) -> (&'static str, String) {
    match s {
        Status::Idle => ("idle", String::new()),
        Status::Buffering => ("buffering", String::new()),
        Status::Playing => ("playing", String::new()),
        Status::Paused => ("paused", String::new()),
        Status::Done => ("done", String::new()),
        Status::Failed(why) => ("failed", cut(why, MAX_NOTE).to_string()),
    }
}

/// Two words as a status; a word this program does not know is a failure in words.
pub fn status_of(kind: &str, text: &str) -> Status {
    match kind {
        "idle" => Status::Idle,
        "buffering" => Status::Buffering,
        "playing" => Status::Playing,
        "paused" => Status::Paused,
        "done" => Status::Done,
        "failed" => Status::Failed(text.to_string()),
        other => Status::Failed(format!("the core answered a status this program does not know: {}", cut(other, 40))),
    }
}

fn cut(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut n = max;
    while !s.is_char_boundary(n) {
        n -= 1;
    }
    &s[..n]
}

/// The pieces of a reading, held to the bounds (the screen's list is not trusted).
pub fn clean_chunks(list: &[Chunk], already: (usize, usize)) -> Result<(usize, usize), String> {
    let bytes: usize = list.iter().map(|c| c.text.len()).sum();
    let (n, b) = (already.0 + list.len(), already.1 + bytes);
    if n > MAX_CHUNKS || b > MAX_READ_BYTES {
        return Err("That reading is longer than this core accepts.".into());
    }
    Ok((n, b))
}

/// What the page needs to draw the player, as numbers and words.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SnapWire {
    pub status: String,
    pub why: String,
    pub chunk: usize,
    pub unit: usize,
    pub range: (usize, usize),
    pub chunks: usize,
    pub fraction: f32,
    pub ready: usize,
    pub word: Option<(usize, usize)>,
    pub word_exact: bool,
    pub timing: iyakki_speechtime::TimingSource,
}

pub fn snap_to_wire(s: &Snapshot) -> SnapWire {
    let (status, why) = status_words(&s.status);
    SnapWire { status: status.into(), why, chunk: s.chunk, unit: s.unit, range: s.range, chunks: s.chunks, fraction: s.fraction, ready: s.ready, word: s.word, word_exact: s.word_exact, timing: s.timing }
}

pub fn snap_of_wire(w: &SnapWire) -> Snapshot {
    Snapshot { status: status_of(&w.status, &w.why), chunk: w.chunk, unit: w.unit, range: w.range, chunks: w.chunks, fraction: w.fraction, ready: w.ready, word: w.word, word_exact: w.word_exact, timing: w.timing }
}

// ---------------------------------------------------------------------------------------------------------------------------- the core's end

pub(crate) fn serve_audio_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    let make = |iface: &'static str| -> Result<Value, String> {
        let of = ServedParts::need(&root.parts.audio, "audio for a connection")?;
        let obj: Arc<dyn Served> = match iface {
            IFACE_PLAYBACK => Arc::new(PlaybackObj { reading: Reading::new(of, "playback") }),
            IFACE_READER => Arc::new(ReaderObj { reading: Reading::new(of, "story_reader") }),
            _ => Arc::new(RecordingObj::new(of)),
        };
        ser(&reg.add(Obj::Served(obj)))
    };
    Some(match method {
        "core_playback" => make(IFACE_PLAYBACK),
        "core_story_reader" => make(IFACE_READER),
        "core_recording" => make(IFACE_RECORDING),
        _ => return None,
    })
}

fn audit(reg: &Registry<'_>, object: &str, who: &str, what: &str) {
    if let Some(f) = reg.side().audit {
        f(&format!("audio.{object}"), &format!("{who} via the UI program: {what}"));
    }
}

/// The one reading of a connection (a playback or a story reader), with the checks both share.
struct Reading {
    of: AudioOf,
    object: &'static str,
    cur: Mutex<Option<Current>>,
    ids: AtomicU64,
}

struct Current {
    owner: String,
    reader: Arc<dyn StoryReader>,
    claim: u64,
    id: u64,
    totals: (usize, usize),
}

impl Reading {
    fn new(of: AudioOf, object: &'static str) -> Reading {
        Reading { of, object, cur: Mutex::new(None), ids: AtomicU64::new(0) }
    }

    /// End what reads now (the sound stops, the speaker is free).
    fn end(&self) {
        if let Some(c) = lock(&self.cur).take() {
            c.reader.stop();
            self.of.gate.release_speaker(c.claim);
        }
    }

    /// Start reading `chunks` for the account of the connection; the words are cleaned here, the choice of engine and the play command are the core's own.
    #[allow(clippy::too_many_arguments)]
    fn begin(&self, reg: &Registry<'_>, chunks: Vec<Chunk>, from: usize, open: bool, voice: &str, speed: f32, lang: &str) -> Result<u64, String> {
        let me = acting(reg)?;
        let r = self.begin_for(reg, &me, chunks, from, open, voice, speed, lang);
        let engine = engine_id(self.of.env.voice_settings().tts.as_ref());
        audit(reg, self.object, &me, &format!("start {engine} {}", match &r { Ok(_) => "ok".to_string(), Err(e) => format!("refused: {}", cut(e, 120)) }));
        r
    }

    #[allow(clippy::too_many_arguments)]
    fn begin_for(&self, reg: &Registry<'_>, me: &str, chunks: Vec<Chunk>, from: usize, open: bool, voice: &str, speed: f32, lang: &str) -> Result<u64, String> {
        if !reg.policy_of(me)?.voice {
            return Err(NOT_ALLOWED.into());
        }
        let voice = clean_voice(voice)?;
        let lang = clean_lang(lang)?;
        let speed = clamp_speed(speed);
        let totals = clean_chunks(&chunks, (0, 0))?;
        if chunks.is_empty() {
            return Err("There is nothing to read.".into());
        }
        let v = self.of.env.voice_settings();
        if matches!(v.tts, Some(SpeechEngine::Browser)) {
            return Err(BROWSER_VOICE.into());
        }
        // a new reading stops the old one of this connection first
        self.end();
        let reader = self.of.story.new_reader();
        let probe = reader.clone();
        let claim = self.of.gate.claim_speaker(me, Arc::new(move || probe.is_active()))?;
        let synth = self.of.env.reading_synth(SpeakOpts { voice: voice.clone(), speed, lang: lang.clone() });
        // the play command is the core's saved one: what the screen would have named is not asked
        let sink: Arc<dyn Sink> = self.of.helpers.command_sink(&v.play_cmd);
        let key = format!("core:{}:{speed:.2}:{}", voice.as_deref().unwrap_or(""), lang.as_deref().unwrap_or(""));
        reader.start(chunks, from, open, &key, synth, sink);
        // the browser's "Stop it" dialog names the reader as the holder of the speaker
        reader.announce_holder();
        let id = self.ids.fetch_add(1, Ordering::Relaxed) + 1;
        *lock(&self.cur) = Some(Current { owner: me.to_string(), reader, claim, id, totals });
        Ok(id)
    }

    /// The reader of this connection when the account of the connection is the one who started it; else the reading ends (a sign-out ends the sound).
    fn live(&self, reg: &Registry<'_>) -> Result<Option<(Arc<dyn StoryReader>, u64)>, String> {
        let me = acting(reg)?;
        let mut cur = lock(&self.cur);
        match cur.as_ref() {
            Some(c) if c.owner != me => {
                let c = cur.take().expect("checked above");
                c.reader.stop();
                self.of.gate.release_speaker(c.claim);
                Err("That reading belongs to another account.".into())
            }
            Some(c) => Ok(Some((c.reader.clone(), c.id))),
            None => Ok(None),
        }
    }

    fn stop(&self, reg: &Registry<'_>) -> Result<(), String> {
        let me = acting(reg)?;
        let had = lock(&self.cur).is_some();
        self.end();
        if had {
            audit(reg, self.object, &me, "stop ok");
        }
        Ok(())
    }

    fn append(&self, reg: &Registry<'_>, more: Vec<Chunk>) -> Result<(), String> {
        let Some((reader, _)) = self.live(reg)? else { return Err("Nothing is being read; start first.".into()) };
        let mut cur = lock(&self.cur);
        let totals = cur.as_ref().map(|c| c.totals).unwrap_or((0, 0));
        let new = clean_chunks(&more, totals)?;
        if let Some(c) = cur.as_mut() {
            c.totals = new;
        }
        drop(cur);
        reader.append(more);
        Ok(())
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        self.end();
    }
}

fn snapshot_of(reading: &Reading, reg: &Registry<'_>) -> Result<SnapWire, String> {
    Ok(match reading.live(reg)? {
        Some((r, _)) => snap_to_wire(&r.snapshot()),
        None => snap_to_wire(&Snapshot { status: Status::Idle, chunk: 0, unit: 0, range: (0, 0), chunks: 0, fraction: 0.0, ready: 0, word: None, word_exact: false, timing: Default::default() }),
    })
}

// ------------------------------------------------------------------------------------------------------------ CorePlayback

struct PlaybackObj {
    reading: Reading,
}

impl Served for PlaybackObj {
    fn iface(&self) -> &'static str {
        IFACE_PLAYBACK
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "speak" => {
                let (text, voice, speed, lang): (String, String, f32, String) = de(a)?;
                if text.len() > MAX_SPEAK_BYTES {
                    return Err("That text is longer than this core accepts.".into());
                }
                if text.trim().is_empty() {
                    return Err("There is nothing to say.".into());
                }
                let chunk = Chunk { unit: 0, start: 0, end: text.chars().count(), text };
                ser(&self.reading.begin(reg, vec![chunk], 0, false, &voice, speed, &lang)?)
            }
            "say_status" => {
                let (id,): (u64,) = de(a)?;
                Ok(match self.reading.live(reg)? {
                    Some((r, now)) if now == id => {
                        let (k, t) = status_words(&r.status());
                        json!([k, t, r.snapshot().chunk])
                    }
                    _ => json!(["idle", "that playback is over", 0]),
                })
            }
            "pause" | "resume" | "stop" => {
                let (id,): (u64,) = de(a)?;
                match self.reading.live(reg)? {
                    Some((r, now)) if now == id => match method {
                        "pause" => r.pause(),
                        "resume" => r.resume(),
                        _ => return ser(&self.reading.stop(reg).map(|_| true)?),
                    },
                    _ => return Err("That playback is over.".into()),
                }
                ser(&true)
            }
            other => Err(format!("{IFACE_PLAYBACK} has no call {other}")),
        }
    }
}

// ------------------------------------------------------------------------------------------------------------ CoreStoryReader

struct ReaderObj {
    reading: Reading,
}

impl Served for ReaderObj {
    fn iface(&self) -> &'static str {
        IFACE_READER
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let r = &self.reading;
        match method {
            "start" => {
                let (chunks, from, open, voice, speed, lang): (Vec<Chunk>, usize, bool, String, f32, String) = de(a)?;
                r.begin(reg, chunks, from, open, &voice, speed, &lang)?;
                ser(&true)
            }
            "append" => {
                let (more,): (Vec<Chunk>,) = de(a)?;
                r.append(reg, more)?;
                ser(&true)
            }
            "stop" => {
                r.stop(reg)?;
                ser(&true)
            }
            "close_input" | "pause" | "resume" => {
                let live = r.live(reg)?;
                if let Some((rd, _)) = live {
                    match method {
                        "close_input" => rd.close_input(),
                        "pause" => rd.pause(),
                        _ => rd.resume(),
                    }
                }
                ser(&true)
            }
            "seek" => {
                let (chunk,): (usize,) = de(a)?;
                if let Some((rd, _)) = r.live(reg)? {
                    rd.seek(chunk);
                }
                ser(&true)
            }
            "set_speed" => {
                let (s,): (f32,) = de(a)?;
                if let Some((rd, _)) = r.live(reg)? {
                    rd.set_speed(clamp_speed(s));
                }
                ser(&true)
            }
            "set_words" => {
                let (on,): (bool,) = de(a)?;
                if let Some((rd, _)) = r.live(reg)? {
                    rd.set_words(on);
                }
                ser(&true)
            }
            "is_active" => ser(&r.live(reg)?.is_some_and(|(rd, _)| rd.is_active())),
            "status" => {
                let (k, t) = r.live(reg)?.map(|(rd, _)| status_words(&rd.status())).unwrap_or(("idle", String::new()));
                ser(&(k, t))
            }
            "snapshot" => ser(&snapshot_of(r, reg)?),
            "timeline_note" => ser(&r.live(reg)?.map(|(rd, _)| cut(&rd.timeline_note(), MAX_NOTE).to_string()).unwrap_or_default()),
            "now_ms" => ser(&r.live(reg)?.map(|(rd, _)| rd.now_ms()).unwrap_or(0.0)),
            "level" => ser(&r.live(reg)?.map(|(rd, _)| rd.level()).unwrap_or(0.0)),
            other => Err(format!("{IFACE_READER} has no call {other}")),
        }
    }
}

// ------------------------------------------------------------------------------------------------------------ CoreRecording

/// A purpose the core records for; any other word is refused.
fn purpose_ok(p: &str) -> Result<&'static str, String> {
    match p {
        "dictation" => Ok("dictation"),
        "assistant" => Ok("assistant"),
        _ => Err("That is not a purpose the microphone is used for here.".into()),
    }
}

struct Rec {
    id: u64,
    owner: String,
    purpose: &'static str,
    capture: Box<dyn Capture>,
    claim: u64,
    /// The recording's place in the end-of-session set: a sign-out cuts it (see [`RecordingObj::cut_by_sign_out`]).
    _cut: Option<iyakki_shared::sessionend::StopGuard>,
}

struct RecordingObj {
    of: AudioOf,
    /// The purposes the person answered the card for: no end (the session) or the time it holds until.
    cards: Mutex<HashMap<&'static str, Option<u64>>>,
    rec: Arc<Mutex<Option<Rec>>>,
    ids: AtomicU64,
    /// The recording is on: what the gate asks.
    on: Arc<std::sync::atomic::AtomicBool>,
}

impl RecordingObj {
    fn new(of: AudioOf) -> RecordingObj {
        RecordingObj { of, cards: Mutex::new(HashMap::new()), rec: Arc::new(Mutex::new(None)), ids: AtomicU64::new(0), on: Arc::new(std::sync::atomic::AtomicBool::new(false)) }
    }

    fn card_ok(&self, purpose: &'static str) -> bool {
        match lock(&self.cards).get(purpose) {
            None => false,
            Some(None) => true,
            Some(Some(until)) => (self.of.now_ms)() < *until,
        }
    }

    /// Drop the capture without keeping a sample (a mute, a sign-out, a let-go).
    fn discard(&self) {
        if let Some(r) = lock(&self.rec).take() {
            let _ = r.capture.stop();
            self.of.gate.release_mic(r.claim);
            self.on.store(false, Ordering::SeqCst);
        }
    }

    /// The recording of the account of the connection; a different account ends it (no sample kept).
    fn live<'a>(&self, reg: &Registry<'_>, rec: &'a mut Option<Rec>) -> Result<Option<&'a mut Rec>, String> {
        let me = acting(reg)?;
        if rec.as_ref().is_some_and(|r| r.owner != me) {
            if let Some(r) = rec.take() {
                let _ = r.capture.stop();
                self.of.gate.release_mic(r.claim);
                self.on.store(false, Ordering::SeqCst);
            }
            return Err("That recording belongs to another account.".into());
        }
        Ok(rec.as_mut())
    }

    /// A mute ends a recording at once and keeps nothing.
    fn muted_now(&self) -> bool {
        self.of.env.voice_settings().my_muted
    }
}

impl Drop for RecordingObj {
    fn drop(&mut self) {
        self.discard();
    }
}

impl Served for RecordingObj {
    fn iface(&self) -> &'static str {
        IFACE_RECORDING
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "needs_card" => {
                let (purpose,): (String,) = de(a)?;
                acting(reg)?;
                ser(&!self.card_ok(purpose_ok(&purpose)?))
            }
            "approve" => {
                // the person tapped yes on the card the screen showed (the screen's report: audited, bounded, never carried over a restart)
                let (purpose,): (String,) = de(a)?;
                let me = acting(reg)?;
                let p = purpose_ok(&purpose)?;
                if !reg.policy_of(&me)?.voice {
                    audit(reg, "recording", &me, &format!("card {p} refused"));
                    return Err(NOT_ALLOWED.into());
                }
                let hold = if p == "dictation" { None } else { Some((self.of.now_ms)() + CARD_HOLD_MS) };
                lock(&self.cards).insert(p, hold);
                audit(reg, "recording", &me, &format!("card {p} ok"));
                ser(&true)
            }
            "start" => {
                let (purpose,): (String,) = de(a)?;
                let me = acting(reg)?;
                let r = self.start(reg, &me, &purpose);
                let p = purpose_ok(&purpose).unwrap_or("other");
                audit(reg, "recording", &me, &format!("start {p} {}", match &r { Ok(_) => "ok".to_string(), Err(e) => format!("refused: {}", cut(e, 120)) }));
                ser(&r?)
            }
            "start_stream" => {
                let (purpose,): (String,) = de(a)?;
                let me = acting(reg)?;
                let r = if purpose == "dictation" { self.start_with(reg, &me, &purpose, true) } else { Err("Only a dictation is turned into words as it goes.".to_string()) };
                let p = purpose_ok(&purpose).unwrap_or("other");
                audit(reg, "recording", &me, &format!("start {p} {}", match &r { Ok(_) => "ok".to_string(), Err(e) => format!("refused: {}", cut(e, 120)) }));
                ser(&r?)
            }
            "words" => {
                // the words that came since the last call: never waits for the engine, and only the account that recorded may ask
                let (id,): (u64,) = de(a)?;
                let mut guard = lock(&self.rec);
                let live = self.live(reg, &mut guard)?;
                let Some(r) = live.filter(|r| r.id == id) else { return ser(&Vec::<StreamEvent>::new()) };
                if self.muted_now() {
                    drop(guard);
                    self.discard();
                    return ser(&Vec::<StreamEvent>::new());
                }
                ser(&r.capture.take_words())
            }
            "finish" => {
                let (id,): (u64,) = de(a)?;
                let me = acting(reg)?;
                let taken = {
                    let mut guard = lock(&self.rec);
                    self.live(reg, &mut guard)?;
                    match guard.take() {
                        Some(r) if r.id == id => Some(r),
                        other => {
                            *guard = other;
                            None
                        }
                    }
                };
                let Some(r) = taken else { return Err("That recording is over.".into()) };
                self.of.gate.release_mic(r.claim);
                self.on.store(false, Ordering::SeqCst);
                let outcome = r.capture.finish_words();
                audit(reg, "recording", &me, &format!("stop {} {}", r.purpose, if outcome.is_ok() { "ok" } else { "failed" }));
                ser(&outcome?)
            }
            "mics" => {
                // the microphones the core lists, so the screen never calls a microphone missing that the core has (KI-3990)
                acting(reg)?;
                let Some(recorders) = self.of.helpers.system_recorders() else { return ser(&Vec::<(String, String, bool)>::new()) };
                ser(&recorders.mics().into_iter().map(|m| (m.id, m.label, m.usb)).collect::<Vec<_>>())
            }
            "product" => {
                acting(reg)?;
                ser(&self.of.helpers.system_recorders().map(|r| r.product()).unwrap_or_default())
            }
            "discard" => {
                // a microphone test: the sound is thrown away, never turned into text, never sent to a speech engine
                let (id,): (u64,) = de(a)?;
                let me = acting(reg)?;
                let taken = {
                    let mut guard = lock(&self.rec);
                    self.live(reg, &mut guard)?;
                    match guard.take() {
                        Some(r) if r.id == id => Some(r),
                        other => {
                            *guard = other;
                            None
                        }
                    }
                };
                let Some(r) = taken else { return Err("That recording is over.".into()) };
                self.of.gate.release_mic(r.claim);
                self.on.store(false, Ordering::SeqCst);
                let purpose = r.purpose;
                let _ = r.capture.stop();
                audit(reg, "recording", &me, &format!("discard {purpose}"));
                ser(&true)
            }
            "level" | "state" => {
                let (id,): (u64,) = de(a)?;
                let mut guard = lock(&self.rec);
                let live = self.live(reg, &mut guard)?;
                let Some(r) = live.filter(|r| r.id == id) else { return if method == "level" { ser(&0.0f32) } else { ser(&"none") } };
                if self.muted_now() {
                    drop(guard);
                    self.discard();
                    return if method == "level" { ser(&0.0f32) } else { ser(&"muted") };
                }
                if method == "level" {
                    ser(&r.capture.level().clamp(0.0, 1.0))
                } else {
                    let word = if r.capture.is_full() { "full" } else if !r.capture.is_alive() { "ended" } else { "recording" };
                    ser(&word)
                }
            }
            "stop" => {
                let (id,): (u64,) = de(a)?;
                let me = acting(reg)?;
                let taken = {
                    let mut guard = lock(&self.rec);
                    self.live(reg, &mut guard)?;
                    match guard.take() {
                        Some(r) if r.id == id => Some(r),
                        other => {
                            *guard = other;
                            None
                        }
                    }
                };
                let Some(r) = taken else { return Err("That recording is over.".into()) };
                self.of.gate.release_mic(r.claim);
                self.on.store(false, Ordering::SeqCst);
                let outcome = r.capture.stop().and_then(|pcm| self.of.env.transcribe(&pcm));
                audit(reg, "recording", &me, &format!("stop {} {}", r.purpose, if outcome.is_ok() { "ok" } else { "failed" }));
                let text = outcome?;
                ser(&cut(&text, MAX_TRANSCRIPT))
            }
            other => Err(format!("{IFACE_RECORDING} has no call {other}")),
        }
    }
}

impl RecordingObj {
    fn start(&self, reg: &Registry<'_>, me: &str, purpose: &str) -> Result<u64, String> {
        self.start_with(reg, me, purpose, false)
    }

    /// `streaming`: the dictation is cut at the person's pauses and read phrase by phrase on the core's own threads while the microphone stays on.
    fn start_with(&self, reg: &Registry<'_>, me: &str, purpose: &str, streaming: bool) -> Result<u64, String> {
        let p = purpose_ok(purpose)?;
        if !reg.policy_of(me)?.voice {
            return Err(NOT_ALLOWED.into());
        }
        if !self.card_ok(p) {
            return Err(NO_CARD.into());
        }
        if self.muted_now() {
            return Err(MUTED.into());
        }
        let Some(recorders) = self.of.helpers.system_recorders() else { return Err("This computer has no microphone the core can use.".into()) };
        let v = self.of.env.voice_settings();
        let mics = recorders.mics();
        let mic = pick_mic(&mics, &v.mic).ok_or_else(|| iyakki_shared::voicedesk::no_mic_text(&recorders.product()))?;
        let cmd = iyakki_shared::voicedesk::record_cmd_for(&v.record_cmd, Some(mic));
        // one recording per object, one microphone user machine-wide
        self.discard();
        let on = self.on.clone();
        let claim = self.of.gate.claim_mic(me, Arc::new(move || on.load(Ordering::SeqCst)))?;
        self.on.store(true, Ordering::SeqCst);
        match recorders.start(&cmd, MAX_RECORD_SECS) {
            Ok(capture) => {
                let capture: Box<dyn Capture> = if streaming && capture.keeps_sound() && !capture.streams() {
                    let env = self.of.env.clone();
                    let transcribe: iyakki_voice_model::dictstream::Transcribe = Arc::new(move |pcm: &[i16]| env.transcribe(pcm));
                    let cfg = iyakki_voice_model::dictstream::StreamCfg { pause_ms: v.chunk_pause_ms, max_secs: MAX_RECORD_SECS as u32, ..Default::default() };
                    Box::new(iyakki_voice_model::dictstream::Streamer::new(capture, cfg, transcribe).spawn())
                } else {
                    capture
                };
                let id = self.ids.fetch_add(1, Ordering::Relaxed) + 1;
                let slot = Arc::downgrade(&self.rec);
                let (gate, on) = (self.of.gate.clone(), self.on.clone());
                // a sign-out ends the recording like a mute does: the capture stops, nothing is kept, the microphone is released
                let cut = self.of.recording_stops.enter(move || {
                    let Some(rec) = slot.upgrade() else { return };
                    let taken = lock(&rec).take();
                    if let Some(r) = taken {
                        let _ = r.capture.stop();
                        gate.release_mic(r.claim);
                        on.store(false, Ordering::SeqCst);
                    }
                });
                *lock(&self.rec) = Some(Rec { id, owner: me.to_string(), purpose: p, capture, claim, _cut: Some(cut) });
                Ok(id)
            }
            Err(e) => {
                self.of.gate.release_mic(claim);
                self.on.store(false, Ordering::SeqCst);
                Err(open_failed(&e))
            }
        }
    }
}

/// What the person is told when the microphone would not open: the cause in plain words (the recorder program's own line follows only when it is not one we know).
pub(crate) fn open_failed(e: &str) -> String {
    let l = e.to_lowercase();
    if l.contains("busy") {
        "Another program is using the microphone. Close it and try again.".into()
    } else if l.contains("permission denied") || l.contains("not permitted") {
        "This account is not allowed to use the microphone on this computer. Ask the administrator.".into()
    } else if l.contains("no such file") || l.contains("no such device") || l.contains("no soundcards") {
        "There is no microphone at the place the settings name. Choose one in Settings, Voice.".into()
    } else {
        format!("The microphone could not be opened: {}", cut(e, 160))
    }
}

// ---------------------------------------------------------------------------------------------------------------------------- the program's end

type Kept<V> = Mutex<Option<(Instant, V)>>;

/// How long the program keeps the snapshot of a reading (the page asks on every drawn frame).
const KEEP_FRAME: Duration = Duration::from_millis(30);

/// A playback as the program has it: words go to the core, the core makes the sound.
pub struct RemotePlayback {
    rpc: Rpc,
    obj: u64,
}

impl RemotePlayback {
    /// Ask the core for its object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<RemotePlayback, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_playback", json!([]))?;
        Ok(RemotePlayback { rpc: rpc.clone(), obj })
    }
    /// Say `text` on the core's speaker; the answer is the id of this playback.
    pub fn speak(&self, text: &str, voice: &str, speed: f32, lang: &str) -> Result<u64, String> {
        self.rpc.call::<u64>(IFACE_PLAYBACK, self.obj, "speak", json!([text, voice, speed, lang]))
    }
    pub fn status(&self, id: u64) -> Status {
        match self.rpc.call::<(String, String, usize)>(IFACE_PLAYBACK, self.obj, "say_status", json!([id])) {
            Ok((k, t, _)) => status_of(&k, &t),
            Err(e) => Status::Failed(e),
        }
    }
    pub fn pause(&self, id: u64) -> Result<(), String> {
        self.rpc.call::<bool>(IFACE_PLAYBACK, self.obj, "pause", json!([id])).map(|_| ())
    }
    pub fn resume(&self, id: u64) -> Result<(), String> {
        self.rpc.call::<bool>(IFACE_PLAYBACK, self.obj, "resume", json!([id])).map(|_| ())
    }
    pub fn stop(&self, id: u64) -> Result<(), String> {
        self.rpc.call::<bool>(IFACE_PLAYBACK, self.obj, "stop", json!([id])).map(|_| ())
    }
}

impl Drop for RemotePlayback {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

/// A recording as the program has it: it asks, shows the card, and gets WORDS back.
pub struct RemoteRecording {
    rpc: Rpc,
    obj: u64,
}

impl RemoteRecording {
    pub fn connect(rpc: &Rpc) -> Result<RemoteRecording, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_recording", json!([]))?;
        Ok(RemoteRecording { rpc: rpc.clone(), obj })
    }
    /// Whether the person must answer the card for `purpose` before a recording starts.
    pub fn needs_card(&self, purpose: &str) -> Result<bool, String> {
        self.rpc.call::<bool>(IFACE_RECORDING, self.obj, "needs_card", json!([purpose]))
    }
    /// The person tapped yes on the card.
    pub fn approve(&self, purpose: &str) -> Result<(), String> {
        self.rpc.call::<bool>(IFACE_RECORDING, self.obj, "approve", json!([purpose])).map(|_| ())
    }
    pub fn start(&self, purpose: &str) -> Result<u64, String> {
        self.rpc.call::<u64>(IFACE_RECORDING, self.obj, "start", json!([purpose]))
    }
    /// Start a dictation that the core turns into words while it goes on (cut at the person's pauses; the sound never leaves the core).
    pub fn start_stream(&self, purpose: &str) -> Result<u64, String> {
        self.rpc.call::<u64>(IFACE_RECORDING, self.obj, "start_stream", json!([purpose]))
    }
    /// The words that came since the last call (never waits).
    pub fn words(&self, id: u64) -> Result<Vec<StreamEvent>, String> {
        self.rpc.call::<Vec<StreamEvent>>(IFACE_RECORDING, self.obj, "words", json!([id]))
    }
    /// End the streamed dictation and take every event not yet taken.
    pub fn finish(&self, id: u64) -> Result<Vec<StreamEvent>, String> {
        self.rpc.call::<Vec<StreamEvent>>(IFACE_RECORDING, self.obj, "finish", json!([id]))
    }
    pub fn level(&self, id: u64) -> f32 {
        self.rpc.call::<f32>(IFACE_RECORDING, self.obj, "level", json!([id])).unwrap_or(0.0)
    }
    pub fn state(&self, id: u64) -> String {
        self.rpc.call::<String>(IFACE_RECORDING, self.obj, "state", json!([id])).unwrap_or_else(|e| e)
    }
    /// Stop and take what was said, as words.
    pub fn stop(&self, id: u64) -> Result<String, String> {
        self.rpc.call::<String>(IFACE_RECORDING, self.obj, "stop", json!([id]))
    }
    /// The microphones the core lists: (id, label, usb).
    pub fn mics(&self) -> Result<Vec<(String, String, bool)>, String> {
        self.rpc.call::<Vec<(String, String, bool)>>(IFACE_RECORDING, self.obj, "mics", json!([]))
    }
    /// The name of the machine, for the sentence that says no microphone was found.
    pub fn product(&self) -> Result<String, String> {
        self.rpc.call::<String>(IFACE_RECORDING, self.obj, "product", json!([]))
    }
    /// Stop and throw the sound away: nothing is turned into text.
    pub fn discard(&self, id: u64) -> Result<(), String> {
        self.rpc.call::<bool>(IFACE_RECORDING, self.obj, "discard", json!([id])).map(|_| ())
    }
}

/// What a capture of the screen program asks of the core's recording (`RemoteRecording` over the socket; a test gives its own).
pub(crate) trait CaptureCalls: Send + Sync {
    fn level(&self, id: u64) -> f32;
    fn state(&self, id: u64) -> String;
    fn stop(&self, id: u64) -> Result<String, String>;
    fn discard(&self, id: u64) -> Result<(), String>;
    /// Seamless dictation: the words (and failures) that came since the last call.
    fn words(&self, _id: u64) -> Vec<StreamEvent> {
        Vec::new()
    }
    /// Seamless dictation: end the recording, cut and read the last phrase, give every event not yet taken.
    fn finish(&self, _id: u64) -> Result<Vec<StreamEvent>, String> {
        Err("This recording does not turn the sound into words as it goes.".into())
    }
}

impl CaptureCalls for RemoteRecording {
    fn level(&self, id: u64) -> f32 {
        RemoteRecording::level(self, id)
    }
    fn state(&self, id: u64) -> String {
        RemoteRecording::state(self, id)
    }
    fn stop(&self, id: u64) -> Result<String, String> {
        RemoteRecording::stop(self, id)
    }
    fn discard(&self, id: u64) -> Result<(), String> {
        RemoteRecording::discard(self, id)
    }
    fn words(&self, id: u64) -> Vec<StreamEvent> {
        RemoteRecording::words(self, id).unwrap_or_default()
    }
    fn finish(&self, id: u64) -> Result<Vec<StreamEvent>, String> {
        RemoteRecording::finish(self, id)
    }
}

/// The recorders the screen program holds: every question and every recording is the core's (`CoreRecording`), so the program never opens a sound device and
/// no sound crosses the socket (KI-3990, F-SDK-7418). `person_asked` is the person's answer to the card; a listener that runs on its own never calls it, so
/// the core refuses it in words.
pub struct CoreRecorders {
    rec: Arc<RemoteRecording>,
}

impl CoreRecorders {
    pub fn connect(rpc: &Rpc) -> Result<CoreRecorders, String> {
        Ok(CoreRecorders { rec: Arc::new(RemoteRecording::connect(rpc)?) })
    }
}

impl iyakki_voice_model::voicedesk::Recorders for CoreRecorders {
    fn mics(&self) -> Vec<iyakki_voice_model::voicedesk::Mic> {
        match self.rec.mics() {
            Ok(l) => l.into_iter().map(|(id, label, usb)| iyakki_voice_model::voicedesk::Mic { id, label, usb }).collect(),
            Err(why) => {
                eprintln!("iyakki-ui: microphones: {why}");
                Vec::new()
            }
        }
    }
    fn product(&self) -> String {
        self.rec.product().unwrap_or_default()
    }
    fn person_asked(&self, purpose: &str) -> Result<(), String> {
        self.rec.approve(purpose)
    }
    fn keeps_sound(&self) -> bool {
        false
    }
    /// The command is the core's saved one: what the screen names is dropped.
    fn start(&self, _cmd: &str, _max_secs: usize) -> Result<Box<dyn iyakki_voice_model::voicedesk::Capture>, String> {
        let id = self.rec.start("dictation")?;
        Ok(Box::new(CoreCapture::new(self.rec.clone(), id)))
    }
    /// The core cuts the dictation at the person's pauses and reads it while it goes on; the screen only asks for the words.
    fn start_streaming(&self, _cmd: &str, _max_secs: usize) -> Result<Box<dyn iyakki_voice_model::voicedesk::Capture>, String> {
        let id = self.rec.start_stream("dictation")?;
        Ok(Box::new(CoreCapture::streaming(self.rec.clone(), id)))
    }
}

/// One recording of the core, seen from the program: a meter, a state and, at the end, words.
struct CoreCapture {
    rec: Arc<dyn CaptureCalls>,
    id: u64,
    /// The core was told this recording is over (a stop, a discard): a capture let go without that discards it, so the microphone is never left open (KI-21201).
    over: std::sync::atomic::AtomicBool,
    since: Instant,
    /// The last (level, state) asked of the core: the page asks on every drawn frame.
    seen: Kept<(f32, String)>,
    /// Seamless dictation: the core turns the sound into words as it goes ([`CoreRecorders::start_streaming`]).
    streaming: bool,
    /// When the words were last asked for: the page asks on every beat, the core is asked once in a short while.
    asked: Mutex<Option<Instant>>,
}

impl CoreCapture {
    fn new(rec: Arc<dyn CaptureCalls>, id: u64) -> CoreCapture {
        CoreCapture { rec, id, over: std::sync::atomic::AtomicBool::new(false), since: Instant::now(), seen: Mutex::new(None), streaming: false, asked: Mutex::new(None) }
    }

    pub(crate) fn streaming(rec: Arc<dyn CaptureCalls>, id: u64) -> CoreCapture {
        let mut c = CoreCapture::new(rec, id);
        c.streaming = true;
        c
    }

    fn look(&self) -> (f32, String) {
        let mut k = lock(&self.seen);
        if let Some((at, v)) = k.as_ref() {
            if at.elapsed() < KEEP_FRAME {
                return v.clone();
            }
        }
        let v = (self.rec.level(self.id), self.rec.state(self.id));
        *k = Some((Instant::now(), v.clone()));
        v
    }
}

impl iyakki_voice_model::voicedesk::Capture for CoreCapture {
    fn level(&self) -> f32 {
        self.look().0
    }
    fn elapsed(&self) -> Duration {
        self.since.elapsed()
    }
    fn is_full(&self) -> bool {
        self.look().1 == "full"
    }
    fn is_alive(&mut self) -> bool {
        matches!(self.look().1.as_str(), "recording" | "full")
    }
    fn keeps_sound(&self) -> bool {
        false
    }
    fn stop(self: Box<Self>) -> Result<Vec<i16>, String> {
        // the sound stays in the core; end the recording without keeping it so the microphone is let go
        self.over.store(true, Ordering::SeqCst);
        let _ = self.rec.discard(self.id);
        Err("The sound stays in the core: this screen is given words, not a recording.".into())
    }
    fn stop_words(self: Box<Self>, _transcribe: &dyn Fn(&[i16]) -> Result<String, String>) -> Result<String, String> {
        self.over.store(true, Ordering::SeqCst);
        if self.streaming {
            let words = iyakki_voice_model::dictstream::words_of(&self.rec.finish(self.id)?);
            return if words.is_empty() { Err(iyakki_voice_model::voicedesk::NO_SPEECH.into()) } else { Ok(words) };
        }
        self.rec.stop(self.id)
    }
    fn streams(&self) -> bool {
        self.streaming
    }
    fn take_words(&mut self) -> Vec<StreamEvent> {
        if !self.streaming {
            return Vec::new();
        }
        let mut at = lock(&self.asked);
        if at.as_ref().is_some_and(|t| t.elapsed() < KEEP_FRAME) {
            return Vec::new();
        }
        *at = Some(Instant::now());
        drop(at);
        self.rec.words(self.id)
    }
    fn finish_words(self: Box<Self>) -> Result<Vec<StreamEvent>, String> {
        self.over.store(true, Ordering::SeqCst);
        self.rec.finish(self.id)
    }
    fn cancel(self: Box<Self>) {
        self.over.store(true, Ordering::SeqCst);
        let _ = self.rec.discard(self.id);
    }
}

impl Drop for CoreCapture {
    fn drop(&mut self) {
        // the page was left, the app closed or the port dropped without Stop or Cancel: tell the core, which closes the microphone
        if !self.over.swap(true, Ordering::SeqCst) {
            let _ = self.rec.discard(self.id);
        }
    }
}

impl Drop for RemoteRecording {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

/// The program's story facet: every reader it makes is a `CoreStoryReader` of the core. The synth and the sink the page builds are not used: the choice of
/// voice, speed and language they carry (`Synth::choice`) goes as words and the core builds its own.
pub struct RemoteStoryFacet {
    rpc: Rpc,
}

impl RemoteStoryFacet {
    pub fn new(rpc: &Rpc) -> RemoteStoryFacet {
        RemoteStoryFacet { rpc: rpc.clone() }
    }
}

impl StoryFacet for RemoteStoryFacet {
    fn new_reader(&self) -> Arc<dyn StoryReader> {
        match self.rpc.call::<u64>("ServicesHandle", 0, "core_story_reader", json!([])) {
            Ok(obj) => Arc::new(RemoteStoryReader { rpc: self.rpc.clone(), obj, snap: Mutex::new(None), refused: Mutex::new(None) }),
            Err(why) => Arc::new(FailedReader(why)),
        }
    }
}

/// A reader the core did not give: it says why, in the failed status the page already shows.
struct FailedReader(String);

impl StoryReader for FailedReader {
    fn status(&self) -> Status {
        Status::Failed(self.0.clone())
    }
    fn snapshot(&self) -> Snapshot {
        Snapshot { status: Status::Failed(self.0.clone()), chunk: 0, unit: 0, range: (0, 0), chunks: 0, fraction: 0.0, ready: 0, word: None, word_exact: false, timing: Default::default() }
    }
}

/// One reader of the core, asked over the socket.
pub struct RemoteStoryReader {
    rpc: Rpc,
    obj: u64,
    snap: Kept<Snapshot>,
    /// The core's sentence when it refused a call (shown as the failed status until the next start).
    refused: Mutex<Option<String>>,
}

impl RemoteStoryReader {
    fn call<T: serde::de::DeserializeOwned>(&self, method: &str, args: Value) -> Option<T> {
        match self.rpc.call::<T>(IFACE_READER, self.obj, method, args) {
            Ok(v) => Some(v),
            Err(e) => {
                *lock(&self.refused) = Some(e);
                None
            }
        }
    }
}

impl Drop for RemoteStoryReader {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

impl StoryReader for RemoteStoryReader {
    fn start(&self, chunks: Vec<Chunk>, from: usize, open: bool, _voice_key: &str, synth: Arc<dyn Synth>, _sink: Arc<dyn Sink>) {
        *lock(&self.snap) = None;
        *lock(&self.refused) = None;
        let (voice, speed, lang) = synth.choice().unwrap_or((None, 1.0, None));
        let _ = self.call::<bool>("start", json!([chunks, from, open, voice.unwrap_or_default(), speed, lang.unwrap_or_default()]));
    }
    fn append(&self, more: Vec<Chunk>) {
        let _ = self.call::<bool>("append", json!([more]));
    }
    fn close_input(&self) {
        let _ = self.call::<bool>("close_input", json!([]));
    }
    fn pause(&self) {
        *lock(&self.snap) = None;
        let _ = self.call::<bool>("pause", json!([]));
    }
    fn resume(&self) {
        *lock(&self.snap) = None;
        let _ = self.call::<bool>("resume", json!([]));
    }
    fn stop(&self) {
        *lock(&self.snap) = None;
        let _ = self.call::<bool>("stop", json!([]));
    }
    fn seek(&self, chunk: usize) {
        *lock(&self.snap) = None;
        let _ = self.call::<bool>("seek", json!([chunk]));
    }
    fn is_active(&self) -> bool {
        matches!(self.snapshot().status, Status::Buffering | Status::Playing | Status::Paused)
    }
    fn status(&self) -> Status {
        self.snapshot().status
    }
    fn snapshot(&self) -> Snapshot {
        {
            let kept = lock(&self.snap);
            if let Some((at, s)) = &*kept {
                if at.elapsed() < KEEP_FRAME {
                    return s.clone();
                }
            }
        }
        let s = match self.call::<SnapWire>("snapshot", json!([])) {
            // a refused `start` leaves the core's reader idle: the page must still see the core's sentence, not a silent idle
            Some(w) if w.status == "idle" && lock(&self.refused).is_some() => {
                let why = lock(&self.refused).clone().unwrap_or_default();
                Snapshot { status: Status::Failed(why), ..snap_of_wire(&w) }
            }
            Some(w) => snap_of_wire(&w),
            None => {
                let why = lock(&self.refused).clone().unwrap_or_else(|| "the core did not answer".into());
                Snapshot { status: Status::Failed(why), chunk: 0, unit: 0, range: (0, 0), chunks: 0, fraction: 0.0, ready: 0, word: None, word_exact: false, timing: Default::default() }
            }
        };
        *lock(&self.snap) = Some((Instant::now(), s.clone()));
        s
    }
    fn timeline_note(&self) -> String {
        self.call::<String>("timeline_note", json!([])).unwrap_or_default()
    }
    fn now_ms(&self) -> f32 {
        self.call::<f32>("now_ms", json!([])).unwrap_or(0.0)
    }
    fn set_words(&self, on: bool) {
        let _ = self.call::<bool>("set_words", json!([on]));
    }
    fn set_speed(&self, speed: f32) {
        let _ = self.call::<bool>("set_speed", json!([speed]));
    }
    fn level(&self) -> f32 {
        self.call::<f32>("level", json!([])).unwrap_or(0.0)
    }
}

#[cfg(test)]
#[path = "served_audio_tests.rs"]
mod tests;
