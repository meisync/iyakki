//! `ScrollArea`: a window onto content taller than the pane. The app draws its content in its own coordinates (top left is 0, 0) inside a
//! closure; the area moves everything the closure draws and every hit region it registers by the scroll offset, cuts it to the window
//! (so a row half out of the window cannot be tapped outside it) and draws a scroll bar beside it. Used by every long page: the settings
//! pages, the chat transcript, a list of runs.
//!
//! ```text
//! draw:   area.draw(c, th, m, rect, &mut |c, view| { ...rows from view.top to view.top + view.h...; total height })
//! events: if area.event(&ev) { return Flow::Stay }          // wheel, keys Up/Down, thumb drag, touch drag, taps on the bar
//! focus:  area.ensure_visible(row_top, row_h)               // keep the focused row in view (follow focus)
//! ```
//!
//! The content height is what the closure returns; it is kept for the next frame (and `set_content_height` tells it sooner), so the first
//! frame of a long page is drawn full width and the next one makes room for the bar. The wheel moves one control height (the smallest
//! target) a notch. Everything is in logical units from the tokens: the bar is `min_target` wide to be pressed, its drawn part is a thin
//! strip in it. One hit region, `Scroll bar` (action `base`), carries the position as its value in words for a screen reader.

use iyakki_uikit::theme::Theme;

use crate::canvas::{Canvas, Hit, Image, Role, TextStyle};
use crate::event::{Gesture, Phase, Pointer, UiEvent, UiKey};
use crate::geom::{Color, Rect};
use crate::path::Seg;
use crate::size::Metrics;
use crate::tokens::{Radius, Space};

/// The name of the bar's hit region (what a screen reader and the host find it by).
pub const BAR_NAME: &str = "Scroll bar";

/// How many action numbers a scroll area uses (`base` only: the bar).
pub const ACTIONS: u32 = 1;
const A_BAR: u32 = 0;
/// A tap on the track pages by this share of the window (a little less than all, so the person keeps their place).
const PAGE_SHARE: f32 = 0.9;
const PERCENT: f32 = 100.0;

/// What the closure of [`ScrollArea::draw`] is told: the width the content may use, and the part of the content now in the window (so a long
/// list can draw only the rows that show).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub w: f32,
    /// The first content line in the window, in content coordinates.
    pub top: f32,
    /// The height of the window.
    pub h: f32,
}

/// A canvas that moves everything by (`dx`, `dy`): what the closure of a scroll area draws on. `size()` is the window's width and height.
pub struct OffsetCanvas<'a> {
    pub inner: &'a mut dyn Canvas,
    pub dx: f32,
    pub dy: f32,
    pub w: f32,
    pub h: f32,
}

impl OffsetCanvas<'_> {
    fn mv(&self, r: Rect) -> Rect {
        Rect::new(r.x + self.dx, r.y + self.dy, r.w, r.h)
    }
}

fn move_seg(g: &Seg, dx: f32, dy: f32) -> Seg {
    match *g {
        Seg::Move(a, b) => Seg::Move(a + dx, b + dy),
        Seg::Line(a, b) => Seg::Line(a + dx, b + dy),
        Seg::Quad(a, b, c, d) => Seg::Quad(a + dx, b + dy, c + dx, d + dy),
        Seg::Cubic(a, b, c, d, e, f) => Seg::Cubic(a + dx, b + dy, c + dx, d + dy, e + dx, f + dy),
        Seg::Close => Seg::Close,
    }
}

