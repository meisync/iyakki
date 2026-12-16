//! Developer mode's test gestures (F-DEV-27..31): what the newer kinds of `iyakki dev input` become in the shell, and when.
//!
//! * A wheel turn, a pinch, a drag and a long press are several shell events with TIME between them (a press that is held, a travel that takes
//!   half a second): [`plan`] says which event is due how many milliseconds after the input was taken, [`queue`] keeps them and [`due`] hands
//!   out the ones whose time has come, on the shell's heartbeat. The older inputs (tap, swipe, key, text) are due at once, as they always were.
//! * A finger drag is what the touch screen's own state machine makes of a finger (`iyakki_apps::touchscreen`): `Touch` down, move and up for the
//!   tile that asked for fingers, a pixel scroll for the page under it, one sideways `Swipe` for Home, and NO click. A drag of the button is
//!   `MouseDown`, moves and `MouseUp` at their own times, so a press that is held before it moves is a held press.
//! * A pinch runs through the real `PinchTracker`, so an app hears the same `Pinch` steps and zoom keys as from two fingers.
//! * Two things are not inputs and reach no app: the test surface ([`surface`]) and the wish for a smaller picture ([`shot_wanted`]).
//!
//! Nothing here reads a device: the events are the shell's own, the same ones a person's hand makes. Everything is per thread (the shell's).
//! To remove: this file, its `mod` line, and the calls marked F-DEV-27..31 in `shell.rs`, `shell_live.rs` and `shell_saver.rs`.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

use iyakki_shared::devmode::input::{InputEv, PointerStep};

use crate::ui::{Event, TouchPhase};

/// A finger that rested this long before it moved is the mouse's drag (the touch screen's own rule, `touchscreen.rs` `LONG_PRESS`).
pub const LONG_PRESS_MS: u32 = 450;
/// A finger held still this long and lifted is the right-click menu (`touchscreen.rs` `MENU_HOLD`).
pub const MENU_HOLD_MS: u32 = 600;
/// The time between two steps of a travel (about the shell's heartbeat).
pub const STEP_MS: u32 = 33;
/// At most this many events wait for their time (a paired computer that sends faster than they play is told by the device's own queue limit).
pub const MAX_PENDING: usize = 4096;
/// The name a smaller developer picture is asked under (the whole one is asked under `SCREEN_ANY`).
pub const SCREEN_SMALL: &str = iyakki_shared::devmode::SCREEN_SMALL;
/// How long the wish for a smaller picture is kept.
const SHOT_KEEP: Duration = Duration::from_secs(4);

/// One event of a planned input and when it is due (milliseconds after the input was taken).
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub at_ms: u32,
    pub ev: Event,
}

fn at(at_ms: u32, ev: Event) -> Step {
    Step { at_ms, ev }
}

/// The steps of a travel from `a` to `b` in `ms`: at least 2, one about every [`STEP_MS`], at most 60. Each is (time, x, y); the last is `b` at `ms`.
fn travel(a: (i32, i32), b: (i32, i32), ms: u32) -> Vec<(u32, i32, i32)> {
    let n = (ms / STEP_MS).clamp(2, 60) as i32;
    (1..=n).map(|i| ((ms as i64 * i as i64 / n as i64) as u32, a.0 + (b.0 - a.0) * i / n, a.1 + (b.1 - a.1) * i / n)).collect()
}

/// What one queued input becomes, in order, with the time of each event.
pub fn plan(e: &InputEv) -> Vec<Step> {
    match e {
        InputEv::Tap(..) | InputEv::Swipe(..) | InputEv::Key(_) | InputEv::Text(_) => crate::devinput::events(e).into_iter().map(|ev| at(0, ev)).collect(),
        // the pointer goes there, then one notch at a time, as a wheel sends them
        InputEv::Wheel(x, y, dy, dx) => {
            let mut v = vec![at(0, Event::MouseMove(*x, *y))];
            let mut t = 0;
            for _ in 0..dy.abs() {
                v.push(at(t, Event::Scroll(dy.signum())));
                t += 16;
            }
            for _ in 0..dx.abs() {
                v.push(at(t, Event::ScrollX(dx.signum())));
                t += 16;
            }
            v
        }
        InputEv::Pinch(x, y, from, to, ms) => {
            // two fingers `from` apart that end `to` apart: the real tracker decides what is told (it starts after a tenth of travel, sends a
            // zoom key every fifth and the end once)
            let mut v = vec![at(0, Event::MouseMove(*x, *y))];
            let mut tracker = iyakki_apps::pinch::PinchTracker::new(*from as f64);
            let n = (ms / STEP_MS).clamp(4, 60);
            for i in 1..=n {
                let d = *from as f64 + (*to as f64 - *from as f64) * i as f64 / n as f64;
                let mut out = Vec::new();
                tracker.update(d, (*x, *y), &mut out);
                v.extend(out.into_iter().map(|ev| at(ms * i / n, ev)));
            }
            let mut out = Vec::new();
            tracker.end(&mut out);
            v.extend(out.into_iter().map(|ev| at(ms + STEP_MS, ev)));
            v
        }
        InputEv::Drag(x1, y1, x2, y2, hold, ms, finger) => drag((*x1, *y1), (*x2, *y2), *hold, *ms, *finger),
        InputEv::Pointer(step, x, y) => match step {
            PointerStep::Press => vec![at(0, Event::MouseMove(*x, *y)), at(0, Event::MouseDown(*x, *y))],
            PointerStep::Move => vec![at(0, Event::MouseMove(*x, *y))],
            PointerStep::Release => vec![at(0, Event::MouseMove(*x, *y)), at(0, Event::MouseUp(*x, *y))],
        },
        InputEv::RightClick(x, y) => vec![at(0, Event::MouseMove(*x, *y)), at(0, Event::MouseRight(*x, *y))],
        InputEv::Stepped(x1, y1, x2, y2, steps, ms) => stepped((*x1, *y1), (*x2, *y2), *steps, *ms),
        // not inputs: `control` takes them before anything is planned
        InputEv::Surface(..) | InputEv::Shot(..) | InputEv::TextSize(_) => Vec::new(),
    }
}

