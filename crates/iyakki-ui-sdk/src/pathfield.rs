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
//! The chooser. It starts in the folder the field names (or the folder above the file it names, or the home when that is not there). A folder row
//! opens the folder; an `Up` button and Backspace (with an empty search) go to the parent; the search field filters the rows. In file mode a tap on a
//! file chooses it and a second tap, Enter or `Select` confirms it; in folder mode only folders are listed and `Select` confirms the folder shown.
//! `New folder` asks for a name and asks the port for the change: the port's question is shown in words and only Yes makes the folder. A refusal or
//! an unavailable port is shown as a sentence in the chooser. The widget reports the path the person chose and never opens or reads the file.
//!
//! Two parts added 2026-12-02 (F-SDK-623): `set_extensions(&["txt", "md"])` keeps only the files with those endings in the chooser (folders always
//! stay; case is ignored; the filter is said in the chooser), and `PickMode::Save` is a save-as: the chooser lists folders and files, a tap on a file
//! copies its name, `Save here` asks for the file name (a slash or a control character is never part of it) and gives the whole path; a name that is
//! already a file needs a second press of Save, a name that is a folder or starts with a dot is refused in words. The widget makes no file.

use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
use crate::event::{Gesture, UiKey};
use crate::files::{join, parent, Ask, Change, EntryInfo, FilesPort};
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
const A_LIST: u32 = 16;
/// How many action numbers a path field uses from its base.
pub const ACTIONS: u32 = A_LIST + LIST_ACTIONS;