impl Canvas for OffsetCanvas<'_> {
    fn size(&self) -> (f32, f32) {
        (self.w, self.h)
    }
    fn rect(&mut self, r: Rect, c: Color) {
        let r = self.mv(r);
        self.inner.rect(r, c);
    }
    fn rrect(&mut self, r: Rect, radius: f32, c: Color) {
        let r = self.mv(r);
        self.inner.rrect(r, radius, c);
    }
    fn outline(&mut self, r: Rect, radius: f32, width: f32, c: Color) {
        let r = self.mv(r);
        self.inner.outline(r, radius, width, c);
    }
    fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, c: Color) {
        self.inner.line(x0 + self.dx, y0 + self.dy, x1 + self.dx, y1 + self.dy, width, c);
    }
    fn gradient(&mut self, r: Rect, top: Color, bottom: Color) {
        let r = self.mv(r);
        self.inner.gradient(r, top, bottom);
    }
    fn shadow(&mut self, r: Rect, radius: f32, spread: f32, c: Color) {
        let r = self.mv(r);
        self.inner.shadow(r, radius, spread, c);
    }
    fn text(&mut self, x: f32, y: f32, size: f32, c: Color, s: &str, style: TextStyle) -> f32 {
        self.inner.text(x + self.dx, y + self.dy, size, c, s, style)
    }
    fn measure(&mut self, size: f32, s: &str, style: TextStyle) -> f32 {
        self.inner.measure(size, s, style)
    }
    fn clipped(&mut self, r: Rect, f: &mut dyn FnMut(&mut dyn Canvas)) {
        let (dx, dy, w, h) = (self.dx, self.dy, self.w, self.h);
        let r = self.mv(r);
        self.inner.clipped(r, &mut |cc| f(&mut OffsetCanvas { inner: cc, dx, dy, w, h }));
    }
    fn image(&mut self, r: Rect, img: &Image) {
        let r = self.mv(r);
        self.inner.image(r, img);
    }
    fn set_type(&mut self, o: crate::typeface::TextOpts) {
        self.inner.set_type(o);
    }
    fn type_opts(&self) -> crate::typeface::TextOpts {
        self.inner.type_opts()
    }
    fn set_icon_weight(&mut self, weight: f32) {
        self.inner.set_icon_weight(weight);
    }
    fn icon_weight(&self) -> f32 {
        self.inner.icon_weight()
    }
    fn blur(&mut self, r: Rect, radius: f32) {
        let r = self.mv(r);
        self.inner.blur(r, radius);
    }
    fn note_revealed(&mut self, r: Rect, dots: usize, size: f32, style: TextStyle, c: Color) {
        let r = self.mv(r);
        self.inner.note_revealed(r, dots, size, style, c);
    }
    fn path(&mut self, fill: Option<Color>, stroke: Option<(Color, f32)>, segs: &[Seg]) {
        let moved: Vec<Seg> = segs.iter().map(|g| move_seg(g, self.dx, self.dy)).collect();
        self.inner.path(fill, stroke, &moved);
    }
    fn layer(&mut self, alpha: f32, f: &mut dyn FnMut(&mut dyn Canvas)) {
        let (dx, dy, w, h) = (self.dx, self.dy, self.w, self.h);
        self.inner.layer(alpha, &mut |cc| f(&mut OffsetCanvas { inner: cc, dx, dy, w, h }));
    }
    fn text_clusters(&mut self, x: f32, y: f32, size: f32, c: Color, s: &str, style: TextStyle, advances: &[f32]) -> f32 {
        self.inner.text_clusters(x + self.dx, y + self.dy, size, c, s, style, advances)
    }
    fn defer(&mut self, f: Box<dyn FnOnce(&mut dyn Canvas)>) {
        self.inner.defer(f);
    }
    fn finish_frame(&mut self) {
        self.inner.finish_frame();
    }
    fn hit(&mut self, r: Rect, hit: Hit) {
        let r = self.mv(r);
        self.inner.hit(r, hit);
    }
}

/// How a pointer is holding the bar.
#[derive(Clone, Copy, Debug)]
struct Grab {
    /// The distance from the top of the thumb to where it was taken.
    inside: f32,
}

pub struct ScrollArea {
    base: u32,
    offset: f32,
    content_h: f32,
    /// Where the window and the bar were drawn last (pane coordinates), for the pointer.
    area: Rect,
    bar: Option<Rect>,
    /// One notch of the wheel and one press of Up or Down: the smallest target of the last frame.
    line: f32,
    grab: Option<Grab>,
    /// The offset when a drag of the content began (None: no drag of the content).
    pull: Option<f32>,
    drag_content: bool,
}

impl ScrollArea {
    pub fn new(action_base: u32) -> ScrollArea {
        ScrollArea { base: action_base, offset: 0.0, content_h: 0.0, area: Rect::default(), bar: None, line: 1.0, grab: None, pull: None, drag_content: true }
    }

    /// A scroll area whose content a drag of the finger moves (the default; F-SDK-870: a long form's body moves under a finger).
    pub fn with_drag(mut self) -> ScrollArea {
        self.drag_content = true;
        self
    }

    /// Turn the drag of the content on or off in place (see [`ScrollArea::with_drag`]).
    pub fn set_drag(&mut self, on: bool) {
        self.drag_content = on;
    }

    /// A scroll area whose content a drag of the finger or the mouse does not move (the bar, the wheel and the keys still do): for
    /// content that uses drags itself.
    pub fn without_drag(mut self) -> ScrollArea {
        self.drag_content = false;
        self
    }

