//! The strategy of an agent in a workspace (D-IDE-STRATEGY-1): Manual, Accept edits, Plan, Auto or Hands-off, chosen from the Strategy picker of the
//! AI IDE chat panel, kept per workspace.
//!
//! WHAT: [`Strategy`] (the five words, one plain line each, the saved word and the migration of the old Approvals toggle), [`verdict`] (what Accept edits and
//! Plan do with one call) and [`answers`] (what Hands-off answers: the workspace's secrets, namespace and ticked boxes, and NEVER the list of
//! [`never_preapprovable`]).
//! WHY here: the chat panel, the built-in loop, every external agent's bridge and the chat tools must all read the same words and the same rules.
//! HOW TO REMOVE: delete this file, `strategy_tests.rs`, the `pub mod` lines, `Mode::AcceptEdits` and `Mode::Plan`.

use crate::livemode::Mode;
use crate::toolpolicy::{HandsOffBoxes, HandsOffScope};
use serde_json::Value;
use std::path::Path;

/// The five strategies, in the order the picker lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Strategy {
    Manual,
    AcceptEdits,
    Plan,
    Auto,
    HandsOff,
}

impl Strategy {
    pub const ALL: [Strategy; 5] = [Strategy::Manual, Strategy::AcceptEdits, Strategy::Plan, Strategy::Auto, Strategy::HandsOff];

    /// What the person reads on the button and in the picker.
    pub fn label(self) -> &'static str {
        match self {
            Strategy::Manual => "Manual",
            Strategy::AcceptEdits => "Accept edits",
            Strategy::Plan => "Plan",
            Strategy::Auto => "Auto",
            Strategy::HandsOff => "Hands-off",
        }
    }

    /// One plain line under the label in the picker.
    pub fn blurb(self) -> &'static str {
        match self {
            Strategy::Manual => "Asks before edits and most commands.",
            Strategy::AcceptEdits => "Edits in the workspace run; commands ask.",
            Strategy::Plan => "Read-only until you accept a plan.",
            Strategy::Auto => "Low-risk calls run; the rest asks.",
            Strategy::HandsOff => "What you pre-approved runs; the rest asks.",
        }
    }

    /// The word kept on disk and used by the chat tools.
    pub fn name(self) -> &'static str {
        match self {
            Strategy::Manual => "manual",
            Strategy::AcceptEdits => "accept-edits",
            Strategy::Plan => "plan",
            Strategy::Auto => "auto",
            Strategy::HandsOff => "hands-off",
        }
    }

    /// A kept word, new or old (the Approvals toggle kept `ask` and `auto`/`auto-pinned`), back to the strategy; `None` is not a strategy.
    pub fn from_saved(word: &str) -> Option<Strategy> {
        match word.trim().to_lowercase().replace([' ', '_'], "-").as_str() {
            "manual" => Some(Strategy::Manual),
            "ask" | "ask-first" | "approvals:-ask" => Some(Strategy::Manual),
            "accept-edits" | "acceptedits" => Some(Strategy::AcceptEdits),
            "plan" => Some(Strategy::Plan),
            "auto" | "auto-pinned" | "pinned" | "kept" | "session" | "auto-approve-safe" | "auto-approve-safe-kept" | "auto-approve-safe-·-kept" | "approvals:-auto" | "approvals:-auto-·-pinned" => Some(Strategy::Auto),
            "hands-off" | "handsoff" => Some(Strategy::HandsOff),
            _ => None,
        }
    }

    /// The live approval mode that makes the loops behave as this strategy.
    pub fn mode(self) -> Mode {
        match self {
            Strategy::Manual => Mode::Ask,
            Strategy::AcceptEdits => Mode::AcceptEdits,
            Strategy::Plan => Mode::Plan,
            Strategy::Auto => Mode::Auto,
            Strategy::HandsOff => Mode::HandsOff,
        }
    }

    /// The strategy a live mode stands for (`None`: Autopilot is not one).
    pub fn from_mode(m: Mode) -> Option<Strategy> {
        Strategy::ALL.into_iter().find(|s| s.mode() == m)
    }

    /// Switching to this strategy asks on the person's screen (Auto and Hands-off widen what runs without a card).
    pub fn switch_asks(self) -> bool {
        matches!(self, Strategy::Auto | Strategy::HandsOff)
    }
}

/// What the strategy does with one call that is not simply safe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// No opinion: the usual card.
    Ask,
    /// Run without a card; the word names who decided (audited).
    Allow(&'static str),
    /// Do not run; the sentence is told to the agent and shown.
    Refuse(String),
}

/// Calls that write a file of the workspace (the built-in tools and the external agents' own).
pub fn edit_tool(name: &str) -> bool {
    matches!(name, "write_file" | "edit_file" | "Edit" | "Write" | "MultiEdit" | "NotebookEdit")
}

