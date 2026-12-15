//! The real ports of the `look` Settings area (Appearance, Home layout, Desktop views): the person's own Look, layout and views files, with the same
//! calls the old pages made. The panel writes the audit line of what the person did; the adapter writes the ones the panel cannot see (`layout.group`,
//! `view.*` actions the old page named, which the panel names too).

use iyakki_app_settings_look::ports::{self as p, Group, Tile, ViewRow, ViewsSettings, Who};
use iyakki_app_settings_look::Ports;
use iyakki_shared::layout::{app_key, Layout, BUILTIN};
use iyakki_shared::views::{KeySet, UserTemplates, Views, TEMPLATES};
use iyakki_uikit::look::{self, BarItem, Columns, Density, DockPos, IconShape, IconSize, IconStyle, LauncherLayout, Look};
use iyakki_uikit::look_registry;
use iyakki_uikit::wallpaper as wp;

use super::Env;

/// The name of the Look the page keeps the person's own edits in.
const MINE: &str = "My look";

/// The three real ports of the area, for this person.
pub(crate) fn ports(env: &Env) -> Ports {
    Ports { appearance: Box::new(RealAppearance { env: env.clone() }), homelayout: Box::new(RealHomeLayout { env: env.clone() }), views: Box::new(RealViews { env: env.clone() }), widgets: Box::new(RealWidgets::new(env)) }
}

macro_rules! who {
    ($t:ty) => {
        impl Who for $t {
            fn is_admin(&self) -> bool {
                self.env.admin
            }
            fn audit(&mut self, action: &str, detail: &str) {
                self.env.audit(action, detail);
            }
        }
    };
}

// ---- Appearance -----------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealAppearance {
    env: Env,
}

who!(RealAppearance);

fn words<T: Copy>(all: &[T], key: impl Fn(T) -> String) -> Vec<String> {
    all.iter().map(|x| key(*x)).collect()
}

fn columns_steps() -> Vec<Columns> {
    std::iter::once(Columns::Auto).chain(Columns::RANGE.map(Columns::Fixed)).collect()
}

fn columns_text(c: Columns) -> String {
    match c {
        Columns::Auto => "automatic".into(),
        Columns::Fixed(n) => n.to_string(),
    }
}

const SIZES: [IconSize; 3] = [IconSize::S, IconSize::M, IconSize::L];
const BARS: [(&str, BarItem); 5] = [("bar_clock", BarItem::Clock), ("bar_battery", BarItem::Battery), ("bar_network", BarItem::Network), ("bar_volume", BarItem::Volume), ("bar_apps", BarItem::Apps)];

impl RealAppearance {
    fn look(&self) -> Look {
        look_registry::current(&self.env.dir, &self.env.user).look
    }

    /// Change the Look in force with `f`, keep it as the person's own and tell the shell.
    fn edit(&self, f: impl FnOnce(&mut Look)) -> Result<Look, String> {
        let mut l = self.look();
        f(&mut l);
        l.name = MINE.into();
        let a = look_registry::save_custom(&self.env.dir, &self.env.user, &l).map_err(|e| look::problems_text(&e))?;
        look_registry::notify_changed();
        Ok(a.look)
    }

    fn looks(&self) -> Vec<(String, String)> {
        look_registry::available(&self.env.dir, &self.env.user).into_iter().filter_map(|e| e.result.ok().map(|a| (e.key, a.look.name))).collect()
    }

    fn pinned_ids(&self) -> Vec<String> {
        look_registry::load_dock(&self.env.dir, &self.env.user).or_else(|| Some(self.look().dock.items).filter(|v| !v.is_empty())).unwrap_or_else(|| ["chat", "browser", "ide", "edit", "cli", "system"].iter().map(|s| s.to_string()).collect())
    }

    fn keep_dock(&self, v: &[String]) {
        look_registry::save_dock(&self.env.dir, &self.env.user, v);
        look_registry::notify_changed();
    }
}

