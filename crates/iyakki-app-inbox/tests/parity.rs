//! Parity of the SDK INBOX app with the older tile (`iyakki-tile-inbox`, F-SDK-2491): both are driven over the SAME kind of store (the older tile through a thin adapter
//! over `MemInbox`, the new app over `MemInbox` itself, each with its own copy of the demo data, the way RAG's and MESH's parity tests do it) with the same keys; after
//! every key the page, the notifications (title, read, flagged), the tasks (title, state, priority), the number of approvals waiting and the audit lines are compared.
//! The pictures are compared by eye (the migration template). This file goes away with the older tile.

use iyakki_app_inbox::{InboxApp, Page, ID};
use iyakki_inbox_model::{Level, Notification, Priority, Status, Task, TaskPatch, TaskSort};
use iyakki_tile_api::calendar::{AlarmOccurrence, Added, Alarm, CalendarSource, Local, Occurrence, Repeat};
use iyakki_tile_api::inbox::{Answer, ConsentRequest, PendingApproval, SecretRequest};
use iyakki_tile_inbox::{InboxApp as OldApp, InboxPort as OldPort, Page as OldPage};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Mods, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::inbox::{InboxPort, MemInbox};
use iyakki_ui_sdk::look::Look;
use iyakki_uikit::tilekit::Pixmap;
use iyakki_uikit::ui::{Event, Key};

/// A calendar that is not used by the scenarios (a note's "add to calendar" is a later key): every call answers what a machine without events answers.
struct NoCalendar;

impl CalendarSource for NoCalendar {
    fn local(&self, unix: i64) -> Local {
        let days = unix.div_euclid(86_400);
        let (year, month, day) = iyakki_tile_api::calendar::civil(days);
        let s = unix.rem_euclid(86_400);
        Local { year, month, day, hour: (s / 3600) as u32, minute: ((s % 3600) / 60) as u32, second: (s % 60) as u32, weekday: (days + 4).rem_euclid(7) as u32, offset: 0, abbrev: "UTC".into() }
    }
    fn local_to_unix(&self, y: i64, m: u32, d: u32, hh: u32, mm: u32, ss: u32) -> i64 {
        iyakki_tile_api::calendar::days_from_civil(y, m, d) * 86_400 + i64::from(hh) * 3600 + i64::from(mm) * 60 + i64::from(ss)
    }
    fn events_in(&self, _u: &str, _f: i64, _t: i64) -> Vec<Occurrence> {
        vec![]
    }
    fn alarms_in(&self, _u: &str, _f: i64, _t: i64) -> Vec<AlarmOccurrence> {
        vec![]
    }
    fn add_event(&self, _u: &str, _t: &str, _s: i64, _m: u32, _a: bool, _r: Repeat, _n: &str, _b: &str, _rm: Option<u32>) -> Result<Added, String> {
        Err("no calendar in this test".into())
    }
    fn remove_event(&self, _u: &str, _i: &str) -> Result<(), String> {
        Err("no calendar in this test".into())
    }
    fn alarms(&self, _u: &str) -> Vec<Alarm> {
        vec![]
    }
    fn add_alarm(&self, _u: &str, _l: &str, _h: u32, _m: u32, _d: u8, _n: i64, _b: &str) -> Result<Alarm, String> {
        Err("no calendar in this test".into())
    }
    fn remove_alarm(&self, _u: &str, _i: &str) -> Result<(), String> {
        Err("no calendar in this test".into())
    }
    fn set_alarm_enabled(&self, _u: &str, _i: &str, _o: bool, _n: i64) -> Result<(), String> {
        Err("no calendar in this test".into())
    }
    fn next_alarm(&self, _u: &str, _n: i64) -> Option<AlarmOccurrence> {
        None
    }
}

/// The older tile's port over the same in-memory store the new app gets (a clone shares the state).
struct Old(MemInbox);

