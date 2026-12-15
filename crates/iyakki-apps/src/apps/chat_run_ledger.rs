//! A workspace chat's run as a work item while it goes (F-IDE-109; core side F-IDE-107, `iyakki_agent::work_chat`).
//!
//! WHAT: [`RunLedger`] is what the chat app holds for the run it started in an AI IDE workspace. It turns the run's events into reports for the core
//! (`ChatRunReporter`): a tool result is a step (the tool's name only), an approval card is the item's card (it waits for a person), a decision goes on,
//! the end of the run ends the item. [`RunLedger::control`] reads what the person asked through the ledger (`workspace_task_stop`, `workspace_task_pause`)
//! once, for the chat to pass to the run (`cancel`, `pause`).
//! RULES: names and numbers only: the title is "Chat run in <workspace>", a step says the tool's name, the answer, the prompt and tool output never go; a core
//! without a ledger changes nothing about the run.
//! HOW TO REMOVE: delete this file and `chat_run_ledger_tests.rs`, their `mod` line and the three calls in `chat.rs` (`start_run`, `poll_run`).

use std::sync::Arc;

use iyakki_agent_api::WorkApi;
use iyakki_shared::agent::RunEvent;

use super::chat_run_report::{ChatRunReporter, RunControl};

pub struct RunLedger {
    rep: ChatRunReporter,
    id: String,
    /// What was last handed to the run, so it is told once.
    handed: Option<RunControl>,
    /// The end of the run was reported.
    over: bool,
}

impl RunLedger {
    /// The run `n` of this chat began in the workspace `workspace`.
    pub fn begin(work: Arc<dyn WorkApi>, user: &str, workspace: &str, n: u64) -> RunLedger {
        let id = format!("c{}-{n}", std::process::id());
        let mut rep = ChatRunReporter::new(work, user, &id, workspace, &format!("Chat run in {workspace}"));
        rep.begin();
        RunLedger { rep, id, handed: None, over: false }
    }

    /// The work id of the item (`chat-<run>`).
    pub fn work_id(&self) -> String {
        format!("chat-{}", self.id)
    }

    /// One event of the run.
    pub fn event(&mut self, e: &RunEvent) {
        self.over |= matches!(e, RunEvent::Final { .. } | RunEvent::Failed { .. } | RunEvent::Stopped { .. });
        match e {
            RunEvent::ToolResult { name, ok, .. } => self.rep.step(&format!("{} {name}", if *ok { "ran" } else { "failed:" }), 0),
            RunEvent::Approval { id, summary, .. } => self.rep.waiting(id, summary),
            RunEvent::Decision { approved, .. } => self.rep.step(if *approved { "approved: going on" } else { "denied: going on" }, 0),
            RunEvent::Note { text } if text.starts_with("autopilot: step ") => {
                let n: String = text["autopilot: step ".len()..].chars().take_while(char::is_ascii_digit).collect();
                self.rep.step(&format!("autopilot step {n}"), 0)
            }
            RunEvent::Final { .. } => self.rep.finish(true, "finished"),
            RunEvent::Failed { error } => self.rep.finish(false, error),
            RunEvent::Stopped { .. } if self.handed == Some(RunControl::Pause) => self.rep.paused(),
            RunEvent::Stopped { .. } => self.rep.stopped(),
            _ => {}
        }
    }

    /// The run is gone. One that ended without saying how is ended in words (it must not stay "running" in the ledger).
    pub fn close(&mut self) {
        if !self.over {
            self.over = true;
            self.rep.finish(false, "the run ended without a result");
        }
    }

    /// F-IDE-142: what the person sent from the agent inbox since the last call (the answer to the card, messages), once.
    pub fn inbox(&mut self) -> iyakki_agent_api::ChatRunInbox {
        self.rep.inbox()
    }

    /// What the person asked through the ledger since the last call: `Pause` or `Stop` once; `None` when nothing new.
    pub fn control(&mut self) -> Option<RunControl> {
        let c = self.rep.control();
        if c == RunControl::Go || self.handed == Some(c) {
            return None;
        }
        self.handed = Some(c);
        Some(c)
    }
}

#[cfg(test)]
#[path = "chat_run_ledger_tests.rs"]
mod tests;
