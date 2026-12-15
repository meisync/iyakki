//! The ports of the pages of the `look` area (plan 2.2): Appearance, Home layout and Desktop views each take everything from one small trait; nothing
//! here reaches the machine. Every port says who is asking and takes the audit line the page writes after a change that went through. The in-memory
//! fakes are the real thing for the tests and the browser preview; the shell's adapters implement the same traits over the person's own files
//! (`my-look.look`, the layout file, the views file).
//!
//! The wallpaper itself is not a port of this area: the page sets it through the context's `WallpaperPort` (the SDK's own), and tells
//! [`AppearancePort::keep_wallpaper`] to keep it in the person's own Look.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// Who is asking, and where the audit line goes.
pub trait Who {
    fn is_admin(&self) -> bool;
    fn audit(&mut self, action: &str, detail: &str);
}

/// What every fake keeps: the role, the audit lines, and a refusal to hand back from the next call.
#[derive(Clone, Debug)]
pub struct Base {
    pub admin: bool,
    pub audits: Vec<(String, String)>,
    pub fail: Option<String>,
}

impl Default for Base {
    fn default() -> Base {
        Base { admin: true, audits: Vec::new(), fail: None }
    }
}

impl Base {
    /// The refusal set for the next call, once.
    pub fn check(&mut self) -> Result<(), String> {
        match self.fail.take() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

macro_rules! mem_who {
    ($t:ty) => {
        impl Who for $t {
            fn is_admin(&self) -> bool {
                self.0.borrow().base.admin
            }
            fn audit(&mut self, action: &str, detail: &str) {
                self.0.borrow_mut().base.audits.push((action.into(), detail.into()));
            }
        }
    };
}

// ---- Appearance ----

/// The choice rows of the page, by key: each has a list of words and the one that is chosen.
pub const CHOICES: [&str; 12] = ["look", "font", "codefont", "line", "tracking", "iconstyle", "iconshape", "iconsize", "launcher", "columns", "spacing", "dock"];
/// The switches of the page, by key.
pub const FLAGS: [&str; 8] = ["tabular", "labels", "running", "bar_clock", "bar_battery", "bar_network", "bar_volume", "bar_apps"];

/// What Appearance needs: the person's Look as rows of choices and switches, the dock's pinned apps, and the wallpaper kept in the Look.
pub trait AppearancePort: Who {
    /// The words of a choice row and the index chosen (an empty list when the key is not known).
    fn choice(&self, key: &str) -> (Vec<String>, usize);
    /// Choose one; the Look is checked, kept as the person's own and the shell told. The text is what the page says.
    fn set_choice(&mut self, key: &str, index: usize) -> Result<String, String>;
    fn flag(&self, key: &str) -> bool;
    fn set_flag(&mut self, key: &str, on: bool) -> Result<String, String>;
    /// The apps that have a version on the UI SDK, one row each: (key `sdk_<id>`, label, one line). The real port builds this from the one list of the
    /// apps (`iyakki_shared::sdkapps`), so a new app gets its switch without a change here; the page shows one switch per row, in this order.
    fn sdk_apps(&self) -> Vec<(String, String, String)>;
    /// The master switch above the per-app rows: (key `sdk_all`, label, one line). On sets every row on, off sets them all off; it reads on only
    /// when every row is on.
    fn sdk_master(&self) -> (String, String, String);
    /// The wallpaper (its key) the Look just chosen asks for, when it asks for one: the page puts it on the screen.
    fn look_wallpaper(&self) -> Option<String>;
    /// Keep the wallpaper (its key) the person chose in their own Look.
    fn keep_wallpaper(&mut self, key: &str) -> Result<(), String>;
    /// The names of the apps in the dock now.
    fn pinned(&self) -> Vec<String>;
    /// Pin the next app this person may use (the dock holds ten).
    fn pin_next(&mut self) -> Result<String, String>;
    fn unpin_last(&mut self) -> Result<String, String>;
    /// Put the usual apps back in the dock.
    fn reset_dock(&mut self) -> Result<String, String>;
    /// F-SDK-3900: what the person's skin file is, in words (in use, none, refused with its lines, overruled by High contrast), and whether a file is kept
    /// (then the page offers to take it away). The default is "no file", for a port that has no profile folder.
    fn skin_file(&self) -> (String, bool) {
        ("no skin file (the Look you chose draws alone)".into(), false)
    }
    /// F-SDK-3900: take the skin file away (the Look the person chose draws alone again). The click is the person's yes; the page audits it.
    fn remove_skin_file(&mut self) -> Result<String, String> {
        Err("There is no skin file.".into())
    }
}

#[derive(Clone, Debug)]
pub struct AppearanceState {
    pub base: Base,
    pub choices: BTreeMap<String, (Vec<String>, usize)>,
    pub flags: BTreeMap<String, bool>,
    pub kept_wallpaper: Option<String>,
    /// What choosing a Look puts on the wallpaper (a Look file may name one).
    pub look_wallpaper: Option<String>,
    pub pinned: Vec<String>,
    pub pinnable: Vec<String>,
    /// How many more apps than the seven named below the fake lists (a page of 31 switches in a test).
    pub more_sdk: usize,
    /// The words of the skin file in force, None when there is none (F-SDK-3900).
    pub skin: Option<String>,
}

#[derive(Clone)]
pub struct MemAppearance(pub Rc<RefCell<AppearanceState>>);

impl MemAppearance {
    pub fn new() -> MemAppearance {
        let words = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<String>>();
        let mut choices = BTreeMap::new();
        for (k, v, at) in [
            ("look", words(&["Default", "Compact", "Classic"]), 0),
            ("font", words(&["DejaVu Sans (Bitstream Vera)", "Liberation Sans (SIL OFL)"]), 0),
            ("codefont", words(&["DejaVu Sans Mono (Bitstream Vera)", "Liberation Mono (SIL OFL)"]), 0),
            ("line", words(&["tight", "normal", "loose"]), 1),
            ("tracking", words(&["normal", "wide", "wider"]), 0),
            ("iconstyle", words(&["gradient", "flat", "outline", "glass", "3d"]), 0),
            ("iconshape", words(&["squircle", "circle", "rounded", "square"]), 0),
            ("iconsize", words(&["S", "M", "L"]), 1),
            ("launcher", words(&["paged", "grid", "list"]), 0),
            ("columns", words(&["automatic", "3", "4", "5", "6", "7", "8"]), 0),
            ("spacing", words(&["compact", "comfortable", "roomy"]), 1),
            ("dock", words(&["bottom", "left", "right", "off"]), 0),
        ] {
            choices.insert(k.to_string(), (v, at));
        }
        let mut flags = BTreeMap::new();
        for k in FLAGS {
            flags.insert(k.to_string(), k.starts_with("bar_") || k == "labels" || k == "running");
        }
        MemAppearance(Rc::new(RefCell::new(AppearanceState { base: Base::default(), choices, flags, kept_wallpaper: None, look_wallpaper: None, pinned: words(&["Chat", "Browser", "IDE"]), pinnable: words(&["Chat", "Browser", "IDE", "Edit", "CLI", "System"]), more_sdk: 0, skin: None })))
    }
}

impl Default for MemAppearance {
    fn default() -> Self {
        MemAppearance::new()
    }
}

mem_who!(MemAppearance);

impl AppearancePort for MemAppearance {
    fn choice(&self, key: &str) -> (Vec<String>, usize) {
        self.0.borrow().choices.get(key).cloned().unwrap_or_default()
    }
    fn set_choice(&mut self, key: &str, index: usize) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        let Some(c) = s.choices.get_mut(key) else { return Err("That choice is not known.".into()) };
        if index >= c.0.len() {
            return Err("That is not one of the choices.".into());
        }
        c.1 = index;
        Ok(format!("{}: {}.", key, c.0[index]))
    }
    fn flag(&self, key: &str) -> bool {
        if key == "sdk_all" {
            let rows = self.sdk_apps();
            return !rows.is_empty() && rows.iter().all(|r| self.flag(&r.0));
        }
        self.0.borrow().flags.get(key).copied().unwrap_or(false)
    }
    fn set_flag(&mut self, key: &str, on: bool) -> Result<String, String> {
        if key == "sdk_all" {
            let keys: Vec<String> = self.sdk_apps().into_iter().map(|r| r.0).collect();
            let mut s = self.0.borrow_mut();
            s.base.check()?;
            for k in keys {
                s.flags.insert(k, on);
            }
            return Ok(format!("sdk_all: {}.", if on { "on" } else { "off" }));
        }
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.flags.insert(key.to_string(), on);
        Ok(format!("{key}: {}.", if on { "on" } else { "off" }))
    }
    fn sdk_apps(&self) -> Vec<(String, String, String)> {
        [
            ("edit", "Editor", "The editor with the new screens: pinch changes the text size; the usual one stays."),
            ("cli", "Terminal", "The command line with the new screens and the whole-session terminal; the usual one stays."),
            ("calendar", "Calendar", "The calendar with the new screens; the usual one stays."),
            ("radio", "Radio", "The radio with the new screens, stations in a searchable list; the usual one stays."),
            ("runs", "Runs", "The small runs screen with the new screens (not the full timeline); the usual one stays."),
            ("chat", "Chat", "The small chat with the new screens (not the full chat screen); the usual one stays."),
            ("runlog", "Runs full timeline", "The full RUNS screen (timeline, integrity check, jobs) with the new screens; the usual one stays."),
        ]
        .iter()
        .map(|(id, name, help)| (format!("sdk_{id}"), format!("{name} (new screens, experimental)"), help.to_string()))
        .chain((0..self.0.borrow().more_sdk).map(|n| (format!("sdk_more{n}"), format!("More{n} (new screens, experimental)"), "Another app.".to_string())))
        .collect()
    }
    fn sdk_master(&self) -> (String, String, String) {
        ("sdk_all".into(), "Use the new screens everywhere (experimental)".into(), "Every app with new screens opens them at once; each app can still be switched back on its own row.".into())
    }
    fn look_wallpaper(&self) -> Option<String> {
        self.0.borrow().look_wallpaper.clone()
    }
    fn keep_wallpaper(&mut self, key: &str) -> Result<(), String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.kept_wallpaper = Some(key.to_string());
        Ok(())
    }
    fn pinned(&self) -> Vec<String> {
        self.0.borrow().pinned.clone()
    }
    fn pin_next(&mut self) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        let next = s.pinnable.iter().find(|n| !s.pinned.contains(n)).cloned();
        match next {
            Some(n) if s.pinned.len() < 10 => {
                s.pinned.push(n.clone());
                Ok(format!("{n} is in the dock."))
            }
            _ => Err("The dock is full (10 apps) or every app you may use is already in it.".into()),
        }
    }
    fn unpin_last(&mut self) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        if s.pinned.pop().is_some() {
            Ok("The last app is out of the dock.".into())
        } else {
            Err("The dock is empty.".into())
        }
    }
    fn skin_file(&self) -> (String, bool) {
        match &self.0.borrow().skin {
            Some(w) => (w.clone(), true),
            None => ("no skin file (the Look you chose draws alone)".into(), false),
        }
    }
    fn remove_skin_file(&mut self) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.skin.take().map(|_| "The skin file is taken away; the Look you chose draws alone.".to_string()).ok_or_else(|| "There is no skin file.".to_string())
    }
    fn reset_dock(&mut self) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.pinned = ["Chat", "Browser", "IDE"].iter().map(|s| s.to_string()).collect();
        Ok("Dock: the usual apps again.".into())
    }
}

