//! Chat tools for the RUNS screen (every switch has a chat tool): the person's recorded agent runs. Listing and reading are free (they only read the
//! person's own runs); stopping a run that goes on and deleting a run and its record each ask the person on a card first. Each tool calls the same function
//! the screen's buttons call (the run store's `list`, `load`, `delete` and `stop_live`) and writes the same audit line (`runs.delete`; `runs.chat.stop`
//! for a stop asked by chat, `runs.tile.stop` being the web tile's). Another person's run is "no such run", never an answer.

use iyakki_ui_sdk::runlog::{fmt_time, one_line, timeline};
use serde_json::json;

use super::chat_port::ChatPort;
use super::chat_themes::{no_args, Entry, Env};
use super::runs_port::{to_integrity, to_log, to_meta};

pub const TOOLS: [&str; 4] = ["runs_list", "runs_get", "runs_stop", "run_delete"];

pub const PROMPT_RULE: &str = "\nAGENT RUNS: runs_list lists the person's recorded agent runs, newest first (id, status, when, how many tool calls, the first words of the request, and the task, agent and row when the run belongs to a task); runs_get reads one run step by step (what was asked, what the person approved or denied, what each tool answered) and says whether its record is intact; both only read. runs_stop stops one of the person's runs that is still going and asks the person on a card first. run_delete deletes one run and its record and asks the person on a card first. Neither is ever done without that answer.";

/// The most runs `runs_list` names, and the most lines of a run `runs_get` returns.
pub const LIST_MAX: usize = 40;
pub const LINES_MAX: usize = 80;
/// The most characters of what `runs_get` returns.
pub const TEXT_MAX: usize = 8000;

/// An id as the run store makes them (letters, digits, `-` and `_`, at most 64); anything else is not a run.
pub fn id_arg(a: &serde_json::Value) -> Result<String, String> {
    let id = a.get("id").and_then(|x| x.as_str()).map(str::trim).unwrap_or("");
    if id.is_empty() || id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')) {
        return Err("give the run `id` from runs_list".into());
    }
    Ok(id.to_string())
}

pub fn id_schema() -> serde_json::Value {
    json!({"type": "object", "properties": {"id": {"type": "string", "description": "The id of the run, from runs_list."}}, "required": ["id"]})
}

pub fn entries(cx: &dyn ChatPort, env: &Env) -> Vec<Entry> {
    let mut v = Vec::new();
    {
        let (runs, user) = (cx.runs(), env.user.clone());
        v.push(Entry::read("Runs", "runs_list", "List the person's agent runs: the ones that go on now first (id, `going on now`, the first words), then the recorded ones, newest first: id, status, when, tool calls, the first words of the request and the task, agent and row of a task's run. Reads only.", no_args(), move |_| {
            let list = runs.list(&user);
            // KI-49824: the person's runs that go on come first, with the id `runs_stop` takes (a run is recorded only when its turn ends)
            let going: Vec<String> = runs.live().into_iter().filter(|r| r.user == user).map(|r| format!("{} · going on now · {}", r.id, one_line(&r.prompt, 80))).collect();
            if list.is_empty() && going.is_empty() {
                return Ok("No agent runs yet.".into());
            }
            Ok(going
                .into_iter()
                .chain(list
                .iter()
                .take(LIST_MAX)
                .map(to_meta)
                .map(|m| {
                    let task = m.task_label();
                    format!("{} · {} · {} UTC · {} tool call{} · {}{}", m.id, m.status, fmt_time(m.started), m.tool_calls, if m.tool_calls == 1 { "" } else { "s" }, one_line(&m.prompt, 80), if task.is_empty() { String::new() } else { format!(" · {task}") })
                })
                )
                .collect::<Vec<_>>()
                .join("\n"))
        }));
    }
    {
        let (runs, user) = (cx.runs(), env.user.clone());
        v.push(Entry::read("Runs", "runs_get", "Read one of the person's runs step by step (what was asked, what was approved or denied, what each tool answered) and say whether its record is intact. Reads only.", id_schema(), move |a| {
            let id = id_arg(a)?;
            let (log, integrity) = runs.load(&user, &id).map_err(|_| "no such run".to_string())?;
            let head = match to_integrity(&integrity) {
                iyakki_ui_sdk::runlog::Integrity::Verified => "Record: verified (hash chain intact).".to_string(),
                iyakki_ui_sdk::runlog::Integrity::Tampered(why) => format!("Record: NOT TRUSTWORTHY: {why}"),
            };
            let lines: Vec<String> = timeline(&to_log(&log)).into_iter().map(|(t, _)| t).collect();
            let more = lines.len().saturating_sub(LINES_MAX);
            let mut out = format!("Run {id} · {}\n{head}\n{}", log.status, lines.into_iter().take(LINES_MAX).collect::<Vec<_>>().join("\n"));
            if more > 0 {
                out.push_str(&format!("\n... {more} more line{}", if more == 1 { "" } else { "s" }));
            }
            Ok(out.chars().take(TEXT_MAX).collect())
        }));
    }
    {
        let (runs, user, e1) = (cx.runs(), env.user.clone(), env.clone());
        v.push(
            Entry::change("Runs", "runs_stop", "Stop one of the person's own runs that is still going (the same as the Stop button). Fails for a run that is not going. The person approves a card first.", id_schema(), |a| format!("Stop the run {}", a["id"].as_str().unwrap_or("?")), move |a| {
                let id = id_arg(a)?;
                if !runs.live().iter().any(|r| r.id == id && r.user == user) {
                    return Err("that run is not going on".into());
                }
                if !runs.stop_live(&id) {
                    return Err("that run could not be stopped".into());
                }
                e1.audit("runs.chat.stop", &id);
                Ok(format!("The run {id} was asked to stop."))
            })
            .with_refusal(|a| id_arg(a).err()),
        );
    }
    {
        let (runs, user, e1) = (cx.runs(), env.user.clone(), env.clone());
        v.push(
            Entry::change("Runs", "run_delete", "Delete one of the person's runs and its record (the same as Delete run on the Runs screen). It cannot be undone. The person approves a card first.", id_schema(), |a| format!("Delete the run {} and its record", a["id"].as_str().unwrap_or("?")), move |a| {
                let id = id_arg(a)?;
                runs.load(&user, &id).map_err(|_| "no such run".to_string())?;
                runs.delete(&user, &id)?;
                e1.audit("runs.delete", &id);
                Ok(format!("The run {id} and its record are deleted."))
            })
            .with_refusal(|a| id_arg(a).err()),
        );
    }
    v
}

