//! The SDK's `WorkPort` over the core's work ledger (F-IDE-93): what the AI IDE's Background line is handed.
//!
//! WHAT: [`CoreWorkPort`] maps the agent API's `WorkApi` (the facade getter `host_probe().work(..)`) to the SDK's plain types for ONE signed-in
//! person. The port only maps; the core decides everything (whose ledger, what a change needs, the audit line).
//! RULES: `set_keep` goes to the core with the yes only because the SDK view asked the person first; when the core is served from another program it
//! asks again on the wire (the wire refuses a change without `confirmed`, the core's own approval card is the second lock).
//! HOW TO REMOVE: delete this file, its `pub mod` line in mod.rs and the `with_background` call in `sdk_apps.rs`.

use std::sync::Arc;

use iyakki_agent_api::{WorkApi, WorkDigestView, WORK_UNAVAILABLE};
use iyakki_ui_sdk::work::{WorkError, WorkItemRow, WorkLine, WorkPort, WorkRun, WorkspaceRun};

pub struct CoreWorkPort {
    work: Arc<dyn WorkApi>,
    user: String,
}

impl CoreWorkPort {
    /// Over the facet the core gave (`crate::agent().host_probe().work(data_dir)`), for `user`.
    pub fn new(work: Arc<dyn WorkApi>, user: &str) -> CoreWorkPort {
        CoreWorkPort { work, user: user.to_string() }
    }
}

fn err(e: String) -> WorkError {
    if e == WORK_UNAVAILABLE {
        WorkError::Unavailable
    } else {
        WorkError::Refused(e)
    }
}

/// The core's digest as the line the strip says.
pub fn line_of(d: WorkDigestView) -> WorkLine {
    WorkLine { running: d.count("running") + d.count("leased"), queued: d.count("queued"), waiting: d.count("needs_approval"), blocked: d.count("blocked"), failed: d.count("failed") + d.count("poisoned") + d.count("expired"), cost_cents: d.cost_cents, kept: d.kept, killed: d.killed }
}

impl WorkPort for CoreWorkPort {
    fn background(&mut self) -> Result<WorkLine, WorkError> {
        self.work.digest(&self.user, "").map(line_of).map_err(err)
    }
    fn keep(&mut self, session: &str) -> Result<bool, WorkError> {
        self.work.keep(&self.user, session).map_err(err)
    }
    fn set_keep(&mut self, session: &str, on: bool) -> Result<String, WorkError> {
        self.work.set_keep(&self.user, session, on, true).map(|r| r.text).map_err(err)
    }
    /// F-IDE-94: the person's workspaces that have work in the core, for the picker.
    fn workspaces(&mut self) -> Result<Vec<WorkspaceRun>, WorkError> {
        let all = self.work.workspaces(&self.user).map_err(err)?;
        Ok(all.into_iter().map(|w| WorkspaceRun { session: w.session, running: w.running, queued: w.queued, waiting: w.waiting, open: w.open, keep: w.keep, held: w.held, folder: w.folder }).collect())
    }
    /// F-IDE-104: the runs of the person's workspaces, read only.
    fn runs(&mut self, session: &str) -> Result<Vec<WorkRun>, WorkError> {
        let all = self.work.items(&self.user, session, 100).map_err(err)?;
        Ok(all.into_iter().map(|i| WorkRun { id: i.id, workspace: i.workspace, title: i.title, state: i.state.replace('_', " "), waits_for: i.waits_for, pct: i.pct, paused: i.paused }).collect())
    }
    fn background_of(&mut self, session: &str) -> Result<WorkLine, WorkError> {
        self.work.digest(&self.user, session).map(line_of).map_err(err)
    }
    /// F-SDK-9995: the Work pane's rows are the core's items of every workspace of the person. The core's item view carries no edges, host or
    /// card id, so `needs` and `host` are empty here and a card's line is what the item waits for (the digest above gives the same counts).
    fn items(&mut self) -> Result<Vec<WorkItemRow>, WorkError> {
        let all = self.work.items(&self.user, "", 200).map_err(err)?;
        Ok(all
            .into_iter()
            .map(|i| WorkItemRow {
                card: if i.state == "needs_approval" { i.waits_for.clone() } else { String::new() },
                id: i.id,
                title: i.title,
                state: i.state,
                waits_for: i.waits_for,
                pct: i.pct,
                paused: i.paused,
                ..WorkItemRow::default()
            })
            .collect())
    }
    /// The person pressed Cancel and said yes (the view asks first; the core's own question is the second lock).
    fn cancel(&mut self, id: &str) -> Result<String, WorkError> {
        self.work.cancel(&self.user, id, true).map(|r| r.text).map_err(err)
    }
    /// The facet pauses and has no resume, no retry and no plan calls yet: those are said in words and nothing is sent.
    fn pause(&mut self, id: &str, on: bool) -> Result<String, WorkError> {
        if !on {
            return Err(WorkError::Refused("Resuming a paused item is not served by this core yet.".into()));
        }
        self.work.pause(&self.user, id, true).map(|r| r.text).map_err(err)
    }
    fn retry(&mut self, _id: &str) -> Result<String, WorkError> {
        Err(WorkError::Refused("Retrying an item is not served by this core yet.".into()))
    }
    fn plan_accept(&mut self, _id: &str) -> Result<String, WorkError> {
        Err(WorkError::Refused("Accepting a plan is not served by this core yet.".into()))
    }
    fn plan_reject(&mut self, _id: &str) -> Result<String, WorkError> {
        Err(WorkError::Refused("Rejecting a plan is not served by this core yet.".into()))
    }
}

