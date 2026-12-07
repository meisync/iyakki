//! `JobsView`: the strip of detached jobs as a component (F-SDK-331): each job with its state, a Log button that opens the tail of its output, Stop on a running
//! job and Dismiss on an ended one, over a [`RunLogPort`]. It is what the chat and the AI IDE's chat pane draw above their input, and what the full RUNS
//! screen's jobs page is made of, so the old `iyakki-tile-runlog::jobs` strip has a replacement that follows the SDK's rules (names, targets, no machine access).
//!
//! ```text
//! let mut v = JobsView::new(Box::new(port), 5000);     // the port is the shell's over the engine's jobs, or MemRunLog
//! event(Tick):    v.tick(cx.now_ms);                   // reads the jobs when due: a second with work, three without
//! event(Action):  if v.action(a) { return }            // Log, Stop, Dismiss and the rows
//! event(Key):     if v.key(k) { return }               // Esc closes an open log and is used up; any other key is not the view's
//! view:           v.draw(c, th, m, area);
//! ```
//!
//! The view never reads a job, a log or a clock itself: everything comes through the port, which writes the audit line `job.stop` when a stop is asked. A job
//! is asked to stop once however often Stop is tapped; a read that fails shows the port's own sentence. The list uses `action_base` and the actions that follow
//! it (`ListView::ACTIONS` and the row buttons): keep them free.

use crate::canvas::{fit, Canvas, TextStyle};
use crate::event::UiKey;
use crate::geom::Rect;
use crate::listview::{Item, ListStyle, ListView, Select};
use crate::runlog::{Job, RunLogPort, LOG_BYTES, QUIET_AFTER_SECS};
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::Space;

/// How often the jobs are read again, in milliseconds of the host's clock: with something to show, and with nothing.
pub const BUSY_MS: u64 = 1000;
pub const IDLE_MS: u64 = 3000;
/// The log takes this share of the area's height when it is open (the list keeps the rest).
const LOG_SHARE: f32 = 0.5;

/// The open log of one job: its tail as lines.
struct OpenLog {
    id: String,
    lines: Vec<String>,
    seen_len: u64,
}

pub struct JobsView {
    port: Box<dyn RunLogPort>,
    list: ListView,
    jobs: Vec<Job>,
    stopping: std::collections::BTreeSet<String>,
    open: Option<OpenLog>,
    status: Option<String>,
    now: u64,
    wall: u64,
    due: Option<u64>,
}

impl JobsView {
    pub fn new(port: Box<dyn RunLogPort>, action_base: u32) -> JobsView {
        let mut list = ListView::new(action_base, Select::Single);
        list.pick.searchable = false;
        list.style = ListStyle::Cards;
        JobsView { port, list, jobs: Vec::new(), stopping: Default::default(), open: None, status: None, now: 0, wall: 0, due: None }
    }

    /// The jobs as the engine listed them at the last read (running first).
    pub fn jobs(&self) -> &[Job] {
        &self.jobs
    }
    /// The id of the job whose log is open.
    pub fn open_log(&self) -> Option<&str> {
        self.open.as_ref().map(|o| o.id.as_str())
    }
    /// The lines of the open log (its tail).
    pub fn log_lines(&self) -> Vec<String> {
        self.open.as_ref().map(|o| o.lines.clone()).unwrap_or_default()
    }
    /// The sentence of the last failure of the port, until the next good read.
    pub fn status(&self) -> Option<&str> {
        self.status.as_deref()
    }

    /// The host's heartbeat: read the jobs when they are due (the first tick reads at once).
    pub fn tick(&mut self, now_ms: u64) {
        self.now = now_ms;
        self.list.clock_ms = now_ms;
        self.poll(false);
    }

    fn poll(&mut self, force: bool) {
        if !force && self.due.is_some_and(|d| self.now < d) {
            return;
        }
        self.wall = self.port.now_ms();
        match self.port.jobs() {
            Ok(mut list) => {
                self.status = None;
                // the running ones first, each group as the engine listed them
                list.sort_by_key(|j| !j.running());
                self.jobs = list;
            }
            Err(e) => {
                self.status = Some(e);
                self.due = Some(self.now + IDLE_MS);
                return;
            }
        }
        let jobs = &self.jobs;
        self.stopping.retain(|id| jobs.iter().any(|j| &j.id == id && j.running()));
        self.sync_items();
        self.refresh_log();
        self.due = Some(self.now + if self.jobs.is_empty() && self.open.is_none() { IDLE_MS } else { BUSY_MS });
    }

    fn sync_items(&mut self) {
        let items = self
            .jobs
            .iter()
            .map(|j| {
                let stopping = self.stopping.contains(&j.id);
                let buttons: &[&str] = match (j.running(), stopping) {
                    (true, false) => &["Log", "Stop"],
                    (true, true) => &["Log"],
                    (false, _) => &["Log", "Dismiss"],
                };
                let detail = if stopping { "Stopping\u{2026}".to_string() } else { j.state.label() };
                let working = j.running() && !stopping && j.quiet_secs(self.wall) < QUIET_AFTER_SECS;
                Item::new(&j.id, &j.label).with_detail(&detail).with_buttons(buttons).with_spin(working)
            })
            .collect();
        self.list.set_items(items);
    }

