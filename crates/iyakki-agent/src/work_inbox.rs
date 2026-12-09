//! The core's side of the AI IDE's agent inbox (F-IDE-130, F-IDE-131): what the hub adds so a person can answer, talk to, resume and read ANY of
//! their runs from one place, without the workspace being open in a window.
//!
//! WHAT: `Hub::task_behind` (the task of a work item and its workspace folder, for the inbox row), `Hub::last_activity` (when the core last saw a
//! run's state, progress or line change), `Hub::resume`, `Hub::tell` (a message: a working run re-plans with it, a stopped one starts again with
//! it), `Hub::answer` (the person's answer to the approval card a run waits on) and `Hub::talk` (the run's conversation).
//!
//! RULES: every call names the account and reaches only that account's own workspaces (`owner_of_work`). The CALLER has the person's yes (the
//! facet `work_facet.rs` asks first); for `answer` that yes is the person's own press on the card's button, and the card is answered once only
//! (`Verdict::Approve` or `Verdict::Deny`: never "always" or "for the session" from here). A message's words are never written to an audit line.
//! A detached job is a plain command and the workspace chat's own run lives in the AI IDE's window (F-IDE-109): both are refused in words.
//!
//! HOW TO REMOVE: delete this file, `work_inbox_tests.rs`, the `mod inbox` line in work_hub.rs and the five methods in work_facet.rs.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use iyakki_shared::agent::Verdict;
use iyakki_shared::tasks::{ChatWho, Task};

use super::{locked, Hub};

/// What a call says for the workspace chat's own run: its loop is in the AI IDE's window and does not read these requests yet (F-IDE-109).
pub const CHAT_RUN_OWN_WINDOW: &str = "the chat run of a workspace answers in its own window: open that workspace in the AI IDE";
/// What a call says for a background run (D-BGAGENTS-1): it takes the person's answer to its card and a stop, nothing else through the inbox.
pub const BG_RUN_NO_TELL: &str = "a background run takes no message and no resume here: stop it (bg_run_stop) and start it again with the new goal";
/// What a call says for a detached job.
pub const JOB_IS_A_COMMAND: &str = "a job is a plain command: it takes no message and no answer, and cannot be resumed; start it again";

/// (data folder, account, work id) to (what the run looked like, the second it last changed).
type Seen = BTreeMap<(PathBuf, String, String), (String, i64)>;

/// (data folder, account) to the folder of the workspace the person asked the AI IDE to show (F-IDE-132). In memory: a request nobody took is
/// gone with a restart of the core, which is right for "show me that now".
fn open_asks() -> &'static Mutex<BTreeMap<(PathBuf, String), PathBuf>> {
    static S: OnceLock<Mutex<BTreeMap<(PathBuf, String), PathBuf>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(BTreeMap::new()))
}

fn seen() -> &'static Mutex<Seen> {
    static S: OnceLock<Mutex<Seen>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(BTreeMap::new()))
}

/// A job and a chat run take none of the inbox's changes: say why.
pub(crate) fn refuse_other_kinds(work: &str) -> Result<(), String> {
    if crate::work_jobs::job_of(work).is_some() {
        return Err(JOB_IS_A_COMMAND.into());
    }
    if crate::work_chat::run_of(work).is_some() {
        return Err(CHAT_RUN_OWN_WINDOW.into());
    }
    if crate::bgruns::run_of(work).is_some() {
        return Err(BG_RUN_NO_TELL.into());
    }
    Ok(())
}

impl Hub {
    /// The task behind a work item of this person, and the folder of its workspace. `None` for a job, a chat run or somebody else's item.
    pub fn task_behind(&self, user: &str, work: &str) -> Option<(Task, PathBuf)> {
        let (slot, id) = self.owner_of_work(user, work).ok()?;
        slot.mgr.get(&id).map(|t| (t, slot.root.clone()))
    }

    /// When the core last saw this run change: `sig` is what it looks like now (state, progress, line, card). The first sight counts from `floor`
    /// (the run's start); a later sight with another `sig` counts from `now`. Kept in memory: after a restart it is the start again.
    pub fn last_activity(&self, user: &str, work: &str, sig: &str, floor: i64, now: i64) -> i64 {
        let mut s = locked(seen());
        let e = s.entry((self.data.clone(), user.to_string(), work.to_string())).or_insert_with(|| (sig.to_string(), floor));
        if e.0 != sig {
            *e = (sig.to_string(), now);
        }
        e.1.max(floor)
    }

