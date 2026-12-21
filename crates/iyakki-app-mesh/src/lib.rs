//! MESH as an SDK app (migration of the native tile to the UI SDK, owner decision 2026-11-26): look at and change a Consul cluster. Four pages as tabs:
//! **Services** (each with its tags, and the instances of one with their health and the failing check in words), **Nodes**, **Key/Value** (browse into folders,
//! read, change, add and delete a key) and **Setup** (the address and the ACL token, administrators only). As `UiApp` over a [`MeshPort`]; it does what the
//! MESH tile (`iyakki-tile-mesh`) does.
//!
//! * The app makes no request and reads no vault: it hands the port an [`Ask`] and takes the answers on every beat. A refusal (no address yet, a host the
//!   account may not reach) comes back as a sentence. The token is typed into a secret field and goes to the port; it is never drawn or logged.
//! * A change to the key/value store is audited before it is sent; a delete is asked in a Material dialog first (y or Enter confirms, n or Esc cancels).
//! * The connection and a key are edited in Material form dialogs.
//!
//! The chat tools of the page are in `chat_tools.rs` (`tool_specs`, `MeshApp::run_tool`; row F-SDK-1000). Not in this app: a WASM tile. Every colour is the
//! Look's, every size the skin's; every list scrolls by wheel, trackpad, a finger and keys.

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::hitclip::HitClip;
use iyakki_ui_sdk::mesh::{Ask, ClusterInfo, Health, Instance, Loaded, MemMesh, MeshPort, NodeInfo, SaveError, ServiceInfo};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::tabs::TabStrip;
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::{Radius, Space};
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

mod chat_tools;
pub use chat_tools::tool_specs;

#[cfg(feature = "tile")]
pub mod core_port;
#[cfg(all(target_arch = "wasm32", feature = "tile"))]
mod guest;

/// `tile.wasm`: the wasm32 build of this app (`cargo build --release --lib --target wasm32-unknown-unknown -p iyakki-app-mesh --features tile`, recorded in
/// `tile.wasm.sha256`), the module the browser host serves as the MESH tile (F-SDK-2201). `tests/wasm32_guest.rs` builds it again and checks it behaves.
#[cfg(not(target_arch = "wasm32"))]
pub const TILE_WASM: &[u8] = include_bytes!("../tile.wasm");

/// The capabilities the tile asks for (the same as `tile_caps` in `app.toml`): the browser tile host serves the `mesh` domain (`tilemesh.rs`) and the dock.
pub const TILE_CAPS: [&str; 2] = ["mesh", "dock"];

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "mesh";

/// The colour of the tile: the Look's cyan (the older tile's teal), so no colour is written here.
pub fn accent(th: &Theme) -> [u8; 4] {
    th.cyan
}

pub const HINT: &str = "← → or 1-4 tabs · ↑↓ choose · Enter open · r refresh · n new key · Esc back";

/// Every key and click, one per line (the help popup).
pub const HELP: [&str; 7] = [
    "MESH looks at a Consul cluster: its services and their health, its machines and its key/value store. An administrator sets the address in Setup.",
    "Left / Right or 1 to 4 · Services, Nodes, Key/Value, Setup      Up / Down · choose a row      Enter or a second tap · open it",
    "Esc or Backspace · back out of a service, a value or a folder (Esc on the first page leaves)      r · load again",
    "Key/Value · n new key, e change the value shown, d delete the key shown (asks first), Backspace up a folder",
    "Setup · c change the connection (administrators), t test it",
    "The ACL token goes into the system vault and is never shown; every change to the store is written to the audit log.",
    "Every request is checked against your account's host policy first.",
];

// ---- action numbers (a hit region's action)
const A_TABS: u32 = 10;
const A_CHANGE: u32 = 40;
const A_TEST: u32 = 41;
const A_NEW: u32 = 42;
const A_EDIT: u32 = 43;
const A_DELETE: u32 = 44;
const A_UP: u32 = 45;
const A_REFRESH: u32 = 46;
const A_OPEN: u32 = 47;
const A_BACK: u32 = 48;
const A_DISMISS: u32 = 65;
const A_SCROLL: u32 = 70;
const A_FORM: u32 = 600;
const A_CONFIRM: u32 = 2000;
/// A row of the open list is `A_ROW + i`.
const A_ROW: u32 = 100;

// ---- named proportions
const BOTH_SIDES: f32 = 2.0;
/// The most lines of the last answer that are shown.
const STATUS_LINES: usize = 3;
/// The width of the coloured bar at the left of a row, in text sizes.
const BAR_EM: f32 = 0.3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Services,
    Nodes,
    Kv,
    Setup,
}

const TABS: [(Tab, &str); 4] = [(Tab::Services, "Services"), (Tab::Nodes, "Nodes"), (Tab::Kv, "Key/Value"), (Tab::Setup, "Setup")];

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Mode {
    Browse,
    /// The instances of one service.
    Instances(String),
    /// One key's value.
    Value(String, String),
}

