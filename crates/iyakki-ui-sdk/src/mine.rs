//! The MY IYAKKI port (F-SDK-3606): push to talk to the person's assistant, mute, the assistant's approval cards, and the state of the open microphone. The core owns the
//! microphone, the speech engine, the speaker and the chat agent on a worker of its own; the app asks and takes the status with [`MinePort::status`]. Rules that the port and
//! the page keep: the microphone opens only after a tap or key of the person (`talk`); the indicator follows the port's own state, never a guess; an approval is answered by a
//! tap or key only, never by voice and never by a chat tool. The wake phrase is experimental and off by default: it is not in this port. [`MemMine`] is the in-memory port.

use std::cell::RefCell;
use std::rc::Rc;

/// What the assistant is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MineState {
    /// Switched off: nothing listens.
    Off,
    Idle,
    /// The microphone is open and the person is being heard.
    Listening,
    Thinking,
    Speaking,
    /// Muted: the microphone is closed and nothing is spoken.
    Muted,
}

/// A card the assistant raised: a tool that asks the person before it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approval {
    pub id: u32,
    pub tool: String,
    pub summary: String,
}

/// The session and its idle stop (owner 2026-12-17): it keeps listening and ends itself after `limit_s` seconds with nothing heard, said or thought.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdleInfo {
    /// The person's choice in seconds: 30, 60 (the default), 300, or 0 = never.
    pub limit_s: u32,
    /// The person confirmed "never" once.
    pub never_ok: bool,
    /// A session runs now.
    pub session: bool,
    /// Milliseconds until the idle stop; `None` with no session or no limit.
    pub left_ms: Option<u64>,
    /// The last session ended by itself after this many seconds.
    pub stopped_s: Option<u64>,
}

impl Default for IdleInfo {
    fn default() -> Self {
        IdleInfo { limit_s: 60, never_ok: false, session: false, left_ms: None, stopped_s: None }
    }
}

/// The words of an idle time ("30 seconds", "1 minute", "5 minutes", "never").
pub fn idle_words(s: u32) -> String {
    match s {
        0 => "never".into(),
        n if n < 60 => format!("{n} seconds"),
        60 => "1 minute".into(),
        n if n % 60 == 0 => format!("{} minutes", n / 60),
        n => format!("{n} seconds"),
    }
}

/// The last milliseconds before an idle stop in which the page warns.
pub const IDLE_WARN_MS: u64 = 10_000;

/// The allowed idle choices in seconds.
pub const IDLE_CHOICES: [u32; 4] = [30, 60, 300, 0];

#[derive(Clone, Debug, PartialEq)]
pub struct MineStatus {
    pub state: MineState,
    pub mic_open: bool,
    /// What was heard last and what was said last.
    pub heard: String,
    pub said: String,
    pub approvals: Vec<Approval>,
    /// The model the assistant answers with, once it runs (`provider/model` and where the choice came from); empty while no worker runs (KI-24700).
    pub model: String,
    /// The line about what just happened (an error, "I did not hear anything"); empty when there is none. Never empty after a failure.
    pub note: String,
    /// The last step failed: `note` is the reason (the page shows it in words, never only "Idle").
    pub failed: bool,
    /// Other models already configured and enabled in Settings -> Models (names only; never chosen or switched silently).
    pub others: Vec<String>,
    /// The idle stop of the continuous session.
    pub idle: IdleInfo,
    /// Milliseconds left of the short window in which a spoken yes or no is awaited (None: no such window).
    pub listen_left_ms: Option<u64>,
}

/// What a failure is, so the page can say what to do. Told from the provider's own words (status code or phrases).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailKind {
    /// 402, credit depleted, billing, quota: the provider account needs funds or another plan.
    Billing,
    /// 401, 403, a key problem.
    Auth,
    /// 429, too many requests.
    Rate,
    /// The provider could not be reached.
    Network,
    /// No model or no microphone or no speech engine: a setup problem.
    Setup,
    /// The model did not answer in time (the watchdog, a time or step limit): a slow local model, not a fault.
    Slow,
    /// The request does not fit the model's context window.
    Window,
    Other,
}

