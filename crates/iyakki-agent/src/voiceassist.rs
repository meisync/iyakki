//! "My IYAKKI": the personal voice assistant joined to the chat agent (F-VOICE-28, `docs/development/MY-IYAKKI-PLAN.md`).
//!
//! This file is the state machine and nothing else: it decides what happens next from what the ports report. The ports (microphone,
//! speech to text, speaker, the chat agent, the thread log) are traits, so the tests drive the whole loop with fake audio and a
//! scripted model (`voiceassist_tests.rs`) and the real ones live in `voiceassist_ports.rs`.
//!
//! ```text
//! idle -> [tap | key] -> listening (PauseDetector ends it) -> speech to text -> route -> chat agent
//!      -> answer (speech, barge-in) -> follow-up window -> idle
//! ```
//!
//! Rules that are written as tests:
//!
//! * **Control words** (stop, cancel, louder, quieter, mute, that's all, repeat) are handled here, locally and at once; they never
//!   reach the model.
//! * **A transcript the assistant is unsure of** (the engine's confidence is low, or it is a single short word) gets "Did you say ...?"
//!   and nothing runs until the person says yes.
//! * **Approvals by voice**: a tool that asks shows its card and the assistant says what it wants to do. For an ordinary ask a
//!   spoken "yes, do it" or "no" is enough only when the person turned spoken approvals on (`voice.spoken_approvals`, off by default; otherwise a tap or a key approves and only a spoken no works); for the hard-ask list (`agent::hard_ask`, plus a conservative word list in
//!   [`is_hard`]) a spoken yes is **never** enough: only a tap or a key ([`Assistant::approve`]) approves. A spoken no always denies.
//! * **No sound is kept**: the samples live in memory from the microphone to the speech engine and are dropped there; this file
//!   touches no file (a test reads this source to prove it).

use std::collections::VecDeque;

use crate::voicedesk::PauseDetector;
pub use iyakki_shared::voiceassist::{spoken_form, spoken_form_cap, SAID_SCREEN, SPOKEN_CHARS, AgentEvent, AgentPort, AudioIn, Heard, Ports, Speaker, Stt, TurnLog, Who, Config, DEFAULT_FOLLOW_MS, DEFAULT_IDLE_MS, IDLE_WARN_MS, MIN_CONFIDENCE, MicGlyph, PendingApproval, ConfirmVoice, listen_line, SPOKEN_MARK, State, Status};

/// The title of the one chat thread the voice conversation joins (the chat marks it as a voice thread).
pub const THREAD_TITLE: &str = "Voice conversation";

/// The text a spoken turn is kept as in the thread: the transcript with the mark in front (once).
pub fn spoken_turn(transcript: &str) -> String {
    let t = transcript.trim();
    if t.starts_with(SPOKEN_MARK.trim_end()) { t.to_string() } else { format!("{SPOKEN_MARK}{t}") }
}

/// Whether a message of the thread was spoken.
pub fn is_spoken_turn(content: &str) -> bool {
    content.starts_with(SPOKEN_MARK)
}

/// The addition to the system prompt of a voice session: how to answer when the answer is spoken.
pub const SESSION_PROMPT: &str = "\nVOICE SESSION: the person is talking to you and your answer is read aloud. Answer in one to three short spoken sentences unless they ask for more. Use no markdown, no lists, no tables, no code and no links; write numbers, times and names the way a person would say them. When a result is long, give the gist aloud and say the full result is on the screen. When a tool needs a choice you do not have, ask one short clarifying question instead of guessing. Tools that ask for approval show a card and the person answers it; say plainly what you want to do. Never claim to have done something a tool did not do. The words you receive come from speech recognition and can be wrong: if they look odd, ask what they meant before acting.";

/// The longest a listening lasts (milliseconds), whatever the room does.
pub const MAX_LISTEN_MS: u64 = 20_000;
/// How long the microphone waits for the first word of a request (milliseconds).
pub const FIRST_WORD_MS: u64 = 10_000;
/// How long an ordinary approval waits for a spoken answer (milliseconds).
pub const APPROVAL_WAIT_MS: u64 = CONFIRM_LISTEN_MS;
/// How long a "did you say" waits for a yes or no (milliseconds).
pub const CONFIRM_WAIT_MS: u64 = 10_000;
/// The longest the agent may think before the assistant stops it (milliseconds).
pub const THINK_MAX_MS: u64 = 180_000;
/// Loud time over the echo gate that counts as speaking over the answer (milliseconds).
pub const BARGE_MS: u64 = 150;

