//! The `inbox` domain of the browser tile host (F-SDK-2485): what the INBOX tile (`iyakki-app-inbox`, the wire is written in its `core_port.rs`) asks of the core,
//! answered over the SDK's `InboxPort`: the person's notes and tasks, the tool calls that wait for an answer and the calendar event a note can lead to. The real
//! port is [`ServicesInbox`], over the same stores the chat's tools and the shell's port use. The notes, tasks and task patches are the model crate's own serde
//! shapes.
//!
//! F-SDK-2802: the assistant's browser questions are the machine's consent book (`Services::browser`), the person's own only; an answer ends the wait of the tool that asked and a
//! flow's permission request is carried out by the flows engine, as in the shell. F-SDK-2806: the small pictures of motion notes travel as plain RGBA in base64 in the text
//! answer of the door (`picture {id}`), drawn by the leaf decoder `iyakki-picdecode` (the tile ABI stays text only).

use super::tiledomain::{args, clean, done, flag, lock, text, TileDomain};
use crate::services::Services;
use iyakki_sec::policy::Policy;
use iyakki_ui_sdk::inbox::{Answer, ConsentRequest, InboxPort, Level, Priority, SecretRequest, Status, TaskPatch};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

const ANSWERS: [(Answer, &str); 10] = [
    (Answer::Allow, "allow"),
    (Answer::AllowSession, "allow_session"),
    (Answer::Deny, "deny"),
    (Answer::ApproveAll, "approve_all"),
    (Answer::OneByOne, "one_by_one"),
    (Answer::Continue, "continue"),
    (Answer::AllowOnce, "allow_once"),
    (Answer::AlwaysAllow, "always_allow"),
    (Answer::NotNow, "not_now"),
    (Answer::Block, "block"),
];

fn answer_of(s: &str) -> Option<Answer> {
    ANSWERS.iter().find(|(_, n)| *n == s).map(|(a, _)| *a)
}

fn answer_name(a: Answer) -> &'static str {
    ANSWERS.iter().find(|(x, _)| *x == a).map(|(_, n)| *n).unwrap_or("deny")
}

fn approval_json(a: &iyakki_ui_sdk::inbox::PendingApproval) -> Value {
    json!({ "run_id": a.run_id, "user": a.user, "prompt": a.prompt, "call_id": a.call_id, "tool": a.tool, "summary": a.summary, "detail": a.detail, "risk": a.risk, "since": a.since })
}

fn secret_json(r: &SecretRequest) -> Value {
    json!({ "id": r.id, "user": r.user, "name": r.name, "purpose": r.purpose, "kind": r.kind, "since": r.since })
}

fn question_json(q: &ConsentRequest) -> Value {
    use iyakki_ui_sdk::inbox::ConsentKind as K;
    let kind = match q.kind {
        K::Look => "look",
        K::Interact => "interact",
        K::Step => "step",
        K::Handover => "handover",
        K::Permission => "permission",
    };
    json!({
        "id": q.id, "user": q.user, "kind": kind, "domain": q.domain, "title": q.title, "text": q.text, "detail": q.detail,
        "choices": q.choices.iter().map(|c| json!({ "answer": answer_name(c.answer), "label": c.label })).collect::<Vec<_>>(),
        "since": q.since, "payload": q.payload, "quiet": q.quiet,
    })
}

fn result<T: serde::Serialize>(r: Result<T, String>, key: &str) -> String {
    match r {
        Ok(v) => json!({ key: v }).to_string(),
        Err(e) => json!({ "error": e }).to_string(),
    }
}

fn patch_of(v: &Value) -> TaskPatch {
    let mut p = TaskPatch::default();
    if let Some(t) = v.get("title").and_then(Value::as_str) {
        p.title = Some(t.to_string());
    }
    if let Some(n) = v.get("notes").and_then(Value::as_str) {
        p.notes = Some(n.to_string());
    }
    if v.get("clear_due").and_then(Value::as_bool) == Some(true) {
        p.due = Some(None);
    } else if let Some(d) = v.get("due").and_then(Value::as_i64) {
        p.due = Some(Some(d));
    }
    p.priority = v.get("priority").and_then(|x| serde_json::from_value::<Priority>(x.clone()).ok());
    p.status = v.get("status").and_then(|x| serde_json::from_value::<Status>(x.clone()).ok());
    p
}

