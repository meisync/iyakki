//! NET SCAN as an SDK app (owner decision 2026-11-26: every app on the UI SDK; moved from the native tile `iyakki-tile-scan`, F-NET-04): find what runs on
//! the local network and use it. Model servers (Ollama and others) can be added to Settings -> Models in one step, with an API key going into the system
//! vault when the server needs one; cameras and other services show their address to copy. Scans stay on private addresses, ask only public questions and
//! can be stopped; every scan is written to the audit log.
//!
//! The app never opens a socket: the scanner, the networks, the account's host policy, the new-device watch and the settings writes are all behind a
//! [`ScanPort`] (the core's, permission checked). Screens:
//!
//! * the scan: the network, buttons (Scan or Stop, Devices, Next network, Type a target), the progress or the summary, filter tabs with counts and the
//!   machines found as cards (a risk is flagged).
//! * a machine: its services as cards (what it is, its port, what it answered, models, the risk, the address), with Copy address and, for a model server,
//!   Add to models (administrators).
//! * the devices: what the new-device watch has seen, with ages, Trust, Trust all, Name, Forget and Watch or Stop watching (administrators change; anyone looks).
//! * forms (Material): a target to scan, a name for a device, the model server to add.
//!
//! Every colour comes from the Look and every size from the skin's tokens.

use std::collections::BTreeMap;
use core::net::Ipv4Addr;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::{fit, Canvas, TextStyle};
use iyakki_ui_sdk::cards::{empty_state_icon, progress_bar, Tone};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::{Item, ListStyle, ListView, Select};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::scan::{base_url, human_duration, matches, provider_id, Event as ScanEvent, HostInfo, Kind, MemScan, Neighbor, ScanPort, Service, FILTERS};
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::tabs::TabStrip;
use iyakki_ui_sdk::toolbar::button_flow_more;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

#[cfg(feature = "tile")]
pub mod core_port;
#[cfg(all(target_arch = "wasm32", feature = "tile"))]
mod guest;

/// `tile.wasm`: the wasm32 build of this app (`cargo build --release --lib --target wasm32-unknown-unknown -p iyakki-app-scan --features tile`, recorded in
/// `tile.wasm.sha256`), the module the browser host serves as the NET SCAN tile (F-SDK-2702). `tests/wasm32_guest.rs` builds it again and checks it behaves.
#[cfg(not(target_arch = "wasm32"))]
pub const TILE_WASM: &[u8] = include_bytes!("../tile.wasm");

/// The capabilities the tile asks for (the same as `tile_caps` in `app.toml`): the browser tile host serves the `scan` domain (`tilescan.rs`) and the dock.
pub const TILE_CAPS: [&str; 2] = ["scan", "dock"];

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "scan";
/// One line of key help for the header.
pub const HINT: &str = "s scan · x stop · n network · t type a target · Up Down machine · Enter open · a add model · c copy · d devices";
/// The lines of the help popup.
pub const HELP: [&str; 8] = [
    "s · scan the chosen network      x · stop it",
    "n · the next network (this machine's networks, then this machine)",
    "t · scan an address, a range (192.168.1.10-50) or a network (192.168.1.0/24)",
    "Up / Down · choose a machine; Enter or a tap opens it and lists its services",
    "f or 1-6 · filter: all, model servers, cameras, media, devices, risks",
    "a · add the chosen model server (Ollama or OpenAI-compatible) to Models; an API key goes into the vault (administrators)",
    "c · copy the chosen service's address (for a camera: its RTSP address)",
    "Scans stay on private addresses and ask only public questions; nothing is tried or changed. Every scan is audited.",
];

// ---- action numbers
const A_BACK: u32 = 10;
const A_SCAN: u32 = 20;
const A_STOP: u32 = 21;
const A_DEVICES: u32 = 22;
const A_NETWORK: u32 = 23;
const A_TARGET: u32 = 24;
const A_COPY: u32 = 25;
const A_ADD: u32 = 26;
const A_FILTER: u32 = 27;
const A_MORE: u32 = 40;
const A_TRUST: u32 = 30;
const A_TRUST_ALL: u32 = 31;
const A_NAME: u32 = 32;
const A_FORGET: u32 = 33;
const A_WATCH: u32 = 34;
const A_TABS: u32 = 100;
const A_FORM: u32 = 600;
const A_LIST: u32 = 3000;
const A_SLIST: u32 = 3200;
const A_DLIST: u32 = 3400;
const A_DLG: u32 = 300;
/// A button is this many label heights high (at least the smallest target for the pointer in use).
const BUTTON_EM: f32 = 2.1;
/// The progress bar is this many label heights wide at most.
const BAR_EM: f32 = 40.0;
/// The filter tabs are drawn when the pane is this many label heights wide; narrower, one Filter button steps through them.
const TABS_EM: f32 = 48.0;
/// The tool bar takes at most this share of the room above the list; the rest of its buttons are behind More.
const TOOLBAR_SHARE: f32 = 0.6;
/// The list is left at least this many targets of height, so a row can always be seen and pressed.
const MIN_ROWS: f32 = 3.0;

struct Network {
    label: String,
    targets: Vec<Ipv4Addr>,
}

enum FormKind {
    Target,
    RenameDevice(String),
    AddModel { ip: Ipv4Addr, svc: Box<Service>, models: Vec<String> },
}

enum Step {
    Scan,
    Machine(Ipv4Addr),
    Devices,
    Form(Box<ModalForm>, FormKind),
}

