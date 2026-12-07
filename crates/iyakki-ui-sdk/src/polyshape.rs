//! `PolyShape`: drawing a zone or a mask as a free polygon, point by point (F-SDK-9301), the sibling of `DragShape` (which draws a rectangle).
//!
//! ```text
//! let mut d = PolyShape::new();                                       // in the app
//! event(Pointer):  match d.feed(&p, picture) { PolyEvent::Closed(points) => use(points), .. }   // the app says `wants_pointer`
//! view:            d.draw(c, th, picture, "Draw on the picture");     // the picture's own pixels are drawn first by the app
//! ```
//!
//! A tap on the picture adds a point; a tap on the first point (with three or more points) closes the shape and hands over its corners in shares of the
//! picture (0 to 1 each way), so the app can send them to the host in the picture's own units whatever size the picture is drawn at. A press on a
//! point already put down picks that corner up and the move carries it (held inside the picture); the lift lets it go. `undo` takes the last point
//! back, `cancel` throws the drawing away. The keyboard cannot place points: the app offers a button for undo and for closing beside the picture.
//! To remove: delete this file, its tests, the two lines in `lib.rs` and the entry in `dist/sdk/gen-widget-docs.py`.

use crate::canvas::{Canvas, Hit, Role};
use crate::event::{Phase, Pointer};
use crate::geom::Rect;
use crate::theme::Theme;

/// How near (in the app's units) a press must be to a point to take that point (to close on the first one, or to pick a corner up).
pub const GRAB: f32 = 14.0;

/// What a pointer event did to the drawing.
#[derive(Clone, Debug, PartialEq)]
pub enum PolyEvent {
    /// The event is not the widget's.
    None,
    /// A point was added.
    Added,
    /// A press took the corner with this index.
    Picked(usize),
    /// The corner with this index moved (or was let go at its new place).
    Moved(usize),
    /// The shape closed: its corners in shares of the picture, in the order they were put down.
    Closed(Vec<(f32, f32)>),
    /// A tap on the first point with fewer than three points: nothing closed.
    TooFew,
}

/// The polygon in hand, in shares of the picture, and the corner being carried (with where it came from, for a cancel).
#[derive(Clone, Debug, Default)]
pub struct PolyShape {
    pts: Vec<(f32, f32)>,
    carry: Option<(usize, (f32, f32))>,
    /// The press that may turn into a tap on the first point (a press near it that is lifted without a move closes).
    press_first: bool,
    moved: bool,
    /// A saved shape being edited (F-SDK-9301): the corners can be carried, none is added and the first does not close it.
    edit: bool,
}

impl PolyShape {
    pub fn new() -> PolyShape {
        PolyShape::default()
    }

    /// A saved polygon to edit: its corners (shares of the picture) can be carried, no point is added and a tap on the first corner does not close it. The app sends the
    /// corners to the host when a lift reports `Moved` (the shape is saved in its own place, never as a new one).
    pub fn editing(points: Vec<(f32, f32)>) -> PolyShape {
        PolyShape { pts: points, edit: true, ..PolyShape::default() }
    }

    pub fn is_editing(&self) -> bool {
        self.edit
    }

    /// The points put down so far, in shares of the picture.
    pub fn points(&self) -> &[(f32, f32)] {
        &self.pts
    }

    /// True once a point is down or a corner is carried.
    pub fn is_drawing(&self) -> bool {
        !self.pts.is_empty() || self.carry.is_some()
    }

    /// Take the last point back.
    pub fn undo(&mut self) {
        self.pts.pop();
    }

    /// Throw the drawing away (the page changed, Esc).
    pub fn cancel(&mut self) {
        if !self.edit {
            self.pts.clear();
        }
        self.carry = None;
        self.press_first = false;
    }

    fn near(&self, i: usize, at: (f32, f32), picture: Rect) -> bool {
        let (px, py) = (picture.x + self.pts[i].0 * picture.w, picture.y + self.pts[i].1 * picture.h);
        (px - at.0).abs() <= GRAB && (py - at.1).abs() <= GRAB
    }

