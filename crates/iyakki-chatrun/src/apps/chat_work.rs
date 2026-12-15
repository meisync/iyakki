//! Chat tools of the core's work ledger (F-IDE-93, F-IDE-92, F-IDE-94): `work_workspaces` and `work_limits` (free) and `work_limits_set` (asks) for the
//! workspace runs the core owns; `work_digest` (free) says how the background work is going in names and numbers,
//! `work_status` (free) reads one item, `work_watch` (free) says what happened since a cursor, `work_keep_set` (asks) marks a session "keep
//! working when I sign out", and `work_cards_set` (asks) switches the durable approval cards. All go through the facade getter
//! `host_probe().work(..)`, the same facet the AI IDE's Background line uses, for the signed-in person only.
//!
//! The agent inbox by chat (F-IDE-130..132): `list_waiting`, `progress` (free), `answer_agent`, `switch_workspace`, `workspace_task_resume` (ask).
//! `answer_agent` sends a message only; an approval card is refused before anything is asked (`ANSWER_IS_THE_PERSONS`).
//!
//! RULES: reads carry names and numbers (a digest has no goal and no progress text); a change asks on a card that names the session and never
//! repeats typed text; nothing here answers an approval card for anybody.
//! HOW TO REMOVE: delete this file, its `pub mod` line in mod.rs and the two lines (entries, prompt rule) in chat_settings.rs.

use super::chat_port::ChatPort;
use super::chat_settings::{Entry, Env};
use serde_json::{json, Value};
use iyakki_ui_sdk::agentinbox::{AgentRun, Bucket, Inbox, Wait};

/// A row of the core's agent list as the agent inbox's model reads it (F-IDE-130): the same mapping for the screen's port and for the chat tools, so
/// both say the same words about a run.
pub fn agent_run(v: iyakki_agent_api::WorkAgentView) -> AgentRun {
    AgentRun { id: v.id, workspace: v.workspace, folder: v.folder, title: v.title, kind: v.kind, state: v.state, waits_for: v.waits_for, card: v.card, pct: v.pct, steps_done: v.steps_done, steps_total: v.steps_total, started: v.started, last_activity: v.last_activity, ended: v.ended, cost_cents: v.cost_cents, tokens: v.tokens, paused: v.paused, last_text: v.last_text, agent: v.agent, model: v.model }
}

pub const TOOLS: [&str; 26] = ["ide_hand_on_model", "subtask_status", "subtask_tell", "inbox_templates", "inbox_template_set", "search_agent_talk", "inbox_prefs", "inbox_mark", "list_waiting", "progress", "answer_agent", "switch_workspace", "workspace_task_resume", "work_items", "work_digest", "work_status", "work_watch", "work_keep_set", "work_cards_set", "work_workspaces", "work_limits", "work_limits_set", "workspace_task_start", "workspace_task_stop", "workspace_task_pause", "workspace_task_forget"];

pub const PROMPT_RULE: &str = "\nBACKGROUND WORK: work_digest says how the person's background work is going (counts by state, what waits for them, what is blocked and why, the cost; names and numbers only; free). work_status reads one item (id). work_watch says what happened since a cursor (cursor, from the digest). work_keep_set (session, on) marks a workspace session \"keep working after I sign out\" (asks first; only work that needs no secret and no approval goes on; default off). work_cards_set (on) keeps the approval card of background work on disk and shows it again after a restart (asks first; default off). Nothing answers an approval card for the person, and time passing never does. Workspace runs belong to the core and go on when the AI IDE is closed: work_workspaces lists the person's workspaces that have work in the core (running, queued, waiting for them, open in the IDE or in the background, kept after sign-out, held and why; free). work_limits reads how many agents may run at once on this computer and in one workspace (free); work_limits_set (computer) changes the computer's number (asks first). work_items (workspace, max) lists the runs of one workspace or of all of them, one line each with its state and what it waits for (read only; free). A task that waits for a place says why in work_status. Work can be started and changed from the ledger: workspace_task_start (workspace, title, goal) makes the work item first and the workspace's manager starts the task; workspace_task_stop (work) stops it, workspace_task_pause (work) pauses it, workspace_task_forget (work) drops a task that does not run (its working copy is removed); each asks first. THE AGENT INBOX (the AI IDE's Agents pane): list_waiting lists the runs of ALL workspaces that wait for the person (an approval, a question, blocked), each with what it waits for (free). progress (workspace, work) says how far each run is (steps, time, last activity, what it waits for) and one line per workspace (free). answer_agent (work, reply) sends a run a message: the reply to its question, a correction, or \"summarise\" (asks first; the card shows the message). answer_agent NEVER answers an approval card: only the person does, with Allow or Deny in the Agents pane; say so and do not try another way. switch_workspace (workspace) asks the AI IDE to show another workspace (asks first; the open one keeps running). workspace_task_resume (work) lets a paused or failed run go on (asks first). inbox_prefs says what the person's agent inbox keeps for them (pinned and snoozed runs, recent workspaces; free, read only). inbox_mark pins, unpins, snoozes (minutes) or wakes one of their runs in that inbox (asks). subtask_status lists the subtasks (plan rows) of one run with the agent that works it (free); subtask_tell sends that agent a message about one subtask (asks). ide_hand_on_model (run, model) hands a paused, failed or finished run to another model on this computer: the run keeps its work item and starts again with that model, its goal and the changes in its working copy go with it, its conversation does not (asks first; pause a working run first). inbox_templates lists the person\'s saved starts (a title and a goal for a workspace; free); inbox_template_set saves or removes one (asks); a saved start is started with workspace_task_start (asks). search_agent_talk finds which of the person\'s OWN agent runs said some words (the conversations of their own workspaces, opened in the inbox or not; never another person\'s; a short piece of one line each, never a line that looks like a credential; free).";

