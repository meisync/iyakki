//! Touchpads: multi-touch positions in, pointer movement, clicks and scrolling out.
//!
//! A touchpad (the Apple SPI one of a 2016-2017 MacBook, I2C and USB pads of other laptops) does not move a pointer by itself: it
//! reports where each finger is (`ABS_MT_POSITION_X/Y` per slot, `ABS_MT_TRACKING_ID`, the contact size `ABS_MT_TOUCH_MAJOR`)
//! and the physical click as `BTN_LEFT`. This module turns that into what a person expects:
//!
//! * one finger moves the pointer, with a little acceleration (slow = precise, fast = far);
//! * a short single-finger tap is a left click (when tap-to-click is on), a short two-finger tap a right click;
//! * two fingers moving up or down scroll (natural direction optional);
//! * the physical click is a left click, with two fingers down a right click;
//! * contacts larger than half of the pad's contact-size range are a palm and ignored;
//! * the first 40 ms of a touch do nothing (a finger settling, a brush of the pad), and a touch that ends within them is no tap.
//!
//! While two or more fingers are on the pad the pointer keeps still, until every finger is up and a short quiet period is over.
//!
//! Three fingers moving drag (the left button is held while they move) when the choice is on. Not done: tap-and-drag, other three-finger gestures, edge scrolling. The code is a pure state machine fed with raw events and a clock
//! in milliseconds, so the tests below replay synthetic sequences. Real values (contact size of a finger on the 14,1 pad, how
//! fast the feel is) need the hardware; the constants are at the top.

use crate::input::{Raw, EV_ABS, EV_KEY, EV_SYN};

/// A touch shorter than this is ignored; pointer movement starts after it.
pub const MIN_TOUCH_MS: u64 = 40;
/// A tap is a touch no longer than this.
pub const TAP_MAX_MS: u64 = 220;
/// A touch that wandered farther than this (fraction of the pad's width) is not a tap.
pub const TAP_SLOP: f32 = 0.03;
/// Two-finger travel (fraction of the pad's width) per wheel notch.
pub const SCROLL_STEP: f32 = 0.05;
/// Two-finger travel (a share of the pad's width) before scrolling starts: two resting fingers wobble a little.
pub const SCROLL_SLOP: f32 = 0.004;
/// A two-finger gesture is a SIDEWAYS scroll only when its travel is this many times farther sideways than up or down when it is decided
/// (so a slightly diagonal vertical scroll stays vertical); anything else is a vertical scroll. Decided once per gesture.
pub const SCROLL_SIDEWAYS_DOMINANCE: f32 = 1.5;
/// A multi-finger swipe must travel this share of the pad's width sideways...
pub const SWIPE_DIST: f32 = 0.18;
/// ...and at least this many times farther sideways than up or down (a vertical-dominant movement is a scroll, never a swipe).
pub const SWIPE_DOMINANCE: f32 = 2.0;
/// Up-or-down travel (share of the width) beyond which a movement that is more vertical than sideways is a scroll for good.
pub const SWIPE_VERTICAL_DEAD: f32 = 0.03;
/// Total up-or-down travel (share of the width) of the touch after which it is a scroll for good. Less than this (fingers settling
/// as they land, the arc of a hand) only restarts the count: the sweep that follows still turns the page (KI-4071).
pub const SWIPE_SCROLL_DEAD: f32 = 0.10;

/// After the last finger of a gesture with two or more fingers lifts, the pointer stays still this long (a lingering finger, a new touch
/// right after a sweep): the click target after a sweep is where the pointer was.
pub const POINTER_QUIET_MS: u64 = 200;

/// Contact size above this share of the axis maximum is a palm.
pub const PALM_SHARE: f32 = 0.5;
/// Pointer travel for a slow swipe across the whole pad, as a share of the screen width (acceleration comes on top).
pub const BASE_GAIN: f32 = 0.7;

/// Bottom-right corner of the pad (share of width from the left, of height from the top) where a physical click is a right click.
pub const CORNER_X: f32 = 0.75;
pub const CORNER_Y: f32 = 0.7;

const ABS_MT_SLOT: u16 = 0x2f;
const ABS_MT_TOUCH_MAJOR: u16 = 0x30;
const ABS_MT_POSITION_X: u16 = 0x35;
const ABS_MT_POSITION_Y: u16 = 0x36;
const ABS_MT_TRACKING_ID: u16 = 0x39;
const BTN_LEFT: u16 = 0x110;
const SYN_REPORT: u16 = 0;
const SLOTS: usize = 16;

