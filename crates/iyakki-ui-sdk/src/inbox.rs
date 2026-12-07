//! The INBOX port: what an SDK app needs to show what waits for a person (notifications, tasks and the tool calls of agent runs that wait for an answer) and to act on
//! it, and nothing else. The app never reads the inbox store, the clock, the calendar or the approval queue (the core rule): it asks the port, which knows the
//! signed-in person (the app never names them), and every change is a call that refuses in words. The note, task and approval shapes are the model crate's and the
//! facade's plain data, shared with the older INBOX tile. Due dates are typed as text and read by the port in the machine's time zone, so the app holds no calendar.
//!
//! [`MemInbox`] is the in-memory port for tests and the browser preview. Clones share one state: a test keeps a handle, hands the other to the app and changes what the
//! "inbox" holds while the app runs. Every audit line is written to `audit()`; the clock is `set_now`.

use std::cell::RefCell;
use std::rc::Rc;

pub use iyakki_inbox_model::{Item, Kind, Level, Link, Notification, Priority, Status, Task, TaskPatch};
pub use iyakki_tile_api::inbox::{Answer, ConsentChoice, ConsentKind, ConsentRequest, PendingApproval, SecretRequest};
pub use crate::canvas::Image;

pub trait InboxPort {
    /// The clock, in seconds since 1970 (a note's age, what is overdue).
    fn now(&mut self) -> i64;
    /// The person manages the system.
    fn is_admin(&mut self) -> bool;
    /// A line in the audit log for the signed-in person.
    fn audit(&mut self, action: &str, subject: &str);
    /// What was done to the file when it was opened (grouped, old notes dropped), said once.
    fn notice(&mut self) -> Option<String>;

    // ---- notifications
    fn notes(&mut self) -> Vec<Notification>;
    fn mark_read(&mut self, id: &str, read: bool) -> Result<(), String>;
    fn mark_all_read(&mut self) -> Result<usize, String>;
    fn flag(&mut self, id: &str, flagged: bool) -> Result<(), String>;
    fn snooze(&mut self, id: &str, until: i64) -> Result<(), String>;
    fn delete(&mut self, id: &str) -> Result<(), String>;
    fn clear_read(&mut self) -> Result<usize, String>;
    fn level(&mut self, source: &str) -> Level;
    fn set_level(&mut self, source: &str, level: Level) -> Result<(), String>;

    // ---- tasks (soonest due first)
    fn tasks(&mut self) -> Vec<Task>;
    /// Read a due date the person typed (`YYYY-MM-DD`, or with ` HH:MM`) in the machine's time zone; empty is no due date. A date alone is the end of that day.
    fn parse_due(&mut self, text: &str) -> Result<Option<i64>, String>;
    /// A time as the person types it back (`YYYY-MM-DD HH:MM`, local).
    fn show_time(&mut self, t: i64) -> String;
    fn add_task(&mut self, title: &str, notes: &str, due: Option<i64>, priority: Priority) -> Result<Task, String>;
    fn update_task(&mut self, id: &str, patch: TaskPatch) -> Result<Task, String>;
    fn move_task(&mut self, id: &str, status: Status) -> Result<Task, String>;
    fn delete_task(&mut self, id: &str) -> Result<(), String>;

    // ---- the tool calls that wait for an answer
    fn approvals(&mut self) -> Vec<PendingApproval>;
    fn decide(&mut self, run_id: &str, call_id: &str, approve: bool) -> Result<PendingApproval, String>;

    // ---- what a note can lead to (a port that has no calendar or no device watch says so in words)
    /// Add an event of an hour to the person's calendar (`start` as read by `parse_due`).
    fn add_calendar_event(&mut self, _title: &str, _start: i64, _notes: &str) -> Result<(), String> {
        Err("The calendar cannot be reached from this window.".into())
    }
    /// Trust the device with this hardware address (an administrator's act; the app checks `is_admin` first).
    fn trust_device(&mut self, _id: &str) -> Result<(), String> {
        Err("The device watch cannot be reached from this window.".into())
    }

    // ---- the small picture of a note (a motion event's thumbnail), decoded by the port: the app holds no decoder
    /// The picture of a note that has one (`has_picture`), as pixels the canvas draws; `None` when it cannot be read.
    fn picture(&mut self, _note_id: &str) -> Option<Image> {
        None
    }

