//! The core-backed INBOX port of the WASM tile (row F-SDK-2484): the app's [`InboxPort`] over the tile's one door, `call("inbox", method, json)`. The host checks the
//! manifest's capability (`inbox`) before a call reaches the core; the core owns the person's store, the clock, the calendar, the approval queue, the device watch and
//! the vault, and writes the audit lines, so the tile never sees any of them. A host that does not know the domain refuses each call and the port says so in words.
//!
//! The wire, one JSON object each way (a refusal is `{"error": "..."}` and is the sentence shown). Notes, tasks and task patches are the model crate's own serde shapes:
//!
//! * `now` → `{"t": 1800000000}`; `is_admin` → `{"yes": true}`; `notice` → `{"text": "..."}` or `{}`; `audit` `{"action", "subject"}`;
//! * `notes` → `{"notes": [Notification]}`; `mark_read` `{"id", "read"}`; `mark_all_read`, `clear_read` → `{"n": 3}`; `flag` `{"id", "flagged"}`; `snooze` `{"id", "until"}`;
//!   `delete` `{"id"}`; `level` `{"source"}` → `{"level": "show"|"quiet"|"off"}`; `set_level` `{"source", "level"}`;
//! * `tasks` → `{"tasks": [Task]}`; `parse_due` `{"text"}` → `{"due": 1800000000}` or `{"due": null}`; `show_time` `{"t"}` → `{"text"}`;
//!   `add_task` `{"title", "notes", "due", "priority"}`, `update_task` `{"id", "patch": {"title"?, "notes"?, "due"?, "clear_due"?, "priority"?, "status"?}}`, `move_task` `{"id", "status"}` → `{"task": Task}`; `delete_task` `{"id"}`;
//! * `approvals` → `{"approvals": [{"run_id", "user", "prompt", "call_id", "tool", "summary", "detail", "risk", "since"}]}`; `decide` `{"run_id", "call_id", "approve"}` → `{"approval": ..}`;
//! * `add_calendar_event` `{"title", "start", "notes"}`; `trust_device` `{"id"}`;
//! * `secret_requests` → `{"requests": [{"id", "user", "name", "purpose", "kind", "since"}]}`; `answer_secret` `{"id", "name", "value"}` → `{"name"}` (the value goes straight to the vault
//!   and is in no log); `cancel_secret` `{"id"}`;
//! * `browser_questions` → `{"questions": [{"id", "user", "kind", "domain", "title", "text", "detail", "choices": [{"answer", "label"}], "since", "payload", "quiet"}]}`;
//!   `answer_browser` `{"id", "answer"}`.
//!
//! Not carried yet: the small pictures of motion notes (`picture` stays the default, none), see F-SDK-2485.

use iyakki_sdk_tile::kit::Source;
use iyakki_sdk_tile::ports::Shared;
use iyakki_ui_sdk::inbox::{Answer, ConsentChoice, ConsentKind, ConsentRequest, InboxPort, Level, Notification, PendingApproval, Priority, SecretRequest, Status, Task, TaskPatch};
use serde_json::{json, Value};

/// The door refused or did not answer.
const UNAVAILABLE: &str = "The core did not answer the Inbox call.";

pub struct CoreInbox<S: Source> {
    door: Shared<S>,
}

impl<S: Source> CoreInbox<S> {
    pub fn new(door: Shared<S>) -> CoreInbox<S> {
        CoreInbox { door }
    }

    fn call(&mut self, method: &str, args: Value) -> Result<Value, String> {
        let v = self.door.call("inbox", method, &args).map_err(|_| UNAVAILABLE.to_string())?;
        match v.get("error").and_then(Value::as_str) {
            Some(e) => Err(e.to_string()),
            None => Ok(v),
        }
    }

    fn done(&mut self, method: &str, args: Value) -> Result<(), String> {
        self.call(method, args).map(|_| ())
    }

    fn count(&mut self, method: &str) -> Result<usize, String> {
        self.call(method, json!({})).map(|v| v.get("n").and_then(Value::as_u64).unwrap_or(0) as usize)
    }