/// The most pixels on a side of the small picture of a note (a motion event's thumbnail).
const NOTE_PICTURE_SIDE: u32 = 256;

/// A stored picture file of a note (a JPEG, as the inbox keeps it) as plain RGBA no bigger than [`NOTE_PICTURE_SIDE`] on a side (F-SDK-2806): the leaf decoder
/// `iyakki-picdecode` draws it, so the pixels travel in the text answer of the tile door and the tile needs no decoder. `None` for bytes that are no picture.
/// To remove: delete this function and the `picture` arm; the tile shows the note's text only, as before.
pub(crate) fn note_picture(bytes: &[u8]) -> Option<iyakki_ui_sdk::canvas::Image> {
    let f = iyakki_picdecode::lesson::flat_within(bytes, NOTE_PICTURE_SIDE as f32, NOTE_PICTURE_SIDE).ok()?;
    // a stable number per picture, so the canvas can keep what it drew
    let seq = bytes.iter().take(64).fold(0xcbf2_9ce4_8422_2325u64, |a, b| (a ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3));
    Some(iyakki_ui_sdk::canvas::Image { format: iyakki_ui_sdk::canvas::ImageFormat::Rgba, width: f.width, height: f.height, seq, data: std::sync::Arc::new(f.rgba) })
}

/// Run one call of the tile on a port; the text is the JSON `CoreInbox` decodes.
pub fn call_on(port: &mut dyn InboxPort, audit: &dyn Fn(&str, &str), method: &str, json: &str) -> Result<String, String> {
    let a = args(json)?;
    let id = text(&a, "id");
    Ok(match method {
        "now" => json!({ "t": port.now() }).to_string(),
        "is_admin" => json!({ "yes": port.is_admin() }).to_string(),
        "notice" => match port.notice() {
            Some(t) => json!({ "text": t }).to_string(),
            None => json!({}).to_string(),
        },
        "audit" => {
            audit(&clean(text(&a, "action")), &clean(text(&a, "subject")));
            json!({}).to_string()
        }
        "notes" => json!({ "notes": port.notes() }).to_string(),
        // the small picture of a note as plain RGBA in base64 (F-SDK-2806)
        "picture" => json!({ "picture": port.picture(id).map(|i| json!({ "width": i.width, "height": i.height, "data": iyakki_ui_sdk::list::b64_encode(&i.data) })) }).to_string(),
        "mark_read" => done(port.mark_read(id, flag(&a, "read"))),
        "mark_all_read" => result(port.mark_all_read(), "n"),
        "clear_read" => result(port.clear_read(), "n"),
        "flag" => done(port.flag(id, flag(&a, "flagged"))),
        "snooze" => done(port.snooze(id, a.get("until").and_then(Value::as_i64).unwrap_or(0))),
        "delete" => done(port.delete(id)),
        "level" => json!({ "level": port.level(text(&a, "source")) }).to_string(),
        "set_level" => match serde_json::from_value::<Level>(a.get("level").cloned().unwrap_or(Value::Null)) {
            Ok(l) => done(port.set_level(text(&a, "source"), l)),
            Err(_) => json!({ "error": "that is not a level: show, quiet or off" }).to_string(),
        },
        "tasks" => json!({ "tasks": port.tasks() }).to_string(),
        "parse_due" => match port.parse_due(text(&a, "text")) {
            Ok(d) => json!({ "due": d }).to_string(),
            Err(e) => json!({ "error": e }).to_string(),
        },
        "show_time" => json!({ "text": port.show_time(a.get("t").and_then(Value::as_i64).unwrap_or(0)) }).to_string(),
        "add_task" => {
            let pr = a.get("priority").and_then(|x| serde_json::from_value::<Priority>(x.clone()).ok()).unwrap_or(Priority::Normal);
            result(port.add_task(text(&a, "title"), text(&a, "notes"), a.get("due").and_then(Value::as_i64), pr), "task")
        }
        "update_task" => result(port.update_task(id, patch_of(a.get("patch").unwrap_or(&Value::Null))), "task"),
        "move_task" => match serde_json::from_value::<Status>(a.get("status").cloned().unwrap_or(Value::Null)) {
            Ok(s) => result(port.move_task(id, s), "task"),
            Err(_) => json!({ "error": "that is not a status" }).to_string(),
        },
        "delete_task" => done(port.delete_task(id)),
        "approvals" => json!({ "approvals": port.approvals().iter().map(approval_json).collect::<Vec<_>>() }).to_string(),
        "decide" => match port.decide(text(&a, "run_id"), text(&a, "call_id"), flag(&a, "approve")) {
            Ok(p) => json!({ "approval": approval_json(&p) }).to_string(),
            Err(e) => json!({ "error": e }).to_string(),
        },
        "add_calendar_event" => done(port.add_calendar_event(text(&a, "title"), a.get("start").and_then(Value::as_i64).unwrap_or(0), text(&a, "notes"))),
        "trust_device" => done(port.trust_device(id)),
        "secret_requests" => json!({ "requests": port.secret_requests().iter().map(secret_json).collect::<Vec<_>>() }).to_string(),
        // the value goes straight to the vault; this file never keeps it, logs it or audits it
        "answer_secret" => match port.answer_secret(id, text(&a, "name"), text(&a, "value")) {
            Ok(n) => json!({ "name": n }).to_string(),
            Err(e) => json!({ "error": e }).to_string(),
        },
        "cancel_secret" => done(port.cancel_secret(id)),
        "browser_questions" => json!({ "questions": port.browser_questions().iter().map(question_json).collect::<Vec<_>>() }).to_string(),
        "answer_browser" => match answer_of(text(&a, "answer")) {
            Some(x) => done(port.answer_browser(id, x)),
            None => json!({ "error": "that is not an answer" }).to_string(),
        },
        _ => return Err("unknown method".into()),
    })
}