/// The pad's axis ranges, read from the device when it is opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PadRange {
    pub x_min: i32,
    pub x_max: i32,
    pub y_min: i32,
    pub y_max: i32,
    /// Maximum of `ABS_MT_TOUCH_MAJOR` (0 = the pad has none: no palm detection).
    pub major_max: i32,
}

impl PadRange {
    fn width(&self) -> f32 {
        (self.x_max - self.x_min).max(1) as f32
    }
}

/// The user's choices (Settings -> Keyboard). The scrolling direction and speed are the scroll engine's (`scrolleng.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PadConfig {
    pub tap_to_click: bool,
    /// Pointer speed in percent (Settings -> Keyboard), a multiplier on the pad's own gain; 100 is as before.
    pub speed_pct: u32,
    /// Three fingers moving hold the left button down and drag (off unless chosen).
    pub three_finger_drag: bool,
    /// Fingers (2 or 3) whose sideways swipe moves between the groups of Home; 0 = off. Three fingers do not swipe while
    /// three-finger drag is on (the caller sends 0 then).
    pub swipe_fingers: u8,
}

impl Default for PadConfig {
    fn default() -> PadConfig {
        PadConfig { tap_to_click: true, speed_pct: 100, three_finger_drag: false, swipe_fingers: 0 }
    }
}

/// What the pad wants done.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PadOut {
    /// Pointer movement in pixels.
    Move(i32, i32),
    LeftDown,
    LeftUp,
    RightClick,
    /// Two-finger travel since the last frame, as a share of the pad's width, positive = fingers moved down the pad (the scroll
    /// engine turns it into pixels, with the direction and speed chosen).
    Scroll(f32),
    /// Two-finger travel SIDEWAYS since the last frame, as a share of the pad's width, positive = the fingers moved right. The same engine as
    /// [`PadOut::Scroll`] (direction, speed, momentum); the axis of a gesture is decided once (see `scroll_axis`).
    ScrollX(f32),
    /// The scrolling fingers lifted (or only one is left): momentum may start.
    ScrollEnd,
    /// A new touch begins after one that scrolled SIDEWAYS: whatever that touch did (a group of Home it turned, the momentum it left)
    /// is over. Fingers that lifted and landed again are a new gesture however soon they follow (KI-4810). Sent with the first frame
    /// of the new touch.
    ScrollStart,
    /// The two-finger scroll stopped because more fingers landed: it ends without momentum (the hand is doing something else).
    ScrollCancel,
    /// A sideways swipe of the configured number of fingers; `back` = the fingers moved right (the previous page, as a page is pulled).
    Swipe { back: bool },
    /// Two fingers pinch: the distance between them is `d`, it was `d0` when they landed (shares of the pad's width). The input state turns it
    /// into the scale and the zoom keys of `crate::pinch`. F-KBD-24.
    Pinch { d0: f32, d: f32 },
    /// The pinch is over (a finger lifted, a third landed): told once.
    PinchEnd,
}

#[derive(Clone, Copy)]
struct Slot {
    id: i32,
    x: i32,
    y: i32,
    major: i32,
    /// Where this contact was last frame / when it landed (same tracking id only).
    prev: Option<(i32, i32)>,
    start: Option<(i32, i32)>,
}

const EMPTY: Slot = Slot { id: -1, x: 0, y: 0, major: 0, prev: None, start: None };

/// What the pad's state machine is doing, for the sweep trace (`iyakki dev pad trace`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadMode {
    Idle,
    /// The first [`MIN_TOUCH_MS`] of a touch.
    Settling,
    /// One finger moves the pointer.
    Pointer,
    /// One finger is down but the pointer keeps still (after two or more fingers).
    Frozen,
    Scrolling,
    /// The chosen number of fingers is down and their sideways travel is counted.
    Swiping,
    /// The chosen number of fingers is down but the touch was ruled a scroll (it went up or down).
    Dead,
    Dragging,
    /// Fingers are down that do nothing (another count than the sweep's, a resting pair).
    Resting,
}

impl PadMode {
    pub fn word(self) -> &'static str {
        match self {
            PadMode::Idle => "idle",
            PadMode::Settling => "settling",
            PadMode::Pointer => "pointer",
            PadMode::Frozen => "frozen",
            PadMode::Scrolling => "scrolling",
            PadMode::Swiping => "swiping",
            PadMode::Dead => "dead",
            PadMode::Dragging => "dragging",
            PadMode::Resting => "resting",
        }
    }
}

