//! `StereoView`: the distance of things, marks and a top-down road map as a component an SDK app places in its layout
//! (docs/development/UI-SDK.md, "Embedding stereo depth"; rows F-CAM-27, F-CAM-28).
//!
//! Three tabs. **Depth**: the left or right picture or the depth colour map, with the person's marks and distance labels; tap two corners of a box
//! (or "Measure the centre") for its distance, "Mark it" keeps it, "Find objects" marks blobs of equal distance by themselves. **Map**: the lines on
//! the ground seen from above (metres ahead and to the side), the marked things, the camera, the lane width and the camera's offset. **Setup**: the
//! calibration (baseline, field of view, or a known object) and the plain sentence that distances are estimates until calibrated.
//!
//! The view never opens a camera: the pictures come from a camera view the person already allowed (the app shows a `CameraView` beside this one).
//! Without one, the port's sentence is drawn ("open the camera and allow it"). The arithmetic is the core's; every number is drawn with its error.
//!
//! What the app does, in four lines:
//! ```text
//! event(Tick(t)):  st.tick(t)                      event(Action): if st.owns(a) { st.action(a) }
//! event(Gesture):  st.gesture(&g)                  view: st.draw(c, th, &metrics, rect)
//! ```

use crate::canvas::{contain, fit, Canvas, Hit, Role, TextStyle};
use crate::chatview::wrap;
use crate::event::Gesture;
use crate::geom::Rect;
use crate::size::{Metrics, TypeRole};
use crate::stereo::*;
use crate::theme::Theme;
use crate::tokens::{Line, Radius, Space};

/// How many action numbers a stereo view uses, from the base the app gave it.
pub const ACTIONS: u32 = 64;
const A_TAB: u32 = 0; // 0..=2: Depth, Map, Setup
const A_PIC: u32 = 3; // 3..=5: Left, Right, Depth
const A_CENTRE: u32 = 6;
const A_MARK: u32 = 7;
const A_AUTO: u32 = 8;
const A_CLEAR: u32 = 9;
const A_PAIR: u32 = 10;
const A_REFRESH: u32 = 11;
const A_PICTURE: u32 = 12;
const A_KNOWN_UP: u32 = 13;
const A_KNOWN_DN: u32 = 14;
const A_CAL_KNOWN: u32 = 15;
const A_BASE_UP: u32 = 16;
const A_BASE_DN: u32 = 17;
const A_FOV_UP: u32 = 18;
const A_FOV_DN: u32 = 19;
const A_RESET: u32 = 20;
const A_REMOVE: u32 = 32; // 32..=47
const FRAME_EVERY_MS: u64 = 200;
const SLOW_EVERY_MS: u64 = 1000;
/// The far end of the map (metres ahead) when nothing reaches further, and its half width.
const MAP_NEAR_RANGE_M: f32 = 10.0;
const MAP_FAR_RANGE_M: f32 = 20.0;
const MAP_HALF_WIDTH_M: f32 = 5.0;
const MM_PER_M: f32 = 1000.0;
const BASE_STEP_MM: f32 = 5.0;
const FOV_STEP_DEG: f32 = 5.0;
const KNOWN_STEP_MM: f32 = 500.0;
const KNOWN_START_MM: f32 = 1000.0;

const MAX_TEXT_LINES: usize = 4;

enum Flex {
    Picture,
    Map,
}

