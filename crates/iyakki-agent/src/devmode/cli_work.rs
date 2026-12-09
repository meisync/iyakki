//! `iyakki dev work ...`: the arguments and the plain lines each answer is written in. The reads are F-DEV-20 (scope debug); the changes (assign from a
//! file, cancel, pause, resume, plans, the kill switch) are F-DEV-21 (scope work).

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
    /// Give the master the work item a JSON file describes (F-DEV-21).
    Assign(String),
    Cancel(String),
    /// Hold an item back (`true`) or let it go again (`false`).
    Pause(String, bool),
    PlanPropose(String),
    PlanAccept(String),
    PlanReject(String),
    Kill(bool),
}

const CHANGE_USAGE: &str = "usage: iyakki dev work assign FILE.json | cancel ID | pause ID | resume ID | plan propose FILE.json | plan accept ID | plan reject ID | kill on|off";

fn one(args: &[String]) -> Option<String> {
    match args {
        [_, v] if !v.starts_with('-') => Some(v.clone()),
        _ => None,
    }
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
        Some("assign") => one(args).map(Work::Assign).ok_or_else(|| CHANGE_USAGE.to_string()),
        Some("cancel") => one(args).map(Work::Cancel).ok_or_else(|| CHANGE_USAGE.to_string()),
        Some("pause") => one(args).map(|i| Work::Pause(i, true)).ok_or_else(|| CHANGE_USAGE.to_string()),
        Some("resume") => one(args).map(|i| Work::Pause(i, false)).ok_or_else(|| CHANGE_USAGE.to_string()),
        Some("plan") => match (args.get(1).map(String::as_str), args.len()) {
            (Some("propose"), 3) if !args[2].starts_with('-') => Ok(Work::PlanPropose(args[2].clone())),
            (Some("accept"), 3) if !args[2].starts_with('-') => Ok(Work::PlanAccept(args[2].clone())),
            (Some("reject"), 3) if !args[2].starts_with('-') => Ok(Work::PlanReject(args[2].clone())),
            _ => Err(CHANGE_USAGE.to_string()),
        },
        Some("kill") => match (args.get(1).map(String::as_str), args.len()) {
            (Some("on"), 2) => Ok(Work::Kill(true)),
            (Some("off"), 2) => Ok(Work::Kill(false)),
            _ => Err(CHANGE_USAGE.to_string()),
        },
        _ => Err("usage: iyakki dev work status [ID] | digest | watch [--since N] | assign FILE.json | cancel ID | pause ID | resume ID | plan propose|accept|reject ... | kill on|off".into()),
    }
}

/// The path and query of the request a command makes.
pub fn request(w: &Work) -> (String, Vec<(String, String)>) {
    match w {
        Work::Status(None) => ("/v1/dev/work/status".into(), vec![]),
        Work::Status(Some(id)) => ("/v1/dev/work/status".into(), vec![("id".into(), id.clone())]),
        Work::Digest => ("/v1/dev/work/digest".into(), vec![]),
        Work::Watch(n) => ("/v1/dev/work/watch".into(), vec![("since".into(), n.to_string())]),
        // the changes are posts: see [`post_of`]
        _ => (String::new(), vec![]),
    }
}

/// The most a spec or plan file may be (the device refuses more).
const FILE_MAX: usize = 64 * 1024;

/// The signed POST a change makes: its path and JSON body (a file is read here, on this computer, through `read`, and must be one JSON text of at most
/// 64 KiB). `None` for a read.
pub fn post_of(w: &Work, read: &dyn Fn(&str) -> Result<Vec<u8>, String>) -> Result<Option<(String, Vec<u8>)>, String> {
    let file = |p: &str| -> Result<Vec<u8>, String> {
        let b = read(p)?;
        if b.len() > FILE_MAX {
            return Err(format!("{p} is too big: a work file is at most 64 KiB"));
        }
        serde_json::from_slice::<Value>(&b).map_err(|e| format!("{p} is not JSON: {e}"))?;
        Ok(b)
    };
    let id = |i: &str| serde_json::json!({ "id": i }).to_string().into_bytes();
    Ok(Some(match w {
        Work::Assign(f) => ("/v1/dev/work/assign".into(), file(f)?),
        Work::PlanPropose(f) => ("/v1/dev/work/plan/propose".into(), file(f)?),
        Work::Cancel(i) => ("/v1/dev/work/cancel".into(), id(i)),
        Work::Pause(i, true) => ("/v1/dev/work/pause".into(), id(i)),
        Work::Pause(i, false) => ("/v1/dev/work/resume".into(), id(i)),
        Work::PlanAccept(i) => ("/v1/dev/work/plan/accept".into(), id(i)),
        Work::PlanReject(i) => ("/v1/dev/work/plan/reject".into(), id(i)),
        Work::Kill(on) => ("/v1/dev/work/kill".into(), serde_json::json!({ "on": on }).to_string().into_bytes()),
        Work::Status(_) | Work::Digest | Work::Watch(_) => return Ok(None),
    }))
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
    let read = |p: &str| std::fs::read(p).map_err(|e| format!("cannot read {p}: {e}"));
    if let Some((path, body)) = post_of(&w, &read)? {
        let v = connect()?.call("POST", &path, &[], &body)?;
        if args.has("--json") {
            out(&serde_json::to_string_pretty(&v).unwrap_or_default());
        } else {
            out(v["said"].as_str().unwrap_or("Done."));
        }
        return Ok(());
    }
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
        _ => String::new(),
    });
    Ok(())
}
