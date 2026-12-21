//! Settings -> Firewall as a `SettingsPanel` (administrators). Four views in one panel: Status (the SDK app `iyakki-app-firewall`, embedded as it is:
//! its view and its port adapter, nothing copied), Allowed (the simple view people see first: how strict, and what is allowed in, with Add and
//! Remove), Rules (every rule, the blocked log, the 60-second Keep/Undo) and Presets. Both editing views change the same settings through the
//! same port, so the default (block every new incoming connection) and the safety net are the same as on the old page.
//!
//! Approvals, audit lines and the administrator check are the old page's: every change asks `is_admin` again, a window on someone else's computer
//! changes nothing, a change that only opens is kept at once and any other waits 60 seconds for Keep (the port runs that clock), and each change
//! writes the audit line the old page wrote (`firewall.rule.add`, `firewall.apply`, `firewall.keep`, ...).
//!
//! The Outgoing view lists the outgoing rules, the forwarding rules and the port forwards, each added, edited, switched off and deleted through a
//! form (F-SDK-402); a rule of the Rules view can end by itself (1 hour, 1 day); Copy puts every rule and preset on the clipboard as text and Import
//! reads such text back as changes that wait for Apply. Every outgoing change is a tightening one: it waits for Keep.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use iyakki_app_firewall::FirewallApp;
use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::firewall::{FirewallPort, FwError, FwFacts, FwOutgoing as SdkOutgoing, FwStatus};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::{Item, ListView, Select};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::scrollarea::OffsetCanvas;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::tabs::TabStrip;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::toolargs::Args;

use crate::ports::*;
use crate::ui::*;

pub const ID: &str = "firewall";
const A_TABS: u32 = 100;
const A_LIST: u32 = 200;
const A_DIALOG: u32 = 400;
const A_FORM: u32 = 500;
const A_PRESETS: u32 = 700;
const A_SCROLL: u32 = 800;
/// The controls of a card: `CARD + 8 * index + part`.
const CARD: u32 = 6000;
/// A button's action is this plus the key it stands for (the same one-letter keys the old page had).
const BTN: u32 = 1000;

const TAB_STATUS: usize = 0;
const TAB_ALLOWED: usize = 1;
const TAB_RULES: usize = 2;
const TAB_PRESETS: usize = 3;
const TAB_OUTGOING: usize = 4;

/// Marks the rules a custom-port Add made, so the list shows them as one line.
const PORT_TAG: &str = "Port ";

type Shared = Rc<RefCell<Box<dyn FirewallSettingsPort>>>;

/// What the embedded FIREWALL app reads and asks, over the panel's own port: the facts come from the same engine, and "Open the rules" moves the
/// panel to its Allowed view.
struct Embed {
    port: Shared,
    open: Rc<Cell<bool>>,
}

impl FirewallPort for Embed {
    fn facts(&mut self) -> Result<FwFacts, FwError> {
        let mut p = self.port.borrow_mut();
        let (view, cfg) = match (p.view(), p.config()) {
            (Ok(v), Ok(c)) => (v, c),
            _ => return Err(FwError::Unavailable),
        };
        let o = &cfg.outgoing;
        let facts = FwFacts {
            status: view.status,
            open_rules: cfg.rules.iter().filter(|r| r.enabled).count(),
            outgoing: o.enabled.then(|| SdkOutgoing { block_by_default: o.block_by_default, rules: o.rules, forwards: o.forwards, port_forwards: o.port_forwards }),
            last_error: view.last_error,
            warnings: view.warnings,
            blocked_recent: p.blocked().1.len(),
        };
        p.audit("firewall.tile.read", facts.status.headline());
        Ok(facts)
    }

    fn open_rules(&mut self) -> Result<(), FwError> {
        self.port.borrow_mut().audit("firewall.tile.open_settings", "");
        self.open.set(true);
        Ok(())
    }
}

/// The three ways to run the firewall.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Standard,
    Open,
    Locked,
}

impl Mode {
    pub fn title(self) -> &'static str {
        match self {
            Mode::Standard => "Standard",
            Mode::Open => "Open",
            Mode::Locked => "Locked down",
        }
    }
    pub fn explain(self) -> &'static str {
        match self {
            Mode::Standard => "Standard: block everything coming in, allow what you open below. Recommended.",
            Mode::Open => "Open: no blocking. Anything on this computer that listens can be reached from the network.",
            Mode::Locked => "Locked down: also block outgoing connections except what you allow (set it up in Advanced, Outgoing).",
        }
    }
    pub fn of(c: &FwConfig) -> Mode {
        if !c.enabled {
            Mode::Open
        } else if c.outgoing.enabled && c.outgoing.block_by_default {
            Mode::Locked
        } else {
            Mode::Standard
        }
    }
}

/// One line of "Allowed on this computer": a preset, or the rules one Add made (a custom port is one rule per local network).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub title: String,
    pub detail: String,
    pub preset: Option<Preset>,
    pub rules: Vec<u32>,
}

/// The list of the simple view: presets that are on, then the rules (the rules of one custom-port Add are one line).
pub fn entries(c: &FwConfig) -> Vec<Entry> {
    let mut out: Vec<Entry> = Preset::ALL.iter().filter(|p| c.has(**p)).map(|p| Entry { title: p.title().into(), detail: p.explain().into(), preset: Some(*p), rules: vec![] }).collect();
    let is_port = |r: &FwRule| r.comment.starts_with(PORT_TAG) && r.kind == RuleKind::Cidr;
    let key = |r: &FwRule| format!("{}|{}|{}", r.comment, r.ports, r.proto.label());
    let mut done: Vec<String> = Vec::new();
    for r in &c.rules {
        let off = if r.enabled { "" } else { " (switched off in Rules)" };
        if is_port(r) {
            let k = key(r);
            if done.contains(&k) {
                continue;
            }
            done.push(k.clone());
            let ids: Vec<u32> = c.rules.iter().filter(|x| is_port(x) && key(x) == k).map(|x| x.id).collect();
            let who = if r.value == "0.0.0.0/0" || r.value == "::/0" { "anyone who can reach this computer" } else { "your local network" };
            out.push(Entry { title: r.comment.clone(), detail: format!("{} {} from {who}{off}", r.proto.label(), if r.ports.is_empty() { "all ports".to_string() } else { format!("port {}", r.ports) }), preset: None, rules: ids });
        } else {
            let ports = if r.ports.trim().is_empty() { "every port".to_string() } else { format!("port {}", r.ports) };
            out.push(Entry { title: r.value.clone(), detail: format!("{}: {} {}{off}{}", r.kind.label(), r.proto.label(), ports, if r.comment.is_empty() { String::new() } else { format!(" \u{b7} {}", r.comment) }), preset: None, rules: vec![r.id] });
        }
    }
    out
}

