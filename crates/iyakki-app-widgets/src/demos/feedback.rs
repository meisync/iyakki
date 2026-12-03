//! Toasts, status line, tooltip and hover, cards and icons.

use iyakki_ui_sdk::canvas::{Canvas, Hit, Role};
use iyakki_ui_sdk::cards::{self, Stat, Tone};
use iyakki_ui_sdk::cx::{Hover, UiCx};
use iyakki_ui_sdk::event::{Gesture, UiEvent};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::icons;
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::toast::{Kind, StatusLine, Toasts, Tooltip};
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets;

use super::{button_row, caption, is_busy, is_empty, is_error, is_long, paragraph, Ctx, Demo, BASE, LONG_TEXT};

/// The room given to a title or a bar inside a scroll area (it uses what it needs), and to a grid or a legend (as much as it wants).
const ROOM: f32 = 100.0;
const TALL: f32 = 2000.0;

pub fn make(id: &str, state: &str) -> Option<Box<dyn Demo>> {
    match id {
        "toasts" => Some(Box::new(ToastDemo::new(state))),
        "statusline" => Some(Box::new(StatusDemo::new(state))),
        "tooltip" => Some(Box::new(TipDemo::new())),
        "cards" => Some(Box::new(CardsDemo::new(state))),
        "icons" => Some(Box::new(IconsDemo::new())),
        _ => None,
    }
}

// ---- toasts -------------------------------------------------------------------------------------------------------------------------------

const B_INFO: u32 = BASE;
const B_GOOD: u32 = BASE + 1;
const B_WARN: u32 = BASE + 2;
const B_ERROR: u32 = BASE + 3;
const TOASTS: u32 = BASE + 50;

struct ToastDemo {
    toasts: Toasts,
    error_only: bool,
    n: usize,
}

impl ToastDemo {
    fn new(state: &str) -> ToastDemo {
        ToastDemo { toasts: Toasts::new(TOASTS), error_only: is_error(state), n: 0 }
    }
}

impl Demo for ToastDemo {
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool {
        let UiEvent::Action(a) = ev else { return false };
        if self.toasts.owns(*a) {
            self.toasts.action(*a);
            cx.say("a toast was pressed and goes");
            return true;
        }
        self.n += 1;
        let (text, kind) = match *a {
            B_INFO => (format!("Info number {}: your file is ready.", self.n), Kind::Info),
            B_GOOD => (format!("Done number {}: saved.", self.n), Kind::Good),
            B_WARN => (format!("Warning number {}: the disk is nearly full.", self.n), Kind::Warn),
            B_ERROR => (format!("Error number {}: the server did not answer.", self.error_only as u8 + self.n as u8), Kind::Error),
            _ => {
                self.n -= 1;
                return false;
            }
        };
        self.toasts.push(&text, kind);
        cx.say(format!("pushed {kind:?}; {} showing", self.toasts.len()));
        true
    }

    fn tick(&mut self, _cx: &mut Ctx) {
        self.toasts.tick();
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, _h: Hover, _cx: &UiCx) {
        widgets::panel(c, th, m, area);
        let inner = area.inset(m.gap(Space::Md));
        let used = button_row(c, th, m, inner, &[("Info", B_INFO), ("OK", B_GOOD), ("Warning", B_WARN), ("Error", B_ERROR)]);
        let y = inner.y + used + m.gap(Space::Md);
        paragraph(c, th, m, Rect::new(inner.x, y, inner.w, (inner.bottom() - y).max(0.0)), &format!("{} showing. A toast goes after about 4 s (an error after 8 s) or when you press it.", self.toasts.len()), TypeRole::Body, true);
        self.toasts.draw(c, th, m, area);
    }

    fn note(&self) -> String {
        format!("{} toasts showing", self.toasts.len())
    }
}

// ---- status line --------------------------------------------------------------------------------------------------------------------------

const S_OK: u32 = BASE;
const S_INFO: u32 = BASE + 1;
const S_ERR: u32 = BASE + 2;
const S_CLEAR: u32 = BASE + 3;
const S_LINE: u32 = BASE + 4;

struct StatusDemo {
    line: StatusLine,
    long: bool,
}

impl StatusDemo {
    fn new(state: &str) -> StatusDemo {
        let mut line = StatusLine::new(S_LINE);
        if is_error(state) {
            line.set("The file could not be saved: the disk is full.", Kind::Error);
        }
        StatusDemo { line, long: is_long(state) }
    }
}

