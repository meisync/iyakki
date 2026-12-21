//! DISKS as an SDK app (owner decision 2026-11-26: every app on the UI SDK; moved from the native tile `iyakki-tile-disks`, F-DISKS-06): see every drive of
//! the machine, mount and unmount partitions, eject safely, unlock encrypted volumes, and (administrators, behind "Advanced") change partitions
//! (docs/DISKS.md). The drive that holds the running system is never unmounted, ejected or changed.
//!
//! The app never reads `/sys`, mounts or writes a drive: the engine with its safety rules, the signed-in person, the audit log and the assistant's
//! waiting requests are behind a [`DisksPort`] (the core's). Nothing blocks the screen: a scan and a job are started on the port and their answers are
//! taken on the heartbeat, and the app looks for new drives with the port's two small reads every couple of seconds while it is on screen. Screens:
//!
//! * the drives: every drive as a card (what it is, its size and transport, an open mark, SYSTEM for the system drive), a filter, Open and Eject.
//! * a drive: its name, size, serial and badges, the layout as a bar, its partitions, and the buttons (Mount, Unmount, Open, Eject, Properties,
//!   Refresh, Unlock, Allow writing, Lock, the Read-only and Allow-running-programs switches, Advanced); under Advanced (administrators only) the
//!   partition manager (New table, Add partition, Delete, Format, Rename, Resize, Read table again).
//! * forms and questions, all Material dialogs: a form for each partition change, then the reviewed plan with the typed drive name, then a visible
//!   cancel window before the first write; the masked box for the password of an encrypted volume; Properties; More.
//!
//! Every colour comes from the Look and every size from the skin's tokens.

use std::collections::HashSet;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role as HitRole, TextStyle};
use iyakki_ui_sdk::cards::{badge, badge_width, empty_state_icon, section_title, Tone};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::disks::{
    accepted_names, check_confirmation_for, human_bytes, may_use, op_partition, parse_size, request_op, Actor, Confirm, CryptKind, Disk, DisksPort, Fs, FormatRequest, Job, MemDisks, MountOpts, MountPlan, Part,
    PartOp, Role, Secret, Snapshot, Table, Transport, FS_CHOICES, CANCEL_WINDOW_SECS,
};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::{Item, ListStyle, ListView, Select};
use iyakki_ui_sdk::dialogparts::{Footer, FooterButton, FooterRole};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::scrollroute::ScrollRoute;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::toolbar::button_flow_more;
use iyakki_ui_sdk::tokens::{Line, Radius, Space};
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "disks";
/// One line of key help for the header.
pub const HINT: &str = "Up Down drive · Enter open · m mount · u unmount · e eject · / filter · Esc back";
/// The lines of the help popup.
pub const HELP: [&str; 9] = [
    "Up / Down · choose a drive (or a partition inside a drive) · Enter or a tap opens the drive",
    "Left or Esc · back",
    "m · mount the chosen partition (read-only with the switch)   u · unmount   e · eject the whole drive safely",
    "k · unlock an encrypted LUKS or BitLocker partition (type the password in the box; it opens read-only)   w · allow writing   l · lock it again",
    "o · copy the folder's path (paste it into a file picker)   p · properties   r · look at the drives again",
    "/ · filter the drives by name, size, type or serial",
    "a · Advanced: change partitions (administrators). There: n new table, a add, d delete, f format, r rename, z resize, l read the table again",
    "Every change asks for the drive's name or the last 4 characters of its serial, shows the plan first and waits a few seconds you can cancel in.",
    "The drive that holds the running system is never unmounted, ejected or changed.",
];

// ---- action numbers
const A_BACK: u32 = 10;
const A_OPEN_DRIVE: u32 = 11;
const A_MOUNT: u32 = 20;
const A_UNMOUNT: u32 = 21;
const A_EJECT: u32 = 22;
const A_OPEN: u32 = 23;
const A_PROPS: u32 = 24;
const A_REFRESH: u32 = 25;
const A_UNLOCK: u32 = 26;
const A_ALLOW_WRITE: u32 = 27;
const A_LOCK: u32 = 28;
const A_RO: u32 = 29;
const A_EXEC: u32 = 30;
const A_ADV: u32 = 31;
const A_ADV_CLOSE: u32 = 32;
const A_NEWTABLE: u32 = 33;
const A_ADD: u32 = 34;
const A_DELETE: u32 = 35;
const A_FORMAT: u32 = 36;
const A_RENAME: u32 = 37;
const A_RESIZE: u32 = 38;
const A_REREAD: u32 = 39;
const A_FILTER: u32 = 40;
const A_MORE: u32 = 41;
const A_SEG: u32 = 100;
const A_DRIVES: u32 = 3000;
const A_PARTS: u32 = 3200;
const A_FORM: u32 = 600;
const A_DLG: u32 = 300;
/// F-SDK-2500: the attach card's dialog.
const A_ATTACH: u32 = 340;
/// A button is this many label heights high (at least the smallest target for the pointer in use).
const BUTTON_EM: f32 = 2.1;
/// The tool bar takes at most this share of the room above the list; the rest of its buttons are behind More.
const TOOLBAR_SHARE: f32 = 0.6;
/// The list is left at least this many targets of height, so a row can always be seen and pressed.
const MIN_ROWS: f32 = 3.0;
/// The layout bar is this many label heights high.
const BAR_EM: f32 = 1.4;
/// The most partitions the bar gives a hit region to.
const MAX_SEGMENTS: usize = 32;
/// How often (milliseconds of the host's clock) the app asks the port whether a drive came or went, and whether the assistant asked for something.
const POLL_MS: u64 = 2000;
const REQUEST_MS: u64 = 1000;
/// The scroll regions of the page (`ScrollRoute`).
const REGION_DRIVES: u8 = 1;
const REGION_PARTS: u8 = 2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    Drives,
    Drive,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Focus {
    Drives,
    Parts,
    Filter,
}

enum FormKind {
    NewTable,
    Add,
    Format(u32),
    Rename(u32),
    Resize(u32),
    Unlock { part: String },
    Review { disk: String, op: PartOp },
}

/// The cancel window: the change is reviewed and confirmed; nothing is written until the time is up, and Cancel (or Esc) stops it.
struct Counting {
    dlg: Dialog,
    disk: String,
    op: PartOp,
    typed: String,
    started: u64,
    left: u64,
}

enum Modal {
    None,
    Form(Box<ModalForm>, FormKind),
    Count(Box<Counting>),
    /// Properties of the chosen partition (a notice).
    Props(Dialog),
    /// The buttons the tool bar had no room for, and their actions.
    More(Dialog, Vec<u32>),
    /// F-SDK-2500: the attach card of a new USB drive, as a dialog; an answer, Esc or the close button is a choice of the card.
    Attach(Dialog),
}

pub struct DisksApp {
    port: Box<dyn DisksPort>,
    who: Actor,
    snap: Snapshot,
    loaded: bool,
    scanning: bool,
    finger: u64,
    step: Step,
    focus: Focus,
    /// The drive the Drive screen shows (its name).
    disk_name: Option<String>,
    drives: ListView,
    parts: ListView,
    manager: bool,
    read_only: bool,
    allow_exec: bool,
    plan: Result<MountPlan, String>,
    unlock_plan: Result<CryptKind, String>,
    status: Option<(String, bool)>,
    /// What the running job is called ("Opening the drive").
    job: Option<String>,
    modal: Modal,
    seen: HashSet<String>,
    /// F-SDK-2464: the attach card of a new USB drive, until the person answers it or the drive goes.
    attach: Option<usb::AttachCard>,
    /// F-SDK-2500: a partition mounted by `Mount and open`: Files is asked for its folder once the scan shows it mounted.
    open_when_mounted: Option<String>,
    /// F-SDK-2464: the USB drives of the last snapshot, so an unplug can say whether one was open.
    usb_before: Vec<Disk>,
    /// Drives the person ejected: they leave the bus on purpose, so the scan after it does not say they were unplugged.
    ejected: Vec<String>,
    want_unlock: Option<String>,
    want_op: Option<FormatRequest>,
    now_ms: u64,
    last_poll: Option<u64>,
    last_request: Option<u64>,
    poll_ms: u64,
    cancel_ms: u64,
    route: ScrollRoute,
    /// The buttons the last frame left out of the tool bar (their label and action): the rows of the More menu.
    hidden: Vec<(String, u32)>,
}

fn drive_item(d: &Disk) -> Item {
    let serial = if d.serial.is_empty() { String::new() } else { format!(" · {}", d.serial) };
    let sub = format!("{} · {} · {}{serial}{}", d.name, human_bytes(d.size_bytes), d.transport.name(), if d.system { " · SYSTEM" } else { "" });
    let it = Item::new(&format!("d:{}", d.name), &d.title()).with_sub(&sub);
    let (used, total) = d.parts.iter().filter_map(|p| p.space).fold((0u64, 0u64), |(u, t), (free, tot)| (u + tot.saturating_sub(free), t + tot));
    if d.mounted() && total > 0 {
        it.with_detail(&format!("open · {}% used", used * 100 / total))
    } else if d.mounted() {
        it.with_detail("open")
    } else {
        it
    }
}