    // ---- what the assistant asks that only the person can answer
    /// The secrets the assistant asked for (what for, the vault name suggested). The value is never part of a request.
    fn secret_requests(&mut self) -> Vec<SecretRequest> {
        Vec::new()
    }
    /// The person typed the secret: it goes straight to the vault under `name`, which is returned. The port must not log, audit or remember the value.
    fn answer_secret(&mut self, _id: &str, _name: &str, _value: &str) -> Result<String, String> {
        Err("The vault cannot be reached from this window.".into())
    }
    /// The person chose not to give the secret.
    fn cancel_secret(&mut self, _id: &str) -> Result<(), String> {
        Err("The vault cannot be reached from this window.".into())
    }
    /// The questions about the assistant in the person's browser (look, act, one step, hand-over, permission).
    fn browser_questions(&mut self) -> Vec<ConsentRequest> {
        Vec::new()
    }
    /// The person's answer to one of them (the waiting tool, the flows and the audit log are told by the port).
    fn answer_browser(&mut self, _id: &str, _answer: Answer) -> Result<(), String> {
        Err("The browser cannot be reached from this window.".into())
    }
}

struct Inner {
    now: i64,
    admin: bool,
    notes: Vec<Notification>,
    tasks: Vec<Task>,
    approvals: Vec<PendingApproval>,
    levels: Vec<(String, Level)>,
    audit: Vec<(String, String)>,
    notice: Option<String>,
    next_id: usize,
    fail: Option<String>,
    events: Vec<(String, i64, String)>,
    trusted: Vec<String>,
    secret_requests: Vec<SecretRequest>,
    vault: Vec<(String, String)>,
    questions: Vec<ConsentRequest>,
    answers: Vec<(String, Answer)>,
    pictures: Vec<(String, Image)>,
}

/// An in-memory inbox and account.
#[derive(Clone)]
pub struct MemInbox(Rc<RefCell<Inner>>);

/// 2026-11-28 12:00 (UTC), the demo's "now".
pub const DEMO_NOW: i64 = 1_795_867_200;

/// Days since 1970-01-01 of a civil date (the proleptic Gregorian calendar).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

impl MemInbox {
    pub fn empty() -> MemInbox {
        MemInbox(Rc::new(RefCell::new(Inner { now: DEMO_NOW, admin: false, notes: Vec::new(), tasks: Vec::new(), approvals: Vec::new(), levels: Vec::new(), audit: Vec::new(), notice: None, next_id: 1, fail: None, events: Vec::new(), trusted: Vec::new(), secret_requests: Vec::new(), vault: Vec::new(), questions: Vec::new(), answers: Vec::new(), pictures: Vec::new() })))
    }

    /// Four notes, three tasks and two tool calls that wait for an answer.
    pub fn demo() -> MemInbox {
        let m = MemInbox::empty();
        m.add_note(Kind::Warning, "Disk almost full", "The data disk has 3 GB left.", "system");
        m.add_note(Kind::Reminder, "Stand-up in 10 minutes", "", "calendar");
        m.add_note(Kind::Agent, "Run finished: summarise the audit log", "The summary is in your files.", "runs");
        m.add_note(Kind::Info, "Download finished", "report.pdf", "browser");
        {
            let mut i = m.0.borrow_mut();
            i.notes[2].read = true;
            i.notes[0].flagged = true;
        }
        let now = DEMO_NOW;
        m.add_task_full("Pay the invoice", "from the supplier", Some(now + 86_400), Priority::High, Status::Pending);
        m.add_task_full("Review the deploy notes", "", None, Priority::Normal, Status::Doing);
        m.add_task_full("Water the plants", "", Some(now - 3_600), Priority::Low, Status::Done);
        m.0.borrow_mut().approvals = vec![
            PendingApproval { run_id: "r1".into(), user: "ada".into(), prompt: "Tidy my downloads".into(), call_id: "c1".into(), tool: "files_delete".into(), summary: "Delete 12 files in Downloads".into(), detail: "report-old.pdf\nreport-older.pdf\n… 10 more".into(), risk: "high", since: now - 120 },
            PendingApproval { run_id: "r2".into(), user: "ada".into(), prompt: "Plan a trip".into(), call_id: "c2".into(), tool: "calendar_add".into(), summary: "Add Trip to Lisbon on 2026-12-12".into(), detail: String::new(), risk: "low", since: now - 30 },
        ];
        m
    }