/// One person's INBOX domain over a port.
pub struct InboxDomain(Mutex<Box<dyn InboxPort + Send>>);

impl InboxDomain {
    pub fn new(port: Box<dyn InboxPort + Send>) -> InboxDomain {
        InboxDomain(Mutex::new(port))
    }
}

impl TileDomain for InboxDomain {
    fn call(&self, method: &str, json: &str, audit: &dyn Fn(&str, &str)) -> Result<String, String> {
        call_on(&mut **lock(&self.0), audit, method, json)
    }
}

// ---- the real port ----

/// The person's inbox over the machine's services. Opening it groups an older file and drops what is past its keeping time, as the shell's port does.
pub struct ServicesInbox {
    pub svc: Arc<Services>,
    pub runs: Arc<crate::runs::RunStore>,
    pub user: String,
    pub policy: Policy,
    pub audit: Arc<dyn Fn(&str, &str) + Send + Sync>,
    notice: Option<String>,
}

impl ServicesInbox {
    pub fn new(svc: Arc<Services>, runs: Arc<crate::runs::RunStore>, user: &str, policy: Policy, audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> ServicesInbox {
        let _ = svc.inbox.maintain(user, iyakki_clock::now_unix());
        let notice = svc.inbox.take_notice(user);
        ServicesInbox { svc, runs, user: user.to_string(), policy, audit, notice }
    }
}

/// `YYYY-MM-DD` (the end of that day) or `YYYY-MM-DD HH:MM` in the machine's zone; empty is no date.
fn parse_local(s: &str) -> Result<Option<i64>, String> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(None);
    }
    let bad = || format!("`{s}` is not a date: write 2026-10-12 15:30 (or 2026-10-12 for a whole day)");
    let (date, time) = match s.split_once([' ', 'T']) {
        Some((d, t)) => (d, Some(t.trim())),
        None => (s, None),
    };
    let mut dp = date.split('-');
    let (y, m, d) = (dp.next().and_then(|v| v.parse::<i64>().ok()).ok_or_else(bad)?, dp.next().and_then(|v| v.parse::<u32>().ok()).ok_or_else(bad)?, dp.next().and_then(|v| v.parse::<u32>().ok()).ok_or_else(bad)?);
    if dp.next().is_some() || !(1970..=2100).contains(&y) || !(1..=12).contains(&m) || d == 0 || d > 31 {
        return Err(bad());
    }
    let zone = iyakki_clock::Zone::system();
    match time {
        None | Some("") => Ok(Some(zone.local_to_unix(y, m, d, 0, 0, 0) + 86_399)),
        Some(t) => {
            let (h, mi) = t.split_once(':').and_then(|(h, m)| Some((h.parse::<u32>().ok()?, m.parse::<u32>().ok()?))).filter(|(h, m)| *h < 24 && *m < 60).ok_or_else(bad)?;
            Ok(Some(zone.local_to_unix(y, m, d, h, mi, 0)))
        }
    }
}

