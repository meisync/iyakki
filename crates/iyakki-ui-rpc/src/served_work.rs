//! The core's work ledger over the UI socket (F-IDE-92, F-IDE-93): the AI IDE's Background line, the Work chat tools and later the Work pane read the
//! person's own ledger. Served as one object, `CoreWork`, made by the root call `core_work`.
//! WHAT: this whole file. WHY: the ledger is the core's (it keeps running when the screen program stops); the screen has no folder and no timer.
//! HOW TO REMOVE: delete the file, its `mod`/`pub use` lines in lib.rs, the `work` field of `ServedParts` (served.rs), its line in
//! `served_person.rs`, `agent_api.rs` and `iyakki-compose/src/rpc.rs`.
//!
//! The rules, kept in this one file (the screen's own checks are not trusted):
//! * Who: every call acts for the account signed in on the connection; nobody signed in is refused in words. The screen sends no account name,
//!   so it cannot read another person's ledger.
//! * Reads (digest, status, watch, keep, durable_cards) are free and carry names and numbers only.
//! * A change (keep, durable cards) comes with `confirmed`; without it the core answers the question (`iyakki_agent_api::keep_question`) and the
//!   facet is NOT called. With it the change is made and audited as `work.keep` / `work.cards` with the account and the outcome in words.
//! * The agent inbox (F-IDE-130..132): `agents`, `talk` and `take_open` are reads for the connection's account. `resume`, `tell`, `answer_card` and
//!   `ask_open` come with `confirmed`; without it the facet is asked for its question only (it changes nothing). `answer_card` with `confirmed` is the
//!   person's own press on the card's button in the screen program; it is audited as `work.answer` with the account and yes or no. The words of
//!   a `tell` are never in an audit line.
//! * Sizes: a work id at most 64 bytes, a session name at most 128, a watch page at most 500 events; anything over is refused.

use std::sync::Arc;

use iyakki_agent_api::{ChatRunInbox, ChatRunView, InboxPrefsView, WorkSubtasksView, WorkTalkHitView, WorkTemplateView, WorkAgentsView, WorkTalkView, WorkApi, WorkDigestView, WorkItemView, WorkLimitsView, WorkReply, WorkStatusView, WorkWatchView, WorkspaceRunView};
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreWork";
const MAX_WORK: usize = 64;
const MAX_NAME: usize = 128;
const MAX_PAGE: usize = 500;

/// The core's end: the real ledger as the root object `CoreWork`, made by the root call `core_work`.
pub(crate) fn serve_work_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_work" => ServedParts::need(&root.parts.work, "work ledger").and_then(|facet| ser(&reg.add(Obj::Served(Arc::new(WorkObj { facet }))))),
        _ => return None,
    })
}

struct WorkObj {
    facet: Arc<dyn WorkApi>,
}

