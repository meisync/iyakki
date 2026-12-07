//! Settings, Desktop views: the person's named views (make, rename, delete, put in order, lock), views from a template, which step keys are on, whether
//! the lock returns to the first view, whether each view's window arrangement is kept, one window per app, and the person's own step keys.
//! Everyone's own choice, not an administrator's setting; everything goes through [`ViewsPort`].

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cards::Tone;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{Gesture, UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::{Item, ListView, Select};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::toolargs::Args;

use crate::draw::Tone as CardTone;
use crate::listcards::{self, ItemCard, Slot};
use crate::kit::{Btn, Ev, Kit, Section, Spec, A_HEAD, A_MODAL};
use crate::ports::{ViewRow, ViewsPort, ViewsSettings, KEY_SETS, MAX_VIEWS};
use crate::{AREA, GROUP};

enum Modal {
    None,
    Name(ModalForm, Option<u32>),
    Template(ModalForm),
    Keys(ModalForm),
    Delete(Dialog, u32),
}

pub struct ViewsPanel {
    port: Box<dyn ViewsPort>,
    list: ListView,
    kit: Kit,
    modal: Modal,
    views: Vec<ViewRow>,
    /// Whether the keys go to the list of views (else to the rows below it); Tab switches.
    in_list: bool,
    /// Where the pointer is in the pane, when the host tells (the wheel scrolls the list under it).
    pointer: Option<(f32, f32)>,
    /// The card whose menu is open.
    menu: Option<usize>,
}

/// What the menu of a view's card holds: the label, the id of the page's button it presses and whether it is dangerous (the last view cannot be deleted).
fn view_menu(v: &ViewRow, can_delete: bool) -> Vec<(String, &'static str, bool)> {
    let mut menu = vec![("Rename".to_string(), "rename", false)];
    if can_delete {
        menu.push(("Delete view".to_string(), "delete", true));
    }
    menu.push(("Earlier".to_string(), "earlier", false));
    menu.push(("Later".to_string(), "later", false));
    menu.push((if v.locked { "Unlock" } else { "Lock" }.to_string(), "lock", false));
    menu
}

fn typed(s: &ViewsSettings) -> (String, String) {
    s.own_keys.clone().unwrap_or_default()
}

impl ViewsPanel {
    /// Whether the wheel is for the list of the page: the list under the pointer (the pointer is told by the host), else the list that has the keys.
    fn wheel_on_list(&self) -> bool {
        match self.pointer {
            Some((x, y)) => {
                let (cx, cy) = self.kit.to_content(x, y);
                self.list.rows_area().contains(cx, cy)
            }
            None => self.in_list,
        }
    }

    /// A finger on the list rows scrolls them (the list is drawn in the page's content coordinates, the finger is told in the pane's).
    fn list_gesture(&mut self, g: &Gesture) -> bool {
        let g = match *g {
            Gesture::DragStart { x, y } => {
                let (cx, cy) = self.kit.to_content(x, y);
                Gesture::DragStart { x: cx, y: cy }
            }
            other => other,
        };
        self.list.gesture(&g)
    }

    pub fn new(port: Box<dyn ViewsPort>) -> ViewsPanel {
        let mut list = ListView::new(A_HEAD, Select::Single);
        list.pick.searchable = false;
        let mut p = ViewsPanel { port, list, kit: Kit::new(), modal: Modal::None, views: Vec::new(), in_list: true, pointer: None, menu: None };
        p.sync();
        p
    }

    pub fn kit(&self) -> &Kit {
        &self.kit
    }

    pub fn modal_open(&self) -> bool {
        !matches!(self.modal, Modal::None)
    }

    /// The view under the cursor.
    pub fn selected(&self) -> Option<ViewRow> {
        let id = self.list.cursor_id()?.parse::<u32>().ok()?;
        self.views.iter().find(|v| v.id == id).cloned()
    }

    fn sync(&mut self) {
        self.views = self.port.views();
        let items: Vec<Item> = self.views.iter().enumerate().map(|(i, v)| Item::new(&v.id.to_string(), &format!("{}  {}", i + 1, v.name)).with_detail(&format!("{}{}", if v.locked { "locked, asks for your password" } else { "open" }, if v.tiles > 0 { format!(" · opens {} apps first", v.tiles) } else { String::new() }))).collect();
        self.list.set_items(items);
        let s = self.port.settings();
        let one = self.selected();
        self.kit.set(vec![Section::new("Keys and behaviour", vec![
            Spec::choice("keys", "Step keys", "Which keys step to the previous or next view.", &KEY_SETS, s.key_set),
            Spec::switch("reset", "After the lock or the screen saver, return to the first view", "Off: you stay on the view you were in.", s.reset_on_lock),
            Spec::switch("layout", "Keep each view's window arrangement", "Also after you sign out; off forgets the saved ones.", s.remember_layout),
            Spec::switch("single", "One window per app", "Opening an app that is already open goes to it. Chat can choose single apps.", s.one_window),
        ])]);
        let own = s.own_keys.as_ref().map(|(p, n)| format!("Ctrl+Alt+{p} / Ctrl+Alt+{n}")).unwrap_or_else(|| "off".into());
        self.kit.set_buttons(vec![
            Btn::new("new", "New view", true).when(self.views.len() < MAX_VIEWS),
            Btn::new("template", "From a template", true).when(self.views.len() < MAX_VIEWS),
            Btn::new("ownkeys", &format!("Your own step keys ({own})"), false),
        ]);
        let _ = &one;
        self.kit.lead = vec![(format!("Views (up to {MAX_VIEWS}). Jump with Ctrl+Alt+Super and the number."), Tone::Neutral)];
    }

    fn button(&mut self, id: &str) {
        let one = self.selected();
        match id {
            "new" => self.modal = Modal::Name(ModalForm::new(A_MODAL, "New view").text("Name (up to 16 characters)", "", "for example Docs").required(), None),
            "template" => {
                let t = self.port.templates();
                let o: Vec<&str> = t.iter().map(String::as_str).collect();
                self.modal = Modal::Template(ModalForm::new(A_MODAL, "New view from a template").choice("Template", &o, 0, ""));
            }
            "rename" => {
                if let Some(v) = one {
                    self.modal = Modal::Name(ModalForm::new(A_MODAL, "Rename view").text("Name (up to 16 characters)", &v.name, "").required(), Some(v.id));
                }
            }
            "delete" if self.views.len() <= 1 => self.kit.say("The last view cannot be deleted.", false),
            "delete" => {
                if let Some(v) = one {
                    let text = format!("Delete the view \u{201c}{}\u{201d}? The apps open in it are closed. Nothing is uninstalled.", v.name);
                    self.modal = Modal::Delete(Dialog::ask(A_MODAL, "Delete view", &text, "Delete", true), v.id);
                }
            }
            "earlier" | "later" => {
                if let Some(v) = one {
                    let up = id == "earlier";
                    if self.port.shift(v.id, up) {
                        self.list.pick.cursor = if up { self.list.pick.cursor.saturating_sub(1) } else { self.list.pick.cursor + 1 };
                        self.kit.say("View moved.", true);
                    }
                }
            }
            "lock" => {
                if let Some(v) = one {
                    self.port.set_locked(v.id, !v.locked);
                    self.port.audit("view.lock", &format!("{}:{}", v.name, !v.locked));
                    self.kit.say(if v.locked { format!("{} opens without the password again.", v.name) } else { format!("{} asks for your password each time you switch to it.", v.name) }, true);
                }
            }
            "ownkeys" => {
                let (p, n) = typed(&self.port.settings());
                self.modal = Modal::Keys(ModalForm::new(A_MODAL, "Your own step keys (Ctrl+Alt plus the key)").text("Previous view key (a letter other than M, Q, L, S)", &p, "for example J").text("Next view key", &n, "for example K; both empty turns them off"));
            }
            _ => {}
        }
    }

    fn change(&mut self, key: &str, v: i64) {
        match key {
            "keys" => {
                self.port.set_key_set(v.max(0) as usize);
                self.kit.say(format!("Step keys: {}.", KEY_SETS[(v.max(0) as usize).min(2)]), true);
            }
            "reset" => {
                self.port.set_reset_on_lock(v != 0);
                self.kit.say(if v != 0 { "After the lock or the screen saver you return to the first view." } else { "After the lock or the screen saver you stay on the view you were in." }, true);
            }
            "layout" => {
                self.port.set_remember_layout(v != 0);
                self.port.audit("view.layout", if v != 0 { "remember on" } else { "remember off" });
                self.kit.say(if v != 0 { "Each view keeps its window arrangement, also after you sign out." } else { "Window arrangements are no longer kept; the saved ones are forgotten." }, true);
            }
            "single" => {
                self.port.set_one_window(v != 0);
                self.port.audit("view.single", if v != 0 { "all apps" } else { "off" });
                self.kit.say(if v != 0 { "Every app keeps one window: opening an app that is already open goes to it." } else { "An app can open more than once again." }, true);
            }
            _ => {}
        }
    }

    /// An event for the open dialog or form; true when one was open.
    fn modal_event(&mut self, ev: &UiEvent) -> bool {
        let m = std::mem::replace(&mut self.modal, Modal::None);
        match m {
            Modal::None => false,
            Modal::Name(mut f, editing) => {
                match form_event(&mut f, ev) {
                    FormEvent::Submit => {
                        let name = f.value(0);
                        let res = match editing {
                            Some(id) => self.port.rename(id, &name),
                            None => self.port.add(&name),
                        };
                        match res {
                            Ok(m) => {
                                self.port.audit("view.edit", &name);
                                self.kit.say(m, true);
                            }
                            Err(e) => {
                                f.set_error(Some(&e));
                                self.modal = Modal::Name(f, editing);
                            }
                        }
                    }
                    FormEvent::Cancel => {}
                    _ => self.modal = Modal::Name(f, editing),
                }
                true
            }
            Modal::Template(mut f) => {
                match form_event(&mut f, ev) {
                    FormEvent::Submit => {
                        let name = self.port.templates().get(f.choice_of(0)).cloned().unwrap_or_default();
                        match self.port.add_from_template(f.choice_of(0)) {
                            Ok(m) => {
                                self.port.audit("view.edit", name.split(" (").next().unwrap_or(""));
                                self.kit.say(m, true);
                            }
                            Err(e) => self.kit.say(e, false),
                        }
                    }
                    FormEvent::Cancel => {}
                    _ => self.modal = Modal::Template(f),
                }
                true
            }
            Modal::Keys(mut f) => {
                match form_event(&mut f, ev) {
                    FormEvent::Submit => match self.port.set_own_keys(&f.value(0), &f.value(1)) {
                        Ok(m) => {
                            self.port.audit("view.keys", if self.port.settings().own_keys.is_some() { "own keys on" } else { "own keys off" });
                            self.kit.say(m, true);
                        }
                        Err(e) => {
                            f.set_error(Some(&e));
                            self.modal = Modal::Keys(f);
                        }
                    },
                    FormEvent::Cancel => {}
                    _ => self.modal = Modal::Keys(f),
                }
                true
            }
            Modal::Delete(mut d, id) => {
                let r = match ev {
                    UiEvent::Action(a) if d.owns(*a) => d.action(*a),
                    UiEvent::Key(k) => d.key(*k),
                    // a long message scrolls like any body: the wheel, a trackpad, a finger and the bar
                    UiEvent::Wheel(n) => {
                        d.wheel(*n);
                        DialogEvent::None
                    }
                    UiEvent::Gesture(g) => {
                        d.gesture(g);
                        DialogEvent::None
                    }
                    UiEvent::Pointer(p) => {
                        d.pointer(p);
                        DialogEvent::None
                    }
                    _ => DialogEvent::None,
                };
                match r {
                    DialogEvent::Answer(ans) if ans == "confirm" => match self.port.delete(id) {
                        Ok(()) => {
                            self.port.audit("view.delete", &id.to_string());
                            self.kit.say("View deleted.", true);
                        }
                        Err(e) => self.kit.say(e, false),
                    },
                    DialogEvent::Answer(_) | DialogEvent::Cancel => {}
                    DialogEvent::None | DialogEvent::Button(_) => self.modal = Modal::Delete(d, id),
                }
                true
            }
        }
    }

    /// The chat tools of the page.
    pub fn specs() -> Vec<ToolSpec> {
        let empty = "{\"type\":\"object\",\"properties\":{}}";
        let named = "{\"type\":\"object\",\"properties\":{\"name\":{\"type\":\"string\"}},\"required\":[\"name\"]}";
        vec![
            ToolSpec::new("views_list", "List the person's desktop views.", empty, false),
            ToolSpec::new("views_templates_list", "List the templates a view can start from.", empty, false),
            ToolSpec::new("views_make", "Make a view, or one from a template; the person is asked.", named, true),
            ToolSpec::new("views_rename", "Rename a view; the person is asked.", named, true),
            ToolSpec::new("views_delete", "Delete a view; the person is asked.", named, true),
            ToolSpec::new("views_lock", "Lock or unlock a view; the person is asked.", named, true),
            ToolSpec::new("views_keys", "Set the step keys; the person is asked.", named, true),
        ]
    }
}

fn form_event(f: &mut ModalForm, ev: &UiEvent) -> FormEvent {
    match ev {
        UiEvent::Action(a) if f.owns(*a) => f.action(*a),
        UiEvent::Key(k) => f.key(*k),
        UiEvent::Text(t) => f.text_in(t),
        UiEvent::Wheel(n) => {
            f.wheel(*n);
            iyakki_ui_sdk::modalform::FormEvent::None
        }
        _ => FormEvent::None,
    }
}

impl SettingsPanel for ViewsPanel {
    fn id(&self) -> &'static str {
        "views"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["desktopviews"]
    }
    fn title(&self) -> String {
        "Desktop views".into()
    }
    fn area(&self) -> &'static str {
        AREA
    }
    fn group(&self) -> &'static str {
        GROUP
    }
    fn keywords(&self) -> &'static str {
        "desktop views virtual desktops workspaces switch jump previous next hot keys template work media monitoring lock password pin rename delete order browser style mac style control command page up down"
    }
    fn gate(&self) -> Gate {
        Gate::EVERYONE
    }
    fn port(&self) -> &'static str {
        "ViewsPort"
    }
    fn summary(&self) -> Option<String> {
        let n = self.views.len();
        Some(format!("{n} view{}", if n == 1 { "" } else { "s" }))
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        ViewsPanel::specs()
    }
    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the two lists and the lock of a view (by name, `locked` true or false; the page's own `view.lock` audit line, and a view that is already so
    /// changes and audits nothing). Making, renaming and deleting a view and the step keys ask or take a typed name on the page, so the core's own tools of
    /// the same names do those; the page says so in words.
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        match tool {
            "views_list" => {
                let v = self.port.views();
                Ok(v.iter().map(|v| format!("{} ({} app{}{})", v.name, v.tiles, if v.tiles == 1 { "" } else { "s" }, if v.locked { ", locked" } else { "" })).collect::<Vec<_>>().join("\n"))
            }
            "views_templates_list" => Ok(self.port.templates().join("\n")),
            "views_lock" => {
                let a = Args::parse(args_json)?;
                let name = a.str("name").ok_or("Say the name of the view.")?.trim().to_string();
                let locked = a.bool("locked").ok_or("Say locked: true or false.")?;
                let views = self.port.views();
                let Some(v) = views.iter().find(|v| v.name.eq_ignore_ascii_case(&name)) else {
                    return Err(format!("There is no view called {name}. The views are {}.", views.iter().map(|v| v.name.as_str()).collect::<Vec<_>>().join(", ")));
                };
                if v.locked == locked {
                    return Ok(format!("{} is already {}.", v.name, if locked { "locked" } else { "unlocked" }));
                }
                self.port.set_locked(v.id, locked);
                self.port.audit("view.lock", &format!("{}:{}", v.name, locked));
                self.sync();
                Ok(if locked { format!("{} asks for your password each time you switch to it.", v.name) } else { format!("{} opens without the password again.", v.name) })
            }
            "views_make" | "views_rename" | "views_delete" | "views_keys" => Err("This asks the person on the page (a typed name or a question), so the core's own tool of the same name does it.".into()),
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        // Esc closes an open card menu before it leaves the page
        if matches!(ev, UiEvent::Key(UiKey::Esc)) && self.menu.take().is_some() {
            return Flow::Stay;
        }
        if let UiEvent::Pointer(p) = ev {
            self.pointer = Some((p.x, p.y));
        }
        if self.modal_event(ev) {
            self.sync();
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(UiKey::Tab) => self.in_list = !self.in_list,
            UiEvent::Key(k @ (UiKey::Up | UiKey::Down)) if self.in_list => {
                self.list.key(*k);
            }
            UiEvent::Key(UiKey::Char(c)) if self.in_list => {
                let id = match c {
                    'n' => "new",
                    't' => "template",
                    'r' => "rename",
                    'x' => "delete",
                    '[' => "earlier",
                    ']' => "later",
                    'l' => "lock",
                    'j' => "ownkeys",
                    _ => "",
                };
                self.button(id);
            }
            UiEvent::Action(a) if listcards::decode(*a).is_some() => {
                self.in_list = true;
                match listcards::decode(*a) {
                    Some(Slot::Body(i)) => {
                        self.list.pick.cursor = i;
                        self.menu = None;
                    }
                    Some(Slot::Menu(i)) => {
                        self.list.pick.cursor = i;
                        self.menu = if self.menu == Some(i) { None } else { Some(i) };
                    }
                    Some(Slot::Item(i, k)) => {
                        self.list.pick.cursor = i;
                        self.menu = None;
                        let id = self.views.get(i).and_then(|v| view_menu(v, self.views.len() > 1).get(k).map(|m| m.1)).unwrap_or("");
                        self.button(id);
                    }
                    _ => {}
                }
            }
            UiEvent::Action(a) if self.list.owns(*a) => {
                self.list.action(*a);
                self.in_list = true;
            }
            UiEvent::Wheel(n) if self.wheel_on_list() => {
                // what the rows cannot use goes on to the page
                let rest = self.list.wheel_rest(*n);
                if rest != 0 {
                    self.kit.event(&UiEvent::Wheel(rest));
                }
            }
            UiEvent::Gesture(g) if self.list_gesture(g) => {}
            _ => match self.kit.event(ev) {
                Ev::Back => return Flow::Back,
                Ev::Change(k, v) => self.change(&k, v),
                Ev::Button(b) => self.button(&b),
                Ev::None => {}
            },
        }
        self.sync();
        Flow::Stay
    }
    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = canvas.size();
        let items: Vec<ItemCard> = self
            .views
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let menu = view_menu(v, self.views.len() > 1);
                ItemCard {
                    name: format!("{}  {}", i + 1, v.name),
                    badges: if v.locked { vec!["locked".into()] } else { Vec::new() },
                    state: format!("{}{}", if v.locked { "Locked: asks for your password" } else { "Open" }, if v.tiles > 0 { format!(" \u{b7} opens {} apps first", v.tiles) } else { String::new() }),
                    tone: if v.locked { CardTone::Warn } else { CardTone::Text },
                    menu,
                    details: Vec::new(),
                    main: None,
                    switch: None,
                }
            })
            .collect();
        let (sel, menu) = (self.list.pick.cursor, self.menu);
        self.kit.draw(canvas, cx, Rect::new(0.0, 0.0, w, h), &mut |c, cx, area| listcards::draw(c, cx, area.x, area.y, area.w, &items, sel, menu, None));
        let area = Rect::new(0.0, 0.0, w, h);
        match &self.modal {
            Modal::None => {}
            Modal::Name(f, _) => f.draw(canvas, cx.colors(), &cx.metrics(), area),
            Modal::Template(f) | Modal::Keys(f) => f.draw(canvas, cx.colors(), &cx.metrics(), area),
            Modal::Delete(d, _) => d.draw(canvas, cx.colors(), &cx.metrics(), area),
        }
    }
}