/// What a row's bar says.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Accent,
    Ok,
    Warn,
    Err,
}

/// A row of the open list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub title: String,
    pub sub: String,
    pub tone: Tone,
}

enum Edit {
    Config,
    NewKey,
    EditKey(String),
}

pub struct MeshApp {
    port: Box<dyn MeshPort>,
    tab: Tab,
    mode: Mode,
    sel: usize,
    cluster: Option<ClusterInfo>,
    services: Vec<ServiceInfo>,
    nodes: Vec<NodeInfo>,
    instances: Vec<Instance>,
    prefix: String,
    keys: Vec<String>,
    address: String,
    busy: usize,
    status: Option<(String, bool)>,
    form: Option<(Edit, ModalForm)>,
    /// The key a delete is being asked about, and its dialog.
    confirm: Option<(String, Dialog)>,
    /// F-SDK-811a: the delete card after its answer, drawn until its exit is over; `now` is the host clock of the last event or frame.
    fading: Option<Dialog>,
    now: u64,
    tabs: TabStrip,
    scroll: ScrollArea,
    /// Where each row of the open list was drawn last frame (top, height).
    tops: Vec<(f32, f32)>,
    /// The port has been asked for the saved address (a deferred app does it at its first heartbeat).
    loaded: bool,
    /// KI-23100: the page a chat tool asked for whose answer was still on its way; the tool's next call collects it instead of asking again (asking again could never finish).
    pub(crate) tool_wait: Option<(Tab, Mode, String)>,
}

impl MeshApp {
    /// The app over a port; with an address the first page is loaded now, without one it opens on Setup.
    pub fn new(port: Box<dyn MeshPort>) -> MeshApp {
        let mut app = MeshApp::deferred(port);
        app.load();
        app
    }

    /// The app over a port that is not asked yet: the first heartbeat asks. A WASM tile starts like this, because its door to the core opens with the
    /// first event, not while the module is being made.
    pub fn deferred(port: Box<dyn MeshPort>) -> MeshApp {
        let labels: Vec<&str> = TABS.iter().map(|t| t.1).collect();
        let mut tabs = TabStrip::tabs(A_TABS, &labels);
        tabs.set_selected(TABS.iter().position(|t| t.0 == Tab::Services).unwrap_or(0));
        MeshApp { port, tab: Tab::Services, mode: Mode::Browse, sel: 0, cluster: None, services: vec![], nodes: vec![], instances: vec![], prefix: String::new(), keys: vec![], address: String::new(), busy: 0, status: None, form: None, confirm: None, fading: None, now: 0, tabs, scroll: ScrollArea::new(A_SCROLL), tops: Vec::new(), loaded: false, tool_wait: None }
    }

    /// Ask the port for the saved address: with one the first page is loaded now, without one the app opens on Setup.
    fn load(&mut self) {
        self.loaded = true;
        self.address = self.port.address();
        self.tab = if self.address.is_empty() { Tab::Setup } else { Tab::Services };
        self.tabs.set_selected(TABS.iter().position(|t| t.0 == self.tab).unwrap_or(0));
        if self.tab != Tab::Setup {
            self.refresh();
        }
    }

    /// An app over a demo cluster: what a host shows before it has the core.
    pub fn empty() -> MeshApp {
        MeshApp::new(Box::new(MemMesh::new("")))
    }

    // ---- what a test reads
    pub fn tab(&self) -> Tab {
        self.tab
    }
    pub fn mode(&self) -> &Mode {
        &self.mode
    }
    pub fn chosen(&self) -> usize {
        self.sel
    }
    pub fn status(&self) -> Option<&(String, bool)> {
        self.status.as_ref()
    }
    pub fn cluster(&self) -> Option<&ClusterInfo> {
        self.cluster.as_ref()
    }
    pub fn service_names(&self) -> Vec<&str> {
        self.services.iter().map(|s| s.name.as_str()).collect()
    }
    pub fn key_names(&self) -> &[String] {
        &self.keys
    }
    pub fn prefix(&self) -> &str {
        &self.prefix
    }
    pub fn busy(&self) -> usize {
        self.busy
    }
    pub fn in_form(&self) -> bool {
        self.form.is_some()
    }
    pub fn form_error(&self) -> Option<String> {
        self.form.as_ref().and_then(|(_, f)| f.error().map(String::from))
    }
    pub fn confirming(&self) -> Option<&str> {
        self.confirm.as_ref().map(|c| c.0.as_str())
    }
    /// Set the text of field `i` of the open form (what typing it would do).
    pub fn set_field(&mut self, i: usize, text: &str) {
        if let Some((_, f)) = self.form.as_mut() {
            f.set_value(i, text);
        }
    }
    /// Press Save on the open form.
    pub fn submit_form(&mut self) {
        self.form_done(FormEvent::Submit);
    }

    fn say(&mut self, text: impl Into<String>, ok: bool) {
        self.status = Some((text.into(), ok));
    }

