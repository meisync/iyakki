//! Shared scrolling helpers (F-SDK-870): where the wheel, a trackpad and a finger go when a pane shows more than one scrollable region, and how a
//! finger's drag becomes the wheel steps of a view that only knows the wheel.
//!
//! * [`ScrollRoute`]: the app records the rectangle of each scrollable region while it draws (`region`), and asks at event time which one the
//!   pointer is over (`wheel_target`, `gesture_target`). The pointer comes from the host's hover (`UiCx::hover`, kept for every pointer event) or from
//!   the `Pointer` events the app passes to `track`; an app with two regions says `UiApp::wants_hover` so the shell sends the moves. Without a
//!   pointer the route falls back to the first region, and to the last used region for the rest of a drag, so a fast drag that leaves the
//!   region does not jump to another list.
//! * [`DragWheel`]: a view that scrolls by the wheel (a chat transcript, a terminal, an editor, a list of files) gets a finger's drag as the
//!   same number of wheel steps, one step for every `step` logical units the finger moved, so a drag, the wheel and a trackpad end at the same place.
//!
//! `UiEvent::Wheel` carries whole steps: the shell turns the smooth pixel deltas of a trackpad into steps (`shell_scroll.rs` keeps the part of a step
//! left over), so a view must treat `Wheel(0)` as nothing and `Wheel(n)` as `n` steps, never as "one step in that direction".

use crate::event::{Gesture, Phase, UiEvent};
use crate::geom::Rect;

/// The most steps one wheel event is worth to a view that scrolls by lines (a fast fling stays bounded).
pub const WHEEL_CLAMP: i32 = 1000;

/// The lines a text view (a transcript, a terminal, an editor) moves for one wheel step.
pub const WHEEL_LINES: i64 = 3;

/// The wheel event's steps, clamped, so `n * lines` cannot overflow.
pub fn steps(n: i32) -> i64 {
    n.clamp(-WHEEL_CLAMP, WHEEL_CLAMP) as i64
}

/// The scrollable regions of the last frame and the pointer.
#[derive(Clone, Debug, Default)]
pub struct ScrollRoute {
    regions: Vec<(u8, Rect)>,
    pointer: Option<(f32, f32)>,
    /// The region a drag began in, kept until the drag ends.
    drag: Option<u8>,
    last: Option<u8>,
}

impl ScrollRoute {
    pub fn new() -> ScrollRoute {
        ScrollRoute::default()
    }

    /// Start a frame: forget the regions (draw them again).
    pub fn begin_frame(&mut self) {
        self.regions.clear();
    }

    /// A scrollable region of this frame: `id` is the app's own number for it. A region drawn later is on top of an earlier one.
    pub fn region(&mut self, id: u8, area: Rect) {
        self.regions.push((id, area));
    }

    /// Keep the pointer: call with every event (a pointer event moves it; the host's hover, when the app has it, is the other source).
    pub fn track(&mut self, ev: &UiEvent, hover: Option<(f32, f32)>) {
        match ev {
            UiEvent::Pointer(p) if p.phase != Phase::Cancel => self.pointer = Some((p.x, p.y)),
            _ => {
                if hover.is_some() {
                    self.pointer = hover;
                }
            }
        }
    }

    /// The region at a place (the one drawn last wins).
    pub fn at(&self, x: f32, y: f32) -> Option<u8> {
        self.regions.iter().rev().find(|(_, r)| r.contains(x, y)).map(|(id, _)| *id)
    }

    /// Where the wheel goes: the region under the pointer; with no pointer known (or over no region) the region used last, else the first.
    pub fn wheel_target(&mut self) -> Option<u8> {
        let hit = self.pointer.and_then(|(x, y)| self.at(x, y));
        let id = hit.or_else(|| self.last.filter(|l| self.regions.iter().any(|(i, _)| i == l))).or_else(|| self.regions.first().map(|(i, _)| *i));
        if hit.is_some() {
            self.last = hit;
        }
        id
    }

    /// Where a gesture goes: a drag goes to the region it began in until it ends; a long press or a tap goes to the region under its place.
    /// `None` for a gesture a scroll region does not use (a pinch, a swipe).
    pub fn gesture_target(&mut self, g: &Gesture) -> Option<u8> {
        match *g {
            Gesture::DragStart { x, y } => {
                self.drag = self.at(x, y);
                self.drag
            }
            Gesture::Drag { .. } => self.drag,
            Gesture::DragEnd { .. } => self.drag.take(),
            Gesture::LongPress { x, y } | Gesture::Tap { x, y } => self.at(x, y),
            _ => None,
        }
    }
}

/// A finger's drag as wheel steps.
#[derive(Clone, Copy, Debug, Default)]
pub struct DragWheel {
    area: Rect,
    step: f32,
    active: bool,
    sent: i32,
}

impl DragWheel {
    pub fn new() -> DragWheel {
        DragWheel::default()
    }

    /// Where the view was drawn and how far the finger moves for one wheel step (the height of a line or a row).
    pub fn frame(&mut self, area: Rect, step: f32) {
        self.area = area;
        self.step = step;
    }

    /// Whether a drag that began in the view is going on.
    pub fn active(&self) -> bool {
        self.active
    }

    /// A gesture: `None` when it is not this view's (a drag that began elsewhere, a tap, a pinch); `Some(n)` when it is, with the wheel steps to
    /// apply now (positive: towards older content, as `UiEvent::Wheel`). The content follows the finger: pulling up shows the later part.
    pub fn feed(&mut self, g: &Gesture) -> Option<i32> {
        match *g {
            Gesture::DragStart { x, y } => {
                self.active = self.area.contains(x, y) && self.step > 0.0;
                self.sent = 0;
                self.active.then_some(0)
            }
            Gesture::Drag { dy, .. } | Gesture::DragEnd { dy, .. } if self.active => {
                let total = (dy / self.step).round().clamp(-(WHEEL_CLAMP as f32), WHEEL_CLAMP as f32) as i32;
                let delta = total - self.sent;
                self.sent = total;
                if matches!(g, Gesture::DragEnd { .. }) {
                    self.active = false;
                }
                Some(delta)
            }
            _ => None,
        }
    }
}