    pub fn add_note(&self, kind: Kind, title: &str, body: &str, source: &str) -> String {
        let at = self.0.borrow().now - 60 * (self.0.borrow().next_id as i64 + 1);
        self.add_note_at(kind, title, body, source, None, at)
    }

    /// A note raised at `time`, pointing at `link` (an app and an item in it) when there is one.
    pub fn add_note_at(&self, kind: Kind, title: &str, body: &str, source: &str, link: Option<Link>, time: i64) -> String {
        let mut i = self.0.borrow_mut();
        let id = format!("n{}", i.next_id);
        i.next_id += 1;
        i.notes.push(Notification { id: id.clone(), time, kind, title: title.into(), body: body.into(), source: source.into(), link, read: false, flagged: false, snoozed_until: 0, group: String::new(), count: 1, plural: String::new(), items: Vec::new(), has_picture: false });
        id
    }

    pub fn add_task_full(&self, title: &str, notes: &str, due: Option<i64>, priority: Priority, status: Status) -> String {
        let mut i = self.0.borrow_mut();
        let id = format!("t{}", i.next_id);
        i.next_id += 1;
        let now = i.now;
        i.tasks.push(Task { id: id.clone(), title: title.into(), notes: notes.into(), due, priority, status, created_by: "user".into(), created: now, updated: now });
        id
    }

    /// Change the notes as they are kept (a test makes a group, a long list).
    pub fn change_notes(&self, f: impl FnOnce(&mut Vec<Notification>)) {
        f(&mut self.0.borrow_mut().notes);
    }

    /// The tool calls that wait for an answer, as the core lists them now.
    pub fn set_approvals(&self, v: Vec<PendingApproval>) {
        self.0.borrow_mut().approvals = v;
    }

    pub fn set_admin(&self, on: bool) {
        self.0.borrow_mut().admin = on;
    }

    pub fn set_now(&self, t: i64) {
        self.0.borrow_mut().now = t;
    }

    pub fn set_notice(&self, t: Option<&str>) {
        self.0.borrow_mut().notice = t.map(str::to_string);
    }

    /// Every change is refused with this sentence (the store cannot be written); `None` lets them through.
    pub fn fail_with(&self, why: Option<&str>) {
        self.0.borrow_mut().fail = why.map(str::to_string);
    }

    pub fn notes_now(&self) -> Vec<Notification> {
        self.0.borrow().notes.clone()
    }

    pub fn tasks_now(&self) -> Vec<Task> {
        self.0.borrow().tasks.clone()
    }

    pub fn approvals_now(&self) -> Vec<PendingApproval> {
        self.0.borrow().approvals.clone()
    }

    /// The calendar events the app added: `(title, start, notes)`.
    pub fn calendar_events(&self) -> Vec<(String, i64, String)> {
        self.0.borrow().events.clone()
    }

    /// The devices the app trusted.
    pub fn trusted_devices(&self) -> Vec<String> {
        self.0.borrow().trusted.clone()
    }

    /// The assistant asks for a secret (`kind`: password, api_key, token or other); the id of the request.
    pub fn add_secret_request(&self, name: &str, purpose: &str, kind: &str) -> String {
        let mut i = self.0.borrow_mut();
        let id = format!("s{}", i.next_id);
        i.next_id += 1;
        let since = i.now - 5;
        i.secret_requests.push(SecretRequest { id: id.clone(), user: "ada".into(), name: name.into(), purpose: purpose.into(), kind: kind.into(), since });
        id
    }

    /// What the vault holds now: `(name, value)`. Only a test reads it.
    pub fn vault(&self) -> Vec<(String, String)> {
        self.0.borrow().vault.clone()
    }

    /// Change the secret requests as they are kept (a test answers one "elsewhere").
    pub fn change_secret_requests(&self, f: impl FnOnce(&mut Vec<SecretRequest>)) {
        f(&mut self.0.borrow_mut().secret_requests);
    }

    /// Change the browser questions as they are kept.
    pub fn change_questions(&self, f: impl FnOnce(&mut Vec<ConsentRequest>)) {
        f(&mut self.0.borrow_mut().questions);
    }

    pub fn questions_now(&self) -> Vec<ConsentRequest> {
        self.0.borrow().questions.clone()
    }

    pub fn secret_requests_now(&self) -> Vec<SecretRequest> {
        self.0.borrow().secret_requests.clone()
    }

