//! The chat tools of the background workspaces (F-IDE-162, `workspaces.rs`): `workspace_list` (free), `workspace_pause` (asks) and `workspace_stop` (asks).
//!
//! WHAT: see which IDE workspaces work in the background right now (running, waiting for a card, paused, done, failed, each with its own counters), pause
//! the runs of one, or stop one: its runs AND every process it started end, another workspace is never touched. The answer to a card a workspace waits on
//! is the existing `work_answer` (the person's own press). The tools go through the core's facet ([`iyakki_core_api::Workspaces`], the real one is
//! `AgentWorkspaces`), the same code a button of the AI IDE will call; the audit line names the workspace, never a goal.
//! TO REMOVE: delete this module, `wstools_tests.rs` and the `wstools` lines in `restarttools.rs` and `mod.rs`.

use std::path::Path;

use serde_json::{json, Value};

use super::DevMode;
use crate::agent::{Risk, ToolDef};
use crate::chat::ToolSpec;
use crate::workspaces::AgentWorkspaces;
use iyakki_core_api::workspaces::{WorkspaceInfo, Workspaces};
use iyakki_sec::policy::Policy;

pub const LIST: &str = "workspace_list";
pub const PAUSE: &str = "workspace_pause";
pub const STOP: &str = "workspace_stop";

pub fn is_ours(n: &str) -> bool {
    matches!(n, LIST | PAUSE | STOP)
}

pub fn defs() -> Vec<ToolDef> {
    let which = json!({"type": "string", "description": "the workspace's whole folder path, or its name from workspace_list (a name two workspaces share needs the folder path)"});
    vec![
        ToolDef { spec: ToolSpec { name: LIST.into(), description: "List the AI IDE workspaces that work in the background, several at once: name, folder, state (running, waiting for you, paused, done, failed), what it is doing in one short line, how many runs and processes go, what waits for the person, files changed, tokens and cost. Each workspace has its own folder, runs, jobs, approvals and budget. Names and numbers only.".into(), schema: json!({"type": "object", "properties": {}}) }, risk: Risk::Safe, untrusted: false },
        ToolDef { spec: ToolSpec { name: PAUSE.into(), description: "Pause one background workspace: its runs stop where they are and keep what they did (a plain run is stopped and started again with the same goal). Its processes keep going. Another workspace is not touched. The person approves a card first.".into(), schema: json!({"type": "object", "properties": {"workspace": which}, "required": ["workspace"]}) }, risk: Risk::Ask, untrusted: false },
        ToolDef { spec: ToolSpec { name: STOP.into(), description: "Stop one background workspace: its runs end and every process it started is stopped; what they already did stays. Another workspace is not touched. The person approves a card first.".into(), schema: json!({"type": "object", "properties": {"workspace": which}, "required": ["workspace"]}) }, risk: Risk::Ask, untrusted: false },
    ]
}

fn text(args: &Value, k: &str) -> String {
    args.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string()
}

pub fn refusal(name: &str, args: &Value) -> Option<String> {
    match name {
        PAUSE | STOP => iyakki_core_api::workspaces::check_ref(&text(args, "workspace")).err(),
        _ => None,
    }
}

fn shown(w: &str) -> String {
    let p = Path::new(w);
    let short = if p.is_absolute() { p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| w.to_string()) } else { w.to_string() };
    short.chars().filter(|c| !c.is_control()).take(60).collect()
}

pub fn describe(name: &str, args: &Value) -> String {
    match name {
        PAUSE => format!("Pause the background workspace {}", shown(&text(args, "workspace"))),
        STOP => format!("Stop the background workspace {}", shown(&text(args, "workspace"))),
        _ => "List the background workspaces".into(),
    }
}

pub fn preview(name: &str, args: &Value) -> Option<String> {
    let w = shown(&text(args, "workspace"));
    match name {
        PAUSE => Some(format!("The runs of {w} stop where they are and keep what they did; the changes already in its folder stay. Its processes keep going and no other workspace is touched.")),
        STOP => Some(format!("Every run of {w} ends and every process it started is stopped; the changes already in its folder stay. No other workspace is touched.")),
        _ => None,
    }
}

fn row(w: &WorkspaceInfo) -> String {
    let wait = w.waiting_for.as_ref().map_or(String::new(), |c| format!(" | waits for you: {c}"));
    let wait = if w.waiting_runs > 0 { format!("{wait} | {} waiting{}", w.waiting_runs, if w.blocked_runs > 0 { format!(", {} blocked ({})", w.blocked_runs, w.blocked_reason.as_deref().unwrap_or("")) } else { String::new() }) } else { wait };
    format!("{} | {} | {} | {} runs, {} processes | {} files, {} tokens, {} cents | {}{wait}", w.name, w.folder, w.state.word(), w.running_runs, w.running_jobs, w.changed_files, w.tokens, w.cost_cents, w.line)
}

pub fn call(dm: &DevMode, policy: &Policy, user: &str, audit: &dyn Fn(&str, &str), name: &str, args: &Value) -> Result<String, String> {
    let _ = policy;
    let ws = AgentWorkspaces::new(dm.data_dir());
    match name {
        LIST => {
            let v = ws.list(user);
            if v.is_empty() {
                return Ok("No workspaces with background work.".into());
            }
            Ok(format!("name | folder | state | now | counters | line\n{}", v.iter().map(row).collect::<Vec<_>>().join("\n")))
        }
        PAUSE | STOP => {
            if let Some(e) = refusal(name, args) {
                return Err(e);
            }
            let which = text(args, "workspace");
            let said = if name == PAUSE { ws.pause(user, &which)? } else { ws.stop(user, &which)? };
            audit(if name == PAUSE { "devmode.workspace.pause" } else { "devmode.workspace.stop" }, &format!("{} (chat)", shown(&which)));
            Ok(said)
        }
        _ => Err(format!("no tool called {name}")),
    }
}