/// What a partition row says about its state (the old tile's status text).
fn part_status(p: &Part) -> String {
    if p.mounted() {
        let mp = p.mountpoints[0].clone();
        return match p.space {
            Some((free, total)) => format!("{} free of {} · {mp}{}", human_bytes(free), human_bytes(total), if p.mounted_ro { " (read-only)" } else { "" }),
            None => format!("open at {mp}"),
        };
    }
    match p.fs {
        Fs::Luks | Fs::BitLocker => match &p.crypt {
            Some(c) if c.problem.is_some() => format!("{} (cannot be read: {})", c.headline(), c.problem.clone().unwrap_or_default()),
            Some(c) if p.unlocked => format!("{} - unlocked, not open", c.headline()),
            Some(c) => format!("{} - locked: unlock needs the {}", c.headline(), c.kind.secret_word()),
            None => "Encrypted: unlock needs the key".into(),
        },
        Fs::Apfs => "Mac APFS: not readable here".into(),
        Fs::Swap => if p.swap_in_use { "swap, in use".into() } else { "swap space".into() },
        Fs::Empty => "empty".into(),
        Fs::Unknown => "unknown format".into(),
        _ => "not open".into(),
    }
}

fn part_item(i: usize, p: &Part) -> Item {
    let kind = if p.type_name.is_empty() { human_bytes(p.size_bytes) } else { format!("{} · {}", human_bytes(p.size_bytes), p.type_name) };
    let head = if p.number == 0 { p.title() } else { format!("{}  {}", p.number, p.title()) };
    Item::new(&format!("p:{i}"), &head).with_sub(&kind).with_detail(&part_status(p))
}

impl DisksApp {
    /// An app with no port: shows a sentence (a host without the drive engine). The shell builds the real one with [`DisksApp::new`].
    pub fn empty() -> DisksApp {
        DisksApp::new(Box::new(MemDisks::none()))
    }

    pub fn new(mut port: Box<dyn DisksPort>) -> DisksApp {
        let who = port.who();
        let mk = |base: u32, search: bool, label: &str| {
            let mut l = ListView::new(base, Select::Single);
            l.pick.searchable = search;
            l.pick.filter_ring = false;
            l.search_label = label.into();
            l.style = ListStyle::Cards;
            l
        };
        let want_unlock = port.take_unlock_request();
        let want_op = port.take_format_request();
        let mut app = DisksApp {
            port,
            who,
            snap: Snapshot::default(),
            loaded: false,
            scanning: false,
            finger: 0,
            step: Step::Drives,
            focus: Focus::Drives,
            disk_name: None,
            drives: mk(A_DRIVES, true, "Filter drives"),
            parts: mk(A_PARTS, false, "Partitions"),
            manager: false,
            read_only: false,
            allow_exec: false,
            plan: Err(String::new()),
            unlock_plan: Err(String::new()),
            status: None,
            job: None,
            modal: Modal::None,
            seen: HashSet::new(),
            attach: None,
            open_when_mounted: None,
            usb_before: Vec::new(),
            ejected: Vec::new(),
            want_unlock,
            want_op,
            now_ms: 0,
            last_poll: None,
            last_request: None,
            poll_ms: POLL_MS,
            cancel_ms: CANCEL_WINDOW_SECS * 1000,
            route: ScrollRoute::new(),
            hidden: Vec::new(),
        };
        app.start_scan();
        app
    }

    /// How long the cancel window runs (zero in tests: the change starts at the second confirmation).
    pub fn set_cancel_window_ms(&mut self, ms: u64) {
        self.cancel_ms = ms;
    }

    /// How often the app asks the port whether the drives changed (tests ask at every heartbeat).
    pub fn set_poll_ms(&mut self, ms: u64) {
        self.poll_ms = ms;
    }

    // ------------------------------------------------------------------ what is chosen

    fn is_admin(&self) -> bool {
        self.who.role == Role::Admin
    }

    /// The drive the buttons act on: the one the Drive screen shows, else the one under the cursor of the drives.
    pub fn disk(&self) -> Option<&Disk> {
        let name = match self.step {
            Step::Drive => self.disk_name.clone(),
            Step::Drives => self.drives.cursor_id().and_then(|i| i.strip_prefix("d:")).map(str::to_string),
        }?;
        self.snap.disk(&name)
    }

    /// The partition the buttons act on (the one under the cursor of the partitions, in the Drive screen).
    pub fn part(&self) -> Option<&Part> {
        if self.step != Step::Drive {
            return None;
        }
        let i: usize = self.parts.cursor_id()?.strip_prefix("p:")?.parse().ok()?;
        self.disk()?.parts.get(i)
    }

    /// The second line of every drive card (name, size, type, serial), for tests.
    pub fn drive_subs(&self) -> Vec<String> {
        self.drives.items().iter().map(|i| i.sub.clone()).collect()
    }

    /// The names of the drives now shown (for tests and screen readers).
    pub fn shown_drives(&self) -> Vec<String> {
        self.drives.shown()
    }

    /// The labels of the partitions now shown.
    pub fn shown_parts(&self) -> Vec<String> {
        self.parts.shown()
    }

    /// F-SDK-2464: the attach card that waits for the person's choice (a new USB drive with a file system), if there is one.
    pub fn waiting_card(&self) -> Option<&usb::AttachCard> {
        self.attach.as_ref()
    }

    /// F-SDK-2464: the person pressed a button on the attach card. A mount goes through the same job as the Mount button (the core asks
    /// and checks), read only; Ignore changes nothing. The card is gone after any answer.
    pub fn answer_attach(&mut self, choice: usb::AttachChoice) -> Result<(), String> {
        let card = self.attach.clone().ok_or_else(|| "No drive is waiting for a choice.".to_string())?;
        let d = self.snap.disk(&card.disk).cloned().ok_or_else(|| format!("{} is not connected any more.", card.title))?;
        let answer = usb::answer(&card, &d, choice)?;
        self.attach = None;
        if matches!(self.modal, Modal::Attach(_)) {
            self.modal = Modal::None;
        }
        match answer {
            usb::AttachAnswer::Nothing => self.say(format!("{} is ignored for this plug-in.", card.title), true),
            usb::AttachAnswer::Mount { part, read_only, open_in_files } => {
                self.say(format!("Opening {} read only.", card.title), true);
                self.start_job("Opening the drive", Job::Mount { part: part.clone(), opts: MountOpts { read_only, allow_exec: false, ..Default::default() } });
                self.open_when_mounted = (open_in_files && self.job.is_some()).then_some(part);
            }
        }
        Ok(())
    }

    /// F-SDK-2500: put the waiting attach card on the screen as a dialog (the drive in words, then the choices the card offers; the last button is the main one).
    fn show_attach_card(&mut self) {
        if !matches!(self.modal, Modal::None) {
            return;
        }
        let Some(card) = self.attach.clone() else { return };
        let mut buttons = Vec::new();
        for ch in &card.choices {
            buttons.push(match ch {
                usb::AttachChoice::Ignore => FooterButton::new("Ignore", "ignore", FooterRole::Secondary),
                usb::AttachChoice::MountOnly => FooterButton::new("Mount only", "mount_only", FooterRole::Secondary),
                usb::AttachChoice::MountAndOpen => FooterButton::new("Mount and open", "mount_open", FooterRole::Primary),
            });
        }
        buttons.sort_by_key(|b| match b.label.as_str() {
            "Ignore" => 0,
            "Mount only" => 1,
            _ => 2,
        });
        let body = if card.choices.len() == 1 { format!("{}\n\nThis drive is encrypted. Unlock it in Disks first; nothing is opened now.", card.line) } else { format!("{}\n\nOpening is read only first: nothing on the drive is changed.", card.line) };
        self.modal = Modal::Attach(Dialog::with_footer(A_ATTACH, &card.title, Footer::Custom(buttons)).text(&body));
    }

    pub fn status_text(&self) -> String {
        self.status.as_ref().map(|(t, _)| t.clone()).unwrap_or_default()
    }

    pub fn working(&self) -> Option<&str> {
        self.job.as_deref()
    }

    pub fn in_manager(&self) -> bool {
        self.manager
    }

    pub fn in_drive(&self) -> bool {
        self.step == Step::Drive
    }

    pub fn in_form(&self) -> bool {
        matches!(self.modal, Modal::Form(..))
    }

    /// The seconds left of the cancel window, when it runs.
    pub fn countdown_left(&self) -> Option<u64> {
        match &self.modal {
            Modal::Count(c) => Some(c.left),
            _ => None,
        }
    }

    /// The plan the review shows, as lines (empty when no review is open).
    pub fn review_open(&self) -> bool {
        matches!(&self.modal, Modal::Form(_, FormKind::Review { .. }))
    }

    pub fn unlock_box_open(&self) -> bool {
        matches!(&self.modal, Modal::Form(_, FormKind::Unlock { .. }))
    }

    /// Where the rows of the list on screen are (for the scroll harness).
    pub fn list_area(&self) -> Rect {
        match self.step {
            Step::Drive => self.parts.rows_area(),
            Step::Drives => self.drives.rows_area(),
        }
    }

    pub fn can_unmount(&self) -> bool {
        match (self.disk(), self.part()) {
            (Some(d), Some(p)) => p.mounted() && !p.system && may_use(&self.who, d).is_ok(),
            _ => false,
        }
    }

    pub fn can_eject(&self) -> bool {
        self.disk().is_some_and(|d| !d.system && may_use(&self.who, d).is_ok())
    }