/// The widest the chooser is, in text sizes; and the width of the Browse button.
const EM_PANEL: f32 = 40.0;
const EM_BROWSE: f32 = 6.0;
/// The field needs this many text sizes before the button goes beside it instead of under it.
const EM_FIELD_MIN: f32 = 12.0;
/// The chooser leaves out its title and then its path line when the list would get fewer than this many targets of height.
const BODY_TARGETS: f32 = 5.0;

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
    status: String,
    name: String,
    list: ListView,
    /// The endings of the files the chooser keeps (lower case, no dot); empty keeps all.
    exts: Vec<String>,
    /// A save of a name that is already a file was asked once; the next Save replaces.
    replace_ok: bool,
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
            status: String::new(),
            name: String::new(),
            list: ListView::new(action_base + A_LIST, Select::Single),
            exts: Vec::new(),
            replace_ok: false,
        }
    }

    /// Keep only the files that end in one of `exts` in the chooser (`"txt"` or `".txt"`, any case); folders always stay. An empty list keeps every
    /// file. Not used in folder mode.
    pub fn set_extensions(&mut self, exts: &[&str]) {
        self.exts = exts.iter().map(|e| e.trim().trim_start_matches('.').to_lowercase()).filter(|e| !e.is_empty()).collect();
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
        match port.list(dir) {
            Ok(l) => {
                self.dir = dir.to_string();
                self.entries = l.entries.into_iter().filter(|e| e.is_dir || (self.mode != PickMode::Folder && self.ext_ok(&e.name))).collect();
                let items = self.entries.iter().map(|e| Item::new(&join(dir, &e.name), &if e.is_dir { format!("{}/", e.name) } else { e.name.clone() }).with_detail(&if e.is_dir { "Folder".to_string() } else { size_text(e.size) })).collect();
                self.list.set_items(items);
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

    /// Open the chooser (what a tap on Browse does).
    pub fn open(&mut self, port: &mut dyn FilesPort) {
        self.focused = false;
        self.state = State::Browse;
        self.status.clear();
        let want = if self.mode == PickMode::Folder { self.value.clone() } else { parent(&self.value) };
        if !self.load(&want, port) && !self.load("", port) {
            // nothing could be listed: the chooser still opens, with the reason and Cancel
            self.entries.clear();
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
        if !self.dir.is_empty() {
            let up = parent(&self.dir);
            self.load(&up, port);
        }
    }

    /// What the list did: open a folder, confirm a file chosen twice.
    fn after_list(&mut self, before: Option<String>, port: &mut dyn FilesPort) -> PathEvent {
        let Some(id) = self.list.take_activated() else { return PathEvent::None };
        let is_dir = self.entries.iter().any(|e| e.is_dir && join(&self.dir, &e.name) == id);
        if is_dir {
            self.load(&id, port);
            PathEvent::None
        } else if self.mode == PickMode::File && before.as_deref() == Some(id.as_str()) {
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

    /// Draw the chooser over the whole `area` when it is open (nothing when it is closed). Call it last.
    pub fn draw_overlay(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        if self.state == State::Closed {
            return;
        }
        scrim(c, th, area, self.base + A_SCRIM);
        let (margin, pad, sm) = (m.gap(Space::Md), m.gap(Space::Lg), m.gap(Space::Sm));
        let w = m.em(EM_PANEL).min((area.w - 2.0 * margin).max(0.0));
        let outer = Rect::new(area.x + (area.w - w) / 2.0, area.y + margin, w, (area.h - 2.0 * margin).max(0.0));
        widgets::surface(c, th, m, outer, th.panel, Radius::Lg, true);
        let inner = Rect::new(outer.x + pad, outer.y + pad, (outer.w - 2.0 * pad).max(0.0), (outer.h - 2.0 * pad).max(0.0));
        let (st, sb, sc) = (m.size(TypeRole::Title), m.size(TypeRole::Body), m.size(TypeRole::Caption));
        let target = m.control_h();
        let browsing = self.state == State::Browse;
        // the bottom: Cancel and Select (or the buttons of the step)
        let labels: Vec<String> = match &self.state {
            State::Browse if self.mode == PickMode::Save => vec!["Cancel".into(), "Save here".into()],
            State::Browse => vec!["Cancel".into(), "Select".into()],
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
                if !tight(top + m.leading(sb), bottom) {
                    let shown = if self.dir.is_empty() { "Home folder".to_string() } else { format!("Home / {}", self.dir.replace('/', " / ")) };
                    let mut s = shown.clone();
                    while c.measure(sb, &s, TextStyle::Regular) > inner.w && s.chars().count() > 2 {
                        s.remove(0);
                    }
                    if s != shown {
                        s.insert(0, '\u{2026}');
                    }
                    c.text(inner.x, top, sb, th.muted, &s, TextStyle::Regular);
                    top += m.leading(sb) + sm;
                }
                if !self.exts.is_empty() && !tight(top + m.leading(sc), bottom) {
                    // say why some files are missing
                    let said = format!("Only {} files are shown.", self.exts.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(", "));
                    let t = fit(c, sc, &said, TextStyle::Regular, inner.w);
                    c.text(inner.x, top, sc, th.muted, &t, TextStyle::Regular);
                    top += m.leading(sc) + sm;
                }
                let tools = vec!["Up".to_string(), "New folder".to_string()];
                let (trects, th_) = lay_buttons(c, m, inner.w, &tools);
                if !tight(top + th_, bottom) {
                    for (i, r) in trects.iter().enumerate() {
                        let r = Rect::new(inner.x + r.x, top + r.y, r.w, r.h);
                        let off = i == 0 && self.dir.is_empty();
                        widgets::surface(c, th, m, r, th.button, Radius::Md, false);
                        let sl = m.size(TypeRole::Label);
                        let t = fit(c, sl, &tools[i], TextStyle::Bold, (r.w - 2.0 * m.gap(Space::Xxs)).max(0.0));
                        let tw = c.measure(sl, &t, TextStyle::Bold);
                        c.text(r.x + ((r.w - tw) / 2.0).max(0.0), r.y + ((r.h - sl) / 2.0).max(0.0), sl, if off { th.dim } else { th.text }, &t, TextStyle::Bold);
                        c.hit(r, Hit::new(self.base + if i == 0 { A_UP } else { A_NEWDIR }, tools[i].clone(), Role::Button).with_state(if off { Hit::DISABLED } else { 0 }));
                    }
                    top += th_ + sm;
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