    /// Keep "show this workspace in the AI IDE" for the person's screen to take. Only a workspace of this person that the core knows can be named.
    pub fn ask_open(&self, user: &str, session: &str) -> Result<PathBuf, String> {
        let slot = self.session_slot(user, session)?;
        locked(open_asks()).insert((self.data.clone(), user.to_string()), slot.root.clone());
        slot.mgr.audit_pub("work.open", &format!("the AI IDE was asked to show {}", slot.session));
        Ok(slot.root.clone())
    }

    /// F-IDE-143: the person asked for a workspace of their AI IDE list that has no manager here: only the request is kept (audited through any manager of
    /// the person, when one is alive; the AI IDE itself checks the folder against the account's file rules when it takes it).
    pub fn ask_open_root(&self, user: &str, root: PathBuf, session: &str) {
        locked(open_asks()).insert((self.data.clone(), user.to_string()), root);
        if let Some(slot) = self.of(user).first() {
            slot.mgr.audit_pub("work.open", &format!("the AI IDE was asked to show {session}"));
        }
    }

    /// The folder the person asked to see, once.
    pub fn take_open(&self, user: &str) -> Option<PathBuf> {
        locked(open_asks()).remove(&(self.data.clone(), user.to_string()))
    }

    /// Let a paused, interrupted or failed task go on from its saved place.
    pub fn resume(&self, user: &str, work: &str) -> Result<(), String> {
        refuse_other_kinds(work)?;
        let (slot, id) = self.owner_of_work(user, work)?;
        self.refresh(&slot);
        slot.mgr.resume(&id, "")?;
        slot.mgr.audit_pub("work.resume", &format!("{work} resumed by the person through the ledger"));
        Ok(())
    }

    /// A message for the run: a task that works stops at its step and continues with it, a stopped one starts again with it.
    pub fn tell(&self, user: &str, work: &str, text: &str) -> Result<(), String> {
        refuse_other_kinds(work)?;
        let (slot, id) = self.owner_of_work(user, work)?;
        self.refresh(&slot);
        slot.mgr.guide(&id, text)?;
        // the length only: the words are the person's
        slot.mgr.audit_pub("work.tell", &format!("{work} was sent a message of {} characters through the ledger", text.chars().count()));
        Ok(())
    }

    /// F-IDE-151 (D-IDE-151): hand a stopped run of this person to another model on this computer. The run keeps its work item and starts again with `model`; its
    /// goal and the working copy's changes as a patch move, its conversation does not. With `act` false nothing changes: the run is checked (and its changes
    /// looked at for a credential) so a question is not asked that would be refused. The goal and the changes are never in an audit line, only the work id and
    /// the two model names.
    pub fn hand_on_model(&self, user: &str, work: &str, model: &str, act: bool) -> Result<(), String> {
        refuse_other_kinds(work)?;
        let (slot, id) = self.owner_of_work(user, work)?;
        self.refresh(&slot);
        let t = slot.mgr.check_hand_on_model(&id, model)?;
        let patch = slot.mgr.diff(&id).map_err(|e| format!("the changes of {work} cannot be read: {e}"))?;
        // a patch that does not fit a message, or holds a binary file, stays in the working copy (the same folder): the prompt says where to read it
        let fits = patch.chars().count() <= crate::fleet_handoff::MAX_PATCH_CHARS && !patch.contains("the diff is longer than 2 MB");
        let tidy = crate::fleet_handoff::tidy_patch(&patch).ok().filter(|_| fits);
        crate::fleet_handoff::refuse_secret(work, &patch, &t.goal, "to another model")?;
        if act {
            slot.mgr.hand_on_model(&id, model, &crate::fleet_handoff::handed_text(&t.base, tidy.as_deref()))?;
            slot.mgr.audit_pub("work.hand_on_model", &format!("{work} was handed from {} to {} by the person through the ledger", crate::work_ledger::name_of(&t.model, 80), crate::work_ledger::name_of(model.trim(), 80)));
        }
        Ok(())
    }

    /// F-IDE-150: the plan rows of a task, the agent that works it and the row it is on. A job and a chat run have none.
    pub fn subtasks(&self, user: &str, work: &str) -> Result<(String, String, Vec<(String, String, String, String)>, Option<String>), String> {
        refuse_other_kinds(work)?;
        let (slot, id) = self.owner_of_work(user, work)?;
        let t = slot.mgr.get(&id).ok_or("no such task")?;
        let (rows, current) = slot.mgr.subtasks_of(&id).ok_or("no such task")?;
        Ok((t.agent, t.model, rows, current))
    }