pub struct ScanApp {
    port: Box<dyn ScanPort>,
    /// The port has been asked for the networks (a deferred app does it at its first heartbeat).
    loaded: bool,
    step: Step,
    nets: Vec<Network>,
    net_sel: usize,
    hosts: BTreeMap<Ipv4Addr, HostInfo>,
    filter: usize,
    running: bool,
    progress: (usize, usize),
    summary: Option<(usize, usize, bool)>,
    status: Option<(String, bool)>,
    /// Ports to try instead of the default list (tests).
    ports: Option<Vec<u16>>,
    tabs: TabStrip,
    list: ListView,
    services: ListView,
    devices: ListView,
    /// The newest device list asked of the port (the rows of the devices screen).
    device_rows: Vec<iyakki_ui_sdk::scan::Device>,
    tick: u64,
    /// The More menu while it is open.
    dlg: Option<Dialog>,
    /// The buttons the last frame left out of the tool bar (their label and action): the rows of the More menu.
    hidden: Vec<(String, u32)>,
    /// The actions of the More menu while it is open (the dialog's rows, in order).
    more_open: Vec<u32>,
}

fn host_item(h: &HostInfo) -> Item {
    let head = format!("{}{}", h.ip, h.name.as_ref().map(|n| format!("  {n}")).unwrap_or_default());
    let summary: Vec<String> = h.services.iter().take(4).map(|s| if matches!(s.kind, Kind::Web | Kind::Other) { format!(":{}", s.port) } else { s.kind.label().to_string() }).collect();
    let mut it = Item::new(&format!("h:{}", h.ip), &head).with_sub(&summary.join(" · "));
    if h.risky() {
        it = it.with_detail("risk");
    }
    it
}

fn service_item(i: usize, s: &Service) -> Item {
    let mut sub: Vec<String> = Vec::new();
    if !s.detail.is_empty() {
        sub.push(s.detail.clone());
    }
    if !s.models.is_empty() {
        sub.push(format!("models: {}", s.models.iter().take(8).cloned().collect::<Vec<_>>().join(", ")));
    }
    if let Some(r) = &s.risk {
        sub.push(format!("risk: {r}"));
    }
    if let Some(u) = &s.url {
        sub.push(u.clone());
    }
    Item::new(&format!("s:{i}"), &s.name).with_sub(&sub.join(" · ")).with_detail(&format!("{}/{}", s.port, s.proto))
}

impl ScanApp {
    pub fn new(mut port: Box<dyn ScanPort>) -> ScanApp {
        let nets = ScanApp::read_nets(&mut *port);
        ScanApp::build(port, nets, true)
    }

    /// The app over a port that is not asked yet: the first heartbeat reads the networks. A WASM tile starts like this, because its door to the core opens with
    /// the first heartbeat, not while the module is being made (F-SDK-2702).
    pub fn deferred(port: Box<dyn ScanPort>) -> ScanApp {
        ScanApp::build(port, vec![Network { label: "This machine (127.0.0.1)".into(), targets: vec![Ipv4Addr::LOCALHOST] }], false)
    }

    /// The networks of the port, then this machine.
    fn read_nets(port: &mut dyn ScanPort) -> Vec<Network> {
        let mut nets: Vec<Network> = Vec::new();
        for s in port.subnets() {
            let targets = port.hosts_of(&s);
            nets.push(Network { label: format!("{}  {}  ({} addresses)", s.iface, s.cidr(), targets.len()), targets });
        }
        nets.push(Network { label: "This machine (127.0.0.1)".into(), targets: vec![Ipv4Addr::LOCALHOST] });
        nets
    }

    fn build(port: Box<dyn ScanPort>, nets: Vec<Network>, loaded: bool) -> ScanApp {
        let mk = |base: u32, mode: Select| {
            let mut l = ListView::new(base, mode);
            l.pick.searchable = false;
            l.style = ListStyle::Cards;
            l
        };
        ScanApp {
            port,
            loaded,
            step: Step::Scan,
            nets,
            net_sel: 0,
            hosts: BTreeMap::new(),
            filter: 0,
            running: false,
            progress: (0, 0),
            summary: None,
            status: None,
            ports: None,
            tabs: TabStrip::segmented(A_TABS, &FILTERS),
            list: mk(A_LIST, Select::Single),
            services: mk(A_SLIST, Select::Single),
            devices: mk(A_DLIST, Select::Single),
            device_rows: Vec::new(),
            tick: 0,
            dlg: None,
            hidden: Vec::new(),
            more_open: Vec::new(),
        }
    }

    /// An app over a network that is not there: what a host shows before it has the core (a scan says why it cannot start).
    pub fn empty() -> ScanApp {
        let m = MemScan::new();
        m.set_start_error(Some("The scanner is not available here."));
        ScanApp::new(Box::new(m))
    }

    // ------------------------------------------------------------------ what the screens show (tests read these)

    pub fn is_running(&self) -> bool {
        self.running
    }

    pub fn network_labels(&self) -> Vec<String> {
        self.nets.iter().map(|n| n.label.clone()).collect()
    }

    pub fn network(&self) -> usize {
        self.net_sel
    }

    pub fn hosts(&self) -> Vec<&HostInfo> {
        self.hosts.values().collect()
    }

    pub fn status_text(&self) -> Option<String> {
        self.status.as_ref().map(|s| s.0.clone())
    }

    pub fn status_ok(&self) -> Option<bool> {
        self.status.as_ref().map(|s| s.1)
    }

    pub fn summary(&self) -> Option<(usize, usize, bool)> {
        self.summary
    }

    pub fn filter(&self) -> usize {
        self.filter
    }

