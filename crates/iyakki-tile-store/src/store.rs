//! STORE: find, install, update and remove the things that extend IYAKKI (skills, tools, MCP servers, command-line
//! tools, themes), with a trust badge on everything and a plain-words review before anything is installed. This file only
//! draws and handles keys; the catalogs, the trust model, the licences and the installing are the store engine (the agent behind `StoreEngine`)
//! (docs/STORE.md). Nothing here touches the network on the UI thread: a look at the network and the download of a
//! package run on a background thread and report back through a slot the drawing polls.

use iyakki_uikit::safeclamp::SafeClamp;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use iyakki_store_model::store_catalog::{Fetch, Loaded, Origin};
use iyakki_store_model::store_catalog::{SourceKind};
use iyakki_store_model::store_install::Review;
use iyakki_store_model::store_install::{Actor, Confirm};
use iyakki_store_model::store_installed::{self as inst, Entry as IEntry, Sort, Status, Type as IType};
use iyakki_store_model::store_lifecycle::{Ctx, Life, Report, UpdatePlan};
use iyakki_store_model::store_organize::Org;
use iyakki_store_model::store_trust::Level;
use iyakki_store_model::store_core::{Filter, Item, PriceFilter, Refresh, State};


use iyakki_chatview::chatpic::PicCache;
use crate::port::StorePort;
use crate::store_drivers::{self as drv, Out as DOut};
use iyakki_uikit::widgets::{render_confirm, Form, FormEvent};
use crate::Flow;
use iyakki_uikit::blink::blink;
use iyakki_uikit::scrolllog::ScrollLog;
use iyakki_uikit::fx;
use iyakki_uikit::gfx::{rgb, Face, Gfx, Icon};
use iyakki_uikit::ui::{clipboard, Event, Key, TextField, DIM, ERR, MUTED, OK, R, TEXT};

#[path = "store_manage.rs"]
pub mod manage;
#[path = "store_rating.rs"]
pub mod rating;
#[path = "store_setup.rs"]
pub mod setup;
use manage::{Drag, EditState, MenuState, Press, RemoveUi, TagsState, View, Zone};

pub const ACCENT: [u8; 4] = rgb(214, 236, 80);
pub const AMBER: [u8; 4] = fx::AMBER;
pub const SEARCH_ID: usize = 1;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    Discover,
    Installed,
    Publishers,
    Settings,
    /// Setup: the system's building blocks as tiles with a popup each (the old Quick install page of the IYAKKI menu), `store_setup.rs`.
    Setup,
}

pub const SECTIONS: [(Section, &str); 5] = [(Section::Discover, "Discover"), (Section::Installed, "Installed"), (Section::Publishers, "Publishers"), (Section::Settings, "Settings"), (Section::Setup, "Setup")];

pub enum Row {
    Head(String),
    /// A heading of a grouped list (the person's groups, or Category, Kind, Source).
    Group(manage::Head),
    Item(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Purpose {
    Install,
    Update,
}

pub enum FormKind {
    SourceFolder,
    TrustKey,
    FromFile,
    License,
    /// Install the driver pack with this id from a folder or USB stick.
    DriverFolder(String),
    /// Extract the camera firmware (this id) from the Apple driver file the person names.
    DriverFile(String),
    /// Look at a private store's key before pinning it (the address form).
    PrivateStore,
    /// A restricted firmware pack of Setup (fwpack.rs): the vendor's licence, "I accept", and a folder or stick for the offline route.
    FwPack(iyakki_tile_api::store_qi::Item),
    /// The hardware-firmware item (fwextra.rs): action, the way to get the files, a folder, NVIDIA on its own, the licences.
    FwHardware,
}

pub enum Ask {
    /// Update a command-line tool (no package to review).
    UpdateCli(Box<UpdatePlan>),
    UpdateAll(Vec<(String, String, bool)>),
    Rollback { key: String, title: String, from: String, to: String },
    RemovePlan(Box<RemoveUi>),
    DeleteGroup(String, String),
    DeleteTag(String, usize),
    Remove { kind: String, name: String, scope: iyakki_store_model::skills::Scope, title: String },
    RemoveSource(String),
    RemoveInstalled(Box<IEntry>),
    /// Pin this private store's key: the person compares the fingerprint first.
    PinStore(Box<iyakki_store_model::store_core::Probe>, String),
    /// Restart the machine so a driver picks up the firmware just installed (Setup's "Reboot to finish").
    Reboot,
}

pub enum Mode {
    Browse,
    Detail,
    Review(Box<ReviewView>),
    Form(Form, FormKind),
    Confirm(Ask),
    Edit(Box<EditState>),
    Menu(Box<MenuState>),
    Tags(Box<TagsState>),
    Report(Box<Report>),
}

pub struct ReviewView {
    pub review: Review,
    pub scroll: usize,
    pub purpose: Purpose,
    /// An update planned by the lifecycle layer: applied with its check and automatic rollback.
    pub plan: Option<UpdatePlan>,
}

pub enum Done {
    Refreshed(Refresh),
    Reviewed(Box<Review>, Purpose),
    Probed(Box<iyakki_store_model::store_core::Probe>, String),
    Failed(String),
    /// An update was downloaded and reviewed: show what it would change.
    Planned(Box<UpdatePlan>),
    /// An update, rollback or removal finished.
    Applied(Result<String, String>),
    AllDone(Report),
}

pub struct Job {
    pub label: String,
    pub slot: Arc<Mutex<Option<Done>>>,
    /// What a long job is doing now (shown beside its label).
    pub progress: Option<Arc<Mutex<String>>>,
}

pub struct StoreTile {
    pub section: Section,
    pub mode: Mode,
    pub store: Arc<dyn crate::engine::StoreEngine>,
    pub loaded: Vec<Loaded>,
    pub items: Vec<Item>,
    /// Every app of every catalog (`items` holds only the chosen store's apps when one is chosen).
    pub all_items: Vec<Item>,
    /// The store shown in Discover: a catalog's source id, or empty for all of them. Remembered per user.
    pub store_pick: String,
    pub filter: Filter,
    pub query: TextField,
    pub searching: bool,
    pub sel: [usize; 5],
    pub first: [usize; 5],
    pub detail: Option<(String, String)>,
    pub text: ScrollLog,
    pub text_for: Option<(String, String, String)>,
    pub status: Option<(String, bool)>,
    pub job: Option<Job>,
    pub spin: u32,
    pub pics: PicCache,
    pub tip: Option<(f32, f32, String)>,
    pub shared: bool,
    pub request: Option<(String, String)>,
    /// How the network is reached; tests replace it.
    pub fetch: Arc<dyn Fetch>,
    pub redraw: bool,
    /// What is installed (read from the real stores), the chip, the search, the order and the open page.
    pub inst: Vec<IEntry>,
    pub ifilter: Option<IType>,
    pub iquery: TextField,
    pub isearching: bool,
    pub isort: Sort,
    pub idetail: Option<String>,
    /// Whether Discover and Publishers are shown (off until switched on or a catalog is added).
    pub catalog: bool,
    /// The Drivers chip: drivers for this machine (docs/MAC-HARDWARE.md). `drivers_for` replaces what is read (tests).
    pub drivers: drv::Pane,
    pub drivers_for: Option<Arc<dyn crate::facts::DriversInstall>>,
    /// The same machine as the core reads it (`cx.os.drivers()`); tests replace it together with `drivers_for`.
    pub drivers_read_for: Option<Arc<dyn crate::drivers::DriversView>>,
    /// The lifecycle of everything installed (update state, pins, kept versions) and what the last look at the network found.
    pub lives: Vec<Life>,
    pub ctx: Ctx,
    /// The Updates chip: only what has an update.
    pub iupdates: bool,
    /// The kept check's system line ("IYAKKI 1107h is out ..."), empty when no system update waits; read when the lists reload.
    pub sys_update: String,
    /// The person's own arrangement (tags, groups, titles) and how the list is grouped.
    pub org: Org,
    /// The person's own ratings and comments (private, local; see store_rating.rs).
    pub rate: iyakki_store_model::store_ratings::Ratings,
    pub org_rev: u32,
    pub iview: View,
    pub itags: Vec<String>,
    /// The cursor is on a heading (My groups): its group id, None for Ungrouped.
    pub on_head: Option<Option<String>>,
    pub collapsed_ungrouped: bool,
    pub collapsed_heads: HashSet<String>,
    pub pointer: Option<(i32, i32)>,
    pub drag: Option<Drag>,
    pub zones: Vec<Zone>,
    pub host_save: Option<(String, Vec<u8>)>,
    /// The Setup tab (cards for what the system can install).
    pub setup: setup::Setup,
}

/// The dialog that shows a private store's key fingerprint: the person compares it with the one the store's administrator gave.
pub fn render_pin_confirm(g: &mut Gfx, area: R, s: f32, p: &iyakki_store_model::store_core::Probe, name: &str) {
    let pn = iyakki_uikit::fx::modal(g, area, s, 640.0 * s, 310.0 * s, ERR, true);
    let (bx, by, bw, bh) = (pn.x, pn.y, pn.w, pn.h);
    let title = g.fit(19.0 * s, &format!("Trust the key of “{}”?", if name.trim().is_empty() { &p.name } else { name }), Face::Bold, bw - 48.0 * s);
    g.text(bx + 24.0 * s, by + 24.0 * s, 19.0 * s, TEXT, &title, Face::Bold);
    let addr = g.fit(13.0 * s, &format!("{} · {} app{} · catalog number {}", p.url, p.entries, if p.entries == 1 { "" } else { "s" }, p.serial), Face::Sans, bw - 48.0 * s);
    g.text(bx + 24.0 * s, by + 60.0 * s, 13.0 * s, MUTED, &addr, Face::Sans);
    g.text(bx + 24.0 * s, by + 90.0 * s, 13.0 * s, MUTED, "Key fingerprint (compare it with the one the store printed):", Face::Sans);
    let fp = g.fit(22.0 * s, &p.fingerprint, Face::Mono, bw - 48.0 * s);
    g.text(bx + 24.0 * s, by + 116.0 * s, 22.0 * s, TEXT, &fp, Face::Mono);
    let note = g.fit(12.0 * s, "Only if they match: this store may then describe its apps. Each package is still checked and shown with its own trust level.", Face::Sans, bw - 48.0 * s);
    g.text(bx + 24.0 * s, by + 180.0 * s, 12.0 * s, DIM, &note, Face::Sans);
    let trust = g.fit(13.0 * s, &p.trust, Face::Bold, bw - 48.0 * s);
    g.text(bx + 24.0 * s, by + 154.0 * s, 13.0 * s, if p.trust.starts_with("Official") || p.trust.starts_with("Verified") { OK } else { AMBER }, &trust, Face::Bold);
    g.text(bx + 24.0 * s, by + 208.0 * s, 14.0 * s, MUTED, "Press y if they match, or Esc to cancel.", Face::Sans);
    g.button(bx + 24.0 * s, by + bh - 58.0 * s, 14.0 * s, "They match", ERR, Event::Key(Key::Char('y')));
    g.button(bx + 24.0 * s + 170.0 * s, by + bh - 58.0 * s, 14.0 * s, "Cancel", MUTED, Event::Key(Key::Esc));
}

pub fn level_color(l: Level) -> [u8; 4] {
    match l {
        Level::Official => fx::CYAN,
        Level::Verified => rgb(86, 224, 140),
        Level::Trusted => rgb(122, 172, 255),
        Level::Community => AMBER,
        Level::Unsigned => rgb(255, 130, 120),
        // developer mode: the amber of the DEV ribbon on the launcher tile
        Level::Developer => rgb(255, 196, 94),
        Level::Revoked => rgb(255, 72, 96),
    }
}

pub fn kind_color(kind: &str) -> [u8; 4] {
    match kind {
        "skill" => rgb(255, 170, 90),
        "tool" => rgb(100, 210, 255),
        "mcp" => rgb(167, 116, 255),
        "cli" => rgb(120, 220, 140),
        "theme" | "template" => rgb(240, 120, 220),
        _ => rgb(150, 160, 200),
    }
}

pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "skill" => "Skill",
        "tool" => "Tool",
        "mcp" => "MCP server",
        "cli" => "Command-line tool",
        "agent" => "Agent preset",
        "template" => "Template",
        "theme" => "Theme",
        "app" => "App",
        _ => "Other",
    }
}

pub fn permissive(license: &str) -> bool {
    let l = license.to_ascii_lowercase();
    ["mit", "apache", "bsd", "isc", "unlicense", "cc0", "zlib"].iter().any(|p| l.contains(p))
}

pub fn size_text(n: u64) -> String {
    if n >= 1 << 20 { format!("{:.1} MB", n as f64 / (1 << 20) as f64) } else if n >= 1024 { format!("{} KB", n.div_ceil(1024)) } else if n > 0 { format!("{n} B") } else { String::new() }
}

/// A shield in the colour of the trust level; filled with a tick for the vouched-for ones, an outline for unsigned, struck
/// through for revoked.
pub fn shield(g: &mut Gfx, x: f32, y: f32, h: f32, level: Level) {
    let c = level_color(level);
    let w = h * 0.82;
    let p = |ux: f32, uy: f32| (x + ux * w, y + uy * h);
    let pts = [p(0.5, 0.0), p(1.0, 0.16), p(1.0, 0.56), p(0.5, 1.0), p(0.0, 0.56), p(0.0, 0.16)];
    if level == Level::Unsigned {
        for i in 0..pts.len() {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            g.line(a.0, a.1, b.0, b.1, (h * 0.1).max(1.4), c);
        }
        return;
    }
    g.polygon(&pts, c);
    let dark = rgb(10, 14, 28);
    match level {
        Level::Official | Level::Verified | Level::Trusted => {
            let (a, b, d) = (p(0.26, 0.5), p(0.44, 0.68), p(0.76, 0.3));
            g.line(a.0, a.1, b.0, b.1, (h * 0.12).max(1.4), dark);
            g.line(b.0, b.1, d.0, d.1, (h * 0.12).max(1.4), dark);
        }
        Level::Community | Level::Developer => {
            let (a, b) = (p(0.5, 0.25), p(0.5, 0.6));
            g.line(a.0, a.1, b.0, b.1, (h * 0.13).max(1.4), dark);
            let d = p(0.5, 0.78);
            g.circle(d.0, d.1, (h * 0.07).max(1.0), dark);
        }
        Level::Revoked => {
            let (a, b) = (p(0.2, 0.2), p(0.8, 0.8));
            g.line(a.0, a.1, b.0, b.1, (h * 0.14).max(1.6), dark);
            let (a, b) = (p(0.8, 0.2), p(0.2, 0.8));
            g.line(a.0, a.1, b.0, b.1, (h * 0.14).max(1.6), dark);
        }
        Level::Unsigned => {}
    }
}

/// The trust badge: shield and name in a pill. Hovering it asks for the plain-words tooltip. Returns the width.
pub fn badge(g: &mut Gfx, x: f32, y: f32, s: f32, level: Level, tip: &mut Option<(f32, f32, String)>) -> f32 {
    let sz = 12.0 * s;
    let h = sz * 1.9;
    let label = level.label();
    let tw = g.text_width(sz, label, Face::Bold);
    let w = h * 0.55 + tw + sz * 1.3;
    let c = level_color(level);
    let r = R::new(x, y, w, h);
    let hot = g.hovered(r);
    let fill = fx::over(fx::WELL, fx::with_alpha(c, if hot { 80 } else { 40 }));
    g.rrect(x, y, w, h, h / 2.0, fill);
    g.rrect_outline(x, y, w, h, h / 2.0, 1.0, fx::with_alpha(c, 200));
    shield(g, x + h * 0.28, y + h * 0.2, h * 0.6, level);
    g.text(x + h * 0.28 + h * 0.6 * 0.82 + sz * 0.4, y + (h - g.line_height(sz, Face::Bold)) / 2.0, sz, fx::readable(c, fill, 4.5), label, Face::Bold);
    g.hit(r, Event::Tick, &format!("{}: {}", label, level.plain()));
    if hot {
        *tip = Some((x, y + h + 4.0 * s, format!("{}: {}", label, level.plain())));
    }
    w
}

pub fn tick_mark(g: &mut Gfx, cx: f32, cy: f32, size: f32, ok: bool) {
    let c = if ok { OK } else { ERR };
    g.circle(cx, cy, size / 2.0, fx::with_alpha(c, 50));
    let k = size * 0.22;
    if ok {
        g.line(cx - k * 1.1, cy, cx - k * 0.2, cy + k * 0.9, (size * 0.13).max(1.4), c);
        g.line(cx - k * 0.2, cy + k * 0.9, cx + k * 1.2, cy - k * 0.9, (size * 0.13).max(1.4), c);
    } else {
        g.line(cx - k, cy - k, cx + k, cy + k, (size * 0.13).max(1.4), c);
        g.line(cx + k, cy - k, cx - k, cy + k, (size * 0.13).max(1.4), c);
    }
}

pub fn price_color(it: &Item) -> [u8; 4] {
    if it.entry.meta.pricing.model.needs_licence() { AMBER } else { OK }
}

pub fn who(cx: &dyn StorePort) -> String {
    cx.user().chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')).collect()
}

pub fn store_pref_path(cx: &dyn StorePort) -> std::path::PathBuf {
    cx.data_dir().join(format!("store-{}.json", who(cx)))
}

/// The store this person last chose in Discover (empty: all of them).
pub fn load_store_pick(cx: &dyn StorePort) -> String {
    std::fs::read_to_string(store_pref_path(cx)).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).and_then(|v| v["store"].as_str().map(str::to_string)).filter(|s| s.len() < 40 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')).unwrap_or_default()
}

pub fn save_store_pick(cx: &dyn StorePort, pick: &str) {
    let p = store_pref_path(cx);
    let tmp = p.with_extension("tmp");
    if std::fs::write(&tmp, serde_json::json!({ "store": pick }).to_string()).is_ok() {
        let _ = std::fs::rename(&tmp, &p);
    }
}


impl StoreTile {
    pub fn with_port(cx: &dyn StorePort) -> StoreTile {
let mut a = StoreTile {
            section: Section::Installed,
            mode: Mode::Browse,
            store: cx.engine(),
            loaded: vec![],
            items: vec![],
            all_items: vec![],
            store_pick: load_store_pick(cx),
            filter: Filter::default(),
            query: TextField::new("/ search skills, tools, servers…", false),
            searching: false,
            sel: [0; 5],
            first: [0; 5],
            detail: None,
            text: ScrollLog::default(),
            text_for: None,
            status: None,
            job: None,
            spin: 0,
            pics: PicCache::default(),
            tip: None,
            shared: false,
            request: None,
            fetch: cx.fetch(),
            redraw: false,
            inst: vec![],
            ifilter: None,
            iquery: TextField::new("/ search what is installed…", false),
            isearching: false,
            isort: Sort::Name,
            idetail: None,
            catalog: false,
            drivers: drv::Pane::default(),
            drivers_for: None,
            drivers_read_for: None,
            lives: vec![],
            ctx: Ctx::default(),
            iupdates: false,
            sys_update: String::new(),
            org: Org::default(),
            rate: iyakki_store_model::store_ratings::Ratings::none(),
            org_rev: 0,
            iview: View::Flat,
            itags: vec![],
            on_head: None,
            collapsed_ungrouped: false,
            collapsed_heads: HashSet::new(),
            pointer: None,
            drag: None,
            zones: vec![],
            host_save: None,
            setup: setup::Setup::new(),
        };
        a.text.nowrap = false;
        let off = a.store.enforce_revocations();
        // an update that was cut off is put right before anything is shown
        let mended = a.store.recover();
        a.reload(cx);
        if let Some(m) = mended.first() {
            a.status = Some((m.clone(), true));
        }
        if let Some(n) = off.first() {
            a.status = Some((n.clone(), false));
        }
        // no look when the store is opened any more: the daily check runs in the background while an administrator is signed in
        // (shell_power.rs) and raises one notice; opening the store only shows what it kept
        a
    }

    pub fn status_text(&self) -> Option<&str> {
        self.status.as_ref().map(|s| s.0.as_str())
    }

    pub fn actor(&self, cx: &dyn StorePort) -> Actor {
        Actor::from_policy(&cx.user(), &cx.policy())
    }

    pub fn reload(&mut self, cx: &dyn StorePort) {
        self.reload_port(cx);
    }

    pub fn reload_port(&mut self, cx: &dyn StorePort) {
        self.sys_update = cx.facts().system_update_out().map(|(to, from)| format!("System: IYAKKI {to} is out (this is {from}). Install it from Settings -> System update.")).unwrap_or_default();
        self.loaded = self.store.local_catalogs();
        let actor = self.actor(cx);
        self.all_items = self.store.items(&actor, &self.loaded);
        if !self.store_pick.is_empty() && !self.loaded.iter().any(|l| l.source == self.store_pick) {
            // the store was removed or switched off: show all of them again
            self.store_pick.clear();
        }
        self.items = if self.store_pick.is_empty() {
            self.all_items.clone()
        } else {
            let only: Vec<Loaded> = self.loaded.iter().filter(|l| l.source == self.store_pick).cloned().collect();
            let mut v = self.store.items(&actor, &only);
            v.retain(|i| i.source_name != "installed");
            v
        };
        self.catalog = self.store.catalog_visible();
        self.lives = self.store.lifecycle(&cx.policy(), &cx.user(), &self.loaded, &self.ctx);
        self.inst = self.lives.iter().map(|l| l.entry.clone()).collect();
        self.reload_org(cx);
        self.refresh_drivers(cx);
        if !self.catalog && matches!(self.section, Section::Discover | Section::Publishers) {
            self.section = Section::Installed;
            self.detail = None;
            self.mode = Mode::Browse;
        }
    }

