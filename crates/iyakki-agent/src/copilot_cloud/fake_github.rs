//! A fake GitHub for the Copilot cloud route (F-SDK-5950): a real HTTP server on a local port, in this process, that answers the few endpoints the
//! route uses. A scripted "Copilot" starts work on the first timeline poll, opens a pull request after `pr_after` polls and finishes after
//! `finish_after`. Tests only; nothing here talks to the real GitHub.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

pub const MIRROR: &str = "meisync/iyakki-agent-mirror";
pub const TOKEN: &str = "ghp_FAKEFAKEFAKEFAKEFAKEFAKEFAKEFAKE1234";

#[derive(Default)]
pub struct St {
    /// (number, title, body, assignees, closed)
    pub issues: Vec<(u64, String, String, Vec<String>, bool)>,
    pub comments: Vec<(u64, String)>,
    pub agent_assignment: Vec<serde_json::Value>,
    pub polls: u32,
    pub pr_after: u32,
    pub finish_after: u32,
    pub fail_after: Option<u32>,
    pub pr_closed: bool,
    pub copilot_enabled: bool,
    pub ci: &'static str,
    /// A path part and the status every request to it answers (401, 403, 404, 500 ...).
    pub force: Vec<(String, u16)>,
    pub rate_remaining: u32,
    pub usage: Option<(&'static str, f64)>,
    pub log: Vec<String>,
    pub bodies: Vec<String>,
    pub conditional_hits: u32,
    pub tokens_seen: Vec<String>,
}

pub struct FakeGh {
    pub base: String,
    pub st: Arc<Mutex<St>>,
}

pub const PR_NUMBER: u64 = 7;
pub const DIFF: &str = "diff --git a/src/new.txt b/src/new.txt\nnew file mode 100644\n--- /dev/null\n+++ b/src/new.txt\n@@ -0,0 +1 @@\n+from copilot\n";

impl FakeGh {
    pub fn start() -> FakeGh {
        let st = Arc::new(Mutex::new(St { pr_after: 2, finish_after: 3, copilot_enabled: true, ci: "success", rate_remaining: 4000, ..Default::default() }));
        let l = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = l.local_addr().expect("addr").port();
        let s2 = st.clone();
        std::thread::spawn(move || {
            for c in l.incoming().flatten() {
                let s3 = s2.clone();
                std::thread::spawn(move || handle(c, s3));
            }
        });
        FakeGh { base: format!("http://127.0.0.1:{port}"), st }
    }
    pub fn lines(&self) -> Vec<String> {
        self.st.lock().unwrap_or_else(|e| e.into_inner()).log.clone()
    }
    pub fn with<R>(&self, f: impl FnOnce(&mut St) -> R) -> R {
        f(&mut self.st.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

fn read_request(c: &mut std::net::TcpStream) -> Option<(String, String, Vec<(String, String)>, String)> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let head_end = loop {
        let n = c.read(&mut tmp).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut lines = head.lines();
    let first = lines.next()?.to_string();
    let headers: Vec<(String, String)> = lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string())).collect();
    let len: usize = headers.iter().find(|(k, _)| k == "content-length").and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
    let mut body = buf[head_end + 4..].to_vec();
    while body.len() < len {
        let n = c.read(&mut tmp).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
    }
    let mut p = first.split(' ');
    let method = p.next()?.to_string();
    let path = p.next()?.to_string();
    Some((method, path, headers, String::from_utf8_lossy(&body).to_string()))
}

fn reply(c: &mut std::net::TcpStream, status: u16, remaining: u32, etag: Option<&str>, ctype: &str, body: &str) {
    let reason = match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        304 => "Not Modified",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        422 => "Unprocessable",
        _ => "Error",
    };
    let mut h = format!("HTTP/1.1 {status} {reason}\r\nContent-Type: {ctype}\r\nX-RateLimit-Remaining: {remaining}\r\nX-RateLimit-Reset: 4102444800\r\nConnection: close\r\n");
    if let Some(e) = etag {
        h.push_str(&format!("ETag: {e}\r\n"));
    }
    h.push_str(&format!("Content-Length: {}\r\n\r\n{body}", if status == 304 { 0 } else { body.len() }));
    let _ = c.write_all(h.as_bytes());
}

fn handle(mut c: std::net::TcpStream, st: Arc<Mutex<St>>) {
    let Some((method, full, headers, body)) = read_request(&mut c) else { return };
    let path = full.split('?').next().unwrap_or("").to_string();
    let hv = |k: &str| headers.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default();
    let mut s = st.lock().unwrap_or_else(|e| e.into_inner());
    s.log.push(format!("{method} {full}"));
    if !body.is_empty() {
        s.bodies.push(body.clone());
    }
    let auth = hv("authorization");
    s.tokens_seen.push(auth.clone());
    let rem = s.rate_remaining;
    if auth != format!("Bearer {TOKEN}") {
        return reply(&mut c, 401, rem, None, "application/json", r#"{"message":"Bad credentials"}"#);
    }
    if rem == 0 {
        return reply(&mut c, 403, 0, None, "application/json", r#"{"message":"API rate limit exceeded"}"#);
    }
    let forced = s.force.iter().find(|(p, _)| path.contains(p.as_str())).map(|(_, c)| *c);
    if let Some(code) = forced {
        return reply(&mut c, code, rem, None, "application/json", r#"{"message":"forced"}"#);
    }
    let base = format!("/repos/{MIRROR}");
    let j = |v: serde_json::Value| v.to_string();
    let issue_of = |p: &str| p.strip_prefix(&format!("{base}/issues/")).and_then(|r| r.split('/').next()).and_then(|n| n.parse::<u64>().ok());
    match (method.as_str(), path.as_str()) {
        ("GET", "/user") => reply(&mut c, 200, rem, None, "application/json", &j(serde_json::json!({"login":"octo"}))),
        ("POST", p) if p == format!("{base}/issues") => {
            let v: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
            let n = s.issues.len() as u64 + 1;
            let want_copilot = v["assignees"].as_array().is_some_and(|a| a.iter().any(|x| x == "copilot-swe-agent[bot]"));
            let assignees: Vec<String> = if want_copilot && s.copilot_enabled { vec!["copilot-swe-agent[bot]".into()] } else { vec![] };
            s.agent_assignment.push(v["agent_assignment"].clone());
            s.issues.push((n, v["title"].as_str().unwrap_or("").into(), v["body"].as_str().unwrap_or("").into(), assignees.clone(), false));
            let a: Vec<_> = assignees.iter().map(|l| serde_json::json!({"login": l})).collect();
            reply(&mut c, 201, rem, None, "application/json", &j(serde_json::json!({"number": n, "html_url": format!("https://github.com/{MIRROR}/issues/{n}"), "state":"open", "assignees": a})))
        }
        ("GET", p) if p.ends_with("/timeline") && issue_of(p).is_some() => {
            s.polls += 1;
            let polls = s.polls;
            let n = issue_of(p).unwrap_or(0);
            let closed = s.issues.iter().any(|i| i.0 == n && i.4);
            // the "version" of the timeline: it changes when something new happens
            let version = (polls.min(1), polls >= s.pr_after, polls >= s.finish_after, s.fail_after.is_some_and(|f| polls >= f), closed);
            let etag = format!("\"v{:?}\"", version);
            if hv("if-none-match") == etag {
                s.conditional_hits += 1;
                return reply(&mut c, 304, rem, Some(&etag), "application/json", "");
            }
            let mut ev = vec![serde_json::json!({"event":"assigned","assignee":{"login":"copilot-swe-agent[bot]"}})];
            if polls >= 1 {
                ev.push(serde_json::json!({"event":"copilot_work_started"}));
            }
            if polls >= s.pr_after {
                ev.push(serde_json::json!({"event":"cross-referenced","source":{"issue":{"number":PR_NUMBER,"pull_request":{"url":"x"}}}}));
            }
            if s.fail_after.is_some_and(|f| polls >= f) {
                ev.push(serde_json::json!({"event":"copilot_work_finished_failure"}));
            } else if polls >= s.finish_after {
                ev.push(serde_json::json!({"event":"copilot_work_finished"}));
            }
            if closed {
                ev.push(serde_json::json!({"event":"closed"}));
            }
            reply(&mut c, 200, rem, Some(&etag), "application/json", &j(serde_json::Value::Array(ev)))
        }
        ("POST", p) if p.ends_with("/comments") && issue_of(p).is_some() => {
            let v: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
            s.comments.push((issue_of(p).unwrap_or(0), v["body"].as_str().unwrap_or("").into()));
            reply(&mut c, 201, rem, None, "application/json", "{}")
        }
        ("DELETE", p) if p.ends_with("/assignees") && issue_of(p).is_some() => {
            let n = issue_of(p).unwrap_or(0);
            for i in s.issues.iter_mut().filter(|i| i.0 == n) {
                i.3.clear();
            }
            reply(&mut c, 200, rem, None, "application/json", "{}")
        }
        ("PATCH", p) if issue_of(p).is_some() && !p.contains("/pulls/") => {
            let n = issue_of(p).unwrap_or(0);
            let v: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
            if v["state"] == "closed" {
                for i in s.issues.iter_mut().filter(|i| i.0 == n) {
                    i.4 = true;
                }
            }
            reply(&mut c, 200, rem, None, "application/json", "{}")
        }
        ("PATCH", p) if p == format!("{base}/pulls/{PR_NUMBER}") => {
            s.pr_closed = true;
            reply(&mut c, 200, rem, None, "application/json", "{}")
        }
        ("GET", p) if p == format!("{base}/pulls/{PR_NUMBER}") => {
            if hv("accept").contains("diff") {
                return reply(&mut c, 200, rem, None, "text/plain", DIFF);
            }
            let state = if s.pr_closed { "closed" } else { "open" };
            reply(&mut c, 200, rem, None, "application/json", &j(serde_json::json!({"number":PR_NUMBER,"title":"Copilot: do the row","state":state,"merged":false,"draft":s.polls < s.finish_after,"additions":12,"deletions":3,"html_url":format!("https://github.com/{MIRROR}/pull/{PR_NUMBER}"),"head":{"ref":"copilot/fix-1","sha":"abc123"}})))
        }
        ("GET", p) if p == format!("{base}/commits/abc123/check-runs") => {
            let runs = match s.ci {
                "none" => vec![],
                "success" => vec![serde_json::json!({"status":"completed","conclusion":"success"})],
                "failure" => vec![serde_json::json!({"status":"completed","conclusion":"failure"})],
                _ => vec![serde_json::json!({"status":"in_progress","conclusion":null})],
            };
            reply(&mut c, 200, rem, None, "application/json", &j(serde_json::json!({"check_runs": runs})))
        }
        ("GET", p) if p == format!("/agents/repos/{MIRROR}/tasks") => {
            reply(&mut c, 200, rem, None, "application/json", &j(serde_json::json!({"tasks":[{"id":"t1","state":"completed","html_url":"https://github.com/copilot/tasks/t1","artifacts":[{"type":"branch","data":{"head_ref":"copilot/fix-1"}}]}]})))
        }
        ("GET", p) if p == format!("/agents/repos/{MIRROR}/tasks/t1") => {
            let usage = match s.usage {
                Some((k, a)) => serde_json::json!({"type": k, "amount": a}),
                None => serde_json::Value::Null,
            };
            reply(&mut c, 200, rem, None, "application/json", &j(serde_json::json!({"id":"t1","state":"completed","sessions":[{"id":"s1","usage": usage}]})))
        }
        _ => reply(&mut c, 404, rem, None, "application/json", r#"{"message":"Not Found"}"#),
    }
}
