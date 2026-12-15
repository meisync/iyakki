//! The answer line of a Settings page, in three states (beta.1 lane `settings-status-line`, D-SETTINGS-ONE-SHOT-1211). The old panels keep the answer of the
//! last action as `Option<(bool, String)>` and drew it red when the bool was false, so "Scanning for devices ..." or "The models are not read yet" looked
//! like a failure. A [`Status`] is `Info` (a progress line or a plain state: quiet accent colour), `Ok` (it worked: green) or `Error` (it failed or was
//! refused: red). `From<(bool, String)>` keeps the old panels compiling: the bool says success or not, and the words decide whether a `false` is a real
//! failure or only a progress line or a state ([`classify`]). The line is drawn BELOW the page heading, in the page's own spacing, as one `Text` region
//! (a screen reader hears it); [`draw`] is the one drawing helper, the private copies of the page kit mirror its colours through [`Status::kind`].

use iyakki_ui_sdk::canvas::{Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::geom::{Color, Rect};
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;

/// The three states of an answer line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// Progress or a plain state (scanning, locked, not read yet, off): neutral, never red.
    Info(String),
    /// It worked.
    Ok(String),
    /// It failed or was refused.
    Error(String),
}

/// Which of the three, without the words (what the private drawing copies switch on).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusKind {
    Info,
    Ok,
    Error,
}

impl Status {
    pub fn kind(&self) -> StatusKind {
        match self {
            Status::Info(_) => StatusKind::Info,
            Status::Ok(_) => StatusKind::Ok,
            Status::Error(_) => StatusKind::Error,
        }
    }

    pub fn text(&self) -> &str {
        match self {
            Status::Info(t) | Status::Ok(t) | Status::Error(t) => t,
        }
    }

    /// The old pair, read as a three-state status (see [`classify`]).
    pub fn from_pair(ok: bool, text: &str) -> Status {
        classify(ok, text)
    }
}

impl From<(bool, String)> for Status {
    fn from((ok, t): (bool, String)) -> Status {
        classify(ok, &t)
    }
}

impl From<&(bool, String)> for Status {
    fn from(p: &(bool, String)) -> Status {
        classify(p.0, &p.1)
    }
}

/// The ink of a state: Info the theme's accent, Ok the good colour, Error the bad one.
pub fn color(th: &Theme, k: StatusKind) -> Color {
    match k {
        StatusKind::Info => th.accent,
        StatusKind::Ok => th.ok,
        StatusKind::Error => th.err,
    }
}

/// Words a progress line starts with.
pub const PROGRESS_WORDS: &[&str] = &[
    "scanning", "starting", "reading", "looking for", "checking", "loading", "waiting", "working", "searching", "connecting", "pairing", "sending", "fetching",
    "downloading", "installing", "restarting", "please wait", "one moment",
];

/// Words that make a message a real failure or refusal, whatever else it says.
const FAILURE_WORDS: &[&str] = &[
    "failed", "could not", "cannot", "can not", "can't", "did not", "refused", "not allowed", "may not", "stopped", "unable", "error", "only an admin",
    "only admin", "only operators", "denied",
];

/// Plain states and guidance: nothing went wrong, there is only nothing to show yet or a step to take first.
const STATE_WORDS: &[&str] = &[
    "still running", "in progress", "not read yet", "not checked yet", "not started yet", "is locked", "vault locked", " is off", " are off", " yet",
    " first", "is empty", "not enabled", "not set up", "nothing is kept", "nothing to roll back", "is no longer listed", "can only be changed on",
    "follows the clock", "shows the name of the computer", "is fixed by",
];

/// Whether the text starts with a progress word (and does not report a failure).
pub fn is_progress(text: &str) -> bool {
    let t = text.trim().to_lowercase();
    (PROGRESS_WORDS.iter().any(|w| t.starts_with(w)) || t.ends_with("...") || t.ends_with('\u{2026}')) && !FAILURE_WORDS.iter().any(|w| t.contains(w))
}

/// Read the old `(ok, words)` pair. A progress line is `Info` whatever the bool; `true` is `Ok`; a `false` is an `Error` unless the words are only a plain
/// state or a step to take first (`Info`).
pub fn classify(ok: bool, text: &str) -> Status {
    let t = text.to_lowercase();
    if is_progress(text) {
        return Status::Info(text.to_string());
    }
    if ok {
        return Status::Ok(text.to_string());
    }
    let failure = FAILURE_WORDS.iter().any(|w| t.contains(w));
    let state = t.starts_with("no ") || t.starts_with("there is no") || t.starts_with("there are no") || t.starts_with("choose ") || t.starts_with("pick ") || t.starts_with("this window ") || STATE_WORDS.iter().any(|w| t.contains(w));
    if state && !failure {
        Status::Info(text.to_string())
    } else {
        Status::Error(text.to_string())
    }
}

/// The line at `(x, y)`, `w` wide, below the heading above it; returns the y below it. `None` keeps the line's height reserved so the controls do not move
/// down when an answer arrives. One `Text` region carries the words for a screen reader.
pub fn draw(c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, w: f32, s: Option<&Status>) -> f32 {
    let size = m.size(TypeRole::Body);
    let lead = m.leading(size);
    let gap = m.gap(Space::Xs);
    let Some(s) = s else {
        return y + lead + gap;
    };
    let ink = color(th, s.kind());
    let mut yy = y;
    for l in wrap(c, size, TextStyle::Bold, s.text(), w) {
        c.text(x, yy, size, ink, &l, TextStyle::Bold);
        yy += lead;
    }
    if yy > y {
        c.hit(Rect::new(x, y, w, yy - y), Hit::new(0, s.text().to_string(), Role::Text));
    }
    yy + gap
}