/// The status code in a provider's sentence (`(402)`, `status 402`, `HTTP 429`), when there is one.
pub fn failure_code(reason: &str) -> Option<u16> {
    let b = reason.as_bytes();
    let mut i = 0;
    while i + 3 <= b.len() {
        if b[i..i + 3].iter().all(u8::is_ascii_digit) && (i == 0 || !b[i - 1].is_ascii_alphanumeric()) && (i + 3 == b.len() || !b[i + 3].is_ascii_alphanumeric()) {
            if let Ok(n) = reason[i..i + 3].parse::<u16>() {
                if matches!(n, 400 | 401 | 402 | 403 | 404 | 408 | 413 | 429 | 500..=599) {
                    return Some(n);
                }
            }
        }
        i += 1;
    }
    None
}

pub fn failure_kind(reason: &str) -> FailKind {
    let l = reason.to_ascii_lowercase();
    let code = failure_code(reason);
    if code == Some(402) || l.contains("credit") || l.contains("billing") || l.contains("quota") || l.contains("insufficient") || l.contains("payment") {
        FailKind::Billing
    } else if matches!(code, Some(401 | 403)) || l.contains("api key") || l.contains("refused the key") || l.contains("not accept the key") || l.contains("unauthor") {
        FailKind::Auth
    } else if code == Some(429) || l.contains("too many requests") || l.contains("rate limit") {
        FailKind::Rate
    } else if l.contains("could not reach") || l.contains("network") || l.contains("timed out") || l.contains("connection") || l.contains("offline") || matches!(code, Some(500..=599)) {
        FailKind::Network
    } else if l.contains("context window") || l.contains("context size") || l.contains("exceeds the available context") {
        FailKind::Window
    } else if l.contains("watchdog") || l.contains("kept thinking") || l.contains("no answer") || l.contains("time limit") || l.contains("step limit") || l.contains("took too long") {
        FailKind::Slow
    } else if l.contains("no model") || l.contains("microphone") || l.contains("speech engine") || l.contains("not enabled") {
        FailKind::Setup
    } else {
        FailKind::Other
    }
}

/// The reason on one line, cut at a word end with `...` after `max` characters (control characters gone).
pub fn trim_reason(reason: &str, max: usize) -> String {
    let one: String = reason.split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).collect();
    if one.chars().count() <= max {
        return one;
    }
    let cut: String = one.chars().take(max).collect();
    let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |(a, _)| a).trim_end_matches([',', ';', ':']).to_string();
    format!("{cut}...")
}

/// The words for the status line: `Failed: <reason>` (the provider's own sentence, trimmed but readable).
pub fn failure_headline(reason: &str) -> String {
    format!("Failed: {}", trim_reason(reason, 320))
}

/// What to do about it, in words. `others` are the other configured models (names), offered in the text only: nothing is switched without the person.
pub fn failure_hint(reason: &str, others: &[String]) -> String {
    let kind = failure_kind(reason);
    let mut t = match kind {
        FailKind::Billing => "The model's provider says the account has no credit or quota left. Open Settings > Models to pick another model, or top up the provider account.".to_string(),
        FailKind::Auth => "The provider did not accept the key. Open Settings > Models to check the key or pick another model.".to_string(),
        FailKind::Rate => "The provider says there were too many requests. Wait a little and press Talk again, or open Settings > Models to pick another model.".to_string(),
        FailKind::Network => "The provider could not be reached. Check the network and press Talk again, or open Settings > Models to pick another model.".to_string(),
        FailKind::Setup => "Open Settings > Voice or Settings > Models to finish the setup, then press Talk again.".to_string(),
        FailKind::Slow => "The model did not answer in time. A model that runs on this computer's processor reads about 90 words of the request a second, so a long request can take minutes. Press Talk and ask something shorter, or open Settings > Models to pick a faster model.".to_string(),
        FailKind::Window => "The request is bigger than the model's context window. Open Settings > Models to pick a model with a bigger window (or raise the context size of this one on its server), then press Talk again.".to_string(),
        FailKind::Other => "Press Talk to try again, or open Settings > Models to pick another model.".to_string(),
    };
    if matches!(kind, FailKind::Billing | FailKind::Auth | FailKind::Rate | FailKind::Network) && !others.is_empty() {
        let list = others.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
        t.push_str(&format!(" Other models you have set up: {list}. Pick one in Settings > Models; nothing is switched for you."));
    }
    t
}

