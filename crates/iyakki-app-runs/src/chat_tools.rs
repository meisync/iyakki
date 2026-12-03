//! The chat tools of RUNS (row F-SDK-282): a free read of the list of the person's runs, a free read of one run's lines and waiting questions, and three asking
//! tools for what the screen's three buttons do: Stop, Approve and Deny. Each calls the function the screen's control calls (`RunsPort::list`, `get`, `stop`,
//! `decide`), so the refusals and the audit lines are the screen's own; the person's own card asks before a stop or an answer (the screen's rule that a
//! dangerous change is the person's own act holds: the card is the person's tap). Approve and Deny answer one named waiting question, or the first one of
//! the run when no `call` is given, as the screen's buttons do.

use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::runs::{state_of, RunState, MAX_LINES, MAX_PENDING, MAX_RUNS, MAX_SUMMARY};
use iyakki_ui_sdk::toolargs::Args;

use super::{cut, RunsApp};

/// The tools the app offers to the person's assistant.
pub fn tool_specs() -> Vec<ToolSpec> {
    let id = "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\",\"description\":\"the run's id from runs_list\"}},\"required\":[\"id\"]}";
    let answer = "{\"type\":\"object\",\"properties\":{\"run\":{\"type\":\"string\",\"description\":\"the run's id from runs_list\"},\"call\":{\"type\":\"string\",\"description\":\"the waiting question's id from runs_get; empty answers the first one, as the screen's button does\"}},\"required\":[\"run\"]}";
    vec![
        ToolSpec::new("runs_list", "List the person's own runs, newest first: id, status and the start of what was asked (the list of the Runs screen)", "{\"type\":\"object\",\"properties\":{}}", false),
        ToolSpec::new("runs_get", "Show one of the person's own runs: its status, its last lines and the questions that wait for an answer (the open run of the Runs screen)", id, false),
        ToolSpec::new("runs_stop", "Stop one of the person's own runs that goes on (the Stop button of the Runs screen); asks the person first", id, true),
        ToolSpec::new("runs_approve", "Approve the waiting question of one of the person's own runs (the Approve button of the Runs screen); asks the person first", answer, true),
        ToolSpec::new("runs_deny", "Deny the waiting question of one of the person's own runs (the Deny button of the Runs screen); asks the person first", answer, true),
    ]
}

impl RunsApp {
    /// Run one of the app's tools (what the person's assistant asked).
    pub fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        let named = |k: &str| args.str(k).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        match tool {
            "runs_list" => {
                let rows = self.port.list().map_err(|e| e.sentence().to_string())?;
                if rows.is_empty() {
                    return Ok("No runs yet.".into());
                }
                let mut out = format!("{} run{}:", rows.len().min(MAX_RUNS), if rows.len() == 1 { "" } else { "s" });
                for r in rows.iter().take(MAX_RUNS) {
                    let what = if r.prompt.trim().is_empty() { "(no request text)" } else { r.prompt.as_str() };
                    out.push_str(&format!("\n{} [{}] {}", r.id, r.status, cut(what, 100)));
                }
                Ok(out)
            }
            "runs_get" => {
                let id = named("id").ok_or("Give the run's id (see runs_list).")?;
                let v = self.port.get(&id).map_err(|e| e.sentence().to_string())?;
                let mut out = format!("Run {} is {}.", v.id, if v.status.is_empty() { "unknown" } else { v.status.as_str() });
                let skip = v.lines.len().saturating_sub(MAX_LINES);
                for l in v.lines.iter().skip(skip) {
                    out.push_str(&format!("\n{l}"));
                }
                let waiting: Vec<_> = v.pending.iter().filter(|p| !p.call.is_empty()).take(MAX_PENDING).collect();
                if waiting.is_empty() {
                    out.push_str("\nNothing waits for an answer.");
                }
                for p in waiting {
                    out.push_str(&format!("\nWaiting: {} wants to {} (question {})", p.tool, cut(&p.summary, MAX_SUMMARY), p.call));
                }
                Ok(out)
            }
            "runs_stop" => {
                let id = named("id").ok_or("Give the run's id (see runs_list).")?;
                // the screen offers Stop only while the run goes on
                let v = self.port.get(&id).map_err(|e| e.sentence().to_string())?;
                if state_of(&v.status) != RunState::Running {
                    return Err(format!("Run {id} is not going on ({}).", if v.status.is_empty() { "no status" } else { v.status.as_str() }));
                }
                self.port.stop(&id).map_err(|e| e.sentence().to_string())?;
                self.refresh_open_run(&id);
                Ok(format!("Asked run {id} to stop."))
            }
            "runs_approve" | "runs_deny" => {
                let approve = tool == "runs_approve";
                let run = named("run").ok_or("Give the run's id (see runs_list).")?;
                let v = self.port.get(&run).map_err(|e| e.sentence().to_string())?;
                let waiting: Vec<_> = v.pending.iter().filter(|p| !p.call.is_empty()).collect();
                let q = match named("call") {
                    Some(c) => waiting.iter().find(|p| p.call == c).ok_or("No such waiting question.")?,
                    None => waiting.first().ok_or("Nothing waits for an answer in that run.")?,
                };
                let (call, what) = (q.call.clone(), cut(&q.summary, MAX_SUMMARY));
                self.port.decide(&run, &call, approve).map_err(|e| e.sentence().to_string())?;
                self.refresh_open_run(&run);
                Ok(format!("{} the question of run {run}: {what}", if approve { "Approved" } else { "Denied" }))
            }
            _ => Err(format!("the Runs screen has no tool {tool}")),
        }
    }
}