enum Item {
    Text(String, [u8; 4]),
    Flow(Vec<(String, u32, bool)>),
    Flex(Flex),
    Mark(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Depth,
    Map,
    Setup,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pic {
    Left,
    Right,
    Depth,
}

pub struct StereoView {
    port: Box<dyn StereoPort>,
    base: u32,
    pairs: Vec<Pair>,
    pair: usize,
    listed: bool,
    tab: Tab,
    pic: Pic,
    frame: Option<Frame>,
    seq: u64,
    marks: Vec<Mark>,
    lines: Vec<PicLine>,
    calib: Option<Calib>,
    map: Option<GroundMap>,
    corner: Option<(f32, f32)>,
    bbox: Option<[f32; 4]>,
    reading: Option<Reading>,
    known_mm: f32,
    error: Option<String>,
    note: Option<String>,
    now: u64,
    frame_at: Option<u64>,
    slow_at: Option<u64>,
    pic_rect: Rect,
    /// The first item of the tab that is shown (the wheel moves it), how many items the tab has and how far the last draw got.
    first: usize,
    n_items: usize,
    shown_to: usize,
    pub focused: bool,
}

fn due(now: u64, last: Option<u64>, every: u64) -> bool {
    last.is_none_or(|t| now.saturating_sub(t) >= every)
}

fn metres(mm: f32) -> String {
    format!("{:.2} m", mm / MM_PER_M)
}

fn mark_line(m: &Mark) -> String {
    match (m.distance_mm, m.plus_minus_mm) {
        (Some(d), Some(e)) => format!("{} {} \u{00B1} {}", m.label, metres(d), metres(e)),
        _ => format!("{}: no distance now", m.label),
    }
}

impl StereoView {
    pub fn new(port: Box<dyn StereoPort>, action_base: u32) -> StereoView {
        StereoView { port, base: action_base, pairs: Vec::new(), pair: 0, listed: false, tab: Tab::Depth, pic: Pic::Left, frame: None, seq: 0, marks: Vec::new(), lines: Vec::new(), calib: None, map: None, corner: None, bbox: None, reading: None, known_mm: KNOWN_START_MM, error: None, note: None, now: 0, frame_at: None, slow_at: None, pic_rect: Rect::new(0.0, 0.0, 0.0, 0.0), first: 0, n_items: 0, shown_to: 0, focused: true }
    }

    pub fn owns(&self, action: u32) -> bool {
        (self.base..self.base + ACTIONS).contains(&action)
    }
    pub fn tab(&self) -> Tab {
        self.tab
    }
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }
    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }
    pub fn reading(&self) -> Option<&Reading> {
        self.reading.as_ref()
    }
    pub fn bbox(&self) -> Option<[f32; 4]> {
        self.bbox
    }
    pub fn known_mm(&self) -> f32 {
        self.known_mm
    }
    pub fn map(&self) -> Option<&GroundMap> {
        self.map.as_ref()
    }
    /// The stereo pair shown now (the detected stereo camera), as its id and its name.
    pub fn pair_id(&self) -> Option<String> {
        self.pairs.get(self.pair).map(|p| p.id.clone())
    }
    /// The newest picture the view holds (both eyes and the depth colours), for a component beside it that shows what the camera sees.
    pub fn last_frame(&self) -> Option<&Frame> {
        self.frame.as_ref()
    }
    pub fn pair_name(&self) -> Option<String> {
        self.pairs.get(self.pair).map(|p| p.name.clone())
    }
    /// The port the view was given, for a component beside it that works on the same pair (the calibration wizard).
    pub fn port_mut(&mut self) -> &mut dyn StereoPort {
        &mut *self.port
    }
    /// After a calibration elsewhere: read the calibration again at the next tick.
    pub fn forget_calibration(&mut self) {
        self.calib = None;
    }

    /// The heartbeat (milliseconds): the newest picture about 5 times a second; marks, lines and the map once a second.
    pub fn tick(&mut self, now_ms: u64) {
        self.now = now_ms;
        if !self.listed {
            self.listed = true;
            match self.port.pairs() {
                Ok(p) => {
                    if p.is_empty() {
                        self.error = Some("No stereo camera found.".into());
                    }
                    self.pairs = p;
                }
                Err(e) => self.error = Some(e),
            }
        }
        let Some(pair) = self.pair_id() else { return };
        if self.calib.is_none() {
            self.calib = self.port.calibration(&pair).ok();
        }
        if due(now_ms, self.frame_at, FRAME_EVERY_MS) {
            self.frame_at = Some(now_ms);
            match self.port.frame(&pair, self.seq) {
                Ok(Some(f)) => {
                    self.seq = f.seq;
                    self.frame = Some(f);
                    self.error = None;
                }
                Ok(None) => {}
                Err(e) => {
                    self.frame = None;
                    self.error = Some(e);
                }
            }
        }
        if due(now_ms, self.slow_at, SLOW_EVERY_MS) {
            self.slow_at = Some(now_ms);
            self.marks = self.port.marks(&pair);
            if self.tab == Tab::Map && self.error.is_none() {
                match self.port.ground_map(&pair) {
                    Ok(m) => self.map = Some(m),
                    Err(e) => self.error = Some(e),
                }
                self.lines = self.port.lines(&pair).unwrap_or_default();
            }
        }
    }