fn approval(a: iyakki_shared::runs::PendingApproval) -> iyakki_ui_sdk::inbox::PendingApproval {
    iyakki_ui_sdk::inbox::PendingApproval { run_id: a.run_id, user: a.user, prompt: a.prompt, call_id: a.call_id, tool: a.tool, summary: a.summary, detail: a.detail, risk: a.risk, since: a.since }
}

impl InboxPort for ServicesInbox {
    fn now(&mut self) -> i64 {
        iyakki_clock::now_unix()
    }

    fn is_admin(&mut self) -> bool {
        self.policy.manage_settings
    }

    fn audit(&mut self, action: &str, subject: &str) {
        (self.audit)(action, subject);
    }

    fn notice(&mut self) -> Option<String> {
        self.notice.take()
    }

    fn notes(&mut self) -> Vec<iyakki_ui_sdk::inbox::Notification> {
        self.svc.inbox.list(&self.user)
    }

    /// F-SDK-2806: the stored picture of one of the person's own notes (the store answers only for the person's own note that says it has one).
    fn picture(&mut self, note_id: &str) -> Option<iyakki_ui_sdk::canvas::Image> {
        note_picture(&self.svc.inbox.picture(&self.user, note_id)?)
    }

    fn mark_read(&mut self, id: &str, read: bool) -> Result<(), String> {
        self.svc.inbox.mark_read(&self.user, id, read)
    }

    fn mark_all_read(&mut self) -> Result<usize, String> {
        self.svc.inbox.mark_all_read(&self.user)
    }

    fn flag(&mut self, id: &str, flagged: bool) -> Result<(), String> {
        self.svc.inbox.flag(&self.user, id, flagged)
    }

    fn snooze(&mut self, id: &str, until: i64) -> Result<(), String> {
        self.svc.inbox.snooze(&self.user, id, until)
    }

    fn delete(&mut self, id: &str) -> Result<(), String> {
        self.svc.inbox.delete(&self.user, id)
    }

    fn clear_read(&mut self) -> Result<usize, String> {
        self.svc.inbox.clear_read(&self.user)
    }

    fn level(&mut self, source: &str) -> Level {
        self.svc.inbox.level(&self.user, source)
    }

    fn set_level(&mut self, source: &str, level: Level) -> Result<(), String> {
        self.svc.inbox.set_level(&self.user, source, level)
    }

    fn tasks(&mut self) -> Vec<iyakki_ui_sdk::inbox::Task> {
        self.svc.inbox.tasks(&self.user, iyakki_shared::inbox::TaskSort::Due)
    }

    fn parse_due(&mut self, text: &str) -> Result<Option<i64>, String> {
        parse_local(text)
    }

    fn show_time(&mut self, t: i64) -> String {
        let l = iyakki_clock::Zone::system().local(t);
        format!("{:04}-{:02}-{:02} {:02}:{:02}", l.year, l.month, l.day, l.hour, l.minute)
    }

    fn add_task(&mut self, title: &str, notes: &str, due: Option<i64>, priority: Priority) -> Result<iyakki_ui_sdk::inbox::Task, String> {
        self.svc.inbox.add_task(&self.user, title, notes, due, priority, "user", iyakki_clock::now_unix())
    }

    fn update_task(&mut self, id: &str, patch: TaskPatch) -> Result<iyakki_ui_sdk::inbox::Task, String> {
        self.svc.inbox.update_task(&self.user, id, patch, iyakki_clock::now_unix())
    }

    fn move_task(&mut self, id: &str, status: Status) -> Result<iyakki_ui_sdk::inbox::Task, String> {
        self.svc.inbox.move_task(&self.user, id, status, iyakki_clock::now_unix())
    }

