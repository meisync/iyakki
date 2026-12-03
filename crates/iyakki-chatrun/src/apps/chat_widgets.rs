//! Chat tool for the WIDGETS test bench (every feature has a chat tool): `widgets_reports` lists the issue reports the person saved on the bench and returns one
//! of them (as Markdown or JSON), so the assistant can open issues from them. It only reads the person's own files of the app's data folder (the same
//! files the Reports page shows); it sends nothing anywhere, so it is free, like the other read tools. Another person's reports are never an answer.

use serde_json::json;

use super::chat_port::ChatPort;
use super::chat_themes::{Entry, Env};
/// The widgets bench app's id (`iyakki_app_widgets::ID`; a test in the apps holds the two equal).
pub const APP: &str = "widgets";
/// The folder the bench keeps its reports in (`iyakki_app_widgets::port::REPORTS_DIR`; a test in the apps holds the two equal).
pub const REPORTS_DIR: &str = "reports/";

/// The ids of the reports among the names kept (those that have a JSON file), newest first (by date, then by number): `iyakki_app_widgets::report::report_ids`.
pub fn report_ids(kept: &[String]) -> Vec<String> {
    let mut ids: Vec<(String, u32, String)> = kept
        .iter()
        .filter_map(|n| n.strip_prefix(REPORTS_DIR))
        .filter_map(|r| r.strip_suffix(".json"))
        .map(|id| {
            let (d, n) = id.rsplit_once('-').unwrap_or((id, "0"));
            (d.to_string(), n.parse().unwrap_or(0), id.to_string())
        })
        .collect();
    ids.sort();
    ids.reverse();
    ids.into_iter().map(|(_, _, id)| id).collect()
}

/// (severity, component, date) of one saved report, or none when the file is not a report.
pub fn report_line(text: &str) -> Option<(String, String, String)> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    Some((s("severity"), s("component"), s("date")))
}

pub const TOOLS: [&str; 1] = ["widgets_reports"];

pub const PROMPT_RULE: &str = "\nWIDGETS TEST BENCH: widgets_reports lists the issue reports the person wrote on the WIDGETS bench (id, severity, component, date), newest first, and, when you give an id, returns that report as Markdown (or JSON with format json): what they did, expected and saw, the environment (pane size, text size, look, touch or mouse, versions, host) and the last events. It only reads; use it to open an issue for a report the person asks about, and never invent a report that is not listed.";

/// The most reports the list names, and the most characters one report answers with.
pub const LIST_MAX: usize = 60;
pub const TEXT_MAX: usize = 12_000;

/// A report id as the bench makes them (`2026-11-27-3`): digits and dashes only, so it can never name another file.
pub fn id_arg(a: &serde_json::Value) -> Result<Option<String>, String> {
    let Some(id) = a.get("id").and_then(|x| x.as_str()).map(str::trim).filter(|s| !s.is_empty()) else { return Ok(None) };
    if id.len() > 24 || !id.chars().all(|c| c.is_ascii_digit() || c == '-') {
        return Err("give the report `id` as listed (for example 2026-11-27-1)".into());
    }
    Ok(Some(id.to_string()))
}

pub fn entries(cx: &dyn ChatPort, env: &Env) -> Vec<Entry> {
    let (core, user) = (cx.core().clone(), env.user.clone());
    let schema = json!({"type": "object", "properties": {
        "id": {"type": "string", "description": "The id of one report, from the list (for example 2026-11-27-1). Leave it out to list the reports."},
        "format": {"type": "string", "enum": ["markdown", "json"], "description": "How to return one report: markdown (the default) or json."}
    }});
    vec![Entry::read("Widgets", "widgets_reports", "List the issue reports the person saved on the WIDGETS test bench (newest first), or return one report as Markdown or JSON. Reads only; nothing is sent anywhere.", schema, move |a| {
        let id = id_arg(a)?;
        let kept = core.app_data().keys(&user, APP);
        let Some(id) = id else {
            let ids = report_ids(&kept);
            if ids.is_empty() {
                return Ok("No reports saved on the bench yet.".into());
            }
            let mut out = Vec::new();
            for id in ids.iter().take(LIST_MAX) {
                let r = core.app_data().get(&user, APP, &format!("{REPORTS_DIR}{id}.json")).and_then(|t| report_line(&t));
                out.push(match r {
                    Some((severity, component, date)) => format!("{id} · {severity} · {component} · {date}"),
                    None => format!("{id} · (unreadable)"),
                });
            }
            let more = ids.len().saturating_sub(LIST_MAX);
            return Ok(format!("{} report{}:\n{}{}", ids.len(), if ids.len() == 1 { "" } else { "s" }, out.join("\n"), if more > 0 { format!("\n... {more} more") } else { String::new() }));
        };
        let json_wanted = a.get("format").and_then(|x| x.as_str()) == Some("json");
        if !report_ids(&kept).contains(&id) {
            return Err("no such report".into());
        }
        let ext = if json_wanted { "json" } else { "md" };
        let text = core.app_data().get(&user, APP, &format!("{REPORTS_DIR}{id}.{ext}")).ok_or_else(|| "no such report".to_string())?;
        Ok(text.chars().take(TEXT_MAX).collect())
    })]
}

