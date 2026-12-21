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

/// Heartbeats (33 ms each) without a sideways step that end a sideways gesture on Home (and the lock after a page turn): about a third of
/// a second, so the momentum that follows the fingers' lift does not turn a second page.
const SIDE_QUIET_TICKS: u64 = 10;
/// Sideways travel (pixels of a nominal screen, a wheel click is [`NOTCH_PX`]) over Home that turns one group.
const SIDE_TURN_PX: f32 = 50.0;

/// The sideways scroll's own state (F-KBD-9985): the part of a notch left over for an app, and the gesture on Home.
#[derive(Default)]
pub(super) struct SideScroll {
    rem: f32,
    rem_at: u64,
    /// Home: the travel of this gesture so far, whether it turned its page already, and the heartbeat of the last step.
    home_sum: f32,
    home_turned: bool,
    home_at: Option<u64>,
    /// The way the gesture turned the page (`Some(true)`: to the previous group), and whether a refusal of this gesture is in the trace already.
    home_dir: Option<bool>,
    home_noted: bool,
}

impl SideScroll {
    /// A new sideways gesture over Home starts: nothing travelled, nothing turned.
    fn home_new_gesture(&mut self) {
        (self.home_sum, self.home_turned, self.home_dir, self.home_noted, self.home_at) = (0.0, false, None, false, None);
    }
}

/// Where the finger of a touch screen goes (the tile's own gestures), and whether the next press is the tile's long press already answered.
#[derive(Default)]
pub(super) struct TouchRoute {
    /// The finger that is down was given to the open tile.
    pub(super) to_app: bool,
    /// The sideways scroll (a wheel's tilt, a trackpad's two fingers): see [`SideScroll`].
    pub(super) side: SideScroll,
    /// The tile's long press answered the touch: the shell's own click or menu for the same touch is dropped (until the next heartbeat).
    pub(super) swallow: bool,
}

/// KI-41400: how far (in pixels at scale 1) the button travels before the press is a drag.
pub(crate) const MOUSE_DRAG_PX: f32 = 6.0;

/// KI-41400: a held primary button over an app that takes the mouse's drag as a finger's.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MouseDrag {
    pub start: (i32, i32),
    pub told: bool,
}

