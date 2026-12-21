//! Fingers on a touch screen: raw events of one device in, pointer events on the display it belongs to out.
//!
//! One [`Touches`] holds the state of every touch device (by key): the multi-touch slots, which finger drives the pointer (the
//! first one down; the others are followed but do not move it) and the display rectangle a touch started on, which stays
//! with it until the finger lifts even when the mapping changes meanwhile. Positions are desktop positions
//! ([`crate::touchmap::map_point`]); the caller turns them into display-local ones as for a mouse.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::input::{Raw, EV_ABS, EV_KEY, EV_SYN};
use crate::touchmap::{map_point, OutRect, TouchDev};
use crate::ui::{Event, Key, Nav, TouchPhase};

const ABS_X: u16 = 0;
const ABS_Y: u16 = 1;
const ABS_MT_SLOT: u16 = 0x2f;
const ABS_MT_POSITION_X: u16 = 0x35;
const ABS_MT_POSITION_Y: u16 = 0x36;
const ABS_MT_TRACKING_ID: u16 = 0x39;
const BTN_TOUCH: u16 = 0x14a;
const SLOTS: usize = 10;

/// A finger that moves more than this many desktop pixels from where it landed is a drag, not a tap.
const SLOP: i32 = 12;
/// A finger that stays this long before it moves keeps the mouse meaning: the drag is a mouse drag (a slider, a text selection, a window).
const LONG_PRESS: Duration = Duration::from_millis(450);

/// A finger that stays this long without moving beyond the slop opens the context menu, while it is still down (`Touches::tick`, which the
/// input loops call every few milliseconds: a still finger sends no events), and the finger that lifts afterwards sends nothing, so the
/// menu is not tapped by the finger that opened it. If nothing asked before the lift, the lift opens it as before. Moving after 450 ms
/// and before the hold is the mouse drag, so a hold-drag selects text; only a hold that never moves ends in the menu.
const MENU_HOLD: Duration = Duration::from_millis(600);

/// Set when the last context menu was asked for by a finger, so the shell makes its entries big enough to tap.
static MENU_BY_TOUCH: AtomicBool = AtomicBool::new(false);

/// Whether the context menu about to open was asked for by a finger (read once per menu).
pub fn take_touch_menu() -> bool {
    MENU_BY_TOUCH.swap(false, Ordering::SeqCst)
}

/// Whether new [`Touches`] turn the pages of Home with two and three fingers (Settings, Keyboard; on unless turned off).
static MULTI_SWIPE_DEFAULT: AtomicBool = AtomicBool::new(true);

/// The choice for every [`Touches`] fed from now on.
pub fn set_multi_swipe_default(on: bool) {
    MULTI_SWIPE_DEFAULT.store(on, Ordering::SeqCst);
}

pub fn multi_swipe_default() -> bool {
    MULTI_SWIPE_DEFAULT.load(Ordering::SeqCst)
}

/// Whether new [`Touches`] start with finger gestures on. The real backends turn it on once at start; the tests leave it off
/// (a finger is then a plain mouse: press at once, move, release).
static GESTURES_BY_DEFAULT: AtomicBool = AtomicBool::new(false);

/// Finger gestures for every [`Touches`] made from now on: a tap clicks when the finger lifts, a quick drag scrolls the page under
/// it, and a drag that starts after a long press is a mouse drag. `iyakki.touchscroll=0` on the kernel command line keeps the plain mouse.
pub fn enable_gestures_by_default(on: bool) {
    GESTURES_BY_DEFAULT.store(on, Ordering::SeqCst);
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
enum Mode {
    #[default]
    Idle,
    /// The finger landed; nothing has been sent yet (gestures on).
    Pending,
    /// It moved quickly: its movement scrolls.
    Scroll,
    /// It was held, then moved: a mouse drag; the press has been sent.
    Mouse,
    /// A second finger came down while the first had sent nothing: a pinch or a two-finger swipe, and no click.
    Two,
}

/// Two fingers: how far apart they were and where their middle was when they began, and whether a swipe has been sent already.
#[derive(Clone, Copy, Debug)]
struct Pair {
    mid0: (i32, i32),
    /// How far apart the fingers were when the pair began (two fingers), and how many are down now and were most.
    d0: f64,
    n: usize,
    max_n: usize,
    /// The sideways travel of the middle at the last frame, in desktop pixels.
    tx: i32,
    swiped: bool,
    /// A swipe was sent in this gesture (the fingers are still down and a further sweep can send the next one).
    fired: bool,
    /// The pinch: how far apart the fingers are against when they landed, told smoothly as a scale and as zoom keys (F-SDK-34, F-KBD-24).
    pinch: crate::pinch::PinchTracker,
}

/// Two or three fingers whose middle moves this many desktop pixels sideways, without pinching, are a swipe (and at least [`MULTI_SWIPE_PCT`]
/// of the screen's width).
const SWIPE_PX: i32 = 160;
/// The least sideways travel of the middle of two or three fingers, as a percent of the screen's width, for a swipe.
pub const MULTI_SWIPE_PCT: i32 = 10;
/// A pinch needs the fingers to be this many percent of the screen's width further apart (or closer) than when they landed, besides the
/// ratio of [`crate::pinch::START_RATIO`]: two fingers that landed close together read a huge ratio from a tiny wobble.
const PINCH_MIN_PCT: i32 = 5;
/// One finger that moves quickly this many desktop pixels sideways, at least twice as far as up or down, is a swipe between the groups
/// of Home (the shell takes it only on Home, from a touch that began on the group area).
pub const HOME_SWIPE_PX: i32 = 140;

#[derive(Clone, Copy, Default)]
struct Finger {
    down: bool,
    x: i32,
    y: i32,
}

#[derive(Default)]
struct One {
    slot: usize,
    fingers: [Finger; SLOTS],
    /// The finger that drives the pointer.
    primary: Option<usize>,
    pending_down: bool,
    pending_up: bool,
    moved: bool,
    /// Where the touch in progress started (kept until it ends).
    latched: Option<OutRect>,
    /// Last pointer position (desktop).
    last: (i32, i32),
    mode: Mode,
    /// Where and when the finger landed, and the height the scroll has followed it to (gestures on).
    start: (i32, i32),
    since: Option<Instant>,
    scroll_y: i32,
    /// Two-finger gestures (gestures on): the pair being tracked, and whether a finger other than the first moved in this frame.
    pair: Option<Pair>,
    other_moved: bool,
    /// A sideways swipe was already sent for the touch in progress; which way the last one went (`true`: the finger moved right) and
    /// where the finger was then. Travel back from there by the swipe distance is a swipe the other way: a finger kept on the screen
    /// sweeps back and forth like fingers on a touchpad (KI-4811).
    swiped: bool,
    swipe_back: bool,
    swipe_base: (i32, i32),
    /// What was decided about a sweep, for the sweep trace (`iyakki dev pad trace`): see [`TouchNote`].
    notes: Vec<TouchNote>,
    /// `Event::Touch` has been sent for the finger in progress and not yet ended or cancelled (gestures on).
    touch_sent: bool,
    /// A second finger landed during the touch in progress: it is never a tap, whatever the frames showed (two fingers that land in one
    /// frame and part before the next were a click on the tile under them).
    multi: bool,
    /// Where each finger landed (desktop positions), and whether it has been seen down by a frame.
    landed: [(i32, i32); SLOTS],
    seen: [bool; SLOTS],
}

/// One decision about a one-finger sweep, for the trace: the direction, the travel as a percent of the screen's width and (for no sweep)
/// the reason. Never where the finger is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TouchNote {
    /// How many fingers made the sweep (1 for a finger alone, 2 or 3 for a swipe of several).
    pub fingers: u8,
    pub right: Option<bool>,
    pub travel_pct: u32,
    /// `None`: a sweep was sent (the shell decides what it does); `Some(reason)`: no sweep, and why.
    pub ignored: Option<String>,
}

/// Sideways travel under this many pixels at the lift is not worth a line in the trace (a tap that slid, a scroll's drift).
const NOTE_PX: i32 = 40;

pub struct Touches {
    devs: Vec<(String, One)>,
    gestures: bool,
    /// Two and three fingers turn the pages of Home.
    multi_swipe: bool,
    /// The time of the frames fed from now on, when a caller keeps the clock (a model of the input path with its own clock); the
    /// wall clock when `None`.
    clock: Option<Instant>,
}

impl Default for Touches {
    fn default() -> Self {
        Touches { devs: Vec::new(), gestures: GESTURES_BY_DEFAULT.load(Ordering::SeqCst), multi_swipe: multi_swipe_default(), clock: None }
    }
}

/// What a frame of one device did.
#[derive(Default, Debug, PartialEq)]
pub struct TouchOut {
    pub events: Vec<Event>,
    /// A finger came down in this frame (the calibration listens for it).
    pub down: bool,
}

impl Touches {
    /// The decisions about sweeps made since the last call (see [`TouchNote`]).
    pub fn take_notes(&mut self) -> Vec<TouchNote> {
        self.devs.iter_mut().flat_map(|d| std::mem::take(&mut d.1.notes)).collect()
    }

    /// The frames fed from now on happen at `now` (`None`: at the wall clock's time again). The long press and the menu hold are
    /// measured on this clock.
    pub fn set_clock(&mut self, now: Option<Instant>) {
        self.clock = now;
    }