    pub fn can_lock(&self) -> bool {
        self.part().is_some_and(|p| p.unlocked) && self.disk().is_some_and(|d| may_use(&self.who, d).is_ok())
    }

    pub fn can_allow_writing(&self) -> bool {
        self.part().is_some_and(|p| p.unlocked && p.mounted() && p.mounted_ro && p.crypt.as_ref().is_some_and(|c| c.kind != CryptKind::BitLocker)) && self.disk().is_some_and(|d| !d.read_only && may_use(&self.who, d).is_ok())
    }

    fn say(&mut self, t: impl Into<String>, ok: bool) {
        self.status = Some((t.into(), ok));
    }

    /// Recompute what depends on the choice: the mount plan and the unlock plan.
    fn derive(&mut self) {
        let part = self.part().cloned();
        self.plan = match &part {
            Some(p) => self.port.plan_mount(&self.snap, &p.name, &MountOpts { read_only: self.read_only, allow_exec: self.allow_exec, ..Default::default() }),
            None => Err(String::new()),
        };
        self.unlock_plan = match &part {
            Some(p) if p.crypt.is_some() => self.port.plan_unlock(&self.snap, &p.name),
            _ => Err(String::new()),
        };
        if !self.is_admin() {
            self.manager = false;
        }
    }

    /// Put the snapshot into the two lists, keeping the cursor on the same drive and partition when they are still there.
    fn refill(&mut self) {
        let keep_d = self.drives.cursor_id().map(str::to_string);
        let items: Vec<Item> = self.snap.disks.iter().map(drive_item).collect();
        self.drives.set_items(items);
        if let Some(id) = keep_d {
            if let Some(row) = self.drives.rows().into_iter().position(|i| self.drives.items()[i].id == id) {
                self.drives.pick.cursor = row;
            }
        }
        let keep_p = self.parts.cursor_id().map(str::to_string);
        let items: Vec<Item> = self.disk_name.as_ref().and_then(|n| self.snap.disk(n)).map(|d| d.parts.iter().enumerate().map(|(i, p)| part_item(i, p)).collect()).unwrap_or_default();
        self.parts.set_items(items);
        if let Some(id) = keep_p {
            if let Some(row) = self.parts.rows().into_iter().position(|i| self.parts.items()[i].id == id) {
                self.parts.pick.cursor = row;
            }
        }
        self.derive();
    }

    // ------------------------------------------------------------------ scanning and jobs