pub const SAID_TAP_ONLY: &str = "This one needs a tap on the screen. A spoken yes is not enough.";
/// The short window in which a spoken yes or no is awaited (milliseconds); the page counts it down.
pub const CONFIRM_LISTEN_MS: u64 = 8_000;
/// What is said when no clear answer came after one more try.
pub const SAID_CANCELLED: &str = "Cancelled.";

// ------------------------------------------------------------------------------------------------ ports












// ------------------------------------------------------------------------------------------------ words

/// Lower case, letters and digits only (apostrophes dropped), single spaces; a leading name or "please" removed.
pub fn normalize(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c == '\'' || c == '\u{2019}' {
            continue;
        }
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else {
            out.push(' ');
        }
    }
    let mut t = out.split_whitespace().collect::<Vec<_>>().join(" ");
    for p in ["hey my iyakki ", "my iyakki ", "hey iyakki ", "iyakki ", "please "] {
        if let Some(r) = t.strip_prefix(p) {
            t = r.to_string();
        }
    }
    t
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Stop,
    Cancel,
    Louder,
    Quieter,
    Mute,
    ThatsAll,
    Repeat,
}

/// The control word a whole utterance is, if it is one. Only whole utterances count: "stop the music" is a request, "stop" is a control.
pub fn control(norm: &str) -> Option<Control> {
    Some(match norm {
        "stop" | "stop it" | "stop talking" | "be quiet" | "quiet" | "enough" | "shush" => Control::Stop,
        "cancel" | "never mind" | "nevermind" | "forget it" | "cancel that" => Control::Cancel,
        "louder" | "speak louder" | "turn it up" | "volume up" | "a bit louder" => Control::Louder,
        "quieter" | "softer" | "turn it down" | "volume down" | "speak softer" | "a bit quieter" => Control::Quieter,
        "mute" | "mute the microphone" | "mute yourself" | "mute the mic" | "mute my iyakki" => Control::Mute,
        "thats all" | "that is all" | "that will be all" | "im done" | "goodbye" | "bye" | "thats it" | "no thanks thats all" => Control::ThatsAll,
        "repeat" | "repeat that" | "say that again" | "say it again" | "what did you say" | "come again" => Control::Repeat,
        _ => return None,
    })
}

pub fn is_yes(norm: &str) -> bool {
    matches!(norm, "yes" | "yeah" | "yep" | "yes please" | "yes do it" | "do it" | "go ahead" | "okay do it" | "ok do it" | "sure" | "approve" | "yes go ahead" | "correct" | "right" | "thats right" | "yes thats right" | "affirmative")
}

pub fn is_no(norm: &str) -> bool {
    matches!(norm, "no" | "nope" | "no thanks" | "dont" | "do not" | "dont do it" | "no dont" | "stop" | "cancel" | "never mind" | "nevermind" | "deny" | "wrong" | "thats wrong" | "not that" | "no thats wrong" | "negative")
}

/// A tool whose approval a spoken yes can never give: everything on the hard-ask list, and (conservatively, because the approval
/// event carries no arguments) anything whose name says it deletes, installs, sends, publishes, pays or reaches secrets, the
/// camera, the screen or a shell.
/// A strict yes or no for a card: only the exact short words count (a longer sentence, or anything else, is "not clear"). Local-language words cheaply added.
pub fn confirm_word(norm: &str) -> Option<bool> {
    match norm {
        "yes" | "yeah" | "yep" | "ok" | "okay" | "ok go" | "okay go" | "do it" | "yes do it" | "ok do it" | "okay do it" | "haan" | "han" | "aam" | "sari" | "ji haan" => Some(true),
        "no" | "nope" | "stop" | "cancel" | "no stop" | "nahi" | "nahin" | "illai" | "illa" | "venam" => Some(false),
        _ => None,
    }
}

/// An action that only opens an app, shows something or changes a harmless view; with `ConfirmVoice::Low` a spoken yes may answer its card.
pub fn is_low_risk(tool: &str) -> bool {
    !is_hard(tool) && matches!(tool, "app_open" | "app_focus" | "show_image" | "show_svg" | "show_percent" | "feature_show" | "pdf_view_open" | "study_lesson_open" | "quiz_open" | "cameras_saved_view_set")
}