// ---- Home layout ----

/// A group of the home screen: the four built-in ones and the person's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub id: String,
    pub name: String,
    /// How many tiles the person put in it.
    pub moved: usize,
    pub builtin: bool,
}

/// A tile and the group it is listed in now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tile {
    pub key: String,
    pub title: String,
    pub group: String,
    pub moved: bool,
}

pub trait HomeLayoutPort: Who {
    fn groups(&self) -> Vec<Group>;
    fn tiles(&self) -> Vec<Tile>;
    fn create_group(&mut self, name: &str) -> Result<String, String>;
    fn rename_group(&mut self, id: &str, name: &str) -> Result<String, String>;
    /// Delete a group of the person's own; the tiles in it go back to their own group. Returns how many.
    fn delete_group(&mut self, id: &str) -> Result<usize, String>;
    /// Put an own group one place earlier or later; false when it cannot move.
    fn shift_group(&mut self, id: &str, earlier: bool) -> bool;
    /// List a tile in the group with this name.
    fn move_tile(&mut self, key: &str, group_name: &str) -> Result<(), String>;
    fn reset_tile(&mut self, key: &str);
    fn reset_all(&mut self);
    /// Whether a default layout for new accounts is set.
    fn has_default(&self) -> bool;
    fn set_default(&mut self) -> Result<(), String>;
    fn clear_default(&mut self);
}