    fn ask(&mut self, a: Ask) {
        match self.port.ask(a) {
            Ok(()) => self.busy += 1,
            Err(e) => self.status = Some((e, false)),
        }
    }

    /// Load what the open page shows.
    pub fn refresh(&mut self) {
        self.status = None;
        match (self.tab, self.mode.clone()) {
            (Tab::Services, Mode::Instances(name)) => self.ask(Ask::Instances(name)),
            (Tab::Services, _) => {
                self.ask(Ask::Cluster);
                self.ask(Ask::Services);
            }
            (Tab::Nodes, _) => {
                self.ask(Ask::Cluster);
                self.ask(Ask::Nodes);
            }
            (Tab::Kv, _) => self.ask(Ask::Keys(self.prefix.clone())),
            (Tab::Setup, _) => {
                if !self.address.is_empty() {
                    self.ask(Ask::Cluster);
                }
            }
        }
    }

    /// Take the answers that came in.
    pub fn poll(&mut self) {
        for l in self.port.answers() {
            self.busy = self.busy.saturating_sub(1);
            match l {
                Loaded::Cluster(r) => match r {
                    Ok(c) => self.cluster = Some(c),
                    Err(e) => self.say(e, false),
                },
                Loaded::Services(r) => match r {
                    Ok(s) => {
                        self.services = s;
                        self.sel = self.sel.min(self.services.len().saturating_sub(1));
                    }
                    Err(e) => self.say(e, false),
                },
                Loaded::Instances(name, r) => match r {
                    Ok(i) => {
                        if matches!(&self.mode, Mode::Instances(n) if *n == name) {
                            self.instances = i;
                            self.sel = 0;
                        }
                    }
                    Err(e) => self.say(e, false),
                },
                Loaded::Nodes(r) => match r {
                    Ok(n) => {
                        self.nodes = n;
                        self.sel = self.sel.min(self.nodes.len().saturating_sub(1));
                    }
                    Err(e) => self.say(e, false),
                },
                Loaded::Keys(prefix, r) => match r {
                    Ok(k) => {
                        if prefix == self.prefix {
                            self.keys = k;
                            self.sel = self.sel.min(self.keys.len().saturating_sub(1));
                        }
                    }
                    Err(e) => self.say(e, false),
                },
                Loaded::Value(key, r) => match r {
                    Ok(Some(v)) => {
                        self.mode = Mode::Value(key, v);
                        self.scroll.to_top();
                    }
                    Ok(None) => self.say(format!("{key} has no value (it may have been deleted)."), false),
                    Err(e) => self.say(e, false),
                },
                Loaded::Changed(what, r) => match r {
                    Ok(()) => {
                        self.mode = Mode::Browse;
                        self.refresh();
                        self.say(what, true);
                    }
                    Err(e) => self.say(e, false),
                },
            }
        }
    }

    /// The rows of the open list.
    pub fn rows(&self) -> Vec<Row> {
        match (self.tab, &self.mode) {
            (Tab::Services, Mode::Instances(_)) => self
                .instances
                .iter()
                .map(|i| {
                    let bad: Vec<String> = i.checks.iter().filter(|c| c.status != Health::Passing).map(|c| format!("{}: {}", c.name, if c.output.is_empty() { c.status.label() } else { c.output.trim() })).collect();
                    Row { title: format!("{}   {}:{}", i.node, i.address, i.port), sub: if bad.is_empty() { format!("{} · {} check(s) ok", i.status.label(), i.checks.len()) } else { format!("{} · {}", i.status.label(), bad.join(" · ")) }, tone: health_tone(i.status) }
                })
                .collect(),
            (Tab::Services, _) => self.services.iter().map(|s| Row { title: s.name.clone(), sub: if s.tags.is_empty() { "no tags".into() } else { s.tags.join(", ") }, tone: Tone::Accent }).collect(),
            (Tab::Nodes, _) => self.nodes.iter().map(|n| Row { title: n.name.clone(), sub: n.address.clone(), tone: Tone::Accent }).collect(),
            (Tab::Kv, _) => self
                .keys
                .iter()
                .map(|k| {
                    let name = k.strip_prefix(self.prefix.as_str()).unwrap_or(k);
                    let folder = name.ends_with('/');
                    Row { title: name.to_string(), sub: if folder { "folder · Enter opens it".into() } else { "value · Enter shows it".into() }, tone: if folder { Tone::Warn } else { Tone::Accent } }
                })
                .collect(),
            (Tab::Setup, _) => vec![],
        }
    }

    fn is_list(&self) -> bool {
        self.tab != Tab::Setup && !matches!(self.mode, Mode::Value(..))
    }

    pub fn set_tab(&mut self, tab: Tab) {
        if self.tab != tab || self.mode != Mode::Browse {
            self.tab = tab;
            self.mode = Mode::Browse;
            self.sel = 0;
            self.scroll.to_top();
            self.tops.clear();
            self.tabs.set_selected(TABS.iter().position(|t| t.0 == tab).unwrap_or(0));
            self.refresh();
        }
    }