/// One decision about a sweep, for the trace: counts, shares and words only, never where a finger is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PadNote {
    /// The most fingers counted in the touch so far.
    pub fingers: u8,
    /// The direction of the travel (`None`: none to speak of).
    pub right: Option<bool>,
    /// Sideways travel in percent of the pad's width.
    pub travel_pct: u32,
    /// The states the touch went through, oldest first.
    pub states: Vec<&'static str>,
    /// `None`: a sweep was sent (the shell decides what it does); `Some(reason)`: no sweep, and why.
    pub ignored: Option<String>,
}

/// How many states of one touch the trace keeps.
const TRACE_STATES: usize = 10;

/// What the trace remembers of the touch in progress.
#[derive(Default)]
struct TouchTrace {
    states: Vec<PadMode>,
    /// Summed mean travel of all fingers while two or more were down (share of the width), and the farthest it got sideways and up or down.
    sum: (f32, f32),
    peak: (f32, f32),
    peak_right: bool,
    /// Frames with exactly the chosen number of fingers, and the farthest their own count got sideways.
    want_frames: u32,
    want_peak: f32,
    /// A sweep was sent in this touch.
    sent: bool,
    /// Travel the same way as the page already turned, since the last note about it.
    same: f32,
    /// The most contacts left out as a palm (for their size) in one frame.
    palms: usize,
}

pub struct Touchpad {
    slots: [Slot; SLOTS],
    cur: usize,
    /// Gesture in progress: when the first finger landed.
    down_ms: Option<u64>,
    max_fingers: usize,
    moved: bool,
    clicked: bool,
    /// The physical click was a right click (its release is swallowed).
    click_right: bool,
    button_down: bool,
    last_ms: u64,
    rem: (f32, f32),
    /// Two fingers have been scrolling (so a lift ends the scroll).
    scrolling: bool,
    /// Two-finger travel not yet sent while it is still under [`SCROLL_SLOP`] (a resting pair of fingers wobbles), and its total.
    scroll_pend: (f32, f32),
    scroll_travel: (f32, f32),
    /// The axis of the two-finger gesture, decided once when it has travelled [`SCROLL_SLOP`] and kept to its end: `Some(true)` sideways,
    /// `Some(false)` up and down, `None` not decided yet (nothing is sent meanwhile). F-KBD-9985.
    scroll_axis: Option<bool>,
    /// Two fingers pinch: how far apart they landed (share of the width), and whether the gesture was ruled a pinch (it then never scrolls).
    pinch_d0: Option<f32>,
    pinching: bool,
    /// Three fingers are dragging (the left button is held down).
    dragging: bool,
    /// The sideways swipe in progress: summed travel of the fingers' mean (share of the width), the finger count it counts for,
    /// whether it was sent already and whether it was ruled out (vertical, or the finger count changed).
    swipe: (f32, f32),
    swipe_n: usize,
    swiped: bool,
    /// The direction of the last page turned in this touch (`true`: fingers moved right).
    swipe_back: bool,
    swipe_dead: bool,
    /// Up-or-down travel counted and dropped so far in this touch (see [`SWIPE_SCROLL_DEAD`]).
    swipe_vert: f32,
    /// Two or more fingers have been on the pad in this touch: the pointer is frozen until every finger is up (a finger left behind
    /// by an uneven lift must not drag it), and for [`POINTER_QUIET_MS`] after that (`still_until`, on the same clock).
    frozen: bool,
    still_until: u64,
    /// A touch scrolled sideways: the next touch is announced with [`PadOut::ScrollStart`].
    side_scrolled: bool,
    /// The sweep trace: the touch in progress and the decisions not yet taken by [`Touchpad::take_notes`].
    tr: TouchTrace,
    notes: Vec<PadNote>,
}

impl Default for Touchpad {
    fn default() -> Self {
        Touchpad::new()
    }
}

impl Touchpad {
    pub fn new() -> Touchpad {
        Touchpad { slots: [EMPTY; SLOTS], cur: 0, down_ms: None, max_fingers: 0, moved: false, clicked: false, click_right: false, button_down: false, last_ms: 0, rem: (0.0, 0.0), scrolling: false, scroll_pend: (0.0, 0.0), scroll_travel: (0.0, 0.0), scroll_axis: None, pinch_d0: None, pinching: false, dragging: false, swipe: (0.0, 0.0), swipe_n: 0, swiped: false, swipe_back: false, swipe_dead: false, swipe_vert: 0.0, frozen: false, still_until: 0, side_scrolled: false, tr: TouchTrace::default(), notes: Vec::new() }
    }