#[derive(Clone, Debug)]
pub struct LayoutState {
    pub base: Base,
    pub groups: Vec<Group>,
    pub tiles: Vec<Tile>,
    pub default_set: bool,
}

#[derive(Clone)]
pub struct MemHomeLayout(pub Rc<RefCell<LayoutState>>);

impl MemHomeLayout {
    pub fn new() -> MemHomeLayout {
        let g = |id: &str, name: &str, builtin: bool| Group { id: id.into(), name: name.into(), moved: 0, builtin };
        let t = |key: &str, title: &str, group: &str| Tile { key: key.into(), title: title.into(), group: group.into(), moved: false };
        MemHomeLayout(Rc::new(RefCell::new(LayoutState {
            base: Base::default(),
            groups: vec![g("web", "Web", true), g("media", "Media", true), g("work", "Work", true), g("system", "System", true)],
            tiles: vec![t("chat", "Chat", "Work"), t("browser", "Browser", "Web"), t("radio", "Radio", "Media"), t("settings", "Settings", "System")],
            default_set: false,
        })))
    }
}

impl Default for MemHomeLayout {
    fn default() -> Self {
        MemHomeLayout::new()
    }
}

mem_who!(MemHomeLayout);

impl HomeLayoutPort for MemHomeLayout {
    fn groups(&self) -> Vec<Group> {
        self.0.borrow().groups.clone()
    }
    fn tiles(&self) -> Vec<Tile> {
        self.0.borrow().tiles.clone()
    }
    fn create_group(&mut self, name: &str) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        let n = name.trim();
        if n.is_empty() || n.chars().count() > 16 {
            return Err("A group name is 1 to 16 characters.".into());
        }
        if s.groups.iter().any(|g| g.name.eq_ignore_ascii_case(n)) {
            return Err("A group with that name exists.".into());
        }
        s.groups.push(Group { id: format!("own-{}", n.to_lowercase()), name: n.into(), moved: 0, builtin: false });
        Ok(format!("Made the group {n}."))
    }
    fn rename_group(&mut self, id: &str, name: &str) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        let n = name.trim().to_string();
        if n.is_empty() || n.chars().count() > 16 {
            return Err("A group name is 1 to 16 characters.".into());
        }
        match s.groups.iter_mut().find(|g| g.id == id && !g.builtin) {
            Some(g) => {
                let old = std::mem::replace(&mut g.name, n.clone());
                for t in s.tiles.iter_mut().filter(|t| t.group == old) {
                    t.group = n.clone();
                }
                Ok(format!("Renamed to {n}."))
            }
            None => Err("The built-in groups keep their names.".into()),
        }
    }
    fn delete_group(&mut self, id: &str) -> Result<usize, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        let Some(at) = s.groups.iter().position(|g| g.id == id && !g.builtin) else { return Err("The built-in groups cannot be deleted.".into()) };
        let g = s.groups.remove(at);
        let mut n = 0;
        for t in s.tiles.iter_mut().filter(|t| t.group == g.name) {
            t.group = "Work".into();
            t.moved = false;
            n += 1;
        }
        Ok(n)
    }
    fn shift_group(&mut self, id: &str, earlier: bool) -> bool {
        let mut s = self.0.borrow_mut();
        let Some(at) = s.groups.iter().position(|g| g.id == id && !g.builtin) else { return false };
        let to = if earlier { at.checked_sub(1) } else { Some(at + 1).filter(|n| *n < s.groups.len()) };
        match to.filter(|n| !s.groups[*n].builtin) {
            Some(n) => {
                s.groups.swap(at, n);
                true
            }
            None => false,
        }
    }
    fn move_tile(&mut self, key: &str, group_name: &str) -> Result<(), String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        if !s.groups.iter().any(|g| g.name == group_name) {
            return Err("There is no such group.".into());
        }
        match s.tiles.iter_mut().find(|t| t.key == key) {
            Some(t) => {
                t.group = group_name.into();
                t.moved = true;
                Ok(())
            }
            None => Err("There is no such tile.".into()),
        }
    }
    fn reset_tile(&mut self, key: &str) {
        let mut s = self.0.borrow_mut();
        if let Some(t) = s.tiles.iter_mut().find(|t| t.key == key) {
            t.moved = false;
            t.group = "Work".into();
        }
    }
    fn reset_all(&mut self) {
        let mut s = self.0.borrow_mut();
        for t in s.tiles.iter_mut() {
            t.moved = false;
        }
    }
    fn has_default(&self) -> bool {
        self.0.borrow().default_set
    }
    fn set_default(&mut self) -> Result<(), String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.default_set = true;
        Ok(())
    }
    fn clear_default(&mut self) {
        self.0.borrow_mut().default_set = false;
    }
}

