//! INBOX as an SDK app (migration of the native tile to the UI SDK, owner decision 2026-11-26): what wants a person's attention, in three pages. **Notifications**
//! (read, flag, snooze, delete, mute a source, mark all read, clear the read ones), **Tasks** (a small to-do list the assistants can add to: pending, doing, done; new,
//! edit, move, priority, drop, delete, a filter) and **Approvals** (tool calls that agent runs wait to do: approve or reject each one on its own, with a reason).
//! As `UiApp` over an [`InboxPort`]; it does what the INBOX tile (`iyakki-tile-inbox`) does for these pages.
//!
//! * The app reads no store, clock or calendar: the port knows the person, reads due dates in the machine's time zone and refuses in words. Approvals are never
//!   bundled: there is no "approve all" for tool calls. A delete and "clear every read note" are asked in a Material dialog first.
//! * A task and a rejection are edited in Material form dialogs; the details of an approval open in a dialog.
//!
//! Also here (F-SDK-1600): a group of notes opens its own list (newest first; clear the group, mute its source, trust or ignore new devices), "add to the calendar" for a
//! note (a Material form), trusting the devices of a new-devices note (administrators), and the app's chat tools (`tool_specs`).
//!
//! Also here (F-SDK-1002, F-SDK-1003): the small pictures of motion notes (the port decodes them; the app draws pixels), and among the approvals the **secrets the assistant
//! asked for** (typed by the person in a masked private form, straight to the vault by the port: the value is held only by the form, is never in a status line, an audit line,
//! a tool answer or the chat, and the form is emptied when it closes) and the **questions about the assistant in the person's browser** (look, act, one step, hand-over, a
//! flow's permission: a Material dialog with the question's own answers). Only the person answers those two kinds; no chat tool does.
//!
//! The Tasks page opens each group of tasks with a heading (the state and how many), as the older tile does (F-SDK-2492). Not in this app: a WASM tile.
//! Every colour is the Look's, every size the skin's; every list scrolls by wheel, trackpad, a finger and keys.

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{contain, fit, Canvas, Hit, Image, Role, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::hitclip::HitClip;
use iyakki_ui_sdk::inbox::{Answer, ConsentKind, ConsentRequest, InboxPort, Kind, MemInbox, Notification, PendingApproval, Priority, Status, Task, TaskPatch};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::tabs::TabStrip;
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::{Radius, Space};
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

#[cfg(feature = "tile")]
pub mod core_port;
#[cfg(all(target_arch = "wasm32", feature = "tile"))]
mod guest;

/// `tile.wasm`: the wasm32 build of this app (`cargo build --release --lib --target wasm32-unknown-unknown -p iyakki-app-inbox --features tile`, recorded in
/// `tile.wasm.sha256`), the module the browser host serves as the INBOX tile (F-SDK-2485). `tests/wasm32_guest.rs` builds it again and checks it behaves.
#[cfg(not(target_arch = "wasm32"))]
pub const TILE_WASM: &[u8] = include_bytes!("../tile.wasm");

/// The capabilities the tile asks for (the same as `tile_caps` in `app.toml`): the browser tile host serves the `inbox` domain (`tileinbox.rs`) and the dock.
pub const TILE_CAPS: [&str; 2] = ["inbox", "dock"];

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "inbox";

/// The colour of the tile: the Look's amber (the older tile's orange), so no colour is written here.
pub fn accent(th: &Theme) -> [u8; 4] {
    th.amber
}

pub const HINT: &str = "Tab or 1-3 pages · ↑↓ choose · Enter open · r read · f flag · s snooze · d delete · m mute · c calendar · A all read · X clear read · Esc back";

/// Every key and click, one per line (the help popup).
pub const HELP: [&str; 9] = [
    "INBOX shows what wants your attention: notifications, a small task list and the tool calls that assistants wait to do.",
    "Tab / Shift+Tab or 1 to 3 · Notifications, Tasks, Approvals      Up / Down · choose a row      Esc · back",
    "Notifications · Enter opens what it points at (and counts it read; a group opens its list), r read or unread, f flag, s snooze an hour, d delete (asks), m show / quiet / off for its source, c add to the calendar, t trust the new devices of a note (administrators), A mark all read, X clear every read note (flagged ones stay)",
    "Tasks · n new, e edit, Enter or Right next state (pending, doing, done), Left back, p priority, x drop, d delete (asks), f filter all / open / done",
    "Approvals · y approve, n reject (with an optional reason), Enter shows what exactly will change; every call is decided on its own, there is no approve all",
    "A due date is typed as YYYY-MM-DD, or YYYY-MM-DD HH:MM; a date alone means the end of that day.",
    "A snoozed note is hidden for an hour and comes back by itself.",
    "A note that points at something opens that app (the shell does it).",
    "Every change is written to the audit log.",
];

// ---- action numbers (a hit region's action)
const A_TABS: u32 = 10;
const A_READ: u32 = 40;
const A_FLAG: u32 = 41;
const A_SNOOZE: u32 = 42;
const A_DELETE: u32 = 43;
const A_OPEN: u32 = 44;
const A_ALL_READ: u32 = 45;
const A_CLEAR_READ: u32 = 46;
const A_MUTE: u32 = 47;
const A_NEW: u32 = 50;
const A_EDIT: u32 = 51;
const A_NEXT: u32 = 52;
const A_PREV: u32 = 53;
const A_PRIORITY: u32 = 54;
const A_DROP: u32 = 55;
const A_FILTER: u32 = 56;
const A_CAL: u32 = 57;
const A_TRUST: u32 = 58;
const A_IGNORE: u32 = 59;
const A_CLEAR_GROUP: u32 = 63;
const A_CLOSE_GROUP: u32 = 64;
const A_APPROVE: u32 = 60;
const A_REJECT: u32 = 61;
const A_DETAILS: u32 = 62;
const A_DISMISS: u32 = 65;
const A_SCROLL: u32 = 70;
const A_FORM: u32 = 600;
const A_CONFIRM: u32 = 2000;
const A_DETAIL: u32 = 2100;
const A_QUESTION: u32 = 2200;
/// A row of the open list is `A_ROW + i`.
const A_ROW: u32 = 100;

// ---- named proportions
const BOTH_SIDES: f32 = 2.0;
/// The width of the coloured bar at the left of a row, in text sizes.
const BAR_EM: f32 = 0.3;
/// How tall a note's small picture is, in text sizes (its box is square; the picture keeps its shape inside).
const THUMB_EM: f32 = 4.0;
/// The longest a purpose is in the audit line of a refused secret.
const SECRET_AUDIT_CHARS: usize = 120;
/// An hour, in seconds (how long a snooze lasts).
const SNOOZE_SECS: i64 = 3600;
/// The host's heartbeat milliseconds between two readings of the inbox.
const REFRESH_MS: u64 = 500;
/// The longest summary of an approval that is written to the audit line.
const AUDIT_CHARS: usize = 160;
/// The longest reason of a rejection that is written to the audit line.
const REASON_CHARS: usize = 200;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Notifications,
    Tasks,
    Approvals,
}

const PAGES: [(Page, &str); 3] = [(Page::Notifications, "Notifications"), (Page::Tasks, "Tasks"), (Page::Approvals, "Approvals")];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filter {
    All,
    Open,
    Done,
}

impl Filter {
    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "all",
            Filter::Open => "open",
            Filter::Done => "done",
        }
    }
    pub fn next(self) -> Filter {
        match self {
            Filter::All => Filter::Open,
            Filter::Open => Filter::Done,
            Filter::Done => Filter::All,
        }
    }
}

/// What a Material question is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Confirmed {
    Note(String),
    Task(String),
    ClearRead,
}

enum Edit {
    /// A new task (`None`) or the task with this id.
    Task(Option<String>),
    /// An event of the calendar made from a note; the text is the note's body.
    Calendar(String),
    Reject(PendingApproval),
    /// The private form of a secret request (its id): the value is typed here and goes nowhere but the vault.
    Secret(String),
}

fn index_of(p: Page) -> usize {
    match p {
        Page::Notifications => 0,
        Page::Tasks => 1,
        Page::Approvals => 2,
    }
}

pub struct InboxApp {
    /// The port has been asked for the inbox (a deferred app does it at its first heartbeat).
    loaded: bool,
    port: Box<dyn InboxPort>,
    page: Page,
    notes: Vec<Notification>,
    tasks: Vec<Task>,
    approvals: Vec<PendingApproval>,
    sel: [usize; 3],
    filter: Filter,
    snoozed: usize,
    status: Option<(String, bool)>,
    request: Option<(String, String)>,
    form: Option<(Edit, ModalForm)>,
    confirm: Option<(Confirmed, Dialog)>,
    detail: Option<(PendingApproval, Dialog)>,
    /// A question about the person's browser, with the dialog that asks it.
    question: Option<(ConsentRequest, Dialog)>,
    /// F-SDK-811b: the cards after their answer, drawn until their exit is over; `now` is the host clock of the last event or frame.
    fading: Vec<Dialog>,
    now: u64,
    /// The small pictures of the notes that have one, read once (`None`: it could not be read).
    thumbs: std::collections::HashMap<String, Option<Image>>,
    tabs: TabStrip,
    scroll: ScrollArea,
    /// The note whose group is open (its notes are the rows), and the chosen row (newest first).
    group: Option<String>,
    gsel: usize,
    /// Where each row of the open list was drawn last frame (top, height).
    tops: Vec<(f32, f32)>,
    last_ms: Option<u64>,
}

fn ago(now: i64, t: i64) -> String {
    let d = (now - t).max(0);
    match d {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", d / 60),
        3600..=86_399 => format!("{} h ago", d / 3600),
        _ => format!("{} d ago", d / 86_400),
    }
}

impl InboxApp {
    /// The app over a port; the inbox is read once now.
    pub fn new(port: Box<dyn InboxPort>) -> InboxApp {
        let mut a = InboxApp::deferred(port);
        a.load();
        a
    }

    /// Read what the file says about itself (said once) and the inbox, now.
    fn load(&mut self) {
        self.loaded = true;
        if let Some(m) = self.port.notice() {
            self.say(m, true);
        }
        self.reload();
    }