/// The audit detail of a failure: the kind and the status code only (never keys, never what was said).
pub fn failure_audit(reason: &str) -> String {
    let k = match failure_kind(reason) {
        FailKind::Billing => "billing",
        FailKind::Auth => "auth",
        FailKind::Rate => "rate",
        FailKind::Network => "network",
        FailKind::Setup => "setup",
        FailKind::Slow => "slow (the model did not answer in time)",
        FailKind::Window => "window (the request does not fit the model's context)",
        FailKind::Other => "other",
    };
    match failure_code(reason) {
        Some(c) => format!("failed: {k} status {c}"),
        None => format!("failed: {k}"),
    }
}

pub trait MinePort {
    /// The Voice right and what the assistant needs are there (`Err` is the sentence).
    fn ready(&mut self) -> Result<(), String>;
    fn enabled(&mut self) -> bool;
    /// Switch the assistant on or off (a setting of the person).
    fn set_enabled(&mut self, on: bool) -> Result<(), String>;
    fn status(&mut self) -> MineStatus;
    /// Push to talk: the person's own act; the microphone opens now.
    fn talk(&mut self) -> Result<(), String>;
    /// End what is running (listening, thinking or speaking).
    fn stop(&mut self);
    fn mute(&mut self, on: bool) -> Result<(), String>;
    /// The person's answer to an approval card, from a tap or key.
    fn answer(&mut self, id: u32, allow: bool) -> Result<(), String>;
    /// KI-48321: a message the person typed instead of spoke. It goes the way a heard request does (the same agent, tools, approval cards and spoken answer)
    /// and the microphone is not opened. The words are never written to the audit log.
    fn type_message(&mut self, _text: &str) -> Result<(), String> {
        Err("Typing to My IYAKKI is not available here.".into())
    }
    /// Save "stop listening after being idle for" (30, 60, 300 seconds, or 0 = never). `confirmed` is the person's yes to "never" (asked once).
    fn set_idle(&mut self, _secs: u32, _confirmed: bool) -> Result<(), String> {
        Err("The idle timeout cannot be changed here.".into())
    }
}

struct Mem {
    enabled: bool,
    allowed: bool,
    state: MineState,
    heard: String,
    said: String,
    approvals: Vec<Approval>,
    asked: Vec<String>,
    no_engine: bool,
    model: String,
    note: String,
    failed: bool,
    others: Vec<String>,
    listen_left_ms: Option<u64>,
    idle: IdleInfo,
}

#[derive(Clone)]
pub struct MemMine(Rc<RefCell<Mem>>);

impl Default for MemMine {
    fn default() -> Self {
        MemMine::new()
    }
}

impl MemMine {
    /// Switched on and idle.
    pub fn new() -> MemMine {
        MemMine(Rc::new(RefCell::new(Mem { enabled: true, allowed: true, state: MineState::Idle, heard: String::new(), said: String::new(), approvals: Vec::new(), asked: Vec::new(), no_engine: false, model: String::new(), note: String::new(), failed: false, others: Vec::new(), idle: IdleInfo::default(), listen_left_ms: None })))
    }
    pub fn off() -> MemMine {
        let m = MemMine::new();
        {
            let mut s = m.0.borrow_mut();
            s.enabled = false;
            s.state = MineState::Off;
        }
        m
    }
    pub fn forbidden() -> MemMine {
        let m = MemMine::new();
        m.0.borrow_mut().allowed = false;
        m
    }
    /// Switched off, and no speech engine to switch it on with.
    pub fn no_engine() -> MemMine {
        let m = MemMine::off();
        m.0.borrow_mut().no_engine = true;
        m
    }
    /// The assistant moves on by itself (a test plays the worker).
    pub fn go(&self, state: MineState) {
        self.0.borrow_mut().state = state;
    }
    /// The model the assistant says it answers with.
    /// A yes or no is awaited with this many milliseconds left (None: not awaited).
    pub fn awaiting_answer(&self, left_ms: Option<u64>) {
        self.0.borrow_mut().listen_left_ms = left_ms;
    }