impl OldPort for Old {
    fn user(&self) -> String {
        "ada".into()
    }
    fn is_admin(&self) -> bool {
        true
    }
    fn audit(&self, action: &str, subject: &str) {
        self.0.clone().audit(action, subject);
    }
    fn maintain(&self, _u: &str, _now: i64) -> Result<(), String> {
        Ok(())
    }
    fn take_notice(&self, _u: &str) -> Option<String> {
        None
    }
    fn list(&self, _u: &str) -> Vec<Notification> {
        self.0.clone().notes()
    }
    fn picture(&self, _u: &str, _id: &str) -> Option<Vec<u8>> {
        None
    }
    fn mark_read(&self, _u: &str, id: &str, read: bool) -> Result<(), String> {
        self.0.clone().mark_read(id, read)
    }
    fn mark_all_read(&self, _u: &str) -> Result<usize, String> {
        self.0.clone().mark_all_read()
    }
    fn flag(&self, _u: &str, id: &str, flagged: bool) -> Result<(), String> {
        self.0.clone().flag(id, flagged)
    }
    fn snooze(&self, _u: &str, id: &str, until: i64) -> Result<(), String> {
        self.0.clone().snooze(id, until)
    }
    fn level(&self, _u: &str, source: &str) -> Level {
        self.0.clone().level(source)
    }
    fn set_level(&self, _u: &str, source: &str, level: Level) -> Result<(), String> {
        self.0.clone().set_level(source, level)
    }
    fn delete(&self, _u: &str, id: &str) -> Result<(), String> {
        self.0.clone().delete(id)
    }
    fn clear_read(&self, _u: &str) -> Result<usize, String> {
        self.0.clone().clear_read()
    }
    fn tasks(&self, _u: &str, _sort: TaskSort) -> Vec<Task> {
        self.0.clone().tasks()
    }
    fn add_task(&self, _u: &str, title: &str, notes: &str, due: Option<i64>, priority: Priority, _by: &str, _now: i64) -> Result<Task, String> {
        self.0.clone().add_task(title, notes, due, priority)
    }
    fn update_task(&self, _u: &str, id: &str, patch: TaskPatch, _now: i64) -> Result<Task, String> {
        self.0.clone().update_task(id, patch)
    }
    fn move_task(&self, _u: &str, id: &str, status: Status, _now: i64) -> Result<Task, String> {
        self.0.clone().move_task(id, status)
    }
    fn delete_task(&self, _u: &str, id: &str) -> Result<(), String> {
        self.0.clone().delete_task(id)
    }
    fn calendar(&self) -> Box<dyn CalendarSource + '_> {
        Box::new(NoCalendar)
    }
    fn secret_pending(&self, _u: &str) -> Vec<SecretRequest> {
        vec![]
    }
    fn secret_get(&self, _u: &str, _id: &str) -> Option<SecretRequest> {
        None
    }
    fn answer_secret_request(&self, _u: &str, _id: &str, _name: &str, _value: &str) -> Result<String, String> {
        Err("no vault in this test".into())
    }
    fn cancel_secret_request(&self, _u: &str, _id: &str) -> Result<(), String> {
        Err("no vault in this test".into())
    }
    fn consent_pending(&self, _u: &str) -> Vec<ConsentRequest> {
        vec![]
    }
    fn consent_get(&self, _u: &str, _id: &str) -> Option<ConsentRequest> {
        None
    }
    fn consent_answer(&self, _r: &ConsentRequest, _a: Answer) -> Result<(), String> {
        Err("no browser in this test".into())
    }
    fn devwatch_trust(&self, _mac: &str) -> bool {
        false
    }
    fn approvals(&self, _u: &str) -> Vec<PendingApproval> {
        self.0.clone().approvals()
    }
    fn decide_approval(&self, _u: &str, run_id: &str, call_id: &str, approve: bool) -> Result<PendingApproval, String> {
        self.0.clone().decide(run_id, call_id, approve)
    }
    fn decode_thumb(&self, _jpeg: &[u8]) -> Option<Pixmap> {
        None
    }
}

#[derive(Clone, Copy, Debug)]
enum K {
    Ch(char),
    Down,
    Up,
    Right,
}

struct Pair {
    old_mem: MemInbox,
    new_mem: MemInbox,
    old_port: Old,
    old: OldApp,
    new: Host<InboxApp>,
}