    /// The app over a port that is not asked yet: the first heartbeat reads the inbox. A WASM tile starts like this, because its door to the core opens
    /// with the first event, not while the module is being made.
    pub fn deferred(port: Box<dyn InboxPort>) -> InboxApp {
        let labels: Vec<&str> = PAGES.iter().map(|p| p.1).collect();
        InboxApp {
            loaded: false,
            port,
            page: Page::Notifications,
            notes: vec![],
            tasks: vec![],
            approvals: vec![],
            sel: [0; 3],
            filter: Filter::All,
            snoozed: 0,
            status: None,
            request: None,
            form: None,
            confirm: None,
            detail: None,
            question: None,
            fading: Vec::new(),
            now: 0,
            thumbs: std::collections::HashMap::new(),
            tabs: TabStrip::tabs(A_TABS, &labels),
            scroll: ScrollArea::new(A_SCROLL),
            group: None,
            gsel: 0,
            tops: Vec::new(),
            last_ms: None,
        }
    }

    /// An app over an empty inbox: what a host shows before it has the core.
    pub fn empty() -> InboxApp {
        InboxApp::new(Box::new(MemInbox::empty()))
    }

    // ---- what a test reads
    pub fn page(&self) -> Page {
        self.page
    }
    pub fn notifications(&self) -> &[Notification] {
        &self.notes
    }
    pub fn task_rows(&self) -> &[Task] {
        &self.tasks
    }
    pub fn approval_rows(&self) -> &[PendingApproval] {
        &self.approvals
    }
    pub fn selected(&self) -> usize {
        if self.group.is_some() { self.gsel } else { self.sel[index_of(self.page)] }
    }
    /// The id of the note whose group is open.
    pub fn open_group(&self) -> Option<&str> {
        self.group.as_deref()
    }
    /// The notes of the open group, newest first.
    pub fn group_lines(&self) -> Vec<String> {
        self.group_note().map(|n| n.items.iter().rev().map(|i| i.text.clone()).collect()).unwrap_or_default()
    }
    fn group_note(&self) -> Option<&Notification> {
        let id = self.group.as_deref()?;
        self.notes.iter().find(|n| n.id == id)
    }
    pub fn filter(&self) -> Filter {
        self.filter
    }
    pub fn snoozed(&self) -> usize {
        self.snoozed
    }
    pub fn status(&self) -> Option<&(String, bool)> {
        self.status.as_ref()
    }
    pub fn confirming(&self) -> Option<&Confirmed> {
        self.confirm.as_ref().map(|c| &c.0)
    }
    pub fn in_form(&self) -> bool {
        self.form.is_some()
    }
    pub fn form_error(&self) -> Option<String> {
        self.form.as_ref().and_then(|(_, f)| f.error().map(String::from))
    }
    pub fn details_open(&self) -> bool {
        self.detail.is_some()
    }
    pub fn set_field(&mut self, i: usize, text: &str) {
        if let Some((_, f)) = self.form.as_mut() {
            f.set_value(i, text);
        }
    }
    /// Choose option `n` of choice field `i` of the open form (the priority of a task).
    pub fn set_choice(&mut self, i: usize, n: usize) {
        if let Some((_, f)) = self.form.as_mut() {
            f.set_choice(i, n);
        }
    }
    /// The option field `i` of the open form is on (0 when it is not a choice field).
    pub fn form_choice(&self, i: usize) -> usize {
        self.form.as_ref().map_or(0, |(_, f)| f.choice_of(i))
    }
    /// What field `i` of the open form holds now.
    pub fn form_value(&self, i: usize) -> String {
        self.form.as_ref().map(|(_, f)| f.value(i)).unwrap_or_default()
    }
    pub fn submit_form(&mut self) {
        self.form_done(FormEvent::Submit);
    }

    fn say(&mut self, text: impl Into<String>, ok: bool) {
        self.status = Some((text.into(), ok));
    }

    /// Read everything again (after an action, and about twice a second).
    pub fn reload(&mut self) {
        let now = self.port.now();
        let all = self.port.notes();
        self.snoozed = all.iter().filter(|n| n.is_snoozed(now)).count();
        self.notes = all.into_iter().filter(|n| !n.is_snoozed(now)).collect();
        // grouped Pending, Doing, Done, Dropped; soonest due first inside a group
        let group = |s: Status| match s {
            Status::Pending => 0,
            Status::Doing => 1,
            Status::Done => 2,
            Status::Dropped => 3,
        };
        let filter = self.filter;
        let mut t = self.port.tasks();
        t.retain(|t| match filter {
            Filter::All => true,
            Filter::Open => t.status.is_open(),
            Filter::Done => !t.status.is_open(),
        });
        t.sort_by_key(|t| group(t.status));
        self.tasks = t;
        let mut asked: Vec<PendingApproval> = Vec::new();
        // what the assistant asked that only the person can answer comes first, as rows of their own kind
        for r in self.port.secret_requests() {
            let summary = format!("Enter a {} for \u{201c}{}\u{201d}. It goes straight into your vault as {} and the assistant never sees it.", r.kind.replace('_', " "), r.purpose, r.name);
            asked.push(PendingApproval { run_id: "vault".into(), user: r.user.clone(), prompt: format!("needs a secret: {}", r.purpose), call_id: r.id, tool: "vault_request".into(), summary, detail: String::new(), risk: "low", since: r.since });
        }
        for r in self.port.browser_questions() {
            asked.push(PendingApproval { run_id: "browser".into(), user: r.user.clone(), prompt: r.title.clone(), call_id: r.id.clone(), tool: "browser_consent".into(), summary: question_summary(&r), detail: r.detail.clone(), risk: "medium", since: r.since });
        }
        asked.append(&mut self.port.approvals());
        self.approvals = asked;
        // the small pictures of the notes that have one (a motion event's thumbnail), read once
        let with_picture: std::collections::BTreeSet<String> = self.notes.iter().filter(|n| n.has_picture).map(|n| n.id.clone()).collect();
        self.thumbs.retain(|k, _| with_picture.contains(k));
        for id in with_picture {
            if !self.thumbs.contains_key(&id) {
                let img = self.port.picture(&id).filter(|i| i.check().is_ok());
                self.thumbs.insert(id, img);
            }
        }
        if self.group.is_some() && self.group_note().is_none() {
            self.group = None;
        }
        self.gsel = self.gsel.min(self.group_note().map_or(0, |n| n.items.len().saturating_sub(1)));
        let lens = [self.notes.len(), self.tasks.len(), self.approvals.len()];
        for (i, n) in lens.into_iter().enumerate() {
            self.sel[i] = self.sel[i].min(n.saturating_sub(1));
        }
    }

    pub fn goto(&mut self, p: Page) {
        self.page = p;
        self.group = None;
        self.status = None;
        self.scroll.to_top();
        self.tops.clear();
        self.tabs.set_selected(index_of(p));
    }

    fn step(&mut self, d: i32) {
        let i = index_of(self.page) as i32;
        self.goto(PAGES[(i + d).rem_euclid(PAGES.len() as i32) as usize].0);
    }

    fn list_len(&self) -> usize {
        if let Some(n) = self.group_note() {
            return n.items.len();
        }
        match self.page {
            Page::Notifications => self.notes.len(),
            Page::Tasks => self.tasks.len(),
            Page::Approvals => self.approvals.len(),
        }
    }

    pub fn choose(&mut self, i: usize) {
        let at = i.min(self.list_len().saturating_sub(1));
        if self.group.is_some() {
            self.gsel = at;
        } else {
            self.sel[index_of(self.page)] = at;
        }
        if let Some(&(top, h)) = self.tops.get(at) {
            self.scroll.ensure_visible(top, h);
        }
    }

    pub fn note(&self) -> Option<&Notification> {
        self.notes.get(self.sel[0])
    }
    pub fn task(&self) -> Option<&Task> {
        self.tasks.get(self.sel[1])
    }
    pub fn approval(&self) -> Option<&PendingApproval> {
        self.approvals.get(self.sel[2])
    }

    // ---- notifications
    /// Open what the chosen note points at (and count it read).
    pub fn open_note(&mut self) {
        let Some(n) = self.note().cloned() else { return };
        if n.is_group() {
            // a group opens its list; looking at it counts as reading it
            let _ = self.port.mark_read(&n.id, true);
            self.port.audit("inbox.open", &format!("{}: {}", n.kind.name(), n.title));
            self.group = Some(n.id);
            self.gsel = 0;
            self.status = None;
            self.scroll.to_top();
            self.tops.clear();
            self.reload();
            return;
        }
        let _ = self.port.mark_read(&n.id, true);
        self.port.audit("inbox.open", &format!("{}: {}", n.kind.name(), n.title));
        match &n.link {
            Some(l) if !l.app.is_empty() && l.app != "inbox" => self.request = Some((l.app.clone(), l.id.clone())),
            _ => self.say("This note has nothing to open.", true),
        }
        self.reload();
    }

    /// Open what the chosen line of the open group points at (a device, a run) in the app the group's link names.
    pub fn open_group_item(&mut self) {
        let Some(n) = self.group_note().cloned() else { return };
        let len = n.items.len();
        let item = len.checked_sub(1 + self.gsel).and_then(|i| n.items.get(i)).cloned();
        match (n.link.as_ref().filter(|l| !l.app.is_empty() && l.app != "inbox"), item) {
            (Some(l), Some(it)) => {
                self.request = Some((l.app.clone(), it.id));
                self.group = None;
            }
            _ => self.say("This line has nothing to open.", true),
        }
    }

    pub fn close_group(&mut self) {
        self.group = None;
        self.scroll.to_top();
        self.tops.clear();
    }

    /// The note the keys of the page act on: the open group, or the chosen row.
    fn acting_note(&self) -> Option<Notification> {
        self.group_note().or_else(|| self.note()).cloned()
    }