    pub fn uses(&self, model: &str) {
        self.0.borrow_mut().model = model.into();
    }
    /// The last step failed with this reason (the assistant is back to idle, as the real worker is).
    pub fn fails(&self, reason: &str) {
        let mut m = self.0.borrow_mut();
        m.state = MineState::Idle;
        m.note = reason.into();
        m.failed = true;
    }
    /// Other models that are configured (names).
    pub fn others(&self, names: &[&str]) {
        self.0.borrow_mut().others = names.iter().map(|s| s.to_string()).collect();
    }
    pub fn hears(&self, words: &str) {
        self.0.borrow_mut().heard = words.into();
    }
    pub fn says(&self, words: &str) {
        self.0.borrow_mut().said = words.into();
    }
    /// A session runs (or not) with this much time left (ms) and this limit in seconds.
    pub fn session(&self, left_ms: Option<u64>, limit_s: u32) {
        let mut m = self.0.borrow_mut();
        m.idle.session = true;
        m.idle.left_ms = left_ms;
        m.idle.limit_s = limit_s;
    }
    /// The session ended by itself after `secs` idle, with the line the assistant says.
    pub fn stopped_after(&self, secs: u64, line: &str) {
        let mut m = self.0.borrow_mut();
        m.idle.session = false;
        m.idle.left_ms = None;
        m.idle.stopped_s = Some(secs);
        m.note = line.into();
    }
    /// The saved idle limit in seconds.
    pub fn idle_limit(&self) -> u32 {
        self.0.borrow().idle.limit_s
    }
    /// The assistant raises an approval card.
    pub fn raise(&self, id: u32, tool: &str, summary: &str) {
        self.0.borrow_mut().approvals.push(Approval { id, tool: tool.into(), summary: summary.into() });
    }
    pub fn asked(&self) -> Vec<String> {
        self.0.borrow().asked.clone()
    }
}

