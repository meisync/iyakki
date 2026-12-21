//! An app drawn into a pane of another app, with its own input (F-IDE-25). Small and additive: the App trait is unchanged; the host app
//! (today the AI IDE's docked Preview) owns an [`Embedded`], draws it in a rectangle and gives it the events that belong to it.
//!
//! * **Drawing.** The child is drawn with the rectangle as its whole screen and clipped to it. Whatever hit regions it registers are taken
//!   off the host's list and registered again as `Event::AreaAt(BASE + n, 0, 0)` over the part that is inside the rectangle, so the host
//!   can tell a click on the child's control from a click on its own, and hands the child the event it registered ([`Embedded::handle`]).
//! * **Input.** Clicks and pointer moves inside the rectangle go to the child, and a press there gives it the keyboard. Keys go to the
//!   child only while it has the keyboard; Esc takes the keyboard back to the host without the child seeing it. Ticks always reach it. If the
//!   child asks to go back (`Flow::Back`) the host is told it closed.
//! * Two fingers (a pinch) over the child and a sideways step of a wheel are the child's too (the SDK Board's graph zooms and pans with them).
//! * The child's own jumps and requests (`take_request`, `take_jump`) are handed to the host to pass on to the shell.

use super::{App, AppCx, Flow};
use crate::gfx::Gfx;
use crate::ui::{Event, Hit, Key, TouchPhase, R};

/// The first `AreaAt` id used for the child's hit regions; the host's own ids stay below it.
pub const BASE: usize = 0x00E0_0000;
/// How many hit regions of the child are kept (the rest stay dead rather than grow the list for ever).
pub const MAX_HITS: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Out {
    /// Nothing for the host to do.
    Stay,
    /// The child went back (or asked to close): the host drops it.
    Closed,
    /// The child gave the keyboard back (Esc): the host takes it.
    GaveKeyboard,
}

pub struct Embedded {
    app: Box<dyn App>,
    rect: R,
    hits: Vec<Event>,
    /// The child has the keyboard.
    pub focused: bool,
    /// The first `AreaAt` id of this child's hit regions (`BASE` unless a host holds two children at once).
    base: usize,
    /// A pinch began over the child (KI-42401): its end is the child's too, wherever the fingers lifted.
    pinching: bool,
    /// A finger went down over the child (KI-41400): its moves and its lift are the child's too, wherever they are.
    touching: bool,
}

/// The part of `a` inside `b`, `None` when they do not overlap.
pub fn inside(a: R, b: R) -> Option<R> {
    let (x0, y0, x1, y1) = (a.x.max(b.x), a.y.max(b.y), (a.x + a.w).min(b.x + b.w), (a.y + a.h).min(b.y + b.h));
    (x1 > x0 && y1 > y0).then(|| R::new(x0, y0, x1 - x0, y1 - y0))
}

impl Embedded {
    pub fn new(app: Box<dyn App>) -> Embedded {
        Embedded { app, rect: R::new(0.0, 0.0, 0.0, 0.0), hits: Vec::new(), focused: true, base: BASE, pinching: false, touching: false }
    }

    /// A child whose hit ids start `step` places after `BASE` (a host that holds two children at once, so their ids never meet).
    pub fn new_at(app: Box<dyn App>, step: usize) -> Embedded {
        let mut e = Embedded::new(app);
        e.base = BASE + step * MAX_HITS;
        e
    }