    /// The thumb inside the bar for the offset now: as long as the share of the content the window shows, never shorter than a target.
    fn thumb(&self, bar: Rect) -> Rect {
        let len = (bar.h * bar.h / self.content_h.max(f32::EPSILON)).max(self.line).min(bar.h);
        let room = (bar.h - len).max(0.0);
        let at = if self.max_offset() > 0.0 { self.offset / self.max_offset() } else { 0.0 };
        Rect::new(bar.x, bar.y + room * at, bar.w, len)
    }

    pub fn owns(&self, a: u32) -> bool {
        a >= self.base && a < self.base + ACTIONS
    }

    /// How far the content is moved up, in content units (0 = the top).
    pub fn offset(&self) -> f32 {
        self.offset
    }

    /// The furthest offset: the content below the window.
    pub fn max_offset(&self) -> f32 {
        (self.content_h - self.area.h).max(0.0)
    }

    pub fn content_height(&self) -> f32 {
        self.content_h
    }

    /// Whether there is more content than the window shows (the bar is drawn).
    pub fn overflows(&self) -> bool {
        self.content_h > self.area.h && self.area.h > 0.0
    }

    /// Tell the area the content height before it is drawn (a page that knows its length), so the first frame already has the bar.
    pub fn set_content_height(&mut self, h: f32) {
        self.content_h = h.max(0.0);
        self.clamp();
    }

    pub fn set_offset(&mut self, y: f32) {
        self.offset = y;
        self.clamp();
    }

    fn clamp(&mut self) {
        self.offset = if self.offset.is_finite() { self.offset.clamp(0.0, self.max_offset()) } else { 0.0 };
    }

    /// Move by `dy` content units (positive = towards the end). True when the offset changed.
    pub fn scroll_by(&mut self, dy: f32) -> bool {
        let before = self.offset;
        self.offset += dy;
        self.clamp();
        (self.offset - before).abs() > f32::EPSILON
    }

    pub fn to_top(&mut self) {
        self.offset = 0.0;
    }

    pub fn to_end(&mut self) {
        self.offset = self.max_offset();
    }

    /// Follow focus: scroll the least that shows the span (`top`, `h` in content coordinates). A span taller than the window shows its
    /// top. True when the offset changed.
    pub fn ensure_visible(&mut self, top: f32, h: f32) -> bool {
        let win = self.area.h;
        let target = if h >= win || top < self.offset {
            top
        } else if top + h > self.offset + win {
            top + h - win
        } else {
            return false;
        };
        let before = self.offset;
        self.offset = target;
        self.clamp();
        (self.offset - before).abs() > f32::EPSILON
    }

    /// The wheel: positive is towards older content, which is up (the same sign as `UiEvent::Wheel`). True when this area is long enough to scroll
    /// and the wheel moved it, so a parent can take a wheel the area could not use.
    pub fn wheel(&mut self, n: i32) -> bool {
        self.scroll_by(-(n as f32) * self.line)
    }

    /// Up and Down move one line; Page Up and Page Down a page (nine tenths of the window), Home and End go to the start and the end (the last
    /// four reach an app only when it says `wants_all_keys`). The area says it used the key only when it moved (at the end the key is the app's).
    pub fn key(&mut self, k: UiKey) -> bool {
        let page = self.area.h * PAGE_SHARE;
        match k {
            UiKey::Up => self.scroll_by(-self.line),
            UiKey::Down => self.scroll_by(self.line),
            UiKey::PageUp => self.scroll_by(-page),
            UiKey::PageDown => self.scroll_by(page),
            UiKey::Home => self.scroll_by(-self.offset),
            UiKey::End => self.scroll_by(self.max_offset()),
            _ => false,
        }
    }

    pub fn action(&mut self, a: u32) -> bool {
        // the press itself was handled as a pointer (a tap that follows only names the bar)
        self.owns(a) && a - self.base == A_BAR
    }

    /// The one entry for events: True when the area used the event.
    pub fn event(&mut self, ev: &UiEvent) -> bool {
        match ev {
            UiEvent::Wheel(n) => self.wheel(*n),
            UiEvent::Key(k) => self.key(*k),
            // Ctrl+Home and Ctrl+End are the start and the end of the whole content, as in every editor
            UiEvent::KeyMod(k @ (UiKey::Home | UiKey::End), m) if *m == crate::event::Mods::CTRL => self.key(*k),
            UiEvent::Action(a) => self.action(*a),
            UiEvent::Pointer(p) => self.pointer(p),
            UiEvent::Gesture(g) => self.gesture(g),
            _ => false,
        }
    }

