//! Settings, Home layout: the groups on the home screen (the four built-in ones and the person's own: make, rename, delete, put in order) and every
//! tile with the group it is listed in (move it, or put it back), and Reset layout. Moving a tile changes where it is listed, never what the app may
//! do. An administrator can make the layout shown here the default for new accounts or clear it; accounts that already have a layout of their own are
//! not touched. Everything goes through [`HomeLayoutPort`]; the name form, the group to move to and the confirmations are the SDK's dialogs.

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

use crate::kit::{Btn, Ev, Kit, A_HEAD, A_MODAL};
use crate::ports::{Group, HomeLayoutPort, Tile};
use crate::{AREA, GROUP};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Confirm {
    Delete(String),
    Reset,
    DefaultSet,
    DefaultClear,
}

enum Modal {
    None,
    /// The name of a new group, or the new name of this one.
    Name(ModalForm, Option<String>),
    /// The group to move this tile to (the names in the choice).
    Move(ModalForm, String, Vec<String>),
    Confirm(Dialog, Confirm),
}

pub struct HomeLayoutPanel {
    port: Box<dyn HomeLayoutPort>,
    list: ListView,
    kit: Kit,
    modal: Modal,
    groups: Vec<Group>,
    tiles: Vec<Tile>,
    /// Where the pointer is in the pane, when the host tells (the wheel scrolls the list under it).
    pointer: Option<(f32, f32)>,
}

