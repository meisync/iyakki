//! `PathField`: a text field for a path of the person's files with a Browse button that opens a modal chooser (F-SDK-623, shared widget W14).
//! The chooser lists the folders and files of the person's home through the SDK's own [`FilesPort`] (the same port [`crate::filesview::FilesView`]
//! uses; [`MemFiles`] is the in-memory one), so the widget has no file access: the app hands it the port, the core decides what may be listed.
//! Paths are relative to the home folder (`""` is the home itself), like everywhere in the SDK.
//!
//! ```text
//! let mut p = PathField::new(800, "Backup folder", PickMode::Folder);       // or PickMode::File
//! event(Action): if p.owns(a) { if let PathEvent::Changed(path) = p.action(a, &mut files) { .. } }
//! event(Key):    if p.wants_keys() { if let PathEvent::Changed(path) = p.key(k, &mut files) { .. } return }      // Esc closes the chooser
//! event(Text):   p.text(&t);                  event(Gesture): p.gesture(&g);                  event(Wheel): p.wheel(n);
//! view:          let used = p.draw(c, th, &metrics, field_rect);          // the field and the Browse button; the height used
//!                p.draw_overlay(c, th, &metrics, whole_pane);             // last, over everything: the chooser when it is open
//! app:           p.value()   p.take_changed()   p.wants_keyboard()
//! ```
//!
//! The field. A tap puts the keyboard in it (the app raises the on-screen keyboard when `wants_keyboard`); typed text, Backspace and Enter work as in
//! any field and Enter tells the app the new value. The Browse button sits at the right of the field, or under it when the pane is narrow.
//!
//! The chooser. It starts in the folder the field names (or the folder above the file it names, or the home when that is not there). The path of the
//! folder is a row of buttons (`Home / Documents / ...`); a tap on a part goes there. The list has the folders first (a folder row opens the folder, so
//! do Enter and a tap), a `..` row first inside a folder, then the files; `Up`, the `..` row and Backspace (with an empty search) go to the parent; the
//! search field filters the rows. In file mode a tap or Enter on a file chooses it at once (the field takes the whole path); `Choose` confirms the file
//! the keyboard is on. In folder mode only folders are listed and `Choose` confirms the folder shown.
//! `New folder` asks for a name and asks the port for the change: the port's question is shown in words and only Yes makes the folder. A refusal or
//! an unavailable port is shown as a sentence in the chooser. The widget reports the path the person chose and never opens or reads the file.
//! The panel is compact in the middle of a big screen so Choose and Cancel stay near the list.
//!
//! Two parts added 2026-12-02 (F-SDK-623): `set_extensions(&["txt", "md"])` keeps only the files with those endings in the chooser (folders always
//! stay; case is ignored; the filter is said in the chooser and is SOFT: a `Show all files` switch lists the rest, and an empty list says why), and `PickMode::Save` is a save-as: the chooser lists folders and files, a tap on a file
//! copies its name, `Save here` asks for the file name (a slash or a control character is never part of it) and gives the whole path; a name that is
//! already a file needs a second press of Save, a name that is a folder or starts with a dot is refused in words. The widget makes no file.

use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
use crate::event::{Gesture, UiKey};
use crate::files::{inside_root, join, parent, Ask, Change, EntryInfo, FilesPort};
use crate::filesview::size_text;
use crate::geom::Rect;
use crate::listview::{Item, ListView, Select, ACTIONS as LIST_ACTIONS};
use crate::modal::{lay_buttons, scrim};
use crate::size::{Metrics, TypeRole};
use crate::theme::Theme;
use crate::tokens::{Radius, Space};
use crate::widgets;

pub use crate::files::MemFiles;

/// The longest path typed and the longest folder name.
pub const MAX_PATH: usize = 1024;
pub const MAX_NAME: usize = 255;

const A_FIELD: u32 = 0;
const A_BROWSE: u32 = 1;
const A_SCRIM: u32 = 2;
const A_CANCEL: u32 = 3;
const A_SELECT: u32 = 4;
const A_UP: u32 = 5;
const A_NEWDIR: u32 = 6;
const A_MAKE: u32 = 7;
const A_NEWCANCEL: u32 = 8;
const A_YES: u32 = 9;
const A_NO: u32 = 10;
const A_NAME: u32 = 11;
const A_SAVE: u32 = 12;
/// The `Show all files` switch of a chooser with a type filter.
const A_ALL: u32 = 13;
const A_LIST: u32 = 16;
/// The parts of the path above the list (`Home / Documents / ...`) are buttons that go there: the most that are shown at once.
const MAX_CRUMBS: u32 = 12;
const A_CRUMB0: u32 = A_LIST + LIST_ACTIONS;
/// How many action numbers a path field uses from its base.
pub const ACTIONS: u32 = A_CRUMB0 + MAX_CRUMBS;
/// The id of the `..` row (no real path starts with a control character).
const UP_ID: &str = "\u{1}up";

