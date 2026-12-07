//! ScrollArea, the gesture pad and the refresh heartbeat.

use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::cx::{Hover, UiCx};
use iyakki_ui_sdk::event::{Gesture, UiEvent};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets;

use super::{button_row, caption, is_busy, is_long, is_one, paragraph, Ctx, Demo, BASE, LONG_TEXT};

pub fn make(id: &str, state: &str) -> Option<Box<dyn Demo>> {
    match id {
        "scrollarea" => Some(Box::new(ScrollDemo::new(state))),
        "gesture_pad" => Some(Box::new(PadDemo::default())),
        "refresh" => Some(Box::new(RefreshDemo::new(state))),
        _ => None,
    }
}

const BAR: u32 = BASE;
const ROW0: u32 = BASE + 10;

struct ScrollDemo {
    area: ScrollArea,
    rows: usize,
    long: bool,
    taps: usize,
}

impl ScrollDemo {
    fn new(state: &str) -> ScrollDemo {
        ScrollDemo { area: ScrollArea::new(BAR), rows: if is_one(state) { 1 } else { 60 }, long: is_long(state), taps: 0 }
    }
}

impl Demo for ScrollDemo {
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool {
        if let UiEvent::Action(a) = ev {
            if *a >= ROW0 && ((*a - ROW0) as usize) < self.rows {
                self.taps += 1;
                cx.say(format!("button on row {} pressed (offset {:.0})", a - ROW0, self.area.offset()));
                return true;
            }
        }
        let used = self.area.event(ev);
        if used && matches!(ev, UiEvent::Wheel(_) | UiEvent::Key(_) | UiEvent::KeyMod(..)) {
            cx.say(format!("offset {:.0} of {:.0}", self.area.offset(), self.area.max_offset()));
        }
        used
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, _h: Hover, _cx: &UiCx) {
        widgets::panel(c, th, m, area);
        let inner = area.inset(m.gap(Space::Md));
        let (rows, long) = (self.rows, self.long);
        self.area.draw(c, th, m, inner, &mut |cv, view| {
            let row_h = m.control_h() + m.gap(Space::Sm);
            let size = m.size(TypeRole::Label);
            for i in 0..rows {
                let y = i as f32 * row_h;
                if y + row_h < view.top || y > view.top + view.h {
                    continue;
                }
                let label = if long { format!("Row {i}: {LONG_TEXT}") } else { format!("Row {i}") };
                let bw = m.em(5.0).min(view.w / 2.0);
                let t = fit(cv, size, &label, TextStyle::Regular, (view.w - bw - m.gap(Space::Md)).max(0.0));
                cv.text(0.0, y + ((m.control_h() - size) / 2.0).max(0.0), size, th.text, &t, TextStyle::Regular);
                widgets::button(cv, th, m, Rect::new(view.w - bw, y, bw, m.control_h()), "Tap", ROW0 + i as u32, false);
            }
            rows as f32 * row_h
        });
    }

    fn note(&self) -> String {
        format!("offset {:.0}, {} button taps", self.area.offset(), self.taps)
    }
}

// ---- the gesture pad -------------------------------------------------------------------------------------------------------------------

#[derive(Default)]
struct PadDemo {
    last: Vec<String>,
    taps: usize,
    drags: usize,
    swipes: usize,
    pinches: usize,
    presses: usize,
}

const PAD: u32 = BASE;

fn g_name(g: &Gesture) -> String {
    match g {
        Gesture::Tap { x, y } => format!("tap ({x:.0}, {y:.0})"),
        Gesture::LongPress { x, y } => format!("long press ({x:.0}, {y:.0})"),
        Gesture::DragStart { x, y } => format!("drag start ({x:.0}, {y:.0})"),
        Gesture::Drag { dx, dy } => format!("drag ({dx:.0}, {dy:.0})"),
        Gesture::DragEnd { dx, dy } => format!("drag end ({dx:.0}, {dy:.0})"),
        Gesture::Fling { vx, vy } => format!("fling ({vx:.0}, {vy:.0}) a second"),
        Gesture::Swipe(d) => format!("swipe {d:?}"),
        Gesture::Pinch { scale, x, y } => format!("pinch x{scale:.2} at ({x:.0}, {y:.0})"),
        Gesture::PinchEnd { scale } => format!("pinch end x{scale:.2}"),
        Gesture::HeldDrag { dx, dy } => format!("held drag ({dx:.0}, {dy:.0})"),
        Gesture::HeldDragEnd { dx, dy } => format!("held drag end ({dx:.0}, {dy:.0})"),
    }
}

