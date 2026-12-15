//! The routes added for diagnosis: `kube` (scope kube), `state`, `inbox` and `diag` (scope debug), and `click` (scope input). The scope
//! is checked by [`super::api::handle`] before any of these run; each one logs what it did (verb and kind, counts, never contents).

use serde_json::{json, Value};

use super::api::{Ctx, Out};
use super::diag;
use super::input::{self, InputEv};
use super::kube;
use super::scopes::{self, Scope};
use super::state;

/// How long a route waits for the shell to draw a frame.
pub const SCREEN_WAIT_MS: u64 = 2500;
/// Titles of the inbox in one answer, and the longest title and body.
pub const MAX_INBOX: usize = 100;
pub const MAX_TITLE: usize = 120;
pub const MAX_BODY: usize = 300;

pub fn route(cx: &Ctx, action: &str, path: &str, q: &dyn Fn(&str) -> String, body: &[u8]) -> Out {
    match path {
        "/v1/dev/kube" => kube_route(cx, action, body),
        "/v1/dev/state" => state_route(cx, action),
        "/v1/dev/click" => click_route(cx, action, body),
        "/v1/dev/inbox" => inbox_route(cx, action, q("bodies") == "1"),
        "/v1/dev/diag" => diag_route(cx, action),
        "/v1/dev/doctor" => doctor_route(cx, action, q("detail") == "1", q("all") == "1"),
        "/v1/dev/flows/assist" => flows_assist_route(cx, action, &q("flow")),
        _ => Out::err(404, "not found"),
    }
}