    pub fn choose(&mut self, i: usize) {
        self.sel = i.min(self.rows().len().saturating_sub(1));
        if let Some(&(top, h)) = self.tops.get(self.sel) {
            self.scroll.ensure_visible(top, h);
        }
    }

    pub fn open_selected(&mut self) {
        match self.tab {
            Tab::Services if self.mode == Mode::Browse => {
                if let Some(s) = self.services.get(self.sel) {
                    self.mode = Mode::Instances(s.name.clone());
                    self.instances.clear();
                    self.sel = 0;
                    self.scroll.to_top();
                    self.refresh();
                }
            }
            Tab::Kv if self.mode == Mode::Browse => {
                let Some(k) = self.keys.get(self.sel).cloned() else { return };
                if k.ends_with('/') {
                    self.prefix = k;
                    self.sel = 0;
                    self.keys.clear();
                    self.scroll.to_top();
                    self.refresh();
                } else {
                    self.port.audit("mesh.kv.get", &k);
                    self.ask(Ask::Value(k));
                }
            }
            _ => {}
        }
    }

    fn up_a_folder(&mut self) {
        let trimmed = self.prefix.trim_end_matches('/');
        self.prefix = trimmed.rfind('/').map_or(String::new(), |i| trimmed[..=i].to_string());
        self.sel = 0;
        self.scroll.to_top();
        self.refresh();
    }

    /// Back out of a service or a value (the page stays).
    fn back_out(&mut self) {
        self.mode = Mode::Browse;
        if self.tab == Tab::Services {
            self.sel = 0;
        }
        self.scroll.to_top();
    }

    // ---- the forms and the question
    pub fn open_config(&mut self) {
        if !self.port.can_configure() {
            self.say("Only an administrator can change the connection.", false);
            return;
        }
        let f = ModalForm::new(A_FORM, "Consul connection").with_submit("Save").text("Address", &self.address, "http://consul.local:8500").secret("ACL token (optional)", "stored in the system vault; leave empty to keep the current one");
        self.form = Some((Edit::Config, f));
    }

    pub fn open_new_key(&mut self) {
        let f = ModalForm::new(A_FORM, "New key").with_submit("Save").text("Key", &self.prefix, "app/color").text("Value", "", "text");
        self.form = Some((Edit::NewKey, f));
    }

    pub fn open_edit(&mut self) {
        if let Mode::Value(key, v) = self.mode.clone() {
            let f = ModalForm::new(A_FORM, &format!("Change {key}")).with_submit("Save").text("Value", &v, "text");
            self.form = Some((Edit::EditKey(key), f));
        }
    }

    pub fn ask_delete(&mut self) {
        if let Mode::Value(key, _) = &self.mode {
            let d = Dialog::ask(A_CONFIRM, "Delete this key?", &format!("Delete {key} from Consul?"), "Delete", true);
            self.confirm = Some((key.clone(), d));
        }
    }

    fn form_done(&mut self, e: FormEvent) {
        match e {
            FormEvent::Cancel => self.form = None,
            FormEvent::Submit => {
                let Some((edit, form)) = self.form.take() else { return };
                self.submit(edit, form);
            }
            _ => {}
        }
    }

    fn submit(&mut self, edit: Edit, mut form: ModalForm) {
        match edit {
            Edit::Config => {
                let token = form.raw(1);
                match self.port.save_connection(&form.value(0), &token) {
                    Ok(addr) => {
                        self.address = addr;
                        self.cluster = None;
                        self.refresh();
                        self.say("Saved. Checking the connection…", true);
                    }
                    Err(SaveError::Address(e)) => {
                        form.set_error(Some(&e));
                        self.form = Some((Edit::Config, form));
                    }
                    Err(SaveError::Other(e)) => self.say(e, false),
                }
            }
            Edit::NewKey | Edit::EditKey(_) => {
                let (key, value) = match &edit {
                    Edit::EditKey(k) => (k.clone(), form.raw(0)),
                    _ => (form.value(0), form.raw(1)),
                };
                if key.trim().is_empty() {
                    form.set_error(Some("Type the key."));
                    self.form = Some((edit, form));
                    return;
                }
                self.port.audit("mesh.kv.put", &key);
                self.mode = Mode::Browse;
                self.ask(Ask::Put(key, value));
            }
        }
    }

    /// The card is answered: start its exit and keep it until `view` finds it closed.
    fn fade(&mut self, d: Dialog) {
        d.dismiss(self.now);
        self.fading = Some(d);
    }

    pub fn run_delete(&mut self) {
        let Some((key, d)) = self.confirm.take() else { return };
        self.fade(d);
        self.port.audit("mesh.kv.delete", &key);
        self.mode = Mode::Browse;
        self.ask(Ask::Delete(key));
    }