// ---- Desktop views ----

/// One named view: its number is its place in the list (1 to 9).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewRow {
    pub id: u32,
    pub name: String,
    pub locked: bool,
    /// How many apps its template opens first.
    pub tiles: usize,
}

/// The settings that are not about one view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewsSettings {
    /// Which step keys are on: 0 browser-style, 1 Mac-style, 2 both.
    pub key_set: usize,
    /// Whether the lock or the screen saver returns to the first view.
    pub reset_on_lock: bool,
    /// Whether each view's window arrangement is remembered.
    pub remember_layout: bool,
    /// Whether every app keeps one window.
    pub one_window: bool,
    /// The person's own step keys (previous, next), typed.
    pub own_keys: Option<(String, String)>,
}

pub const KEY_SETS: [&str; 3] = ["Browser-style", "Mac-style", "Both"];
pub const MAX_VIEWS: usize = 9;

pub trait ViewsPort: Who {
    fn views(&self) -> Vec<ViewRow>;
    fn settings(&self) -> ViewsSettings;
    /// The templates a new view can start from, by name with their apps.
    fn templates(&self) -> Vec<String>;
    fn add(&mut self, name: &str) -> Result<String, String>;
    fn add_from_template(&mut self, index: usize) -> Result<String, String>;
    fn rename(&mut self, id: u32, name: &str) -> Result<String, String>;
    fn delete(&mut self, id: u32) -> Result<(), String>;
    fn shift(&mut self, id: u32, earlier: bool) -> bool;
    fn set_locked(&mut self, id: u32, locked: bool);
    fn set_key_set(&mut self, index: usize);
    fn set_reset_on_lock(&mut self, on: bool);
    fn set_remember_layout(&mut self, on: bool);
    fn set_one_window(&mut self, on: bool);
    /// Both empty turns the keys off; a key that is taken is refused.
    fn set_own_keys(&mut self, previous: &str, next: &str) -> Result<String, String>;
}