    fn refresh_log(&mut self) {
        let Some(o) = self.open.as_mut() else { return };
        let len = self.port.job_log_len(&o.id);
        if len == o.seen_len {
            return;
        }
        if let Ok(text) = self.port.job_log(&o.id, LOG_BYTES) {
            o.seen_len = len;
            o.lines = text.lines().map(str::to_string).collect();
        }
    }

    /// Open the log of a job, or close it when it is the open one.
    fn toggle_log(&mut self, id: &str) {
        if self.open.as_ref().is_some_and(|o| o.id == id) {
            self.open = None;
            return;
        }
        if !self.jobs.iter().any(|j| j.id == id) {
            return;
        }
        self.open = Some(OpenLog { id: id.to_string(), lines: Vec::new(), seen_len: u64::MAX });
        self.refresh_log();
    }

    /// Stop a running job (once) or dismiss an ended one.
    fn stop_or_dismiss(&mut self, id: &str) {
        let Some(j) = self.jobs.iter().find(|j| j.id == id).cloned() else { return };
        if j.running() {
            if !self.stopping.insert(j.id.clone()) {
                return;
            }
            self.sync_items();
            if let Err(e) = self.port.stop_job(&j.id) {
                self.stopping.remove(&j.id);
                self.sync_items();
                self.status = Some(e);
            }
        } else {
            if let Err(e) = self.port.dismiss_job(&j.id) {
                self.status = Some(e);
            }
            if self.open.as_ref().is_some_and(|o| o.id == j.id) {
                self.open = None;
            }
            self.poll(true);
        }
    }

    /// F-SDK-9303: read the jobs now, whatever the clock says (a chat tool asks "what is running" and wants the answer, not the one from a second ago).
    pub fn refresh(&mut self) {
        self.poll(true);
    }

    /// F-SDK-9303: stop a running job by its id (the chat tool `chat_job_stop`; the same call as the Stop button). `Err`: no such job, or it is not
    /// running. The port audits the stop.
    pub fn stop(&mut self, id: &str) -> Result<String, String> {
        match self.jobs.iter().find(|j| j.id == id) {
            None => Err(format!("There is no job {id}.")),
            Some(j) if !j.running() => Err(format!("The job {id} is not running.")),
            Some(_) => {
                self.stop_or_dismiss(id);
                match &self.status {
                    Some(e) => Err(e.clone()),
                    None => Ok(format!("Stopping {id}.")),
                }
            }
        }
    }

    /// A tap on a row or on one of its buttons. True when the action was the view's.
    pub fn action(&mut self, a: u32) -> bool {
        if !self.list.owns(a) {
            return false;
        }
        self.list.action(a);
        if let Some((id, slot)) = self.list.take_button() {
            match self.list.items().iter().find(|i| i.id == id).and_then(|i| i.buttons.get(slot)).map(String::as_str) {
                Some("Log") => self.toggle_log(&id),
                Some("Stop") | Some("Dismiss") => self.stop_or_dismiss(&id),
                _ => {}
            }
        }
        let _ = self.list.take_activated();
        true
    }

    /// A key. Esc closes an open log and is used up (true); every other key, and Esc with no log open, is not the view's (false).
    pub fn key(&mut self, k: UiKey) -> bool {
        if k == UiKey::Esc && self.open.is_some() {
            self.open = None;
            return true;
        }
        false
    }

    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let small = m.size(TypeRole::Small);
        let mut list_area = area;
        if let Some(s) = self.status.clone() {
            let line = fit(c, small, &s, TextStyle::Regular, area.w);
            c.text(area.x, area.y, small, th.err, &line, TextStyle::Regular);
            let h = m.leading(small) + m.gap(Space::Sm);
            list_area = Rect::new(area.x, area.y + h, area.w, (area.h - h).max(0.0));
        }
        if self.jobs.is_empty() {
            c.text(list_area.x, list_area.y, m.size(TypeRole::Body), th.dim, "No detached jobs.", TextStyle::Regular);
            return;
        }
        let log_h = if self.open.is_some() { list_area.h * LOG_SHARE } else { 0.0 };
        self.list.draw(c, th, m, Rect::new(list_area.x, list_area.y, list_area.w, (list_area.h - log_h).max(0.0)));
        if let Some(o) = &self.open {
            let top = list_area.bottom() - log_h + m.gap(Space::Sm);
            let step = m.leading(small);
            let room = (((list_area.bottom() - top) / step).floor() as usize).max(1);
            // the tail: the last lines that fit
            let skip = o.lines.len().saturating_sub(room);
            for (i, l) in o.lines.iter().skip(skip).enumerate() {
                let line = fit(c, small, l, TextStyle::Regular, list_area.w);
                c.text(list_area.x, top + i as f32 * step, small, th.muted, &line, TextStyle::Regular);
            }
        }
    }
}