    /// The stores that can be chosen: `(source id, name)`; empty when there is only one catalog to look at.
    pub fn store_choices(&self) -> Vec<(String, String)> {
        if self.loaded.len() < 2 {
            return vec![];
        }
        self.loaded.iter().map(|l| (l.source.clone(), l.name.clone())).collect()
    }

    pub fn store_label(&self) -> String {
        if self.store_pick.is_empty() {
            return "All".into();
        }
        self.loaded.iter().find(|l| l.source == self.store_pick).map_or("All".to_string(), |l| l.name.chars().take(18).collect())
    }

    /// Show the next store (All, then each catalog in turn); remembered for this person.
    pub fn cycle_store(&mut self, cx: &dyn StorePort) {
        let choices = self.store_choices();
        if choices.is_empty() {
            self.say("There is only one store: add another in Settings (a).", false);
            return;
        }
        let at = choices.iter().position(|c| c.0 == self.store_pick).map_or(0, |i| i + 1);
        self.set_store(cx, choices.get(at).map(|c| c.0.clone()).unwrap_or_default());
    }

    pub fn set_store(&mut self, cx: &dyn StorePort, id: String) {
        self.store_pick = id;
        save_store_pick(cx, &self.store_pick);
        self.reload(cx);
        self.sel[0] = 0;
        self.first[0] = 0;
        let l = self.store_label();
        self.say(if self.store_pick.is_empty() { "Showing the apps of all stores.".to_string() } else { format!("Showing only the apps of {l}.") }, true);
    }

    /// The other catalogs that list this app: `(source id, name, version)`.
    pub fn also_in(&self, it: &Item) -> Vec<(String, String, String)> {
        self.loaded.iter().filter(|l| l.source != it.source).filter_map(|l| l.catalog.entries.iter().find(|e| e.kind == it.entry.kind && e.name == it.entry.name).map(|e| (l.source.clone(), l.name.clone(), e.version.clone()))).collect()
    }

    /// On an app that more than one store lists: open the page of the same app as that store describes it.
    pub fn next_store_for_app(&mut self, cx: &dyn StorePort) {
        let Some(it) = self.current().cloned() else { return };
        let others = self.also_in(&it);
        if others.is_empty() {
            self.say("Only one store lists this app.", false);
            return;
        }
        let mut order: Vec<String> = vec![it.source.clone()];
        order.extend(others.iter().map(|o| o.0.clone()));
        // the next store after the one shown, in the order the catalogs are listed
        let ids: Vec<&String> = self.loaded.iter().map(|l| &l.source).filter(|id| order.contains(id)).collect();
        let at = ids.iter().position(|id| **id == it.source).unwrap_or(0);
        let next = ids[(at + 1) % ids.len()].clone();
        self.set_store(cx, next);
        self.detail = Some((it.entry.kind.clone(), it.entry.name.clone()));
        self.mode = Mode::Detail;
        self.text_for = None;
    }

    /// The licence the browser tile left (`checkout::PENDING_*`): verified like any other (signature, issuer, device, account, expiry,
    /// revocation) and kept only when good; it is removed from the waiting place either way.
    pub fn add_pending_licence(&mut self, cx: &dyn StorePort) {
        use iyakki_store_model::store_licencelink::{PENDING_APP, PENDING_KEY};
        let user = cx.user();
        let Some(text) = cx.facts().pending_licence(&user, PENDING_APP, PENDING_KEY) else {
            self.say("No licence is waiting. When a seller's page hands one over it waits here.", false);
            return;
        };
        cx.facts().clear_pending_licence(&user, PENDING_APP, PENDING_KEY);
        let a = self.actor(cx);
        let items = self.items.clone();
        let r = self.store.add_license(&a, &text, &|app| items.iter().filter(|i| i.entry.name == app && !i.entry.signer.is_empty()).map(|i| i.entry.signer.clone()).collect());
        match r {
            Ok(tok) => {
                cx.record("store.license", &tok.app);
                self.say(format!("Licence added for {} ({}).", tok.app, tok.describe()), true);
                self.reload(cx);
            }
            Err(e) => self.say(format!("The licence from the seller's page was not accepted: {e}"), false),
        }
    }

    /// Tell the person a licence is waiting (at open and now and then): the key is L.
    pub fn note_pending_licence(&mut self, cx: &dyn StorePort) {
        use iyakki_store_model::store_licencelink::{PENDING_APP, PENDING_KEY};
        if self.status.is_none() && cx.facts().pending_licence(&cx.user(), PENDING_APP, PENDING_KEY).is_some() {
            self.say("A licence from the seller's page is waiting: press L to add it (it is checked first).", true);
            self.redraw = true;
        }
    }

    pub fn say(&mut self, m: impl Into<String>, ok: bool) {
        self.status = Some((m.into(), ok));
    }

    // ------------------------------------------------------------------------------------------ what is listed

    pub fn filtered(&self) -> Vec<usize> {
        let mut base: Vec<usize> = iyakki_store_model::store_core::filter(&self.items, &self.filter).iter().filter_map(|i| self.items.iter().position(|x| std::ptr::eq(x, *i))).collect();
        // what the person called things, tagged them and grouped them also finds them
        let words: Vec<String> = self.filter.query.to_lowercase().split_whitespace().map(str::to_string).collect();
        if !words.is_empty() {
            let rest = Filter { query: String::new(), ..self.filter.clone() };
            for i in iyakki_store_model::store_core::filter(&self.items, &rest).iter().filter_map(|i| self.items.iter().position(|x| std::ptr::eq(x, *i))).collect::<Vec<_>>() {
                if base.contains(&i) {
                    continue;
                }
                let it = &self.items[i];
                let hay = format!("{} {} {} {}", it.title(), it.entry.name, it.entry.meta.summary, self.org.hay(&iyakki_store_model::store_organize::item_key(&it.entry.kind, &it.entry.name))).to_lowercase();
                if words.iter().all(|w| hay.contains(w)) {
                    base.push(i);
                }
            }
        }
        if !self.itags.is_empty() {
            base.retain(|i| {
                let k = iyakki_store_model::store_organize::item_key(&self.items[*i].entry.kind, &self.items[*i].entry.name);
                self.itags.iter().all(|t| self.org.tags_of(&k).contains(t))
            });
        }
        base
    }

    pub fn filtering(&self) -> bool {
        !self.itags.is_empty() || !self.filter.query.is_empty() || self.filter.price != PriceFilter::All || self.filter.level.is_some() || self.filter.kind.is_some() || self.filter.category.is_some() || self.filter.publisher.is_some()
    }

    pub fn discover_rows(&self) -> Vec<Row> {
        let pos = |i: &Item| self.items.iter().position(|x| std::ptr::eq(x, i));
        if self.iview != View::Flat {
            let mut v = Vec::new();
            for r in self.discover_display() {
                match r {
                    manage::DRow::Head(h) => v.push(Row::Group(h)),
                    manage::DRow::Item(k) => {
                        if let Some(i) = k.split_once(':').and_then(|(kind, name)| self.items.iter().position(|x| x.entry.kind == kind && x.entry.name == name)) {
                            v.push(Row::Item(i));
                        }
                    }
                }
            }
            return v;
        }
        if self.filtering() {
            let ids = self.filtered();
            let mut v = vec![Row::Head(format!("{} result{}", ids.len(), if ids.len() == 1 { "" } else { "s" }))];
            v.extend(ids.into_iter().map(Row::Item));
            return v;
        }
        let mut v = Vec::new();
        let f: Vec<usize> = iyakki_store_model::store_core::featured(&self.items).into_iter().filter_map(pos).take(3).collect();
        if !f.is_empty() {
            v.push(Row::Head("Featured".into()));
            v.extend(f.into_iter().map(Row::Item));
        }
        let n: Vec<usize> = iyakki_store_model::store_core::newest(&self.items, 4).into_iter().filter_map(pos).collect();
        if !n.is_empty() {
            v.push(Row::Head("New".into()));
            v.extend(n.into_iter().map(Row::Item));
        }
        v.push(Row::Head("All apps".into()));
        v.extend(self.filtered().into_iter().map(Row::Item));
        v
    }

    pub fn rows(&self) -> Vec<Row> {
        match self.section {
            Section::Discover => self.discover_rows(),
            _ => vec![],
        }
    }

    pub fn item_at(&self, ordinal: usize) -> Option<usize> {
        self.rows().into_iter().filter_map(|r| if let Row::Item(i) = r { Some(i) } else { None }).nth(ordinal)
    }

    pub fn current(&self) -> Option<&Item> {
        if let Some((k, n)) = &self.detail {
            return self.items.iter().find(|i| i.entry.kind == *k && i.entry.name == *n);
        }
        self.item_at(self.sel[self.section as usize]).map(|i| &self.items[i])
    }

    pub fn count(&self) -> usize {
        match self.section {
            Section::Discover => self.rows().iter().filter(|r| matches!(r, Row::Item(_))).count(),
            Section::Installed => self.ifiltered().len(),
            Section::Publishers => iyakki_store_model::store_core::publishers(&self.items).len(),
            Section::Settings => self.settings_rows(None).len(),
            Section::Setup => self.setup.stops().len(),
        }
    }

    pub fn move_sel(&mut self, delta: i32) {
        let n = self.count();
        let i = self.section as usize;
        self.sel[i] = (self.sel[i] as i32 + delta).clamp_safe(0, n.saturating_sub(1) as i32) as usize;
    }

    // ------------------------------------------------------------------------------------------ actions

    pub fn target_scope(&self, cx: &dyn StorePort, kind: &str) -> iyakki_store_model::skills::Scope {
        use iyakki_store_model::skills::Scope;
        let a = self.actor(cx);
        if kind == "mcp" || (self.shared && a.can_shared) || !a.can_own {
            Scope::Shared
        } else {
            Scope::User(a.user)
        }
    }

    pub fn scope_of_installed(&self, cx: &dyn StorePort, kind: &str, name: &str) -> iyakki_store_model::skills::Scope {
        use iyakki_store_model::skills::Scope;
        let me = Scope::User(cx.user());
        if self.store.installed_version(kind, name, &me).is_some() || self.store.is_disabled(kind, name, &me) { me } else { Scope::Shared }
    }

    pub fn is_remote(&self, source: &str) -> bool {
        self.loaded.iter().any(|l| l.source == source && matches!(l.origin, Origin::Remote { .. }))
    }

    pub fn start_review(&mut self, cx: &dyn StorePort, purpose: Purpose) {
        let Some(item) = self.current().cloned() else { return };
        self.start_review_item(cx, item, purpose);
    }

    /// The publisher's checkout address for an app that is sold and locked; `None` when there is nothing to open.
    pub fn buy_url(&self, it: &Item) -> Option<String> {
        if it.state != State::Locked {
            return None;
        }
        self.store.checkout_url(&it.entry.name, &it.entry.meta.pricing).ok()
    }

    /// Buy: the publisher's own checkout page opens in the browser tile; IYAKKI never handles the payment. The licence the seller hands back
    /// is added with `l` (the text, a link with `#iyakki-licence=` or a file).
    pub fn buy(&mut self) {
        let Some(it) = self.current().cloned() else { return };
        match (it.state == State::Locked, self.store.checkout_url(&it.entry.name, &it.entry.meta.pricing)) {
            (true, Ok(url)) => {
                self.request = Some(("browser".into(), url));
                self.say("The seller's checkout page is opening in the browser. IYAKKI never sees the payment. When you are given a licence, press l to add it.", false);
            }
            (true, Err(e)) => self.say(&format!("Buying is not possible: {e}."), false),
            (false, _) => self.say("Buying is only for a paid app that is locked. Demo apps are made up and nothing is sold.", false),
        }
    }

    pub fn start_review_item(&mut self, cx: &dyn StorePort, item: Item, purpose: Purpose) {
        if self.job.is_some() {
            self.say("Wait for the current job to finish.", false);
            return;
        }
        if let State::Link(tile) = &item.state {
            if tile == "drivers" {
                self.section = Section::Installed;
                self.mode = Mode::Browse;
                self.idetail = None;
                self.ifilter = Some(IType::Driver);
                self.refresh_drivers(cx);
                return;
            }
            self.request = Some((tile.clone(), item.entry.action.as_ref().map(|a| a.id.clone()).unwrap_or_default()));
            return;
        }
        if item.entry.demo {
            self.say("This is a made-up example: it cannot be installed, and nothing is sold here.", false);
            return;
        }
        if !item.installable {
            self.say("The catalog this came from has expired. Check for updates to load a newer one.", false);
            return;
        }
        let scope = if purpose == Purpose::Update { self.scope_of_installed(cx, &item.entry.kind, &item.entry.name) } else if item.entry.meta.ext_kind == "driver" { iyakki_store_model::skills::Scope::Shared } else { self.target_scope(cx, &item.entry.kind) };
        let (st, actor, loaded, known) = (self.store.clone(), self.actor(cx), self.loaded.clone(), self.store.known_names(&self.all_items));
        if self.is_remote(&item.source) {
            let slot = Arc::new(Mutex::new(None));
            let (out, fetch) = (slot.clone(), self.fetch.clone());
            let label = format!("Downloading and checking {}…", item.title());
            std::thread::spawn(move || {
                let done = match st.review_item(&actor, &item, &loaded, fetch.as_ref(), scope, &known) {
                    Ok(r) => Done::Reviewed(Box::new(r), purpose),
                    Err(e) => Done::Failed(e),
                };
                *out.lock().unwrap_or_else(|e| e.into_inner()) = Some(done);
            });
            self.job = Some(Job { label, slot, progress: None });
        } else {
            match st.review_item(&actor, &item, &loaded, self.fetch.as_ref(), scope, &known) {
                Ok(r) => self.show_review(r, purpose),
                Err(e) => self.say(e, false),
            }
        }
    }

    pub fn show_review(&mut self, r: Review, purpose: Purpose) {
        self.searching = false;
        self.mode = Mode::Review(Box::new(ReviewView { review: r, scroll: 0, purpose, plan: None }));
    }

    pub fn start_refresh(&mut self, cx: &dyn StorePort) {
        if self.job.is_some() {
            return;
        }
        let slot = Arc::new(Mutex::new(None));
        let (out, st, facts, fetch) = (slot.clone(), self.store.clone(), cx.facts(), self.fetch.clone());
        let (policy, user) = (cx.policy(), cx.user());
        std::thread::spawn(move || {
            let r = st.refresh(fetch.as_ref());
            // and the vendors of the command-line tools (their newest version numbers)
            st.check_cli_latest();
            // the button is the same check as the daily one: keep the report (Store badge, System update line) and raise the one grouped notice
            if policy.manage_settings {
                let (settings, running, variant) = facts.update_check_inputs();
                st.update_check_run(&policy, &user, fetch.as_ref(), &settings, &running, &variant);
            }
            *out.lock().unwrap_or_else(|e| e.into_inner()) = Some(Done::Refreshed(r));
        });
        self.job = Some(Job { label: "Looking for news in your catalogs…".into(), slot, progress: None });
    }

    /// Take the result of a finished background job (called from drawing and from the heartbeat).
    pub fn apply_job(&mut self, cx: &dyn StorePort) {
        let done = match &self.job {
            Some(j) => j.slot.lock().unwrap_or_else(|e| e.into_inner()).take(),
            None => None,
        };
        let Some(done) = done else { return };
        self.job = None;
        self.redraw = true;
        match done {
            Done::Refreshed(r) => {
                self.ctx.refresh_errors = r.errors.clone();
                self.reload(cx);
                let updates = self.lives.iter().filter(|l| l.has_update()).count();
                let mut m = if r.errors.is_empty() { "Catalogs are up to date.".to_string() } else { format!("Could not reach {}: {}", r.errors[0].0, r.errors[0].1) };
                if updates > 0 {
                    m.push_str(&format!(" {updates} update{} available.", if updates == 1 { "" } else { "s" }));
                }
                for n in r.notes.iter().chain(r.disabled.iter()) {
                    m.push(' ');
                    m.push_str(n);
                }
                cx.record("store.check", &format!("{} catalogs", r.loaded.len()));
                self.say(m, r.errors.is_empty());
            }
            Done::Reviewed(r, p) => self.show_review(*r, p),
            Done::Probed(p, name) => self.mode = Mode::Confirm(Ask::PinStore(p, name)),
            Done::Failed(e) => self.say(e, false),
            Done::Planned(plan) => {
                let plan = *plan;
                match manage::review_for(plan.clone()) {
                    Some(m) => self.mode = m,
                    None => self.mode = Mode::Confirm(Ask::UpdateCli(Box::new(plan))),
                }
            }
            Done::Applied(r) => {
                self.reload(cx);
                match r {
                    Ok(m) => self.say(m, true),
                    Err(e) => self.say(e, false),
                }
                self.mode = self.back_mode();
            }
            Done::AllDone(rep) => {
                self.reload(cx);
                let one = rep.summary().lines().next().unwrap_or("").to_string();
                self.say(one, true);
                self.mode = Mode::Report(Box::new(rep));
            }
        }
    }

    pub fn do_install(&mut self, cx: &dyn StorePort, rv: &ReviewView) {
        let a = self.actor(cx);
        match self.store.install(&a, &rv.review, Confirm::all()) {
            Ok(rec) => {
                cx.record("store.install", &format!("{} {} {} ({}, {})", rec.kind, rec.name, rec.version, rec.level, rec.scope));
                if let Some(detail) = self.store.approval_audit(&rec.key(), &rec.version) {
                    cx.record("store.approve", &detail);
                }
                self.say(format!("Installed {} {}.", rec.title, rec.version), true);
                self.mode = self.back_mode();
                self.reload(cx);
            }
            Err(e) => {
                self.mode = self.back_mode();
                self.say(format!("Not installed: {e}"), false);
                self.reload(cx);
            }
        }
    }

    pub fn do_remove(&mut self, cx: &dyn StorePort, kind: &str, name: &str, scope: &iyakki_store_model::skills::Scope, title: &str) {
        let a = self.actor(cx);
        match self.store.remove(&a, kind, name, scope) {
            Ok(()) => {
                cx.record("store.remove", &format!("{kind} {name}"));
                self.say(format!("Removed {title}."), true);
            }
            Err(e) => self.say(e, false),
        }
        self.reload(cx);
        let n = self.count();
        let i = self.section as usize;
        self.sel[i] = self.sel[i].min(n.saturating_sub(1));
    }

    pub fn toggle_off(&mut self, cx: &dyn StorePort) {
        let Some(it) = self.current().cloned() else { return };
        let a = self.actor(cx);
        let scope = self.scope_of_installed(cx, &it.entry.kind, &it.entry.name);
        let r = if it.state == State::Disabled {
            self.store.enable(&a, &it.entry.kind, &it.entry.name, &scope).map(|_| format!("{} is on again.", it.title())).map_err(|e| e.to_string())
        } else if it.state.is_installed() {
            self.store.disable(&a, &it.entry.kind, &it.entry.name, &scope).map(|()| format!("{} is turned off. Turn it on again here.", it.title()))
        } else {
            return;
        };
        match r {
            Ok(m) => {
                cx.record("store.toggle", &it.entry.name);
                self.say(m, true);
            }
            Err(e) => self.say(e, false),
        }
        self.reload(cx);
    }

    pub fn open_detail(&mut self) {
        if let Some(it) = self.current() {
            self.detail = Some((it.entry.kind.clone(), it.entry.name.clone()));
            self.mode = Mode::Detail;
            self.text_for = None;
            self.searching = false;
        }
    }

    pub fn can_change_settings(&self, cx: &dyn StorePort) -> bool {
        self.actor(cx).admin
    }

    pub fn read_file(&self, cx: &dyn StorePort, path: &str, max: u64) -> Result<Vec<u8>, String> {
        let p = std::path::PathBuf::from(path.trim());
        cx.check_read(&p)?;
        match std::fs::metadata(&p) {
            Ok(m) if m.is_file() && m.len() <= max => std::fs::read(&p).map_err(|e| e.to_string()),
            Ok(_) => Err(format!("that is not a file of up to {} KiB", max / 1024)),
            Err(e) => Err(e.to_string()),
        }
    }