impl Shell {
    /// One finger of a touch screen. Only the open tile that asked for fingers hears it, and only while nothing is drawn over it (the same
    /// test as the pixel scroll); a finger that began on a menu, a card or the top bar is never given on, and a finger given on that is
    /// then covered (a menu opened, the screen changed) is cancelled once so the tile does not wait for a lift. The click a tap makes is
    /// the mouse events of the same finger, not this.
    pub(super) fn touch_finger(&mut self, phase: TouchPhase, x: i32, y: i32) {
        // F-SDK-740 (lane sdk-text): in a pane layout the finger is given to the focused pane's tile in the pane's own coordinates, and only when it
        // lands inside that pane (a finger on another pane is the click that focuses it, as before). To remove: `pane_touch`, `touch_direct`, `in_pane`.
        let (x, y, in_pane) = self.pane_touch(x, y);
        let usable = self.touch_direct() && !self.lockui.active && !self.saver_covers_desktop();
        let phase = match (phase, self.touch_route.to_app, usable) {
            (TouchPhase::Down, _, true) if in_pane => TouchPhase::Down,
            (TouchPhase::Down, true, _) => TouchPhase::Cancel, // a stale finger of a tile that is covered now
            (TouchPhase::Down, false, _) => return,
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

    /// Like [`Shell::scroll_px_direct`] but a pane layout is allowed (its focused tile is given the finger by `pane_touch`), unless a pane's own card or
    /// picker is open.
    fn touch_direct(&self) -> bool {
        if !self.ws_active() {
            return self.scroll_px_direct();
        }
        matches!(self.screen, Screen::App(..)) && self.session.is_some() && !self.overlay_open() && self.lay.menu.is_none() && self.ring.is_none() && self.panes.card.is_none() && self.panes.picker.is_none()
    }

    /// The press or right click that follows a finger whose long press the tile answered is dropped (a tap lifted between the tile's 0.5 s
    /// and the shell's 0.6 s would otherwise click a row under the tile's own menu; a longer hold would open the shell's menu on top of it).
    /// KI-35600: whether the open app (a whole-screen app, signed in, nothing laid over it) wants the right button at this place for itself.
    pub(super) fn app_owns_right_click(&self, x: i32, y: i32) -> bool {
        matches!(&self.screen, Screen::App(app, _) if app.owns_right_click(x, y)) && self.scroll_px_direct()
    }

    /// KI-41400: a drag of the primary button over an app that takes it as a finger's (the SDK graph: pan, move a box, join by the handle). The
    /// press is noted (the click still goes its own way: a control that answers at the release waits for it); once the pointer has travelled
    /// [`MOUSE_DRAG_PX`] the finger comes down where the button did and follows, the press that waits is dropped, and the lift ends the finger. A
    /// press and release without that travel is the click it was.
    pub(super) fn mouse_drag_event(&mut self, ev: &Event) {
        match ev {
            Event::MouseDown(x, y) => {
                let takes = matches!(&self.screen, Screen::App(app, _) if app.wants_mouse_drag()) && self.scroll_px_direct();
                self.mouse_drag = takes.then_some(MouseDrag { start: (*x, *y), told: false });
            }
            Event::MouseMove(x, y) => {
                let Some(d) = self.mouse_drag else { return };
                let s = scale_for(self.size.0, self.size.1);
                if !d.told {
                    let travel = ((x - d.start.0) as f32).hypot((y - d.start.1) as f32);
                    if travel < MOUSE_DRAG_PX * s {
                        return;
                    }
                    self.mouse_drag = Some(MouseDrag { told: true, ..d });
                    self.deferred_press = None;
                    self.touch_finger(TouchPhase::Down, d.start.0, d.start.1);
                }
                self.touch_finger(TouchPhase::Move, *x, *y);
            }
            Event::MouseUp(x, y) => {
                if let Some(d) = self.mouse_drag.take() {
                    if d.told {
                        self.touch_finger(TouchPhase::Up, *x, *y);
                    }
                }
            }
            _ => {}
        }
    }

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

    /// One sideways pixel step of the scroll engine (positive = towards the start, left). On Home it turns the group, once per gesture;
    /// over an open tile it becomes whole [`Event::ScrollX`] notches (the part of a notch left over is kept for the next step); anywhere
    /// else (a menu, a card, the lock screen) it does nothing.
    pub(super) fn scroll_px_x(&mut self, px: i32) {
        if px == crate::input::SIDE_NEW_TOUCH {
            // not a step: the fingers lifted and a new touch began on the pad. Whatever the touch before did over Home (the group it
            // turned, the momentum it left) is over, however soon the new one follows (KI-4810).
            self.touch_route.side.home_new_gesture();
            return;
        }
        let ev = Event::ScrollPxX(px);
        if self.saver_intercept(&ev) {
            self.saver_after();
            return; // the first input only wakes the screen
        }
        if self.lockui.active {
            return;
        }
        self.tbar_activity();
        if matches!(self.screen, Screen::Launcher) {
            self.home_sideways(px);
            return;
        }
        if !self.scroll_px_direct() {
            return;
        }
        let side = &mut self.touch_route.side;
        if self.tick.saturating_sub(side.rem_at) > REM_KEEP_TICKS {
            side.rem = 0.0;
        }
        side.rem_at = self.tick;
        side.rem += px as f32;
        let n = (side.rem / NOTCH_PX).round() as i32;
        if n != 0 {
            side.rem -= n as f32 * NOTCH_PX;
            self.handle(&Event::ScrollX(n));
        } else {
            self.saver_after();
        }
    }

    /// Sideways travel over Home: the page turns once when the gesture has moved [`SIDE_TURN_PX`], then everything is ignored (the rest of
    /// the fingers' movement and the momentum after it) until [`SIDE_QUIET_TICKS`] heartbeats pass without a step. The same checks as the
    /// Home swipe (`swipe_refusal`), and not when the swipe is chosen for two fingers: the pad sends that one as a swipe itself.
    fn home_sideways(&mut self, px: i32) {
        if self.touch_route.side.home_at.is_none_or(|t| self.tick.saturating_sub(t) > SIDE_QUIET_TICKS) {
            self.touch_route.side.home_new_gesture();
        }
        self.touch_route.side.home_at = Some(self.tick);
        if self.touch_route.side.home_turned || crate::input::home_swipe().1 == 2 {
            return;
        }
        if let Some(why) = self.swipe_refusal(None) {
            // said once per gesture in the trace (`iyakki dev pad trace`), not with every step
            if !std::mem::replace(&mut self.touch_route.side.home_noted, true) {
                crate::padtrace::note(crate::padtrace::PadDecision { source: "scroll".into(), right: Some(px > 0), outcome: format!("ignored: {why}"), ..Default::default() });
            }
            return;
        }
        self.touch_route.side.home_sum += px as f32;
        let sum = self.touch_route.side.home_sum;
        if sum.abs() >= SIDE_TURN_PX {
            self.touch_route.side.home_turned = true;
            self.touch_route.side.home_dir = Some(sum > 0.0);
            // towards the start (positive) is the previous group, like fingers moving right in a Home swipe
            self.swipe_from(sum > 0.0, None, home_impl::SwipeFrom::Scroll);
        }
    }

    /// The sideways scroll of the touch in progress turned the page this way a moment ago: the pad's own sweep of the same touch (two
    /// fingers were moving before the third landed) is the same movement, not a second page.
    pub(super) fn side_just_turned(&self, back: bool) -> bool {
        let side = &self.touch_route.side;
        side.home_turned && side.home_dir == Some(back) && side.home_at.is_some_and(|t| self.tick.saturating_sub(t) <= SIDE_QUIET_TICKS)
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

    /// F-SDK-9947: the open tile takes Ctrl+Tab as its second walk key.
    pub(super) fn app_wants_walk(&self) -> bool {
        matches!(&self.screen, Screen::App(app, _) if app.wants_walk())
    }

    pub(super) fn app_claims_f12(&self) -> bool {
        matches!(&self.screen, Screen::App(app, _) if app.claims_f12())
    }
}

thread_local! {
    /// Whether the pinch in progress has been written to the pad trace yet (one line when it starts, one when it ends).
    static PINCH_NOTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl Shell {
    /// `iyakki dev pad trace`: "pinch: started on browser" when the fingers begin, "pinch: zoom 1.4x on browser" when they lift (F-KBD-24).
    /// Never a finger position.
    pub(super) fn note_pinch(&self, ev: &Event) {
        let app = self.screen_name();
        let app = app.rsplit(':').next().unwrap_or("").to_string();
        let outcome = match ev {
            Event::Pinch { .. } if !PINCH_NOTED.with(|n| n.replace(true)) => format!("started on {app}"),
            Event::PinchEnd { scale_milli } if PINCH_NOTED.with(|n| n.replace(false)) => format!("zoom {:.1}x on {app}", *scale_milli as f32 / 1000.0),
            _ => return,
        };
        crate::padtrace::note(crate::padtrace::PadDecision { source: "pinch".into(), outcome, ..Default::default() });
    }
}
