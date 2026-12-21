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
use std::path::{Path, PathBuf};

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

/// The folder name under the data directory that holds the work folders of the assistants (`<data>/assistant-work/<person>/<app>`).
pub const ASSISTANT_WORK: &str = "assistant-work";

/// THE chat's own folder (KI-32000, Lenovo 2026-12-17): the folder an assistant of an app runs in, which is the workspace of the external agent's bridge, the
/// folder the Hands-off rule answers in and the folder the audit line names. One definition, used by all three (a second "chat folder", `work/<person>/chat-<n>`,
/// is only where `show_svg` and `show_image` save).
pub fn chat_own_folder(data: &Path, user: &str, app: &str) -> PathBuf {
    data.join(ASSISTANT_WORK).join(user).join(app)
}

/// KI-50900: the ONE work folder of one conversation, which every tool agrees on (file write, read, list and delete, the terminal's cwd, `show_svg` and `show_image`
/// saves): `<data>/work/<person>/<conversation>` when the conversation is a chat's (`chat-...`, one safe name), else the app's own folder ([`chat_own_folder`]).
/// To remove: call `chat_own_folder` again in `external_run` (then the external agent and `show_svg` disagree again).
pub fn chat_work_folder(data: &Path, user: &str, app: &str, conversation: &str) -> PathBuf {
    let safe = conversation.starts_with("chat-") && conversation.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') && !user.is_empty() && !user.contains('/') && !user.contains("..");
    if safe { data.join("work").join(user).join(conversation) } else { chat_own_folder(data, user, app) }
}

/// What the file tools say when a path is outside the work folder: the path, the real folder, and what to do (never a bare "outside the workspace").
pub fn outside_words(path: &str, workspace: &Path) -> String {
    format!("`{path}` is outside this chat's work folder, which is {}. Work only inside it: use a path in or under it (a bare file name is saved there).", workspace.display())
}

/// The own folder of one chat or app, read back from its path: `<...>/assistant-work/<person>/<app>` (exactly that depth), or the scratch folder
/// `<...>/work/<person>/chat-<n>` that `show_svg` and `show_image` already save into without asking.
pub fn is_chat_folder(workspace: &Path) -> bool {
    let named = |p: Option<&Path>| p.and_then(Path::file_name).and_then(|n| n.to_str()).map(str::to_string).unwrap_or_default();
    let grand = named(workspace.parent().and_then(Path::parent));
    (named(Some(workspace)).starts_with("chat-") && grand == "work") || (grand == ASSISTANT_WORK && iyakki_approot::id_ok(&named(Some(workspace))))
}

/// A path that names a secret or a key: the vault, a key or certificate file, an ssh or gpg folder, a secrets file. Never answered without a card.
fn protected_path(p: &str) -> bool {
    let l = p.to_lowercase();
    let parts: Vec<&str> = l.split('/').filter(|c| !c.is_empty()).collect();
    parts.iter().any(|c| c.contains("vault") || c.contains("secret") || c.contains("credential") || *c == ".ssh" || *c == ".gnupg" || c.starts_with("id_") || c.starts_with(".env"))
        || ["key", "pem", "p12", "pfx", "crt", "env", "kdbx"].iter().any(|e| l.ends_with(&format!(".{e}")))
}

/// When the folder and the nearest part of the path that exists are real, the path must really lie in the folder (a link inside it that points
/// elsewhere is not the chat folder). Nothing on disk to look at (or no folder): the words of the path decide.
fn really_inside(workspace: &Path, p: &str) -> bool {
    let Ok(root) = std::fs::canonicalize(workspace) else { return true };
    let full = if Path::new(p).is_absolute() { Path::new(p).to_path_buf() } else { workspace.join(p) };
    let mut at = full.as_path();
    loop {
        if let Ok(real) = std::fs::canonicalize(at) {
            return real.starts_with(&root);
        }
        match at.parent() {
            Some(up) => at = up,
            None => return false,
        }
    }
}