/// F-DEV-36: the mouse button down at `a`, exactly `steps` moves evenly over `ms` (each leaves the place of the press, also on a short travel:
/// a move that stays where the press was is no drag to a text that waits for a threshold), the button up at `b`.
fn stepped(a: (i32, i32), b: (i32, i32), steps: u32, ms: u32) -> Vec<Step> {
    let n = steps.clamp(2, 200) as i64;
    let mut v = vec![at(0, Event::MouseMove(a.0, a.1)), at(0, Event::MouseDown(a.0, a.1))];
    for i in 1..=n {
        let t = (ms as i64 * i / n) as u32;
        let (x, y) = (a.0 as i64 + (b.0 as i64 - a.0 as i64) * i / n, a.1 as i64 + (b.1 as i64 - a.1 as i64) * i / n);
        v.push(at(t, Event::MouseMove(x as i32, y as i32)));
    }
    v.push(at(ms, Event::MouseUp(b.0, b.1)));
    v
}

fn drag(a: (i32, i32), b: (i32, i32), hold: u32, ms: u32, finger: bool) -> Vec<Step> {
    let still = a == b;
    let mut v = Vec::new();
    if !finger {
        // the button: down at once, held, moved, up
        v.push(at(0, Event::MouseMove(a.0, a.1)));
        v.push(at(0, Event::MouseDown(a.0, a.1)));
        if still {
            v.push(at(hold, Event::MouseUp(a.0, a.1)));
            return v;
        }
        for (t, x, y) in travel(a, b, ms) {
            v.push(at(hold + t, Event::MouseMove(x, y)));
        }
        v.push(at(hold + ms, Event::MouseUp(b.0, b.1)));
        return v;
    }
    // a finger: the tile that asked for fingers hears it from the first moment
    v.push(at(0, Event::Touch(TouchPhase::Down, a.0, a.1)));
    if still {
        // lifted where it landed: a tap, or the menu when it was held
        v.push(at(hold, Event::Touch(TouchPhase::Up, a.0, a.1)));
        v.push(at(hold, Event::MouseMove(a.0, a.1)));
        if hold >= MENU_HOLD_MS {
            v.push(at(hold, Event::MouseRight(a.0, a.1)));
        } else {
            v.push(at(hold, Event::MouseDown(a.0, a.1)));
            v.push(at(hold, Event::MouseUp(a.0, a.1)));
        }
        return v;
    }
    if hold >= LONG_PRESS_MS {
        // a finger that rested first is the mouse's drag: the tile's own gesture is cancelled and the button goes down where it landed
        v.push(at(hold, Event::Touch(TouchPhase::Cancel, a.0, a.1)));
        v.push(at(hold, Event::MouseMove(a.0, a.1)));
        v.push(at(hold, Event::MouseDown(a.0, a.1)));
        for (t, x, y) in travel(a, b, ms) {
            v.push(at(hold + t, Event::MouseMove(x, y)));
        }
        v.push(at(hold + ms, Event::MouseUp(b.0, b.1)));
        return v;
    }
    // a finger that moves at once: the pointer sits where it landed (so the scroll goes to what is under it), the tile hears the moves, the
    // page follows the finger, a long sideways travel is one sweep, and there is no click
    v.push(at(hold, Event::MouseMove(a.0, a.1)));
    let (mut last_y, mut swiped) = (a.1, false);
    for (t, x, y) in travel(a, b, ms) {
        v.push(at(hold + t, Event::Touch(TouchPhase::Move, x, y)));
        let (sx, sy) = (x - a.0, y - a.1);
        if !swiped && sx.abs() >= iyakki_apps::touchscreen::HOME_SWIPE_PX && sx.abs() >= 2 * sy.abs() {
            swiped = true;
            v.push(at(hold + t, Event::Swipe { back: sx > 0, at: Some(a) }));
        }
        if y != last_y {
            v.push(at(hold + t, Event::ScrollPx(y - last_y)));
            last_y = y;
        }
    }
    v.push(at(hold + ms, Event::Touch(TouchPhase::Up, b.0, b.1)));
    v
}