/// The widest the chooser is, in text sizes; and the width of the Browse button.
const EM_PANEL: f32 = 40.0;
const EM_BROWSE: f32 = 6.0;
/// The field needs this many text sizes before the button goes beside it instead of under it.
const EM_FIELD_MIN: f32 = 12.0;
/// The chooser leaves out its title and then its path line when the list would get fewer than this many targets of height.
const BODY_TARGETS: f32 = 5.0;
/// The tallest the chooser is, in text sizes: a compact panel in the middle of a big screen, with its buttons in reach.
const EM_PANEL_H: f32 = 24.0;

/// What the chooser picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickMode {
    File,
    Folder,
    /// A new or replaced file: the person picks the folder and types the name (`Save here`).
    Save,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PathEvent {
    None,
    /// The field has a new value (typed and confirmed with Enter, or chosen in the chooser).
    Changed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum State {
    Closed,
    Browse,
    NewFolder,
    /// Save-as: the file name is being typed in the folder shown.
    SaveName,
    Confirm(Ask),
}

pub struct PathField {
    base: u32,
    label: String,
    mode: PickMode,
    value: String,
    focused: bool,
    changed: Option<String>,
    state: State,
    dir: String,
    entries: Vec<EntryInfo>,
    /// Every entry of the folder (folders first), before the type filter.
    all: Vec<EntryInfo>,
    /// The type filter is soft: with this on every file is listed.
    show_all: bool,
    /// The folder of the home the chooser is limited to (`""` is all of the home); nothing above it is listed or reached.
    root: String,
    /// The root given was not a plain folder path (a `..`): nothing is listed.
    root_bad: bool,
    /// The paths the breadcrumb buttons of the last drawing go to.
    crumbs: Vec<String>,
    status: String,
    name: String,
    list: ListView,
    /// The endings of the files the chooser keeps (lower case, no dot); empty keeps all.
    exts: Vec<String>,
    /// A save of a name that is already a file was asked once; the next Save replaces.
    replace_ok: bool,
    /// F-SDK-9965: false for a chooser that only picks (the picker view): the `New folder` button is not shown.
    can_make_folder: bool,
}

impl PathField {
    pub fn new(action_base: u32, label: &str, mode: PickMode) -> PathField {
        PathField {
            base: action_base,
            label: label.chars().filter(|c| !c.is_control()).take(MAX_NAME).collect(),
            mode,
            value: String::new(),
            focused: false,
            changed: None,
            state: State::Closed,
            dir: String::new(),
            entries: Vec::new(),
            all: Vec::new(),
            show_all: false,
            root: String::new(),
            root_bad: false,
            crumbs: Vec::new(),
            status: String::new(),
            name: String::new(),
            list: ListView::new(action_base + A_LIST, Select::Single),
            exts: Vec::new(),
            replace_ok: false,
            can_make_folder: true,
        }
    }

    /// Keep only the files that end in one of `exts` in the chooser (`"txt"` or `".txt"`, any case); folders always stay. An empty list keeps every
    /// file. Not used in folder mode.
    pub fn set_extensions(&mut self, exts: &[&str]) {
        self.exts = exts.iter().map(|e| e.trim().trim_start_matches('.').to_lowercase()).filter(|e| !e.is_empty()).collect();
    }

    /// Limit the chooser to the folder `root` of the home (the app's own folder, the person's Documents): it starts there, lists only inside it, `Up` and Backspace stop
    /// there, the path above the list starts there, and a value outside it is ignored. The path it chooses is still the whole path from the home. Pair it with
    /// [`crate::files::RootedFiles`] on the port so the core side refuses the same paths. Call it before `open`. The default root is the home.
    pub fn set_root(&mut self, root: &str) {
        let r = root.trim_matches('/');
        self.root_bad = !inside_root("", r);
        self.root = if self.root_bad { String::new() } else { r.to_string() };
    }

    /// The root folder of the chooser (`""` for the home).
    pub fn root(&self) -> &str {
        &self.root
    }

    fn root_name(&self) -> String {
        if self.root.is_empty() { "Home".into() } else { self.root.rsplit('/').next().unwrap_or_default().to_string() }
    }

    fn outside_sentence(&self) -> String {
        format!("That is outside {}, which this app may open.", if self.root.is_empty() { "your home folder".to_string() } else { self.root_name() })
    }

    /// Whether the type filter is off for now (`Show all files`).
    pub fn shows_all(&self) -> bool {
        self.show_all
    }

    /// Turn the `Show all files` switch (the filter given by `set_extensions` is soft: the person can always see every file).
    pub fn set_show_all(&mut self, on: bool) {
        self.show_all = on;
        self.refilter();
    }

    fn filtering(&self) -> bool {
        !self.exts.is_empty() && !self.show_all && self.mode != PickMode::Folder
    }

    fn ext_ok(&self, name: &str) -> bool {
        self.exts.is_empty() || name.rsplit_once('.').is_some_and(|(_, e)| self.exts.iter().any(|x| x.eq_ignore_ascii_case(e)))
    }

    pub fn owns(&self, a: u32) -> bool {
        a >= self.base && a < self.base + ACTIONS
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    /// Set the value from the app (nothing is queued).
    pub fn set_value(&mut self, v: &str) {
        self.value = v.chars().filter(|c| !c.is_control()).take(MAX_PATH).collect();
    }

    /// The value the person set since the last call.
    pub fn take_changed(&mut self) -> Option<String> {
        self.changed.take()
    }

    pub fn is_open(&self) -> bool {
        self.state != State::Closed
    }

    /// The folder the chooser shows.
    pub fn dir(&self) -> &str {
        &self.dir
    }

    /// The sentence the chooser shows under the list (a refusal, the port's answer), empty for none.
    pub fn status(&self) -> &str {
        &self.status
    }

    /// The names of the rows in the chooser now, folders first.
    pub fn entries(&self) -> Vec<(String, bool)> {
        self.entries.iter().map(|e| (e.name.clone(), e.is_dir)).collect()
    }

    /// Whether the on-screen keyboard is wanted: the field has the keys, or a folder name is being typed.
    pub fn wants_keyboard(&self) -> bool {
        (self.focused && self.state == State::Closed) || matches!(self.state, State::NewFolder | State::SaveName)
    }

    /// Whether the chooser is open and so takes every key.
    pub fn wants_keys(&self) -> bool {
        self.state != State::Closed || self.focused
    }

    pub fn blur(&mut self) {
        self.focused = false;
    }

    fn load(&mut self, dir: &str, port: &mut dyn FilesPort) -> bool {
        if self.root_bad || !inside_root(&self.root, dir) {
            self.status = self.outside_sentence();
            return false;
        }
        match port.list(dir) {
            Ok(l) => {
                self.dir = dir.to_string();
                let mut all: Vec<EntryInfo> = l.entries.into_iter().filter(|e| e.is_dir || self.mode != PickMode::Folder).collect();
                // folders first, then files, each by name without regard to case (whatever order the port gave)
                all.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())).then_with(|| a.name.cmp(&b.name)));
                self.all = all;
                self.refilter();
                self.list.set_filter("");
                self.status = if l.truncated { "Only the first entries are shown.".into() } else { String::new() };
                true
            }
            Err(e) => {
                self.status = e.sentence();
                false
            }
        }
    }

    /// Rebuild the rows from `all` with the type filter as it is now: a `..` row first inside a folder, then the folders, then the files.
    fn refilter(&mut self) {
        let keep = self.list.selection().into_iter().next();
        self.entries = self.all.iter().filter(|e| e.is_dir || !self.filtering() || self.ext_ok(&e.name)).cloned().collect();
        let mut items: Vec<Item> = Vec::new();
        // (folder mode has `Up` only: there Enter on a row confirms the folder shown, and a `..` row under the cursor would take that Enter)
        if self.dir != self.root && self.mode != PickMode::Folder {
            items.push(Item::new(UP_ID, "..").with_detail("Up one folder"));
        }
        items.extend(self.entries.iter().map(|e| Item::new(&join(&self.dir, &e.name), &if e.is_dir { format!("{}/", e.name) } else { e.name.clone() }).with_detail(&if e.is_dir { "Folder".to_string() } else { size_text(e.size) })));
        self.list.set_items(items);
        if let Some(k) = keep {
            self.list.select(&k);
        }
    }

    /// How many files the type filter hides in this folder.
    fn hidden_files(&self) -> usize {
        self.all.iter().filter(|e| !e.is_dir).count() - self.entries.iter().filter(|e| !e.is_dir).count()
    }

    /// F-SDK-9965: a chooser that only picks has no `New folder` button (the picker view calls this with `false`).
    pub fn set_can_make_folder(&mut self, on: bool) {
        self.can_make_folder = on;
    }

    /// Open the chooser (what a tap on Browse does).
    pub fn open(&mut self, port: &mut dyn FilesPort) {
        self.focused = false;
        self.state = State::Browse;
        self.status.clear();
        let mut want = if self.mode == PickMode::Folder { self.value.clone() } else { parent(&self.value) };
        if !inside_root(&self.root, &want) {
            want = self.root.clone();
        }
        let root = self.root.clone();
        if !self.load(&want, port) && !self.load(&root, port) {
            // nothing could be listed: the chooser still opens, with the reason and Cancel
            self.entries.clear();
            self.all.clear();
            self.list.set_items(Vec::new());
        }
    }

    pub fn close(&mut self) {
        self.state = State::Closed;
        self.name.clear();
        self.replace_ok = false;
    }

    fn commit(&mut self, path: &str) -> PathEvent {
        self.value = path.to_string();
        self.changed = Some(path.to_string());
        self.close();
        PathEvent::Changed(path.to_string())
    }

    /// The file or folder a `Select` would give now, if there is one.
    pub fn candidate(&self) -> Option<String> {
        match self.mode {
            PickMode::Folder => Some(self.dir.clone()),
            PickMode::Save => None,
            PickMode::File => self.list.selection().into_iter().find(|id| self.entries.iter().any(|e| !e.is_dir && join(&self.dir, &e.name) == *id)),
        }
    }

    fn go_up(&mut self, port: &mut dyn FilesPort) {
        if self.dir != self.root {
            let up = parent(&self.dir);
            self.load(&up, port);
        }
    }

    /// What the list did: open a folder, confirm a file chosen twice.
    fn after_list(&mut self, before: Option<String>, port: &mut dyn FilesPort) -> PathEvent {
        let Some(id) = self.list.take_activated() else { return PathEvent::None };
        let _ = before;
        if id == UP_ID {
            self.go_up(port);
            return PathEvent::None;
        }
        let is_dir = self.entries.iter().any(|e| e.is_dir && join(&self.dir, &e.name) == id);
        if is_dir {
            self.load(&id, port);
            PathEvent::None
        } else if self.mode == PickMode::File {
            // a tap or Enter on a file chooses it: the field takes its whole path at once
            self.commit(&id)
        } else if self.mode == PickMode::Save {
            // a tap on a file of the list starts the name with it (to save over it, or to change it a little)
            self.name = self.entries.iter().find(|e| join(&self.dir, &e.name) == id).map(|e| e.name.clone()).unwrap_or_default();
            self.replace_ok = false;
            PathEvent::None
        } else {
            PathEvent::None
        }
    }

    fn make_folder(&mut self, port: &mut dyn FilesPort) {
        let name = self.name.trim().to_string();
        if name.is_empty() {
            self.status = "Type a name for the folder first.".into();
            return;
        }
        match port.change(&Change::MakeDir { dir: self.dir.clone(), name }) {
            Ok(ask) => {
                self.status.clear();
                self.state = State::Confirm(ask);
            }
            Err(e) => {
                self.status = e.sentence();
                self.state = State::Browse;
            }
        }
    }

    /// Save-as: check the typed name and give the whole path, or say in words what is wrong.
    fn save_name(&mut self) -> PathEvent {
        let name = self.name.trim().to_string();
        if name.is_empty() {
            self.status = "Type a name for the file first.".into();
            return PathEvent::None;
        }
        if name.starts_with('.') {
            self.status = "A name that starts with a dot is not allowed.".into();
            return PathEvent::None;
        }
        if self.entries.iter().any(|e| e.is_dir && e.name == name) {
            self.status = format!("A folder named {name} is already here; type another name.");
            return PathEvent::None;
        }
        if !self.replace_ok && self.entries.iter().any(|e| !e.is_dir && e.name == name) {
            self.status = format!("A file named {name} is already here. Press Save again to replace it.");
            self.replace_ok = true;
            return PathEvent::None;
        }
        self.commit(&join(&self.dir, &name))
    }

    fn decide(&mut self, yes: bool, port: &mut dyn FilesPort) {
        let State::Confirm(ask) = self.state.clone() else { return };
        self.state = State::Browse;
        self.name.clear();
        match port.decide(&ask.call, yes) {
            Ok(msg) => {
                let dir = self.dir.clone();
                self.load(&dir, port);
                self.status = msg;
            }
            Err(e) => self.status = e.sentence(),
        }
    }

    /// A tap on a part of the field or the chooser.
    pub fn action(&mut self, a: u32, port: &mut dyn FilesPort) -> PathEvent {
        if !self.owns(a) {
            return PathEvent::None;
        }
        let r = a - self.base;
        if r >= A_CRUMB0 {
            if self.state == State::Browse {
                if let Some(path) = self.crumbs.get((r - A_CRUMB0) as usize).cloned() {
                    self.load(&path, port);
                }
            }
            return PathEvent::None;
        }
        if r >= A_LIST {
            if self.state != State::Browse {
                return PathEvent::None;
            }
            let before = self.list.selection().into_iter().next();
            self.list.action(a);
            return self.after_list(before, port);
        }
        match (r, self.state.clone()) {
            (A_FIELD, State::Closed) => self.focused = true,
            (A_BROWSE, State::Closed) => self.open(port),
            (A_CANCEL | A_SCRIM, State::Browse) => self.close(),
            (A_SELECT, State::Browse) if self.mode == PickMode::Save => {
                self.status.clear();
                self.replace_ok = false;
                self.state = State::SaveName;
            }
            (A_SAVE, State::SaveName) => return self.save_name(),
            (A_NEWCANCEL, State::SaveName) => self.state = State::Browse,
            (A_NAME, State::SaveName) => {}
            (A_SELECT, State::Browse) => {
                if let Some(p) = self.candidate() {
                    return self.commit(&p);
                }
            }
            (A_UP, State::Browse) => self.go_up(port),
            (A_ALL, State::Browse) => self.set_show_all(!self.show_all),
            (A_NEWDIR, State::Browse) => {
                self.name.clear();
                self.status.clear();
                self.state = State::NewFolder;
            }
            (A_MAKE, State::NewFolder) => self.make_folder(port),
            (A_NEWCANCEL, State::NewFolder) => self.state = State::Browse,
            (A_YES, State::Confirm(_)) => self.decide(true, port),
            (A_NO, State::Confirm(_)) => self.decide(false, port),
            (A_NAME, State::NewFolder) => {}
            _ => {}
        }
        PathEvent::None
    }

    /// Typed or pasted text: into the field, the folder name or the chooser's search.
    pub fn text(&mut self, t: &str) {
        let clean: String = t.chars().filter(|c| !c.is_control()).collect();
        match self.state {
            State::Closed if self.focused => {
                let room = MAX_PATH.saturating_sub(self.value.chars().count());
                self.value.extend(clean.chars().take(room));
            }
            State::NewFolder | State::SaveName => {
                let room = MAX_NAME.saturating_sub(self.name.chars().count());
                self.name.extend(clean.chars().filter(|c| *c != '/').take(room));
                self.replace_ok = false;
            }
            State::Browse => self.list.text(&clean),
            _ => {}
        }
    }

    /// Keys. A closed field with the keyboard in it types; the chooser takes every key while it is open. Returns what changed.
    pub fn key(&mut self, k: UiKey, port: &mut dyn FilesPort) -> PathEvent {
        match self.state.clone() {
            State::Closed => {
                if !self.focused {
                    return PathEvent::None;
                }
                match k {
                    UiKey::Char(c) if !c.is_control() => self.text(&c.to_string()),
                    UiKey::Backspace => {
                        self.value.pop();
                    }
                    UiKey::Enter => {
                        self.focused = false;
                        self.changed = Some(self.value.clone());
                        return PathEvent::Changed(self.value.clone());
                    }
                    UiKey::Esc => self.focused = false,
                    _ => {}
                }
            }
            State::Browse => {
                let before = self.list.selection().into_iter().next();
                if k == UiKey::Esc && self.list.pick.filter().is_empty() {
                    self.close();
                } else if self.list.key(k) {
                    return self.after_list(before, port);
                } else if k == UiKey::Backspace {
                    self.go_up(port);
                } else if k == UiKey::Enter {
                    if let Some(p) = self.candidate() {
                        return self.commit(&p);
                    }
                }
            }
            State::NewFolder => match k {
                UiKey::Esc => self.state = State::Browse,
                UiKey::Enter => self.make_folder(port),
                UiKey::Backspace => {
                    self.name.pop();
                }
                UiKey::Char(c) if !c.is_control() => self.text(&c.to_string()),
                _ => {}
            },
            State::SaveName => match k {
                UiKey::Esc => self.state = State::Browse,
                UiKey::Enter => return self.save_name(),
                UiKey::Backspace => {
                    self.name.pop();
                    self.replace_ok = false;
                }
                UiKey::Char(c) if !c.is_control() => self.text(&c.to_string()),
                _ => {}
            },
            State::Confirm(_) => match k {
                UiKey::Esc => self.decide(false, port),
                UiKey::Enter => self.decide(true, port),
                _ => {}
            },
        }
        PathEvent::None
    }

    pub fn wheel(&mut self, n: i32) {
        if self.state == State::Browse {
            self.list.wheel(n);
        }
    }

    pub fn gesture(&mut self, g: &Gesture) -> bool {
        self.state == State::Browse && self.list.gesture(g)
    }

    /// Draw the field and its Browse button at the top of `area`; returns the height used.
    pub fn draw(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) -> f32 {
        let (sl, sm) = (m.size(TypeRole::Label), m.gap(Space::Sm));
        let h = m.control_h().max(sl + 2.0 * sm);
        let bw = m.em(EM_BROWSE).max(c.measure(sl, "Browse", TextStyle::Bold) + 2.0 * m.gap(Space::Lg)).min(area.w);
        let beside = area.w - bw - sm >= m.em(EM_FIELD_MIN).min(area.w / 2.0);
        let (field, button) = if beside { (Rect::new(area.x, area.y, area.w - bw - sm, h), Rect::new(area.right() - bw, area.y, bw, h)) } else { (Rect::new(area.x, area.y, area.w, h), Rect::new(area.x, area.y + h + sm, bw, h)) };
        widgets::field(c, th, m, field, &self.label, &self.value, self.focused && self.state == State::Closed, self.base + A_FIELD);
        widgets::surface(c, th, m, button, th.button, Radius::Md, false);
        let t = fit(c, sl, "Browse", TextStyle::Bold, (button.w - 2.0 * m.gap(Space::Xxs)).max(0.0));
        let tw = c.measure(sl, &t, TextStyle::Bold);
        c.text(button.x + ((button.w - tw) / 2.0).max(0.0), button.y + ((button.h - sl) / 2.0).max(0.0), sl, th.text, &t, TextStyle::Bold);
        c.hit(button, Hit::new(self.base + A_BROWSE, format!("Browse for {}", self.label), Role::Button));
        if beside { h } else { 2.0 * h + sm }
    }

    /// The path of the folder shown as buttons: `Home / Documents / notes`, each part a button that goes there. A path too long for the width loses
    /// its first parts (they stay one tap away with Up). Records where each button goes; returns the height used.
    fn draw_crumbs(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, row: Rect) -> f32 {
        let (sb, sm) = (m.size(TypeRole::Body), m.gap(Space::Sm));
        if self.dir == self.root {
            let h = m.leading(sb);
            let said = if self.root.is_empty() { "Home folder".to_string() } else { self.root_name() };
            c.text(row.x, row.y + ((row.h - h) / 2.0).max(0.0), sb, th.muted, &said, TextStyle::Regular);
            return row.h;
        }
        let mut parts: Vec<(String, String)> = vec![(self.root_name(), self.root.clone())];
        let mut acc = self.root.clone();
        let below = self.dir.strip_prefix(&self.root).unwrap_or(&self.dir).trim_start_matches('/').to_string();
        for seg in below.split('/').filter(|x| !x.is_empty()) {
            acc = join(&acc, seg);
            parts.push((seg.to_string(), acc.clone()));
        }
        let sep = c.measure(sb, "/", TextStyle::Regular) + sm;
        let width = |c: &mut dyn Canvas, p: &(String, String)| c.measure(sb, &p.0, TextStyle::Bold) + 2.0 * sm;
        // keep the last part, then as many before it as fit (Home always has a way back through Up)
        let mut first = parts.len() - 1;
        let mut used = width(c, &parts[first]);
        while first > 0 {
            let w = width(c, &parts[first - 1]) + sep;
            if used + w > row.w || parts.len() - (first - 1) > MAX_CRUMBS as usize {
                break;
            }
            used += w;
            first -= 1;
        }
        let mut x = row.x;
        for (i, part) in parts.iter().enumerate().skip(first) {
            if i > first {
                c.text(x, row.y + ((row.h - sb) / 2.0).max(0.0), sb, th.muted, "/", TextStyle::Regular);
                x += sep;
            }
            let last = i == parts.len() - 1;
            let pw = width(c, part);
            let w = if last { (row.right() - x).max(0.0).min(pw) } else { pw };
            let r = Rect::new(x, row.y, w, row.h);
            let t = fit(c, sb, &part.0, TextStyle::Bold, (w - 2.0 * sm).max(0.0));
            c.text(r.x + sm, r.y + ((r.h - sb) / 2.0).max(0.0), sb, if last { th.text } else { iyakki_uikit::skins::legible(th.accent, th.panel) }, &t, TextStyle::Bold);
            let n = self.crumbs.len() as u32;
            self.crumbs.push(part.1.clone());
            c.hit(r, Hit::new(self.base + A_CRUMB0 + n, part.0.clone(), Role::Button).with_state(if last { Hit::SELECTED } else { 0 }));
            x += w;
        }
        row.h
    }

    /// Draw the chooser over the whole `area` when it is open (nothing when it is closed). Call it last.
    pub fn draw_overlay(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        if self.state == State::Closed {
            return;
        }
        scrim(c, th, area, self.base + A_SCRIM);
        let (margin, pad, sm) = (m.gap(Space::Md), m.gap(Space::Lg), m.gap(Space::Sm));
        let w = m.em(EM_PANEL).min((area.w - 2.0 * margin).max(0.0));
        // a compact panel in the middle of a big screen: its Choose and Cancel buttons stay near the list instead of at the far bottom of the screen
        let ph = (area.h - 2.0 * margin).max(0.0).min(m.em(EM_PANEL_H));
        let outer = Rect::new(area.x + (area.w - w) / 2.0, area.y + ((area.h - ph) / 2.0).max(margin), w, ph);
        widgets::surface(c, th, m, outer, th.panel, Radius::Lg, true);
        let inner = Rect::new(outer.x + pad, outer.y + pad, (outer.w - 2.0 * pad).max(0.0), (outer.h - 2.0 * pad).max(0.0));
        let (st, sb, sc) = (m.size(TypeRole::Title), m.size(TypeRole::Body), m.size(TypeRole::Caption));
        let target = m.control_h();
        let browsing = self.state == State::Browse;
        // the bottom: Cancel and Select (or the buttons of the step)
        let labels: Vec<String> = match &self.state {
            State::Browse if self.mode == PickMode::Save => vec!["Cancel".into(), "Save here".into()],
            State::Browse => vec!["Cancel".into(), "Choose".into()],
            State::NewFolder => vec!["Cancel".into(), "Make folder".into()],
            State::SaveName => vec!["Cancel".into(), "Save".into()],
            State::Confirm(_) => vec!["No".into(), "Yes".into()],
            State::Closed => Vec::new(),
        };
        let (brects, bh) = lay_buttons(c, m, inner.w, &labels);
        let by = inner.bottom() - bh;
        let can_select = self.candidate().is_some();
        for (i, r) in brects.iter().enumerate() {
            let r = Rect::new(inner.x + r.x, by + r.y, r.w, r.h);
            let action = self.base + match (&self.state, i) {
                (State::Browse, 0) => A_CANCEL,
                (State::Browse, _) => A_SELECT,
                (State::NewFolder | State::SaveName, 0) => A_NEWCANCEL,
                (State::NewFolder, _) => A_MAKE,
                (State::SaveName, _) => A_SAVE,
                (_, 0) => A_NO,
                _ => A_YES,
            };
            let primary = i == labels.len() - 1;
            let off = self.state == State::Browse && primary && !can_select && self.mode != PickMode::Save;
            widgets::surface(c, th, m, r, if primary && !off { th.accent } else { th.button }, Radius::Md, primary && !off);
            let sl = m.size(TypeRole::Label);
            let t = fit(c, sl, &labels[i], TextStyle::Bold, (r.w - 2.0 * m.gap(Space::Xxs)).max(0.0));
            let tw = c.measure(sl, &t, TextStyle::Bold);
            let ink = if off { th.dim } else if primary { iyakki_uikit::skins::label_on(th, th.accent) } else { th.text };
            c.text(r.x + ((r.w - tw) / 2.0).max(0.0), r.y + ((r.h - sl) / 2.0).max(0.0), sl, ink, &t, TextStyle::Bold);
            c.hit(r, Hit::new(action, labels[i].clone(), Role::Button).with_state(if off { Hit::DISABLED } else { 0 }));
        }
        let mut top = inner.y;
        let mut bottom = by - sm;
        // the status line above the buttons
        if !self.status.is_empty() {
            let t = fit(c, sc, &self.status, TextStyle::Regular, inner.w);
            bottom -= sc;
            c.text(inner.x, bottom, sc, th.muted, &t, TextStyle::Regular);
            bottom -= sm;
        }
        let tight = |top: f32, bottom: f32| bottom - top < BODY_TARGETS * target;
        // the title, then the folder shown (left out when there is no room for the list)
        let title = match self.mode {
            PickMode::Folder => "Choose a folder",
            PickMode::Save => "Save as",
            PickMode::File => "Choose a file",
        };
        if !tight(top + st * 1.5, bottom) || !browsing {
            let t = fit(c, st, title, TextStyle::Bold, inner.w);
            c.text(inner.x, top, st, th.text, &t, TextStyle::Bold);
            top += m.leading(st) + sm;
        }
        match self.state.clone() {
            State::Browse => {
                self.crumbs.clear();
                if !tight(top + target, bottom) {
                    top += self.draw_crumbs(c, th, m, Rect::new(inner.x, top, inner.w, target)) + sm;
                }
                if self.filtering() && !tight(top + m.leading(sc), bottom) {
                    // say why some files are missing
                    let said = format!("Only {} files are shown (Show all files lists the rest).", self.exts.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(", "));
                    let t = fit(c, sc, &said, TextStyle::Regular, inner.w);
                    c.text(inner.x, top, sc, th.muted, &t, TextStyle::Regular);
                    top += m.leading(sc) + sm;
                }
                let mut tools: Vec<(String, u32)> = vec![("Up".into(), A_UP), ("New folder".into(), A_NEWDIR)];
                if !self.can_make_folder {
                    tools.truncate(1);
                }
                if !self.exts.is_empty() && self.mode != PickMode::Folder {
                    tools.push(("Show all files".into(), A_ALL));
                }
                let labels: Vec<String> = tools.iter().map(|t| t.0.clone()).collect();
                let (trects, th_) = lay_buttons(c, m, inner.w, &labels);
                if !tight(top + th_, bottom) {
                    for (i, r) in trects.iter().enumerate() {
                        let r = Rect::new(inner.x + r.x, top + r.y, r.w, r.h);
                        let (label, act) = (&tools[i].0, tools[i].1);
                        let off = act == A_UP && self.dir == self.root;
                        let on = act == A_ALL && self.show_all;
                        let fill = if on { th.accent } else { th.button };
                        widgets::surface(c, th, m, r, fill, Radius::Md, on);
                        let sl = m.size(TypeRole::Label);
                        let t = fit(c, sl, label, TextStyle::Bold, (r.w - 2.0 * m.gap(Space::Xxs)).max(0.0));
                        let tw = c.measure(sl, &t, TextStyle::Bold);
                        let ink = if off { th.dim } else { iyakki_uikit::skins::legible(th.text, fill) };
                        c.text(r.x + ((r.w - tw) / 2.0).max(0.0), r.y + ((r.h - sl) / 2.0).max(0.0), sl, ink, &t, TextStyle::Bold);
                        let mut state = if off { Hit::DISABLED } else { 0 };
                        if on {
                            state |= Hit::CHECKED;
                        }
                        c.hit(r, Hit::new(self.base + act, label.clone(), Role::Button).with_state(state));
                    }
                    top += th_ + sm;
                }
                if self.entries.is_empty() && !tight(top + m.leading(sc), bottom) {
                    // an empty list must never be a dead end: say why, and say how to see more
                    let hidden = self.hidden_files();
                    let said = if hidden > 0 {
                        format!("No {} files here ({hidden} other). Turn on Show all files to see them.", self.exts.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(" or "))
                    } else if self.dir.is_empty() {
                        "Nothing here yet.".to_string()
                    } else {
                        "This folder is empty. Use Up or the path above to go back.".to_string()
                    };
                    let t = fit(c, sc, &said, TextStyle::Regular, inner.w);
                    c.text(inner.x, top, sc, th.muted, &t, TextStyle::Regular);
                    top += m.leading(sc) + sm;
                }
                self.list.draw(c, th, m, Rect::new(inner.x, top, inner.w, (bottom - top).max(0.0)));
            }
            State::SaveName => {
                let t = fit(c, sb, &format!("Save in {}", if self.dir.is_empty() { "the home folder" } else { &self.dir }), TextStyle::Regular, inner.w);
                c.text(inner.x, top, sb, th.muted, &t, TextStyle::Regular);
                top += m.leading(sb) + sm;
                widgets::field(c, th, m, Rect::new(inner.x, top, inner.w, target), "File name", &self.name, true, self.base + A_NAME);
            }
            State::NewFolder => {
                let sl = m.size(TypeRole::Label);
                let t = fit(c, sb, &format!("A new folder in {}", if self.dir.is_empty() { "the home folder" } else { &self.dir }), TextStyle::Regular, inner.w);
                c.text(inner.x, top, sb, th.muted, &t, TextStyle::Regular);
                top += m.leading(sb) + sm;
                let _ = sl;
                widgets::field(c, th, m, Rect::new(inner.x, top, inner.w, target), "Folder name", &self.name, true, self.base + A_NAME);
            }
            State::Confirm(ask) => {
                let lines = crate::chatview::wrap(c, sb, TextStyle::Regular, &ask.summary, inner.w);
                for l in lines {
                    if top + m.leading(sb) > bottom {
                        break;
                    }
                    c.text(inner.x, top, sb, th.text, &l, TextStyle::Regular);
                    top += m.leading(sb);
                }
            }
            State::Closed => {}
        }
    }
}