pub fn is_hard(tool: &str) -> bool {
    if crate::agent::hard_ask(tool, &serde_json::json!({})).is_some() {
        return true;
    }
    // vault, keys, passwords, payments, updates and migrations, trust, developer mode, permissions, deletion, network, firewall, VPN, installs
    const WORDS: &[&str] = &["delete", "remove", "uninstall", "install", "send", "publish", "deploy", "forget", "reset", "wipe", "format", "pay", "vault", "secret", "password", "camera", "screen", "shell", "exec", "sudo", "firmware", "share", "drop", "kill",
        "token", "credential", "api_key", "apikey", "update", "migrat", "trust", "devmode", "developer", "permission", "grant", "firewall", "vpn", "network", "wifi", "wireguard", "voice_confirm", "ssh", "domain", "cert"];
    let t = tool.to_lowercase();
    WORDS.iter().any(|w| t.contains(w))
}

fn lower_first(s: &str) -> String {
    let mut c = s.trim().chars();
    match c.next() {
        // keep acronyms and names ("VPN", "IYAKKI") as written
        Some(f) if f.is_uppercase() && !c.clone().next().is_some_and(|n| n.is_uppercase()) => f.to_lowercase().chain(c).collect(),
        Some(f) => std::iter::once(f).chain(c).collect(),
        None => String::new(),
    }
}

// ------------------------------------------------------------------------------------------------ the machine

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// A request after a tap.
    Request,
    /// A request in the follow-up window.
    FollowUp,
    /// The yes or no of "did you say".
    Confirm,
    /// The spoken answer to an approval.
    Approval,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum After {
    Idle,
    FollowUp,
    Confirm,
    Approval,
    /// Wait for a tap or a key; the microphone stays closed.
    Tap,
}

enum Phase {
    Idle,
    Listen { purpose: Purpose, started: u64, deadline: Option<u64>, det: PauseDetector },
    Think { since: u64 },
    Speak { then: After, loud_ms: u64 },
    AwaitTap,
}






pub fn glyph_of(st: &Status) -> MicGlyph {
    if st.mic_open {
        MicGlyph::Listening
    } else if st.muted {
        MicGlyph::Muted
    } else {
        MicGlyph::Off
    }
}

static GLYPHS: std::sync::Mutex<Vec<(u64, MicGlyph)>> = std::sync::Mutex::new(Vec::new());
static NEXT_WORKER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub(crate) fn new_worker_id() -> u64 {
    NEXT_WORKER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// A worker's current glyph (`Off` removes it).
pub(crate) fn set_worker_glyph(id: u64, g: MicGlyph) {
    let mut v = GLYPHS.lock().unwrap_or_else(|e| e.into_inner());
    v.retain(|(i, _)| *i != id);
    if g != MicGlyph::Off {
        v.push((id, g));
    }
}

/// The glyph the top bar shows now: the strongest of the running workers (Listening over Muted over Off).
pub fn mic_glyph() -> MicGlyph {
    GLYPHS.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(_, g)| *g).max().unwrap_or(MicGlyph::Off)
}


pub struct Assistant {
    p: Ports,
    cfg: Config,
    phase: Phase,
    muted: bool,
    now: u64,
    level: f32,
    heard: String,
    said: String,
    last_answer: String,
    note: String,
    failed: bool,
    approval: Option<PendingApproval>,
    unclear: u32,
    confirm: Option<String>,
    queue: VecDeque<String>,
    /// A continuous session runs (see `Config::continuous`) and when it last had something going on (speech heard, thinking, speaking, a card).
    session: bool,
    /// The turn in progress was typed (KI-48321): no microphone opens after it (the answer is spoken, then the assistant is idle again).
    typed: bool,
    last_active: u64,
    idle_stopped_s: Option<u64>,
    /// The microphone session of this turn was opened by the person with Talk (a tap): only then may a spoken yes answer a card.
    mic_turn: bool,
    /// Said before the next answer ("Cancelled.").
    preface: Option<String>,
    /// What the card asked, for the audit line.
    asked_line: String,
}

impl Assistant {
    pub fn new(ports: Ports, cfg: Config, muted: bool) -> Assistant {
        Assistant { p: ports, cfg, phase: Phase::Idle, muted, now: 0, level: 0.0, heard: String::new(), said: String::new(), last_answer: String::new(), note: String::new(), failed: false, approval: None, unclear: 0, confirm: None, queue: VecDeque::new(), session: false, typed: false, last_active: 0, idle_stopped_s: None, mic_turn: false, preface: None, asked_line: String::new() }
    }