    /// A pointer on the bar: the thumb is taken and dragged, the track pages towards the press.
    pub fn pointer(&mut self, p: &Pointer) -> bool {
        let Some(bar) = self.bar else {
            self.grab = None;
            return false;
        };
        match p.phase {
            Phase::Down if bar.contains(p.x, p.y) => {
                let thumb = self.thumb(bar);
                if thumb.contains(p.x, p.y) {
                    self.grab = Some(Grab { inside: p.y - thumb.y });
                } else {
                    let page = self.area.h * PAGE_SHARE;
                    self.scroll_by(if p.y < thumb.y { -page } else { page });
                }
                true
            }
            Phase::Move => match self.grab {
                Some(g) => {
                    let room = (bar.h - self.thumb(bar).h).max(f32::EPSILON);
                    let at = ((p.y - g.inside - bar.y) / room).clamp(0.0, 1.0);
                    self.offset = at * self.max_offset();
                    true
                }
                None => false,
            },
            Phase::Up | Phase::Cancel => self.grab.take().is_some(),
            _ => false,
        }
    }

    /// A drag of the content moves it with the finger (the content follows the finger: pulling up shows the later part).
    pub fn gesture(&mut self, g: &Gesture) -> bool {
        if !self.drag_content {
            return false;
        }
        match *g {
            Gesture::DragStart { x, y } => {
                let in_content = self.overflows() && self.area.contains(x, y) && !self.bar.is_some_and(|b| b.contains(x, y));
                self.pull = in_content.then_some(self.offset);
                self.pull.is_some()
            }
            Gesture::Drag { dy, .. } | Gesture::DragEnd { dy, .. } => match self.pull {
                Some(start) => {
                    self.offset = start - dy;
                    self.clamp();
                    if matches!(g, Gesture::DragEnd { .. }) {
                        self.pull = None;
                    }
                    true
                }
                None => false,
            },
            _ => false,
        }
    }

    /// Tell the area where its window will be drawn, before the draw (F-SDK-801, lane M1): a follow-focus asked for before the first draw knows the window's
    /// height. [`ScrollArea::draw`] does the same at its start. To remove: this function and its call in `modal_draw.rs`.
    pub(crate) fn place(&mut self, area: Rect) {
        self.area = area;
        self.clamp();
    }

    /// Draw the window at `area` with the content the closure draws. The closure draws in content coordinates (0, 0 is the top left of
    /// the content, `view.w` wide) and returns the content's height.
    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, f: &mut dyn FnMut(&mut dyn Canvas, View) -> f32) {
        self.area = area;
        self.line = m.min_target();
        self.clamp();
        let overflow = self.overflows();
        let bar_w = if overflow { m.min_target().min(area.w) } else { 0.0 };
        let window = Rect::new(area.x, area.y, (area.w - bar_w).max(0.0), area.h);
        let view = View { w: window.w, top: self.offset, h: area.h };
        let (dx, dy) = (area.x, area.y - self.offset);
        let mut height = self.content_h;
        c.clipped(window, &mut |cc| {
            let mut oc = OffsetCanvas { inner: cc, dx, dy, w: view.w, h: view.h };
            height = f(&mut oc, view);
        });
        self.content_h = height.max(0.0);
        self.clamp();
        self.draw_bar(c, th, m, area, bar_w);
    }

    fn draw_bar(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, bar_w: f32) {
        if !self.overflows() || bar_w <= 0.0 {
            self.bar = None;
            self.grab = None;
            return;
        }
        let bar = Rect::new(area.right() - bar_w, area.y, bar_w, area.h);
        let thumb = self.thumb(bar);
        // the drawn part is a thin strip in the middle of the target
        let strip = m.gap(Space::Sm).min(bar_w);
        let sx = bar.x + (bar_w - strip) / 2.0;
        let rad = m.radius(Radius::Sm).min(strip / 2.0);
        c.rrect(Rect::new(sx, bar.y, strip, bar.h), rad, th.well);
        c.rrect(Rect::new(sx, thumb.y, strip, thumb.h), rad, if self.grab.is_some() { th.accent } else { th.muted });
        let pct = if self.max_offset() > 0.0 { (self.offset / self.max_offset() * PERCENT).round() as u32 } else { 0 };
        c.hit(bar, Hit { action: self.base + A_BAR, name: BAR_NAME.into(), role: Role::Button, state: 0, value: format!("{pct} percent") });
        self.bar = Some(bar);
    }
}