fn s(a: &Value, k: &str) -> String {
    a.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string()
}

fn cents(c: u64) -> String {
    format!("{}.{:02}", c / 100, c % 100)
}

/// `answer_agent` was asked to answer an approval card (any of these arguments): the refusal, in the core's words. The assistant never answers a card.
fn card_attempt(a: &Value) -> Option<String> {
    ["approve", "allow", "deny", "card", "verdict"].iter().any(|k| a.get(*k).is_some()).then(|| iyakki_agent_api::ANSWER_IS_THE_PERSONS.to_string())
}

/// The words of the card: the session and the direction, never typed text.
fn keep_card(a: &Value) -> String {
    iyakki_agent_api::keep_question(&s(a, "session"), a.get("on").and_then(Value::as_bool).unwrap_or(false))
}

/// The words of the limits card: the number only.
fn limits_card(a: &Value) -> String {
    iyakki_agent_api::limits_question(a.get("computer").and_then(Value::as_u64).unwrap_or(0).min(u32::MAX as u64) as u32)
}

fn subtask_card(a: &Value) -> String {
    let t = |k: &str| a.get(k).and_then(Value::as_str).unwrap_or("").chars().filter(|c| !c.is_control()).take(64).collect::<String>();
    iyakki_agent_api::tell_subtask_question(&t("run"), &t("subtask"))
}

fn hand_on_card(a: &Value) -> String {
    let t = |k: &str| a.get(k).and_then(Value::as_str).unwrap_or("").chars().filter(|c| !c.is_control()).take(80).collect::<String>();
    iyakki_agent_api::hand_on_model_question(&t("run"), &t("model"))
}

fn template_card(a: &Value) -> String {
    let t = |k: &str| a.get(k).and_then(Value::as_str).unwrap_or("").chars().filter(|c| !c.is_control()).take(80).collect::<String>();
    match a.get("action").and_then(Value::as_str).unwrap_or("") {
        "remove" => format!("Remove the saved start {} from your agent inbox.", t("id")),
        _ => format!("Save the start \"{}\" for the workspace {} (it starts nothing; starting asks again).", t("title"), t("workspace")),
    }
}

fn mark_card(a: &Value) -> String {
    let run = a.get("run").and_then(Value::as_str).unwrap_or("");
    match a.get("action").and_then(Value::as_str).unwrap_or("") {
        "pin" => format!("Pin the run {run} to the top of your agent inbox."),
        "unpin" => format!("Take the run {run} off the top of your agent inbox."),
        "snooze" => format!("Hide the run {run} from Waiting for me for {} minutes.", a.get("minutes").and_then(Value::as_u64).unwrap_or(0)),
        "wake" => format!("Show the run {run} in Waiting for me again."),
        _ => format!("Change how the run {run} shows in your agent inbox."),
    }
}

fn cards_card(a: &Value) -> String {
    iyakki_agent_api::cards_question(a.get("on").and_then(Value::as_bool).unwrap_or(false))
}