impl p::AppearancePort for RealAppearance {
    fn choice(&self, key: &str) -> (Vec<String>, usize) {
        use iyakki_uikit::{fonts, typeset};
        let l = self.look();
        let at = |n: Option<usize>| n.unwrap_or(0);
        match key {
            "look" => {
                let list = self.looks();
                let cur = look_registry::load_choice(&self.env.dir, &self.env.user).unwrap_or_else(|| "default".into());
                let i = at(list.iter().position(|(k, _)| *k == cur));
                (list.into_iter().map(|(_, n)| n).collect(), i)
            }
            "font" => (words(&fonts::UI_ALL, |f| f.key().to_string()), at(fonts::UI_ALL.iter().position(|f| *f == fonts::current_ui()))),
            "codefont" => (words(&fonts::CODE_ALL, |f| f.key().to_string()), at(fonts::CODE_ALL.iter().position(|f| *f == fonts::current_code()))),
            "line" => (words(&typeset::LINE_ALL, |x| x.key().to_string()), at(typeset::LINE_ALL.iter().position(|x| *x == typeset::current().line))),
            "tracking" => (words(&typeset::TRACKING_ALL, |x| x.key().to_string()), at(typeset::TRACKING_ALL.iter().position(|x| *x == typeset::current().tracking))),
            "iconstyle" => (words(IconStyle::ALL, |x| x.key().to_string()), at(IconStyle::ALL.iter().position(|x| *x == l.icons.style))),
            "iconshape" => (words(IconShape::ALL, |x| x.key().to_string()), at(IconShape::ALL.iter().position(|x| *x == l.icons.shape))),
            "iconsize" => {
                let cur = match l.icons.size {
                    IconSize::Px(_) => IconSize::M,
                    o => o,
                };
                (words(&SIZES, |x| x.text()), at(SIZES.iter().position(|x| *x == cur)))
            }
            "launcher" => (words(LauncherLayout::ALL, |x| x.key().to_string()), at(LauncherLayout::ALL.iter().position(|x| *x == l.launcher.layout))),
            "columns" => {
                let steps = columns_steps();
                (steps.iter().map(|c| columns_text(*c)).collect(), at(steps.iter().position(|c| *c == l.launcher.columns)))
            }
            "spacing" => (words(Density::ALL, |x| x.key().to_string()), at(Density::ALL.iter().position(|x| *x == l.launcher.density))),
            "dock" => (words(DockPos::ALL, |x| x.key().to_string()), at(DockPos::ALL.iter().position(|x| *x == l.dock.position))),
            _ => (Vec::new(), 0),
        }
    }

    fn set_choice(&mut self, key: &str, index: usize) -> Result<String, String> {
        use iyakki_uikit::{fonts, typeset};
        let (list, _) = p::AppearancePort::choice(self, key);
        let Some(word) = list.get(index).cloned() else { return Err("There is no such choice.".into()) };
        let (dir, user) = (self.env.dir.as_path(), self.env.user.as_str());
        match key {
            "look" => {
                let k = self.looks().get(index).map(|(k, _)| k.clone()).ok_or("There is no such Look.")?;
                let a = look_registry::choose(dir, user, &k).map_err(|e| look::problems_text(&e))?;
                // a wallpaper the person chose stays; the Look's own shows only while they have none (never saved as theirs)
                wp::apply_look_choice(dir, user, a.look.wallpaper);
                look_registry::notify_changed();
                Ok(format!("Look: {word}."))
            }
            "font" | "codefont" => {
                let (mut ui, mut code) = (fonts::current_ui(), fonts::current_code());
                if key == "font" {
                    ui = fonts::UI_ALL[index.min(fonts::UI_ALL.len() - 1)];
                } else {
                    code = fonts::CODE_ALL[index.min(fonts::CODE_ALL.len() - 1)];
                }
                fonts::save_choice(dir, user, ui, code);
                fonts::set_ui(ui);
                fonts::set_code(code);
                Ok(format!("Fonts: {}.", fonts::describe()))
            }
            "line" | "tracking" => {
                let mut pr = typeset::current();
                if key == "line" {
                    pr.line = typeset::LINE_ALL[index.min(typeset::LINE_ALL.len() - 1)];
                } else {
                    pr.tracking = typeset::TRACKING_ALL[index.min(typeset::TRACKING_ALL.len() - 1)];
                }
                typeset::save(dir, user, pr);
                typeset::set_current(pr);
                Ok(format!("Type: {}.", typeset::describe(pr)))
            }
            "iconstyle" => self.edit(|l| l.icons.style = IconStyle::ALL[index]).map(|_| format!("Icon style: {word}.")),
            "iconshape" => self.edit(|l| l.icons.shape = IconShape::ALL[index]).map(|_| format!("Icon shape: {word}.")),
            "iconsize" => self.edit(|l| l.icons.size = SIZES[index]).map(|_| format!("Icon size: {word}.")),
            "launcher" => self.edit(|l| l.launcher.layout = LauncherLayout::ALL[index]).map(|_| format!("Launcher layout: {word}.")),
            "columns" => {
                let c = columns_steps()[index];
                self.edit(|l| l.launcher.columns = c).map(|_| format!("Columns: {word}."))
            }
            "spacing" => self.edit(|l| l.launcher.density = Density::ALL[index]).map(|_| format!("Spacing: {word}.")),
            "dock" => self.edit(|l| l.dock.position = DockPos::ALL[index]).map(|_| format!("Dock: {word}.")),
            _ => Err("There is no such choice.".into()),
        }
    }