    pub fn test_connection(&mut self) {
        let host = self.port.host_of(&self.address.clone());
        self.port.audit("mesh.test", &host);
        self.cluster = None;
        self.refresh();
        if self.address.is_empty() {
            self.say("No Consul address yet.", false);
        }
    }

    fn form_event(&mut self, ev: &UiEvent) {
        let Some((_, form)) = self.form.as_mut() else { return };
        let r = match ev {
            UiEvent::Action(a) if form.owns(*a) => form.action(*a),
            UiEvent::Key(k) => form.key(*k),
            UiEvent::KeyMod(k, m) => form.key_mod(*k, m.shift),
            UiEvent::Text(t) => form.text_in(t),
            UiEvent::Wheel(n) => {
                form.wheel(*n);
                FormEvent::None
            }
            _ => FormEvent::None,
        };
        self.form_done(r);
    }

    fn confirm_event(&mut self, ev: &UiEvent) {
        match ev {
            UiEvent::Key(UiKey::Char('y')) | UiEvent::Key(UiKey::Enter) => return self.run_delete(),
            UiEvent::Key(UiKey::Char('n')) => {
                if let Some((_, d)) = self.confirm.take() {
                    self.fade(d);
                }
                return;
            }
            _ => {}
        }
        let r = match (ev, self.confirm.as_mut().map(|c| &mut c.1)) {
            (UiEvent::Action(a), Some(d)) if d.owns(*a) => d.action(*a),
            (UiEvent::Key(k), Some(d)) => d.key(*k),
            (UiEvent::KeyMod(k, m), Some(d)) => d.key_mod(*k, m.shift),
            (UiEvent::Pointer(p), Some(d)) => {
                d.pointer(p);
                DialogEvent::None
            }
            _ => DialogEvent::None,
        };
        match r {
            DialogEvent::Answer(id) if id == "confirm" => self.run_delete(),
            DialogEvent::Answer(_) | DialogEvent::Cancel => {
                if let Some((_, d)) = self.confirm.take() {
                    self.fade(d);
                }
            }
            _ => {}
        }
    }

    fn page_event(&mut self, ev: &UiEvent) -> Flow {
        let step = |t: Tab, d: i32| -> Tab {
            let i = TABS.iter().position(|x| x.0 == t).unwrap_or(0) as i32;
            TABS[(i + d).rem_euclid(TABS.len() as i32) as usize].0
        };
        match ev {
            UiEvent::Key(UiKey::Esc) => match self.mode {
                Mode::Browse => return Flow::Back,
                _ => self.back_out(),
            },
            UiEvent::Key(UiKey::Backspace) => match self.mode {
                Mode::Browse if self.tab == Tab::Kv && !self.prefix.is_empty() => self.up_a_folder(),
                Mode::Browse => {}
                _ => self.back_out(),
            },
            UiEvent::Key(UiKey::Left) => self.set_tab(step(self.tab, -1)),
            UiEvent::Key(UiKey::Right) | UiEvent::Key(UiKey::Tab) => self.set_tab(step(self.tab, 1)),
            UiEvent::KeyMod(UiKey::Tab, m) => self.set_tab(step(self.tab, if m.shift { -1 } else { 1 })),
            UiEvent::Key(UiKey::Char(c @ '1'..='4')) if self.mode == Mode::Browse => self.set_tab(TABS[*c as usize - '1' as usize].0),
            UiEvent::Action(a) if self.tabs.owns(*a) => {
                self.tabs.action(*a);
                if let Some(i) = self.tabs.take_changed() {
                    if let Some(t) = TABS.get(i) {
                        self.set_tab(t.0);
                    }
                }
            }
            UiEvent::Action(A_DISMISS) => self.status = None,
            UiEvent::Action(A_CHANGE) | UiEvent::Key(UiKey::Char('c')) if self.tab == Tab::Setup => self.open_config(),
            UiEvent::Action(A_TEST) | UiEvent::Key(UiKey::Char('t')) if self.tab == Tab::Setup => self.test_connection(),
            UiEvent::Action(A_NEW) | UiEvent::Key(UiKey::Char('n')) if self.tab == Tab::Kv => self.open_new_key(),
            UiEvent::Action(A_EDIT) | UiEvent::Key(UiKey::Char('e')) => self.open_edit(),
            UiEvent::Action(A_DELETE) | UiEvent::Key(UiKey::Char('d')) => self.ask_delete(),
            UiEvent::Action(A_UP) => self.up_a_folder(),
            UiEvent::Action(A_BACK) => self.back_out(),
            UiEvent::Action(A_OPEN) | UiEvent::Key(UiKey::Enter) => self.open_selected(),
            UiEvent::Action(A_REFRESH) | UiEvent::Key(UiKey::Char('r')) => self.refresh(),
            UiEvent::Action(a) if (A_ROW..A_ROW + self.rows().len() as u32).contains(a) => {
                let i = (*a - A_ROW) as usize;
                if i == self.sel {
                    self.open_selected();
                } else {
                    self.choose(i);
                }
            }
            UiEvent::Key(UiKey::Up) if self.is_list() => self.choose(self.sel.saturating_sub(1)),
            UiEvent::Key(UiKey::Down) if self.is_list() => self.choose(self.sel + 1),
            UiEvent::Key(UiKey::PageUp) if self.is_list() => self.choose(self.sel.saturating_sub(10)),
            UiEvent::Key(UiKey::PageDown) if self.is_list() => self.choose(self.sel + 10),
            UiEvent::Key(UiKey::Home) if self.is_list() => self.choose(0),
            UiEvent::Key(UiKey::End) if self.is_list() => self.choose(usize::MAX),
            other => {
                self.scroll.event(other);
            }
        }
        Flow::Stay
    }
}