    /// Feed one pointer event; `picture` is where the picture is drawn (the same rectangle given to [`PolyShape::draw`]).
    pub fn feed(&mut self, p: &Pointer, picture: Rect) -> PolyEvent {
        if p.id != 0 || picture.w <= 0.0 || picture.h <= 0.0 {
            return PolyEvent::None;
        }
        let held = (p.x.clamp(picture.x, picture.x + picture.w), p.y.clamp(picture.y, picture.y + picture.h));
        let share = ((held.0 - picture.x) / picture.w, (held.1 - picture.y) / picture.h);
        match p.phase {
            Phase::Down => {
                let inside = p.x >= picture.x && p.x <= picture.x + picture.w && p.y >= picture.y && p.y <= picture.y + picture.h;
                if !inside {
                    return PolyEvent::None;
                }
                self.moved = false;
                // a press near the first point is a possible close; near any other point it takes that corner
                if let Some(i) = (0..self.pts.len()).find(|&i| self.near(i, (p.x, p.y), picture)) {
                    self.press_first = i == 0 && !self.edit;
                    self.carry = Some((i, self.pts[i]));
                    return PolyEvent::Picked(i);
                }
                self.press_first = false;
                PolyEvent::None
            }
            Phase::Move => match self.carry {
                Some((i, _)) => {
                    // a move too small to be meant keeps a press on the first point a tap
                    if !(self.press_first && self.near(i, (p.x, p.y), picture)) {
                        self.pts[i] = share;
                        self.moved = true;
                    }
                    PolyEvent::Moved(i)
                }
                None => PolyEvent::None,
            },
            Phase::Up => {
                if let Some((i, _)) = self.carry.take() {
                    if self.moved {
                        self.pts[i] = share;
                        return PolyEvent::Moved(i);
                    }
                    if i == 0 && self.press_first {
                        if self.pts.len() >= 3 {
                            return PolyEvent::Closed(std::mem::take(&mut self.pts));
                        }
                        return PolyEvent::TooFew;
                    }
                    return PolyEvent::Picked(i);
                }
                let inside = p.x >= picture.x && p.x <= picture.x + picture.w && p.y >= picture.y && p.y <= picture.y + picture.h;
                if !inside || self.edit {
                    return PolyEvent::None;
                }
                self.pts.push(share);
                PolyEvent::Added
            }
            Phase::Cancel => {
                if let Some((i, was)) = self.carry.take() {
                    self.pts[i] = was;
                }
                PolyEvent::None
            }
            #[allow(unreachable_patterns)]
            _ => PolyEvent::None,
        }
    }

    /// Register the picture as one named region of the role `Image` (so the host sends the pointer over it, and the screen reader names it), then draw
    /// the lines between the points and a dot on each, the first one larger (the one to tap to close). The picture's pixels are the app's to draw first.
    pub fn draw(&self, c: &mut dyn Canvas, th: &Theme, picture: Rect, name: &str) {
        c.hit(picture, Hit::new(0, name, Role::Image));
        let at = |q: (f32, f32)| (picture.x + q.0 * picture.w, picture.y + q.1 * picture.h);
        for w in self.pts.windows(2) {
            let (a, b) = (at(w[0]), at(w[1]));
            c.line(a.0, a.1, b.0, b.1, 2.0, th.accent);
        }
        if self.edit && self.pts.len() >= 3 {
            let (a, b) = (at(self.pts[self.pts.len() - 1]), at(self.pts[0]));
            c.line(a.0, a.1, b.0, b.1, 2.0, th.accent);
        }
        for (i, q) in self.pts.iter().enumerate() {
            let (x, y) = at(*q);
            let r = if i == 0 { 6.0 } else { 4.0 };
            c.rrect(Rect::new(x - r, y - r, r * 2.0, r * 2.0), r, th.accent);
        }
    }
}