impl Demo for StatusDemo {
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool {
        let UiEvent::Action(a) = ev else { return false };
        let tail = if self.long { format!(" {LONG_TEXT}") } else { String::new() };
        match *a {
            S_OK => self.line.set(&format!("Saved the file.{tail}"), Kind::Good),
            S_INFO => self.line.set(&format!("Checking for updates.{tail}"), Kind::Info),
            S_ERR => self.line.set(&format!("Could not reach the server.{tail}"), Kind::Error),
            S_CLEAR => self.line.clear(),
            _ => return false,
        }
        cx.say(format!("line is now {:?}", self.line.text().chars().take(40).collect::<String>()));
        true
    }

    fn tick(&mut self, _cx: &mut Ctx) {
        self.line.tick();
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, _h: Hover, _cx: &UiCx) {
        widgets::panel(c, th, m, area);
        let inner = area.inset(m.gap(Space::Md));
        let used = button_row(c, th, m, inner, &[("Set OK", S_OK), ("Set info", S_INFO), ("Set error", S_ERR), ("Clear", S_CLEAR)]);
        let y = inner.y + used + m.gap(Space::Md);
        let room = StatusLine::room(m);
        self.line.draw(c, th, m, Rect::new(inner.x, y, inner.w, room));
        paragraph(c, th, m, Rect::new(inner.x, y + room + m.gap(Space::Sm), inner.w, (inner.bottom() - y - room).max(0.0)), "The line above keeps its room when it is empty, so the buttons never move.", TypeRole::Body, true);
    }

    fn note(&self) -> String {
        self.line.text().to_string()
    }
}

// ---- tooltip and hover --------------------------------------------------------------------------------------------------------------------

const T_SAVE: u32 = BASE;
const T_OPEN: u32 = BASE + 1;
const T_DELETE: u32 = BASE + 2;
const T_EDGE: u32 = BASE + 3;
const ROW0: u32 = BASE + 10;

struct TipDemo {
    tip: Tooltip,
    spots: Vec<(Rect, u32)>,
    pressed: String,
}

impl TipDemo {
    fn new() -> TipDemo {
        let mut tip = Tooltip::new();
        tip.tip(T_SAVE, "Save the file in your home folder");
        tip.tip(T_OPEN, "Open a file from your home folder");
        tip.tip(T_DELETE, "Move the file to the trash: you can bring it back");
        tip.tip(T_EDGE, "This button is at the right edge: its tip stays inside the pane");
        TipDemo { tip, spots: Vec::new(), pressed: "Nothing pressed yet.".into() }
    }
}

