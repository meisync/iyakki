//! The Copilot CLOUD coding agent route (F-SDK-5950, owner decision 2026-12-04: the one-commit private mirror).
//!
//! The person's private GitHub repository `OWNER/NAME` (setting `agent.mirror_repo`) holds one fresh commit of the tree. A task is an ISSUE on it, assigned to
//! GitHub's Copilot coding agent; Copilot works there and opens a pull request. IYAKKI never merges anything on the mirror: it shows the pull request's
//! diff, and "Apply to my branch" (a separate yes) puts the patch on a new LOCAL branch of the real repository. Nothing is pushed anywhere by this module.
//!
//! GitHub calls used (read on docs.github.com 2026-12-04, see docs/development/COPILOT-CLOUD-SETUP.md):
//! * `POST /repos/{o}/{r}/issues` with `assignees: ["copilot-swe-agent[bot]"]` and `agent_assignment: {target_repo}` (no `model`: the person picks the model in
//!   Copilot's own settings), headers `Accept: application/vnd.github+json` and `X-GitHub-Api-Version: 2022-11-28`, a user token;
//! * `GET /repos/{o}/{r}/issues/{n}/timeline` (ETag, `If-None-Match`), `GET /repos/{o}/{r}/pulls/{n}` (and the `diff` media type),
//!   `GET /repos/{o}/{r}/commits/{sha}/check-runs`; best effort `GET /agents/repos/{o}/{r}/tasks[/{id}]` (public preview) for premium requests;
//! * stop: a comment, `DELETE .../issues/{n}/assignees`, `PATCH .../issues/{n}` (closed), `PATCH .../pulls/{n}` (closed): GitHub documents no cancel call.
//!
//! The token comes from the person's GitHub connection (vault); it is sent in the `Authorization` header only and is never printed, logged or stored.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use iyakki_extagentx::{CloudPr, CloudState, CloudTask};
use iyakki_shared::gitconn::{scrub, GitHttp, NetErr, Req, Resp, Style};
use serde_json::{json, Value};
use zeroize::Zeroizing;

mod guard;
pub use guard::{private_scan_from_files, secret_in};

pub const COPILOT_LOGIN: &str = "copilot-swe-agent[bot]";
/// The most often a task is looked at (seconds).
pub const MIN_POLL: i64 = 30;
const API_VERSION: &str = "2022-11-28";
const TASKS_API_VERSION: &str = "2026-03-10";
const MAX_BODY: usize = 60_000;

pub struct Env {
    pub http: Arc<dyn GitHttp>,
    /// `https://api.github.com` (tests: the fake's address).
    pub base: String,
    /// `OWNER/NAME`, empty = off.
    pub mirror: String,
    pub token: Arc<dyn Fn() -> Result<Zeroizing<String>, String> + Send + Sync>,
    /// The task book (JSON); the diffs are kept in `cloud-diffs` beside it.
    pub book: PathBuf,
    pub now: Arc<dyn Fn() -> i64 + Send + Sync>,
    /// True when the text holds something private (the personal-detail scan of the public export).
    pub private: Arc<dyn Fn(&str) -> bool + Send + Sync>,
    /// Secret values (the vault's) that must never leave in a task.
    pub secrets: Arc<dyn Fn() -> Vec<String> + Send + Sync>,
}

