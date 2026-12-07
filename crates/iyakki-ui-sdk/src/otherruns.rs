//! The Board tab's list of the runs of the person's OTHER workspaces (F-IDE-108; F-IDE-104 made the read).
//!
//! WHAT: [`OtherRuns`] reads the core's runs through the SDK's `WorkPort::runs` (the core's `WorkApi::items`, chat tool `work_items`) and gives the screen
//! the words: a heading and one line per run (workspace, title, state, what it waits for, the work id), what waits for the person first, at most
//! [`MAX_ROWS`] rows and "and N more". It is read only: it has no way to ask for a change (cancel, pause and stop are the ledger's own tools, asked first).
//! The open workspace's own runs are left out (the Board is its tasks). The host draws the lines; this file holds no pixels.
//! HOW TO REMOVE: delete this file and `otherruns_tests.rs` and their lines in lib.rs, and the Board tab's strip in the AI IDE.

use crate::work::{WorkError, WorkPort, WorkRun};

/// The core is read on the first tick and then every this many ticks (a tick is the app's one-second timer).
pub const REFRESH_TICKS: u32 = 5;
/// `poll` reads the core this many frames after the last read (the screen draws about 30 frames a second).
pub const REFRESH_FRAMES: u64 = 150;
/// The most rows drawn.
pub const MAX_ROWS: usize = 5;

pub struct OtherRuns {
    port: Box<dyn WorkPort>,
    session: String,
    ticks: u32,
    loaded: bool,
    last_frame: u64,
    rows: Vec<WorkRun>,
    error: Option<String>,
}

fn waits(r: &WorkRun) -> bool {
    r.state == "needs approval"
}

impl OtherRuns {
    pub fn new(port: Box<dyn WorkPort>, session: &str) -> OtherRuns {
        OtherRuns { port, session: session.to_string(), ticks: 0, loaded: false, last_frame: 0, rows: vec![], error: None }
    }

    /// The open workspace changed.
    pub fn set_session(&mut self, s: &str) {
        if self.session != s {
            self.session = s.to_string();
            self.loaded = false;
        }
    }

    /// One second: read the core on the first tick and then every [`REFRESH_TICKS`].
    pub fn tick(&mut self) {
        if self.loaded {
            self.ticks += 1;
            if self.ticks < REFRESH_TICKS {
                return;
            }
        }
        self.ticks = 0;
        self.loaded = true;
        match self.port.runs("") {
            Ok(mut all) => {
                all.retain(|r| r.workspace != self.session);
                all.sort_by_key(|r| !waits(r));
                self.rows = all;
                self.error = None;
            }
            // a core with no ledger is not something to draw
            Err(WorkError::Unavailable) => {
                self.rows.clear();
                self.error = None;
            }
            Err(WorkError::Refused(e)) => {
                self.rows.clear();
                self.error = Some(e);
            }
        }
    }

    /// The host's frame counter: read the core when never read, then every [`REFRESH_FRAMES`] frames (about five seconds), whatever the frame rate.
    pub fn poll(&mut self, frame: u64) {
        if !self.loaded || frame.saturating_sub(self.last_frame) >= REFRESH_FRAMES || frame < self.last_frame {
            self.last_frame = frame;
            self.loaded = false;
            self.ticks = 0;
            self.tick();
        }
    }

    /// The frame of the last read.
    pub fn last_read(&self) -> u64 {
        self.last_frame
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// `Other workspaces: 3 runs, 1 waiting for you` (empty when there are none).
    pub fn heading(&self) -> String {
        if self.rows.is_empty() {
            return String::new();
        }
        let w = self.rows.iter().filter(|r| waits(r)).count();
        format!("Other workspaces: {} run{}{}", self.rows.len(), if self.rows.len() == 1 { "" } else { "s" }, if w > 0 { format!(", {w} waiting for you") } else { String::new() })
    }

    /// One line per run, what waits first, cut to [`MAX_ROWS`] and "and N more".
    pub fn lines(&self) -> Vec<String> {
        let mut out: Vec<String> = self.rows.iter().take(MAX_ROWS).map(line).collect();
        if self.rows.len() > MAX_ROWS {
            out.push(format!("and {} more", self.rows.len() - MAX_ROWS));
        }
        out
    }
}

fn line(r: &WorkRun) -> String {
    let title = if r.title.is_empty() { &r.id } else { &r.title };
    let mut s = format!("{}: {} ({}{}{})", r.workspace, title, r.state, if r.pct > 0 { format!(", {}%", r.pct) } else { String::new() }, if r.paused { ", paused" } else { "" });
    if !r.waits_for.is_empty() {
        s.push_str(&format!(" - {}", r.waits_for));
    }
    s.push_str(&format!(" [{}]", r.id));
    s
}

#[cfg(test)]
#[path = "otherruns_tests.rs"]
mod tests;