    /// The assistant asks the person a question about their browser.
    pub fn add_browser_question(&self, kind: ConsentKind, domain: &str, title: &str, text: &str, choices: &[(Answer, &str)]) -> String {
        let mut i = self.0.borrow_mut();
        let id = format!("q{}", i.next_id);
        i.next_id += 1;
        let since = i.now - 10;
        let choices = choices.iter().map(|(a, l)| ConsentChoice { answer: *a, label: (*l).into() }).collect();
        i.questions.push(ConsentRequest { id: id.clone(), user: "ada".into(), kind, domain: domain.into(), title: title.into(), text: text.into(), detail: String::new(), choices, since, payload: String::new(), quiet: false });
        id
    }

    /// The answers given to the browser questions: `(question id, answer)`.
    pub fn browser_answers(&self) -> Vec<(String, Answer)> {
        self.0.borrow().answers.clone()
    }

    /// Give a note a picture (the port decodes; the demo has pixels already).
    pub fn set_picture(&self, note_id: &str, img: Image) {
        let mut i = self.0.borrow_mut();
        i.pictures.retain(|p| p.0 != note_id);
        i.pictures.push((note_id.into(), img));
        if let Some(n) = i.notes.iter_mut().find(|n| n.id == note_id) {
            n.has_picture = true;
        }
    }

    pub fn audit_lines(&self) -> Vec<String> {
        self.0.borrow().audit.iter().map(|(a, s)| format!("{a} {s}")).collect()
    }

    fn check(&self) -> Result<(), String> {
        match self.0.borrow().fail.clone() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    fn note_mut<R>(&self, id: &str, f: impl FnOnce(&mut Notification) -> R) -> Result<R, String> {
        self.check()?;
        let mut i = self.0.borrow_mut();
        i.notes.iter_mut().find(|n| n.id == id).map(f).ok_or_else(|| "That note is not there any more.".to_string())
    }
}

impl InboxPort for MemInbox {
    fn picture(&mut self, note_id: &str) -> Option<Image> {
        self.0.borrow().pictures.iter().find(|p| p.0 == note_id).map(|p| p.1.clone())
    }

    fn secret_requests(&mut self) -> Vec<SecretRequest> {
        self.0.borrow().secret_requests.clone()
    }

    fn answer_secret(&mut self, id: &str, name: &str, value: &str) -> Result<String, String> {
        self.check()?;
        let mut i = self.0.borrow_mut();
        let at = i.secret_requests.iter().position(|r| r.id == id).ok_or_else(|| "That request is not waiting any more.".to_string())?;
        if name.trim().is_empty() || value.is_empty() {
            return Err("Give the secret a name and type its value.".into());
        }
        i.secret_requests.remove(at);
        i.vault.retain(|v| v.0 != name.trim());
        i.vault.push((name.trim().to_string(), value.to_string()));
        Ok(name.trim().to_string())
    }

    fn cancel_secret(&mut self, id: &str) -> Result<(), String> {
        self.check()?;
        let mut i = self.0.borrow_mut();
        let before = i.secret_requests.len();
        i.secret_requests.retain(|r| r.id != id);
        if i.secret_requests.len() == before {
            return Err("That request is not waiting any more.".into());
        }
        Ok(())
    }

    fn browser_questions(&mut self) -> Vec<ConsentRequest> {
        self.0.borrow().questions.clone()
    }

    fn answer_browser(&mut self, id: &str, answer: Answer) -> Result<(), String> {
        self.check()?;
        let mut i = self.0.borrow_mut();
        let at = i.questions.iter().position(|q| q.id == id).ok_or_else(|| "That question is not waiting any more.".to_string())?;
        if !i.questions[at].choices.iter().any(|c| c.answer == answer) {
            return Err("That is not one of the answers of this question.".into());
        }
        i.questions.remove(at);
        i.answers.push((id.to_string(), answer));
        Ok(())
    }

    fn add_calendar_event(&mut self, title: &str, start: i64, notes: &str) -> Result<(), String> {
        self.check()?;
        if title.trim().is_empty() {
            return Err("An event needs a title.".into());
        }
        self.0.borrow_mut().events.push((title.trim().into(), start, notes.into()));
        Ok(())
    }

    fn trust_device(&mut self, id: &str) -> Result<(), String> {
        self.check()?;
        self.0.borrow_mut().trusted.push(id.into());
        Ok(())
    }

    fn now(&mut self) -> i64 {
        self.0.borrow().now
    }

    fn is_admin(&mut self) -> bool {
        self.0.borrow().admin
    }