    /// Trust the devices of a new-devices note (they stop being new) and mark it read. Administrators only.
    pub fn trust_devices(&mut self, n: &Notification) {
        if n.kind != Kind::Device {
            return self.say("Only a note about new devices can trust them.", false);
        }
        if !self.port.is_admin() {
            return self.say("Only an administrator can trust devices.", false);
        }
        let macs: Vec<String> = if n.items.is_empty() { n.link.iter().map(|l| l.id.clone()).collect() } else { n.items.iter().map(|i| i.id.clone()).collect() };
        let mut trusted = 0;
        let mut why = String::new();
        for m in macs.iter().filter(|m| !m.is_empty()) {
            match self.port.trust_device(m) {
                Ok(()) => trusted += 1,
                Err(e) => why = e,
            }
        }
        if trusted == 0 && !why.is_empty() {
            return self.say(why, false);
        }
        let _ = self.port.mark_read(&n.id, true);
        self.port.audit("inbox.trust_devices", &trusted.to_string());
        self.say(format!("Trusted {trusted} device{}.", if trusted == 1 { "" } else { "s" }), true);
        self.group = None;
        self.reload();
    }

    /// Mark a note read and trust nothing (a new-devices note the person does not want to act on).
    pub fn ignore_note(&mut self, n: &Notification) {
        match self.port.mark_read(&n.id, true) {
            Ok(()) => {
                self.port.audit("inbox.ignore", &n.title);
                self.say("Ignored: marked as read, nothing trusted.", true);
                self.group = None;
            }
            Err(e) => self.say(e, false),
        }
        self.reload();
    }

    /// The form that makes an event of the calendar from a note.
    pub fn calendar_form(&mut self, n: &Notification) {
        if n.kind == Kind::Reminder {
            // a reminder already is a calendar item: open it
            let _ = self.port.mark_read(&n.id, true);
            self.request = Some(("calendar".into(), n.link.as_ref().map(|l| l.id.clone()).unwrap_or_default()));
            self.reload();
            return;
        }
        let next_day = self.port.now() + 86_400;
        let tomorrow = self.port.show_time(next_day);
        let date = tomorrow.split(' ').next().unwrap_or_default().to_string();
        let f = ModalForm::new(A_FORM, "Add to the calendar").with_submit("Add").text("Title", &n.title, "the event's name").text("Date", &date, "YYYY-MM-DD").text("Starts at", "09:00", "HH:MM").required();
        self.form = Some((Edit::Calendar(n.body.clone()), f));
    }

    fn submit_calendar(&mut self, form: &ModalForm, notes: &str) -> Result<(), String> {
        let start = self.port.parse_due(&format!("{} {}", form.value(1).trim(), form.value(2).trim()))?.ok_or("Type the date and the time.")?;
        self.port.add_calendar_event(&form.value(0), start, notes)?;
        self.port.audit("inbox.calendar", &form.value(0));
        Ok(())
    }

    /// One of the keys of the Notifications page by its letter (`A` and `X` act on the whole inbox).
    pub fn note_action(&mut self, k: char) {
        let now = self.port.now();
        if k == 'A' {
            match self.port.mark_all_read() {
                Ok(n) => {
                    self.port.audit("inbox.read_all", &n.to_string());
                    self.say(format!("Marked {n} as read."), true);
                }
                Err(e) => self.say(e, false),
            }
            self.reload();
            return;
        }
        if k == 'X' {
            self.ask(Confirmed::ClearRead);
            return;
        }
        let Some(n) = self.acting_note() else { return };
        let r = match k {
            'm' => return self.mute_source(&n),
            't' => return self.trust_devices(&n),
            'i' => return self.ignore_note(&n),
            'c' => return self.calendar_form(&n),
            'g' => return self.ask(Confirmed::Note(n.id.clone())),
            'r' => self.port.mark_read(&n.id, !n.read).map(|_| self.port.audit("inbox.read", &n.title)),
            'f' => self.port.flag(&n.id, !n.flagged).map(|_| self.port.audit(if n.flagged { "inbox.unflag" } else { "inbox.flag" }, &n.title)),
            's' => self.port.snooze(&n.id, now + SNOOZE_SECS).map(|_| {
                self.port.audit("inbox.snooze", &n.title);
                self.say("Snoozed for an hour.", true);
            }),
            'd' => return self.ask(Confirmed::Note(n.id.clone())),
            _ => return,
        };
        if let Err(e) = r {
            self.say(e, false);
        }
        self.reload();
    }

    /// Show, then Quiet (panel only), then Off, then Show again, for the source of the chosen note.
    pub fn mute_source(&mut self, n: &Notification) {
        if n.source.is_empty() {
            return self.say("This note has no source to mute.", false);
        }
        let next = self.port.level(&n.source).next();
        match self.port.set_level(&n.source, next) {
            Ok(()) => {
                self.port.audit("inbox.level", &format!("{} {}", n.source, next.name()));
                self.say(format!("{}: {}. Press m again to change it, or use Settings \u{2192} Notifications.", n.source, next.label()), true);
            }
            Err(e) => self.say(e, false),
        }
        self.reload();
    }

    // ---- tasks
    fn task_form(&mut self, t: Option<&Task>) -> ModalForm {
        let due = t.and_then(|t| t.due).map(|d| self.port.show_time(d)).unwrap_or_default();
        let pr = t.map_or(Priority::Normal, |t| t.priority).name();
        ModalForm::new(A_FORM, if t.is_some() { "Edit task" } else { "New task" })
            .with_submit("Save")
            .text("Title", t.map_or("", |t| t.title.as_str()), "what needs doing?")
            .text("Due", &due, "YYYY-MM-DD or YYYY-MM-DD HH:MM, empty for none")
            // F-SDK-2493: a choice (Left and Right change it), not a word to type; to undo, go back to `.text("Priority", pr, "low, normal or high")`
            .choice("Priority", &["low", "normal", "high"], [Priority::Low, Priority::Normal, Priority::High].iter().position(|p| p.name() == pr).unwrap_or(1), "Left and Right change it")
            .text("Notes", t.map_or("", |t| t.notes.as_str()), "optional")
    }

    pub fn new_task(&mut self) {
        let f = self.task_form(None);
        self.form = Some((Edit::Task(None), f));
    }

    pub fn edit_task(&mut self) {
        let Some(t) = self.task().cloned() else { return };
        let f = self.task_form(Some(&t));
        self.form = Some((Edit::Task(Some(t.id.clone())), f));
    }

    /// One of the keys of the Tasks page.
    pub fn task_action(&mut self, k: UiKey) {
        if k == UiKey::Char('n') {
            return self.new_task();
        }
        if k == UiKey::Char('f') {
            self.filter = self.filter.next();
            self.sel[1] = 0;
            self.reload();
            return;
        }
        let Some(t) = self.task().cloned() else { return };
        let moved = |me: &mut InboxApp, to: Status| me.port.move_task(&t.id, to);
        let r: Result<String, String> = match k {
            UiKey::Enter | UiKey::Right if t.status.is_open() => moved(self, t.status.next()).map(|n| format!("\u{201c}{}\u{201d} is now {}.", n.title, n.status.name())),
            UiKey::Left => moved(self, if t.status == Status::Dropped { Status::Pending } else { t.status.prev() }).map(|n| format!("\u{201c}{}\u{201d} is now {}.", n.title, n.status.name())),
            UiKey::Char('x') => moved(self, Status::Dropped).map(|n| format!("Dropped \u{201c}{}\u{201d}.", n.title)),
            UiKey::Char('p') => self.port.update_task(&t.id, TaskPatch { priority: Some(t.priority.cycle()), ..Default::default() }).map(|n| format!("Priority of \u{201c}{}\u{201d}: {}.", n.title, n.priority.name())),
            UiKey::Char('e') => return self.edit_task(),
            UiKey::Char('d') => return self.ask(Confirmed::Task(t.id.clone())),
            _ => return,
        };
        match r {
            Ok(m) => {
                self.port.audit("inbox.task", &format!("{}: {}", t.title, m));
                self.say(m, true);
            }
            Err(e) => self.say(e, false),
        }
        self.reload();
        // the row moves to another group when its state changes: keep the selection on the same task
        if let Some(i) = self.tasks.iter().position(|x| x.id == t.id) {
            self.sel[1] = i;
        }
    }

    fn submit_task(&mut self, form: &ModalForm, edit: &Option<String>) -> Result<(), String> {
        let due = self.port.parse_due(&form.value(1))?;
        let pr = [Priority::Low, Priority::Normal, Priority::High].get(form.choice_of(2)).copied().ok_or("The priority is low, normal or high.")?;
        match edit {
            Some(id) => {
                self.port.update_task(id, TaskPatch { title: Some(form.value(0)), notes: Some(form.value(3)), due: Some(due), priority: Some(pr), status: None })?;
                self.port.audit("inbox.task.edit", &form.value(0));
            }
            None => {
                self.port.add_task(&form.value(0), &form.value(3), due, pr)?;
                self.port.audit("inbox.task.add", &form.value(0));
            }
        }
        Ok(())
    }

    // ---- approvals
    pub fn ask_reject(&mut self) {
        let Some(a) = self.approval().cloned() else { return };
        if is_secret(&a) || is_browser(&a) {
            return self.decide_asked(&a, false);
        }
        let f = ModalForm::new(A_FORM, &format!("Reject {}", a.tool)).with_submit("Reject").with_note(&a.summary).text("Reason", "", "optional: what to do instead");
        self.form = Some((Edit::Reject(a), f));
    }

    pub fn open_details(&mut self) {
        let Some(a) = self.approval().cloned() else { return };
        let mut text = format!("{}\n\nAsked in: {}\nRisk: {}", a.summary, a.prompt, a.risk);
        if !a.detail.is_empty() {
            text = format!("{text}\n\n{}", a.detail);
        }
        let dlg = Dialog::notice(A_DETAIL, &format!("Approval details · {}", a.tool), &text);
        self.detail = Some((a, dlg));
    }

    /// Decide one tool call on its own.
    pub fn decide(&mut self, a: &PendingApproval, approve: bool, reason: &str) {
        if is_browser(a) || is_secret(a) {
            return self.decide_asked(a, approve);
        }
        match self.port.decide(&a.run_id, &a.call_id, approve) {
            Ok(_) => {
                let what = format!("{}: {}", a.tool, a.summary.chars().take(AUDIT_CHARS).collect::<String>());
                let detail = if approve || reason.is_empty() { what } else { format!("{what} (reason: {})", reason.chars().take(REASON_CHARS).collect::<String>()) };
                self.port.audit(if approve { "inbox.approve" } else { "inbox.reject" }, &detail);
                self.say(if approve { format!("Approved {}.", a.tool) } else { format!("Rejected {}.", a.tool) }, true);
            }
            Err(e) => self.say(e, false),
        }
        self.reload();
    }