    fn sdk_apps(&self) -> Vec<(String, String, String)> {
        let mut rows = iyakki_shared::sdkapps::rows();
        rows.push(iyakki_shared::sdkapps::ide_board_row());
        rows
    }

    fn sdk_master(&self) -> (String, String, String) {
        let (k, l, h) = iyakki_shared::sdkapps::MASTER;
        (k.into(), l.into(), h.into())
    }

    fn flag(&self, key: &str) -> bool {
        use iyakki_uikit::typeset;
        let l = self.look();
        if key == iyakki_shared::sdkapps::MASTER.0 {
            return self.env.appearance.sdk_all_chosen();
        }
        if let Some(app) = key.strip_prefix("sdk_") {
            return self.env.appearance.sdk_app_chosen(app);
        }
        if let Some((_, item)) = BARS.iter().find(|(k, _)| *k == key) {
            return l.topbar.items.contains(item);
        }
        match key {
            "tabular" => typeset::current().tabular,
            "labels" => l.icons.labels,
            "running" => l.dock.running,
            _ => false,
        }
    }

    fn set_flag(&mut self, key: &str, on: bool) -> Result<String, String> {
        use iyakki_uikit::typeset;
        if key == iyakki_shared::sdkapps::MASTER.0 {
            let said = self.env.appearance.sdk_all_set(on)?;
            return Ok(format!("{said} It applies the next time the app is opened."));
        }
        if let Some(app) = key.strip_prefix("sdk_") {
            let said = self.env.appearance.sdk_app_set(app, on)?;
            return Ok(format!("{said} It applies the next time the app is opened."));
        }
        if let Some((_, item)) = BARS.iter().find(|(k, _)| *k == key).copied() {
            return self
                .edit(|l| {
                    let has = l.topbar.items.contains(&item);
                    if on && !has {
                        // back where the default order has it
                        let order = Look::default().topbar.items;
                        let at = order.iter().position(|i| *i == item).unwrap_or(0);
                        let pos = l.topbar.items.iter().position(|i| order.iter().position(|o| o == i).unwrap_or(usize::MAX) > at).unwrap_or(l.topbar.items.len());
                        l.topbar.items.insert(pos, item);
                    } else if !on {
                        l.topbar.items.retain(|i| *i != item);
                    }
                })
                .map(|l| format!("{} in the top bar: {}.", item.key(), if l.topbar.items.contains(&item) { "shown" } else { "hidden" }));
        }
        match key {
            "tabular" => {
                let mut pr = typeset::current();
                pr.tabular = on;
                typeset::save(&self.env.dir, &self.env.user, pr);
                typeset::set_current(pr);
                Ok(format!("Type: {}.", typeset::describe(pr)))
            }
            "labels" => self.edit(|l| l.icons.labels = on).map(|l| format!("Icon names {}.", if l.icons.labels { "shown" } else { "hidden" })),
            "running" => self.edit(|l| l.dock.running = on).map(|l| format!("A dot under running apps: {}.", if l.dock.running { "on" } else { "off" })),
            _ => Err("There is no such switch.".into()),
        }
    }

