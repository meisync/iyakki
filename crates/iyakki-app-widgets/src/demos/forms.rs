//! Form rows and the tab strip.

use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::{Hover, UiCx};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::formrows::{FormRow, FormRows};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::tabs::TabStrip;
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets;

use super::{is_disabled, is_error, is_long, is_many, paragraph, Ctx, Demo, BASE, LONG_TEXT};

/// The volume slider: smallest, largest, step, start.
const VOLUME: (f64, f64, f64, f64) = (0.0, 100.0, 5.0, 40.0);

pub fn make(id: &str, state: &str) -> Option<Box<dyn Demo>> {
    match id {
        "formrows" => Some(Box::new(FormsDemo::new(state))),
        "tabs" => Some(Box::new(TabsDemo::new(state))),
        _ => None,
    }
}

struct FormsDemo {
    rows: FormRows,
    changes: usize,
}

impl FormsDemo {
    fn new(state: &str) -> FormsDemo {
        let long = is_long(state);
        let l = |s: &str| if long { format!("{s}: {LONG_TEXT}") } else { s.to_string() };
        let mut rows = vec![
            FormRow::switch("wifi", &l("Wi-Fi"), true).with_help(&l("Join known networks")),
            FormRow::check("sync", &l("Keep my files in sync"), false),
            FormRow::radio("size", &l("Text size"), &["Small", "Normal", "Large"], 1).with_help("Applies to every app"),
            FormRow::slider("vol", &l("Volume"), VOLUME.0, VOLUME.1, VOLUME.2, VOLUME.3).with_unit("%"),
            FormRow::stepper("min", &l("Lock after"), 1, 30, 1, 5).with_unit("min"),
        ];
        if is_error(state) {
            rows = rows.into_iter().map(|r| r.with_error("That value is not allowed here: pick a smaller one.")).collect();
        }
        if is_disabled(state) {
            rows = rows.into_iter().map(FormRow::disabled).collect();
        }
        let mut f = FormRows::new(BASE);
        f.set_rows(rows);
        FormsDemo { rows: f, changes: 0 }
    }
}

impl Demo for FormsDemo {
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool {
        let used = match ev {
            UiEvent::Action(a) => self.rows.action(*a),
            UiEvent::Key(k) => self.rows.key(*k),
            UiEvent::KeyMod(k, m) => self.rows.key_mod(*k, m.shift),
            UiEvent::Pointer(p) => self.rows.pointer(p),
            _ => false,
        };
        for (id, v) in self.rows.take_changes() {
            self.changes += 1;
            cx.say(format!("changed {id} to {v:?}"));
        }
        used
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, _h: Hover, _cx: &UiCx) {
        widgets::panel(c, th, m, area);
        self.rows.draw(c, th, m, area.inset(m.gap(Space::Md)));
    }

    fn wants_all_keys(&self) -> bool {
        true
    }

    fn note(&self) -> String {
        format!("{} changes, focus on {}", self.changes, self.rows.focused().unwrap_or("none"))
    }
}

struct TabsDemo {
    tabs: TabStrip,
    seg: TabStrip,
    on_seg: bool,
}

impl TabsDemo {
    fn new(state: &str) -> TabsDemo {
        let names: Vec<String> = if is_many(state) {
            (1..=14).map(|i| format!("Tab {i}")).collect()
        } else if is_long(state) {
            vec!["A tab with a very long name that cannot fit".into(), "Another long tab label that goes on".into(), "Short".into()]
        } else {
            vec!["Overview".into(), "Details".into(), "History".into(), "Settings".into()]
        };
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let seg: Vec<&str> = refs.iter().copied().take(4).collect();
        TabsDemo { tabs: TabStrip::tabs(BASE, &refs), seg: TabStrip::segmented(BASE + 40, &seg), on_seg: false }
    }
}

impl Demo for TabsDemo {
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool {
        let used = match ev {
            UiEvent::Action(a) if self.tabs.owns(*a) => {
                self.on_seg = false;
                self.tabs.action(*a)
            }
            UiEvent::Action(a) if self.seg.owns(*a) => {
                self.on_seg = true;
                self.seg.action(*a)
            }
            UiEvent::Key(k @ (UiKey::Left | UiKey::Right)) => {
                if self.on_seg {
                    self.seg.key(*k)
                } else {
                    self.tabs.key(*k)
                }
            }
            _ => false,
        };
        if let Some(i) = self.tabs.take_changed() {
            cx.say(format!("tab {i} chosen: {}", self.tabs.selected_label().unwrap_or("")));
        }
        if let Some(i) = self.seg.take_changed() {
            cx.say(format!("segment {i} chosen: {}", self.seg.selected_label().unwrap_or("")));
        }
        used
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, _h: Hover, _cx: &UiCx) {
        widgets::panel(c, th, m, area);
        let inner = area.inset(m.gap(Space::Md));
        let mut y = inner.y;
        y += self.tabs.draw(c, th, m, Rect::new(inner.x, y, inner.w, inner.bottom() - y)) + m.gap(Space::Md);
        let body = format!("Content of the tab \"{}\".", self.tabs.selected_label().unwrap_or(""));
        y += paragraph(c, th, m, Rect::new(inner.x, y, inner.w, (inner.bottom() - y).max(0.0)), &body, TypeRole::Body, false) + m.gap(Space::Lg);
        if y < inner.bottom() {
            self.seg.draw(c, th, m, Rect::new(inner.x, y, inner.w, inner.bottom() - y));
        }
    }

    fn note(&self) -> String {
        format!("tab {} and segment {} chosen", self.tabs.selected(), self.seg.selected())
    }
}