    pub fn title(&self) -> &'static str {
        self.app.title()
    }

    /// The chat tools of the child (an SDK app that has its ports), with its app id; a host that carries it passes them on (KI-36201).
    pub fn app_tools(&self) -> Vec<(&'static str, iyakki_ui_sdk::assistant::ToolSpec)> {
        self.app.app_tools()
    }

    /// Run one of the child's tools by its own name.
    pub fn run_app_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        self.app.run_app_tool(tool, args_json)
    }

    pub fn rect(&self) -> R {
        self.rect
    }

    /// Draw the child in `area`.
    pub fn render(&mut self, g: &mut Gfx, area: R, s: f32, cx: &AppCx, tick: u64) {
        self.rect = area;
        let before = g.hits.len();
        let app = &mut self.app;
        g.clipped(area, |g| app.render(g, area, s, cx, tick));
        let mine: Vec<Hit> = g.hits.drain(before.min(g.hits.len())..).collect();
        self.hits.clear();
        for h in mine {
            let Some(r) = inside(h.rect, area) else { continue };
            if self.hits.len() >= MAX_HITS {
                break;
            }
            g.hits.push(Hit { rect: r, ev: Event::AreaAt(self.base + self.hits.len(), 0.0, 0.0), label: h.label, release: h.release, passive: false });
            self.hits.push(h.ev);
        }
    }

    /// KI-41400: the child handles the finger's own gestures (`App::wants_touch`).
    pub fn wants_touch(&self) -> bool {
        self.app.wants_touch()
    }

    /// KI-41400: the child takes the mouse's drag as a finger's (`App::wants_mouse_drag`).
    pub fn wants_mouse_drag(&self) -> bool {
        self.app.wants_mouse_drag()
    }

    /// Is this event one of the child's hit regions?
    pub fn owns(ev: &Event) -> bool {
        matches!(ev, Event::AreaAt(id, ..) if *id >= BASE)
    }

    fn forward(&mut self, ev: &Event, cx: &AppCx) -> Out {
        if matches!(self.app.handle(ev, cx), Flow::Back) { Out::Closed } else { Out::Stay }
    }

    /// Give the child an event of the host's, if it is the child's: its hit regions, the pointer inside the rectangle, keys while it has
    /// the keyboard, and ticks. Returns what the host has to do; `None` when the event is not the child's (the host handles it).
    pub fn handle(&mut self, ev: &Event, cx: &AppCx) -> Option<Out> {
        match ev {
            Event::AreaAt(id, ..) if (self.base..self.base + MAX_HITS).contains(id) => {
                self.focused = true;
                let inner = self.hits.get(*id - self.base).cloned()?;
                Some(self.forward(&inner, cx))
            }
            Event::Tick => Some(self.forward(ev, cx)),
            Event::MouseMove(x, y) | Event::MouseUp(x, y) | Event::MouseRight(x, y) if self.rect.contains(*x, *y) => Some(self.forward(ev, cx)),
            Event::MouseDown(x, y) if self.rect.contains(*x, *y) => {
                self.focused = true;
                Some(self.forward(ev, cx))
            }
            Event::Scroll(_) | Event::ScrollPx(_) | Event::ScrollX(_) if self.focused => Some(self.forward(ev, cx)),
            // KI-42401: two fingers over the child zoom it (the SDK Board's graph); the end of that pinch is its too
            Event::Pinch { x, y, .. } if self.pinching || self.rect.contains(*x, *y) => {
                self.pinching = true;
                Some(self.forward(ev, cx))
            }
            Event::PinchEnd { .. } if self.pinching => {
                self.pinching = false;
                Some(self.forward(ev, cx))
            }
            // KI-41400: a finger (or the mouse's drag told as one) that went down over the child drags in it: pan, move a box, join by the handle
            Event::Touch(phase, x, y) if self.touching || (*phase == TouchPhase::Down && self.rect.contains(*x, *y)) => {
                self.touching = matches!(phase, TouchPhase::Down | TouchPhase::Move);
                Some(self.forward(ev, cx))
            }
            Event::Key(Key::Esc) if self.focused => {
                self.focused = false;
                Some(Out::GaveKeyboard)
            }
            Event::Key(_) | Event::Paste(_) if self.focused => Some(self.forward(ev, cx)),
            _ => None,
        }
    }

    /// Give the child a message of the host's own (it is not one of the child's hit regions): taken as it is. F-IDE-96.
    pub fn send(&mut self, ev: &Event, cx: &AppCx) -> Out {
        self.forward(ev, cx)
    }

    /// What the child wants opened next (a request or a jump), for the host to pass on.
    pub fn take_request(&mut self) -> Option<(String, String)> {
        self.app.take_request().or_else(|| self.app.take_jump())
    }

    pub fn wants_redraw(&mut self) -> bool {
        self.app.wants_redraw()
    }
}

#[cfg(test)]
impl Embedded {
    /// Tests: say where the child was last drawn, without drawing it.
    pub fn set_rect_for_test(&mut self, r: R) {
        self.rect = r;
    }
}

#[cfg(test)]
#[path = "embed_tests.rs"]
pub(crate) mod tests;
