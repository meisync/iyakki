//! SYSTEM as an SDK app (migration of the native tiles to the UI SDK, owner decision 2026-11-26): what the machine is doing. Five pages as tabs: the
//! **Overview** (processor with its history, memory, load, uptime, heat, disks, network, host, graphics, sound, agents, the dev cluster), the **Processes**
//! (administrators: who uses what, stop or kill one), the **Agents** (every run going on now, stop one or all), the **Hardware** (administrators: what the
//! kernel found) and **Mine** (the programs started for the person). As `UiApp` over a [`SystemPort`]; it does what the SYSTEM tile (`iyakki-tile-system`) does
//! for these pages.
//!
//! * The app reads no `/proc`, no sensor and sends no signal: one `snapshot` of the port gives the figures (asked about once a second of the host's heartbeat
//!   clock), and a stop or a kill is a port call that refuses in words. Process 1 and the shell itself are never offered (the port says why).
//! * A stop, a kill and "stop every run" are asked in a Material dialog first; Enter or y confirms, Esc or n cancels.
//!
//! The chat tools are in `chat_tools.rs` (F-SDK-982). The Processes page can be grouped by service (one line per pod of the dev cluster and one for the machine's own), "what is this pod busy with" (the pod's recent log and usage, read by the port in the background) and the dev cluster's service log open in a window of selectable text (F-SDK-981; the text is `RichText::set_plain`, selected with the pointer and copied with Ctrl+C or the Copy button). Every colour
//! is the Look's, every size the skin's; every list scrolls by wheel, trackpad, a finger and keys.

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::hitclip::HitClip;
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::richtext::{RichEvent, RichText};
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::system::{human_bytes, human_duration, MemSystem, Snapshot, SystemPort};
use iyakki_ui_sdk::tabs::TabStrip;
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::{Radius, Space};
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

mod busy;
mod chat_tools;
mod perf;
pub use chat_tools::tool_specs;

#[cfg(feature = "tile")]
pub mod core_port;
#[cfg(all(target_arch = "wasm32", feature = "tile"))]
mod guest;

/// `tile.wasm`: the wasm32 build of this app (`cargo build --release --lib --target wasm32-unknown-unknown -p iyakki-app-system --features tile`, recorded in
/// `tile.wasm.sha256`), the module the browser host serves as the SYSTEM tile (F-SDK-2483). `tests/wasm32_guest.rs` builds it again and checks it behaves.
#[cfg(not(target_arch = "wasm32"))]
pub const TILE_WASM: &[u8] = include_bytes!("../tile.wasm");

/// The capabilities the tile asks for (the same as `tile_caps` in `app.toml`): the browser tile host serves the `system` domain (`tilesystem.rs`) and the dock.
pub const TILE_CAPS: [&str; 2] = ["system", "dock"];

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "system";

/// The colour of the tile: the Look's "ok" (the older tile's lime), so no colour is written here.
pub fn accent(th: &Theme) -> [u8; 4] {
    th.ok
}

pub const HINT: &str = "Tab or 1-5 pages · ↑↓ choose · c m p n w sort · k stop · K kill · x stop run · Esc back";

/// Every key and click, one per line (the help popup).
pub const HELP: [&str; 9] = [
    "SYSTEM shows what this computer is doing: the figures are read about once a second and nothing is kept.",
    "Tab / Shift+Tab or 1 to 5 · next or earlier page (Overview, Processes, Agents, Hardware, Mine)",
    "Overview · processor, memory, load, uptime, heat, disks, network, host, graphics, sound and the dev cluster",
    "Processes (administrators) · Up / Down choose, c m p n w sort by processor, memory, number, name or disk writes",
    "k · ask the chosen process to stop (SIGTERM)    K · kill it (SIGKILL)    Enter or y confirms, Esc or n cancels",
    "Agents · every assistant run going on now, with what it waits for;  x stops the chosen run, X stops every run (yours, or everyone's for administrators)",
    "Hardware (administrators) · what the kernel found, PCI devices with their drivers, loaded drivers; r reads it again",
    "Mine · the programs started for you (by the assistant or in a terminal) and what they started, with their network use; k stops, K kills one of them",
    "Process 1 (the system) and this shell are never touched.",
];

// ---- action numbers (a hit region's action)
const A_TABS: u32 = 10;
const A_SORT: u32 = 50;
const A_STOP: u32 = 60;
const A_KILL: u32 = 61;
const A_RUN_STOP: u32 = 62;
const A_RUN_ALL: u32 = 63;
const A_HW_AGAIN: u32 = 64;
const A_DISMISS: u32 = 65;
const A_GROUP: u32 = 66;
const A_BUSY: u32 = 67;
const A_LOG: u32 = 68;
const A_WIN_CLOSE: u32 = 69;
const A_WIN_COPY: u32 = 72;
const A_WIN_SCROLL: u32 = 3000;
const A_WIN_TEXT: u32 = 3100;
/// The lines of the dev cluster's log the window shows (the end of it).
pub const LOG_LINES: usize = 400;
const A_SCROLL: u32 = 70;
const A_CONFIRM: u32 = 2000;
/// A row of the open list is `A_ROW + i`.
const A_ROW: u32 = 100;

// ---- named proportions
const BOTH_SIDES: f32 = 2.0;
/// Heat: the percent from which a figure is amber and from which it is red.
const WARM: f32 = 70.0;
const HOT: f32 = 90.0;
/// The temperature from which the sensor line warns and from which it is red.
const TEMP_WARM: f32 = 70.0;
const TEMP_HOT: f32 = 85.0;
const PERCENT: f32 = 100.0;
/// Below this many text sizes of width the three cards stack.
const CARDS_ROW_EM: f32 = 48.0;
/// The overview's cards side by side.
const CARD_COLUMNS: f32 = 3.0;
/// The history's sparkline is this many text sizes high.
const SPARK_EM: f32 = 2.5;
/// The width of the label column of the overview's rows, in text sizes.
const LABEL_EM: f32 = 9.0;
/// The most samples the sparkline keeps room for.
const HISTORY: usize = 90;
/// The host's heartbeat milliseconds between two readings of the machine.
const REFRESH_MS: u64 = 1000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Overview,
    Processes,
    Agents,
    Hardware,
    Mine,
}

