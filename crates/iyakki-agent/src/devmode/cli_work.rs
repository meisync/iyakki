//! `iyakki dev work ...` (F-DEV-20, the read half): the arguments and the plain lines each answer is written in. The changes (assign, cancel, pause, resume,
//! plans, the kill switch) are a later row and say so.

use serde_json::Value;

use super::cli::Args;
use super::client::DevClient;

/// A parsed `iyakki dev work` command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Work {
    /// One item by id, or the digest when there is none.
    Status(Option<String>),
    Digest,
    /// The changes since a cursor.
    Watch(u64),
}

pub fn parse(args: &[String]) -> Result<Work, String> {
    match args.first().map(String::as_str) {
        Some("status") => match args.get(1) {
            None => Ok(Work::Status(None)),
            Some(id) if !id.starts_with('-') && args.len() == 2 => Ok(Work::Status(Some(id.clone()))),
            Some(_) => Err("usage: iyakki dev work status [ID]".into()),
        },
        Some("digest") if args.len() == 1 => Ok(Work::Digest),
        Some("watch") => match (args.get(1).map(String::as_str), args.get(2)) {
            (None, _) => Ok(Work::Watch(0)),
            (Some("--since"), Some(n)) => n.parse::<u64>().map(Work::Watch).map_err(|_| "--since takes a whole number (the cursor the last watch printed)".to_string()),
            _ => Err("usage: iyakki dev work watch [--since N]".into()),
        },
        Some("assign" | "cancel" | "pause" | "resume" | "plan" | "kill") => Err("changing the fleet's work from here is not built yet: only status, digest and watch are (the change commands will need the work scope)".into()),
        _ => Err("usage: iyakki dev work status [ID] | digest | watch [--since N]".into()),
    }
}

/// The path and query of the request a command makes.
pub fn request(w: &Work) -> (String, Vec<(String, String)>) {
    match w {
        Work::Status(None) => ("/v1/dev/work/status".into(), vec![]),
        Work::Status(Some(id)) => ("/v1/dev/work/status".into(), vec![("id".into(), id.clone())]),
        Work::Digest => ("/v1/dev/work/digest".into(), vec![]),
        Work::Watch(n) => ("/v1/dev/work/watch".into(), vec![("since".into(), n.to_string())]),
    }
}

fn s(v: &Value) -> String {
    match v {
        Value::String(t) => t.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// The digest: counts, what waits for a person, what is blocked, the hosts, the limits.
pub fn render_digest(d: &Value) -> String {
    let mut out = Vec::new();
    let counts: Vec<String> = d["counts"].as_object().map(|m| m.iter().map(|(k, v)| format!("{} {k}", s(v))).collect()).unwrap_or_default();
    out.push(format!("Work: {}.", if counts.is_empty() { "nothing yet".to_string() } else { counts.join(", ") }));
    let waits: Vec<String> = d["needs_approval"].as_array().map(|a| a.iter().map(s).collect()).unwrap_or_default();
    out.push(format!("Waiting for a person: {}.", if waits.is_empty() { "none".to_string() } else { waits.join(", ") }));
    if let Some(b) = d["blocked"].as_array().filter(|b| !b.is_empty()) {
        out.push(format!("Blocked: {}.", b.iter().map(|x| format!("{} ({})", s(&x[0]), s(&x[1]))).collect::<Vec<_>>().join("; ")));
    }
    let hosts: Vec<String> = d["hosts"].as_array().map(|a| a.iter().map(|h| format!("{} {} {}/{}", s(&h[0]), s(&h[1]), s(&h[2]), s(&h[3]))).collect()).unwrap_or_default();
    out.push(format!("Hosts: {}.", if hosts.is_empty() { "none".to_string() } else { hosts.join("; ") }));
    if d["killed"].as_bool() == Some(true) {
        out.push("The kill switch is ON: no new work is handed out.".into());
    }
    if d["quiet"].as_bool() == Some(true) {
        out.push("Quiet hours: nothing new starts.".into());
    }
    if let Some(l) = d["limits"].as_array().filter(|l| !l.is_empty()) {
        out.push(format!("Limits: {}", l.iter().map(s).collect::<Vec<_>>().join(" ")));
    }
    out.push(format!("Cost so far: {} cents. Cursor: {}.", s(&d["cost_cents"]), s(&d["cursor"])));
    out.join("\n")
}

/// One item.
pub fn render_status(v: &Value) -> String {
    let host = if s(&v["host"]).is_empty() { String::new() } else { format!(" on {}", s(&v["host"])) };
    let paused = if v["paused"].as_bool() == Some(true) { ", paused" } else { "" };
    format!("{}: {}{host}{paused} ({}%, {} cents). {}", s(&v["id"]), s(&v["state"]), s(&v["pct"]), s(&v["cost_cents"]), s(&v["last_text"]))
}

/// The changes since the cursor, one per line, and the line that says where to go on.
pub fn render_watch(v: &Value) -> String {
    let mut out: Vec<String> = v["events"].as_array().map(|a| a.iter().map(|e| format!("{} {}", s(&e["work"]), s(&e["what"]))).collect()).unwrap_or_default();
    if v["compacted"].as_bool() == Some(true) {
        out.push("(older changes were compacted away: read the digest for the state now)".into());
    }
    out.push(format!("Go on with: iyakki dev work watch --since {}", s(&v["next"])));
    out.join("\n")
}

/// `iyakki dev work ...`: one signed read, written in plain lines (or as JSON with `--json`).
pub(super) fn run(args: &Args, connect: &dyn Fn() -> Result<DevClient, String>, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    let mut a: Vec<String> = args.pos.iter().skip(1).cloned().collect();
    if let Some(n) = args.get("--since") {
        a.push("--since".into());
        a.push(n.to_string());
    }
    let w = parse(&a)?;
    let (path, q) = request(&w);
    let q: Vec<(&str, &str)> = q.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let v = connect()?.call("GET", &path, &q, b"")?;
    if args.has("--json") {
        out(&serde_json::to_string_pretty(&v).unwrap_or_default());
        return Ok(());
    }
    out(&match w {
        Work::Status(Some(_)) => render_status(&v),
        Work::Status(None) | Work::Digest => render_digest(&v),
        Work::Watch(_) => render_watch(&v),
    });
    Ok(())
}
