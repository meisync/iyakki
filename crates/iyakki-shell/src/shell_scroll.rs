//! The shell's side of scrolling: the pixel steps of the scroll engine (`scrolleng.rs`, run by the input thread) reach the open tile
//! as the finest thing it understands.
//!
//! [`Event::ScrollPx`] never goes to a tile. [`Shell::handle`] gives it to [`Shell::scroll_px`]:
//! * a tile that can scroll something by pixels under the pointer takes it through [`App::scroll_px`] (and says so);
//! * everything else (a popover, a menu, panes, a tile with only whole-line scrolling) gets the classic [`Event::Scroll`], one
//!   per [`NOTCH_PX`] of movement, the part of a notch left over kept for the next step. Nothing is lost and no tile had to change.

use crate::stale_stats::mark_stale;
use super::*;
use iyakki_apps::ui::TouchPhase;
use crate::scrolleng::NOTCH_PX;

/// A part of a notch left over for longer than this many heartbeats (about half a second) is forgotten.
const REM_KEEP_TICKS: u64 = 15;

/// Where the finger of a touch screen goes (the tile's own gestures), and whether the next press is the tile's long press already answered.
#[derive(Default)]
pub(super) struct TouchRoute {
    /// The finger that is down was given to the open tile.
    pub(super) to_app: bool,
    /// The tile's long press answered the touch: the shell's own click or menu for the same touch is dropped (until the next heartbeat).
    pub(super) swallow: bool,
}

impl Shell {
    /// One finger of a touch screen. Only the open tile that asked for fingers hears it, and only while nothing is drawn over it (the same
    /// test as the pixel scroll); a finger that began on a menu, a card or the top bar is never given on, and a finger given on that is
    /// then covered (a menu opened, the screen changed) is cancelled once so the tile does not wait for a lift. The click a tap makes is
    /// the mouse events of the same finger, not this.
    pub(super) fn touch_finger(&mut self, phase: TouchPhase, x: i32, y: i32) {
        let usable = self.scroll_px_direct() && !self.lockui.active && !self.saver_covers_desktop();
        let phase = match (phase, self.touch_route.to_app, usable) {
            (TouchPhase::Down, _, true) => TouchPhase::Down,
            (TouchPhase::Down, true, false) => TouchPhase::Cancel, // a stale finger of a tile that is covered now
            (TouchPhase::Down, false, false) => return,
            (p, true, true) => p,
            (_, true, false) => TouchPhase::Cancel,
            (_, false, _) => return,
        };
        self.touch_route.to_app = matches!(phase, TouchPhase::Down | TouchPhase::Move);
        let cx = self.cx();
        let mut long = false;
        if let (Screen::App(app, _), Some(cx)) = (&mut self.screen, cx) {
            if app.wants_touch() {
                let ev = Event::Touch(phase, x, y);
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    app.handle(&ev, &cx);
                    if matches!(phase, TouchPhase::Up | TouchPhase::Cancel) {
                        long = app.take_long_press();
                    }
                }))
                .ok();
                mark_stale!(self);
            }
        }
        if long {
            self.touch_route.swallow = true;
        }
    }

    /// The press or right click that follows a finger whose long press the tile answered is dropped (a tap lifted between the tile's 0.5 s
    /// and the shell's 0.6 s would otherwise click a row under the tile's own menu; a longer hold would open the shell's menu on top of it).
    pub(super) fn touch_click_swallowed(&mut self, ev: &Event) -> bool {
        match ev {
            Event::MouseDown(..) | Event::MouseRight(..) if self.touch_route.swallow => {
                self.touch_route.swallow = false;
                true
            }
            Event::Tick => {
                self.touch_route.swallow = false;
                false
            }
            _ => false,
        }
    }

    /// One pixel step of the scroll engine (positive = up, like [`Event::Scroll`]).
    pub(super) fn scroll_px(&mut self, px: i32) {
        let ev = Event::ScrollPx(px);
        if self.saver_intercept(&ev) {
            self.saver_after();
            return; // the first input only wakes the screen
        }
        if self.lockui.active {
            return; // locked: the wheel does nothing
        }
        self.tbar_activity();
        if self.scroll_px_direct() {
            let cx = self.cx();
            let taken = match (&mut self.screen, cx) {
                (Screen::App(app, _), Some(cx)) => std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.scroll_px(px, &cx))).unwrap_or(false),
                _ => false,
            };
            if taken {
                mark_stale!(self);
                self.saver_after();
                return;
            }
        }
        if self.tick.saturating_sub(self.scroll_rem_at) > REM_KEEP_TICKS {
            self.scroll_rem = 0.0;
        }
        self.scroll_rem_at = self.tick;
        self.scroll_rem += px as f32;
        let n = (self.scroll_rem / NOTCH_PX).round() as i32;
        if n != 0 {
            self.scroll_rem -= n as f32 * NOTCH_PX;
            self.handle(&Event::Scroll(n));
        } else {
            self.saver_after();
        }
    }

    /// Nothing is drawn over the open tile (no menu, popover, card, dialog or pane layout): it can be handed pixels.
    fn scroll_px_direct(&self) -> bool {
        matches!(self.screen, Screen::App(..)) && self.session.is_some() && !self.overlay_open() && !self.ws_active() && self.lay.menu.is_none() && self.ring.is_none()
    }

    /// Tell the input thread what the open tile needs: whether it makes its own smooth pictures (the browser's engine), so the
    /// wheel's steps are not eased twice. Called with every heartbeat.
    pub(super) fn scroll_sync(&mut self) {
        let raw = match &self.screen {
            Screen::App(app, _) => app.scroll_raw(),
            _ => false,
        };
        crate::scrolleng::set_raw(raw);
    }

    /// The open tile wants F12 for itself (the browser's Developer tools): the screenshot key then waits for Print Screen.
    pub(super) fn app_wants_alt(&self) -> bool {
        matches!(&self.screen, Screen::App(app, _) if app.wants_alt())
    }

    pub(super) fn app_claims_f12(&self) -> bool {
        matches!(&self.screen, Screen::App(app, _) if app.claims_f12())
    }
}