    /// None: choosing a Look already put its wallpaper on the screen where the person has none of their own (`wallpaper::apply_look_choice`), and
    /// the page must not save it as the person's choice.
    fn look_wallpaper(&self) -> Option<String> {
        None
    }

    fn keep_wallpaper(&mut self, key: &str) -> Result<(), String> {
        let Some(id) = wp::ALL.iter().copied().find(|w| w.key() == key) else { return Err("That wallpaper is not known.".into()) };
        wp::save(&self.env.dir, &self.env.user, id);
        wp::set_current(id);
        self.edit(|l| l.wallpaper = id).map(|_| ())
    }

    fn pinned(&self) -> Vec<String> {
        self.pinned_ids()
    }

    fn pin_next(&mut self) -> Result<String, String> {
        let pinned = self.pinned_ids();
        match self.env.appearance.pinnable().into_iter().find(|(id, _)| !pinned.contains(id)) {
            Some((id, label)) if pinned.len() < 10 => {
                let mut v = pinned;
                v.push(id);
                self.keep_dock(&v);
                Ok(format!("{label} is in the dock."))
            }
            _ => Err("The dock is full (10 apps) or every app you may use is already in it.".into()),
        }
    }

    fn unpin_last(&mut self) -> Result<String, String> {
        let mut v = self.pinned_ids();
        if v.pop().is_none() {
            return Err("The dock is empty.".into());
        }
        self.keep_dock(&v);
        Ok("The last app is out of the dock.".into())
    }

    fn reset_dock(&mut self) -> Result<String, String> {
        look_registry::save_dock(&self.env.dir, &self.env.user, &[]);
        look_registry::clear_dock(&self.env.dir, &self.env.user);
        look_registry::notify_changed();
        Ok("Dock: the usual apps again.".into())
    }

    /// F-SDK-3900: the person's skin file, read by the SDK's rules (the same check the shell runs at start).
    fn skin_file(&self) -> (String, bool) {
        use iyakki_ui_sdk::skinfile::{self, DirSkinStore, SkinStore};
        match DirSkinStore::new(&self.env.dir).read(&self.env.user) {
            None => ("no skin file (the Look you chose draws alone)".into(), false),
            Some(t) => match skinfile::check_text(&t) {
                Ok(_) => (format!("a skin file of {} bytes is kept and in use (High contrast overrules it)", t.len()), true),
                Err(w) => (format!("a skin file is kept but cannot be used: {w}"), true),
            },
        }
    }

    fn remove_skin_file(&mut self) -> Result<String, String> {
        use iyakki_ui_sdk::skinfile::{self, Approval, DirSkinStore, SkinSet};
        match skinfile::remove(&mut DirSkinStore::new(&self.env.dir), &self.env.user, Approval::Yes) {
            SkinSet::Kept => {
                look_registry::notify_changed();
                Ok("The skin file is taken away; the Look you chose draws alone.".into())
            }
            SkinSet::Refused(w) => Err(w),
            _ => Err("The skin file was left alone.".into()),
        }
    }
}

// ---- Home layout ----------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealHomeLayout {
    env: Env,
}

who!(RealHomeLayout);

impl RealHomeLayout {
    fn layout(&self) -> Layout {
        Layout::load(&self.env.dir, &self.env.user)
    }

    fn keep(&self, l: &Layout) {
        l.save(&self.env.dir, &self.env.user);
    }

    fn default_group_of(&self, l: &Layout, key: &str) -> String {
        if let Some((_, _, own)) = crate::apps::layout_tiles(self.env.layout.can_manage_users(), &iyakki_cloudmode::CloudMode::desktop()).into_iter().find(|t| t.0 == key) {
            return own.to_string();
        }
        self.env.layout.store_tiles().into_iter().find(|e| app_key(&e.name) == key).map(|e| l.app_default(&e.name, &e.group).0).unwrap_or_else(|| "work".into())
    }
}