    /// Turn finger gestures on or off for this set of touch screens.
    pub fn set_gestures(&mut self, on: bool) {
        self.gestures = on;
    }

    /// Two and three fingers moving sideways turn the pages of Home (on unless turned off).
    pub fn set_multi_swipe(&mut self, on: bool) {
        self.multi_swipe = on;
    }

    fn one(&mut self, key: &str) -> &mut One {
        if let Some(i) = self.devs.iter().position(|d| d.0 == key) {
            return &mut self.devs[i].1;
        }
        self.devs.push((key.to_string(), One::default()));
        &mut self.devs.last_mut().expect("just pushed").1
    }

    /// The device went away: a finger still down is lifted.
    pub fn gone(&mut self, key: &str) -> Vec<Event> {
        let Some(i) = self.devs.iter().position(|d| d.0 == key) else { return Vec::new() };
        let (_, t) = self.devs.remove(i);
        // with gestures on, a press was sent only for a mouse drag
        let mut out = Vec::new();
        if t.touch_sent {
            out.push(Event::Touch(TouchPhase::Cancel, t.last.0, t.last.1));
        }
        if t.primary.is_some() && (!self.gestures || t.mode == Mode::Mouse) {
            out.push(Event::MouseUp(t.last.0, t.last.1));
        }
        out
    }

    /// Called whether or not a finger sends anything: a finger held still for [`MENU_HOLD`] opens the context menu at that moment.
    pub fn tick(&mut self) -> Vec<Event> {
        if !self.gestures {
            return Vec::new();
        }
        let now = self.clock.unwrap_or_else(Instant::now);
        self.devs.iter_mut().flat_map(|d| d.1.tick(now)).collect()
    }

    pub fn feed(&mut self, r: Raw, dev: &TouchDev, target: Option<&OutRect>) -> TouchOut {
        let (gestures, multi_swipe) = (self.gestures, self.multi_swipe);
        let now = self.clock.unwrap_or_else(Instant::now);
        crate::input_hooks::hooks().note_touch_event();
        let t = self.one(&dev.key);
        match r.typ {
            EV_ABS if dev.mt => match r.code {
                ABS_MT_SLOT => t.slot = (r.value.max(0) as usize).min(SLOTS - 1),
                ABS_MT_TRACKING_ID if r.value >= 0 => {
                    crate::input_hooks::hooks().note_finger();
                    let s = t.slot;
                    t.fingers[s].down = true;
                    t.begin(s, target);
                }
                ABS_MT_TRACKING_ID => {
                    let s = t.slot;
                    t.fingers[s].down = false;
                    t.end(s);
                }
                ABS_MT_POSITION_X => t.pos(r.value, true),
                ABS_MT_POSITION_Y => t.pos(r.value, false),
                _ => {}
            },
            EV_ABS => match r.code {
                ABS_X => t.pos_at(0, r.value, true),
                ABS_Y => t.pos_at(0, r.value, false),
                _ => {}
            },
            EV_KEY if !dev.mt && r.code == BTN_TOUCH => {
                if r.value == 1 {
                    crate::input_hooks::hooks().note_finger();
                    t.fingers[0].down = true;
                    t.begin(0, target);
                } else if r.value == 0 {
                    t.fingers[0].down = false;
                    t.end(0);
                }
            }
            EV_SYN if r.code == 0 => return if gestures { t.frame_gestures(dev, target, now, multi_swipe) } else { t.frame(dev, target) },
            _ => {}
        }
        TouchOut::default()
    }
}

impl One {
    fn note(&mut self, right: Option<bool>, travel_pct: u32, ignored: Option<String>) {
        self.note_n(1, right, travel_pct, ignored);
    }

    fn note_n(&mut self, fingers: u8, right: Option<bool>, travel_pct: u32, ignored: Option<String>) {
        self.notes.push(TouchNote { fingers, right, travel_pct, ignored });
        if self.notes.len() > 16 {
            self.notes.remove(0); // nobody takes them: bounded all the same
        }
    }

    fn begin(&mut self, slot: usize, target: Option<&OutRect>) {
        if self.primary.is_none() {
            self.primary = Some(slot);
            self.pending_down = true;
            self.latched = target.cloned();
            self.multi = false;
        } else if self.primary != Some(slot) {
            self.multi = true;
        }
    }

    fn end(&mut self, slot: usize) {
        if self.primary == Some(slot) {
            self.pending_up = true;
        }
    }

    fn pos(&mut self, v: i32, horizontal: bool) {
        let s = self.slot;
        self.pos_at(s, v, horizontal);
    }

    fn pos_at(&mut self, slot: usize, v: i32, horizontal: bool) {
        if horizontal {
            self.fingers[slot].x = v;
        } else {
            self.fingers[slot].y = v;
        }
        if self.primary == Some(slot) {
            self.moved = true;
        } else if self.fingers[slot].down {
            self.other_moved = true;
        }
    }

    /// A finger held still for [`MENU_HOLD`] opens the context menu now, while it is still down (the standard long press). The caller
    /// asks often (the input loop wakes every few milliseconds whether or not a finger moves). The finger that lifts afterwards sends
    /// nothing: no click, no second menu, so the menu is never tapped by the finger that opened it.
    fn tick(&mut self, now: Instant) -> Vec<Event> {
        let held = self.since.is_some_and(|t| now.saturating_duration_since(t) >= MENU_HOLD);
        let down = self.primary.is_some_and(|p| self.fingers[p].down) && !self.pending_up;
        if !(self.mode == Mode::Pending && !self.multi && self.latched.is_some() && self.pair.is_none() && down && held) {
            return Vec::new();
        }
        let mut out = Vec::new();
        if std::mem::take(&mut self.touch_sent) {
            out.push(Event::Touch(TouchPhase::Cancel, self.start.0, self.start.1)); // the menu takes the finger over
        }
        MENU_BY_TOUCH.store(true, Ordering::SeqCst);
        out.push(Event::MouseMove(self.start.0, self.start.1));
        out.push(Event::MouseRight(self.start.0, self.start.1));
        self.mode = Mode::Idle; // the rest of this touch (moves, the lift) is nothing
        out
    }