    /// The machines of the filter, in the order shown.
    pub fn shown(&self) -> Vec<&HostInfo> {
        self.hosts.values().filter(|h| matches(self.filter, h)).collect()
    }

    pub fn in_machine(&self) -> bool {
        matches!(self.step, Step::Machine(_))
    }

    pub fn in_devices(&self) -> bool {
        matches!(self.step, Step::Devices)
    }

    pub fn in_form(&self) -> bool {
        matches!(self.step, Step::Form(..))
    }

    pub fn form_error(&self) -> Option<String> {
        match &self.step {
            Step::Form(f, _) => f.error().map(String::from),
            _ => None,
        }
    }

    pub fn form_title(&self) -> Option<String> {
        match &self.step {
            Step::Form(f, _) => Some(f.title.clone()),
            _ => None,
        }
    }

    /// Set the text of field `i` of the form on screen (what typing it would do).
    pub fn set_field(&mut self, i: usize, text: &str) {
        if let Step::Form(f, _) = &mut self.step {
            f.set_value(i, text);
        }
    }

    /// Choose option `n` of the choice field `i` of the form on screen.
    pub fn set_choice(&mut self, i: usize, n: usize) {
        if let Step::Form(f, _) = &mut self.step {
            f.set_choice(i, n);
        }
    }

    /// Ports to try instead of the default list (the tests use a short one).
    pub fn set_ports(&mut self, ports: Option<Vec<u16>>) {
        self.ports = ports;
    }

    /// The rows of the list on screen.
    pub fn items(&self) -> Vec<String> {
        match self.step {
            Step::Scan => self.list.shown(),
            Step::Machine(_) => self.services.shown(),
            Step::Devices => self.devices.shown(),
            Step::Form(..) => Vec::new(),
        }
    }

    pub fn list_area(&self) -> Rect {
        match self.step {
            Step::Machine(_) => self.services.rows_area(),
            Step::Devices => self.devices.rows_area(),
            _ => self.list.rows_area(),
        }
    }

    /// One heartbeat of the background work (the answers of the scanner), as the host's tick does.
    pub fn beat(&mut self) {
        self.tick += 1;
        self.poll();
    }

    /// Press the row whose label starts with `prefix` (what a tap on it does); false when there is none.
    pub fn press(&mut self, prefix: &str) -> bool {
        let list = match self.step {
            Step::Scan => &self.list,
            Step::Machine(_) => &self.services,
            Step::Devices => &self.devices,
            Step::Form(..) => return false,
        };
        let items = list.items();
        let Some((row, id)) = list.rows().into_iter().enumerate().find(|(_, i)| items[*i].label.starts_with(prefix)).map(|(row, i)| (row, items[i].id.clone())) else { return false };
        match self.step {
            Step::Scan => self.list.pick.cursor = row,
            Step::Machine(_) => self.services.pick.cursor = row,
            _ => self.devices.pick.cursor = row,
        }
        self.activate(&id);
        true
    }

    /// The service the cursor is on: in a machine's screen the one chosen, in the list of machines the first of the one chosen.
    pub fn selected_service(&self) -> Option<(Ipv4Addr, Service)> {
        match self.step {
            Step::Machine(ip) => {
                let i: usize = self.services.cursor_id()?.strip_prefix("s:")?.parse().ok()?;
                self.hosts.get(&ip)?.services.get(i).map(|s| (ip, s.clone()))
            }
            Step::Scan => {
                let ip: Ipv4Addr = self.list.cursor_id()?.strip_prefix("h:")?.parse().ok()?;
                self.hosts.get(&ip)?.services.first().map(|s| (ip, s.clone()))
            }
            _ => None,
        }
    }

    fn say(&mut self, t: impl Into<String>, ok: bool) {
        self.status = Some((t.into(), ok));
    }

    // ------------------------------------------------------------------ the scan

    fn start(&mut self) {
        if self.running {
            return;
        }
        let Some(net) = self.nets.get(self.net_sel) else { return };
        // the account's host policy decides which addresses may be touched
        let targets = net.targets.clone();
        let label = net.label.clone();
        if let Some(ip) = targets.iter().find(|ip| !self.port.allows_host(&ip.to_string())) {
            self.say(format!("Your account may not scan {ip}."), false);
            return;
        }
        if let Err(e) = self.port.scan_start(targets, self.ports.clone()) {
            self.say(format!("The scan did not start: {e}"), false);
            return;
        }
        self.port.audit("netscan.start", &label);
        self.running = true;
        self.hosts.clear();
        self.progress = (0, 1);
        self.summary = None;
        self.status = None;
        self.refill_hosts();
    }

    fn stop(&mut self) {
        if self.running {
            self.port.scan_stop();
        }
    }

    fn poll(&mut self) {
        if !self.running {
            return;
        }
        let mut finished = None;
        let mut changed = false;
        for ev in self.port.scan_poll() {
            match ev {
                ScanEvent::Started { hosts, ports } => self.progress = (0, (hosts * ports).max(1)),
                ScanEvent::Progress { done, total } => self.progress = (done, total.max(1)),
                ScanEvent::Host(h) => {
                    self.hosts.insert(h.ip, h);
                    changed = true;
                }
                ScanEvent::Finished { hosts, services, cancelled } => finished = Some((hosts, services, cancelled)),
            }
        }
        if changed {
            self.refill_hosts();
        }
        if let Some((hosts, services, cancelled)) = finished {
            self.running = false;
            self.summary = Some((hosts, services, cancelled));
            // what the scan found also tells the new-device watch who is on the network
            let seen: Vec<Neighbor> = self.hosts.values().filter_map(|h| Some(Neighbor { ip: h.ip.to_string(), mac: h.mac.clone()?.to_lowercase(), iface: "scan".into() })).collect();
            if self.port.admin() {
                let now = self.port.now();
                self.port.observe_scan(&seen, now);
            }
            self.port.audit("netscan.done", &format!("{hosts} hosts, {services} services{}", if cancelled { ", stopped" } else { "" }));
        }
    }