impl p::HomeLayoutPort for RealHomeLayout {
    fn groups(&self) -> Vec<Group> {
        let l = self.layout();
        let mut v: Vec<Group> = BUILTIN.iter().map(|(id, name)| Group { id: id.to_string(), name: name.to_string(), moved: l.count_in(id), builtin: true }).collect();
        v.extend(l.groups.iter().map(|g| Group { id: g.id.clone(), name: g.label.clone(), moved: l.count_in(&g.id), builtin: false }));
        v
    }
    fn tiles(&self) -> Vec<Tile> {
        let l = self.layout();
        let mut v = Vec::new();
        for (key, label, own) in crate::apps::layout_tiles(self.env.layout.can_manage_users(), &iyakki_cloudmode::CloudMode::desktop()) {
            let now = l.group_of(&key, own);
            v.push(Tile { moved: l.placed.contains_key(&key), group: l.label_of(&now).unwrap_or_default(), title: label.to_string(), key });
        }
        for e in self.env.layout.store_tiles() {
            let key = app_key(&e.name);
            let own = l.app_default(&e.name, &e.group).0;
            let now = l.group_of(&key, &own);
            v.push(Tile { moved: l.placed.contains_key(&key), group: l.label_of(&now).unwrap_or_default(), title: e.title.clone(), key });
        }
        v
    }
    fn create_group(&mut self, name: &str) -> Result<String, String> {
        let mut l = self.layout();
        l.create_group(name)?;
        self.keep(&l);
        Ok(format!("Made the group {}.", name.trim()))
    }
    fn rename_group(&mut self, id: &str, name: &str) -> Result<String, String> {
        let mut l = self.layout();
        l.rename_group(id, name)?;
        self.keep(&l);
        Ok(format!("Renamed to {}.", name.trim()))
    }
    fn delete_group(&mut self, id: &str) -> Result<usize, String> {
        let mut l = self.layout();
        let n = l.delete_group(id)?;
        self.keep(&l);
        Ok(n)
    }
    fn shift_group(&mut self, id: &str, earlier: bool) -> bool {
        let mut l = self.layout();
        let moved = l.shift_group(id, earlier);
        if moved {
            self.keep(&l);
        }
        moved
    }
    fn move_tile(&mut self, key: &str, group_name: &str) -> Result<(), String> {
        let mut l = self.layout();
        let Some(gid) = l.find(group_name) else { return Err("That group is not known.".into()) };
        let own = self.default_group_of(&l, key);
        l.place(key, &gid, &own)?;
        self.keep(&l);
        Ok(())
    }
    fn reset_tile(&mut self, key: &str) {
        let mut l = self.layout();
        l.reset_tile(key);
        self.keep(&l);
    }
    fn reset_all(&mut self) {
        let mut l = self.layout();
        l.reset();
        self.keep(&l);
    }
    fn has_default(&self) -> bool {
        Layout::has_default(&self.env.dir)
    }
    fn set_default(&mut self) -> Result<(), String> {
        self.env.need_admin()?;
        if self.layout().save_default(&self.env.dir) {
            Ok(())
        } else {
            Err("The default layout could not be saved.".into())
        }
    }
    fn clear_default(&mut self) {
        if self.env.admin {
            Layout::clear_default(&self.env.dir);
        }
    }
}

// ---- Desktop views --------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealViews {
    env: Env,
}

who!(RealViews);

fn apps_text(tiles: &[String]) -> String {
    tiles.iter().map(|a| a.to_uppercase()).collect::<Vec<_>>().join(", ")
}

fn typed(name: &str) -> String {
    match name {
        "BracketLeft" => "[".into(),
        "BracketRight" => "]".into(),
        "Comma" => ",".into(),
        "Period" => ".".into(),
        n => n.trim_start_matches("Key").to_string(),
    }
}

impl RealViews {
    fn load(&self) -> Views {
        Views::load(&self.env.dir, &self.env.user)
    }

    fn keep(&self, v: &Views) {
        v.save(&self.env.dir, &self.env.user);
    }
}

