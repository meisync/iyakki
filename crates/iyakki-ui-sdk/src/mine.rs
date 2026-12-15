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

#[derive(Clone, Debug, PartialEq)]
pub struct MineStatus {
    pub state: MineState,
    pub mic_open: bool,
    /// What was heard last and what was said last.
    pub heard: String,
    pub said: String,
    pub approvals: Vec<Approval>,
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
        MemMine(Rc::new(RefCell::new(Mem { enabled: true, allowed: true, state: MineState::Idle, heard: String::new(), said: String::new(), approvals: Vec::new(), asked: Vec::new(), no_engine: false })))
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
    pub fn hears(&self, words: &str) {
        self.0.borrow_mut().heard = words.into();
    }
    pub fn says(&self, words: &str) {
        self.0.borrow_mut().said = words.into();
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
        MineStatus { state: m.state, mic_open: m.state == MineState::Listening, heard: m.heard.clone(), said: m.said.clone(), approvals: m.approvals.clone() }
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
}