    /// A secret request or a browser question: "yes" opens what the person answers in (the private form, the question's dialog); "no" says no.
    fn decide_asked(&mut self, a: &PendingApproval, approve: bool) {
        if is_secret(a) {
            if approve {
                return self.open_secret(a);
            }
            match self.port.cancel_secret(&a.call_id) {
                Ok(()) => {
                    self.port.audit("inbox.reject", &format!("vault_request: {}", a.prompt.chars().take(SECRET_AUDIT_CHARS).collect::<String>()));
                    self.say("Cancelled; the assistant was told you chose not to.", true);
                }
                Err(e) => self.say(e, false),
            }
            return self.reload();
        }
        let Some(r) = self.port.browser_questions().into_iter().find(|r| r.id == a.call_id) else {
            self.say("That question is not waiting any more.", false);
            return self.reload();
        };
        if approve {
            return self.open_question(r);
        }
        // "no" is the question's own refusal (Deny, or Not now for a permission); a hand-over has none and is answered in its dialog
        match no_answer(&r) {
            Some(ans) => self.answer_question(&r, ans),
            None => self.open_question(r),
        }
    }

    /// Open the private form of a secret request: a vault name and the masked value.
    pub fn open_secret(&mut self, a: &PendingApproval) {
        let Some(r) = self.port.secret_requests().into_iter().find(|r| r.id == a.call_id) else {
            self.say("That request is not waiting any more.", false);
            return self.reload();
        };
        let f = ModalForm::new(A_FORM, &format!("Enter secret: {}", r.purpose))
            .with_submit("Store in vault")
            .with_note("Typed here, it goes straight into your vault. The assistant never sees it, and it is not written in any log.")
            .text("Vault name", &r.name, "what to call it in the vault")
            .required()
            .secret("Secret", "type it here")
            .required();
        self.form = Some((Edit::Secret(r.id), f));
    }

    fn submit_secret(&mut self, form: &mut ModalForm, id: &str) -> Result<(), String> {
        let name = form.value(0);
        let stored = {
            let value = form.raw(1);
            self.port.answer_secret(id, &name, &value)?
        };
        // the audit line says that a secret with this name was stored, never the value
        self.port.audit("vault.user.set", &stored);
        self.say(format!("Stored as uvault:{stored}."), true);
        Ok(())
    }

    /// Open the dialog of a browser question with the question's own answers.
    pub fn open_question(&mut self, r: ConsentRequest) {
        let mut text = if r.kind == ConsentKind::Look { "The assistant wants to read and take pictures of the pages you have open on this site, and to scroll them. It will not click or type.".to_string() } else { r.text.clone() };
        if !r.detail.is_empty() && r.kind != ConsentKind::Step {
            text = format!("{text}\n\n{}", r.detail);
        }
        let labels: Vec<&str> = r.choices.iter().map(|c| c.label.as_str()).collect();
        let d = Dialog::new(A_QUESTION, &r.title, &text, &labels);
        self.question = Some((r, d));
    }

    fn answer_question(&mut self, r: &ConsentRequest, ans: Answer) {
        match self.port.answer_browser(&r.id, ans) {
            Ok(()) => self.say(if Some(ans) == no_answer(r) { "Said no; the assistant was told.".to_string() } else { "Answered; the assistant was told.".to_string() }, true),
            Err(e) => self.say(e, false),
        }
        self.reload();
    }

    fn drop_question(&mut self) {
        if let Some((_, d)) = self.question.take() {
            self.fade(d);
        }
    }

    fn question_event(&mut self, ev: &UiEvent) {
        let r = match (ev, self.question.as_mut().map(|c| &mut c.1)) {
            (UiEvent::Action(a), Some(d)) if d.owns(*a) => d.action(*a),
            (UiEvent::Key(UiKey::Char(c @ '1'..='4')), Some(d)) => d.action(A_QUESTION + 1 + (*c as u32 - '1' as u32)),
            (UiEvent::Key(k), Some(d)) => d.key(*k),
            (UiEvent::KeyMod(k, m), Some(d)) => d.key_mod(*k, m.shift),
            (UiEvent::Wheel(n), Some(d)) => {
                d.wheel(*n);
                DialogEvent::None
            }
            (UiEvent::Pointer(p), Some(d)) => {
                d.pointer(p);
                DialogEvent::None
            }
            _ => DialogEvent::None,
        };
        let Some((req, _)) = self.question.clone() else { return };
        match r {
            DialogEvent::Button(i) => {
                if let Some(c) = req.choices.get(i) {
                    self.drop_question();
                    self.answer_question(&req, c.answer);
                }
            }
            DialogEvent::Cancel | DialogEvent::Answer(_) => {
                self.drop_question();
                if let Some(ans) = no_answer(&req) {
                    self.answer_question(&req, ans);
                }
            }
            DialogEvent::None => {}
        }
    }

    // ---- the forms and the questions
    fn ask(&mut self, what: Confirmed) {
        let (title, text, label) = match &what {
            Confirmed::Note(id) => {
                let n = self.notes.iter().find(|n| &n.id == id);
                let t = n.map(|n| n.title.clone()).unwrap_or_default();
                match n.filter(|n| n.is_group()) {
                    Some(g) if self.group.is_some() => ("Clear this group?", format!("Clear this group: {} notifications (\u{201c}{t}\u{201d})?", g.count.max(g.items.len() as u32)), "Clear"),
                    _ => ("Delete this note?", format!("Delete \u{201c}{t}\u{201d}?"), "Delete"),
                }
            }
            Confirmed::Task(id) => {
                let t = self.tasks.iter().find(|n| &n.id == id).map(|n| n.title.clone()).unwrap_or_default();
                ("Delete this task?", format!("Delete the task \u{201c}{t}\u{201d}?"), "Delete")
            }
            Confirmed::ClearRead => ("Clear the read notes?", "Remove every notification you have read (flagged ones stay)?".to_string(), "Clear"),
        };
        self.confirm = Some((what, Dialog::ask(A_CONFIRM, title, &text, label, true)));
    }

    /// An answered card starts its exit and is kept until `view` finds it closed.
    fn fade(&mut self, d: Dialog) {
        // no running clock (0): no transition, the card is dropped at once
        if self.now > 0 {
            d.dismiss(self.now);
            self.fading.push(d);
        }
    }

    fn drop_confirm(&mut self) -> Option<Confirmed> {
        let (what, d) = self.confirm.take()?;
        self.fade(d);
        Some(what)
    }

    pub fn run_confirmed(&mut self) {
        let Some(what) = self.drop_confirm() else { return };
        let r = match &what {
            Confirmed::Note(id) => {
                let t = self.notes.iter().find(|n| &n.id == id).map(|n| n.title.clone()).unwrap_or_default();
                self.port.delete(id).map(|_| {
                    self.port.audit("inbox.delete", &t);
                    self.say("Deleted.", true);
                    self.group = None;
                })
            }
            Confirmed::Task(id) => {
                let t = self.tasks.iter().find(|n| &n.id == id).map(|n| n.title.clone()).unwrap_or_default();
                self.port.delete_task(id).map(|_| {
                    self.port.audit("inbox.task.delete", &t);
                    self.say("Task deleted.", true);
                })
            }
            Confirmed::ClearRead => self.port.clear_read().map(|n| {
                self.port.audit("inbox.clear_read", &n.to_string());
                self.say(format!("Removed {n} read notification{}.", if n == 1 { "" } else { "s" }), true);
            }),
        };
        if let Err(e) = r {
            self.say(e, false);
        }
        self.reload();
    }

    fn form_done(&mut self, e: FormEvent) {
        match e {
            FormEvent::Cancel => {
                if let Some((_, f)) = self.form.as_mut() {
                    f.clear_secrets();
                }
                self.form = None;
            }
            FormEvent::Submit => {
                let Some((edit, mut form)) = self.form.take() else { return };
                match edit {
                    Edit::Secret(id) => match self.submit_secret(&mut form, &id) {
                        Ok(()) => {
                            form.clear_secrets();
                            self.reload();
                        }
                        Err(e) => {
                            form.set_error(Some(&e));
                            self.form = Some((Edit::Secret(id), form));
                        }
                    },
                    Edit::Task(id) => match self.submit_task(&form, &id) {
                        Ok(()) => {
                            self.say(if id.is_some() { "Task saved." } else { "Task added." }, true);
                            self.reload();
                        }
                        Err(e) => {
                            form.set_error(Some(&e));
                            self.form = Some((Edit::Task(id), form));
                        }
                    },
                    Edit::Calendar(notes) => match self.submit_calendar(&form, &notes) {
                        Ok(()) => self.say("Added to the calendar.", true),
                        Err(e) => {
                            form.set_error(Some(&e));
                            self.form = Some((Edit::Calendar(notes), form));
                        }
                    },
                    Edit::Reject(a) => self.decide(&a, false, &form.value(0)),
                }
            }
            _ => {}
        }
    }

    fn form_event(&mut self, ev: &UiEvent) {
        let Some((_, form)) = self.form.as_mut() else { return };
        let r = match ev {
            UiEvent::Action(a) if form.owns(*a) => form.action(*a),
            UiEvent::Key(k) => form.key(*k),
            UiEvent::KeyMod(k, m) => form.key_mod(*k, m.shift),
            UiEvent::Text(t) => form.text_in(t),
            UiEvent::Wheel(n) => {
                form.wheel(*n);
                FormEvent::None
            }
            _ => FormEvent::None,
        };
        self.form_done(r);
    }