impl Served for WorkObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "digest" => {
                let me = acting(reg)?;
                let (workspace,): (String,) = de(a)?;
                if workspace.len() > MAX_NAME {
                    return ser(&Err::<WorkDigestView, String>("a session name is at most 128 characters".into()));
                }
                ser(&self.facet.digest(&me, &workspace))
            }
            "status" => {
                let me = acting(reg)?;
                let (work,): (String,) = de(a)?;
                if work.len() > MAX_WORK {
                    return ser(&Err::<WorkStatusView, String>("a work id is at most 64 characters".into()));
                }
                ser(&self.facet.status(&me, &work))
            }
            "watch" => {
                let me = acting(reg)?;
                let (cursor, max): (u64, usize) = de(a)?;
                ser(&self.facet.watch(&me, cursor, max.min(MAX_PAGE)))
            }
            "keep" => {
                let me = acting(reg)?;
                let (workspace,): (String,) = de(a)?;
                if workspace.len() > MAX_NAME {
                    return ser(&Err::<bool, String>("a session name is at most 128 characters".into()));
                }
                ser(&self.facet.keep(&me, &workspace))
            }
            "set_keep" => {
                let me = acting(reg)?;
                let (workspace, on, confirmed): (String, bool, bool) = de(a)?;
                if workspace.trim().is_empty() || workspace.len() > MAX_NAME {
                    return ser(&Err::<(bool, String), String>("name the session to keep (at most 128 characters)".into()));
                }
                // without the yes the answer is the question in the core's own words and the facet is NOT called
                if !confirmed {
                    return ser(&Ok::<(bool, String), String>((false, iyakki_agent_api::keep_question(&workspace, on))));
                }
                let r = self.facet.set_keep(&me, &workspace, on, true);
                if let Some(f) = reg.side().audit {
                    f("work.keep", &format!("{me} via the UI program: {}", if r.is_ok() { if on { "on" } else { "off" } } else { "refused or failed" }));
                }
                ser(&r.map(|x| (x.done, x.text)))
            }
            "durable_cards" => {
                let me = acting(reg)?;
                ser(&self.facet.durable_cards(&me))
            }
            "set_durable_cards" => {
                let me = acting(reg)?;
                let (on, confirmed): (bool, bool) = de(a)?;
                if !confirmed {
                    return ser(&Ok::<(bool, String), String>((false, iyakki_agent_api::cards_question(on))));
                }
                let r = self.facet.set_durable_cards(&me, on, true);
                if let Some(f) = reg.side().audit {
                    f("work.cards", &format!("{me} via the UI program: {}", if r.is_ok() { if on { "on" } else { "off" } } else { "refused or failed" }));
                }
                ser(&r.map(|x| (x.done, x.text)))
            }
            // F-IDE-94: the person's workspaces in the core and the computer's limits
            "workspaces" => {
                let me = acting(reg)?;
                ser(&self.facet.workspaces(&me))
            }
            // F-IDE-104: the runs of the person's workspaces as a list, read only
            "items" => {
                let me = acting(reg)?;
                let (workspace, max): (String, u32) = de(a)?;
                if workspace.len() > MAX_NAME {
                    return ser(&Err::<Vec<WorkItemView>, String>("a session name is at most 128 characters".into()));
                }
                ser(&self.facet.items(&me, &workspace, max.clamp(1, 200)))
            }
            // F-IDE-107: the workspace chat's own run reports itself, and reads what the person asked of it through the ledger
            "chat_run_report" => {
                let me = acting(reg)?;
                let (run,): (ChatRunView,) = de(a)?;
                if run.run.len() > 64 || run.workspace.len() > MAX_NAME || run.title.len() > 400 || run.text.len() > 2000 {
                    return ser(&Err::<(), String>("a chat run report is too long".into()));
                }
                ser(&self.facet.chat_run_report(&me, &run))
            }
            "chat_run_control" => {
                let me = acting(reg)?;
                let (run,): (String,) = de(a)?;
                if run.len() > 64 {
                    return ser(&Err::<String, String>("a run name is at most 48 characters".into()));
                }
                ser(&self.facet.chat_run_control(&me, &run))
            }
            "chat_run_inbox" => {
                let me = acting(reg)?;
                let (run,): (String,) = de(a)?;
                if run.len() > 64 {
                    return ser(&Err::<ChatRunInbox, String>("a run name is at most 48 characters".into()));
                }
                ser(&self.facet.chat_run_inbox(&me, &run))
            }
            "limits" => {
                let me = acting(reg)?;
                ser(&self.facet.limits(&me))
            }
            "set_limits" => {
                let me = acting(reg)?;
                let (computer, confirmed): (u32, bool) = de(a)?;
                if computer == 0 || computer > 64 {
                    return ser(&Err::<(bool, String), String>("choose how many agents may run at once (a small number)".into()));
                }
                if !confirmed {
                    return ser(&Ok::<(bool, String), String>((false, iyakki_agent_api::limits_question(computer))));
                }
                let r = self.facet.set_limits(&me, computer, true);
                if let Some(f) = reg.side().audit {
                    f("work.limits", &format!("{me} via the UI program: {}", if r.is_ok() { format!("{computer} agents at once") } else { "refused or failed".to_string() }));
                }
                ser(&r.map(|x| (x.done, x.text)))
            }
            // F-IDE-100: work started and changed from the ledger's side; the question comes back without a yes and the facet is not called
            "assign" => {
                let me = acting(reg)?;
                let (workspace, title, goal, confirmed): (String, String, String, bool) = de(a)?;
                if workspace.trim().is_empty() || workspace.len() > MAX_NAME || title.len() > 200 || goal.len() > 8000 {
                    return ser(&Err::<(bool, String), String>("name the workspace (at most 128 characters); a title is at most 200 characters, a goal 8000".into()));
                }
                if !confirmed {
                    return ser(&Ok::<(bool, String), String>((false, iyakki_agent_api::assign_question(&workspace, if title.trim().is_empty() { &goal } else { &title }))));
                }
                let r = self.facet.assign(&me, &workspace, &title, &goal, true);
                if let Some(f) = reg.side().audit {
                    f("work.assign", &format!("{me} via the UI program: {}", if r.is_ok() { "started" } else { "refused or failed" }));
                }
                ser(&r.map(|x| (x.done, x.text)))
            }
            "cancel" | "pause" | "forget" => {
                let me = acting(reg)?;
                let (work, confirmed): (String, bool) = de(a)?;
                if work.trim().is_empty() || work.len() > 64 {
                    return ser(&Err::<(bool, String), String>("a work id is at most 64 characters".into()));
                }
                if !confirmed {
                    let q = match method {
                        "cancel" => iyakki_agent_api::cancel_question(&work),
                        "pause" => iyakki_agent_api::pause_question(&work),
                        _ => iyakki_agent_api::forget_question(&work),
                    };
                    return ser(&Ok::<(bool, String), String>((false, q)));
                }
                let r = match method {
                    "cancel" => self.facet.cancel(&me, &work, true),
                    "pause" => self.facet.pause(&me, &work, true),
                    _ => self.facet.forget(&me, &work, true),
                };
                if let Some(f) = reg.side().audit {
                    f(&format!("work.{method}"), &format!("{me} via the UI program: {}", if r.is_ok() { "done" } else { "refused or failed" }));
                }
                ser(&r.map(|x| (x.done, x.text)))
            }
            // F-IDE-130..132: the agent inbox
            "agents" => {
                let me = acting(reg)?;
                let (max,): (u32,) = de(a)?;
                ser(&self.facet.agents(&me, max.clamp(1, 200)))
            }
            "talk" => {
                let me = acting(reg)?;
                let (work, max): (String, u32) = de(a)?;
                if work.len() > MAX_WORK {
                    return ser(&Err::<Vec<WorkTalkView>, String>("a work id is at most 64 characters".into()));
                }
                ser(&self.facet.talk(&me, &work, max.clamp(1, 400)))
            }
            "take_open" => {
                let me = acting(reg)?;
                ser(&self.facet.take_open(&me))
            }
            // F-IDE-150: the subtasks of a run and a message about one
            "subtasks" => {
                let me = acting(reg)?;
                let (work,): (String,) = de(a)?;
                if work.trim().is_empty() || work.len() > MAX_WORK {
                    return ser(&Err::<WorkSubtasksView, String>("a work id is at most 64 characters".into()));
                }
                ser(&self.facet.subtasks(&me, &work))
            }
            "tell_subtask" => {
                let me = acting(reg)?;
                let (work, subtask, text, confirmed): (String, String, String, bool) = de(a)?;
                if work.trim().is_empty() || work.len() > MAX_WORK || subtask.len() > iyakki_agent_api::MAX_SUBTASK_ID || text.chars().count() > iyakki_agent_api::MAX_TELL {
                    return ser(&Err::<(bool, String), String>(format!("a work id is at most 64 characters, a subtask id at most {} and a message at most {}", iyakki_agent_api::MAX_SUBTASK_ID, iyakki_agent_api::MAX_TELL)));
                }
                let r = self.facet.tell_subtask(&me, &work, &subtask, &text, confirmed);
                if confirmed {
                    if let Some(f) = reg.side().audit {
                        // never the words
                        f("work.tell_subtask", &format!("{me} via the UI program: {}", if r.is_ok() { "sent" } else { "refused or failed" }));
                    }
                }
                ser(&r.map(|x| (x.done, x.text)))
            }
            // F-IDE-141: the person's saved starts
            "start_templates" => {
                let me = acting(reg)?;
                ser(&self.facet.start_templates(&me))
            }
            "set_start_templates" => {
                let me = acting(reg)?;
                let (t,): (Vec<WorkTemplateView>,) = de(a)?;
                ser(&self.facet.set_start_templates(&me, &t))
            }
            // F-IDE-139: a search over the person's own runs' conversations
            "search_talk" => {
                let me = acting(reg)?;
                let (query, max): (String, u32) = de(a)?;
                if query.len() > iyakki_agent_api::MAX_TALK_QUERY * 4 {
                    return ser(&Err::<Vec<WorkTalkHitView>, String>("the search text is too long".into()));
                }
                ser(&self.facet.search_talk(&me, &query, max.clamp(1, iyakki_agent_api::MAX_TALK_HITS as u32)))
            }
            "ide_workspaces" => {
                let me = acting(reg)?;
                ser(&self.facet.ide_workspaces(&me))
            }
            // F-IDE-138: the person's own pins, snoozes and recent workspaces
            "inbox_prefs" => {
                let me = acting(reg)?;
                ser(&self.facet.inbox_prefs(&me))
            }
            "set_inbox_prefs" => {
                let me = acting(reg)?;
                let (prefs,): (InboxPrefsView,) = de(a)?;
                ser(&self.facet.set_inbox_prefs(&me, &prefs.bounded()))
            }
            "resume" => {
                let me = acting(reg)?;
                let (work, confirmed): (String, bool) = de(a)?;
                if work.trim().is_empty() || work.len() > MAX_WORK {
                    return ser(&Err::<(bool, String), String>("a work id is at most 64 characters".into()));
                }
                let r = self.facet.resume(&me, &work, confirmed);
                if confirmed {
                    if let Some(f) = reg.side().audit {
                        f("work.resume", &format!("{me} via the UI program: {}", if r.is_ok() { "done" } else { "refused or failed" }));
                    }
                }
                ser(&r.map(|x| (x.done, x.text)))
            }
            "tell" => {
                let me = acting(reg)?;
                let (work, text, confirmed): (String, String, bool) = de(a)?;
                if work.trim().is_empty() || work.len() > MAX_WORK || text.chars().count() > iyakki_agent_api::MAX_TELL {
                    return ser(&Err::<(bool, String), String>(format!("a work id is at most 64 characters and a message at most {}", iyakki_agent_api::MAX_TELL)));
                }
                let r = self.facet.tell(&me, &work, &text, confirmed);
                if confirmed {
                    if let Some(f) = reg.side().audit {
                        // never the words
                        f("work.tell", &format!("{me} via the UI program: {}", if r.is_ok() { "sent" } else { "refused or failed" }));
                    }
                }
                ser(&r.map(|x| (x.done, x.text)))
            }
            // F-IDE-151: hand a stopped run to another model on this computer (the question without `confirmed`)
            "hand_on_model" => {
                let me = acting(reg)?;
                let (work, model, confirmed): (String, String, bool) = de(a)?;
                if work.trim().is_empty() || work.len() > MAX_WORK || model.chars().count() > iyakki_agent_api::MAX_MODEL_NAME {
                    return ser(&Err::<(bool, String), String>(format!("a work id is at most 64 characters and a model name at most {}", iyakki_agent_api::MAX_MODEL_NAME)));
                }
                let r = self.facet.hand_on_model(&me, &work, &model, confirmed);
                if confirmed {
                    if let Some(f) = reg.side().audit {
                        // never the goal or the changes
                        f("work.hand_on_model", &format!("{me} via the UI program: {}", if r.is_ok() { "handed on" } else { "refused or failed" }));
                    }
                }
                ser(&r.map(|x| (x.done, x.text)))
            }
            "answer_card" => {
                let me = acting(reg)?;
                let (work, card, allow, confirmed): (String, String, bool, bool) = de(a)?;
                if work.trim().is_empty() || work.len() > MAX_WORK || card.trim().is_empty() || card.len() > MAX_NAME {
                    return ser(&Err::<(bool, String), String>("a work id is at most 64 characters and a card id at most 128".into()));
                }
                let r = self.facet.answer_card(&me, &work, &card, allow, confirmed);
                if confirmed {
                    if let Some(f) = reg.side().audit {
                        f("work.answer", &format!("{me} pressed {} in the screen program: {}", if allow { "Allow" } else { "Deny" }, if r.is_ok() { "done" } else { "refused or failed" }));
                    }
                }
                ser(&r.map(|x| (x.done, x.text)))
            }
            "ask_open" => {
                let me = acting(reg)?;
                let (workspace, confirmed): (String, bool) = de(a)?;
                if workspace.trim().is_empty() || workspace.len() > MAX_NAME {
                    return ser(&Err::<(bool, String), String>("a session name is at most 128 characters".into()));
                }
                ser(&self.facet.ask_open(&me, &workspace, confirmed).map(|x| (x.done, x.text)))
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The ledger as the program has it: asks the core for everything; the screen sends no account name.
pub struct RemoteWork {
    rpc: Rpc,
    obj: u64,
}

impl RemoteWork {
    /// Ask the core for its ledger object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteWork>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_work", json!([]))?;
        Ok(Arc::new(RemoteWork { rpc: rpc.clone(), obj }))
    }

    fn ask<T: serde::de::DeserializeOwned>(&self, method: &str, args: Value) -> Result<T, String> {
        self.rpc.call::<T>(IFACE, self.obj, method, args)
    }
}