/// The path a file call names, if any.
fn path_of(args: &Value) -> Option<&str> {
    ["path", "file_path", "notebook_path"].iter().find_map(|k| args.get(*k).and_then(Value::as_str))
}

/// A path that stays inside `workspace`: relative without `..`, or whole and under it.
fn inside(workspace: &Path, p: &str) -> bool {
    let q = Path::new(p);
    if q.components().any(|c| matches!(c, std::path::Component::ParentDir)) || p.is_empty() {
        return false;
    }
    // no workspace known (the built-in loop): only a path relative to it counts, never a whole path
    !q.is_absolute() || (!workspace.as_os_str().is_empty() && q.starts_with(workspace))
}

/// Accept edits and Plan. `safe` is a call that never changes anything (a read).
pub fn verdict(mode: Mode, name: &str, args: &Value, workspace: &Path, safe: bool) -> Verdict {
    match mode {
        Mode::AcceptEdits if edit_tool(name) && never_preapprovable(name, args).is_none() && crate::toolpolicy::hard_ask(name, args).is_none() && path_of(args).is_some_and(|p| inside(workspace, p)) => Verdict::Allow("accept-edits"),
        Mode::Plan if !safe => Verdict::Refuse(format!("Plan is on: {name} was not run, because nothing changes until the person accepts the plan. Present the plan as text; the person switches to Accept edits or Manual to let it run.")),
        _ => Verdict::Ask,
    }
}

/// Never pre-approvable by any strategy or box (D-HANDSOFF-2): the reason, or `None`.
pub fn never_preapprovable(name: &str, args: &Value) -> Option<&'static str> {
    let n = name.to_lowercase();
    let word = |w: &str| n.contains(w);
    if word("licen") {
        return Some("accepting a licence is always the person's own act");
    }
    if matches!(n.as_str(), "trusted_computer" | "patch_grant" | "handsoff_set" | "handsoff_boxes_set" | "toolbox_map_set" | "strategy_set" | "kube_dev_scope" | "devmode_api_scope_set") && args.get("on").and_then(Value::as_bool) != Some(false) && !(n == "strategy_set" && is_light_strategy(args)) {
        return Some("a trust switch or a widening of what runs without a card is always the person's choice");
    }
    if n.starts_with("user_") || n.starts_with("users_") || word("password") || word("signin") || word("sign_in") || word("sign-in") {
        return Some("passwords, sign-in and users are always the person's own act");
    }
    // KI-9103 (F-VAULT-15): creating, changing, exporting, binding or deleting a vault entry is the person's own act; a ticked entry name never answers it
    if matches!(n.as_str(), "vault_request" | "vault_bind" | "vault_unbind" | "vault_export" | "vault_delete" | "vault_create" | "vault_set" | "vault_rename") {
        return Some("storing, changing, exporting, binding or deleting a vault entry is always the person's own act");
    }
    if word("vault_unlock") || word("vault_master") || word("master_unlock") {
        return Some("unlocking the vault is always the person's own act");
    }
    if word("disk") || word("partition") || word("format") || word("erase") || word("secureboot") || word("startup_disk") || word("install_bios") || word("install_shrink") || word("install_to") {
        return Some("erasing, formatting, partitioning or unlocking a disk and the firmware's boot settings always ask the person");
    }
    // a command line or a program on the never list (users, passwords, disks, mounts, sudo)
    let line = match n.as_str() {
        "job_start" | "bash" | "toolbox_run" => args.get("command").and_then(Value::as_str).map(str::to_string),
        "run_command" => {
            let prog = args.get("program").and_then(Value::as_str).unwrap_or("");
            let rest: Vec<&str> = args.get("args").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
            Some(std::iter::once(prog).chain(rest).collect::<Vec<_>>().join(" "))
        }
        _ => None,
    };
    if line.is_some_and(|l| crate::toolpolicy::never_line(&l)) {
        return Some("users, passwords, disks, mounts and becoming another user always ask the person");
    }
    None
}

/// `strategy_set` to Manual, Accept edits or Plan only narrows what runs, so it is not a trust switch.
fn is_light_strategy(args: &Value) -> bool {
    args.get("strategy").and_then(Value::as_str).and_then(Strategy::from_saved).is_some_and(|s| !s.switch_asks())
}

/// Hands-off answers this call: the workspace's scope or its ticked boxes cover it and it is not on the never list.
pub fn answers(name: &str, args: &Value, scope: &HandsOffScope, workspace: &Path, boxes: &HandsOffBoxes) -> bool {
    if never_preapprovable(name, args).is_some() {
        return false;
    }
    crate::toolpolicy::hands_off_answers(name, args, scope) || crate::toolpolicy::boxes_answers(name, args, workspace, boxes)
}

#[cfg(test)]
#[path = "strategy_tests.rs"]
mod strategy_tests;