    /// [`One::frame`] with gestures: the press is not sent when the finger lands. A finger that lifts without moving far clicks where
    /// it landed; one that moves at once scrolls (the page follows the finger); one held for a moment and then moved is a mouse drag.
    fn frame_gestures(&mut self, dev: &TouchDev, target: Option<&OutRect>, now: Instant, multi_swipe: bool) -> TouchOut {
        let mut out = TouchOut::default();
        let rect = self.latched.clone().or_else(|| target.cloned());
        if let Some(rect) = rect.as_ref().filter(|_| self.latched.is_some()) {
            for i in 0..SLOTS {
                if !self.fingers[i].down {
                    self.seen[i] = false;
                } else if !self.seen[i] {
                    self.seen[i] = true;
                    self.landed[i] = map_point(dev, rect, self.fingers[i].x, self.fingers[i].y);
                }
            }
            self.two_fingers(dev, rect, &mut out, multi_swipe);
        }
        if let (Some(p), Some(rect)) = (self.primary, rect) {
            let at = map_point(dev, &rect, self.fingers[p].x, self.fingers[p].y);
            if self.pending_down {
                self.mode = Mode::Pending;
                self.swiped = false;
                self.start = at;
                self.since = Some(now);
                self.last = at;
                // the tile that asked for fingers hears this one from the first moment (its own gestures: drag, long press)
                out.events.push(Event::Touch(TouchPhase::Down, at.0, at.1));
                self.touch_sent = true;
            } else if self.moved && self.mode != Mode::Two {
                self.last = at;
                if self.mode == Mode::Pending {
                    let (dx, dy) = (at.0 - self.start.0, at.1 - self.start.1);
                    if dx * dx + dy * dy > SLOP * SLOP && self.latched.is_some() {
                        if self.since.is_some_and(|t| now.saturating_duration_since(t) >= LONG_PRESS) {
                            self.mode = Mode::Mouse;
                            // a held finger that moves is the mouse's drag (text, sliders): the tile's gestures stop
                            if std::mem::take(&mut self.touch_sent) {
                                out.events.push(Event::Touch(TouchPhase::Cancel, at.0, at.1));
                            }
                            out.events.push(Event::MouseMove(self.start.0, self.start.1));
                            out.events.push(Event::MouseDown(self.start.0, self.start.1));
                        } else {
                            self.mode = Mode::Scroll;
                            self.scroll_y = self.start.1;
                            // the pointer sits where the finger landed, so the scroll goes to what is under it
                            out.events.push(Event::MouseMove(self.start.0, self.start.1));
                        }
                    }
                }
                match self.mode {
                    Mode::Mouse => out.events.push(Event::MouseMove(at.0, at.1)),
                    Mode::Scroll => {
                        if self.touch_sent {
                            out.events.push(Event::Touch(TouchPhase::Move, at.0, at.1));
                        }
                        let (sx, sy) = (at.0 - self.start.0, at.1 - self.start.1);
                        let pct = |px: i32| (px.unsigned_abs() * 100).checked_div(rect.w.max(1) as u32).unwrap_or(0);
                        if !self.swiped {
                            if sx.abs() >= HOME_SWIPE_PX && sx.abs() >= 2 * sy.abs() {
                                (self.swiped, self.swipe_back, self.swipe_base) = (true, sx > 0, at);
                                self.note(Some(sx > 0), pct(sx), None);
                                out.events.push(Event::Swipe { back: sx > 0, at: Some(self.start) });
                            }
                        } else {
                            // a swipe was sent and the finger is still down: more travel the same way (or a drift up or down) only moves
                            // the point the way back is measured from; travel back by the swipe distance is a swipe the other way
                            let (bx, by) = (at.0 - self.swipe_base.0, at.1 - self.swipe_base.1);
                            let sign = if self.swipe_back { 1 } else { -1 };
                            if bx * sign >= 0 || (by.abs() > SLOP && by.abs() >= bx.abs()) {
                                self.swipe_base = at;
                            } else if bx.abs() >= HOME_SWIPE_PX && bx.abs() >= 2 * by.abs() {
                                (self.swipe_back, self.swipe_base) = (!self.swipe_back, at);
                                self.note(Some(self.swipe_back), pct(bx), None);
                                out.events.push(Event::Swipe { back: self.swipe_back, at: Some(self.start) });
                            }
                        }
                        // positive scrolls up, like a wheel turned away from the person: the page follows a finger that moves down
                        let dy = at.1 - self.scroll_y;
                        if dy != 0 {
                            out.events.push(Event::ScrollPx(dy));
                            self.scroll_y = at.1;
                        }
                    }
                    _ => {}
                }
            }
        }
        if std::mem::take(&mut self.pending_down) {
            out.down = true; // a calibration hears the touch even when no display owns the device
        }
        self.moved = false;
        if std::mem::take(&mut self.pending_up) {
            // a touch that travelled sideways and sent no sweep says why, for the trace
            if let (Some(width), false) = (self.latched.as_ref().map(|r| r.w), self.swiped) {
                let (sx, sy) = (self.last.0 - self.start.0, self.last.1 - self.start.1);
                let pct = (sx.unsigned_abs() * 100).checked_div(width.max(1) as u32).unwrap_or(0);
                if sx.abs() >= NOTE_PX && sx.abs() >= 2 * sy.abs() {
                    match self.mode {
                        Mode::Scroll => self.note(Some(sx > 0), pct, Some(format!("too short: {} pixels sideways, a sweep needs {HOME_SWIPE_PX}", sx.abs()))),
                        Mode::Mouse => self.note(Some(sx > 0), pct, Some(format!("the finger rested {} ms or longer before it moved, so it was a mouse drag (a sweep moves at once)", LONG_PRESS.as_millis()))),
                        _ => {}
                    }
                }
            }
            if self.latched.is_some() {
                if std::mem::take(&mut self.touch_sent) {
                    // a second finger was there: the tile is told the touch is called off, never that it was lifted (that presses it)
                    let phase = if self.multi && self.mode == Mode::Pending { TouchPhase::Cancel } else { TouchPhase::Up };
                    out.events.push(Event::Touch(phase, self.last.0, self.last.1));
                }
                match self.mode {
                    Mode::Pending if self.multi => {}
                    Mode::Pending => {
                        out.events.push(Event::MouseMove(self.start.0, self.start.1));
                        if self.since.is_some_and(|t| now.saturating_duration_since(t) >= MENU_HOLD) {
                            // a press held still: the right-click menu, and no click
                            MENU_BY_TOUCH.store(true, Ordering::SeqCst);
                            out.events.push(Event::MouseRight(self.start.0, self.start.1));
                        } else {
                            // a tap: the click is made now, where the finger landed
                            out.events.push(Event::MouseDown(self.start.0, self.start.1));
                            out.events.push(Event::MouseUp(self.start.0, self.start.1));
                        }
                    }
                    Mode::Mouse => out.events.push(Event::MouseUp(self.last.0, self.last.1)),
                    Mode::Two => {
                        if let Some(p) = self.pair.as_mut() {
                            p.pinch.end(&mut out.events);
                        }
                        self.note_unswiped_pair();
                    }
                    Mode::Scroll | Mode::Idle => {}
                }
            }
            self.touch_sent = false;
            self.mode = Mode::Idle;
            self.since = None;
            self.primary = None;
            self.latched = None;
            self.pair = None;
        }
        self.other_moved = false;
        out
    }

    /// Two or three fingers on the screen while the first has sent nothing (or only scrolled). Two fingers apart or together are a pinch (the
    /// distance between them changes by a tenth, by at least [`PINCH_MIN_PCT`] of the screen's width, and by more than their middle travels:
    /// fingers that move the same way are never a pinch, however their spread wobbles); it is Ctrl+plus or Ctrl+minus (and a smooth scale, see
    /// `crate::pinch`). Two or three fingers whose middle moves sideways (at least [`MULTI_SWIPE_PCT`] of the screen's width) are a swipe: the
    /// shell turns the pages of Home with it, and two fingers also send Ctrl+Left or Ctrl+Right (the PDF viewer turns pages).
    fn two_fingers(&mut self, dev: &TouchDev, rect: &OutRect, out: &mut TouchOut, multi_swipe: bool) {
        let down: Vec<usize> = (0..SLOTS).filter(|&i| self.fingers[i].down).collect();
        let n = down.len();
        if !(2..=3).contains(&n) || self.primary.is_none() {
            return; // one finger is not a gesture of several; four are another one: the pair is left as it was
        }
        if !matches!(self.mode, Mode::Pending | Mode::Scroll | Mode::Two) {
            return;
        }
        let pts: Vec<(i32, i32)> = down.iter().map(|&i| map_point(dev, rect, self.fingers[i].x, self.fingers[i].y)).collect();
        let land: Vec<(i32, i32)> = down.iter().map(|&i| self.landed[i]).collect();
        let mid_of = |v: &[(i32, i32)]| (v.iter().map(|p| p.0).sum::<i32>() / n as i32, v.iter().map(|p| p.1).sum::<i32>() / n as i32);
        let spread = |v: &[(i32, i32)]| {
            let m = mid_of(v);
            let r = v.iter().map(|p| (((p.0 - m.0) as f64).powi(2) + ((p.1 - m.1) as f64).powi(2)).sqrt()).sum::<f64>() / n as f64;
            (2.0 * r).max(1.0) // two fingers: the distance between them
        };
        let (mid, d) = (mid_of(&pts), spread(&pts));
        if self.mode != Mode::Two {
            self.mode = Mode::Two;
            self.multi = true;
            if std::mem::take(&mut self.touch_sent) {
                out.events.push(Event::Touch(TouchPhase::Cancel, pts[0].0, pts[0].1));
            }
            let d0 = spread(&land);
            self.pair = Some(Pair { mid0: mid_of(&land), d0, n, max_n: n, tx: 0, swiped: false, fired: false, pinch: crate::pinch::PinchTracker::new(d0) });
        }
        let Some(p) = self.pair.as_mut() else { return };
        if p.n != n {
            // a finger joined or left: the gesture is measured from here (a pinch that has begun keeps its own reckoning)
            p.n = n;
            p.max_n = p.max_n.max(n);
            if !p.swiped && !p.pinch.started() {
                p.mid0 = mid;
                p.d0 = d;
                p.pinch = crate::pinch::PinchTracker::new(d);
                for (&i, pt) in down.iter().zip(&pts) {
                    self.landed[i] = *pt;
                }
            }
            return;
        }
        if !(self.moved || self.other_moved) {
            return;
        }
        let (tx, ty) = (mid.0 - p.mid0.0, mid.1 - p.mid0.1);
        p.tx = tx;
        let travel = ((tx as f64).powi(2) + (ty as f64).powi(2)).sqrt();
        if n == 2 {
            // fingers that move the same way (both far enough) are a swipe; only the spread that grows faster than the middle moves is a pinch
            let disp: Vec<(f64, f64)> = pts.iter().zip(&land).map(|(a, b)| ((a.0 - b.0) as f64, (a.1 - b.1) as f64)).collect();
            let (l0, l1) = (disp[0].0.hypot(disp[0].1), disp[1].0.hypot(disp[1].1));
            let same_way = disp[0].0 * disp[1].0 + disp[0].1 * disp[1].1 > 0.0 && l0.min(l1) >= 0.3 * l0.max(l1);
            let change = (d - p.d0).abs();
            let min_px = (rect.w.max(1) * PINCH_MIN_PCT / 100) as f64;
            if p.pinch.started() || (change >= min_px && change > travel && !same_way) {
                p.pinch.update(d, mid, &mut out.events);
            }
        }
        let change = (d - p.d0).abs();
        let need = (rect.w.max(1) * MULTI_SWIPE_PCT / 100).max(SWIPE_PX);
        if p.pinch.started() {
            p.swiped = true; // fingers that pinch do not swipe
        } else if !p.swiped && tx.abs() >= need && tx.abs() > 2 * ty.abs() && (n == 3 || change <= tx.abs() as f64) {
            let (back, fingers, pct) = (tx > 0, n as u8, (tx.unsigned_abs() * 100).checked_div(rect.w.max(1) as u32).unwrap_or(0));
            // the fingers stay down: the sweep goes on from here, and the way back is a swipe the other way
            p.mid0 = mid;
            p.fired = true;
            if n == 2 {
                // fingers moving left turn to the next page, as a page is pulled across
                let nav = if back { Nav::Left } else { Nav::Right };
                out.events.push(Event::Key(Key::Nav { nav, shift: false, ctrl: true }));
            }
            if multi_swipe {
                out.events.push(Event::Swipe { back, at: Some(self.start) });
                self.note_n(fingers, Some(back), pct, None);
            } else {
                self.note_n(fingers, Some(back), pct, Some("the two and three finger swipe is switched off (Settings, Keyboard)".into()));
            }
        }
    }