impl WorkApi for RemoteWork {
    fn digest(&self, _user: &str, workspace: &str) -> Result<WorkDigestView, String> {
        self.ask::<Result<WorkDigestView, String>>("digest", json!([workspace]))?
    }
    fn status(&self, _user: &str, work: &str) -> Result<WorkStatusView, String> {
        self.ask::<Result<WorkStatusView, String>>("status", json!([work]))?
    }
    fn watch(&self, _user: &str, cursor: u64, max: usize) -> Result<WorkWatchView, String> {
        self.ask::<Result<WorkWatchView, String>>("watch", json!([cursor, max]))?
    }
    fn keep(&self, _user: &str, workspace: &str) -> Result<bool, String> {
        self.ask::<Result<bool, String>>("keep", json!([workspace]))?
    }
    fn set_keep(&self, _user: &str, workspace: &str, on: bool, confirmed: bool) -> Result<WorkReply, String> {
        let (done, text) = self.ask::<Result<(bool, String), String>>("set_keep", json!([workspace, on, confirmed]))??;
        Ok(WorkReply { done, text })
    }
    fn durable_cards(&self, _user: &str) -> Result<bool, String> {
        self.ask::<Result<bool, String>>("durable_cards", json!([]))?
    }
    fn set_durable_cards(&self, _user: &str, on: bool, confirmed: bool) -> Result<WorkReply, String> {
        let (done, text) = self.ask::<Result<(bool, String), String>>("set_durable_cards", json!([on, confirmed]))??;
        Ok(WorkReply { done, text })
    }
    fn workspaces(&self, _user: &str) -> Result<Vec<WorkspaceRunView>, String> {
        self.ask::<Result<Vec<WorkspaceRunView>, String>>("workspaces", json!([]))?
    }
    fn items(&self, _user: &str, workspace: &str, max: u32) -> Result<Vec<WorkItemView>, String> {
        self.ask::<Result<Vec<WorkItemView>, String>>("items", json!([workspace, max]))?
    }
    fn chat_run_report(&self, _user: &str, run: &ChatRunView) -> Result<(), String> {
        self.ask::<Result<(), String>>("chat_run_report", json!([run]))?
    }
    fn chat_run_control(&self, _user: &str, run: &str) -> Result<String, String> {
        self.ask::<Result<String, String>>("chat_run_control", json!([run]))?
    }
    fn chat_run_inbox(&self, _user: &str, run: &str) -> Result<ChatRunInbox, String> {
        self.ask::<Result<ChatRunInbox, String>>("chat_run_inbox", json!([run]))?
    }
    fn assign(&self, _user: &str, workspace: &str, title: &str, goal: &str, confirmed: bool) -> Result<WorkReply, String> {
        let (done, text) = self.ask::<Result<(bool, String), String>>("assign", json!([workspace, title, goal, confirmed]))??;
        Ok(WorkReply { done, text })
    }
    fn cancel(&self, _user: &str, work: &str, confirmed: bool) -> Result<WorkReply, String> {
        let (done, text) = self.ask::<Result<(bool, String), String>>("cancel", json!([work, confirmed]))??;
        Ok(WorkReply { done, text })
    }
    fn pause(&self, _user: &str, work: &str, confirmed: bool) -> Result<WorkReply, String> {
        let (done, text) = self.ask::<Result<(bool, String), String>>("pause", json!([work, confirmed]))??;
        Ok(WorkReply { done, text })
    }
    fn forget(&self, _user: &str, work: &str, confirmed: bool) -> Result<WorkReply, String> {
        let (done, text) = self.ask::<Result<(bool, String), String>>("forget", json!([work, confirmed]))??;
        Ok(WorkReply { done, text })
    }
    fn agents(&self, _user: &str, max: u32) -> Result<WorkAgentsView, String> {
        self.ask::<Result<WorkAgentsView, String>>("agents", json!([max]))?
    }
    fn talk(&self, _user: &str, work: &str, max: u32) -> Result<Vec<WorkTalkView>, String> {
        self.ask::<Result<Vec<WorkTalkView>, String>>("talk", json!([work, max]))?
    }
    fn take_open(&self, _user: &str) -> Result<Option<String>, String> {
        self.ask::<Result<Option<String>, String>>("take_open", json!([]))?
    }
    fn subtasks(&self, _user: &str, work: &str) -> Result<WorkSubtasksView, String> {
        self.ask::<Result<WorkSubtasksView, String>>("subtasks", json!([work]))?
    }
    fn tell_subtask(&self, _user: &str, work: &str, subtask: &str, text: &str, confirmed: bool) -> Result<WorkReply, String> {
        let (done, text) = self.ask::<Result<(bool, String), String>>("tell_subtask", json!([work, subtask, text, confirmed]))??;
        Ok(WorkReply { done, text })
    }
    fn hand_on_model(&self, _user: &str, work: &str, model: &str, confirmed: bool) -> Result<WorkReply, String> {
        let (done, text) = self.ask::<Result<(bool, String), String>>("hand_on_model", json!([work, model, confirmed]))??;
        Ok(WorkReply { done, text })
    }
    fn start_templates(&self, _user: &str) -> Result<Vec<WorkTemplateView>, String> {
        self.ask::<Result<Vec<WorkTemplateView>, String>>("start_templates", json!([]))?
    }
    fn set_start_templates(&self, _user: &str, templates: &[WorkTemplateView]) -> Result<(), String> {
        self.ask::<Result<(), String>>("set_start_templates", json!([templates]))?
    }
    fn search_talk(&self, _user: &str, query: &str, max: u32) -> Result<Vec<WorkTalkHitView>, String> {
        self.ask::<Result<Vec<WorkTalkHitView>, String>>("search_talk", json!([query, max]))?
    }
    fn ide_workspaces(&self, _user: &str) -> Result<Vec<WorkspaceRunView>, String> {
        self.ask::<Result<Vec<WorkspaceRunView>, String>>("ide_workspaces", json!([]))?
    }
    fn inbox_prefs(&self, _user: &str) -> Result<InboxPrefsView, String> {
        self.ask::<Result<InboxPrefsView, String>>("inbox_prefs", json!([]))?
    }
    fn set_inbox_prefs(&self, _user: &str, prefs: &InboxPrefsView) -> Result<(), String> {
        self.ask::<Result<(), String>>("set_inbox_prefs", json!([prefs]))?
    }
    fn resume(&self, _user: &str, work: &str, confirmed: bool) -> Result<WorkReply, String> {
        let (done, text) = self.ask::<Result<(bool, String), String>>("resume", json!([work, confirmed]))??;
        Ok(WorkReply { done, text })
    }
    fn tell(&self, _user: &str, work: &str, text: &str, confirmed: bool) -> Result<WorkReply, String> {
        let (done, text) = self.ask::<Result<(bool, String), String>>("tell", json!([work, text, confirmed]))??;
        Ok(WorkReply { done, text })
    }
    fn answer_card(&self, _user: &str, work: &str, card: &str, allow: bool, confirmed: bool) -> Result<WorkReply, String> {
        let (done, text) = self.ask::<Result<(bool, String), String>>("answer_card", json!([work, card, allow, confirmed]))??;
        Ok(WorkReply { done, text })
    }
    fn ask_open(&self, _user: &str, workspace: &str, confirmed: bool) -> Result<WorkReply, String> {
        let (done, text) = self.ask::<Result<(bool, String), String>>("ask_open", json!([workspace, confirmed]))??;
        Ok(WorkReply { done, text })
    }
    fn limits(&self, _user: &str) -> Result<WorkLimitsView, String> {
        self.ask::<Result<WorkLimitsView, String>>("limits", json!([]))?
    }
    fn set_limits(&self, _user: &str, computer: u32, confirmed: bool) -> Result<WorkReply, String> {
        let (done, text) = self.ask::<Result<(bool, String), String>>("set_limits", json!([computer, confirmed]))??;
        Ok(WorkReply { done, text })
    }
}