impl Page {
    fn label(self) -> &'static str {
        match self {
            Page::Overview => "Overview",
            Page::Processes => "Processes",
            Page::Agents => "Agents",
            Page::Hardware => "Hardware",
            Page::Mine => "Mine",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sort {
    Cpu,
    Memory,
    Pid,
    Name,
    Write,
}

impl Sort {
    const ALL: [Sort; 5] = [Sort::Cpu, Sort::Memory, Sort::Pid, Sort::Name, Sort::Write];
    fn label(self) -> &'static str {
        match self {
            Sort::Cpu => "processor",
            Sort::Memory => "memory",
            Sort::Pid => "number",
            Sort::Name => "name",
            Sort::Write => "disk writes",
        }
    }
    fn key(self) -> char {
        match self {
            Sort::Cpu => 'c',
            Sort::Memory => 'm',
            Sort::Pid => 'p',
            Sort::Name => 'n',
            Sort::Write => 'w',
        }
    }
}

/// What the dialog asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Confirm {
    Signal { pid: u32, name: String, hard: bool, mine: bool },
    StopAll,
}

/// One line of the grouped Processes page: a service (a pod of the dev cluster), or the machine's own processes.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    /// `namespace/pod`, or `host` for the processes that belong to no pod.
    pub name: String,
    pub count: usize,
    pub cpu: f32,
    pub rss: u64,
    /// The namespace and the pod, when the group is a pod.
    pub pod: Option<(String, String)>,
}

/// The window over the page: the dev cluster's log, or what a pod is busy with, as text that can be selected and copied.
struct LogWin {
    title: String,
    text: RichText,
    scroll: ScrollArea,
}

pub struct SystemApp {
    port: Box<dyn SystemPort>,
    /// Why the hardware page read nothing (empty when it read something).
    hw_why: String,
    snap: Snapshot,
    page: Page,
    sort: Sort,
    /// The chosen row of each page (overview unused).
    sel: [usize; 5],
    tabs: TabStrip,
    scroll: ScrollArea,
    /// Where each row of the open list was drawn last frame (top, height).
    tops: Vec<(f32, f32)>,
    confirm: Option<Confirm>,
    dlg: Option<Dialog>,
    /// F-SDK-811b: the question card after its answer, drawn until its exit is over; `now` is the host clock of the last event or frame.
    fading: Option<Dialog>,
    now: u64,
    grouped: bool,
    win: Option<LogWin>,
    status: Option<(String, bool)>,
    last_ms: Option<u64>,
}

fn pages_for(admin: bool) -> Vec<Page> {
    if admin {
        vec![Page::Overview, Page::Processes, Page::Agents, Page::Hardware, Page::Mine]
    } else {
        vec![Page::Overview, Page::Agents, Page::Mine]
    }
}

fn index_of(p: Page) -> usize {
    match p {
        Page::Overview => 0,
        Page::Processes => 1,
        Page::Agents => 2,
        Page::Hardware => 3,
        Page::Mine => 4,
    }
}

impl SystemApp {
    /// The app over a port; the machine is read once now.
    pub fn new(mut port: Box<dyn SystemPort>) -> SystemApp {
        let snap = port.snapshot();
        let labels: Vec<&str> = pages_for(snap.admin).iter().map(|p| p.label()).collect();
        SystemApp { port, hw_why: String::new(), snap, page: Page::Overview, sort: Sort::Cpu, sel: [0; 5], tabs: TabStrip::tabs(A_TABS, &labels), scroll: ScrollArea::new(A_SCROLL), tops: Vec::new(), confirm: None, dlg: None, fading: None, now: 0, grouped: false, win: None, status: None, last_ms: None }
    }

    /// The app over a port that is not asked yet: the first heartbeat reads the machine. A WASM tile starts like this, because its door to the core opens
    /// with the first event, not while the module is being made.
    pub fn deferred(port: Box<dyn SystemPort>) -> SystemApp {
        let snap = Snapshot::empty();
        let labels: Vec<&str> = pages_for(snap.admin).iter().map(|p| p.label()).collect();
        SystemApp { port, hw_why: String::new(), snap, page: Page::Overview, sort: Sort::Cpu, sel: [0; 5], tabs: TabStrip::tabs(A_TABS, &labels), scroll: ScrollArea::new(A_SCROLL), tops: Vec::new(), confirm: None, dlg: None, fading: None, now: 0, grouped: false, win: None, status: None, last_ms: None }
    }

    /// An app over the demo machine: what a host shows before it has the core.
    pub fn empty() -> SystemApp {
        SystemApp::new(Box::new(MemSystem::demo()))
    }

    // ---- what a test reads
    pub fn page(&self) -> Page {
        self.page
    }
    pub fn sort(&self) -> Sort {
        self.sort
    }
    pub fn chosen(&self) -> usize {
        self.sel[index_of(self.page)]
    }
    pub fn snapshot(&self) -> &Snapshot {
        &self.snap
    }
    pub fn status(&self) -> Option<&(String, bool)> {
        self.status.as_ref()
    }
    pub fn grouped(&self) -> bool {
        self.grouped
    }
    /// The title of the open log window.
    pub fn window_title(&self) -> Option<&str> {
        self.win.as_ref().map(|w| w.title.as_str())
    }
    /// The text of the open log window as the person sees it.
    pub fn window_text(&self) -> Option<String> {
        self.win.as_ref().map(|w| w.text.plain())
    }
    pub fn confirming(&self) -> Option<&Confirm> {
        self.confirm.as_ref()
    }
    pub fn pages(&self) -> Vec<Page> {
        pages_for(self.snap.admin)
    }

    /// Read the machine now (the host's clock `now_ms` paces the next reading).
    pub fn refresh(&mut self) {
        // KI-12402: the hardware page is read by its own call; the next snapshot (every second) carries none and must not wipe what was read
        let hardware = std::mem::take(&mut self.snap.hardware);
        self.snap = self.port.snapshot();
        if self.snap.hardware.is_empty() {
            self.snap.hardware = hardware;
        }
        let pages = pages_for(self.snap.admin);
        if !pages.contains(&self.page) {
            self.page = Page::Overview;
        }
        let labels: Vec<&str> = pages.iter().map(|p| p.label()).collect();
        if self.tabs.labels().len() != labels.len() {
            self.tabs.set_labels(&labels);
        }
        let at = pages.iter().position(|p| *p == self.page).unwrap_or(0);
        self.tabs.set_selected(at);
        self.clamp_sel();
    }

    fn clamp_sel(&mut self) {
        let n = self.list_len();
        let i = index_of(self.page);
        self.sel[i] = self.sel[i].min(n.saturating_sub(1));
    }

