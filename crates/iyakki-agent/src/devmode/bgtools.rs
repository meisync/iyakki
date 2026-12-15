//! The chat tools of the background runs (D-BGAGENTS-1, `bgruns.rs`): `bg_runs_list` (free), `bg_run_start` (asks) and `bg_run_stop` (asks).
//!
//! WHAT: start a workspace agent as a run of the core that goes on when the person leaves the IDE, see which runs go with their one short line and what
//! waits for the person, and stop one. The answer to a run's approval card is the existing `work_answer` (the person's own press), the "seen it" is
//! `work_forget`, the digest is `work_digest`, `work_status` and `work_watch`.
//! STRATEGY: the run gets the workspace's own strategy; a start may only NARROW it (plan, manual, accept-edits); Auto and Hands-off are never taken from
//! an argument (they are the workspace's choice behind their Allow card, `strategy_set`).
//! HOST: `local` (default) or a paired computer of the fleet (F-IDE-161): the run is handed to the work master, pinned to that computer; a core with
//! no route to it refuses in words when the run starts. The card names the computer.
//! TO REMOVE: delete this module and the `bgtools` lines in `restarttools.rs`.

use std::path::PathBuf;

use iyakki_shared::strategy::Strategy;
use iyakki_shared::strategy_store::{migrated, short_name, StrategyStore};
use serde_json::{json, Value};

use super::DevMode;
use crate::agent::{Risk, ToolDef};
use crate::bgruns::{BgRuns, BgView, Spec};
use crate::chat::ToolSpec;
use iyakki_sec::policy::Policy;

pub const LIST: &str = "bg_runs_list";
pub const START: &str = "bg_run_start";
pub const STOP: &str = "bg_run_stop";

pub fn is_ours(n: &str) -> bool {
    matches!(n, LIST | START | STOP)
}

pub fn defs() -> Vec<ToolDef> {
    let workspace = json!({"type": "string", "description": "the workspace's whole folder path"});
    vec![
        ToolDef { spec: ToolSpec { name: LIST.into(), description: "List the background runs of this person's workspace agents: workspace, host, strategy, state, one short line of what each is doing, what waits for the person (an approval or a finished run to review) and how many files changed. Names and numbers only.".into(), schema: json!({"type": "object", "properties": {}}) }, risk: Risk::Safe, untrusted: false },
        ToolDef { spec: ToolSpec { name: START.into(), description: "Start a workspace agent as a BACKGROUND run of the core: it goes on when the person leaves the AI IDE, switches computer or closes the lid of the master, runs its commands in the workspace's toolbox (a short-lived pod on the dev cluster, no host path, no token, no network), follows the workspace's strategy, and reports its progress and approvals (see bg_runs_list, work_status). What the strategy cannot grant waits for the person. The person approves a card first.".into(), schema: json!({"type": "object", "properties": {"workspace": workspace, "goal": {"type": "string", "description": "what the agent should do, in words"}, "strategy": {"type": "string", "description": "optional; only narrows the workspace's strategy: plan, manual or accept-edits"}, "agent": {"type": "string", "description": "builtin (default) or claude-code"}, "host": {"type": "string", "description": "local (default), or the name of a paired computer of the fleet to run it on"}}, "required": ["workspace", "goal"]}) }, risk: Risk::Ask, untrusted: false },
        ToolDef { spec: ToolSpec { name: STOP.into(), description: "Stop one background run (its id from bg_runs_list). It keeps what it did. The person approves a card first.".into(), schema: json!({"type": "object", "properties": {"run": {"type": "string", "description": "the run's id from bg_runs_list (with or without the bg- in front)"}}, "required": ["run"]}) }, risk: Risk::Ask, untrusted: false },
    ]
}

fn text(args: &Value, k: &str) -> String {
    args.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string()
}

fn run_id(args: &Value) -> String {
    let r = text(args, "run");
    r.strip_prefix(crate::bgruns::PREFIX).unwrap_or(&r).to_string()
}

pub fn refusal(name: &str, args: &Value) -> Option<String> {
    match name {
        START if text(args, "workspace").is_empty() => Some("say which workspace, by its whole folder path".into()),
        START if text(args, "goal").is_empty() => Some("say the goal of the run in words".into()),
        START if !matches!(text(args, "strategy").as_str(), "" | "plan" | "manual" | "accept-edits" | "accept_edits") => Some("a start can only narrow the workspace's strategy: plan, manual or accept-edits (Auto and Hands-off are the workspace's own choice, strategy_set)".into()),
        STOP if run_id(args).is_empty() => Some("say which run (its id from bg_runs_list)".into()),
        _ => None,
    }
}

pub fn describe(name: &str, args: &Value) -> String {
    match name {
        START => format!("Start a background run in {}: {}", short_of(&text(args, "workspace")), text(args, "goal").chars().take(80).collect::<String>()),
        STOP => format!("Stop the background run {}", run_id(args)),
        _ => "List the background runs".into(),
    }
}