/// What the Add list offers (the last two open a form).
pub const SERVICES: [(&str, Option<Preset>); 8] = [
    ("Web server: web pages on ports 80 and 443", Some(Preset::WebServer)),
    ("SSH: a remote command line (port 22)", Some(Preset::Ssh)),
    ("File sharing: the folders you share", Some(Preset::SharedFolders)),
    ("Media server: TVs and phones play your shared audio and video", Some(Preset::MediaServer)),
    ("Remote desktop: use this computer from a browser", Some(Preset::RemoteDesktop)),
    ("Kubernetes (k3s): the cluster API (port 6443)", Some(Preset::K3sApi)),
    ("Custom port\u{2026}", None),
    ("A computer by name or address\u{2026}", None),
];

/// Does this text look like one IP address (v4 with dots or v6 with colons)? The engine checks the rest.
fn looks_like_ip(v: &str) -> bool {
    let v = v.trim();
    let hex = |c: char| c.is_ascii_hexdigit() || c == '.' || c == ':';
    !v.is_empty() && v.chars().all(hex) && (v.contains(':') || (v.matches('.').count() == 3 && v.chars().all(|c| c.is_ascii_digit() || c == '.')))
}

fn guess_kind(v: &str) -> RuleKind {
    let v = v.trim();
    if looks_like_ip(v) {
        RuleKind::Ip
    } else if v.contains('/') {
        RuleKind::Cidr
    } else if v.split_once('-').is_some_and(|(a, b)| looks_like_ip(a) && looks_like_ip(b)) {
        RuleKind::Range
    } else {
        RuleKind::Host
    }
}

/// True when the status text says the firewall lives in the core and this program cannot reach it (the UI program, KI-1088): the page then says that and
/// nothing it cannot know (not "not blocked", not "another computer").
fn kept_by_the_core(v: &FwView) -> bool {
    matches!(&v.status, FwStatus::Unavailable(e) if e.contains("kept by the core"))
}

/// The words under the big status of the Rules view, most important first.
pub fn status_lines(v: &FwView, changes: usize, writable: bool) -> Vec<(String, Ink)> {
    let mut out: Vec<(String, Ink)> = Vec::new();
    match &v.status {
        FwStatus::On => out.push(("Incoming connections are blocked unless allowed below.".into(), Ink::Text)),
        FwStatus::Pending { secs_left } => {
            out.push((format!("Keep these rules? {secs_left} s left, then they are taken back by themselves. k keeps them, v reverts now."), Ink::Warn));
            out.push(("Incoming connections are blocked unless allowed below.".into(), Ink::Text));
        }
        FwStatus::Off => out.push(("The firewall is off: anything on this machine that listens can be reached from the network. o switches it on.".into(), Ink::Warn)),
        FwStatus::OffThisBoot => out.push(("Off for this boot only (kernel parameter iyakki.firewall=off). It comes back at the next restart.".into(), Ink::Warn)),
        FwStatus::NotProtected(e) => out.push((format!("NOT PROTECTED: {e}. Incoming connections are NOT blocked."), Ink::Bad)),
        FwStatus::Unavailable(e) if kept_by_the_core(v) => out.push((e.clone(), Ink::Warn)),
        FwStatus::Unavailable(e) => out.push((format!("{e}. Incoming connections are NOT blocked."), Ink::Bad)),
    }
    if v.ssh_boot {
        out.push(("Remote diagnostics (boot parameter iyakki.ssh=1) is on, so SSH (port 22) is allowed from the local network.".into(), Ink::Warn));
    }
    if let Some(e) = &v.last_error {
        if !matches!(v.status, FwStatus::NotProtected(_) | FwStatus::Unavailable(_)) {
            out.push((format!("The last change failed and was not applied: {e}"), Ink::Bad));
        }
    }
    if changes > 0 {
        out.push((format!("{changes} change(s) not applied yet. y applies them (then you have 60 s to keep them), u discards them."), Ink::Warn));
    }
    if !writable && !kept_by_the_core(v) {
        out.push(("This window runs on another computer: the page shows IYAKKI's firewall settings but changes nothing here.".into(), Ink::Muted));
    }
    out
}

/// The words under the big status in the simple view.
pub fn simple_status(v: &FwView, changes: usize, writable: bool) -> Vec<(String, Ink)> {
    let mut out: Vec<(String, Ink)> = Vec::new();
    let blocking = "Everything that comes in from the network is blocked, except what is allowed below.";
    match &v.status {
        FwStatus::On => out.push((blocking.into(), Ink::Text)),
        FwStatus::Pending { secs_left } => {
            out.push((format!("Keep this change? {secs_left} s left, then it is undone by itself."), Ink::Warn));
            out.push((blocking.into(), Ink::Text));
        }
        FwStatus::Off => out.push(("The firewall is Open: nothing is blocked. Choose Standard to protect this computer.".into(), Ink::Warn)),
        FwStatus::OffThisBoot => out.push(("Open for this start only (it was asked for when the computer started). It goes back to Standard at the next restart.".into(), Ink::Warn)),
        FwStatus::NotProtected(e) => out.push((format!("NOT PROTECTED: {e}. Nothing is being blocked. Restart the computer; if it stays like this, open Rules for details."), Ink::Bad)),
        FwStatus::Unavailable(e) if kept_by_the_core(v) => out.push((e.clone(), Ink::Warn)),
        FwStatus::Unavailable(e) => out.push((format!("{e}. Nothing is being blocked."), Ink::Bad)),
    }
    if v.ssh_boot {
        out.push(("Remote diagnostics is on (set when the computer started), so SSH is allowed from the local network.".into(), Ink::Warn));
    }
    if let Some(e) = &v.last_error {
        if !matches!(v.status, FwStatus::NotProtected(_) | FwStatus::Unavailable(_)) {
            out.push((format!("The last change was not applied: {e} Your earlier settings are still in force."), Ink::Bad));
        }
    }
    if changes > 0 {
        out.push((format!("{changes} change(s) from Rules are not applied yet. Apply them (you then have 60 s to keep them) or Discard them."), Ink::Warn));
    }
    if !writable && !kept_by_the_core(v) {
        out.push(("This window runs on another computer: this page shows IYAKKI's firewall and changes nothing here.".into(), Ink::Muted));
    }
    out
}

/// "12 let in" for rule `id`, nothing when the rule is not counted.
pub fn let_in_text(counts: &[(u32, u64)], id: u32) -> Option<String> {
    let n: u64 = counts.iter().filter(|c| c.0 == id).map(|c| c.1).sum();
    counts.iter().any(|c| c.0 == id).then(|| format!("{n} let in"))
}