    fn start_scan(&mut self) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        self.port.scan_start();
    }

    fn poll_scan(&mut self) {
        let Some((snap, fp)) = self.port.scan_poll() else { return };
        self.scanning = false;
        self.finger = fp;
        let first = !self.loaded;
        let usb_before = std::mem::take(&mut self.usb_before);
        self.snap = snap;
        self.loaded = true;
        self.usb_before = self.snap.disks.iter().filter(|d| d.transport == Transport::Usb).cloned().collect();
        // F-SDK-2464: a USB drive that was here and is gone is said as an unplug (open or not), and its card goes with it
        if !first {
            let ejected = std::mem::take(&mut self.ejected);
            let gone: Vec<String> = usb_before.iter().filter(|d| self.snap.disk(&d.name).is_none() && !ejected.contains(&d.name)).map(|d| usb::unplug_sentence(d, d.mounted())).collect();
            // an eject that did not remove the drive is forgotten, so a later real unplug is still said
            self.ejected = ejected.into_iter().filter(|n| self.snap.disk(n).is_some()).collect();
            for said in gone {
                self.say(said, true);
            }
        }
        if self.attach.as_ref().is_some_and(|c| self.snap.disk(&c.disk).is_none()) {
            self.attach = None;
            if matches!(self.modal, Modal::Attach(_)) {
                self.modal = Modal::None;
            }
        }
        // F-SDK-2500: `Mount and open` hands the folder to Files once the drive shows as mounted (never before, never for a mount that failed)
        if let Some(part) = self.open_when_mounted.clone() {
            if self.job.is_none() {
                self.open_when_mounted = None;
                let folder = self.snap.part(&part).and_then(|(_, p)| p.mountpoints.first().cloned());
                match folder {
                    Some(f) => match self.port.open_in_files(&f) {
                        Ok(()) => self.say(format!("Opened {f} in Files."), true),
                        Err(e) => self.say(format!("The drive is open at {f}. {e}"), true),
                    },
                    None => {}
                }
            }
        }
        // the Drive screen's drive is gone: back to the list
        if self.step == Step::Drive && self.disk_name.as_ref().is_none_or(|n| self.snap.disk(n).is_none()) {
            self.step = Step::Drives;
            self.focus = Focus::Drives;
            self.manager = false;
            self.modal = Modal::None;
        }
        self.refill();
        // a drive that was not there a moment ago
        let names: Vec<(String, String, bool)> = self.snap.disks.iter().map(|d| (d.name.clone(), format!("{} ({})", d.title(), human_bytes(d.size_bytes)), d.removable_media())).collect();
        if !first {
            for (n, t, removable) in &names {
                if !self.seen.contains(n) && *removable {
                    let usb = self.snap.disk(n).is_some_and(|d| d.transport == Transport::Usb);
                    let msg = format!("{} drive connected: {t}", if usb { "USB" } else { "Storage" });
                    self.port.announce(&msg);
                    self.say(format!("{msg}. It is chosen in the list."), true);
                    // F-SDK-2464: a new USB drive with a file system waits for the card's choice
                    if let Some(d) = self.snap.disk(n) {
                        self.attach = usb::attach_card(d, &[]);
                    }
                    self.show_attach_card();
                    if self.step == Step::Drives {
                        if let Some(row) = self.drives.rows().into_iter().position(|i| self.drives.items()[i].id == format!("d:{n}")) {
                            self.drives.pick.cursor = row;
                        }
                    }
                }
            }
        }
        self.seen = names.into_iter().map(|(n, _, _)| n).collect();
        self.derive();
    }

    fn start_job(&mut self, what: &str, job: Job) {
        if self.job.is_some() {
            self.say("Wait for the current job to finish.", false);
            return;
        }
        match self.port.job_start(what, job) {
            Ok(()) => self.job = Some(what.to_string()),
            Err(e) => self.say(e, false),
        }
    }

    fn poll_job(&mut self) {
        if self.job.is_none() {
            return;
        }
        let Some(r) = self.port.job_poll() else { return };
        self.job = None;
        match r {
            Ok(m) => self.say(m, true),
            Err(e) => self.say(e, false),
        }
        if !matches!(self.modal, Modal::Form(..)) {
            self.modal = Modal::None;
        }
        self.port.forget();
        self.start_scan();
    }

    /// One heartbeat: pick up finished work, the assistant's requests, the cancel window, and look for changes every couple of seconds.
    fn beat(&mut self) {
        self.poll_job();
        self.poll_scan();
        // F-SDK-2500: a card that waited behind another dialog comes up when the screen is free
        if self.attach.is_some() {
            self.show_attach_card();
        }
        let now = self.now_ms;
        if self.last_request.is_none_or(|t| now.saturating_sub(t) >= REQUEST_MS) {
            self.last_request = Some(now);
            if self.want_unlock.is_none() {
                self.want_unlock = self.port.take_unlock_request();
            }
            if self.want_op.is_none() {
                self.want_op = self.port.take_format_request();
            }
        }
        if self.loaded && self.job.is_none() && matches!(self.modal, Modal::None) {
            if let Some(name) = self.want_unlock.take() {
                self.show_unlock_for(&name);
            } else if let Some(req) = self.want_op.take() {
                if self.is_admin() {
                    self.show_op_for(&req);
                } else {
                    self.say("Only an administrator can change partitions.", false);
                }
            }
        }
        self.check_window();
        if !self.scanning && self.job.is_none() && self.last_poll.is_none_or(|t| now.saturating_sub(t) >= self.poll_ms) {
            self.last_poll = Some(now);
            if self.port.fingerprint() != self.finger {
                self.start_scan();
            }
        }
    }

    // ------------------------------------------------------------------ actions

    fn enter_drive(&mut self, name: &str) {
        if self.snap.disk(name).is_none() {
            return;
        }
        self.disk_name = Some(name.to_string());
        self.step = Step::Drive;
        self.focus = Focus::Parts;
        self.manager = false;
        self.parts.pick.cursor = 0;
        self.refill();
    }

    fn do_mount(&mut self) {
        let Some(p) = self.part().map(|p| p.name.clone()) else { return };
        if let Err(e) = &self.plan {
            let e = if e.is_empty() { "Choose a partition first.".to_string() } else { e.clone() };
            self.say(e, false);
            return;
        }
        let opts = MountOpts { read_only: self.read_only, allow_exec: self.allow_exec, ..Default::default() };
        self.start_job("Opening the drive", Job::Mount { part: p, opts });
    }

    fn do_unmount(&mut self) {
        let Some(p) = self.part().map(|p| p.name.clone()) else { return };
        if self.part().is_some_and(|p| p.system) {
            self.say(format!("{p} holds the running system and is never unmounted."), false);
            return;
        }
        self.start_job("Closing the drive", Job::Unmount { part: p });
    }

    fn do_eject(&mut self) {
        let Some(d) = self.disk().map(|d| d.name.clone()) else { return };
        if self.disk().is_some_and(|d| d.system) {
            let why = self.disk().map(|d| d.system_why.clone()).unwrap_or_default();
            self.say(format!("{d} {why}. It is never ejected."), false);
            return;
        }
        self.ejected.push(d.clone());
        self.start_job("Ejecting the drive", Job::Eject { disk: d });
    }

    /// There is no Files app here: the folder's path goes to the copy slot, where a file picker's path box takes it.
    fn do_open(&mut self) {
        let Some(mp) = self.part().and_then(|p| p.mountpoints.first().cloned()) else {
            self.say("Open the drive first (Mount).", false);
            return;
        };
        self.port.copy_text(&mp);
        self.say(format!("The folder is {mp}. Its path is copied: paste it into the file picker's path box."), true);
    }

    fn do_lock(&mut self) {
        let Some(p) = self.part().filter(|p| p.unlocked).map(|p| p.name.clone()) else {
            self.say("This partition is not unlocked.", false);
            return;
        };
        self.start_job("Locking the drive", Job::Lock { part: p });
    }

    fn do_allow_writing(&mut self) {
        let Some(p) = self.part().map(|p| p.name.clone()) else { return };
        if !self.can_allow_writing() {
            self.say("Writing can be allowed only for an unlocked, read-only LUKS volume (a BitLocker volume always stays read-only here).", false);
            return;
        }
        self.start_job("Opening for writing", Job::AllowWriting { part: p });
    }

    fn refresh(&mut self) {
        self.port.forget();
        self.start_scan();
        self.say("Looking at the drives again.", true);
    }

    fn show_props(&mut self) {
        let (Some(d), Some(p)) = (self.disk().cloned(), self.part().cloned()) else {
            self.say("Choose a partition first.", false);
            return;
        };
        let mut rows: Vec<(&str, String)> = vec![
            ("Device", p.path.clone()),
            ("File system", p.fs.name().to_string()),
            ("Label", if p.label.is_empty() { "none".into() } else { p.label.clone() }),
            ("ID", if p.uuid.is_empty() { "none".into() } else { p.uuid.clone() }),
            ("Size", human_bytes(p.size_bytes)),
            ("Starts at", human_bytes(p.start_bytes)),
        ];
        if !p.type_name.is_empty() {
            rows.push(("Type", p.type_name.clone()));
        }
        if let Some(c) = &p.crypt {
            rows.push(("Encryption", format!("{} ({}){}", c.kind.name(), c.detail, if p.unlocked { ", unlocked" } else { ", locked" })));
        }
        rows.push(("Mounted at", if p.mounted() { p.mountpoints.join(", ") } else { "not open".into() }));
        if let Ok(plan) = &self.plan {
            rows.push(("Would open at", plan.target.clone()));
            rows.push(("Driver", plan.fstype.to_string()));
            rows.push(("Owner of files", if plan.data.contains("uid=") { "the person using IYAKKI".into() } else { "as stored on the drive".into() }));
        }
        rows.push(("Drive", format!("{} · serial {}", d.name, if d.serial.is_empty() { "none" } else { &d.serial })));
        let text = rows.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join("\n");
        self.modal = Modal::Props(Dialog::notice(A_DLG, "Properties", &text));
    }

    // ------------------------------------------------------------------ encrypted volumes

    /// Choose partition `name`, and open the password box for it (the assistant's `disks_unlock`).
    fn show_unlock_for(&mut self, name: &str) {
        let Some(d) = self.snap.disks.iter().find(|d| d.parts.iter().any(|p| p.name == name)).map(|d| d.name.clone()) else {
            self.say(format!("{name}: there is no such partition (the drive may have been unplugged)."), false);
            return;
        };
        self.enter_drive(&d);
        if let Some(j) = self.snap.disk(&d).and_then(|dd| dd.parts.iter().position(|p| p.name == name)) {
            self.choose_part(j);
        }
        self.begin_unlock();
    }

    fn choose_part(&mut self, j: usize) {
        let id = format!("p:{j}");
        if let Some(row) = self.parts.rows().into_iter().position(|i| self.parts.items()[i].id == id) {
            self.parts.pick.cursor = row;
            self.derive();
        }
    }

    /// The Unlock button: check it can be done, then show the masked box.
    fn begin_unlock(&mut self) {
        self.derive();
        let Some(p) = self.part().cloned() else {
            self.say("Choose an encrypted partition first.", false);
            return;
        };
        match &self.unlock_plan {
            Ok(kind) => {
                let label = if *kind == CryptKind::BitLocker { "Password or 48-digit recovery key" } else { "Password" };
                let note = "The password is typed here only. It goes straight to the unlock program and is wiped; it is never saved, logged or shown to the assistant. The drive opens read-only.";
                let f = ModalForm::new(A_FORM, &format!("Unlock {}", kind.family())).with_note(&format!("{}\n{note}", p.title())).with_submit("Unlock").secret(label, "").required();
                self.modal = Modal::Form(Box::new(f), FormKind::Unlock { part: p.name.clone() });
            }
            Err(e) if !e.is_empty() => {
                let e = e.clone();
                self.say(e, false);
            }
            Err(_) => self.say("Choose an encrypted partition first.", false),
        }
    }

    // ------------------------------------------------------------------ the partition manager

    fn open_manager(&mut self) {
        if !self.is_admin() {
            self.say("Only an administrator can change partitions.", false);
            return;
        }
        match self.disk() {
            Some(d) if d.system => {
                let m = format!("{} {}. The drive that holds the running system is never changed.", d.name, d.system_why);
                self.say(m, false);
            }
            Some(_) => self.manager = true,
            None => {}
        }
    }

    fn begin(&mut self, kind: &str) {
        let Some(d) = self.disk().cloned() else { return };
        let who = self.who.clone();
        if let Some(r) = self.port.refusal(&d) {
            self.say(r, false);
            return;
        }
        let _ = who;
        let number = self.part().map_or(0, |p| p.number);
        if matches!(kind, "format" | "rename" | "resize") && number == 0 {
            let m = if d.parts.is_empty() { "This drive has no partitions yet." } else { "This drive has a file system but no partition table. Make a new partition table first (it erases the drive), then add partitions." };
            self.say(m, false);
            return;
        }
        let fs_all: Vec<&str> = FS_CHOICES.iter().map(|c| c.1).collect();
        let fs_fmt: Vec<&str> = FS_CHOICES.iter().filter(|c| c.0.is_some()).map(|c| c.1).collect();
        let (form, k) = match kind {
            "new_table" => (
                ModalForm::new(A_FORM, "New partition table")
                    .with_note(&format!("{}\nThis erases the whole drive: every partition on it is gone. You will see the plan before anything happens.", d.identity()))
                    .with_submit("Review the plan")
                    .choice("Kind of table", &["GPT (modern, any size)", "MBR (old PCs, up to 2 TB)"], 0, ""),
                FormKind::NewTable,
            ),
            "add" => (
                ModalForm::new(A_FORM, "Add a partition")
                    .with_note(&d.identity())
                    .with_submit("Review the plan")
                    .text("Size", "", "empty = all free space (e.g. 8 GB, 500 MB)")
                    .text("Label (name)", "", "optional")
                    .choice("File system", &fs_all, 0, ""),
                FormKind::Add,
            ),
            "format" => (ModalForm::new(A_FORM, &format!("Format partition {number}")).with_note(&d.identity()).with_submit("Review the plan").text("Label (name)", "", "optional").choice("File system", &fs_fmt, 0, ""), FormKind::Format(number)),
            "rename" => {
                let label = self.part().map(|p| p.label.clone()).unwrap_or_default();
                (ModalForm::new(A_FORM, &format!("Rename partition {number}")).with_note(&d.identity()).with_submit("Review the plan").text("Label (name)", &label, "optional"), FormKind::Rename(number))
            }
            _ => (
                ModalForm::new(A_FORM, &format!("Resize partition {number}"))
                    .with_note(&format!("{}\nThe start stays where it is. The file system is checked and resized with it, and a shrink stops if the files would not fit. You see the plan next.", d.identity()))
                    .with_submit("Review the plan")
                    .text("New size of the partition", "", "new size, e.g. 8 GB or 500 MB")
                    .required(),
                FormKind::Resize(number),
            ),
        };
        self.modal = Modal::Form(Box::new(form), k);
    }

    fn begin_delete(&mut self) {
        let Some(n) = self.part().map(|p| p.number) else {
            self.say("Choose a partition first.", false);
            return;
        };
        if n == 0 {
            self.say("This drive has a file system but no partition table, so there is no partition to delete. Make a new partition table (it erases the drive).", false);
            return;
        }
        self.review(PartOp::Delete { number: n });
    }

    fn begin_reread(&mut self) {
        let Some(n) = self.disk().map(|d| d.name.clone()) else { return };
        self.start_job("Reading the partition table", Job::Apply { disk: n, op: PartOp::Reread, confirm: Confirm::default() });
    }

    /// The dry run: ask the engine for the plan and show it with the drive's name, size and serial, with the typed name box.
    fn review(&mut self, op: PartOp) {
        let Some(d) = self.disk().cloned() else { return };
        match self.port.plan_partition(&d.name, &op) {
            Ok(plan) => {
                let ask = format!("Type one of these exactly to confirm: {}.", accepted_names(&d, &op).join(", "));
                let note = format!("{}\n\n{}\n{ask}", d.identity(), plan.render());
                let f = ModalForm::new(A_FORM, "Check this before anything is changed").with_note(&note).with_submit("Change this drive").text("Type the drive's name", "", "the drive's name or the last 4 of its serial").required();
                self.modal = Modal::Form(Box::new(f), FormKind::Review { disk: d.name.clone(), op });
            }
            Err(e) => match &mut self.modal {
                Modal::Form(f, _) => f.set_error(Some(&e)),
                _ => self.say(e, false),
            },
        }
    }

    /// A form's submit button.
    fn submit_form(&mut self) {
        let Modal::Form(form, kind) = &mut self.modal else { return };
        match kind {
            FormKind::Unlock { part } => {
                let part = part.clone();
                let secret = Secret::new(&form.raw(0));
                form.clear_secrets();
                self.modal = Modal::None;
                self.start_job("Unlocking the drive", Job::Unlock { part, secret });
            }
            FormKind::Review { disk, op } => {
                let (disk, op, typed) = (disk.clone(), op.clone(), form.value(0));
                let Some(d) = self.snap.disk(&disk).cloned() else {
                    form.set_error(Some("The drive is gone."));
                    return;
                };
                if let Err(e) = check_confirmation_for(&d, &op, &Confirm { typed: typed.clone(), second: true, ..Default::default() }) {
                    form.set_error(Some(&e));
                    return;
                }
                self.arm(disk, op, typed);
            }
            FormKind::NewTable => {
                let t = if form.choice_of(0) == 0 { Table::Gpt } else { Table::Mbr };
                self.review(PartOp::NewTable(t));
            }
            FormKind::Add => {
                let (size, label, fsi) = (form.value(0), form.value(1), form.choice_of(2));
                match parse_size(&size) {
                    Ok(s) => self.review(PartOp::Add { size_bytes: s, fs: FS_CHOICES.get(fsi).and_then(|c| c.0), label }),
                    Err(e) => form.set_error(Some(&e)),
                }
            }
            FormKind::Format(n) => {
                let (n, label, fsi) = (*n, form.value(0), form.choice_of(1));
                match FS_CHOICES.iter().filter_map(|c| c.0).nth(fsi) {
                    Some(fs) => self.review(PartOp::Format { number: n, fs, label }),
                    None => form.set_error(Some("Choose a file system.")),
                }
            }
            FormKind::Rename(n) => {
                let (n, label) = (*n, form.value(0));
                self.review(PartOp::Rename { number: n, label });
            }
            FormKind::Resize(n) => {
                let n = *n;
                match parse_size(&form.value(0)) {
                    Ok(Some(s)) => self.review(PartOp::Resize { number: n, size_bytes: s }),
                    Ok(None) => form.set_error(Some("Type the new size, for example 8 GB.")),
                    Err(e) => form.set_error(Some(&e)),
                }
            }
        }
    }

    /// The second confirmation: it starts the cancel window (a visible countdown); the change starts when it ends.
    fn arm(&mut self, disk: String, op: PartOp, typed: String) {
        if self.cancel_ms == 0 {
            self.modal = Modal::None;
            self.fire(disk, op, typed);
            return;
        }
        let left = self.cancel_ms.div_ceil(1000);
        self.modal = Modal::Count(Box::new(Counting { dlg: count_dialog(left), disk, op, typed, started: self.now_ms, left }));
    }

    /// Heartbeat: the cancel window ran down, or the number of seconds changed.
    fn check_window(&mut self) {
        let Modal::Count(c) = &mut self.modal else { return };
        let elapsed = self.now_ms.saturating_sub(c.started);
        if elapsed >= self.cancel_ms {
            if self.job.is_some() {
                return;
            }
            let Modal::Count(c) = std::mem::replace(&mut self.modal, Modal::None) else { return };
            let c = *c;
            self.fire(c.disk, c.op, c.typed);
            return;
        }
        let left = (self.cancel_ms - elapsed).div_ceil(1000);
        if left != c.left {
            c.left = left;
            c.dlg = count_dialog(left);
        }
    }

    /// The window is over: the engine checks everything again before it writes a byte.
    fn fire(&mut self, disk: String, op: PartOp, typed: String) {
        let Some(d) = self.snap.disk(&disk).cloned() else {
            self.say("The drive is gone.", false);
            return;
        };
        let confirm = Confirm { typed, second: true, iyakki_volume: true, ..Default::default() };
        if let Err(e) = check_confirmation_for(&d, &op, &confirm) {
            self.say(e, false);
            return;
        }
        self.start_job("Changing the drive", Job::Apply { disk, op, confirm });
    }

    /// The assistant's approved format or resize: select the partition and show the dry run, nothing more.
    fn show_op_for(&mut self, req: &FormatRequest) {
        match request_op(&self.snap, req) {
            Ok((disk, op)) => {
                self.enter_drive(&disk);
                if let Some(j) = self.snap.disk(&disk).and_then(|d| d.parts.iter().position(|p| p.name == req.part())) {
                    self.choose_part(j);
                }
                self.manager = true;
                self.review(op);
            }
            Err(e) => self.say(e, false),
        }
    }

    // ------------------------------------------------------------------ events

    fn perform(&mut self, a: u32) {
        match a {
            A_BACK => {}
            A_OPEN_DRIVE => {
                if let Some(n) = self.disk().map(|d| d.name.clone()) {
                    self.enter_drive(&n);
                }
            }
            A_MOUNT => self.do_mount(),
            A_UNMOUNT => self.do_unmount(),
            A_EJECT => self.do_eject(),
            A_OPEN => self.do_open(),
            A_PROPS => self.show_props(),
            A_REFRESH => self.refresh(),
            A_UNLOCK => self.begin_unlock(),
            A_ALLOW_WRITE => self.do_allow_writing(),
            A_LOCK => self.do_lock(),
            A_RO => {
                self.read_only = !self.read_only;
                self.derive();
            }
            A_EXEC => {
                if self.is_admin() {
                    self.allow_exec = !self.allow_exec;
                    self.derive();
                }
            }
            A_ADV => self.open_manager(),
            A_ADV_CLOSE => self.manager = false,
            A_NEWTABLE => self.begin("new_table"),
            A_ADD => self.begin("add"),
            A_DELETE => self.begin_delete(),
            A_FORMAT => self.begin("format"),
            A_RENAME => self.begin("rename"),
            A_RESIZE => self.begin("resize"),
            A_REREAD => self.begin_reread(),
            _ => {}
        }
    }

    /// Back one step: the manager, then the partitions, then the list; `Back` leaves the app.
    fn back(&mut self) -> Flow {
        if self.job.is_some() {
            return Flow::Stay;
        }
        if self.manager {
            self.manager = false;
        } else if self.step == Step::Drive {
            self.step = Step::Drives;
            self.focus = Focus::Drives;
        } else if !self.drives.pick.filter().is_empty() {
            self.drives.set_filter("");
        } else {
            return Flow::Back;
        }
        Flow::Stay
    }

    fn form_event(&mut self, ev: &UiEvent) {
        let Modal::Form(form, _) = &mut self.modal else { return };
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
        match r {
            FormEvent::Submit => self.submit_form(),
            FormEvent::Cancel => {
                if let Modal::Form(f, _) = &mut self.modal {
                    f.clear_secrets();
                }
                self.modal = Modal::None;
            }
            _ => {}
        }
    }

    fn dialog_event(&mut self, ev: &UiEvent) {
        let dlg = match &mut self.modal {
            Modal::Count(c) => &mut c.dlg,
            Modal::Props(d) | Modal::More(d, _) | Modal::Attach(d) => d,
            _ => return,
        };
        let r = match ev {
            UiEvent::Action(a) if dlg.owns(*a) => dlg.action(*a),
            UiEvent::Key(k) => dlg.key(*k),
            UiEvent::KeyMod(k, m) => dlg.key_mod(*k, m.shift),
            UiEvent::Wheel(n) => {
                dlg.wheel(*n);
                DialogEvent::None
            }
            _ => DialogEvent::None,
        };
        if matches!(r, DialogEvent::None) {
            return;
        }
        match std::mem::replace(&mut self.modal, Modal::None) {
            Modal::Attach(_) => {
                let choice = match &r {
                    DialogEvent::Answer(id) if id == "mount_open" => usb::AttachChoice::MountAndOpen,
                    DialogEvent::Answer(id) if id == "mount_only" => usb::AttachChoice::MountOnly,
                    _ => usb::AttachChoice::Ignore,
                };
                if let Err(e) = self.answer_attach(choice) {
                    self.say(e, false);
                }
            }
            Modal::Count(_) => self.say("Cancelled. Nothing was changed.", true),
            Modal::More(_, acts) => {
                if let DialogEvent::Answer(id) = r {
                    if let Some(a) = Dialog::choice_of(&id).and_then(|i| acts.get(i).copied()) {
                        self.perform(a);
                    }
                }
            }
            _ => {}
        }
    }

    fn keys(&mut self, k: UiKey) -> Flow {
        // the filter of the drives has the keys until Enter or Esc
        if self.focus == Focus::Filter {
            match k {
                UiKey::Esc => {
                    self.focus = Focus::Drives;
                    self.drives.set_filter("");
                }
                UiKey::Enter | UiKey::Down => self.focus = Focus::Drives,
                other => {
                    self.drives.key(other);
                }
            }
            self.drives.pick.filter_ring = self.focus == Focus::Filter;
            return Flow::Stay;
        }
        match self.step {
            Step::Drives => match k {
                UiKey::Esc => return self.back(),
                UiKey::Char('/') => {
                    self.focus = Focus::Filter;
                    self.drives.pick.filter_ring = true;
                }
                UiKey::Char('e') => self.do_eject(),
                UiKey::Char('r') => self.refresh(),
                UiKey::Right | UiKey::Enter => {
                    if let Some(n) = self.disk().map(|d| d.name.clone()) {
                        self.enter_drive(&n);
                    }
                }
                UiKey::Up | UiKey::Down | UiKey::Home | UiKey::End | UiKey::PageUp | UiKey::PageDown => {
                    self.drives.key(k);
                }
                _ => {}
            },
            Step::Drive => match k {
                UiKey::Esc | UiKey::Left => return self.back(),
                UiKey::Up | UiKey::Down | UiKey::Home | UiKey::End | UiKey::PageUp | UiKey::PageDown => {
                    self.parts.key(k);
                    self.derive();
                }
                UiKey::Enter => {
                    if self.plan.is_ok() {
                        self.do_mount();
                    } else if self.part().is_some_and(Part::mounted) {
                        self.do_open();
                    }
                }
                UiKey::Char('m') => self.do_mount(),
                UiKey::Char('k') => self.begin_unlock(),
                UiKey::Char('l') if !self.manager => self.do_lock(),
                UiKey::Char('w') => self.do_allow_writing(),
                UiKey::Char('u') => self.do_unmount(),
                UiKey::Char('e') => self.do_eject(),
                UiKey::Char('o') => self.do_open(),
                UiKey::Char('p') => self.show_props(),
                UiKey::Char('r') if !self.manager => self.refresh(),
                UiKey::Char('a') if !self.manager => self.open_manager(),
                UiKey::Char('n') if self.manager => self.begin("new_table"),
                UiKey::Char('a') if self.manager => self.begin("add"),
                UiKey::Char('d') if self.manager => self.begin_delete(),
                UiKey::Char('f') if self.manager => self.begin("format"),
                UiKey::Char('r') if self.manager => self.begin("rename"),
                UiKey::Char('z') if self.manager => self.begin("resize"),
                UiKey::Char('l') if self.manager => self.begin_reread(),
                _ => {}
            },
        }
        Flow::Stay
    }
}