    fn confirm_event(&mut self, ev: &UiEvent) {
        match ev {
            UiEvent::Key(UiKey::Char('y')) | UiEvent::Key(UiKey::Enter) => return self.run_confirmed(),
            UiEvent::Key(UiKey::Char('n')) => {
                self.drop_confirm();
                return;
            }
            _ => {}
        }
        let r = match (ev, self.confirm.as_mut().map(|c| &mut c.1)) {
            (UiEvent::Action(a), Some(d)) if d.owns(*a) => d.action(*a),
            (UiEvent::Key(k), Some(d)) => d.key(*k),
            (UiEvent::KeyMod(k, m), Some(d)) => d.key_mod(*k, m.shift),
            (UiEvent::Pointer(p), Some(d)) => {
                d.pointer(p);
                DialogEvent::None
            }
            _ => DialogEvent::None,
        };
        match r {
            DialogEvent::Answer(id) if id == "confirm" => self.run_confirmed(),
            DialogEvent::Answer(_) | DialogEvent::Cancel => {
                self.drop_confirm();
            }
            _ => {}
        }
    }

    fn detail_event(&mut self, ev: &UiEvent) {
        let r = match (ev, self.detail.as_mut().map(|c| &mut c.1)) {
            (UiEvent::Action(a), Some(d)) if d.owns(*a) => d.action(*a),
            (UiEvent::Key(k), Some(d)) => d.key(*k),
            (UiEvent::Wheel(n), Some(d)) => {
                d.wheel(*n);
                DialogEvent::None
            }
            (UiEvent::Pointer(p), Some(d)) => {
                d.pointer(p);
                DialogEvent::None
            }
            _ => DialogEvent::None,
        };
        if !matches!(r, DialogEvent::None) {
            if let Some((_, d)) = self.detail.take() {
                self.fade(d);
            }
        }
    }

    fn group_event(&mut self, ev: &UiEvent) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc | UiKey::Left | UiKey::Char('q')) | UiEvent::Action(A_CLOSE_GROUP) => self.close_group(),
            UiEvent::Key(UiKey::Enter) | UiEvent::Action(A_OPEN) => self.open_group_item(),
            UiEvent::Key(UiKey::Char(c @ ('t' | 'i' | 'g' | 'm'))) => self.note_action(*c),
            UiEvent::Action(A_TRUST) => self.note_action('t'),
            UiEvent::Action(A_IGNORE) => self.note_action('i'),
            UiEvent::Action(A_CLEAR_GROUP) => self.note_action('g'),
            UiEvent::Action(A_MUTE) => self.note_action('m'),
            UiEvent::Action(A_DISMISS) => self.status = None,
            UiEvent::Action(a) if (A_ROW..A_ROW + self.list_len() as u32).contains(a) => {
                let i = (*a - A_ROW) as usize;
                if i == self.gsel {
                    self.open_group_item();
                } else {
                    self.choose(i);
                }
            }
            UiEvent::Key(UiKey::Up) => self.choose(self.gsel.saturating_sub(1)),
            UiEvent::Key(UiKey::Down) => self.choose(self.gsel + 1),
            UiEvent::Key(UiKey::PageUp) => self.choose(self.gsel.saturating_sub(10)),
            UiEvent::Key(UiKey::PageDown) => self.choose(self.gsel + 10),
            UiEvent::Key(UiKey::Home) => self.choose(0),
            UiEvent::Key(UiKey::End) => self.choose(usize::MAX),
            other => {
                self.scroll.event(other);
            }
        }
        Flow::Stay
    }

    fn page_event(&mut self, ev: &UiEvent) -> Flow {
        if self.group.is_some() {
            return self.group_event(ev);
        }
        let page = self.page;
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Key(UiKey::Tab) => self.step(1),
            UiEvent::KeyMod(UiKey::Tab, m) => self.step(if m.shift { -1 } else { 1 }),
            UiEvent::Key(UiKey::Char(c @ '1'..='3')) => self.goto(PAGES[*c as usize - '1' as usize].0),
            UiEvent::Action(a) if self.tabs.owns(*a) => {
                self.tabs.action(*a);
                if let Some(i) = self.tabs.take_changed() {
                    if let Some(p) = PAGES.get(i) {
                        self.goto(p.0);
                    }
                }
            }
            UiEvent::Action(A_DISMISS) => self.status = None,
            UiEvent::Action(a) if (A_ROW..A_ROW + self.list_len() as u32).contains(a) => {
                let i = (*a - A_ROW) as usize;
                if i == self.sel[index_of(page)] && page != Page::Tasks {
                    match page {
                        Page::Notifications => self.open_note(),
                        _ => self.open_chosen(),
                    }
                } else {
                    self.choose(i);
                }
            }
            UiEvent::Action(A_READ) => self.note_action('r'),
            UiEvent::Action(A_FLAG) => self.note_action('f'),
            UiEvent::Action(A_SNOOZE) => self.note_action('s'),
            UiEvent::Action(A_DELETE) => match page {
                Page::Tasks => self.task_action(UiKey::Char('d')),
                _ => self.note_action('d'),
            },
            UiEvent::Action(A_OPEN) => self.open_note(),
            UiEvent::Action(A_ALL_READ) => self.note_action('A'),
            UiEvent::Action(A_CLEAR_READ) => self.note_action('X'),
            UiEvent::Action(A_MUTE) => self.note_action('m'),
            UiEvent::Action(A_CAL) => self.note_action('c'),
            UiEvent::Action(A_TRUST) => self.note_action('t'),
            UiEvent::Action(A_IGNORE) => self.note_action('i'),
            UiEvent::Action(A_NEW) => self.new_task(),
            UiEvent::Action(A_EDIT) => self.edit_task(),
            UiEvent::Action(A_NEXT) => self.task_action(UiKey::Right),
            UiEvent::Action(A_PREV) => self.task_action(UiKey::Left),
            UiEvent::Action(A_PRIORITY) => self.task_action(UiKey::Char('p')),
            UiEvent::Action(A_DROP) => self.task_action(UiKey::Char('x')),
            UiEvent::Action(A_FILTER) => self.task_action(UiKey::Char('f')),
            UiEvent::Action(A_APPROVE) => self.approve_chosen(),
            UiEvent::Action(A_REJECT) => self.ask_reject(),
            UiEvent::Action(A_DETAILS) => self.open_chosen(),
            UiEvent::Key(UiKey::Up) => self.choose(self.sel[index_of(page)].saturating_sub(1)),
            UiEvent::Key(UiKey::Down) => self.choose(self.sel[index_of(page)] + 1),
            UiEvent::Key(UiKey::PageUp) => self.choose(self.sel[index_of(page)].saturating_sub(10)),
            UiEvent::Key(UiKey::PageDown) => self.choose(self.sel[index_of(page)] + 10),
            UiEvent::Key(UiKey::Home) => self.choose(0),
            UiEvent::Key(UiKey::End) => self.choose(usize::MAX),
            UiEvent::Key(UiKey::Enter) if page == Page::Notifications => self.open_note(),
            UiEvent::Key(UiKey::Enter) if page == Page::Approvals => self.open_chosen(),
            UiEvent::Key(UiKey::Char(c)) if page == Page::Notifications && "rfsdmAXcti".contains(*c) => self.note_action(*c),
            UiEvent::Key(k) if page == Page::Tasks && matches!(k, UiKey::Enter | UiKey::Left | UiKey::Right | UiKey::Char('n' | 'f' | 'e' | 'x' | 'p' | 'd')) => self.task_action(*k),
            UiEvent::Key(UiKey::Char('y')) if page == Page::Approvals => self.approve_chosen(),
            UiEvent::Key(UiKey::Char('n')) if page == Page::Approvals => self.ask_reject(),
            other => {
                self.scroll.event(other);
            }
        }
        Flow::Stay
    }

    fn approve_chosen(&mut self) {
        if let Some(a) = self.approval().cloned() {
            self.decide(&a, true, "");
        }
    }

    /// Enter on an approval: a secret opens its private form, a browser question its dialog, a tool call its details.
    fn open_chosen(&mut self) {
        match self.approval().cloned() {
            Some(a) if is_secret(&a) || is_browser(&a) => self.decide_asked(&a, true),
            _ => self.open_details(),
        }
    }
}

fn is_secret(a: &PendingApproval) -> bool {
    a.run_id == "vault" && a.tool == "vault_request"
}

fn is_browser(a: &PendingApproval) -> bool {
    a.run_id == "browser" && a.tool == "browser_consent"
}

/// The answer that says no to a question: a permission's Not now, the question's Deny; a hand-over has none.
fn no_answer(r: &ConsentRequest) -> Option<Answer> {
    if r.kind == ConsentKind::Permission {
        return r.choices.iter().find(|c| c.answer == Answer::NotNow).map(|c| c.answer);
    }
    r.choices.iter().find(|c| c.answer == Answer::Deny).map(|c| c.answer)
}

/// The line of a question in the list.
fn question_summary(r: &ConsentRequest) -> String {
    match r.kind {
        ConsentKind::Look => format!("The assistant wants to read pages on {} in your browser. It will not click or type.", r.domain),
        ConsentKind::Permission => format!("{}. Open it to read what it allows and to answer.", r.title),
        _ => r.text.clone(),
    }
}

/// How a row's bar is coloured.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tone {
    Accent,
    Ok,
    Warn,
    Err,
    Dim,
}

fn tone_color(th: &Theme, t: Tone) -> [u8; 4] {
    match t {
        Tone::Accent => th.accent,
        Tone::Ok => th.ok,
        Tone::Warn => th.amber,
        Tone::Err => th.err,
        Tone::Dim => th.dim,
    }
}

/// A row of the open list.
struct RowData {
    title: String,
    right: String,
    detail: String,
    /// The title is in bold (an unread note).
    bold: bool,
    tone: Tone,
    /// The name the screen reader says.
    name: String,
    /// A small picture shown at the left of the row.
    thumb: Option<Image>,
}