    fn audit(&mut self, action: &str, subject: &str) {
        self.0.borrow_mut().audit.push((action.to_string(), subject.to_string()));
    }

    fn notice(&mut self) -> Option<String> {
        self.0.borrow_mut().notice.take()
    }

    fn notes(&mut self) -> Vec<Notification> {
        let mut v = self.0.borrow().notes.clone();
        v.sort_by_key(|n| std::cmp::Reverse(n.time));
        v
    }

    fn mark_read(&mut self, id: &str, read: bool) -> Result<(), String> {
        self.note_mut(id, |n| n.read = read)
    }

    fn mark_all_read(&mut self) -> Result<usize, String> {
        self.check()?;
        let mut n = 0;
        for x in self.0.borrow_mut().notes.iter_mut().filter(|x| !x.read) {
            x.read = true;
            n += 1;
        }
        Ok(n)
    }

    fn flag(&mut self, id: &str, flagged: bool) -> Result<(), String> {
        self.note_mut(id, |n| n.flagged = flagged)
    }

    fn snooze(&mut self, id: &str, until: i64) -> Result<(), String> {
        self.note_mut(id, |n| n.snoozed_until = until)
    }

    fn delete(&mut self, id: &str) -> Result<(), String> {
        self.check()?;
        let mut i = self.0.borrow_mut();
        let before = i.notes.len();
        i.notes.retain(|n| n.id != id);
        if i.notes.len() == before {
            return Err("That note is not there any more.".into());
        }
        Ok(())
    }

    fn clear_read(&mut self) -> Result<usize, String> {
        self.check()?;
        let mut i = self.0.borrow_mut();
        let before = i.notes.len();
        i.notes.retain(|n| !n.read || n.flagged);
        Ok(before - i.notes.len())
    }

    fn level(&mut self, source: &str) -> Level {
        self.0.borrow().levels.iter().find(|l| l.0 == source).map_or(Level::Show, |l| l.1)
    }

    fn set_level(&mut self, source: &str, level: Level) -> Result<(), String> {
        self.check()?;
        let mut i = self.0.borrow_mut();
        i.levels.retain(|l| l.0 != source);
        i.levels.push((source.to_string(), level));
        Ok(())
    }

    fn tasks(&mut self) -> Vec<Task> {
        let mut v = self.0.borrow().tasks.clone();
        v.sort_by_key(|t| t.due.unwrap_or(i64::MAX));
        v
    }

    fn parse_due(&mut self, text: &str) -> Result<Option<i64>, String> {
        let s = text.trim();
        if s.is_empty() {
            return Ok(None);
        }
        let bad = || "Type the date as YYYY-MM-DD, or YYYY-MM-DD HH:MM.".to_string();
        let (date, time) = match s.split_once(' ') {
            Some((d, t)) => (d, Some(t)),
            None => (s, None),
        };
        let p: Vec<i64> = date.split('-').map(|x| x.parse::<i64>().map_err(|_| bad())).collect::<Result<_, _>>()?;
        let [y, m, d] = p[..] else { return Err(bad()) };
        if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
            return Err(bad());
        }
        let day = days_from_civil(y, m, d) * 86_400;
        match time {
            None => Ok(Some(day + 86_399)),
            Some(t) => {
                let (h, mi) = t.split_once(':').ok_or_else(bad)?;
                let (h, mi) = (h.parse::<i64>().map_err(|_| bad())?, mi.parse::<i64>().map_err(|_| bad())?);
                if !(0..24).contains(&h) || !(0..60).contains(&mi) {
                    return Err(bad());
                }
                Ok(Some(day + h * 3600 + mi * 60))
            }
        }
    }

    fn show_time(&mut self, t: i64) -> String {
        let (y, m, d) = civil_from_days(t.div_euclid(86_400));
        let s = t.rem_euclid(86_400);
        format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", s / 3600, s % 3600 / 60)
    }

    fn add_task(&mut self, title: &str, notes: &str, due: Option<i64>, priority: Priority) -> Result<Task, String> {
        self.check()?;
        if title.trim().is_empty() {
            return Err("A task needs a title.".into());
        }
        let id = self.add_task_full(title.trim(), notes, due, priority, Status::Pending);
        Ok(self.0.borrow().tasks.iter().find(|t| t.id == id).cloned().unwrap_or_else(|| unreachable!()))
    }