fn count_dialog(left: u64) -> Dialog {
    Dialog::new(A_DLG, &format!("Starting in {left} s"), "Nothing has been written yet. Press Cancel or Esc to stop it.", &["Cancel"])
}

/// The tools of the app for the person's assistant: Mount, Unmount and Eject. Each one asks every time and calls the function its button calls (the
/// system drive is refused here and again by the engine). The job runs on the port; the answer says it started, and the status line, the drive list
/// and the audit log show how it ended.
pub fn tool_specs() -> Vec<ToolSpec> {
    let part = r#"{"type":"object","properties":{"partition":{"type":"string","description":"the partition's name, for example sdb1"}},"required":["partition"]}"#;
    let drive = r#"{"type":"object","properties":{"drive":{"type":"string","description":"the drive's name, for example sdb (a partition's name also names its drive)"}},"required":["drive"]}"#;
    vec![
        ToolSpec::new("disks_mount", "Mount a partition so its files can be opened (it follows the Read-only and Allow-running-programs switches of the screen)", part, true),
        ToolSpec::new("disks_unmount", "Unmount a partition (the system drive is never unmounted)", part, true),
        ToolSpec::new("disks_eject", "Eject a whole drive safely (the system drive is never ejected)", drive, true),
        ToolSpec::new("disks_attach", "Answer the card of a USB drive that was just plugged in: `mount_and_open` (read only, then opens it in Files), `mount_only` (read only, no window) or `ignore`. The person approves a mount first.", r#"{"type":"object","properties":{"choice":{"type":"string","description":"mount_and_open, mount_only or ignore"}},"required":["choice"]}"#, true),
    ]
}

impl DisksApp {
    /// Put the screen on the named partition, or on the named drive (a partition's name also finds its drive), the way a person's taps would.
    fn pick_for_tool(&mut self, name: &str, want_part: bool) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err(if want_part { "a partition name is needed" } else { "a drive name is needed" }.into());
        }
        let found = self.snap.disks.iter().find_map(|d| {
            if !want_part && d.name == name {
                return Some((d.name.clone(), 0));
            }
            d.parts.iter().position(|p| p.name == name).map(|j| (d.name.clone(), j))
        });
        let Some((disk, j)) = found else {
            return Err(format!("{name} is not a {} of this computer.", if want_part { "partition" } else { "drive" }));
        };
        self.enter_drive(&disk);
        if want_part {
            self.choose_part(j);
        }
        Ok(())
    }

    /// Run one of the app's tools (what the person's assistant asked); the answer is a sentence.
    pub fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        if tool == "disks_attach" {
            let word = args.str("choice").unwrap_or("").trim().to_string();
            let choice = match word.as_str() {
                "mount_and_open" => usb::AttachChoice::MountAndOpen,
                "mount_only" => usb::AttachChoice::MountOnly,
                "ignore" => usb::AttachChoice::Ignore,
                _ => return Err("the choice is mount_and_open, mount_only or ignore".into()),
            };
            self.answer_attach(choice)?;
            return Ok(self.status_text());
        }
        if !matches!(tool, "disks_mount" | "disks_unmount" | "disks_eject") {
            return Err(format!("this app has no tool `{tool}`"));
        }
        if self.job.is_some() {
            return Err("Wait for the current job to finish.".into());
        }
        let eject = tool == "disks_eject";
        let name = args.str(if eject { "drive" } else { "partition" }).unwrap_or("").to_string();
        self.pick_for_tool(&name, !eject)?;
        let d = self.disk().cloned().ok_or("that drive is gone")?;
        may_use(&self.who, &d)?;
        self.status = None;
        match tool {
            "disks_mount" => self.do_mount(),
            "disks_unmount" => self.do_unmount(),
            _ => self.do_eject(),
        }
        match (&self.job, &self.status) {
            (Some(w), _) => Ok(format!("{w}: {name}. The status line and the drive list show how it ended.")),
            (None, Some((e, false))) => Err(e.clone()),
            (None, Some((m, true))) => Ok(m.clone()),
            (None, None) => Err("Nothing was started.".into()),
        }
    }
}