    fn delete_task(&mut self, id: &str) -> Result<(), String> {
        self.svc.inbox.delete_task(&self.user, id)
    }

    fn approvals(&mut self) -> Vec<iyakki_ui_sdk::inbox::PendingApproval> {
        self.runs.pending_approvals(Some(&self.user)).into_iter().map(approval).collect()
    }

    fn decide(&mut self, run_id: &str, call_id: &str, approve: bool) -> Result<iyakki_ui_sdk::inbox::PendingApproval, String> {
        let verdict = if approve { crate::agent::Verdict::Approve } else { crate::agent::Verdict::Deny };
        self.runs.decide_pending(&self.user, false, run_id, call_id, verdict).map(approval)
    }

    fn add_calendar_event(&mut self, title: &str, start: i64, notes: &str) -> Result<(), String> {
        self.svc.calendar.add_event(&self.user, title, start, 60, false, iyakki_shared::calendar::Repeat::None, notes, "user", Some(10)).map(|_| ())
    }

    fn trust_device(&mut self, id: &str) -> Result<(), String> {
        if !self.policy.manage_settings {
            return Err("Only an administrator trusts a device.".into());
        }
        if self.svc.devwatch.trust(id) {
            Ok(())
        } else {
            Err("That device is not known to the device watch.".into())
        }
    }

    fn secret_requests(&mut self) -> Vec<SecretRequest> {
        self.svc.secret_requests.pending(&self.user).into_iter().map(|r| SecretRequest { id: r.id, user: r.user, name: r.name, purpose: r.purpose, kind: r.kind, since: r.since }).collect()
    }

    // the value goes straight to the person's vault and is kept, logged and audited nowhere here
    fn answer_secret(&mut self, id: &str, name: &str, value: &str) -> Result<String, String> {
        self.svc.answer_secret_request(&self.user, id, name, value)
    }

    fn cancel_secret(&mut self, id: &str) -> Result<(), String> {
        self.svc.cancel_secret_request(&self.user, id)
    }

    // the assistant's questions about the person's browser (F-SDK-2802): the machine's consent book, the person's own questions only
    fn browser_questions(&mut self) -> Vec<ConsentRequest> {
        self.svc.browser.consent.pending(&self.user).iter().map(iyakki_flows_sdkport::consent::request_to_api).collect()
    }

