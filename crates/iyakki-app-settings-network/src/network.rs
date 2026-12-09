//! Settings -> Network as a `SettingsPanel` (deep link `tab:network`, administrators, not in cloud mode): the adapters (Ethernet and Wi-Fi) with their state
//! and address, turning one on or off, looking for Wi-Fi networks, joining one (with a password, or a hidden one), forgetting a saved one, and the private
//! MAC address mode with "change the address now".
//!
//! D-NETWORK-01: switching or forgetting the network in use, turning the adapter in use off and changing its address now first say in words which connection
//! they cut, ask, and for 30 seconds after they are applied the page shows a Revert button that puts the previous setting back (see [`crate::guard`]).
//! Looking, scanning, choosing an address mode and joining a network when nothing is in use on the Wi-Fi adapter need only the person's own tap.
//!
//! Keys: Up and Down choose an adapter, Enter or `x` turn it on or off, `w` look for Wi-Fi, `h` a hidden network, `f` forget the chosen saved network, `[` and
//! `]` choose the saved network, `m` the address mode, `a` change the address now, `r` revert, Esc leaves.

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::tokens::Space;

use crate::cards::{self, CardSpec};
use crate::draw::{Ink, Tone};
use iyakki_ui_sdk::cards::Tone as BadgeTone;
use crate::guard::{cut_words, Guard};
use crate::kit::{Frame, Got, A_FORM};
use crate::ports::{Adapter, Ap, EnterpriseJoin, JoinRequest, Kind, MacMode, NetworkPort, Saved, WEP_WARNING};
use crate::{AREA, GROUP};

/// The words the search finds the page by (the old `Tab::keywords`).
pub const KEYWORDS: &str = "wifi wi-fi ethernet internet lan cable ip address connection wireless";

const NONE: &str = "Choose an adapter first.";
const NO_SAVED: &str = "There is no saved Wi-Fi network to forget.";
const HOST: &str = "The MAC address is managed by the host operating system here (this is a window on another computer).";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    /// A control of the adapter card at this index: it acts on THAT adapter.
    Card(usize, Sub),
    /// A control of the saved-network card at this index.
    SavedCard(usize, Sub),
    Row(usize),
    Ap(usize),
    Saved(usize),
    Toggle,
    Scan,
    Hidden,
    Forget,
    Mode,
    Apply,
    Revert,
    /// The person read the WEP warning and said to go on (F-SDK-2472).
    WepYes,
    /// Ask the core again after it did not answer (F-SDK-9976a).
    Retry,
}

/// What a control of a card does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sub {
    Body,
    Menu,
    Switch,
    Look,
    Hidden,
    Mode,
    Apply,
    Forget,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum FormKind {
    /// The password of a network found by the scan.
    Join(String),
    Hidden,
    Mode(String),
    /// The details of a WPA enterprise network found by the scan.
    Enterprise(String),
    /// The key of a WEP network found by the scan.
    Wep(String),
}

/// A join that is not the plain password one (F-SDK-2472).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Other {
    Enterprise(EnterpriseJoin),
    Wep { ssid: String, key: String },
}

impl Other {
    fn ssid(&self) -> &str {
        match self {
            Other::Enterprise(e) => &e.ssid,
            Other::Wep { ssid, .. } => ssid,
        }
    }
}

/// A change waiting for the person's answer to the question (a cut of the connection in use).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Change {
    Join { req: JoinRequest, prev: Option<String>, added: bool, cut: bool },
    JoinOther { what: Other, prev: Option<String>, added: bool, cut: bool },
    Adapter { name: String, on: bool, cut: bool },
    Forget { ssid: String, was_in_use: bool },
    Apply { iface: String, back: MacMode, cut: bool },
}

/// How to put the previous setting back.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Undo {
    /// Go back to the network that was joined; forget the one that was added.
    Network { prev: Option<String>, added: Option<String> },
    AdapterOn(String),
    Restore { ssid: String, use_it: bool },
    Address { iface: String, back: MacMode },
}

pub struct NetworkPanel {
    port: Box<dyn NetworkPort>,
    fr: Frame<Act, FormKind>,
    adapters: Vec<Adapter>,
    saved: Vec<Saved>,
    aps: Option<Vec<Ap>>,
    asked: Option<Change>,
    guard: Guard<Undo>,
    /// The mode each adapter had before the person chose another (what Revert of "change the address now" goes back to).
    before: Vec<(String, MacMode)>,
    ssel: usize,
    /// F-SDK-9976a: the core did not answer the last time the lists were read (the page says so until Retry reads them again).
    unserved: bool,
    now: u64,
    /// The WEP network whose warning is on the screen.
    wep_ssid: Option<String>,
    /// The cards whose details are open and the one whose menu is open (by name).
    expanded: Vec<String>,
    menu: Option<String>,
    /// KI-5974: "Look for Wi-Fi" opens the shell's Wi-Fi picker popup instead of the long inline list (the host sets it; a page with no popup keeps the list).
    popup: bool,
}

impl NetworkPanel {
    pub fn new(port: Box<dyn NetworkPort>) -> NetworkPanel {
        let (adapters, saved) = (port.adapters(), port.saved());
        let unserved = !port.served();
        NetworkPanel { port, fr: Frame::new(), adapters, saved, aps: None, asked: None, guard: Guard::new(), before: Vec::new(), ssel: 0, unserved, now: 0, wep_ssid: None, expanded: Vec::new(), menu: None, popup: false }
    }