#[derive(Clone, Debug)]
pub struct ViewsState {
    pub base: Base,
    pub views: Vec<ViewRow>,
    pub settings: ViewsSettings,
    pub templates: Vec<String>,
    pub next_id: u32,
}

#[derive(Clone)]
pub struct MemViews(pub Rc<RefCell<ViewsState>>);

impl MemViews {
    pub fn new() -> MemViews {
        MemViews(Rc::new(RefCell::new(ViewsState {
            base: Base::default(),
            views: vec![ViewRow { id: 1, name: "Main".into(), locked: false, tiles: 0 }],
            settings: ViewsSettings { key_set: 0, reset_on_lock: true, remember_layout: false, one_window: false, own_keys: None },
            templates: vec!["Work (CHAT, EDIT, CLI)".into(), "Media (RADIO)".into(), "Monitoring (USAGE, RUNS)".into()],
            next_id: 2,
        })))
    }
}

impl Default for MemViews {
    fn default() -> Self {
        MemViews::new()
    }
}

mem_who!(MemViews);

impl ViewsPort for MemViews {
    fn views(&self) -> Vec<ViewRow> {
        self.0.borrow().views.clone()
    }
    fn settings(&self) -> ViewsSettings {
        self.0.borrow().settings.clone()
    }
    fn templates(&self) -> Vec<String> {
        self.0.borrow().templates.clone()
    }
    fn add(&mut self, name: &str) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        let n = name.trim().to_string();
        if n.is_empty() || n.chars().count() > 16 {
            return Err("A view name is 1 to 16 characters.".into());
        }
        if s.views.len() >= MAX_VIEWS {
            return Err(format!("There can be {MAX_VIEWS} views."));
        }
        let id = s.next_id;
        s.next_id += 1;
        s.views.push(ViewRow { id, name: n.clone(), locked: false, tiles: 0 });
        Ok(format!("Made the view {n}."))
    }
    fn add_from_template(&mut self, index: usize) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        let Some(t) = s.templates.get(index).cloned() else { return Err("There is no such template.".into()) };
        if s.views.len() >= MAX_VIEWS {
            return Err(format!("There can be {MAX_VIEWS} views."));
        }
        let name = t.split(" (").next().unwrap_or("View").to_string();
        let id = s.next_id;
        s.next_id += 1;
        s.views.push(ViewRow { id, name: name.clone(), locked: false, tiles: t.matches(',').count() + 1 });
        Ok(format!("Made the view {name}. Its apps open the first time you switch to it."))
    }
    fn rename(&mut self, id: u32, name: &str) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        let n = name.trim().to_string();
        if n.is_empty() || n.chars().count() > 16 {
            return Err("A view name is 1 to 16 characters.".into());
        }
        match s.views.iter_mut().find(|v| v.id == id) {
            Some(v) => {
                v.name = n.clone();
                Ok(format!("Renamed to {n}."))
            }
            None => Err("There is no such view.".into()),
        }
    }
    fn delete(&mut self, id: u32) -> Result<(), String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        if s.views.len() <= 1 {
            return Err("The last view cannot be deleted.".into());
        }
        s.views.retain(|v| v.id != id);
        Ok(())
    }
    fn shift(&mut self, id: u32, earlier: bool) -> bool {
        let mut s = self.0.borrow_mut();
        let Some(at) = s.views.iter().position(|v| v.id == id) else { return false };
        let to = if earlier { at.checked_sub(1) } else { Some(at + 1).filter(|n| *n < s.views.len()) };
        match to {
            Some(n) => {
                s.views.swap(at, n);
                true
            }
            None => false,
        }
    }
    fn set_locked(&mut self, id: u32, locked: bool) {
        if let Some(v) = self.0.borrow_mut().views.iter_mut().find(|v| v.id == id) {
            v.locked = locked;
        }
    }
    fn set_key_set(&mut self, index: usize) {
        self.0.borrow_mut().settings.key_set = index.min(2);
    }
    fn set_reset_on_lock(&mut self, on: bool) {
        self.0.borrow_mut().settings.reset_on_lock = on;
    }
    fn set_remember_layout(&mut self, on: bool) {
        self.0.borrow_mut().settings.remember_layout = on;
    }
    fn set_one_window(&mut self, on: bool) {
        self.0.borrow_mut().settings.one_window = on;
    }
    fn set_own_keys(&mut self, previous: &str, next: &str) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        let (p, n) = (previous.trim().to_uppercase(), next.trim().to_uppercase());
        if p.is_empty() && n.is_empty() {
            s.settings.own_keys = None;
            return Ok("Own step keys are off.".into());
        }
        let ok = |k: &str| k.chars().count() == 1 && k.chars().all(|c| c.is_ascii_alphabetic() && !"MQLS".contains(c));
        if !ok(&p) || !ok(&n) || p == n {
            return Err("Use two different letters other than M, Q, L and S.".into());
        }
        s.settings.own_keys = Some((p.clone(), n.clone()));
        Ok(format!("Own step keys: Ctrl+Alt+{p} and Ctrl+Alt+{n}."))
    }
}