fn pair() -> Pair {
    let (old_mem, new_mem) = (MemInbox::demo(), MemInbox::demo());
    let old_port = Old(old_mem.clone());
    let old = OldApp::with_port(&old_port);
    let new = Host::new(InboxApp::new(Box::new(new_mem.clone())), Look::default(), Arrangement::single(1200, 800), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    let mut p = Pair { old_mem, new_mem, old_port, old, new };
    p.new.event(&UiEvent::Tick);
    p
}

impl Pair {
    fn press(&mut self, k: K) {
        let (ok, uk) = match k {
            K::Ch(c) => (Key::Char(c), UiKey::Char(c)),
            K::Down => (Key::Down, UiKey::Down),
            K::Up => (Key::Up, UiKey::Up),
            K::Right => (Key::Right, UiKey::Right),
        };
        self.old.handle_with(&Event::Key(ok), &self.old_port);
        self.new.key(uk, Mods::NONE);
        self.old.handle_with(&Event::Tick, &self.old_port);
        self.new.event(&UiEvent::Tick);
    }

    /// What each shows, written the same way.
    fn same(&mut self, step: &str) {
        let page = match self.old.page() {
            OldPage::Notifications => Page::Notifications,
            OldPage::Tasks => Page::Tasks,
            OldPage::Approvals => Page::Approvals,
        };
        assert_eq!(page, self.new.app.page(), "{step}: the page");
        let notes = |v: &[Notification]| v.iter().map(|n| (n.title.clone(), n.read, n.flagged)).collect::<Vec<_>>();
        assert_eq!(notes(self.old.notifications()), notes(self.new.app.notifications()), "{step}: the notifications");
        let tasks = |v: &[Task]| v.iter().map(|t| (t.title.clone(), t.status, t.priority)).collect::<Vec<_>>();
        let mut old_tasks = tasks(self.old.task_rows());
        let mut new_tasks = tasks(self.new.app.task_rows());
        // the order inside a state is the store's; the groups are compared as sets of rows so a different sort inside a group is not a failure of parity
        old_tasks.sort_by(|a, b| a.0.cmp(&b.0));
        new_tasks.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(old_tasks, new_tasks, "{step}: the tasks");
        assert_eq!(self.old.approval_rows().len(), self.new.app.approval_rows().len(), "{step}: the approvals waiting");
        // the audit lines are compared line by line, except a delete: the older tile writes the sentence it says ("Deleted.", "Task deleted.") as the line's subject, in one
        // action `inbox.delete`, and the new app writes the title in `inbox.delete` or `inbox.task.delete` (KI-3935). Both must have written the same number of them.
        let is_delete = |l: &String| l.starts_with("inbox.delete") || l.starts_with("inbox.task.delete") || l.starts_with("inbox.clear_read");
        let (old_all, new_all) = (self.old_mem.audit_lines(), self.new_mem.audit_lines());
        let rest = |v: &[String]| v.iter().filter(|l| !is_delete(l)).cloned().collect::<Vec<_>>();
        assert_eq!(rest(&old_all), rest(&new_all), "{step}: what was written to the audit log");
        assert_eq!(old_all.iter().filter(|l| is_delete(l)).count(), new_all.iter().filter(|l| is_delete(l)).count(), "{step}: how many deletes were written to the audit log");
    }
}

#[test]
fn the_pages_open_the_same_notes_in_the_same_order_and_a_note_is_read_and_flagged_the_same_way() {
    let mut p = pair();
    p.same("opened");
    p.press(K::Ch('2'));
    p.same("tasks");
    p.press(K::Ch('3'));
    p.same("approvals");
    p.press(K::Ch('1'));
    p.press(K::Ch('r'));
    p.same("the first note read or unread");
    p.press(K::Down);
    p.press(K::Ch('f'));
    p.same("the second note flagged");
    p.press(K::Ch('f'));
    p.same("and unflagged");
    p.press(K::Up);
    p.press(K::Ch('r'));
    p.same("the first note back");
}

#[test]
fn a_note_is_deleted_only_after_a_yes_and_all_read_and_clear_read_do_the_same() {
    let mut p = pair();
    let before = p.new.app.notifications().len();
    p.press(K::Ch('d'));
    p.press(K::Ch('n'));
    p.same("asked first, a no keeps it");
    assert_eq!(p.new.app.notifications().len(), before);
    p.press(K::Ch('d'));
    p.press(K::Ch('y'));
    p.same("deleted after a yes");
    assert_eq!(p.new.app.notifications().len(), before - 1);
    // KI-3935: the one place the two differ in what they write down: the older tile's subject is its own sentence, the new app's is the title of what was deleted
    assert!(p.old_mem.audit_lines().iter().any(|l| l == "inbox.delete Deleted."), "{:?}", p.old_mem.audit_lines());
    assert!(p.new_mem.audit_lines().iter().any(|l| l.starts_with("inbox.delete ") && !l.ends_with("Deleted.")), "{:?}", p.new_mem.audit_lines());
    p.press(K::Ch('A'));
    p.same("all read");
    p.press(K::Ch('X'));
    p.press(K::Ch('y'));
    p.same("the read ones cleared after a yes");
}

#[test]
fn a_task_moves_on_changes_priority_is_dropped_and_deleted_after_a_yes_the_same_way() {
    let mut p = pair();
    p.press(K::Ch('2'));
    p.press(K::Right);
    p.same("the first task moved to the next state");
    p.press(K::Ch('p'));
    p.same("its priority changed");
    p.press(K::Down);
    p.press(K::Ch('x'));
    p.same("the second task dropped");
    p.press(K::Ch('d'));
    p.press(K::Ch('n'));
    p.same("a delete answered no");
    p.press(K::Ch('d'));
    p.press(K::Ch('y'));
    p.same("a delete answered yes");
}

#[test]
fn an_approval_is_decided_with_a_yes_the_same_way() {
    let mut p = pair();
    p.press(K::Ch('3'));
    let waiting = p.new.app.approval_rows().len();
    assert!(waiting > 0, "the demo has tool calls waiting");
    p.press(K::Ch('y'));
    p.same("the first approval approved");
    assert_eq!(p.new.app.approval_rows().len(), waiting - 1);
    assert_eq!(p.old_mem.approvals_now().len(), p.new_mem.approvals_now().len(), "both stores lost the same call");
}