impl p::ViewsPort for RealViews {
    fn views(&self) -> Vec<ViewRow> {
        self.load().views.iter().map(|w| ViewRow { id: w.id, name: w.name.clone(), locked: w.locked, tiles: w.tiles.len() }).collect()
    }
    fn settings(&self) -> ViewsSettings {
        let v = self.load();
        ViewsSettings {
            key_set: match v.key_set {
                KeySet::Browser => 0,
                KeySet::Mac => 1,
                _ => 2,
            },
            reset_on_lock: v.reset_on_lock,
            remember_layout: v.remember_layout,
            one_window: !v.single_apps.is_empty(),
            own_keys: v.custom_keys.as_ref().map(|c| (typed(&c.prev), typed(&c.next))),
        }
    }
    fn templates(&self) -> Vec<String> {
        let mut items: Vec<String> = TEMPLATES.iter().map(|t| format!("{} ({})", t.name, apps_text(&t.tiles.iter().map(|a| a.to_string()).collect::<Vec<_>>()))).collect();
        items.extend(UserTemplates::load(&self.env.dir, &self.env.user).list.iter().map(|t| format!("{} ({}) - yours", t.name, apps_text(&t.tiles))));
        items.extend(iyakki_shared::bundle_members::bundled_view_templates(&self.env.dir, &self.env.user).iter().map(|t| format!("{} ({}) - from a bundle", t.name, apps_text(&t.tiles))));
        items
    }
    fn add(&mut self, name: &str) -> Result<String, String> {
        let mut v = self.load();
        v.add(name, None)?;
        self.keep(&v);
        Ok(format!("Made the view {}.", name.trim()))
    }
    fn add_from_template(&mut self, index: usize) -> Result<String, String> {
        let mut v = self.load();
        let own = UserTemplates::load(&self.env.dir, &self.env.user).list;
        let bundled = iyakki_shared::bundle_members::bundled_view_templates(&self.env.dir, &self.env.user);
        let made = if let Some(t) = TEMPLATES.get(index) {
            v.add_from_template(t.id)
        } else if let Some(t) = own.get(index - TEMPLATES.len()) {
            v.add_from_user_template(t)
        } else if let Some(t) = bundled.get(index - TEMPLATES.len() - own.len().min(index - TEMPLATES.len())) {
            v.add_from_user_template(t)
        } else {
            return Err("There is no such template.".into());
        };
        let (_, name) = made?;
        self.keep(&v);
        Ok(format!("Made the view {name}. Its apps open the first time you switch to it."))
    }
    fn rename(&mut self, id: u32, name: &str) -> Result<String, String> {
        let mut v = self.load();
        v.rename(id, name)?;
        self.keep(&v);
        Ok(format!("Renamed to {}.", name.trim()))
    }
    fn delete(&mut self, id: u32) -> Result<(), String> {
        let mut v = self.load();
        v.delete(id)?;
        self.keep(&v);
        Ok(())
    }
    fn shift(&mut self, id: u32, earlier: bool) -> bool {
        let mut v = self.load();
        let moved = v.shift(id, earlier);
        if moved {
            self.keep(&v);
        }
        moved
    }
    fn set_locked(&mut self, id: u32, locked: bool) {
        let mut v = self.load();
        v.set_locked(id, locked);
        self.keep(&v);
    }
    fn set_key_set(&mut self, index: usize) {
        let mut v = self.load();
        // the old page stepped through the sets with `next`; walk to the wanted one
        for _ in 0..3 {
            let now = match v.key_set {
                KeySet::Browser => 0,
                KeySet::Mac => 1,
                _ => 2,
            };
            if now == index {
                break;
            }
            v.key_set = v.key_set.next();
        }
        self.keep(&v);
    }
    fn set_reset_on_lock(&mut self, on: bool) {
        let mut v = self.load();
        v.reset_on_lock = on;
        self.keep(&v);
    }
    fn set_remember_layout(&mut self, on: bool) {
        let mut v = self.load();
        v.set_remember_layout(on);
        self.keep(&v);
    }
    fn set_one_window(&mut self, on: bool) {
        let mut v = self.load();
        let _ = v.set_single(&if on { vec!["*".to_string()] } else { Vec::new() });
        self.keep(&v);
    }
    fn set_own_keys(&mut self, previous: &str, next: &str) -> Result<String, String> {
        let keys = iyakki_shared::views::CustomKeys::from_typed(previous, next)?;
        let mut v = self.load();
        let msg = match &keys {
            Some(c) => format!("Own step keys: {}.", c.label()),
            None => "Own step keys are off.".to_string(),
        };
        v.custom_keys = keys;
        self.keep(&v);
        Ok(msg)
    }
}