static BOOK_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn load(e: &Env) -> Vec<CloudTask> {
    std::fs::read(&e.book).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save(e: &Env, all: &[CloudTask]) -> Result<(), String> {
    if let Some(d) = e.book.parent() {
        std::fs::create_dir_all(d).map_err(|x| format!("The task book could not be written: {x}"))?;
    }
    let tmp = e.book.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(all).map_err(|x| x.to_string())?).map_err(|x| format!("The task book could not be written: {x}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, &e.book).map_err(|x| format!("The task book could not be written: {x}"))
}

fn update<R>(e: &Env, id: &str, f: impl FnOnce(&mut CloudTask) -> R) -> Option<R> {
    let _g = BOOK_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut all = load(e);
    let r = all.iter_mut().find(|t| t.id == id).map(f)?;
    let _ = save(e, &all);
    Some(r)
}

fn find(e: &Env, id: &str) -> Result<CloudTask, String> {
    load(e).into_iter().find(|t| t.id == id).ok_or_else(|| format!("There is no Copilot cloud task `{id}`."))
}

/// Why the route cannot start now (None of it asks GitHub anything).
pub fn readiness(e: &Env) -> Result<(), String> {
    if e.mirror.trim().is_empty() {
        return Err("No mirror repository is set: put the OWNER/NAME of your private mirror in the setting agent.mirror_repo (Settings, Agents).".into());
    }
    if !iyakki_extagentx::valid_mirror(e.mirror.trim()) {
        return Err(format!("The mirror repository `{}` must look like OWNER/NAME.", e.mirror.trim()));
    }
    if (e.token)().is_err() {
        return Err("GitHub is not signed in here: add a GitHub connection with a token in Settings, Git connections.".into());
    }
    Ok(())
}

fn words(code: u16, mirror: &str) -> String {
    match code {
        401 => "GitHub did not accept the sign-in: add the GitHub token again in Settings, Git connections.".into(),
        403 => "GitHub refused: the token has no permission for the mirror repository (it needs read and write on issues, pull requests, contents and actions).".into(),
        404 => format!("The mirror repository {mirror} was not found, or the token cannot see it."),
        422 => "GitHub turned down the request (422): check that the Copilot coding agent is enabled for the mirror repository.".into(),
        c if c >= 500 => format!("GitHub had a problem ({c}): try again later."),
        c => format!("GitHub answered {c}, which was not expected."),
    }
}

fn rate_limited(r: &Resp) -> Option<i64> {
    let used_up = r.header("x-ratelimit-remaining") == Some("0") || r.body.to_ascii_lowercase().contains("rate limit");
    if (r.status == 403 || r.status == 429) && used_up {
        return Some(r.header("x-ratelimit-reset").and_then(|v| v.parse().ok()).or_else(|| r.header("retry-after").and_then(|v| v.parse::<i64>().ok())).unwrap_or(0));
    }
    None
}

struct Call<'a> {
    method: &'a str,
    path: String,
    body: Option<Value>,
    accept: &'a str,
    etag: &'a str,
    version: &'a str,
    max: usize,
}

impl<'a> Call<'a> {
    fn get(path: String) -> Call<'a> {
        Call { method: "GET", path, body: None, accept: "application/vnd.github+json", etag: "", version: API_VERSION, max: 1024 * 1024 }
    }
    fn with(method: &'a str, path: String, body: Value) -> Call<'a> {
        Call { method, path, body: Some(body), accept: "application/vnd.github+json", etag: "", version: API_VERSION, max: 1024 * 1024 }
    }
}

/// One request. A transport error becomes a sentence (the token scrubbed out of it).
fn send(e: &Env, c: &Call) -> Result<Resp, String> {
    let tok = (e.token)().map_err(|_| "GitHub is not signed in here: add a GitHub connection with a token in Settings, Git connections.".to_string())?;
    let req = Req {
        method: c.method.into(),
        url: format!("{}{}", e.base.trim_end_matches('/'), c.path),
        token: Some(tok.to_string()),
        style: Style::Bearer,
        body: c.body.as_ref().map(Value::to_string),
        cert: None,
        accept: Some(c.accept.into()),
        max_bytes: c.max,
        timeout_s: 20,
    };
    let mut extra = vec![("X-GitHub-Api-Version".to_string(), c.version.to_string())];
    if !c.etag.is_empty() {
        extra.push(("If-None-Match".into(), c.etag.into()));
    }
    e.http.send_with(&req, &extra).map_err(|x| {
        let why = match x {
            NetErr::Unreachable(m) | NetErr::Tls(m) | NetErr::Other(m) => scrub(m.lines().next().unwrap_or(""), &tok),
        };
        format!("Could not reach GitHub ({why}).")
    })
}

/// A fence of backticks longer than any run inside `s`.
fn fence(s: &str) -> String {
    let mut run = 0;
    let mut longest = 0;
    for c in s.chars() {
        run = if c == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    "`".repeat((longest + 1).max(3))
}

/// The issue text: a header line that says where it comes from, the task, and (only when the person agreed to them) the files' contents.
pub fn issue_body(rows: &[String], text: &str, files: &[(String, String)]) -> String {
    let mut b = format!("Sent from IYAKKI (rows: {}). This task comes from the AI IDE on the owner's computer. Please open a pull request on this repository; the owner reviews it in IYAKKI and nothing is merged for them.\n\n{}\n", rows.join(", "), text.trim());
    if !files.is_empty() {
        b.push_str("\n## Files the owner agreed to send\n");
        for (p, c) in files {
            let f = fence(c);
            b.push_str(&format!("\n### {p}\n{f}\n{c}\n{f}\n"));
        }
    }
    b
}

/// Hand rows to the Copilot cloud agent: checks, scans, creates the issue, assigns Copilot, writes the task book.
pub fn assign(e: &Env, rows: &[String], text: &str, files: &[(String, String)]) -> Result<CloudTask, String> {
    readiness(e)?;
    if rows.is_empty() || text.trim().is_empty() {
        return Err("There is nothing to send: choose a row with some text.".into());
    }
    let body = issue_body(rows, text, files);
    let tok = (e.token)().map(|t| t.to_string()).unwrap_or_default();
    if secret_in(&body, &(e.secrets)(), &tok) {
        return Err("Not sent: it contains a secret (a vault value or a token). Take it out of the row or the files and try again.".into());
    }
    if (e.private)(&body) {
        return Err("Not sent: it contains something private.".into());
    }
    if body.chars().count() > MAX_BODY {
        return Err(format!("Not sent: the task text is over {MAX_BODY} characters; send fewer files."));
    }
    let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    let id_part = rows.join(", ");
    let mut title = if first.contains(rows[0].as_str()) { first.to_string() } else { format!("{id_part}: {first}") };
    title = title.chars().take(120).collect();
    let mirror = e.mirror.trim().to_string();
    let r = send(e, &Call::with("POST", format!("/repos/{mirror}/issues"), json!({"title": title, "body": body, "assignees": [COPILOT_LOGIN], "agent_assignment": {"target_repo": mirror}})))?;
    if r.status != 201 && r.status != 200 {
        return Err(words(r.status, &mirror));
    }
    let v: Value = serde_json::from_str(&r.body).map_err(|_| "GitHub answered, but not with an issue.".to_string())?;
    let number = v["number"].as_u64().ok_or("GitHub answered, but not with an issue number.")?;
    let assigned = v["assignees"].as_array().is_some_and(|a| a.iter().any(|x| x["login"].as_str().is_some_and(|l| l.to_ascii_lowercase().starts_with("copilot"))));
    let now = (e.now)();
    let _g = BOOK_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut all = load(e);
    let mut id = format!("cc-{number}");
    if all.iter().any(|t| t.id == id) {
        id = format!("cc-{number}-{now}");
    }
    let mut t = CloudTask { id, rows: rows.to_vec(), mirror: mirror.clone(), issue_number: number, issue_url: v["html_url"].as_str().unwrap_or("").to_string(), created: now, updated: now, state: CloudState::Queued, next_poll: now + MIN_POLL, ..Default::default() };
    if !assigned {
        t.state = CloudState::Failed;
        t.note = "GitHub did not assign Copilot".into();
        all.insert(0, t);
        save(e, &all)?;
        return Err(format!("Issue #{number} was created on the mirror, but GitHub did not assign Copilot to it: turn on the Copilot coding agent for that repository (docs/development/COPILOT-CLOUD-SETUP.md). The issue is kept in the task book as failed."));
    }
    all.insert(0, t.clone());
    save(e, &all)?;
    Ok(t)
}

/// The task book, newest first (no request).
pub fn tasks(e: &Env) -> Vec<CloudTask> {
    load(e)
}

/// Look at a task again (at most every 30 seconds; a finished task is never looked at).
pub fn status(e: &Env, id: &str) -> Result<CloudTask, String> {
    let t = find(e, id)?;
    let now = (e.now)();
    if t.state.over() || now < t.next_poll {
        return Ok(t);
    }
    let mirror = t.mirror.clone();
    let n = t.issue_number;
    let mut c = Call::get(format!("/repos/{mirror}/issues/{n}/timeline?per_page=100"));
    c.etag = &t.etag;
    let r = match send(e, &c) {
        Ok(r) => r,
        Err(m) => return Ok(update(e, id, |t| note(t, now, &m, MIN_POLL)).unwrap_or(t)),
    };
    if let Some(reset) = rate_limited(&r) {
        let wait = (reset - now).max(60);
        let m = format!("GitHub's rate limit is used up; looking again after it resets ({} min).", wait / 60);
        return Ok(update(e, id, |t| note(t, now, &m, wait)).unwrap_or(t));
    }
    let mut ev = Events::default();
    let mut etag = t.etag.clone();
    match r.status {
        304 => ev.unchanged = true,
        200 => {
            etag = r.header("etag").unwrap_or("").to_string();
            ev = Events::read(&r.body);
        }
        code => {
            let m = words(code, &mirror);
            return Ok(update(e, id, |t| note(t, now, &m, if code >= 500 { 60 } else { MIN_POLL })).unwrap_or(t));
        }
    }
    // the pull request: from the timeline, or the one already known
    let pr_no = ev.pr.or(t.pr.as_ref().map(|p| p.number));
    let mut pr = None;
    let mut usage = String::new();
    let mut session = String::new();
    if let Some(num) = pr_no {
        pr = fetch_pr(e, &mirror, num);
    }
    let new_state = derive(&t, &ev, pr.as_ref());
    if let (Some(p), true) = (&pr, matches!(new_state, CloudState::PrOpened | CloudState::Done) && (t.usage.is_empty() || new_state != t.state)) {
        let (u, s) = fetch_usage(e, &mirror, &p.branch);
        usage = u;
        session = s;
    }
    let done = update(e, id, |t| {
        t.etag = etag;
        t.next_poll = now + MIN_POLL;
        t.updated = now;
        t.note.clear();
        t.state = new_state;
        if pr.is_some() {
            t.pr = pr.clone();
        }
        if !usage.is_empty() {
            t.usage = usage;
        }
        if t.session_url.is_empty() {
            t.session_url = if !ev.session.is_empty() { ev.session.clone() } else { session };
        }
        t.clone()
    });
    Ok(done.unwrap_or(t))
}

fn note(t: &mut CloudTask, now: i64, m: &str, wait: i64) -> CloudTask {
    t.note = m.to_string();
    t.next_poll = now + wait;
    t.clone()
}

#[derive(Default)]
struct Events {
    unchanged: bool,
    started: bool,
    finished: bool,
    failed: bool,
    closed: bool,
    pr: Option<u64>,
    session: String,
}

impl Events {
    fn read(body: &str) -> Events {
        let mut e = Events::default();
        let v: Value = serde_json::from_str(body).unwrap_or_default();
        for x in v.as_array().cloned().unwrap_or_default() {
            match x["event"].as_str().unwrap_or("") {
                "copilot_work_started" => e.started = true,
                "copilot_work_finished" => e.finished = true,
                "copilot_work_finished_failure" => e.failed = true,
                "closed" => e.closed = true,
                "cross-referenced" => {
                    let i = &x["source"]["issue"];
                    if e.pr.is_none() && !i["pull_request"].is_null() {
                        e.pr = i["number"].as_u64();
                    }
                }
                "commented" => {
                    let who = x["actor"]["login"].as_str().or(x["user"]["login"].as_str()).unwrap_or("").to_ascii_lowercase();
                    if who.starts_with("copilot") && e.session.is_empty() {
                        e.session = x["body"].as_str().unwrap_or("").split_whitespace().map(|w| w.trim_matches(|c: char| matches!(c, '(' | ')' | '<' | '>' | '[' | ']' | ',' | '.'))).find(|w| w.starts_with("https://github.com/copilot/")).unwrap_or("").to_string();
                    }
                }
                _ => {}
            }
        }
        e.started |= e.finished || e.failed;
        e
    }
}

fn derive(t: &CloudTask, ev: &Events, pr: Option<&CloudPr>) -> CloudState {
    if ev.unchanged && pr.is_none() {
        return t.state;
    }
    let finished = ev.finished || (ev.unchanged && t.state == CloudState::PrOpened);
    if ev.failed {
        return CloudState::Failed;
    }
    if let Some(p) = pr {
        return match p.state.as_str() {
            "merged" => CloudState::Done,
            "closed" => CloudState::Stopped,
            _ if finished || !p.draft => CloudState::PrOpened,
            _ => CloudState::Working,
        };
    }
    if ev.closed {
        return CloudState::Stopped;
    }
    if ev.started || (ev.unchanged && t.state == CloudState::Working) {
        CloudState::Working
    } else {
        CloudState::Queued
    }
}

fn fetch_pr(e: &Env, mirror: &str, num: u64) -> Option<CloudPr> {
    let r = send(e, &Call::get(format!("/repos/{mirror}/pulls/{num}"))).ok().filter(|r| r.status == 200)?;
    let v: Value = serde_json::from_str(&r.body).ok()?;
    let state = if v["merged"].as_bool() == Some(true) { "merged" } else if v["state"] == "closed" { "closed" } else { "open" };
    let sha = v["head"]["sha"].as_str().unwrap_or("").to_string();
    let ci = if sha.is_empty() { "no checks".to_string() } else { ci_of(e, mirror, &sha) };
    Some(CloudPr {
        number: num,
        title: v["title"].as_str().unwrap_or("").to_string(),
        branch: v["head"]["ref"].as_str().unwrap_or("").to_string(),
        url: v["html_url"].as_str().unwrap_or("").to_string(),
        additions: v["additions"].as_u64().unwrap_or(0),
        deletions: v["deletions"].as_u64().unwrap_or(0),
        ci,
        draft: v["draft"].as_bool().unwrap_or(false),
        state: state.into(),
    })
}

fn ci_of(e: &Env, mirror: &str, sha: &str) -> String {
    let Some(r) = send(e, &Call::get(format!("/repos/{mirror}/commits/{sha}/check-runs"))).ok().filter(|r| r.status == 200) else { return "no checks".into() };
    let v: Value = serde_json::from_str(&r.body).unwrap_or_default();
    let runs = v["check_runs"].as_array().cloned().unwrap_or_default();
    if runs.is_empty() {
        return "no checks".into();
    }
    if runs.iter().any(|x| matches!(x["conclusion"].as_str(), Some("failure" | "timed_out" | "cancelled" | "action_required"))) {
        return "failing".into();
    }
    if runs.iter().any(|x| x["status"] != "completed") {
        return "running".into();
    }
    "passing".into()
}

/// Best effort (the agent tasks API is a public preview): premium requests and the session page. Empty = GitHub shows none.
fn fetch_usage(e: &Env, mirror: &str, branch: &str) -> (String, String) {
    let mut list = Call::get(format!("/agents/repos/{mirror}/tasks"));
    list.version = TASKS_API_VERSION;
    let Some(r) = send(e, &list).ok().filter(|r| r.status == 200) else { return (String::new(), String::new()) };
    let v: Value = serde_json::from_str(&r.body).unwrap_or_default();
    let task = v["tasks"].as_array().cloned().unwrap_or_default().into_iter().find(|t| {
        t["artifacts"].as_array().is_some_and(|a| a.iter().any(|x| x["data"]["head_ref"].as_str() == Some(branch) || x["head_ref"].as_str() == Some(branch)))
    });
    let Some(task) = task else { return (String::new(), String::new()) };
    let session = task["html_url"].as_str().unwrap_or("").to_string();
    let Some(tid) = task["id"].as_str() else { return (String::new(), session) };
    let mut one = Call::get(format!("/agents/repos/{mirror}/tasks/{tid}"));
    one.version = TASKS_API_VERSION;
    let Some(r) = send(e, &one).ok().filter(|r| r.status == 200) else { return (String::new(), session) };
    let v: Value = serde_json::from_str(&r.body).unwrap_or_default();
    let (mut pr, mut credits) = (0.0f64, 0.0f64);
    for s in v["sessions"].as_array().cloned().unwrap_or_default() {
        let u = &s["usage"];
        match u["type"].as_str() {
            Some("premium_requests") => pr += u["amount"].as_f64().unwrap_or(0.0),
            Some("ai_credits") => credits += u["amount"].as_f64().unwrap_or(0.0),
            _ => {}
        }
    }
    let num = |x: f64| if x.fract() == 0.0 { format!("{}", x as i64) } else { format!("{x:.2}") };
    let usage = if pr > 0.0 { format!("{} premium request{}", num(pr), if pr == 1.0 { "" } else { "s" }) } else if credits > 0.0 { format!("{} AI credits", num(credits)) } else { String::new() };
    (usage, session)
}

/// Stop: a comment, Copilot unassigned, the issue and an open pull request closed. GitHub documents no cancel call, so this is what is available.
pub fn stop(e: &Env, id: &str) -> Result<String, String> {
    let t = find(e, id)?;
    match t.state {
        CloudState::Stopped => return Ok("That task was already stopped.".into()),
        CloudState::Done | CloudState::Failed => return Ok(format!("That task has already finished ({}).", t.state.word())),
        _ => {}
    }
    let (m, n) = (t.mirror.clone(), t.issue_number);
    let step = |c: Call| -> Result<(), String> {
        let r = send(e, &c)?;
        if (200..300).contains(&r.status) {
            Ok(())
        } else {
            Err(words(r.status, &m))
        }
    };
    step(Call::with("POST", format!("/repos/{m}/issues/{n}/comments"), json!({"body": "IYAKKI: the person asked to stop this task. Please stop work on it."})))?;
    step(Call::with("DELETE", format!("/repos/{m}/issues/{n}/assignees"), json!({"assignees": [COPILOT_LOGIN]})))?;
    step(Call::with("PATCH", format!("/repos/{m}/issues/{n}"), json!({"state": "closed", "state_reason": "not_planned"})))?;
    let mut said = format!("Asked Copilot to stop: issue #{n} on the mirror is unassigned and closed");
    if let Some(p) = t.pr.as_ref().filter(|p| p.state == "open") {
        step(Call::with("PATCH", format!("/repos/{m}/pulls/{}", p.number), json!({"state": "closed"})))?;
        said.push_str(&format!(", and pull request #{} is closed", p.number));
    }
    said.push_str(". GitHub documents no cancel call, so a session already running may take a moment to end.");
    let now = (e.now)();
    update(e, id, |t| {
        t.state = CloudState::Stopped;
        t.stop_asked = true;
        t.updated = now;
        t.note.clear();
    });
    Ok(said)
}

fn diff_path(e: &Env, id: &str) -> PathBuf {
    e.book.parent().unwrap_or(Path::new(".")).join("cloud-diffs").join(format!("{id}.patch"))
}

/// The pull request's diff; kept read-only beside the task book.
pub fn diff(e: &Env, id: &str) -> Result<String, String> {
    let t = find(e, id)?;
    let Some(p) = &t.pr else { return Err("That task has no pull request yet.".into()) };
    let mut c = Call::get(format!("/repos/{}/pulls/{}", t.mirror, p.number));
    c.accept = "application/vnd.github.v3.diff";
    c.max = 4 * 1024 * 1024;
    let r = send(e, &c)?;
    if r.status != 200 {
        return Err(words(r.status, &t.mirror));
    }
    let path = diff_path(e, id);
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|x| format!("The diff could not be kept: {x}"))?;
    }
    if path.exists() {
        let mut perm = std::fs::metadata(&path).map_err(|x| x.to_string())?.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perm.set_readonly(false);
        let _ = std::fs::set_permissions(&path, perm);
    }
    std::fs::write(&path, &r.body).map_err(|x| format!("The diff could not be kept: {x}"))?;
    let mut perm = std::fs::metadata(&path).map_err(|x| x.to_string())?.permissions();
    perm.set_readonly(true);
    let _ = std::fs::set_permissions(&path, perm);
    Ok(r.body)
}

