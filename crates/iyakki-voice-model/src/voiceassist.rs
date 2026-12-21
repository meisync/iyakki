//! Moved from `iyakki_shared::voiceassist` into the voice leaf crate (alpha.11 AP1); the old path re-exports it.



pub use iyakki_chat_model::cardtext::SPOKEN_MARK;
pub use crate::voice::ConfirmVoice;

/// The default follow-up window after an answer (milliseconds).
pub const DEFAULT_FOLLOW_MS: u64 = 8_000;

/// The default idle time of a continuous session (milliseconds): 1 minute.
pub const DEFAULT_IDLE_MS: u64 = 60_000;

/// The last seconds before an idle stop in which the page warns (milliseconds).
pub const IDLE_WARN_MS: u64 = 10_000;

/// A transcript with less confidence than this is read back first.
pub const MIN_CONFIDENCE: f32 = 0.55;

#[derive(Clone, Debug)]
pub struct Config {
    /// The pause that ends a request (milliseconds, 500 to 4000).
    pub pause_ms: u64,
    /// The follow-up window after an answer; 0 turns it off.
    pub follow_ms: u64,
    /// Speaking over the answer stops it (the microphone is open, gated, while it speaks).
    pub barge_in: bool,
    pub min_confidence: f32,
    /// A spoken "yes" may approve an ordinary ask (Settings -> Voice, off by default). Never for the hard-ask list ([`is_hard`]).
    pub spoken_approvals: bool,
    /// Which approvals a spoken yes may answer (`spoken_approvals` true is the older switch and means [`ConfirmVoice::All`]).
    pub confirm_voice: ConfirmVoice,
    /// A session is continuous: after a tap it listens, answers and listens again until the person stops it or it has been idle for `idle_ms`.
    pub continuous: bool,
    /// Idle time (milliseconds) after which a continuous session ends by itself; 0 = never.
    pub idle_ms: u64,
}

impl Default for Config {
    fn default() -> Config {
        Config { pause_ms: 1500, follow_ms: DEFAULT_FOLLOW_MS, barge_in: true, min_confidence: MIN_CONFIDENCE, spoken_approvals: false, confirm_voice: ConfirmVoice::Low, continuous: false, idle_ms: DEFAULT_IDLE_MS }
    }
}

/// What the screen shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum State {
    Idle,
    Muted,
    Listening,
    FollowUp,
    Confirming,
    AwaitApproval,
    Thinking,
    Speaking,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            State::Idle => "ready",
            State::Muted => "muted",
            State::Listening => "listening",
            State::FollowUp => "listening for a follow-up",
            State::Confirming => "waiting for your yes or no",
            State::AwaitApproval => "waiting for your answer",
            State::Thinking => "thinking",
            State::Speaking => "speaking",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PendingApproval {
    pub id: String,
    pub name: String,
    pub summary: String,
    /// On the hard-ask list: a spoken yes can never approve it.
    pub hard: bool,
    /// A spoken yes may approve this one: it is not hard AND the person turned spoken approvals on. Otherwise only a tap or a key approves.
    pub voice_ok: bool,
}

/// What the permanent microphone glyph in the top bar shows (F-VOICE-39): nothing while My IYAKKI is off or its microphone is closed,
/// amber while it is muted, red while the microphone is really open. It follows the port's own answer, never a guess.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MicGlyph {
    Off,
    Muted,
    Listening,
}