fn health_tone(h: Health) -> Tone {
    match h {
        Health::Passing => Tone::Ok,
        Health::Warning => Tone::Warn,
        Health::Critical => Tone::Err,
    }
}

fn tone_color(th: &Theme, t: Tone) -> [u8; 4] {
    match t {
        Tone::Accent => th.accent,
        Tone::Ok => th.ok,
        Tone::Warn => th.amber,
        Tone::Err => th.err,
    }
}

impl MeshApp {
    fn row_height(&self, m: &Metrics) -> f32 {
        let (body, small) = (m.size(TypeRole::Body), m.size(TypeRole::Small));
        (BOTH_SIDES * m.gap(Space::Md) + m.leading(body) + m.leading(small)).max(m.min_target())
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_row(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, i: usize, d: &Row, at: (f32, f32), w: f32, h: f32) {
        let (body, small) = (m.size(TypeRole::Body), m.size(TypeRole::Small));
        let pad = m.gap(Space::Md);
        let on = i == self.sel;
        let r = Rect::new(at.0, at.1, w, h);
        widgets::surface(c, th, m, r, if on { th.card_sel } else { th.card }, Radius::Sm, false);
        if on {
            c.outline(r, m.radius(Radius::Sm), m.tokens.focus_width(), th.accent);
        }
        let bar = Rect::new(r.x, r.y + m.gap(Space::Xs), m.em(BAR_EM), r.h - BOTH_SIDES * m.gap(Space::Xs));
        c.rect(bar, tone_color(th, d.tone));
        c.hit(r, Hit::new(A_ROW + i as u32, d.title.clone(), Role::ListItem).with_state(if on { Hit::SELECTED } else { 0 }).with_value(d.sub.clone()));
        let title = fit(c, body, &d.title, TextStyle::Bold, (w - BOTH_SIDES * pad).max(0.0));
        let ty = r.y + (h - m.leading(body) - m.leading(small)) / BOTH_SIDES;
        c.text(r.x + pad, ty, body, th.text, &title, TextStyle::Bold);
        let sub = fit(c, small, &d.sub, TextStyle::Regular, (w - BOTH_SIDES * pad).max(0.0));
        c.text(r.x + pad, ty + m.leading(body), small, th.muted, &sub, TextStyle::Regular);
    }

    fn draw_list(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let rows = self.rows();
        let gap = m.gap(Space::Xs);
        let mut scroll = std::mem::replace(&mut self.scroll, ScrollArea::new(A_SCROLL));
        let mut tops = Vec::new();
        if rows.is_empty() && self.busy == 0 {
            let msg = match (self.tab, &self.mode) {
                (Tab::Kv, _) => "Nothing under this folder. Add a key with New key.",
                (_, Mode::Instances(_)) => "No instances are registered for this service.",
                _ => "Nothing registered.",
            };
            c.text(area.x, area.y, m.size(TypeRole::Body), th.dim, msg, TextStyle::Regular);
        }
        let h = self.row_height(m);
        scroll.draw(c, th, m, area, &mut |cc0, view| {
            let mut cc = HitClip::over(cc0, view, m.min_target());
            let mut y = 0.0;
            for (i, d) in rows.iter().enumerate() {
                tops.push((y, h));
                if y + h >= view.top && y <= view.top + view.h {
                    self.draw_row(&mut cc, th, m, i, d, (0.0, y), view.w, h);
                }
                y += h + gap;
            }
            y
        });
        self.scroll = scroll;
        self.tops = tops;
    }

    fn draw_value(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, key: &str, value: &str) {
        let (body, large) = (m.size(TypeRole::Body), m.size(TypeRole::Large));
        let pad = m.gap(Space::Md);
        let mut scroll = std::mem::replace(&mut self.scroll, ScrollArea::new(A_SCROLL));
        scroll.draw(c, th, m, area, &mut |cc0, view| {
            let mut cc = HitClip::over(cc0, view, m.min_target());
            let c: &mut dyn Canvas = &mut cc;
            let t = fit(c, large, key, TextStyle::Bold, view.w);
            c.text(0.0, 0.0, large, th.text, &t, TextStyle::Bold);
            let y = m.leading(large) + m.gap(Space::Sm);
            let lines = wrap(c, body, TextStyle::Mono, if value.is_empty() { "(empty)" } else { value }, view.w - BOTH_SIDES * pad);
            let h = lines.len() as f32 * m.leading(body) + BOTH_SIDES * pad;
            let panel = Rect::new(0.0, y, view.w, h);
            widgets::surface(c, th, m, panel, th.well, Radius::Md, false);
            for (i, l) in lines.iter().enumerate() {
                c.text(pad, y + pad + i as f32 * m.leading(body), body, th.text, l, TextStyle::Mono);
            }
            c.hit(panel, Hit::new(0, format!("Value of {key}"), Role::Text).with_value(value));
            y + h
        });
        self.scroll = scroll;
    }

    fn draw_setup(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let (body, small) = (m.size(TypeRole::Body), m.size(TypeRole::Small));
        let pad = m.gap(Space::Md);
        let token = if self.port.has_token() { "stored in the system vault" } else { "none (fine when ACLs are off)" };
        let address = if self.address.is_empty() { "not set".to_string() } else { self.address.clone() };
        let admin = self.port.can_configure();
        let mut scroll = std::mem::replace(&mut self.scroll, ScrollArea::new(A_SCROLL));
        scroll.draw(c, th, m, area, &mut |cc0, view| {
            let mut cc = HitClip::over(cc0, view, m.min_target());
            let c: &mut dyn Canvas = &mut cc;
            let mut y = 0.0;
            for (title, sub) in [("Address", address.as_str()), ("ACL token", token)] {
                let h = BOTH_SIDES * pad + m.leading(body) + m.leading(small);
                let r = Rect::new(0.0, y, view.w, h);
                widgets::surface(c, th, m, r, th.card, Radius::Md, false);
                c.text(r.x + pad, r.y + pad, body, th.text, title, TextStyle::Bold);
                let s = fit(c, small, sub, TextStyle::Regular, view.w - BOTH_SIDES * pad);
                c.text(r.x + pad, r.y + pad + m.leading(body), small, th.muted, &s, TextStyle::Regular);
                c.hit(r, Hit::new(0, title, Role::Text).with_value(sub));
                y += h + m.gap(Space::Sm);
            }
            let specs = [ButtonSpec { enabled: admin, key_hint: Some("c"), ..ButtonSpec::new("Change", A_CHANGE, true) }, ButtonSpec { key_hint: Some("t"), ..ButtonSpec::new("Test", A_TEST, false) }];
            let end = widgets::button_flow(c, th, m, Rect::new(0.0, y, view.w, view.h), &specs);
            y = end.bottom + m.gap(Space::Sm);
            if !admin {
                let t = fit(c, small, "Only an administrator can change the connection.", TextStyle::Regular, view.w);
                c.text(0.0, y, small, th.dim, &t, TextStyle::Regular);
                y += m.leading(small);
            }
            y
        });
        self.scroll = scroll;
    }
}

impl UiApp for MeshApp {
    fn tool_specs(&self) -> Vec<iyakki_ui_sdk::assistant::ToolSpec> {
        chat_tools::tool_specs()
    }
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        MeshApp::run_tool(self, tool, args_json)
    }
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Mesh".into()
    }

    fn hint(&self) -> String {
        if self.form.is_some() {
            "Tab next field · Enter next or save · Esc cancel".into()
        } else if self.confirm.is_some() {
            "y delete · Esc cancel".into()
        } else {
            HINT.into()
        }
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    /// The keyboard walk (F-SDK-284, F-SDK-7495, lane W4-W2 2026-12-02): Tab and Shift+Tab move a focus ring over the buttons and tabs, Enter or Space press the
    /// focused one. Key decision: Tab used to step the tabs; Right and Left still do and each tab is a control the walk visits. A form (wants_keyboard) keeps Tab for its fields. Remove this method (and the test `the_keyboard_walk_reaches_every_button_and_tab`) to turn the walk off.
    fn wants_walk(&self) -> bool {
        true
    }

    fn wants_keyboard(&self) -> bool {
        self.form.is_some()
    }

    fn wants_all_keys(&self) -> bool {
        true
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.now = cx.now_ms;
        if matches!(ev, UiEvent::Tick) {
            if !self.loaded {
                self.load();
            }
            self.poll();
            return Flow::Stay;
        }
        let flow = if self.form.is_some() {
            self.form_event(ev);
            Flow::Stay
        } else if self.confirm.is_some() {
            self.confirm_event(ev);
            Flow::Stay
        } else {
            self.page_event(ev)
        };
        self.poll();
        flow
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = cx.colors_with_accent(accent(cx.colors()));
        let m = cx.metrics();
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        let g = m.gutter();
        let (x, width) = (g, (w - 2.0 * g).max(0.0));
        let gap = m.gap(Space::Md);
        let small = m.size(TypeRole::Small);
        let mut y = gap;
        y += self.tabs.draw(c, &th, &m, Rect::new(x, y, width, h)) + gap;

        // the cluster in one line, and that something is loading
        let mut line = self.cluster.as_ref().map(|k| format!("{} · Consul {} · leader {} · {} server(s)", k.datacenter, k.version, if k.leader.is_empty() { "none" } else { &k.leader }, k.peers.len())).unwrap_or_default();
        if self.busy > 0 {
            line = if line.is_empty() { "loading…".to_string() } else { format!("{line} · loading…") };
        }
        if !line.is_empty() {
            let t = fit(c, small, &line, TextStyle::Regular, width);
            c.text(x, y, small, if self.cluster.is_some() { th.ok } else { th.muted }, &t, TextStyle::Regular);
            c.hit(Rect::new(x, y, width, m.leading(small)), Hit::new(0, "Cluster", Role::Text).with_value(line.clone()));
            y += m.leading(small) + gap;
        }

        // the answer to the last action
        if let Some((text, good)) = self.status.clone() {
            let rows = wrap(c, small, TextStyle::Regular, &text, width);
            let top = y;
            for row in rows.iter().take(STATUS_LINES) {
                c.text(x, y, small, if good { th.ok } else { th.err }, row, TextStyle::Regular);
                y += m.leading(small);
            }
            c.hit(Rect::new(x, top, width, (y - top).max(m.min_target())), Hit::new(A_DISMISS, "Dismiss message", Role::Button).with_value(text));
            y += gap;
        }

        // the buttons of the page
        let have = !self.rows().is_empty();
        let mut specs: Vec<ButtonSpec> = Vec::new();
        match (self.tab, &self.mode) {
            (Tab::Setup, _) => {}
            (_, Mode::Value(..)) => {
                specs.push(ButtonSpec { key_hint: Some("e"), ..ButtonSpec::new("Change", A_EDIT, true) });
                specs.push(ButtonSpec { danger: true, key_hint: Some("d"), ..ButtonSpec::new("Delete", A_DELETE, false) });
                specs.push(ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Back", A_BACK, false) });
            }
            (Tab::Services, Mode::Instances(_)) => {
                specs.push(ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Back", A_BACK, false) });
                specs.push(ButtonSpec { key_hint: Some("r"), ..ButtonSpec::new("Refresh", A_REFRESH, false) });
            }
            (Tab::Kv, _) => {
                specs.push(ButtonSpec { enabled: have, key_hint: Some("Enter"), ..ButtonSpec::new("Open", A_OPEN, false) });
                specs.push(ButtonSpec { key_hint: Some("n"), ..ButtonSpec::new("New key", A_NEW, true) });
                if !self.prefix.is_empty() {
                    specs.push(ButtonSpec { key_hint: Some("Bksp"), ..ButtonSpec::new("Up a folder", A_UP, false) });
                }
                specs.push(ButtonSpec { key_hint: Some("r"), ..ButtonSpec::new("Refresh", A_REFRESH, false) });
            }
            (Tab::Services, _) => {
                specs.push(ButtonSpec { enabled: have, key_hint: Some("Enter"), ..ButtonSpec::new("Open", A_OPEN, false) });
                specs.push(ButtonSpec { key_hint: Some("r"), ..ButtonSpec::new("Refresh", A_REFRESH, false) });
            }
            (Tab::Nodes, _) => specs.push(ButtonSpec { key_hint: Some("r"), ..ButtonSpec::new("Refresh", A_REFRESH, false) }),
        }
        if !specs.is_empty() {
            let end = widgets::button_flow(c, &th, &m, Rect::new(x, y, width, h), &specs);
            y = end.bottom + gap;
        }
        // where the list is
        let crumb = match (self.tab, &self.mode) {
            (Tab::Kv, Mode::Browse) => Some(format!("Folder /{}", self.prefix)),
            (Tab::Services, Mode::Instances(n)) => Some(format!("Instances of {n}")),
            _ => None,
        };
        if let Some(t) = crumb {
            let t = fit(c, small, &t, TextStyle::Regular, width);
            c.text(x, y, small, th.muted, &t, TextStyle::Regular);
            y += m.leading(small) + gap;
        }

        let room = Rect::new(x, y, width, (h - y - g).max(0.0));
        match (self.tab, self.mode.clone()) {
            (Tab::Setup, _) => self.draw_setup(c, &th, &m, room),
            (_, Mode::Value(k, v)) => self.draw_value(c, &th, &m, room, &k, &v),
            _ => self.draw_list(c, &th, &m, room),
        }
        if let Some((_, f)) = &self.form {
            f.run(cx.now_ms);
            f.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h));
        }
        if let Some((_, d)) = &self.confirm {
            d.run(cx.now_ms);
            d.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h));
        }
        self.now = cx.now_ms;
        if let Some(d) = &self.fading {
            d.run(cx.now_ms);
            if d.is_closed(&m) {
                self.fading = None;
            } else {
                d.draw_closing(c, &th, &m, Rect::new(0.0, 0.0, w, h));
            }
        }
    }
}

#[cfg(test)]
mod tests;