    fn refill_hosts(&mut self) {
        let keep = self.list.pick.cursor;
        let items: Vec<Item> = self.hosts.values().filter(|h| matches(self.filter, h)).map(host_item).collect();
        let n = items.len();
        self.list.set_items(items);
        self.list.pick.cursor = keep.min(n.saturating_sub(1));
    }

    fn set_filter(&mut self, f: usize) {
        self.filter = f.min(FILTERS.len() - 1);
        self.tabs.set_selected(self.filter);
        self.list.pick.cursor = 0;
        self.refill_hosts();
    }

    fn open_machine(&mut self, ip: Ipv4Addr) {
        let Some(h) = self.hosts.get(&ip) else { return };
        let items: Vec<Item> = h.services.iter().enumerate().map(|(i, s)| service_item(i, s)).collect();
        self.services.set_items(items);
        self.services.pick.cursor = 0;
        self.step = Step::Machine(ip);
    }

    fn open_devices(&mut self) {
        self.step = Step::Devices;
        self.refill_devices();
    }

    fn refill_devices(&mut self) {
        let now = self.port.now();
        let keep = self.devices.pick.cursor;
        self.device_rows = self.port.devices();
        let items: Vec<Item> = self
            .device_rows
            .iter()
            .map(|d| {
                let title = if d.name.is_empty() { d.mac.clone() } else { format!("{} · {}", d.name, d.mac) };
                let ago = |t: i64| human_duration((now - t).max(0) as u64);
                Item::new(&format!("d:{}", d.mac), &title).with_sub(&format!("{} on {} · first seen {} ago · last seen {} ago", d.ip, d.iface, ago(d.first_seen), ago(d.last_seen))).with_detail(if d.trusted { "trusted" } else { "NEW" })
            })
            .collect();
        let n = items.len();
        self.devices.set_items(items);
        self.devices.pick.cursor = keep.min(n.saturating_sub(1));
    }

    fn selected_device(&self) -> Option<iyakki_ui_sdk::scan::Device> {
        let mac = self.devices.cursor_id()?.strip_prefix("d:")?;
        self.device_rows.iter().find(|d| d.mac == mac).cloned()
    }

    // ------------------------------------------------------------------ forms and actions

    fn open_add(&mut self) {
        let Some((ip, svc)) = self.selected_service() else { return };
        if !svc.kind.is_model_server() {
            self.say("Only model servers (Ollama and OpenAI-compatible ones) can be added to Models.", false);
            return;
        }
        if !self.port.admin() {
            self.say("Only an administrator can add models. Copy the address with c and ask one.", false);
            return;
        }
        let options: Vec<&str> = svc.models.iter().map(String::as_str).take(40).collect();
        let mut f = ModalForm::new(A_FORM, "Add to models")
            .with_submit("Add")
            .text("Provider name", &provider_id(ip, &svc), "lowercase letters, digits, - and _")
            .text("Address", &base_url(ip, &svc), "http://host:11434")
            .secret("API key (only if the server asks)", "stored in the system vault, never in settings");
        f = if options.is_empty() { f.text("Model to use", "", "pick one later in Settings -> Models") } else { f.choice("Model to use", &options, 0, "") };
        let models = svc.models.clone();
        self.step = Step::Form(Box::new(f), FormKind::AddModel { ip, svc: Box::new(svc), models });
    }

    fn copy_address(&mut self) {
        let Some((ip, svc)) = self.selected_service() else { return };
        let url = svc.url.clone().unwrap_or_else(|| format!("{ip}:{}", svc.port));
        self.port.copy_text(&url);
        self.say(format!("Copied {url}"), true);
    }

    fn open_target(&mut self) {
        let f = ModalForm::new(A_FORM, "Scan this").with_submit("Scan").text("Address, range or network", "", "192.168.1.0/24   ·   192.168.1.20   ·   192.168.1.10-50").required();
        self.step = Step::Form(Box::new(f), FormKind::Target);
    }

    fn next_network(&mut self) {
        if !self.running {
            self.net_sel = (self.net_sel + 1) % self.nets.len().max(1);
        }
    }

    fn submit_form(&mut self) {
        let Step::Form(form, kind) = &mut self.step else { return };
        match kind {
            FormKind::Target => {
                let text = form.value(0);
                match self.port.parse_targets(&text) {
                    Ok(t) => {
                        self.nets.insert(0, Network { label: format!("typed: {text}  ({} addresses)", t.len()), targets: t });
                        self.net_sel = 0;
                        self.step = Step::Scan;
                        self.start();
                    }
                    Err(e) => form.set_error(Some(&e)),
                }
            }
            FormKind::RenameDevice(mac) => {
                let mac = mac.clone();
                let ok = self.port.rename_device(&mac, &form.value(0));
                self.say(if ok { "Renamed." } else { "That device is no longer listed." }, ok);
                self.open_devices();
            }
            FormKind::AddModel { ip, svc, models } => {
                let (id, address, key) = (form.value(0), form.value(1), form.raw(2));
                let model = if models.is_empty() { form.value(3) } else { models.get(form.choice_of(3)).cloned().unwrap_or_default() };
                let (ip, svc) = (*ip, svc.clone());
                match self.port.add_model_server(ip, &svc, &id, &address, &model, &key) {
                    Ok(msg) => {
                        if let Step::Form(f, _) = &mut self.step {
                            f.clear_secrets();
                        }
                        self.say(msg, true);
                        self.step = Step::Scan;
                    }
                    Err(e) => {
                        if let Step::Form(f, _) = &mut self.step {
                            f.set_error(Some(&e));
                        }
                    }
                }
            }
        }
    }