    pub fn config_mut(&mut self) -> &mut Config {
        &mut self.cfg
    }

    pub fn status(&self) -> Status {
        let state = if self.muted {
            State::Muted
        } else {
            match &self.phase {
                Phase::Idle => State::Idle,
                Phase::Listen { purpose: Purpose::Request, .. } => State::Listening,
                Phase::Listen { purpose: Purpose::FollowUp, .. } => State::FollowUp,
                Phase::Listen { purpose: Purpose::Confirm, .. } => State::Confirming,
                Phase::Listen { purpose: Purpose::Approval, .. } | Phase::AwaitTap => State::AwaitApproval,
                Phase::Think { .. } => State::Thinking,
                Phase::Speak { .. } => State::Speaking,
            }
        };
        Status { state, muted: self.muted, mic_open: self.p.audio.is_open(), level: self.level, heard: self.heard.clone(), said: self.said.clone(), note: self.note.clone(), failed: self.failed, approval: self.approval.clone(), confirm: self.confirm.clone(), session: self.session, idle_left_ms: self.idle_left(), idle_stopped_s: self.idle_stopped_s, listen_left_ms: self.listen_left() }
    }

    /// Milliseconds left of the yes-or-no window (the page's countdown).
    fn listen_left(&self) -> Option<u64> {
        match &self.phase {
            Phase::Listen { purpose: Purpose::Approval | Purpose::Confirm, deadline: Some(d), .. } if !self.muted => Some(d.saturating_sub(self.now)),
            _ => None,
        }
    }

    /// Milliseconds before the idle stop (None: no session, or it never stops by itself).
    fn idle_left(&self) -> Option<u64> {
        (self.session && self.cfg.idle_ms > 0).then(|| self.cfg.idle_ms.saturating_sub(self.now.saturating_sub(self.last_active)))
    }

    /// The words of an idle time in milliseconds.
    fn idle_words(&self) -> String {
        iyakki_shared::voice::idle_words((self.cfg.idle_ms / 1000) as u32)
    }

    fn close_audio(&mut self) {
        self.p.audio.discard();
        self.level = 0.0;
    }

    /// Everything stops: speech, the microphone, the agent's run. Back to idle.
    pub fn stop(&mut self) {
        self.p.speaker.stop();
        self.close_audio();
        if !matches!(self.phase, Phase::Idle) {
            self.p.agent.cancel();
        }
        self.queue.clear();
        self.approval = None;
        self.confirm = None;
        self.unclear = 0;
        self.phase = Phase::Idle;
        self.session = false;
        self.typed = false;
        self.mic_turn = false;
        self.preface = None;
    }

    /// Mute: the microphone is closed at once and stays closed (the caller keeps the state across restarts).
    pub fn set_muted(&mut self, muted: bool) {
        if muted {
            let keep = self.session;
            self.stop();
            self.session = keep;
            self.info("Muted: the microphone is off.");
        } else {
            self.info("Unmuted.");
        }
        self.muted = muted;
    }

    pub fn is_muted(&self) -> bool {
        self.muted
    }

    /// A line of information (not a failure).
    fn info(&mut self, t: &str) {
        self.note = t.to_string();
        self.failed = false;
    }

    /// A step failed (the microphone, the speech engine, the model, the speaker): the reason in words, shown as `Failed: ...`.
    fn fail(&mut self, why: &str) {
        self.note = why.to_string();
        self.failed = true;
    }

    fn start_listen(&mut self, purpose: Purpose, deadline_ms: Option<u64>) {
        if self.muted {
            return;
        }
        if let Err(e) = self.p.audio.open() {
            self.fail(&e);
            self.phase = Phase::Idle;
            return;
        }
        let deadline = deadline_ms.map(|d| self.now + d);
        self.phase = Phase::Listen { purpose, started: self.now, deadline, det: PauseDetector::with_pause(self.cfg.pause_ms) };
    }

    /// A tap or a key on the assistant.
    pub fn tap(&mut self, now: u64) {
        self.now = now;
        if self.muted {
            self.info("Muted: unmute first (the microphone is off).");
            return;
        }
        match self.phase {
            Phase::Idle => {
                self.typed = false;
                self.mic_turn = true;
                self.note.clear();
                self.failed = false;
                self.begin_session();
                self.start_listen(Purpose::Request, Some(FIRST_WORD_MS));
            }
            Phase::Listen { purpose, .. } => self.finish_listen(purpose),
            Phase::Speak { .. } => {
                self.p.speaker.stop();
                self.queue.clear();
                self.close_audio();
                self.mic_turn = true;
                self.start_listen(Purpose::Request, Some(FIRST_WORD_MS));
            }
            Phase::Think { .. } => self.stop(),
            Phase::AwaitTap => self.info("Tap Allow or Deny on the card."),
        }
    }