    pub fn action(&mut self, a: u32) -> bool {
        if !self.owns(a) {
            return false;
        }
        let k = a - self.base;
        let Some(pair) = self.pair_id() else {
            if k == A_REFRESH {
                self.listed = false;
                self.tick(self.now);
            }
            return true;
        };
        self.note = None;
        match k {
            0..=2 => {
                self.tab = [Tab::Depth, Tab::Map, Tab::Setup][k as usize];
                self.first = 0;
                self.slow_at = None;
                self.error = None;
            }
            3..=5 => self.pic = [Pic::Left, Pic::Right, Pic::Depth][(k - A_PIC) as usize],
            A_CENTRE => self.measure([0.4, 0.4, 0.6, 0.6]),
            A_MARK => match self.bbox {
                None => self.error = Some("Tap two corners of a box on the picture first (or Measure the centre).".into()),
                Some(b) => {
                    let label = format!("mark {}", self.marks.len() + 1);
                    match self.port.mark(&pair, &label, b) {
                        Ok(m) => {
                            self.note = Some(format!("Marked: {}", mark_line(&m)));
                            self.error = None;
                            self.marks = self.port.marks(&pair);
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
            },
            A_AUTO => match self.port.auto_mark(&pair) {
                Ok(m) => {
                    self.note = Some(if m.is_empty() { "No objects found by distance.".into() } else { format!("Found {} object{}.", m.len(), if m.len() == 1 { "" } else { "s" }) });
                    self.error = None;
                    self.marks = self.port.marks(&pair);
                }
                Err(e) => self.error = Some(e),
            },
            A_CLEAR => {
                self.corner = None;
                self.bbox = None;
                self.reading = None;
            }
            A_PAIR => {
                if !self.pairs.is_empty() {
                    self.pair = (self.pair + 1) % self.pairs.len();
                    self.seq = 0;
                    self.frame = None;
                    self.calib = None;
                    self.map = None;
                    self.slow_at = None;
                }
            }
            A_REFRESH => {
                self.error = None;
                self.frame_at = None;
                self.slow_at = None;
            }
            A_KNOWN_UP => self.known_mm = (self.known_mm + KNOWN_STEP_MM).min(100_000.0),
            A_KNOWN_DN => self.known_mm = (self.known_mm - KNOWN_STEP_MM).max(KNOWN_STEP_MM),
            A_CAL_KNOWN => match self.bbox {
                None => self.error = Some("Measure a box over the object first (Depth tab), then set its real distance here.".into()),
                Some(b) => match self.port.calibrate_with_known(&pair, b, self.known_mm) {
                    Ok(c) => {
                        self.note = Some(format!("Calibrated with an object at {}.", metres(self.known_mm)));
                        self.calib = Some(c);
                        self.error = None;
                    }
                    Err(e) => self.error = Some(e),
                },
            },
            A_BASE_UP | A_BASE_DN | A_FOV_UP | A_FOV_DN => {
                let Some(mut c) = self.calib.clone() else { return true };
                match k {
                    A_BASE_UP => c.baseline_mm += BASE_STEP_MM,
                    A_BASE_DN => c.baseline_mm -= BASE_STEP_MM,
                    _ => match c.fov_deg {
                        Some(f) => c.fov_deg = Some(if k == A_FOV_UP { f + FOV_STEP_DEG } else { f - FOV_STEP_DEG }),
                        None => {
                            self.error = Some("The focal length was set from a known object; reset to use a field of view.".into());
                            return true;
                        }
                    },
                }
                match self.port.set_calibration(&pair, &c) {
                    Ok(c) => {
                        self.calib = Some(c);
                        self.error = None;
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            A_RESET => match self.port.reset_calibration(&pair) {
                Ok(c) => {
                    self.calib = Some(c);
                    self.error = None;
                    self.note = Some("Back to the default: distances are estimates.".into());
                }
                Err(e) => self.error = Some(e),
            },
            A_PICTURE => {}
            k if (A_REMOVE..A_REMOVE + MAX_MARKS as u32).contains(&k) => {
                if let Some(m) = self.marks.get((k - A_REMOVE) as usize).cloned() {
                    match self.port.unmark(&pair, m.id) {
                        Ok(()) => self.marks = self.port.marks(&pair),
                        Err(e) => self.error = Some(e),
                    }
                }
            }
            _ => {}
        }
        true
    }

    fn measure(&mut self, b: [f32; 4]) {
        let Some(pair) = self.pair_id() else { return };
        self.bbox = Some(b);
        match self.port.distance_in(&pair, b) {
            Ok(r) => {
                self.reading = Some(r);
                self.error = None;
            }
            Err(e) => {
                self.reading = None;
                self.error = Some(e);
            }
        }
    }

    /// A tap on the picture: the first sets a corner, the second the opposite one and measures the box.
    pub fn gesture(&mut self, g: &Gesture) -> bool {
        let Gesture::Tap { x, y } = *g else { return false };
        if self.tab != Tab::Depth || !self.pic_rect.contains(x, y) || self.pic_rect.w <= 0.0 || self.pic_rect.h <= 0.0 {
            return false;
        }
        let (fx, fy) = ((x - self.pic_rect.x) / self.pic_rect.w, (y - self.pic_rect.y) / self.pic_rect.h);
        match self.corner.take() {
            None => {
                self.corner = Some((fx, fy));
                self.bbox = None;
                self.reading = None;
            }
            Some((cx, cy)) => {
                let b = [cx.min(fx), cy.min(fy), cx.max(fx), cy.max(fy)];
                if b[2] - b[0] < 0.01 || b[3] - b[1] < 0.01 {
                    self.error = Some("The box is too small: tap two corners further apart.".into());
                } else {
                    self.measure(b);
                }
            }
        }
        true
    }

    // ------------------------------------------------------------------------------------------------ drawing

    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        c.rrect(area, m.radius(Radius::Md), th.well);
        let pad = (m.gutter() / 2.0).max(m.gap(Space::Sm));
        let inner = Rect::new(area.x + pad, area.y + pad, (area.w - 2.0 * pad).max(0.0), (area.h - 2.0 * pad).max(0.0));
        self.pic_rect = Rect::new(0.0, 0.0, 0.0, 0.0);
        c.clipped(area, &mut |cc| {
            let body = self.draw_header(cc, th, m, inner);
            if self.pairs.is_empty() {
                return;
            }
            let body = self.draw_tabs(cc, th, m, body);
            match self.tab {
                Tab::Depth => self.draw_depth(cc, th, m, body),
                Tab::Map => self.draw_map(cc, th, m, body),
                Tab::Setup => self.draw_setup(cc, th, m, body),
            }
        });
    }

    fn text_lines(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, y: &mut f32, s: &str, col: [u8; 4]) {
        let size = m.size(TypeRole::Small);
        for l in wrap(c, size, TextStyle::Regular, s, r.w).into_iter().take(MAX_TEXT_LINES) {
            if *y + size > r.bottom() + 0.5 {
                return;
            }
            c.text(r.x, *y, size, col, &l, TextStyle::Regular);
            *y += size * 1.3;
        }
        let _ = th;
    }

    fn draw_header(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect) -> Rect {
        let size = m.size(TypeRole::Label);
        let name = self.pairs.get(self.pair).map(|p| p.name.clone()).unwrap_or_else(|| "Stereo".into());
        let t = fit(c, size, &format!("Stereo: {name}"), TextStyle::Bold, r.w);
        c.text(r.x, r.y, size, th.text, &t, TextStyle::Bold);
        let mut y = r.y + size * 1.5;
        let msgs: Vec<(String, [u8; 4])> = self.error.iter().map(|e| (e.clone(), th.err)).chain(self.note.iter().map(|n| (n.clone(), th.ok))).collect();
        for (s, col) in msgs {
            self.text_lines(c, th, m, r, &mut y, &s, col);
        }
        if self.pairs.is_empty() {
            let h = m.control_h();
            if y + h <= r.bottom() {
                crate::widgets::button(c, th, m, Rect::new(r.x, y, r.w.min(m.em(10.7)), h), "Refresh", self.base + A_REFRESH, false);
            }
        }
        Rect::new(r.x, y + m.gap(Space::Xs), r.w, (r.bottom() - y - m.gap(Space::Xs)).max(0.0))
    }

    fn flow_h(&self, c: &mut dyn Canvas, m: &Metrics, w: f32, specs: &[(String, u32, bool)]) -> f32 {
        let (h, gap) = (m.control_h(), m.gap(Space::Xs));
        let (mut x, mut rows) = (0.0f32, 1.0f32);
        for (label, _, _) in specs {
            let bw = crate::widgets::button_width(c, m, label).min(w);
            if x > 0.0 && x + bw > w + 0.5 {
                x = 0.0;
                rows += 1.0;
            }
            x += bw + gap;
        }
        rows * h + (rows - 1.0) * gap
    }

    fn text_h(&self, c: &mut dyn Canvas, m: &Metrics, w: f32, s: &str) -> f32 {
        let size = m.size(TypeRole::Small);
        wrap(c, size, TextStyle::Regular, s, w).len().min(MAX_TEXT_LINES) as f32 * size * 1.3
    }

    fn draw_tabs(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect) -> Rect {
        let mut specs: Vec<(String, u32, bool)> = vec![("Depth".into(), self.base + A_TAB, self.tab == Tab::Depth), ("Map".into(), self.base + A_TAB + 1, self.tab == Tab::Map), ("Setup".into(), self.base + A_TAB + 2, self.tab == Tab::Setup)];
        if self.pairs.len() > 1 {
            specs.push(("Next camera".into(), self.base + A_PAIR, false));
        }
        let hh = self.flow_h(c, m, r.w, &specs).min(r.h);
        let list: Vec<crate::widgets::ButtonSpec> = specs.iter().map(|(l, a, p)| crate::widgets::ButtonSpec::new(l, *a, *p)).collect();
        crate::widgets::button_flow(c, th, m, Rect::new(r.x, r.y, r.w, hh), &list);
        let y = r.y + hh + m.gap(Space::Xs);
        Rect::new(r.x, y, r.w, (r.bottom() - y).max(0.0))
    }

    /// Lay the items of a tab one under the other from `self.first`. An item that does not fit whole is not drawn (nothing leaves the rectangle);
    /// the wheel and the Up and Down keys move on to the next one. A flexible item (the picture, the map) takes what the items after it leave.
    fn draw_items(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, items: &[Item]) {
        let gap = m.gap(Space::Xs);
        let h = m.control_h();
        self.n_items = items.len();
        self.first = self.first.min(items.len().saturating_sub(1));
        let hs: Vec<f32> = items
            .iter()
            .map(|it| match it {
                Item::Text(s, _) => self.text_h(c, m, r.w, s),
                Item::Flow(specs) => self.flow_h(c, m, r.w, specs),
                Item::Flex(_) => h * 2.0,
                Item::Mark(_) => h,
            })
            .collect();
        let mut y = r.y;
        let mut i = self.first;
        while i < items.len() {
            let later: f32 = hs[i + 1..].iter().map(|x| x + gap).sum();
            let ih = match &items[i] {
                Item::Flex(_) => (r.bottom() - y - later).max(hs[i]),
                _ => hs[i],
            };
            if y + ih > r.bottom() + 0.5 {
                break;
            }
            let area = Rect::new(r.x, y, r.w, ih);
            match &items[i] {
                Item::Text(s, col) => {
                    let mut ty = y;
                    self.text_lines(c, th, m, area, &mut ty, s, *col);
                }
                Item::Flow(specs) => {
                    let list: Vec<crate::widgets::ButtonSpec> = specs.iter().map(|(l, a, p)| crate::widgets::ButtonSpec::new(l, *a, *p)).collect();
                    crate::widgets::button_flow(c, th, m, area, &list);
                }
                Item::Flex(Flex::Picture) => self.draw_picture(c, th, m, area),
                Item::Flex(Flex::Map) => self.draw_map_area(c, th, m, area),
                Item::Mark(k) => self.draw_mark_row(c, th, m, area, *k),
            }
            y += ih + gap;
            i += 1;
        }
        self.shown_to = i;
        if i < items.len() && y + m.size(TypeRole::Small) <= r.bottom() {
            c.text(r.x, y, m.size(TypeRole::Small), th.dim, "Scroll for more.", TextStyle::Regular);
        }
    }

    /// Move to the item above (positive) or below (negative), as the wheel does.
    pub fn wheel(&mut self, n: i32) -> bool {
        let before = self.first;
        if n > 0 {
            self.first = self.first.saturating_sub(n as usize);
        } else if self.shown_to < self.n_items {
            self.first = (self.first + n.unsigned_abs() as usize).min(self.n_items.saturating_sub(1));
        }
        self.first != before
    }

    fn draw_mark_row(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, k: usize) {
        let Some(mk) = self.marks.get(k).cloned() else { return };
        let small = m.size(TypeRole::Small);
        let gap = m.gap(Space::Xs);
        let rm_w = r.h.max(m.min_target());
        let label = fit(c, small, &mark_line(&mk), TextStyle::Regular, (r.w - rm_w - gap).max(0.0));
        c.text(r.x, r.y + (r.h - small) / 2.0, small, th.text, &label, TextStyle::Regular);
        let br = Rect::new(r.right() - rm_w, r.y, rm_w, r.h);
        crate::widgets::button(c, th, m, br, "x", self.base + A_REMOVE + k as u32, false);
        // the remove control is named for the screen reader by the mark it removes
        c.hit(br, Hit::new(self.base + A_REMOVE + k as u32, format!("Remove mark {}", mk.label), Role::Button));
    }

    fn draw_depth(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect) {
        let result = match &self.reading {
            Some(rd) => format!("Distance {} \u{00B1} {} ({}% of the box had depth). {}", metres(rd.distance_mm), metres(rd.plus_minus_mm), rd.valid_pct, if rd.calibrated { "Calibrated." } else { ESTIMATE }),
            None if self.corner.is_some() => "Tap the opposite corner of the box.".to_string(),
            None => "Tap two corners of a box on the picture to measure it.".to_string(),
        };
        let rc = if self.reading.is_some() { th.text } else { th.muted };
        let mut items = vec![
            Item::Flow(vec![("Left".into(), self.base + A_PIC, self.pic == Pic::Left), ("Right".into(), self.base + A_PIC + 1, self.pic == Pic::Right), ("Depth".into(), self.base + A_PIC + 2, self.pic == Pic::Depth)]),
            Item::Flex(Flex::Picture),
            Item::Text(result, rc),
            Item::Flow(vec![("Measure the centre".into(), self.base + A_CENTRE, false), ("Mark it".into(), self.base + A_MARK, self.bbox.is_some()), ("Find objects".into(), self.base + A_AUTO, false), ("Clear box".into(), self.base + A_CLEAR, false)]),
        ];
        items.extend((0..self.marks.len().min(MAX_MARKS)).map(Item::Mark));
        self.draw_items(c, th, m, r, &items);
    }

    fn draw_picture(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let Some(f) = &self.frame else {
            c.text(area.x, area.y, m.size(TypeRole::Body), th.muted, "No picture yet.", TextStyle::Regular);
            return;
        };
        let img = match self.pic {
            Pic::Left => &f.left,
            Pic::Right => &f.right,
            Pic::Depth => &f.depth,
        };
        let r = contain(area, img.width, img.height);
        c.image(r, img);
        self.pic_rect = r;
        c.hit(r, Hit::new(self.base + A_PICTURE, "Picture: tap two corners of a box to measure it", Role::Image));
        let lw = m.line(Line::Normal);
        let to = |b: &[f32; 4]| Rect::new(r.x + b[0] * r.w, r.y + b[1] * r.h, ((b[2] - b[0]) * r.w).max(lw), ((b[3] - b[1]) * r.h).max(lw));
        let small = m.size(TypeRole::Small);
        if self.pic != Pic::Depth {
            for l in &self.lines {
                for w in l.points.windows(2) {
                    c.line(r.x + w[0].0 * r.w, r.y + w[0].1 * r.h, r.x + w[1].0 * r.w, r.y + w[1].1 * r.h, lw, th.amber);
                }
            }
        }
        for mk in &self.marks {
            let br = to(&mk.bbox);
            c.outline(br, 0.0, lw, if mk.auto { th.cyan } else { th.accent });
            let t = fit(c, small, &mark_line(mk), TextStyle::Bold, r.w.min(br.w.max(r.w * 0.5)));
            c.text(br.x, (br.y - small * 1.2).max(r.y), small, th.text, &t, TextStyle::Bold);
        }
        if let Some(b) = &self.bbox {
            c.outline(to(b), 0.0, lw, th.ok);
        }
        if let Some((fx, fy)) = self.corner {
            let s = m.gap(Space::Sm);
            c.rect(Rect::new(r.x + fx * r.w - s / 2.0, r.y + fy * r.h - s / 2.0, s, s), th.ok);
        }
    }

    fn draw_map(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect) {
        let items = vec![Item::Flex(Flex::Map)];
        self.draw_items(c, th, m, r, &items);
    }

    fn draw_map_area(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect) {
        let small = m.size(TypeRole::Small);
        let gap = m.gap(Space::Xs);
        let Some(map) = self.map.clone() else {
            c.text(r.x, r.y, m.size(TypeRole::Body), th.muted, if self.error.is_some() { "No map." } else { "Waiting for the first map..." }, TextStyle::Regular);
            return;
        };
        let lane_text = match &map.lane {
            Some(l) => format!("Lane {} wide at {:.1} m ahead; the camera is {} {} of its centre.", metres(l.width_m * MM_PER_M), l.at_z_m, metres(l.camera_offset_m.abs() * MM_PER_M), if l.camera_offset_m >= 0.0 { "right" } else { "left" }),
            None if map.ground && map.lines.is_empty() => "No lines found on the ground.".to_string(),
            None if map.ground => "No lane: a line is needed on each side.".to_string(),
            None => "No map.".to_string(),
        };
        let foot = format!("{lane_text} {}", map.note);
        let foot_lines = wrap(c, small, TextStyle::Regular, &foot, r.w).len().min(4) as f32;
        let foot_h = foot_lines * small * 1.3;
        let mp = Rect::new(r.x, r.y, r.w, (r.h - foot_h - gap).max(0.0));
        if mp.h > small {
            c.rect(mp, th.panel);
            let far = map.lines.iter().map(|l| l.end_z_m).fold(MAP_NEAR_RANGE_M, f32::max).min(MAP_FAR_RANGE_M);
            // x: -half..half across the width; z: 0 at the bottom, far at the top
            let (sx, sy) = (mp.w / (2.0 * MAP_HALF_WIDTH_M), mp.h / far);
            let px = |x: f32| mp.x + mp.w / 2.0 + x.clamp(-MAP_HALF_WIDTH_M, MAP_HALF_WIDTH_M) * sx;
            let py = |z: f32| mp.bottom() - z.clamp(0.0, far) * sy;
            let hair = m.line(Line::Hair);
            let mut z = MAP_NEAR_RANGE_M / 2.0;
            while z < far {
                c.line(mp.x, py(z), mp.right(), py(z), hair, th.border);
                c.text(mp.x + gap, py(z) - small, small, th.dim, &format!("{z:.0} m"), TextStyle::Regular);
                z += MAP_NEAR_RANGE_M / 2.0;
            }
            c.clipped(mp, &mut |cc| {
                for l in &map.lines {
                    let col = if l.paint == "yellow" { th.amber } else { th.text };
                    let w = m.line(if l.confidence >= 0.5 { Line::Thick } else { Line::Normal });
                    let pts: Vec<_> = l.points.iter().map(|(x, z)| (px(*x), py(*z))).collect();
                    for (i, s) in pts.windows(2).enumerate() {
                        // a dashed line is drawn with every second piece left out
                        if l.dashed && i % 2 == 1 {
                            continue;
                        }
                        cc.line(s[0].0, s[0].1, s[1].0, s[1].1, w, col);
                    }
                }
                for (i, o) in map.objects.iter().enumerate() {
                    let s = m.gap(Space::Md);
                    let col = if i % 2 == 0 { th.cyan } else { th.magenta };
                    cc.rect(Rect::new(px(o.x_m) - s / 2.0, py(o.z_m) - s / 2.0, s, s), col);
                    let t = format!("{} {:.1} m", o.label, o.distance_mm / MM_PER_M);
                    cc.text(px(o.x_m) + s, py(o.z_m) - small / 2.0, small, th.text, &t, TextStyle::Regular);
                }
                // the camera: a triangle at the bottom middle
                let s = m.gap(Space::Md);
                let (cx, cy) = (px(0.0), py(0.0));
                cc.line(cx - s, cy, cx, cy - 2.0 * s, m.line(Line::Normal), th.accent);
                cc.line(cx + s, cy, cx, cy - 2.0 * s, m.line(Line::Normal), th.accent);
                cc.line(cx - s, cy, cx + s, cy, m.line(Line::Normal), th.accent);
            });
        }
        let mut y = mp.bottom() + gap;
        self.text_lines(c, th, m, r, &mut y, &foot, th.muted);
    }

    fn draw_setup(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect) {
        let Some(cal) = self.calib.clone() else {
            c.text(r.x, r.y, m.size(TypeRole::Body), th.muted, "No calibration yet.", TextStyle::Regular);
            return;
        };
        let focal = match (cal.focal_px, cal.fov_deg) {
            (Some(p), _) => format!("Focal length {p:.0} px at {} px wide", cal.focal_width),
            (_, Some(d)) => format!("Field of view {d:.0} degrees"),
            _ => "No focal length".into(),
        };
        let line = format!("{focal}; baseline {:.0} mm. {}", cal.baseline_mm, if cal.calibrated { "Calibrated by you." } else { ESTIMATE });
        let items = vec![
            Item::Text(line, if cal.calibrated { th.ok } else { th.err }),
            Item::Flow(vec![("Baseline +5 mm".into(), self.base + A_BASE_UP, false), ("Baseline -5 mm".into(), self.base + A_BASE_DN, false), ("Field of view +5".into(), self.base + A_FOV_UP, false), ("Field of view -5".into(), self.base + A_FOV_DN, false)]),
            Item::Text(format!("Known distance of the boxed object: {}", metres(self.known_mm)), th.text),
            Item::Flow(vec![("Known distance +0.5 m".into(), self.base + A_KNOWN_UP, false), ("Known distance -0.5 m".into(), self.base + A_KNOWN_DN, false), ("Calibrate with the box".into(), self.base + A_CAL_KNOWN, self.bbox.is_some()), ("Reset to default".into(), self.base + A_RESET, false)]),
        ];
        self.draw_items(c, th, m, r, &items);
    }
}
