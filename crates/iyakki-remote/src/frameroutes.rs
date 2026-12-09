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
<div id=\"msg\" role=\"alert\"></div><ul id=\"list\"></ul><div id=\"forms\"></div>\
<iframe id=\"v\" sandbox=\"\" referrerpolicy=\"no-referrer\" title=\"The page\"></iframe>\
<script src=\"/frame/app.js\"></script></body></html>\n";

pub const SHELL_CSS: &str = "html,body{height:100%;margin:0}body{display:flex;flex-direction:column;font:16px/1.4 system-ui,sans-serif}header{padding:8px 12px;border-bottom:1px solid GrayText}header span{opacity:.7;margin:0 8px}\
form{display:flex;gap:8px;padding:8px 12px}input{flex:1;font:inherit;padding:6px 8px}button{font:inherit;padding:6px 12px}#msg{padding:0 12px;min-height:1.4em}#list{margin:0;padding:0 12px;list-style:none;display:flex;gap:8px;flex-wrap:wrap}\
#list button{max-width:16em;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}#forms{padding:0 12px}.ff{flex-wrap:wrap;align-items:center;padding:4px 0}iframe{flex:1;border:0;border-top:1px solid GrayText;width:100%}";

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
function el(tag, text, cls) { const e = document.createElement(tag); if (text !== undefined) e.textContent = text; if (cls) e.className = cls; return e; }
async function showForms() {
  const box = $("forms"); box.textContent = "";
  if (!current) return;
  let j; try { j = await api("/frame/forms?id=" + encodeURIComponent(current)); } catch (e) { return; }
  j.forms.forEach((f, n) => {
    const form = el("form", undefined, "ff"); form.autocomplete = "off";
    form.appendChild(el("strong", "Form " + (n + 1) + " (" + f.method + " to " + f.action_host + ")"));
    const inputs = {};
    for (const fld of f.fields) {
      const lab = el("label", fld.name + " "); let inp;
      if (fld.kind === "select") { inp = el("select"); for (const o of fld.options) { const op = el("option", o); op.value = o; inp.appendChild(op); } }
      else if (fld.kind === "textarea") { inp = el("textarea"); inp.value = fld.value || ""; }
      else if (fld.kind === "checkbox" || fld.kind === "radio") { inp = el("input"); inp.type = "checkbox"; }
      else { inp = el("input"); inp.type = fld.kind === "password" ? "password" : "text"; inp.value = fld.value || ""; inp.autocomplete = "off"; }
      lab.appendChild(inp); form.appendChild(lab); inputs[fld.name] = [fld, inp];
    }
    const paths = {};
    for (const name of (f.file_fields || [])) { const lab = el("label", name + " (a file in your home folder, like Documents/cv.pdf) "); const inp = el("input"); inp.type = "text"; inp.autocomplete = "off"; lab.appendChild(inp); form.appendChild(lab); paths[name] = inp; }
    const go = el("button", "Send..."); go.type = "submit"; form.appendChild(go);
    form.addEventListener("submit", async (ev) => {
      ev.preventDefault();
      const values = {};
      for (const k in inputs) { const [fld, inp] = inputs[k]; if (fld.kind === "checkbox" || fld.kind === "radio") { if (inp.checked) values[k] = fld.value || "on"; } else values[k] = inp.value; }
      try {
        const files = {}; for (const k in paths) files[k] = paths[k].value;
        const c = (await api("/frame/submit", { id: current, form: f.id, values, files })).card;
        const q = "Send " + c.fields.join(", ") + " to " + c.host + (c.host !== c.page_host ? " (not " + c.page_host + ")" : "") + " by " + c.method + (c.login ? ", a sign-in" : "") + "?";
        const ok = window.confirm(q);
        for (const k in inputs) if (inputs[k][1].type === "password") inputs[k][1].value = "";
        const r = await api("/frame/submit", { id: current, card: c.card, ok });
        if (!r.sent) { say(r.message); return; }
        const o = await api("/frame/open", { frame: current }); show(o);
      } catch (e) { say(e.message); }
    });
    box.appendChild(form);
  });
}
async function askDownload() {
  if (!current) return;
  let j; try { j = await api("/frame/download?id=" + encodeURIComponent(current)); } catch (e) { return; }
  const c = j.download; if (!c) return;
  const size = c.bytes >= 1048576 ? (c.bytes / 1048576).toFixed(1) + " MB" : c.bytes >= 1024 ? Math.round(c.bytes / 1024) + " KB" : c.bytes + " bytes";
  const ok = window.confirm("Save " + c.file_name + " (" + size + ", " + c.content_type + ") from " + c.host + " into your Downloads folder? The file is not opened.");
  try {
    const r = await api("/frame/download", { id: current, card: c.card, ok });
    say(r.saved ? "Saved " + r.path + " (" + r.bytes + " bytes)." : r.message);
  } catch (e) { say(e.message); }
}
$("v").addEventListener("load", () => { askDownload(); });
function show(o) {
  current = o.id; $("v").src = "/frame/view?v=" + encodeURIComponent(o.view);
  $("a").value = o.address; $("cl").disabled = false; document.title = o.title + " - IYAKKI frame";
  say((o.notes || []).join(" ")); showForms();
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
        "frame_bad_address" | "frame_bad_form" => 400,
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
        ("GET", "/frame/forms") => match person {
            Some((who, _)) => match frames.forms(who, q("id")) {
                Ok(list) => plain(Response::json(200, &json!({ "forms": list })), CSP_SHELL),
                Err(e) => fail(&e),
            },
            None => Response::error(401, "not signed in"),
        },
        ("GET", "/frame/download") => match person {
            Some((who, _)) => match frames.download_card(who, q("id")) {
                Ok(card) => plain(Response::json(200, &json!({ "download": card })), CSP_SHELL),
                Err(e) if e.code == "frame_bad_token" => plain(Response::json(200, &json!({ "download": null })), CSP_SHELL),
                Err(e) => fail(&e),
            },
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
        ("POST", "/frame/open" | "/frame/close" | "/frame/submit" | "/frame/download") => {
            let Some((who, csrf)) = person else { return Response::error(401, "not signed in") };
            if !same_origin || !req.header("x-csrf").is_some_and(|c| crate::session::same(c, csrf)) {
                return Response::error(403, "not allowed from here");
            }
            let Ok(v) = serde_json::from_slice::<serde_json::Value>(&req.body) else { return Response::error(400, "bad request") };
            if req.path == "/frame/submit" {
                return submit(who, &v, frames);
            }
            if req.path == "/frame/download" {
                return download(who, &v, frames);
            }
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

/// `{"id", "form", "values": {name: text}}` asks (a card, nothing sent); `{"id", "card", "ok": true|false}` answers the card. The values are never
/// echoed, logged or audited.
fn submit(who: &str, v: &serde_json::Value, frames: &RemoteFrame) -> Response {
    let Some(id) = v.get("id").and_then(|x| x.as_str()) else { return Response::error(400, "send {\"id\": \"...\"}") };
    if let Some(card) = v.get("card").and_then(|x| x.as_str()) {
        let ok = v.get("ok").and_then(|x| x.as_bool()).unwrap_or(false);
        return match frames.submit(who, id, card, ok) {
            Ok(page) => plain(Response::json(200, &json!({ "sent": true, "title": page.title, "address": page.address, "notes": page.notes })), CSP_SHELL),
            Err(e) if e.code == "frame_declined" => Response::json(200, &json!({ "sent": false, "message": e.message })),
            Err(e) => fail(&e),
        };
    }
    let Some(form) = v.get("form").and_then(|x| x.as_str()) else { return Response::error(400, "send {\"form\": \"...\"} or {\"card\": \"...\", \"ok\": true}") };
    let mut values = Vec::new();
    if let Some(m) = v.get("values").and_then(|x| x.as_object()) {
        for (k, x) in m {
            let Some(t) = x.as_str() else { return Response::error(400, "every value is text") };
            values.push((k.clone(), t.to_string()));
        }
    }
    // F-SDK-1751: `files` is {field: path in the person's own home}; the core reads each through its home folder rules
    let mut paths = Vec::new();
    if let Some(m) = v.get("files").and_then(|x| x.as_object()) {
        for (k, x) in m {
            let Some(t) = x.as_str() else { return Response::error(400, "every file is a path in your home folder") };
            paths.push((k.clone(), t.to_string()));
        }
    }
    match frames.submit_card_with_paths(who, id, form, &values, &paths) {
        Ok(card) => plain(Response::json(200, &json!({ "card": card })), CSP_SHELL),
        Err(e) => fail(&e),
    }
}

/// `{"id", "card", "ok": true|false}` answers a download card (F-SDK-9997): a yes saves the file into the person's Downloads folder through the core, a no saves nothing.
fn download(who: &str, v: &serde_json::Value, frames: &RemoteFrame) -> Response {
    let (Some(id), Some(card)) = (v.get("id").and_then(|x| x.as_str()), v.get("card").and_then(|x| x.as_str())) else { return Response::error(400, "send {\"id\": \"...\", \"card\": \"...\", \"ok\": true}") };
    let ok = v.get("ok").and_then(|x| x.as_bool()).unwrap_or(false);
    match frames.download(who, id, card, ok) {
        Ok(s) => plain(Response::json(200, &json!({ "saved": true, "path": s.path, "bytes": s.bytes, "file_name": s.file_name })), CSP_SHELL),
        Err(e) if e.code == "frame_declined" => Response::json(200, &json!({ "saved": false, "message": e.message })),
        Err(e) => fail(&e),
    }
}
