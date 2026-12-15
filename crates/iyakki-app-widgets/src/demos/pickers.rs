//! Picker and path field.

use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::{Hover, UiCx};
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::files::MemFiles;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::Item;
use iyakki_ui_sdk::pathfield::{PathEvent, PathField, PickMode};
use iyakki_ui_sdk::picker::{Picker, PickerEvent};
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets;

use super::{caption, is_disabled, is_empty, is_error, is_one, paragraph, Ctx, Demo, BASE};

pub fn make(id: &str, state: &str) -> Option<Box<dyn Demo>> {
    match id {
        "picker" => Some(Box::new(PickerDemo::new(state))),
        "pathfield" => Some(Box::new(PathDemo::new(state))),
        _ => None,
    }
}

const LANGS: [&str; 24] = [
    "Arabic", "Bengali", "Chinese", "Czech", "Dutch", "English", "French", "German", "Greek", "Hindi", "Hungarian", "Italian", "Japanese", "Korean", "Malay", "Persian", "Polish", "Portuguese", "Russian", "Spanish", "Tamil", "Thai", "Turkish", "Vietnamese",
];

struct PickerDemo {
    picker: Picker,
    note: String,
}

impl PickerDemo {
    fn new(state: &str) -> PickerDemo {
        let mut p = Picker::new(BASE, "Language");
        let items: Vec<Item> = if is_empty(state) {
            Vec::new()
        } else if is_one(state) {
            vec![Item::new("en", "English")]
        } else {
            LANGS.iter().map(|l| Item::new(&l.to_lowercase(), l).with_detail(&format!("{} speakers", l.len() * 13))).collect()
        };
        p.set_options(items);
        p.disabled = is_disabled(state);
        PickerDemo { picker: p, note: "No language chosen yet.".into() }
    }

    fn done(&mut self, r: PickerEvent, cx: &mut Ctx) {
        match r {
            PickerEvent::Opened => cx.say("panel opened"),
            PickerEvent::Closed => cx.say("panel closed without a choice"),
            PickerEvent::Chosen(id) => {
                self.note = format!("Chosen: {}.", self.picker.value_label());
                cx.say(format!("chosen {id}"));
            }
            PickerEvent::None => {}
        }
    }
}

impl Demo for PickerDemo {
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool {
        let r = match ev {
            UiEvent::Action(a) if self.picker.owns(*a) => self.picker.action(*a),
            UiEvent::Key(k) => self.picker.key(*k),
            UiEvent::Text(t) => {
                self.picker.text(t);
                PickerEvent::None
            }
            UiEvent::Wheel(n) => {
                self.picker.wheel(*n);
                PickerEvent::None
            }
            UiEvent::Gesture(g) => {
                self.picker.gesture(g);
                PickerEvent::None
            }
            _ => return false,
        };
        self.done(r, cx);
        true
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, _h: Hover, _cx: &UiCx) {
        widgets::panel(c, th, m, area);
        let inner = area.inset(m.gap(Space::Md));
        let mut y = inner.y + caption(c, th, m, inner, "Language");
        let field = Rect::new(inner.x, y, inner.w, m.control_h());
        y += m.control_h() + m.gap(Space::Md);
        paragraph(c, th, m, Rect::new(inner.x, y, inner.w, (inner.bottom() - y).max(0.0)), &self.note, TypeRole::Body, true);
        self.picker.draw(c, th, m, field, area);
    }

    fn wants_keyboard(&self) -> bool {
        self.picker.is_open() && self.picker.options().len() > self.picker.search_from
    }

    fn uses_esc(&self) -> bool {
        self.picker.is_open()
    }

    fn note(&self) -> String {
        self.note.clone()
    }
}

// ---- the path field -----------------------------------------------------------------------------------------------------------------------

struct PathDemo {
    field: PathField,
    files: MemFiles,
    note: String,
}

impl PathDemo {
    fn new(state: &str) -> PathDemo {
        let mut files = if is_error(state) { MemFiles::unavailable() } else { MemFiles::new() };
        if !is_error(state) {
            files.put("Documents/Letters/Dear Sam.txt", "Dear Sam, thank you for the plant.");
            files.put("Documents/Budget.csv", "month,amount\njan,100\nfeb,120");
            files.put("Documents/Notes.md", "# Notes\n\n- one\n- two");
            files.put("Pictures/Beach.txt", "a picture in words");
            files.put("Readme.txt", "Welcome to the sample home folder.");
        }
        PathDemo { field: PathField::new(BASE, "Save to", PickMode::File), files, note: "No path chosen yet.".into() }
    }

    fn done(&mut self, r: PathEvent, cx: &mut Ctx) {
        if let PathEvent::Changed(p) = r {
            self.note = format!("The field now holds {p:?}.");
            cx.say(format!("changed {p:?}"));
        }
        if let Some(p) = self.field.take_changed() {
            cx.say(format!("value {p:?}"));
        }
    }
}

impl Demo for PathDemo {
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool {
        let r = match ev {
            UiEvent::Action(a) if self.field.owns(*a) => self.field.action(*a, &mut self.files),
            UiEvent::Key(k) => self.field.key(*k, &mut self.files),
            UiEvent::Text(t) => {
                self.field.text(t);
                PathEvent::None
            }
            UiEvent::Wheel(n) => {
                self.field.wheel(*n);
                PathEvent::None
            }
            UiEvent::Gesture(g) => {
                self.field.gesture(g);
                PathEvent::None
            }
            _ => return false,
        };
        self.done(r, cx);
        true
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, _h: Hover, _cx: &UiCx) {
        widgets::panel(c, th, m, area);
        let inner = area.inset(m.gap(Space::Md));
        let used = self.field.draw(c, th, m, inner);
        let y = inner.y + used + m.gap(Space::Md);
        let text = if self.field.status().is_empty() { self.note.clone() } else { format!("{}\n{}", self.note, self.field.status()) };
        paragraph(c, th, m, Rect::new(inner.x, y, inner.w, (inner.bottom() - y).max(0.0)), &text, TypeRole::Body, true);
        self.field.draw_overlay(c, th, m, area);
    }

    fn wants_keyboard(&self) -> bool {
        self.field.wants_keyboard()
    }

    fn uses_esc(&self) -> bool {
        self.field.is_open() || self.field.wants_keys()
    }

    fn note(&self) -> String {
        self.note.clone()
    }
}
