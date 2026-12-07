//! Dialog, modal form and context menu.

use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::ctxmenu::{ContextMenu, MenuEvent, MenuItem};
use iyakki_ui_sdk::cx::{Hover, UiCx};
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets;

use super::anatomy::AnatomyDemo;
use super::{button_row, is_disabled, is_error, is_long, is_many, paragraph, Ctx, Demo, BASE, LONG_TEXT};

const MAX_AGE: f64 = 120.0;
/// The menu opens a third of the way down.
const THIRD: f32 = 3.0;

pub fn make(id: &str, state: &str) -> Option<Box<dyn Demo>> {
    match id {
        "dialog" => Some(Box::new(DialogDemo::new(state))),
        "dialogs" => Some(Box::new(AnatomyDemo::new(state))),
        "modalform" => Some(Box::new(FormDemo::new(state))),
        "ctxmenu" => Some(Box::new(MenuDemo::new(state))),
        _ => None,
    }
}

const OPEN_NOTICE: u32 = BASE;
const OPEN_CONFIRM: u32 = BASE + 1;
const OPEN_DANGER: u32 = BASE + 2;
/// The dialogs own the range from here.
const DIALOG: u32 = BASE + 100;

struct DialogDemo {
    long: bool,
    open: Option<(Dialog, &'static str)>,
    result: String,
}

impl DialogDemo {
    fn new(state: &str) -> DialogDemo {
        DialogDemo { long: is_long(state), open: None, result: "Nothing opened yet.".into() }
    }

    fn msg(&self, s: &str) -> String {
        if self.long {
            format!("{s} {LONG_TEXT} {LONG_TEXT}")
        } else {
            s.to_string()
        }
    }
}

impl Demo for DialogDemo {
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool {
        if let Some((d, kind)) = &mut self.open {
            let r = match ev {
                UiEvent::Action(a) => d.action(*a),
                UiEvent::Key(k) => d.key(*k),
                UiEvent::KeyMod(k, m) => d.key_mod(*k, m.shift),
                _ => DialogEvent::None,
            };
            let kind = *kind;
            match r {
                DialogEvent::Button(i) => {
                    let label = d.buttons()[i].clone();
                    self.result = format!("{kind}: the button {label:?} was pressed.");
                    cx.say(self.result.clone());
                    self.open = None;
                }
                DialogEvent::Cancel => {
                    self.result = format!("{kind}: Esc turned it down.");
                    cx.say(self.result.clone());
                    self.open = None;
                }
                DialogEvent::None | DialogEvent::Answer(_) => {}
            }
            return true;
        }
        match ev {
            UiEvent::Action(OPEN_NOTICE) => self.open = Some((Dialog::notice(DIALOG, "Heads up", &self.msg("Your changes were saved.")), "notice")),
            UiEvent::Action(OPEN_CONFIRM) => self.open = Some((Dialog::confirm(DIALOG, "Send the report?", &self.msg("It goes to the people who look after this computer."), "Send", false), "confirm")),
            UiEvent::Action(OPEN_DANGER) => self.open = Some((Dialog::confirm(DIALOG, "Delete everything?", &self.msg("This cannot be undone."), "Delete", true), "danger confirm")),
            _ => return false,
        }
        true
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, _h: Hover, _cx: &UiCx) {
        widgets::panel(c, th, m, area);
        let inner = area.inset(m.gap(Space::Md));
        let used = button_row(c, th, m, inner, &[("Open notice", OPEN_NOTICE), ("Open confirm", OPEN_CONFIRM), ("Open danger confirm", OPEN_DANGER)]);
        let y = inner.y + used + m.gap(Space::Md);
        paragraph(c, th, m, Rect::new(inner.x, y, inner.w, (inner.bottom() - y).max(0.0)), &self.result, TypeRole::Body, true);
        if let Some((d, _)) = &self.open {
            d.draw(c, th, m, area);
        }
    }

    fn uses_esc(&self) -> bool {
        self.open.is_some()
    }

    fn note(&self) -> String {
        self.result.clone()
    }
}

// ---- the modal form ----------------------------------------------------------------------------------------------------------------------

const OPEN_FORM: u32 = BASE;
const FORM: u32 = BASE + 100;

struct FormDemo {
    long: bool,
    error: bool,
    form: Option<ModalForm>,
    result: String,
}

impl FormDemo {
    fn new(state: &str) -> FormDemo {
        FormDemo { long: is_long(state), error: is_error(state), form: None, result: "The form was not opened yet.".into() }
    }