/// The SDK's `AgentsPort` over the core's work facet (F-IDE-130..132): what the AI IDE's agent inbox is handed, for ONE signed-in person.
///
/// The port only maps. RULE: every change goes to the core with `confirmed` because the SDK view calls it only for the person's own press on a
/// labelled button (Stop after its own Yes; Allow and Deny on the card's own buttons: see `agentinboxview.rs`). Nothing else in this program calls
/// `answer`. When the core is served from another program the wire audits the press with the account (`served_work.rs`).
/// HOW TO REMOVE: delete this struct and its impl, and the `with_agents` call in `sdk_apps.rs`.
pub struct CoreAgentsPort {
    work: Arc<dyn WorkApi>,
    user: String,
}

impl CoreAgentsPort {
    pub fn new(work: Arc<dyn WorkApi>, user: &str) -> CoreAgentsPort {
        CoreAgentsPort { work, user: user.to_string() }
    }
}

impl iyakki_ui_sdk::agentinbox::AgentsPort for CoreAgentsPort {
    /// F-MOB-14: the counts of the person's background work (the core's own digest, names and numbers only).
    fn background(&mut self) -> Result<WorkLine, WorkError> {
        self.work.digest(&self.user, "").map(line_of).map_err(err)
    }
    fn agents(&mut self) -> Result<iyakki_ui_sdk::agentinbox::AgentList, WorkError> {
        let v = self.work.agents(&self.user, 200).map_err(err)?;
        Ok(iyakki_ui_sdk::agentinbox::AgentList { now: v.now, runs: v.agents.into_iter().map(iyakki_chatrun::apps::chat_work::agent_run).collect() })
    }
    fn workspaces(&mut self) -> Result<Vec<WorkspaceRun>, WorkError> {
        // F-IDE-143: the switcher lists the workspaces of the person's AI IDE list too (a core without that call gives the ones that have work)
        match self.work.ide_workspaces(&self.user) {
            Ok(all) => Ok(all.into_iter().map(|w| WorkspaceRun { session: w.session, running: w.running, queued: w.queued, waiting: w.waiting, open: w.open, keep: w.keep, held: w.held, folder: w.folder }).collect()),
            Err(e) if e.contains("does not serve") || e.contains("unavailable") => CoreWorkPort::new(self.work.clone(), &self.user).workspaces(),
            Err(e) => Err(err(e)),
        }
    }
    fn talk(&mut self, id: &str) -> Result<Vec<iyakki_ui_sdk::agentinbox::TalkLine>, WorkError> {
        Ok(self.work.talk(&self.user, id, 200).map_err(err)?.into_iter().map(|l| iyakki_ui_sdk::agentinbox::TalkLine { who: l.who, text: l.text }).collect())
    }
    fn subtasks(&mut self, id: &str) -> Result<Vec<iyakki_ui_sdk::agentinbox::Subtask>, WorkError> {
        Ok(self.work.subtasks(&self.user, id).map_err(err)?.subtasks.into_iter().map(|s| iyakki_ui_sdk::agentinbox::Subtask { id: s.id, title: s.title, state: s.state, waits_for: s.waits_for, owner: s.owner }).collect())
    }
    /// The person pressed Send on a message about this subtask (the view asks first).
    fn tell_subtask(&mut self, id: &str, subtask: &str, text: &str) -> Result<String, WorkError> {
        self.work.tell_subtask(&self.user, id, subtask, text, true).map(|r| r.text).map_err(err)
    }
    /// The person typed a model and (after the view's own question) said Yes: the core hands the stopped run on. Without `confirmed` it checks and answers with its question.
    fn hand_on_model(&mut self, id: &str, model: &str, confirmed: bool) -> Result<(bool, String), WorkError> {
        self.work.hand_on_model(&self.user, id, model, confirmed).map(|r| (r.done, r.text)).map_err(err)
    }
    fn templates(&mut self) -> Result<Vec<iyakki_ui_sdk::agentinbox::StartTemplate>, WorkError> {
        Ok(self.work.start_templates(&self.user).map_err(err)?.into_iter().map(|t| iyakki_ui_sdk::agentinbox::StartTemplate { id: t.id, workspace: t.workspace, title: t.title, goal: t.goal }).collect())
    }
    fn set_templates(&mut self, t: &[iyakki_ui_sdk::agentinbox::StartTemplate]) -> Result<(), WorkError> {
        let all: Vec<iyakki_agent_api::WorkTemplateView> = t.iter().map(|t| iyakki_agent_api::WorkTemplateView { id: t.id.clone(), workspace: t.workspace.clone(), title: t.title.clone(), goal: t.goal.clone() }).collect();
        self.work.set_start_templates(&self.user, &all).map_err(err)
    }
    /// The person pressed a saved start and said yes (the view asks first; the core's own question comes back when `confirmed` is false).
    fn start_template(&mut self, workspace: &str, title: &str, goal: &str, confirmed: bool) -> Result<(bool, String), WorkError> {
        self.work.assign(&self.user, workspace, title, goal, confirmed).map(|r| (r.done, r.text)).map_err(err)
    }
    fn search_talk(&mut self, query: &str) -> Result<Vec<iyakki_ui_sdk::agentinbox::TalkHit>, WorkError> {
        Ok(self.work.search_talk(&self.user, query, 20).map_err(err)?.into_iter().map(|h| iyakki_ui_sdk::agentinbox::TalkHit { id: h.work, snippet: h.snippet }).collect())
    }
    fn prefs(&mut self) -> Result<iyakki_ui_sdk::agentinbox::InboxPrefs, WorkError> {
        let p = self.work.inbox_prefs(&self.user).map_err(err)?;
        Ok(iyakki_ui_sdk::agentinbox::InboxPrefs { pins: p.pins, snoozed: p.snoozed, recents: p.recents })
    }
    fn set_prefs(&mut self, p: &iyakki_ui_sdk::agentinbox::InboxPrefs) -> Result<(), WorkError> {
        self.work.set_inbox_prefs(&self.user, &iyakki_agent_api::InboxPrefsView { pins: p.pins.clone(), snoozed: p.snoozed.clone(), recents: p.recents.clone() }).map_err(err)
    }
    fn tell(&mut self, id: &str, text: &str) -> Result<String, WorkError> {
        self.work.tell(&self.user, id, text, true).map(|r| r.text).map_err(err)
    }
    /// The person pressed Allow or Deny on this card (the view calls this for that press only).
    fn answer(&mut self, id: &str, card: &str, allow: bool) -> Result<String, WorkError> {
        // R-2: ALLOW is the person's own press at the screen (Deny from anywhere); the refusal is a sentence, never silent
        if allow {
            if let Some(why) = crate::card_gate::allow_refusal("agents") {
                return Err(WorkError::Refused(why.to_string()));
            }
        }
        self.work.answer_card(&self.user, id, card, allow, true).map(|r| r.text).map_err(err)
    }
    fn pause(&mut self, id: &str) -> Result<String, WorkError> {
        self.work.pause(&self.user, id, true).map(|r| r.text).map_err(err)
    }
    fn resume(&mut self, id: &str) -> Result<String, WorkError> {
        self.work.resume(&self.user, id, true).map(|r| r.text).map_err(err)
    }
    fn cancel(&mut self, id: &str) -> Result<String, WorkError> {
        self.work.cancel(&self.user, id, true).map(|r| r.text).map_err(err)
    }
}

#[cfg(test)]
#[path = "work_port_tests.rs"]
mod tests;