    fn task(&mut self, method: &str, args: Value) -> Result<Task, String> {
        let v = self.call(method, args)?;
        serde_json::from_value(v.get("task").cloned().unwrap_or(Value::Null)).map_err(|_| "The core sent a task this window cannot read.".to_string())
    }
}

fn text(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn num(v: &Value, k: &str) -> i64 {
    v.get(k).and_then(Value::as_i64).unwrap_or(0)
}

fn many<T: serde::de::DeserializeOwned>(v: &Value, k: &str) -> Vec<T> {
    v.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(|x| serde_json::from_value(x.clone()).ok()).collect()).unwrap_or_default()
}

fn list(v: &Value, k: &str) -> Vec<Value> {
    v.get(k).and_then(Value::as_array).cloned().unwrap_or_default()
}

/// The risk word of an approval (`low`, `medium`, `high`; anything else reads as low).
fn risk_of(s: &str) -> &'static str {
    match s {
        "high" => "high",
        "medium" => "medium",
        _ => "low",
    }
}

fn approval_of(v: &Value) -> PendingApproval {
    PendingApproval { run_id: text(v, "run_id"), user: text(v, "user"), prompt: text(v, "prompt"), call_id: text(v, "call_id"), tool: text(v, "tool"), summary: text(v, "summary"), detail: text(v, "detail"), risk: risk_of(&text(v, "risk")), since: num(v, "since") }
}

/// A patch on the wire: only the fields that change; a date to clear is `"clear_due": true` (a null date would read as "leave it alone").
fn patch_json(p: &TaskPatch) -> Value {
    let mut o = serde_json::Map::new();
    if let Some(t) = &p.title {
        o.insert("title".into(), json!(t));
    }
    if let Some(n) = &p.notes {
        o.insert("notes".into(), json!(n));
    }
    match p.due {
        Some(Some(d)) => {
            o.insert("due".into(), json!(d));
        }
        Some(None) => {
            o.insert("clear_due".into(), json!(true));
        }
        None => {}
    }
    if let Some(pr) = p.priority {
        o.insert("priority".into(), json!(pr));
    }
    if let Some(st) = p.status {
        o.insert("status".into(), json!(st));
    }
    Value::Object(o)
}

/// The word an answer travels as.
pub fn answer_name(a: Answer) -> &'static str {
    match a {
        Answer::Allow => "allow",
        Answer::AllowSession => "allow_session",
        Answer::Deny => "deny",
        Answer::ApproveAll => "approve_all",
        Answer::OneByOne => "one_by_one",
        Answer::Continue => "continue",
        Answer::AllowOnce => "allow_once",
        Answer::AlwaysAllow => "always_allow",
        Answer::NotNow => "not_now",
        Answer::Block => "block",
    }
}

fn answer_of(s: &str) -> Option<Answer> {
    [Answer::Allow, Answer::AllowSession, Answer::Deny, Answer::ApproveAll, Answer::OneByOne, Answer::Continue, Answer::AllowOnce, Answer::AlwaysAllow, Answer::NotNow, Answer::Block].into_iter().find(|a| answer_name(*a) == s)
}

fn kind_of(s: &str) -> ConsentKind {
    match s {
        "look" => ConsentKind::Look,
        "interact" => ConsentKind::Interact,
        "handover" => ConsentKind::Handover,
        "permission" => ConsentKind::Permission,
        _ => ConsentKind::Step,
    }
}

fn question_of(v: &Value) -> ConsentRequest {
    ConsentRequest {
        id: text(v, "id"),
        user: text(v, "user"),
        kind: kind_of(&text(v, "kind")),
        domain: text(v, "domain"),
        title: text(v, "title"),
        text: text(v, "text"),
        detail: text(v, "detail"),
        choices: list(v, "choices").iter().filter_map(|c| Some(ConsentChoice { answer: answer_of(&text(c, "answer"))?, label: text(c, "label") })).collect(),
        since: num(v, "since"),
        payload: text(v, "payload"),
        quiet: v.get("quiet").and_then(Value::as_bool).unwrap_or(false),
    }
}

impl<S: Source> InboxPort for CoreInbox<S> {
    fn now(&mut self) -> i64 {
        self.call("now", json!({})).map(|v| num(&v, "t")).unwrap_or(0)
    }