    fn build(&self) -> ModalForm {
        let hint = |s: &str| if self.long { format!("{s} {LONG_TEXT}") } else { s.to_string() };
        let mut f = ModalForm::new(FORM, "Edit profile")
            .with_note("Everything here is sample data; nothing is saved.")
            .text("Name", "Ada Lovelace", &hint("How people see you"))
            .required()
            .secret("Passphrase", &hint("Shown as dots"))
            .path("Folder", "Documents", &hint("Browse opens a picker"))
            .number("Age", "36", Some(0.0), Some(MAX_AGE), &hint("0 to 120"))
            .choice("Colour", &["Red", "Green", "Blue"], 1, &hint("Use the arrows"));
        if self.error {
            f.set_error(Some("The server refused the profile: try another name."));
        }
        f
    }
}

impl Demo for FormDemo {
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool {
        let Some(form) = &mut self.form else {
            if let UiEvent::Action(OPEN_FORM) = ev {
                self.form = Some(self.build());
                return true;
            }
            return false;
        };
        let r = match ev {
            UiEvent::Action(a) => form.action(*a),
            UiEvent::Text(t) => form.text_in(t),
            UiEvent::Key(k) => form.key(*k),
            UiEvent::KeyMod(k, m) => form.key_mod(*k, m.shift),
            _ => FormEvent::None,
        };
        match r {
            FormEvent::Submit => {
                // the secret field is never read here: the sample does not need it and the log must not have it
                let (name, age, colour) = (form.value(0), form.value(3), form.choice_of(4));
                self.result = format!("Saved: name {name:?}, age {age}, colour {}.", ["red", "green", "blue"].get(colour).copied().unwrap_or("?"));
                cx.say(self.result.clone());
                self.form = None;
            }
            FormEvent::Cancel => {
                self.result = "Cancelled: nothing was saved.".into();
                cx.say("form cancelled");
                self.form = None;
            }
            FormEvent::Changed(i) => cx.say(format!("field {i} changed")),
            FormEvent::Browse(i) => cx.say(format!("browse asked for field {i} (the app opens its picker)")),
            FormEvent::None => {}
        }
        true
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, _h: Hover, _cx: &UiCx) {
        widgets::panel(c, th, m, area);
        let inner = area.inset(m.gap(Space::Md));
        let used = button_row(c, th, m, inner, &[("Open the form", OPEN_FORM)]);
        let y = inner.y + used + m.gap(Space::Md);
        paragraph(c, th, m, Rect::new(inner.x, y, inner.w, (inner.bottom() - y).max(0.0)), &self.result, TypeRole::Body, true);
        if let Some(f) = &self.form {
            f.draw(c, th, m, area);
        }
    }

    fn wants_keyboard(&self) -> bool {
        self.form.is_some()
    }

    fn uses_esc(&self) -> bool {
        self.form.is_some()
    }

    fn note(&self) -> String {
        self.result.clone()
    }
}

// ---- the context menu --------------------------------------------------------------------------------------------------------------------

const OPEN_MENU: u32 = BASE;
const MENU: u32 = BASE + 100;

struct MenuDemo {
    menu: ContextMenu,
    items: Vec<MenuItem>,
    area: Rect,
    result: String,
}

impl MenuDemo {
    fn new(state: &str) -> MenuDemo {
        let mut items = vec![MenuItem::new("open", "Open"), MenuItem::new("rename", "Rename"), MenuItem::new("copy", "Copy"), MenuItem::new("delete", "Delete").danger()];
        if is_disabled(state) {
            items[1] = MenuItem::new("rename", "Rename (not allowed)").disabled();
            items[2] = MenuItem::new("copy", "Copy (not allowed)").disabled();
        }
        if is_many(state) {
            items = (1..=20).map(|i| MenuItem::new(&format!("item{i}"), &format!("Action number {i}"))).collect();
        }
        MenuDemo { menu: ContextMenu::new(MENU), items, area: Rect::default(), result: "No item chosen yet.".into() }
    }

    fn done(&mut self, r: MenuEvent, cx: &mut Ctx) {
        match r {
            MenuEvent::Picked(id) => {
                self.result = format!("Chose {id}.");
                cx.say(format!("picked {id}"));
            }
            MenuEvent::Closed => {
                self.result = "Closed without choosing.".into();
                cx.say("menu closed");
            }
            MenuEvent::None => {}
        }
    }
}

impl Demo for MenuDemo {
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool {
        if self.menu.is_open() {
            match ev {
                UiEvent::Action(a) if self.menu.owns(*a) => {
                    let r = self.menu.action(*a);
                    self.done(r, cx);
                }
                UiEvent::Key(k) => {
                    let r = self.menu.key(*k);
                    self.done(r, cx);
                }
                UiEvent::Wheel(n) => {
                    self.menu.wheel(*n);
                }
                UiEvent::Gesture(g) => {
                    self.menu.gesture(g);
                }
                _ => return false,
            }
            return true;
        }
        match ev {
            UiEvent::Action(OPEN_MENU) => {
                let (x, y) = (self.area.x + self.area.w / 2.0, self.area.y + self.area.h / THIRD);
                self.menu.open_at(x, y, self.items.clone());
                true
            }
            UiEvent::Gesture(g) => self.menu.open_on_long_press(g, self.area, self.items.clone()),
            _ => false,
        }
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, hover: Hover, _cx: &UiCx) {
        self.area = area;
        widgets::panel(c, th, m, area);
        let inner = area.inset(m.gap(Space::Md));
        let used = button_row(c, th, m, inner, &[("Open menu", OPEN_MENU)]);
        let y = inner.y + used + m.gap(Space::Md);
        let text = format!("{}\nPress and hold anywhere in this panel (touch) to open the menu at your finger.", self.result);
        paragraph(c, th, m, Rect::new(inner.x, y, inner.w, (inner.bottom() - y).max(0.0)), &text, TypeRole::Body, true);
        self.menu.set_hover(hover.action);
        self.menu.draw(c, th, m, area);
    }

    fn uses_esc(&self) -> bool {
        self.menu.is_open()
    }

    fn note(&self) -> String {
        self.result.clone()
    }
}
