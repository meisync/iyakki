//! Multi-line text field and rich text.

use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::{Hover, UiCx};
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::multiline::{EnterMode, MultiLine, Outcome};
use iyakki_ui_sdk::richtext::{RichEvent, RichText};
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets;

use super::{caption, is_empty, is_error, is_long, is_many, is_one, Ctx, Demo, BASE, LONG_TEXT};

pub fn make(id: &str, state: &str) -> Option<Box<dyn Demo>> {
    match id {
        "multiline" => Some(Box::new(MultiDemo::new(state))),
        "richtext" => Some(Box::new(RichDemo::new(state))),
        _ => None,
    }
}

const LIMIT: usize = 400;

struct MultiDemo {
    ml: MultiLine,
}

impl MultiDemo {
    fn new(state: &str) -> MultiDemo {
        let mut ml = MultiLine::new(BASE, "Notes");
        ml.placeholder = "Write something here".into();
        ml.enter = EnterMode::Newline;
        ml.set_max(LIMIT);
        if is_one(state) {
            ml.set("A single short line.");
        } else if is_many(state) {
            ml.set(&(1..=20).map(|i| format!("Line {i} of the sample note")).collect::<Vec<_>>().join("\n"));
        } else if is_long(state) {
            ml.set(&format!("{LONG_TEXT} {LONG_TEXT}"));
        } else if is_empty(state) {
            ml.set("");
        }
        MultiDemo { ml }
    }
}

impl Demo for MultiDemo {
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool {
        match self.ml.event(ev) {
            Outcome::Ignored => false,
            Outcome::Used => true,
            Outcome::Edited => {
                cx.say(format!("edited: {} characters, caret at {}", self.ml.len(), self.ml.caret()));
                true
            }
            Outcome::Submit(t) => {
                cx.say(format!("submit asked with {} characters", t.chars().count()));
                true
            }
            Outcome::Copy(t) | Outcome::Cut(t) => {
                cx.say(format!("copy of {} characters", t.chars().count()));
                cx.copy = Some(t);
                true
            }
            Outcome::PasteWanted => {
                cx.say("paste wanted: the host gives the copied text back as a text event");
                true
            }
        }
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, _h: Hover, _cx: &UiCx) {
        widgets::panel(c, th, m, area);
        let inner = area.inset(m.gap(Space::Md));
        let h = self.ml.height(c, m, inner.w).min(inner.h);
        let used = self.ml.draw(c, th, m, Rect::new(inner.x, inner.y, inner.w, h)).h;
        let y = inner.y + used.max(h) + m.gap(Space::Sm);
        let line = format!("{} of {} characters, {} lines", self.ml.len(), self.ml.max(), self.ml.line_count());
        caption(c, th, m, Rect::new(inner.x, y, inner.w, (inner.bottom() - y).max(0.0)), &line);
    }

    fn wants_keyboard(&self) -> bool {
        self.ml.wants_keyboard()
    }

    fn uses_esc(&self) -> bool {
        self.ml.focus()
    }

    fn wants_all_keys(&self) -> bool {
        true
    }

    fn note(&self) -> String {
        format!("{} characters", self.ml.len())
    }
}

const SAMPLE: &str = "## Backup guide\n\nBefore you start, read [the guide](https://example.org/guide) and **save your work**. *Italic is drawn muted.*\n\n- first step: plug in the drive\n- second step: open `Disks`\n  - nested: choose the drive\n- third step: press Start\n\n1. numbered one\n2. numbered two\n\n```\niyakki backup --now\n```\n\nA misleading link: [https://bank.example.com](https://evil.example.net/login)\n\nA script link: [click me](javascript:alert(1))\n\nA bare address: https://example.org/plain";

struct RichDemo {
    text: RichText,
    scroll: ScrollArea,
    last: String,
}

impl RichDemo {
    fn new(state: &str) -> RichDemo {
        let mut t = RichText::new(BASE + 10);
        let text = if is_long(state) {
            format!("{SAMPLE}\n\n{LONG_TEXT}\n\n{LONG_TEXT}")
        } else if is_error(state) {
            "**bold never closed and `code never closed and [link](no end and ```\nan unclosed fence runs to the end\n[ok](https://example.org)".to_string()
        } else {
            SAMPLE.to_string()
        };
        t.set_text(&text);
        RichDemo { text: t, scroll: ScrollArea::new(BASE), last: "Nothing pressed yet.".into() }
    }
}

impl Demo for RichDemo {
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool {
        match self.text.event(ev) {
            RichEvent::None => {}
            RichEvent::Changed => return true,
            RichEvent::Link { url, text, web, deceptive } => {
                self.last = format!("Link {text:?} goes to {url:?} (web {web}, misleading {deceptive}). Nothing is opened here.");
                cx.say(format!("link {url:?} web={web} misleading={deceptive}"));
                return true;
            }
            RichEvent::Copy(t) | RichEvent::CopyCode(t) => {
                cx.say(format!("copy of {} characters", t.chars().count()));
                cx.copy = Some(t);
                return true;
            }
            RichEvent::Selected { x, y } => {
                cx.say(format!("word selected at ({x:.0}, {y:.0})"));
                return true;
            }
        }
        // the scroll area gets what the text did not use
        if let UiEvent::Action(a) = ev {
            if self.text.owns(*a) {
                return true;
            }
        }
        self.scroll.event(ev)
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, hover: Hover, _cx: &UiCx) {
        widgets::panel(c, th, m, area);
        let inner = area.inset(m.gap(Space::Md));
        let foot = m.size(TypeRole::Caption) + m.gap(Space::Xs);
        let window = Rect::new(inner.x, inner.y, inner.w, (inner.h - foot).max(0.0));
        self.text.set_hover(hover.action);
        let text = &mut self.text;
        self.scroll.draw(c, th, m, window, &mut |cv, view| text.draw_in_scroll(cv, th, m, view, (window.x, window.y - view.top)));
        caption(c, th, m, Rect::new(inner.x, window.bottom() + m.gap(Space::Xxs), inner.w, foot), &self.last);
    }

    fn wants_all_keys(&self) -> bool {
        true
    }

    fn note(&self) -> String {
        self.last.clone()
    }
}