    pub fn settings_rows(&self, cx: Option<&dyn StorePort>) -> Vec<(String, String, Option<Key>, [u8; 4])> {
        let cfg = self.store.config();
        let mut v: Vec<(String, String, Option<Key>, [u8; 4])> = Vec::new();
        v.push(("Built-in catalog".into(), "always there, works offline".into(), None, OK));
        for s in &cfg.sources {
            v.push((format!("{} {}", s.name, if s.enabled { "" } else { "(off)" }).trim().to_string(), format!("{} · {}", if s.kind == SourceKind::Url { "address" } else { "folder or stick" }, s.location), Some(Key::Enter), if s.enabled { TEXT } else { DIM }));
        }
        v.push(("Add a store".into(), "paste a portal link: you see its name, signer and trust before it is enabled (a)".into(), Some(Key::Char('a')), ACCENT));
        v.push(("Add the official IYAKKI store".into(), if iyakki_store_model::store_catalog::OFFICIAL_STORE_URL.is_empty() { "coming soon: the project has not published its store address yet (w)".to_string() } else { "one step; you confirm its key before it is enabled (w)".to_string() }, Some(Key::Char('w')), if iyakki_store_model::store_catalog::OFFICIAL_STORE_URL.is_empty() { DIM } else { ACCENT }));
        v.push(("Add a folder or USB stick".into(), "a folder with catalog.json and packages (f)".into(), Some(Key::Char('f')), ACCENT));
        v.push(("Find USB sticks".into(), "look for stores on mounted sticks (u)".into(), Some(Key::Char('u')), ACCENT));
        let pinfo = cx.map(|c| c.facts().private_store(&c.user()));
        v.push(("Private store".into(), pinfo.as_ref().map_or_else(|| "your own app store in a cluster".to_string(), iyakki_store_model::store_private::status_text), None, if pinfo.as_ref().is_some_and(|i| i.added.is_some()) { OK } else { DIM }));
        v.push(("Deploy a private store to k3s…".into(), "pick a cluster, review the plan, approve (p)".into(), Some(Key::Char('p')), ACCENT));
        v.push(("Repair, reset or remove the private store…".into(), "an install that stopped half-way, a lost token, or start over (m)".into(), Some(Key::Char('m')), ACCENT));
        v.push(("Add a private store (check its key)".into(), "its address, then compare the key fingerprint (v)".into(), Some(Key::Char('v')), ACCENT));
        v.push(("Publish here".into(), "make the selected private catalog the default target for publishing (h)".into(), Some(Key::Char('h')), ACCENT));
        v.push(("Show the catalog (coming soon)".into(), if cfg.catalog_enabled { "on: Discover and Publishers are shown, with the built-in catalog (g)".into() } else if !cfg.sources.is_empty() { "on because a catalog is added (g)".into() } else { "off: the store shows only what is installed (g)".into() }, Some(Key::Char('g')), if cfg.catalog_visible() { OK } else { DIM }));
        let mode = cx.map_or(iyakki_store_model::store_updatecheck::Mode::Daily, |c| c.update_check_mode());
        let daily = mode == iyakki_store_model::store_updatecheck::Mode::Daily;
        v.push(("Daily check for updates".into(), if daily { "on: once a day it asks only the stores and update list address you added, and leaves one notice (o)".to_string() } else { format!("{}: nothing is asked unless you press c (o)", mode.label()) }, Some(Key::Char('o')), if daily { OK } else { DIM }));
        v.push(("Install from a file".into(), "a package (.iyp) from a stick or download (i)".into(), Some(Key::Char('i')), ACCENT));
        v.push(("Add a licence".into(), "for a paid app; a file or what you copied (l)".into(), Some(Key::Char('l')), ACCENT));
        v.push(("Trust a publisher key".into(), "packages signed by it show as Trusted (t)".into(), Some(Key::Char('t')), ACCENT));
        let svc_keys: Vec<(String, String)> = cx.map(|c| c.trusted_keys()).unwrap_or_default();
        for (k, l) in svc_keys {
            v.push((format!("Trusted key: {l}"), format!("{}…", &k[..16.min(k.len())]), None, level_color(Level::Trusted)));
        }
        if self.store.roots().is_empty() {
            v.push(("IYAKKI release keys".into(), "none pinned in this build yet: only built-in items are Official".into(), None, AMBER));
        }
        for r in self.store.roots().list() {
            v.push((format!("IYAKKI release key {}", r.id), format!("{}…", &r.key[..16.min(r.key.len())]), None, level_color(Level::Official)));
        }
        let revs = self.store.revocations();
        v.push(("Revocation list".into(), match revs.freshness(self.store.now()) {
            iyakki_store_model::store_revocation::Freshness::Missing => "none loaded yet".to_string(),
            iyakki_store_model::store_revocation::Freshness::Fresh => format!("number {}, recent", revs.serial()),
            iyakki_store_model::store_revocation::Freshness::Old(d) => format!("number {}, {d} days old", revs.serial()),
        }, None, DIM));
        v
    }

    pub fn settings_key(&mut self, cx: &dyn StorePort, k: Key) {
        let admin = self.can_change_settings(cx);
        let need = |s: &mut StoreTile| s.say("Only administrators can change the store's settings.", false);
        match k {
            Key::Char('a') => {
                if admin {
                    self.mode = Mode::Form(Form::new("Add a store").text("Name", "", "optional: shown in the store switcher").text("Portal link", "https://", "https://portal.example/store/  or  …/catalog.json"), FormKind::PrivateStore);
                } else {
                    need(self);
                }
            }
            Key::Char('w') => {
                if !admin {
                    need(self);
                } else if let Some(url) = self.store.official_store_url() {
                    self.probe_store(url.to_string(), String::new());
                } else {
                    self.say("The official store is coming soon: its address has not been published yet. Until then add a store with its portal link (a).", false);
                }
            }
            Key::Char('f') => {
                if admin {
                    self.mode = Mode::Form(Form::new("Add a folder or USB stick").text("Name", "", "for example My stick").path("Folder", "/mnt/", "/mnt/usb/iyakki-store", iyakki_uikit::filepicker::PathKind::Folder, &[]), FormKind::SourceFolder);
                } else {
                    need(self);
                }
            }
            Key::Char('u') => {
                if !admin {
                    need(self);
                    return;
                }
                let found = cx.facts().stick_stores();
                let mut added = 0;
                for d in &found {
                    if self.store.add_source(&self.actor(cx), "USB stick", SourceKind::Folder, &d.display().to_string()).is_ok() {
                        added += 1;
                    }
                }
                self.say(if found.is_empty() { "No store found on mounted sticks. Plug one in and try again.".to_string() } else { format!("Found {} store(s) on sticks, {added} added.", found.len()) }, !found.is_empty());
                self.reload(cx);
            }
            Key::Char('p') => {
                if admin {
                    self.request = Some(("settings".into(), "platform:private-store".into()));
                } else {
                    need(self);
                }
            }
            Key::Char('m') => {
                if admin {
                    self.request = Some(("settings".into(), "platform:private-store:manage".into()));
                } else {
                    need(self);
                }
            }
            Key::Char('v') => {
                if admin {
                    let url = cx.facts().private_store(&cx.user()).instance.map(|i| i.1).unwrap_or_default();
                    let url = if url.is_empty() { "https://".to_string() } else { url.trim_end_matches("/catalog.json").to_string() };
                    self.mode = Mode::Form(Form::new("Add a private store").text("Name", "", "for example Team store").text("Address", &url, "https://store.example.lan"), FormKind::PrivateStore);
                } else {
                    need(self);
                }
            }
            Key::Char('h') => {
                if !admin {
                    need(self);
                    return;
                }
                let cfg = self.store.config();
                let sel = self.sel[Section::Settings as usize];
                let pinned: Vec<&iyakki_store_model::store_catalog::SourceCfg> = cfg.sources.iter().filter(|s| !s.pin.is_empty()).collect();
                let pick = if sel >= 1 && sel <= cfg.sources.len() && !cfg.sources[sel - 1].pin.is_empty() { Some(&cfg.sources[sel - 1]) } else if pinned.len() == 1 { Some(pinned[0]) } else { None };
                match pick {
                    Some(s) => match self.store.set_publish_target(&self.actor(cx), &s.id) {
                        Ok(()) => self.say(format!("Publishing goes to {} by default.", s.name), true),
                        Err(e) => self.say(e, false),
                    },
                    None => self.say("Select a private catalog (one added with its key checked) in the list first.", false),
                }
            }
            Key::Char('g') => {
                if admin {
                    let on = !self.store.config().catalog_enabled;
                    let _ = self.store.set_catalog_enabled(&self.actor(cx), on);
                    self.reload(cx);
                    self.say(if on { "The catalog is shown: Discover and Publishers are back." } else if self.catalog { "The catalog switch is off, but a catalog is added, so it stays visible." } else { "The catalog is hidden: the store shows what is installed." }, true);
                } else {
                    need(self);
                }
            }
            Key::Char('o') => {
                if admin {
                    let on = cx.facts().update_check_daily().map(|daily| !daily).unwrap_or(false);
                    let saved = cx.facts().set_update_check_daily(on);
                    if saved {
                        cx.record("settings.update_check", if on { "mode=Daily (store)" } else { "mode=Manual (store)" });
                        self.say(if on { "Updates are looked for once a day, only at the stores and update list address you added. You get one notice when something is new." } else { "No automatic checks. Nothing is fetched unless you ask." }, true);
                    } else {
                        self.say("Could not save the setting; try again.", false);
                    }
                } else {
                    need(self);
                }
            }
            Key::Char('i') => self.mode = Mode::Form(Form::new("Install from a file").path("File path", "", "/mnt/usb/notes.iyp", iyakki_uikit::filepicker::PathKind::File, &[]).choice("For", &["Me only", "Everyone"], usize::from(self.shared && self.actor(cx).can_shared)), FormKind::FromFile),
            // a licence the seller's return page handed to the browser tile (F-APPSTORE-13): checked offline, added on this key
            Key::Char('L') => self.add_pending_licence(cx),
            Key::Char('l') => self.mode = Mode::Form(Form::new("Add a licence").path("File path", "", "a licence file, or leave empty to use what you copied", iyakki_uikit::filepicker::PathKind::File, &[]), FormKind::License),
            Key::Char('t') => {
                if admin {
                    self.mode = Mode::Form(Form::new("Trust a publisher key").text("Public key (64 hex characters)", "", "from the publisher").text("Name", "", "who it is"), FormKind::TrustKey);
                } else {
                    need(self);
                }
            }
            Key::Enter => {
                // Enter on a catalog row switches it on or off; Delete removes it
                let rows = self.settings_rows(Some(cx));
                let sel = self.sel[Section::Settings as usize];
                let cfg = self.store.config();
                if sel >= 1 && sel <= cfg.sources.len() && rows.get(sel).is_some() {
                    if admin {
                        let id = cfg.sources[sel - 1].id.clone();
                        let on = self.store.toggle_source(&self.actor(cx), &id).unwrap_or(false);
                        self.say(if on { "Catalog switched on." } else { "Catalog switched off." }, true);
                        self.reload(cx);
                    } else {
                        need(self);
                    }
                } else if let Some((_, _, Some(key), _)) = rows.get(sel) {
                    let key = key.clone();
                    self.settings_key(cx, key);
                }
            }
            Key::Delete | Key::Backspace => {
                let sel = self.sel[Section::Settings as usize];
                let cfg = self.store.config();
                if sel >= 1 && sel <= cfg.sources.len() {
                    if admin {
                        self.mode = Mode::Confirm(Ask::RemoveSource(cfg.sources[sel - 1].id.clone()));
                    } else {
                        need(self);
                    }
                }
            }
            _ => {}
        }
    }

    /// Read a store's catalog in the background and then ask the person to confirm its key (nothing is saved before).
    pub fn probe_store(&mut self, addr: String, name: String) {
        if self.job.is_some() {
            self.say("Wait for the current job to finish.", false);
            return;
        }
        let slot = Arc::new(Mutex::new(None));
        let (out, st, fetch) = (slot.clone(), self.store.clone(), self.fetch.clone());
        std::thread::spawn(move || {
            let r = match st.probe_private(fetch.as_ref(), &addr) {
                Ok(p) => Done::Probed(Box::new(p), name),
                Err(e) => Done::Failed(format!("Could not read the store's catalog: {e}")),
            };
            *out.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
        });
        self.job = Some(Job { label: "Reading the store's key…".into(), slot, progress: None });
    }

    pub fn submit_form(&mut self, cx: &dyn StorePort, form: &mut Form, kind: &FormKind) -> bool {
        let a = self.actor(cx);
        let r: Result<String, String> = match kind {
            FormKind::SourceFolder => self.store.add_source(&a, &form.value(0), SourceKind::Folder, &form.value(1)).map(|_| "Folder added.".to_string()),
            FormKind::PrivateStore => {
                if !a.admin {
                    Err("Only administrators can change the store's settings.".to_string())
                } else {
                    self.probe_store(form.value(1), form.value(0));
                    self.mode = Mode::Browse;
                    return true;
                }
            }
            FormKind::TrustKey => self.store.trust_key(&a, &form.value(0), &form.value(1)).map(|()| "Publisher key trusted. Packages signed by it show as Trusted.".to_string()),
            FormKind::FromFile => {
                let scope = if form.choice_idx(1) == 1 { iyakki_store_model::skills::Scope::Shared } else { iyakki_store_model::skills::Scope::User(cx.user()) };
                match self.read_file(cx, &form.value(0), iyakki_store_model::pkg::MAX_EXTENSION_PACKAGE_BYTES as u64) {
                    Ok(bytes) => {
                        let r = self.store.review_sideload(&a, bytes, scope, &self.store.known_names(&self.all_items));
                        self.show_review(r, Purpose::Install);
                        return true;
                    }
                    Err(e) => Err(e),
                }
            }
            FormKind::DriverFolder(id) => {
                let d = self.drivers_handle(cx);
                let dir = std::path::PathBuf::from(form.value(0).trim());
                match cx.check_read(&dir).and_then(|()| d.folder_package(id, &dir, self.store.now())) {
                    Ok((text, taken)) => {
                        self.say(format!("Took {} file(s) from the folder: {}", taken.len(), taken.join("; ")), true);
                        let r = self.store.review_sideload(&a, text.into_bytes(), iyakki_store_model::skills::Scope::Shared, &self.store.known_names(&self.all_items));
                        self.show_review(r, Purpose::Install);
                        return true;
                    }
                    Err(e) => Err(e),
                }
            }
            FormKind::FwHardware => {
                if form.choice_idx(0) == 1 {
                    match self.setup.hardware_remove(cx) {
                        Ok(m) => {
                            self.say(m, true);
                            self.mode = Mode::Browse;
                            return true;
                        }
                        Err(e) => Err(e),
                    }
                } else if form.choice_idx(4) != 1 {
                    Err("The licences were not accepted, so nothing was downloaded or installed.".to_string())
                } else {
                    let source = ["download", "link", "folder", "received"][form.choice_idx(1).min(3)];
                    let folder = form.value(2);
                    let folder = (!folder.is_empty()).then(|| std::path::PathBuf::from(folder));
                    match self.setup.hardware_accept_and_start(cx, source, folder, form.choice_idx(3) == 1) {
                        Ok(m) => {
                            self.say(m, true);
                            self.mode = Mode::Browse;
                            return true;
                        }
                        Err(e) => Err(e),
                    }
                }
            }
            FormKind::FwPack(item) => {
                if form.choice_idx(1) != 1 {
                    Err("The licence was not accepted, so nothing was downloaded or installed.".to_string())
                } else {
                    let folder = form.value(0);
                    let from = (!folder.is_empty()).then(|| std::path::PathBuf::from(folder));
                    match self.setup.firmware_accept_and_start(cx, *item, from) {
                        Ok(m) => {
                            self.say(m, true);
                            self.mode = Mode::Browse;
                            return true;
                        }
                        Err(e) => Err(e),
                    }
                }
            }
            FormKind::DriverFile(id) if id != "mac-facetimehd" => Err(format!("{id} does not take an Apple driver file")),
            FormKind::DriverFile(_) => {
                let d = self.drivers_handle(cx);
                let path = form.value(0);
                let accepted = form.choice_idx(1) == 1;
                match self.read_file(cx, &path, crate::facts::MAX_DRIVER_FILE).and_then(|b| d.facetime_package(&b, accepted, self.store.now())) {
                    Ok((text, what)) => {
                        self.say(format!("Extracted {what}."), true);
                        let r = self.store.review_sideload(&a, text.into_bytes(), iyakki_store_model::skills::Scope::Shared, &self.store.known_names(&self.all_items));
                        self.show_review(r, Purpose::Install);
                        return true;
                    }
                    Err(e) => Err(e),
                }
            }
            FormKind::License => {
                let path = form.value(0);
                let text = if path.trim().is_empty() { clipboard::latest().ok_or_else(|| "The clipboard has no text. Copy the licence first, or give a file.".to_string()) } else { self.read_file(cx, &path, 16 * 1024).and_then(|b| String::from_utf8(b).map_err(|_| "that file is not text".to_string())) };
                text.and_then(|t| {
                    let items = self.items.clone();
                    self.store.add_license(&a, &t, &|app| items.iter().filter(|i| i.entry.name == app && !i.entry.signer.is_empty()).map(|i| i.entry.signer.clone()).collect()).map(|tok| {
                        cx.record("store.license", &tok.app);
                        format!("Licence added for {} ({}).", tok.app, tok.describe())
                    })
                })
            }
        };
        match r {
            Ok(m) => {
                self.mode = Mode::Browse;
                self.say(m, true);
                self.reload(cx);
                true
            }
            Err(e) => {
                form.error = Some(e);
                false
            }
        }
    }

    // ------------------------------------------------------------------------------------------ keys

    pub fn key_browse(&mut self, k: &Key, cx: &dyn StorePort) -> Flow {
        let sec = self.section;
        match k {
            Key::Esc => {
                if self.filtering() {
                    self.filter = Filter::default();
                    self.query.clear();
                    self.itags.clear();
                    self.sel[0] = 0;
                } else if self.section != Section::Discover {
                    self.section = Section::Discover;
                } else {
                    return Flow::Back;
                }
            }
            Key::Tab | Key::BackTab => {
                let v = self.sections();
                let at = v.iter().position(|x| *x == self.section).unwrap_or(0);
                let next = if *k == Key::Tab { (at + 1) % v.len() } else { (at + v.len() - 1) % v.len() };
                self.switch(v[next]);
            }
            Key::Up => self.move_sel(-1),
            Key::Down => self.move_sel(1),
            Key::PageUp => self.move_sel(-6),
            Key::PageDown => self.move_sel(6),
            Key::Home => self.move_sel(-1000),
            Key::End => self.move_sel(1000),
            Key::Char('c') => self.start_refresh(cx),
            Key::Char('/') if sec == Section::Discover => {
                self.searching = true;
            }
            Key::Char('f') if sec == Section::Discover => {
                self.filter.price = match self.filter.price { PriceFilter::All => PriceFilter::Free, PriceFilter::Free => PriceFilter::Paid, PriceFilter::Paid => PriceFilter::All };
                self.sel[0] = 0;
            }
            Key::Char('s') if sec == Section::Discover => self.cycle_store(cx),
            Key::Char('t') if sec == Section::Discover => {
                let order = [None, Some(Level::Official), Some(Level::Verified), Some(Level::Trusted), Some(Level::Community), Some(Level::Unsigned)];
                let at = order.iter().position(|l| *l == self.filter.level).unwrap_or(0);
                self.filter.level = order[(at + 1) % order.len()];
                self.sel[0] = 0;
            }
            Key::Char('k') if sec == Section::Discover => {
                let kinds = ["skill", "tool", "mcp", "cli", "theme"];
                self.filter.kind = match &self.filter.kind { None => Some(kinds[0].into()), Some(k) => kinds.iter().position(|x| x == k).and_then(|i| kinds.get(i + 1)).map(|s| s.to_string()) };
                self.sel[0] = 0;
            }
            Key::Char('g') if sec == Section::Discover => {
                let cats: Vec<String> = iyakki_store_model::store_core::categories(&self.items).into_iter().map(|c| c.0).take(8).collect();
                self.filter.category = match &self.filter.category { None => cats.first().cloned(), Some(c) => cats.iter().position(|x| x == c).and_then(|i| cats.get(i + 1)).cloned() };
                self.sel[0] = 0;
            }
            Key::Enter => match sec {
                Section::Discover | Section::Installed => self.open_detail(),
                Section::Publishers => {
                    if let Some(p) = iyakki_store_model::store_core::publishers(&self.items).get(self.sel[2]) {
                        self.filter = Filter { publisher: Some(p.id.clone()), ..Default::default() };
                        self.section = Section::Discover;
                        self.sel[0] = 0;
                    }
                }
                Section::Settings => self.settings_key(cx, Key::Enter),
                Section::Setup => {}
            },
            Key::Char('i') | Key::Char('u') if matches!(sec, Section::Discover | Section::Installed) => {
                let purpose = if matches!(self.current().map(|i| &i.state), Some(State::Update(_))) { Purpose::Update } else { Purpose::Install };
                if *k == Key::Char('u') && purpose != Purpose::Update {
                    self.say("There is no update for this one.", false);
                } else {
                    self.start_review(cx, purpose);
                }
            }
            Key::Char('r') if matches!(sec, Section::Discover | Section::Installed) => self.ask_remove(cx),
            Key::Char('d') if matches!(sec, Section::Discover | Section::Installed) => self.toggle_off(cx),
            Key::Char('w') if matches!(sec, Section::Discover | Section::Installed) => {
                if self.actor(cx).can_shared {
                    self.shared = !self.shared;
                    self.say(if self.shared { "New installs are for everyone." } else { "New installs are only for you." }, true);
                } else {
                    self.say("Your role installs only for you.", false);
                }
            }
            k if sec == Section::Settings => self.settings_key(cx, k.clone()),
            k if sec == Section::Discover => {
                self.org_key(k, cx);
            }
            _ => {}
        }
        Flow::Stay
    }

    pub fn ask_remove(&mut self, cx: &dyn StorePort) {
        let Some(it) = self.current().cloned() else { return };
        if !it.state.is_installed() {
            self.say("It is not installed.", false);
            return;
        }
        if matches!(it.entry.kind.as_str(), "cli") {
            self.say("Command-line tools are removed in the CLI tile.", false);
            return;
        }
        let scope = self.scope_of_installed(cx, &it.entry.kind, &it.entry.name);
        self.mode = Mode::Confirm(Ask::Remove { kind: it.entry.kind.clone(), name: it.entry.name.clone(), scope, title: it.title().to_string() });
    }

    pub fn sections(&self) -> Vec<Section> {
        if self.catalog { vec![Section::Installed, Section::Discover, Section::Publishers, Section::Setup, Section::Settings] } else { vec![Section::Installed, Section::Setup, Section::Settings] }
    }

    pub fn back_mode(&self) -> Mode {
        if self.detail.is_some() || self.idetail.is_some() { Mode::Detail } else { Mode::Browse }
    }

    pub fn switch(&mut self, s: Section) {
        let s = if self.sections().contains(&s) { s } else { Section::Installed };
        self.idetail = None;
        self.isearching = false;
        self.section = s;
        self.searching = false;
        self.detail = None;
        self.mode = Mode::Browse;
    }