thread_local! {
    /// The events that wait for their time, in the order they are due, with the paired computer that sent them.
    static PENDING: RefCell<VecDeque<(Instant, Event, String)>> = const { RefCell::new(VecDeque::new()) };
    /// The test surface and when it ends.
    static SURFACE: Cell<Option<(u32, u32, Instant)>> = const { Cell::new(None) };
    /// The wish for a smaller picture: scale, region, until when.
    static SHOT: Cell<Option<(u8, [i32; 4], Instant)>> = const { Cell::new(None) };
    /// The text size a paired computer asked for and the shell has not applied yet.
    static TEXT_SIZE: Cell<Option<u8>> = const { Cell::new(None) };
}

/// Keep the events of one input until they are due. An input whose events would not fit is dropped whole (`false`).
pub fn queue(e: &InputEv, sender: &str, now: Instant) -> bool {
    let steps = plan(e);
    PENDING.with(|p| {
        let mut p = p.borrow_mut();
        if p.len() + steps.len() > MAX_PENDING {
            return false;
        }
        // a later input never overtakes an earlier one: it starts when everything before it has been played
        let start = p.back().map_or(now, |(t, _, _)| (*t).max(now));
        for s in steps {
            p.push_back((start + Duration::from_millis(s.at_ms as u64), s.ev, sender.to_string()));
        }
        true
    })
}

/// The events whose time has come, in order.
pub fn due(now: Instant) -> Vec<(Event, String)> {
    PENDING.with(|p| {
        let mut p = p.borrow_mut();
        let mut out = Vec::new();
        while p.front().is_some_and(|(t, _, _)| *t <= now) {
            if let Some((_, ev, who)) = p.pop_front() {
                out.push((ev, who));
            }
        }
        out
    })
}

/// How many events still wait.
pub fn pending() -> usize {
    PENDING.with(|p| p.borrow().len())
}

/// Forget what waits (developer mode went off, the person signed out).
pub fn clear() {
    PENDING.with(|p| p.borrow_mut().clear());
    SURFACE.with(|s| s.set(None));
    SHOT.with(|s| s.set(None));
    TEXT_SIZE.with(|s| s.set(None));
}

/// The two kinds that are not inputs: take them (`true`) so nothing of them reaches an app.
pub fn control(e: &InputEv, now: Instant) -> bool {
    match e {
        InputEv::Surface(0, 0, _) => SURFACE.with(|s| s.set(None)),
        InputEv::Surface(w, h, secs) => SURFACE.with(|s| s.set(Some((*w, *h, now + Duration::from_secs(*secs as u64))))),
        InputEv::Shot(scale, region) => SHOT.with(|s| s.set(Some((*scale, *region, now + SHOT_KEEP)))),
        InputEv::TextSize(l) => TEXT_SIZE.with(|s| s.set(Some(*l))),
        _ => return false,
    }
    true
}

/// F-DEV-36: the text size asked for (an index into the five sizes), once; the shell keeps it for the signed-in person and draws at it.
pub fn text_size_wanted() -> Option<u8> {
    TEXT_SIZE.with(|s| s.take())
}

/// The test surface in force (`None`: the real screen). It ends by itself when its time is over.
pub fn surface(now: Instant) -> Option<(u32, u32)> {
    SURFACE.with(|s| match s.get() {
        Some((w, h, until)) if now < until => Some((w, h)),
        Some(_) => {
            s.set(None);
            None
        }
        None => None,
    })
}

/// End the test surface (developer mode went off). `true` when there was one, so the caller draws the real screen again.
pub fn surface_end() -> bool {
    SURFACE.with(|s| s.take()).is_some()
}

/// The smaller picture a paired computer asked for a moment ago (scale, region), while the wish is fresh.
pub fn shot_wanted(now: Instant) -> Option<(u8, [i32; 4])> {
    SHOT.with(|s| match s.get() {
        Some((scale, region, until)) if now < until => Some((scale, region)),
        Some(_) => {
            s.set(None);
            None
        }
        None => None,
    })
}

/// The smaller picture was handed over.
pub fn shot_done() {
    SHOT.with(|s| s.set(None));
}

/// Cut an RGBA picture of `w` x `h` to `region` (x, y, w, h; all 0 or anything outside: the whole picture) and make it `scale` times smaller
/// (each new pixel is the mean of a `scale` x `scale` block; the last row and column take what is left). Returns the new width, height and pixels.
pub fn shrink(w: u32, h: u32, rgba: &[u8], scale: u8, region: [i32; 4]) -> (u32, u32, Vec<u8>) {
    iyakki_shared::devmode::shrink_rgba(w, h, rgba, scale, region)
}

#[cfg(test)]
#[path = "devgesture_tests.rs"]
mod tests;