    /// One raw event at `now_ms` (any monotonic clock). `screen_w` is the width of the screen in pixels. Output comes at `SYN_REPORT`
    /// (the end of a frame) and for the button.
    pub fn feed(&mut self, r: Raw, now_ms: u64, range: &PadRange, cfg: &PadConfig, screen_w: i32) -> Vec<PadOut> {
        let mut out = Vec::new();
        match (r.typ, r.code) {
            (EV_ABS, ABS_MT_SLOT) => self.cur = (r.value.max(0) as usize).min(SLOTS - 1),
            (EV_ABS, ABS_MT_TRACKING_ID) => {
                let s = &mut self.slots[self.cur];
                if r.value < 0 {
                    *s = EMPTY;
                } else if s.id != r.value {
                    *s = Slot { id: r.value, ..EMPTY }; // a new contact (the kernel repeats an id only when it changes)
                }
            }
            (EV_ABS, ABS_MT_POSITION_X) => self.slots[self.cur].x = r.value,
            (EV_ABS, ABS_MT_POSITION_Y) => self.slots[self.cur].y = r.value,
            (EV_ABS, ABS_MT_TOUCH_MAJOR) => self.slots[self.cur].major = r.value,
            (EV_KEY, BTN_LEFT) => self.button(r.value, range, &mut out),
            (EV_SYN, SYN_REPORT) => self.frame(now_ms, range, cfg, screen_w, &mut out),
            _ => {}
        }
        out
    }

    fn active(&self, range: &PadRange) -> Vec<usize> {
        let palm = (range.major_max as f32 * PALM_SHARE) as i32;
        (0..SLOTS).filter(|&i| self.slots[i].id >= 0 && !(range.major_max > 0 && self.slots[i].major > palm)).collect()
    }

    fn button(&mut self, value: i32, range: &PadRange, out: &mut Vec<PadOut>) {
        // a pad whose click is a button under the surface: the physical press is a click whatever the fingers do
        if value == 1 {
            let fingers = self.slots.iter().filter(|s| s.id >= 0).count();
            self.clicked = true;
            self.button_down = true;
            // a clickpad (the whole surface is the button): one finger resting in the bottom-right corner clicks "right"
            let corner = self.slots.iter().filter(|s| s.id >= 0).any(|s| {
                (s.x - range.x_min) as f32 > CORNER_X * range.width() && (s.y - range.y_min) as f32 > CORNER_Y * (range.y_max - range.y_min).max(1) as f32
            });
            if fingers >= 2 || (fingers == 1 && corner) {
                self.click_right = true;
                out.push(PadOut::RightClick);
            } else {
                self.click_right = false;
                out.push(PadOut::LeftDown);
            }
        } else if value == 0 && self.button_down {
            self.button_down = false;
            if !self.click_right {
                out.push(PadOut::LeftUp);
            }
            self.click_right = false;
        }
    }

    /// The decisions about sweeps made since the last call (see [`PadNote`]).
    pub fn take_notes(&mut self) -> Vec<PadNote> {
        std::mem::take(&mut self.notes)
    }

    fn frame(&mut self, now: u64, range: &PadRange, cfg: &PadConfig, screen_w: i32, out: &mut Vec<PadOut>) {
        let n = self.active(range).len();
        self.tr.palms = self.tr.palms.max(self.slots.iter().filter(|s| s.id >= 0).count().saturating_sub(n));
        if n == 0 && self.down_ms.is_some() {
            self.trace_end(now, cfg); // before the touch is forgotten
        }
        self.frame_step(now, range, cfg, screen_w, out);
        self.trace_mode(now, n, cfg);
    }