    /// The fingers of a pair lifted without a swipe or a pinch: when they travelled sideways, the trace says why that was no page turn.
    fn note_unswiped_pair(&mut self) {
        let Some(p) = self.pair.as_ref().filter(|p| !p.swiped && !p.fired && !p.pinch.started()) else { return };
        let (n, width, travel) = (p.max_n as u8, self.latched.as_ref().map_or(1, |r| r.w.max(1)), p.tx);
        if travel.abs() < NOTE_PX {
            return;
        }
        let pct = (travel.unsigned_abs() * 100).checked_div(width as u32).unwrap_or(0);
        let why = format!("too short: {pct}% of the screen's width, a swipe of several fingers needs {MULTI_SWIPE_PCT}% (and at least {SWIPE_PX} pixels)");
        self.note_n(n, Some(travel > 0), pct, Some(why));
    }

    fn frame(&mut self, dev: &TouchDev, target: Option<&OutRect>) -> TouchOut {
        let mut out = TouchOut::default();
        let rect = self.latched.clone().or_else(|| target.cloned());
        if let (Some(p), Some(rect)) = (self.primary, rect) {
            if self.pending_down || self.moved {
                self.last = map_point(dev, &rect, self.fingers[p].x, self.fingers[p].y);
                out.events.push(Event::MouseMove(self.last.0, self.last.1));
            }
        }
        if std::mem::take(&mut self.pending_down) {
            out.down = true; // a calibration hears the touch even when no display owns the device
            if self.latched.is_some() {
                out.events.push(Event::MouseDown(self.last.0, self.last.1));
            }
        }
        self.moved = false;
        if std::mem::take(&mut self.pending_up) {
            if self.latched.is_some() {
                out.events.push(Event::MouseUp(self.last.0, self.last.1));
            }
            self.primary = None;
            self.latched = None;
            // fingers that stayed down do not take over the pointer
        }
        out
    }
}