    fn update_task(&mut self, id: &str, patch: TaskPatch) -> Result<Task, String> {
        self.check()?;
        let mut i = self.0.borrow_mut();
        let now = i.now;
        let t = i.tasks.iter_mut().find(|t| t.id == id).ok_or_else(|| "That task is not there any more.".to_string())?;
        if let Some(x) = patch.title {
            if x.trim().is_empty() {
                return Err("A task needs a title.".into());
            }
            t.title = x;
        }
        if let Some(x) = patch.notes {
            t.notes = x;
        }
        if let Some(x) = patch.due {
            t.due = x;
        }
        if let Some(x) = patch.priority {
            t.priority = x;
        }
        if let Some(x) = patch.status {
            t.status = x;
        }
        t.updated = now;
        Ok(t.clone())
    }

    fn move_task(&mut self, id: &str, status: Status) -> Result<Task, String> {
        self.update_task(id, TaskPatch { status: Some(status), ..Default::default() })
    }

    fn delete_task(&mut self, id: &str) -> Result<(), String> {
        self.check()?;
        let mut i = self.0.borrow_mut();
        let before = i.tasks.len();
        i.tasks.retain(|t| t.id != id);
        if i.tasks.len() == before {
            return Err("That task is not there any more.".into());
        }
        Ok(())
    }

    fn approvals(&mut self) -> Vec<PendingApproval> {
        self.0.borrow().approvals.clone()
    }