    pub fn key_detail(&mut self, k: &Key, cx: &dyn StorePort) -> Flow {
        match k {
            Key::Esc | Key::Left => {
                self.detail = None;
                self.mode = Mode::Browse;
            }
            Key::Up => self.text.scroll_by(1),
            Key::Down => self.text.scroll_by(-1),
            Key::PageUp => self.text.scroll_by(8),
            Key::PageDown => self.text.scroll_by(-8),
            Key::Char('i') | Key::Char('u') => {
                let purpose = if matches!(self.current().map(|i| &i.state), Some(State::Update(_))) { Purpose::Update } else { Purpose::Install };
                // an update goes through the lifecycle layer: checked after installing, the old version put back if it fails
                let life = self.current().and_then(|it| self.lives.iter().find(|l| l.entry.kind == it.entry.kind && l.entry.name == it.entry.name && l.has_update()).map(|l| l.entry.key.clone()));
                match (purpose, life) {
                    (Purpose::Update, Some(key)) => self.start_update(cx, &key),
                    _ => self.start_review(cx, purpose),
                }
            }
            Key::Char('r') => self.ask_remove(cx),
            Key::Char('d') => self.toggle_off(cx),
            Key::Char('s') => self.next_store_for_app(cx),
            Key::Char('b') => self.buy(),
            Key::Char('l') => self.settings_key(cx, Key::Char('l')),
            Key::Char('c') => self.start_refresh(cx),
            k => {
                self.org_key(k, cx);
            }
        }
        Flow::Stay
    }

