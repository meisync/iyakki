//! The last decisions about a touchpad sweep, in plain words (`iyakki dev pad trace`, KI-4810).
//!
//! A Home sweep that does nothing was a guess three times: nobody could say whether the pad counted the fingers, whether the travel was
//! long enough, or which state of the shell refused the page turn. The input thread (the pad's state machine, `iyakki-apps` touchpad)
//! and the shell (the Home swipe and the sideways scroll) write each decision here; the newest [`KEEP`] are kept in memory and published
//! as a small report file beside the touch report (`touchfacts`), which developer mode reads back. Read-only for the reader.
//!
//! What is kept: the time, how many fingers the pad counted, the direction and the travel as a share of the pad's width, the states the
//! pad's state machine went through, and the outcome with its exact reason. Never a finger position, a key or a text.

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};

/// The report file the shell writes and developer mode reads (the `/run` folder of the UI socket, beside the touch report).
pub const TRACE_FILE: &str = "/run/iyakki/ui/pad-trace.json";
/// The file name alone: the reader looks beside the touch report it already knows.
pub const TRACE_NAME: &str = "pad-trace.json";
/// How many decisions are kept.
pub const KEEP: usize = 64;
/// The file is written at most this often.
pub const WRITE_EVERY_MS: u64 = 500;
/// The outcome of a sweep the pad sent that the shell has not answered yet.
pub const WAITING: &str = "sent to the shell, no answer yet";
/// The outcome of a page turn.
pub const TURNED: &str = "turned the page";

/// The sources of a decision (see [`PadDecision::source`]).
pub const FINGERS: &str = "fingers";
pub const SCROLL: &str = "scroll";
pub const SCREEN: &str = "touch screen";

/// One decision.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PadDecision {
    /// When (seconds since 1970).
    pub unix: u64,
    /// What moved: [`FINGERS`] (the pad's sweep), [`SCROLL`] (two fingers or a tilt wheel scrolling sideways over Home), [`SCREEN`]
    /// (one finger on a touch screen), or another word for a sweep nobody counted (a test, a paired computer).
    pub source: String,
    /// The most fingers the pad counted for it (0: not a pad's count, a sideways scroll step).
    pub fingers: u8,
    /// `Some(true)`: to the right, `Some(false)`: to the left, `None`: no sideways direction.
    pub right: Option<bool>,
    /// Sideways travel as a percent of the pad's width, for a touch screen of the screen's (a sideways scroll: 0, its travel is in pixels of the scroll engine).
    pub travel_pct: u32,
    /// The states the pad's state machine went through, oldest first (`idle`, `settling`, `pointer`, `frozen`, `scrolling`, `swiping`, `dead`, `dragging`, `resting`).
    pub states: Vec<String>,
    /// [`TURNED`], [`WAITING`] or `ignored: <reason>`.
    pub outcome: String,
}

/// The whole report.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PadTrace {
    pub written_unix: u64,
    pub decisions: Vec<PadDecision>,
}

/// The ring of the newest decisions and where it is published.
#[derive(Default)]
pub struct Ring {
    items: VecDeque<PadDecision>,
    dirty: bool,
    publish_file: Option<PathBuf>,
    last_write_ms: Option<u64>,
    said_failure: bool,
}

impl Ring {
    /// Keep a decision (the oldest goes when there are more than [`KEEP`]).
    pub fn note(&mut self, d: PadDecision) {
        self.items.push_back(d);
        while self.items.len() > KEEP {
            self.items.pop_front();
        }
        self.dirty = true;
    }

    /// The shell answered the oldest sweep the pad sent: its outcome is filled in. False when no sweep was waiting (the caller then
    /// notes a decision of its own).
    pub fn answer(&mut self, source: &str, outcome: &str) -> bool {
        match self.items.iter_mut().find(|d| d.outcome == WAITING && d.source == source) {
            Some(d) => {
                d.outcome = outcome.to_string();
                self.dirty = true;
                true
            }
            None => false,
        }
    }

    /// The decisions, oldest first.
    pub fn decisions(&self) -> Vec<PadDecision> {
        self.items.iter().cloned().collect()
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.dirty = true;
    }

    /// Publish to `file` from now on (the real shell: [`TRACE_FILE`]); `None` keeps the ring in memory only.
    pub fn publish_to(&mut self, file: Option<PathBuf>) {
        self.publish_file = file;
        self.dirty = true;
        self.last_write_ms = None;
    }

    /// Write the file when something changed and the last write is [`WRITE_EVERY_MS`] old. `Ok(true)`: written.
    pub fn publish_due(&mut self, now_ms: u64, now_unix: u64) -> Result<bool, String> {
        let Some(file) = self.publish_file.clone() else { return Ok(false) };
        if !self.dirty || self.last_write_ms.is_some_and(|t| now_ms.saturating_sub(t) < WRITE_EVERY_MS) {
            return Ok(false);
        }
        self.last_write_ms = Some(now_ms);
        write(&file, &PadTrace { written_unix: now_unix, decisions: self.decisions() })?;
        self.dirty = false;
        Ok(true)
    }
}