    fn is_admin(&mut self) -> bool {
        matches!(self.call("is_admin", json!({})), Ok(v) if v.get("yes").and_then(Value::as_bool) == Some(true))
    }

    fn audit(&mut self, action: &str, subject: &str) {
        let _ = self.done("audit", json!({ "action": action, "subject": subject }));
    }

    fn notice(&mut self) -> Option<String> {
        self.call("notice", json!({})).ok().and_then(|v| v.get("text").and_then(Value::as_str).map(str::to_string))
    }

    fn notes(&mut self) -> Vec<Notification> {
        self.call("notes", json!({})).map(|v| many(&v, "notes")).unwrap_or_default()
    }

    fn mark_read(&mut self, id: &str, read: bool) -> Result<(), String> {
        self.done("mark_read", json!({ "id": id, "read": read }))
    }

    fn mark_all_read(&mut self) -> Result<usize, String> {
        self.count("mark_all_read")
    }

    fn flag(&mut self, id: &str, flagged: bool) -> Result<(), String> {
        self.done("flag", json!({ "id": id, "flagged": flagged }))
    }

    fn snooze(&mut self, id: &str, until: i64) -> Result<(), String> {
        self.done("snooze", json!({ "id": id, "until": until }))
    }

    fn delete(&mut self, id: &str) -> Result<(), String> {
        self.done("delete", json!({ "id": id }))
    }

    fn clear_read(&mut self) -> Result<usize, String> {
        self.count("clear_read")
    }

    fn level(&mut self, source: &str) -> Level {
        self.call("level", json!({ "source": source })).ok().and_then(|v| serde_json::from_value(v.get("level").cloned().unwrap_or(Value::Null)).ok()).unwrap_or(Level::Show)
    }

    fn set_level(&mut self, source: &str, level: Level) -> Result<(), String> {
        self.done("set_level", json!({ "source": source, "level": level }))
    }

    fn tasks(&mut self) -> Vec<Task> {
        self.call("tasks", json!({})).map(|v| many(&v, "tasks")).unwrap_or_default()
    }

    fn parse_due(&mut self, text: &str) -> Result<Option<i64>, String> {
        self.call("parse_due", json!({ "text": text })).map(|v| v.get("due").and_then(Value::as_i64))
    }

    fn show_time(&mut self, t: i64) -> String {
        self.call("show_time", json!({ "t": t })).map(|v| text(&v, "text")).unwrap_or_default()
    }

    fn add_task(&mut self, title: &str, notes: &str, due: Option<i64>, priority: Priority) -> Result<Task, String> {
        self.task("add_task", json!({ "title": title, "notes": notes, "due": due, "priority": priority }))
    }

    fn update_task(&mut self, id: &str, patch: TaskPatch) -> Result<Task, String> {
        self.task("update_task", json!({ "id": id, "patch": patch_json(&patch) }))
    }

    fn move_task(&mut self, id: &str, status: Status) -> Result<Task, String> {
        self.task("move_task", json!({ "id": id, "status": status }))
    }

    fn delete_task(&mut self, id: &str) -> Result<(), String> {
        self.done("delete_task", json!({ "id": id }))
    }

    fn approvals(&mut self) -> Vec<PendingApproval> {
        self.call("approvals", json!({})).map(|v| list(&v, "approvals").iter().map(approval_of).collect()).unwrap_or_default()
    }

    fn decide(&mut self, run_id: &str, call_id: &str, approve: bool) -> Result<PendingApproval, String> {
        let v = self.call("decide", json!({ "run_id": run_id, "call_id": call_id, "approve": approve }))?;
        Ok(approval_of(v.get("approval").unwrap_or(&Value::Null)))
    }

    fn add_calendar_event(&mut self, title: &str, start: i64, notes: &str) -> Result<(), String> {
        self.done("add_calendar_event", json!({ "title": title, "start": start, "notes": notes }))
    }

    fn trust_device(&mut self, id: &str) -> Result<(), String> {
        self.done("trust_device", json!({ "id": id }))
    }