impl UiApp for DisksApp {
    /// F-SDK-9581: the shell is asked to open Files at the folder of the drive just mounted (the port decides what it may name), once.
    fn take_request(&mut self) -> Option<(String, String)> {
        self.port.take_open_request()
    }
    /// F-SDK-740 (lane LD): a finger drags the lists of this app (the shell gives it the finger's drags instead of wheel steps).
    fn wants_touch(&self) -> bool {
        true
    }
    fn tool_specs(&self) -> Vec<iyakki_ui_sdk::assistant::ToolSpec> {
        tool_specs()
    }
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        DisksApp::run_tool(self, tool, args_json)
    }
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Disks".into()
    }

    fn hint(&self) -> String {
        HINT.into()
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    fn wants_keyboard(&self) -> bool {
        self.in_form() || self.focus == Focus::Filter
    }

    fn wants_all_keys(&self) -> bool {
        true
    }

    fn wants_hover(&self) -> bool {
        true
    }

    /// The keyboard walk (F-SDK-284, F-SDK-7495): Tab and Shift+Tab move a focus ring over the buttons and tabs of DISKS, Enter or Space press the focused one.
    /// The screen uses no Tab key of its own, and the host does not offer the walk while a text field is in focus ([`UiApp::wants_keyboard`]), so its letter and
    /// Enter keys still work as before. Remove this method (and the test `the_keyboard_walk_reaches_every_button_and_tab`) to turn the walk off.
    fn wants_walk(&self) -> bool {
        true
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.now_ms = cx.now_ms;
        self.route.track(ev, cx.hover.at);
        if matches!(ev, UiEvent::Tick) {
            self.beat();
            return Flow::Stay;
        }
        if self.in_form() {
            self.form_event(ev);
            return Flow::Stay;
        }
        if !matches!(self.modal, Modal::None) {
            self.dialog_event(ev);
            return Flow::Stay;
        }
        if let UiEvent::Action(A_MORE) = ev {
            if !self.hidden.is_empty() {
                let labels: Vec<&str> = self.hidden.iter().map(|(l, _)| l.as_str()).collect();
                self.modal = Modal::More(Dialog::choose(A_DLG, "More", &labels), self.hidden.iter().map(|(_, a)| *a).collect());
            }
            return Flow::Stay;
        }
        if let UiEvent::Action(A_BACK) = ev {
            return if self.step == Step::Drive { self.back() } else { Flow::Back };
        }
        if let UiEvent::Action(a) = ev {
            if (A_SEG..A_SEG + MAX_SEGMENTS as u32).contains(a) {
                self.choose_part((*a - A_SEG) as usize);
                return Flow::Stay;
            }
            if !self.drives.owns(*a) && !self.parts.owns(*a) && *a != A_FILTER {
                self.perform(*a);
                return Flow::Stay;
            }
        }
        // the lists: the wheel goes to the one under the pointer, a finger to the one it began in
        let target = match ev {
            UiEvent::Wheel(_) => self.route.wheel_target(),
            UiEvent::Gesture(g) => self.route.gesture_target(g),
            _ => None,
        };
        match ev {
            UiEvent::Wheel(n) => match target {
                Some(REGION_PARTS) => self.parts.wheel(*n),
                _ => self.drives.wheel(*n),
            },
            UiEvent::Gesture(g) => match target {
                Some(REGION_PARTS) => {
                    self.parts.gesture(g);
                }
                _ => {
                    self.drives.gesture(g);
                }
            },
            UiEvent::Action(a) if self.drives.owns(*a) => {
                self.drives.action(*a);
            }
            UiEvent::Action(a) if self.parts.owns(*a) => {
                self.parts.action(*a);
            }
            UiEvent::Text(t) if self.focus == Focus::Filter => self.drives.text(t),
            UiEvent::Key(k) => return self.keys(*k),
            UiEvent::KeyMod(k, m) if !m.ctrl && !m.alt => return self.keys(*k),
            _ => {}
        }
        if let Some(id) = self.drives.take_activated() {
            if let Some(n) = id.strip_prefix("d:") {
                let n = n.to_string();
                self.enter_drive(&n);
            }
        }
        if let Some(_id) = self.parts.take_activated() {
            self.derive();
        }
        if self.step == Step::Drive {
            self.derive();
        }
        Flow::Stay
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = cx.colors();
        let m = cx.metrics();
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        self.route.begin_frame();
        let g = m.gutter();
        let gap = m.gap(Space::Md);
        let width = (w - 2.0 * g).max(0.0);
        let area = Rect::new(0.0, 0.0, w, h);
        if let Modal::Form(form, _) = &self.modal {
            form.run(cx.now_ms);
            form.draw(c, th, &m, area);
            return;
        }
        let covered = !matches!(self.modal, Modal::None);
        let lab = m.size(TypeRole::Label);
        let bh = m.min_target().max(lab * BUTTON_EM);
        let back_y = h - bh - gap;
        // everything above the list stays above this line, so the list always has room for some rows
        let limit = (back_y - gap - m.min_target() * MIN_ROWS).max(gap);
        let (body, small) = (m.size(TypeRole::Body), m.size(TypeRole::Small));
        let ts = m.size(TypeRole::Title);
        let mut top = gap;
        self.hidden.clear();
        self.drives.pick.filter_ring = self.focus == Focus::Filter;
        self.drives.clock_ms = cx.now_ms;
        // guests have no drives
        if self.who.role == Role::Guest {
            let room = Rect::new(g, top, width, (back_y - gap - top).max(0.0));
            empty_state_icon(c, th, &m, room, "disks", "Drives are not available to guests", "Ask an administrator for an account that can use drives.", None);
            let bw = (c.measure(lab, "Close", TextStyle::Bold) + 2.0 * m.gap(Space::Xl)).min(width);
            widgets::button(c, th, &m, Rect::new(g, back_y, bw, bh), "Close", A_BACK, false);
            return;
        }
        let title = match (self.step, self.disk()) {
            (Step::Drive, Some(d)) => format!("Disks · {}", d.name),
            _ => "Disks".to_string(),
        };
        if !covered && top + m.leading(ts) <= limit {
            let t = fit(c, ts, &title, TextStyle::Bold, width);
            c.text(g, top, ts, th.text, &t, TextStyle::Bold);
            top += m.leading(ts) + gap;
        }
        match self.step {
            Step::Drives => {
                let mut buttons = vec![ButtonSpec::new("Open", A_OPEN_DRIVE, true)];
                let mut eject = ButtonSpec::new("Eject", A_EJECT, false);
                eject.enabled = self.can_eject();
                buttons.push(eject);
                buttons.push(ButtonSpec::new("Refresh", A_REFRESH, false));
                top = self.toolbar(c, th, &m, g, top, width, limit, &buttons) + gap;
                top = self.status_line(c, th, &m, g, top, width, limit, cx.now_ms);
                let room = Rect::new(g, top, width, (back_y - gap - top).max(0.0));
                if room.h >= m.min_target() {
                    if !self.loaded {
                        empty_state_icon(c, th, &m, room, "disks", "Looking for drives", "This takes a moment.", None);
                    } else if self.snap.disks.is_empty() {
                        empty_state_icon(c, th, &m, room, "disks", "No drives found", "Plug in a USB drive or an SD card; it appears here by itself.", None);
                    } else if self.drives.shown().is_empty() {
                        empty_state_icon(c, th, &m, room, "disks", "Nothing matches", "Clear the filter to see every drive.", None);
                        self.drives.draw(c, th, &m, Rect::new(room.x, room.y, room.w, 0.0));
                    } else {
                        self.drives.draw(c, th, &m, room);
                        self.route.region(REGION_DRIVES, room);
                    }
                }
            }
            Step::Drive => {
                let Some(d) = self.disk().cloned() else {
                    let room = Rect::new(g, top, width, (back_y - gap - top).max(0.0));
                    empty_state_icon(c, th, &m, room, "disks", "Choose a drive", "Its partitions, free space and actions appear here.", None);
                    self.finish(c, th, &m, g, back_y, width, bh, lab, area, covered);
                    return;
                };
                // the heading
                let ink = |c: &mut dyn Canvas, top: f32, size: f32, color: [u8; 4], style: TextStyle, t: &str| -> f32 {
                    if top + m.leading(size) > limit {
                        return top;
                    }
                    let t = fit(c, size, t, style, width);
                    c.text(g, top, size, color, &t, style);
                    top + m.leading(size)
                };
                top = ink(c, top, body, th.text, TextStyle::Bold, &d.title());
                top = ink(c, top, small, th.muted, TextStyle::Regular, &format!("{} · {} · {} · {}", d.name, human_bytes(d.size_bytes), d.transport.name(), d.table.name()));
                let serial = if d.serial.is_empty() { "no serial number".to_string() } else { format!("serial {}", d.serial) };
                top = ink(c, top, small, th.dim, TextStyle::Regular, &serial);
                top += m.gap(Space::Xs);
                // the badges
                let mut chips: Vec<(&str, Tone)> = Vec::new();
                if d.system {
                    chips.push(("SYSTEM DRIVE", Tone::Warn));
                }
                if d.read_only {
                    chips.push(("WRITE-PROTECTED", Tone::Err));
                }
                chips.push((if d.removable_media() { "REMOVABLE" } else { "INTERNAL" }, Tone::Neutral));
                if !d.holders.is_empty() {
                    chips.push(("IN USE BY ANOTHER DRIVER", Tone::Warn));
                }
                let badge_h = small + 2.0 * m.gap(Space::Xs);
                let (mut bx, mut by) = (g, top);
                for (t, tone) in chips {
                    let bw = badge_width(c, &m, t);
                    if bx + bw > g + width && bx > g {
                        bx = g;
                        by += badge_h + m.gap(Space::Xs);
                    }
                    if by + badge_h > limit {
                        break;
                    }
                    let r = badge(c, th, &m, (bx, by), width, t, tone);
                    bx += r.w + m.gap(Space::Sm);
                }
                top = by + badge_h + gap;
                // the notes
                let mut notes: Vec<String> = Vec::new();
                if d.system {
                    notes.push(format!("{} {}. It cannot be unmounted, ejected or changed.", d.name, d.system_why));
                }
                notes.extend(d.table_notes.iter().cloned());
                for n in notes {
                    for line in wrap(c, small, TextStyle::Regular, &n, width).iter().take(2) {
                        if top + m.leading(small) > limit {
                            break;
                        }
                        c.text(g, top, small, th.amber, line, TextStyle::Regular);
                        top += m.leading(small);
                    }
                }
                // the buttons
                let buttons = if self.manager { self.manager_buttons(&d) } else { self.action_buttons() };
                top = self.toolbar(c, th, &m, g, top, width, limit, &buttons) + gap;
                // why a button is grey
                if !self.manager {
                    if let Some(t) = self.why(&d) {
                        for line in wrap(c, small, TextStyle::Regular, &t, width).iter().take(3) {
                            if top + m.leading(small) > limit {
                                break;
                            }
                            c.text(g, top, small, th.muted, line, TextStyle::Regular);
                            top += m.leading(small);
                        }
                        top += m.gap(Space::Xs);
                    }
                } else {
                    let hint = match self.part() {
                        Some(p) => format!("Partition {} is chosen: Delete, Format, Rename and Resize act on it. Nothing is changed until you have seen the plan, typed the drive's name and waited out the cancel window.", p.number),
                        None => "This drive has no partitions. Make a new table, then add partitions.".to_string(),
                    };
                    for line in wrap(c, small, TextStyle::Regular, &hint, width).iter().take(3) {
                        if top + m.leading(small) > limit {
                            break;
                        }
                        c.text(g, top, small, th.err, line, TextStyle::Regular);
                        top += m.leading(small);
                    }
                    top += m.gap(Space::Xs);
                }
                top = self.status_line(c, th, &m, g, top, width, limit, cx.now_ms);
                // the layout as a bar, then the partitions
                if !d.parts.is_empty() && top + m.leading(ts) + lab * BAR_EM <= limit {
                    top += section_title(c, th, &m, Rect::new(g, top, width, 0.0), "Partitions") + m.gap(Space::Xs);
                    top = self.draw_bar(c, th, &m, g, top, width, lab * BAR_EM, &d) + gap;
                }
                let room = Rect::new(g, top, width, (back_y - gap - top).max(0.0));
                if room.h >= m.min_target() {
                    if d.parts.is_empty() {
                        empty_state_icon(c, th, &m, room, "disks", "No partitions", if d.table == Table::None { "No partition table, and no file system, on this drive." } else { "The table is empty." }, None);
                    } else {
                        self.parts.draw(c, th, &m, room);
                        self.route.region(REGION_PARTS, room);
                    }
                }
            }
        }
        self.finish(c, th, &m, g, back_y, width, bh, lab, area, covered);
    }
}