// In the program one ring is shared by the input thread and the shell; in tests each test thread has its own, so tests do not disturb each other.
#[cfg(not(any(test, feature = "test-support")))]
static RING: std::sync::OnceLock<std::sync::Mutex<Ring>> = std::sync::OnceLock::new(); // flaky-ok: the program's one ring; tests use the thread-local below

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static RING: std::cell::RefCell<Ring> = std::cell::RefCell::new(Ring::default());
}

/// Work on the ring.
pub fn with<T>(f: impl FnOnce(&mut Ring) -> T) -> T {
    #[cfg(not(any(test, feature = "test-support")))]
    {
        let mut g = RING.get_or_init(|| std::sync::Mutex::new(Ring::default())).lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        f(&mut g)
    }
    #[cfg(any(test, feature = "test-support"))]
    {
        RING.with(|r| f(&mut r.borrow_mut()))
    }
}

/// Keep a decision made now.
pub fn note(mut d: PadDecision) {
    if d.unix == 0 {
        d.unix = crate::touchfacts::unix_now();
    }
    with(|r| r.note(d));
}

/// The shell's answer to a sweep the pad sent (see [`Ring::answer`]).
pub fn answer(outcome: &str) -> bool {
    with(|r| r.answer(FINGERS, outcome))
}

/// The shell's answer to a sweep a finger on a touch screen sent.
pub fn answer_screen(outcome: &str) -> bool {
    with(|r| r.answer(SCREEN, outcome))
}

/// The real shell publishes the ring for developer mode.
pub fn publish_for_dev() {
    with(|r| r.publish_to(Some(PathBuf::from(TRACE_FILE))));
}

/// Called with the shell's heartbeat: writes the report when it is due. A failed write is logged once per run of failures.
pub fn publish_tick() {
    let (now_ms, now_unix) = (crate::touchmap::now_ms(), crate::touchfacts::unix_now());
    let said = with(|r| match r.publish_due(now_ms, now_unix) {
        Ok(_) => {
            r.said_failure = false;
            None
        }
        Err(e) => (!std::mem::replace(&mut r.said_failure, true)).then_some(e),
    });
    if let Some(e) = said {
        log::warn!("pad: could not write the sweep trace for `dev pad trace`: {e}");
    }
}

/// Keep the report: written beside the file first, then moved over it, so a reader never sees half of it.
pub fn write(path: &Path, t: &PadTrace) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let tmp = path.with_extension("tmp");
    let text = serde_json::to_string(t).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
}

/// The report of the shell, `None` when there is no file (the shell never wrote one) or it cannot be read.
pub fn read(path: &Path) -> Option<PadTrace> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// The trace file that belongs to a touch report file (the same folder).
pub fn beside(touch_file: &Path) -> PathBuf {
    touch_file.with_file_name(TRACE_NAME)
}

/// `07:12:03` (UTC) of a time in seconds since 1970.
pub fn clock(unix: u64) -> String {
    let s = unix % 86_400;
    format!("{:02}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
}

/// One decision in plain words: `07:12:03 3 fingers right, 22% of the pad: turned the page (idle -> swiping -> idle)`.
pub fn line(d: &PadDecision) -> String {
    let dir = match d.right {
        Some(true) => " right",
        Some(false) => " left",
        None => "",
    };
    let what = match d.source.as_str() {
        SCROLL => format!("sideways scroll{dir}"),
        FINGERS => format!("{} finger{}{dir}, {}% of the pad", d.fingers, if d.fingers == 1 { "" } else { "s" }, d.travel_pct),
        SCREEN => {
            let n = match d.fingers {
                0 | 1 => "one finger",
                2 => "two fingers",
                3 => "three fingers",
                _ => "several fingers",
            };
            format!("touch screen, {n}{dir}, {}% of the screen's width", d.travel_pct)
        }
        other => format!("{other}{dir}"),
    };
    let states = if d.states.is_empty() { String::new() } else { format!(" ({})", d.states.join(" -> ")) };
    format!("{} {what}: {}{states}", clock(d.unix), d.outcome)
}

/// The text `dev pad trace` shows: one line per decision, oldest first, or one plain line saying why there is none.
pub fn lines(t: Option<&PadTrace>, now: u64) -> Vec<String> {
    let Some(t) = t else {
        return vec!["no sweep trace from the shell (it is not running, it is too old to publish one, or no pad decision was made since it started)".into()];
    };
    if t.decisions.is_empty() {
        return vec![format!("no pad decision yet (trace written {} s ago): sweep on the pad and ask again", now.saturating_sub(t.written_unix))];
    }
    let mut out = vec![format!("the last {} pad decision(s), oldest first; times are UTC, the trace was written {} s ago", t.decisions.len(), now.saturating_sub(t.written_unix))];
    out.extend(t.decisions.iter().map(line));
    out
}

/// The same as data for `GET /v1/dev/pad/trace`.
pub fn to_json(t: Option<&PadTrace>, now: u64) -> serde_json::Value {
    serde_json::json!({ "reported": t.is_some(), "decisions": t.map(|t| t.decisions.clone()).unwrap_or_default(), "lines": lines(t, now) })
}

#[cfg(test)]
#[path = "padtrace_tests.rs"]
mod tests;