impl Demo for TipDemo {
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool {
        match ev {
            UiEvent::Action(a) if matches!(*a, T_SAVE | T_OPEN | T_DELETE | T_EDGE) => {
                self.pressed = format!("Pressed button {}.", a - BASE);
                self.tip.hide();
                cx.say(self.pressed.clone());
                true
            }
            UiEvent::Action(a) if *a >= ROW0 && *a < ROW0 + 5 => {
                cx.say(format!("row {} pressed", a - ROW0));
                true
            }
            UiEvent::Gesture(Gesture::LongPress { x, y }) => {
                if let Some((_, a)) = self.spots.iter().find(|(r, _)| r.contains(*x, *y)) {
                    self.tip.peek(*a, (*x, *y));
                    cx.say("tip asked by a long press");
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    fn tick(&mut self, cx: &mut Ctx) {
        self.tip.update(cx.hover.action, cx.hover.at);
        if self.tip.tick() {
            cx.say(if self.tip.shown().is_some() { "tip shown" } else { "tip hidden" });
        }
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, hover: Hover, _cx: &UiCx) {
        widgets::panel(c, th, m, area);
        let inner = area.inset(m.gap(Space::Md));
        self.spots.clear();
        let size = m.size(TypeRole::Label);
        let gap = m.gap(Space::Sm);
        let h = m.control_h().max(size * 1.9);
        let mut x = inner.x;
        let mut y = inner.y;
        for (label, a) in [("Save", T_SAVE), ("Open", T_OPEN), ("Delete", T_DELETE)] {
            let w = (c.measure(size, label, iyakki_ui_sdk::canvas::TextStyle::Bold) + 2.0 * m.gap(Space::Lg) + 2.0 * m.gap(Space::Xxs)).max(m.control_h());
            if x + w > inner.right() && x > inner.x {
                x = inner.x;
                y += h + gap;
            }
            let r = widgets::button(c, th, m, Rect::new(x, y, w, h), label, a, false);
            self.spots.push((r, a));
            x += w + gap;
        }
        // one button at the right edge
        let ew = m.em(5.0).min(inner.w);
        let edge = widgets::button(c, th, m, Rect::new(inner.right() - ew, y + h + gap, ew, h), "Edge", T_EDGE, false);
        self.spots.push((edge, T_EDGE));
        y += 2.0 * (h + gap);
        y += caption(c, th, m, Rect::new(inner.x, y, inner.w, (inner.bottom() - y).max(0.0)), "Rest the mouse on a button, or long press it. Move over the rows:");
        for i in 0..5u32 {
            if y + m.control_h() > inner.bottom() {
                break;
            }
            let lit = hover.action == Some(ROW0 + i);
            widgets::row(c, th, m, Rect::new(inner.x, y, inner.w, m.control_h()), &format!("Row {i}{}", if lit { " (under the pointer)" } else { "" }), lit, ROW0 + i);
            y += m.control_h() + m.gap(Space::Xs);
        }
        let _ = &self.pressed;
        self.tip.draw(c, th, m, area);
    }

    fn note(&self) -> String {
        self.pressed.clone()
    }
}

// ---- cards -------------------------------------------------------------------------------------------------------------------------------

const CHIP0: u32 = BASE + 10;
const EMPTY_BTN: u32 = BASE + 5;
const CARD0: u32 = BASE + 30;

struct CardsDemo {
    scroll: ScrollArea,
    chip: usize,
    mode: &'static str,
    long: bool,
    error: bool,
    busy: bool,
    empty: bool,
}

impl CardsDemo {
    fn new(state: &str) -> CardsDemo {
        CardsDemo { scroll: ScrollArea::new(BASE + 100), chip: 0, mode: "", long: is_long(state), error: is_error(state), busy: is_busy(state), empty: is_empty(state) }
    }
}

impl Demo for CardsDemo {
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool {
        if let UiEvent::Action(a) = ev {
            if (CHIP0..CHIP0 + 5).contains(a) {
                self.chip = (*a - CHIP0) as usize;
                cx.say(format!("chip {} chosen", self.chip));
                return true;
            }
            if *a == EMPTY_BTN {
                cx.say("the empty state's button was pressed");
                return true;
            }
            if (CARD0..CARD0 + 4).contains(a) {
                cx.say(format!("stat card {} pressed", a - CARD0));
                return true;
            }
        }
        self.scroll.event(ev)
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, _h: Hover, _cx: &UiCx) {
        widgets::panel(c, th, m, area);
        let inner = area.inset(m.gap(Space::Md));
        if self.empty {
            cards::empty_state(c, th, m, inner, "Nothing here yet", "When you add something it shows up here. Press the button to add the first one.", Some(("Add one", EMPTY_BTN)));
            return;
        }
        let (chip, long, error, busy) = (self.chip, self.long, self.error, self.busy);
        let _ = self.mode;
        self.scroll.draw(c, th, m, inner, &mut |cv, view| {
            let gap = m.gap(Space::Md);
            let mut y = 0.0;
            let name = |s: &str| if long { format!("{s} {LONG_TEXT}") } else { s.to_string() };
            y += cards::section_title(cv, th, m, Rect::new(0.0, y, view.w, ROOM), "Badges") + gap;
            let mut x = 0.0;
            let tones = [("Neutral", Tone::Neutral), ("Info", Tone::Accent), ("Good", Tone::Ok), ("Warning", Tone::Warn), ("Error", if error { Tone::Err } else { Tone::Err })];
            let mut row_h = 0.0f32;
            for (t, tone) in tones {
                let text = if long { &LONG_TEXT[..40] } else { t };
                // wrap before a badge that would run off the right edge
                if x > 0.0 && x + cards::badge_width(cv, m, text) > view.w {
                    x = 0.0;
                    y += row_h + gap;
                    row_h = 0.0;
                }
                let r = cards::badge(cv, th, m, (x, y), view.w, text, tone);
                x += r.w + gap;
                row_h = row_h.max(r.h);
            }
            y += row_h + gap;
            y += cards::section_title(cv, th, m, Rect::new(0.0, y, view.w, ROOM), "Chips") + gap;
            let mut x = 0.0;
            let mut row_h = 0.0f32;
            for (i, t) in ["All", "Unread", "Starred", "Work", "Home"].iter().enumerate() {
                let w = m.em(7.0);
                if x + w > view.w && x > 0.0 {
                    x = 0.0;
                    y += row_h + gap;
                    row_h = 0.0;
                }
                let r = cards::chip(cv, th, m, (x, y), w, t, chip == i, CHIP0 + i as u32);
                x += r.w + gap;
                row_h = row_h.max(r.h);
            }
            y += row_h + gap;
            y += cards::section_title(cv, th, m, Rect::new(0.0, y, view.w, ROOM), "Progress") + gap;
            let fr: [(f32, &str); 3] = if error { [(1.7, "170 % (clamped)"), (-0.2, "-20 % (clamped)"), (f32::NAN, "not a number")] } else if busy { [(0.05, "5 %"), (0.5, "50 %"), (0.95, "95 %")] } else { [(0.3, "30 %"), (0.65, "65 %"), (1.0, "done")] };
            for (i, (f, t)) in fr.iter().enumerate() {
                let r = cards::progress_bar(cv, th, m, Rect::new(0.0, y, view.w, ROOM), &name(&format!("Task {}", i + 1)), *f, t, [Tone::Accent, Tone::Warn, Tone::Ok][i]);
                y += r.h + gap;
            }
            y += cards::section_title(cv, th, m, Rect::new(0.0, y, view.w, ROOM), "Stats") + gap;
            let stats = [
                Stat { label: "Files", value: "1,284", detail: "12 new today", tone: Tone::Accent, action: Some(CARD0) },
                Stat { label: "Disk used", value: "64 %", detail: "of 512 GB", tone: Tone::Warn, action: Some(CARD0 + 1) },
                Stat { label: "Errors", value: if error { "17" } else { "0" }, detail: "last 24 hours", tone: if error { Tone::Err } else { Tone::Ok }, action: Some(CARD0 + 2) },
                Stat { label: "Uptime", value: "12 days", detail: "", tone: Tone::Neutral, action: None },
            ];
            y += cards::stat_grid(cv, th, m, Rect::new(0.0, y, view.w, TALL), &stats) + gap;
            y += cards::section_title(cv, th, m, Rect::new(0.0, y, view.w, ROOM), "Legend") + gap;
            let cols = [widgets::series_color(th, 0), widgets::series_color(th, 1), widgets::series_color(th, 2)];
            y += cards::legend(cv, th, m, Rect::new(0.0, y, view.w, TALL), &["Model one", "Model two", "A model with a longer name"], &cols) + gap;
            y
        });
    }

    fn note(&self) -> String {
        format!("chip {}", self.chip)
    }
}

// ---- icons ------------------------------------------------------------------------------------------------------------------------------

const ICON0: u32 = BASE + 10;

struct IconsDemo {
    scroll: ScrollArea,
    last: String,
}

impl IconsDemo {
    fn new() -> IconsDemo {
        IconsDemo { scroll: ScrollArea::new(BASE), last: "Press an icon to see its name.".into() }
    }
}

impl Demo for IconsDemo {
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool {
        if let UiEvent::Action(a) = ev {
            if let Some(n) = a.checked_sub(ICON0).and_then(|i| icons::NAMES.get(i as usize)) {
                self.last = format!("Icon {n}");
                cx.say(format!("icon {n} pressed"));
                return true;
            }
        }
        self.scroll.event(ev)
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, _h: Hover, _cx: &UiCx) {
        widgets::panel(c, th, m, area);
        let inner = area.inset(m.gap(Space::Md));
        let foot = m.size(TypeRole::Caption) + m.gap(Space::Xs);
        let window = Rect::new(inner.x, inner.y, inner.w, (inner.h - foot).max(0.0));
        self.scroll.draw(c, th, m, window, &mut |cv, view| {
            let cell_w = m.em(6.0).min(view.w).max(1.0);
            let per = ((view.w / cell_w).floor() as usize).max(1);
            let cell_h = m.control_h().max(m.size(TypeRole::Label) * 2.4) + m.size(TypeRole::Caption);
            for (i, n) in icons::NAMES.iter().enumerate() {
                let (col, line) = (i % per, i / per);
                let r = Rect::new(col as f32 * cell_w, line as f32 * cell_h, cell_w, cell_h);
                if r.bottom() < view.top || r.y > view.top + view.h {
                    continue;
                }
                let ir = Rect::new(r.x + r.w / 2.0 - m.control_h() / 2.0, r.y, m.control_h(), m.control_h());
                cv.icon_weighted(n, ir, th.text, m.skin.icon_weight);
                let size = m.size(TypeRole::Caption);
                let t = iyakki_ui_sdk::canvas::fit(cv, size, n, iyakki_ui_sdk::canvas::TextStyle::Regular, r.w);
                let tw = cv.measure(size, &t, iyakki_ui_sdk::canvas::TextStyle::Regular);
                cv.text(r.x + (r.w - tw) / 2.0, r.y + m.control_h(), size, th.dim, &t, iyakki_ui_sdk::canvas::TextStyle::Regular);
                cv.hit(r, Hit::new(ICON0 + i as u32, format!("Icon {n}"), Role::Button));
            }
            (icons::NAMES.len().div_ceil(per)) as f32 * cell_h
        });
        caption(c, th, m, Rect::new(inner.x, window.bottom() + m.gap(Space::Xxs), inner.w, foot), &self.last);
    }

    fn note(&self) -> String {
        self.last.clone()
    }
}