impl DisksApp {
    /// The Back (or Close) button at the foot and the dialog over the page, if one is open.
    #[allow(clippy::too_many_arguments)]
    fn finish(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, g: f32, back_y: f32, width: f32, bh: f32, lab: f32, area: Rect, covered: bool) {
        if !covered {
            let back = if self.step == Step::Drives { "Close" } else { "Back" };
            let bw = (c.measure(lab, back, TextStyle::Bold) + 2.0 * m.gap(Space::Xl)).min(width);
            widgets::button(c, th, m, Rect::new(g, back_y, bw, bh), back, A_BACK, false);
        }
        match &self.modal {
            Modal::Count(k) => {
                k.dlg.run(self.now_ms);
                k.dlg.draw(c, th, m, area)
            }
            Modal::Props(d) | Modal::More(d, _) | Modal::Attach(d) => {
                d.run(self.now_ms);
                d.draw(c, th, m, area)
            }
            _ => {}
        }
    }

    /// A tool bar that keeps to a share of the room above the list; what does not fit is behind More. Returns the y under it.
    #[allow(clippy::too_many_arguments)]
    fn toolbar(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, g: f32, top: f32, width: f32, limit: f32, buttons: &[ButtonSpec]) -> f32 {
        let max_h = ((limit - top).max(0.0) * TOOLBAR_SHARE).max(m.control_h());
        let (end, shown) = button_flow_more(c, th, m, Rect::new(g, top, width, 0.0), buttons, max_h, "More", A_MORE);
        self.hidden = buttons.iter().skip(shown).map(|b| (b.label.to_string(), b.action)).collect();
        end.bottom
    }