    // the answer ends the wait of the tool that asked (in the open chat or here, whichever is answered first); the line names what was allowed, never the page's content
    fn answer_browser(&mut self, id: &str, answer: Answer) -> Result<(), String> {
        use iyakki_shared::browserconsent::{Answer as A, ConsentKind as K};
        let book = &self.svc.browser.consent;
        let req = book.get(&self.user, id).ok_or("That question is not waiting any more.")?;
        let a = iyakki_flows_sdkport::consent::answer_from_api(answer);
        book.resolve(&self.user, id, a)?;
        if req.kind == K::Permission {
            // the person's own answer to a flow's permission request: carried out by the flows engine (audited there, without secrets)
            if let Err(e) = self.svc.flows_facet().answer_permission(&self.user, &self.policy, &req, a) {
                // nothing was done: the request comes back so the person can answer again
                if a != A::NotNow {
                    let _ = book.create_permission(&req.user, &req.domain, &req.title, &req.text, &req.payload, req.since);
                }
                return Err(e);
            }
            return Ok(());
        }
        let what = match (req.kind, a) {
            (K::Look, A::Allow) => "look allowed for 5 minutes",
            (K::Look, A::AllowSession) => "look allowed for the session",
            (K::Look, _) => "look denied",
            (K::Interact, A::ApproveAll) => "approve all for the session",
            (K::Interact, A::OneByOne) => "approve one by one",
            (K::Interact, _) => "interaction denied",
            (K::Step, A::Allow | A::AllowSession) => "action allowed",
            (K::Step, _) => "action denied",
            (K::Handover, A::Continue) => "handed back after the person's step",
            (K::Handover, _) => "hand-over cancelled",
            (K::Permission, _) => "permission answered",
        };
        (self.audit)("browser.agent.answer", &format!("{} {}", req.domain, what));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_ui_sdk::inbox::MemInbox;

    fn j(r: Result<String, String>) -> Value {
        serde_json::from_str(&r.unwrap()).unwrap()
    }

    #[test]
    fn notes_tasks_and_approvals_leave_in_the_wire_the_tile_reads_and_a_cleared_date_arrives_as_clear_due() {
        let audit = |_: &str, _: &str| {};
        let mut m = MemInbox::demo();
        let notes = j(call_on(&mut m, &audit, "notes", "{}"));
        assert!(!notes["notes"].as_array().unwrap().is_empty());
        let id = notes["notes"][0]["id"].as_str().unwrap().to_string();
        assert_eq!(j(call_on(&mut m, &audit, "flag", &json!({ "id": id, "flagged": true }).to_string())), json!({}));
        assert!(j(call_on(&mut m, &audit, "notes", "{}"))["notes"].as_array().unwrap().iter().any(|n| n["id"] == id.as_str() && n["flagged"] == true));
        let t = j(call_on(&mut m, &audit, "add_task", r#"{"title":"Pay rent","notes":"","due":1800086400,"priority":"high"}"#));
        assert_eq!(t["task"]["title"], "Pay rent");
        let tid = t["task"]["id"].as_str().unwrap().to_string();
        let cleared = j(call_on(&mut m, &audit, "update_task", &json!({ "id": tid, "patch": { "clear_due": true } }).to_string()));
        assert!(cleared["task"]["due"].is_null(), "a cleared date is sent as clear_due and read as a cleared date: {cleared}");
        let moved = j(call_on(&mut m, &audit, "move_task", &json!({ "id": tid, "status": "doing" }).to_string()));
        assert_eq!(moved["task"]["status"], "doing");
        assert!(j(call_on(&mut m, &audit, "tasks", "{}"))["tasks"].as_array().unwrap().iter().any(|x| x["id"] == tid.as_str()));
        assert_eq!(j(call_on(&mut m, &audit, "delete_task", &json!({ "id": tid }).to_string())), json!({}));
        assert!(j(call_on(&mut m, &audit, "approvals", "{}"))["approvals"].is_array());
        assert!(j(call_on(&mut m, &audit, "level", r#"{"source":"system"}"#))["level"].is_string());
        assert!(j(call_on(&mut m, &audit, "set_level", r#"{"source":"system","level":"sideways"}"#))["error"].is_string());
        assert!(j(call_on(&mut m, &audit, "now", "{}"))["t"].is_i64());
        assert!(j(call_on(&mut m, &audit, "is_admin", "{}"))["yes"].is_boolean());
        assert!(j(call_on(&mut m, &audit, "secret_requests", "{}"))["requests"].is_array());
        assert!(j(call_on(&mut m, &audit, "browser_questions", "{}"))["questions"].is_array());
        assert!(j(call_on(&mut m, &audit, "answer_browser", r#"{"id":"x","answer":"maybe"}"#))["error"].is_string());
        assert!(call_on(&mut m, &audit, "nope", "{}").is_err());
    }

    /// F-SDK-2806 (test first): the host answers the small picture of a note as plain RGBA in the text answer, made small (at most 256 on a side), and a note with no picture or
    /// bytes that are no picture answer none; `note_picture` is the one place a stored picture file becomes pixels.
    #[test]
    fn the_small_picture_of_a_note_is_answered_as_plain_pixels_made_small() {
        use iyakki_ui_sdk::canvas::{Image, ImageFormat};
        use iyakki_ui_sdk::inbox::MemInbox;
        let mut m = MemInbox::demo();
        let audit = |_: &str, _: &str| {};
        let id = j(call_on(&mut m, &audit, "notes", "{}"))["notes"][0]["id"].as_str().unwrap().to_string();
        m.set_picture(&id, Image { format: ImageFormat::Rgba, width: 2, height: 1, seq: 1, data: std::sync::Arc::new(vec![255, 0, 0, 255, 0, 0, 255, 255]) });
        let v = j(call_on(&mut m, &audit, "picture", &json!({ "id": id }).to_string()));
        assert_eq!((v["picture"]["width"].as_u64(), v["picture"]["height"].as_u64()), (Some(2), Some(1)), "{v}");
        let data = iyakki_ui_sdk::list::b64_decode(v["picture"]["data"].as_str().unwrap()).unwrap();
        assert_eq!(data, vec![255, 0, 0, 255, 0, 0, 255, 255]);
        assert!(j(call_on(&mut m, &audit, "picture", r#"{"id":"nothing"}"#))["picture"].is_null());
        // a stored picture file (here a PNG) becomes pixels no bigger than 256 on a side
        let mut pm = tiny_skia::Pixmap::new(1000, 500).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(5, 6, 7, 255));
        let img = note_picture(&pm.encode_png().unwrap()).expect("a picture");
        assert_eq!((img.width, img.height, img.data.len()), (256, 128, 256 * 128 * 4));
        assert!(note_picture(b"not a picture").is_none());
    }

    /// Test 70 (wave 2 slice 0, 2026-12-16), F-SDK-2806: the stored file of a note is a JPEG, so the leaf decoder runs here on REAL JPEG files (a 48x32 camera still from the
    /// RTSP test data and a large brand background read from the repository), through the same `note_picture` and the door's answer; pixels are not the made-up kind.
    #[test]
    fn a_real_jpeg_file_becomes_the_small_picture_of_a_note_through_the_door() {
        let small = include_bytes!("../../../iyakki-rtsp/tests/data/test-48x32.jpg");
        let img = note_picture(small).expect("a real JPEG decodes");
        assert_eq!((img.width, img.height), (48, 32), "a small picture is not made bigger");
        assert_eq!(img.data.len(), 48 * 32 * 4);
        assert!(img.data.chunks(4).any(|p| p[..3] != img.data[..3]), "real pixels, not one flat colour");
        let big_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dist/brand/backgrounds/calm.jpg");
        let big = std::fs::read(&big_path).unwrap_or_else(|e| panic!("{}: {e}", big_path.display()));
        let img = note_picture(&big).expect("a large real JPEG decodes");
        assert!(img.width.max(img.height) <= NOTE_PICTURE_SIDE as u32 && img.width.min(img.height) > 0, "{}x{}", img.width, img.height);
        assert_eq!(img.data.len(), (img.width * img.height * 4) as usize);
        // the same bytes through the door of the tile: a port that serves the stored file
        let i = note_picture(small).unwrap();
        let mut m = MemInbox::demo();
        let audit = |_: &str, _: &str| {};
        let id = j(call_on(&mut m, &audit, "notes", "{}"))["notes"][0]["id"].as_str().unwrap().to_string();
        m.set_picture(&id, i.clone());
        let v = j(call_on(&mut m, &audit, "picture", &json!({ "id": id }).to_string()));
        assert_eq!((v["picture"]["width"].as_u64(), v["picture"]["height"].as_u64()), (Some(48), Some(32)));
        assert_eq!(iyakki_ui_sdk::list::b64_decode(v["picture"]["data"].as_str().unwrap()).unwrap(), *i.data);
        // a real file cut short is not a picture
        assert!(note_picture(&small[..40]).is_none());
    }

    #[test]
    fn the_secret_value_is_in_no_audit_line_and_the_wire_names_every_answer() {
        let lines = Arc::new(Mutex::new(Vec::<String>::new()));
        let l2 = lines.clone();
        let audit = move |a: &str, s: &str| l2.lock().unwrap().push(format!("{a}|{s}"));
        let mut m = MemInbox::demo();
        let r = j(call_on(&mut m, &audit, "answer_secret", r#"{"id":"nope","name":"svc.x","value":"Sup3r-Secret!"}"#));
        assert!(!r.to_string().contains("Sup3r-Secret!"), "the value is not echoed: {r}");
        assert!(!lines.lock().unwrap().iter().any(|l| l.contains("Sup3r-Secret!")), "and not audited");
        for (a, n) in ANSWERS {
            assert_eq!(answer_of(n), Some(a));
            assert_eq!(answer_name(a), n);
        }
        assert_eq!(parse_local("").unwrap(), None);
        assert!(parse_local("not a date").is_err());
        assert!(parse_local("2031-01-05 09:30").unwrap().is_some());
        let end = parse_local("2031-01-05").unwrap().unwrap();
        assert_eq!(end - parse_local("2031-01-05 00:00").unwrap().unwrap(), 86_399, "a date alone is the end of that day");
    }
}