    fn frame_step(&mut self, now: u64, range: &PadRange, cfg: &PadConfig, screen_w: i32, out: &mut Vec<PadOut>) {
        let act = self.active(range);
        // the drag ends when fewer or more than three fingers are down, or the choice is turned off
        if self.dragging && (act.len() != 3 || !cfg.three_finger_drag) {
            self.dragging = false;
            out.push(PadOut::LeftUp);
        }
        let dt_ms = now.saturating_sub(self.last_ms).clamp(1, 200);
        self.last_ms = now;
        if act.is_empty() {
            if let Some(t0) = self.down_ms.take() {
                let dur = now.saturating_sub(t0);
                if cfg.tap_to_click && !self.clicked && !self.moved && (MIN_TOUCH_MS..=TAP_MAX_MS).contains(&dur) {
                    match self.max_fingers {
                        1 => out.extend([PadOut::LeftDown, PadOut::LeftUp]),
                        2 => out.push(PadOut::RightClick),
                        _ => {}
                    }
                }
            }
            if std::mem::take(&mut self.frozen) {
                self.still_until = now + POINTER_QUIET_MS;
            }
            self.pinch_d0 = None;
            if std::mem::take(&mut self.pinching) {
                out.push(PadOut::PinchEnd);
            }
            self.max_fingers = 0;
            self.moved = false;
            self.clicked = false;
            self.rem = (0.0, 0.0);
            (self.scroll_pend, self.scroll_travel, self.scroll_axis) = ((0.0, 0.0), (0.0, 0.0), None);
            self.swipe = (0.0, 0.0);
            (self.swipe_n, self.swiped, self.swipe_dead, self.swipe_vert) = (0, false, false, 0.0);
            if std::mem::take(&mut self.scrolling) {
                out.push(PadOut::ScrollEnd);
            }
            for s in self.slots.iter_mut() {
                s.prev = None;
                s.start = None;
            }
            return;
        }
        if self.down_ms.is_none() && std::mem::take(&mut self.side_scrolled) {
            out.push(PadOut::ScrollStart); // a new touch: not the gesture that scrolled sideways before
        }
        let t0 = *self.down_ms.get_or_insert(now);
        self.max_fingers = self.max_fingers.max(act.len());
        if act.len() >= 2 {
            self.frozen = true; // decided by the contact count before any motion of this frame is applied
        }
        if act.len() != 2 {
            self.pinch_d0 = None;
            if std::mem::take(&mut self.pinching) {
                out.push(PadOut::PinchEnd);
            }
            (self.scroll_pend, self.scroll_travel, self.scroll_axis) = ((0.0, 0.0), (0.0, 0.0), None);
            if std::mem::take(&mut self.scrolling) {
                // a third finger landing is not a fling: the scroll ends without momentum
                out.push(if act.len() > 2 { PadOut::ScrollCancel } else { PadOut::ScrollEnd });
            }
        }
        let w = range.width();
        // movement of each active contact since the last frame; a contact seen for the first time has none
        let mut deltas = Vec::new();
        for &i in &act {
            let s = &mut self.slots[i];
            let pos = (s.x, s.y);
            let start = *s.start.get_or_insert(pos);
            let travel = (((pos.0 - start.0) as f32).hypot((pos.1 - start.1) as f32)) / w;
            if travel > TAP_SLOP {
                self.moved = true;
            }
            if let Some(p) = s.prev {
                deltas.push(((pos.0 - p.0) as f32, (pos.1 - p.1) as f32));
            }
            s.prev = Some(pos);
        }
        if now.saturating_sub(t0) < MIN_TOUCH_MS || deltas.len() != act.len() {
            return; // settling, or a finger just landed or lifted (its first frame has no delta)
        }
        if act.len() >= 2 {
            let k = deltas.len() as f32 * w;
            self.tr.sum.0 += deltas.iter().map(|d| d.0).sum::<f32>() / k;
            self.tr.sum.1 += deltas.iter().map(|d| d.1).sum::<f32>() / k;
            if self.tr.sum.0.abs() > self.tr.peak.0 {
                (self.tr.peak.0, self.tr.peak_right) = (self.tr.sum.0.abs(), self.tr.sum.0 > 0.0);
            }
            self.tr.peak.1 = self.tr.peak.1.max(self.tr.sum.1.abs());
        }
        self.swipe_step(&act, &deltas, w, cfg, out);
        match act.len() {
            1 if self.frozen || now < self.still_until => self.rem = (0.0, 0.0), // after a multi-finger gesture: the pointer keeps still
            1 => {
                let (dx, dy) = (deltas[0].0 / w, deltas[0].1 / w);
                let speed = dx.hypot(dy) / (dt_ms as f32 / 1000.0); // pad widths per second
                let gain = BASE_GAIN + speed.min(2.0) * 0.9;
                let k = gain * screen_w.max(1) as f32 * (cfg.speed_pct.clamp(25, 300) as f32 / 100.0);
                self.rem.0 += dx * k;
                self.rem.1 += dy * k;
                let (px, py) = (self.rem.0.trunc(), self.rem.1.trunc());
                self.rem.0 -= px;
                self.rem.1 -= py;
                if px != 0.0 || py != 0.0 {
                    out.push(PadOut::Move(px as i32, py as i32));
                }
            }
            // the two fingers left when a sweep of three (or more) lifts unevenly are the end of that sweep, not a scroll: they would
            // turn a second page on Home and leave momentum behind (KI-4810)
            2 if self.swiped && cfg.swipe_fingers as usize != 2 => {}
            2 if self.pinch_step(&act, &deltas, w, out) => {}
            2 => {
                let (dx, dy) = ((deltas[0].0 + deltas[1].0) / 2.0 / w, (deltas[0].1 + deltas[1].1) / 2.0 / w);
                self.scroll_pend.0 += dx;
                self.scroll_pend.1 += dy;
                self.scroll_travel.0 += dx;
                self.scroll_travel.1 += dy;
                // decide the axis once: sideways only when clearly more sideways than vertical (a vertical scroll must not wobble sideways)
                if self.scroll_axis.is_none() && self.scroll_travel.0.abs() + self.scroll_travel.1.abs() >= SCROLL_SLOP {
                    self.scroll_axis = Some(self.scroll_travel.0.abs() >= SCROLL_SIDEWAYS_DOMINANCE * self.scroll_travel.1.abs());
                }
                match self.scroll_axis {
                    Some(true) => {
                        self.scrolling = true;
                        self.side_scrolled = true;
                        out.push(PadOut::ScrollX(std::mem::take(&mut self.scroll_pend.0)));
                        self.scroll_pend.1 = 0.0;
                    }
                    Some(false) => {
                        self.scrolling = true;
                        out.push(PadOut::Scroll(std::mem::take(&mut self.scroll_pend.1)));
                        self.scroll_pend.0 = 0.0;
                    }
                    None => {}
                }
            }
            3 if cfg.three_finger_drag => {
                if !self.dragging && !self.button_down {
                    self.dragging = true;
                    out.push(PadOut::LeftDown);
                }
                let (dx, dy) = ((deltas[0].0 + deltas[1].0 + deltas[2].0) / 3.0 / w, (deltas[0].1 + deltas[1].1 + deltas[2].1) / 3.0 / w);
                let speed = dx.hypot(dy) / (dt_ms as f32 / 1000.0);
                let k = (BASE_GAIN + speed.min(2.0) * 0.9) * screen_w.max(1) as f32 * (cfg.speed_pct.clamp(25, 300) as f32 / 100.0);
                self.rem.0 += dx * k;
                self.rem.1 += dy * k;
                let (px, py) = (self.rem.0.trunc(), self.rem.1.trunc());
                self.rem.0 -= px;
                self.rem.1 -= py;
                if px != 0.0 || py != 0.0 {
                    out.push(PadOut::Move(px as i32, py as i32));
                }
            }
            _ => {}
        }
    }
}