// ---- Desktop widgets (Q-HARI-WIDGETS) ----

/// A typed key: stars in `Debug`, handed to the port once.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(s: &str) -> Secret {
        Secret(s.to_string())
    }
    /// The words, for the one call that needs them.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(****)")
    }
}

/// Where the person's Finnhub key stands (the value is never shown).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyState {
    Missing,
    Stored,
    /// The person's vault is locked: the key cannot be read or stored now.
    Locked,
}

/// What the Desktop widgets page shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WidgetsState {
    pub widgets: bool,
    pub stock_bar: bool,
    /// Recent headlines of the watch list on the home screen (needs the stock bar).
    pub news: bool,
    /// The morning brief by itself, its time (`07:30`) and whether it is read aloud.
    pub brief: bool,
    pub brief_at: String,
    pub brief_aloud: bool,
    /// One line on the mood of the headlines in the brief, written by the person's chat model (the headlines go to it).
    pub brief_mood: bool,
    /// Quiet hours of the brief read aloud: start and end (`HH:MM`) and the switch (off by default).
    pub quiet_from: String,
    pub quiet_to: String,
    pub quiet_on: bool,
    pub symbols: Vec<String>,
    /// The day of the person's yes to sending the symbols to Finnhub.
    pub consent: Option<String>,
    pub key: KeyState,
    /// The words of the consent card.
    pub card: String,
}

/// The most symbols on the watch list.
pub const MAX_WATCH: usize = 10;