    pub fn goto(&mut self, p: Page) {
        if !self.pages().contains(&p) {
            return;
        }
        self.page = p;
        self.status = None;
        self.scroll.to_top();
        self.tops.clear();
        let at = self.pages().iter().position(|x| *x == p).unwrap_or(0);
        self.tabs.set_selected(at);
        if p == Page::Hardware && self.snap.hardware.is_empty() {
            self.read_hw();
        }
    }

    /// Read the hardware page again; an empty answer keeps the reason the port gives (KI-12402).
    fn read_hw(&mut self) {
        self.snap.hardware = self.port.read_hardware();
        self.hw_why = if self.snap.hardware.is_empty() { self.port.hardware_empty_reason() } else { String::new() };
    }

    fn step(&mut self, d: i32) {
        let pages = self.pages();
        let i = pages.iter().position(|p| *p == self.page).unwrap_or(0) as i32;
        self.goto(pages[(i + d).rem_euclid(pages.len() as i32) as usize]);
    }

    /// The processes in the order chosen.
    pub fn sorted(&self) -> Vec<&iyakki_ui_sdk::system::ProcLine> {
        let mut v: Vec<_> = self.snap.procs.iter().collect();
        match self.sort {
            Sort::Cpu => v.sort_by(|a, b| b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal).then(b.rss.cmp(&a.rss))),
            Sort::Memory => v.sort_by(|a, b| b.rss.cmp(&a.rss)),
            Sort::Pid => v.sort_by_key(|p| p.pid),
            Sort::Name => v.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.pid.cmp(&b.pid))),
            Sort::Write => v.sort_by(|a, b| b.io_write.partial_cmp(&a.io_write).unwrap_or(std::cmp::Ordering::Equal).then(b.io_read.partial_cmp(&a.io_read).unwrap_or(std::cmp::Ordering::Equal)).then(b.rss.cmp(&a.rss))),
        }
        v
    }

    /// The processes grouped by service, in the order chosen (processor, or memory; number and name sort by name).
    pub fn groups(&self) -> Vec<Group> {
        let mut g: Vec<Group> = Vec::new();
        for p in &self.snap.procs {
            let name = if p.service.is_empty() { "host".to_string() } else { p.service.clone() };
            let at = match g.iter().position(|x| x.name == name) {
                Some(i) => i,
                None => {
                    let pod = p.service.split_once('/').map(|(n, q)| (n.to_string(), q.to_string()));
                    g.push(Group { name, count: 0, cpu: 0.0, rss: 0, pod });
                    g.len() - 1
                }
            };
            g[at].count += 1;
            g[at].cpu += p.cpu;
            g[at].rss += p.rss;
        }
        match self.sort {
            Sort::Cpu => g.sort_by(|a, b| b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal).then(b.rss.cmp(&a.rss))),
            Sort::Memory => g.sort_by(|a, b| b.rss.cmp(&a.rss).then(a.name.cmp(&b.name))),
            Sort::Pid | Sort::Name | Sort::Write => g.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
        }
        g
    }

    /// The pod behind the chosen line of the Processes page (a process or a group), when it runs in the dev cluster.
    pub fn selected_pod(&self) -> Option<(String, String)> {
        if self.grouped {
            self.groups().get(self.sel[1]).and_then(|g| g.pod.clone())
        } else {
            let p = self.sorted().get(self.sel[1]).copied()?;
            p.service.split_once('/').map(|(n, q)| (n.to_string(), q.to_string()))
        }
    }

    /// Group the Processes page by service, or back to single processes.
    pub fn set_grouped(&mut self, on: bool) {
        if self.page != Page::Processes || !self.snap.admin {
            return;
        }
        self.grouped = on;
        self.sel[1] = 0;
        self.scroll.to_top();
        self.tops.clear();
    }

    /// "What is this pod busy with": ask the port for the chosen pod's recent log and usage; the answer opens in a window when it arrives.
    pub fn ask_busy(&mut self) {
        if self.page != Page::Processes || !self.snap.admin {
            return;
        }
        let chosen = self.selected_pod();
        // one audit line for the question, whichever it is (one place that calls the port: docs/development/ui-port-call-sites.txt)
        let (action, detail) = match &chosen {
            Some((ns, pod)) => ("system.pod_busy", format!("{ns}/{pod}")),
            None => ("system.busy", String::new()),
        };
        self.port.audit(action, &detail);
        let Some((ns, pod)) = chosen else {
            // not a pod: the same answer the assistant gives (system_busy_why), in the window
            let t = self.busy_text();
            self.open_window("What the machine is busy with (select with the mouse, Ctrl+C copies)", &t);
            return;
        };
        match self.port.ask_pod_busy(&ns, &pod) {
            Ok(()) => self.say("Reading the pod's log and usage...", true),
            Err(e) => self.say(format!("Could not read what {pod} is busy with: {e}"), false),
        }
    }

    /// What the machine is busy with, in words (the text of the chat tool `system_busy_why` and of the button on a line that is not a pod).
    pub fn busy_text(&self) -> String {
        busy::busy_why(&self.snap)
    }

    /// Open the dev cluster's service log (administrators, while a cluster is installed).
    pub fn open_cluster_log(&mut self) {
        if !self.snap.admin || !self.snap.cluster.installed {
            self.say("The dev cluster's log is for administrators, and only when a dev cluster is installed.", false);
            return;
        }
        self.port.audit("devcluster.logs", "");
        match self.port.cluster_log(LOG_LINES) {
            Ok(t) => {
                let t = if t.trim().is_empty() { "The log is empty.".to_string() } else { t };
                self.open_window("The dev cluster's log", &t);
            }
            Err(e) => self.say(format!("Could not read the dev cluster's log: {e}"), false),
        }
    }

    pub(crate) fn open_window(&mut self, title: &str, text: &str) {
        let mut t = RichText::new(A_WIN_TEXT);
        t.set_plain(text);
        self.win = Some(LogWin { title: title.to_string(), text: t, scroll: ScrollArea::new(A_WIN_SCROLL) });
        self.status = None;
    }

    pub fn close_window(&mut self) {
        self.win = None;
    }

    fn copy_text(&mut self, t: &str) {
        let n = t.chars().count();
        match self.port.copy(t) {
            Ok(()) => self.say(format!("Copied {n} characters."), true),
            Err(e) => self.say(format!("Could not copy: {e}"), false),
        }
    }

    /// Copy what is selected in the window, or all of it when nothing is.
    pub fn copy_window(&mut self) {
        let Some(w) = self.win.as_ref() else { return };
        let t = w.text.selected_text().filter(|t| !t.is_empty()).unwrap_or_else(|| w.text.plain());
        self.copy_text(&t);
    }

    fn window_event(&mut self, ev: &UiEvent) -> Flow {
        let Some(w) = self.win.as_mut() else { return Flow::Stay };
        match w.text.event(ev) {
            RichEvent::Copy(t) | RichEvent::CopyCode(t) => {
                self.copy_text(&t);
                return Flow::Stay;
            }
            RichEvent::None => {}
            _ => return Flow::Stay,
        }
        match ev {
            UiEvent::Key(UiKey::Esc) | UiEvent::Action(A_WIN_CLOSE) => self.win = None,
            UiEvent::Action(A_WIN_COPY) => self.copy_window(),
            UiEvent::Action(A_DISMISS) => self.status = None,
            UiEvent::Action(a) if w.text.owns(*a) => {}
            other => {
                w.scroll.event(other);
            }
        }
        Flow::Stay
    }

    fn list_len(&self) -> usize {
        match self.page {
            Page::Overview => 0,
            Page::Processes if self.grouped => self.groups().len(),
            Page::Processes => self.snap.procs.len(),
            Page::Agents => self.snap.runs.len(),
            Page::Hardware => self.snap.hardware.len(),
            Page::Mine => self.snap.mine.len(),
        }
    }

    pub fn choose(&mut self, i: usize) {
        let n = self.list_len();
        self.sel[index_of(self.page)] = i.min(n.saturating_sub(1));
        if let Some(&(top, h)) = self.tops.get(self.sel[index_of(self.page)]) {
            self.scroll.ensure_visible(top, h);
        }
    }

    fn say(&mut self, text: impl Into<String>, ok: bool) {
        self.status = Some((text.into(), ok));
    }

    /// Ask whether to stop (or kill) the chosen process of the open page.
    pub fn ask_signal(&mut self, hard: bool) {
        if self.grouped && self.page == Page::Processes {
            self.say("Switch grouping off to stop one process.", false);
            return;
        }
        let (pid, name, why, mine) = match self.page {
            Page::Processes if self.snap.admin => match self.sorted().get(self.sel[1]) {
                Some(p) => (p.pid, p.name.clone(), p.protected.clone(), false),
                None => return,
            },
            Page::Mine => match self.snap.mine.get(self.sel[4]) {
                Some(p) => (p.pid, p.name.clone(), p.protected.clone(), true),
                None => return,
            },
            _ => return,
        };
        if !why.is_empty() {
            self.say(format!("Process {pid} cannot be stopped: {why}."), false);
            return;
        }
        self.set_confirm(Confirm::Signal { pid, name, hard, mine });
    }

    pub fn ask_stop_all(&mut self) {
        if self.snap.runs.is_empty() {
            self.say("No run is going on.", false);
        } else {
            self.set_confirm(Confirm::StopAll);
        }
    }

    fn set_confirm(&mut self, c: Confirm) {
        let (title, text, label, danger) = match &c {
            Confirm::Signal { pid, name, hard, .. } => (if *hard { "Kill this process?" } else { "Ask this process to stop?" }, format!("{} {name} (process {pid})?", if *hard { "Kill" } else { "Ask to stop" }), if *hard { "Kill" } else { "Stop" }, *hard),
            Confirm::StopAll => ("Stop every run?", format!("Stop all {} run{}?", self.snap.runs.len(), if self.snap.runs.len() == 1 { "" } else { "s" }), "Stop all", true),
        };
        self.dlg = Some(Dialog::ask(A_CONFIRM, title, &text, label, danger));
        self.confirm = Some(c);
    }

    /// The person said yes to the question.
    pub fn run_confirmed(&mut self) {
        self.fade();
        match self.confirm.take() {
            Some(Confirm::Signal { pid, name, hard, mine }) => {
                if !mine && !self.snap.admin {
                    return;
                }
                self.port.audit(if hard { "system.kill" } else { "system.stop" }, &format!("{pid} {name}"));
                match self.port.signal(pid, hard, mine) {
                    Ok(_) => self.say(format!("{} {name} ({pid}).", if hard { "Killed" } else { "Asked to stop" }), true),
                    Err(e) => self.say(format!("Could not stop {name} ({pid}): {e}"), false),
                }
                self.refresh();
            }
            Some(Confirm::StopAll) => {
                let n = self.port.stop_all_runs();
                self.port.audit("system.agents.stop_all", &n.to_string());
                self.say(format!("Told {n} run{} to stop.", if n == 1 { "" } else { "s" }), true);
                self.refresh();
            }
            None => {}
        }
    }

    pub fn cancel_confirm(&mut self) {
        self.confirm = None;
        self.fade();
    }

    /// The card is answered: start its exit and keep it until `view` finds it closed.
    fn fade(&mut self) {
        if let Some(d) = self.dlg.take() {
            d.dismiss(self.now);
            self.fading = Some(d);
        }
    }

    fn stop_selected_run(&mut self) {
        let Some(r) = self.snap.runs.get(self.sel[2]).cloned() else { return };
        if self.port.stop_run(&r.id) {
            self.port.audit("system.agent.stop", &r.user);
            self.say(format!("Stopping {}'s run.", r.user), true);
        } else {
            self.say("That run has already ended.", false);
        }
        self.refresh();
    }

    fn confirm_event(&mut self, ev: &UiEvent) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Char('y')) | UiEvent::Key(UiKey::Enter) => {
                self.run_confirmed();
                return Flow::Stay;
            }
            UiEvent::Key(UiKey::Char('n')) => {
                self.cancel_confirm();
                return Flow::Stay;
            }
            _ => {}
        }
        let r = match (ev, self.dlg.as_mut()) {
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
            DialogEvent::Answer(_) | DialogEvent::Cancel => self.cancel_confirm(),
            _ => {}
        }
        Flow::Stay
    }

    fn page_event(&mut self, ev: &UiEvent) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Key(UiKey::Tab) => self.step(1),
            UiEvent::KeyMod(UiKey::Tab, m) => self.step(if m.shift { -1 } else { 1 }),
            UiEvent::Key(UiKey::Char(c @ '1'..='5')) => {
                if let Some(p) = self.pages().get(*c as usize - '1' as usize) {
                    self.goto(*p);
                }
            }
            UiEvent::Action(a) if self.tabs.owns(*a) => {
                self.tabs.action(*a);
                if let Some(i) = self.tabs.take_changed() {
                    if let Some(p) = self.pages().get(i) {
                        self.goto(*p);
                    }
                }
            }
            UiEvent::Action(A_DISMISS) => self.status = None,
            UiEvent::Action(A_GROUP) => self.set_grouped(!self.grouped),
            UiEvent::Action(A_BUSY) => self.ask_busy(),
            UiEvent::Action(A_LOG) => self.open_cluster_log(),
            UiEvent::Key(UiKey::Char('g')) if self.page == Page::Processes => self.set_grouped(!self.grouped),
            UiEvent::Key(UiKey::Char('b')) if self.page == Page::Processes => self.ask_busy(),
            UiEvent::Key(UiKey::Char('l')) if self.page == Page::Overview => self.open_cluster_log(),
            UiEvent::Action(a) if (A_SORT..A_SORT + Sort::ALL.len() as u32).contains(a) => self.sort = Sort::ALL[(*a - A_SORT) as usize],
            UiEvent::Action(A_STOP) => self.ask_signal(false),
            UiEvent::Action(A_KILL) => self.ask_signal(true),
            UiEvent::Action(A_RUN_STOP) => self.stop_selected_run(),
            UiEvent::Action(A_RUN_ALL) => self.ask_stop_all(),
            UiEvent::Action(A_HW_AGAIN) => self.read_hw(),
            UiEvent::Action(a) if (A_ROW..A_ROW + self.list_len() as u32).contains(a) => self.choose((*a - A_ROW) as usize),
            UiEvent::Key(UiKey::Up) if self.page != Page::Overview => self.choose(self.chosen().saturating_sub(1)),
            UiEvent::Key(UiKey::Down) if self.page != Page::Overview => self.choose(self.chosen() + 1),
            UiEvent::Key(UiKey::PageUp) if self.page != Page::Overview => self.choose(self.chosen().saturating_sub(10)),
            UiEvent::Key(UiKey::PageDown) if self.page != Page::Overview => self.choose(self.chosen() + 10),
            UiEvent::Key(UiKey::Home) if self.page != Page::Overview => self.choose(0),
            UiEvent::Key(UiKey::End) if self.page != Page::Overview => self.choose(usize::MAX),
            UiEvent::Key(UiKey::Char(c @ ('c' | 'm' | 'p' | 'n' | 'w'))) if self.page == Page::Processes => {
                if let Some(s) = Sort::ALL.iter().find(|s| s.key() == *c) {
                    self.sort = *s;
                }
            }
            UiEvent::Key(UiKey::Char('k')) if self.page == Page::Processes || self.page == Page::Mine => self.ask_signal(false),
            UiEvent::Key(UiKey::Char('K')) if self.page == Page::Processes || self.page == Page::Mine => self.ask_signal(true),
            UiEvent::Key(UiKey::Char('r')) if self.page == Page::Hardware => self.read_hw(),
            UiEvent::Key(UiKey::Char('x')) if self.page == Page::Agents => self.stop_selected_run(),
            UiEvent::Key(UiKey::Char('X')) if self.page == Page::Agents => self.ask_stop_all(),
            other => {
                self.scroll.event(other);
            }
        }
        Flow::Stay
    }
}