    /// "Look for Wi-Fi" (button and `w`) asks the host for the Wi-Fi picker popup: one list for the whole system, nothing inline (KI-5974).
    pub fn with_wifi_popup(mut self) -> NetworkPanel {
        self.popup = true;
        self
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.fr.status()
    }

    pub fn selected(&self) -> usize {
        self.fr.sel
    }

    pub fn form_open(&self) -> bool {
        self.fr.form_open()
    }

    pub fn asking(&self) -> bool {
        self.fr.asking()
    }

    /// The title and the words of the open question.
    pub fn question(&self) -> Option<String> {
        self.fr.ask_text()
    }

    pub fn form(&self) -> Option<&ModalForm> {
        self.fr.form_ref()
    }

    /// Whole seconds left to press Revert, and what was changed (None: nothing to revert).
    pub fn revert_left(&self) -> Option<(u64, String)> {
        self.guard.left(self.now).map(|(s, w)| (s, w.to_string()))
    }

    fn refresh(&mut self) {
        self.adapters = self.port.adapters();
        self.saved = self.port.saved();
        self.unserved = !self.port.served();
        self.fr.clamp_sel(self.adapters.len());
        self.ssel = self.ssel.min(self.saved.len().saturating_sub(1));
    }

    fn admin(&mut self) -> bool {
        if self.port.is_admin() {
            return true;
        }
        self.fr.fail("Only an administrator can change the network.");
        false
    }

    fn adapter(&mut self) -> Option<Adapter> {
        let a = self.adapters.get(self.fr.sel).cloned();
        if a.is_none() {
            self.fr.fail(NONE);
        }
        a
    }

    /// The Wi-Fi adapter a join goes through: the first one (the port keeps the person's choice and uses it; this is what the words are about).
    fn wifi(&self) -> Option<&Adapter> {
        self.adapters.iter().find(|a| a.kind == Kind::Wifi)
    }

    fn mode_before(&self, iface: &str, now: MacMode) -> MacMode {
        self.before.iter().find(|(i, _)| i == iface).map_or(now, |(_, m)| *m)
    }

    /// Ask before a change that cuts the connection in use; `tail` says what the change does to it.
    fn ask_cut(&mut self, c: Change, title: &str, a: &Adapter, tail: &str, confirm: &str) {
        let words = cut_words(&a.what(), a.carries_session, tail);
        self.asked = Some(c);
        self.fr.ask(Act::Revert, title, &words, confirm, true);
    }

    /// A control of a card: the focus moves to that card first, then the old action runs on it.
    fn at(&mut self, saved: bool, i: usize, sub: Sub) {
        let key = if saved {
            let Some(k) = self.saved.get(i) else { return };
            self.ssel = i;
            format!("saved:{}", k.ssid)
        } else {
            let Some(a) = self.adapters.get(i) else { return };
            self.fr.sel = i;
            a.name.clone()
        };
        let was_menu = self.menu.take();
        match sub {
            Sub::Body => match self.expanded.iter().position(|e| *e == key) {
                Some(p) => {
                    self.expanded.remove(p);
                }
                None => self.expanded.push(key),
            },
            Sub::Menu => self.menu = if was_menu.as_deref() == Some(key.as_str()) { None } else { Some(key) },
            Sub::Switch => self.act(Act::Toggle),
            Sub::Look => self.act(Act::Scan),
            Sub::Hidden => self.act(Act::Hidden),
            Sub::Mode => self.act(Act::Mode),
            Sub::Apply => self.act(Act::Apply),
            Sub::Forget => self.act(Act::Forget),
        }
    }

    fn set_expanded(&mut self, open: bool) {
        let Some(k) = self.adapters.get(self.fr.sel).map(|a| a.name.clone()) else { return };
        self.expanded.retain(|e| *e != k);
        if open {
            self.expanded.push(k);
        }
    }

    fn act(&mut self, a: Act) {
        match a {
            Act::Card(i, sub) => return self.at(false, i, sub),
            Act::SavedCard(i, sub) => return self.at(true, i, sub),
            _ => {}
        }
        self.menu = None;
        match a {
            Act::Row(i) => {
                self.fr.sel = i.min(self.adapters.len().saturating_sub(1));
                return;
            }
            Act::Saved(i) => {
                self.ssel = i.min(self.saved.len().saturating_sub(1));
                return;
            }
            Act::Revert => return self.revert(),
            Act::Retry => {
                self.refresh();
                if self.port.served() {
                    self.fr.ok("The core answered: the adapters and the saved networks are read again.");
                } else {
                    self.fr.fail("The core still did not answer. Try Retry again in a moment.");
                }
                return;
            }
            _ => {}
        }
        if !self.admin() {
            return;
        }
        match a {
            Act::Toggle => self.toggle(),
            Act::Scan => self.scan(),
            Act::Hidden => {
                if self.wifi().is_none() {
                    return self.fr.fail(self.no_wifi());
                }
                let f = ModalForm::new(A_FORM, "Join a hidden Wi-Fi network").text("Network name", "", "1 to 32 characters").secret("Password", "8 to 63 characters; leave empty for an open network");
                self.fr.open_form(f, FormKind::Hidden);
            }
            Act::Ap(i) => self.pick_ap(i),
            Act::Forget => self.forget(),
            Act::Mode => self.mode_form(),
            Act::Apply => self.apply_ask(),
            Act::Card(..) | Act::SavedCard(..) | Act::Row(_) | Act::Saved(_) | Act::Revert | Act::WepYes | Act::Retry => {}
        }
    }