pub trait WidgetsPort: Who {
    fn state(&self) -> WidgetsState;
    fn set_widgets(&mut self, on: bool) -> Result<String, String>;
    /// On is refused until the person has said yes.
    fn set_stock_bar(&mut self, on: bool) -> Result<String, String>;
    /// Headlines of the watch list; on is refused while the stock bar is off.
    fn set_news(&mut self, on: bool) -> Result<String, String>;
    /// The scheduled morning brief; on is refused while the stock bar is off.
    fn set_brief(&mut self, on: bool) -> Result<String, String>;
    /// `HH:MM`, checked.
    fn set_brief_time(&mut self, text: &str) -> Result<String, String>;
    fn set_brief_aloud(&mut self, on: bool) -> Result<String, String>;
    /// The mood line of the brief (off by default; on sends the headlines to the person's chat model).
    fn set_brief_mood(&mut self, on: bool) -> Result<String, String>;
    /// Quiet hours start and end, `HH:MM` each, checked; says the window in words.
    fn set_quiet_times(&mut self, from: &str, to: &str) -> Result<String, String>;
    fn set_quiet_on(&mut self, on: bool) -> Result<String, String>;
    /// Ask for a brief now (works with the schedule off; needs the stock bar's yes and key; one a minute).
    fn brief_now(&mut self) -> Result<String, String>;
    fn set_symbols(&mut self, typed: &[String]) -> Result<String, String>;
    /// Puts one symbol at the end of the list (cleaned; refused when it is not a symbol, is there already, or the list is full).
    fn add_symbol(&mut self, typed: &str) -> Result<String, String>;
    /// Takes one symbol off the list (at least one stays).
    fn remove_symbol(&mut self, typed: &str) -> Result<String, String>;
    /// The person's own yes (this page only).
    fn give_consent(&mut self) -> Result<(), String>;
    /// Takes the yes back; the stock bar goes off with it.
    fn revoke_consent(&mut self) -> Result<(), String>;
    /// Keeps the key in the person's vault (checked first: letters and digits, no spaces).
    fn set_key(&mut self, key: &Secret) -> Result<String, String>;
    fn forget_key(&mut self) -> Result<String, String>;
}

#[derive(Clone, Debug)]
pub struct WidgetsMem {
    pub base: Base,
    /// How many briefs were asked for (a test reads it).
    pub briefs_asked: u32,
    pub st: WidgetsState,
    pub stored: Option<Secret>,
}

#[derive(Clone)]
pub struct MemWidgets(pub Rc<RefCell<WidgetsMem>>);

impl MemWidgets {
    pub fn new() -> MemWidgets {
        MemWidgets(Rc::new(RefCell::new(WidgetsMem {
            base: Base::default(),
            briefs_asked: 0,
            st: WidgetsState { widgets: false, stock_bar: false, news: false, brief: false, brief_at: "07:30".into(), brief_aloud: false, brief_mood: false, quiet_from: "22:00".into(), quiet_to: "07:00".into(), quiet_on: false, symbols: vec!["AAPL".into(), "MSFT".into()], consent: None, key: KeyState::Missing, card: "The stock bar sends the symbols of your watch list, and your own Finnhub key, to finnhub.io.".into() },
            stored: None,
        })))
    }
}

impl Default for MemWidgets {
    fn default() -> Self {
        MemWidgets::new()
    }
}

mem_who!(MemWidgets);