impl HomeLayoutPanel {
    /// Whether the wheel is for the list of the page: the list under the pointer (the pointer is told by the host), else the list that has the keys.
    fn wheel_on_list(&self) -> bool {
        match self.pointer {
            Some((x, y)) => {
                let (cx, cy) = self.kit.to_content(x, y);
                self.list.rows_area().contains(cx, cy)
            }
            None => true,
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

    pub fn new(port: Box<dyn HomeLayoutPort>) -> HomeLayoutPanel {
        let mut list = ListView::new(A_HEAD, Select::Single);
        list.pick.searchable = false;
        let mut p = HomeLayoutPanel { port, list, kit: Kit::new(), modal: Modal::None, groups: Vec::new(), tiles: Vec::new(), pointer: None };
        p.sync();
        p
    }

    pub fn kit(&self) -> &Kit {
        &self.kit
    }

    /// The id of the row under the cursor: `g:<group id>` or `t:<tile key>`.
    pub fn selected(&self) -> Option<String> {
        self.list.cursor_id().map(String::from)
    }

    pub fn modal_open(&self) -> bool {
        !matches!(self.modal, Modal::None)
    }

    fn sel_group(&self) -> Option<Group> {
        let id = self.selected()?;
        self.groups.iter().find(|g| Some(g.id.as_str()) == id.strip_prefix("g:")).cloned()
    }

    fn sel_tile(&self) -> Option<Tile> {
        let id = self.selected()?;
        self.tiles.iter().find(|t| Some(t.key.as_str()) == id.strip_prefix("t:")).cloned()
    }

    fn sync(&mut self) {
        self.groups = self.port.groups();
        self.tiles = self.port.tiles();
        let mut items: Vec<Item> = self.groups.iter().map(|g| Item::new(&format!("g:{}", g.id), &format!("Group: {}", g.name)).with_detail(&format!("{} · {} moved here", if g.builtin { "built-in" } else { "your group" }, g.moved))).collect();
        items.extend(self.tiles.iter().map(|t| Item::new(&format!("t:{}", t.key), &t.title).with_detail(&format!("{}{}", t.group, if t.moved { " · moved" } else { "" }))));
        self.list.set_items(items);
        let admin = self.port.is_admin();
        let own = self.sel_group().is_some_and(|g| !g.builtin);
        let tile = self.sel_tile().is_some();
        self.kit.set(Vec::new());
        self.kit.set_buttons(vec![
            Btn::new("new", "New group", true),
            Btn::new("rename", "Rename", false).when(own),
            Btn::new("delete", "Delete group", false).when(own),
            Btn::new("earlier", "Group earlier", false).when(own),
            Btn::new("later", "Group later", false).when(own),
            Btn::new("move", "Move tile", true).when(tile),
            Btn::new("back", "Put tile back", false).when(tile),
            Btn::new("reset", "Reset to default", false),
            Btn::new("setdefault", "Default for new accounts", false).when(admin),
            Btn::new("cleardefault", "Clear default", false).when(admin && self.port.has_default()),
        ]);
        self.kit.lead = vec![("Groups (your own can be renamed, deleted and put in order), then every tile with the group it is listed in.".into(), Tone::Neutral)];
    }

    fn open_name(&mut self, editing: Option<String>, initial: &str) {
        let title = if editing.is_some() { "Rename group" } else { "New group" };
        self.modal = Modal::Name(ModalForm::new(A_MODAL, title).text("Name (up to 16 characters)", initial, "for example Games").required(), editing);
    }

    fn button(&mut self, id: &str) {
        let admin = self.port.is_admin();
        match id {
            "new" => self.open_name(None, ""),
            "rename" => match self.sel_group() {
                Some(g) if !g.builtin => self.open_name(Some(g.id), &g.name),
                _ => self.kit.say("The built-in groups keep their names.", false),
            },
            "delete" => match self.sel_group() {
                Some(g) if !g.builtin => {
                    let text = format!("Delete the group \u{201c}{}\u{201d}? {} tile{} go back to their own default group. No app is uninstalled.", g.name, g.moved, if g.moved == 1 { "" } else { "s" });
                    self.modal = Modal::Confirm(Dialog::ask(A_MODAL, "Delete group", &text, "Delete", true), Confirm::Delete(g.id));
                }
                _ => self.kit.say("The built-in groups cannot be deleted.", false),
            },
            "earlier" | "later" => match self.sel_group() {
                Some(g) if !g.builtin => {
                    let up = id == "earlier";
                    if self.port.shift_group(&g.id, up) {
                        self.list.pick.cursor = if up { self.list.pick.cursor.saturating_sub(1) } else { self.list.pick.cursor + 1 };
                        self.kit.say("Group moved.", true);
                    }
                }
                _ => self.kit.say("The built-in groups stay in their places; your own groups can be put in order.", false),
            },
            "move" => {
                if let Some(t) = self.sel_tile() {
                    let names: Vec<String> = self.groups.iter().filter(|g| g.name != t.group).map(|g| g.name.clone()).collect();
                    let opts: Vec<&str> = names.iter().map(String::as_str).collect();
                    self.modal = Modal::Move(ModalForm::new(A_MODAL, &format!("Move {} to", t.title)).choice("Group", &opts, 0, ""), t.key, names);
                }
            }
            "back" => {
                if let Some(t) = self.sel_tile() {
                    self.port.reset_tile(&t.key);
                    self.kit.say(format!("{} is back in its own group.", t.title), true);
                }
            }
            "reset" => self.modal = Modal::Confirm(Dialog::ask(A_MODAL, "Reset layout", "Put every tile back in its own group? Your own groups stay.", "Reset", true), Confirm::Reset),
            "setdefault" if !admin => self.kit.say("Only an administrator sets the default layout for new accounts.", false),
            "cleardefault" if !admin => self.kit.say("Only an administrator clears the default layout for new accounts.", false),
            "setdefault" => self.modal = Modal::Confirm(Dialog::ask(A_MODAL, "Default layout", "Use this layout as the default for new accounts? Accounts that already have a layout keep theirs.", "Use", false), Confirm::DefaultSet),
            "cleardefault" => {
                if !self.port.has_default() {
                    self.kit.say("No default layout is set for new accounts.", false);
                } else {
                    self.modal = Modal::Confirm(Dialog::ask(A_MODAL, "Default layout", "Clear the default layout? New accounts start with the plain layout again.", "Clear", true), Confirm::DefaultClear);
                }
            }
            _ => {}
        }
    }

    fn confirmed(&mut self, what: Confirm) {
        match what {
            Confirm::Delete(id) => match self.port.delete_group(&id) {
                Ok(n) => {
                    self.port.audit("layout.group.delete", &id);
                    self.kit.say(format!("Group deleted. {n} tile{} went back to {}own group.", if n == 1 { "" } else { "s" }, if n == 1 { "its " } else { "their " }), true);
                }
                Err(e) => self.kit.say(e, false),
            },
            Confirm::Reset => {
                self.port.reset_all();
                self.kit.say("Every tile is back in its own group.", true);
            }
            Confirm::DefaultSet if self.port.is_admin() => match self.port.set_default() {
                Ok(()) => {
                    self.port.audit("layout.default.set", "");
                    self.kit.say("This layout is now the default for new accounts.", true);
                }
                Err(_) => self.kit.say("The default layout could not be saved.", false),
            },
            Confirm::DefaultClear if self.port.is_admin() => {
                self.port.clear_default();
                self.port.audit("layout.default.clear", "");
                self.kit.say("New accounts start with the plain layout again.", true);
            }
            _ => self.kit.say("Only an administrator changes the default layout for new accounts.", false),
        }
    }

    /// An event for the open dialog or form; true when one was open (it takes every event).
    fn modal_event(&mut self, ev: &UiEvent) -> bool {
        let m = std::mem::replace(&mut self.modal, Modal::None);
        match m {
            Modal::None => false,
            Modal::Name(mut f, editing) => {
                let r = match ev {
                    UiEvent::Action(a) if f.owns(*a) => f.action(*a),
                    UiEvent::Key(k) => f.key(*k),
                    UiEvent::Text(t) => f.text_in(t),
                    UiEvent::Wheel(n) => {
                        f.wheel(*n);
                        iyakki_ui_sdk::modalform::FormEvent::None
                    }
                    _ => FormEvent::None,
                };
                match r {
                    FormEvent::Submit => {
                        let name = f.value(0);
                        let res = match &editing {
                            Some(id) => self.port.rename_group(id, &name),
                            None => self.port.create_group(&name),
                        };
                        match res {
                            Ok(m) => {
                                self.port.audit("layout.group", &name);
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
            Modal::Move(mut f, key, names) => {
                let r = match ev {
                    UiEvent::Action(a) if f.owns(*a) => f.action(*a),
                    UiEvent::Key(k) => f.key(*k),
                    _ => FormEvent::None,
                };
                match r {
                    FormEvent::Submit => {
                        let to = names.get(f.choice_of(0)).cloned().unwrap_or_default();
                        match self.port.move_tile(&key, &to) {
                            Ok(()) => self.kit.say(format!("Moved to {to}."), true),
                            Err(e) => self.kit.say(e, false),
                        }
                    }
                    FormEvent::Cancel => {}
                    _ => self.modal = Modal::Move(f, key, names),
                }
                true
            }
            Modal::Confirm(mut d, what) => {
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
                    DialogEvent::Answer(ans) if ans == "confirm" => self.confirmed(what),
                    DialogEvent::Answer(_) | DialogEvent::Cancel => {}
                    DialogEvent::None | DialogEvent::Button(_) => self.modal = Modal::Confirm(d, what),
                }
                true
            }
        }
    }

    /// The chat tools of the page.
    pub fn specs() -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("home_layout_list", "List the groups of the home screen and the tiles in each.", "{\"type\":\"object\",\"properties\":{}}", false),
            ToolSpec::new("home_layout_group", "Make, rename, delete or move a group, or move a tile into one; the person is asked.", "{\"type\":\"object\",\"properties\":{\"action\":{\"type\":\"string\"},\"name\":{\"type\":\"string\"},\"tile\":{\"type\":\"string\"}},\"required\":[\"action\"]}", true),
        ]
    }
}

impl SettingsPanel for HomeLayoutPanel {
    fn id(&self) -> &'static str {
        "homelayout"
    }
    fn title(&self) -> String {
        "Home layout".into()
    }
    fn area(&self) -> &'static str {
        AREA
    }
    fn group(&self) -> &'static str {
        GROUP
    }
    fn keywords(&self) -> &'static str {
        "home screen layout tiles groups move group rename delete reset launcher chips web media work system custom app"
    }
    fn gate(&self) -> Gate {
        Gate::EVERYONE
    }
    fn port(&self) -> &'static str {
        "HomeLayoutPort"
    }
    fn summary(&self) -> Option<String> {
        let own = self.groups.iter().filter(|g| !g.builtin).count();
        Some(format!("{} groups, {own} of your own", self.groups.len()))
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        HomeLayoutPanel::specs()
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if let UiEvent::Pointer(p) = ev {
            self.pointer = Some((p.x, p.y));
        }
        if self.modal_event(ev) {
            self.sync();
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(k @ (UiKey::Up | UiKey::Down)) => {
                self.list.key(*k);
            }
            UiEvent::Key(UiKey::Enter) => self.button(if self.sel_tile().is_some() { "move" } else { "rename" }),
            UiEvent::Key(UiKey::Char(c)) => {
                let id = match c {
                    'n' => "new",
                    'r' => "rename",
                    'x' => "delete",
                    '[' => "earlier",
                    ']' => "later",
                    'm' => "move",
                    'p' => "back",
                    'z' => "reset",
                    'd' => "setdefault",
                    'c' => "cleardefault",
                    _ => "",
                };
                self.button(id);
            }
            UiEvent::Action(a) if self.list.owns(*a) => {
                self.list.action(*a);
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
                Ev::Button(b) => self.button(&b),
                _ => {}
            },
        }
        self.sync();
        Flow::Stay
    }
    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = canvas.size();
        let list = &mut self.list;
        self.kit.draw(canvas, cx, Rect::new(0.0, 0.0, w, h), &mut |c, cx, area| {
            let m = cx.metrics();
            let lh = (area.h * 0.5).clamp(m.em(12.0), m.em(26.0));
            list.draw(c, cx.colors(), &m, Rect::new(area.x, area.y, area.w, lh));
            lh + m.gap(Space::Md)
        });
        match &self.modal {
            Modal::None => {}
            Modal::Name(f, _) | Modal::Move(f, _, _) => f.draw(canvas, cx.colors(), &cx.metrics(), Rect::new(0.0, 0.0, w, h)),
            Modal::Confirm(d, _) => d.draw(canvas, cx.colors(), &cx.metrics(), Rect::new(0.0, 0.0, w, h)),
        }
    }
}