    /// F-IDE-150: a message about one subtask to the agent that works the task; the subtask must be one of its plan rows.
    pub fn tell_subtask(&self, user: &str, work: &str, subtask: &str, text: &str) -> Result<(), String> {
        refuse_other_kinds(work)?;
        let (slot, id) = self.owner_of_work(user, work)?;
        let (rows, _) = slot.mgr.subtasks_of(&id).ok_or("no such task")?;
        let Some((sid, title, _, _)) = rows.iter().find(|r| r.0 == subtask) else {
            return Err(format!("no subtask {subtask} in {work} (subtask_status lists them)"));
        };
        self.refresh(&slot);
        slot.mgr.guide(&id, &format!("About the subtask {sid} ({}): {text}", title.chars().filter(|c| !c.is_control()).take(120).collect::<String>()))?;
        slot.mgr.audit_pub("work.tell_subtask", &format!("{work} subtask {} was sent a message of {} characters through the ledger", crate::work_ledger::name_of(sid, 64), text.chars().count()));
        Ok(())
    }

    /// The person's answer to the approval card `card` of this run: once, for this call only.
    pub fn answer(&self, user: &str, work: &str, card: &str, allow: bool) -> Result<(), String> {
        refuse_other_kinds(work)?;
        let (slot, id) = self.owner_of_work(user, work)?;
        slot.mgr.answer(&id, card, if allow { Verdict::Approve } else { Verdict::Deny })?;
        slot.mgr.audit_pub("work.answer", &format!("{work} card {} answered {} by the person in the agent inbox", crate::work_ledger::name_of(card, 128), if allow { "yes" } else { "no" }));
        Ok(())
    }

    /// F-IDE-139: the runs of this person (tasks of their own workspaces) whose conversation has all of `words` in one line, newest task first. Another
    /// person's runs are not looked at (`of(user)`); a line that looks like a credential is skipped; a job and a chat run have no conversation here.
    pub fn search_talk(&self, user: &str, words: &[String], max: usize) -> Vec<(String, String, String)> {
        let mut hits: Vec<(i64, String, String, String)> = vec![];
        for slot in self.of(user) {
            for t in slot.mgr.list_quiet() {
                let work = format!("task-{}", t.id);
                for l in slot.mgr.chat(&t.id).iter().rev().take(400) {
                    let low = l.text.to_lowercase();
                    if words.iter().all(|w| low.contains(w.as_str())) && !crate::credguard::detect(&l.text).is_some() && !iyakki_shared::fleetview::looks_secret(&l.text) {
                        let at = words.first().and_then(|w| low.find(w.as_str())).unwrap_or(0);
                        let from = low.char_indices().map(|(i, _)| i).filter(|i| *i + 40 >= at).next().unwrap_or(0);
                        let snippet: String = l.text.get(from..).unwrap_or(&l.text).chars().filter(|c| !c.is_control()).take(iyakki_agent_api::MAX_TALK_SNIPPET).collect();
                        hits.push((t.created, work.clone(), slot.session.clone(), snippet));
                        break;
                    }
                }
            }
        }
        hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        hits.into_iter().take(max).map(|(_, w, s, t)| (w, s, t)).collect()
    }

    /// The conversation of a task, the last `max` lines: (`you`, `agent`, `tool` or `note`, the words). A job or a chat run has none here.
    pub fn talk(&self, user: &str, work: &str, max: usize) -> Result<Vec<(String, String)>, String> {
        if crate::work_jobs::job_of(work).is_some() || crate::work_chat::run_of(work).is_some() || crate::bgruns::run_of(work).is_some() {
            return Ok(vec![]);
        }
        let (slot, id) = self.owner_of_work(user, work)?;
        let all = slot.mgr.chat(&id);
        let from = all.len().saturating_sub(max.clamp(1, 400));
        Ok(all[from..]
            .iter()
            .map(|l| {
                let who = match l.who {
                    ChatWho::You => "you",
                    ChatWho::Agent => "agent",
                    ChatWho::Tool => "tool",
                    ChatWho::Note => "note",
                };
                (who.to_string(), l.text.clone())
            })
            .collect())
    }
}

#[cfg(test)]
#[path = "work_inbox_tests.rs"]
mod tests;
