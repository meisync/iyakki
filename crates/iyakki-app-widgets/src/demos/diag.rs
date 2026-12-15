//! The input diagnostics: the pointer monitor, the key monitor and the text input monitor. Each shows the raw events it is given, in full (these pages
//! are the ones where characters are shown, and no secret field is on them).

use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::cx::{Hover, UiCx};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::multiline::{EnterMode, MultiLine, Outcome};
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::{Line, Radius, Space};
use iyakki_ui_sdk::widgets;

use super::{caption, is_long, Ctx, Demo, BASE, LONG_TEXT};
use crate::log::{describe, Log};

pub fn make(id: &str, state: &str) -> Option<Box<dyn Demo>> {
    match id {
        "pointers" => Some(Box::new(Monitor::new("Pointer pad", "Touch, click, drag or turn the wheel here.", Kind::Pointers))),
        "keys" => Some(Box::new(Monitor::new("Key pad", "Press keys here: letters, Ctrl, Alt, Shift, Home, End, PageUp, PageDown, F1 to F12, Esc.", Kind::Keys))),
        "textin" => Some(Box::new(TextMonitor::new(state))),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Pointers,
    Keys,
}

const PAD: u32 = BASE;

struct Monitor {
    name: &'static str,
    help: &'static str,
    kind: Kind,
    log: Log,
    down: Vec<u32>,
    max_fingers: usize,
}

impl Monitor {
    fn new(name: &'static str, help: &'static str, kind: Kind) -> Monitor {
        Monitor { name, help, kind, log: Log::default(), down: Vec::new(), max_fingers: 0 }
    }
}

fn draw_lines(c: &mut dyn Canvas, th: &Theme, m: &Metrics, pad: Rect, lines: &[String]) {
    let size = m.size(TypeRole::Small);
    let lh = m.leading(size);
    let room = ((pad.h - 2.0 * m.gap(Space::Sm)) / lh).floor().max(0.0) as usize;
    let start = lines.len().saturating_sub(room);
    let mut y = pad.y + m.gap(Space::Sm);
    for l in &lines[start..] {
        let t = fit(c, size, l, TextStyle::Mono, pad.w - 2.0 * m.gap(Space::Md));
        c.text(pad.x + m.gap(Space::Md), y, size, th.text, &t, TextStyle::Mono);
        y += lh;
    }
}

impl Demo for Monitor {
    fn event(&mut self, ev: &UiEvent, _cx: &mut Ctx) -> bool {
        let wanted = match (self.kind, ev) {
            (Kind::Pointers, UiEvent::Pointer(p)) => {
                match p.phase {
                    Phase::Down => {
                        if !self.down.contains(&p.id) {
                            self.down.push(p.id);
                        }
                        self.max_fingers = self.max_fingers.max(self.down.len());
                    }
                    Phase::Up | Phase::Cancel => self.down.retain(|i| *i != p.id),
                    Phase::Move => {}
                }
                true
            }
            (Kind::Pointers, UiEvent::Wheel(_) | UiEvent::Gesture(_)) => true,
            (Kind::Keys, UiEvent::Key(_) | UiEvent::KeyMod(..)) => true,
            _ => false,
        };
        if wanted {
            if let Some(l) = describe(ev, true) {
                self.log.push(l);
            }
        }
        wanted
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, _h: Hover, _cx: &UiCx) {
        widgets::panel(c, th, m, area);
        let inner = area.inset(m.gap(Space::Md));
        let mut y = inner.y + caption(c, th, m, inner, self.help);
        if self.kind == Kind::Pointers {
            let l = format!("fingers down {} (most {}) · {} events", self.down.len(), self.max_fingers, self.log.total);
            y += caption(c, th, m, Rect::new(inner.x, y, inner.w, (inner.bottom() - y).max(0.0)), &l);
        }
        let pad = Rect::new(inner.x, y, inner.w, (inner.bottom() - y).max(0.0));
        let rad = m.radius(Radius::Md);
        c.rrect(pad, rad, th.well);
        c.outline(pad, rad, m.line(Line::Normal), th.border);
        c.hit(pad, Hit::new(PAD, self.name, Role::Button));
        draw_lines(c, th, m, pad, self.log.lines());
    }

    fn uses_esc(&self) -> bool {
        self.kind == Kind::Keys
    }

    fn wants_all_keys(&self) -> bool {
        self.kind == Kind::Keys
    }

    fn shows_text(&self) -> bool {
        true
    }

    fn note(&self) -> String {
        format!("{} events seen", self.log.total)
    }
}

// ---- the text input monitor -------------------------------------------------------------------------------------------------------------

struct TextMonitor {
    field: MultiLine,
    log: Log,
    texts: usize,
    chars: usize,
}

impl TextMonitor {
    fn new(state: &str) -> TextMonitor {
        let mut f = MultiLine::new(BASE, "Type here");
        f.placeholder = "Type, paste or compose here".into();
        f.enter = EnterMode::Newline;
        if is_long(state) {
            f.set(&format!("{LONG_TEXT} {LONG_TEXT}"));
        }
        TextMonitor { field: f, log: Log::default(), texts: 0, chars: 0 }
    }
}

impl Demo for TextMonitor {
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool {
        match ev {
            UiEvent::Text(t) => {
                self.texts += 1;
                self.chars += t.chars().count();
            }
            UiEvent::Key(UiKey::Char(_)) => self.chars += 1,
            _ => {}
        }
        if matches!(ev, UiEvent::Text(_) | UiEvent::Key(_) | UiEvent::KeyMod(..)) {
            if let Some(l) = describe(ev, true) {
                self.log.push(l);
            }
        }
        match self.field.event(ev) {
            Outcome::Ignored => false,
            Outcome::Copy(t) | Outcome::Cut(t) => {
                cx.copy = Some(t);
                true
            }
            _ => true,
        }
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, _h: Hover, _cx: &UiCx) {
        widgets::panel(c, th, m, area);
        let inner = area.inset(m.gap(Space::Md));
        let h = self.field.height(c, m, inner.w).min(inner.h / 2.0).max(m.control_h());
        let used = self.field.draw(c, th, m, Rect::new(inner.x, inner.y, inner.w, h)).h.max(h);
        let mut y = inner.y + used + m.gap(Space::Sm);
        let line = format!("{} text events, {} characters in all, field holds {}", self.texts, self.chars, self.field.len());
        y += caption(c, th, m, Rect::new(inner.x, y, inner.w, (inner.bottom() - y).max(0.0)), &line);
        let pad = Rect::new(inner.x, y, inner.w, (inner.bottom() - y).max(0.0));
        let rad = m.radius(Radius::Md);
        c.rrect(pad, rad, th.well);
        c.outline(pad, rad, m.line(Line::Normal), th.border);
        draw_lines(c, th, m, pad, self.log.lines());
    }

    fn wants_keyboard(&self) -> bool {
        self.field.wants_keyboard()
    }

    fn uses_esc(&self) -> bool {
        self.field.focus()
    }

    fn wants_all_keys(&self) -> bool {
        true
    }

    fn shows_text(&self) -> bool {
        true
    }

    fn note(&self) -> String {
        format!("{} text events", self.texts)
    }
}