impl Demo for PadDemo {
    fn event(&mut self, ev: &UiEvent, _cx: &mut Ctx) -> bool {
        match ev {
            UiEvent::Gesture(g) => {
                match g {
                    Gesture::Tap { .. } => self.taps += 1,
                    Gesture::LongPress { .. } => self.presses += 1,
                    Gesture::DragStart { .. } => self.drags += 1,
                    Gesture::Swipe(_) => self.swipes += 1,
                    Gesture::Pinch { .. } => self.pinches += 1,
                    _ => {}
                }
                // drags come many times: the last line is replaced while the kind stays the same
                let name = g_name(g);
                let same = |a: &str, b: &str| a.split(' ').next() == b.split(' ').next() && a.contains("drag (") && b.contains("drag (") || a.starts_with("pinch x") && b.starts_with("pinch x");
                if self.last.last().is_some_and(|l| same(l, &name)) {
                    self.last.pop();
                }
                self.last.push(name);
                if self.last.len() > 6 {
                    self.last.remove(0);
                }
                true
            }
            UiEvent::Action(a) => *a == PAD,
            _ => false,
        }
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, _h: Hover, _cx: &UiCx) {
        widgets::panel(c, th, m, area);
        let inner = area.inset(m.gap(Space::Md));
        let mut y = inner.y + caption(c, th, m, inner, "Tap, press, drag, swipe and pinch on this pad.");
        let counts = format!("taps {} · presses {} · drags {} · swipes {} · pinches {}", self.taps, self.presses, self.drags, self.swipes, self.pinches);
        y += caption(c, th, m, Rect::new(inner.x, y, inner.w, inner.bottom() - y), &counts);
        let pad = Rect::new(inner.x, y, inner.w, (inner.bottom() - y).max(0.0));
        c.rrect(pad, m.radius(iyakki_ui_sdk::tokens::Radius::Md), th.well);
        c.outline(pad, m.radius(iyakki_ui_sdk::tokens::Radius::Md), m.line(iyakki_ui_sdk::tokens::Line::Normal), th.border);
        c.hit(pad, Hit::new(PAD, "Gesture pad", Role::Button));
        let size = m.size(TypeRole::Body);
        let lh = m.leading(size);
        let mut ty = pad.y + m.gap(Space::Md);
        for l in &self.last {
            if ty + lh > pad.bottom() {
                break;
            }
            let t = fit(c, size, l, TextStyle::Mono, pad.w - 2.0 * m.gap(Space::Md));
            c.text(pad.x + m.gap(Space::Md), ty, size, th.text, &t, TextStyle::Mono);
            ty += lh;
        }
    }

    fn note(&self) -> String {
        format!("{} taps, {} drags, {} swipes, {} pinches", self.taps, self.drags, self.swipes, self.pinches)
    }
}

// ---- the refresh heartbeat -------------------------------------------------------------------------------------------------------------

const ASK: u32 = BASE;

struct RefreshDemo {
    every: u32,
    count: usize,
    asks: usize,
    last_at: Option<u64>,
    interval: Option<u64>,
    fastest: Option<u64>,
}

impl RefreshDemo {
    fn new(state: &str) -> RefreshDemo {
        // Busy asks for the fastest the host allows (it never goes under 250 ms)
        RefreshDemo { every: if is_busy(state) { 100 } else { 1000 }, count: 0, asks: 0, last_at: None, interval: None, fastest: None }
    }
}

impl Demo for RefreshDemo {
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool {
        if let UiEvent::Action(ASK) = ev {
            self.asks += 1;
            cx.say(format!("asked now ({} asks, refreshes stay at {})", self.asks, self.count));
            return true;
        }
        false
    }

    fn refresh(&mut self, cx: &mut Ctx) {
        self.count += 1;
        if let Some(prev) = self.last_at {
            let d = cx.now_ms.saturating_sub(prev);
            self.interval = Some(d);
            self.fastest = Some(self.fastest.map_or(d, |f| f.min(d)));
        }
        self.last_at = Some(cx.now_ms);
        cx.say(format!("refresh {} after {} ms", self.count, self.interval.unwrap_or(0)));
    }

    fn refresh_every(&self) -> Option<u32> {
        Some(self.every)
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, _h: Hover, _cx: &UiCx) {
        widgets::panel(c, th, m, area);
        let inner = area.inset(m.gap(Space::Md));
        let text = format!(
            "Asked the host for a refresh every {} ms ({}).\nRefreshes received: {}\nTime since the one before: {}\nShortest time between two: {}\nAsk now was pressed {} times.",
            self.every,
            if self.every < 250 { "the host never goes under 250 ms" } else { "the normal pace" },
            self.count,
            self.interval.map_or("none yet".to_string(), |d| format!("{d} ms")),
            self.fastest.map_or("none yet".to_string(), |d| format!("{d} ms")),
            self.asks
        );
        let used = paragraph(c, th, m, inner, &text, TypeRole::Body, false);
        let rest = Rect::new(inner.x, inner.y + used + m.gap(Space::Md), inner.w, (inner.bottom() - inner.y - used - m.gap(Space::Md)).max(0.0));
        button_row(c, th, m, rest, &[("Ask now", ASK)]);
    }

    fn note(&self) -> String {
        format!("{} refreshes", self.count)
    }
}