    /// F-SDK-2806: the small picture of a note arrives as plain RGBA in the text answer of the door (no change of the tile ABI); bytes that do not fit the size, a size
    /// over the SDK's one-megabyte image limit, a note with no picture and a door that does not answer are none.
    fn picture(&mut self, note_id: &str) -> Option<iyakki_ui_sdk::canvas::Image> {
        let v = self.call("picture", json!({ "id": note_id })).ok()?;
        let p = v.get("picture").filter(|p| p.is_object())?;
        let (w, h) = (num(p, "width") as u32, num(p, "height") as u32);
        let data = iyakki_ui_sdk::list::b64_decode(p.get("data").and_then(Value::as_str).unwrap_or(""))?;
        let fits = w > 0 && h > 0 && data.len() as u64 == u64::from(w) * u64::from(h) * 4 && data.len() <= 1 << 20;
        // a stable number per note, so the canvas can keep what it drew
        let seq = note_id.bytes().fold(0xcbf2_9ce4_8422_2325u64, |a, b| (a ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
        fits.then(|| iyakki_ui_sdk::canvas::Image { format: iyakki_ui_sdk::canvas::ImageFormat::Rgba, width: w, height: h, seq, data: std::sync::Arc::new(data) })
    }

    fn secret_requests(&mut self) -> Vec<SecretRequest> {
        self.call("secret_requests", json!({})).map(|v| list(&v, "requests").iter().map(|r| SecretRequest { id: text(r, "id"), user: text(r, "user"), name: text(r, "name"), purpose: text(r, "purpose"), kind: text(r, "kind"), since: num(r, "since") }).collect()).unwrap_or_default()
    }

    fn answer_secret(&mut self, id: &str, name: &str, value: &str) -> Result<String, String> {
        self.call("answer_secret", json!({ "id": id, "name": name, "value": value })).map(|v| text(&v, "name"))
    }

    fn cancel_secret(&mut self, id: &str) -> Result<(), String> {
        self.done("cancel_secret", json!({ "id": id }))
    }

    fn browser_questions(&mut self) -> Vec<ConsentRequest> {
        self.call("browser_questions", json!({})).map(|v| list(&v, "questions").iter().map(question_of).collect()).unwrap_or_default()
    }

    fn answer_browser(&mut self, id: &str, answer: Answer) -> Result<(), String> {
        self.done("answer_browser", json!({ "id": id, "answer": answer_name(answer) }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// A door that answers from a script and keeps what it was asked.
    struct Script(Rc<RefCell<Vec<String>>>, fn(&str, &Value) -> Result<Value, String>);

    impl Source for Script {
        fn call(&mut self, domain: &str, method: &str, json: &str) -> Result<String, String> {
            self.0.borrow_mut().push(format!("{domain}.{method} {json}"));
            let a: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
            (self.1)(method, &a).map(|v| v.to_string())
        }
    }

    fn port(f: fn(&str, &Value) -> Result<Value, String>) -> (CoreInbox<Script>, Rc<RefCell<Vec<String>>>) {
        let log = Rc::new(RefCell::new(Vec::new()));
        (CoreInbox::new(Shared::new(Script(log.clone(), f))), log)
    }

    fn task_json(title: &str) -> Value {
        json!({ "id": "t1", "title": title, "notes": "", "due": 1800086400, "priority": "high", "status": "pending", "created_by": "user", "created": 1800000000, "updated": 1800000000 })
    }

    fn the_core(m: &str, a: &Value) -> Result<Value, String> {
        Ok(match m {
            "now" => json!({ "t": 1800000000 }),
            "is_admin" => json!({ "yes": true }),
            "notice" => json!({ "text": "Old notes were dropped." }),
            "notes" => json!({ "notes": [{ "id": "n1", "time": 1799999000, "kind": "warning", "title": "Disk almost full", "body": "3 GB left", "source": "system", "link": { "app": "disks", "id": "" }, "read": false, "flagged": true, "snoozed_until": 0, "group": "", "count": 1, "plural": "", "items": [], "has_picture": false }] }),
            "mark_all_read" | "clear_read" => json!({ "n": 3 }),
            "mark_read" if a["id"] == "missing" => json!({ "error": "No such note." }),
            "level" => json!({ "level": "quiet" }),
            "tasks" => json!({ "tasks": [task_json("Pay the invoice")] }),
            "parse_due" if a["text"] == "soon" => json!({ "error": "Write the date as 2026-12-31 or 2026-12-31 14:30." }),
            "parse_due" if a["text"] == "" => json!({ "due": null }),
            "parse_due" => json!({ "due": 1800086400 }),
            "show_time" => json!({ "text": "2027-01-15 08:00" }),
            "add_task" | "update_task" | "move_task" => json!({ "task": task_json(a["title"].as_str().unwrap_or("Pay the invoice")) }),
            "approvals" => json!({ "approvals": [{ "run_id": "r1", "user": "ada", "prompt": "Tidy", "call_id": "c1", "tool": "files_delete", "summary": "Delete 12 files", "detail": "a\nb", "risk": "high", "since": 1799999880 }] }),
            "decide" => json!({ "approval": { "run_id": a["run_id"], "user": "ada", "prompt": "", "call_id": a["call_id"], "tool": "files_delete", "summary": "Delete 12 files", "detail": "", "risk": "weird", "since": 1 } }),
            "trust_device" => json!({ "error": "The device watch is off." }),
            "secret_requests" => json!({ "requests": [{ "id": "s1", "user": "ada", "name": "deploy-key", "purpose": "to deploy", "kind": "api_key", "since": 5 }] }),
            "picture" if a["id"] == "n1" => json!({ "picture": { "width": 2, "height": 1, "data": iyakki_ui_sdk::list::b64_encode(&[255, 0, 0, 255, 0, 0, 255, 255]) } }),
            "picture" if a["id"] == "lies" => json!({ "picture": { "width": 9, "height": 9, "data": iyakki_ui_sdk::list::b64_encode(&[1, 2, 3, 4]) } }),
            "picture" => json!({ "picture": null }),
            "answer_secret" => json!({ "name": a["name"] }),
            "browser_questions" => json!({ "questions": [{ "id": "q1", "user": "ada", "kind": "look", "domain": "example.org", "title": "Look at example.org?", "text": "The assistant asks to look.", "detail": "", "choices": [{ "answer": "allow_session", "label": "For this visit" }, { "answer": "deny", "label": "No" }, { "answer": "strange", "label": "dropped" }], "since": 7, "payload": "p", "quiet": true }] }),
            _ => json!({}),
        })
    }

    /// F-SDK-2806 (test first): the small picture of a note travels as plain RGBA in the text answer of the door (no change of the tile ABI); an answer whose bytes do not fit
    /// its size, a note with no picture and a door that does not answer are none.
    #[test]
    fn the_small_picture_of_a_note_comes_as_plain_pixels_and_a_wrong_one_is_none() {
        let (mut p, log) = port(the_core);
        let img = p.picture("n1").expect("a picture");
        assert_eq!((img.width, img.height, img.data.as_slice()), (2, 1, &[255u8, 0, 0, 255, 0, 0, 255, 255][..]));
        assert!(log.borrow().iter().any(|l| l.starts_with("inbox.picture") && l.contains("n1")));
        assert!(p.picture("lies").is_none(), "bytes that do not fit the size are never handed on");
        assert!(p.picture("none").is_none(), "a note with no picture");
        fn down(_: &str, _: &Value) -> Result<Value, String> {
            Err("down".into())
        }
        assert!(port(down).0.picture("n1").is_none());
    }

    #[test]
    fn the_inbox_is_read_and_every_shape_reaches_the_app() {
        let (mut p, _log) = port(the_core);
        assert_eq!((p.now(), p.is_admin(), p.notice().as_deref()), (1_800_000_000, true, Some("Old notes were dropped.")));
        let n = p.notes();
        assert_eq!((n.len(), n[0].title.as_str(), n[0].flagged, n[0].link.as_ref().map(|l| l.app.as_str())), (1, "Disk almost full", true, Some("disks")));
        assert_eq!(p.level("system"), Level::Quiet);
        let t = p.tasks();
        assert_eq!((t[0].title.as_str(), t[0].priority, t[0].status, t[0].due), ("Pay the invoice", Priority::High, Status::Pending, Some(1_800_086_400)));
        let a = p.approvals();
        assert_eq!((a[0].tool.as_str(), a[0].risk, a[0].since), ("files_delete", "high", 1_799_999_880));
        assert_eq!(p.show_time(1), "2027-01-15 08:00");
        let q = p.browser_questions();
        assert_eq!((q[0].kind, q[0].domain.as_str(), q[0].quiet, q[0].choices.len()), (ConsentKind::Look, "example.org", true, 2), "a choice the app does not know is left out");
        assert_eq!(q[0].choices[0].answer, Answer::AllowSession);
        let s = p.secret_requests();
        assert_eq!((s[0].name.as_str(), s[0].kind.as_str()), ("deploy-key", "api_key"));
    }

    #[test]
    fn changes_are_encoded_for_the_core_and_its_refusals_are_the_sentences_shown() {
        let (mut p, log) = port(the_core);
        assert_eq!(p.mark_all_read().unwrap(), 3);
        assert_eq!(p.clear_read().unwrap(), 3);
        assert_eq!(p.mark_read("missing", true).unwrap_err(), "No such note.");
        assert!(p.flag("n1", true).is_ok() && p.snooze("n1", 5).is_ok() && p.delete("n1").is_ok() && p.set_level("system", Level::Off).is_ok());
        assert_eq!(p.parse_due("soon").unwrap_err(), "Write the date as 2026-12-31 or 2026-12-31 14:30.");
        assert_eq!(p.parse_due("").unwrap(), None);
        assert_eq!(p.parse_due("2027-01-15").unwrap(), Some(1_800_086_400));
        let t = p.add_task("Book flights", "", Some(5), Priority::Low).unwrap();
        assert_eq!(t.title, "Book flights");
        assert!(p.update_task("t1", TaskPatch { due: Some(None), ..TaskPatch::default() }).is_ok() && p.move_task("t1", Status::Done).is_ok() && p.delete_task("t1").is_ok());
        let d = p.decide("r1", "c1", true).unwrap();
        assert_eq!((d.call_id.as_str(), d.risk), ("c1", "low"), "a risk word it does not know reads as low");
        assert_eq!(p.trust_device("aa:bb").unwrap_err(), "The device watch is off.");
        assert!(p.add_calendar_event("Stand-up", 5, "").is_ok() && p.cancel_secret("s1").is_ok());
        assert_eq!(p.answer_secret("s1", "deploy-key", "hunter2").unwrap(), "deploy-key");
        assert!(p.answer_browser("q1", Answer::AllowSession).is_ok());
        let l = log.borrow();
        assert!(l.iter().any(|x| x.contains("inbox.add_task") && x.contains("\"priority\":\"low\"") && x.contains("\"due\":5")), "{l:?}");
        assert!(l.iter().any(|x| x.contains("inbox.move_task") && x.contains("\"status\":\"done\"")));
        assert!(l.iter().any(|x| x.contains("inbox.update_task") && x.contains("\"clear_due\":true") && !x.contains("\"due\"")), "clearing a date is said in words, not as a null");
        assert!(l.iter().any(|x| x.contains("inbox.answer_browser") && x.contains("allow_session")));
    }

    #[test]
    fn a_closed_door_gives_an_empty_inbox_and_words_for_every_change() {
        let (mut p, _) = port(|_, _| Err("unknown domain".into()));
        assert_eq!((p.now(), p.is_admin(), p.notice()), (0, false, None));
        assert!(p.notes().is_empty() && p.tasks().is_empty() && p.approvals().is_empty() && p.secret_requests().is_empty() && p.browser_questions().is_empty());
        assert_eq!(p.level("x"), Level::Show);
        assert_eq!(p.mark_all_read().unwrap_err(), UNAVAILABLE);
        assert_eq!(p.add_task("x", "", None, Priority::Normal).unwrap_err(), UNAVAILABLE);
        assert_eq!(p.decide("r", "c", false).unwrap_err(), UNAVAILABLE);
        assert_eq!(p.answer_secret("s", "n", "v").unwrap_err(), UNAVAILABLE);
        assert_eq!(p.answer_browser("q", Answer::Deny).unwrap_err(), UNAVAILABLE);
    }
}