fn heat(th: &Theme, pct: f32) -> [u8; 4] {
    if pct >= HOT {
        th.err
    } else if pct >= WARM {
        th.amber
    } else {
        th.ok
    }
}

/// A row of the open list: a title with a figure on the right and a line of detail.
struct RowData {
    title: String,
    right: String,
    detail: String,
    /// The name the screen reader says.
    name: String,
}

impl SystemApp {
    fn rows(&self) -> Vec<RowData> {
        match self.page {
            Page::Overview => Vec::new(),
            Page::Processes if self.grouped => self
                .groups()
                .iter()
                .map(|g| RowData {
                    title: g.name.clone(),
                    right: format!("{:.0}% · {}", g.cpu, human_bytes(g.rss)),
                    detail: format!("{} process{}", g.count, if g.count == 1 { "" } else { "es" }),
                    name: format!("{} {} processes", g.name, g.count),
                })
                .collect(),
            Page::Processes => self
                .sorted()
                .iter()
                .map(|p| {
                    let mut detail = p.user.clone();
                    if !p.service.is_empty() {
                        detail = format!("{detail} · {}", p.service);
                    }
                    if !p.protected.is_empty() {
                        detail = format!("{detail} · {}", p.protected);
                    }
                    RowData { title: format!("{} ({})", p.name, p.pid), right: format!("{:.0}% · {} · read {}/s · write {}/s", p.cpu, human_bytes(p.rss), human_bytes(p.io_read as u64), human_bytes(p.io_write as u64)), detail, name: format!("{} {}", p.name, p.pid) }
                })
                .collect(),
            Page::Agents => self
                .snap
                .runs
                .iter()
                .map(|r| RowData {
                    title: r.user.clone(),
                    right: format!("{} steps{}", r.steps, if r.pending > 0 { format!(", {} waiting", r.pending) } else { String::new() }),
                    detail: format!("{} · {}", r.prompt, r.last),
                    name: format!("{}'s run", r.user),
                })
                .collect(),
            Page::Hardware => self.snap.hardware.iter().map(|l| RowData { title: l.clone(), right: String::new(), detail: String::new(), name: l.clone() }).collect(),
            Page::Mine => self
                .snap
                .mine
                .iter()
                .map(|p| {
                    let mut detail = format!("{} · {}", p.owner, p.what);
                    if !p.net.is_empty() {
                        detail = format!("{detail} · {}", p.net);
                    }
                    if !p.protected.is_empty() {
                        detail = format!("{detail} · {}", p.protected);
                    }
                    RowData { title: format!("{} ({})", p.name, p.pid), right: String::new(), detail, name: format!("{} {}", p.name, p.pid) }
                })
                .collect(),
        }
    }