/// Two fingers must have moved this far apart or together (share of the pad's width) before the gesture can be a pinch...
pub const PINCH_MIN: f32 = 0.006;
/// ...and at least this many times farther than their middle has travelled (two fingers that scroll keep their distance).
pub const PINCH_DOMINANCE: f32 = 1.2;

impl Touchpad {
    /// Two fingers: is this a pinch? Decided before the scroll's axis (a pinch of one finger moving more than the other has a middle that
    /// travels too); once the scroll has its axis the touch is a scroll for good, and once a pinch it never scrolls. True: this frame was a pinch's.
    fn pinch_step(&mut self, act: &[usize], deltas: &[(f32, f32)], w: f32, out: &mut Vec<PadOut>) -> bool {
        let (a, b) = (self.slots[act[0]], self.slots[act[1]]);
        let d = ((a.x - b.x) as f32).hypot((a.y - b.y) as f32) / w;
        let d0 = *self.pinch_d0.get_or_insert(d);
        if !self.pinching {
            if self.scroll_axis.is_some() {
                return false;
            }
            let (mx, my) = ((deltas[0].0 + deltas[1].0) / 2.0 / w, (deltas[0].1 + deltas[1].1) / 2.0 / w);
            let t = (self.scroll_travel.0 + mx).hypot(self.scroll_travel.1 + my);
            let s = (d - d0).abs();
            if s < PINCH_MIN || s < PINCH_DOMINANCE * t {
                return false;
            }
            self.pinching = true;
            (self.scroll_pend, self.scroll_travel) = ((0.0, 0.0), (0.0, 0.0));
        }
        out.push(PadOut::Pinch { d0, d });
        true
    }

