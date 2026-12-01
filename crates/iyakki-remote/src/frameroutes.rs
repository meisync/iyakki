//! The routes of mode 1 (F-SDK-1422, docs/development/REMOTE-CLIENT-MODES-PLAN.md section 3): `/frame/` is a small page of ours with an address bar
//! and one sandboxed frame; the frame loads `/frame/view?v=`, a document the core wrote from the page model (`iyakki_remoteframe`).
//!
//! * `/frame/`, `/frame/app.js`, `/frame/shell.css`, `/frame/style.css`: static, no sign-in needed to read them (nothing private in them).
//! * `/frame/open`, `/frame/close` (POST, JSON): the signed-in person's cookie, the CSRF value and this origin, as for every other change; the answer
//!   is for that person's own frames only. `/frame/status` (GET): the person's own list.
//! * `/frame/view`, `/frame/go`, `/frame/img` (GET): the frame's unguessable view token is the authority, because a sandboxed frame without
//!   scripts sends no cookie (`SameSite=Strict`). A link works once. Nothing here ever redirects the browser to another site.
//!
//! The document carries `iyakki_remoteframe::CSP_DOCUMENT` (no script of any kind, our own style sheet and pictures only, sandboxed even when opened
//! alone); the outer page carries `CSP_SHELL`. Both are checked in the tests.

use iyakki_remoteframe::{FrameError, RemoteFrame, CSP_DOCUMENT, CSP_SHELL};
use serde_json::json;

use crate::http::{Request, Response};

pub const SHELL_HTML: &str = "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>IYAKKI frame</title><link rel=\"stylesheet\" href=\"/frame/shell.css\"></head><body>\
<header><strong>IYAKKI frame</strong> <span>Experimental, off by default</span> <a href=\"/\">Screen picture</a></header>\
<form id=\"f\" autocomplete=\"off\"><input id=\"a\" name=\"address\" placeholder=\"Address, for example example.org\" spellcheck=\"false\" autocapitalize=\"none\" required><button id=\"go\" type=\"submit\">Open</button><button id=\"cl\" type=\"button\" disabled>Close</button></form>\
<div id=\"msg\" role=\"alert\"></div><ul id=\"list\"></ul>\
<iframe id=\"v\" sandbox=\"\" referrerpolicy=\"no-referrer\" title=\"The page\"></iframe>\
<script src=\"/frame/app.js\"></script></body></html>\n";

pub const SHELL_CSS: &str = "html,body{height:100%;margin:0}body{display:flex;flex-direction:column;font:16px/1.4 system-ui,sans-serif}header{padding:8px 12px;border-bottom:1px solid GrayText}header span{opacity:.7;margin:0 8px}\
form{display:flex;gap:8px;padding:8px 12px}input{flex:1;font:inherit;padding:6px 8px}button{font:inherit;padding:6px 12px}#msg{padding:0 12px;min-height:1.4em}#list{margin:0;padding:0 12px;list-style:none;display:flex;gap:8px;flex-wrap:wrap}\
#list button{max-width:16em;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}iframe{flex:1;border:0;border-top:1px solid GrayText;width:100%}";

pub const APP_JS: &str = r#""use strict";
const $ = (id) => document.getElementById(id);
let csrf = null, current = null;
function say(t) { $("msg").textContent = t || ""; }
async function api(path, body) {
  const r = await fetch(path, body === undefined ? {} : { method: "POST", headers: { "Content-Type": "application/json", "X-CSRF": csrf }, body: JSON.stringify(body) });
  const j = await r.json().catch(() => ({}));
  if (!r.ok) throw new Error(j.error || "Something went wrong");
  return j;
}
function show(o) {
  current = o.id; $("v").src = "/frame/view?v=" + encodeURIComponent(o.view);
  $("a").value = o.address; $("cl").disabled = false; document.title = o.title + " - IYAKKI frame";
  say((o.notes || []).join(" "));
}
async function refresh() {
  const j = await api("/frame/status"); const ul = $("list"); ul.textContent = "";
  for (const f of j.frames) { const li = document.createElement("li"), b = document.createElement("button"); b.type = "button"; b.textContent = f.host || "frame"; b.addEventListener("click", async () => { try { const o = await api("/frame/open", { frame: f.id }); show(o); } catch (e) { say(e.message); } }); li.appendChild(b); ul.appendChild(li); }
}
$("f").addEventListener("submit", async (ev) => {
  ev.preventDefault(); say("Loading..."); $("go").disabled = true;
  try { show(await api("/frame/open", { address: $("a").value })); } catch (e) { say(e.message); }
  $("go").disabled = false; refresh().catch(() => {});
});
$("cl").addEventListener("click", async () => {
  if (!current) return;
  try { await api("/frame/close", { id: current }); current = null; $("v").removeAttribute("src"); $("cl").disabled = true; say("Closed."); } catch (e) { say(e.message); }
  refresh().catch(() => {});
});
fetch("/api/session").then(async (r) => { if (!r.ok) { say("Sign in first: open the main page."); $("go").disabled = true; return; } csrf = (await r.json()).csrf; refresh().catch(() => {}); }).catch(() => say("Could not reach the server."));
"#;