    fn row_height(&self, m: &Metrics, d: &RowData) -> f32 {
        let (body, small) = (m.size(TypeRole::Body), m.size(TypeRole::Small));
        let h = BOTH_SIDES * m.gap(Space::Md) + m.leading(body) + if d.detail.is_empty() { 0.0 } else { m.leading(small) };
        h.max(m.min_target())
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_row(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, i: usize, d: &RowData, at: (f32, f32), w: f32, h: f32) {
        let (body, small) = (m.size(TypeRole::Body), m.size(TypeRole::Small));
        let pad = m.gap(Space::Md);
        let on = i == self.sel[index_of(self.page)];
        let r = Rect::new(at.0, at.1, w, h);
        widgets::surface(c, th, m, r, if on { th.card_sel } else { th.card }, Radius::Sm, false);
        if on {
            c.outline(r, m.radius(Radius::Sm), m.tokens.focus_width(), th.accent);
        }
        c.hit(r, Hit::new(A_ROW + i as u32, d.name.clone(), Role::ListItem).with_state(if on { Hit::SELECTED } else { 0 }).with_value(d.right.clone()));
        let rw = if d.right.is_empty() { 0.0 } else { c.measure(small, &d.right, TextStyle::Regular) + pad };
        let title = fit(c, body, &d.title, TextStyle::Bold, (w - BOTH_SIDES * pad - rw).max(0.0));
        let ty = r.y + (h - m.leading(body) - if d.detail.is_empty() { 0.0 } else { m.leading(small) }) / 2.0;
        c.text(r.x + pad, ty, body, th.text, &title, TextStyle::Bold);
        if !d.right.is_empty() {
            c.text(r.right() - pad - rw + pad, ty + (m.leading(body) - small) / 2.0, small, th.muted, &d.right, TextStyle::Regular);
        }
        if !d.detail.is_empty() {
            let t = fit(c, small, &d.detail, TextStyle::Regular, (w - BOTH_SIDES * pad).max(0.0));
            c.text(r.x + pad, ty + m.leading(body), small, th.dim, &t, TextStyle::Regular);
        }
    }

    fn draw_list(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let rows = self.rows();
        let gap = m.gap(Space::Xs);
        let mut scroll = std::mem::replace(&mut self.scroll, ScrollArea::new(A_SCROLL));
        let mut tops = Vec::new();
        if rows.is_empty() {
            let why = self.hw_why.clone();
            let msg = match self.page {
                Page::Hardware if !why.is_empty() => why.as_str(),
                Page::Agents => "No assistant run is going on.",
                Page::Mine => "No program was started for you.",
                Page::Processes => "No process was listed.",
                _ => "Nothing to show.",
            };
            c.text(area.x, area.y, m.size(TypeRole::Body), th.dim, msg, TextStyle::Regular);
        }
        scroll.draw(c, th, m, area, &mut |cc0, view| {
            let mut cc = HitClip::over(cc0, view, m.min_target());
            let mut y = 0.0;
            for (i, d) in rows.iter().enumerate() {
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

    /// One card of the overview; returns its height.
    #[allow(clippy::too_many_arguments)]
    fn card(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, title: &str, big: &str, big_col: [u8; 4], beside: &str) {
        let (cap, large, small) = (m.size(TypeRole::Caption), m.size(TypeRole::Heading), m.size(TypeRole::Small));
        let pad = m.gap(Space::Md);
        widgets::surface(c, th, m, r, th.card, Radius::Md, false);
        c.text(r.x + pad, r.y + pad, cap, th.dim, title, TextStyle::Bold);
        let by = r.y + pad + m.leading(cap);
        let bw = c.text(r.x + pad, by, large, big_col, big, TextStyle::Bold);
        let t = fit(c, small, beside, TextStyle::Regular, (r.w - BOTH_SIDES * pad - bw - pad).max(0.0));
        c.text(r.x + pad + bw + pad, by + (m.leading(large) - small) / 2.0, small, th.muted, &t, TextStyle::Regular);
        c.hit(r, Hit::new(0, title, Role::Text).with_value(format!("{big} {beside}")));
    }

    fn card_height(&self, m: &Metrics) -> f32 {
        let (cap, large, small) = (m.size(TypeRole::Caption), m.size(TypeRole::Heading), m.size(TypeRole::Small));
        BOTH_SIDES * m.gap(Space::Md) + m.leading(cap) + m.leading(large) + m.gap(Space::Xs) + m.leading(small) * BOTH_SIDES + m.em(SPARK_EM)
    }

    fn draw_overview(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let s = self.snap.clone();
        let mut scroll = std::mem::replace(&mut self.scroll, ScrollArea::new(A_SCROLL));
        scroll.draw(c, th, m, area, &mut |cc0, view| {
            let mut c = HitClip::over(cc0, view, m.min_target());
            let c: &mut dyn Canvas = &mut c;
            let (gap, pad) = (m.gap(Space::Md), m.gap(Space::Md));
            let (small, body) = (m.size(TypeRole::Small), m.size(TypeRole::Body));
            let ch = self.card_height(m);
            let wide = view.w >= m.em(CARDS_ROW_EM);
            let cw = if wide { (view.w - BOTH_SIDES * gap) / CARD_COLUMNS } else { view.w };
            let cards = [(0.0, 0.0), if wide { (cw + gap, 0.0) } else { (0.0, ch + gap) }, if wide { (BOTH_SIDES * (cw + gap), 0.0) } else { (0.0, BOTH_SIDES * (ch + gap)) }];
            // processor with its history
            let r = Rect::new(cards[0].0, cards[0].1, cw, ch);
            self.card(c, th, m, r, "PROCESSOR", &format!("{:.0}%", s.cpu_now), heat(th, s.cpu_now), &format!("{} core{}", s.cpus, if s.cpus == 1 { "" } else { "s" }));
            let spark = Rect::new(r.x + pad, r.bottom() - pad - m.em(SPARK_EM), r.w - BOTH_SIDES * pad, m.em(SPARK_EM));
            c.rrect(spark, m.radius(Radius::Sm), th.well);
            let bw = spark.w / HISTORY as f32;
            let off = HISTORY.saturating_sub(s.history.len());
            for (i, v) in s.history.iter().rev().take(HISTORY).rev().enumerate() {
                let h = (spark.h * v / PERCENT).clamp(1.0, spark.h);
                c.rect(Rect::new(spark.x + (off + i) as f32 * bw, spark.bottom() - h, (bw - 1.0).max(1.0), h), heat(th, *v));
            }
            // memory
            let r = Rect::new(cards[1].0, cards[1].1, cw, ch);
            let frac = if s.mem_total == 0 { 0.0 } else { s.mem_used as f32 / s.mem_total as f32 };
            self.card(c, th, m, r, "MEMORY", &format!("{:.0}%", frac * PERCENT), heat(th, frac * PERCENT), &format!("{} of {}", human_bytes(s.mem_used), human_bytes(s.mem_total)));
            let mut y = r.bottom() - pad - m.em(SPARK_EM);
            let bar = Rect::new(r.x + pad, y, r.w - BOTH_SIDES * pad, m.gap(Space::Md));
            c.rrect(bar, bar.h / 2.0, th.well);
            c.rrect(Rect::new(bar.x, bar.y, (bar.w * frac.clamp(0.0, 1.0)).max(bar.h.min(bar.w * frac)), bar.h), bar.h / 2.0, heat(th, frac * PERCENT));
            y += bar.h + m.gap(Space::Xxs);
            let swap = if s.swap_total > 0 { format!("swap {} of {}", human_bytes(s.swap_used), human_bytes(s.swap_total)) } else { "no swap".to_string() };
            let t = fit(c, small, &swap, TextStyle::Regular, bar.w);
            c.text(bar.x, y, small, th.dim, &t, TextStyle::Regular);
            y += m.leading(small);
            let t = fit(c, small, &s.zram, TextStyle::Regular, bar.w);
            c.text(bar.x, y, small, th.dim, &t, TextStyle::Regular);
            // load, uptime, heat
            let r = Rect::new(cards[2].0, cards[2].1, cw, ch);
            self.card(c, th, m, r, "LOAD AND UPTIME", &format!("{:.2}", s.load.0), th.text, &format!("{:.2} · {:.2} (5 and 15 min)", s.load.1, s.load.2));
            let mut y = r.bottom() - pad - m.em(SPARK_EM);
            let t = fit(c, body, &format!("up {}", human_duration(s.uptime_s)), TextStyle::Regular, r.w - BOTH_SIDES * pad);
            c.text(r.x + pad, y, body, th.text, &t, TextStyle::Regular);
            y += m.leading(body);
            let (line, col) = match s.temp {
                Some(t) => (format!("hottest sensor {t:.0} °C"), if t >= TEMP_HOT { th.err } else if t >= TEMP_WARM { th.amber } else { th.muted }),
                None => ("no temperature sensor".to_string(), th.dim),
            };
            let t = fit(c, small, &line, TextStyle::Regular, r.w - BOTH_SIDES * pad);
            c.text(r.x + pad, y, small, col, &t, TextStyle::Regular);
            if s.scheduler {
                let t = fit(c, small, "flows scheduler running", TextStyle::Regular, r.w - BOTH_SIDES * pad);
                c.text(r.x + pad, y + m.leading(small), small, th.ok, &t, TextStyle::Regular);
            }
            // the rows: label and value
            let mut y = if wide { ch + gap } else { BOTH_SIDES * (ch + gap) + ch + gap };
            let lw = m.em(LABEL_EM).min(view.w / BOTH_SIDES);
            let vw = (view.w - lw).max(0.0);
            let row = |c: &mut dyn Canvas, y: &mut f32, label: &str, value: &str, col: [u8; 4]| {
                let lines = wrap(c, body, TextStyle::Regular, value, vw);
                c.text(0.0, *y, body, th.text, label, TextStyle::Bold);
                for l in &lines {
                    c.text(lw, *y, body, col, l, TextStyle::Regular);
                    *y += m.leading(body);
                }
                if lines.is_empty() {
                    *y += m.leading(body);
                }
                c.hit(Rect::new(0.0, *y - m.leading(body) * lines.len().max(1) as f32, view.w, m.leading(body) * lines.len().max(1) as f32), Hit::new(0, label, Role::Text).with_value(value));
                *y += m.gap(Space::Xs);
            };
            for d in &s.disks {
                let used = d.total.saturating_sub(d.free);
                let frac = if d.total == 0 { 0.0 } else { used as f32 / d.total as f32 };
                row(c, &mut y, &d.label, &format!("{} free of {}", human_bytes(d.free), human_bytes(d.total)), heat(th, frac * PERCENT));
            }
            row(c, &mut y, "Network", &format!("↓ {}/s    ↑ {}/s{}", human_bytes(s.net.0 as u64), human_bytes(s.net.1 as u64), s.mac.as_ref().map(|m| format!("    {m}")).unwrap_or_default()), th.muted);
            row(c, &mut y, "Disk activity", &format!("read {}/s    write {}/s", human_bytes(s.disk_io.0 as u64), human_bytes(s.disk_io.1 as u64)), th.muted);
            row(c, &mut y, "Host name", &s.host_name, th.muted);
            for (i, l) in s.gpu.iter().enumerate() {
                row(c, &mut y, if i == 0 { "Graphics" } else { "" }, l, th.muted);
            }
            if !s.sound.is_empty() {
                row(c, &mut y, "Sound", &s.sound, if s.sound.starts_with("no sound output") { th.amber } else { th.muted });
            }
            let waiting: usize = s.runs.iter().map(|r| r.pending).sum();
            let txt = if s.runs.is_empty() { "none running".to_string() } else { format!("{} running{}", s.runs.len(), if waiting > 0 { format!(", {waiting} waiting for an answer") } else { String::new() }) };
            row(c, &mut y, "Agents", &txt, if waiting > 0 { th.amber } else { th.muted });
            row(c, &mut y, "About", &s.about, th.muted);
            if s.cluster.installed {
                let col = match s.cluster.state.as_str() {
                    "running" => th.ok,
                    "failed" => th.err,
                    "stopped" => th.dim,
                    _ => th.amber,
                };
                row(c, &mut y, "Cluster", &s.cluster.line, col);
            }
            y
        });
        self.scroll = scroll;
    }
}

impl SystemApp {
    /// The log window over the page: its title, Copy and Close, and the text in a scroll area.
    fn draw_window(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let Some(mut w) = self.win.take() else { return };
        let (heading, gap) = (m.size(TypeRole::Heading), m.gap(Space::Md));
        let title = fit(c, heading, &w.title, TextStyle::Bold, area.w);
        c.text(area.x, area.y, heading, th.text, &title, TextStyle::Bold);
        let mut y = area.y + m.leading(heading) + gap;
        let specs = [ButtonSpec { key_hint: Some("Ctrl+C"), ..ButtonSpec::new("Copy", A_WIN_COPY, false) }, ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Close", A_WIN_CLOSE, false) }];
        y = widgets::button_flow(c, th, m, Rect::new(area.x, y, area.w, area.h), &specs).bottom + gap;
        let window = Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0));
        w.text.set_hover(None);
        let text = &mut w.text;
        w.scroll.draw(c, th, m, window, &mut |cc, view| text.draw_in_scroll(cc, th, m, view, (window.x, window.y - view.top)));
        self.win = Some(w);
    }
}

impl UiApp for SystemApp {
    /// The keyboard walk (F-SDK-284, F-SDK-7495, lane W4-W2 2026-12-02): Tab and Shift+Tab move a focus ring over the buttons and tabs, Enter or Space press the
    /// focused one. Key decision: Tab used to step the pages; the digits 1 to 5 still jump to a page and each page tab is a control the walk visits. Remove this method (and the test `the_keyboard_walk_reaches_every_button_and_tab`) to turn the walk off.
    fn wants_walk(&self) -> bool {
        true
    }

    fn tool_specs(&self) -> Vec<iyakki_ui_sdk::assistant::ToolSpec> {
        chat_tools::tool_specs()
    }
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        SystemApp::run_tool(self, tool, args_json)
    }
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "System".into()
    }

    fn hint(&self) -> String {
        match self.page {
            _ if self.win.is_some() => "↑↓ PgUp PgDn scroll · drag selects · Ctrl+C copies · Esc closes".into(),
            Page::Overview => "Tab or 1-5 pages · figures update every second · l cluster log · Esc back".into(),
            Page::Processes => "↑↓ choose · c m p n sort · g by service · b what is it busy with · k stop · K kill · Tab next page · Esc back".into(),
            Page::Agents => "↑↓ choose · x stop this run · X stop all · Tab next page · Esc back".into(),
            Page::Hardware => "↑↓ PgUp PgDn scroll · r read again · Tab next page · Esc back".into(),
            Page::Mine => "↑↓ choose · k stop · K kill · Tab next page · Esc back".into(),
        }
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    fn wants_all_keys(&self) -> bool {
        true
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.now = cx.now_ms;
        if matches!(ev, UiEvent::Tick) {
            if let Some((pod, text)) = self.port.take_pod_busy() {
                self.open_window(&format!("What {pod} is busy with"), &text);
            }
            if self.last_ms.is_none_or(|t| cx.now_ms.saturating_sub(t) >= REFRESH_MS) {
                self.last_ms = Some(cx.now_ms);
                if self.confirm.is_none() {
                    self.refresh();
                }
            }
            return Flow::Stay;
        }
        if self.confirm.is_some() {
            return self.confirm_event(ev);
        }
        if self.win.is_some() {
            // a tap on a page tab leaves the window for that page
            if matches!(ev, UiEvent::Action(a) if self.tabs.owns(*a)) {
                self.win = None;
            } else {
                return self.window_event(ev);
            }
        }
        self.page_event(ev)
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = cx.colors_with_accent(accent(cx.colors()));
        let m = cx.metrics();
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        let g = m.gutter();
        let (x, width) = (g, (w - 2.0 * g).max(0.0));
        let gap = m.gap(Space::Md);
        let mut y = gap;
        y += self.tabs.draw(c, &th, &m, Rect::new(x, y, width, h)) + gap;

        // the buttons of the page
        let sort_specs: Vec<ButtonSpec> = Sort::ALL.iter().enumerate().map(|(i, s)| ButtonSpec { key_hint: None, ..ButtonSpec::new(sort_label(*s), A_SORT + i as u32, *s == self.sort) }).collect();
        let page = self.page;
        let have = self.list_len() > 0;
        let specs: Vec<ButtonSpec> = match page {
            Page::Processes => {
                let mut v = sort_specs;
                v.push(ButtonSpec { enabled: have, key_hint: Some("k"), ..ButtonSpec::new("Stop", A_STOP, false) });
                v.push(ButtonSpec { enabled: have, key_hint: Some("K"), ..ButtonSpec::new("Kill", A_KILL, false) });
                v.push(ButtonSpec { key_hint: Some("g"), ..ButtonSpec::new(if self.grouped { "Single processes" } else { "By service" }, A_GROUP, self.grouped) });
                v.push(ButtonSpec { enabled: have, key_hint: Some("b"), ..ButtonSpec::new("What is it busy with", A_BUSY, false) });
                v.iter_mut().for_each(|b| b.danger = b.action == A_KILL);
                v
            }
            Page::Mine => vec![ButtonSpec { enabled: have, key_hint: Some("k"), ..ButtonSpec::new("Stop", A_STOP, false) }, ButtonSpec { enabled: have, danger: true, key_hint: Some("K"), ..ButtonSpec::new("Kill", A_KILL, false) }],
            Page::Agents => vec![ButtonSpec { enabled: have, key_hint: Some("x"), ..ButtonSpec::new("Stop this run", A_RUN_STOP, false) }, ButtonSpec { enabled: have, danger: true, key_hint: Some("X"), ..ButtonSpec::new("Stop all runs", A_RUN_ALL, false) }],
            Page::Hardware => vec![ButtonSpec { key_hint: Some("r"), ..ButtonSpec::new("Read again", A_HW_AGAIN, false) }],
            Page::Overview if self.snap.admin && self.snap.cluster.installed => vec![ButtonSpec { key_hint: Some("l"), ..ButtonSpec::new("Cluster log", A_LOG, false) }],
            Page::Overview => Vec::new(),
        };
        if !specs.is_empty() {
            let end = widgets::button_flow(c, &th, &m, Rect::new(x, y, width, h), &specs);
            y = end.bottom + gap;
        }
        if page == Page::Processes {
            let small = m.size(TypeRole::Small);
            c.text(x, y, small, th.muted, &format!("sorted by {}", self.sort.label()), TextStyle::Regular);
            y += m.leading(small) + gap;
        }

        // the answer to the last action
        if let Some((text, good)) = self.status.clone() {
            let cap = m.size(TypeRole::Small);
            let rows = wrap(c, cap, TextStyle::Regular, &text, width);
            let top = y;
            for row in rows.iter().take(2) {
                c.text(x, y, cap, if good { th.ok } else { th.err }, row, TextStyle::Regular);
                y += m.leading(cap);
            }
            c.hit(Rect::new(x, top, width, (y - top).max(m.min_target())), Hit::new(A_DISMISS, "Dismiss message", Role::Button).with_value(text));
            y += gap;
        }

        let room = Rect::new(x, y, width, (h - y - g).max(0.0));
        if self.win.is_some() {
            self.draw_window(c, &th, &m, room);
        } else if page == Page::Overview {
            self.draw_overview(c, &th, &m, room);
        } else {
            self.draw_list(c, &th, &m, room);
        }
        if let Some(d) = &self.dlg {
            d.run(cx.now_ms);
            d.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h));
        }
        self.now = cx.now_ms;
        if let Some(d) = &self.fading {
            d.run(cx.now_ms);
            if d.is_closed(&m) {
                self.fading = None;
            } else {
                d.draw_closing(c, &th, &m, Rect::new(0.0, 0.0, w, h));
            }
        }
    }
}

fn sort_label(s: Sort) -> &'static str {
    match s {
        Sort::Cpu => "Processor",
        Sort::Memory => "Memory",
        Sort::Pid => "Number",
        Sort::Name => "Name",
        Sort::Write => "Disk writes",
    }
}

#[cfg(test)]
mod tests;