// ---- Desktop widgets (Q-HARI-WIDGETS) -------------------------------------------------------------------------------------------------

/// The real port of the Desktop widgets page: the person's switches, watch list and yes in `desktop-widgets.json` (`iyakki_shared::quotes`), and
/// the person's own Finnhub key in THEIR vault (`finnhub-key`). The key is never read back here: only whether one is stored.
pub(crate) struct RealWidgets {
    env: Env,
}

who!(RealWidgets);

impl RealWidgets {
    pub(crate) fn new(env: &Env) -> RealWidgets {
        RealWidgets { env: env.clone() }
    }
}

impl p::WidgetsPort for RealWidgets {
    fn state(&self) -> p::WidgetsState {
        use iyakki_shared::quotes as q;
        let s = q::person(&self.env.dir, &self.env.user);
        let key = if !self.env.vault.user_vault_unlocked(&self.env.user) {
            p::KeyState::Locked
        } else if self.env.vault.user_names(&self.env.user).map(|n| n.iter().any(|x| x == q::KEY_NAME)).unwrap_or(false) {
            p::KeyState::Stored
        } else {
            p::KeyState::Missing
        };
        let qz = iyakki_shared::quotes_quiet::Setting::load(&self.env.dir, &self.env.user);
        p::WidgetsState { widgets: s.widgets, stock_bar: s.stock_bar, news: s.news, brief: s.brief, brief_at: iyakki_shared::quotes_brief::time_text(s.brief_at), brief_aloud: s.brief_aloud, brief_mood: iyakki_shared::quotes_mood::Setting::load(&self.env.dir, &self.env.user).on, quiet_from: iyakki_shared::quotes_brief::time_text(qz.from), quiet_to: iyakki_shared::quotes_brief::time_text(qz.to), quiet_on: qz.on, symbols: s.symbols, consent: s.consent, key, card: q::consent_card() }
    }
    fn set_widgets(&mut self, on: bool) -> Result<String, String> {
        iyakki_shared::quotes::set_widgets(&self.env.dir, &self.env.user, on)?;
        Ok(if on { "The widget board is on." } else { "The widget board is off." }.into())
    }
    fn set_stock_bar(&mut self, on: bool) -> Result<String, String> {
        iyakki_shared::quotes::set_stock_bar(&self.env.dir, &self.env.user, on).map_err(|e| if e == iyakki_shared::quotes::NEEDS_CONSENT { "Say yes on the consent card first.".to_string() } else { e })?;
        Ok(if on { "The stock bar is on." } else { "The stock bar is off. Nothing is sent to Finnhub." }.into())
    }
    fn set_news(&mut self, on: bool) -> Result<String, String> {
        iyakki_shared::quotes::set_news(&self.env.dir, &self.env.user, on).map_err(|e| if e == iyakki_shared::quotes::NEWS_NEEDS_BAR { "Switch the stock bar on first (it needs your yes and your Finnhub key).".to_string() } else { e })?;
        Ok(if on { "Stock news is on." } else { "Stock news is off." }.into())
    }
    fn set_brief(&mut self, on: bool) -> Result<String, String> {
        use iyakki_shared::quotes_brief as qb;
        qb::set_brief(&self.env.dir, &self.env.user, on).map_err(|e| if e == qb::BRIEF_NEEDS_BAR { "Switch the stock bar on first (it needs your yes and your Finnhub key).".to_string() } else { e })?;
        Ok(if on { "The morning brief is on." } else { "The morning brief is off." }.into())
    }
    fn set_brief_time(&mut self, text: &str) -> Result<String, String> {
        let p = iyakki_shared::quotes_brief::set_brief_time(&self.env.dir, &self.env.user, text)?;
        Ok(format!("The morning brief is made from {}.", iyakki_shared::quotes_brief::time_text(p.brief_at)))
    }
    fn set_brief_aloud(&mut self, on: bool) -> Result<String, String> {
        iyakki_shared::quotes_brief::set_brief_aloud(&self.env.dir, &self.env.user, on)?;
        Ok(if on { "The brief will be read aloud." } else { "The brief will not be read aloud." }.into())
    }
    fn set_brief_mood(&mut self, on: bool) -> Result<String, String> {
        iyakki_shared::quotes_mood::Setting { on }.save(&self.env.dir, &self.env.user)?;
        Ok(if on { "The brief will carry a mood line." } else { "The brief will not carry a mood line." }.into())
    }
    fn set_quiet_times(&mut self, from: &str, to: &str) -> Result<String, String> {
        let s = iyakki_shared::quotes_quiet::set(&self.env.dir, &self.env.user, Some(from), Some(to), None)?;
        Ok(format!("Quiet hours: {} to {}", iyakki_shared::quotes_brief::time_text(s.from), iyakki_shared::quotes_brief::time_text(s.to)))
    }
    fn set_quiet_on(&mut self, on: bool) -> Result<String, String> {
        let s = iyakki_shared::quotes_quiet::set(&self.env.dir, &self.env.user, None, None, Some(on))?;
        Ok(if on { format!("Quiet hours: {} to {}", iyakki_shared::quotes_brief::time_text(s.from), iyakki_shared::quotes_brief::time_text(s.to)) } else { s.words() })
    }
    fn brief_now(&mut self) -> Result<String, String> {
        self.env.svc.stock_brief_now(&self.env.user)
    }
    fn add_symbol(&mut self, typed: &str) -> Result<String, String> {
        iyakki_shared::quotes::add_symbol(&self.env.dir, &self.env.user, typed)
    }
    fn remove_symbol(&mut self, typed: &str) -> Result<String, String> {
        use iyakki_shared::quotes as q;
        let c = typed.trim().to_uppercase();
        let mut list = q::person(&self.env.dir, &self.env.user).symbols;
        if !list.contains(&c) {
            return Err(format!("{c} is not on the list."));
        }
        if list.len() <= 1 {
            return Err("Keep at least one symbol on the list.".into());
        }
        list.retain(|x| *x != c);
        q::set_symbols(&self.env.dir, &self.env.user, &list)?;
        Ok(format!("{c} is off the watch list."))
    }
    fn set_symbols(&mut self, typed: &[String]) -> Result<String, String> {
        iyakki_shared::quotes::set_symbols(&self.env.dir, &self.env.user, typed)?;
        Ok("Watch list kept.".into())
    }
    fn give_consent(&mut self) -> Result<(), String> {
        iyakki_shared::quotes::grant(&self.env.dir, &self.env.user, &iyakki_clock::today())
    }
    fn revoke_consent(&mut self) -> Result<(), String> {
        iyakki_shared::quotes::revoke(&self.env.dir, &self.env.user)
    }
    fn set_key(&mut self, key: &p::Secret) -> Result<String, String> {
        let k = key.expose().trim();
        if k.len() < 8 || k.len() > 128 || !k.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err("A Finnhub key is letters and digits only, with no spaces. Copy the whole key again from finnhub.io.".into());
        }
        if !self.env.vault.user_vault_unlocked(&self.env.user) {
            return Err("Your vault is locked: sign in with your password to unlock it, then add the key.".into());
        }
        self.env.vault.user_set(&self.env.user, iyakki_shared::quotes::KEY_NAME, k).map_err(|e| e.to_string())?;
        Ok("Your Finnhub key is kept in your vault.".into())
    }
    fn forget_key(&mut self) -> Result<String, String> {
        self.env.vault.user_delete(&self.env.user, iyakki_shared::quotes::KEY_NAME).map_err(|e| e.to_string())?;
        Ok("Your Finnhub key is removed from your vault.".into())
    }
}