/// The tools the app offers to the person's assistant: a free read for each page and one asking tool for every change a screen control makes. Notifications and
/// approvals are also reachable through the core's `notif_*` and `approvals_*` tools; these name the same actions the screen has, by id.
pub fn tool_specs() -> Vec<ToolSpec> {
    let none = "{\"type\":\"object\",\"properties\":{}}";
    let id = "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"}},\"required\":[\"id\"]}";
    vec![
        ToolSpec::new("inbox_notes_list", "List the person's notifications (id, unread, flagged, kind, title, how many a group holds), newest first", none, false),
        ToolSpec::new("inbox_group_lines", "List the lines of the notifications a group holds, newest first (id of the group note)", id, false),
        ToolSpec::new("inbox_tasks_list", "List the person's tasks (id, state, priority, due, title)", none, false),
        ToolSpec::new("inbox_approvals_list", "List the tool calls of the person's assistants that wait for an answer (run, call, tool, summary, risk); they are decided one at a time on the Approvals page", none, false),
        ToolSpec::new("inbox_questions_list", "List what only the person can answer: the secrets the assistant asked for (id, what for, vault name) and the questions about their browser (id, kind, site, the answers); never a value", none, false),
        ToolSpec::new("inbox_secret_open", "Open the private form of a secret request on the person's screen (id of the request); the person types the value, no tool can: a value argument is refused", id, false),
        ToolSpec::new("inbox_browser_open", "Open the dialog of a question about the person's browser on their screen (id of the question); only the person answers it", id, false),
        ToolSpec::new("inbox_secret_cancel", "Tell the assistant the person does not give a secret (id of the request)", id, true),
        ToolSpec::new("inbox_note_mute", "Move the source of a notification to the next level: show, quiet (panel only), off (id of the note)", id, true),
        ToolSpec::new(
            "inbox_note_calendar",
            "Add an event of an hour to the person's calendar from a notification (id, date YYYY-MM-DD, time HH:MM; title is the note's by default)",
            "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"},\"date\":{\"type\":\"string\"},\"time\":{\"type\":\"string\"},\"title\":{\"type\":\"string\"}},\"required\":[\"id\",\"date\",\"time\"]}",
            true,
        ),
        ToolSpec::new("inbox_note_trust", "Trust the devices named by a new-devices notification (administrators; id of the note)", id, true),
        ToolSpec::new("inbox_note_ignore", "Mark a new-devices notification read and trust nothing (id of the note)", id, true),
        ToolSpec::new("inbox_task_add", "Add a task (title; due as YYYY-MM-DD or YYYY-MM-DD HH:MM; priority low, normal or high; notes)", "{\"type\":\"object\",\"properties\":{\"title\":{\"type\":\"string\"},\"due\":{\"type\":\"string\"},\"priority\":{\"type\":\"string\"},\"notes\":{\"type\":\"string\"}},\"required\":[\"title\"]}", true),
        ToolSpec::new("inbox_task_move", "Move a task to a state: pending, doing, done or dropped (id of the task)", "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"},\"state\":{\"type\":\"string\"}},\"required\":[\"id\",\"state\"]}", true),
        ToolSpec::new("inbox_task_priority", "Give a task the next priority (id of the task)", id, true),
        ToolSpec::new("inbox_task_delete", "Delete a task for good (id of the task)", id, true),
    ]
}

impl InboxApp {
    /// Make the note with this id the chosen one (the same row a tap would choose), on the Notifications page.
    fn pick_note(&mut self, id: &str) -> Result<Notification, String> {
        self.reload();
        let i = self.notes.iter().position(|n| n.id == id).ok_or("There is no notification with that id.")?;
        self.group = None;
        self.goto(Page::Notifications);
        self.choose(i);
        Ok(self.notes[i].clone())
    }

    fn pick_task(&mut self, id: &str) -> Result<Task, String> {
        self.reload();
        let i = self.tasks.iter().position(|t| t.id == id).ok_or("There is no task with that id (a filter may hide it).")?;
        self.goto(Page::Tasks);
        self.choose(i);
        Ok(self.tasks[i].clone())
    }

    /// The words the screen says after the action, as the answer of a tool; a refusal is the `Err`.
    fn said(&self) -> Result<String, String> {
        match &self.status {
            Some((t, true)) => Ok(t.clone()),
            Some((t, false)) => Err(t.clone()),
            None => Ok("Done.".into()),
        }
    }