impl MicGlyph {
    /// Whether the top bar shows the microphone glyph at all.
    pub fn shown(self) -> bool {
        self != MicGlyph::Off
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Status {
    pub state: State,
    pub muted: bool,
    /// The microphone is open right now (the screen's recording indicator follows this, nothing else).
    pub mic_open: bool,
    pub level: f32,
    /// The last thing the person said, as text.
    pub heard: String,
    /// The last thing the assistant said.
    pub said: String,
    /// A line about what just happened (an error, "I did not hear anything").
    pub note: String,
    /// The note is a failure (the model, the speech or the microphone), not only information: the page shows it as `Failed: ...`.
    #[serde(default)]
    pub failed: bool,
    pub approval: Option<PendingApproval>,
    /// The transcript waiting for a yes ("did you say ...").
    pub confirm: Option<String>,
    /// A continuous session is running (it listens again after each answer).
    #[serde(default)]
    pub session: bool,
    /// Milliseconds left before the idle stop; `None` when no session runs or it never stops by itself.
    #[serde(default)]
    pub idle_left_ms: Option<u64>,
    /// The last session ended by itself after this many seconds idle (never silent: the note says it too). Cleared when a new session starts.
    #[serde(default)]
    pub idle_stopped_s: Option<u64>,
    /// Milliseconds left of the short window in which a spoken yes or no is awaited (`None` when no such window is open).
    #[serde(default)]
    pub listen_left_ms: Option<u64>,
}

/// The line the page shows while a yes or no is awaited: `Listening for yes or no (8 s)`.
pub fn listen_line(left_ms: u64) -> String {
    format!("Listening for yes or no ({} s)", left_ms.div_ceil(1000))
}


/// The microphone. One owner at a time; the samples are 16 kHz mono and never leave memory.
pub trait AudioIn: Send {
    fn open(&mut self) -> Result<(), String>;
    fn is_open(&self) -> bool;
    /// Loudness of the last moment, 0 to 1.
    fn level(&mut self) -> f32;
    /// The capture is still running.
    fn alive(&mut self) -> bool;
    /// Stop and hand over the samples (closing the microphone).
    fn take(&mut self) -> Result<Vec<i16>, String>;
    /// Stop and drop everything heard.
    fn discard(&mut self);
}

/// What the speech engine heard.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub text: String,
    /// 0 to 1 when the engine says; `None` when it does not.
    pub confidence: Option<f32>,
}

/// Speech to text. `Err` is the engine's plain-words reason; "no words" is `voicedesk::is_no_words`.
pub trait Stt: Send {
    fn hear(&mut self, pcm: &[i16]) -> Result<Heard, String>;
}

/// The speaker: one sentence at a time.
pub trait Speaker: Send {
    /// Start saying `text` (returns at once; [`Speaker::busy`] says when it ended).
    fn say(&mut self, text: &str) -> Result<(), String>;
    fn busy(&mut self) -> bool;
    fn stop(&mut self);
    /// How loud the assistant's own voice is right now, 0 to 1 (compared with the microphone so its echo is not a barge-in).
    fn level(&self) -> f32;
    fn louder(&mut self);
    fn quieter(&mut self);
}

/// What the chat agent reports back.
#[derive(Clone, Debug, PartialEq)]
pub enum AgentEvent {
    /// A tool wants the person's yes. `name` is the tool, `summary` what it will do.
    Approval { id: String, name: String, summary: String },
    Final(String),
    Failed(String),
    Stopped,
}

/// The chat agent in a voice session (the same agent, tools and approvals as the chat).
pub trait AgentPort: Send {
    fn ask(&mut self, text: &str);
    fn poll(&mut self) -> Option<AgentEvent>;
    fn decide(&mut self, id: &str, yes: bool);
    fn cancel(&mut self);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    Person,
    Assistant,
}

/// The voice thread of the chat: what was said, as text (never sound).
pub trait TurnLog: Send {
    fn record(&mut self, who: Who, text: &str);
    /// One line for the audit log when a spoken yes or no decided a card: what was asked, the word heard and the decision (never sound).
    fn audit(&mut self, _asked: &str, _heard: &str, _decision: &str) {}
}

pub struct Ports {
    pub audio: Box<dyn AudioIn>,
    pub stt: Box<dyn Stt>,
    pub speaker: Box<dyn Speaker>,
    pub agent: Box<dyn AgentPort>,
    pub log: Box<dyn TurnLog>,
}

pub const SAID_SCREEN: &str = "The full answer is on the screen.";
/// Spoken answers are cut after about this many characters (the rest is on the screen).
pub const SPOKEN_CHARS: usize = 420;
/// Markdown links `[words](address)` become `words`.
fn strip_links(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('[') {
        let after = &rest[i + 1..];
        match after.find("](").and_then(|j| after[j + 2..].find(')').map(|k| (j, k))) {
            Some((j, k)) if !after[..j].contains('\n') => {
                out.push_str(&rest[..i]);
                out.push_str(&after[..j]);
                rest = &after[j + 2 + k + 1..];
            }
            _ => {
                out.push_str(&rest[..i + 1]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// What is said aloud of a long answer: markdown and links removed, whole sentences up to [`SPOKEN_CHARS`], and a pointer to the screen
/// when something was left out.
pub fn spoken_form(text: &str) -> Vec<String> {
    spoken_form_cap(text, SPOKEN_CHARS)
}

/// [`spoken_form`] with another cap (the Gemini voice session has its own, set by the person).
pub fn spoken_form_cap(text: &str, cap: usize) -> Vec<String> {
    let plain = crate::voice::speakable(&strip_links(text));
    let mut out: Vec<String> = Vec::new();
    let mut used = 0;
    let mut cut = false;
    for c in iyakki_story_model::sentence_chunks(&plain, 220) {
        let t = c.text.trim().to_string();
        if t.is_empty() {
            continue;
        }
        if used + t.len() > cap && !out.is_empty() {
            cut = true;
            break;
        }
        used += t.len();
        out.push(t);
    }
    if out.is_empty() {
        out.push("Done.".into());
    } else if cut || text.contains("```") {
        out.push(SAID_SCREEN.into());
    }
    out
}