/// What the program has when the core gives no ledger: every call refuses with the core's reason.
pub struct RefusingWork(pub String);

impl WorkApi for RefusingWork {
    fn digest(&self, _user: &str, _w: &str) -> Result<WorkDigestView, String> {
        Err(self.0.clone())
    }
    fn status(&self, _user: &str, _w: &str) -> Result<WorkStatusView, String> {
        Err(self.0.clone())
    }
    fn watch(&self, _user: &str, _c: u64, _m: usize) -> Result<WorkWatchView, String> {
        Err(self.0.clone())
    }
    fn keep(&self, _user: &str, _w: &str) -> Result<bool, String> {
        Err(self.0.clone())
    }
    fn set_keep(&self, _user: &str, _w: &str, _on: bool, _ok: bool) -> Result<WorkReply, String> {
        Err(self.0.clone())
    }
    fn durable_cards(&self, _user: &str) -> Result<bool, String> {
        Err(self.0.clone())
    }
    fn set_durable_cards(&self, _user: &str, _on: bool, _ok: bool) -> Result<WorkReply, String> {
        Err(self.0.clone())
    }
    fn items(&self, _user: &str, _w: &str, _max: u32) -> Result<Vec<WorkItemView>, String> {
        Err(self.0.clone())
    }
    fn chat_run_report(&self, _user: &str, _run: &ChatRunView) -> Result<(), String> {
        Err(self.0.clone())
    }
    fn chat_run_control(&self, _user: &str, _run: &str) -> Result<String, String> {
        Err(self.0.clone())
    }
    fn chat_run_inbox(&self, _user: &str, _run: &str) -> Result<ChatRunInbox, String> {
        Err(self.0.clone())
    }
    fn assign(&self, _user: &str, _w: &str, _t: &str, _g: &str, _ok: bool) -> Result<WorkReply, String> {
        Err(self.0.clone())
    }
    fn cancel(&self, _user: &str, _w: &str, _ok: bool) -> Result<WorkReply, String> {
        Err(self.0.clone())
    }
    fn pause(&self, _user: &str, _w: &str, _ok: bool) -> Result<WorkReply, String> {
        Err(self.0.clone())
    }
    fn forget(&self, _user: &str, _w: &str, _ok: bool) -> Result<WorkReply, String> {
        Err(self.0.clone())
    }
    fn agents(&self, _user: &str, _max: u32) -> Result<WorkAgentsView, String> {
        Err(self.0.clone())
    }
    fn talk(&self, _user: &str, _w: &str, _max: u32) -> Result<Vec<WorkTalkView>, String> {
        Err(self.0.clone())
    }
    fn take_open(&self, _user: &str) -> Result<Option<String>, String> {
        Err(self.0.clone())
    }
    fn subtasks(&self, _user: &str, _work: &str) -> Result<WorkSubtasksView, String> {
        Err(self.0.clone())
    }
    fn tell_subtask(&self, _user: &str, _work: &str, _subtask: &str, _text: &str, _confirmed: bool) -> Result<WorkReply, String> {
        Err(self.0.clone())
    }
    fn hand_on_model(&self, _user: &str, _work: &str, _model: &str, _confirmed: bool) -> Result<WorkReply, String> {
        Err(self.0.clone())
    }
    fn start_templates(&self, _user: &str) -> Result<Vec<WorkTemplateView>, String> {
        Err(self.0.clone())
    }
    fn set_start_templates(&self, _user: &str, _templates: &[WorkTemplateView]) -> Result<(), String> {
        Err(self.0.clone())
    }
    fn search_talk(&self, _user: &str, _query: &str, _max: u32) -> Result<Vec<WorkTalkHitView>, String> {
        Err(self.0.clone())
    }
    fn ide_workspaces(&self, _user: &str) -> Result<Vec<WorkspaceRunView>, String> {
        Err(self.0.clone())
    }
    fn inbox_prefs(&self, _user: &str) -> Result<InboxPrefsView, String> {
        Err(self.0.clone())
    }
    fn set_inbox_prefs(&self, _user: &str, _prefs: &InboxPrefsView) -> Result<(), String> {
        Err(self.0.clone())
    }
    fn resume(&self, _user: &str, _w: &str, _ok: bool) -> Result<WorkReply, String> {
        Err(self.0.clone())
    }
    fn tell(&self, _user: &str, _w: &str, _t: &str, _ok: bool) -> Result<WorkReply, String> {
        Err(self.0.clone())
    }
    fn answer_card(&self, _user: &str, _w: &str, _c: &str, _allow: bool, _ok: bool) -> Result<WorkReply, String> {
        Err(self.0.clone())
    }
    fn ask_open(&self, _user: &str, _w: &str, _ok: bool) -> Result<WorkReply, String> {
        Err(self.0.clone())
    }
    fn workspaces(&self, _user: &str) -> Result<Vec<WorkspaceRunView>, String> {
        Err(self.0.clone())
    }
    fn limits(&self, _user: &str) -> Result<WorkLimitsView, String> {
        Err(self.0.clone())
    }
    fn set_limits(&self, _user: &str, _n: u32, _ok: bool) -> Result<WorkReply, String> {
        Err(self.0.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_core_without_a_ledger_refuses_every_call_with_its_reason() {
        let r = RefusingWork("no work ledger here".into());
        assert_eq!(r.digest("ann", "").unwrap_err(), "no work ledger here");
        assert_eq!(r.status("ann", "x").unwrap_err(), "no work ledger here");
        assert_eq!(r.watch("ann", 0, 10).unwrap_err(), "no work ledger here");
        assert_eq!(r.set_keep("ann", "ws", true, true).unwrap_err(), "no work ledger here");
        assert_eq!(r.workspaces("ann").unwrap_err(), "no work ledger here");
        assert_eq!(r.items("ann", "", 50).unwrap_err(), "no work ledger here");
        assert_eq!(r.chat_run_report("ann", &ChatRunView::default()).unwrap_err(), "no work ledger here");
        assert_eq!(r.chat_run_control("ann", "r1").unwrap_err(), "no work ledger here");
        assert_eq!(r.chat_run_inbox("ann", "r1").unwrap_err(), "no work ledger here");
        assert_eq!(r.limits("ann").unwrap_err(), "no work ledger here");
        assert_eq!(r.assign("ann", "ws", "t", "g", true).unwrap_err(), "no work ledger here");
        assert_eq!(r.cancel("ann", "task-x", true).unwrap_err(), "no work ledger here");
        assert_eq!(r.pause("ann", "task-x", true).unwrap_err(), "no work ledger here");
        assert_eq!(r.forget("ann", "task-x", true).unwrap_err(), "no work ledger here");
        assert_eq!(r.set_limits("ann", 3, true).unwrap_err(), "no work ledger here");
        // F-IDE-130..132: the agent inbox's calls are refused with the core's reason too (not the trait's "unavailable")
        assert_eq!(r.agents("ann", 50).unwrap_err(), "no work ledger here");
        assert_eq!(r.talk("ann", "task-x", 50).unwrap_err(), "no work ledger here");
        assert_eq!(r.take_open("ann").unwrap_err(), "no work ledger here");
        assert_eq!(r.resume("ann", "task-x", true).unwrap_err(), "no work ledger here");
        assert_eq!(r.tell("ann", "task-x", "hello", true).unwrap_err(), "no work ledger here");
        assert_eq!(r.answer_card("ann", "task-x", "c1", true, true).unwrap_err(), "no work ledger here");
        assert_eq!(r.ask_open("ann", "ws", true).unwrap_err(), "no work ledger here");
        assert_eq!(r.hand_on_model("ann", "task-x", "m", true).unwrap_err(), "no work ledger here");
    }
}