    /// The sideways swipe: with exactly the chosen number of fingers down, their mean movement is summed; far enough sideways and
    /// clearly more sideways than vertical sends one [`PadOut::Swipe`]. A movement that turns out vertical, a different number of
    /// fingers, or a swipe already sent rules the rest of the touch out (so a long scroll with a sideways wobble never swipes, and
    /// one swipe is one page; fingers that go back by the swipe distance without lifting turn the page the other way).
    fn swipe_step(&mut self, act: &[usize], deltas: &[(f32, f32)], w: f32, cfg: &PadConfig, out: &mut Vec<PadOut>) {
        let want = cfg.swipe_fingers as usize;
        if want == 0 || act.len() != deltas.len() {
            return;
        }
        if act.len() != want {
            // Fingers still landing, one lifted, or more than the swipe (another gesture, or a flickering extra contact of a clickpad):
            // nothing is measured meanwhile and the count starts again when the right number is down. It is never ruled out for the rest
            // of the touch (that left a sweep dead until every finger lifted: KI-4071).
            self.swipe_n = 0;
            return;
        }
        if self.swipe_n != want {
            self.swipe_n = want;
            self.swipe = (0.0, 0.0);
        }
        let (mut dx, mut dy) = (0.0, 0.0);
        for d in deltas {
            dx += d.0;
            dy += d.1;
        }
        self.swipe.0 += dx / deltas.len() as f32 / w;
        self.swipe.1 += dy / deltas.len() as f32 / w;
        self.tr.want_frames += 1;
        self.tr.want_peak = self.tr.want_peak.max(self.swipe.0.abs());
        if self.swiped && !self.swipe_dead {
            // A page was turned already in this touch: the fingers may go back and forth without lifting. Travel the same way as the
            // last page only re-bases the count; travel back by the swipe distance turns the page the other way (owner 2026-12-06).
            let sign = if self.swipe_back { 1.0 } else { -1.0 };
            let (sx, sy) = (self.swipe.0.abs(), self.swipe.1.abs());
            if self.swipe.0 * sign >= 0.0 || (sy > SWIPE_VERTICAL_DEAD && sy >= sx) {
                if self.swipe.0 * sign > 0.0 {
                    // more travel the way the page already went, with the fingers never all lifted: said once per sweep distance
                    self.tr.same += sx;
                    if self.tr.same >= SWIPE_DIST {
                        let pct = (std::mem::take(&mut self.tr.same) * 100.0).round() as u32;
                        self.note(want, Some(self.swipe_back), pct, Some("the fingers have not all lifted since this touch turned the page the same way (travel the same way counts again after a lift; travel back turns the page back)".into()));
                    }
                }
                self.swipe = (0.0, 0.0);
            } else if sx >= SWIPE_DIST && sx >= SWIPE_DOMINANCE * sy {
                self.swipe_back = !self.swipe_back;
                self.swipe = (0.0, 0.0);
                self.tr.same = 0.0;
                self.note(want, Some(self.swipe_back), (sx * 100.0).round() as u32, None);
                out.push(PadOut::Swipe { back: self.swipe_back });
            }
            return;
        }
        let (sx, sy) = (self.swipe.0.abs(), self.swipe.1.abs());
        if sy > SWIPE_VERTICAL_DEAD && sy >= sx {
            // a vertical movement: a little (a settling drift) restarts the count, a lot is a scroll for good
            self.swipe_vert += sy;
            if self.swipe_vert >= SWIPE_SCROLL_DEAD {
                self.swipe_dead = true;
            } else {
                self.swipe = (0.0, 0.0);
            }
        }
        if !self.swipe_dead && !self.swiped && sx >= SWIPE_DIST && sx >= SWIPE_DOMINANCE * sy {
            self.swiped = true;
            self.swipe_back = self.swipe.0 > 0.0;
            self.swipe = (0.0, 0.0);
            self.note(want, Some(self.swipe_back), (sx * 100.0).round() as u32, None);
            out.push(PadOut::Swipe { back: self.swipe_back });
        }
    }
}

// ---- the sweep trace (`iyakki dev pad trace`): what the pad decided and why, in counts and shares, never positions
impl Touchpad {
    /// Keep a decision: the fingers counted, the direction, the travel, the states so far and (for no sweep) the reason.
    fn note(&mut self, fingers: usize, right: Option<bool>, travel_pct: u32, ignored: Option<String>) {
        if ignored.is_none() {
            self.tr.sent = true;
        }
        let mut states: Vec<&'static str> = self.tr.states.iter().map(|m| m.word()).collect();
        if ignored.is_none() && states.last() != Some(&PadMode::Swiping.word()) {
            states.push(PadMode::Swiping.word());
        }
        self.notes.push(PadNote { fingers: fingers.min(255) as u8, right, travel_pct, states, ignored });
        if self.notes.len() > 16 {
            self.notes.remove(0); // nobody takes them (a caller without a trace): bounded all the same
        }
    }