pub fn blocked_line(b: &Blocked) -> String {
    let ago = b.ago_secs.max(0);
    let when = if ago < 60 { format!("{ago} s ago") } else if ago < 3600 { format!("{} min ago", ago / 60) } else { format!("{} h ago", ago / 3600) };
    format!("{when}  {}  {}{}{}", b.src, b.proto, if b.dport != 0 { format!(" port {}", b.dport) } else { String::new() }, if b.count > 1 { format!("  x{}", b.count) } else { String::new() })
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Act {
    /// Switch to Open: nothing is blocked.
    Open,
    Remove(Option<Preset>, Vec<u32>),
    /// Delete a rule of the Advanced view (KI-3999): by id.
    DeleteRule(u32),
    /// Delete a row of the Outgoing view (KI-3999): by kind and id.
    DeleteOut(OutKind, u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum FormKind {
    Service,
    Port,
    Address,
    Rule(Option<u32>),
    Basics,
    Outgoing,
    OutRule(Option<u32>),
    Forward(Option<u32>),
    PortFwd(Option<u32>),
}

/// The three kinds of row of the Outgoing view; the list id is the letter and the number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutKind {
    Rule,
    Forward,
    PortForward,
}

impl OutKind {
    fn letter(self) -> char {
        match self {
            OutKind::Rule => 'o',
            OutKind::Forward => 'f',
            OutKind::PortForward => 'p',
        }
    }
}

fn dest_words(d: &str) -> String {
    if d.trim().is_empty() { "any destination".to_string() } else { d.trim().to_string() }
}

fn ports_words(p: &str) -> String {
    if p.trim().is_empty() { "all ports".to_string() } else { format!("ports {}", p.trim()) }
}

/// The rows of the Outgoing view: `(kind, id, title, detail)`, the outgoing rules first (the first that matches decides), then the forwards.
pub fn out_rows(o: &FwOutgoing) -> Vec<(OutKind, u32, String, String)> {
    let mut v = Vec::new();
    for r in &o.lists.rules {
        let iface = if r.iface.is_empty() { "any interface".to_string() } else { format!("on {}", r.iface) };
        let mut d = vec![format!("{} {}", r.proto.label(), ports_words(&r.ports)), iface, if r.enabled { "on".into() } else { "off".into() }];
        if !r.note.is_empty() {
            d.push(r.note.clone());
        }
        v.push((OutKind::Rule, r.id, format!("{} {}", if r.allow { "Allow" } else { "Block" }, dest_words(&r.dest)), d.join(" \u{b7} ")));
    }
    for f in &o.lists.forwards {
        let mut d = vec![format!("{} {}", f.proto.label(), ports_words(&f.ports)), if f.enabled { "on".into() } else { "off".into() }];
        if !f.note.is_empty() {
            d.push(f.note.clone());
        }
        v.push((OutKind::Forward, f.id, format!("Forward {} to {}: {}", f.from_iface, f.to_iface, dest_words(&f.dest)), d.join(" \u{b7} ")));
    }
    for p in &o.lists.port_forwards {
        let mut d = vec![format!("{} port {}", p.proto.label(), p.port), format!("arriving on {}", p.iface), if p.enabled { "on".into() } else { "off".into() }];
        if !p.note.is_empty() {
            d.push(p.note.clone());
        }
        v.push((OutKind::PortForward, p.id, format!("Port forward {} to {}:{}", p.port, p.to, p.to_port), d.join(" \u{b7} ")));
    }
    v
}

enum Modal {
    Confirm(Dialog, Act),
    Form(ModalForm, FormKind),
}

/// Settings -> Firewall.
pub struct FirewallPanel {
    port: Shared,
    app: FirewallApp,
    opened: Rc<Cell<bool>>,
    tabs: TabStrip,
    list: ListView,
    presets: ListView,
    draft: Option<FwConfig>,
    msg: Option<(String, bool)>,
    modal: Option<Modal>,
    /// The entries the Allowed list shows (the list's ids are their numbers).
    shown: Vec<Entry>,
    /// A second form the first one asks for (Add -> Custom port).
    next_form: Option<FormKind>,
    /// Where the Status view is drawn in the pane (its fingers are given in the app's own coordinates).
    status_at: (f32, f32),
    /// The editor tabs scroll as one page.
    scroll: Option<iyakki_ui_sdk::scrollarea::ScrollArea>,
    /// The card whose menu is open (the list item's id).
    menu: Option<String>,
}

impl FirewallPanel {
    pub fn new(port: Box<dyn FirewallSettingsPort>) -> FirewallPanel {
        let port: Shared = Rc::new(RefCell::new(port));
        let opened = Rc::new(Cell::new(false));
        let app = FirewallApp::new(Box::new(Embed { port: port.clone(), open: opened.clone() }));
        let mut list = ListView::new(A_LIST, Select::Single);
        list.pick.searchable = false;
        let mut presets = ListView::new(A_PRESETS, Select::Single);
        presets.pick.searchable = false;
        let mut tabs = TabStrip::tabs(A_TABS, &["Status", "Allowed", "Rules", "Presets", "Outgoing"]);
        tabs.set_selected(TAB_ALLOWED);
        FirewallPanel { port, app, opened, tabs, list, presets, draft: None, msg: None, modal: None, shown: Vec::new(), next_form: None, status_at: (0.0, 0.0), scroll: Some(iyakki_ui_sdk::scrollarea::ScrollArea::new(A_SCROLL)), menu: None }
    }

    /// The page the person is on: 0 Status, 1 Allowed, 2 Rules, 3 Presets, 4 Outgoing.
    pub fn tab(&self) -> usize {
        self.tabs.selected()
    }

    pub fn show_tab(&mut self, t: usize) {
        self.tabs.set_selected(t);
    }

    /// The last line the panel said and whether it was good news.
    /// A form or a question is open over the page.
    pub fn modal_open(&self) -> bool {
        self.modal.is_some()
    }

    pub fn message(&self) -> Option<(&str, bool)> {
        self.msg.as_ref().map(|m| (m.0.as_str(), m.1))
    }

    /// Whether a change is waiting for Apply (the draft).
    pub fn has_draft(&self) -> bool {
        self.draft.is_some()
    }

    pub fn has_dialog(&self) -> bool {
        self.modal.is_some()
    }

    fn ok(&mut self, t: impl Into<String>) {
        self.msg = Some((t.into(), true));
    }

    fn fail(&mut self, t: impl Into<String>) {
        self.msg = Some((t.into(), false));
    }

    fn base(&self) -> Result<FwConfig, String> {
        self.port.borrow().config()
    }

    fn cfg(&self) -> Result<FwConfig, String> {
        match &self.draft {
            Some(d) => Ok(d.clone()),
            None => self.base(),
        }
    }

    fn pending(&self) -> bool {
        self.port.borrow().view().is_ok_and(|v| matches!(v.status, FwStatus::Pending { .. }))
    }

    /// Edit the draft; a draft that equals what is in force is dropped.
    fn edit(&mut self, f: impl FnOnce(&mut FwConfig)) -> Result<(), String> {
        let mut c = self.cfg()?;
        f(&mut c);
        let base = self.base()?;
        self.draft = if c == base { None } else { Some(c) };
        Ok(())
    }

    fn audit(&self, action: &str, detail: &str) {
        self.port.borrow_mut().audit(action, detail);
    }

    /// The checks every change starts with: an administrator, on this computer.
    fn may_change(&mut self) -> bool {
        if !self.port.borrow().is_admin() {
            self.audit("settings.denied", "Firewall");
            self.fail("Only administrators can change the firewall.");
            return false;
        }
        if !self.port.borrow().writable() {
            self.fail("This window runs on another computer; it cannot change IYAKKI's firewall.");
            return false;
        }
        true
    }

    /// Apply `c` at once (the simple view). A failure leaves it as a draft so the person sees it and can discard it.
    fn commit(&mut self, c: FwConfig, audit: &str, done: &str) {
        let r = self.port.borrow_mut().apply(c.clone());
        match r {
            Ok(a) => {
                self.draft = None;
                self.audit(if a.kept { "firewall.keep" } else { "firewall.apply" }, audit);
                self.ok(if self.pending() { format!("{done} Choose Keep within 60 seconds, or Undo. If you do nothing it is undone.") } else { done.to_string() });
            }
            Err(e) => {
                self.draft = Some(c);
                self.fail(format!("Not applied: {e} Choose Discard to go back to what is in force."));
            }
        }
    }

    fn remove(&mut self, preset: Option<Preset>, rules: &[u32]) {
        let Ok(mut c) = self.cfg() else { return };
        if let Some(p) = preset {
            c.set_preset(p, false);
        }
        for id in rules {
            c.remove(*id);
        }
        let what = preset.map_or_else(|| "rule".to_string(), |p| p.title().to_string());
        self.commit(c, &format!("removed {what} from Settings"), "Removed.");
    }

    fn selected_entry(&self) -> Option<Entry> {
        let i: usize = self.list.cursor_id()?.parse().ok()?;
        self.shown.get(i).cloned()
    }

    /// The row of the Outgoing view the cursor is on.
    fn selected_out(&self) -> Option<(OutKind, u32)> {
        let id = self.list.cursor_id()?;
        let n: u32 = id.get(1..)?.parse().ok()?;
        match id.chars().next()? {
            'o' => Some((OutKind::Rule, n)),
            'f' => Some((OutKind::Forward, n)),
            'p' => Some((OutKind::PortForward, n)),
            _ => None,
        }
    }

    fn selected_rule(&self) -> Option<FwRule> {
        let id: u32 = self.list.cursor_id()?.parse().ok()?;
        self.cfg().ok()?.rules.into_iter().find(|r| r.id == id)
    }

    /// Fill the lists from the configuration now (the draft when there is one).
    fn sync(&mut self) {
        let Ok(c) = self.cfg() else { return };
        if self.tab() == TAB_RULES {
            let now = self.port.borrow().now();
            self.list.set_items(c.rules.iter().map(|r| Item::new(&r.id.to_string(), &format!("{}  {}", r.kind.label(), r.value)).with_detail(&rule_detail(r, now))).collect());
        } else if self.tab() == TAB_OUTGOING {
            self.list.set_items(out_rows(&c.outgoing).iter().map(|(k, id, t, d)| Item::new(&format!("{}{id}", k.letter()), t).with_detail(d)).collect());
        } else {
            self.shown = entries(&c);
            self.list.set_items(self.shown.iter().enumerate().map(|(i, e)| Item::new(&i.to_string(), &e.title).with_detail(&e.detail)).collect());
        }
        self.presets.set_items(Preset::ALL.iter().enumerate().map(|(i, p)| Item::new(&i.to_string(), &format!("[{}] {}", if c.has(*p) { "x" } else { " " }, p.title())).with_detail(p.explain())).collect());
    }

    fn buttons(&self) -> Vec<Btn> {
        let b = |l: &str, k: char| btn(l, BTN + k as u32);
        let mut v: Vec<Btn> = Vec::new();
        let pending = self.pending();
        match self.tab() {
            TAB_ALLOWED => {
                if pending {
                    v.extend([b("Keep", 'k'), b("Undo", 'v')]);
                }
                v.extend([b("Add\u{2026}", 'a'), b("Remove", 'd')]);
                if self.draft.is_some() {
                    v.extend([b("Apply", 'y'), b("Discard", 'u')]);
                }
                v.extend([b("Standard", '1'), b("Open", '2'), b("Advanced\u{2026}", 'A')]);
            }
            TAB_RULES => {
                if pending {
                    v.extend([b("Keep", 'k'), b("Revert", 'v')]);
                }
                v.extend([b("Add rule\u{2026}", 'a'), b("Edit", 'e'), b("Allow on/off", 'x'), b("Delete", 'd'), b("Outgoing\u{2026}", 'g'), b("Apply", 'y')]);
                if self.draft.is_some() {
                    v.push(b("Discard", 'u'));
                }
                v.extend([b("Look up names", 'r'), b("Clear log", 'b'), b("Copy rules", 'c'), b("Import rules", 'i'), b("Basics\u{2026}", 'n'), b("On/off", 'o'), b("Disable now", 'z'), b("Simple view", 'A')]);
            }
            TAB_OUTGOING => {
                if pending {
                    v.extend([b("Keep", 'k'), b("Revert", 'v')]);
                }
                v.extend([b("Add outgoing rule\u{2026}", 'a'), b("Add forwarding\u{2026}", 'f'), b("Add port forward\u{2026}", 'p'), b("Edit", 'e'), b("On/off", 'x'), b("Delete", 'd'), b("Outgoing switch\u{2026}", 'g'), b("Apply", 'y')]);
                if self.draft.is_some() {
                    v.push(b("Discard", 'u'));
                }
            }
            TAB_PRESETS => {
                if pending {
                    v.extend([b("Keep", 'k'), b("Revert", 'v')]);
                }
                v.push(b("Apply", 'y'));
                if self.draft.is_some() {
                    v.push(b("Discard", 'u'));
                }
                v.push(b("Basics\u{2026}", 'n'));
            }
            _ => {}
        }
        v
    }

    /// One of the one-letter commands of the old page (a key or a button).
    fn command(&mut self, k: char) {
        self.sync();
        if k == 'A' {
            let to = if self.tab() == TAB_RULES { TAB_ALLOWED } else { TAB_RULES };
            self.tabs.set_selected(to);
            self.ok(if to == TAB_RULES { "Rules: every rule, preset and the log. Choose Simple view to go back." } else { "Simple view." });
            self.sync();
            return;
        }
        if self.tab() == TAB_STATUS {
            return;
        }
        let simple = self.tab() == TAB_ALLOWED;
        if self.tab() == TAB_OUTGOING && matches!(k, 'a' | 'f' | 'p' | 'e' | 'x' | 'd' | 'g') {
            if self.may_change() {
                self.outgoing_command(k);
            }
            self.sync();
            return;
        }
        if matches!(k, 'c' | 'i') && matches!(self.tab(), TAB_RULES | TAB_OUTGOING) {
            if self.may_change() {
                self.export_or_import(k);
            }
            self.sync();
            return;
        }
        if simple && matches!(k, 'e' | 'x' | 'p' | 'o' | 'i' | 'c' | 'b' | 'g' | 'n' | 'z' | 'r') {
            self.ok("That is in Rules. Choose Advanced\u{2026} below the list.");
            return;
        }
        if !matches!(k, 'a' | 'e' | 'x' | 'd' | 'p' | 'y' | 'k' | 'v' | 'o' | 'u' | 'z' | 'r' | 'b' | 'g' | 'n' | '1' | '2' | '3') {
            return;
        }
        if !self.may_change() {
            return;
        }
        let cfg = match self.cfg() {
            Ok(c) => c,
            Err(e) => return self.fail(e),
        };
        match k {
            'a' if simple => self.open_form(FormKind::Service),
            'a' => self.open_form(FormKind::Rule(None)),
            'e' => match self.selected_rule() {
                Some(r) => self.open_form(FormKind::Rule(Some(r.id))),
                None => self.fail("Add a rule first (a)."),
            },
            'x' => match self.selected_rule() {
                Some(r) => {
                    let on = !r.enabled;
                    if let Err(e) = self.edit(|c| {
                        if let Some(x) = c.rule_mut(r.id) {
                            x.enabled = on;
                        }
                    }) {
                        return self.fail(e);
                    }
                    self.audit("firewall.rule.toggle", &format!("{} {} {}", r.kind.label(), r.value, if on { "on" } else { "off" }));
                    self.ok(format!("{} is {} (not applied yet: y).", r.value, if on { "allowed again" } else { "switched off" }));
                }
                None => self.fail("Choose a rule first."),
            },
            'd' if simple => match self.selected_entry() {
                None => self.fail("There is nothing to remove: nothing is allowed in yet."),
                Some(e) if e.preset.is_some_and(Preset::may_lock_out) => {
                    let what = e.title.clone();
                    let msg = format!("Stop allowing {what}? If you are using this computer through {what} right now, you will lose the connection. The change is undone by itself after 60 seconds unless you choose Keep, so you can get back in.");
                    self.modal = Some(Modal::Confirm(Dialog::ask(A_DIALOG, "Remove", &msg, "Yes, remove", true), Act::Remove(e.preset, e.rules)));
                }
                Some(e) => self.remove(e.preset, &e.rules),
            },
            'd' => match self.selected_rule() {
                Some(r) => {
                    let msg = format!("Remove the rule for {} ({})? This is not applied yet: the change waits for Apply, and Revert or Discard brings the rule back.", r.value, r.kind.label());
                    self.modal = Some(Modal::Confirm(Dialog::ask(A_DIALOG, "Remove", &msg, "Yes, remove", true), Act::DeleteRule(r.id)));
                }
                None => self.fail("Choose a rule first."),
            },
            'p' => self.tabs.set_selected(TAB_PRESETS),
            'n' => self.open_form(FormKind::Basics),
            'g' => self.open_form(FormKind::Outgoing),
            'o' => {
                let on = !cfg.enabled;
                let _ = self.edit(|c| c.enabled = on);
                self.ok(if on { "The firewall will be switched on (not applied yet: y)." } else { "The firewall will be switched off (not applied yet: y)." });
            }
            'u' => {
                self.draft = None;
                self.ok("Changes discarded.");
            }
            'y' => match self.draft.clone() {
                None => self.fail("There is nothing to apply: the rules in force are what you see."),
                Some(c) => {
                    let r = self.port.borrow_mut().apply(c);
                    match r {
                        Ok(a) => {
                            self.draft = None;
                            self.audit(if a.kept { "firewall.keep" } else { "firewall.apply" }, if a.kept { "from Settings: only opens, kept at once" } else { "from Settings" });
                            self.ok(if self.pending() { "Applied. Press k within 60 seconds to keep these rules, or v to go back. If nothing is pressed they are taken back." } else { "Applied." });
                        }
                        Err(e) => self.fail(format!("Not applied: {e}")),
                    }
                }
            },
            'k' => {
                let r = self.port.borrow_mut().keep();
                match r {
                    Ok(()) => {
                        self.audit("firewall.keep", "");
                        self.ok("Kept: these rules are saved and stay after a restart.")
                    }
                    Err(e) => self.fail(e),
                }
            }
            'v' => {
                let r = self.port.borrow_mut().revert();
                match r {
                    Ok(()) => {
                        self.audit("firewall.revert", "");
                        self.ok("Reverted to the rules you last kept.")
                    }
                    Err(e) => self.fail(e),
                }
            }
            'z' => {
                let r = self.port.borrow_mut().disable_now();
                match r {
                    Ok(()) => {
                        self.draft = None;
                        self.audit("firewall.disable", "emergency off from Settings");
                        self.ok("The firewall is off. Switch it on again with o and y when you are ready.")
                    }
                    Err(e) => self.fail(format!("Could not switch the firewall off: {e}")),
                }
            }
            'r' => {
                self.port.borrow_mut().dns_refresh();
                self.ok("Host names will be looked up again in a moment.");
            }
            'b' => {
                self.port.borrow_mut().clear_blocked();
                self.ok("The list of blocked attempts is cleared.");
            }
            '1' => {
                // KI-10201: "already" is judged by what the engine does, not by the saved setting alone
                let engine_on = self.port.borrow().view().is_ok_and(|v| matches!(v.status, FwStatus::On | FwStatus::Pending { .. }));
                if cfg.enabled && engine_on && !(cfg.outgoing.enabled && cfg.outgoing.block_by_default) {
                    self.ok("Already Standard: everything coming in is blocked except what is allowed below.");
                } else {
                    let mut c = cfg;
                    c.enabled = true;
                    self.commit(c, "mode standard", "Standard is on.");
                }
            }
            '2' => {
                if !cfg.enabled {
                    self.ok("Already Open: nothing is blocked.");
                } else {
                    let msg = "Switch the firewall to Open? Nothing coming in will be blocked: anything on this computer that listens can be reached from the network. You can choose Standard again at any time.";
                    self.modal = Some(Modal::Confirm(Dialog::ask(A_DIALOG, "Open the firewall", msg, "Yes, open", true), Act::Open));
                }
            }
            '3' => self.fail("Locked down is set up in the Outgoing view: add an Allow rule, then switch outgoing rules on with the default \"block it\"."),
            _ => {}
        }
        self.sync();
    }

    /// The keys of the Outgoing view: add, edit, switch off and delete a row; the first switch and the default are in the form of `g`.
    fn outgoing_command(&mut self, k: char) {
        match k {
            'a' => self.open_form(FormKind::OutRule(None)),
            'f' => self.open_form(FormKind::Forward(None)),
            'p' => self.open_form(FormKind::PortFwd(None)),
            'g' => self.open_form(FormKind::Outgoing),
            'e' => match self.selected_out() {
                Some((OutKind::Rule, id)) => self.open_form(FormKind::OutRule(Some(id))),
                Some((OutKind::Forward, id)) => self.open_form(FormKind::Forward(Some(id))),
                Some((OutKind::PortForward, id)) => self.open_form(FormKind::PortFwd(Some(id))),
                None => self.fail("Add a rule first."),
            },
            'd' => {
                let Some((kind, id)) = self.selected_out() else { return self.fail("Choose a row first.") };
                let what = self.out_what(kind);
                let name = out_rows(&self.cfg().map(|c| c.outgoing).unwrap_or_default()).into_iter().find(|(k, i, _, _)| *k == kind && *i == id).map(|(_, _, t, _)| t).unwrap_or_default();
                let msg = format!("Remove the {what} \"{name}\"? This is not applied yet: the change waits for Apply, and Revert or Discard brings it back.");
                self.modal = Some(Modal::Confirm(Dialog::ask(A_DIALOG, "Remove", &msg, "Yes, remove", true), Act::DeleteOut(kind, id)));
            }
            'x' => {
                let Some((kind, id)) = self.selected_out() else { return self.fail("Choose a row first.") };
                self.change_out(kind, id, false);
            }
            _ => {}
        }
    }

    fn out_what(&self, kind: OutKind) -> &'static str {
        match kind {
            OutKind::Rule => "outgoing rule",
            OutKind::Forward => "forwarding rule",
            OutKind::PortForward => "port forward",
        }
    }

    /// Switch a row of the Outgoing view on or off, or delete it (`del`: only after the confirm card).
    fn change_out(&mut self, kind: OutKind, id: u32, del: bool) {
        {
            {
                let mut on = false;
                let r = self.edit(|c| {
                    let l = &mut c.outgoing.lists;
                    match kind {
                        OutKind::Rule => {
                            if del {
                                l.rules.retain(|r| r.id != id);
                            } else if let Some(r) = l.rules.iter_mut().find(|r| r.id == id) {
                                r.enabled = !r.enabled;
                                on = r.enabled;
                            }
                        }
                        OutKind::Forward => {
                            if del {
                                l.forwards.retain(|r| r.id != id);
                            } else if let Some(r) = l.forwards.iter_mut().find(|r| r.id == id) {
                                r.enabled = !r.enabled;
                                on = r.enabled;
                            }
                        }
                        OutKind::PortForward => {
                            if del {
                                l.port_forwards.retain(|r| r.id != id);
                            } else if let Some(r) = l.port_forwards.iter_mut().find(|r| r.id == id) {
                                r.enabled = !r.enabled;
                                on = r.enabled;
                            }
                        }
                    }
                    c.outgoing.recount();
                });
                if let Err(e) = r {
                    return self.fail(e);
                }
                let what = self.out_what(kind);
                if del {
                    self.audit("firewall.outgoing.delete", &format!("{what} {id}"));
                    self.ok(format!("Removed the {what} (not applied yet: y)."));
                } else {
                    self.audit("firewall.outgoing.toggle", &format!("{what} {id} {}", if on { "on" } else { "off" }));
                    self.ok(format!("The {what} is {} (not applied yet: y).", if on { "on again" } else { "switched off" }));
                }
            }
        }
    }

    /// Delete a rule of the Advanced view (after the confirm card).
    fn delete_rule(&mut self, id: u32) {
        let Some(r) = self.cfg().ok().and_then(|c| c.rules.into_iter().find(|r| r.id == id)) else { return self.fail("That rule is gone already.") };
        let _ = self.edit(|c| {
            c.remove(r.id);
        });
        self.audit("firewall.rule.delete", &format!("{} {}", r.kind.label(), r.value));
        self.ok(format!("Removed the rule for {} (not applied yet: y).", r.value));
    }

    /// Copy the rules as text, or read copied text back as a draft.
    fn export_or_import(&mut self, k: char) {
        if k == 'c' {
            let exported = self.port.borrow().export_json();
            match exported {
                Ok(t) => {
                    self.port.borrow_mut().copy(&t);
                    self.audit("firewall.export", "");
                    self.ok("Copied the rules as text (also the presets). Import them on another computer with Import rules.");
                }
                Err(e) => self.fail(e),
            }
            return;
        }
        let clip = self.port.borrow().clipboard();
        let Some(text) = clip else { return self.fail("Copy the exported rules first, then choose Import rules.") };
        let read = self.port.borrow().import_json(&text);
        match read {
            Ok(c) => {
                let n = c.rules.len();
                let checked = self.port.borrow().check_outgoing(&c.outgoing);
                if let Err(e) = checked {
                    return self.fail(e);
                }
                match self.edit(|d| *d = c) {
                    Ok(()) => {
                        self.audit("firewall.import", &format!("{n} rules"));
                        self.ok(format!("Imported {n} rule(s) as changes (not applied yet: y)."));
                    }
                    Err(e) => self.fail(e),
                }
            }
            Err(e) => self.fail(e),
        }
    }

    fn open_form(&mut self, kind: FormKind) {
        // F-SDK-9976: a form is never filled from default settings (saving it would write them); the page says what the core said
        let cfg = match self.cfg() {
            Ok(c) => c,
            Err(e) => return self.fail(e),
        };
        let form = match &kind {
            FormKind::Service => {
                let labels: Vec<&str> = SERVICES.iter().map(|s| s.0).collect();
                ModalForm::new(A_FORM, "Allow what?").with_submit("Allow").choice("Allow what?", &labels, 0, "Left and Right choose; the last two ask for details.")
            }
            FormKind::Port => ModalForm::new(A_FORM, "Allow a port")
                .with_submit("Allow")
                .text("Port", "", "one port such as 8080, several such as 80,443, or a range such as 8000-8100")
                .choice("Protocol", &Proto::ALL, 1, "")
                .choice("Who may connect", &["Computers on my local network (recommended)", "Anyone who can reach this computer"], 0, "")
                .text("Note", "", "optional: what it is for (up to 60 characters)"),
            FormKind::Address => ModalForm::new(A_FORM, "Allow a computer or network")
                .with_submit("Allow")
                .text("Name, address or range", "", "a computer name (nas.local), an address (192.168.1.20), a range (192.168.1.10-192.168.1.50) or a network (192.168.1.0/24)")
                .text("Port", "", "empty: every port. Or one such as 22, or several such as 80,443")
                .text("Note", "", "optional: what it is for"),
            FormKind::Rule(id) => {
                let r = id.and_then(|i| cfg.rules.iter().find(|r| r.id == i).cloned()).unwrap_or_else(|| FwRule::new(RuleKind::Host, ""));
                let keep_end = r.expires != 0;
                let kinds: Vec<&str> = RuleKind::ALL.iter().map(|k| k.label()).collect();
                ModalForm::new(A_FORM, if id.is_some() { "Edit rule" } else { "Allow incoming connections from..." })
                    .choice("Type", &kinds, RuleKind::ALL.iter().position(|k| *k == r.kind).unwrap_or(0), "")
                    .text("Value", &r.value, "host name (nas.local; only as trustworthy as your DNS), IP address, range 192.168.1.10-192.168.1.50, or network 192.168.1.0/24")
                    .choice("Protocol", &Proto::ALL, r.proto.index(), "")
                    .text("Ports", &r.ports, "empty: every port. Otherwise 22 or 80,443 or 8000-8100")
                    .text("Interface", &r.iface, "empty: any. Otherwise only packets arriving on this one, for example eth0")
                    .text("Note", &r.comment, "for you; up to 80 characters")
                    .choice("Allow for", &RULE_ENDS.iter().map(|e| e.0).chain(keep_end.then_some("Keep the current end time")).collect::<Vec<_>>(), if keep_end { RULE_ENDS.len() } else { 0 }, "a rule with an end time switches itself off")
            }
            FormKind::OutRule(id) => {
                let r = id.and_then(|i| cfg.outgoing.lists.rules.iter().find(|r| r.id == i).cloned());
                let allow = r.as_ref().is_none_or(|r| r.allow);
                let r = r.unwrap_or(OutRuleLine { id: 0, enabled: true, allow: true, dest: String::new(), proto: Proto::Both, ports: String::new(), iface: String::new(), note: String::new() });
                ModalForm::new(A_FORM, if id.is_some() { "Edit outgoing rule" } else { "Outgoing rule" })
                    .choice("What to do", &["Allow", "Block"], usize::from(!allow), "the first rule that matches a connection decides")
                    .text("Destination", &r.dest, "empty: anywhere. An address, a range 10.0.0.1-10.0.0.9 or a network 10.0.0.0/8")
                    .choice("Protocol", &Proto::ALL, r.proto.index(), "")
                    .text("Ports", &r.ports, "empty: every port. Otherwise 443 or 80,443 or 8000-8100")
                    .text("Interface", &r.iface, "empty: any. Otherwise only packets leaving on this one, for example eth0")
                    .text("Note", &r.note, "for you; up to 80 characters")
            }
            FormKind::Forward(id) => {
                let f = id.and_then(|i| cfg.outgoing.lists.forwards.iter().find(|f| f.id == i).cloned()).unwrap_or(ForwardLine { id: 0, enabled: true, from_iface: String::new(), to_iface: String::new(), dest: String::new(), proto: Proto::Both, ports: String::new(), note: String::new() });
                ModalForm::new(A_FORM, if id.is_some() { "Edit forwarding rule" } else { "Forwarding rule" })
                    .text("Comes in on", &f.from_iface, "an interface such as eth0")
                    .text("Goes out on", &f.to_iface, "an interface such as wlan0")
                    .text("Destination", &f.dest, "empty: anywhere")
                    .choice("Protocol", &Proto::ALL, f.proto.index(), "")
                    .text("Ports", &f.ports, "empty: every port")
                    .text("Note", &f.note, "for you; up to 80 characters")
            }
            FormKind::PortFwd(id) => {
                let p = id.and_then(|i| cfg.outgoing.lists.port_forwards.iter().find(|p| p.id == i).cloned()).unwrap_or(PortForwardLine { id: 0, enabled: true, iface: String::new(), proto: Proto::Tcp, port: 0, to: String::new(), to_port: 0, note: String::new() });
                ModalForm::new(A_FORM, if id.is_some() { "Edit port forward" } else { "Port forward" })
                    .text("Arrives on", &p.iface, "an interface such as eth0")
                    .choice("Protocol", &["TCP", "UDP"], usize::from(p.proto == Proto::Udp), "make two forwards for both")
                    .number("Port on this computer", &if p.port == 0 { String::new() } else { p.port.to_string() }, Some(1.0), Some(65535.0), "1 to 65535")
                    .text("Send to", &p.to, "a computer on your local network, for example 192.168.1.20")
                    .number("Port there", &if p.to_port == 0 { String::new() } else { p.to_port.to_string() }, Some(1.0), Some(65535.0), "1 to 65535")
                    .text("Note", &p.note, "for you; up to 80 characters")
            }
            FormKind::Basics => ModalForm::new(A_FORM, "Ping and basics")
                .choice("Ping (echo request)", &Ping::ALL, cfg.ping.index(), "")
                .choice("Cluster and container networks on this machine", &["blocked like the rest", "trusted (recommended with k3s or podman)"], usize::from(cfg.trust_containers), "")
                .choice("Networks of a connected VPN", &["not the local network", "count as the local network"], usize::from(cfg.vpn_local), "the presets, ping and remote diagnostics then reach VPN peers")
                .number("Look up host names again every (minutes)", &cfg.refresh_minutes.to_string(), Some(1.0), Some(1440.0), "1 to 1440; also when the network changes"),
            FormKind::Outgoing => ModalForm::new(A_FORM, "Outgoing connections")
                .with_note(&outgoing_line(&cfg.outgoing))
                .choice("Outgoing rules", &["off (nothing is filtered outgoing)", "on"], usize::from(cfg.outgoing.enabled), "")
                .choice("When no rule matches", &["let the connection out", "block it (needs at least one Allow rule)"], usize::from(cfg.outgoing.block_by_default), "Blocking by default cuts every connection no rule lets out; the 60-second Keep/Undo gives you the way back."),
        };
        self.modal = Some(Modal::Form(form, kind));
    }

    fn submit(&mut self, kind: &FormKind, f: &ModalForm) -> Result<String, String> {
        if !self.may_change() {
            return Err(self.msg.as_ref().map(|m| m.0.clone()).unwrap_or_default());
        }
        let mut c = self.cfg()?;
        match kind {
            FormKind::Service => {
                let i = f.choice_of(0);
                match SERVICES.get(i).and_then(|s| s.1) {
                    Some(p) => {
                        if c.has(p) {
                            return Ok(format!("{} is already allowed.", p.title()));
                        }
                        c.set_preset(p, true);
                        self.commit(c, &format!("allowed {} from Settings", p.title()), &format!("{} is now allowed from your local network.", p.title()));
                        Ok(String::new())
                    }
                    None => {
                        // the form of the chosen kind comes next
                        self.pending_form(if i == 6 { FormKind::Port } else { FormKind::Address });
                        Ok(String::new())
                    }
                }
            }
            FormKind::Port => {
                let ports = f.value(0);
                if ports.is_empty() {
                    return Err("Type the port to open, for example 8080.".into());
                }
                let note: String = f.value(3).chars().take(60).collect();
                let comment = if note.is_empty() { format!("{PORT_TAG}{ports}") } else { format!("{PORT_TAG}{ports}: {note}") };
                let sources: Vec<String> = if f.choice_of(2) == 1 { vec!["0.0.0.0/0".into(), "::/0".into()] } else { self.port.borrow().local_networks() };
                for s in sources {
                    let mut r = FwRule::new(RuleKind::Cidr, &s);
                    r.proto = Proto::of(f.choice_of(1));
                    r.ports = ports.clone();
                    r.comment = comment.clone();
                    self.port.borrow().check_rule(&r).map_err(|e| format!("{e} Check the port and try again."))?;
                    c.add(r);
                }
                if c.rules.len() > MAX_RULES {
                    return Err(format!("At most {MAX_RULES} rules."));
                }
                self.commit(c, &format!("allowed port {ports}"), &format!("Port {ports} is now allowed."));
                Ok(String::new())
            }
            FormKind::Address => {
                let v = f.value(0);
                if v.is_empty() {
                    return Err("Paste or type a computer name, an address, a range or a network.".into());
                }
                let mut r = FwRule::new(guess_kind(&v), &v);
                r.ports = f.value(1);
                r.comment = f.value(2);
                self.port.borrow().check_rule(&r).map_err(|e| format!("{e} Check what you typed and try again."))?;
                c.add(r);
                self.commit(c, &format!("allowed {v}"), &format!("{v} is now allowed."));
                Ok(String::new())
            }
            FormKind::Rule(id) => {
                let mut r = FwRule::new(RuleKind::ALL.get(f.choice_of(0)).copied().unwrap_or(RuleKind::Host), &f.value(1));
                r.proto = Proto::of(f.choice_of(2));
                r.ports = f.value(3);
                r.iface = f.value(4);
                r.comment = f.value(5);
                let old_expires = id.and_then(|i| c.rules.iter().find(|x| x.id == i)).map_or(0, |o| o.expires);
                r.expires = match f.choice_of(6) {
                    i if i == RULE_ENDS.len() => old_expires,
                    i => RULE_ENDS.get(i).map_or(0, |e| if e.1 == 0 { 0 } else { self.port.borrow().now() + e.1 }),
                };
                if let Some(old) = id.and_then(|i| c.rules.iter().find(|x| x.id == i)) {
                    r.id = old.id;
                    r.enabled = old.enabled;
                }
                let warn = self.port.borrow().check_rule(&r)?.into_iter().find(|w| !w.starts_with("A name is only")).unwrap_or_default();
                let detail = format!("{} {} {} {}", r.kind.label(), r.value, r.proto.label(), r.ports);
                match id {
                    Some(i) => {
                        if let Some(x) = c.rule_mut(*i) {
                            *x = r;
                        }
                    }
                    None => {
                        c.add(r);
                    }
                }
                self.edit(|d| *d = c)?;
                self.audit(if id.is_some() { "firewall.rule.edit" } else { "firewall.rule.add" }, &detail);
                Ok(format!("{} (not applied yet: y).{}", if id.is_some() { "Saved the rule" } else { "Added the rule" }, if warn.is_empty() { String::new() } else { format!(" Note: {warn}") }))
            }
            FormKind::Basics => {
                c.ping = Ping::of(f.choice_of(0));
                c.trust_containers = f.choice_of(1) == 1;
                c.vpn_local = f.choice_of(2) == 1;
                c.refresh_minutes = f.number_of(3).map(|n| n as u32).filter(|m| (1..=1440).contains(m)).ok_or("Look-up interval: a whole number of minutes from 1 to 1440.")?;
                self.edit(|d| *d = c)?;
                self.audit("firewall.presets", "changed");
                Ok("Changed (not applied yet: y).".into())
            }
            FormKind::OutRule(id) => {
                let line = OutRuleLine { id: id.unwrap_or_else(|| c.outgoing.lists.next_rule_id()), enabled: true, allow: f.choice_of(0) == 0, dest: f.value(1), proto: Proto::of(f.choice_of(2)), ports: f.value(3), iface: f.value(4), note: f.value(5) };
                let detail = format!("{} {} {}", if line.allow { "allow" } else { "block" }, dest_words(&line.dest), line.proto.label());
                let l = &mut c.outgoing.lists;
                match l.rules.iter_mut().find(|r| Some(r.id) == *id) {
                    Some(x) => {
                        let on = x.enabled;
                        *x = OutRuleLine { enabled: on, ..line };
                    }
                    None => l.rules.push(line),
                }
                self.finish_outgoing(c, if id.is_some() { "firewall.outgoing.edit" } else { "firewall.outgoing.add" }, &detail, "Saved the outgoing rule")
            }
            FormKind::Forward(id) => {
                let line = ForwardLine { id: id.unwrap_or_else(|| c.outgoing.lists.next_forward_id()), enabled: true, from_iface: f.value(0), to_iface: f.value(1), dest: f.value(2), proto: Proto::of(f.choice_of(3)), ports: f.value(4), note: f.value(5) };
                let detail = format!("{} to {}", line.from_iface, line.to_iface);
                let l = &mut c.outgoing.lists;
                match l.forwards.iter_mut().find(|r| Some(r.id) == *id) {
                    Some(x) => {
                        let on = x.enabled;
                        *x = ForwardLine { enabled: on, ..line };
                    }
                    None => l.forwards.push(line),
                }
                self.finish_outgoing(c, if id.is_some() { "firewall.outgoing.edit" } else { "firewall.outgoing.add" }, &detail, "Saved the forwarding rule")
            }
            FormKind::PortFwd(id) => {
                let port = f.number_of(2).filter(|n| (1.0..=65535.0).contains(n)).ok_or("Port on this computer: a whole number from 1 to 65535.")? as u16;
                let to_port = f.number_of(4).filter(|n| (1.0..=65535.0).contains(n)).ok_or("Port there: a whole number from 1 to 65535.")? as u16;
                let line = PortForwardLine { id: id.unwrap_or_else(|| c.outgoing.lists.next_port_forward_id()), enabled: true, iface: f.value(0), proto: if f.choice_of(1) == 1 { Proto::Udp } else { Proto::Tcp }, port, to: f.value(3), to_port, note: f.value(5) };
                let detail = format!("{port} to {}:{to_port}", line.to);
                let l = &mut c.outgoing.lists;
                match l.port_forwards.iter_mut().find(|r| Some(r.id) == *id) {
                    Some(x) => {
                        let on = x.enabled;
                        *x = PortForwardLine { enabled: on, ..line };
                    }
                    None => l.port_forwards.push(line),
                }
                self.finish_outgoing(c, if id.is_some() { "firewall.outgoing.edit" } else { "firewall.outgoing.add" }, &detail, "Saved the port forward")
            }
            FormKind::Outgoing => {
                c.outgoing.enabled = f.choice_of(0) == 1;
                c.outgoing.block_by_default = f.choice_of(1) == 1;
                if c.outgoing.enabled && c.outgoing.block_by_default && c.outgoing.rules == 0 {
                    return Err("Blocking by default needs at least one outgoing Allow rule, or nothing could leave.".into());
                }
                let said = if c.outgoing.enabled { "outgoing rules on" } else { "outgoing rules off" };
                self.edit(|d| *d = c)?;
                self.audit("firewall.outgoing", said);
                Ok(format!("{said} (not applied yet: y)."))
            }
        }
    }

    /// A changed outgoing list: counted, checked the way the engine will, kept as the draft and audited.
    fn finish_outgoing(&mut self, mut c: FwConfig, audit: &str, detail: &str, said: &str) -> Result<String, String> {
        c.outgoing.recount();
        self.port.borrow().check_outgoing(&c.outgoing)?;
        self.edit(|d| *d = c)?;
        self.audit(audit, detail);
        Ok(format!("{said} (not applied yet: y)."))
    }

    fn pending_form(&mut self, kind: FormKind) {
        self.next_form = Some(kind);
    }
}

/// The one line about the outgoing part.
pub fn outgoing_line(o: &FwOutgoing) -> String {
    if !o.enabled {
        return "Outgoing rules: off (connections this computer starts are not filtered).".into();
    }
    format!("Outgoing rules: on, unmatched connections are {}; {} outgoing, {} forwarding, {} port forward(s).", if o.block_by_default { "blocked" } else { "let out" }, o.rules, o.forwards, o.port_forwards)
}

fn rule_detail(r: &FwRule, now: i64) -> String {
    let ports = if r.ports.trim().is_empty() { "all ports".to_string() } else { format!("ports {}", r.ports) };
    let mut parts = vec![format!("{} {}", r.proto.label(), ports), if r.iface.is_empty() { "any interface".into() } else { format!("on {}", r.iface) }, if r.enabled { "allowed".into() } else { "off".into() }];
    if r.expires != 0 {
        parts.push(expiry_text(r.expires, now));
    }
    if !r.comment.is_empty() {
        parts.push(r.comment.clone());
    }
    parts.join(" \u{b7} ")
}

#[path = "firewall_view.rs"]
mod view_impl;