    fn form_event(&mut self, ev: &UiEvent) {
        let Step::Form(form, _) = &mut self.step else { return };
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
        match r {
            FormEvent::Submit => self.submit_form(),
            FormEvent::Cancel => {
                let was_rename = matches!(&self.step, Step::Form(_, FormKind::RenameDevice(_)));
                if let Step::Form(f, _) = &mut self.step {
                    f.clear_secrets();
                }
                if was_rename {
                    self.open_devices();
                } else {
                    self.step = Step::Scan;
                }
            }
            _ => {}
        }
    }

    /// A row was activated (a tap, or Enter).
    fn activate(&mut self, id: &str) {
        match self.step {
            Step::Scan => {
                if let Some(ip) = id.strip_prefix("h:").and_then(|s| s.parse::<Ipv4Addr>().ok()) {
                    self.open_machine(ip);
                }
            }
            Step::Devices => {}
            _ => {}
        }
    }

    fn deny(&mut self) {
        self.say("Only administrators can change the device list.", false);
    }

    fn device_action(&mut self, a: u32) {
        let admin = self.port.admin();
        let cur = self.selected_device();
        match a {
            A_TRUST => match (admin, cur) {
                (false, _) => self.deny(),
                (true, Some(d)) => {
                    self.port.trust(&d.mac);
                    self.port.audit("netsec.trust", &d.mac);
                    self.say(format!("{} is trusted now.", d.mac), true);
                }
                _ => {}
            },
            A_TRUST_ALL => {
                if !admin {
                    self.deny();
                } else {
                    let n = self.port.trust_all();
                    self.port.audit("netsec.trust_all", &n.to_string());
                    self.say(format!("{n} device(s) trusted."), true);
                }
            }
            A_NAME => match (admin, cur) {
                (false, _) => self.deny(),
                (true, Some(d)) => {
                    let f = ModalForm::new(A_FORM, "Name this device").with_submit("Name it").text("Name", &d.name, "Printer, Anna's phone…");
                    self.step = Step::Form(Box::new(f), FormKind::RenameDevice(d.mac));
                }
                _ => {}
            },
            A_FORGET => match (admin, cur) {
                (false, _) => self.deny(),
                (true, Some(d)) => {
                    self.port.forget_device(&d.mac);
                    self.say(format!("Forgot {}. If it comes back it is new again.", d.mac), true);
                }
                _ => {}
            },
            A_WATCH => {
                if !admin {
                    self.deny();
                } else {
                    let on = !self.port.watching();
                    self.port.set_watching(on);
                    self.port.audit("netsec.watch", if on { "on" } else { "off" });
                    self.say(if on { "Watching for new devices." } else { "Not watching for new devices." }, true);
                }
            }
            _ => {}
        }
        if matches!(self.step, Step::Devices) {
            self.refill_devices();
        }
    }

    /// Do what a button of the tool bar does (the More menu chose it).
    fn perform(&mut self, a: u32) {
        let ev = UiEvent::Action(a);
        match self.step {
            Step::Scan => {
                self.ev_scan(&ev);
            }
            Step::Machine(_) => {
                self.ev_machine(&ev);
            }
            Step::Devices => {
                self.ev_devices(&ev);
            }
            Step::Form(..) => {}
        }
    }

    fn ev_scan(&mut self, ev: &UiEvent) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc) | UiEvent::Action(A_BACK) => {
                if self.running {
                    self.stop();
                }
                return Flow::Back;
            }
            UiEvent::Action(A_SCAN) | UiEvent::Key(UiKey::Char('s')) => self.start(),
            UiEvent::Key(UiKey::Enter) if self.shown().is_empty() => self.start(),
            UiEvent::Action(A_STOP) | UiEvent::Key(UiKey::Char('x')) => self.stop(),
            UiEvent::Action(A_DEVICES) | UiEvent::Key(UiKey::Char('d')) => self.open_devices(),
            UiEvent::Action(A_FILTER) => self.set_filter((self.filter + 1) % FILTERS.len()),
            UiEvent::Action(A_NETWORK) | UiEvent::Key(UiKey::Char('n')) => self.next_network(),
            UiEvent::Action(A_TARGET) | UiEvent::Key(UiKey::Char('t')) => {
                if !self.running {
                    self.open_target();
                }
            }
            UiEvent::Key(UiKey::Char('f')) => self.set_filter((self.filter + 1) % FILTERS.len()),
            UiEvent::Key(UiKey::Char(c @ '1'..='6')) => self.set_filter((*c as u8 - b'1') as usize),
            UiEvent::Key(UiKey::Char('a')) | UiEvent::Action(A_ADD) => self.open_add(),
            UiEvent::Key(UiKey::Char('c')) | UiEvent::Action(A_COPY) => self.copy_address(),
            _ => {}
        }
        Flow::Stay
    }

    fn ev_machine(&mut self, ev: &UiEvent) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc | UiKey::Left) | UiEvent::Action(A_BACK) => self.step = Step::Scan,
            UiEvent::Key(UiKey::Char('a')) | UiEvent::Action(A_ADD) => self.open_add(),
            UiEvent::Key(UiKey::Char('c')) | UiEvent::Action(A_COPY) => self.copy_address(),
            _ => {}
        }
        Flow::Stay
    }

    fn ev_devices(&mut self, ev: &UiEvent) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc | UiKey::Char('d')) | UiEvent::Action(A_BACK) => self.step = Step::Scan,
            UiEvent::Action(a) if (A_TRUST..=A_WATCH).contains(a) => self.device_action(*a),
            UiEvent::Key(UiKey::Char('t')) => self.device_action(A_TRUST),
            UiEvent::Key(UiKey::Char('T')) => self.device_action(A_TRUST_ALL),
            UiEvent::Key(UiKey::Char('r')) => self.device_action(A_NAME),
            UiEvent::Key(UiKey::Char('x')) => self.device_action(A_FORGET),
            UiEvent::Key(UiKey::Char('w')) => self.device_action(A_WATCH),
            _ => {}
        }
        Flow::Stay
    }
}

