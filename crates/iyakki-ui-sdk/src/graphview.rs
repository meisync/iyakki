//! `GraphView`: boxes and arrows in a pane that the person can look around in (F-SDK-3000). The widget behind the FLOWS editor's graph and a run's
//! graph; any app may use it for a map of things that point to each other.
//!
//! * The boxes and arrows are [`crate::graph::Graph`] data; the camera is where the pane looks and how far in. A box is a hit region named
//!   `Step TITLE` (a tap chooses it), an arrow has a small hit region of its own at its middle named `Arrow FROM to TO`.
//! * Moving around: arrow keys walk from box to box (Tab and Shift-Tab in the list's order), `+`, `-` and `0` zoom in, out and fit, the wheel
//!   zooms, a drag on empty ground pans, a drag that starts on a box moves it, two fingers pinch. Nothing needs a pointer: every one of these
//!   is also a method an app puts on a button ([`GraphView::zoom_in`], [`GraphView::zoom_out`], [`GraphView::fit`], [`GraphView::pan_by`]).
//! * Joining: [`GraphView::start_connect`] arms the view; the next box chosen is the other end and the view says `Connect { from, to }` (the app
//!   decides, the view only checks that the two are different boxes that are not joined already).
//! * A minimap in a corner shows where the pane looks when the graph does not fit; a tap on it moves the camera there.
//! * Boxes whose tone is `Err` or `Accent` are drawn in the theme's colours; an arrow that is `live` is dashed and the dashes move with
//!   [`GraphView::tick`] unless the Look asks for no motion.
//!
//! Every colour is the theme's and every size comes from the metrics; the view keeps no clock of its own and reads no file.

use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
use crate::cards::{tone_color, Tone};
use crate::event::{Gesture, UiKey};
use crate::geom::{Color, Rect};
use crate::graph::{Camera, GEdge, GNode, Graph, MAX_EDGES, MAX_NODES, NODE_H, NODE_W, ZOOM_STEP};
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::{Line, Radius, Space};

/// The text size at which a graph unit is one pixel at zoom 1.
const BASE_TEXT: f32 = 14.0;
/// The numbers of the actions: one for each box, one for each arrow, one for the minimap and (F-SDK-3020) one for the join handle (only the chosen box has one).
/// Apps that put their own ids after a graph's range (the run graph at 4000, the waterfall at 4700) rely on this staying under 700.
pub const ACTIONS: u32 = (MAX_NODES + MAX_EDGES + 2) as u32;
/// How far an arrow key pans, in text sizes.
const PAN_EM: f32 = 1.0;
/// The minimap's size in text sizes.
const MAP_W_EM: f32 = 8.0;
const MAP_H_EM: f32 = 5.0;
/// The picture of an arrow's head is this many gaps long.
const HEAD_GAPS: f32 = 1.0;
/// The share of a pane a box may be before the map is left out (a pane smaller than this many minimaps shows none).
const MAP_ROOM: f32 = 3.0;
/// The words under a box are left out when the box is shorter than this many text sizes.
const SUB_ROOM_EM: f32 = 0.3;
/// A dash of a live arrow and the time one step of its movement takes, in milliseconds.
const DASH_MS: u64 = 60;

/// What the view tells the app after an input.
#[derive(Clone, Debug, PartialEq)]
pub enum GraphEvent {
    None,
    /// A box was chosen.
    Select(String),
    /// An arrow was chosen (its index in `graph.edges`).
    SelectEdge(usize),
    /// The view was armed with `start_connect` and a second box was chosen.
    Connect { from: String, to: String },
    /// A box was dropped after a drag, at these graph units.
    Moved { id: String, x: f32, y: f32 },
    /// The input was refused (join a box with itself, with a box it points to already).
    Refused(String),
}

enum Drag {
    Node { id: String, x0: f32, y0: f32 },
    Pan { cx0: f32, cy0: f32 },
    /// F-SDK-3020: a line from the handle of box `from` (where the finger went down) that follows the finger.
    Link { from: String, sx: f32, sy: f32, x: f32, y: f32 },
}