    fn begin_session(&mut self) {
        if self.cfg.continuous {
            self.session = true;
            self.last_active = self.now;
            self.idle_stopped_s = None;
        }
    }

    /// The person's tap or key on the approval card. This is the only way a hard-ask tool is approved.
    pub fn approve(&mut self, id: &str, yes: bool) -> bool {
        match &self.approval {
            Some(a) if a.id == id => {}
            _ => return false,
        }
        self.decide(yes);
        true
    }

    /// The person's tap or key on "did you say ...".
    pub fn confirm(&mut self, yes: bool) -> bool {
        let Some(text) = self.confirm.take() else { return false };
        self.p.speaker.stop();
        self.queue.clear();
        self.close_audio();
        if yes {
            self.send(&text);
        } else {
            self.phase = Phase::Idle;
            self.info("Okay, I did not do anything.");
        }
        true
    }

    fn decide(&mut self, yes: bool) {
        self.decide_as(yes, None);
    }

    /// Decide the card; `voice` is the (heard word, decision) of a spoken answer, written to the audit log.
    fn decide_as(&mut self, yes: bool, voice: Option<(&str, &str)>) {
        let Some(a) = self.approval.take() else { return };
        if let Some((heard, decision)) = voice {
            let asked = if self.asked_line.is_empty() { a.summary.clone() } else { self.asked_line.clone() };
            self.p.log.audit(&asked, heard, decision);
        }
        self.p.speaker.stop();
        self.queue.clear();
        self.close_audio();
        self.unclear = 0;
        self.p.agent.decide(&a.id, yes);
        self.phase = Phase::Think { since: self.now };
    }

    /// Work the person was waiting for has ended (the waker's turn, F-VOICE-37): while the assistant is idle and not muted, the agent is
    /// asked about it with no microphone and no person's turn in the thread, and its answer is spoken like any other. False when it
    /// cannot start now (it is talking, listening, thinking or muted): the caller offers it again.
    pub fn wake_turn(&mut self, now: u64, text: &str) -> bool {
        self.now = now;
        if self.muted || !matches!(self.phase, Phase::Idle) || text.trim().is_empty() {
            return false;
        }
        self.mic_turn = false;
        self.info("Something you were waiting for has finished.");
        self.p.agent.ask(text);
        self.phase = Phase::Think { since: now };
        true
    }

    /// A message the person typed (KI-48321): it goes the way a heard request does (the same agent, tools, cards and spoken answer), with no
    /// microphone and no read-back question (typed words are exact). A word of control ("stop", "mute") is the control. False when it cannot
    /// start now (it is thinking, speaking or waits for a card, or it is muted): the caller offers it again.
    pub fn typed_turn(&mut self, now: u64, text: &str) -> bool {
        self.now = now;
        let text = text.trim();
        if self.muted || text.is_empty() {
            return false;
        }
        match self.phase {
            Phase::Idle => {}
            // a session that listens between turns: the typed message takes over from the open microphone
            Phase::Listen { purpose: Purpose::FollowUp | Purpose::Request, .. } if self.session => self.close_audio(),
            _ => return false,
        }
        if self.approval.is_some() || self.confirm.is_some() {
            return false;
        }
        self.typed = !self.session;
        if !self.session {
            self.mic_turn = false;
        }
        self.note.clear();
        self.failed = false;
        self.heard = text.to_string();
        let norm = normalize(text);
        if let Some(c) = control(&norm) {
            self.do_control(c);
            return true;
        }
        self.send(text);
        true
    }

    fn send(&mut self, text: &str) {
        self.heard = text.to_string();
        self.p.log.record(Who::Person, text);
        self.p.agent.ask(text);
        self.phase = Phase::Think { since: self.now };
    }

    fn speak(&mut self, lines: Vec<String>, then: After) {
        self.p.speaker.stop();
        self.queue = lines.into();
        self.close_audio();
        // the microphone stays open (gated) while it speaks so that talking over it works
        if self.cfg.barge_in && !self.muted && self.p.audio.open().is_err() {
            self.level = 0.0;
        }
        self.phase = Phase::Speak { then, loud_ms: 0 };
    }