    /// The last answer, or the job that runs (with dots that move), in a line.
    #[allow(clippy::too_many_arguments)]
    fn status_line(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, g: f32, top: f32, width: f32, limit: f32, now_ms: u64) -> f32 {
        let body = m.size(TypeRole::Body);
        let (text, color) = match (&self.job, &self.status) {
            (Some(j), _) => (format!("{j}{}", ".".repeat(1 + (now_ms / 400 % 3) as usize)), th.cyan),
            (None, Some((s, ok))) => (s.clone(), if *ok { th.ok } else { th.err }),
            _ => return top,
        };
        let mut top = top;
        for line in wrap(c, body, TextStyle::Regular, &text, width).iter().take(3) {
            if top + m.leading(body) > limit {
                break;
            }
            c.text(g, top, body, color, line, TextStyle::Regular);
            top += m.leading(body);
        }
        top + m.gap(Space::Md)
    }

    fn action_buttons(&self) -> Vec<ButtonSpec<'static>> {
        let mounted = self.part().is_some_and(Part::mounted);
        let mut v: Vec<ButtonSpec<'static>> = Vec::new();
        let mut on = |l: &'static str, a: u32, enabled: bool, primary: bool| {
            let mut b = ButtonSpec::new(l, a, primary);
            b.enabled = enabled;
            v.push(b);
        };
        if self.part().is_some_and(|p| p.crypt.is_some()) {
            on("Unlock…", A_UNLOCK, self.unlock_plan.is_ok(), true);
            on("Allow writing", A_ALLOW_WRITE, self.can_allow_writing(), false);
            on("Lock", A_LOCK, self.can_lock(), false);
        }
        on("Mount", A_MOUNT, self.plan.is_ok(), self.part().is_none_or(|p| p.crypt.is_none()));
        on("Unmount", A_UNMOUNT, self.can_unmount(), false);
        on("Open", A_OPEN, mounted, false);
        on("Eject", A_EJECT, self.can_eject(), false);
        on("Properties", A_PROPS, self.part().is_some(), false);
        on("Refresh", A_REFRESH, true, false);
        on(if self.read_only { "Read-only: on" } else { "Read-only: off" }, A_RO, true, false);
        if self.is_admin() {
            on(if self.allow_exec { "Programs may run: on" } else { "Programs may run: off" }, A_EXEC, true, false);
            if self.disk().is_some_and(|d| !d.system) {
                on("Advanced…", A_ADV, true, false);
            }
        }
        v
    }

    fn manager_buttons(&self, d: &Disk) -> Vec<ButtonSpec<'static>> {
        let has_part = self.part().is_some();
        let mut v: Vec<ButtonSpec<'static>> = Vec::new();
        let mut on = |l: &'static str, a: u32, enabled: bool, danger: bool| {
            let mut b = ButtonSpec::new(l, a, false);
            b.enabled = enabled;
            b.danger = danger;
            v.push(b);
        };
        on("New table", A_NEWTABLE, true, true);
        on("Add partition", A_ADD, d.table != Table::None, false);
        on("Delete", A_DELETE, has_part, true);
        on("Format", A_FORMAT, has_part, true);
        on("Rename", A_RENAME, has_part, false);
        on("Resize", A_RESIZE, has_part, false);
        on("Read table again", A_REREAD, true, false);
        on("Done", A_ADV_CLOSE, true, false);
        v
    }

    /// Why a button is grey: what unlocking needs, or why the partition cannot be opened, or why this person may not use the drive.
    fn why(&self, d: &Disk) -> Option<String> {
        let enc = self.part().filter(|p| p.crypt.is_some() && !p.unlocked);
        if enc.is_some() {
            return match &self.unlock_plan {
                Err(e) if !e.is_empty() => Some(e.clone()),
                Ok(k) => Some(format!("Encrypted ({}): choose Unlock and type the {}. It opens read-only first; Allow writing is a separate step.", k.name(), k.secret_word())),
                _ => None,
            };
        }
        match (&self.plan, self.part()) {
            (Err(e), Some(_)) if !e.is_empty() => Some(e.clone()),
            _ => may_use(&self.who, d).err(),
        }
    }

    /// The layout as a bar: one segment per partition, as wide as the partition is large; the rest of the drive is free space.
    #[allow(clippy::too_many_arguments)]
    fn draw_bar(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, w: f32, h: f32, d: &Disk) -> f32 {
        let rad = m.radius(Radius::Sm).min(h / 2.0);
        c.rrect(Rect::new(x, y, w, h), rad, th.well);
        let total = d.size_bytes.max(1) as f32;
        let min = m.gap(Space::Md);
        let mut widths: Vec<f32> = d.parts.iter().map(|p| (w * p.size_bytes as f32 / total).max(min)).collect();
        let sum: f32 = widths.iter().sum();
        if sum > w {
            let k = w / sum;
            widths.iter_mut().for_each(|v| *v *= k);
        }
        let sel = self.parts.cursor_id().and_then(|i| i.strip_prefix("p:")).and_then(|i| i.parse::<usize>().ok());
        let mut sx = x;
        for (j, (p, pw)) in d.parts.iter().zip(widths).enumerate() {
            let seg = Rect::new(sx + m.line(Line::Hair), y + m.line(Line::Normal), (pw - 2.0 * m.line(Line::Hair)).max(1.0), (h - 2.0 * m.line(Line::Normal)).max(1.0));
            let base = fs_color(th, p.fs);
            let a = if p.mounted() { 230 } else { 130 };
            c.rrect(seg, rad, [base[0], base[1], base[2], a]);
            if sel == Some(j) {
                c.outline(seg, rad, m.tokens.focus_width(), th.text);
            }
            if j < MAX_SEGMENTS {
                let name = if p.label.is_empty() { p.name.clone() } else { p.label.clone() };
                c.hit(seg, Hit::new(A_SEG + j as u32, &format!("partition {name}"), HitRole::Button).with_state(if sel == Some(j) { Hit::SELECTED } else { 0 }));
            }
            sx += pw;
        }
        y + h
    }
}

/// The colour of a file system's segment: the theme's own hues.
fn fs_color(th: &Theme, fs: Fs) -> [u8; 4] {
    match fs {
        Fs::Ext2 | Fs::Ext3 | Fs::Ext4 => th.ok,
        Fs::Fat12 | Fs::Fat16 | Fs::Fat32 | Fs::Exfat => th.accent,
        Fs::Ntfs | Fs::Apfs | Fs::HfsPlus => th.magenta,
        Fs::Btrfs | Fs::Xfs | Fs::F2fs => th.cyan,
        Fs::Iso9660 => th.muted,
        Fs::Swap => th.amber,
        Fs::Luks | Fs::BitLocker => th.err,
        Fs::Empty | Fs::Unknown => th.dim,
    }
}

/// What the port would refuse for `d` and the typed names a change to `op` accepts, for the chat tool's words and the tests.
pub fn confirm_names(d: &Disk, op: &PartOp) -> Vec<String> {
    let _ = op_partition(op);
    accepted_names(d, op)
}

#[cfg(test)]
mod tests;

/// F-SDK-2464: the USB attach card (the choices for a new USB drive, the answer to each, the unplug sentence). Pure: the screen and the
/// shell's announcement use it; nothing here touches a drive. HOW to remove: delete `usb.rs`, `usb_tests.rs` and these two lines.
pub mod usb;
#[cfg(test)]
mod usb_tests;