pub struct GraphView {
    base: u32,
    pub graph: Graph,
    cam: Camera,
    selected: Option<String>,
    selected_edge: Option<usize>,
    link_from: Option<String>,
    fit_due: bool,
    now_ms: u64,
    area: Rect,
    px: f32,
    rects: Vec<(String, Rect)>,
    drag: Option<Drag>,
    pinch_from: Option<f32>,
    moves_wanted: bool,
    /// F-SDK-3020: whether the chosen box shows a handle to join by dragging (off by default: other users of the graph keep their pictures).
    joins_wanted: bool,
    /// F-SDK-3020: the handle drawn last, with the box it belongs to.
    handle: Option<(String, Rect)>,
    /// The minimap of the last draw: its rectangle, the graph point at its corner and pixels per graph unit.
    map: Option<(Rect, f32, f32, f32)>,
}

fn faded(mut c: Color, a: u8) -> Color {
    c[3] = a;
    c
}

fn overlap(a: Rect, b: Rect) -> Option<Rect> {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    let (r, bt) = (a.right().min(b.right()), a.bottom().min(b.bottom()));
    (r > x && bt > y).then(|| Rect::new(x, y, r - x, bt - y))
}

impl GraphView {
    pub fn new(base: u32) -> GraphView {
        GraphView { base, graph: Graph::default(), cam: Camera::default(), selected: None, selected_edge: None, link_from: None, fit_due: true, now_ms: 0, area: Rect::new(0.0, 0.0, 0.0, 0.0), px: 1.0, rects: Vec::new(), drag: None, pinch_from: None, moves_wanted: true, joins_wanted: false, handle: None, map: None }
    }

    pub fn owns(&self, a: u32) -> bool {
        a >= self.base && a < self.base + ACTIONS
    }