/// Turn the finger gestures on for the real backends, unless `iyakki.touchscroll=0` is on the kernel command line.
pub fn init_from_cmdline() {
    let cmd = iyakki_core_api::device_types::storage::cmdline_text();
    let off = cmd.split_whitespace().any(|w| w == "iyakki.touchscroll=0");
    enable_gestures_by_default(!off);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::touchmap::Rot;

    const SLOT: u16 = 0x2f;
    const X: u16 = 0x35;
    const Y: u16 = 0x36;
    const TID: u16 = 0x39;

    fn dev() -> TouchDev {
        TouchDev { key: "27c0:0859@usb-gesture".into(), id: "27c0:0859".into(), name: "TouchScreen".into(), usb: true, mt: true, x: (0, 32767), y: (0, 32767) }
    }

    fn screen() -> OutRect {
        OutRect { name: "DP-1".into(), x: 0, y: 0, w: 1920, h: 1080, internal: false, rot: Rot::R0 }
    }

    /// Feed the raw events of one or more frames; the events that came out, and whether a finger landed.
    fn feed(t: &mut Touches, evs: &[(u16, u16, i32)]) -> (Vec<Event>, bool) {
        let (out, down) = feed_all(t, evs);
        // the finger events for the tile (`Event::Touch`) are checked by their own tests; the mouse events of the rest are read without them
        (out.into_iter().filter(|e| !matches!(e, Event::Touch(..))).collect(), down)
    }

    /// The finger has been down this much longer (the clock is moved back, nothing waits).
    fn held(t: &mut Touches, by: Duration) {
        for (_, one) in t.devs.iter_mut() {
            one.since = one.since.and_then(|s| s.checked_sub(by));
        }
    }

    /// The same with the finger events kept.
    fn feed_all(t: &mut Touches, evs: &[(u16, u16, i32)]) -> (Vec<Event>, bool) {
        let (d, r) = (dev(), screen());
        let (mut out, mut down) = (Vec::new(), false);
        for (typ, code, value) in evs {
            let o = t.feed(Raw { typ: *typ, code: *code, value: *value }, &d, Some(&r));
            out.extend(o.events);
            down |= o.down;
        }
        (out, down)
    }

    fn land(t: &mut Touches, x: i32, y: i32) -> (Vec<Event>, bool) {
        feed(t, &[(EV_ABS, SLOT, 0), (EV_ABS, TID, 5), (EV_ABS, X, x), (EV_ABS, Y, y), (EV_SYN, 0, 0)])
    }

    fn slide(t: &mut Touches, x: i32, y: i32) -> Vec<Event> {
        feed(t, &[(EV_ABS, X, x), (EV_ABS, Y, y), (EV_SYN, 0, 0)]).0
    }

    fn lift(t: &mut Touches) -> Vec<Event> {
        feed(t, &[(EV_ABS, TID, -1), (EV_SYN, 0, 0)]).0
    }

    fn scrolled(evs: &[Event]) -> i32 {
        evs.iter().map(|e| if let Event::ScrollPx(p) = e { *p } else { 0 }).sum()
    }

    fn gestures() -> Touches {
        let mut t = Touches::default();
        t.set_gestures(true);
        t
    }

    /// A second finger lands in slot 1 (the first stays where it is).
    fn land_second(t: &mut Touches, x: i32, y: i32) -> Vec<Event> {
        feed(t, &[(EV_ABS, SLOT, 1), (EV_ABS, TID, 6), (EV_ABS, X, x), (EV_ABS, Y, y), (EV_SYN, 0, 0)]).0
    }

    fn move_finger(t: &mut Touches, slot: i32, x: i32, y: i32) -> Vec<Event> {
        feed(t, &[(EV_ABS, SLOT, slot), (EV_ABS, X, x), (EV_ABS, Y, y), (EV_SYN, 0, 0)]).0
    }

    fn move_both(t: &mut Touches, a: (i32, i32), b: (i32, i32)) -> Vec<Event> {
        feed(t, &[(EV_ABS, SLOT, 0), (EV_ABS, X, a.0), (EV_ABS, Y, a.1), (EV_ABS, SLOT, 1), (EV_ABS, X, b.0), (EV_ABS, Y, b.1), (EV_SYN, 0, 0)]).0
    }

    fn lift_slot(t: &mut Touches, slot: i32) -> Vec<Event> {
        feed(t, &[(EV_ABS, SLOT, slot), (EV_ABS, TID, -1), (EV_SYN, 0, 0)]).0
    }

    fn keys(evs: &[Event]) -> Vec<Key> {
        evs.iter().filter_map(|e| if let Event::Key(k) = e { Some(k.clone()) } else { None }).collect()
    }

    #[test]
    fn two_fingers_moving_apart_or_together_are_a_pinch_and_click_nothing() {
        let mut t = gestures();
        land(&mut t, 14000, 16384);
        assert!(land_second(&mut t, 18000, 16384).is_empty());
        // out: the second finger goes much further away
        let out = move_finger(&mut t, 1, 26000, 16384);
        assert_eq!(keys(&out), vec![Key::Ctrl('+')], "{out:?}");
        assert!(out.iter().all(|e| !matches!(e, Event::MouseDown(..) | Event::MouseUp(..) | Event::ScrollPx(_))), "{out:?}");
        // a small move is nothing; coming back in is the other way
        assert!(keys(&move_finger(&mut t, 1, 27000, 16384)).is_empty());
        // (a real finger comes in over several frames: one frame that closes nine tenths of the spread is a mis-read)
        let mut back = move_finger(&mut t, 1, 20000, 16384);
        back.extend(move_finger(&mut t, 1, 15500, 16384));
        assert_eq!(keys(&back), vec![Key::Ctrl('-')], "{back:?}");
        // lifting both sends no click and no menu
        let lifted: Vec<Event> = lift_slot(&mut t, 1).into_iter().chain(lift_slot(&mut t, 0)).collect();
        assert!(lifted.iter().all(|e| matches!(e, Event::PinchEnd { .. })), "only the end of the pinch is told: {lifted:?}");
        // the next single touch is a tap again
        land(&mut t, 100, 100);
        assert_eq!(lift(&mut t).len(), 3);
    }

    fn swipes(evs: &[Event]) -> Vec<(bool, Option<(i32, i32)>)> {
        evs.iter().filter_map(|e| if let Event::Swipe { back, at } = e { Some((*back, *at)) } else { None }).collect()
    }

    #[test]
    fn one_finger_swiping_sideways_sends_one_swipe_with_its_starting_point_and_a_vertical_drag_sends_none() {
        let mut t = gestures();
        land(&mut t, 20000, 16384);
        let mut all = Vec::new();
        for i in 1..=8 {
            all.extend(slide(&mut t, 20000 - i * 1000, 16384 + i * 40)); // about 235 px left in total
        }
        let got = swipes(&all);
        assert_eq!(got.len(), 1, "{all:?}");
        assert!(!got[0].0 && got[0].1.is_some(), "fingers moving left: forward, from where it landed");
        assert!(lift(&mut t).iter().all(|e| !matches!(e, Event::MouseDown(..))), "no click after a swipe");
        // to the right
        land(&mut t, 8000, 16384);
        let all: Vec<Event> = (1..=8).flat_map(|i| slide(&mut t, 8000 + i * 1000, 16384)).collect();
        assert_eq!(swipes(&all).iter().map(|s| s.0).collect::<Vec<_>>(), vec![true]);
        lift(&mut t);
        // a vertical-dominant drag scrolls and never swipes, even with some drift sideways
        land(&mut t, 16384, 8000);
        let all: Vec<Event> = (1..=8).flat_map(|i| slide(&mut t, 16384 + i * 300, 8000 + i * 1500)).collect();
        assert!(swipes(&all).is_empty() && scrolled(&all) > 0, "{all:?}");
    }

    #[test]
    fn one_finger_swipes_repeated_without_any_click_in_between_each_send_one_swipe() {
        let mut t = gestures();
        for (round, (from, step)) in [(20000, -1000), (8000, 1000), (20000, -1000), (8000, 1000)].into_iter().enumerate() {
            land(&mut t, from, 16384);
            let all: Vec<Event> = (1..=8).flat_map(|i| slide(&mut t, from + i * step, 16384)).collect();
            assert_eq!(swipes(&all).iter().map(|s| s.0).collect::<Vec<_>>(), vec![step > 0], "sweep {round}: {all:?}");
            let up = lift(&mut t);
            assert!(up.iter().all(|e| !matches!(e, Event::MouseDown(..) | Event::MouseUp(..))), "sweep {round}: no click after it: {up:?}");
        }
    }

    #[test]
    fn a_pinch_is_also_told_as_a_scale_since_the_fingers_landed_and_its_end_once() {
        let mut t = gestures();
        land(&mut t, 14000, 16384);
        land_second(&mut t, 18000, 16384);
        // the fingers go from 4000 to 8000 apart (a bit over 1.3 times), about 2.0 in all
        let out = move_both(&mut t, (12000, 16384), (20000, 16384));
        let pinches: Vec<(u32, i32)> = out.iter().filter_map(|e| if let Event::Pinch { scale_milli, x, .. } = e { Some((*scale_milli, *x)) } else { None }).collect();
        assert_eq!(pinches.len(), 1, "{out:?}");
        assert_eq!(pinches[0].0, 2000);
        assert_eq!(keys(&out), vec![Key::Ctrl('+')], "the key of the old gesture is still sent");
        // a second step builds on the first: from 8000 apart to 16000 is 2.0 again, 4.0 in all
        let out = move_both(&mut t, (8000, 16384), (24000, 16384));
        assert!(out.iter().any(|e| matches!(e, Event::Pinch { scale_milli: 3990..=4010, .. })), "{out:?}");
        let up = lift_slot(&mut t, 0);
        assert!(up.iter().filter(|e| matches!(e, Event::PinchEnd { scale_milli: 3990..=4010 })).count() <= 1);
        let rest = lift_slot(&mut t, 1);
        let ends = up.iter().chain(rest.iter()).filter(|e| matches!(e, Event::PinchEnd { scale_milli: 3990..=4010 })).count();
        assert_eq!(ends, 1, "the end is told once: {up:?} {rest:?}");
        // a swipe or a plain tap sends no pinch
        let mut t = gestures();
        land(&mut t, 20000, 16384);
        land_second(&mut t, 24000, 16384);
        let out = move_both(&mut t, (15000, 16384), (19000, 16384));
        assert!(!out.iter().any(|e| matches!(e, Event::Pinch { .. } | Event::PinchEnd { .. })));
        let rest: Vec<Event> = lift_slot(&mut t, 1).into_iter().chain(lift_slot(&mut t, 0)).collect();
        assert!(!rest.iter().any(|e| matches!(e, Event::PinchEnd { .. })));
    }

    /// KI-4811 (owner 2026-12-06: "like trackpad sweep on home, touch sweep needs to work too"): a finger that stays on the screen sweeps
    /// back and forth, each travel back by the sweep distance is a swipe the other way; carrying on the same way is not another one.
    #[test]
    fn one_finger_kept_down_sweeps_back_and_forth_and_each_travel_back_is_a_swipe_the_other_way() {
        let mut t = gestures();
        // 1920 pixels are 32767 units: 1000 units are about 59 pixels
        let mut all = land(&mut t, 12000, 16384).0;
        all.extend(slide(&mut t, 13000, 16400));
        all.extend(slide(&mut t, 16000, 16400)); // 234 pixels to the right
        assert_eq!(swipes(&all), vec![(true, Some(crate::touchmap::map_point(&dev(), &screen(), 12000, 16384)))], "{all:?}");
        let more = slide(&mut t, 17500, 16400);
        assert!(swipes(&more).is_empty(), "carrying on the same way is the same page");
        let back = slide(&mut t, 14500, 16380); // 176 pixels back to the left
        assert_eq!(swipes(&back).iter().map(|s| s.0).collect::<Vec<_>>(), vec![false], "{back:?}");
        assert_eq!(swipes(&back)[0].1, swipes(&all)[0].1, "every swipe of the touch says where the finger first landed");
        let wobble = slide(&mut t, 15200, 16380);
        assert!(swipes(&wobble).is_empty(), "a short wobble back is nothing");
        let again = slide(&mut t, 18500, 16390);
        assert_eq!(swipes(&again).iter().map(|s| s.0).collect::<Vec<_>>(), vec![true], "{again:?}");
        assert!(lift(&mut t).iter().all(|e| !matches!(e, Event::MouseDown(..))), "no click after sweeps");
        // the next touch starts clean: a tap is a tap
        land(&mut t, 100, 100);
        assert_eq!(lift(&mut t).len(), 3);
    }

    #[test]
    fn two_fingers_sliding_sideways_together_are_a_swipe_once_per_gesture() {
        let mut t = gestures();
        land(&mut t, 20000, 16384);
        land_second(&mut t, 24000, 16384);
        // both go left by about 330 pixels of the 1920 wide screen
        let out = move_both(&mut t, (15000, 16384), (19000, 16384));
        assert_eq!(keys(&out), vec![Key::Nav { nav: Nav::Right, shift: false, ctrl: true }], "{out:?}");
        assert!(keys(&move_both(&mut t, (13000, 16384), (17000, 16384))).is_empty(), "one swipe is one key");
        lift_slot(&mut t, 1);
        lift_slot(&mut t, 0);
        // the other way
        land(&mut t, 8000, 16384);
        land_second(&mut t, 12000, 16384);
        let out = move_both(&mut t, (15000, 16384), (19000, 16384));
        assert_eq!(keys(&out), vec![Key::Nav { nav: Nav::Left, shift: false, ctrl: true }], "{out:?}");
    }

    /// A finger lands in `slot` with its own tracking id, without a frame end (the caller ends the frame).
    fn land_in(slot: i32, x: i32, y: i32) -> Vec<(u16, u16, i32)> {
        vec![(EV_ABS, SLOT, slot), (EV_ABS, TID, 10 + slot), (EV_ABS, X, x), (EV_ABS, Y, y)]
    }

    fn frame(mut evs: Vec<(u16, u16, i32)>) -> Vec<(u16, u16, i32)> {
        evs.push((EV_SYN, 0, 0));
        evs
    }

    /// Every listed finger moves (slot, x, y) in one frame.
    fn move_all(t: &mut Touches, fingers: &[(i32, i32, i32)]) -> Vec<Event> {
        let mut evs = Vec::new();
        for (s, x, y) in fingers {
            evs.extend([(EV_ABS, SLOT, *s), (EV_ABS, X, *x), (EV_ABS, Y, *y)]);
        }
        feed(t, &frame(evs)).0
    }

    fn land_all(t: &mut Touches, fingers: &[(i32, i32)]) {
        let mut evs = Vec::new();
        for (i, (x, y)) in fingers.iter().enumerate() {
            evs.extend(land_in(i as i32, *x, *y));
        }
        feed(t, &frame(evs));
    }

    fn notes_of(t: &mut Touches) -> Vec<TouchNote> {
        t.take_notes()
    }

    fn pinch_events(evs: &[Event]) -> usize {
        evs.iter().filter(|e| matches!(e, Event::Pinch { .. } | Event::PinchEnd { .. } | Event::Key(Key::Ctrl('+')) | Event::Key(Key::Ctrl('-')))).count()
    }

    /// Owner 2026-12-17 (HP): a parallel two-finger swipe was read as a pinch (the spread wobbles when one finger leads), zooming 0.4x to 5.1x.
    #[test]
    fn two_fingers_in_parallel_with_a_wobbling_spread_are_a_swipe_and_never_a_pinch() {
        let mut t = gestures();
        land_all(&mut t, &[(20000, 16384), (24000, 16384)]);
        let mut all = Vec::new();
        for i in 1..=8 {
            let lead = if i % 2 == 0 { 700 } else { -700 }; // the right finger leads and lags by turns: the spread swings by 17 percent
            all.extend(move_all(&mut t, &[(0, 20000 - i * 900, 16384), (1, 24000 - i * 900 + lead, 16384)]));
        }
        assert_eq!(swipes(&all).iter().map(|s| s.0).collect::<Vec<_>>(), vec![false], "one swipe, fingers moving left: {all:?}");
        assert_eq!(pinch_events(&all), 0, "no pinch, no zoom key: {all:?}");
        let n = notes_of(&mut t);
        assert!(n.iter().any(|n| n.fingers == 2 && n.right == Some(false) && n.ignored.is_none() && n.travel_pct >= 10), "{n:?}");
        let up: Vec<Event> = lift_slot(&mut t, 1).into_iter().chain(lift_slot(&mut t, 0)).collect();
        assert!(up.iter().all(|e| !matches!(e, Event::MouseDown(..) | Event::MouseUp(..) | Event::PinchEnd { .. })), "{up:?}");
    }

    #[test]
    fn three_fingers_in_parallel_are_one_swipe_per_need_each_way_and_never_a_pinch() {
        let mut t = gestures();
        land_all(&mut t, &[(8000, 16384), (12000, 16384), (16000, 16384)]);
        let mut all = Vec::new();
        for i in 1..=5 {
            all.extend(move_all(&mut t, &[(0, 8000 + i * 900, 16384), (1, 12000 + i * 900, 16400), (2, 16000 + i * 900, 16380)]));
        }
        assert_eq!(swipes(&all).iter().map(|s| s.0).collect::<Vec<_>>(), vec![true], "{all:?}");
        assert_eq!(pinch_events(&all), 0, "{all:?}");
        assert!(notes_of(&mut t).iter().any(|n| n.fingers == 3 && n.right == Some(true) && n.ignored.is_none()));
        for s in [2, 1, 0] {
            let up = lift_slot(&mut t, s);
            assert!(up.iter().all(|e| !matches!(e, Event::MouseDown(..) | Event::MouseUp(..))), "{up:?}");
        }
        // the next touches start clean
        land(&mut t, 100, 100);
        assert_eq!(lift(&mut t).len(), 3);
    }

    #[test]
    fn a_third_finger_landing_late_joins_the_gesture_and_the_swipe_counts_three() {
        let mut t = gestures();
        land_all(&mut t, &[(20000, 16384), (24000, 16384)]);
        move_all(&mut t, &[(0, 19800, 16384), (1, 23800, 16384)]);
        feed(&mut t, &frame(land_in(2, 28000, 16384)));
        let mut all = Vec::new();
        for i in 1..=5 {
            all.extend(move_all(&mut t, &[(0, 19800 - i * 900, 16384), (1, 23800 - i * 900, 16384), (2, 28000 - i * 900, 16384)]));
        }
        assert_eq!(swipes(&all).len(), 1, "{all:?}");
        assert!(notes_of(&mut t).iter().any(|n| n.fingers == 3 && n.ignored.is_none()));
    }

    /// Owner 2026-12-18 (HP): a sweep of two or three fingers turned a page once and then nothing until all fingers were lifted.
    /// Fingers sweep `steps` frames of 900 units (about 53 pixels of the 1920 wide screen) one way, from where they are now.
    fn sweep(t: &mut Touches, xs: &mut [i32], steps: i32, dir: i32) -> Vec<Event> {
        let mut all = Vec::new();
        for _ in 0..steps {
            let moves: Vec<(i32, i32, i32)> = xs.iter_mut().enumerate().map(|(i, x)| { *x += dir * 900; (i as i32, *x, 16384) }).collect();
            all.extend(move_all(t, &moves));
        }
        all
    }

    fn directions(evs: &[Event]) -> Vec<bool> {
        swipes(evs).iter().map(|s| s.0).collect()
    }

    #[test]
    fn two_fingers_sweeping_right_then_left_without_lifting_send_two_swipes_the_opposite_way() {
        let mut t = gestures();
        let mut xs = [20000, 24000];
        land_all(&mut t, &[(xs[0], 16384), (xs[1], 16384)]);
        let right = sweep(&mut t, &mut xs, 4, 1); // 211 pixels
        assert_eq!(directions(&right), vec![true], "{right:?}");
        let left = sweep(&mut t, &mut xs, 4, -1);
        assert_eq!(directions(&left), vec![false], "the way back is a swipe the other way: {left:?}");
        assert_eq!(keys(&left), vec![Key::Nav { nav: Nav::Right, shift: false, ctrl: true }], "{left:?}");
        let again = sweep(&mut t, &mut xs, 4, 1);
        assert_eq!(directions(&again), vec![true], "and forth again: {again:?}");
        let up: Vec<Event> = lift_slot(&mut t, 1).into_iter().chain(lift_slot(&mut t, 0)).collect();
        assert!(up.iter().all(|e| !matches!(e, Event::MouseDown(..) | Event::MouseUp(..) | Event::MouseRight(..))), "{up:?}");
        assert!(notes_of(&mut t).iter().all(|n| n.ignored.is_none()), "no 'too short' note after swipes that turned pages");
    }

    #[test]
    fn a_long_sweep_of_two_fingers_in_one_direction_sends_one_swipe_per_need_of_travel() {
        let mut t = gestures();
        let mut xs = [8000, 12000];
        land_all(&mut t, &[(xs[0], 16384), (xs[1], 16384)]);
        let all = sweep(&mut t, &mut xs, 12, 1); // 633 pixels, three times 192
        assert_eq!(directions(&all), vec![true, true, true], "{all:?}");
        assert_eq!(pinch_events(&all), 0, "{all:?}");
    }

    #[test]
    fn three_fingers_sweep_on_and_back_with_one_swipe_per_need_of_travel() {
        let mut t = gestures();
        let mut xs = [8000, 12000, 16000];
        land_all(&mut t, &[(xs[0], 16384), (xs[1], 16384), (xs[2], 16384)]);
        let on = sweep(&mut t, &mut xs, 8, 1);
        assert_eq!(directions(&on), vec![true, true], "{on:?}");
        let back = sweep(&mut t, &mut xs, 4, -1);
        assert_eq!(directions(&back), vec![false], "{back:?}");
        assert_eq!(pinch_events(&[on, back].concat()), 0);
        for s in [2, 1, 0] {
            let up = lift_slot(&mut t, s);
            assert!(up.iter().all(|e| !matches!(e, Event::MouseDown(..) | Event::MouseUp(..))), "{up:?}");
        }
    }

    #[test]
    fn a_reversal_of_less_than_the_need_after_a_swipe_sends_nothing() {
        let mut t = gestures();
        let mut xs = [20000, 24000];
        land_all(&mut t, &[(xs[0], 16384), (xs[1], 16384)]);
        assert_eq!(directions(&sweep(&mut t, &mut xs, 4, 1)), vec![true]);
        let small = sweep(&mut t, &mut xs, 2, -1); // 105 pixels back
        assert!(swipes(&small).is_empty() && keys(&small).is_empty(), "{small:?}");
        // and going on the first way again from there needs the full distance
        let on = sweep(&mut t, &mut xs, 3, 1);
        assert!(swipes(&on).is_empty(), "{on:?}");
    }

    /// Owner 2026-12-18 (HP): pinching together (zoom out) works; spreading (zoom in) is to be checked: the two are mirror images here.
    /// The fingers go from `a` to `b` apart (units), symmetrically about the screen's middle, over `steps` frames.
    fn spread_gradually(t: &mut Touches, a: i32, b: i32, steps: i32) -> Vec<Event> {
        let mut all = Vec::new();
        for i in 1..=steps {
            let half = (a + (b - a) * i / steps) / 2;
            all.extend(move_all(t, &[(0, 16384 - half, 16384), (1, 16384 + half, 16384)]));
        }
        all
    }

    fn zoom_keys(evs: &[Event]) -> Vec<char> {
        evs.iter().filter_map(|e| if let Event::Key(Key::Ctrl(c)) = e { Some(*c) } else { None }).collect()
    }

    fn scales(evs: &[Event]) -> Vec<u32> {
        evs.iter().filter_map(|e| if let Event::Pinch { scale_milli, .. } = e { Some(*scale_milli) } else { None }).collect()
    }

    #[test]
    fn spreading_the_fingers_zooms_in_exactly_as_closing_them_zooms_out() {
        // out: from 6000 apart to 3000 apart (a half)
        let mut t = gestures();
        land_all(&mut t, &[(16384 - 3000, 16384), (16384 + 3000, 16384)]);
        let out = spread_gradually(&mut t, 6000, 3000, 10);
        // in: from 3000 apart to 6000 apart (twice)
        let mut t2 = gestures();
        land_all(&mut t2, &[(16384 - 1500, 16384), (16384 + 1500, 16384)]);
        let inn = spread_gradually(&mut t2, 3000, 6000, 10);
        assert!(zoom_keys(&out).iter().all(|c| *c == '-') && !zoom_keys(&out).is_empty(), "{out:?}");
        assert!(zoom_keys(&inn).iter().all(|c| *c == '+') && !zoom_keys(&inn).is_empty(), "zoom in sends Ctrl+plus: {inn:?}");
        assert!(scales(&out).last().is_some_and(|s| *s < 600), "{:?}", scales(&out));
        assert!(scales(&inn).last().is_some_and(|s| *s > 1800), "{:?}", scales(&inn));
        assert!(swipes(&out).is_empty() && swipes(&inn).is_empty());
        // the same with a comfortable hand: from 8000 apart (470 px) to 12000 apart in, and back out
        let mut t3 = gestures();
        land_all(&mut t3, &[(16384 - 4000, 16384), (16384 + 4000, 16384)]);
        let inn = spread_gradually(&mut t3, 8000, 12000, 8);
        assert!(!zoom_keys(&inn).is_empty() && zoom_keys(&inn).iter().all(|c| *c == '+'), "{inn:?}");
        for s in [1, 0] {
            let up = lift_slot(&mut t3, s);
            assert!(up.iter().all(|e| matches!(e, Event::PinchEnd { .. })), "{up:?}");
        }
    }

    #[test]
    fn a_true_pinch_still_pinches_and_does_not_swipe() {
        let mut t = gestures();
        land_all(&mut t, &[(14000, 16384), (18000, 16384)]);
        let mut all = Vec::new();
        for i in 1..=6 {
            all.extend(move_all(&mut t, &[(0, 14000 - i * 700, 16384), (1, 18000 + i * 700, 16384)]));
        }
        assert!(all.iter().any(|e| matches!(e, Event::Pinch { .. })), "{all:?}");
        assert!(swipes(&all).is_empty(), "{all:?}");
        assert!(notes_of(&mut t).iter().all(|n| n.fingers < 2 || n.ignored.is_some() || n.right.is_none()));
    }

    #[test]
    fn a_swipe_of_two_fingers_that_is_too_short_says_so_in_the_trace_and_turns_nothing() {
        let mut t = gestures();
        land_all(&mut t, &[(20000, 16384), (24000, 16384)]);
        let mut all = Vec::new();
        for i in 1..=3 {
            all.extend(move_all(&mut t, &[(0, 20000 - i * 450, 16384), (1, 24000 - i * 450, 16384)])); // about 80 pixels: 4 percent
        }
        lift_slot(&mut t, 1);
        lift_slot(&mut t, 0);
        assert!(swipes(&all).is_empty(), "{all:?}");
        let n = notes_of(&mut t);
        let why = n.iter().find(|n| n.fingers == 2).and_then(|n| n.ignored.clone()).unwrap_or_default();
        assert!(why.contains("too short"), "{n:?}");
    }

    #[test]
    fn with_the_multi_finger_swipe_off_no_swipe_is_sent_and_the_trace_says_the_setting() {
        let mut t = gestures();
        t.set_multi_swipe(false);
        land_all(&mut t, &[(8000, 16384), (12000, 16384), (16000, 16384)]);
        let all: Vec<Event> = (1..=8).flat_map(|i| move_all(&mut t, &[(0, 8000 + i * 900, 16384), (1, 12000 + i * 900, 16384), (2, 16000 + i * 900, 16384)])).collect();
        assert!(swipes(&all).is_empty(), "{all:?}");
        for s in [2, 1, 0] {
            lift_slot(&mut t, s);
        }
        let n = notes_of(&mut t);
        assert!(n.iter().any(|n| n.fingers == 3 && n.ignored.as_deref().is_some_and(|w| w.contains("switched off"))), "{n:?}");
    }

    /// Owner 2026-12-17 (HP): "pinch: started on cameras": a pinch that began on a tile launched the app. Two fingers that land in one
    /// frame and part before a second frame saw them as a pair were a tap.
    #[test]
    fn two_fingers_landing_together_never_click_when_the_first_lifts_or_both_lift_at_once() {
        let mut t = gestures();
        land_all(&mut t, &[(14000, 16384), (18000, 16384)]);
        let up = lift_slot(&mut t, 0);
        assert!(up.iter().all(|e| !matches!(e, Event::MouseDown(..) | Event::MouseUp(..) | Event::MouseRight(..))), "first finger lifts: {up:?}");
        let up = lift_slot(&mut t, 1);
        assert!(up.iter().all(|e| !matches!(e, Event::MouseDown(..) | Event::MouseUp(..) | Event::MouseRight(..))), "{up:?}");
        // both lift in one frame
        land_all(&mut t, &[(14000, 16384), (18000, 16384)]);
        let up = feed(&mut t, &frame(vec![(EV_ABS, SLOT, 0), (EV_ABS, TID, -1), (EV_ABS, SLOT, 1), (EV_ABS, TID, -1)])).0;
        assert!(up.iter().all(|e| !matches!(e, Event::MouseDown(..) | Event::MouseUp(..) | Event::MouseRight(..))), "both lift: {up:?}");
        // and a single tap afterwards is a tap again
        land(&mut t, 100, 100);
        assert_eq!(lift(&mut t).len(), 3);
    }

    /// The tile that heard the first finger hears it end: a Cancel, never an Up (which would press the tile).
    #[test]
    fn the_tile_hears_a_cancel_not_an_up_when_a_second_finger_was_there() {
        let mut t = gestures();
        let mut evs = feed_all(&mut t, &frame([land_in(0, 14000, 16384), land_in(1, 18000, 16384)].concat())).0;
        evs.extend(feed_all(&mut t, &frame(vec![(EV_ABS, SLOT, 0), (EV_ABS, TID, -1)])).0);
        assert!(!evs.iter().any(|e| matches!(e, Event::Touch(TouchPhase::Up, ..))), "{evs:?}");
        assert!(evs.iter().any(|e| matches!(e, Event::Touch(TouchPhase::Cancel, ..))), "{evs:?}");
    }

    #[test]
    fn a_second_finger_after_a_scroll_began_or_down_the_page_is_not_a_scroll_and_one_finger_is_unchanged() {
        let mut t = gestures();
        land(&mut t, 16384, 8000);
        slide(&mut t, 16384, 12000);
        land_second(&mut t, 20000, 12000);
        let out = move_finger(&mut t, 0, 16384, 16000);
        assert_eq!(scrolled(&out), 0, "the pair does not scroll: {out:?}");
        lift_slot(&mut t, 1);
        lift_slot(&mut t, 0);
        // without gestures the second finger changes nothing
        let mut m = Touches::default();
        m.set_gestures(false);
        land(&mut m, 14000, 16384);
        assert!(keys(&land_second(&mut m, 18000, 16384)).is_empty());
        assert!(keys(&move_finger(&mut m, 1, 28000, 16384)).is_empty());
    }

    #[test]
    fn a_tap_clicks_where_the_finger_landed_when_it_lifts() {
        let mut t = gestures();
        let (landed, down) = land(&mut t, 16384, 16384);
        assert!(landed.is_empty() && down, "nothing is pressed yet, but the calibration hears the touch: {landed:?}");
        // a wobble inside the slop is still a tap
        assert!(slide(&mut t, 16400, 16390).is_empty());
        let (x, y) = (960, 540);
        let up = lift(&mut t);
        assert_eq!(up.len(), 3, "{up:?}");
        assert!(matches!(up[1], Event::MouseDown(a, b) if (a - x).abs() <= 1 && (b - y).abs() <= 1), "{up:?}");
        assert!(matches!(up[2], Event::MouseUp(a, b) if (a - x).abs() <= 1 && (b - y).abs() <= 1), "{up:?}");
    }

    #[test]
    fn a_quick_drag_scrolls_with_the_finger_and_never_presses() {
        let mut t = gestures();
        land(&mut t, 16384, 8000);
        // 9830 raw units are about 324 pixels of the 1080 high screen; the finger moves down, the page follows it
        let down = slide(&mut t, 16384, 8000 + 9830);
        assert!(down.iter().all(|e| !matches!(e, Event::MouseDown(..) | Event::MouseUp(..))), "{down:?}");
        let got = scrolled(&down);
        assert!((got - 324).abs() <= 3, "scrolled {got}");
        // and back up: negative
        let up = slide(&mut t, 16384, 8000);
        assert!(scrolled(&up) < -300, "{up:?}");
        assert!(lift(&mut t).is_empty(), "lifting a scroll clicks nothing");
        // the next touch starts fresh: a tap again
        land(&mut t, 100, 100);
        assert_eq!(lift(&mut t).len(), 3);
    }

    #[test]
    fn a_finger_held_before_it_moves_drags_like_a_mouse() {
        let mut t = gestures();
        land(&mut t, 2000, 2000);
        std::thread::sleep(LONG_PRESS + Duration::from_millis(60));
        let moved = slide(&mut t, 12000, 2000);
        assert!(matches!(moved.first(), Some(Event::MouseMove(..))) && moved.iter().any(|e| matches!(e, Event::MouseDown(..))), "{moved:?}");
        assert_eq!(scrolled(&moved), 0, "a held drag does not scroll");
        assert!(matches!(moved.last(), Some(Event::MouseMove(x, _)) if *x > 300));
        assert!(matches!(lift(&mut t).as_slice(), [Event::MouseUp(..)]));
    }

    #[test]
    fn a_device_that_goes_away_mid_scroll_sends_no_release_but_mid_drag_it_does() {
        let mut t = gestures();
        land(&mut t, 2000, 2000);
        slide(&mut t, 2000, 12000);
        assert!(t.gone(&dev().key).iter().all(|e| matches!(e, Event::Touch(TouchPhase::Cancel, ..))), "nothing was pressed");
        let mut t = gestures();
        land(&mut t, 2000, 2000);
        std::thread::sleep(LONG_PRESS + Duration::from_millis(60));
        slide(&mut t, 12000, 2000);
        assert!(matches!(t.gone(&dev().key).as_slice(), [Event::MouseUp(..)]), "the finger was already let go of by the held drag");
    }

    #[test]
    fn a_finger_held_still_opens_the_context_menu_on_release_and_does_not_click() {
        let mut t = gestures();
        land(&mut t, 16384, 16384);
        std::thread::sleep(MENU_HOLD + Duration::from_millis(60));
        assert!(slide(&mut t, 16390, 16390).is_empty(), "a wobble inside the slop changes nothing");
        let up = lift(&mut t);
        assert!(matches!(up.as_slice(), [Event::MouseMove(..), Event::MouseRight(x, y)] if (*x - 960).abs() <= 1 && (*y - 540).abs() <= 1), "{up:?}");
        assert!(take_touch_menu() && !take_touch_menu(), "the shell is told once that a finger asked");
        // the next touch is a plain tap again
        land(&mut t, 100, 100);
        assert!(matches!(lift(&mut t).as_slice(), [Event::MouseMove(..), Event::MouseDown(..), Event::MouseUp(..)]));
    }

    #[test]
    fn a_finger_held_still_opens_the_context_menu_at_the_hold_time_while_down_and_its_lift_sends_nothing() {
        let mut t = gestures();
        land(&mut t, 16384, 16384);
        assert!(t.tick().is_empty(), "just landed");
        held(&mut t, MENU_HOLD - Duration::from_millis(50));
        assert!(t.tick().is_empty(), "not yet");
        held(&mut t, Duration::from_millis(100));
        let menu = t.tick();
        assert!(matches!(menu.as_slice(), [Event::Touch(TouchPhase::Cancel, ..), Event::MouseMove(..), Event::MouseRight(x, y)] if (*x - 960).abs() <= 1 && (*y - 540).abs() <= 1), "{menu:?}");
        assert!(take_touch_menu() && !take_touch_menu(), "the shell is told once that a finger asked");
        assert!(t.tick().is_empty(), "once");
        assert!(slide(&mut t, 16390, 16390).is_empty() && slide(&mut t, 30000, 30000).is_empty(), "the finger still down does nothing more");
        let up = lift(&mut t);
        assert!(up.is_empty(), "no click, no second menu, no tap of an entry: {up:?}");
        // the next touch is a plain tap again
        land(&mut t, 100, 100);
        assert!(t.tick().is_empty());
        assert!(matches!(lift(&mut t).as_slice(), [Event::MouseMove(..), Event::MouseDown(..), Event::MouseUp(..)]));
    }

    #[test]
    fn a_finger_that_moves_after_the_drag_time_is_still_the_mouse_drag_and_the_menu_never_comes() {
        let mut t = gestures();
        land(&mut t, 2000, 2000);
        held(&mut t, LONG_PRESS + Duration::from_millis(30));
        assert!(t.tick().is_empty());
        let moved = slide(&mut t, 12000, 2000);
        assert!(moved.iter().any(|e| matches!(e, Event::MouseDown(..))), "{moved:?}");
        held(&mut t, Duration::from_millis(500));
        assert!(t.tick().is_empty(), "a drag in progress never opens the menu");
        assert!(matches!(lift(&mut t).as_slice(), [Event::MouseUp(..)]));
    }

    #[test]
    fn a_second_finger_or_a_scroll_stops_the_menu_from_coming_at_the_hold_time() {
        let mut t = gestures();
        land(&mut t, 8000, 8000);
        land_second(&mut t, 12000, 8000);
        held(&mut t, MENU_HOLD + Duration::from_millis(50));
        assert!(t.tick().is_empty());
        let mut t = gestures();
        land(&mut t, 2000, 2000);
        slide(&mut t, 2000, 12000);
        held(&mut t, MENU_HOLD + Duration::from_millis(50));
        assert!(t.tick().is_empty());
        let mut off = Touches::default();
        off.set_gestures(false);
        land(&mut off, 100, 100);
        held(&mut off, MENU_HOLD * 2);
        assert!(off.tick().is_empty(), "no gestures: a plain mouse");
    }

    #[test]
    fn a_hold_longer_than_the_drag_time_but_shorter_than_the_menu_time_still_clicks() {
        let mut t = gestures();
        land(&mut t, 16384, 16384);
        std::thread::sleep(LONG_PRESS + Duration::from_millis(40));
        assert_eq!(lift(&mut t).len(), 3);
    }

    #[test]
    fn a_hold_then_a_move_is_a_drag_not_a_menu() {
        let mut t = gestures();
        land(&mut t, 2000, 2000);
        std::thread::sleep(MENU_HOLD + Duration::from_millis(60));
        let moved = slide(&mut t, 12000, 2000);
        assert!(moved.iter().any(|e| matches!(e, Event::MouseDown(..))), "{moved:?}");
        let up = lift(&mut t);
        assert!(matches!(up.as_slice(), [Event::MouseUp(..)]), "{up:?}");
    }

    #[test]
    fn without_gestures_a_finger_is_a_mouse_as_before() {
        let mut t = Touches::default();
        t.set_gestures(false);
        let (landed, _) = land(&mut t, 16384, 16384);
        assert!(matches!(landed.as_slice(), [Event::MouseMove(..), Event::MouseDown(..)]), "{landed:?}");
        let moved = slide(&mut t, 16384, 26000);
        assert!(matches!(moved.as_slice(), [Event::MouseMove(..)]) && scrolled(&moved) == 0);
    }
    #[test]
    fn the_finger_is_told_to_the_tile_beside_the_mouse_events_a_drag_has_a_down_moves_and_an_up_and_a_tap_a_down_and_an_up() {
        let mut t = gestures();
        let (landed, _) = feed_all(&mut t, &[(EV_ABS, SLOT, 0), (EV_ABS, TID, 5), (EV_ABS, X, 16384), (EV_ABS, Y, 8000), (EV_SYN, 0, 0)]);
        assert!(matches!(landed.as_slice(), [Event::Touch(TouchPhase::Down, ..)]), "{landed:?}");
        let moved = feed_all(&mut t, &[(EV_ABS, Y, 8000 + 9830), (EV_SYN, 0, 0)]).0;
        assert!(moved.iter().any(|e| matches!(e, Event::Touch(TouchPhase::Move, ..))), "{moved:?}");
        assert!(moved.iter().any(|e| matches!(e, Event::ScrollPx(_))), "the scroll steps stay for the tiles that did not ask");
        let up = feed_all(&mut t, &[(EV_ABS, TID, -1), (EV_SYN, 0, 0)]).0;
        assert!(matches!(up.as_slice(), [Event::Touch(TouchPhase::Up, ..)]), "{up:?}");
        // a tap: the finger and, with it, the click as before
        feed_all(&mut t, &[(EV_ABS, SLOT, 0), (EV_ABS, TID, 6), (EV_ABS, X, 100), (EV_ABS, Y, 100), (EV_SYN, 0, 0)]);
        let up = feed_all(&mut t, &[(EV_ABS, TID, -1), (EV_SYN, 0, 0)]).0;
        assert!(matches!(up.as_slice(), [Event::Touch(TouchPhase::Up, ..), Event::MouseMove(..), Event::MouseDown(..), Event::MouseUp(..)]), "{up:?}");
    }

    #[test]
    fn a_held_drag_and_a_second_finger_cancel_the_finger_and_a_vanished_device_cancels_it_once() {
        let mut t = gestures();
        land(&mut t, 2000, 2000);
        held(&mut t, LONG_PRESS + Duration::from_millis(60));
        let moved = feed_all(&mut t, &[(EV_ABS, X, 12000), (EV_SYN, 0, 0)]).0;
        assert!(matches!(moved.first(), Some(Event::Touch(TouchPhase::Cancel, ..))), "the mouse drag takes the finger over: {moved:?}");
        assert!(!moved.iter().any(|e| matches!(e, Event::Touch(TouchPhase::Move, ..))));
        let up = feed_all(&mut t, &[(EV_ABS, TID, -1), (EV_SYN, 0, 0)]).0;
        assert!(!up.iter().any(|e| matches!(e, Event::Touch(..))), "{up:?}");
        let mut t = gestures();
        land(&mut t, 8000, 8000);
        let second = feed_all(&mut t, &[(EV_ABS, SLOT, 1), (EV_ABS, TID, 6), (EV_ABS, X, 9000), (EV_ABS, Y, 8000), (EV_SYN, 0, 0)]).0;
        assert!(second.iter().any(|e| matches!(e, Event::Touch(TouchPhase::Cancel, ..))), "{second:?}");
        let mut t = gestures();
        land(&mut t, 2000, 2000);
        slide(&mut t, 2000, 12000);
        let gone = t.gone(&dev().key);
        assert!(matches!(gone.as_slice(), [Event::Touch(TouchPhase::Cancel, ..)]), "{gone:?}");
    }

    #[test]
    fn without_gestures_no_finger_event_is_made() {
        let mut t = Touches::default();
        t.set_gestures(false);
        let (landed, _) = feed_all(&mut t, &[(EV_ABS, SLOT, 0), (EV_ABS, TID, 5), (EV_ABS, X, 16384), (EV_ABS, Y, 16384), (EV_SYN, 0, 0)]);
        assert!(!landed.iter().any(|e| matches!(e, Event::Touch(..))));
    }
}