fn kube_route(cx: &Ctx, action: &str, body: &[u8]) -> Out {
    let Ok(v) = serde_json::from_slice::<Value>(body) else { return Out::err(400, "bad request") };
    let args: Vec<String> = v["args"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
    let plan = match kube::plan(&args) {
        Ok(p) => p,
        Err(e) => {
            // the verb is all the log keeps of a refused command
            let verb: String = args.first().map(|v| v.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(20).collect()).unwrap_or_default();
            cx.log(action, &format!("refused {verb}: {}", e.chars().take(120).collect::<String>()), false);
            return Out::err(403, &e);
        }
    };
    let Some(k) = cx.kube else { return Out::err(503, "the cluster is not available here") };
    match kube::run(k, &plan) {
        Ok(v) => {
            cx.did(action, &plan.audit());
            Out::json(200, &v)
        }
        Err(e) => {
            cx.log(action, &format!("{}: {e}", plan.audit()), false);
            Out::err(502, &e)
        }
    }
}

fn screen(cx: &Ctx) -> Result<state::Snapshot, String> {
    state::fetch(cx.dm.data_dir(), SCREEN_WAIT_MS)
}

/// F-DEV-28: the switch a press at this place would toggle (the topmost control there says it is a switch). `None` when there is none, when
/// no screen is being drawn, or when the UI program does not say what its controls are.
pub(super) fn switch_at(cx: &Ctx, x: i32, y: i32) -> Option<String> {
    if !state::alive(cx.dm.data_dir()) {
        return None;
    }
    let snap = screen(cx).ok()?;
    let top = snap.widgets.iter().rev().find(|w| w.w > 0 && w.h > 0 && x >= w.x && x < w.x + w.w && y >= w.y && y < w.y + w.h)?;
    (top.role == "switch").then(|| top.name.clone())
}

fn state_route(cx: &Ctx, action: &str) -> Out {
    match screen(cx) {
        Ok(s) => {
            cx.log(action, &format!("{}: {} lines, {} buttons{}", s.app, s.lines.len(), s.buttons.len(), if s.text_hidden { ", text hidden" } else { "" }), true);
            Out::json(200, &s.json())
        }
        Err(e) => {
            cx.log(action, &e, false);
            Out::err(503, &e)
        }
    }
}

fn click_route(cx: &Ctx, action: &str, body: &[u8]) -> Out {
    let Ok(v) = serde_json::from_slice::<Value>(body) else { return Out::err(400, "bad request") };
    let label = v["label"].as_str().unwrap_or("");
    if label.trim().is_empty() || label.len() > 200 {
        return Out::err(422, "label: the name of a button (see `iyakki dev state`)");
    }
    if input::approval_card(cx.dm.data_dir()) {
        return cx.refuse(action, input::APPROVAL_SENTENCE);
    }
    if input::secret_focus(cx.dm.data_dir()) && !(cx.key.has(Scope::InputPassword) && scopes::check(cx.key, cx.policy, Scope::InputPassword).is_ok()) {
        return cx.refuse(action, "a password field has focus on the device: input is refused unless the computer holds the input:password scope");
    }
    let snap = match screen(cx) {
        Ok(s) => s,
        Err(e) => {
            cx.log(action, &e, false);
            return Out::err(503, &e);
        }
    };
    match snap.target(label) {
        Ok((x, y, name)) => match input::push_from(cx.dm.data_dir(), &cx.key.name, &[InputEv::Tap(x, y)]) {
            Ok(_) => {
                cx.did(action, &format!("click {:?} at {x},{y} in {}", name.chars().take(60).collect::<String>(), snap.app));
                Out::json(200, &json!({ "clicked": name, "x": x, "y": y, "app": snap.app }))
            }
            Err(e) => {
                cx.log(action, &e, false);
                Out::err(429, &e)
            }
        },
        Err(e) => {
            cx.log(action, &format!("refused: {}", e.chars().take(150).collect::<String>()), false);
            Out::err(if e.contains("secret") { 403 } else { 404 }, &e)
        }
    }
}

/// The inbox as numbers and titles: counts by kind and by source, then the newest titles. Bodies only when asked for (and allowed).
pub fn inbox_report(items: &[crate::inbox::Notification], bodies: bool) -> Value {
    let mut by_kind: Vec<(String, usize)> = Vec::new();
    let mut by_source: Vec<(String, usize)> = Vec::new();
    let bump = |v: &mut Vec<(String, usize)>, k: String| match v.iter_mut().find(|(n, _)| *n == k) {
        Some(e) => e.1 += 1,
        None => v.push((k, 1)),
    };
    for n in items {
        bump(&mut by_kind, n.kind.name().to_string());
        bump(&mut by_source, if n.source.is_empty() { "(none)".to_string() } else { n.source.chars().take(40).collect() });
    }
    by_source.sort_by(|a, b| b.1.cmp(&a.1));
    by_source.truncate(20);
    let clip = |s: &str, n: usize| -> String { super::debug::scrub(&s.chars().map(|c| if c.is_control() { ' ' } else { c }).take(n).collect::<String>()) };
    let list: Vec<Value> = items
        .iter()
        .take(MAX_INBOX)
        .map(|n| {
            let mut o = json!({ "id": n.id, "time": n.time, "kind": n.kind.name(), "source": n.source.chars().take(40).collect::<String>(), "read": n.read, "flagged": n.flagged, "needs_person": !n.read && n.needs_attention(), "title": clip(&n.title, MAX_TITLE) });
            if bodies {
                o["body"] = json!(clip(&n.body, MAX_BODY));
            }
            o
        })
        .collect();
    json!({
        "total": items.len(), "unread": items.iter().filter(|n| !n.read).count(),
        // the same rule as the bell's number (Notification::needs_attention), so a reader never re-derives it from kinds and sources
        "needs_person": items.iter().filter(|n| !n.read && n.needs_attention()).count(),
        "by_kind": by_kind.iter().map(|(k, n)| json!({ "kind": k, "count": n })).collect::<Vec<_>>(),
        "by_source": by_source.iter().map(|(k, n)| json!({ "source": k, "count": n })).collect::<Vec<_>>(),
        "items": list, "bodies": bodies, "shown": items.len().min(MAX_INBOX),
    })
}

fn inbox_route(cx: &Ctx, action: &str, bodies: bool) -> Out {
    // message bodies are the person's: they need the scope that also reads the data folder (administrators only)
    if bodies {
        if let Err(e) = scopes::check(cx.key, cx.policy, Scope::FilesSystem) {
            return cx.refuse(action, &format!("--bodies needs the files:system scope as well: {e}"));
        }
    }
    let Some(svc) = cx.svc else { return Out::err(503, "the inbox is not available here") };
    let items = svc.inbox.list(&cx.key.account);
    let mut v = inbox_report(&items, bodies);
    // the bell's own count (snoozed notes and muted sources left out), not a re-count from the list
    v["needs_person"] = json!(svc.inbox.counts(&cx.key.account, crate::clock::now_unix()).attention);
    cx.log(action, &format!("{} notifications{}", items.len(), if bodies { ", with bodies" } else { "" }), true);
    Out::json(200, &v)
}

/// The DOCTOR report of this device (F-DOCTOR-03), administrator accounts only, read-only: the same findings as the DOCTOR tile and
/// `iyakki doctor`, and with the running system's own state (dev cluster, vault of the paired account, VPN light) when the device's
/// services are here. The answer is text plus whether anything needs attention (`code` 1) and whether the live reads were included.
fn doctor_route(cx: &Ctx, action: &str, detail: bool, all: bool) -> Out {
    use crate::doctor_gather as dg;
    if !cx.policy.manage_settings {
        return cx.refuse(action, "the DOCTOR report is for administrator accounts");
    }
    let tail: Vec<String> = (cx.audit_tail)(dg::AUDIT_LOOKBACK);
    let n = tail.len();
    // the audit tail comes oldest first; `recent(n)` of the real log is the newest n in the same order
    let audit_recent: dg::AuditRecent = std::sync::Arc::new(move |k| tail[n.saturating_sub(k)..].to_vec());
    let slow: dg::SlowProbe = std::sync::Arc::new(dg::slow_probe);
    let (text, code, live) = match cx.svc {
        Some(svc) => {
            let (t, c) = if all { dg::live_report_all(svc, &cx.key.account, audit_recent, &slow) } else { dg::live_report(svc, &cx.key.account, detail, audit_recent, &slow) };
            (t, c, true)
        }
        None => {
            let dir = cx.dm.data_dir();
            match crate::settings::SettingsStore::open(&dir.join("settings.json")) {
                Ok(s) => {
                    let s = std::sync::Mutex::new(s);
                    let g = dg::Gather { dir, user: "", settings: &s, live: None };
                    let (t, c) = if all { dg::cli_report_all(&g, audit_recent, &slow) } else { dg::cli_report(&g, audit_recent, detail, &slow) };
                    (t, c, false)
                }
                Err(e) => return cx.refuse(action, &format!("the settings could not be read: {e}")),
            }
        }
    };
    cx.log(action, if live { "live report" } else { "report without live state" }, true);
    Out::json(200, &json!({ "text": text, "code": code, "live": live }))
}

fn diag_route(cx: &Ctx, action: &str) -> Out {
    // the screen is optional: a device with nobody signed in still gives the rest
    let snap = state::fetch(cx.dm.data_dir(), 800).ok();
    let text = diag::bundle(&diag::Input { paths: cx.paths, hostname: cx.hostname, data_dir: cx.dm.data_dir(), firewall_file: &cx.firewall_file, audit_tail: cx.audit_tail, kube: if scopes::check(cx.key, cx.policy, Scope::Kube).is_ok() { cx.kube } else { None }, screen: snap.as_ref(), admin: cx.policy.manage_settings });
    cx.log(action, &format!("{} bytes", text.len()), true);
    Out::json(200, &json!({ "text": text }))
}

/// What the flow-fixing agent did, for every flow of the account or one (`flow`: an id or a name): the account switches, and per flow the
/// readout of `iyakki_flow::assist_activity` (suggestions waiting, the watched version, today's counters, the newest Activity lines).
/// Reads only; no input value or secret is in the data it reads.
pub fn flows_assist_report(dir: &std::path::Path, filter: &str, now_ms: i64) -> Value {
    use std::sync::Arc;
    let book = iyakki_flow::assist_store::AssistStore::from_fn(dir, move || now_ms);
    let store = iyakki_flow::store::FlowStore::new(dir, Arc::new(move || now_ms));
    let g = book.global();
    let flows: Vec<Value> = store
        .summaries()
        .into_iter()
        .filter(|f| filter.is_empty() || f.id == filter || f.name.eq_ignore_ascii_case(filter))
        .map(|f| {
            let mode = store.get_draft(&f.id).map_or("off".to_string(), |d| format!("{:?}", d.defaults.assist.mode).to_ascii_lowercase());
            let mut r = iyakki_flow::assist_activity::readout(&book, &f.id, now_ms, 10);
            r["name"] = json!(f.name);
            r["mode"] = json!(mode);
            r
        })
        .collect();
    json!({
        "enabled": g.enabled, "max_publish_per_day": g.max_publish_per_day, "publishes_today": book.publishes_today_all(),
        "matrix": g.matrix, "profile": g.profile.summary(), "flows": flows,
    })
}

fn flows_assist_route(cx: &Ctx, action: &str, filter: &str) -> Out {
    let home = cx.home.clone().unwrap_or_else(|| crate::scope::home_root(&cx.key.account, cx.dm.data_dir()));
    let dir = home.join("Flows");
    if !dir.is_dir() {
        return Out::err(404, "this account has no Flows folder yet");
    }
    let v = flows_assist_report(&dir, filter.trim(), crate::clock::now_unix() * 1000);
    cx.log(action, &format!("{} flow(s)", v["flows"].as_array().map_or(0, Vec::len)), true);
    Out::json(200, &v)
}