    fn say_one(&mut self, line: &str, then: After) {
        self.speak(vec![line.to_string()], then);
    }

    fn follow(&self) -> After {
        // a typed turn never opens the microphone afterwards: only a tap does
        if self.cfg.follow_ms > 0 && !self.typed { After::FollowUp } else { After::Idle }
    }

    fn after(&mut self, then: After) {
        match then {
            After::Idle => self.phase = Phase::Idle,
            After::FollowUp => self.start_listen(Purpose::FollowUp, Some(self.cfg.follow_ms)),
            After::Confirm => self.start_listen(Purpose::Confirm, Some(CONFIRM_WAIT_MS)),
            After::Approval => self.start_listen(Purpose::Approval, Some(APPROVAL_WAIT_MS)),
            After::Tap => self.phase = Phase::AwaitTap,
        }
    }

    // ---------------------------------------------------------------------------------------- listening

    fn finish_listen(&mut self, purpose: Purpose) {
        let pcm = match self.p.audio.take() {
            Ok(p) => p,
            Err(e) => {
                self.fail(&e);
                self.phase = Phase::Idle;
                return;
            }
        };
        self.level = 0.0;
        self.phase = Phase::Idle;
        let heard = self.p.stt.hear(&pcm);
        drop(pcm);
        match heard {
            Ok(h) => self.route(purpose, h),
            Err(e) => self.speech_failed(purpose, &e),
        }
    }

    fn speech_failed(&mut self, purpose: Purpose, why: &str) {
        let none = crate::voicedesk::is_no_words(why);
        match purpose {
            Purpose::FollowUp => {
                // the window closed on silence: no fuss
                self.phase = Phase::Idle;
            }
            Purpose::Approval => self.approval_unclear(""),
            Purpose::Confirm => {
                self.confirm = None;
                self.phase = Phase::Idle;
                self.info("I did not hear a yes, so I did nothing.");
            }
            Purpose::Request => {
                if none {
                    self.info("I did not hear anything. Tap and try again.");
                } else {
                    // the speech engine's own reason (a provider's status, no model, no network): shown as a failure
                    self.fail(why);
                }
                self.phase = Phase::Idle;
            }
        }
    }

    fn route(&mut self, purpose: Purpose, h: Heard) {
        let text = h.text.trim().to_string();
        let norm = normalize(&text);
        if norm.is_empty() {
            return self.speech_failed(purpose, crate::voicedesk::NO_SPEECH);
        }
        match purpose {
            Purpose::Approval => self.route_approval(&norm),
            Purpose::Confirm => {
                if is_yes(&norm) {
                    if let Some(t) = self.confirm.take() {
                        return self.send(&t);
                    }
                } else if is_no(&norm) {
                    self.confirm = None;
                    return self.say_one("Okay, I will not do that.", After::Idle);
                }
                // something else: it is a new request
                self.confirm = None;
                self.route_request(&text, &norm, h.confidence);
            }
            Purpose::Request | Purpose::FollowUp => self.route_request(&text, &norm, h.confidence),
        }
    }

    fn route_request(&mut self, text: &str, norm: &str, confidence: Option<f32>) {
        self.heard = text.to_string();
        if let Some(c) = control(norm) {
            return self.do_control(c);
        }
        // a yes or a no that answers a question the assistant just asked needs no read-back
        let answers_question = (is_yes(norm) || is_no(norm)) && self.last_answer.trim_end().ends_with('?');
        let unsure = confidence.is_some_and(|c| c < self.cfg.min_confidence) || norm.split_whitespace().count() < 2 || norm.chars().count() < 4;
        if unsure && !answers_question {
            self.confirm = Some(text.to_string());
            return self.say_one(&format!("Did you say: {text}? Say yes or no."), After::Confirm);
        }
        self.send(text);
    }

    fn do_control(&mut self, c: Control) {
        match c {
            Control::Stop | Control::Cancel => {
                self.stop();
                self.info("Stopped.");
            }
            Control::Louder => {
                self.p.speaker.louder();
                self.say_one("Louder.", self.follow());
            }
            Control::Quieter => {
                self.p.speaker.quieter();
                self.say_one("Quieter.", self.follow());
            }
            Control::Mute => {
                self.set_muted(true);
            }
            Control::ThatsAll => self.say_one("Okay.", After::Idle),
            Control::Repeat => {
                if self.last_answer.is_empty() {
                    self.say_one("I have nothing to repeat yet.", self.follow());
                } else {
                    let a = self.last_answer.clone();
                    let f = self.follow();
                    self.speak(spoken_form(&a), f);
                }
            }
        }
    }