    fn no_wifi(&self) -> String {
        self.port.no_driver_note().unwrap_or_else(|| "This computer has no Wi-Fi adapter.".into())
    }

    fn toggle(&mut self) {
        let Some(a) = self.adapter() else { return };
        let on = !a.up;
        if !on && a.in_use {
            let tail = format!("{} is switched off and nothing else takes over by itself.", a.name);
            return self.ask_cut(Change::Adapter { name: a.name.clone(), on, cut: true }, &format!("Turn off {}?", a.name), &a, &tail, "Turn off");
        }
        self.run(Change::Adapter { name: a.name, on, cut: false });
    }

    fn scan(&mut self) {
        if self.wifi().is_none() {
            return self.fr.fail(self.no_wifi());
        }
        if self.popup {
            // the popup scans and joins through the core itself; this page only says "open it"
            self.port.audit("settings.wifi.scan", "");
            self.fr.request(Open::App("wifi".into(), "pick".into()));
            return;
        }
        match self.port.start_scan() {
            Ok(()) => {
                self.port.audit("settings.wifi.scan", "");
                self.fr.ok("Looking for Wi-Fi networks.");
            }
            Err(e) => self.fr.fail(e),
        }
    }

    fn pick_ap(&mut self, i: usize) {
        let Some(ap) = self.aps.as_ref().and_then(|v| v.get(i)).cloned() else { return };
        if ap.connected {
            return self.fr.ok(format!("You are already on {}.", ap.ssid));
        }
        if !ap.joinable {
            return match ap.security.to_ascii_lowercase().as_str() {
                "enterprise" => self.open_enterprise(ap.ssid),
                // the warning comes first; a yes opens the key form
                "wep" => {
                    self.wep_ssid = Some(ap.ssid.clone());
                    self.fr.ask(Act::WepYes, &format!("Join {} anyway?", ap.ssid), WEP_WARNING, "Join anyway", true);
                }
                _ => self.fr.fail(format!("{} uses {}. This page cannot join it yet; ask the assistant to join it.", ap.ssid, ap.security)),
            };
        }
        if ap.secured && !ap.saved {
            let f = ModalForm::new(A_FORM, &format!("Join {}", ap.ssid)).secret("Password", "8 to 63 characters");
            return self.fr.open_form(f, FormKind::Join(ap.ssid));
        }
        self.request_join(JoinRequest { ssid: ap.ssid, passphrase: String::new(), hidden: false });
    }

    fn open_enterprise(&mut self, ssid: String) {
        let f = ModalForm::new(A_FORM, &format!("Join {ssid} (enterprise)"))
            .choice("Method", &["PEAP", "TTLS", "TLS"], 0, "the method your network's administrator gave you")
            .text("User name", "", "your user name on that network")
            .secret("Password", "not used with TLS")
            .path("Certificate authority file", "", "full path: it checks that the network is the real one")
            .text("Outer name (optional)", "", "only if your network asks for one; it is sent in the clear")
            .text("Server name (optional)", "", "for example radius.example.edu")
            .path("Client certificate (TLS only)", "", "full path")
            .path("Private key (TLS only)", "", "full path");
        self.fr.open_form(f, FormKind::Enterprise(ssid));
    }

    /// The warning was answered with a yes: ask for the key.
    fn open_wep_key(&mut self) {
        let Some(ssid) = self.wep_ssid.take() else { return };
        let f = ModalForm::new(A_FORM, &format!("Join {ssid} (WEP)")).secret("Key", "5 or 13 characters, or 10 or 26 hexadecimal digits");
        self.fr.open_form(f, FormKind::Wep(ssid));
    }

    /// Join an enterprise or WEP network: the same question as any join when it replaces the connection in use.
    fn request_join_other(&mut self, what: Other) {
        let Some(w) = self.wifi().cloned() else { return self.fr.fail(self.no_wifi()) };
        let ssid = what.ssid().to_string();
        let known = self.saved.iter().any(|k| k.ssid == ssid);
        let prev = w.ssid.clone().filter(|s| *s != ssid);
        let cuts = w.in_use && w.ssid.as_deref().is_some_and(|s| s != ssid);
        let c = Change::JoinOther { what, prev, added: !known, cut: cuts };
        if cuts {
            let tail = format!("{} leaves {} and joins {ssid}.", w.name, w.ssid.clone().unwrap_or_default());
            return self.ask_cut(c, &format!("Switch to {ssid}?"), &w, &tail, "Switch");
        }
        self.run(c);
    }

    /// Join (or switch to) a network: a question first when it replaces the connection in use on the Wi-Fi adapter.
    fn request_join(&mut self, req: JoinRequest) {
        let Some(w) = self.wifi().cloned() else { return self.fr.fail(self.no_wifi()) };
        let known = self.saved.iter().any(|k| k.ssid == req.ssid);
        let prev = w.ssid.clone().filter(|s| *s != req.ssid);
        let cuts = w.in_use && w.ssid.as_deref().is_some_and(|s| s != req.ssid);
        let c = Change::Join { req: req.clone(), prev, added: !known, cut: cuts };
        if cuts {
            let tail = format!("{} leaves {} and joins {}.", w.name, w.ssid.clone().unwrap_or_default(), req.ssid);
            return self.ask_cut(c, &format!("Switch to {}?", req.ssid), &w, &tail, "Switch");
        }
        self.run(c);
    }

