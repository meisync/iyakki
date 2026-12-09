//! The workspace chat's run reports itself to the core's work ledger (F-IDE-107; design docs/development/IDE-BACKGROUND-CORE-DESIGN.md).
//!
//! WHAT: [`ChatRunReporter`] is what the AI IDE's chat run holds for one run: `begin`, `step`, `waiting` (a card), `paused`, `finish`, `stopped`, and `control`
//! (what the person asked through the ledger: go, pause, stop, read between the run's steps). It only talks to the core (`WorkApi::chat_run_report` and
//! `chat_run_control`); the core keeps the item, decides whose it is and asks the person before cancel and pause. A core that serves no ledger never stops the
//! run: the reporter notes it once.
//! RULES: names and numbers only (no goal, no prompt, no answer text); a card waits for a person.
//! HOW TO REMOVE: delete this file and `chat_run_report_tests.rs` and the `pub mod` line in mod.rs.

use std::sync::Arc;

use iyakki_agent_api::{ChatRunInbox, ChatRunView, WorkApi, WORK_UNAVAILABLE};

/// What the person asked of the run through the ledger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunControl {
    Go,
    Pause,
    Stop,
}

pub struct ChatRunReporter {
    work: Arc<dyn WorkApi>,
    user: String,
    view: ChatRunView,
    unavailable: bool,
}

impl ChatRunReporter {
    pub fn new(work: Arc<dyn WorkApi>, user: &str, run: &str, workspace: &str, title: &str) -> ChatRunReporter {
        ChatRunReporter { work, user: user.to_string(), view: ChatRunView { run: run.to_string(), workspace: workspace.to_string(), title: title.to_string(), state: "running".into(), ..Default::default() }, unavailable: false }
    }

    fn send(&mut self) {
        match self.work.chat_run_report(&self.user, &self.view) {
            Ok(()) => {}
            Err(e) if e == WORK_UNAVAILABLE => self.unavailable = true,
            Err(e) => log::warn!("chat run {}: the core did not take the report: {e}", self.view.run),
        }
    }

    fn set(&mut self, state: &str, text: &str, pct: Option<u8>) {
        self.view.state = state.into();
        self.view.text = text.into();
        if let Some(p) = pct {
            self.view.pct = p.min(100);
        }
        if state != "needs_you" {
            self.view.card = None;
        }
        self.send();
    }

    pub fn begin(&mut self) {
        self.set("running", "started", Some(0));
    }
    pub fn step(&mut self, text: &str, pct: u8) {
        self.set("running", text, Some(pct));
    }
    /// The run waits for the person's answer to a card (the card id and its one line).
    pub fn waiting(&mut self, card: &str, line: &str) {
        self.view.card = Some((card.to_string(), line.to_string()));
        self.set("needs_you", "waiting for your answer", None);
    }
    pub fn paused(&mut self) {
        self.set("paused", "paused as asked", None);
    }
    pub fn stopped(&mut self) {
        self.set("stopped", "stopped as asked", None);
    }
    pub fn finish(&mut self, ok: bool, text: &str) {
        self.set(if ok { "done" } else { "failed" }, text, None);
    }

    /// What the person asked: read between steps.
    pub fn control(&mut self) -> RunControl {
        match self.work.chat_run_control(&self.user, &self.view.run).as_deref() {
            Ok("pause") => RunControl::Pause,
            Ok("stop") => RunControl::Stop,
            Ok(_) => RunControl::Go,
            Err(e) => {
                if e == WORK_UNAVAILABLE {
                    self.unavailable = true;
                }
                RunControl::Go
            }
        }
    }

    /// F-IDE-142: what the person sent from the agent inbox (the answer to the card, messages), taken once; nothing when the core serves no ledger.
    pub fn inbox(&mut self) -> ChatRunInbox {
        match self.work.chat_run_inbox(&self.user, &self.view.run) {
            Ok(i) => i,
            Err(e) => {
                if e == WORK_UNAVAILABLE {
                    self.unavailable = true;
                }
                ChatRunInbox::default()
            }
        }
    }

    /// Did the core say it serves no ledger?
    pub fn unavailable(&self) -> bool {
        self.unavailable
    }
}

#[cfg(test)]
#[path = "chat_run_report_tests.rs"]
mod tests;