    /// Take a new picture; boxes keep their choice when they are still there. The camera fits the graph the first time it has boxes.
    pub fn set(&mut self, nodes: Vec<GNode>, edges: Vec<GEdge>) -> Result<(), String> {
        let first = self.graph.nodes.is_empty();
        self.graph.set(nodes, edges)?;
        if first && !self.graph.nodes.is_empty() {
            self.fit_due = true;
        }
        if self.selected.as_deref().is_some_and(|s| self.graph.node(s).is_none()) {
            self.selected = None;
        }
        if self.selected_edge.is_some_and(|i| i >= self.graph.edges.len()) {
            self.selected_edge = None;
        }
        if self.link_from.as_deref().is_some_and(|s| self.graph.node(s).is_none()) {
            self.link_from = None;
        }
        Ok(())
    }

    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }
    pub fn selected_edge(&self) -> Option<usize> {
        self.selected_edge
    }
    pub fn select(&mut self, id: Option<&str>) {
        self.selected = id.filter(|i| self.graph.node(i).is_some()).map(str::to_string);
        if self.selected.is_some() {
            self.selected_edge = None;
        }
    }
    pub fn select_edge(&mut self, i: Option<usize>) {
        self.selected_edge = i.filter(|n| *n < self.graph.edges.len());
        if self.selected_edge.is_some() {
            self.selected = None;
        }
    }
    pub fn camera(&self) -> Camera {
        self.cam
    }
    pub fn connecting(&self) -> Option<&str> {
        self.link_from.as_deref()
    }
    /// Arm the view: the next box chosen is the other end of an arrow from `from`.
    pub fn start_connect(&mut self, from: &str) {
        self.link_from = self.graph.node(from).map(|n| n.id.clone());
    }
    pub fn cancel_connect(&mut self) {
        self.link_from = None;
    }
    pub fn zoom_in(&mut self) {
        self.cam = self.cam.zoomed(ZOOM_STEP);
    }
    pub fn zoom_out(&mut self) {
        self.cam = self.cam.zoomed(1.0 / ZOOM_STEP);
    }
    /// Show the whole graph at the next draw.
    pub fn fit(&mut self) {
        self.fit_due = true;
    }
    /// Move the camera by pixels of the pane (positive: the picture moves left and up, as when the person walks right and down).
    pub fn pan_by(&mut self, dx: f32, dy: f32) {
        let s = (self.cam.zoom * self.px).max(f32::EPSILON);
        self.cam.cx += dx / s;
        self.cam.cy += dy / s;
    }
    /// The clock, in milliseconds, for the dashes of a live arrow.
    pub fn tick(&mut self, now_ms: u64) {
        self.now_ms = now_ms;
    }
    /// Turn off moving boxes by a drag (a run's graph is a picture of what happened, not a thing to rearrange).
    /// F-SDK-3020 (2026-12-02): show a handle on the chosen box that can be dragged onto another box to join them (a line follows the finger, the join is told as
    /// `Connect` on the drop). A tap on the handle arms Connect, like the app's Connect button. To remove: delete this method, `joins_wanted`, `handle`, `Drag::Link`
    /// and the code marked F-SDK-3020.
    pub fn joinable(&mut self, on: bool) {
        self.joins_wanted = on;
        if !on {
            self.handle = None;
        }
    }
    pub fn movable(&mut self, on: bool) {
        self.moves_wanted = on;
    }
    /// Where a box is drawn now (pixels), from the last draw; none when it is off the pane or nothing was drawn.
    pub fn rect_of(&self, id: &str) -> Option<Rect> {
        self.rects.iter().find(|r| r.0 == id).map(|r| r.1)
    }

    fn scale(&self) -> f32 {
        (self.cam.zoom * self.px).max(f32::EPSILON)
    }
    fn to_screen(&self, x: f32, y: f32) -> (f32, f32) {
        let s = self.scale();
        (self.area.x + self.area.w / 2.0 + (x - self.cam.cx) * s, self.area.y + self.area.h / 2.0 + (y - self.cam.cy) * s)
    }
    fn box_rect(&self, n: &GNode) -> Rect {
        let (x, y) = self.to_screen(n.x, n.y);
        let s = self.scale();
        Rect::new(x, y, NODE_W * s, NODE_H * s)
    }
    fn node_at(&self, x: f32, y: f32) -> Option<String> {
        self.rects.iter().rev().find(|r| r.1.contains(x, y)).map(|r| r.0.clone())
    }

    fn choose(&mut self, id: &str) -> GraphEvent {
        if let Some(from) = self.link_from.take() {
            return match self.graph.check_edge(&from, id) {
                Ok(()) => {
                    self.selected = Some(id.to_string());
                    GraphEvent::Connect { from, to: id.to_string() }
                }
                Err(e) => GraphEvent::Refused(e),
            };
        }
        self.selected = Some(id.to_string());
        self.selected_edge = None;
        GraphEvent::Select(id.to_string())
    }

    pub fn action(&mut self, a: u32) -> GraphEvent {
        if !self.owns(a) {
            return GraphEvent::None;
        }
        let i = (a - self.base) as usize;
        if i < MAX_NODES {
            return match self.graph.nodes.get(i).map(|n| n.id.clone()) {
                Some(id) => self.choose(&id),
                None => GraphEvent::None,
            };
        }
        let j = i - MAX_NODES;
        if j < MAX_EDGES {
            if j < self.graph.edges.len() {
                self.selected_edge = Some(j);
                self.selected = None;
                return GraphEvent::SelectEdge(j);
            }
            return GraphEvent::None;
        }
        // F-SDK-3020: a handle (after the minimap's number): a tap arms Connect from its box
        if j > MAX_EDGES {
            if let Some((id, _)) = self.handle.clone() {
                self.start_connect(&id);
            }
            return GraphEvent::None;
        }
        // the minimap by action (no point is known): show the whole graph; a tap with a point is `gesture`
        self.fit();
        GraphEvent::None
    }

    /// Move the camera so that this graph point is in the middle of the pane.
    pub fn look_at(&mut self, x: f32, y: f32) {
        self.cam.cx = x;
        self.cam.cy = y;
    }

    pub fn key(&mut self, k: UiKey) -> GraphEvent {
        let step = self.px * PAN_EM * BASE_TEXT;
        match k {
            UiKey::Char('+') | UiKey::Char('=') => self.zoom_in(),
            UiKey::Char('-') => self.zoom_out(),
            UiKey::Char('0') => self.fit(),
            UiKey::Tab => {
                let next = self.graph.next_after(self.selected.as_deref(), false).map(str::to_string);
                if let Some(n) = next {
                    return self.choose(&n);
                }
            }
            UiKey::Up | UiKey::Down | UiKey::Left | UiKey::Right => {
                let (dx, dy) = match k {
                    UiKey::Up => (0.0, -1.0),
                    UiKey::Down => (0.0, 1.0),
                    UiKey::Left => (-1.0, 0.0),
                    _ => (1.0, 0.0),
                };
                match self.selected.clone() {
                    Some(id) => {
                        if let Some(n) = self.graph.neighbour(&id, dx, dy).map(str::to_string) {
                            return self.choose(&n);
                        }
                    }
                    None => {
                        let first = self.graph.next_after(None, false).map(str::to_string);
                        if let Some(n) = first {
                            return self.choose(&n);
                        }
                    }
                }
            }
            UiKey::PageUp => self.pan_by(0.0, -step),
            UiKey::PageDown => self.pan_by(0.0, step),
            UiKey::Esc if self.link_from.is_some() => self.link_from = None,
            _ => {}
        }
        GraphEvent::None
    }

    /// The wheel zooms (positive steps are towards older content, as everywhere: out).
    pub fn wheel(&mut self, n: i32) {
        if n > 0 {
            self.zoom_out();
        } else if n < 0 {
            self.zoom_in();
        }
    }

    pub fn gesture(&mut self, g: Gesture) -> GraphEvent {
        match g {
            Gesture::DragStart { x, y } => {
                // F-SDK-3020: a drag that starts on the handle joins instead of moving the box or the picture
                if let Some((id, _)) = self.handle.clone().filter(|h| self.joins_wanted && h.1.contains(x, y)) {
                    self.drag = Some(Drag::Link { from: id, sx: x, sy: y, x, y });
                    return GraphEvent::None;
                }
                self.drag = match self.node_at(x, y) {
                    Some(id) if self.moves_wanted => self.graph.node(&id).map(|n| Drag::Node { id: id.clone(), x0: n.x, y0: n.y }),
                    Some(_) => None,
                    None => Some(Drag::Pan { cx0: self.cam.cx, cy0: self.cam.cy }),
                };
            }
            Gesture::Drag { dx, dy } => {
                let s = self.scale();
                match &self.drag {
                    Some(Drag::Node { id, x0, y0 }) => {
                        let (id, nx, ny) = (id.clone(), x0 + dx / s, y0 + dy / s);
                        if let Some(n) = self.graph.nodes.iter_mut().find(|n| n.id == id) {
                            n.x = nx;
                            n.y = ny;
                        }
                    }
                    Some(Drag::Pan { cx0, cy0 }) => {
                        self.cam.cx = cx0 - dx / s;
                        self.cam.cy = cy0 - dy / s;
                    }
                    Some(Drag::Link { from, sx, sy, .. }) => self.drag = Some(Drag::Link { from: from.clone(), sx: *sx, sy: *sy, x: sx + dx, y: sy + dy }),
                    None => {}
                }
            }
            Gesture::DragEnd { dx, dy } => {
                match self.drag.take() {
                    Some(Drag::Node { id, .. }) => {
                        if let Some(n) = self.graph.node(&id) {
                            return GraphEvent::Moved { id, x: n.x, y: n.y };
                        }
                    }
                    // F-SDK-3020: the drop: the box under the finger is joined (or the join is refused in words); ground under it joins nothing
                    Some(Drag::Link { from, sx, sy, .. }) => {
                        return match self.node_at(sx + dx, sy + dy) {
                            Some(to) => match self.graph.check_edge(&from, &to) {
                                Ok(()) => {
                                    self.selected = Some(to.clone());
                                    GraphEvent::Connect { from, to }
                                }
                                Err(e) => GraphEvent::Refused(e),
                            },
                            None => GraphEvent::None,
                        };
                    }
                    _ => {}
                }
                self.drag = None;
            }
            Gesture::Tap { x, y } => {
                if let Some((r, lx, ly, k)) = self.map.filter(|m| m.0.contains(x, y)) {
                    self.look_at(lx + (x - r.x) / k, ly + (y - r.y) / k);
                    return GraphEvent::None;
                }
                // a tap on a box or an arrow reaches the app as the action of its hit region, so only the minimap is read here
            }
            Gesture::Pinch { scale, .. } => {
                let from = *self.pinch_from.get_or_insert(self.cam.zoom);
                if scale.is_finite() && scale > 0.0 {
                    self.cam.zoom = (from * scale).clamp(crate::graph::ZOOM_MIN, crate::graph::ZOOM_MAX);
                }
            }
            Gesture::PinchEnd { .. } => self.pinch_from = None,
            _ => {}
        }
        GraphEvent::None
    }

    fn box_colors(&self, th: &Theme, n: &GNode, selected: bool) -> (Color, Color) {
        let edge = match n.tone {
            Tone::Neutral => th.border,
            t => tone_color(th, t),
        };
        (if selected { th.card_sel } else { th.card }, edge)
    }

    /// Draw the graph in `area`: arrows under boxes, the minimap in a corner. Hit regions are issued for every box and arrow that shows.
    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        self.area = area;
        self.px = m.size(TypeRole::Body) / BASE_TEXT;
        if self.fit_due && area.w > 0.0 && area.h > 0.0 {
            self.cam = self.graph.fit_camera(area.w, area.h, self.px);
            self.fit_due = false;
        }
        let mut new_rects: Vec<(String, Rect)> = Vec::new();
        let mut new_map = None;
        c.rrect(area, m.radius(Radius::Md), th.well);
        let s = self.scale();
        let rects: Vec<(String, Rect)> = self.graph.nodes.iter().map(|n| (n.id.clone(), self.box_rect(n))).collect();
        let at = |id: &str| rects.iter().find(|r| r.0 == id).map(|r| r.1);
        let thin = m.line(Line::Normal);
        let thick = m.line(Line::Thick);
        let head = m.gap(Space::Md) * HEAD_GAPS * self.cam.zoom.max(0.6);
        let animates = m.tokens.animates();
        let phase = if animates { (self.now_ms / DASH_MS) as f32 } else { 0.0 };
        let dash = m.em(0.5).max(1.0);
        let me = &*self;
        c.clipped(area, &mut |c: &mut dyn Canvas| {
            for (i, e) in me.graph.edges.iter().enumerate() {
                let (Some(a), Some(b)) = (at(&e.from), at(&e.to)) else { continue };
                let (x0, y0, x1, y1) = (a.x + a.w / 2.0, a.bottom(), b.x + b.w / 2.0, b.y);
                let chosen = me.selected_edge == Some(i);
                let (ink, w) = if chosen { (th.accent, thick) } else if e.live { (th.accent, thin) } else { (th.muted, thin) };
                if e.live {
                    let (dx, dy) = (x1 - x0, y1 - y0);
                    let len = (dx * dx + dy * dy).sqrt().max(1.0);
                    let (ux, uy) = (dx / len, dy / len);
                    let mut t = -(phase % (2.0 * dash));
                    while t < len {
                        let (s0, s1) = (t.max(0.0), (t + dash).min(len));
                        if s1 > s0 {
                            c.line(x0 + ux * s0, y0 + uy * s0, x0 + ux * s1, y0 + uy * s1, w, ink);
                        }
                        t += 2.0 * dash;
                    }
                } else {
                    c.line(x0, y0, x1, y1, w, ink);
                }
                // the head: two short lines back from the end
                let (dx, dy) = (x1 - x0, y1 - y0);
                let len = (dx * dx + dy * dy).sqrt().max(1.0);
                let (ux, uy) = (dx / len, dy / len);
                let (px, py) = (-uy, ux);
                c.line(x1, y1, x1 - ux * head + px * head * 0.5, y1 - uy * head + py * head * 0.5, w, ink);
                c.line(x1, y1, x1 - ux * head - px * head * 0.5, y1 - uy * head - py * head * 0.5, w, ink);
                if !e.label.is_empty() && me.cam.zoom >= 0.6 {
                    let size = m.size(TypeRole::Caption);
                    let t = fit(c, size, &e.label, TextStyle::Regular, a.w);
                    c.text((x0 + x1) / 2.0 + m.gap(Space::Xs), (y0 + y1) / 2.0 - size, size, th.muted, &t, TextStyle::Regular);
                }
            }
            let title = m.size(TypeRole::Body);
            let sub = m.size(TypeRole::Caption);
            for n in &me.graph.nodes {
                let Some(r) = at(&n.id) else { continue };
                if overlap(r, area).is_none() {
                    continue;
                }
                let chosen = me.selected.as_deref() == Some(&n.id);
                let (fill, edge) = me.box_colors(th, n, chosen);
                let rad = m.radius(Radius::Md) * me.cam.zoom.max(0.5);
                c.rrect(r, rad, fill);
                c.outline(r, rad, if chosen || me.link_from.as_deref() == Some(&n.id) { thick } else { thin }, if chosen { th.accent } else { edge });
                let pad = m.gap(Space::Sm) * me.cam.zoom.max(0.5);
                let ts = (title * me.cam.zoom).max(sub);
                if r.h >= ts * 1.2 {
                    let t = fit(c, ts, &n.title, TextStyle::Bold, (r.w - 2.0 * pad).max(0.0));
                    c.text(r.x + pad, r.y + pad, ts, th.text, &t, TextStyle::Bold);
                    if !n.sub.is_empty() && r.h >= ts + sub * (1.0 + SUB_ROOM_EM) + 2.0 * pad {
                        let t = fit(c, sub, &n.sub, TextStyle::Regular, (r.w - 2.0 * pad).max(0.0));
                        c.text(r.x + pad, r.y + r.h - sub - pad, sub, th.muted, &t, TextStyle::Regular);
                    }
                }
            }
        });
        // F-SDK-3020: the handle of the chosen box (bottom middle, where its arrows leave) and the line that follows the finger
        let mut new_handle = None;
        if self.joins_wanted {
            if let Some((id, r)) = self.selected.as_ref().and_then(|id| at(id).map(|r| (id.clone(), r))) {
                let dot = (m.gap(Space::Sm) * self.cam.zoom.max(0.6)).max(2.0);
                let (hx, hy) = (r.x + r.w / 2.0, r.bottom());
                let mut hr = Rect::new(hx - m.min_target() / 2.0, hy - m.min_target() / 2.0, m.min_target(), m.min_target());
                if hr.w <= area.w && hr.h <= area.h {
                    hr.x = hr.x.clamp(area.x, area.right() - hr.w);
                    hr.y = hr.y.clamp(area.y, area.bottom() - hr.h);
                }
                if overlap(hr, area).is_some() {
                    c.clipped(area, &mut |c: &mut dyn Canvas| c.rrect(Rect::new(hx - dot, hy - dot, 2.0 * dot, 2.0 * dot), dot, th.accent));
                    new_handle = Some((id, hr));
                }
            }
            if let Some(Drag::Link { from, sx, sy, x, y }) = &self.drag {
                let origin = at(from).map(|r| (r.x + r.w / 2.0, r.bottom())).unwrap_or((*sx, *sy));
                let (x, y) = (*x, *y);
                let under = self.node_at(x, y);
                c.clipped(area, &mut |c: &mut dyn Canvas| {
                    c.line(origin.0, origin.1, x, y, thick, th.accent);
                    if let Some(r) = under.as_ref().and_then(|id| at(id)) {
                        c.outline(r, m.radius(Radius::Md) * self.cam.zoom.max(0.5), thick, th.accent);
                    }
                });
            }
        }
        // hit regions: arrows first, so a box over one takes the tap
        let target = m.min_target();
        for (j, e) in self.graph.edges.iter().enumerate() {
            let (Some(a), Some(b)) = (at(&e.from), at(&e.to)) else { continue };
            let (mx, my) = ((a.x + a.w / 2.0 + b.x + b.w / 2.0) / 2.0, (a.bottom() + b.y) / 2.0);
            let mut r = Rect::new(mx - target / 2.0, my - target / 2.0, target, target);
            // an arrow's region keeps the size of a finger: it slides in at the edge, and an arrow that cannot be reached whole in the pane has none
            if r.w > area.w || r.h > area.h || overlap(r, area).is_none() {
                continue;
            }
            r.x = r.x.clamp(area.x, area.right() - r.w);
            r.y = r.y.clamp(area.y, area.bottom() - r.h);
            let names = |id: &str| self.graph.node(id).map(|n| n.title.clone()).unwrap_or_default();
            let mut h = Hit::new(self.base + (MAX_NODES + j) as u32, format!("Arrow {} to {}", names(&e.from), names(&e.to)), Role::Button);
            if self.selected_edge == Some(j) {
                h = h.with_state(Hit::SELECTED);
                c.rrect(Rect::new(mx - m.gap(Space::Xs), my - m.gap(Space::Xs), 2.0 * m.gap(Space::Xs), 2.0 * m.gap(Space::Xs)), m.radius(Radius::Sm), th.accent);
            }
            // KI-41400: a press that turns into a drag is not a tap (the shell tells a mouse's drag as a finger's)
            c.hit(r, h.on_release());
        }
        for (i, n) in self.graph.nodes.iter().enumerate() {
            let Some(r) = at(&n.id) else { continue };
            // a box far out is small, so its hit region is never smaller than a finger
            let mut grown = Rect::new(r.x - ((target - r.w) / 2.0).max(0.0), r.y - ((target - r.h) / 2.0).max(0.0), r.w.max(target), r.h.max(target));
            // at the edge of the pane the region slides in, so it keeps its size
            if grown.w <= area.w {
                grown.x = grown.x.clamp(area.x, area.right() - grown.w);
            }
            if grown.h <= area.h {
                grown.y = grown.y.clamp(area.y, area.bottom() - grown.h);
            }
            let Some(vis) = overlap(grown, area) else { continue };
            let mut h = Hit::new(self.base + i as u32, format!("Step {}", n.title), Role::Button);
            if self.selected.as_deref() == Some(&n.id) {
                h = h.with_state(Hit::SELECTED);
            }
            if !n.sub.is_empty() {
                h = h.with_value(n.sub.clone());
            }
            c.hit(vis, h.on_release());
            new_rects.push((n.id.clone(), r));
        }
        // F-SDK-3020: the handle's control comes after the boxes', so it wins where they overlap
        if let Some((id, hr)) = &new_handle {
            if let Some(n) = self.graph.node(id) {
                c.hit(*hr, Hit::new(self.base + (MAX_NODES + MAX_EDGES + 1) as u32, format!("Join from {}", n.title), Role::Button).on_release());
            }
        }
        // the minimap
        if let Some((x0, y0, x1, y1)) = self.graph.extent() {
            let (mw, mh) = (m.em(MAP_W_EM), m.em(MAP_H_EM));
            let whole_on_screen = rects.iter().all(|(_, r)| overlap(*r, area).is_some_and(|v| (v.w - r.w).abs() < 1.0 && (v.h - r.h).abs() < 1.0));
            if !whole_on_screen && area.w >= mw * MAP_ROOM && area.h >= mh * MAP_ROOM {
                let g = m.gap(Space::Sm);
                let map = Rect::new(area.right() - mw - g, area.bottom() - mh - g, mw, mh);
                // include where the pane looks, so the window rectangle is never outside the map
                let (vw, vh) = (area.w / s, area.h / s);
                let (lx, ly) = (x0.min(self.cam.cx - vw / 2.0), y0.min(self.cam.cy - vh / 2.0));
                let (hx, hy) = (x1.max(self.cam.cx + vw / 2.0), y1.max(self.cam.cy + vh / 2.0));
                let k = (mw / (hx - lx).max(1.0)).min(mh / (hy - ly).max(1.0));
                c.rrect(map, m.radius(Radius::Sm), faded(th.panel, 230));
                c.outline(map, m.radius(Radius::Sm), thin, th.border);
                c.clipped(map, &mut |c: &mut dyn Canvas| {
                    for n in &me.graph.nodes {
                        let r = Rect::new(map.x + (n.x - lx) * k, map.y + (n.y - ly) * k, (NODE_W * k).max(1.0), (NODE_H * k).max(1.0));
                        c.rect(r, if me.selected.as_deref() == Some(&n.id) { th.accent } else { th.muted });
                    }
                    let v = Rect::new(map.x + (me.cam.cx - vw / 2.0 - lx) * k, map.y + (me.cam.cy - vh / 2.0 - ly) * k, vw * k, vh * k);
                    c.outline(v, 0.0, thin, th.accent);
                });
                c.hit(map, Hit::new(self.base + (MAX_NODES + MAX_EDGES) as u32, "Map of the graph", Role::Image));
                new_map = Some((map, lx, ly, k));
            }
        }
        self.rects = new_rects;
        self.handle = new_handle;
        self.map = new_map;
    }
}