    fn route_approval(&mut self, norm: &str) {
        let Some(a) = self.approval.clone() else {
            self.phase = Phase::Idle;
            return;
        };
        match confirm_word(norm) {
            Some(false) => return self.decide_as(false, Some((norm, "denied by voice"))),
            Some(true) => {
                if !a.voice_ok {
                    // the hard rule (and the setting): a voice cannot approve this, so a TV or a passer-by cannot either
                    self.p.log.audit(&a.summary, norm, "spoken yes refused: needs a tap on the screen");
                    self.info(SAID_TAP_ONLY);
                    return self.say_one(SAID_TAP_ONLY, After::Tap);
                }
                return self.decide_as(true, Some((norm, "approved by voice")));
            }
            None => {}
        }
        if is_no(norm) {
            return self.decide_as(false, Some((norm, "denied by voice")));
        }
        self.approval_unclear(norm);
    }

    fn approval_unclear(&mut self, heard: &str) {
        let tap_only = self.approval.as_ref().is_some_and(|a| !a.voice_ok);
        self.unclear += 1;
        if self.unclear < 2 {
            return self.say_one("Please say yes or no.", After::Approval);
        }
        if tap_only {
            self.say_one("Tap Allow or Deny on the card.", After::Tap);
        } else {
            self.info("No clear answer, so I did not do it. Cancelled.");
            self.preface = Some(SAID_CANCELLED.to_string());
            self.decide_as(false, Some((heard, "cancelled: no clear answer")));
        }
    }

    // ---------------------------------------------------------------------------------------- the clock

    /// Advance to `now` (milliseconds on any steady clock). Call about every 50 ms.
    pub fn tick(&mut self, now: u64) {
        let dt = now.saturating_sub(self.now).min(1000);
        self.now = now;
        if self.session {
            // something is going on while it thinks, speaks, waits for a card or hears speech (heard in `tick_listen`)
            if !matches!(self.phase, Phase::Idle | Phase::Listen { .. }) || self.approval.is_some() || self.confirm.is_some() {
                self.last_active = now;
            }
            if self.cfg.idle_ms > 0 && now.saturating_sub(self.last_active) >= self.cfg.idle_ms {
                // muted time counts as idle: a muted session still ends at the limit
                let words = self.idle_words();
                let secs = self.cfg.idle_ms / 1000;
                self.stop();
                self.idle_stopped_s = Some(secs);
                self.info(&format!("Stopped listening after {words} idle."));
                return;
            }
        }
        if self.muted {
            return;
        }
        match self.phase {
            Phase::Idle if self.session && self.failed => self.session = false,
            Phase::Idle if self.session && !self.failed && self.approval.is_none() && self.confirm.is_none() => {
                // a continuous session listens again without a tap
                self.start_listen(Purpose::FollowUp, None);
            }
            Phase::Idle | Phase::AwaitTap => {}
            Phase::Listen { .. } => self.tick_listen(),
            Phase::Think { since } => self.tick_think(since),
            Phase::Speak { .. } => self.tick_speak(dt),
        }
    }

    fn tick_listen(&mut self) {
        let level = self.p.audio.level();
        self.level = level;
        let alive = self.p.audio.alive();
        let now = self.now;
        let Phase::Listen { purpose, started, deadline, det } = &mut self.phase else { return };
        let (purpose, started, deadline) = (*purpose, *started, *deadline);
        let pause = det.tick(level, now);
        let heard = det.has_heard();
        if heard {
            self.last_active = now;
        }
        if pause || (heard && !alive) || now.saturating_sub(started) >= MAX_LISTEN_MS && heard {
            return self.finish_listen(purpose);
        }
        if !alive {
            self.close_audio();
            self.fail("The microphone stopped. Is it plugged in and not in use by another program?");
            self.phase = Phase::Idle;
            return;
        }
        if !heard && deadline.is_some_and(|d| now >= d) {
            self.close_audio();
            match purpose {
                Purpose::FollowUp => self.phase = Phase::Idle,
                Purpose::Request if self.session => self.phase = Phase::Idle,
                Purpose::Request => {
                    self.info("I did not hear anything. Tap and try again.");
                    self.phase = Phase::Idle;
                }
                Purpose::Confirm => {
                    self.confirm = None;
                    self.info("I did not hear a yes, so I did nothing.");
                    self.phase = Phase::Idle;
                }
                Purpose::Approval => self.approval_unclear(""),
            }
        }
    }