fn status_of(e: &FrameError) -> u16 {
    match e.code {
        "frame_bad_address" => 400,
        "frame_private_host" | "frame_bad_token" => 403,
        "frame_too_many" | "frame_rate" => 429,
        "frame_unknown" => 404,
        "frame_busy" => 409,
        _ => 502,
    }
}

fn plain(r: Response, csp: &str) -> Response {
    r.header("Content-Security-Policy", csp).header("X-Content-Type-Options", "nosniff").header("Referrer-Policy", "no-referrer").header("Cache-Control", "no-store")
}

fn fail(e: &FrameError) -> Response {
    Response::json(status_of(e), &json!({ "error": e.message, "code": e.code }))
}

/// The page shown instead of a document when a link or a picture is refused (inside the frame, so it carries the document's policy).
fn failed_page(e: &FrameError) -> Response {
    let body = format!("<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Not shown</title><link rel=\"stylesheet\" href=\"/frame/style.css\"></head><body><p class=\"note\">{} ({})</p></body></html>", iyakki_remoteframe::write::esc(&e.message), e.code);
    plain(Response::new(status_of(e), "text/html; charset=utf-8", body), CSP_DOCUMENT).header("X-Frame-Options", "SAMEORIGIN")
}

/// Is this path one of ours?
pub fn owns(path: &str) -> bool {
    path == "/frame" || path.starts_with("/frame/")
}

/// The answer for a request under `/frame`. `person` is the signed-in person and the CSRF value of their session, if any; `same_origin` says the
/// request came from this page's own origin.
pub fn handle(req: &Request, person: Option<(&str, &str)>, same_origin: bool, frames: &RemoteFrame) -> Response {
    let get = req.method == "GET";
    let q = |k: &str| req.query.get(k).map(String::as_str).unwrap_or("");
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/frame" | "/frame/") => plain(Response::html(SHELL_HTML), CSP_SHELL),
        ("GET", "/frame/app.js") => plain(Response::new(200, "text/javascript; charset=utf-8", APP_JS), CSP_SHELL),
        ("GET", "/frame/shell.css") => plain(Response::new(200, "text/css; charset=utf-8", SHELL_CSS), CSP_SHELL),
        ("GET", "/frame/style.css") => plain(Response::new(200, "text/css; charset=utf-8", iyakki_remoteframe::write::STYLE), CSP_DOCUMENT).header("X-Frame-Options", "SAMEORIGIN"),
        ("GET", "/frame/status") => match person {
            Some((who, _)) => Response::json(200, &serde_json::to_value(frames.status(who)).unwrap_or_default()),
            None => Response::error(401, "not signed in"),
        },
        ("GET", "/frame/view") => match frames.view(q("v")) {
            Ok(html) => plain(Response::html(&html), CSP_DOCUMENT).header("X-Frame-Options", "SAMEORIGIN"),
            Err(e) => failed_page(&e),
        },
        ("GET", "/frame/go") => match frames.go(q("v"), q("t")) {
            Ok(()) => plain(Response::new(303, "text/plain", ""), CSP_DOCUMENT).header("Location", &format!("/frame/view?v={}", q("v").chars().filter(char::is_ascii_alphanumeric).collect::<String>())),
            Err(e) => failed_page(&e),
        },
        ("GET", "/frame/img") => match frames.image(q("v"), q("t")) {
            Ok((kind, bytes)) => plain(Response::new(200, kind, bytes), "default-src 'none'; sandbox").header("Cross-Origin-Resource-Policy", "same-origin"),
            Err(e) => plain(Response::error(status_of(&e), &e.message), "default-src 'none'; sandbox"),
        },
        ("POST", "/frame/open" | "/frame/close") => {
            let Some((who, csrf)) = person else { return Response::error(401, "not signed in") };
            if !same_origin || !req.header("x-csrf").is_some_and(|c| crate::session::same(c, csrf)) {
                return Response::error(403, "not allowed from here");
            }
            let Ok(v) = serde_json::from_slice::<serde_json::Value>(&req.body) else { return Response::error(400, "bad request") };
            if req.path == "/frame/close" {
                let Some(id) = v.get("id").and_then(|x| x.as_str()) else { return Response::error(400, "send {\"id\": \"...\"}") };
                return match frames.close(who, id) {
                    Ok(()) => Response::json(200, &json!({ "ok": true })),
                    Err(e) => fail(&e),
                };
            }
            // an address opens a new frame; a frame id shows an existing one of this person again
            let opened = match (v.get("address").and_then(|x| x.as_str()), v.get("frame").and_then(|x| x.as_str())) {
                (Some(a), _) => frames.open(who, a),
                (None, Some(id)) => frames.reopen(who, id),
                _ => return Response::error(400, "send {\"address\": \"...\"}"),
            };
            match opened {
                Ok(o) => Response::json(200, &json!({ "id": o.id, "view": o.view, "title": o.page.title, "address": o.page.address, "notes": o.page.notes })),
                Err(e) => fail(&e),
            }
        }
        _ if get => Response::error(404, "not found"),
        _ => Response::error(405, "method not allowed"),
    }
}
