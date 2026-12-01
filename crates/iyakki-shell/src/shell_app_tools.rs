//! The chat tools of the SDK apps that are open, served to the core (F-SDK-2480, F-SDK-1605, D-APPTOOLS-01).
//!
//! The shell is the program that holds the open apps. On the heartbeat it (1) tells the core which tools the open apps offer, when the list changes and now and
//! then (the core forgets a program that went quiet), (2) asks the core whether the assistant called one and runs the call in the app, and (3) answers. Nothing
//! here decides who may use a tool or whether the person is asked: the core merges the list under the app's id, asks on its own card and audits; this file only
//! carries the list and the calls. While the screen is locked or nobody is signed in the list is empty and a call is answered with a sentence that says why.

use super::*;
use crate::stale_stats::mark_stale;
use iyakki_core_api::apptools::{ProgramTool, ToolCall};

/// The heartbeats between two looks at the core for a call (one heartbeat is about 33 ms).
const POLL_EVERY: u64 = 3;
/// The heartbeats between two readings of the open apps' lists.
const LIST_EVERY: u64 = 15;
/// The heartbeats after which a list that did not change is told again (the core may have restarted).
const TELL_AGAIN_EVERY: u64 = 150;

#[derive(Default)]
pub(super) struct AppToolsUi {
    /// What the core was told last, for whom, and at which heartbeat.
    told: Vec<ProgramTool>,
    user: String,
    at: u64,
}

impl Shell {
    /// The tools the open apps offer now, as the core takes them (the same tool of one app opened twice is listed once).
    pub(super) fn open_app_tools(&mut self) -> Vec<ProgramTool> {
        let mut out: Vec<ProgramTool> = Vec::new();
        self.each_open_app(&mut |app| {
            for (id, t) in app.app_tools() {
                if !out.iter().any(|o| o.app == id && o.name == t.name) {
                    out.push(ProgramTool { app: id.to_string(), name: t.name, description: t.description, schema: t.schema, ask: t.ask });
                }
            }
        });
        out
    }

    /// Run a call of the assistant in the open app it names.
    pub(super) fn run_app_tool_call(&mut self, call: &ToolCall) -> Result<String, String> {
        if self.is_locked() {
            return Err("the screen is locked: the person has to unlock it first".into());
        }
        let mut found: Option<Result<String, String>> = None;
        self.each_open_app(&mut |app| {
            if found.is_some() || !app.app_tools().iter().any(|(id, t)| *id == call.app && t.name == call.tool) {
                return;
            }
            found = Some(match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.run_app_tool(&call.tool, &call.args))) {
                Ok(r) => r,
                Err(_) => Err(format!("{} stopped while it ran {}", call.app, call.tool)),
            });
        });
        found.unwrap_or_else(|| Err(format!("{} is not open any more", call.app)))
    }

    /// The heartbeat's work: tell the core the list when it changed (or is due again), take one waiting call, run it, answer it.
    pub(super) fn app_tools_tick(&mut self) {
        if self.tick % POLL_EVERY != 0 {
            return;
        }
        let user = match (&self.session, self.is_locked()) {
            (Some(s), false) => s.user.clone(),
            _ => String::new(),
        };
        let core = self.core.clone();
        let tools = core.app_tools();
        // somebody left or the screen locked: the core is told at once that nothing is offered any more
        if user.is_empty() {
            if !self.app_tools.told.is_empty() {
                let who = std::mem::take(&mut self.app_tools.user);
                self.app_tools.told.clear();
                if !who.is_empty() {
                    let _ = tools.publish(&who, &[]);
                }
            }
            return;
        }
        if self.tick % LIST_EVERY == 0 {
            let now = self.open_app_tools();
            let due = self.tick.saturating_sub(self.app_tools.at) >= TELL_AGAIN_EVERY;
            if now != self.app_tools.told || self.app_tools.user != user || (due && !now.is_empty()) {
                if self.app_tools.user != user && !self.app_tools.user.is_empty() {
                    let _ = tools.publish(&self.app_tools.user, &[]);
                }
                // a core with no such facet refuses in words; the list is then not kept as told, so the next reading tries again
                if tools.publish(&user, &now).is_ok() {
                    self.app_tools.told = now;
                    self.app_tools.user = user.clone();
                    self.app_tools.at = self.tick;
                }
            }
        }
        if let Some(call) = tools.next_call(&user) {
            let r = self.run_app_tool_call(&call);
            let _ = tools.answer(&user, &call.id, r);
            mark_stale!(self);
        }
    }
}