    fn forget(&mut self) {
        let Some(k) = self.saved.get(self.ssel).cloned() else { return self.fr.fail(NO_SAVED) };
        let used = self.adapters.iter().find(|a| a.kind == Kind::Wifi && a.in_use && a.ssid.as_deref() == Some(k.ssid.as_str())).cloned();
        match used {
            Some(a) => {
                let tail = format!("{} is forgotten and {} leaves it.", k.ssid, a.name);
                self.ask_cut(Change::Forget { ssid: k.ssid.clone(), was_in_use: true }, &format!("Forget {}?", k.ssid), &a, &tail, "Forget");
            }
            None => self.run(Change::Forget { ssid: k.ssid, was_in_use: false }),
        }
    }

    fn mode_form(&mut self) {
        if self.port.host_managed() {
            return self.fr.fail(HOST);
        }
        let Some(a) = self.adapter() else { return };
        let Some(m) = self.port.mac_rows().into_iter().find(|m| m.iface == a.name) else { return self.fr.fail(format!("{} has no address setting here.", a.name)) };
        let labels: Vec<&str> = MacMode::ALL.iter().map(|m| m.label()).collect();
        let f = ModalForm::new(A_FORM, &format!("Private MAC address for {} {}", a.kind.word(), a.name)).choice("Address", &labels, m.mode.index(), "it applies the next time the link comes up");
        self.fr.open_form(f, FormKind::Mode(a.name));
    }

    fn apply_ask(&mut self) {
        if self.port.host_managed() {
            return self.fr.fail(HOST);
        }
        let Some(a) = self.adapter() else { return };
        let Some(m) = self.port.mac_rows().into_iter().find(|m| m.iface == a.name) else { return self.fr.fail(format!("{} has no address setting here.", a.name)) };
        let back = self.mode_before(&a.name, m.mode);
        let c = Change::Apply { iface: a.name.clone(), back, cut: a.in_use };
        if a.in_use {
            let tail = format!("The link goes down for a few seconds and comes back with the address that \u{201c}{}\u{201d} calls for.", m.mode.label());
            return self.ask_cut(c, &format!("Change the address of {} now?", a.name), &a, &tail, "Change address");
        }
        self.fr.ask(Act::Revert, &format!("Change the address of {} now?", a.name), &format!("{} is not the connection you are using. The link goes down for a few seconds and comes back with the address its setting calls for.", a.what()), "Change address", false);
        self.asked = Some(c);
    }

