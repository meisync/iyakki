//! Handing an AI IDE run on to another computer of the fleet (F-IDE-140, decision D-IDE-140 in docs/development/ALPHA-8-DECISIONS.md).
//!
//! WHAT: `FleetApi::hand_on` takes the task of a work item of the open workspace and sends it, through the ordinary `fleet_assign`, as a NEW task for a named
//! member: its goal and the changes in its working copy as a patch against the same commit. The conversation does NOT move (it can hold secrets and vault
//! references): the receiving run starts new and is told the goal and the patch. The person at the other computer answers a card each time (the receive
//! mode of that computer; no standing permission is added here). The run on this computer keeps its work item and is not touched: the person stops it
//! when the other side has agreed.
//!
//! RULES: only a task of the open workspace (not a job, not a workspace chat run); the member is named (a run is not sent to a computer chosen by load); a
//! patch that is too big for the message (about 3,000 characters) or that looks like it holds a credential is not sent, and the reason is said in words; a
//! tab is written as the mark `⇥` because the channel takes no control characters. The core is asked first, as for `fleet_assign`.
//!
//! HOW TO REMOVE: delete this file, `fleet_handoff_tests.rs`, their `mod` lines, `Worker::manager` and the `HAND_ON` lines in `fleettools.rs`.

use serde_json::{json, Value};

use crate::fleettools::FleetApi;

/// The most characters of patch a hand-on carries (the message's goal field is 4,000 characters in all).
pub const MAX_PATCH_CHARS: usize = 3000;

/// A patch as plain text: a tab is written as the mark `⇥` (a message takes no control characters). `Err` when it holds other control characters (a binary file).
/// Shared with the hand-on to another model (`Hub::hand_on_model`, F-IDE-151).
pub(crate) fn tidy_patch(patch: &str) -> Result<String, ()> {
    let patch = patch.replace('\t', "⇥");
    if patch.chars().any(|c| c.is_control() && c != '\n') {
        return Err(());
    }
    Ok(patch)
}

/// No credential-looking text in the goal or the changes of a run that leaves its working copy's reach (`where_to`: "between computers", "to another model").
pub(crate) fn refuse_secret(work: &str, patch: &str, goal: &str, where_to: &str) -> Result<(), String> {
    if iyakki_shared::fleetview::looks_secret(patch) || iyakki_shared::fleetview::looks_secret(goal) {
        return Err(format!("{work} holds something that looks like a credential in its goal or its changes: no secret travels {where_to}, take it out first"));
    }
    Ok(())
}

/// What a run handed to another model starts from besides its goal (F-IDE-151): the changes so far as a patch when they fit, else where to read them. The
/// conversation of the old run is never part of it.
pub(crate) fn handed_text(base: &str, patch: Option<&str>) -> String {
    let base = if base.is_empty() { "(unknown)" } else { base };
    let mut s = String::from("HANDED ON from another model. The conversation of the earlier run did not come with it: work from the goal and the files. The working copy you are in already holds the changes the earlier run made");
    match patch.map(str::trim_end).filter(|p| !p.trim().is_empty()) {
        Some(p) => s.push_str(&format!("; this is the patch against commit {base} (a tab is written as ⇥), so you can read what was done before you go on:\n\n{p}")),
        None => s.push_str(&format!(". They are not repeated here (none yet, or too big for a message): read them in the working copy with git diff {base}.")),
    }
    s
}

impl FleetApi {
    /// Hand the task `work` (`task-<id>`) of the open workspace on to the member `to` (see the module text).
    pub fn hand_on(&self, a: &Value) -> Result<String, String> {
        let text = |k: &str| a.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
        let (work, to) = (text("work"), text("to"));
        if to.is_empty() {
            return Err("say `to`: the computer that takes the run (fleet_status lists the members)".into());
        }
        let Some(id) = crate::work_mirror::task_of(&work).map(str::to_string) else {
            return Err("only a task of the AI IDE can be handed on (task-...): a job is a plain command and a workspace chat run answers in its own window".into());
        };
        let att = self.attached()?;
        let mgr = att.worker.manager();
        let t = mgr.get(&id).ok_or_else(|| format!("no task {work} in the open workspace"))?;
        let patch = mgr.diff(&id).map_err(|e| format!("the changes of {work} cannot be read: {e}"))?;
        if patch.contains("the diff is longer than 2 MB") {
            return Err(format!("the changes of {work} are too big to hand on: commit them on a branch and tell the other computer the branch"));
        }
        let patch = tidy_patch(&patch).map_err(|_| format!("the changes of {work} hold characters the channel does not carry: commit them on a branch instead"))?;
        if patch.chars().count() > MAX_PATCH_CHARS {
            return Err(format!("the changes of {work} are too big to hand on ({} characters; at most {MAX_PATCH_CHARS}): commit them on a branch and tell the other computer the branch", patch.chars().count()));
        }
        refuse_secret(&work, &patch, &t.goal, "between computers")?;
        let goal = format!(
            "HANDED ON from another computer of the fleet. Goal of the run there: {}\n\nWhat that run changed so far is this patch against commit {} (a tab is written as ⇥; apply it first with git apply, say so if it does not apply, then go on). The conversation of that run did not come with it: work from the goal and the files.\n\n{}",
            t.goal.trim(),
            if t.base.is_empty() { "(unknown)" } else { t.base.as_str() },
            if patch.trim().is_empty() { "(no changes yet)" } else { patch.trim_end() }
        );
        let title: String = format!("Handed on: {}", t.title.lines().next().unwrap_or("").trim()).chars().take(120).collect();
        let base_commit = if t.base.len() <= 64 && t.base.chars().all(|c| c.is_ascii_alphanumeric()) { t.base.clone() } else { String::new() };
        let said = self.assign(&json!({"fleet": text("fleet"), "to": to, "title": title, "goal": goal, "base_commit": base_commit}))?;
        Ok(format!("{said} Handed on: the goal and the changes ({} characters of patch); the conversation did not move. The run here keeps its work item {work} and goes on until you stop it (workspace_task_stop) once the other person has agreed.", patch.chars().count()))
    }
}