/// The folder of an app: the root of an installed app (`<home>/.data/<app>`, the layout of `iyakki-approot`, whose id rule is reused) or the chat's own
/// folder. Owner 2026-12-16: each app has its folder; a global location is outside it.
pub fn is_app_folder(workspace: &Path) -> bool {
    let named = |p: Option<&Path>| p.and_then(Path::file_name).and_then(|n| n.to_str()).map(str::to_string).unwrap_or_default();
    is_chat_folder(workspace) || (iyakki_approot::id_ok(&named(Some(workspace))) && named(workspace.parent()) == iyakki_approot::DATA_DIR)
}

/// Why a write or delete is refused outright: it names the folder of ANOTHER app (`.../.data/<app>/...` that is not the app's own folder). An app hands a
/// file to another app through that app's own tool (it asks by its own class), never by writing into its folder.
pub fn other_app_folder(name: &str, args: &Value, workspace: &Path) -> Option<String> {
    if !(edit_tool(name) || name == "delete_file") {
        return None;
    }
    let p = path_of(args)?;
    // where the path really points, by its words (`..` resolved against the folder)
    let mut at = if Path::new(p).is_absolute() { PathBuf::new() } else { workspace.to_path_buf() };
    for c in Path::new(p).components() {
        match c {
            std::path::Component::ParentDir => {
                at.pop();
            }
            std::path::Component::CurDir => {}
            c => at.push(c.as_os_str()),
        }
    }
    let comps: Vec<&str> = at.to_str()?.split('/').collect();
    let hit = comps.windows(2).any(|w| w[0] == iyakki_approot::DATA_DIR && iyakki_approot::id_ok(w[1]));
    (hit && !at.starts_with(workspace)).then(|| {
        "that is the folder of another app: nothing was changed. Keep the file in your own folder and hand it to the other app through its own tool (it asks the person itself).".to_string()
    })
}

/// Owner decision 2026-12-16 (KI-30200): in Hands-off, and only there (the caller checks the mode), a file write or delete that stays inside the folder of
/// the app the agent works in (the chat's own scratch folder, or an app's root) needs no card (nothing there is the person's own file). Everything
/// outside the folder (a global location), a `..` path, a vault, key or secrets path and every never-pre-approvable call keeps asking.
/// `delete_file` is on the always-ask list for every other mode.
pub fn chat_folder_action(name: &str, args: &Value, workspace: &Path) -> bool {
    if !is_app_folder(workspace) {
        return false;
    }
    // KI-32800: Claude Code's own shell. A shell line cannot be proven to stay inside a folder in general, so only the plainest line is answered
    if matches!(name, "Bash" | "job_start") {
        return args.get("command").and_then(Value::as_str).is_some_and(|c| plain_rm_inside(c, workspace));
    }
    let ok = match name {
        "delete_file" => true,
        n => edit_tool(n) && never_preapprovable(n, args).is_none() && crate::toolpolicy::hard_ask(n, args).is_none(),
    };
    ok && path_of(args).is_some_and(|p| inside(workspace, p) && !protected_path(p) && really_inside(workspace, p))
}

/// The most operands of a `rm` line that is answered without a card; a longer list is read by the person.
const MAX_RM_FILES: usize = 8;

/// KI-32800: is this shell line only `rm [-f] FILE...` where the words alone prove that each FILE lies inside the app's own folder? Nothing the shell would
/// expand or chain is allowed: no quote, backslash, `$`, backtick, brace, bracket, glob, `~`, redirection, pipe, `;`, `&`, line break or `#`; the program is the
/// bare word `rm` (no path, no wrapper), the only flag `-f`; every FILE passes the same test as `delete_file` (inside, not a vault or key path, really inside
/// once links are resolved). Everything else keeps asking. A directory is not removed by this line (there is no `-r`).
pub fn plain_rm_inside(cmd: &str, workspace: &Path) -> bool {
    if cmd.chars().any(|c| !(c.is_ascii_graphic() || c == ' ') || "'\"\\$`{}[]()*?~<>|;&#!".contains(c)) {
        return false;
    }
    let mut words = cmd.split(' ').filter(|w| !w.is_empty());
    if words.next() != Some("rm") {
        return false;
    }
    let rest: Vec<&str> = words.skip_while(|w| *w == "-f").collect();
    if rest.is_empty() || rest.len() > MAX_RM_FILES {
        return false;
    }
    rest.iter().all(|p| !p.starts_with('-') && *p != "." && !p.ends_with("/.") && inside(workspace, p) && !protected_path(p) && really_inside(workspace, p))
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