    fn decide(&mut self, run_id: &str, call_id: &str, _approve: bool) -> Result<PendingApproval, String> {
        self.check()?;
        let mut i = self.0.borrow_mut();
        let at = i.approvals.iter().position(|a| a.run_id == run_id && a.call_id == call_id).ok_or_else(|| "That question is not waiting any more.".to_string())?;
        Ok(i.approvals.remove(at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_calendar_and_the_device_watch_are_kept_by_the_memory_port_and_a_port_without_them_says_so() {
        let mut m = MemInbox::empty();
        m.add_calendar_event("Dentist", DEMO_NOW, "card").unwrap();
        assert_eq!(m.calendar_events(), vec![("Dentist".to_string(), DEMO_NOW, "card".to_string())]);
        assert!(m.add_calendar_event("  ", DEMO_NOW, "").is_err());
        m.trust_device("aa:01").unwrap();
        assert_eq!(m.trusted_devices(), vec!["aa:01".to_string()]);
        m.fail_with(Some("read-only"));
        assert_eq!(m.trust_device("aa:02").unwrap_err(), "read-only");
        // a port that does not override them refuses in words
        struct Bare;
        impl InboxPort for Bare {
            fn now(&mut self) -> i64 { 0 }
            fn is_admin(&mut self) -> bool { false }
            fn audit(&mut self, _: &str, _: &str) {}
            fn notice(&mut self) -> Option<String> { None }
            fn notes(&mut self) -> Vec<Notification> { vec![] }
            fn mark_read(&mut self, _: &str, _: bool) -> Result<(), String> { Ok(()) }
            fn mark_all_read(&mut self) -> Result<usize, String> { Ok(0) }
            fn flag(&mut self, _: &str, _: bool) -> Result<(), String> { Ok(()) }
            fn snooze(&mut self, _: &str, _: i64) -> Result<(), String> { Ok(()) }
            fn delete(&mut self, _: &str) -> Result<(), String> { Ok(()) }
            fn clear_read(&mut self) -> Result<usize, String> { Ok(0) }
            fn level(&mut self, _: &str) -> Level { Level::Show }
            fn set_level(&mut self, _: &str, _: Level) -> Result<(), String> { Ok(()) }
            fn tasks(&mut self) -> Vec<Task> { vec![] }
            fn parse_due(&mut self, _: &str) -> Result<Option<i64>, String> { Ok(None) }
            fn show_time(&mut self, _: i64) -> String { String::new() }
            fn add_task(&mut self, _: &str, _: &str, _: Option<i64>, _: Priority) -> Result<Task, String> { Err("no".into()) }
            fn update_task(&mut self, _: &str, _: TaskPatch) -> Result<Task, String> { Err("no".into()) }
            fn move_task(&mut self, _: &str, _: Status) -> Result<Task, String> { Err("no".into()) }
            fn delete_task(&mut self, _: &str) -> Result<(), String> { Ok(()) }
            fn approvals(&mut self) -> Vec<PendingApproval> { vec![] }
            fn decide(&mut self, _: &str, _: &str, _: bool) -> Result<PendingApproval, String> { Err("no".into()) }
        }
        let mut b = Bare;
        assert_eq!(b.add_calendar_event("x", 0, "").unwrap_err(), "The calendar cannot be reached from this window.");
        assert_eq!(b.trust_device("a").unwrap_err(), "The device watch cannot be reached from this window.");
        assert!(b.picture("n").is_none() && b.secret_requests().is_empty() && b.browser_questions().is_empty());
        assert_eq!(b.answer_secret("s", "n", "v").unwrap_err(), "The vault cannot be reached from this window.");
        assert_eq!(b.cancel_secret("s").unwrap_err(), "The vault cannot be reached from this window.");
        assert_eq!(b.answer_browser("q", Answer::Deny).unwrap_err(), "The browser cannot be reached from this window.");
    }

    #[test]
    fn the_memory_port_keeps_secrets_in_the_vault_only_and_answers_questions_with_their_own_choices() {
        let mut m = MemInbox::empty();
        let s = m.add_secret_request("svc.nas", "NAS password", "password");
        assert_eq!(m.secret_requests().len(), 1);
        assert!(m.answer_secret(&s, "svc.nas", "").is_err(), "an empty value is not stored");
        assert_eq!(m.answer_secret(&s, " svc.nas ", "pw").unwrap(), "svc.nas");
        assert_eq!(m.vault(), vec![("svc.nas".to_string(), "pw".to_string())]);
        assert!(m.audit_lines().is_empty(), "the port writes no audit line of its own and never the value");
        assert!(m.answer_secret(&s, "svc.nas", "pw").is_err() && m.cancel_secret(&s).is_err());
        let q = m.add_browser_question(ConsentKind::Look, "a.example", "Look?", "", &[(Answer::Allow, "Allow"), (Answer::Deny, "Deny")]);
        assert!(m.answer_browser(&q, Answer::Block).is_err(), "only the question's own answers");
        m.answer_browser(&q, Answer::Deny).unwrap();
        assert_eq!(m.browser_answers(), vec![(q.clone(), Answer::Deny)]);
        assert!(m.answer_browser(&q, Answer::Deny).is_err());
        // a picture is the port's: none until one is given; giving one marks the note
        let n = m.add_note(Kind::Info, "Motion", "", "cameras");
        assert!(m.picture(&n).is_none());
        m.set_picture(&n, Image { format: crate::canvas::ImageFormat::Rgba, width: 1, height: 1, seq: 1, data: std::sync::Arc::new(vec![1, 2, 3, 255]) });
        assert!(m.picture(&n).is_some() && m.notes()[0].has_picture);
    }

    #[test]
    fn the_dates_the_person_types_are_read_and_shown_back() {
        let mut m = MemInbox::empty();
        assert_eq!(m.parse_due("").unwrap(), None);
        let t = m.parse_due("2026-11-28 12:00").unwrap().unwrap();
        assert_eq!(t, DEMO_NOW);
        assert_eq!(m.show_time(t), "2026-11-28 12:00");
        assert_eq!(m.parse_due("2026-11-28").unwrap().unwrap(), DEMO_NOW - 12 * 3600 + 86_399);
        assert!(m.parse_due("tomorrow").unwrap_err().contains("YYYY-MM-DD"));
        assert!(m.parse_due("2026-13-01").is_err() && m.parse_due("2026-11-28 25:00").is_err());
    }

    #[test]
    fn notes_tasks_and_approvals_change_and_a_refusal_changes_nothing() {
        let mut m = MemInbox::demo();
        assert_eq!((m.notes().len(), m.tasks().len(), m.approvals().len()), (4, 3, 2));
        assert_eq!(m.mark_all_read().unwrap(), 3);
        assert_eq!(m.clear_read().unwrap(), 3, "the flagged one stays");
        assert_eq!(m.notes().len(), 1);
        let t = m.add_task("Call Sam", "", None, Priority::Normal).unwrap();
        assert_eq!(m.move_task(&t.id, Status::Doing).unwrap().status, Status::Doing);
        assert!(m.decide("r1", "c1", true).is_ok() && m.decide("r1", "c1", true).is_err());
        m.fail_with(Some("the store is read-only"));
        assert_eq!(m.delete_task(&t.id), Err("the store is read-only".to_string()));
        assert_eq!(m.tasks().len(), 4);
    }
}