fn git(repo: &Path, args: &[&str], env: &[(&str, &str)]) -> Result<String, String> {
    let o = std::process::Command::new("git")
        .args(args)
        .current_dir(repo)
        .env("GIT_TERMINAL_PROMPT", "0")
        .envs(env.iter().copied())
        .output()
        .map_err(|x| if x.kind() == std::io::ErrorKind::NotFound { "git is not installed on this system".to_string() } else { x.to_string() })?;
    if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&o.stderr).lines().find(|l| !l.trim().is_empty()).unwrap_or("git failed").trim().to_string())
    }
}

/// Apply the pull request's patch onto a new LOCAL branch `copilot/pr-N` of the repository at `repo`, built from HEAD in a private index: the person's
/// branch, index and working folder are not touched. Nothing is pushed.
pub fn apply(e: &Env, id: &str, repo: &Path) -> Result<String, String> {
    let t = find(e, id)?;
    let patch = diff(e, id)?;
    let num = t.pr.as_ref().map(|p| p.number).unwrap_or(0);
    git(repo, &["rev-parse", "--git-dir"], &[]).map_err(|_| format!("{} is not a git repository.", repo.display()))?;
    let head = git(repo, &["rev-parse", "HEAD"], &[]).map_err(|_| "The repository has no commit yet to build the branch on.".to_string())?;
    let branch = format!("copilot/pr-{num}");
    if git(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")], &[]).is_ok() {
        return Err(format!("The branch {branch} already exists here: rename or delete it first."));
    }
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!("iyakki-apply-{}-{}-{}", std::process::id(), (e.now)(), SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
    std::fs::create_dir_all(&dir).map_err(|x| x.to_string())?;
    let idx = dir.join("index");
    let pf = dir.join("pr.patch");
    std::fs::write(&pf, &patch).map_err(|x| x.to_string())?;
    let envs = [("GIT_INDEX_FILE", idx.to_str().unwrap_or("")), ("GIT_AUTHOR_NAME", "Copilot via IYAKKI"), ("GIT_AUTHOR_EMAIL", "noreply@iyakki.invalid"), ("GIT_COMMITTER_NAME", "IYAKKI"), ("GIT_COMMITTER_EMAIL", "noreply@iyakki.invalid")];
    let run = || -> Result<(), String> {
        git(repo, &["read-tree", "HEAD"], &envs)?;
        git(repo, &["apply", "--cached", pf.to_str().unwrap_or("")], &envs).map_err(|why| format!("The patch from Copilot does not fit your current branch ({why}). Nothing was changed."))?;
        let tree = git(repo, &["write-tree"], &envs)?;
        let msg = format!("Copilot, mirror pull request #{num}: {}", t.pr.as_ref().map(|p| p.title.as_str()).unwrap_or(""));
        let commit = git(repo, &["commit-tree", &tree, "-p", &head, "-m", &msg], &envs)?;
        git(repo, &["update-ref", &format!("refs/heads/{branch}"), &commit], &[])?;
        Ok(())
    };
    let r = run();
    let _ = std::fs::remove_dir_all(&dir);
    r?;
    let on = git(repo, &["rev-parse", "--abbrev-ref", "HEAD"], &[]).unwrap_or_default();
    Ok(format!("Applied mirror pull request #{num} onto the new local branch {branch} (built on {on}); nothing was pushed anywhere. Review it in the Git app."))
}

#[cfg(test)]
mod fake_github;
#[cfg(test)]
mod guard_tests;
#[cfg(test)]
mod tests;