impl MinePort for MemMine {
    fn ready(&mut self) -> Result<(), String> {
        let m = self.0.borrow();
        if !m.allowed {
            return Err("Voice is not enabled for your account.".into());
        }
        if m.no_engine {
            return Err("No speech engine is set up. Install one with Settings -> Models or choose one in Settings -> Voice.".into());
        }
        Ok(())
    }
    fn enabled(&mut self) -> bool {
        self.0.borrow().enabled
    }
    fn set_enabled(&mut self, on: bool) -> Result<(), String> {
        if on {
            self.ready()?;
        }
        let mut m = self.0.borrow_mut();
        m.asked.push(format!("enable {on}"));
        m.enabled = on;
        m.state = if on { MineState::Idle } else { MineState::Off };
        if !on {
            m.approvals.clear();
        }
        Ok(())
    }
    fn status(&mut self) -> MineStatus {
        let m = self.0.borrow();
        MineStatus { state: m.state, mic_open: m.state == MineState::Listening, heard: m.heard.clone(), said: m.said.clone(), approvals: m.approvals.clone(), model: m.model.clone(), note: m.note.clone(), failed: m.failed, others: m.others.clone(), idle: m.idle.clone(), listen_left_ms: m.listen_left_ms }
    }
    fn talk(&mut self) -> Result<(), String> {
        self.ready()?;
        let mut m = self.0.borrow_mut();
        if !m.enabled {
            return Err("My IYAKKI is off. Turn it on first.".into());
        }
        if m.state == MineState::Muted {
            return Err("My IYAKKI is muted. Unmute it first.".into());
        }
        m.asked.push("talk".into());
        m.state = MineState::Listening;
        m.note.clear();
        m.failed = false;
        Ok(())
    }
    fn stop(&mut self) {
        let mut m = self.0.borrow_mut();
        m.asked.push("stop".into());
        if matches!(m.state, MineState::Listening | MineState::Thinking | MineState::Speaking) {
            m.state = MineState::Idle;
        }
    }
    fn mute(&mut self, on: bool) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        if !m.enabled {
            return Err("My IYAKKI is off.".into());
        }
        m.asked.push(format!("mute {on}"));
        m.state = if on { MineState::Muted } else { MineState::Idle };
        Ok(())
    }
    fn type_message(&mut self, text: &str) -> Result<(), String> {
        self.ready()?;
        let text = text.trim();
        if text.is_empty() {
            return Err("Type a message first.".into());
        }
        let mut m = self.0.borrow_mut();
        if !m.enabled {
            return Err("My IYAKKI is off. Turn it on first.".into());
        }
        if m.state == MineState::Muted {
            return Err("My IYAKKI is muted. Unmute it first.".into());
        }
        m.asked.push(format!("type {text}"));
        m.heard = text.to_string();
        m.state = MineState::Thinking;
        m.note.clear();
        m.failed = false;
        Ok(())
    }
    fn set_idle(&mut self, secs: u32, confirmed: bool) -> Result<(), String> {
        if !IDLE_CHOICES.contains(&secs) {
            return Err("Choose 30 seconds, 1 minute, 5 minutes or never (0).".into());
        }
        let mut m = self.0.borrow_mut();
        if secs == 0 && !m.idle.never_ok && !confirmed {
            return Err("Never stopping needs your confirmation first.".into());
        }
        if secs == 0 {
            m.idle.never_ok = true;
        }
        m.asked.push(format!("idle {secs}"));
        m.idle.limit_s = secs;
        Ok(())
    }
    fn answer(&mut self, id: u32, allow: bool) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        let Some(i) = m.approvals.iter().position(|a| a.id == id) else { return Err("That card is already answered.".into()) };
        let a = m.approvals.remove(i);
        m.asked.push(format!("answer {} {}", a.tool, if allow { "allow" } else { "deny" }));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_microphone_opens_only_on_talk_and_the_status_follows_the_port() {
        let mut p = MemMine::new();
        assert!(!p.status().mic_open);
        p.talk().unwrap();
        assert!(p.status().mic_open && p.status().state == MineState::Listening);
        p.stop();
        assert!(!p.status().mic_open);
    }

    #[test]
    fn off_muted_forbidden_and_no_engine_are_refused_in_words() {
        assert!(MemMine::off().talk().unwrap_err().contains("off"));
        assert!(MemMine::forbidden().talk().unwrap_err().contains("Voice"));
        assert!(MemMine::no_engine().set_enabled(true).unwrap_err().contains("No speech engine"));
        let mut p = MemMine::new();
        p.mute(true).unwrap();
        assert!(p.talk().unwrap_err().contains("muted"));
        p.mute(false).unwrap();
        p.talk().unwrap();
    }

    #[test]
    fn a_card_is_answered_once_and_switching_off_clears_the_cards() {
        let mut p = MemMine::new();
        p.raise(1, "files_delete", "Delete notes.txt");
        p.raise(2, "wifi_join", "Join Home");
        p.answer(1, true).unwrap();
        assert!(p.answer(1, true).unwrap_err().contains("already"));
        assert_eq!(p.asked(), vec!["answer files_delete allow".to_string()]);
        p.set_enabled(false).unwrap();
        assert!(p.status().approvals.is_empty() && p.status().state == MineState::Off);
    }

    #[test]
    fn failures_are_told_by_code_and_phrase_and_trimmed_readably() {
        let g = "Google answered with an unexpected status (402). Google said: Your prepayment credits are depleted.";
        assert_eq!((failure_code(g), failure_kind(g)), (Some(402), FailKind::Billing));
        assert_eq!(failure_kind("status 429 too many requests"), FailKind::Rate);
        assert_eq!(failure_kind("Google refused the key"), FailKind::Auth);
        assert_eq!(failure_kind("Could not reach the host: connection refused"), FailKind::Network);
        assert_eq!(failure_kind("No microphone was found"), FailKind::Setup);
        assert_eq!(failure_code("took 4020 ms"), None);
        // KI-48266: a slow model and a window that is too small are told in words, not as `other`
        let slow = "watchdog: the model kept thinking for 120 s with no answer, twice.";
        assert_eq!(failure_kind(slow), FailKind::Slow);
        assert!(failure_hint(slow, &[]).contains("did not answer in time") && failure_audit(slow).starts_with("failed: slow"), "{}", failure_audit(slow));
        let big = "This model's context window is too small for the request.";
        assert_eq!(failure_kind(big), FailKind::Window);
        assert!(failure_hint(big, &[]).contains("context window") && failure_audit(big).starts_with("failed: window"));
        assert_ne!(failure_audit("something odd"), failure_audit(slow));
        let long = "word ".repeat(200);
        let t = trim_reason(&long, 50);
        assert!(t.ends_with("...") && t.chars().count() <= 53 && !t.contains("wor..."), "{t}");
        assert_eq!(failure_audit(g), "failed: billing status 402");
        assert!(!failure_audit("key sk-abc123 wrong").contains("sk-"));
        let h = failure_hint(g, &["a/b".to_string()]);
        assert!(h.contains("Settings > Models") && h.contains("top up") && h.contains("a/b") && h.contains("nothing is switched"), "{h}");
        assert!(!failure_hint("No microphone was found", &["a/b".to_string()]).contains("a/b"), "a setup problem is not fixed by another model");
    }
}
