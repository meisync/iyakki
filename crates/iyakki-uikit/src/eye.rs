//! The eye on a secret text box: one behaviour for every password and secret field of the toolkit (and, through [`Eye`], of the SDK).
//!
//! * Hidden is the default. A tap on the eye (or Ctrl+E in the box) shows the text, the next one hides it again.
//! * It hides by itself when the box loses the keyboard, when the screen locks or the app closes ([`hide_all`]), and after
//!   [`HIDE_AFTER_MS`] of showing. The time comes from the one toolkit clock ([`now_ms`]), so a test moves it by hand.
//! * The button is named "Show password" or "Hide password" and is at least [`HIT_PX`] wide.
//! * While the text is shown, a picture taken for somebody else (the person's screenshot, the assistant's capture, developer mode) still
//!   draws dots there (`Gfx::note_revealed` and `Gfx::capture_pm`).

use crate::gfx::Gfx;
use crate::ui::R;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;

/// How long the text stays shown.
pub const HIDE_AFTER_MS: u64 = 30_000;
/// The width of the button (and so of its hit area) in pixels at the smallest size; it grows with the size factor.
pub const HIT_PX: f32 = 44.0;
/// The names of the button (the screen reader and `iyakki dev input click` use them).
pub const SHOW_NAME: &str = "Show password";
pub const HIDE_NAME: &str = "Hide password";
/// The key in a secret box that does the same as a tap on the eye.
pub const SHORTCUT: char = 'e';

thread_local! {
    /// Raised by [`hide_all`]: an eye opened before the last rise is closed. One for each thread: the shell draws every box on its one screen
    /// thread and locks the screen there (and a test that locks one shell cannot close the eye of a test beside it).
    static EPOCH: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

fn epoch() -> u64 {
    EPOCH.with(|e| e.get())
}

/// Every eye closes now (the ones drawn on this thread): the screen locked, the person signed out or an app closed.
pub fn hide_all() {
    EPOCH.with(|e| e.set(e.get() + 1));
}

/// Milliseconds on the toolkit's clock (a test moves it with `ui::clipboard::use_fake_clock` and `advance_clock`).
pub fn now_ms() -> u64 {
    crate::ui::clipboard::clock_ms()
}

/// Whether a secret box shows its text, with the rules above. Clones share the state (a form is copied into its dialog to be drawn); it may be
/// moved between threads.
#[derive(Clone, Debug, Default)]
pub struct Eye {
    st: Arc<EyeState>,
}

#[derive(Debug, Default)]
struct EyeState {
    /// When it was opened plus one (0: hidden).
    opened: AtomicU64,
    /// The epoch it was opened in.
    epoch: AtomicU64,
}

impl Eye {
    pub fn new() -> Eye {
        Eye::default()
    }

    /// Is the text shown at `now` (milliseconds)? Closes the eye when its time is up or it was closed for all.
    pub fn is_shown_at(&self, now: u64) -> bool {
        let o = self.st.opened.load(Relaxed);
        if o == 0 {
            return false;
        }
        let at = o - 1;
        // a clock that went back (another clock than the one it opened on) closes it too
        if self.st.epoch.load(Relaxed) == epoch() && now >= at && now - at < HIDE_AFTER_MS {
            return true;
        }
        self.st.opened.store(0, Relaxed);
        false
    }

    /// [`Eye::is_shown_at`] on the toolkit's clock.
    pub fn is_shown(&self) -> bool {
        self.is_shown_at(now_ms())
    }

    /// Open or close; the new state (true: shown).
    pub fn toggle_at(&self, now: u64) -> bool {
        if self.is_shown_at(now) {
            self.st.opened.store(0, Relaxed);
            false
        } else {
            self.st.epoch.store(epoch(), Relaxed);
            self.st.opened.store(now.saturating_add(1), Relaxed);
            true
        }
    }

    pub fn toggle(&self) -> bool {
        self.toggle_at(now_ms())
    }

    /// Close it (the box lost the keyboard).
    pub fn hide(&self) {
        self.st.opened.store(0, Relaxed);
    }

    /// The name of the button now: what a tap does.
    pub fn name_at(&self, now: u64) -> &'static str {
        if self.is_shown_at(now) {
            HIDE_NAME
        } else {
            SHOW_NAME
        }
    }
}

/// The button's width at size factor `s` inside a field of width `field_w`: [`HIT_PX`] at least, never more than half the field.
pub fn button_w(s: f32, field_w: f32) -> f32 {
    (HIT_PX * s.max(1.0)).min(field_w / 2.0).max(0.0)
}

/// The button's place at the right end of a field's frame `r` (full height of the field), `inset` free on the right.
pub fn button_rect(r: R, s: f32, inset: f32) -> R {
    let w = button_w(s, r.w);
    R::new(r.x + r.w - inset - w, r.y, w, r.h)
}

/// The points of the eye's outline for a half-width `a` and half-height `b`, the lid above and below, from the left corner round to the left corner.
pub fn outline(a: f32, b: f32) -> Vec<(f32, f32)> {
    let n = 12;
    let mut pts = Vec::new();
    for i in 0..=n {
        let t = -1.0 + 2.0 * i as f32 / n as f32;
        pts.push((t * a, -b * (1.0 - t * t)));
    }
    for i in (0..n).rev() {
        let t = -1.0 + 2.0 * i as f32 / n as f32;
        pts.push((t * a, b * (1.0 - t * t)));
    }
    pts
}

/// Draw the eye (open: the text is shown, so the picture has the slash that says "hide") in the middle of `r`.
pub fn draw_icon(g: &mut Gfx, r: R, shown: bool, s: f32, c: [u8; 4]) {
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let (a, b) = (10.0 * s, 6.5 * s);
    let w = (1.6 * s).max(1.5);
    let pts = outline(a, b);
    for p in pts.windows(2) {
        g.line(cx + p[0].0, cy + p[0].1, cx + p[1].0, cy + p[1].1, w, c);
    }
    g.circle(cx, cy, 2.6 * s, c);
    if shown {
        g.line(cx - a, cy + b + 1.0 * s, cx + a, cy - b - 1.0 * s, w, c);
    }
}

#[cfg(test)]
#[path = "eye_tests.rs"]
mod tests;