impl WidgetsPort for MemWidgets {
    fn state(&self) -> WidgetsState {
        self.0.borrow().st.clone()
    }
    fn set_widgets(&mut self, on: bool) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.st.widgets = on;
        Ok(if on { "The widget board is on." } else { "The widget board is off." }.into())
    }
    fn set_stock_bar(&mut self, on: bool) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        if on && s.st.consent.is_none() {
            return Err("Say yes on the consent card first.".into());
        }
        s.st.stock_bar = on;
        if !on {
            s.st.news = false;
            s.st.brief = false;
        }
        Ok(if on { "The stock bar is on." } else { "The stock bar is off. Nothing is sent to Finnhub." }.into())
    }
    fn set_news(&mut self, on: bool) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        if on && !s.st.stock_bar {
            return Err("Switch the stock bar on first (it needs your yes and your Finnhub key).".into());
        }
        s.st.news = on;
        Ok(if on { "Stock news is on." } else { "Stock news is off." }.into())
    }
    fn set_brief(&mut self, on: bool) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        if on && !s.st.stock_bar {
            return Err("Switch the stock bar on first (it needs your yes and your Finnhub key).".into());
        }
        s.st.brief = on;
        Ok(if on { "The morning brief is on." } else { "The morning brief is off." }.into())
    }
    fn set_brief_time(&mut self, text: &str) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        let ok = text.trim().split_once(':').and_then(|(h, m)| Some((h.parse::<u32>().ok()?, m.parse::<u32>().ok()?))).is_some_and(|(h, m)| h < 24 && m < 60);
        if !ok {
            return Err(format!("{} is not a time: write it like 07:30", text.trim()));
        }
        let (h, m) = text.trim().split_once(':').unwrap_or(("0", "0"));
        s.st.brief_at = format!("{:02}:{:02}", h.parse::<u32>().unwrap_or(0), m.parse::<u32>().unwrap_or(0));
        Ok(format!("The morning brief is made from {}.", s.st.brief_at))
    }
    fn set_brief_aloud(&mut self, on: bool) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.st.brief_aloud = on;
        Ok(if on { "The brief will be read aloud." } else { "The brief will not be read aloud." }.into())
    }
    fn set_brief_mood(&mut self, on: bool) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.st.brief_mood = on;
        Ok(if on { "The brief will carry a mood line." } else { "The brief will not carry a mood line." }.into())
    }
    fn set_quiet_times(&mut self, from: &str, to: &str) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        let ok = |t: &str| t.trim().split_once(':').and_then(|(h, m)| Some((h.parse::<u32>().ok()?, m.parse::<u32>().ok()?))).is_some_and(|(h, m)| h < 24 && m < 60);
        for t in [from, to] {
            if !ok(t) {
                return Err(format!("{} is not a time: write it like 22:00", t.trim()));
            }
        }
        let f = |t: &str| t.trim().split_once(':').map(|(h, m)| format!("{:02}:{:02}", h.parse::<u32>().unwrap_or(0), m.parse::<u32>().unwrap_or(0))).unwrap_or_default();
        s.st.quiet_from = f(from);
        s.st.quiet_to = f(to);
        Ok(format!("Quiet hours: {} to {}", s.st.quiet_from, s.st.quiet_to))
    }
    fn set_quiet_on(&mut self, on: bool) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.st.quiet_on = on;
        Ok(if on { format!("Quiet hours: {} to {}", s.st.quiet_from, s.st.quiet_to) } else { "Quiet hours: off".into() })
    }
    fn brief_now(&mut self) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        if !s.st.stock_bar || s.st.consent.is_none() {
            return Err("Say yes on the consent card first, then switch the stock bar on.".into());
        }
        if s.st.key != KeyState::Stored {
            return Err("Add your Finnhub key in Settings to see quotes".into());
        }
        s.briefs_asked += 1;
        Ok("Making your brief: it appears in the Brief card and in your inbox in a moment".into())
    }
    fn add_symbol(&mut self, typed: &str) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        let c: String = typed.trim().to_uppercase().chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':')).collect();
        if c.is_empty() || c.len() > 15 {
            return Err(format!("{typed} is not a stock symbol (letters and digits, up to 15)."));
        }
        if s.st.symbols.contains(&c) {
            return Err(format!("{c} is already on the list."));
        }
        if s.st.symbols.len() >= MAX_WATCH {
            return Err(format!("The watch list holds at most {MAX_WATCH} symbols: take one off first."));
        }
        s.st.symbols.push(c.clone());
        Ok(format!("{c} is on the watch list."))
    }
    fn remove_symbol(&mut self, typed: &str) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        let c = typed.trim().to_uppercase();
        if !s.st.symbols.contains(&c) {
            return Err(format!("{c} is not on the list."));
        }
        if s.st.symbols.len() <= 1 {
            return Err("Keep at least one symbol on the list.".into());
        }
        s.st.symbols.retain(|x| *x != c);
        Ok(format!("{c} is off the watch list."))
    }
    fn set_symbols(&mut self, typed: &[String]) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        let mut out: Vec<String> = Vec::new();
        for t in typed {
            let c: String = t.trim().to_uppercase().chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':')).collect();
            if c.is_empty() || c.len() > 15 {
                return Err(format!("{t} is not a stock symbol."));
            }
            if !out.contains(&c) {
                out.push(c);
            }
        }
        if out.is_empty() || out.len() > MAX_WATCH {
            return Err(format!("Give 1 to {MAX_WATCH} symbols."));
        }
        s.st.symbols = out;
        Ok("Watch list kept.".into())
    }
    fn give_consent(&mut self) -> Result<(), String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.st.consent = Some("2026-12-03".into());
        Ok(())
    }
    fn revoke_consent(&mut self) -> Result<(), String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.st.consent = None;
        s.st.stock_bar = false;
        s.st.news = false;
        s.st.brief = false;
        Ok(())
    }
    fn set_key(&mut self, key: &Secret) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        let k = key.expose().trim();
        if k.len() < 8 || k.len() > 128 || !k.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err("A Finnhub key is letters and digits only, with no spaces. Copy the whole key again from finnhub.io.".into());
        }
        s.stored = Some(Secret::new(k));
        s.st.key = KeyState::Stored;
        Ok("Your Finnhub key is kept in your vault.".into())
    }
    fn forget_key(&mut self) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.stored = None;
        s.st.key = KeyState::Missing;
        Ok("Your Finnhub key is removed from your vault.".into())
    }
}