    /// Start a change (the person has answered, or it needs no question).
    fn run(&mut self, c: Change) {
        if !self.admin() {
            return;
        }
        match c {
            Change::Join { req, prev, added, cut } => {
                let name = req.ssid.clone();
                let undo = Undo::Network { prev, added: added.then(|| name.clone()) };
                match self.port.join(&req) {
                    Ok(()) => {
                        self.port.audit("settings.wifi.join", &name);
                        if cut {
                            self.guard.begin(format!("switched to {name}"), undo);
                        }
                        self.fr.ok(format!("Joining {name}."));
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Change::JoinOther { what, prev, added, cut } => {
                let name = what.ssid().to_string();
                let undo = Undo::Network { prev, added: added.then(|| name.clone()) };
                let r = match &what {
                    Other::Enterprise(e) => self.port.join_enterprise(e),
                    Other::Wep { ssid, key } => self.port.join_wep(ssid, key, false),
                };
                match r {
                    Ok(()) => {
                        // the name only: never a user name, a password or a key
                        self.port.audit("settings.wifi.join", &name);
                        if cut {
                            self.guard.begin(format!("switched to {name}"), undo);
                        }
                        self.fr.ok(format!("Joining {name}."));
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Change::Adapter { name, on, cut } => match self.port.set_adapter(&name, on) {
                Ok(()) => {
                    self.port.audit("settings.network", &format!("{name} {}", if on { "on" } else { "off" }));
                    if cut && !on {
                        self.guard.begin(format!("turned {name} off"), Undo::AdapterOn(name.clone()));
                    } else if on {
                        self.guard.clear();
                    }
                    self.fr.ok(format!("Turning {name} {}.", if on { "on" } else { "off" }));
                }
                Err(e) => self.fr.fail(e),
            },
            Change::Forget { ssid, was_in_use } => match self.port.forget(&ssid) {
                Ok(m) => {
                    self.port.audit("settings.wifi.forget", &ssid);
                    if was_in_use {
                        self.guard.begin(format!("forgot {ssid}"), Undo::Restore { ssid, use_it: true });
                        // forgetting is quick: the window opens now
                        self.guard.finished(true, self.now);
                    }
                    self.fr.ok(m);
                }
                Err(e) => self.fr.fail(e),
            },
            Change::Apply { iface, back, cut } => match self.port.apply_mac(&iface) {
                Ok(()) => {
                    self.port.audit("settings.network.mac.apply", &iface);
                    if cut {
                        self.guard.begin(format!("changed the address of {iface}"), Undo::Address { iface: iface.clone(), back });
                    }
                    self.fr.ok(format!("Changing the address of {iface}."));
                }
                Err(e) => self.fr.fail(e),
            },
        }
        self.refresh();
    }

    fn confirmed(&mut self) {
        let Some(c) = self.asked.take() else { return };
        self.run(c);
    }

    fn revert(&mut self) {
        let Some((what, undo)) = self.guard.take(self.now) else { return self.fr.fail("There is nothing to revert any more.") };
        if !self.admin() {
            return;
        }
        let r: Result<String, String> = match undo {
            Undo::Network { prev, added } => {
                let mut said = String::new();
                if let Some(a) = added {
                    if let Err(e) = self.port.forget(&a) {
                        return self.fr.fail(e);
                    }
                    said = format!("{a} is forgotten again. ");
                }
                match prev {
                    Some(p) => self.port.use_saved(&p).map(|()| format!("{said}Going back to {p}.")),
                    None => Ok(format!("{said}Nothing to go back to: no network was joined before.")),
                }
            }
            Undo::AdapterOn(n) => self.port.set_adapter(&n, true).map(|()| format!("Turning {n} on again.")),
            Undo::Restore { ssid, use_it } => self.port.restore_forgotten(&ssid).and_then(|m| if use_it { self.port.use_saved(&ssid).map(|()| format!("{m} Joining it again.")) } else { Ok(m) }),
            Undo::Address { iface, back } => self.port.set_mac_mode(&iface, back).and_then(|_| self.port.apply_mac(&iface)).map(|()| format!("Putting the address of {iface} back.")),
        };
        match r {
            Ok(m) => {
                self.port.audit("settings.network.revert", &what);
                self.fr.ok(m);
            }
            Err(e) => self.fr.fail(format!("It could not be put back: {e}")),
        }
        self.refresh();
    }

    fn submit(&mut self, kind: FormKind, mut form: ModalForm) {
        if !self.port.is_admin() {
            form.clear_secrets();
            return self.fr.fail("Only an administrator can change the network.");
        }
        match &kind {
            FormKind::Join(ssid) => {
                let pass = form.raw(0);
                form.clear_secrets();
                if !(8..=63).contains(&pass.chars().count()) {
                    return self.fr.refuse(kind, form, "A Wi-Fi password has 8 to 63 characters.");
                }
                self.request_join(JoinRequest { ssid: ssid.clone(), passphrase: pass, hidden: false });
            }
            FormKind::Enterprise(ssid) => {
                let method = ["PEAP", "TTLS", "TLS"].get(form.choice_of(0)).copied().unwrap_or("PEAP").to_string();
                let e = EnterpriseJoin {
                    ssid: ssid.clone(),
                    hidden: false,
                    method: method.clone(),
                    identity: form.value(1).trim().to_string(),
                    password: form.raw(2),
                    ca_cert: form.value(3).trim().to_string(),
                    outer_name: form.value(4).trim().to_string(),
                    server_name: form.value(5).trim().to_string(),
                    client_cert: form.value(6).trim().to_string(),
                    private_key: form.value(7).trim().to_string(),
                };
                form.clear_secrets();
                if e.identity.is_empty() {
                    return self.fr.refuse(kind, form, "A user name is needed.");
                }
                if e.ca_cert.is_empty() {
                    return self.fr.refuse(kind, form, "A certificate authority file is needed: without it anyone can pose as the network.");
                }
                if method == "TLS" && (e.client_cert.is_empty() || e.private_key.is_empty()) {
                    return self.fr.refuse(kind, form, "TLS needs your certificate and its private key.");
                }
                if method != "TLS" && e.password.is_empty() {
                    return self.fr.refuse(kind, form, "A password is needed for PEAP and TTLS.");
                }
                self.request_join_other(Other::Enterprise(e));
            }
            FormKind::Wep(ssid) => {
                let key = form.raw(0);
                form.clear_secrets();
                let hex = matches!(key.len(), 10 | 26) && key.chars().all(|c| c.is_ascii_hexdigit());
                if !(hex || (matches!(key.len(), 5 | 13) && key.is_ascii())) {
                    return self.fr.refuse(kind, form, "A WEP key is 5 or 13 characters, or 10 or 26 hexadecimal digits.");
                }
                self.request_join_other(Other::Wep { ssid: ssid.clone(), key });
            }
            FormKind::Hidden => {
                let ssid = form.value(0).trim().to_string();
                let pass = form.raw(1);
                form.clear_secrets();
                if ssid.is_empty() || ssid.len() > 32 {
                    return self.fr.refuse(kind, form, "A network name has 1 to 32 characters.");
                }
                if !pass.is_empty() && !(8..=63).contains(&pass.chars().count()) {
                    return self.fr.refuse(kind, form, "A Wi-Fi password has 8 to 63 characters.");
                }
                self.request_join(JoinRequest { ssid, passphrase: pass, hidden: true });
            }
            FormKind::Mode(iface) => {
                let mode = MacMode::ALL.get(form.choice_of(0)).copied().unwrap_or(MacMode::Off);
                let was = self.port.mac_rows().into_iter().find(|m| m.iface == *iface).map(|m| m.mode);
                match self.port.set_mac_mode(iface, mode) {
                    Ok(m) => {
                        if let Some(w) = was {
                            if !self.before.iter().any(|(i, _)| i == iface) {
                                self.before.push((iface.clone(), w));
                            }
                        }
                        self.port.audit("settings.network.mac.mode", &format!("{iface} {}", mode.index()));
                        self.fr.ok(m);
                    }
                    Err(e) => self.fr.refuse(kind, form, &e),
                }
            }
        }
        self.refresh();
    }

    /// The heartbeat: the end of a scan or of a slow change, and the Revert clock.
    fn tick(&mut self, now: u64) {
        self.now = now;
        if let Some(r) = self.port.take_scan() {
            match r {
                Ok(v) => {
                    self.fr.ok(format!("{} Wi-Fi network{} in range.", v.len(), if v.len() == 1 { "" } else { "s" }));
                    self.aps = Some(v);
                }
                Err(e) => self.fr.fail(e),
            }
        }
        while let Some(r) = self.port.take_done() {
            match r {
                Ok(m) => {
                    self.guard.finished(true, now);
                    self.fr.ok(m);
                }
                Err(e) => {
                    self.guard.finished(false, now);
                    self.fr.fail(e);
                }
            }
        }
        if self.guard.expire(now) {
            self.fr.ok("The 30 seconds to revert are over; the change stays.");
        }
        self.refresh();
    }

    fn adapter_line(a: &Adapter, m: Option<&crate::ports::MacRow>) -> String {
        let state = if !a.up {
            "off".to_string()
        } else if a.kind == Kind::Wifi {
            match &a.ssid {
                Some(s) => format!("on, joined {s}"),
                None => "on, not joined".into(),
            }
        } else if a.carrier {
            "on, cable connected".into()
        } else {
            "on, no cable".into()
        };
        let speed = a.speed.map(|s| format!(", {s} Mb/s")).unwrap_or_default();
        let ip = a.ipv4.as_ref().map(|i| format!(" {i}")).unwrap_or_default();
        let used = if a.in_use { " (the connection in use)" } else { "" };
        let mac = m.map(|m| format!(" Address {}{}", m.current, if m.private { " (private)" } else { "" })).unwrap_or_default();
        format!("{} {} [{state}{speed}]{ip}{used}.{mac}", a.kind.word(), a.name)
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        let sel = self.fr.sel.min(self.adapters.len().saturating_sub(1));
        let mut y = ink.status(c, 0.0, 0.0, w, &self.fr.status_clone());
        if let Some(b) = self.port.busy() {
            y = ink.para(c, 0.0, y, w, &b, TypeRole::Body, Tone::Warn, TextStyle::Bold);
        } else if self.guard.applying() {
            y = ink.para(c, 0.0, y, w, "Applying the change\u{2026}", TypeRole::Body, Tone::Warn, TextStyle::Bold);
        }
        if let Some((secs, what)) = self.revert_left() {
            let text = format!("You {what}. You can put it back for {secs} more seconds.");
            y = ink.para(c, 0.0, y, w, &text, TypeRole::Body, Tone::Warn, TextStyle::Bold);
            let id = self.fr.reg(Act::Revert);
            y = ink.buttons(c, 0.0, y, w, &[("Revert".to_string(), id, true)]);
        }
        let in_use: Vec<String> = self.adapters.iter().filter(|a| a.in_use).map(|a| a.what()).collect();
        let now_line = if in_use.is_empty() { "No connection is in use right now.".to_string() } else { format!("The connection in use: {}.", in_use.join(", ")) };
        y = ink.para(c, 0.0, y, w, &now_line, TypeRole::Body, Tone::Text, TextStyle::Regular);
        if let Some(n) = self.port.no_driver_note() {
            y = ink.para(c, 0.0, y, w, &n, TypeRole::Small, Tone::Warn, TextStyle::Regular);
        }
        if self.port.host_managed() {
            y = ink.para(c, 0.0, y, w, HOST, TypeRole::Small, Tone::Muted, TextStyle::Regular);
        }
        y += ink.m.gap(Space::Sm);
        if self.unserved {
            // F-SDK-9976a: a core that did not answer is not a computer with no adapter and no saved network
            let retry = self.fr.reg(Act::Retry);
            let spec = CardSpec {
                name: "The core did not answer".into(),
                badges: Vec::new(),
                state: "This page cannot read the network adapters and the saved networks now. Choose Retry to ask again.".into(),
                tone: Tone::Bad,
                switch: None,
                body: 0,
                buttons: vec![("Retry".to_string(), retry, true)],
                menu: 0,
                menu_items: Vec::new(),
                menu_open: false,
                expanded: false,
                focused: false,
                details: Vec::new(),
                progress: None,
            };
            y = cards::draw(ink, c, 0.0, y, w, &spec);
        } else if self.adapters.is_empty() {
            y = ink.para(c, 0.0, y, w, "This computer has no network adapter.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        let macs = self.port.mac_rows();
        let rows = self.adapters.clone();
        for (i, a) in rows.iter().enumerate() {
            let m = macs.iter().find(|m| m.iface == a.name);
            let spec = self.adapter_spec(i, a, m, i == sel);
            y = cards::draw(ink, c, 0.0, y, w, &spec);
        }
        if let Some(aps) = self.aps.clone() {
            y += ink.m.gap(Space::Sm);
            y = ink.section(c, 0.0, y, w, "Wi-Fi networks in range");
            if aps.is_empty() {
                y = ink.para(c, 0.0, y, w, "No Wi-Fi network was found.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
            }
            for (i, ap) in aps.iter().enumerate() {
                let bars: String = "\u{2582}\u{2584}\u{2586}\u{2588}".chars().take(usize::from(ap.bars)).collect();
                let id = self.fr.reg(Act::Ap(i));
                let state = if ap.connected { "\u{25cf} Connected".to_string() } else if ap.saved { "Saved".to_string() } else { format!("{bars} {}", ap.band) };
                let spec = CardSpec {
                    name: ap.ssid.clone(),
                    badges: vec![(ap.security.clone(), BadgeTone::Neutral), (ap.band.clone(), BadgeTone::Neutral)],
                    state,
                    tone: if ap.connected { Tone::Good } else { Tone::Text },
                    switch: None,
                    body: 0,
                    buttons: if ap.connected { Vec::new() } else { vec![("Join".to_string(), id, true)] },
                    menu: 0,
                    menu_items: Vec::new(),
                    menu_open: false,
                    expanded: false,
                    focused: false,
                    details: Vec::new(),
                    progress: None,
                };
                y = cards::draw(ink, c, 0.0, y, w, &spec);
            }
        }
        if !self.saved.is_empty() {
            y += ink.m.gap(Space::Sm);
            y = ink.section(c, 0.0, y, w, "Saved Wi-Fi networks");
            let ssel = self.ssel.min(self.saved.len() - 1);
            for (i, k) in self.saved.clone().iter().enumerate() {
                let used = self.adapters.iter().any(|a| a.in_use && a.ssid.as_deref() == Some(k.ssid.as_str()));
                let key = format!("saved:{}", k.ssid);
                let (body, menu, forget) = (self.fr.reg(Act::SavedCard(i, Sub::Body)), self.fr.reg(Act::SavedCard(i, Sub::Menu)), self.fr.reg(Act::SavedCard(i, Sub::Forget)));
                let mut badges = Vec::new();
                if k.hidden {
                    badges.push(("hidden".to_string(), BadgeTone::Neutral));
                }
                let spec = CardSpec {
                    name: format!("Saved: {}", k.ssid),
                    badges,
                    state: if used { "\u{25cf} In use".to_string() } else { "Saved. Joins by itself when in range.".to_string() },
                    tone: if used { Tone::Good } else { Tone::Muted },
                    switch: None,
                    body,
                    buttons: Vec::new(),
                    menu,
                    menu_items: vec![("Forget".to_string(), forget, true)],
                    menu_open: self.menu.as_deref() == Some(key.as_str()),
                    expanded: self.expanded.contains(&key),
                    focused: i == ssel,
                    details: vec![(format!("The password of {} is kept in your vault.", k.ssid), Tone::Muted)],
                    progress: None,
                };
                y = cards::draw(ink, c, 0.0, y, w, &spec);
            }
        }
        y
    }

    /// One card for one adapter: the state in words, the switch, Look for Wi-Fi for a Wi-Fi adapter and the rest in the menu.
    fn adapter_spec(&mut self, i: usize, a: &Adapter, m: Option<&crate::ports::MacRow>, focused: bool) -> CardSpec {
        let state = if !a.up {
            "\u{25cb} Off".to_string()
        } else if a.kind == Kind::Wifi {
            match &a.ssid {
                Some(s) => format!("\u{25cf} Joined {s}"),
                None => "\u{25d0} On, not joined".into(),
            }
        } else if a.carrier {
            "\u{25cf} Cable connected".into()
        } else {
            "\u{25cb} On, no cable".into()
        };
        let speed = a.speed.map(|s| format!(" \u{b7} {s} Mb/s")).unwrap_or_default();
        let ip = a.ipv4.as_ref().map(|i| format!(" \u{b7} {i}")).unwrap_or_default();
        let name = format!("{} {}", a.kind.word(), a.name);
        let reg = |s: &mut Self, sub: Sub| s.fr.reg(Act::Card(i, sub));
        let (body, switch, menu) = (reg(self, Sub::Body), reg(self, Sub::Switch), reg(self, Sub::Menu));
        let mut buttons = Vec::new();
        let mut items = Vec::new();
        if a.kind == Kind::Wifi {
            buttons.push(("Look for Wi-Fi".to_string(), reg(self, Sub::Look), true));
            items.push(("Hidden network".to_string(), reg(self, Sub::Hidden), false));
        }
        items.push(("Address mode".to_string(), reg(self, Sub::Mode), false));
        items.push(("Change address now".to_string(), reg(self, Sub::Apply), false));
        let mut details = vec![(format!("Hardware address {}.", a.mac), Tone::Muted)];
        if let Some(m) = m {
            let hw = m.permanent.clone().map(|p| format!(" The hardware address is {p}.")).unwrap_or_default();
            details.push((format!("Address {}{}. Private address: {}.{hw}", m.current, if m.private { " (private)" } else { "" }, m.mode.label()), Tone::Muted));
        }
        if a.carries_session {
            details.push(("This adapter carries a remote session: switching it off drops that session too.".to_string(), Tone::Warn));
        }
        CardSpec {
            name: name.clone(),
            badges: if a.in_use { vec![("in use".to_string(), BadgeTone::Accent)] } else { Vec::new() },
            state: format!("{state}{speed}{ip}"),
            tone: if a.in_use { Tone::Good } else if a.up { Tone::Text } else { Tone::Muted },
            switch: Some((a.up, switch)),
            body,
            buttons,
            menu,
            menu_items: items,
            menu_open: self.menu.as_deref() == Some(a.name.as_str()),
            expanded: self.expanded.contains(&a.name),
            focused,
            details,
            progress: None,
        }
    }
}

impl SettingsPanel for NetworkPanel {
    fn id(&self) -> &'static str {
        "network"
    }
    fn title(&self) -> String {
        "Network".into()
    }
    fn area(&self) -> &'static str {
        AREA
    }
    fn group(&self) -> &'static str {
        GROUP
    }
    fn keywords(&self) -> &'static str {
        KEYWORDS
    }
    fn gate(&self) -> Gate {
        Gate { admin_only: true, hidden_in_cloud: true }
    }
    fn port(&self) -> &'static str {
        "NetworkPort"
    }
    fn summary(&self) -> Option<String> {
        let a = self.port.adapters();
        let used = a.iter().find(|x| x.in_use).map(|x| x.what());
        let n = self.port.saved().len();
        Some(format!("{}; {n} saved Wi-Fi network{}", used.unwrap_or_else(|| "no connection".into()), if n == 1 { "" } else { "s" }))
    }
    fn take_open(&mut self) -> Option<Open> {
        self.fr.take_open()
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        let none = r#"{"type":"object","properties":{}}"#;
        vec![
            ToolSpec::new("wifi_status", "The Wi-Fi adapter, the network it is joined to and the saved networks (never a password). Changes nothing.", none, false),
            ToolSpec::new("wifi_scan", "Scan for Wi-Fi networks in range: name, security, band, signal bars, which is connected and which are saved. Changes nothing.", none, false),
            ToolSpec::new("wifi_join", "Join a Wi-Fi network and remember it. The card names the connection it would cut when one is in use; the page offers Revert for 30 seconds.", r#"{"type":"object","properties":{"ssid":{"type":"string"},"secret_entry":{"type":"string"}},"required":["ssid"]}"#, true),
            ToolSpec::new("wifi_forget", "Forget a saved Wi-Fi network. The card names the connection it would cut when it is the one in use; the page offers Revert for 30 seconds.", r#"{"type":"object","properties":{"ssid":{"type":"string"}},"required":["ssid"]}"#, true),
            ToolSpec::new("wifi_adapter_set", "Choose which Wi-Fi adapter scans and joins when there are two or more.", r#"{"type":"object","properties":{"adapter":{"type":"string"}},"required":["adapter"]}"#, true),
        ]
    }

    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the reading: the adapters with what is in use, and the saved Wi-Fi networks (names only, never a password). Looking for networks, joining,
    /// forgetting and choosing an adapter go through the revert guard of this page (a change that would cut the connection in use asks first and can be put
    /// back for 30 seconds), so the core's own tools of the same names do those, said in words.
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Result<String, String> {
        match tool {
            "wifi_status" => {
                if !self.port.served() {
                    return Err("The core did not answer: the network adapters and the saved networks cannot be read now. Try again in a moment.".into());
                }
                let adapters = self.port.adapters();
                let in_use: Vec<String> = adapters.iter().filter(|a| a.in_use).map(|a| a.what()).collect();
                let mut out = vec![if in_use.is_empty() { "No connection is in use right now.".to_string() } else { format!("The connection in use: {}.", in_use.join(", ")) }];
                let macs = self.port.mac_rows();
                out.extend(adapters.iter().map(|a| Self::adapter_line(a, macs.iter().find(|m| m.iface == a.name))));
                let saved = self.port.saved();
                out.push(if saved.is_empty() { "No Wi-Fi network is saved.".to_string() } else { format!("Saved Wi-Fi networks: {}.", saved.iter().map(|k| if k.hidden { format!("{} (hidden)", k.ssid) } else { k.ssid.clone() }).collect::<Vec<_>>().join(", ")) });
                Ok(out.join("\n"))
            }
            "wifi_scan" | "wifi_join" | "wifi_forget" | "wifi_adapter_set" => Err("This goes through the revert guard of the Network page (a change that would cut the connection in use asks first), so the core's own tool of the same name does it.".into()),
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.now = cx.now_ms;
        match self.fr.route(ev) {
            Got::Leave if self.menu.take().is_some() => {}
            Got::Leave => {
                self.guard.clear();
                return Flow::Back;
            }
            Got::Act(a) => self.act(a),
            Got::Confirmed(Act::WepYes) => self.open_wep_key(),
            Got::Confirmed(_) => self.confirmed(),
            Got::Submitted(k, f) => self.submit(k, f),
            Got::Browse => self.fr.fail("There is no file picker on this page."),
            Got::Tick => self.tick(cx.now_ms),
            Got::Key(k) => {
                let len = self.adapters.len();
                match k {
                    UiKey::Up => self.fr.move_sel(-1, len),
                    UiKey::Down => self.fr.move_sel(1, len),
                    UiKey::Right => self.set_expanded(true),
                    UiKey::Left => self.set_expanded(false),
                    UiKey::Enter => self.act(Act::Toggle),
                    UiKey::Char(c) => match c {
                        'x' => self.act(Act::Toggle),
                        'w' => self.act(Act::Scan),
                        'h' => self.act(Act::Hidden),
                        'f' => self.act(Act::Forget),
                        'm' => self.act(Act::Mode),
                        'a' => self.act(Act::Apply),
                        'r' => self.act(Act::Revert),
                        '[' => self.ssel = self.ssel.saturating_sub(1),
                        ']' => self.ssel = (self.ssel + 1).min(self.saved.len().saturating_sub(1)),
                        _ => {}
                    },
                    other => self.fr.scroll_key(other),
                }
            }
            Got::Nothing => {}
        }
        Flow::Stay
    }

    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = canvas.size();
        let th = *cx.colors();
        let m = cx.metrics();
        let ink = Ink { th: &th, m: &m };
        let g = m.gutter();
        self.now = cx.now_ms;
        self.refresh();
        let area = Rect::new(g, 0.0, (w - 2.0 * g).max(0.0), h);
        let mut sc = self.fr.begin();
        sc.draw(canvas, &th, &m, area, &mut |c, v| self.body(c, ink, v.w));
        self.fr.end(sc);
        self.fr.overlays(canvas, &th, &m);
    }
}