pub fn preview(name: &str, args: &Value) -> Option<String> {
    match name {
        START => Some({
            let h = text(args, "host");
            let host_words = if matches!(h.as_str(), "" | "local") { "this computer".to_string() } else { format!("the paired computer {}", h.chars().filter(|c| !c.is_control()).take(40).collect::<String>()) };
            format!("The agent of {} will work on this goal in the background, on {host_words}: it keeps going when you leave the AI IDE. Its commands run in the workspace's toolbox pod (no host path, no token, no network); its edits come back as a patch into the folder and a copy of the patch is kept so you can take them back. It follows the workspace's strategy; whatever the strategy cannot grant waits for you with no timer, and licences, trust switches, passwords, users, vault unlock and disks always wait. You get a notice when it finishes.", short_of(&text(args, "workspace")))
        }),
        STOP => Some("The run stops where it is and keeps what it did; the changes already in the workspace stay.".into()),
        _ => None,
    }
}

fn short_of(w: &str) -> String {
    short_name(&PathBuf::from(w))
}

fn word(s: &Strategy) -> u8 {
    match s {
        Strategy::Plan => 0,
        Strategy::Manual => 1,
        Strategy::AcceptEdits => 2,
        Strategy::Auto => 3,
        Strategy::HandsOff => 4,
    }
}

/// The strategy the run gets: the workspace's own, narrowed by the argument and never widened by it.
pub fn strategy_for(dm: &DevMode, w: &std::path::Path, ask: &str) -> Result<Strategy, String> {
    let own = migrated(StrategyStore::open(dm.dir()).get(w), false);
    if ask.is_empty() {
        return Ok(own);
    }
    let want = Strategy::from_saved(ask).ok_or_else(|| format!("{ask:?} is not a strategy"))?;
    if word(&want) > word(&own) {
        return Err(format!("the workspace's strategy is {}: a start can only narrow it, never widen it", own.name()));
    }
    Ok(want)
}

fn row(v: &BgView) -> String {
    let wait = match (&v.card, v.state.as_str()) {
        (Some(c), "review") => format!(" | waits for you: review ({} files) [card {}]", v.changed, c.id),
        (Some(c), "blocked") => format!(" | BLOCKED ({}): {}{} [card {}; answer with work_tell, or allow/deny]", v.blocked.as_ref().map_or("other", |b| b.kind.as_str()), v.blocked.as_ref().map_or("", |b| b.reason.as_str()), v.blocked.as_ref().filter(|b| !b.need.is_empty()).map_or(String::new(), |b| format!(", needs: {}", b.need)), c.id),
        (Some(c), _) => format!(" | waits for you: {}{} [card {}]", c.summary, c.never.as_ref().map_or(String::new(), |n| format!(" (always asks: {n})")), c.id),
        _ => String::new(),
    };
    format!("{} | {} | {} | {} | {} | {}{wait}", v.id, v.workspace, v.host, v.strategy, v.state, v.line)
}

/// The row of the list for one run (the tests read it).
#[cfg(test)]
pub fn call_row_for_test(v: &BgView) -> String {
    row(v)
}

pub fn call(dm: &DevMode, policy: &Policy, user: &str, audit: &dyn Fn(&str, &str), name: &str, args: &Value) -> Result<String, String> {
    let _ = policy;
    let bg = BgRuns::open(dm.data_dir());
    match name {
        LIST => {
            bg.sync(user);
            let v = bg.list(user);
            if v.is_empty() {
                return Ok("No background runs.".into());
            }
            Ok(format!("id | workspace | host | strategy | state | now\n{}", v.iter().map(row).collect::<Vec<_>>().join("\n")))
        }
        START => {
            if let Some(e) = refusal(START, args) {
                return Err(e);
            }
            let folder = PathBuf::from(text(args, "workspace"));
            let strategy = strategy_for(dm, &folder, &text(args, "strategy"))?;
            let agent = Some(text(args, "agent")).filter(|a| !a.is_empty()).unwrap_or_else(|| "builtin".into());
            let spec = Spec { user: user.into(), workspace: short_name(&folder), folder: folder.clone(), goal: text(args, "goal"), agent, host: Some(text(args, "host")).filter(|h| !h.is_empty()).unwrap_or_else(|| "local".into()), strategy };
            let host = spec.host.clone();
            let id = bg.start(spec)?;
            audit("devmode.bgrun.start", &format!("{} {id} strategy {} on {} (chat)", short_name(&folder), strategy.name(), if host.chars().any(char::is_control) { "?" } else { host.as_str() }));
            Ok(format!("Started the background run {id} in {} under {}. It goes on without the IDE; see bg_runs_list or work_status for how it is going.", short_name(&folder), strategy.label()))
        }
        STOP => {
            let id = run_id(args);
            bg.stop(user, &id)?;
            audit("devmode.bgrun.stop", &format!("{id} (chat)"));
            Ok(format!("Asked {id} to stop; it keeps what it did."))
        }
        _ => Err(format!("no tool called {name}")),
    }
}