impl UiApp for ScanApp {
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Net scan".into()
    }

    fn hint(&self) -> String {
        HINT.into()
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    fn wants_keyboard(&self) -> bool {
        self.in_form()
    }

    fn wants_all_keys(&self) -> bool {
        true
    }

    /// The keyboard walk (F-SDK-284, F-SDK-7495): Tab and Shift+Tab move a focus ring over the buttons and tabs of SCAN, Enter or Space press the focused one.
    /// The screen uses no Tab key of its own, and the host does not offer the walk while a text field is in focus ([`UiApp::wants_keyboard`]), so its letter and
    /// Enter keys still work as before. Remove this method (and the test `the_keyboard_walk_reaches_every_button_and_tab`) to turn the walk off.
    fn wants_walk(&self) -> bool {
        true
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if !self.loaded && matches!(ev, UiEvent::Tick) {
            self.loaded = true;
            self.nets = ScanApp::read_nets(&mut *self.port);
        }
        if matches!(ev, UiEvent::Tick) {
            self.beat();
            return Flow::Stay;
        }
        if self.in_form() {
            self.form_event(ev);
            return Flow::Stay;
        }
        if let Some(d) = self.dlg.as_mut() {
            // the More menu: a row does what its button does
            let r = match ev {
                UiEvent::Action(a) if d.owns(*a) => d.action(*a),
                UiEvent::Key(k) => d.key(*k),
                UiEvent::KeyMod(k, m) => d.key_mod(*k, m.shift),
                UiEvent::Wheel(n) => {
                    d.wheel(*n);
                    DialogEvent::None
                }
                _ => DialogEvent::None,
            };
            match r {
                DialogEvent::Answer(id) => {
                    let acts = std::mem::take(&mut self.more_open);
                    self.dlg = None;
                    if let Some(a) = Dialog::choice_of(&id).and_then(|i| acts.get(i).copied()) {
                        self.perform(a);
                    }
                }
                DialogEvent::Cancel => {
                    self.more_open.clear();
                    self.dlg = None;
                }
                _ => {}
            }
            return Flow::Stay;
        }
        if let UiEvent::Action(A_MORE) = ev {
            if !self.hidden.is_empty() {
                let labels: Vec<&str> = self.hidden.iter().map(|(l, _)| l.as_str()).collect();
                self.dlg = Some(Dialog::choose(A_DLG, "More", &labels));
                self.more_open = self.hidden.iter().map(|(_, a)| *a).collect();
            }
            return Flow::Stay;
        }
        // the filter tabs and the list that is on screen: the wheel, a finger and the arrow keys scroll it
        if matches!(self.step, Step::Scan) {
            match ev {
                UiEvent::Action(a) if self.tabs.owns(*a) => {
                    self.tabs.action(*a);
                }
                UiEvent::Key(k @ (UiKey::Left | UiKey::Right)) => {
                    self.tabs.key(*k);
                }
                _ => {}
            }
            if let Some(i) = self.tabs.take_changed() {
                self.set_filter(i);
                return Flow::Stay;
            }
        }
        let list = match self.step {
            Step::Scan => &mut self.list,
            Step::Machine(_) => &mut self.services,
            _ => &mut self.devices,
        };
        match ev {
            UiEvent::Wheel(n) => {
                list.wheel(*n);
            }
            UiEvent::Gesture(g) => {
                list.gesture(g);
            }
            UiEvent::Action(a) if list.owns(*a) => {
                list.action(*a);
            }
            UiEvent::Key(k @ (UiKey::Up | UiKey::Down | UiKey::Home | UiKey::End | UiKey::PageUp | UiKey::PageDown | UiKey::Enter)) => {
                list.key(*k);
            }
            _ => {}
        }
        if let Some(id) = list.take_activated() {
            self.activate(&id);
            return Flow::Stay;
        }
        match self.step {
            Step::Scan => self.ev_scan(ev),
            Step::Machine(_) => self.ev_machine(ev),
            Step::Devices => self.ev_devices(ev),
            Step::Form(..) => Flow::Stay,
        }
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = cx.colors();
        let m = cx.metrics();
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        let g = m.gutter();
        let gap = m.gap(Space::Md);
        let width = (w - 2.0 * g).max(0.0);
        let area = Rect::new(0.0, 0.0, w, h);
        if let Step::Form(form, _) = &self.step {
            form.run(cx.now_ms);
            form.draw(c, &th, &m, area);
            return;
        }
        let lab = m.size(TypeRole::Label);
        let bh = m.min_target().max(lab * BUTTON_EM);
        let back_y = h - bh - gap;
        // everything above the list stays above this line, so the list always has room for some rows
        let limit = (back_y - gap - m.min_target() * MIN_ROWS).max(gap);
        let (body, small) = (m.size(TypeRole::Body), m.size(TypeRole::Small));
        let ts = m.size(TypeRole::Title);
        let title = match &self.step {
            Step::Machine(ip) => format!("Net scan · {ip}"),
            Step::Devices => "Net scan · devices".to_string(),
            _ => "Net scan".to_string(),
        };
        let mut top = gap;
        if self.dlg.is_none() && top + m.leading(ts) <= limit {
            let t = fit(c, ts, &title, TextStyle::Bold, width);
            c.text(g, top, ts, th.text, &t, TextStyle::Bold);
            top += m.leading(ts) + gap;
        }
        let tabs_ok = width >= m.em(TABS_EM);
        self.hidden.clear();
        // what a line of the status or the progress needs
        let bar_h = m.leading(small) + m.gap(Space::Xxs) + m.gap(Space::Md);
        match self.step {
            Step::Scan => {
                // the network
                let cap = m.size(TypeRole::Caption);
                let label = self.nets.get(self.net_sel).map_or(String::new(), |n| n.label.clone());
                if top + m.leading(cap) + m.leading(body) <= limit {
                    c.text(g, top, cap, th.dim, "NETWORK", TextStyle::Bold);
                    top += m.leading(cap);
                }
                if top + m.leading(body) <= limit {
                    let l = fit(c, body, &label, TextStyle::Bold, width);
                    c.text(g, top, body, th.text, &l, TextStyle::Bold);
                    top += m.leading(body) + m.gap(Space::Xs);
                }
                let new_devices = self.port.untrusted_count();
                let dlabel = if new_devices > 0 { format!("Devices ({new_devices} new)") } else { "Devices".to_string() };
                let flabel = format!("Filter: {} {}", FILTERS[self.filter], self.hosts.values().filter(|h| matches(self.filter, h)).count());
                let mut scan = if self.running { ButtonSpec::new("Stop", A_STOP, false) } else { ButtonSpec::new(if self.summary.is_some() { "Scan again" } else { "Scan" }, A_SCAN, true) };
                scan.danger = self.running;
                let mut net = ButtonSpec::new("Next network", A_NETWORK, false);
                net.enabled = !self.running;
                let mut tgt = ButtonSpec::new("Type a target", A_TARGET, false);
                tgt.enabled = !self.running;
                let mut buttons = vec![scan, ButtonSpec::new(&dlabel, A_DEVICES, false)];
                if !tabs_ok {
                    buttons.push(ButtonSpec::new(&flabel, A_FILTER, false));
                }
                buttons.push(net);
                buttons.push(tgt);
                let max_h = ((limit - top).max(0.0) * TOOLBAR_SHARE).max(m.control_h());
                let (end, shown) = button_flow_more(c, &th, &m, Rect::new(g, top, width, 0.0), &buttons, max_h, "More", A_MORE);
                self.hidden = buttons.iter().skip(shown).map(|b| (b.label.to_string(), b.action)).collect();
                top = end.bottom + gap;
                // the last sentence first: an error must be seen
                if let Some((s, ok)) = &self.status {
                    if top + m.leading(body) <= limit {
                        let t = fit(c, body, s, TextStyle::Regular, width);
                        c.text(g, top, body, if *ok { th.ok } else { th.err }, &t, TextStyle::Regular);
                        top += m.leading(body) + gap;
                    }
                }
                // progress or the summary
                if self.running {
                    if top + bar_h <= limit {
                        let f = self.progress.0 as f32 / self.progress.1.max(1) as f32;
                        let used = progress_bar(c, &th, &m, Rect::new(g, top, width.min(m.em(BAR_EM)), 0.0), "Scanning", f, &format!("{} of {} probes · {} machine(s)", self.progress.0, self.progress.1, self.hosts.len()), Tone::Accent);
                        top = used.bottom() + gap;
                    }
                } else if let Some((hosts, services, cancelled)) = self.summary {
                    if top + m.leading(body) <= limit {
                        let s = format!("{} {hosts} machine(s), {services} service(s) found", if cancelled { "Stopped:" } else { "Done:" });
                        let t = fit(c, body, &s, TextStyle::Regular, width);
                        c.text(g, top, body, if cancelled { th.amber } else { th.ok }, &t, TextStyle::Regular);
                        top += m.leading(body) + gap;
                    }
                } else if self.status.is_none() {
                    let hint = "Press Scan. Only the local network is touched, and only public questions are asked.";
                    for line in iyakki_ui_sdk::chatview::wrap(c, body, TextStyle::Regular, hint, width).iter().take(3) {
                        if top + m.leading(body) > limit {
                            break;
                        }
                        c.text(g, top, body, th.muted, line, TextStyle::Regular);
                        top += m.leading(body);
                    }
                    top += gap;
                }
                // the filters, with how many machines each holds
                if tabs_ok && top + m.control_h() <= limit {
                    let labels: Vec<String> = FILTERS.iter().enumerate().map(|(i, n)| format!("{n} {}", self.hosts.values().filter(|h| matches(i, h)).count())).collect();
                    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                    self.tabs.set_labels(&refs);
                    self.tabs.set_selected(self.filter);
                    top += self.tabs.draw(c, &th, &m, Rect::new(g, top, width, 0.0)) + gap;
                }
                let room = Rect::new(g, top, width, (back_y - gap - top).max(0.0));
                if room.h >= m.min_target() {
                    if self.shown().is_empty() {
                        let msg = if self.running { "Looking…" } else if self.hosts.is_empty() && self.summary.is_some() { "Nothing answered on that network." } else if self.hosts.is_empty() { "Nothing scanned yet." } else { "Nothing in this filter." };
                        empty_state_icon(c, &th, &m, room, "scan", msg, "Press Scan to scan the local network.", None);
                    } else {
                        self.list.draw(c, &th, &m, room);
                    }
                }
            }
            Step::Machine(ip) => {
                if let Some(hh) = self.hosts.get(&ip) {
                    let sub = format!("{}{}", hh.mac.as_deref().map(|x| format!("hardware address {x}")).unwrap_or_default(), hh.name.as_ref().map(|n| format!("   name {n}")).unwrap_or_default());
                    if !sub.trim().is_empty() && top + m.leading(small) <= limit {
                        let t = fit(c, small, sub.trim(), TextStyle::Regular, width);
                        c.text(g, top, small, th.dim, &t, TextStyle::Regular);
                        top += m.leading(small) + gap;
                    }
                }
                // the buttons of the service under the cursor
                let model = self.selected_service().is_some_and(|(_, s)| s.kind.is_model_server());
                let mut buttons = vec![ButtonSpec::new("Copy address", A_COPY, false)];
                if model {
                    buttons.push(ButtonSpec::new("Add to models", A_ADD, true));
                }
                let max_h = ((limit - top).max(0.0) * TOOLBAR_SHARE).max(m.control_h());
                let (end, shown) = button_flow_more(c, &th, &m, Rect::new(g, top, width, 0.0), &buttons, max_h, "More", A_MORE);
                self.hidden = buttons.iter().skip(shown).map(|b| (b.label.to_string(), b.action)).collect();
                top = end.bottom + gap;
                if let Some((s, ok)) = &self.status {
                    if top + m.leading(body) <= limit {
                        let t = fit(c, body, s, TextStyle::Regular, width);
                        c.text(g, top, body, if *ok { th.ok } else { th.err }, &t, TextStyle::Regular);
                        top += m.leading(body) + gap;
                    }
                }
                let room = Rect::new(g, top, width, (back_y - gap - top).max(0.0));
                if room.h >= m.min_target() {
                    if self.services.items().is_empty() {
                        empty_state_icon(c, &th, &m, room, "scan", "No services listed", "This machine answered but nothing it runs was recognised.", None);
                    } else {
                        self.services.draw(c, &th, &m, room);
                    }
                }
            }
            Step::Devices => {
                let on = self.port.watching();
                let untrusted = self.device_rows.iter().filter(|d| !d.trusted).count();
                let head = if !on { "Watching is off (Watch turns it on).".to_string() } else if untrusted > 0 { format!("{untrusted} device(s) you have not seen before. Trust the ones you know, forget the rest.") } else { "Every device seen is trusted. A new one raises an alert.".to_string() };
                for line in iyakki_ui_sdk::chatview::wrap(c, body, TextStyle::Regular, &head, width).iter().take(3) {
                    if top + m.leading(body) > limit {
                        break;
                    }
                    c.text(g, top, body, if on && untrusted > 0 { th.amber } else { th.muted }, line, TextStyle::Regular);
                    top += m.leading(body);
                }
                top += gap;
                let mut btns = Vec::new();
                for (label, a) in [("Trust", A_TRUST), ("Trust all", A_TRUST_ALL), ("Name", A_NAME)] {
                    btns.push(ButtonSpec::new(label, a, false));
                }
                let mut forget = ButtonSpec::new("Forget", A_FORGET, false);
                forget.danger = true;
                btns.push(forget);
                btns.push(ButtonSpec::new(if on { "Stop watching" } else { "Watch" }, A_WATCH, false));
                let max_h = ((limit - top).max(0.0) * TOOLBAR_SHARE).max(m.control_h());
                let (end, shown) = button_flow_more(c, &th, &m, Rect::new(g, top, width, 0.0), &btns, max_h, "More", A_MORE);
                self.hidden = btns.iter().skip(shown).map(|b| (b.label.to_string(), b.action)).collect();
                top = end.bottom + gap;
                if let Some((s, ok)) = &self.status {
                    if top + m.leading(body) <= limit {
                        let t = fit(c, body, s, TextStyle::Regular, width);
                        c.text(g, top, body, if *ok { th.ok } else { th.err }, &t, TextStyle::Regular);
                        top += m.leading(body) + gap;
                    }
                }
                let room = Rect::new(g, top, width, (back_y - gap - top).max(0.0));
                if room.h >= m.min_target() {
                    if self.device_rows.is_empty() {
                        empty_state_icon(c, &th, &m, room, "scan", "No devices seen yet", "The list fills from this machine's own network neighbours, and from a scan.", None);
                    } else {
                        self.devices.draw(c, &th, &m, room);
                    }
                }
            }
            Step::Form(..) => {}
        }
        if self.dlg.is_none() {
            let back = if matches!(self.step, Step::Scan) { "Close" } else { "Back" };
            let bw = (c.measure(lab, back, TextStyle::Bold) + 2.0 * m.gap(Space::Xl)).min(width);
            widgets::button(c, &th, &m, Rect::new(g, back_y, bw, bh), back, A_BACK, false);
        }
        if let Some(d) = &self.dlg {
            d.run(cx.now_ms);
            d.draw(c, &th, &m, area);
        }
    }
}

mod tools;
pub use tools::tool_specs;

#[cfg(test)]
mod tests;