    pub fn key_review(&mut self, k: &Key, cx: &dyn StorePort) {
        let Mode::Review(rv) = &mut self.mode else { return };
        match k {
            Key::Esc | Key::Char('n') => {
                let updating = rv.plan.is_some();
                self.mode = self.back_mode();
                self.say(if updating { "Nothing was changed." } else { "Nothing was installed." }, true);
            }
            Key::Up => rv.scroll = rv.scroll.saturating_sub(1),
            Key::Down => rv.scroll += 1,
            Key::PageUp => rv.scroll = rv.scroll.saturating_sub(8),
            Key::PageDown => rv.scroll += 8,
            Key::Char('y') | Key::Enter => {
                if rv.review.can_install() {
                    let Mode::Review(rv) = std::mem::replace(&mut self.mode, Mode::Browse) else { return };
                    match rv.plan.clone() {
                        Some(plan) => {
                            self.mode = self.back_mode();
                            self.apply_plan(cx, plan);
                        }
                        None => self.do_install(cx, &rv),
                    }
                } else if rv.review.locked {
                    self.mode = Mode::Form(Form::new("Add a licence").path("File path", "", "a licence file, or leave empty to use what you copied", iyakki_uikit::filepicker::PathKind::File, &[]), FormKind::License);
                }
            }
            Key::Char('l') if rv.review.locked => {
                self.mode = Mode::Form(Form::new("Add a licence").path("File path", "", "a licence file, or leave empty to use what you copied", iyakki_uikit::filepicker::PathKind::File, &[]), FormKind::License);
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------------------------- the App

impl StoreTile {
    /// The question or form drawn over the Store, in the words it shows (F-A11Y-02): the screen reader says it once when it opens.
    pub fn dialog_title(&self) -> Option<String> {
        Some(match &self.mode {
            Mode::Browse | Mode::Detail => return None,
            Mode::Form(f, _) => f.title.clone(),
            Mode::Confirm(a) => match a {
                Ask::Remove { title, .. } => format!("Remove {title}?"),
                Ask::RemoveInstalled(e) => format!("Remove {}?", e.title),
                Ask::PinStore(..) => "Check this store's key".into(),
                Ask::RemoveSource(_) => "Remove this catalog?".into(),
                Ask::Reboot => "Restart this machine now?".into(),
                Ask::RemovePlan(_) => "Remove, and what goes with it".into(),
                Ask::UpdateAll(_) => "Update everything?".into(),
                Ask::UpdateCli(_) => "Update this command-line tool?".into(),
                Ask::Rollback { title, from, to, .. } => format!("Go back from {from} to {to} for {title}?"),
                Ask::DeleteGroup(_, name) => format!("Delete the group {name}?"),
                Ask::DeleteTag(t, _) => format!("Delete the tag {t}?"),
            },
            Mode::Review(rv) => match rv.purpose {
                Purpose::Install => "Review before installing".into(),
                Purpose::Update => "Review before updating".into(),
            },
            Mode::Edit(_) => "Edit the entry".into(),
            Mode::Menu(_) => "Menu".into(),
            Mode::Tags(_) => "Tags".into(),
            Mode::Report(_) => "Report".into(),
        })
    }

    pub fn title(&self) -> &'static str {
        "Store"
    }
    pub fn icon(&self) -> Icon {
        Icon::Store
    }
    pub fn accent(&self) -> [u8; 4] {
        ACCENT
    }
    /// KI-3947: the cursor is in the search field of the Installed page (typed letters are text there, not the page's shortcut keys).
    pub fn search_has_focus(&self) -> bool {
        self.isearching && self.section == Section::Installed && matches!(self.mode, Mode::Browse) && self.idetail.is_none()
    }

    pub fn hint(&self) -> String {
        match (&self.mode, self.section) {
            (Mode::Review(_), _) => "y install · Esc cancel · ↑↓ scroll".into(),
            (Mode::Detail, Section::Installed) => "o open · u update · b go back a version · p pin · d turn off · r remove · e title · t tags · m group · Esc back".into(),
            (Mode::Browse, Section::Installed) => "↑↓ choose · Enter details · u update · U update all · b go back · p pin · r remove · m group · t tags · e title · v group by · g organise · / search".into(),
            (Mode::Detail, _) => "i install · u update · r remove · d turn off · s other store · Esc back".into(),
            (_, Section::Settings) => "↑↓ choose · Enter change · a add · c check · Tab section".into(),
            (_, Section::Setup) => self.setup.hint(),
            _ => "↑↓ choose · Enter open · / search · s store · f t k g filter · i install · c check · Tab section".into(),
        }
    }

    pub fn help(&self) -> Vec<String> {
        [
            "Installed (the page the store opens on): everything on this system that extends it, read from the real stores. Left / Right · type (All, MCP, CLI, Skills, Apps, Extensions)      / · search      s · order (name, recently installed, size, trust)",
            "Enter · details      o · open it in the tile where it lives      d · turn off or on (store packages)      r · remove (shows what goes and what stays; its data is kept unless you choose to delete it)      u · update, when a catalog knows one (you see the new permissions before anything changes)",
            "b · go back to the previous version (one is kept)      p · pin: do not update this one      U · update all (a review first; anything that needs a decision is skipped)      c · check for updates, including the vendors of command-line tools",
            "Arranging (yours alone, never sent anywhere): m · move to a group      t · tags (Tab completes)      e · your own title (the real name always stays visible)      n · new group      v · group by None / My groups / Category / Kind / Source      g · organise menu: groups, tags, export and import      T · tags: filter, rename, merge, delete",
            "Drag an item or a group heading in My groups to move it; Shift+Up / Shift+Down reorder with the keyboard; Enter or Space on a heading folds it; on a heading e renames, k changes the colour, x deletes the group (its items stay)",
            "Tab / Shift+Tab · the pages (Discover and Publishers appear when the catalog is switched on in Settings, key g)      Up / Down / PgUp / PgDn · choose",
            "Enter · open an app's page      Esc · back, or clear the search and filters",
            "/ · search by words (name, summary, tags, publisher)      f · free or paid      t · trust level      k · type      g · category",
            "s · switch store: all stores, then each one in turn (remembered for you); on an app's page, the same app as another store lists it      a (Settings) · add a store from its portal link",
            "i · install (you see who made it, how far it is trusted and what it asks for, and confirm)      u · update      r · remove      d · turn off or on",
            "w · install only for you, or for everyone (if your role allows)      c · look for news in your catalogs (nothing is fetched otherwise)",
            "Discover can be arranged too: m move to a group · e your own title · # tags · v group by · O organise menu · T tags (Installed uses t and g for tags and the menu)",
            "On an app's page: b shows that buying is not available yet; l adds a licence you were given",
            "Settings (administrators): a add a catalog address, f add a folder or USB stick, u find sticks, o the daily check, i install from a file, t trust a publisher key",
            "Badges: Official = made by IYAKKI; Verified = identity checked by IYAKKI; Trusted = a key your administrator chose; Community = signed by someone unknown; Unsigned = anyone could have written it; Revoked = withdrawn",
            "Setup: what the system can install for itself, as tiles of apps (a tick for installed, a green dot for running, UPDATE when a newer version is out, a star for recommended). Click or press Enter on a tile for its popup: what it is, size, licence, what it needs and the buttons that make sense now (Install, Upgrade, Open, Start, Stop, Retry). Arrows move between tiles, / search, f filter (All, Installed, Not installed, Recommended, Updates), c category, a install all recommended, l installer list, PageUp / PageDown / the wheel / the scroll bar scroll. Administrators install; everyone else sees the tiles read-only.",
            "Select text with the pointer and Ctrl+C to copy it.",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    }

    pub fn take_request(&mut self) -> Option<(String, String)> {
        self.request.take()
    }

    pub fn take_host_save(&mut self) -> Option<(String, Vec<u8>)> {
        self.host_save.take()
    }

    /// Another tile (MCP, CLI, SKILLS) asked for one installed item: `installed:<kind>:<name>`.
    pub fn open_item(&mut self, item: &str, cx: &dyn StorePort) {
        // the Devices popover's "Driver help": the Drivers chip
        if item == "drivers" {
            self.on_event(&Event::Tab(226), cx);
            return;
        }
        // a stand-in program for the install jobs (tests, the screenshot tool): `launch:<exe>\n<data>`
        if let Some(rest) = item.strip_prefix("launch:") {
            if let Some((exe, data)) = rest.split_once('\n') {
                self.setup.launch = Some(iyakki_tile_api::store_qi::Launch { exe: exe.into(), data: data.into() });
            }
            return;
        }
        // the Setup tab: `setup` or `setup:<item>`, and a bare Quick install item id (the VOICE tile's "Set up Kokoro")
        if item == "setup" || item.starts_with("setup:") || iyakki_tile_api::store_qi::Item::parse(item).is_some() {
            self.switch(Section::Setup);
            self.setup.enter(cx);
            if let Some(it) = iyakki_tile_api::store_qi::Item::parse(item.strip_prefix("setup:").unwrap_or(item)) {
                self.setup.focus_item(it);
            }
            return;
        }
        // the grouped "Updates available" notice: Installed, with the Updates filter on
        if item == "updates" {
            self.switch(Section::Installed);
            self.reload(cx);
            if !self.iupdates {
                self.on_event(&Event::Tab(manage::TAB_UPDATES), cx);
            }
            return;
        }
        let Some(id) = item.strip_prefix("installed:") else { return };
        self.reload(cx);
        let keys: Vec<String> = self.lives.iter().filter(|l| l.id == id || l.entry.name == id).map(|l| l.entry.key.clone()).collect();
        if let Some(k) = keys.first() {
            self.section = Section::Installed;
            self.ifilter = None;
            self.iquery.clear();
            self.iupdates = false;
            self.itags.clear();
            self.idetail = Some(k.clone());
            self.mode = Mode::Detail;
            self.text_for = None;
        } else {
            self.say(format!("{id} is not installed any more."), false);
        }
    }

    pub fn wants_redraw(&mut self) -> bool {
        if std::mem::take(&mut self.redraw) {
            return true;
        }
        if self.section == Section::Setup && self.setup.wants_redraw() {
            return true;
        }
        if self.job.is_some() {
            self.spin += 1;
            if self.job.as_ref().is_some_and(|j| j.slot.lock().unwrap_or_else(|e| e.into_inner()).is_some()) {
                return true;
            }
            return self.spin % 6 == 0;
        }
        false
    }

    pub fn on_event(&mut self, ev: &Event, cx: &dyn StorePort) -> Flow {
        if matches!(ev, Event::Tick) {
            self.apply_job(cx);
            if matches!(self.mode, Mode::Browse) {
                self.note_pending_licence(cx);
            }
            if self.section == Section::Setup && self.setup.tick(cx) {
                self.redraw = true;
            }
            return Flow::Stay;
        }
        // the Setup tab owns its keys, clicks, wheel and scroll bar (Tab and the section tabs stay the Store's)
        if self.section == Section::Setup && matches!(self.mode, Mode::Browse) {
            if let Some(f) = self.setup.handle(ev, cx) {
                if self.setup.request.is_some() {
                    self.request = self.setup.request.take();
                }
                // a firmware pack's Install asks for the vendor's licence first; its Reboot asks "restart now?"
                if let Some(item) = self.setup.fw_ask.take() {
                    if let Some(def) = item.fw_def() {
                        self.mode = Mode::Form(
                            Form::new(&format!("{}: licence and install", def.title))
                                .path("Folder or USB stick with the files (empty: download them from the upstream repository)", "", "/media/usb/firmware  (made with restricted-firmware.sh fetch)", iyakki_uikit::filepicker::PathKind::Folder, &[])
                                .choice(&format!("{} licence (the card's Details show it; the texts are kept next to the files)", def.vendor), &["I do not accept", "I have read the licence and accept"], 0),
                            FormKind::FwPack(item),
                        );
                    }
                }
                if std::mem::take(&mut self.setup.hw_ask) {
                    let v = self.setup.hw_view.clone().unwrap_or_default();
                    let ways = ["Download (Ethernet, or any internet this computer has)", "Download through the cable, using the other computer's internet (this session only)", "Copy from a USB stick or folder (the path below)", "Use the files the other computer sent over the cable"];
                    let first = v.offers.iter().position(|o| o.ready || o.needs_click).unwrap_or(0);
                    let vendors = if v.vendors.is_empty() { "nothing is missing right now".to_string() } else { v.vendors.iter().map(|(t, c)| format!("{t}: {c}")).collect::<Vec<_>>().join("; ") };
                    self.mode = Mode::Form(
                        Form::new("Hardware firmware: licences and install")
                            .choice("What to do", &["Install the firmware listed on the card", "Remove the extra firmware"], 0)
                            .choice("Where the files come from (a Wi-Fi chip without firmware needs a cable, a stick or the other computer)", &ways, first)
                            .path("Folder or USB stick (only for the third way)", &v.stick.as_ref().map(|p| p.display().to_string()).unwrap_or_default(), "/media/usb/firmware-extra  (made by dist/scripts/firmware-notes/fetch.sh)", iyakki_uikit::filepicker::PathKind::Folder, &[])
                            .choice("NVIDIA graphics firmware, shown on its own: only for NVIDIA processors, only for open-source systems, unmodified (the card's Details say what it needs)", &["Leave it out", "Include it"], 0)
                            .choice(&format!("Licences ({vendors}). The card's Details list every file; the licence texts are kept next to the files"), &["I do not accept", "I have read the licences and accept"], 0),
                        FormKind::FwHardware,
                    );
                }
                if std::mem::take(&mut self.setup.reboot_ask) {
                    self.mode = Mode::Confirm(Ask::Reboot);
                }
                return f;
            }
        }
        // a key ends any drag in progress
        if matches!(ev, Event::Key(_)) {
            self.drag = None;
        }
        // the pointer: remembered always; in the list it also decides click or drag
        if let Event::MouseMove(x, y) = ev {
            if matches!(self.mode, Mode::Browse) && matches!(self.section, Section::Installed | Section::Discover) {
                self.pointer_move(*x, *y);
                return Flow::Stay;
            }
            self.pointer = Some((*x, *y));
        }
        if let Event::MouseUp(x, y) = ev {
            if matches!(self.mode, Mode::Browse) && matches!(self.section, Section::Installed | Section::Discover) {
                self.pointer_up(*x, *y, cx);
                return Flow::Stay;
            }
            self.drag = None;
        }
        if matches!(self.mode, Mode::Detail) && self.rating_event(ev, cx) {
            return Flow::Stay;
        }
        // the small dialogs of the management layer
        match (&self.mode, ev) {
            (Mode::Edit(_), Event::Key(k)) => {
                let k = k.clone();
                self.edit_key(&k, cx);
                return Flow::Stay;
            }
            (Mode::Edit(_), Event::Paste(t)) => {
                if let Mode::Edit(st) = &mut self.mode {
                    st.field.paste(t);
                }
                return Flow::Stay;
            }
            (Mode::Menu(_), Event::Key(k)) => {
                let k = k.clone();
                self.menu_key(&k, cx);
                return Flow::Stay;
            }
            (Mode::Tags(_), Event::Key(k)) => {
                let k = k.clone();
                self.tags_key(&k);
                return Flow::Stay;
            }
            (Mode::Edit(_) | Mode::Menu(_) | Mode::Tags(_), Event::Tab(n)) => {
                self.dialog_click(*n, cx);
                return Flow::Stay;
            }
            (Mode::Edit(_) | Mode::Menu(_) | Mode::Tags(_), _) => return Flow::Stay,
            (Mode::Report(_), Event::Key(_)) => {
                self.mode = self.back_mode();
                return Flow::Stay;
            }
            (Mode::Report(_), _) => return Flow::Stay,
            (Mode::Confirm(Ask::RemovePlan(_)), Event::Key(k)) => {
                let k = k.clone();
                self.remove_key(&k, cx);
                return Flow::Stay;
            }
            (Mode::Confirm(Ask::RemovePlan(_)), Event::Paste(t)) => {
                if let Mode::Confirm(Ask::RemovePlan(ui)) = &mut self.mode {
                    if let Some(f) = &mut ui.typing {
                        f.paste(t);
                    }
                }
                return Flow::Stay;
            }
            _ => {}
        }
        // dialogs own the keyboard
        if let Mode::Form(form, kind) = &mut self.mode {
            match form.handle_event(ev) {
                FormEvent::Cancel => self.mode = Mode::Browse,
                FormEvent::Submit => {
                    let mut f = std::mem::replace(form, Form::new(""));
                    let k = std::mem::replace(kind, FormKind::TrustKey);
                    let keep_going = !self.submit_form(cx, &mut f, &k);
                    if keep_going {
                        self.mode = Mode::Form(f, k);
                    }
                }
                _ => {}
            }
            return Flow::Stay;
        }
        if let Mode::Confirm(ask) = &self.mode {
            if let Event::Key(k) = ev {
                if *k == Key::Char('y') {
                    match ask {
                        Ask::UpdateCli(plan) => {
                            let plan = (**plan).clone();
                            self.mode = self.back_mode();
                            self.apply_plan(cx, plan);
                        }
                        Ask::UpdateAll(_) => {
                            self.mode = self.back_mode();
                            self.run_update_all(cx);
                        }
                        Ask::Rollback { key, .. } => {
                            let key = key.clone();
                            self.mode = self.back_mode();
                            self.do_rollback(cx, &key);
                        }
                        Ask::RemovePlan(_) => {}
                        Ask::DeleteGroup(id, name) => {
                            let (id, name) = (id.clone(), name.clone());
                            self.mode = Mode::Browse;
                            match self.org.delete_group(&id) {
                                Ok(n) => {
                                    self.org_save();
                                    self.say(format!("Group “{name}” deleted; its {n} item(s) are now Ungrouped."), true);
                                }
                                Err(e) => self.say(e, false),
                            }
                            self.on_head = None;
                        }
                        Ask::DeleteTag(t, _) => {
                            let t = t.clone();
                            let n = self.org.delete_tag(&t);
                            self.itags.retain(|x| *x != t);
                            self.org_save();
                            self.say(format!("Tag “{t}” deleted from {n} item(s)."), true);
                            self.mode = Mode::Tags(Box::new(TagsState { sel: 0 }));
                        }
                        Ask::Remove { kind, name, scope, title } => {
                            let (kind, name, scope, title) = (kind.clone(), name.clone(), scope.clone(), title.clone());
                            self.mode = self.back_mode();
                            self.do_remove(cx, &kind, &name, &scope, &title);
                            if self.current().is_none_or(|i| !i.state.is_installed()) {
                                self.detail = None;
                                self.mode = Mode::Browse;
                            }
                        }
                        Ask::RemoveInstalled(e) => {
                            let e = (**e).clone();
                            self.mode = self.back_mode();
                            match self.store.remove_installed(&cx.policy(), &cx.user(), &e) {
                                Ok(m) => {
                                    cx.record("store.remove", &format!("{} {}", e.kind, e.name));
                                    self.say(m, true);
                                    self.idetail = None;
                                    self.mode = Mode::Browse;
                                }
                                Err(m) => self.say(m, false),
                            }
                            self.reload(cx);
                            let n = self.count();
                            self.sel[1] = self.sel[1].min(n.saturating_sub(1));
                        }
                        Ask::PinStore(p, name) => {
                            let (p, name) = ((**p).clone(), name.clone());
                            self.mode = Mode::Browse;
                            match self.store.pin_probed(&self.actor(cx), &name, &p, &p.fingerprint) {
                                Ok(_) => {
                                    cx.record("store.pin", &format!("{} {}", p.url, p.fingerprint));
                                    self.say("Store added with its key pinned. Press c to fetch it, then switch stores with s in Discover.", true);
                                }
                                Err(e) => self.say(e, false),
                            }
                            self.reload(cx);
                        }
                        Ask::Reboot => {
                            self.mode = Mode::Browse;
                            match self.setup.reboot_now(cx) {
                                Ok(m) => self.say(m, true),
                                Err(e) => self.say(e, false),
                            }
                        }
                        Ask::RemoveSource(id) => {
                            let id = id.clone();
                            let r = self.store.remove_source(&self.actor(cx), &id);
                            self.mode = Mode::Browse;
                            match r {
                                Ok(()) => self.say("Catalog removed.", true),
                                Err(e) => self.say(e, false),
                            }
                            self.reload(cx);
                        }
                    }
                } else {
                    self.mode = self.back_mode();
                }
            }
            return Flow::Stay;
        }
        if matches!(self.mode, Mode::Review(_)) {
            if let Event::Key(k) = ev {
                let k = k.clone();
                self.key_review(&k, cx);
            }
            return Flow::Stay;
        }
        if self.section == Section::Installed && matches!(self.mode, Mode::Browse | Mode::Detail) {
            if let Some(f) = self.handle_installed(ev, cx) {
                return f;
            }
        }
        // pointer: the detail text can be selected and copied
        if matches!(self.mode, Mode::Detail) && self.text.handle(ev) {
            return Flow::Stay;
        }
        match ev {
            Event::Tab(n) if *n < SECTIONS.len() => {
                self.switch(SECTIONS[*n].0);
                return Flow::Stay;
            }
            Event::Tab(n) if (306..307).contains(n) => {
                self.start_refresh(cx);
                return Flow::Stay;
            }
            Event::Tab(manage::TAB_VIEW) if self.section == Section::Discover => {
                let v = self.iview.next();
                self.set_view(v);
                return Flow::Stay;
            }
            Event::Tab(manage::TAB_TAGS) if self.section == Section::Discover => {
                self.mode = Mode::Tags(Box::new(TagsState { sel: 0 }));
                return Flow::Stay;
            }
            Event::Tab(n) if (manage::TAB_TAG_CHIP..manage::TAB_TAG_CHIP + 200).contains(n) && self.section == Section::Discover => {
                if let Some((t, _)) = self.org.all_tags().get(*n - manage::TAB_TAG_CHIP).cloned() {
                    self.toggle_tag_filter(&t);
                }
                return Flow::Stay;
            }
            Event::Tab(n) if (manage::TAB_HEAD..manage::TAB_HEAD + 200).contains(n) && self.section == Section::Discover && matches!(self.mode, Mode::Browse) => {
                self.press(Press::Head(*n - manage::TAB_HEAD), cx);
                return Flow::Stay;
            }
            Event::Tab(n) if (200..210).contains(n) => {
                match n - 200 {
                    0 => self.filter.price = match self.filter.price { PriceFilter::All => PriceFilter::Free, PriceFilter::Free => PriceFilter::Paid, PriceFilter::Paid => PriceFilter::All },
                    1 => return self.key_browse(&Key::Char('t'), cx),
                    5 => {
                        if matches!(self.mode, Mode::Detail) { self.next_store_for_app(cx) } else { self.cycle_store(cx) }
                        return Flow::Stay;
                    }
                    2 => return self.key_browse(&Key::Char('k'), cx),
                    3 => return self.key_browse(&Key::Char('g'), cx),
                    _ => {
                        self.filter = Filter::default();
                        self.query.clear();
                    }
                }
                self.sel[0] = 0;
                return Flow::Stay;
            }
            Event::Tab(n) if (300..312).contains(n) => {
                let key = match n - 300 {
                    0 => Key::Char('i'),
                    1 => Key::Char('u'),
                    2 => Key::Char('r'),
                    3 => Key::Char('d'),
                    4 => Key::Char('b'),
                    5 => Key::Char('l'),
                    6 => Key::Char('c'),
                    _ => Key::Esc,
                };
                return if matches!(self.mode, Mode::Detail) { self.key_detail(&key, cx) } else { self.key_browse(&key, cx) };
            }
            Event::Row(i) => {
                match self.section {
                    Section::Discover if matches!(self.mode, Mode::Browse) => self.press(Press::Item(*i), cx),
                    Section::Discover | Section::Installed => {
                        self.sel[self.section as usize] = *i;
                        self.open_detail();
                    }
                    _ => self.sel[self.section as usize] = *i,
                }
                return Flow::Stay;
            }
            Event::Scroll(d) => {
                if matches!(self.mode, Mode::Detail) {
                    self.text.scroll_by(*d * 3);
                } else {
                    self.move_sel(-*d);
                }
                return Flow::Stay;
            }
            Event::Focus(_) | Event::FocusAt(..) if self.section == Section::Discover && matches!(self.mode, Mode::Browse) => {
                self.searching = true;
                if let Event::FocusAt(_, x) = ev {
                    self.query.click(*x);
                }
                return Flow::Stay;
            }
            Event::Paste(t) if self.searching => {
                self.query.paste(t);
                self.filter.query = self.query.value.clone();
                self.sel[0] = 0;
                return Flow::Stay;
            }
            _ => {}
        }
        let Event::Key(k) = ev else { return Flow::Stay };
        if self.searching {
            match k {
                Key::Enter => self.searching = false,
                Key::Esc => {
                    self.query.clear();
                    self.filter.query.clear();
                    self.searching = false;
                }
                Key::Up => self.move_sel(-1),
                Key::Down => self.move_sel(1),
                other => {
                    self.query.handle(other);
                    self.filter.query = self.query.value.clone();
                    self.sel[0] = 0;
                }
            }
            return Flow::Stay;
        }
        if matches!(self.mode, Mode::Detail) {
            return self.key_detail(k, cx);
        }
        self.key_browse(k, cx)
    }

    pub fn draw(&mut self, g: &mut Gfx, area: R, s: f32, cx: &dyn StorePort, tick: u64) {
        self.apply_job(cx);
        self.tip = None;
        let x = area.x + 24.0 * s;
        let w = area.w - 48.0 * s;
        let mut y = area.y + 10.0 * s;
        // sections
        let tabs: Vec<(String, Event)> = self
            .sections()
            .iter()
            .map(|sec| {
                let i = SECTIONS.iter().position(|x| x.0 == *sec).unwrap_or(0);
                let name = SECTIONS[i].1;
                let n = if *sec == Section::Installed {
                    let u = self.inst.iter().filter(|e| matches!(e.status, Status::Update(_))).count();
                    if u > 0 { format!("{name} ({u} update{})", if u == 1 { "" } else { "s" }) } else { name.to_string() }
                } else {
                    name.to_string()
                };
                (n, Event::Tab(i))
            })
            .collect();
        let selected = self.sections().iter().position(|x| *x == self.section).unwrap_or(0);
        let sw = fx::tab_strip(g, x, y, s, w, &tabs, selected, ACCENT);
        let check = "Check (c)";
        let cw = g.text_width(13.0 * s, check, Face::Bold) + 13.0 * 1.7 * s;
        let mut right = x + w;
        if self.section != Section::Setup && x + w - cw > x + sw + 12.0 * s {
            g.button(x + w - cw, y, 13.0 * s, check, ACCENT, Event::Tab(306));
            right = x + w - cw - 8.0 * s;
        }
        let n_up = self.lives.iter().filter(|l| l.has_update()).count();
        if self.section == Section::Installed && n_up > 0 && matches!(self.mode, Mode::Browse) && self.idetail.is_none() {
            let label = format!("Update all {n_up} (U)");
            let uw = g.text_width(13.0 * s, &label, Face::Bold) + 13.0 * 1.7 * s;
            if right - uw > x + sw + 12.0 * s {
                g.button(right - uw, y, 13.0 * s, &label, OK, Event::Tab(manage::TAB_UPDATE_ALL));
            }
        }
        y += 40.0 * s;
        if let Some(j) = &self.job {
            let dots = ".".repeat(1 + (tick / 10 % 3) as usize);
            let now = j.progress.as_ref().map(|p| p.lock().unwrap_or_else(|e| e.into_inner()).clone()).filter(|p| !p.is_empty() && *p != j.label);
            let line = format!("{}{}{}", j.label.trim_end_matches('…'), dots, now.map(|n| format!(" {n}")).unwrap_or_default());
            fx::status_line(g, x, y, w, s, &line, true);
            y += 24.0 * s;
        } else if let Some((m, ok)) = &self.status {
            let m = g.fit(13.0 * s, m, Face::Sans, w - 30.0 * s);
            fx::status_line(g, x, y, w, s, &m, *ok);
            y += 24.0 * s;
        }
        let body = R::new(x, y, w, (area.y + area.h - y - 6.0 * s).max(40.0 * s));
        match (&self.mode, self.section) {
            (Mode::Detail, Section::Installed) => self.render_inst_detail(g, body, s, cx),
            (Mode::Detail, _) => self.render_detail(g, body, s, cx, tick),
            (_, Section::Discover) => self.render_discover(g, body, s, tick),
            (_, Section::Installed) => self.render_installed(g, body, s, tick),
            (_, Section::Publishers) => self.render_publishers(g, body, s),
            (_, Section::Settings) => self.render_settings(g, body, s, cx),
            (_, Section::Setup) => self.setup.render(g, body, s, cx, tick),
        }
        match &self.mode {
            Mode::Form(f, _) => f.render(g, area, s, ACCENT, blink(tick)),
            Mode::Confirm(Ask::Remove { title, .. }) => render_confirm(g, area, s, &format!("Remove “{title}”?"), "Remove"),
            Mode::Confirm(Ask::PinStore(p, name)) => render_pin_confirm(g, area, s, p, name),
            Mode::Confirm(Ask::RemoveSource(_)) => render_confirm(g, area, s, "Remove this catalog?", "Remove"),
            Mode::Confirm(Ask::Reboot) => render_confirm(g, area, s, "Restart this machine now?", "Restart"),
            Mode::Confirm(Ask::RemoveInstalled(e)) => render_confirm(g, area, s, &format!("Remove “{}”?", e.title), "Remove"),
            Mode::Confirm(Ask::RemovePlan(ui)) => manage::render_remove(g, area, s, ui, tick),
            Mode::Confirm(Ask::UpdateAll(rows)) => manage::render_update_all(g, area, s, rows),
            Mode::Confirm(Ask::UpdateCli(plan)) => manage::render_update_cli(g, area, s, plan),
            Mode::Confirm(Ask::Rollback { title, from, to, .. }) => render_confirm(g, area, s, &format!("Go back from {from} to {to} for “{title}”? It will be pinned at {to}."), "Go back"),
            Mode::Confirm(Ask::DeleteGroup(_, name)) => render_confirm(g, area, s, &format!("Delete the group “{name}”? Its items become Ungrouped."), "Delete group"),
            Mode::Confirm(Ask::DeleteTag(t, n)) => render_confirm(g, area, s, &format!("Delete the tag “{t}” from {n} item(s)?"), "Delete tag"),
            Mode::Edit(st) => self.render_edit(g, area, s, st, tick),
            Mode::Menu(m) => self.render_menu(g, area, s, m),
            Mode::Tags(t) => self.render_tags(g, area, s, t),
            Mode::Report(rep) => manage::render_report(g, area, s, rep),
            Mode::Review(rv) => {
                let (review, scroll) = (rv.review.clone(), rv.scroll);
                let top = rv.purpose;
                let plan = rv.plan.clone();
                let sc = self.render_review(g, area, s, &review, scroll, top, plan.as_ref());
                if let Mode::Review(rv) = &mut self.mode {
                    rv.scroll = sc;
                }
            }
            _ => {}
        }
        if let Some((tx, ty, text)) = self.tip.clone() {
            let lines = g.wrap(12.0 * s, &text, Face::Sans, 280.0 * s);
            let tw = lines.iter().map(|l| g.text_width(12.0 * s, l, Face::Sans)).fold(0.0, f32::max) + 20.0 * s;
            let th = lines.len() as f32 * 16.0 * s + 14.0 * s;
            let tx = tx.min(area.x + area.w - tw - 8.0 * s).max(area.x + 4.0 * s);
            let ty = ty.min(area.y + area.h - th - 4.0 * s);
            g.rrect(tx, ty, tw, th, 8.0 * s, fx::PANEL);
            g.rrect_outline(tx, ty, tw, th, 8.0 * s, 1.0, ACCENT);
            for (i, l) in lines.iter().enumerate() {
                g.text(tx + 10.0 * s, ty + 7.0 * s + i as f32 * 16.0 * s, 12.0 * s, TEXT, l, Face::Sans);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------- drawing

impl StoreTile {
    pub fn icon_tile(&mut self, g: &mut Gfx, x: f32, y: f32, d: f32, s: f32, it: &Item) {
        let c = kind_color(&it.entry.kind);
        if let Some(bytes) = it.entry.meta.icon.as_ref().and_then(|i| i.bytes()) {
            let id = it.entry.sha256.bytes().take(8).fold(0u64, |a, b| a * 31 + b as u64) ^ bytes.len() as u64;
            if let Ok(r) = self.pics.draw_bytes(g, id, &bytes, d, s) {
                let k = d / r.pm.width().max(1) as f32 * r.k.max(0.01) / r.k.max(0.01);
                let paint = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..tiny_skia::PixmapPaint::default() };
                g.rrect(x, y, d, d, d * 0.22, fx::WELL);
                g.pm_mut().draw_pixmap(0, 0, r.pm.as_ref().as_ref(), &paint, tiny_skia::Transform::from_translate(x, y).pre_scale(k, k), None);
                return;
            }
        }
        g.rrect(x, y, d, d, d * 0.22, fx::over(fx::WELL, fx::with_alpha(c, 70)));
        g.rrect_outline(x, y, d, d, d * 0.22, 1.2, fx::with_alpha(c, 200));
        let letter: String = it.title().chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
        let sz = d * 0.5;
        let lw = g.text_width(sz, &letter, Face::Bold);
        g.text(x + (d - lw) / 2.0, y + (d - g.line_height(sz, Face::Bold)) / 2.0, sz, fx::readable(c, fx::WELL, 4.5), &letter, Face::Bold);
    }

    pub fn item_row(&mut self, g: &mut Gfx, r: R, s: f32, idx: usize, ordinal: usize, selected: bool) {
        let it = self.items[idx].clone();
        let hot = g.hovered(r);
        fx::row_at(g, r.x, r.y, r.w, r.h, 12.0 * s, selected, hot, ACCENT);
        let okey = iyakki_store_model::store_organize::item_key(&it.entry.kind, &it.entry.name);
        let shown = self.org.display_title(&okey, it.title()).to_string();
        let aliased = shown != it.title();
        g.hit(r, Event::Row(ordinal), &format!("{} {}", shown, it.state.label()));
        let d = r.h - 16.0 * s;
        self.icon_tile(g, r.x + 10.0 * s, r.y + 8.0 * s, d, s, &it);
        let tx = r.x + 10.0 * s + d + 12.0 * s;
        // the right side: price and state
        let mut rx = r.x + r.w - 10.0 * s;
        let state = match &it.state {
            State::Available => None,
            other => Some(other.label()),
        };
        if let Some(label) = state {
            let col = match &it.state { State::Installed => OK, State::Update(_) => ACCENT, State::Locked => AMBER, State::Demo => rgb(255, 120, 200), State::Revoked => ERR, _ => MUTED };
            let tw = g.text_width(12.0 * s, &label, Face::Bold) + 17.0 * s;
            rx -= tw;
            fx::chip(g, rx, r.y + (r.h - 22.8 * s) / 2.0, s, &label, col, matches!(it.state, State::Update(_)));
            rx -= 8.0 * s;
        }
        let price = it.entry.meta.pricing.label();
        let pw = g.text_width(12.0 * s, &price, Face::Bold) + 17.0 * s;
        if rx - pw > tx + 160.0 * s {
            rx -= pw;
            fx::chip(g, rx, r.y + (r.h - 22.8 * s) / 2.0, s, &price, price_color(&it), false);
            rx -= 8.0 * s;
        }
        let room = (rx - tx - 6.0 * s).max(40.0 * s);
        // line 1: the title and the badge
        let mut tip = self.tip.take();
        let bw = 74.0 * s + 8.0 * s;
        let title = g.fit(16.0 * s, &shown, Face::Bold, (room - bw).max(60.0 * s));
        let tw = g.text_width(16.0 * s, &title, Face::Bold);
        g.text(tx, r.y + 7.0 * s, 16.0 * s, TEXT, &title, Face::Bold);
        let mut bx = tx + tw + 10.0 * s;
        if tx + tw + 8.0 * s + 60.0 * s < tx + room {
            bx += badge(g, bx, r.y + 6.0 * s, s, it.verdict.level, &mut tip) + 6.0 * s;
        }
        for t in self.org.tags_of(&okey).iter().take(3) {
            let lbl = format!("#{t}");
            let w = g.text_width(12.0 * s, &lbl, Face::Bold) + 17.0 * s;
            if bx + w >= tx + room {
                break;
            }
            bx += fx::chip(g, bx, r.y + 6.0 * s, s, &lbl, rgb(150, 200, 255), self.itags.contains(t)) + 6.0 * s;
        }
        self.tip = tip;
        // line 2: who and what (and the real name when a title of the person's own is shown)
        let line = g.fit(12.0 * s, &self.item_sub(&it, aliased), Face::Sans, room);
        g.text(tx, r.y + r.h - 8.0 * s - g.line_height(12.0 * s, Face::Sans), 12.0 * s, MUTED, &line, Face::Sans);
    }

    pub fn list_rows(&mut self, g: &mut Gfx, body: R, s: f32, rows: &[Row], sec: usize) {
        let (ih, hh) = (58.0 * s, 28.0 * s);
        if sec == 0 {
            self.zones.clear();
        }
        let heights: Vec<f32> = rows.iter().map(|r| if matches!(r, Row::Head(_)) { hh } else if matches!(r, Row::Group(_)) { 34.0 * s } else { ih + 4.0 * s }).collect();
        let sel_ord = self.sel[sec];
        let sel_row = rows.iter().enumerate().filter(|(_, r)| matches!(r, Row::Item(_))).nth(sel_ord).map(|(i, _)| i).unwrap_or(0);
        let mut first = self.first[sec].min(rows.len().saturating_sub(1));
        if sel_row < first {
            first = sel_row;
            // show the heading above the first item if there is one
            if first > 0 && matches!(rows[first - 1], Row::Head(_) | Row::Group(_)) {
                first -= 1;
            }
        }
        while first < sel_row && heights[first..=sel_row].iter().sum::<f32>() > body.h {
            first += 1;
        }
        self.first[sec] = first;
        let mut y = body.y;
        let mut ordinal = rows.iter().take(first).filter(|r| matches!(r, Row::Item(_))).count();
        let mut head_idx = rows.iter().take(first).filter(|r| matches!(r, Row::Group(_))).count();
        let mut group_now: Option<Option<String>> = rows.iter().take(first).rev().find_map(|r| if let Row::Group(h) = r { Some(if h.kind == manage::HeadKind::Group { h.id.clone() } else { None }) } else { None });
        let grouped = self.iview == View::Groups && sec == 0;
        let dragging = self.drag.as_ref().is_some_and(|d| d.active);
        let drop_at = if dragging { self.pointer } else { None };
        let mut shown = 0;
        for (i, row) in rows.iter().enumerate().skip(first) {
            if y + heights[i] > body.y + body.h + 0.5 {
                break;
            }
            match row {
                Row::Head(t) => {
                    fx::section_title(g, body.x, y + 4.0 * s, body.w, s, t, ACCENT);
                }
                Row::Group(h) => {
                    let rect = R::new(body.x, y, body.w, 30.0 * s);
                    let dropping = grouped && h.kind != manage::HeadKind::Plain && drop_at.is_some_and(|(px, py)| rect.contains(px, py));
                    manage::render_head(g, rect, s, h, head_idx, false, dropping, dragging);
                    let grp = if h.kind == manage::HeadKind::Group { h.id.clone() } else { None };
                    group_now = Some(grp.clone());
                    if grouped {
                        self.zones.push(Zone { rect, what: manage::ZoneKind::Head { group: grp, kind: h.kind } });
                    }
                    head_idx += 1;
                }
                Row::Item(idx) => {
                    let inset = if grouped { 16.0 * s } else { 0.0 };
                    let rr = R::new(body.x + inset, y, body.w - inset, ih);
                    self.item_row(g, rr, s, *idx, ordinal, ordinal == sel_ord);
                    if grouped {
                        let k = iyakki_store_model::store_organize::item_key(&self.items[*idx].entry.kind, &self.items[*idx].entry.name);
                        self.zones.push(Zone { rect: rr, what: manage::ZoneKind::Item { key: k, group: group_now.clone().unwrap_or(None) } });
                        if let Some((_, py)) = drop_at.filter(|(px, py)| rr.contains(*px, *py)) {
                            let ly = if (py as f32) < rr.y + rr.h / 2.0 { rr.y - 2.0 * s } else { rr.y + rr.h + 1.0 * s };
                            g.rect(rr.x, ly, rr.w, 3.0 * s, ACCENT);
                        }
                    }
                    ordinal += 1;
                }
            }
            y += heights[i];
            shown += 1;
        }
        if shown < rows.len() {
            let total = rows.iter().filter(|r| matches!(r, Row::Item(_))).count();
            fx::scrollbar(g, R::new(body.x + body.w - 6.0 * s, body.y, 4.0 * s, body.h), s, first, shown, rows.len().max(total), ACCENT);
        }
        if let (Some(d), Some(at), true) = (&self.drag, self.pointer, sec == 0) {
            if d.active {
                manage::render_ghost(g, s, at, &d.label);
            }
        }
    }

    pub fn filter_chips(&mut self, g: &mut Gfx, x: f32, y: f32, w: f32, s: f32) -> f32 {
        let f = &self.filter;
        let mut chips: Vec<(String, bool, usize)> = Vec::new();
        if !self.store_choices().is_empty() {
            chips.push((format!("Store: {} (s)", self.store_label()), !self.store_pick.is_empty(), 205));
        }
        chips.extend(vec![
            (format!("Price: {}", match f.price { PriceFilter::All => "any", PriceFilter::Free => "free", PriceFilter::Paid => "paid" }), f.price != PriceFilter::All, 200),
            (format!("Trust: {}", f.level.map_or("any", |l| l.label())), f.level.is_some(), 201),
            (format!("Type: {}", f.kind.as_deref().map_or("any", |k| kind_label(k))), f.kind.is_some(), 202),
            (format!("Category: {}", f.category.as_deref().unwrap_or("any")), f.category.is_some(), 203),
            (format!("Group by: {} (v)", self.iview.label()), self.iview != View::Flat, manage::TAB_VIEW),
            (if self.itags.is_empty() { "Tags (T)".to_string() } else { format!("Tags: {} (T)", self.itags.join(", ")) }, !self.itags.is_empty(), manage::TAB_TAGS),
        ]);
        let mut cx_ = x;
        let mut cy = y;
        let lh = 12.0 * s * 1.9;
        for (label, on, ev) in chips {
            let cw = g.text_width(12.0 * s, &label, Face::Bold) + 17.0 * s;
            if cx_ + cw > x + w {
                cx_ = x;
                cy += lh + 6.0 * s;
            }
            let r = R::new(cx_, cy, cw, lh);
            fx::chip(g, cx_, cy, s, &label, ACCENT, on);
            g.hit(r, Event::Tab(ev), &label);
            cx_ += cw + 8.0 * s;
        }
        if self.filtering() {
            let label = "Clear (Esc)";
            let cw = g.text_width(12.0 * s, label, Face::Bold) + 17.0 * s;
            if cx_ + cw > x + w {
                cx_ = x;
                cy += lh + 6.0 * s;
            }
            fx::chip(g, cx_, cy, s, label, ERR, false);
            g.hit(R::new(cx_, cy, cw, lh), Event::Tab(204), label);
        }
        cy + lh - y
    }

    pub fn render_discover(&mut self, g: &mut Gfx, body: R, s: f32, tick: u64) {
        let (x, mut y, w) = (body.x, body.y, body.w);
        let sr = R::new(x, y, (w * 0.42).clamp_safe(200.0 * s, 420.0 * s), 36.0 * s);
        self.query.render(g, sr, self.searching && matches!(self.mode, Mode::Browse), s, blink(tick), Face::Sans, SEARCH_ID);
        let chips_x = sr.x + sr.w + 14.0 * s;
        let ch = self.filter_chips(g, chips_x, y + 2.0 * s, (x + w - chips_x).max(100.0 * s), s);
        y += (36.0 * s).max(ch + 4.0 * s) + 8.0 * s;
        let tags = self.org.all_tags();
        if !tags.is_empty() {
            let lh = 12.0 * s * 1.9;
            let mut tx = x;
            for (i, (t, n)) in tags.iter().take(12).enumerate() {
                let label = format!("#{t} {n}");
                let cw = g.text_width(12.0 * s, &label, Face::Bold) + 17.0 * s;
                if tx + cw > x + w {
                    break;
                }
                fx::chip(g, tx, y, s, &label, rgb(150, 200, 255), self.itags.contains(t));
                g.hit(R::new(tx, y, cw, lh), Event::Tab(manage::TAB_TAG_CHIP + i), &format!("tag {t}"));
                tx += cw + 6.0 * s;
            }
            y += lh + 8.0 * s;
        }
        let rows = self.discover_rows();
        let items_n = rows.iter().filter(|r| matches!(r, Row::Item(_))).count();
        if items_n == 0 {
            fx::empty_state(g, R::new(x, y, w, (body.y + body.h - y).max(120.0 * s)), s, Icon::Store, "Nothing matches", "Clear the search or the filters with Esc. Only the catalogs on this device are searched; press c to look for news in the ones you added.", ACCENT);
            return;
        }
        self.sel[0] = self.sel[0].min(items_n - 1);
        self.list_rows(g, R::new(x, y, w, (body.y + body.h - y).max(60.0 * s)), s, &rows, 0);
    }

    pub fn render_publishers(&mut self, g: &mut Gfx, body: R, s: f32) {
        let ps = iyakki_store_model::store_core::publishers(&self.items);
        if ps.is_empty() {
            fx::empty_state(g, body, s, Icon::Users, "No publishers yet", "Publishers appear when a catalog lists their apps.", ACCENT);
            return;
        }
        self.sel[2] = self.sel[2].min(ps.len() - 1);
        let rh = 54.0 * s;
        let fit = ((body.h / (rh + 6.0 * s)).floor() as usize).max(1);
        let first = self.sel[2].saturating_sub(fit - 1);
        let mut y = body.y;
        for (i, p) in ps.iter().enumerate().skip(first).take(fit) {
            let r = R::new(body.x, y, body.w, rh);
            fx::row_at(g, r.x, r.y, r.w, r.h, 12.0 * s, i == self.sel[2], g.hovered(r), ACCENT);
            g.hit(r, Event::Row(i), &p.name);
            let mut tip = self.tip.take();
            let name = g.fit(16.0 * s, &p.name, Face::Bold, r.w * 0.4);
            let nw = g.text_width(16.0 * s, &name, Face::Bold);
            g.text(r.x + 16.0 * s, r.y + 8.0 * s, 16.0 * s, TEXT, &name, Face::Bold);
            badge(g, r.x + 26.0 * s + nw, r.y + 7.0 * s, s, p.level, &mut tip);
            self.tip = tip;
            let sub = g.fit(12.0 * s, &format!("{} app{} · {}", p.apps, if p.apps == 1 { "" } else { "s" }, if p.url.is_empty() { p.id.clone() } else { p.url.clone() }), Face::Sans, r.w - 40.0 * s);
            g.text(r.x + 16.0 * s, r.y + rh - 8.0 * s - g.line_height(12.0 * s, Face::Sans), 12.0 * s, MUTED, &sub, Face::Sans);
            y += rh + 6.0 * s;
        }
    }

    pub fn render_settings(&mut self, g: &mut Gfx, body: R, s: f32, cx: &dyn StorePort) {
        let rows = self.settings_rows(Some(cx));
        self.sel[3] = self.sel[3].min(rows.len().saturating_sub(1));
        let rh = 46.0 * s;
        let fit = ((body.h / (rh + 4.0 * s)).floor() as usize).max(1);
        let first = self.sel[3].saturating_sub(fit - 1);
        let mut y = body.y;
        for (i, (label, value, key, col)) in rows.iter().enumerate().skip(first).take(fit) {
            let r = R::new(body.x, y, body.w, rh);
            fx::row_at(g, r.x, r.y, r.w, r.h, 12.0 * s, i == self.sel[3], g.hovered(r), ACCENT);
            g.hit(r, Event::Row(i), label);
            let l = g.fit(15.0 * s, label, Face::Bold, r.w * 0.5);
            g.text(r.x + 16.0 * s, r.y + 6.0 * s, 15.0 * s, *col, &l, Face::Bold);
            let v = g.fit(12.0 * s, value, Face::Sans, r.w - 36.0 * s);
            g.text(r.x + 16.0 * s, r.y + rh - 8.0 * s - g.line_height(12.0 * s, Face::Sans), 12.0 * s, MUTED, &v, Face::Sans);
            let _ = key;
            y += rh + 4.0 * s;
        }
        if !self.can_change_settings(cx) {
            let note = g.fit(12.0 * s, "You can look, but only administrators change these settings.", Face::Sans, body.w);
            g.text(body.x, body.y + body.h - 16.0 * s, 12.0 * s, DIM, &note, Face::Sans);
        }
    }

    pub fn rebuild_text(&mut self, it: &Item, cx: &dyn StorePort) {
        let others = self.also_in(it);
        let key = (it.entry.kind.clone(), it.entry.name.clone(), format!("{}|{}|{}", it.entry.version, it.source, others.iter().map(|o| format!("{}={}", o.0, o.2)).collect::<Vec<_>>().join(",")));
        if self.text_for.as_ref() == Some(&key) {
            return;
        }
        self.text_for = Some(key);
        self.text.clear();
        let m = &it.entry.meta;
        let user = &cx.user();
        let push = |t: &mut ScrollLog, s: &str, c: [u8; 4]| t.push(s.to_string(), c);
        let para = |t: &mut ScrollLog, text: &str, c: [u8; 4]| {
            for l in text.lines() {
                t.push(l.trim_end().to_string(), c);
            }
        };
        if !m.summary.is_empty() {
            push(&mut self.text, &m.summary, TEXT);
        }
        if !m.description.is_empty() {
            push(&mut self.text, "", TEXT);
            para(&mut self.text, &m.description, MUTED);
        }
        push(&mut self.text, "", TEXT);
        push(&mut self.text, "WHAT IT CAN DO", ACCENT);
        let perms: Vec<String> = m.permissions.iter().filter_map(|p| cx.facts().permission_words(p, user)).collect();
        if perms.is_empty() {
            push(&mut self.text, if it.entry.kind == "skill" { "Nothing: a skill is text the assistant reads. It runs nothing and asks for no access." } else { "No extra access is listed." }, MUTED);
        }
        for p in perms {
            push(&mut self.text, &format!("• {p}"), AMBER);
        }
        push(&mut self.text, "(This is what the catalog says. The install review reads the package itself and shows what it really asks for.)", DIM);
        if !m.changelog.is_empty() {
            push(&mut self.text, "", TEXT);
            push(&mut self.text, "WHAT'S NEW", ACCENT);
            para(&mut self.text, &m.changelog, MUTED);
        }
        push(&mut self.text, "", TEXT);
        push(&mut self.text, "DETAILS", ACCENT);
        let e = &it.entry;
        for (k, v) in [
            ("Type", kind_label(&e.kind).to_string()),
            ("Licence", if e.license.is_empty() { "see the maker".into() } else { format!("{}{}", e.license, if permissive(&e.license) { " (permissive)" } else { "" }) }),
            ("Size", size_text(e.size)),
            ("Catalog", it.source_name.clone()),
            ("Also in", others.iter().map(|o| format!("{} {}", o.1, o.2)).collect::<Vec<_>>().join(", ")),
            ("Support", m.support_url.clone()),
            ("Source", m.source_url.clone()),
            ("Needs IYAKKI", m.min_version.clone()),
            ("Depends on", m.dependencies.iter().map(|d| d.name.clone()).collect::<Vec<_>>().join(", ")),
            ("Hash", e.sha256.chars().take(24).collect()),
        ] {
            if !v.is_empty() {
                push(&mut self.text, &format!("{k}: {v}"), MUTED);
            }
        }
        // start at the top
        self.text.scroll = usize::MAX / 4;
    }

    pub fn render_detail(&mut self, g: &mut Gfx, body: R, s: f32, cx: &dyn StorePort, tick: u64) {
        let _ = tick;
        let Some(it) = self.current().cloned() else {
            self.detail = None;
            self.mode = Mode::Browse;
            return;
        };
        self.rebuild_text(&it, cx);
        let (x, w) = (body.x, body.w);
        let mut y = body.y;
        g.button(x, y, 13.0 * s, "Back (Esc)", MUTED, Event::Tab(307));
        y += 40.0 * s;
        let d = 64.0 * s;
        self.icon_tile(g, x, y, d, s, &it);
        let tx = x + d + 16.0 * s;
        let title = g.fit(24.0 * s, it.title(), Face::Bold, w - d - 16.0 * s);
        g.text(tx, y, 24.0 * s, TEXT, &title, Face::Bold);
        let e = &it.entry;
        let facts = [
            if e.meta.publisher.name.is_empty() { String::new() } else { format!("by {}", e.meta.publisher.name) },
            format!("version {}", e.version),
            size_text(e.size),
            e.license.clone(),
        ]
        .into_iter()
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join("  ·  ");
        let facts = g.fit(13.0 * s, &facts, Face::Sans, w - d - 16.0 * s);
        g.text(tx, y + 32.0 * s, 13.0 * s, MUTED, &facts, Face::Sans);
        let mut tip = self.tip.take();
        let mut bx = tx;
        bx += badge(g, bx, y + 54.0 * s, s, it.verdict.level, &mut tip) + 8.0 * s;
        let price = e.meta.pricing.label();
        bx += fx::chip(g, bx, y + 54.0 * s, s, &price, price_color(&it), false) + 8.0 * s;
        if permissive(&e.license) {
            bx += fx::chip(g, bx, y + 54.0 * s, s, "Permissive licence", OK, false) + 8.0 * s;
        }
        if e.demo {
            fx::chip(g, bx, y + 54.0 * s, s, "DEMO", rgb(255, 120, 200), true);
        } else if it.preinstalled {
            fx::chip(g, bx, y + 54.0 * s, s, "Preinstalled", MUTED, false);
        }
        self.tip = tip;
        y += d + 16.0 * s;
        let plain = g.fit(12.0 * s, &format!("{}: {}", it.verdict.level.label(), it.verdict.level.plain()), Face::Sans, w);
        g.text(x, y, 12.0 * s, level_color(it.verdict.level), &plain, Face::Sans);
        y += 22.0 * s;
        // the actions
        let mut bx = x;
        let a = self.actor(cx);
        let mut add = |g: &mut Gfx, label: &str, col: [u8; 4], ev: usize, on: bool| {
            let bw = g.text_width(14.0 * s, label, Face::Bold) + 14.0 * 1.7 * s;
            if bx + bw > x + w {
                return;
            }
            if on {
                g.button(bx, y, 14.0 * s, label, col, Event::Tab(ev));
            } else {
                g.button_off(bx, y, 14.0 * s, label);
            }
            bx += bw + 8.0 * s;
        };
        let can = a.allowed && it.installable;
        match &it.state {
            State::Available => add(g, "Install (i)", ACCENT, 300, can),
            State::Update(v) => {
                add(g, &format!("Update to {v} (u)"), ACCENT, 301, can);
                add(g, "Remove (r)", ERR, 302, true);
                add(g, "Turn off (d)", MUTED, 303, true);
            }
            State::Installed => {
                add(g, "Remove (r)", ERR, 302, e.kind != "cli");
                add(g, "Turn off (d)", MUTED, 303, e.kind != "cli");
            }
            State::Disabled => {
                add(g, "Turn on (d)", OK, 303, true);
                add(g, "Remove (r)", ERR, 302, true);
            }
            State::Locked => {
                if self.buy_url(&it).is_some() {
                    add(g, "Buy (b)", AMBER, 304, true);
                } else {
                    add(g, "Buy (coming soon)", AMBER, 304, false);
                }
                add(g, "Add licence (l)", ACCENT, 305, true);
            }
            State::Demo => {
                add(g, "Buy (coming soon)", AMBER, 304, false);
            }
            State::Link(t) => add(g, &format!("Open {} (i)", t.to_uppercase()), ACCENT, 300, true),
            State::Revoked => {
                add(g, "Revoked: cannot be installed", ERR, 300, false);
            }
        }
        if !self.also_in(&it).is_empty() {
            add(g, &format!("Store: {} (s)", it.source_name.chars().take(18).collect::<String>()), ACCENT, 205, true);
        }
        if matches!(it.state, State::Demo | State::Locked) {
            let n = g.fit(12.0 * s, "Payments are coming soon.", Face::Sans, (x + w - bx).max(40.0 * s));
            g.text(bx + 4.0 * s, y + 8.0 * s, 12.0 * s, DIM, &n, Face::Sans);
        }
        y += 14.0 * 2.1 * s + 10.0 * s;
        y += self.render_rating(g, x, y, w, s);
        let r = R::new(x, y, w, (body.y + body.h - y).max(40.0 * s));
        fx::panel(g, r, s, ACCENT);
        let inner = R::new(r.x + 16.0 * s, r.y + 10.0 * s, r.w - 32.0 * s, (r.h - 20.0 * s).max(16.0 * s));
        self.text.render(g, inner, 13.0 * s, Face::Sans);
    }

    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    pub fn render_review(&mut self, g: &mut Gfx, area: R, s: f32, r: &Review, scroll: usize, purpose: Purpose, plan: Option<&UpdatePlan>) -> usize {
        let p = fx::modal(g, area, s, 840.0 * s, (area.h - 24.0 * s).min(660.0 * s), ACCENT, false);
        let (x, y, w, h) = (p.x + 26.0 * s, p.y + 18.0 * s, p.w - 52.0 * s, p.h);
        let verb = match purpose { Purpose::Install => "Install", Purpose::Update => "Update" };
        let title = g.fit(20.0 * s, &format!("{verb} “{}”?", if r.title.is_empty() { &r.name } else { &r.title }), Face::Bold, w);
        g.text(x, y, 20.0 * s, TEXT, &title, Face::Bold);
        let mut tip = self.tip.take();
        let bw = badge(g, x, y + 32.0 * s, s, r.verdict.level, &mut tip);
        self.tip = tip;
        let sub = g.fit(12.0 * s, &manage::review_sub(r), Face::Sans, w - bw - 12.0 * s);
        g.text(x + bw + 12.0 * s, y + 36.0 * s, 12.0 * s, MUTED, &sub, Face::Sans);
        let mut top = y + 66.0 * s;
        // the verdict on top, if it cannot go on
        if let Some(why) = &r.refusal {
            let lines = g.wrap(13.0 * s, why, Face::Bold, w - 24.0 * s);
            let bh = lines.len().min(3) as f32 * 18.0 * s + 14.0 * s;
            g.rrect(x, top, w, bh, 8.0 * s, fx::over(fx::WELL, fx::with_alpha(ERR, 50)));
            g.rrect_outline(x, top, w, bh, 8.0 * s, 1.2, ERR);
            for (i, l) in lines.iter().take(3).enumerate() {
                g.text(x + 12.0 * s, top + 7.0 * s + i as f32 * 18.0 * s, 13.0 * s, ERR, l, Face::Bold);
            }
            top += bh + 8.0 * s;
        }
        // the lines: checks, chain, permissions, warnings, what is inside
        #[derive(Clone, Copy, PartialEq)]
        enum K {
            Head,
            Text,
            Ok,
            No,
            Perm,
            Warn,
            Dim,
        }
        let mut lines: Vec<(K, String)> = Vec::new();
        let wrap = |g: &mut Gfx, t: &str| g.wrap(13.0 * s, t, Face::Sans, w - 40.0 * s);
        lines.push((K::Head, "Who vouches for it".into()));
        for l in wrap(g, &r.verdict.label) {
            lines.push((K::Text, l));
        }
        for c in &r.verdict.chain {
            for l in wrap(g, c) {
                lines.push((K::Dim, l));
            }
        }
        lines.push((K::Head, "Checks".into()));
        for st in &r.steps {
            let t = if st.note.is_empty() { st.label.clone() } else { format!("{}: {}", st.label, st.note) };
            for (i, l) in wrap(g, &t).into_iter().enumerate() {
                lines.push((if i == 0 { if st.ok { K::Ok } else { K::No } } else { K::Dim }, l));
            }
        }
        if let Some(pl) = plan {
            lines.push((K::Head, format!("Update {} to {}", pl.from, pl.to)));
            if !pl.changelog.is_empty() {
                for l in wrap(g, &format!("What is new: {}", pl.changelog)) {
                    lines.push((K::Text, l));
                }
            }
            if pl.added.is_empty() {
                lines.push((K::Ok, "No new permissions: it asks for nothing the installed version did not have.".into()));
            } else {
                lines.push((K::Head, "NEW PERMISSIONS: the installed version did not have these".into()));
                for pm in &pl.added {
                    lines.push((K::Warn, format!("NEW  {}", pm.words)));
                }
            }
            for rm in &pl.removed {
                lines.push((K::Dim, format!("no longer asks for: {rm}")));
            }
            lines.push((K::Dim, "The old version is kept for one rollback; if the new one fails its check, the old one is put back.".into()));
        }
        lines.push((K::Head, if plan.is_some() { "It asks for (all of it)".into() } else { "It asks for".into() }));
        if r.permissions.is_empty() && !r.asks_core() {
            lines.push((K::Text, "Nothing extra: no files, no network, no programs.".into()));
        }
        for pm in &r.permissions {
            let new = plan.is_some_and(|pl| pl.added.iter().any(|a| a.canonical == pm.canonical));
            lines.push((K::Perm, format!("{}{}{}", if new { "NEW  " } else { "" }, pm.words, if pm.sensitive { "  (every use still asks you)" } else { "" })));
        }
        if !r.core_lines.is_empty() {
            lines.push((K::Head, "Device and system access".into()));
            for cl in &r.core_lines {
                let new = plan.is_some() && cl.is_new;
                let t = format!("{}{}{}", if new { "NEW  " } else { "" }, cl.words, if cl.hard_ask { "  (every use still asks you)" } else { "" });
                for (i, l) in wrap(g, &t).into_iter().enumerate() {
                    lines.push((if i == 0 { K::Perm } else { K::Dim }, l));
                }
            }
        }
        if !r.members.is_empty() {
            // a bundle: what else it brings, grouped by member, each with its own access (approved once, recorded per member)
            lines.push((K::Head, "This bundle also brings".into()));
            for m in &r.members {
                let t = format!("{}  ({})", m.name(), m.kind);
                for (i, l) in wrap(g, &t).into_iter().enumerate() {
                    lines.push((if i == 0 { K::Text } else { K::Dim }, l));
                }
                if !m.note.is_empty() {
                    for l in wrap(g, &m.note) {
                        lines.push((K::Dim, l));
                    }
                }
                match &m.state {
                    iyakki_store_model::store_bundle::MemberState::Skip(_) => lines.push((K::Warn, m.left_out_words().unwrap_or_default())),
                    iyakki_store_model::store_bundle::MemberState::Install => {
                        for cl in &m.lines {
                            let t = format!("{}{}{}", if plan.is_some() && cl.is_new { "NEW  " } else { "" }, cl.words, if cl.hard_ask { "  (every use still asks you)" } else { "" });
                            for (i, l) in wrap(g, &t).into_iter().enumerate() {
                                lines.push((if i == 0 { K::Perm } else { K::Dim }, l));
                            }
                        }
                    }
                }
            }
        }
        if !r.warnings.is_empty() {
            lines.push((K::Head, "Read before you go on".into()));
            for wn in &r.warnings {
                for l in wrap(g, wn) {
                    lines.push((K::Warn, l));
                }
            }
        }
        if !r.preview.is_empty() {
            lines.push((K::Head, "What is inside".into()));
            for pv in r.preview.iter().take(8) {
                for l in wrap(g, pv).into_iter().take(2) {
                    lines.push((K::Dim, l));
                }
            }
        }
        let lh = 18.0 * s;
        let bottom = p.y + h - 64.0 * s;
        let fit = (((bottom - top) / lh).floor() as usize).max(1);
        let first = scroll.min(lines.len().saturating_sub(fit));
        let mut ly = top;
        for (k, t) in lines.iter().skip(first).take(fit) {
            match k {
                K::Head => {
                    g.text(x, ly + 2.0 * s, 11.0 * s, ACCENT, &t.to_uppercase(), Face::Bold);
                }
                K::Text => {
                    g.text(x + 8.0 * s, ly, 13.0 * s, TEXT, t, Face::Sans);
                }
                K::Ok | K::No => {
                    tick_mark(g, x + 12.0 * s, ly + 8.0 * s, 15.0 * s, *k == K::Ok);
                    g.text(x + 30.0 * s, ly, 13.0 * s, if *k == K::Ok { TEXT } else { ERR }, t, Face::Sans);
                }
                K::Perm => {
                    g.circle(x + 12.0 * s, ly + 8.0 * s, 3.0 * s, AMBER);
                    g.text(x + 24.0 * s, ly, 13.0 * s, AMBER, t, Face::Bold);
                }
                K::Warn => {
                    g.text(x + 8.0 * s, ly, 13.0 * s, AMBER, t, Face::Sans);
                }
                K::Dim => {
                    g.text(x + 30.0 * s, ly, 12.0 * s, MUTED, t, Face::Sans);
                }
            }
            ly += lh;
        }
        if lines.len() > fit {
            fx::scrollbar(g, R::new(p.x + p.w - 14.0 * s, top, 4.0 * s, bottom - top), s, first, fit, lines.len(), ACCENT);
        }
        // the buttons
        let by = p.y + h - 48.0 * s;
        if r.can_install() {
            let label = match (plan, r.needs_warning_ack()) {
                (Some(pl), _) if !pl.added.is_empty() => "Update and allow the new permissions (y)",
                (Some(_), true) => "Update anyway (y)",
                (Some(_), false) => "Update (y)",
                (None, true) => "Install anyway (y)",
                (None, false) if !r.permissions.is_empty() || r.asks_core() => "Install and allow these (y)",
                (None, false) => "Install (y)",
            };
            let col = if r.needs_warning_ack() { AMBER } else { OK };
            let bw = g.button(x, by, 14.0 * s, label, col, Event::Key(Key::Char('y')));
            g.button(x + bw + 12.0 * s, by, 14.0 * s, "Cancel (Esc)", MUTED, Event::Key(Key::Esc));
        } else {
            let mut bx = x;
            if r.locked {
                bx += g.button(bx, by, 14.0 * s, "Add licence (l)", ACCENT, Event::Key(Key::Char('l'))) + 12.0 * s;
                bx += g.button_off(bx, by, 14.0 * s, "Buy (coming soon)") + 12.0 * s;
            }
            g.button(bx, by, 14.0 * s, "Close (Esc)", MUTED, Event::Key(Key::Esc));
        }
        first
    }
}

// ---------------------------------------------------------------------------------------------- the installed list

pub fn type_color(t: IType) -> [u8; 4] {
    match t {
        IType::Mcp => rgb(167, 116, 255),
        IType::Cli => rgb(120, 220, 140),
        IType::Skill => rgb(255, 170, 90),
        IType::App => rgb(120, 170, 255),
        IType::Extension => rgb(240, 120, 220),
        IType::Driver => rgb(110, 200, 255),
    }
}

pub fn status_color(s: &Status) -> [u8; 4] {
    match s {
        Status::On => OK,
        Status::Off => MUTED,
        Status::Update(_) => ACCENT,
        Status::Revoked => ERR,
    }
}

pub fn for_chip(target: &str) -> String {
    if target == "any" { "for any tile".into() } else { format!("for {}", target.to_uppercase()) }
}

pub const ACT_OPEN: usize = 0;
pub const ACT_TOGGLE: usize = 1;
pub const ACT_REMOVE: usize = 2;
pub const ACT_UPDATE: usize = 3;

impl StoreTile {
    pub fn iselected(&self) -> Option<IEntry> {
        if let Some(k) = &self.idetail {
            return self.inst.iter().find(|e| e.key == *k).cloned();
        }
        if self.on_head.is_some() {
            return None;
        }
        self.ifiltered().get(self.sel[1]).map(|e| (*e).clone())
    }

    pub fn drivers_handle(&self, cx: &dyn StorePort) -> Arc<dyn crate::facts::DriversInstall> {
        self.drivers_for.clone().unwrap_or_else(|| cx.drivers_install())
    }

    /// Read the machine again for the Drivers chip (only while it is showing).
    pub fn refresh_drivers(&mut self, cx: &dyn StorePort) {
        if self.ifilter == Some(IType::Driver) {
            let d = self.drivers_read_for.clone().unwrap_or_else(|| cx.drivers_read());
            self.drivers.refresh(&*d);
        }
    }

    /// The Drivers chip's keys and clicks; what it asks for goes through the same forms, reviews and removals as the rest.
    pub fn handle_drivers(&mut self, ev: &Event, cx: &dyn StorePort) -> Option<Flow> {
        let mine = match ev {
            Event::Tab(n) => (drv::BASE..=drv::WHY_REMOVE).contains(n),
            Event::Row(_) | Event::Scroll(_) => true,
            Event::Key(k) => match k {
                Key::Esc | Key::Left => self.drivers.wants_escape(),
                Key::Up | Key::Down | Key::Enter | Key::Char('w' | 'i' | 'r') => true,
                _ => false,
            },
            _ => false,
        };
        if !mine {
            return None;
        }
        match self.drivers.handle(ev) {
            None => {}
            Some(DOut::Say(m, ok)) => self.say(m, ok),
            Some(DOut::InstallBuiltin(id)) => match self.items.iter().find(|i| i.entry.id == id).cloned() {
                Some(item) => self.start_review_item(cx, item, Purpose::Install),
                None => self.say("That driver pack is not in the built-in catalog.", false),
            },
            Some(DOut::InstallFolder(id)) => {
                let title = cx.drivers_install().title_of(&id).unwrap_or_else(|| id.clone());
                self.mode = Mode::Form(Form::new(&format!("{title}: install from a folder or USB stick")).path("Folder", "/mnt/", "/mnt/usb/firmware", iyakki_uikit::filepicker::PathKind::Folder, &[]), FormKind::DriverFolder(id));
            }
            Some(DOut::InstallExtract(id)) => {
                self.mode = Mode::Form(
                    Form::new("Extract the camera firmware from Apple's driver file").path("File (AppleCameraInterface)", "/mnt/", "/mnt/usb/AppleCameraInterface", iyakki_uikit::filepicker::PathKind::File, &[]).choice("Apple's licence (read it under Why)", &["I do not accept", "I accept"], 0),
                    FormKind::DriverFile(id),
                );
            }
            Some(DOut::Remove { id, title }) => self.mode = Mode::Confirm(Ask::Remove { kind: "extension".into(), name: id, scope: iyakki_store_model::skills::Scope::Shared, title }),
        }
        Some(Flow::Stay)
    }

    pub fn open_idetail(&mut self) {
        if let Some(e) = self.iselected() {
            self.idetail = Some(e.key);
            self.mode = Mode::Detail;
            self.text_for = None;
            self.isearching = false;
        }
    }

    pub fn inst_action(&mut self, act: usize, cx: &dyn StorePort) {
        let Some(e) = self.iselected() else {
            if self.on_head.is_some() {
                self.say("Choose an item first (Down).", false);
            }
            return;
        };
        match act {
            ACT_OPEN => match &e.open {
                Some(o) => self.request = Some((o.tile.clone(), o.item.clone())),
                None => self.say(format!("There is nowhere to open {} from your account.", e.title), false),
            },
            ACT_TOGGLE => match self.store.toggle_installed(&cx.policy(), &cx.user(), &e) {
                Ok(m) => {
                    cx.record("store.toggle", &e.name);
                    self.say(m, true);
                    self.reload(cx);
                }
                Err(m) => self.say(m, false),
            },
            ACT_REMOVE => {
                if e.removable {
                    self.ask_remove_plan(cx, e);
                } else {
                    let r = self.store.remove_installed(&cx.policy(), &cx.user(), &e);
                    self.say(r.err().unwrap_or_default(), false);
                }
            }
            ACT_UPDATE => self.start_update(cx, &e.key),
            manage::ACT_ROLLBACK => self.ask_rollback(),
            manage::ACT_PIN => self.toggle_pin(cx),
            manage::ACT_RENAME => self.edit_alias(),
            manage::ACT_TAGS => self.edit_tags(),
            _ => self.open_move_menu(),
        }
    }

    /// Keys and clicks of the Installed page and of an installed item's page. `None` leaves the event to the shared code.
    pub fn handle_installed(&mut self, ev: &Event, cx: &dyn StorePort) -> Option<Flow> {
        let detail = self.idetail.is_some();
        if detail && self.text.handle(ev) {
            return Some(Flow::Stay);
        }
        if self.ifilter == Some(IType::Driver) && !detail {
            if let Some(f) = self.handle_drivers(ev, cx) {
                return Some(f);
            }
        }
        match ev {
            Event::Row(i) if !detail => self.press(Press::Item(*i), cx),
            Event::Tab(n) if (manage::TAB_HEAD..manage::TAB_HEAD + 200).contains(n) && !detail => self.press(Press::Head(*n - manage::TAB_HEAD), cx),
            Event::Scroll(d) => {
                if detail { self.text.scroll_by(*d * 3) } else { self.nav_move(-*d) }
            }
            Event::Tab(n) if (220..220 + 1 + IType::ALL.len()).contains(n) && !detail => {
                self.ifilter = if *n == 220 { None } else { IType::ALL.get(*n - 221).copied() };
                self.sel[1] = 0;
                self.on_head = None;
                self.refresh_drivers(cx);
            }
            Event::Tab(manage::TAB_UPDATES) if !detail => {
                self.iupdates = !self.iupdates;
                self.sel[1] = 0;
                self.on_head = None;
            }
            Event::Tab(230) if !detail => self.isort = self.isort.next(),
            Event::Tab(manage::TAB_VIEW) if !detail => {
                let v = self.iview.next();
                self.set_view(v);
            }
            Event::Tab(manage::TAB_TAGS) if !detail => self.mode = Mode::Tags(Box::new(TagsState { sel: 0 })),
            Event::Tab(manage::TAB_MANAGE) if !detail => self.open_organise_menu(),
            Event::Tab(manage::TAB_UPDATE_ALL) if !detail => self.ask_update_all(),
            Event::Tab(n) if (manage::TAB_TAG_CHIP..manage::TAB_TAG_CHIP + 200).contains(n) && !detail => {
                if let Some((t, _)) = self.org.all_tags().get(*n - manage::TAB_TAG_CHIP).cloned() {
                    self.toggle_tag_filter(&t);
                }
            }
            Event::Tab(n) if (1000..2000).contains(n) => {
                let (ord, act) = ((*n - 1000) / 4, (*n - 1000) % 4);
                self.sel[1] = ord;
                self.on_head = None;
                self.inst_action(act, cx);
            }
            Event::Tab(n) if (240..249).contains(n) && detail => self.inst_action(*n - 240, cx),
            Event::Tab(307) if detail => {
                self.idetail = None;
                self.mode = Mode::Browse;
            }
            Event::Focus(_) | Event::FocusAt(..) if !detail => {
                self.isearching = true;
                if let Event::FocusAt(_, x) = ev {
                    self.iquery.click(*x);
                }
            }
            Event::Paste(t) if self.isearching => {
                self.iquery.paste(t);
                self.sel[1] = 0;
            }
            Event::Key(k) if self.isearching => match k {
                Key::Enter => self.isearching = false,
                Key::Esc => {
                    self.iquery.clear();
                    self.isearching = false;
                }
                Key::Up => self.nav_move(-1),
                Key::Down => self.nav_move(1),
                other => {
                    self.iquery.handle(other);
                    self.sel[1] = 0;
                }
            },
            Event::Key(k) if detail => match k {
                Key::Esc | Key::Left => {
                    self.idetail = None;
                    self.mode = Mode::Browse;
                }
                Key::Up => self.text.scroll_by(1),
                Key::Down => self.text.scroll_by(-1),
                Key::PageUp => self.text.scroll_by(8),
                Key::PageDown => self.text.scroll_by(-8),
                Key::Char('o') => self.inst_action(ACT_OPEN, cx),
                Key::Char('d') => self.inst_action(ACT_TOGGLE, cx),
                Key::Char('r') => self.inst_action(ACT_REMOVE, cx),
                Key::Char('u') => self.inst_action(ACT_UPDATE, cx),
                Key::Char('b') => self.inst_action(manage::ACT_ROLLBACK, cx),
                Key::Char('p') => self.inst_action(manage::ACT_PIN, cx),
                Key::Char('e') => self.inst_action(manage::ACT_RENAME, cx),
                Key::Char('t') => self.inst_action(manage::ACT_TAGS, cx),
                Key::Char('m') => self.inst_action(manage::ACT_MOVE, cx),
                Key::Char('c') => self.start_refresh(cx),
                _ => {}
            },
            Event::Key(k) => match k {
                Key::Esc => {
                    if self.ifilter.is_some() || !self.iquery.value.is_empty() || self.iupdates || !self.itags.is_empty() {
                        self.ifilter = None;
                        self.iquery.clear();
                        self.iupdates = false;
                        self.itags.clear();
                    } else {
                        return Some(Flow::Back);
                    }
                }
                Key::Up => self.nav_move(-1),
                Key::Down => self.nav_move(1),
                Key::PageUp => self.nav_move(-6),
                Key::PageDown => self.nav_move(6),
                Key::Home => self.nav_move(-1000),
                Key::End => self.nav_move(1000),
                Key::Left | Key::Right => {
                    let order: Vec<Option<IType>> = std::iter::once(None).chain(IType::ALL.into_iter().map(Some)).collect();
                    let at = order.iter().position(|t| *t == self.ifilter).unwrap_or(0);
                    self.ifilter = order[if *k == Key::Right { (at + 1) % order.len() } else { (at + order.len() - 1) % order.len() }];
                    self.sel[1] = 0;
                    self.on_head = None;
                    self.refresh_drivers(cx);
                }
                Key::Enter if self.on_head.is_none() => self.open_idetail(),
                Key::Char('/') => self.isearching = true,
                Key::Char('s') => self.isort = self.isort.next(),
                Key::Char('o') => self.inst_action(ACT_OPEN, cx),
                Key::Char('d') => self.inst_action(ACT_TOGGLE, cx),
                Key::Char('r') => self.inst_action(ACT_REMOVE, cx),
                Key::Char('u') => self.inst_action(ACT_UPDATE, cx),
                Key::Char('b') => self.inst_action(manage::ACT_ROLLBACK, cx),
                Key::Char('p') => self.inst_action(manage::ACT_PIN, cx),
                Key::Char('U') => self.ask_update_all(),
                Key::Char('c') => self.start_refresh(cx),
                other => {
                    if !self.org_key(other, cx) {
                        return None;
                    }
                }
            },
            _ => return None,
        }
        Some(Flow::Stay)
    }

    pub fn inst_row(&mut self, g: &mut Gfx, r: R, s: f32, e: &IEntry, ordinal: usize, selected: bool) {
        let hot = g.hovered(r);
        fx::row_at(g, r.x, r.y, r.w, r.h, 12.0 * s, selected, hot, ACCENT);
        let shown = self.shown_title(e).to_string();
        g.hit(r, Event::Row(ordinal), &format!("{} {}", shown, e.status.label()));
        let life = self.life_of(&e.key).cloned();
        let c = type_color(e.ty);
        let d = r.h - 16.0 * s;
        g.rrect(r.x + 10.0 * s, r.y + 8.0 * s, d, d, d * 0.22, fx::over(fx::WELL, fx::with_alpha(c, 70)));
        g.rrect_outline(r.x + 10.0 * s, r.y + 8.0 * s, d, d, d * 0.22, 1.2, fx::with_alpha(c, 200));
        let letter: String = shown.chars().next().map(|ch| ch.to_uppercase().collect()).unwrap_or_default();
        let lw = g.text_width(d * 0.5, &letter, Face::Bold);
        g.text(r.x + 10.0 * s + (d - lw) / 2.0, r.y + 8.0 * s + (d - g.line_height(d * 0.5, Face::Bold)) / 2.0, d * 0.5, fx::readable(c, fx::WELL, 4.5), &letter, Face::Bold);
        let tx = r.x + 10.0 * s + d + 12.0 * s;
        // the right side: Remove, Turn off/on, Open, Update, then the status and the size
        let mut rx = r.x + r.w - 8.0 * s;
        let bh = 12.0 * 2.1 * s;
        let by = r.y + (r.h - bh) / 2.0;
        let put = |g: &mut Gfx, rx: &mut f32, label: &str, col: [u8; 4], act: usize| {
            let bw = g.text_width(12.0 * s, label, Face::Bold) + 12.0 * 1.7 * s;
            *rx -= bw;
            g.button(*rx, by, 12.0 * s, label, col, Event::Tab(1000 + ordinal * 4 + act));
            *rx -= 6.0 * s;
        };
        if e.removable {
            put(g, &mut rx, "Remove", ERR, ACT_REMOVE);
        }
        if e.can_toggle {
            put(g, &mut rx, if e.status == Status::Off { "Turn on" } else { "Turn off" }, MUTED, ACT_TOGGLE);
        }
        if e.open.is_some() {
            put(g, &mut rx, "Open", ACCENT, ACT_OPEN);
        }
        if life.as_ref().is_some_and(|l| l.can_update()) {
            put(g, &mut rx, "Update", OK, ACT_UPDATE);
        }
        let (st, st_col) = match (&e.status, &life) {
            (Status::Update(v), Some(l)) if l.pinned.is_some() => (format!("Pinned (update {v})"), MUTED),
            (Status::On, Some(l)) => match &l.check {
                iyakki_store_model::store_lifecycle::Check::SourceGone(_) => ("Source gone".to_string(), AMBER),
                iyakki_store_model::store_lifecycle::Check::Withdrawn(_) => ("Withdrawn".to_string(), AMBER),
                iyakki_store_model::store_lifecycle::Check::Offline(_) => ("Can't check offline".to_string(), MUTED),
                _ => (e.status.label(), status_color(&e.status)),
            },
            _ => (e.status.label(), status_color(&e.status)),
        };
        let sw = g.text_width(12.0 * s, &st, Face::Bold) + 17.0 * s;
        if rx - sw > tx + 220.0 * s {
            rx -= sw;
            fx::chip(g, rx, r.y + (r.h - 22.8 * s) / 2.0, s, &st, st_col, matches!(e.status, Status::Update(_)));
            rx -= 8.0 * s;
        }
        let size = if e.size > 0 { size_text(e.size) } else { String::new() };
        let zw = g.text_width(12.0 * s, &size, Face::Sans);
        if !size.is_empty() && rx - zw > tx + 240.0 * s {
            rx -= zw;
            g.text(rx, r.y + (r.h - g.line_height(12.0 * s, Face::Sans)) / 2.0, 12.0 * s, DIM, &size, Face::Sans);
            rx -= 10.0 * s;
        }
        let room = (rx - tx - 4.0 * s).max(60.0 * s);
        // line 1: name, the badge, the type, the tags
        let mut tip = self.tip.take();
        let title = g.fit(16.0 * s, &shown, Face::Bold, (room - 170.0 * s).max(60.0 * s));
        let tw = g.text_width(16.0 * s, &title, Face::Bold);
        g.text(tx, r.y + 7.0 * s, 16.0 * s, TEXT, &title, Face::Bold);
        let mut bx = tx + tw + 10.0 * s;
        if bx + 150.0 * s < tx + room {
            bx += badge(g, bx, r.y + 6.0 * s, s, e.level, &mut tip) + 6.0 * s;
        }
        let tl = e.ty.one();
        if bx + g.text_width(12.0 * s, tl, Face::Bold) + 17.0 * s < tx + room {
            bx += fx::chip(g, bx, r.y + 6.0 * s, s, tl, c, false) + 6.0 * s;
        }
        if let Some(t) = &e.target {
            let lbl = for_chip(t);
            if bx + g.text_width(12.0 * s, &lbl, Face::Bold) + 17.0 * s < tx + room {
                bx += fx::chip(g, bx, r.y + 6.0 * s, s, &lbl, rgb(240, 120, 220), false) + 6.0 * s;
            }
        }
        for t in self.org.tags_of(&Self::okey(e)).iter().take(3) {
            let lbl = format!("#{t}");
            let w = g.text_width(12.0 * s, &lbl, Face::Bold) + 17.0 * s;
            if bx + w >= tx + room {
                break;
            }
            bx += fx::chip(g, bx, r.y + 6.0 * s, s, &lbl, rgb(150, 200, 255), self.itags.contains(t)) + 6.0 * s;
        }
        self.tip = tip;
        // line 2: the real name when a title of the person's own is shown, version, scope and what it is
        let sub = self.row_sub(e);
        let line = g.fit(12.0 * s, &sub, Face::Sans, room);
        g.text(tx, r.y + r.h - 8.0 * s - g.line_height(12.0 * s, Face::Sans), 12.0 * s, MUTED, &line, Face::Sans);
    }

    pub fn render_installed(&mut self, g: &mut Gfx, body: R, s: f32, tick: u64) {
        let (x, mut y, w) = (body.x, body.y, body.w);
        self.zones.clear();
        // the type chips with their counts, then Updates
        let counts = inst::counts(&self.inst);
        let lh = 12.0 * s * 1.9;
        let mut cx_ = x;
        let mut labels: Vec<(String, usize, Event, bool)> = std::iter::once(("All".to_string(), 0)).chain(IType::ALL.iter().enumerate().map(|(i, t)| (t.chip().to_string(), i + 1))).enumerate().map(|(i, (name, ci))| {
            let on = if i == 0 { self.ifilter.is_none() } else { self.ifilter == Some(IType::ALL[i - 1]) };
            (format!("{name} {}", counts[ci]), ci, Event::Tab(220 + i), on)
        }).collect();
        let n_up = self.inst.iter().filter(|e| matches!(e.status, Status::Update(_))).count();
        labels.push((format!("Updates {n_up}"), 99, Event::Tab(manage::TAB_UPDATES), self.iupdates));
        for (label, _, ev, on) in &labels {
            let cw = g.text_width(12.0 * s, label, Face::Bold) + 17.0 * s;
            if cx_ + cw > x + w {
                cx_ = x;
                y += lh + 6.0 * s;
            }
            let col = if matches!(ev, Event::Tab(manage::TAB_UPDATES)) && n_up > 0 { OK } else { ACCENT };
            fx::chip(g, cx_, y, s, label, col, *on);
            g.hit(R::new(cx_, y, cw, lh), ev.clone(), label);
            cx_ += cw + 8.0 * s;
        }
        y += lh + 8.0 * s;
        if self.iupdates && !self.sys_update.is_empty() {
            let line = g.fit(12.0 * s, &self.sys_update, Face::Sans, w);
            g.text(x, y, 12.0 * s, AMBER, &line, Face::Sans);
            y += lh;
        }
        if self.ifilter == Some(IType::Driver) {
            self.drivers.render(g, R::new(x, y, w, (body.y + body.h - y).max(60.0 * s)), s);
            return;
        }
        // the search box, the order, the grouping and the tags
        let sr = R::new(x, y, (w * 0.34).clamp_safe(180.0 * s, 380.0 * s), 36.0 * s);
        self.iquery.render(g, sr, self.isearching && matches!(self.mode, Mode::Browse), s, blink(tick), Face::Sans, SEARCH_ID);
        let mut px = sr.x + sr.w + 12.0 * s;
        let mut py = y + 5.0 * s;
        let controls = [
            (format!("Sort: {} (s)", self.isort.label()), Event::Tab(230)),
            (format!("Group by: {} (v)", self.iview.label()), Event::Tab(manage::TAB_VIEW)),
            ("Tags (T)".to_string(), Event::Tab(manage::TAB_TAGS)),
            // KI-31700: rename, move and delete a group, group by, tags and the arrangement file are all in the Organise menu; the chip makes it reachable by touch
            ("Manage groups (g)".to_string(), Event::Tab(manage::TAB_MANAGE)),
        ];
        for (label, ev) in controls {
            let cw = g.text_width(12.0 * s, &label, Face::Bold) + 17.0 * s;
            if px + cw > x + w {
                px = x;
                py += lh + 6.0 * s;
                y += lh + 6.0 * s;
            }
            fx::chip(g, px, py, s, &label, ACCENT, false);
            g.hit(R::new(px, py, cw, lh), ev, &label);
            px += cw + 8.0 * s;
        }
        y += 36.0 * s + 8.0 * s;
        // the person's tags as filters (several narrow the list down)
        let tags = self.org.all_tags();
        if !tags.is_empty() {
            let mut tx = x;
            for (i, (t, n)) in tags.iter().take(12).enumerate() {
                let label = format!("#{t} {n}");
                let cw = g.text_width(12.0 * s, &label, Face::Bold) + 17.0 * s;
                if tx + cw > x + w {
                    break;
                }
                fx::chip(g, tx, y, s, &label, rgb(150, 200, 255), self.itags.contains(t));
                g.hit(R::new(tx, y, cw, lh), Event::Tab(manage::TAB_TAG_CHIP + i), &format!("tag {t}"));
                tx += cw + 6.0 * s;
            }
            y += lh + 8.0 * s;
        }
        let rows = self.display();
        let nitems = rows.iter().filter(|r| matches!(r, manage::DRow::Item(_))).count();
        if nitems == 0 && !rows.iter().any(|r| matches!(r, manage::DRow::Head(_))) {
            fx::empty_state(g, R::new(x, y, w, (body.y + body.h - y).max(120.0 * s)), s, Icon::Store, "Nothing installed matches", "Clear the search with Esc, or choose All. Skills, servers, tools and extensions you add show up here.", ACCENT);
            return;
        }
        self.sel[1] = self.sel[1].min(nitems.saturating_sub(1));
        let (rh, hh, gap) = (58.0 * s, 32.0 * s, 4.0 * s);
        let heights: Vec<f32> = rows.iter().map(|r| if matches!(r, manage::DRow::Head(_)) { hh } else { rh }).collect();
        // the row under the cursor
        let mut ord = 0;
        let mut cur = 0;
        for (i, r) in rows.iter().enumerate() {
            match r {
                manage::DRow::Head(h) if self.on_head.as_ref() == Some(&h.id) => cur = i,
                manage::DRow::Item(_) => {
                    if self.on_head.is_none() && ord == self.sel[1] {
                        cur = i;
                    }
                    ord += 1;
                }
                _ => {}
            }
        }
        let avail = (body.y + body.h - y).max(rh);
        let mut first = self.first[1].min(rows.len().saturating_sub(1));
        if cur < first {
            first = cur;
        }
        let span = |a: usize, b: usize| -> f32 { (a..=b).map(|i| heights[i] + gap).sum::<f32>() - gap };
        while first < cur && span(first, cur) > avail {
            first += 1;
        }
        self.first[1] = first;
        let dragging = self.drag.as_ref().is_some_and(|d| d.active);
        let drop_at = if dragging { self.pointer } else { None };
        let mut ord = rows.iter().take(first).filter(|r| matches!(r, manage::DRow::Item(_))).count();
        let mut head_idx = rows.iter().take(first).filter(|r| matches!(r, manage::DRow::Head(_))).count();
        let mut group_of_row: Option<Option<String>> = None;
        for r in rows.iter().take(first) {
            if let manage::DRow::Head(h) = r {
                group_of_row = Some(if h.kind == manage::HeadKind::Group { h.id.clone() } else { None });
            }
        }
        let mut shown = 0;
        for (i, row) in rows.iter().enumerate().skip(first) {
            let h = heights[i];
            if y + h > body.y + body.h + 0.5 && shown > 0 {
                break;
            }
            let rect = R::new(x, y, w, h);
            match row {
                manage::DRow::Head(hd) => {
                    let cursor = self.on_head.as_ref() == Some(&hd.id) && self.iview == View::Groups;
                    let dropping = drop_at.is_some_and(|(px, py)| rect.contains(px, py)) && self.iview == View::Groups && hd.kind != manage::HeadKind::Plain;
                    manage::render_head(g, rect, s, hd, head_idx, cursor, dropping, dragging);
                    let grp = if hd.kind == manage::HeadKind::Group { hd.id.clone() } else { None };
                    group_of_row = Some(grp.clone());
                    if self.iview == View::Groups {
                        self.zones.push(Zone { rect, what: manage::ZoneKind::Head { group: grp, kind: hd.kind } });
                    }
                    head_idx += 1;
                }
                manage::DRow::Item(k) => {
                    if let Some(e) = self.inst.iter().find(|e| e.key == *k).cloned() {
                        let inset = if self.iview == View::Groups { 16.0 * s } else { 0.0 };
                        let rr = R::new(x + inset, y, w - inset, h);
                        self.inst_row(g, rr, s, &e, ord, ord == self.sel[1] && self.on_head.is_none());
                        if self.iview == View::Groups {
                            self.zones.push(Zone { rect: rr, what: manage::ZoneKind::Item { key: k.clone(), group: group_of_row.clone().unwrap_or(None) } });
                            if drop_at.is_some_and(|(px, py)| rr.contains(px, py)) {
                                let above = (drop_at.map_or(0, |p| p.1) as f32) < rr.y + rr.h / 2.0;
                                let ly = if above { rr.y - 2.0 * s } else { rr.y + rr.h + 1.0 * s };
                                g.rect(rr.x, ly, rr.w, 3.0 * s, ACCENT);
                            }
                        }
                    }
                    ord += 1;
                }
            }
            y += h + gap;
            shown += 1;
        }
        if rows.len() > shown {
            fx::scrollbar(g, R::new(x + w - 6.0 * s, body.y, 4.0 * s, body.h), s, first, shown, rows.len(), ACCENT);
        }
        if let (Some(d), Some(at)) = (&self.drag, self.pointer) {
            if d.active {
                manage::render_ghost(g, s, at, &d.label);
            }
        }
    }

    pub fn rebuild_itext(&mut self, e: &IEntry, cx: &dyn StorePort) {
        let sig = self.life_of(&e.key).map(|l| format!("{:?}|{:?}|{:?}|{}|{}", l.check, l.pinned, l.previous, l.history.len(), l.latest.clone().unwrap_or_default())).unwrap_or_default();
        let key = (e.kind.clone(), e.key.clone(), format!("{}|{}|{}", e.version, sig, self.org_rev));
        if self.text_for.as_ref() == Some(&key) {
            return;
        }
        self.text_for = Some(key);
        self.text.clear();
        let push = |t: &mut ScrollLog, s: &str, c: [u8; 4]| t.push(s.to_string(), c);
        if !e.summary.is_empty() {
            push(&mut self.text, &e.summary, TEXT);
            push(&mut self.text, "", TEXT);
        }
        // what it is, whatever it is called here
        push(&mut self.text, "WHAT IT IS", ACCENT);
        push(&mut self.text, &format!("Real name: {} · id {}:{}", e.title, e.kind, e.name), TEXT);
        if !e.publisher.is_empty() {
            push(&mut self.text, &format!("Publisher: {}", e.publisher), TEXT);
        }
        let ok = Self::okey(e);
        let mine = [
            ("Your title", self.org.alias_of(&ok).unwrap_or("").to_string()),
            ("Your tags", self.org.tags_of(&ok).join(", ")),
            ("Your group", self.org.group_of(&ok).map(|g| g.name.clone()).unwrap_or_default()),
        ];
        if mine.iter().any(|m| !m.1.is_empty()) {
            for (k, v) in mine.iter().filter(|m| !m.1.is_empty()) {
                push(&mut self.text, &format!("{k}: {v}"), MUTED);
            }
        }
        push(&mut self.text, "", TEXT);
        if let Some(l) = self.life_of(&e.key).cloned() {
            push(&mut self.text, "VERSION AND UPDATES", ACCENT);
            push(&mut self.text, &format!("Installed: {}", if e.version == "-" || e.version.is_empty() { "no version number".to_string() } else { e.version.clone() }), TEXT);
            push(&mut self.text, &format!("From: {}", if l.source_name.is_empty() { e.source.clone() } else { l.source_name.clone() }), TEXT);
            match &l.check {
                iyakki_store_model::store_lifecycle::Check::Update => {
                    push(&mut self.text, &format!("Latest: {}  (update available)", l.latest.clone().unwrap_or_default()), OK);
                    if !l.changelog.is_empty() {
                        push(&mut self.text, &format!("What is new: {}", l.changelog), TEXT);
                    }
                    if !l.added_permissions.is_empty() {
                        push(&mut self.text, "The newer version lists permissions this one does not have (you will see them before anything changes):", AMBER);
                        for p in &l.added_permissions {
                            push(&mut self.text, &format!("• {p}"), AMBER);
                        }
                    }
                    if let Some(o) = &l.from_other {
                        push(&mut self.text, &format!("It comes from {o}, not the store that installed it (same publisher key): you will be asked to confirm."), AMBER);
                    }
                }
                c => {
                    if let Some(v) = &l.latest {
                        push(&mut self.text, &format!("Latest: {v}"), TEXT);
                    }
                    push(&mut self.text, &format!("Status: {} {}", c.label(), c.note()), if matches!(c, iyakki_store_model::store_lifecycle::Check::UpToDate) { OK } else { MUTED });
                }
            }
            if let Some(p) = &l.pinned {
                push(&mut self.text, &format!("Pinned at {} ({}): updates skip it. Press p to unpin.", p.version, p.why), AMBER);
            }
            match &l.previous {
                Some(v) => push(&mut self.text, &format!("Previous version kept: {v}. Press b to go back to it."), TEXT),
                None => push(&mut self.text, "No earlier version is kept to go back to.", MUTED),
            }
            if !l.history.is_empty() {
                push(&mut self.text, "", TEXT);
                push(&mut self.text, "VERSION HISTORY", ACCENT);
                for h in l.history.iter().rev() {
                    push(&mut self.text, &format!("{} · {}", h.version, h.action), MUTED);
                }
            }
            let plan = self.store.plan_remove(&cx.user(), &self.lives, &l);
            push(&mut self.text, "", TEXT);
            push(&mut self.text, "DATA AND USE", ACCENT);
            if plan.data.is_empty() && plan.vault.is_empty() {
                push(&mut self.text, "It keeps no data of its own.", MUTED);
            }
            for (n, b) in &plan.data {
                push(&mut self.text, &format!("Data folder: {n} ({})", size_text(*b)), TEXT);
            }
            for v in &plan.vault {
                push(&mut self.text, &format!("Vault entry named after it: {v}"), TEXT);
            }
            if plan.cached > 0 {
                push(&mut self.text, &format!("Kept package copies: {}", size_text(plan.cached)), MUTED);
            }
            if plan.dependents.is_empty() {
                push(&mut self.text, "Nothing installed depends on it.", MUTED);
            } else {
                push(&mut self.text, &format!("Used by: {}", plan.dependents.join(", ")), AMBER);
            }
            push(&mut self.text, "", TEXT);
        }
        push(&mut self.text, "WHAT IT CAN DO", ACCENT);
        if e.permissions.is_empty() {
            push(&mut self.text, if e.ty == IType::App { "It is part of the system, under your account's permissions." } else { "No extra access is listed." }, MUTED);
        }
        for p in &e.permissions {
            push(&mut self.text, &format!("• {p}"), AMBER);
        }
        push(&mut self.text, "", TEXT);
        push(&mut self.text, "DETAILS", ACCENT);
        let scope = if e.ty == IType::App { "the whole system".to_string() } else if e.scope == iyakki_store_model::skills::Scope::Shared { "everyone".into() } else { "only you".into() };
        for (k, v) in [
            ("Type", e.ty.one().to_string()),
            ("Licence", if e.license.is_empty() { String::new() } else { format!("{}{}", e.license, if permissive(&e.license) { " (permissive)" } else { "" }) }),
            ("Trust", format!("{}: {}", e.level.label(), e.trust_label)),
            ("For", scope),
            ("Extends", e.target.as_deref().map(|t| format!("{} ({})", if t == "any" { "any tile".to_string() } else { t.to_uppercase() }, e.ext_kind.clone().unwrap_or_default())).unwrap_or_default()),
            ("Source", e.source.clone()),
            ("Categories", e.categories.join(", ")),
            ("Size", size_text(e.size)),
            ("Status", e.status.label()),
        ] {
            if !v.is_empty() {
                push(&mut self.text, &format!("{k}: {v}"), MUTED);
            }
        }
        if !e.files.is_empty() {
            push(&mut self.text, "", TEXT);
            push(&mut self.text, "FILES", ACCENT);
            for f in &e.files {
                push(&mut self.text, f, MUTED);
            }
        }
        self.text.scroll = usize::MAX / 4;
    }

    pub fn render_inst_detail(&mut self, g: &mut Gfx, body: R, s: f32, cx: &dyn StorePort) {
        let Some(e) = self.iselected() else {
            self.idetail = None;
            self.mode = Mode::Browse;
            return;
        };
        self.rebuild_itext(&e, cx);
        let life = self.life_of(&e.key).cloned();
        let shown = self.shown_title(&e).to_string();
        let (x, w) = (body.x, body.w);
        let mut y = body.y;
        g.button(x, y, 13.0 * s, "Back (Esc)", MUTED, Event::Tab(307));
        y += 40.0 * s;
        let d = 64.0 * s;
        let c = type_color(e.ty);
        g.rrect(x, y, d, d, d * 0.22, fx::over(fx::WELL, fx::with_alpha(c, 70)));
        g.rrect_outline(x, y, d, d, d * 0.22, 1.2, fx::with_alpha(c, 200));
        let letter: String = shown.chars().next().map(|ch| ch.to_uppercase().collect()).unwrap_or_default();
        let lw = g.text_width(d * 0.5, &letter, Face::Bold);
        g.text(x + (d - lw) / 2.0, y + (d - g.line_height(d * 0.5, Face::Bold)) / 2.0, d * 0.5, fx::readable(c, fx::WELL, 4.5), &letter, Face::Bold);
        let tx = x + d + 16.0 * s;
        let title = g.fit(24.0 * s, &shown, Face::Bold, w - d - 16.0 * s);
        g.text(tx, y, 24.0 * s, TEXT, &title, Face::Bold);
        let real = if shown != e.title { format!("“{}” · ", e.title) } else { String::new() };
        let facts = [format!("{real}{}", if e.publisher.is_empty() { String::new() } else { format!("by {}", e.publisher) }), if e.version == "-" { String::new() } else { format!("version {}", e.version) }, size_text(e.size), e.license.clone()].into_iter().filter(|t| !t.is_empty() && t != "“” · ").collect::<Vec<_>>().join("  ·  ");
        let facts = g.fit(13.0 * s, &facts, Face::Sans, w - d - 16.0 * s);
        g.text(tx, y + 32.0 * s, 13.0 * s, MUTED, &facts, Face::Sans);
        let mut tip = self.tip.take();
        let mut bx = tx;
        bx += badge(g, bx, y + 54.0 * s, s, e.level, &mut tip) + 8.0 * s;
        self.tip = tip;
        bx += fx::chip(g, bx, y + 54.0 * s, s, e.ty.one(), c, false) + 8.0 * s;
        if let Some(t) = &e.target {
            bx += fx::chip(g, bx, y + 54.0 * s, s, &for_chip(t), rgb(240, 120, 220), false) + 8.0 * s;
        }
        let chip_text = match &life {
            Some(l) if matches!(e.status, Status::On) => l.check.label(),
            _ => e.status.label(),
        };
        fx::chip(g, bx, y + 54.0 * s, s, &chip_text, status_color(&e.status), matches!(e.status, Status::Update(_)));
        y += d + 16.0 * s;
        let plain = g.fit(12.0 * s, &format!("{}: {}", e.level.label(), e.level.plain()), Face::Sans, w);
        g.text(x, y, 12.0 * s, level_color(e.level), &plain, Face::Sans);
        y += 22.0 * s;
        // the buttons wrap onto more lines when the window is narrow
        let bh = 14.0 * 2.1 * s;
        let mut bx = x;
        let mut add = |g: &mut Gfx, y: &mut f32, label: &str, col: [u8; 4], ev: usize| {
            let bw = g.text_width(14.0 * s, label, Face::Bold) + 14.0 * 1.7 * s;
            if bx + bw > x + w && bx > x {
                bx = x;
                *y += bh + 6.0 * s;
            }
            g.button(bx, *y, 14.0 * s, label, col, Event::Tab(ev));
            bx += bw + 8.0 * s;
        };
        if e.open.is_some() {
            add(g, &mut y, "Open (o)", ACCENT, 240);
        }
        if let Status::Update(v) = &e.status {
            if life.as_ref().is_some_and(|l| l.pinned.is_none()) || life.is_none() {
                add(g, &mut y, &format!("Update to {v} (u)"), OK, 243);
            }
        } else if e.ty == IType::Cli && life.as_ref().is_some_and(|l| l.entry.ty == IType::Cli) {
            add(g, &mut y, "Update to the newest (u)", ACCENT, 243);
        }
        if life.as_ref().is_some_and(|l| l.can_rollback()) {
            add(g, &mut y, &format!("Go back to {} (b)", life.as_ref().and_then(|l| l.previous.clone()).unwrap_or_default()), AMBER, 244);
        }
        if let Some(l) = &life {
            if l.pinned.is_some() {
                add(g, &mut y, "Unpin (p)", MUTED, 245);
            } else if l.can_pin() {
                add(g, &mut y, "Pin this version (p)", MUTED, 245);
            }
        }
        if e.can_toggle {
            add(g, &mut y, if e.status == Status::Off { "Turn on (d)" } else { "Turn off (d)" }, MUTED, 241);
        }
        add(g, &mut y, "Your title (e)", MUTED, 246);
        add(g, &mut y, "Tags (t)", MUTED, 247);
        add(g, &mut y, "Move to a group (m)", MUTED, 248);
        if e.removable {
            add(g, &mut y, "Remove (r)", ERR, 242);
        }
        y += bh + 10.0 * s;
        y += self.render_rating(g, x, y, w, s);
        let r = R::new(x, y, w, (body.y + body.h - y).max(40.0 * s));
        fx::panel(g, r, s, ACCENT);
        let inner = R::new(r.x + 16.0 * s, r.y + 10.0 * s, r.w - 32.0 * s, (r.h - 20.0 * s).max(16.0 * s));
        self.text.render(g, inner, 13.0 * s, Face::Sans);
    }
}