    /// Run one of the app's tools (what the person's assistant asked); every change goes through the function the screen's control uses.
    pub fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        let id = args.str("id").unwrap_or("").to_string();
        self.status = None;
        match tool {
            "inbox_notes_list" => {
                self.reload();
                if self.notes.is_empty() {
                    return Ok("No notifications.".into());
                }
                Ok(self
                    .notes
                    .iter()
                    .map(|n| format!("{}: {}{}{} {}{}", n.id, if n.read { "" } else { "unread " }, if n.flagged { "flagged " } else { "" }, n.kind.name(), n.title, if n.is_group() { format!(" ({} notes)", n.count.max(n.items.len() as u32)) } else { String::new() }))
                    .collect::<Vec<_>>()
                    .join("\n"))
            }
            "inbox_group_lines" => {
                self.reload();
                let n = self.notes.iter().find(|n| n.id == id).ok_or("There is no notification with that id.")?;
                if n.items.is_empty() {
                    return Ok("This note holds no lines.".into());
                }
                Ok(n.items.iter().rev().map(|i| i.text.clone()).collect::<Vec<_>>().join("\n"))
            }
            "inbox_tasks_list" => {
                self.reload();
                let now = self.port.now();
                if self.tasks.is_empty() {
                    return Ok("No tasks.".into());
                }
                let rows: Vec<Task> = self.tasks.clone();
                Ok(rows
                    .iter()
                    .map(|t| {
                        let due = t.due.map(|d| format!(", due {}{}", self.port.show_time(d), if t.is_overdue(now) { " (overdue)" } else { "" })).unwrap_or_default();
                        format!("{}: {}, {}{due}: {}", t.id, t.status.name(), t.priority.name(), t.title)
                    })
                    .collect::<Vec<_>>()
                    .join("\n"))
            }
            "inbox_approvals_list" => {
                self.reload();
                if self.approvals.is_empty() {
                    return Ok("Nothing is waiting for an answer.".into());
                }
                Ok(self.approvals.iter().map(|a| format!("{}/{}: {} ({} risk): {}", a.run_id, a.call_id, a.tool, a.risk, a.summary)).collect::<Vec<_>>().join("\n"))
            }
            "inbox_questions_list" => {
                self.reload();
                let mut lines: Vec<String> = self.port.secret_requests().iter().map(|r| format!("{}: secret wanted ({}) for {}, vault name {}", r.id, r.kind.replace('_', " "), r.purpose, r.name)).collect();
                lines.extend(self.port.browser_questions().iter().map(|r| format!("{}: browser question ({:?}) {} on {}; answers: {}", r.id, r.kind, r.title, r.domain, r.choices.iter().map(|c| c.label.as_str()).collect::<Vec<_>>().join(" / "))));
                if lines.is_empty() {
                    return Ok("Nothing is waiting for the person's own answer.".into());
                }
                Ok(lines.join("\n"))
            }
            "inbox_secret_open" => {
                // the value is typed by the person in the form on their screen; a tool is never given it, and one that offers it is refused
                if ["value", "secret", "password", "token", "key"].iter().any(|k| args.has(k)) {
                    return Err("The secret is typed by the person in the private form, never given to a tool.".into());
                }
                self.reload();
                let a = self.approvals.iter().find(|a| is_secret(a) && a.call_id == id).cloned().ok_or("There is no secret request with that id.")?;
                self.goto(Page::Approvals);
                self.open_secret(&a);
                Ok("The private form is open on the person's screen; they type the value there.".into())
            }
            "inbox_browser_open" => {
                self.reload();
                let r = self.port.browser_questions().into_iter().find(|r| r.id == id).ok_or("There is no question with that id.")?;
                self.goto(Page::Approvals);
                self.open_question(r);
                Ok("The question is open on the person's screen; only they answer it.".into())
            }
            "inbox_secret_cancel" => {
                self.reload();
                let a = self.approvals.iter().find(|a| is_secret(a) && a.call_id == id).cloned().ok_or("There is no secret request with that id.")?;
                self.decide_asked(&a, false);
                self.said()
            }
            "inbox_note_mute" => {
                let n = self.pick_note(&id)?;
                self.mute_source(&n);
                self.said()
            }
            "inbox_note_calendar" => {
                let n = self.pick_note(&id)?;
                if n.kind == Kind::Reminder {
                    return Err("A reminder already is a calendar item; open it from the note.".into());
                }
                let title = args.str("title").map(str::trim).filter(|t| !t.is_empty()).unwrap_or(&n.title).to_string();
                let when = format!("{} {}", args.str("date").unwrap_or("").trim(), args.str("time").unwrap_or("").trim());
                let start = self.port.parse_due(&when)?.ok_or("Type the date and the time.")?;
                self.port.add_calendar_event(&title, start, &n.body)?;
                self.port.audit("inbox.calendar", &title);
                self.say("Added to the calendar.", true);
                self.said()
            }
            "inbox_note_trust" => {
                let n = self.pick_note(&id)?;
                self.trust_devices(&n);
                self.said()
            }
            "inbox_note_ignore" => {
                let n = self.pick_note(&id)?;
                if n.kind != Kind::Device {
                    return Err("Only a note about new devices can be ignored this way.".into());
                }
                self.ignore_note(&n);
                self.said()
            }
            "inbox_task_add" => {
                let title = args.str("title").unwrap_or("").to_string();
                let due = self.port.parse_due(args.str("due").unwrap_or(""))?;
                let pr = Priority::parse(args.str("priority").unwrap_or("normal")).ok_or("The priority is low, normal or high.")?;
                self.port.add_task(&title, args.str("notes").unwrap_or(""), due, pr)?;
                self.port.audit("inbox.task.add", &title);
                self.reload();
                Ok(format!("Task added: {title}."))
            }
            "inbox_task_move" => {
                let t = self.pick_task(&id)?;
                let to = match args.str("state").unwrap_or("").to_lowercase().as_str() {
                    "pending" => Status::Pending,
                    "doing" => Status::Doing,
                    "done" => Status::Done,
                    "dropped" => Status::Dropped,
                    _ => return Err("The state is pending, doing, done or dropped.".into()),
                };
                let n = self.port.move_task(&t.id, to)?;
                self.port.audit("inbox.task", &format!("{}: now {}", t.title, n.status.name()));
                self.reload();
                Ok(format!("\u{201c}{}\u{201d} is now {}.", n.title, n.status.name()))
            }
            "inbox_task_priority" => {
                self.pick_task(&id)?;
                self.task_action(UiKey::Char('p'));
                self.said()
            }
            "inbox_task_delete" => {
                self.pick_task(&id)?;
                // the person has just been asked by the core's card, so the screen's own question is not asked twice
                self.task_action(UiKey::Char('d'));
                self.run_confirmed();
                self.said()
            }
            other => Err(format!("this app has no tool `{other}`")),
        }
    }

    fn rows(&mut self) -> Vec<RowData> {
        let now = self.port.now();
        if let Some(n) = self.group_note() {
            return n.items.iter().rev().map(|i| RowData { title: i.text.clone(), right: ago(now, i.time), detail: String::new(), bold: false, tone: Tone::Dim, name: i.text.clone(), thumb: None }).collect();
        }
        match self.page {
            Page::Notifications => self
                .notes
                .iter()
                .map(|n| {
                    let tone = match n.kind {
                        Kind::Warning => Tone::Warn,
                        Kind::Error => Tone::Err,
                        Kind::Reminder | Kind::Agent => Tone::Accent,
                        _ => Tone::Dim,
                    };
                    let count = if n.is_group() { format!("{} notes · ", n.count.max(n.items.len() as u32)) } else { String::new() };
                    let mut right = ago(now, n.time);
                    if n.flagged {
                        right = format!("flagged · {right}");
                    }
                    let detail = if n.body.is_empty() { format!("{count}{}", n.kind.name()) } else { format!("{count}{}", n.body.replace('\n', " ")) };
                    RowData { title: n.title.clone(), right, detail, bold: !n.read, tone, name: format!("{}{}", if n.read { "" } else { "Unread: " }, n.title), thumb: self.thumbs.get(&n.id).cloned().flatten() }
                })
                .collect(),
            Page::Tasks => {
                let rows: Vec<(Task, Option<String>)> = self.tasks.iter().map(|t| (t.clone(), t.due.map(|d| self.port.show_time(d)))).collect();
                rows.into_iter()
                    .map(|(t, due)| {
                        let tone = match t.status {
                            Status::Done => Tone::Ok,
                            Status::Dropped => Tone::Dim,
                            _ if t.is_overdue(now) => Tone::Err,
                            _ => Tone::Accent,
                        };
                        let mut detail = format!("{} · {}", t.status.name(), t.priority.name());
                        if let Some(d) = due {
                            detail = format!("{detail} · due {d}{}", if t.is_overdue(now) { " (overdue)" } else { "" });
                        }
                        if !t.notes.is_empty() {
                            detail = format!("{detail} · {}", t.notes.replace('\n', " "));
                        }
                        RowData { title: t.title.clone(), right: t.status.name().to_string(), detail, bold: t.status.is_open(), tone, name: t.title.clone(), thumb: None }
                    })
                    .collect()
            }
            Page::Approvals => self
                .approvals
                .iter()
                .map(|a| {
                    let tone = match a.risk {
                        "high" => Tone::Err,
                        "medium" => Tone::Warn,
                        _ => Tone::Ok,
                    };
                    if is_secret(a) {
                        let what = a.prompt.trim_start_matches("needs a secret: ");
                        return RowData { title: format!("Secret wanted: {what}"), right: format!("private form \u{b7} {}", ago(now, a.since)), detail: a.summary.clone(), bold: true, tone, name: format!("Secret wanted: {what}"), thumb: None };
                    }
                    if is_browser(a) {
                        return RowData { title: format!("Browser question: {}", a.prompt), right: format!("only you answer \u{b7} {}", ago(now, a.since)), detail: a.summary.clone(), bold: true, tone, name: format!("Browser question: {}", a.prompt), thumb: None };
                    }
                    RowData { title: format!("{} · {}", a.tool, a.summary), right: format!("{} risk · {}", a.risk, ago(now, a.since)), detail: format!("asked in: {}", a.prompt), bold: true, tone, name: format!("{}: {}", a.tool, a.summary), thumb: None }
                })
                .collect(),
        }
    }

    fn row_height(&self, m: &Metrics, d: &RowData) -> f32 {
        let (body, small) = (m.size(TypeRole::Body), m.size(TypeRole::Small));
        let text = BOTH_SIDES * m.gap(Space::Md) + m.leading(body) + if d.detail.is_empty() { 0.0 } else { m.leading(small) };
        text.max(m.min_target()).max(if d.thumb.is_some() { m.em(THUMB_EM) + BOTH_SIDES * m.gap(Space::Xs) } else { 0.0 })
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_row(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, i: usize, d: &RowData, at: (f32, f32), w: f32, h: f32) {
        let (body, small) = (m.size(TypeRole::Body), m.size(TypeRole::Small));
        let pad = m.gap(Space::Md);
        let on = i == self.selected();
        let r = Rect::new(at.0, at.1, w, h);
        widgets::surface(c, th, m, r, if on { th.card_sel } else { th.card }, Radius::Sm, false);
        if on {
            c.outline(r, m.radius(Radius::Sm), m.tokens.focus_width(), th.accent);
        }
        c.rect(Rect::new(r.x, r.y + m.gap(Space::Xs), m.em(BAR_EM), r.h - BOTH_SIDES * m.gap(Space::Xs)), tone_color(th, d.tone));
        c.hit(r, Hit::new(A_ROW + i as u32, d.name.clone(), Role::ListItem).with_state(if on { Hit::SELECTED } else { 0 }).with_value(d.right.clone()));
        // a note's small picture at the left, its words after it
        let mut left = pad;
        if let Some(img) = &d.thumb {
            let side = (h - BOTH_SIDES * m.gap(Space::Xs)).max(0.0);
            let boxr = Rect::new(r.x + pad, r.y + (h - side) / BOTH_SIDES, side, side);
            c.image(contain(boxr, img.width, img.height), img);
            left = pad + side + m.gap(Space::Sm);
        }
        let rw = if d.right.is_empty() { 0.0 } else { c.measure(small, &d.right, TextStyle::Regular).min(w / BOTH_SIDES) };
        let style = if d.bold { TextStyle::Bold } else { TextStyle::Regular };
        let title = fit(c, body, &d.title, style, (w - left - pad - rw - pad).max(0.0));
        let ty = r.y + (h - m.leading(body) - if d.detail.is_empty() { 0.0 } else { m.leading(small) }) / BOTH_SIDES;
        c.text(r.x + left, ty, body, if d.bold { th.text } else { th.muted }, &title, style);
        if rw > 0.0 {
            let right = fit(c, small, &d.right, TextStyle::Regular, rw);
            c.text(r.right() - pad - rw, ty + (m.leading(body) - small) / BOTH_SIDES, small, th.muted, &right, TextStyle::Regular);
        }
        if !d.detail.is_empty() {
            let t = fit(c, small, &d.detail, TextStyle::Regular, (w - left - pad).max(0.0));
            c.text(r.x + left, ty + m.leading(body), small, th.dim, &t, TextStyle::Regular);
        }
    }

    fn draw_list(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let rows = self.rows();
        let gap = m.gap(Space::Xs);
        let mut scroll = std::mem::replace(&mut self.scroll, ScrollArea::new(A_SCROLL));
        let mut tops = Vec::new();
        if rows.is_empty() {
            let msg = match self.page {
                _ if self.group.is_some() => "This group has no notes.",
                Page::Notifications => "Nothing needs your attention.",
                Page::Tasks => "No tasks. Press n to add one.",
                Page::Approvals => "Nothing is waiting for your answer.",
            };
            c.text(area.x, area.y, m.size(TypeRole::Body), th.dim, msg, TextStyle::Regular);
        }
        scroll.draw(c, th, m, area, &mut |cc0, view| {
            let mut cc = HitClip::over(cc0, view, m.min_target());
            let mut y = 0.0;
            let mut group: Option<Status> = None;
            for (i, d) in rows.iter().enumerate() {
                // F-SDK-2492: on the Tasks page a heading (the state in capitals and how many tasks are in it, as the older tile writes it) opens each group of
                // tasks; the tasks arrive sorted by state, so a heading is written when the state changes. A heading is not a row: `tops` and the selection
                // count tasks only. To remove: delete this block and `heading_height`.
                if self.page == Page::Tasks {
                    if let Some(t) = self.tasks.get(i) {
                        if group != Some(t.status) {
                            group = Some(t.status);
                            let n = self.tasks.iter().filter(|x| x.status == t.status).count();
                            let small = m.size(TypeRole::Small);
                            let label = format!("{} ({n})", t.status.name().to_uppercase());
                            if y + heading_height(m) >= view.top && y <= view.top + view.h {
                                cc.text(m.gap(Space::Xs), y, small, th.muted, &label, TextStyle::Bold);
                            }
                            y += heading_height(m);
                        }
                    }
                }
                let h = self.row_height(m, d);
                tops.push((y, h));
                if y + h >= view.top && y <= view.top + view.h {
                    self.draw_row(&mut cc, th, m, i, d, (0.0, y), view.w, h);
                }
                y += h + gap;
            }
            y
        });
        self.scroll = scroll;
        self.tops = tops;
    }
}

/// The height of a group heading of the Tasks page: one small line and a gap.
fn heading_height(m: &Metrics) -> f32 {
    m.leading(m.size(TypeRole::Small)) + m.gap(Space::Xs)
}