pub fn entries(cx: &dyn ChatPort, env: &Env) -> Vec<Entry> {
    let mut v = Vec::new();
    {
        let (work, user) = (cx.agent().host_probe().work(cx.data_dir()), cx.user().to_string());
        let schema = json!({"type": "object", "properties": {"session": {"type": "string", "description": "only this workspace session (empty: all)"}}});
        v.push(Entry::read("Agents", "work_digest", "How is the person's background work going: counts by state, what waits for their answer, what is blocked and why, the cost. Names and numbers only. Read only.", schema, move |a| {
            let d = work.digest(&user, &s(a, "session"))?;
            if d.counts.is_empty() {
                return Ok(format!("No background work. Cursor {}.", d.cursor));
            }
            let mut out = vec![d.line(), format!("Cursor {}.", d.cursor)];
            out.push(d.counts.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", "));
            for w in &d.waiting {
                out.push(format!("Waits for you: {w}"));
            }
            for (w, why) in &d.blocked {
                out.push(format!("Blocked: {w}: {why}"));
            }
            if d.over_budget {
                out.push("Over the fleet budget: nothing new starts.".into());
            }
            if d.killed {
                out.push("The kill switch is on: nothing runs.".into());
            }
            out.push(if d.kept.is_empty() { "No session keeps working after sign-out.".into() } else { format!("Keeps working after sign-out: {}.", d.kept.join(", ")) });
            Ok(out.join("\n"))
        }));
    }
    {
        let (work, user) = (cx.agent().host_probe().work(cx.data_dir()), cx.user().to_string());
        let schema = json!({"type": "object", "properties": {"id": {"type": "string"}}, "required": ["id"]});
        v.push(Entry::read("Agents", "work_status", "Read one background work item: its state and why, where it runs, progress, cost, the approval card it waits on. Read only.", schema, move |a| {
            let id = s(a, "id");
            if id.is_empty() {
                return Err("say which item (id)".into());
            }
            let st = work.status(&user, &id)?;
            let mut out = vec![format!("{} is {}{}", st.id, st.state, if st.reason.is_empty() { String::new() } else { format!(" ({})", st.reason) })];
            out.push(format!("{}% · {} cents spent ({} dollars) · {} tokens · attempt {}", st.pct, st.cost_cents, cents(st.cost_cents), st.tokens, st.attempts));
            if !st.last_text.is_empty() {
                out.push(format!("Last: {}", st.last_text));
            }
            if let Some((cid, summary)) = &st.card {
                out.push(format!("Waits for your answer: {summary} (card {cid})"));
            }
            if st.paused {
                out.push(if st.paused_why.is_empty() { "Paused.".into() } else { format!("Paused: {}", st.paused_why) });
            }
            Ok(out.join("\n"))
        }));
    }
    {
        let (work, user) = (cx.agent().host_probe().work(cx.data_dir()), cx.user().to_string());
        let schema = json!({"type": "object", "properties": {"cursor": {"type": "integer"}, "max": {"type": "integer"}}});
        v.push(Entry::read("Agents", "work_watch", "What happened to the background work since a cursor (0: from the start): state changes and progress. Say so when older events were dropped. Read only.", schema, move |a| {
            let cursor = a.get("cursor").and_then(Value::as_u64).unwrap_or(0);
            let max = a.get("max").and_then(Value::as_u64).unwrap_or(50).clamp(1, 200) as usize;
            let w = work.watch(&user, cursor, max)?;
            let mut out = vec![];
            if w.compacted {
                out.push("Older events were dropped: read work_digest for the present, then go on from the next cursor.".to_string());
            }
            for e in &w.events {
                out.push(format!("{} {} {}", e.work, e.kind, e.what));
            }
            out.push(format!("Next cursor {}.", w.next));
            Ok(out.join("\n"))
        }));
    }
    {
        let (work, user, e) = (cx.agent().host_probe().work(cx.data_dir()), cx.user().to_string(), env.clone());
        let schema = json!({"type": "object", "properties": {"session": {"type": "string"}, "on": {"type": "boolean"}}, "required": ["session", "on"]});
        v.push(Entry::change("Agents", "work_keep_set", "Mark a workspace session \"keep working when I sign out\" (on) or not (off). Only work that needs no secret and no approval goes on after sign-out. The person approves a card first.", schema, keep_card, move |a| {
            let session = s(a, "session");
            let on = a.get("on").and_then(Value::as_bool).ok_or("say on: true or false")?;
            let r = work.set_keep(&user, &session, on, true)?;
            e.audit("work.keep.chat", &format!("{}: {}", if on { "on" } else { "off" }, if r.done { "done" } else { "not done" }));
            Ok(r.text)
        }));
    }
    {
        let (work, user, e) = (cx.agent().host_probe().work(cx.data_dir()), cx.user().to_string(), env.clone());
        let schema = json!({"type": "object", "properties": {"on": {"type": "boolean"}}, "required": ["on"]});
        v.push(Entry::change("Agents", "work_cards_set", "Keep the approval card of background work on disk and show it again after a restart (on), or let cards live in memory only as before (off). The person approves a card first.", schema, cards_card, move |a| {
            let on = a.get("on").and_then(Value::as_bool).ok_or("say on: true or false")?;
            let r = work.set_durable_cards(&user, on, true)?;
            e.audit("work.cards.chat", &format!("{}: {}", if on { "on" } else { "off" }, if r.done { "done" } else { "not done" }));
            Ok(r.text)
        }));
    }
    {
        let (work, user) = (cx.agent().host_probe().work(cx.data_dir()), cx.user().to_string());
        let schema = json!({"type": "object", "properties": {"workspace": {"type": "string", "description": "the workspace's session name (work_workspaces lists them); empty: all of them"}, "max": {"type": "integer", "description": "at most this many lines (1 to 200, default 50)"}}});
        v.push(Entry::read("Agents", "work_items", "List the runs of the person's workspaces (tasks and detached jobs) one line each: the workspace, what it is, its state and what it waits for, with the work id. Those that wait for the person come first. Read only; it changes nothing and answers no card.", schema, move |a| {
            let max = a.get("max").and_then(Value::as_u64).unwrap_or(50).clamp(1, 200) as u32;
            let items = work.items(&user, &s(a, "workspace"), max)?;
            if items.is_empty() {
                return Ok("No run in the ledger.".into());
            }
            Ok(items.iter().map(|i| i.line()).collect::<Vec<_>>().join("\n"))
        }));
    }
    {
        // F-IDE-138: what the person's agent inbox keeps (their own file in the core): the ids of the pinned and the snoozed runs and the recent workspaces
        let (work, user) = (cx.agent().host_probe().work(cx.data_dir()), cx.user().to_string());
        v.push(Entry::read("Agents", "inbox_prefs", "Say what the person's agent inbox keeps for them: the pinned runs, the snoozed runs (with the second they wake) and the workspaces they went to last. Names and numbers only. Read only: pinning and snoozing is done in the inbox.", json!({"type": "object", "properties": {}, "required": []}), move |_a| {
            let p = work.inbox_prefs(&user)?;
            if p.pins.is_empty() && p.snoozed.is_empty() && p.recents.is_empty() {
                return Ok("The agent inbox keeps nothing yet: no pinned run, no snoozed run, no recent workspace.".into());
            }
            let mut out = vec![format!("Pinned: {}", if p.pins.is_empty() { "none".into() } else { p.pins.join(", ") })];
            out.push(format!("Snoozed: {}", if p.snoozed.is_empty() { "none".into() } else { p.snoozed.iter().map(|(id, t)| format!("{id} until {t}")).collect::<Vec<_>>().join(", ") }));
            out.push(format!("Recent workspaces: {}", if p.recents.is_empty() { "none".into() } else { p.recents.join(", ") }));
            Ok(out.join("\n"))
        }));
    }
    {
        // F-IDE-150: the subtasks of a run, and a message about one to the agent that works it (the person's own runs only)
        let (work, user) = (cx.agent().host_probe().work(cx.data_dir()), cx.user().to_string());
        let schema = json!({"type": "object", "properties": {"run": {"type": "string", "description": "the work id of the run (list_waiting or work_items give it)"}}, "required": ["run"]});
        v.push(Entry::read("Agents", "subtask_status", "List the subtasks of one of the person's agent runs: the plan rows the run works through, each with its id, title, state (done, working, open, waiting, review, blocked), what it waits for and the agent that works the run. Names and states only, never the goal. Read only.", schema, move |a| {
            let v = work.subtasks(&user, &s(a, "run"))?;
            if v.subtasks.is_empty() {
                return Ok(format!("{} has no subtasks: it works from its goal alone.", v.work));
            }
            let head = format!("{} is worked by {}{}:", v.work, if v.agent.is_empty() { "the built-in agent" } else { &v.agent }, if v.model.is_empty() { String::new() } else { format!(" ({})", v.model) });
            let rows = v.subtasks.iter().map(|t| format!("{} [{}] {}{}", t.id, t.state, t.title, if t.waits_for.is_empty() { String::new() } else { format!(" (waits for {})", t.waits_for) })).collect::<Vec<_>>();
            Ok(format!("{head}\n{}", rows.join("\n")))
        }));
    }
    {
        let (work, user, e) = (cx.agent().host_probe().work(cx.data_dir()), cx.user().to_string(), env.clone());
        let schema = json!({"type": "object", "properties": {"run": {"type": "string", "description": "the work id of the run"}, "subtask": {"type": "string", "description": "the subtask id subtask_status gave"}, "message": {"type": "string", "description": "what the agent is to know or do about that subtask"}}, "required": ["run", "subtask", "message"]});
        v.push(Entry::change("Agents", "subtask_tell", "Send the agent that works one of the person's agent runs a message about one of its subtasks (a correction, an answer, a request). A running agent stops at its next step and plans again with it. The person approves a card first; the words are never written to the audit log.", schema, subtask_card, move |a| {
            let r = work.tell_subtask(&user, &s(a, "run"), &s(a, "subtask"), &s(a, "message"), true)?;
            // the ids and the length only: the words are the person's
            e.audit("subtask.tell.chat", &format!("{} {} ({} characters)", s(a, "run").chars().take(40).collect::<String>(), s(a, "subtask").chars().take(40).collect::<String>(), s(a, "message").chars().count()));
            Ok(r.text)
        }));
    }
    {
        // F-IDE-151: hand a stopped run to another model on this computer (the question is the card; the goal and the changes are never shown or logged)
        let (work, user, e) = (cx.agent().host_probe().work(cx.data_dir()), cx.user().to_string(), env.clone());
        let schema = json!({"type": "object", "properties": {"run": {"type": "string", "description": "the work id of the paused, failed or finished run (list_waiting or work_items give it)"}, "model": {"type": "string", "description": "the model the run starts again with"}}, "required": ["run", "model"]});
        v.push(Entry::change("Agents", "ide_hand_on_model", "Hand a stopped (paused, failed or finished) agent run of the person to another model on this computer. The run keeps its work item and starts again with the new model; its goal and the changes in its working copy go with it as a patch, its conversation does not. The person approves a card first.", schema, hand_on_card, move |a| {
            let r = work.hand_on_model(&user, &s(a, "run"), &s(a, "model"), true)?;
            // the ids and the two names only: never the goal or the changes
            e.audit("ide.hand_on_model.chat", &format!("{} to {}", s(a, "run").chars().take(40).collect::<String>(), s(a, "model").chars().take(80).collect::<String>()));
            Ok(r.text)
        }));
    }
    {
        // F-IDE-141: the person's saved starts by chat (their own file in the core)
        let (work, user) = (cx.agent().host_probe().work(cx.data_dir()), cx.user().to_string());
        v.push(Entry::read("Agents", "inbox_templates", "List the person's saved starts for agent runs: each has an id, a workspace, a title and the first line of its goal. A saved start is started with workspace_task_start (it asks). Read only.", json!({"type": "object", "properties": {}, "required": []}), move |_a| {
            let t = work.start_templates(&user)?;
            if t.is_empty() {
                return Ok("No saved start yet.".into());
            }
            Ok(t.iter().map(|t| format!("{}: {} in {} - {}", t.id, t.title, t.workspace, t.goal.lines().next().unwrap_or(""))).collect::<Vec<_>>().join("\n"))
        }));
    }
    {
        let (work, user, e) = (cx.agent().host_probe().work(cx.data_dir()), cx.user().to_string(), env.clone());
        let schema = json!({"type": "object", "properties": {"action": {"type": "string", "description": "save or remove"}, "workspace": {"type": "string", "description": "for save: the workspace (work_workspaces lists them)"}, "title": {"type": "string", "description": "for save: the title of the task (at most 120 characters)"}, "goal": {"type": "string", "description": "for save: what the agent is to do (at most 2000 characters)"}, "id": {"type": "string", "description": "for remove: the id inbox_templates gave"}}, "required": ["action"]});
        v.push(Entry::change("Agents", "inbox_template_set", "Save a start for an agent run (a workspace, a title and a goal) in the person's agent inbox, or remove a saved one. Only the person's own list changes: nothing is started. The person approves a card first.", schema, template_card, move |a| {
            let mut all = work.start_templates(&user)?;
            let said = match a.get("action").and_then(Value::as_str).unwrap_or("") {
                "remove" => {
                    let id = s(a, "id");
                    let before = all.len();
                    all.retain(|t| t.id != id);
                    if all.len() == before {
                        return Err(format!("no saved start {id} (inbox_templates lists them)"));
                    }
                    format!("Removed the saved start {id}.")
                }
                "save" => {
                    if all.len() >= iyakki_agent_api::MAX_TEMPLATES {
                        return Err(format!("at most {} saved starts: remove one first", iyakki_agent_api::MAX_TEMPLATES));
                    }
                    let n = all.iter().filter_map(|t| t.id.strip_prefix('t').and_then(|x| x.parse::<u32>().ok())).max().unwrap_or(0) + 1;
                    let t = iyakki_agent_api::WorkTemplateView { id: format!("t{n}"), workspace: s(a, "workspace").trim().to_string(), title: s(a, "title").trim().to_string(), goal: s(a, "goal").trim().to_string() };
                    if !t.fit() {
                        return Err(format!("name the workspace and a title (at most {} characters); a goal is at most {}", iyakki_agent_api::MAX_TEMPLATE_TITLE, iyakki_agent_api::MAX_TEMPLATE_GOAL));
                    }
                    let said = format!("Saved the start {} \"{}\" for {}. Start it with workspace_task_start.", t.id, t.title, t.workspace);
                    all.push(t);
                    said
                }
                _ => return Err("say action: save or remove".to_string()),
            };
            work.set_start_templates(&user, &all)?;
            e.audit("inbox.template.chat", &said.chars().take(60).collect::<String>());
            Ok(said)
        }));
    }
    {
        // F-IDE-139: which of the person's own runs said something (their own workspaces' conversations; the rule of the lead 2026-12-06: never another person's)
        let (work, user) = (cx.agent().host_probe().work(cx.data_dir()), cx.user().to_string());
        let schema = json!({"type": "object", "properties": {"words": {"type": "string", "description": "the words to look for (all of them, any case, in one line)"}, "max": {"type": "integer", "description": "at most this many runs (1 to 20)"}}, "required": ["words"]});
        v.push(Entry::read("Agents", "search_agent_talk", "Find which of the person's OWN agent runs said some words: it looks at the conversations of the runs of their own workspaces (also the ones never opened in the agent inbox), never another person's, and answers per run its work id, workspace and a short piece of the first line that matches. A line that looks like a credential is never shown. Read only.", schema, move |a| {
            let max = a.get("max").and_then(Value::as_u64).unwrap_or(10).clamp(1, 20) as u32;
            let hits = work.search_talk(&user, &s(a, "words"), max)?;
            if hits.is_empty() {
                return Ok("No run of yours said that.".into());
            }
            Ok(hits.iter().map(|h| format!("{} ({}): {}", h.work, h.workspace, h.snippet)).collect::<Vec<_>>().join("\n"))
        }));
    }
    {
        // F-IDE-138a: change the person's own inbox settings by chat (a run they have in the ledger); nothing of the machine, no run, no secret
        let (work, user, e) = (cx.agent().host_probe().work(cx.data_dir()), cx.user().to_string(), env.clone());
        let schema = json!({"type": "object", "properties": {"run": {"type": "string", "description": "the work id of the run (list_waiting or work_items give it)"}, "action": {"type": "string", "description": "pin, unpin, snooze or wake"}, "minutes": {"type": "integer", "description": "for snooze: 1 to 10080"}}, "required": ["run", "action"]});
        v.push(Entry::change("Agents", "inbox_mark", "Pin or unpin one of the person's agent runs at the top of their agent inbox, or hide it from Waiting for me for some minutes (snooze, 1 to 10080) or show it again (wake). Only the person's own inbox settings change: no run is started, stopped or answered. The person approves a card first.", schema, mark_card, move |a| {
            let run = a.get("run").and_then(Value::as_str).unwrap_or("").trim().to_string();
            let action = a.get("action").and_then(Value::as_str).unwrap_or("");
            let list = work.agents(&user, 200)?;
            if run.is_empty() || !list.agents.iter().any(|r| r.id == run) {
                return Err(format!("no run {run} in your workspaces (list_waiting or work_items name them)"));
            }
            let mut p = work.inbox_prefs(&user)?;
            let said = match action {
                "pin" => {
                    if !p.pins.contains(&run) {
                        p.pins.push(run.clone());
                    }
                    format!("Pinned {run} at the top of your agent inbox.")
                }
                "unpin" => {
                    p.pins.retain(|x| x != &run);
                    format!("Unpinned {run}.")
                }
                "snooze" => {
                    let m = a.get("minutes").and_then(Value::as_u64).filter(|m| (1..=10_080).contains(m)).ok_or("say minutes: 1 to 10080")?;
                    p.snoozed.retain(|(x, _)| x != &run);
                    p.snoozed.push((run.clone(), list.now + m as i64 * 60));
                    format!("{run} is hidden from Waiting for me for {m} minutes.")
                }
                "wake" => {
                    p.snoozed.retain(|(x, _)| x != &run);
                    format!("{run} shows in Waiting for me again.")
                }
                _ => return Err("say action: pin, unpin, snooze or wake".to_string()),
            };
            work.set_inbox_prefs(&user, &p)?;
            e.audit("inbox.mark.chat", &format!("{run} {action}"));
            Ok(said)
        }));
    }
    {
        let (work, user) = (cx.agent().host_probe().work(cx.data_dir()), cx.user().to_string());
        v.push(Entry::read("Agents", "work_workspaces", "List the person's workspaces that have work in the core (it goes on when the AI IDE is closed): running, queued and waiting-for-you counts, whether the workspace is open in the IDE or in the background, whether it keeps working after sign-out, and why nothing new starts there when it is held. Read only.", json!({"type": "object", "properties": {}}), move |_a| {
            let ws = work.workspaces(&user)?;
            if ws.is_empty() {
                return Ok("No workspace has work in the core.".into());
            }
            let mut out = vec![];
            for w in &ws {
                let mut line = format!("{} ({})", w.line(), if w.open { "open in the AI IDE" } else { "in the background" });
                if w.keep {
                    line.push_str("; keeps working after sign-out");
                }
                if !w.held.is_empty() {
                    line.push_str(&format!("; nothing new starts: {}", w.held));
                }
                line.push_str(&format!("; folder {}", w.folder));
                out.push(line);
            }
            Ok(out.join("\n"))
        }));
    }
    {
        let (work, user) = (cx.agent().host_probe().work(cx.data_dir()), cx.user().to_string());
        v.push(Entry::read("Agents", "work_limits", "How many agents may run at once: on this computer over all workspaces (and how many run now), and in one workspace. Read only.", json!({"type": "object", "properties": {}}), move |_a| {
            let l = work.limits(&user)?;
            Ok(format!("At most {} agents run at once on this computer over all workspaces ({} run now; it can be set from 1 to {}). One workspace runs at most {} at once unless it says otherwise (at most {}; set in the AI IDE's Tasks tab). A task beyond a limit waits in its queue and says why.", l.computer, l.running, l.computer_max, l.workspace_default, l.workspace_max))
        }));
    }
    {
        let (work, user, e) = (cx.agent().host_probe().work(cx.data_dir()), cx.user().to_string(), env.clone());
        let schema = json!({"type": "object", "properties": {"computer": {"type": "integer", "description": "agents at once on this computer, over all workspaces"}}, "required": ["computer"]});
        v.push(Entry::change("Agents", "work_limits_set", "Choose how many agents may run at once on this computer, over all workspaces (1 to 16). More agents use more memory and model budget at the same time. The person approves a card first.", schema, limits_card, move |a| {
            let n = a.get("computer").and_then(Value::as_u64).ok_or("say computer: how many agents at once")?;
            let r = work.set_limits(&user, n.min(u32::MAX as u64) as u32, true)?;
            e.audit("work.limits.chat", &format!("{n}: {}", if r.done { "done" } else { "not done" }));
            Ok(r.text)
        }));
    }
    // ---- F-IDE-130..132: the agent inbox by chat
    {
        let (work, user) = (cx.agent().host_probe().work(cx.data_dir()), cx.user().to_string());
        v.push(Entry::read("Agents", "list_waiting", "List the agent runs of ALL the person's workspaces that wait for the person: an approval card, a question, or blocked, each with what it waits for and its work id. An approval card is answered by the person only (Allow or Deny in the AI IDE's Agents pane); a question can be answered with answer_agent. Read only.", json!({"type": "object", "properties": {}}), move |_a| {
            let view = work.agents(&user, 200)?;
            let now = view.now;
            let runs: Vec<AgentRun> = view.agents.into_iter().map(agent_run).collect();
            let waiting: Vec<&AgentRun> = runs.iter().filter(|r| r.bucket() == Bucket::Waiting).collect();
            if waiting.is_empty() {
                return Ok(format!("No agent waits for the person. {} working.", runs.iter().filter(|r| r.bucket() == Bucket::Working).count()));
            }
            let mut out = vec![format!("{} wait for the person:", waiting.len())];
            for r in waiting {
                let how = match r.wait() {
                    Wait::Approval => "an approval card: only the person answers it, in the AI IDE's Agents pane",
                    Wait::Question => "a question: answer_agent sends the reply",
                    _ => "blocked",
                };
                out.push(format!("{}: {} [{}] ({how})", r.name(), r.strip(now), r.id));
            }
            Ok(out.join("\n"))
        }));
    }
    {
        let (work, user) = (cx.agent().host_probe().work(cx.data_dir()), cx.user().to_string());
        let schema = json!({"type": "object", "properties": {"workspace": {"type": "string", "description": "only this workspace (empty: all)"}, "work": {"type": "string", "description": "only this run (its work id)"}}});
        v.push(Entry::read("Agents", "progress", "How far the person's agent runs are: per run the steps done of all (when the plan says), how long it runs, its last activity, what it waits for and the cost; per workspace one rolled-up line (waiting, working, failed, done, steps); and the last 24 hours in one line. Read only.", schema, move |a| {
            let view = work.agents(&user, 200)?;
            let now = view.now;
            let (ws, one) = (s(a, "workspace"), s(a, "work"));
            let runs: Vec<AgentRun> = view.agents.into_iter().map(agent_run).collect();
            if !one.is_empty() {
                let r = runs.iter().find(|r| r.id == one).ok_or_else(|| format!("no run {one} in the person's workspaces"))?;
                return Ok(format!("{}: {} [{}]{}", r.name(), r.strip(now), r.id, if r.last_text.is_empty() { String::new() } else { format!("\nLast: {}", r.last_text) }));
            }
            let spaces = work.workspaces(&user).unwrap_or_default().into_iter().map(|w| iyakki_ui_sdk::work::WorkspaceRun { session: w.session, running: w.running, queued: w.queued, waiting: w.waiting, open: w.open, keep: w.keep, held: w.held, folder: w.folder }).collect();
            let mut inbox = Inbox::new();
            inbox.load(runs.clone(), spaces, now);
            let mut out = vec![];
            for sp in inbox.spaces("").into_iter().filter(|sp| ws.is_empty() || sp.session == ws) {
                out.push(format!("{}: {}", sp.session, sp.line()));
                for r in runs.iter().filter(|r| r.workspace == sp.session && !r.over()) {
                    out.push(format!("  {}: {} [{}]", if r.title.is_empty() { &r.id } else { &r.title }, r.strip(now), r.id));
                }
            }
            if out.is_empty() {
                return Ok(if ws.is_empty() { "No agent run in the ledger.".into() } else { format!("No workspace named {ws} has work in the core.") });
            }
            let d = inbox.digest();
            if !d.is_empty() {
                out.push(d);
            }
            Ok(out.join("\n"))
        }));
    }
    {
        let (work, user, e) = (cx.agent().host_probe().work(cx.data_dir()), cx.user().to_string(), env.clone());
        let schema = json!({"type": "object", "properties": {"work": {"type": "string", "description": "the run's work id, as list_waiting shows it (task-...)"}, "reply": {"type": "string", "description": "the message for the run: the answer to its question, a correction, or a request such as: summarise where you are"}}, "required": ["work", "reply"]});
        v.push(
            Entry::change("Agents", "answer_agent", "Send one of the person's agent runs a message: the reply to its question, a correction, or a request to summarise. A run that works re-plans with it; a run that is paused or over starts again with it. The person approves a card that shows the message first. It never answers an approval card: only the person does, in the AI IDE's Agents pane.", schema, |a| iyakki_agent_api::tell_question(&s(a, "work")), move |a| {
                // the same refusal as before the card, here too: a caller that skipped it still answers no card
                if let Some(no) = card_attempt(a) {
                    return Err(no);
                }
                let (w, reply) = (s(a, "work"), s(a, "reply"));
                if w.is_empty() || reply.is_empty() {
                    return Err("say work (the work id) and reply (the message)".into());
                }
                let r = work.tell(&user, &w, &reply, true)?;
                // the length only: the words are not for the audit
                e.audit("answer_agent.chat", &format!("{w}: a message of {} characters {}", reply.chars().count(), if r.done { "sent" } else { "not sent" }));
                Ok(r.text)
            })
            // the person sees what the assistant wants to send before they say yes
            .with_preview(|a| format!("{}\nThe message: {}", iyakki_agent_api::tell_question(&s(a, "work")), s(a, "reply").chars().take(600).collect::<String>()))
            // an approval card is never the assistant's to answer: refused before anything is asked or sent
            .with_refusal(card_attempt),
        );
    }
    {
        let (work, user, e) = (cx.agent().host_probe().work(cx.data_dir()), cx.user().to_string(), env.clone());
        let schema = json!({"type": "object", "properties": {"workspace": {"type": "string", "description": "the workspace's session name (work_workspaces and progress list them)"}}, "required": ["workspace"]});
        v.push(Entry::change("Agents", "switch_workspace", "Ask the AI IDE to show another of the person's workspaces (the one that is open keeps running in the background). The AI IDE takes the request within a few seconds when it is open. The person approves a card first.", schema, |a| iyakki_agent_api::open_question(&s(a, "workspace")), move |a| {
            let ws = s(a, "workspace");
            if ws.is_empty() {
                return Err("say workspace: its session name".into());
            }
            let r = work.ask_open(&user, &ws, true)?;
            e.audit("switch_workspace.chat", if r.done { "asked" } else { "not asked" });
            Ok(r.text)
        }));
    }
    {
        let (work, user, e) = (cx.agent().host_probe().work(cx.data_dir()), cx.user().to_string(), env.clone());
        let schema = json!({"type": "object", "properties": {"work": {"type": "string", "description": "the work id (task-...)"}}, "required": ["work"]});
        v.push(Entry::change("Agents", "workspace_task_resume", "Let a paused, interrupted or failed run go on from where it stopped. The person approves a card first.", schema, |a| iyakki_agent_api::resume_question(&s(a, "work")), move |a| {
            let w = s(a, "work");
            if w.is_empty() {
                return Err("say work: the work id".into());
            }
            let r = work.resume(&user, &w, true)?;
            e.audit("workspace_task_resume.chat", &format!("{w}: {}", if r.done { "done" } else { "not done" }));
            Ok(r.text)
        }));
    }
    for (name, what) in [("workspace_task_stop", "Stop the task of a work item (it keeps what it did and can be resumed). The person approves a card first."), ("workspace_task_pause", "Pause the task of a work item where it is. The person approves a card first."), ("workspace_task_forget", "Drop a task that does not run: its working copy is removed and its board rows become free. The person approves a card first.")] {
        let (work, user, e) = (cx.agent().host_probe().work(cx.data_dir()), cx.user().to_string(), env.clone());
        let schema = json!({"type": "object", "properties": {"work": {"type": "string", "description": "the work id, as work_digest and work_status show it (task-...)"}}, "required": ["work"]});
        let card = move |a: &Value| {
            let w = s(a, "work");
            match name {
                "workspace_task_stop" => iyakki_agent_api::cancel_question(&w),
                "workspace_task_pause" => iyakki_agent_api::pause_question(&w),
                _ => iyakki_agent_api::forget_question(&w),
            }
        };
        v.push(Entry::change("Agents", name, what, schema, card, move |a| {
            let w = s(a, "work");
            if w.is_empty() {
                return Err("say work: the work id".into());
            }
            let r = match name {
                "workspace_task_stop" => work.cancel(&user, &w, true),
                "workspace_task_pause" => work.pause(&user, &w, true),
                _ => work.forget(&user, &w, true),
            }?;
            e.audit(&format!("{name}.chat"), &format!("{w}: {}", if r.done { "done" } else { "not done" }));
            Ok(r.text)
        }));
    }
    {
        let (work, user, e) = (cx.agent().host_probe().work(cx.data_dir()), cx.user().to_string(), env.clone());
        let schema = json!({"type": "object", "properties": {"workspace": {"type": "string", "description": "the workspace's session name (work_workspaces lists them)"}, "title": {"type": "string"}, "goal": {"type": "string", "description": "what the agent should do"}}, "required": ["workspace"]});
        let card = |a: &Value| {
            let t = s(a, "title");
            iyakki_agent_api::assign_question(&s(a, "workspace"), if t.is_empty() { &a["goal"].as_str().unwrap_or("") } else { &t })
        };
        v.push(Entry::change("Agents", "workspace_task_start", "Start a new background task in one of the person's workspaces: the work item is made first and the workspace's manager starts the task when a place is free (it waits and says why when the computer is full). The person approves a card first.", schema, card, move |a| {
            let r = work.assign(&user, &s(a, "workspace"), &s(a, "title"), &s(a, "goal"), true)?;
            e.audit("workspace_task_start.chat", &format!("{}: {}", s(a, "workspace"), if r.done { "started" } else { "not started" }));
            Ok(r.text)
        }));
    }
    v
}