    /// The state of the touch after a frame with `n` fingers, added to the touch's states when it changed.
    fn trace_mode(&mut self, now: u64, n: usize, cfg: &PadConfig) {
        let want = cfg.swipe_fingers as usize;
        let mode = if n == 0 {
            PadMode::Idle
        } else if self.down_ms.is_some_and(|t| now.saturating_sub(t) < MIN_TOUCH_MS) {
            PadMode::Settling
        } else if self.dragging {
            PadMode::Dragging
        } else if want != 0 && n == want {
            if self.swipe_dead { PadMode::Dead } else { PadMode::Swiping }
        } else if self.scrolling {
            PadMode::Scrolling
        } else if n == 1 {
            if self.frozen || now < self.still_until { PadMode::Frozen } else { PadMode::Pointer }
        } else {
            PadMode::Resting
        };
        if n == 0 {
            self.tr = TouchTrace::default();
            return;
        }
        if self.tr.states.is_empty() {
            self.tr.states.push(PadMode::Idle);
        }
        if self.tr.states.last() != Some(&mode) {
            if self.tr.states.len() >= TRACE_STATES {
                self.tr.states.pop();
            }
            self.tr.states.push(mode);
        }
    }

    /// Every finger is up: a touch of two or more fingers that sent no sweep says why (only when it could have been meant as one: three
    /// or more fingers, or a clearly sideways travel of two; an everyday two-finger scroll is not written down).
    fn trace_end(&mut self, now: u64, cfg: &PadConfig) {
        let want = cfg.swipe_fingers as usize;
        let (px, py) = self.tr.peak;
        if self.tr.sent || self.max_fingers < 2 || !(self.max_fingers >= 3 || (px >= 0.05 && px >= py)) {
            return;
        }
        let pct = |v: f32| (v * 100.0).round() as u32;
        let held = self.down_ms.map_or(0, |t| now.saturating_sub(t));
        let why = if want == 0 {
            "sweeping between groups is off for the pad (Settings, Keyboard: the Home swipe is off, or three fingers drag)".to_string()
        } else if held < MIN_TOUCH_MS {
            format!("the touch lasted {held} ms, under the {MIN_TOUCH_MS} ms a touch needs to count")
        } else if self.tr.want_frames == 0 {
            let two = if self.max_fingers == 2 { " (two fingers scroll; over Home a sideways scroll turns the group)" } else { "" };
            let palm = if self.tr.palms > 0 { format!("; {} more contact(s) were left out as a palm for their size", self.tr.palms) } else { String::new() };
            format!("the pad counted {} finger(s) at most, never the {want} a sweep is set to{two}{palm}", self.max_fingers)
        } else if self.swipe_dead {
            format!("it went up or down ({}% of the pad), so the touch was taken as a scroll", pct(py.max(self.swipe_vert)))
        } else if self.tr.want_peak < SWIPE_DIST {
            format!("too short: {}% of the pad with {want} fingers counted, a sweep needs {}%", pct(self.tr.want_peak), pct(SWIPE_DIST))
        } else {
            format!("not sideways enough: {}% sideways against {}% up or down", pct(px), pct(py))
        };
        let right = (px >= 0.01).then_some(self.tr.peak_right);
        let mut states: Vec<&'static str> = self.tr.states.iter().map(|m| m.word()).collect();
        states.push(PadMode::Idle.word());
        self.notes.push(PadNote { fingers: self.max_fingers.min(255) as u8, right, travel_pct: pct(px), states, ignored: Some(why) });
        if self.notes.len() > 16 {
            self.notes.remove(0);
        }
    }
}

/// Kernel capability words as `/proc/bus/input/devices` prints them (`B: KEY=e520 10000 0 0 0 0`): 64-bit hex words, the highest
/// first, separated by spaces. Returns the bit set as little-endian bytes like `EVIOCGBIT` does.
pub fn bits_from_proc(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for w in text.split_whitespace().rev() {
        let v = u64::from_str_radix(w, 16).unwrap_or(0);
        out.extend(v.to_le_bytes());
    }
    out
}

fn bit(bits: &[u8], n: u16) -> bool {
    bits.get(n as usize / 8).is_some_and(|b| b & (1 << (n % 8)) != 0)
}

/// How a device with these capabilities is used: a multi-touch touchpad (finger tools, multi-touch position, not a touch screen
/// (`INPUT_PROP_DIRECT`, property bit 1), not a keyboard) gets the gesture code; anything else keeps its old handling.
pub fn is_touchpad(key_bits: &[u8], prop_bits: &[u8], abs_bits: &[u8]) -> bool {
    let finger = bit(key_bits, 0x145);
    let keyboard = bit(key_bits, 30) && bit(key_bits, 28);
    let direct = bit(prop_bits, 1);
    finger && !direct && !keyboard && bit(abs_bits, ABS_MT_POSITION_X) && bit(abs_bits, ABS_MT_POSITION_Y)
}

#[cfg(test)]
#[path = "touchpad_tests.rs"]
mod tests;