    fn tick_think(&mut self, since: u64) {
        while let Some(ev) = self.p.agent.poll() {
            match ev {
                AgentEvent::Approval { id, name, summary } => {
                    let hard = is_hard(&name);
                    let mode = if self.cfg.spoken_approvals { ConfirmVoice::All } else { self.cfg.confirm_voice };
                    // only a microphone the person opened with Talk in this turn can answer by voice
                    let voice_ok = self.mic_turn && !self.typed && mode.permits(is_low_risk(&name), hard);
                    self.approval = Some(PendingApproval { id, name, summary: summary.clone(), hard, voice_ok });
                    self.unclear = 0;
                    let ask = if hard {
                        format!("I would like to {}. This one needs a tap on the screen; a spoken yes is not enough.", lower_first(&summary))
                    } else if !voice_ok {
                        format!("I would like to {}. Tap Allow or press Y on the screen; saying no also works.", lower_first(&summary))
                    } else {
                        format!("I would like to {}. Say yes, do it, or no.", lower_first(&summary))
                    };
                    self.said = ask.clone();
                    self.asked_line = summary.clone();
                    // a hard ask listens too: a spoken no denies it, a spoken yes is refused and points to the tap
                    return self.say_one(&ask, if self.typed { After::Tap } else { After::Approval });
                }
                AgentEvent::Final(text) => {
                    // an empty answer (a small model that wrote nothing) is said in words, never in silence
                    let text = if text.trim().is_empty() { "The model did not answer. Please say it again, or type it.".to_string() } else { text };
                    self.p.log.record(Who::Assistant, &text);
                    self.last_answer = text.clone();
                    let mut lines = spoken_form(&text);
                    if let Some(p) = self.preface.take() {
                        lines.insert(0, p);
                    }
                    self.said = lines.join(" ");
                    let f = self.follow();
                    return self.speak(lines, f);
                }
                AgentEvent::Failed(e) => {
                    self.fail(&e);
                    return self.say_one("Sorry, that did not work. The reason is on the screen.", After::Idle);
                }
                AgentEvent::Stopped => {
                    self.phase = Phase::Idle;
                    return;
                }
            }
        }
        if self.now.saturating_sub(since) >= THINK_MAX_MS {
            self.p.agent.cancel();
            self.fail("That took too long, so I stopped it. The model did not answer in time.");
            self.say_one("That is taking too long, so I stopped.", After::Idle);
        }
    }

    fn tick_speak(&mut self, dt: u64) {
        let Phase::Speak { then, loud_ms, .. } = self.phase else { return };
        // barge-in: the microphone is gated by what the assistant itself is playing, so its own echo does not count
        let mut loud = loud_ms;
        // while the question of a card is spoken nothing the microphone hears counts: the window opens only after it ends
        if self.cfg.barge_in && self.p.audio.is_open() && !matches!(then, After::Approval | After::Confirm) {
            let mic = self.p.audio.level();
            let gate = 0.20 + 1.5 * self.p.speaker.level();
            loud = if mic > gate { loud + dt } else { 0 };
            if loud >= BARGE_MS {
                self.p.speaker.stop();
                self.queue.clear();
                self.info("Interrupted.");
                let purpose = match then {
                    After::Approval => Purpose::Approval,
                    After::Confirm => Purpose::Confirm,
                    After::Tap => Purpose::Approval,
                    _ => Purpose::Request,
                };
                // the capture that heard the interruption keeps running: it holds the first words of what the person says
                let det = PauseDetector::with_pause(self.cfg.pause_ms);
                self.phase = Phase::Listen { purpose, started: self.now, deadline: None, det };
                return;
            }
        }
        if let Phase::Speak { loud_ms, .. } = &mut self.phase {
            *loud_ms = loud;
        }
        if self.p.speaker.busy() {
            return;
        }
        match self.queue.pop_front() {
            Some(line) => {
                if let Err(e) = self.p.speaker.say(&line) {
                    // no voice: the words are on the screen; carry on
                    self.fail(&e);
                    self.queue.clear();
                }
            }
            None => {
                // a fresh microphone for the next listening, so the assistant's own echo is not in what is heard
                self.close_audio();
                self.after(then);
            }
        }
    }
}
