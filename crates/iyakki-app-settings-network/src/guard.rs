//! D-NETWORK-01 (docs/development/ALPHA-8-DECISIONS.md): a change that can cut the connection the person is using (switching or forgetting the network in
//! use, turning Wi-Fi or an adapter off, changing the address of the active link, stopping Share internet) first says in words which connection it will
//! cut and asks, and for 30 seconds after it is applied the page offers a Revert button that restores the previous setting. Reading a page and adding a new
//! network (when nothing is in use on that adapter) need only the usual question.
//!
//! This file is the shared part: the words of the question ([`cut_words`]), the clock of the Revert window ([`Guard`]) and the two states a change goes
//! through (it is applied, then it is revertible). Each page decides what "cut" means for its own changes and keeps the undo it needs in `U`.

/// How long the Revert button stays after a change is applied (milliseconds).
pub const REVERT_WINDOW_MS: u64 = 30_000;
/// The same in seconds, for the words.
pub const REVERT_WINDOW_SECS: u64 = REVERT_WINDOW_MS / 1000;

/// The question that asks before a change that can cut the connection in use: it names the connection, says what else drops with it, and promises the
/// Revert button. `what` is the connection ("Wi-Fi HomeNet on wlan0"), `remote` says the screen or shell the person is on rides on it, `tail` is what the
/// change does to it ("The adapter is switched off.").
pub fn cut_words(what: &str, remote: bool, tail: &str) -> String {
    let mut t = format!("This will cut the connection you are using now: {what}.");
    if remote {
        t.push_str(" The remote screen or shell you are connected through rides on it and will drop too; you may need to reconnect.");
    }
    if !tail.is_empty() {
        t.push(' ');
        t.push_str(tail);
    }
    t.push_str(&format!(" After it is applied you have {REVERT_WINDOW_SECS} seconds to press Revert, which puts the previous setting back."));
    t
}

/// A change in two steps: it was started ([`Guard::begin`]), then it ended ([`Guard::finished`]) and, when it worked, can be undone until the window closes.
pub struct Guard<U> {
    applying: Option<(String, U)>,
    open: Option<Open<U>>,
}

struct Open<U> {
    what: String,
    undo: U,
    until_ms: u64,
}

impl<U> Default for Guard<U> {
    fn default() -> Self {
        Guard { applying: None, open: None }
    }
}

impl<U> Guard<U> {
    pub fn new() -> Guard<U> {
        Guard::default()
    }

    /// A change that can be reverted was started; `what` says what it was, `undo` how to put it back. An earlier open window is closed: only the last change can be reverted.
    pub fn begin(&mut self, what: impl Into<String>, undo: U) {
        self.open = None;
        self.applying = Some((what.into(), undo));
    }

    /// The change ended: with `ok` the Revert window opens at `now_ms`; otherwise nothing is left to revert.
    pub fn finished(&mut self, ok: bool, now_ms: u64) {
        if let Some((what, undo)) = self.applying.take() {
            if ok {
                self.open = Some(Open { what, undo, until_ms: now_ms + REVERT_WINDOW_MS });
            }
        }
    }

    /// A change is started and has not ended.
    pub fn applying(&self) -> bool {
        self.applying.is_some()
    }

    /// Close the window when its time is over; true when it closed now.
    pub fn expire(&mut self, now_ms: u64) -> bool {
        if self.open.as_ref().is_some_and(|o| now_ms >= o.until_ms) {
            self.open = None;
            return true;
        }
        false
    }

    /// Whole seconds left of the window (rounded up), and what was changed; `None` when no window is open.
    pub fn left(&self, now_ms: u64) -> Option<(u64, &str)> {
        self.open.as_ref().filter(|o| now_ms < o.until_ms).map(|o| ((o.until_ms - now_ms).div_ceil(1000), o.what.as_str()))
    }

    /// Take the undo (the window closes): the change that was made and how to put it back.
    pub fn take(&mut self, now_ms: u64) -> Option<(String, U)> {
        let o = self.open.take()?;
        if now_ms >= o.until_ms {
            return None;
        }
        Some((o.what, o.undo))
    }

    /// Forget everything (the person left the page or the change was replaced).
    pub fn clear(&mut self) {
        self.applying = None;
        self.open = None;
    }
}