impl UiApp for InboxApp {
    /// F-SDK-740 (lane LD): a finger drags the lists of this app (the shell gives it the finger's drags instead of wheel steps).
    fn wants_touch(&self) -> bool {
        true
    }
    fn tool_specs(&self) -> Vec<iyakki_ui_sdk::assistant::ToolSpec> {
        tool_specs()
    }
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        InboxApp::run_tool(self, tool, args_json)
    }
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Inbox".into()
    }

    fn hint(&self) -> String {
        if self.form.is_some() {
            return "Tab next field · Enter next or save · Esc cancel".into();
        }
        if self.confirm.is_some() {
            return "y yes · n or Esc no".into();
        }
        match self.page {
            Page::Notifications if self.group.is_some() => "\u{2191}\u{2193} choose \u{b7} Enter open \u{b7} t trust all \u{b7} i ignore \u{b7} g clear group \u{b7} m mute \u{b7} Esc close the group".into(),
            Page::Notifications => HINT.into(),
            Page::Tasks => "Tab or 1-3 pages · n new · Enter or → next · ← back · e edit · p priority · x drop · d delete · f filter".into(),
            Page::Approvals => "Tab or 1-3 pages · y approve · n reject · Enter details (each one on its own)".into(),
        }
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    /// The keyboard walk (F-SDK-284, F-SDK-7495, lane W4-W2 2026-12-02): Tab and Shift+Tab move a focus ring over the buttons and tabs, Enter or Space press the
    /// focused one. Key decision: Tab used to step the pages; the digits 1 to 3 still jump to a page and each page tab is a control the walk visits. A form (wants_keyboard) keeps Tab for its fields. Remove this method (and the test `the_keyboard_walk_reaches_every_button_and_tab`) to turn the walk off.
    fn wants_walk(&self) -> bool {
        true
    }

    fn wants_keyboard(&self) -> bool {
        self.form.is_some()
    }

    fn wants_all_keys(&self) -> bool {
        true
    }

    fn take_request(&mut self) -> Option<(String, String)> {
        self.request.take()
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.now = cx.now_ms;
        if !self.loaded && matches!(ev, UiEvent::Tick) {
            self.load();
            // the first reading is this one: the heartbeat does not read again
            self.last_ms = Some(cx.now_ms);
        }
        if matches!(ev, UiEvent::Tick) {
            // new things arrive while it is open (not while a form or a question is open)
            if self.form.is_none() && self.confirm.is_none() && self.detail.is_none() && self.question.is_none() && self.last_ms.is_none_or(|t| cx.now_ms.saturating_sub(t) >= REFRESH_MS) {
                self.last_ms = Some(cx.now_ms);
                self.reload();
            }
            return Flow::Stay;
        }
        if self.form.is_some() {
            self.form_event(ev);
            Flow::Stay
        } else if self.confirm.is_some() {
            self.confirm_event(ev);
            Flow::Stay
        } else if self.detail.is_some() {
            self.detail_event(ev);
            Flow::Stay
        } else if self.question.is_some() {
            self.question_event(ev);
            Flow::Stay
        } else {
            self.page_event(ev)
        }
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = cx.colors_with_accent(accent(cx.colors()));
        let m = cx.metrics();
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        let g = m.gutter();
        let (x, width) = (g, (w - 2.0 * g).max(0.0));
        let gap = m.gap(Space::Md);
        let small = m.size(TypeRole::Small);
        let mut y = gap;
        y += self.tabs.draw(c, &th, &m, Rect::new(x, y, width, h)) + gap;

        // the buttons of the page
        let have = self.list_len() > 0;
        let mut specs: Vec<ButtonSpec> = Vec::new();
        let device = self.acting_note().is_some_and(|n| n.kind == Kind::Device);
        let admin = self.port.is_admin();
        match self.page {
            Page::Notifications if self.group.is_some() => {
                let title = self.group_note().map(|n| format!("{} \u{b7} {} notes", n.title, n.count.max(n.items.len() as u32))).unwrap_or_default();
                let bt = m.size(TypeRole::Body);
                let t = fit(c, bt, &title, TextStyle::Bold, width);
                c.text(x, y, bt, th.text, &t, TextStyle::Bold);
                y += m.leading(bt) + m.gap(Space::Xs);
                specs.push(ButtonSpec { enabled: have, key_hint: Some("Enter"), ..ButtonSpec::new("Open", A_OPEN, true) });
                if device && admin {
                    specs.push(ButtonSpec { key_hint: Some("t"), ..ButtonSpec::new("Trust all", A_TRUST, false) });
                }
                if device {
                    specs.push(ButtonSpec { key_hint: Some("i"), ..ButtonSpec::new("Ignore", A_IGNORE, false) });
                }
                specs.push(ButtonSpec { danger: true, key_hint: Some("g"), ..ButtonSpec::new("Clear group", A_CLEAR_GROUP, false) });
                specs.push(ButtonSpec { key_hint: Some("m"), ..ButtonSpec::new("Mute source", A_MUTE, false) });
                specs.push(ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Close group", A_CLOSE_GROUP, false) });
            }
            Page::Notifications => {
                specs.push(ButtonSpec { enabled: have, key_hint: Some("Enter"), ..ButtonSpec::new("Open", A_OPEN, true) });
                specs.push(ButtonSpec { enabled: have, key_hint: Some("r"), ..ButtonSpec::new("Read or unread", A_READ, false) });
                specs.push(ButtonSpec { enabled: have, key_hint: Some("f"), ..ButtonSpec::new("Flag", A_FLAG, false) });
                specs.push(ButtonSpec { enabled: have, key_hint: Some("s"), ..ButtonSpec::new("Snooze", A_SNOOZE, false) });
                specs.push(ButtonSpec { enabled: have, key_hint: Some("m"), ..ButtonSpec::new("Mute source", A_MUTE, false) });
                specs.push(ButtonSpec { enabled: have, key_hint: Some("c"), ..ButtonSpec::new("Add to calendar", A_CAL, false) });
                if device && admin {
                    specs.push(ButtonSpec { key_hint: Some("t"), ..ButtonSpec::new("Trust devices", A_TRUST, false) });
                }
                if device {
                    specs.push(ButtonSpec { key_hint: Some("i"), ..ButtonSpec::new("Ignore devices", A_IGNORE, false) });
                }
                specs.push(ButtonSpec { enabled: have, danger: true, key_hint: Some("d"), ..ButtonSpec::new("Delete", A_DELETE, false) });
                specs.push(ButtonSpec { key_hint: Some("A"), ..ButtonSpec::new("All read", A_ALL_READ, false) });
                specs.push(ButtonSpec { danger: true, key_hint: Some("X"), ..ButtonSpec::new("Clear read", A_CLEAR_READ, false) });
            }
            Page::Tasks => {
                let filter = format!("Filter: {}", self.filter.label());
                specs.push(ButtonSpec { key_hint: Some("n"), ..ButtonSpec::new("New task", A_NEW, true) });
                specs.push(ButtonSpec { enabled: have, key_hint: Some("e"), ..ButtonSpec::new("Edit", A_EDIT, false) });
                specs.push(ButtonSpec { enabled: have, key_hint: Some("Enter"), ..ButtonSpec::new("Next state", A_NEXT, false) });
                specs.push(ButtonSpec { enabled: have, key_hint: Some("Left"), ..ButtonSpec::new("Back a state", A_PREV, false) });
                specs.push(ButtonSpec { enabled: have, key_hint: Some("p"), ..ButtonSpec::new("Priority", A_PRIORITY, false) });
                specs.push(ButtonSpec { enabled: have, key_hint: Some("x"), ..ButtonSpec::new("Drop", A_DROP, false) });
                specs.push(ButtonSpec { enabled: have, danger: true, key_hint: Some("d"), ..ButtonSpec::new("Delete", A_DELETE, false) });
                let flow_label = filter.clone();
                let end = {
                    let mut all = specs.clone();
                    all.push(ButtonSpec { key_hint: Some("f"), ..ButtonSpec::new(&flow_label, A_FILTER, false) });
                    widgets::button_flow(c, &th, &m, Rect::new(x, y, width, h), &all)
                };
                y = end.bottom + gap;
                specs.clear();
            }
            Page::Approvals => {
                let (yes, no, more) = match self.approval() {
                    Some(a) if is_secret(a) => ("Enter secret", "Not now", "Open the form"),
                    Some(a) if is_browser(a) => ("Answer", "Say no", "Open the question"),
                    _ => ("Approve", "Reject", "Details"),
                };
                specs.push(ButtonSpec { enabled: have, key_hint: Some("y"), ..ButtonSpec::new(yes, A_APPROVE, true) });
                specs.push(ButtonSpec { enabled: have, danger: true, key_hint: Some("n"), ..ButtonSpec::new(no, A_REJECT, false) });
                specs.push(ButtonSpec { enabled: have, key_hint: Some("Enter"), ..ButtonSpec::new(more, A_DETAILS, false) });
            }
        }
        if !specs.is_empty() {
            let end = widgets::button_flow(c, &th, &m, Rect::new(x, y, width, h), &specs);
            y = end.bottom + gap;
        }
        if self.page == Page::Notifications && self.group.is_none() && self.snoozed > 0 {
            let t = format!("{} snoozed note{} will come back by itself.", self.snoozed, if self.snoozed == 1 { "" } else { "s" });
            c.text(x, y, small, th.muted, &t, TextStyle::Regular);
            y += m.leading(small) + m.gap(Space::Xs);
        }

        // the answer to the last action
        if let Some((text, good)) = self.status.clone() {
            let rows = wrap(c, small, TextStyle::Regular, &text, width);
            let top = y;
            for row in rows.iter().take(BOTH_SIDES as usize) {
                c.text(x, y, small, if good { th.ok } else { th.err }, row, TextStyle::Regular);
                y += m.leading(small);
            }
            c.hit(Rect::new(x, top, width, (y - top).max(m.min_target())), Hit::new(A_DISMISS, "Dismiss message", Role::Button).with_value(text));
            y += gap;
        }

        self.draw_list(c, &th, &m, Rect::new(x, y, width, (h - y - g).max(0.0)));
        if let Some((_, f)) = &self.form {
            f.run(cx.now_ms);
            f.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h));
        }
        if let Some((_, d)) = &self.confirm {
            d.run(cx.now_ms);
            d.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h));
        }
        if let Some((_, d)) = &self.detail {
            d.run(cx.now_ms);
            d.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h));
        }
        if let Some((_, d)) = &self.question {
            d.run(cx.now_ms);
            d.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h));
        }
        self.now = cx.now_ms;
        self.fading.retain(|d| {
            d.run(cx.now_ms);
            !d.is_closed(&m)
        });
        for d in &self.fading {
            d.draw_closing(c, &th, &m, Rect::new(0.0, 0.0, w, h));
        }
    }
}

#[cfg(test)]
mod tests;
