//! `DragShape`: drawing a rectangle on a picture by dragging (F-SDK-7906), for a zone or a mask on a camera's picture, a crop, a region to read.
//!
//! ```text
//! let mut d = DragShape::new();                                      // in the app
//! event(Pointer):  match d.feed(&p, picture) { DragEvent::Done(shape) => use(shape.corners()), .. }   // the app says `wants_pointer`
//! view:            d.draw(c, th, picture, "Draw on the picture");     // the picture's own pixels are drawn first by the app
//! ```
//!
//! The widget keeps no picture and does nothing with the shape: it turns a press, the moves and the lift over the picture's rectangle into a
//! [`Shape`] in shares of the picture (0 to 1 each way, corners in order), so the app can send it to the host in the picture's own units whatever size
//! the picture is drawn at. The picture is one named region of the role `Image`, which is how a host sends the raw pointer to an app (see
//! `UiApp::wants_pointer`). A press outside the picture, a second button, a drag too small to be meant (under 2% of the picture each way) and a cancel
//! draw nothing; the pointer is held inside the picture while it moves, so a drag past the edge ends at the edge. The keyboard cannot draw: the
//! app offers the numbers (or a button per preset) beside it.

use crate::canvas::{Canvas, Hit, Role};
use crate::event::{Phase, Pointer};
use crate::geom::Rect;
use crate::theme::Theme;

/// The least a drag must cover, as a share of the picture each way, to count as a shape (a tap is not one).
pub const MIN_SHARE: f32 = 0.02;

/// A rectangle in shares of the picture: `x0 <= x1`, `y0 <= y1`, all 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Shape {
    /// The four corners, clockwise from the top left, in shares of the picture (a zone or a mask is a list of such points).
    pub fn corners(&self) -> [(f32, f32); 4] {
        [(self.x0, self.y0), (self.x1, self.y0), (self.x1, self.y1), (self.x0, self.y1)]
    }
}

/// What a pointer event did to the drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DragEvent {
    /// The event is not the widget's (outside the picture, another button, no drawing in hand).
    None,
    /// A drawing began.
    Started,
    /// The band moved.
    Moved,
    /// The person lifted: the shape drawn.
    Done(Shape),
    /// The person lifted after too small a drag: no shape.
    TooSmall,
    /// The system cancelled the touch: the drawing is thrown away.
    Cancelled,
}

/// The drawing in hand: where the press began and where the pointer is now (in the app's own units).
#[derive(Clone, Debug, Default)]
pub struct DragShape {
    from: Option<(f32, f32)>,
    to: (f32, f32),
}

impl DragShape {
    pub fn new() -> DragShape {
        DragShape::default()
    }

    /// True between the press and the lift.
    pub fn is_drawing(&self) -> bool {
        self.from.is_some()
    }

    /// Throw the drawing away (the page changed, Esc).
    pub fn cancel(&mut self) {
        self.from = None;
    }

    /// Feed one pointer event; `picture` is where the picture is drawn (the same rectangle given to [`DragShape::draw`]).
    pub fn feed(&mut self, p: &Pointer, picture: Rect) -> DragEvent {
        if p.id != 0 || picture.w <= 0.0 || picture.h <= 0.0 {
            return DragEvent::None;
        }
        let held = (p.x.clamp(picture.x, picture.x + picture.w), p.y.clamp(picture.y, picture.y + picture.h));
        match p.phase {
            Phase::Down => {
                let inside = p.x >= picture.x && p.x <= picture.x + picture.w && p.y >= picture.y && p.y <= picture.y + picture.h;
                if !inside {
                    return DragEvent::None;
                }
                self.from = Some(held);
                self.to = held;
                DragEvent::Started
            }
            Phase::Move if self.from.is_some() => {
                self.to = held;
                DragEvent::Moved
            }
            Phase::Up if self.from.is_some() => {
                let from = self.from.take().unwrap_or(held);
                let share = |v: f32, o: f32, len: f32| (v - o) / len;
                let (ax, bx) = (share(from.0, picture.x, picture.w), share(held.0, picture.x, picture.w));
                let (ay, by) = (share(from.1, picture.y, picture.h), share(held.1, picture.y, picture.h));
                let s = Shape { x0: ax.min(bx), y0: ay.min(by), x1: ax.max(bx), y1: ay.max(by) };
                if s.x1 - s.x0 < MIN_SHARE || s.y1 - s.y0 < MIN_SHARE {
                    DragEvent::TooSmall
                } else {
                    DragEvent::Done(s)
                }
            }
            Phase::Cancel if self.from.is_some() => {
                self.from = None;
                DragEvent::Cancelled
            }
            _ => DragEvent::None,
        }
    }

    /// The band being drawn, in the app's units (none when nothing is held).
    pub fn preview(&self, _picture: Rect) -> Option<Rect> {
        let f = self.from?;
        Some(Rect::new(f.0.min(self.to.0), f.1.min(self.to.1), (f.0 - self.to.0).abs(), (f.1 - self.to.1).abs()))
    }

    /// Register the picture as one named region of the role `Image` (so the host sends the pointer over it, and the screen reader names it) and draw
    /// the band over it in the accent colour. The picture's own pixels are the app's to draw before this call.
    pub fn draw(&self, c: &mut dyn Canvas, th: &Theme, picture: Rect, name: &str) {
        c.hit(picture, Hit::new(0, name, Role::Image));
        if let Some(b) = self.preview(picture) {
            c.outline(b, 0.0, 2.0, th.accent);
        }
    }
}
