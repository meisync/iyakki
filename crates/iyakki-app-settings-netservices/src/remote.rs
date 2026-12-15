//! Settings -> Remote access as a set of `SettingsPanel`s over ONE port ([`RemotePort`]): the page of the old screen held four sections (the web service
//! "Serve this desktop to browsers", the SFTP file server, Machines for flows and Connect a client) and they shared one panel struct, so they stay one set:
//! [`set`] returns five panels, `remote` (deep link `tab:remote`, alias `webaccess`) that shows all four sections as the old page did, and `connect`,
//! `machines` and `sftp` that show one section each (the deep links of the sections), all for administrators; and `clientmode` (F-SDK-1750), the remote
//! client mode picker alone, for EVERYONE: a person who is not an administrator chooses their own mode there (the machine's default stays an
//! administrator's, and the core keeps each choice to the account it bound to the connection).
//!
//! Every change is audited with the action names of the old page (`settings.web_access`, `settings.web_access.port`, `sftp.*`, `flow.remote_machine`,
//! `settings.client_endpoint`, `settings.client_link`, `settings.client_revoke`, `settings.client_permission`, `settings.client_role`); no audit line holds a
//! key, a password, a link or a token. Starting the SFTP server and allowing account passwords show a card that says what becomes reachable.
//!
//! Keys: `e` or Enter serve or stop, `p` the port; SFTP `F` start or stop, `U` accounts, `W` password login, `K` add a key, `R` remove a key, `T` time limit,
//! `C` copy the host key fingerprint; machines `M` add, `X` forget; Connect a client `k` on or off, `l` one-time link, a tap on a device chooses it, `x`
//! revokes the chosen device, `d` shows or hides its permissions, `1` to `5` switch one, `r` the next role; Up and Down scroll, Esc leaves.

use std::rc::Rc;

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::dialogparts::{Footer, FooterButton, FooterRole};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::ModalForm;
use std::cell::Cell;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::toolargs::Args;

use crate::draw::{Ink, Tone};
use iyakki_settings_panel::cards::{Ink as SInk, Tone as STone};
use iyakki_settings_panel::rows::{self, Control, Group, Row as SRow};
use crate::kit::{Frame, Got, A_FORM};
use crate::ports::{Link, RemotePort, StopWeb};
use crate::{AREA, GROUP};

/// The words the search finds each page by (the old `Tab::keywords` of Remote access; the other sections had none of their own).
pub const KEYWORDS: &str = "remote access client connect connection web service serve browser https port fingerprint certificate address tablet phone another computer pixel stream share desktop sign in vnc rdp remote client mode frame screen picture my browser fallback experimental";
pub const KEYWORDS_CONNECT: &str = "connect a client experimental one-time link qr enrol device revoke permissions role viewer listener presenter phone window program remote access";
pub const KEYWORDS_MACHINES: &str = "machines for flows run on another iyakki remote machine vault entry token private ca flow step";
pub const KEYWORDS_MODE: &str = "remote client mode my browser frame screen picture pixel stream experimental my sign-ins fallback own choice machine default";
pub const KEYWORDS_SFTP: &str = "sftp file server ssh files accounts public key host key fingerprint password login time limit remote access";

const MAX_PERMS: usize = 12;
/// The action base of the dialog that shows the one-time link's code.
const A_LINK: u32 = 2200;
/// The widest the code is drawn (a side, in pixels): large enough to scan from a phone held at arm's length.
const QR_MAX_SIDE: f32 = 440.0;
/// The words of the three modes and of "follow the machine default", in the order of the buttons.
pub const MODE_WORDS: [&str; 4] = ["frame", "pixel", "browser", "default"];
/// The quiet zone of a QR code, in modules.
const QUIET: f32 = 4.0;
/// How far a dark run of the QR code reaches past its own modules, as a share of a module, so no light line shows between rows or runs.
const SEAM_LAP: f32 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Web,
    Sftp,
    Machines,
    Connect,
    /// The remote client mode picker (EXPERIMENTAL).
    Modes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    WebToggle,
    /// The person said yes to the lock-out question of Stop on a computer with no screen.
    WebStopYes,
    WebPort,
    SftpToggle,
    SftpAccounts,
    SftpPassword,
    SftpAddKey,
    SftpRemoveKey,
    SftpExpiry,
    SftpCopy,
    MachAdd,
    MachForget,
    ConnToggle,
    ConnLink,
    ConnOffer,
    ConnRevoke,
    ConnPerms,
    ConnPerm(usize),
    ConnRole,
    Device(usize),
    /// The small x of a device's tile: asks first.
    DeviceRemove(usize),
    /// D-CONN-1: the button "Sign out this device" of a tile: asks first.
    DeviceSignOut(usize),
    /// The question about signing a device out was answered yes.
    ConnSignOutYes,
    /// F-CLIENT-14: how long a kept sign-in lasts, by the index of `KEEP_DAYS`.
    KeepDays(usize),
    /// The question about removing a device was answered yes.
    ConnRevokeYes,
    /// The switch of the discovery answer (Find computers).
    ConnDiscovery,
    /// The machine's default mode, by the index of `MODE_WORDS` (administrators).
    ModeMachine(usize),
    /// The person's own mode, by the index of `MODE_WORDS` (the last is `default`).
    ModePerson(usize),
    /// A confirmed question: start the SFTP server.
    SftpStartYes,
    /// A confirmed question: allow account passwords.
    SftpPasswordYes,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum FormKind {
    WebPort,
    SftpAccounts,
    SftpAddKey,
    SftpRemoveKey,
    MachAdd,
    MachForget,
}

pub struct RemotePanel {
    port: Rc<dyn RemotePort>,
    sections: &'static [Section],
    id: &'static str,
    title: &'static str,
    keywords: &'static str,
    fr: Frame<Act, FormKind>,
    shown: Option<Link>,
    perms_of: Option<String>,
    dev: usize,
    /// The dialog with the code of the one-time link, the minutes it was made for, when it opened and who was enrolled then.
    link_dialog: Option<Dialog>,
    /// F-SDK-811b: the dialog after its answer, drawn until its exit is over; `now_ms` is the host clock of the last event or frame.
    link_fading: Option<Dialog>,
    now_ms: u64,
    link_min: Rc<Cell<u32>>,
    link_initial: u32,
    link_opened: Option<u64>,
    enrolled_then: Vec<String>,
    /// The device the open question is about (its id and name).
    removing: Option<(Vec<String>, String)>,
    /// The device the open sign-out question is about (its id and name).
    signing_out: Option<(Vec<String>, String)>,
}

/// The four panels of the set, over one port.
pub fn set(port: Rc<dyn RemotePort>) -> Vec<Box<dyn SettingsPanel>> {
    vec![
        Box::new(RemotePanel::new(port.clone(), "remote", "Remote access", KEYWORDS, &[Section::Web, Section::Sftp, Section::Machines, Section::Connect, Section::Modes])),
        Box::new(RemotePanel::new(port.clone(), "connect", "Connect a client", KEYWORDS_CONNECT, &[Section::Connect])),
        Box::new(RemotePanel::new(port.clone(), "machines", "Machines for flows", KEYWORDS_MACHINES, &[Section::Machines])),
        Box::new(RemotePanel::new(port.clone(), "sftp", "SFTP file server", KEYWORDS_SFTP, &[Section::Sftp])),
        Box::new(RemotePanel::new(port, "clientmode", "Remote client mode", KEYWORDS_MODE, &[Section::Modes])),
    ]
}

fn luma(c: [u8; 4]) -> u32 {
    u32::from(c[0]) * 3 + u32::from(c[1]) * 6 + u32::from(c[2])
}

impl RemotePanel {
    pub fn new(port: Rc<dyn RemotePort>, id: &'static str, title: &'static str, keywords: &'static str, sections: &'static [Section]) -> RemotePanel {
        RemotePanel { port, sections, id, title, keywords, fr: Frame::new(), shown: None, perms_of: None, dev: 0, link_dialog: None, link_fading: None, now_ms: 0, link_min: Rc::new(Cell::new(0)), link_initial: 0, link_opened: None, enrolled_then: Vec::new(), removing: None, signing_out: None }
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.fr.status()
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

    /// The open form.
    pub fn form(&self) -> Option<&iyakki_ui_sdk::modalform::ModalForm> {
        self.fr.form_ref()
    }

    /// The one-time link on show.
    pub fn link(&self) -> Option<&Link> {
        self.shown.as_ref()
    }

    /// The device whose permissions are on show.
    /// The dialog with the one-time link's code is open.
    pub fn link_dialog_open(&self) -> bool {
        self.link_dialog.is_some()
    }

    pub fn permissions_of(&self) -> Option<&str> {
        self.perms_of.as_deref()
    }

    fn has(&self, s: Section) -> bool {
        self.sections.contains(&s)
    }

    fn admin(&mut self) -> bool {
        if self.port.is_admin() {
            return true;
        }
        self.fr.fail("Only administrators can change this.");
        false
    }

    fn say(&mut self, r: Result<String, String>) {
        match r {
            Ok(m) => self.fr.ok(m),
            Err(e) => self.fr.fail(e),
        }
    }

    fn active_devices(&self) -> Vec<crate::ports::Device> {
        self.port.devices().into_iter().filter(|d| d.active).collect()
    }

    /// Owner bug #38: the Devices list shows ONE entry per device name (a phone enrolled four times is one row); the newest enrolment is last.
    /// The one place that groups, for the page, the touch targets and the actions.
    fn device_groups(&self) -> Vec<Vec<crate::ports::Device>> {
        let mut g: Vec<Vec<crate::ports::Device>> = Vec::new();
        for d in self.active_devices() {
            match g.iter_mut().find(|v| v[0].name == d.name) {
                Some(v) => v.push(d),
                None => g.push(vec![d]),
            }
        }
        g
    }

    /// Stop: closes the switch and every listener of the front end; on a computer with no screen the card comes first and a No changes nothing.
    fn web_stop(&mut self, confirmed: bool) {
        let port = self.port.web().port;
        match self.port.stop_web(confirmed) {
            Ok(StopWeb::Done { say, detail }) => {
                self.port.audit("settings.web_access", &format!("off (port {port}, HTTPS)"));
                self.port.audit("webaccess.stopped", &detail);
                self.fr.ok(say);
            }
            Ok(StopWeb::NeedsCard(card)) => self.fr.ask(Act::WebStopYes, "Close remote access?", &card, "Close it", true),
            Err(e) => self.fr.fail(e),
        }
    }

    /// Open the dialog that shows the one-time link: the code large, the link, the minutes left and one line of what to do. It closes by itself when a
    /// device enrols and by Close and Esc.
    fn open_link_dialog(&mut self, l: &Link) {
        self.open_dialog_for(l, "New one-time link", Vec::new());
    }

    /// F-MOB-07: the dialog of a signed offer: the same body, a title of its own and two lines under the code with the first digits of the key and of the
    /// certificate, then what to do with them.
    fn open_offer_dialog(&mut self, o: &crate::ports::Offer) {
        let mut lines = vec![format!("Key starts {}", o.key_start)];
        if !o.fingerprint_start.is_empty() {
            lines.push(format!("Certificate starts {}", o.fingerprint_start));
        }
        lines.push("Compare these first digits on the phone before you accept.".into());
        self.open_dialog_for(&o.link, "New signed offer", lines);
    }

    fn open_dialog_for(&mut self, l: &Link, title: &'static str, extra: Vec<String>) {
        self.link_initial = l.minutes_left;
        self.link_min = Rc::new(Cell::new(l.minutes_left));
        self.link_opened = None;
        self.enrolled_then = self.active_devices().into_iter().map(|d| d.id).collect();
        let (url, qr, mins) = (l.url.clone(), l.qr.clone(), self.link_min.clone());
        let d = Dialog::with_footer(A_LINK, title, Footer::Custom(vec![FooterButton::new("Close", "close", FooterRole::Secondary).with_key_hint("Esc"), FooterButton::new("Copy link", "copy", FooterRole::Primary)]))
            .closable()
            .size(iyakki_ui_sdk::modal::DialogSize::Large)
            .custom(move |c, th, m, r| draw_link_body(c, th, m, r, &url, qr.as_ref(), mins.get(), &extra));
        self.link_dialog = Some(d);
    }

    /// The dialog is answered or over: start its exit and keep it until `view` finds it closed (a host with no running clock drops it at once).
    fn close_link_dialog(&mut self) {
        if let Some(d) = self.link_dialog.take() {
            if self.now_ms > 0 {
                d.dismiss(self.now_ms);
                self.link_fading = Some(d);
            }
        }
    }

    /// The clock of the open dialog: the minutes left count down from when it opened, a device that enrols closes it with a note, and a link that ran out is
    /// taken off.
    fn link_tick(&mut self, now_ms: u64) {
        let Some(d) = self.link_dialog.as_ref() else { return };
        d.tick(now_ms);
        let opened = *self.link_opened.get_or_insert(now_ms);
        let elapsed_min = (now_ms.saturating_sub(opened) / 60_000) as u32;
        let left = self.link_initial.saturating_sub(elapsed_min);
        self.link_min.set(left);
        if let Some(new) = self.active_devices().into_iter().find(|d| !self.enrolled_then.contains(&d.id)) {
            self.close_link_dialog();
            self.shown = None;
            self.fr.ok(format!("Connected: {}", new.name));
            return;
        }
        if left == 0 {
            self.close_link_dialog();
            self.shown = None;
            self.fr.fail("The one-time link ran out. Make a new one.");
        }
    }

    /// An answer of the open dialog: Copy keeps it open (the audit says a link was copied, never what it is), Close and Esc close it.
    fn link_answer(&mut self, ev: DialogEvent) {
        match ev {
            DialogEvent::Answer(id) if id == "copy" => {
                if let Some(l) = self.shown.clone() {
                    self.port.copy(&l.url);
                    self.port.audit("settings.client_link", "copied");
                    self.fr.ok("Copied the link. Share it only with the device you want to add.");
                }
            }
            DialogEvent::Answer(_) | DialogEvent::Cancel => self.close_link_dialog(),
            _ => {}
        }
    }

    fn act(&mut self, a: Act) {
        if let Act::Device(i) = a {
            // touching a device's tile opens its permissions and role; touching it again closes them
            self.dev = i;
            if let Some(d) = self.device_groups().get(i).and_then(|g| g.last()) {
                self.perms_of = if self.perms_of.as_deref() == Some(d.id.as_str()) { None } else { Some(d.id.clone()) };
            }
            return;
        }
        if let Act::DeviceRemove(i) = a {
            if !self.admin() {
                return;
            }
            self.dev = i;
            return match self.device_groups().get(i).cloned() {
                Some(g) => {
                    let name = g[0].name.clone();
                    self.removing = Some((g.iter().map(|d| d.id.clone()).collect(), name.clone()));
                    self.fr.ask(Act::ConnRevokeYes, "Remove this device?", &format!("Remove {name}? It will be cut off.{}", if g.len() > 1 { format!(" All {} sign-ins go.", g.len()) } else { String::new() }), "Remove", true);
                }
                None => self.fr.fail("There is no device with that number."),
            };
        }
        if let Act::DeviceSignOut(i) = a {
            if !self.admin() {
                return;
            }
            self.dev = i;
            return match self.device_groups().get(i).cloned() {
                Some(g) => {
                    let name = g[0].name.clone();
                    self.signing_out = Some((g.iter().map(|d| d.id.clone()).collect(), name.clone()));
                    self.fr.ask(Act::ConnSignOutYes, "Sign out this device?", &format!("Sign out {name}? It will ask for the password next time. It stays added."), "Sign out", true);
                }
                None => self.fr.fail("There is no device with that number."),
            };
        }
        if let Act::KeepDays(i) = a {
            if !self.admin() {
                return;
            }
            let days = crate::ports::KEEP_DAYS[i.min(crate::ports::KEEP_DAYS.len() - 1)];
            return match self.port.set_keep_days(days) {
                Ok(m) => {
                    self.port.audit("settings.client_keep_days", &if days == 0 { "off".to_string() } else if days == 1 { "1 day".to_string() } else { format!("{days} days") });
                    self.fr.ok(m);
                }
                Err(e) => self.fr.fail(e),
            };
        }
        if a == Act::ConnSignOutYes {
            let Some((ids, name)) = self.signing_out.take() else { return };
            if !self.admin() {
                return;
            }
            // every enrolment of the name, one by one; the first failure stops with its words
            let mut said = String::new();
            for id in &ids {
                match self.port.sign_out_device(id) {
                    Ok(m) => said = m,
                    Err(e) => return self.fr.fail(e),
                }
            }
            self.port.audit("settings.client_signout", &format!("{name} {}", ids.join(" ")));
            return self.fr.ok(if ids.len() > 1 { format!("{name} is signed out on all {} sign-ins: it asks for the password the next time. It stays added.", ids.len()) } else { said });
        }
        if a == Act::ConnRevokeYes {
            let Some((ids, name)) = self.removing.take() else { return };
            if !self.admin() {
                return;
            }
            let mut said = String::new();
            for id in &ids {
                match self.port.revoke(id) {
                    Ok(m) => {
                        self.port.audit("settings.client_revoke", &format!("{name} {id}"));
                        if self.perms_of.as_deref() == Some(id.as_str()) {
                            self.perms_of = None;
                        }
                        said = m;
                    }
                    Err(e) => return self.fr.fail(e),
                }
            }
            return self.fr.ok(said);
        }
        // the remote client modes: the core keeps the choice and writes the audit line (`remote.mode.set`, old and new) itself
        if let Act::ModePerson(i) = a {
            let r = self.port.set_mode(false, MODE_WORDS[i.min(3)]);
            return self.say(r);
        }
        if let Act::ModeMachine(i) = a {
            if !self.admin() {
                return;
            }
            let r = self.port.set_mode(true, MODE_WORDS[i.min(2)]);
            return self.say(r);
        }
        if !self.admin() {
            return;
        }
        match a {
            Act::WebToggle => {
                let st = self.port.web();
                // a listener the switch does not own (the front end of the boot) is stopped from here too (KI-3964)
                if st.on || st.boot {
                    return self.web_stop(false);
                }
                let (on, port) = (true, st.port);
                match self.port.set_web(on) {
                    Ok(m) => {
                        self.port.audit("settings.web_access", &format!("on (port {port}, HTTPS)"));
                        self.fr.ok(format!("{m} {} Press e again to stop.", self.port.web().exposes));
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::WebStopYes => self.web_stop(true),
            Act::WebPort => {
                let cur = self.port.web().port;
                self.fr.open_form(ModalForm::new(A_FORM, "Port for browsers (HTTPS)").text("Port", &cur.to_string(), "8443 (the default); 1024 to 65535"), FormKind::WebPort);
            }
            Act::SftpToggle => {
                let st = self.port.sftp();
                if st.running {
                    let r = self.port.sftp_stop();
                    self.say(r);
                } else if let Some(p) = st.problem {
                    self.fr.fail(format!("Not started: {p}."));
                } else {
                    self.fr.ask(Act::SftpStartYes, "Start the SFTP file server?", &st.start_card, "Start", false);
                }
            }
            Act::SftpPassword => {
                let st = self.port.sftp();
                if st.password_login {
                    let r = self.port.sftp_password_login(false);
                    if r.is_ok() {
                        self.port.audit("sftp.password_login", "off");
                    }
                    self.say(r);
                } else if st.users.is_empty() {
                    self.fr.fail("Allow an account first (U).");
                } else {
                    self.fr.ask(Act::SftpPasswordYes, "Allow account passwords for SFTP?", &st.password_card, "Allow", true);
                }
            }
            Act::SftpAccounts => {
                let users = self.port.sftp().users.join(", ");
                self.fr.open_form(ModalForm::new(A_FORM, "Accounts that may log in to SFTP").text("Accounts", &users, "names separated by commas; empty: nobody"), FormKind::SftpAccounts);
            }
            Act::SftpAddKey => {
                let first = self.port.sftp().users.first().cloned().unwrap_or_default();
                self.fr.open_form(ModalForm::new(A_FORM, "Add a public key for SFTP").text("Account", &first, "an account name").text("Public key", "", "one line: ssh-ed25519 AAAA... comment. Never a private key."), FormKind::SftpAddKey);
            }
            Act::SftpRemoveKey => {
                let first = self.port.sftp().users.first().cloned().unwrap_or_default();
                self.fr.open_form(ModalForm::new(A_FORM, "Remove an SFTP key").text("Account", &first, "an account name").text("Fingerprint", "", "SHA256:... as listed on this page"), FormKind::SftpRemoveKey);
            }
            Act::SftpExpiry => match self.port.sftp_next_expiry() {
                Ok(m) => {
                    self.port.audit("sftp.expiry", &self.port.sftp().expiry_words);
                    self.fr.ok(m);
                }
                Err(e) => self.fr.fail(e),
            },
            Act::SftpCopy => {
                let fp = self.port.sftp().host_fingerprint;
                if fp.is_empty() {
                    self.fr.fail("The host key is made when the server first starts: start it once, then copy.");
                } else {
                    self.port.copy(&fp);
                    self.fr.ok("The host key fingerprint is copied.");
                }
            }
            Act::MachAdd => {
                let f = ModalForm::new(A_FORM, "Add a machine for flows")
                    .text("Name", "", "letters, digits, - and _ (up to 40)")
                    .text("Address", "https://", "https, host and port only")
                    .text("Vault entry", "", "the NAME of the vault entry that holds the sign-in token there")
                    .text("CA certificate (optional)", "", "only when that machine's certificate comes from a private authority: paste the public PEM text (never a key)");
                self.fr.open_form(f, FormKind::MachAdd);
            }
            Act::MachForget => {
                let first = self.port.machines().first().map(|m| m.name.clone()).unwrap_or_default();
                self.fr.open_form(ModalForm::new(A_FORM, "Forget a machine").text("Name", &first, "flows that name it fail until it is saved again"), FormKind::MachForget);
            }
            Act::ConnToggle => {
                let on = !self.port.connect_on();
                match self.port.set_connect(on) {
                    Ok(m) => {
                        self.port.audit("settings.client_endpoint", if on { "on" } else { "off" });
                        if !on {
                            self.shown = None;
                            self.close_link_dialog();
                            self.perms_of = None;
                        }
                        self.fr.ok(m);
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::ConnLink => match self.port.make_link() {
                Ok(l) => {
                    // the audit says that a link was made, never what it is
                    self.port.audit("settings.client_link", &format!("one-time, {} min", l.minutes_left));
                    self.open_link_dialog(&l);
                    self.shown = Some(l);
                    self.fr.ok("A one-time link is open. It works once and stops after a few minutes.");
                }
                Err(e) => self.fr.fail(e),
            },
            Act::ConnOffer => match self.port.make_offer() {
                Ok(o) => {
                    // the audit says that an offer was made, never what it holds
                    self.port.audit("settings.mobile_offer", &format!("signed, {} min", o.link.minutes_left));
                    self.open_offer_dialog(&o);
                    self.shown = Some(o.link);
                    self.fr.ok("A signed offer is open. It works once and stops after a few minutes.");
                }
                Err(e) => self.fr.fail(e),
            },
            // the key x asks first, as the x of a tile does (the chosen device)
            Act::ConnRevoke => self.act(Act::DeviceRemove(self.dev)),
            Act::ConnDiscovery => {
                let Some(v) = self.port.discovery() else { return self.fr.fail("This computer does not offer that yet.") };
                match self.port.set_discovery(!v.on) {
                    Ok(m) => {
                        self.port.audit("settings.discovery", if v.on { "off" } else { "on" });
                        self.fr.ok(m);
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::ConnPerms => {
                if self.perms_of.is_some() {
                    self.perms_of = None;
                } else {
                    match self.device_groups().get(self.dev).and_then(|g| g.last()) {
                        Some(d) => self.perms_of = Some(d.id.clone()),
                        None => self.fr.fail("There is no device with that number."),
                    }
                }
            }
            Act::ConnPerm(i) => {
                let Some(id) = self.perms_of.clone() else { return };
                let name = self.port.devices().into_iter().find(|d| d.id == id).map(|d| d.name).unwrap_or_default();
                let perms = self.port.permissions(&id);
                let Some(p) = perms.get(i) else { return };
                match self.port.set_permission(&id, i, !p.on) {
                    Ok(m) => {
                        self.port.audit("settings.client_permission", &format!("{} {} {name} {id}", p.name, if p.on { "off" } else { "on" }));
                        self.fr.ok(m);
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::ConnRole => {
                let Some(id) = self.perms_of.clone() else { return };
                let name = self.port.devices().into_iter().find(|d| d.id == id).map(|d| d.name).unwrap_or_default();
                match self.port.next_role(&id) {
                    Ok(m) => {
                        self.port.audit("settings.client_role", &format!("{} {name} {id}", self.port.role(&id).0));
                        self.fr.ok(m);
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::SftpStartYes => {
                let r = self.port.sftp_start();
                self.say(r);
            }
            Act::SftpPasswordYes => match self.port.sftp_password_login(true) {
                Ok(m) => {
                    self.port.audit("sftp.password_login", "on");
                    self.fr.ok(m);
                }
                Err(e) => self.fr.fail(e),
            },
            Act::Device(_) | Act::DeviceRemove(_) | Act::DeviceSignOut(_) | Act::ConnSignOutYes | Act::KeepDays(_) | Act::ConnRevokeYes | Act::ModeMachine(_) | Act::ModePerson(_) => {}
        }
    }

    fn submit(&mut self, kind: FormKind, form: ModalForm) {
        if !self.port.is_admin() {
            return self.fr.fail("Only administrators can change this.");
        }
        let r: Result<String, String> = match &kind {
            FormKind::WebPort => self.port.set_web_port(&form.value(0)).inspect(|_| self.port.audit("settings.web_access.port", form.value(0).trim())),
            FormKind::SftpAccounts => {
                let users: Vec<String> = form.value(0).split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                self.port.sftp_users(&users).inspect(|_| self.port.audit("sftp.users", &users.join(",")))
            }
            FormKind::SftpAddKey => {
                let (user, line) = (form.value(0).trim().to_string(), form.value(1));
                if line.contains("PRIVATE KEY") || line.contains("-----BEGIN") || line.len() > 700 {
                    Err("That is not a public key line. Never paste a private key.".into())
                } else if user.is_empty() || !user.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_') {
                    Err("The account must be a name: lower-case letters, digits, - and _.".into())
                } else {
                    self.port.sftp_add_key(&user, &line).inspect(|m| self.port.audit("sftp.key_add", &format!("{user} {m}")))
                }
            }
            FormKind::SftpRemoveKey => {
                let (user, fp) = (form.value(0).trim().to_string(), form.value(1));
                if user.is_empty() || !user.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_') {
                    Err("The account must be a name: lower-case letters, digits, - and _.".into())
                } else {
                    self.port.sftp_remove_key(&user, &fp).inspect(|_| self.port.audit("sftp.key_remove", &format!("{user} {}", fp.trim())))
                }
            }
            FormKind::MachAdd => {
                let name = form.value(0).trim().to_string();
                self.port.add_machine(&name, form.value(1).trim(), &form.value(2), &form.value(3)).inspect(|_| self.port.audit("flow.remote_machine", &format!("saved {name} {}", form.value(1).trim())))
            }
            FormKind::MachForget => {
                let name = form.value(0).trim().to_string();
                self.port.forget_machine(&name).inspect(|_| self.port.audit("flow.remote_machine", &format!("removed {name}")))
            }
        };
        match r {
            Ok(m) => self.fr.ok(m),
            Err(e) => self.fr.refuse(kind, form, &e),
        }
    }

    fn key(&mut self, k: UiKey) {
        let UiKey::Char(c) = k else {
            if k == UiKey::Enter && self.has(Section::Web) {
                self.act(Act::WebToggle);
            } else {
                self.fr.scroll_key(k);
            }
            return;
        };
        let a = match c {
            'e' if self.has(Section::Web) => Act::WebToggle,
            'p' if self.has(Section::Web) => Act::WebPort,
            'F' if self.has(Section::Sftp) => Act::SftpToggle,
            'U' if self.has(Section::Sftp) => Act::SftpAccounts,
            'W' if self.has(Section::Sftp) => Act::SftpPassword,
            'K' if self.has(Section::Sftp) => Act::SftpAddKey,
            'R' if self.has(Section::Sftp) => Act::SftpRemoveKey,
            'T' if self.has(Section::Sftp) => Act::SftpExpiry,
            'C' if self.has(Section::Sftp) => Act::SftpCopy,
            'M' if self.has(Section::Machines) => Act::MachAdd,
            'X' if self.has(Section::Machines) => Act::MachForget,
            'v' if self.has(Section::Modes) => Act::ModePerson(self.next_mode(false)),
            'V' if self.has(Section::Modes) => Act::ModeMachine(self.next_mode(true)),
            'k' if self.has(Section::Connect) => Act::ConnToggle,
            'l' if self.has(Section::Connect) => Act::ConnLink,
            'x' if self.has(Section::Connect) => Act::ConnRevoke,
            'd' if self.has(Section::Connect) => Act::ConnPerms,
            'r' if self.has(Section::Connect) && self.perms_of.is_some() => Act::ConnRole,
            '1'..='9' if self.has(Section::Connect) && self.perms_of.is_some() => Act::ConnPerm(c as usize - '1' as usize),
            _ => return,
        };
        self.act(a);
    }

    /// The index of the mode after the one chosen now (the person's own choice goes frame, pixel, browser, default; the machine's, frame, pixel, browser).
    fn next_mode(&self, machine: bool) -> usize {
        let Ok(st) = self.port.modes() else { return 0 };
        let now = if machine { Some(st.machine_default.clone()) } else { Some(st.person.clone().unwrap_or_else(|| "default".into())) };
        let at = MODE_WORDS.iter().position(|w| Some(w.to_string()) == now).unwrap_or(0);
        (at + 1) % if machine { 3 } else { 4 }
    }

    fn modes_section(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, mut y: f32) -> f32 {
        let sink = SInk { th: ink.th, m: ink.m };
        let st = match self.port.modes() {
            Ok(s) => s,
            Err(e) => {
                y = ink.section(c, 0.0, y, w, "Remote client mode (EXPERIMENTAL)");
                return ink.para(c, 0.0, y, w, &format!("The remote client modes are not available: {e}"), TypeRole::Small, Tone::Bad, TextStyle::Regular);
            }
        };
        let label = |n: &str| st.rows.iter().find(|r| r.name == n).map_or(n.to_string(), |r| r.label.clone());
        let facts = vec![
            SRow::new(&format!("Machine default: {}", label(&st.machine_default)), "How another computer shows this one. Experimental, off by default. It works only while the web service is on.", Control::Value(String::new()), 0),
            SRow::new(&match &st.person { Some(p) => format!("Your own choice: {}", label(p)), None => "Your own choice: none, you follow the machine default".to_string() }, "", Control::Value(String::new()), 0),
            SRow::new(&match &st.serving { Some(s) => format!("Served now: {}", label(s)), None => "Served now: nothing (see the reasons below)".to_string() }, "", Control::Value(String::new()), 0).tone(if st.serving.is_some() { STone::Good } else { STone::Bad }),
        ];
        let mut facts = facts;
        for r in &st.rows {
            if r.ready {
                facts.push(SRow::new(&format!("{}: ready. {}", r.label, r.cost), "", Control::Value(String::new()), 0));
            } else {
                facts.push(SRow::new(&format!("{}: not ready ({}): {}", r.label, r.code, r.reason), "", Control::Value(String::new()), 0).tone(STone::Warn));
            }
        }
        if !st.last_fallback.is_empty() {
            facts.push(SRow::new(&format!("Last fallback: {}", st.last_fallback), "", Control::Value(String::new()), 0).tone(STone::Warn));
        }
        y = rows::draw(sink, c, 0.0, y, w, &Group::new("Remote client mode (EXPERIMENTAL)", facts));
        let mut mine = Vec::new();
        for (i, word) in MODE_WORDS.iter().enumerate() {
            let l = if i == 3 { "My sign-ins: the machine default".to_string() } else { format!("My sign-ins: {}", label(word)) };
            let chosen = st.person.as_deref() == Some(*word) || (i == 3 && st.person.is_none());
            mine.push(SRow::new(&l, "", if chosen { Control::Value("Chosen".into()) } else { Control::Chevron }, if chosen { 0 } else { self.fr.reg(Act::ModePerson(i)) }));
        }
        y = rows::draw(sink, c, 0.0, y, w, &Group::new("My sign-ins", mine));
        if self.port.is_admin() {
            let mut mach = Vec::new();
            for (i, word) in MODE_WORDS.iter().enumerate().take(3) {
                let chosen = st.machine_default == *word;
                mach.push(SRow::new(&format!("Machine default: {}", label(word)), "", if chosen { Control::Value("Chosen".into()) } else { Control::Chevron }, if chosen { 0 } else { self.fr.reg(Act::ModeMachine(i)) }));
            }
            y = rows::draw(sink, c, 0.0, y, w, &Group::new("The whole computer", mach));
        }
        ink.para(c, 0.0, y, w, "Every change is logged with the old and the new setting.", TypeRole::Small, Tone::Muted, TextStyle::Regular)
    }

    fn web_section(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, mut y: f32) -> f32 {
        let st = self.port.web();
        let sink = SInk { th: ink.th, m: ink.m };
        let sw = self.fr.reg(Act::WebToggle);
        let tone = if st.listening { STone::Warn } else if !st.error.is_empty() { STone::Bad } else if st.on { STone::Warn } else { STone::Good };
        let port = self.fr.reg(Act::WebPort);
        let mut rows = vec![SRow::new("Status", &st.line, Control::Value(String::new()), 0).tone(tone)];
        rows.push(SRow::new("Port", &format!("HTTPS only, never plain HTTP{}", if st.on && !st.listening && st.error.is_empty() { ", opening" } else { "" }), Control::Choice(st.port.to_string()), port));
        if !st.has_admin_password {
            rows.push(SRow::new("There is no administrator account with a password on this machine, so it cannot be switched on. Make one in Settings, Account.", "", Control::Value(String::new()), 0).tone(STone::Bad));
        }
        if st.on || st.listening {
            for u in &st.urls {
                rows.push(SRow::new(u, "Open it in the browser of the other computer.", Control::Value(String::new()), 0).tone(STone::Good));
            }
            let fp = match &st.fingerprint {
                Some(fp) => fp.split(':').collect::<Vec<_>>().chunks(8).map(|c| c.join(":")).collect::<Vec<_>>().join("  "),
                None => "The certificate is being made: look again in a moment.".to_string(),
            };
            rows.push(SRow::new("Certificate fingerprint", &format!("Your browser warns once because this computer made its own certificate. Check it matches. {fp}"), Control::Value(String::new()), 0));
        }
        y = rows::draw(sink, c, 0.0, y, w, &Group::new("Use this desktop from a browser", rows).with_switch(st.on || st.boot, sw));
        y
    }

    fn sftp_section(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, mut y: f32) -> f32 {
        let st = self.port.sftp();
        let sink = SInk { th: ink.th, m: ink.m };
        let sw = self.fr.reg(Act::SftpToggle);
        let (acc, pw, add, rem, exp, copy) = (self.fr.reg(Act::SftpAccounts), self.fr.reg(Act::SftpPassword), self.fr.reg(Act::SftpAddKey), self.fr.reg(Act::SftpRemoveKey), self.fr.reg(Act::SftpExpiry), self.fr.reg(Act::SftpCopy));
        let mut rows = Vec::new();
        if let Some(l) = st.lines.first() {
            rows.push(SRow::new("Status", l, Control::Value(String::new()), 0));
        }
        if st.running {
            for a in &st.addresses {
                rows.push(SRow::new(&format!("sftp -P {} NAME@{a}", st.port), "", Control::Value(String::new()), 0).tone(STone::Good));
            }
        }
        if let (Some(p), false) = (&st.problem, st.running) {
            rows.push(SRow::new(&format!("Not ready: {p}."), "", Control::Value(String::new()), 0).tone(STone::Warn));
        }
        rows.push(SRow::new("Stops by itself", &format!("Port {}.", st.port), Control::Choice(st.expiry_words.clone()), exp));
        rows.push(SRow::new("Accounts", "Who may sign in.", Control::Chevron, acc));
        rows.push(SRow::new("Password login", "Off by default: keys only.", Control::Switch(st.password_login), pw));
        rows.push(SRow::new("Add a key", "A public key line.", Control::Chevron, add));
        rows.push(SRow::new("Remove a key", "", Control::Chevron, rem));
        for (user, fps) in &st.keys {
            let t = if fps.is_empty() { format!("{user}: no key yet") } else { format!("{user}: {} key{}", fps.len(), if fps.len() == 1 { "" } else { "s" }) };
            rows.push(SRow::new(&t, &fps.join("  "), Control::Value(String::new()), 0));
        }
        let main = if st.host_fingerprint.is_empty() { "Made when the server first starts.".to_string() } else { format!("{} (Ed25519)", st.host_fingerprint) };
        rows.push(SRow::new("Host key fingerprint", &main, Control::Chevron, copy));
        if !st.host_fingerprint_rsa.is_empty() {
            rows.push(SRow::new(&format!("{} (RSA, only for very old clients)", st.host_fingerprint_rsa), "", Control::Value(String::new()), 0));
        }
        if !st.host_fingerprint_ec.is_empty() {
            rows.push(SRow::new(&format!("{} (ECDSA P-256, for clients that ask for it)", st.host_fingerprint_ec), "", Control::Value(String::new()), 0));
        }
        y = rows::draw(sink, c, 0.0, y, w, &Group::new("SFTP file server", rows).with_switch(st.running, sw));
        y
    }

    fn machines_section(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, mut y: f32) -> f32 {
        let sink = SInk { th: ink.th, m: ink.m };
        let list = self.port.machines();
        let (add, forget) = (self.fr.reg(Act::MachAdd), self.fr.reg(Act::MachForget));
        let mut rows = vec![SRow::new("Add a machine for flows", &format!("Up to {} computers. A flow step \"Run on another IYAKKI\" names one.", self.port.max_machines()), Control::Chevron, add)];
        for m in &list {
            rows.push(SRow::new(&m.name, &format!("{}. Sign-in key kept in your vault as {}{}", m.url, m.token, if m.private_ca { " (private CA)" } else { "" }), Control::Value(String::new()), 0));
        }
        if list.is_empty() {
            rows.push(SRow::new("No machine is saved.", "", Control::Value(String::new()), 0));
        } else {
            rows.push(SRow::new("Forget a machine", "", Control::Chevron, forget));
        }
        y = rows::draw(sink, c, 0.0, y, w, &Group::new("Machines for flows", rows));
        y
    }

    fn connect_section(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, mut y: f32) -> f32 {
        let on = self.port.connect_on();
        let sink = SInk { th: ink.th, m: ink.m };
        let sw = self.fr.reg(Act::ConnToggle);
        let mut rows = vec![SRow::new(if on { "Client connections: on (experimental)" } else { "Client connections: off, the endpoint answers nothing" }, "You add a device once with a one-time link, then it proves itself with a key. You still sign in with your password.", Control::Value(String::new()), 0).tone(if on { STone::Warn } else { STone::Good })];
        if on {
            rows.push(SRow::new("New one-time link", "A code opens in a window; it works once and closes when the device is connected.", Control::Chevron, self.fr.reg(Act::ConnLink)));
            if self.port.offers_available() {
                rows.push(SRow::new("New signed offer", "For the phone app: the code is signed by this computer; compare the first digits of its key beside the code on the phone before you accept. EXPERIMENTAL.", Control::Chevron, self.fr.reg(Act::ConnOffer)));
            }
        }
        y = rows::draw(sink, c, 0.0, y, w, &Group::new("Connect a client (EXPERIMENTAL)", rows).with_switch(on, sw));
        if !on {
            return y;
        }
        if let Some(v) = self.port.discovery() {
            let toggle = self.fr.reg(Act::ConnDiscovery);
            let fp = if v.fingerprint.is_empty() { "being made".to_string() } else { v.fingerprint.clone() };
            let drows = vec![
                SRow::new("What it tells", &format!("The product ({}), its version ({}), the name of this computer ({}) and the fingerprint of its certificate ({fp}), and whether client connections are on: no account, no address, no secret.", v.product, v.version, v.name), Control::Value(String::new()), 0),
                SRow::new("Why", if v.on { "A phone on this network can find this computer by name and check its certificate before it connects." } else { "Off: this computer answers nothing to a phone that looks for it; it is found only by its address." }, Control::Value(String::new()), 0),
            ];
            y = rows::draw(sink, c, 0.0, y, w, &Group::new("Find computers", drows).with_switch(v.on, toggle));
        }
        if let Some(now) = self.port.keep_days() {
            let rows: Vec<SRow> = crate::ports::KEEP_DAYS
                .iter()
                .enumerate()
                .map(|(i, d)| {
                    let label = match d {
                        0 => "Off".to_string(),
                        1 => "1 day".to_string(),
                        n => format!("{n} days"),
                    };
                    SRow::new(&format!("{label}: {}", if *d == now { "on" } else { "off" }), if *d == now { crate::ports::keep_days_words(*d) } else { String::new() }.as_str(), Control::Switch(*d == now), self.fr.reg(Act::KeepDays(i)))
                })
                .collect();
            y = rows::draw(sink, c, 0.0, y, w, &Group::new("Keep signed in for", rows));
        }
        let devices = self.port.devices();
        let groups = self.device_groups();
        y = ink.section(c, 0.0, y, w, "Devices");
        if groups.is_empty() {
            y = ink.para(c, 0.0, y, w, "No client is enrolled yet.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        let mut n = 0;
        for g in &groups {
            // the newest enrolment speaks for the name; online if any is; kept until the newest kept date
            let d = &g[g.len() - 1];
            let online = g.iter().any(|x| x.online);
            let (role, _) = self.port.role(&d.id);
            let open = self.perms_of.as_deref() == Some(d.id.as_str());
            let (body, remove) = (self.fr.reg(Act::Device(n)), self.fr.reg(Act::DeviceRemove(n)));
            // D-CONN-1: a device kept signed in says until when and has its own button (never the ticket, only the date)
            let kept = g.iter().rev().find_map(|x| self.port.signed_in_until(&x.id));
            let buttons = if kept.is_some() { vec![(format!("Sign out this device ({})", d.name), self.fr.reg(Act::DeviceSignOut(n)), false)] } else { Vec::new() };
            let spec = iyakki_settings_panel::cards::CardSpec {
                name: d.name.clone(),
                badges: vec![(role.clone(), iyakki_ui_sdk::cards::Tone::Accent)],
                state: format!("{} \u{b7} Enrolled by {}, last seen {}{}{}", if online { "\u{25cf} Online now" } else { "\u{25cb} Offline" }, d.by, d.last_seen, kept.as_ref().map_or(String::new(), |u| format!(" \u{b7} Signed in until {u}")), if g.len() > 1 { format!(" \u{b7} {} sign-ins", g.len()) } else { String::new() }),
                tone: STone::Muted,
                switch: None,
                body,
                buttons,
                menu: 0,
                menu_items: Vec::new(),
                menu_open: false,
                expanded: open,
                focused: n == self.dev,
                details: vec![("Touch the tile to see what this device may ask for.".to_string(), STone::Muted)],
                progress: None,
            };
            y = iyakki_settings_panel::cards::draw_closable(sink, c, 0.0, y, w, &spec, remove, &format!("Remove ({})", d.name));
            if open {
                let name = d.name.clone();
                let (role, what) = self.port.role(&d.id);
                let mut prow = vec![SRow::new("Next role", &format!("Role of {name}: {role}, it {what}. Touching sets every switch of the next role at once."), Control::Chevron, self.fr.reg(Act::ConnRole))];
                let perms = self.port.permissions(&d.id);
                for (i, p) in perms.iter().enumerate().take(MAX_PERMS) {
                    prow.push(SRow::new(&format!("{}. {}: {}", i + 1, perm_label(&p.name), if p.on { "on" } else { "off" }), &format!("may {}", p.what), Control::Switch(p.on), self.fr.reg(Act::ConnPerm(i))));
                }
                if perms.len() > MAX_PERMS {
                    prow.push(SRow::new("More permissions", &format!("{} permissions not shown", perms.len() - MAX_PERMS), Control::Value(String::new()), 0).tone(STone::Bad));
                }
                prow.push(SRow::new("On lets the device ask for this.", "The clipboard, camera and microphone still ask on this computer each time. A change counts from the device's next request.", Control::Value(String::new()), 0));
                y = rows::draw(sink, c, 0.0, y, w, &Group::new(&format!("Permissions of {name}"), prow));
            }
            n += 1;
        }
        let gone: Vec<SRow> = devices.iter().filter(|d| !d.active).map(|d| SRow::new(&format!("{}   revoked", d.name), "", Control::Value(String::new()), 0).tone(STone::Muted)).collect();
        if !gone.is_empty() {
            y = rows::draw(sink, c, 0.0, y, w, &Group::new("Removed", gone));
        }
        y
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        let mut y = ink.status(c, 0.0, 0.0, w, &self.fr.status_clone());
        if let Some(b) = self.port.busy() {
            y = ink.para(c, 0.0, y, w, &b, TypeRole::Body, Tone::Warn, TextStyle::Bold);
        }
        for s in self.sections {
            y = match s {
                Section::Web => self.web_section(c, ink, w, y),
                Section::Sftp => self.sftp_section(c, ink, w, y),
                Section::Machines => self.machines_section(c, ink, w, y),
                Section::Connect => self.connect_section(c, ink, w, y),
                Section::Modes => self.modes_section(c, ink, w, y),
            };
        }
        if self.has(Section::Web) {
            let g = Group::new("What this exposes", vec![SRow::new(&self.port.web().exposes, "The firewall port is opened for the local networks only while it is on.", Control::Value(String::new()), 0).tone(STone::Warn)]);
            y = rows::draw(SInk { th: ink.th, m: ink.m }, c, 0.0, y, w, &g);
        }
        if !self.port.is_admin() {
            let line = if self.id == "clientmode" { "Only administrators can change the machine's default; your own choice is yours." } else { "Only administrators can change this." };
            y = ink.para(c, 0.0, y, w, line, TypeRole::Small, Tone::Muted, TextStyle::Regular);
        }
        y
    }
}

impl SettingsPanel for RemotePanel {
    fn id(&self) -> &'static str {
        self.id
    }
    fn aliases(&self) -> &'static [&'static str] {
        match self.id {
            "remote" => &["webaccess"],
            "clientmode" => &["remotemode", "clientmodes"],
            _ => &[],
        }
    }
    fn title(&self) -> String {
        self.title.into()
    }
    fn area(&self) -> &'static str {
        AREA
    }
    fn group(&self) -> &'static str {
        GROUP
    }
    fn keywords(&self) -> &'static str {
        self.keywords
    }
    fn gate(&self) -> Gate {
        // the mode picker alone is for everyone: a person chooses how their own sign-ins are served (F-SDK-1750)
        if self.id == "clientmode" {
            Gate::EVERYONE
        } else {
            Gate::ADMIN
        }
    }
    fn port(&self) -> &'static str {
        "RemotePort"
    }
    fn summary(&self) -> Option<String> {
        match self.id {
            "connect" => Some(format!("{} device{} enrolled", self.active_devices().len(), if self.active_devices().len() == 1 { "" } else { "s" })),
            "machines" => Some(format!("{} machine{} saved", self.port.machines().len(), if self.port.machines().len() == 1 { "" } else { "s" })),
            "sftp" => Some(if self.port.sftp().running { "SFTP server on".into() } else { "SFTP server off".into() }),
            "clientmode" => Some(match self.port.modes() {
                Ok(m) => format!("Machine default: {}; yours: {}", m.machine_default, m.person.as_deref().unwrap_or("the machine default")),
                Err(_) => "Not available on this core".into(),
            }),
            _ => Some(self.port.web().line),
        }
    }
    fn take_open(&mut self) -> Option<Open> {
        self.fr.take_open()
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        let none = r#"{"type":"object","properties":{}}"#;
        match self.id {
            "connect" => vec![
                ToolSpec::new("client_devices", "List the enrolled clients (Settings, Remote access, Connect a client) with when each was last seen. Changes nothing.", none, false),
                ToolSpec::new("client_discovery", "Say whether this computer answers a phone that looks for it on the network (Settings, Remote access, Find computers) and what that answer tells: the product, the version, the name and the certificate fingerprint. Changes nothing.", none, false),
                ToolSpec::new("client_discovery_set", "Switch the answer to a phone that looks for this computer on or off.", r#"{"type":"object","properties":{"on":{"type":"boolean"}},"required":["on"]}"#, true),
                ToolSpec::new("client_device_revoke", "Revoke an enrolled client: it cannot connect again and its open session ends.", r#"{"type":"object","properties":{"id":{"type":"string"}},"required":["id"]}"#, true),
                ToolSpec::new("client_device_permission", "Switch one permission of an enrolled client on or off.", r#"{"type":"object","properties":{"id":{"type":"string"},"permission":{"type":"string"},"on":{"type":"boolean"}},"required":["id","permission","on"]}"#, true),
                ToolSpec::new("client_device_role", "Put an enrolled client on a role (viewer, listener, presenter, full).", r#"{"type":"object","properties":{"id":{"type":"string"},"role":{"type":"string"}},"required":["id","role"]}"#, true),
                ToolSpec::new("client_keep_days", "Say how many days a kept sign-in lasts (Keep this device signed in), or that it is off. Changes nothing.", none, false),
                ToolSpec::new("client_keep_days_set", "Choose how long a kept sign-in lasts: days 0 (off), 1, 7, 14 or 30. Administrators only.", r#"{"type":"object","properties":{"days":{"type":"integer"}},"required":["days"]}"#, true),
                ToolSpec::new("client_device_signout", "Sign a client out that was kept signed in (Keep this device signed in): its kept sign-in ends, an open session of it closes, it asks for the password next time and stays added. Give the client's id or name, or all for every client (Sign out everywhere).", r#"{"type":"object","properties":{"id":{"type":"string"},"all":{"type":"boolean"}}}"#, true),
            ],
            "machines" => vec![
                ToolSpec::new("remote_machines", "List the machines a flow step may run on (names and addresses; never a token). Changes nothing.", none, false),
                ToolSpec::new("remote_machine_add", "Save a machine for flows: a name, its https address and the NAME of the vault entry that holds its sign-in token.", r#"{"type":"object","properties":{"name":{"type":"string"},"url":{"type":"string"},"token":{"type":"string"}},"required":["name","url","token"]}"#, true),
                ToolSpec::new("remote_machine_remove", "Forget a saved machine.", r#"{"type":"object","properties":{"name":{"type":"string"}},"required":["name"]}"#, true),
            ],
            "sftp" => vec![
                ToolSpec::new("sftp_status", "The state of the SFTP file server: on or off, accounts, key fingerprints, the host key fingerprint. Changes nothing.", none, false),
                ToolSpec::new("sftp_set", "Start or stop the SFTP file server, allow accounts, add or remove a public key, set the time limit.", r#"{"type":"object","properties":{"enabled":{"type":"boolean"},"users":{"type":"array","items":{"type":"string"}},"expiry":{"type":"string"}}}"#, true),
            ],
            "remote" | "clientmode" => {
                let mut v = Vec::new();
                if self.id == "remote" {
                    v.push(ToolSpec::new("web_access_status", "Show what the browser front end (Remote access) does now: on or off, the port, whether it was started at boot, and the addresses. Changes nothing.", none, false));
                    v.push(ToolSpec::new("web_access_stop", "Stop serving this desktop to browsers: the switch goes off and every listener of the front end closes, the one started at boot too. On a computer with no screen it asks the person first (it is the only way in) and closes only after a yes.", none, true));
                }
                v.extend(vec![
                ToolSpec::new("remote_mode_status", "Show the remote client modes (frame, screen picture, my browser): which are ready and why not, the machine default, your own choice and the last fallback. Changes nothing.", none, false),
                ToolSpec::new("remote_mode_set", "Choose the remote client mode: mode frame, pixel, browser (or default for your own choice), scope me (your own sign-ins) or machine (the machine's default: administrators, on a card of its own).", r#"{"type":"object","properties":{"mode":{"type":"string"},"scope":{"type":"string"}},"required":["mode"]}"#, true),
                ]);
                v
            }
            _ => Vec::new(),
        }
    }
    fn runs_tools(&self) -> bool {
        matches!(self.id, "connect" | "machines" | "sftp" | "remote" | "clientmode")
    }
    /// F-SDK-2900: the tools of the page of the set that is on show (they are the page's own: `tool_specs` lists them by `id`). The readings; a permission of a
    /// client switched to a named state, a client revoked, a saved machine forgotten and the remote client mode chosen by name, each through the port call and the
    /// audit line of the page's keys (the mode: the core writes its own line). Left to the core's own tools, in words: the role of a client (it only goes round
    /// on the page, one audited step a press), a machine added (a form with a certificate) and the SFTP server's changes (a question on the page before it starts).
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let admin = |p: &Self| if p.port.is_admin() { Ok(()) } else { Err("Only administrators can change this.".to_string()) };
        match tool {
            "client_devices" => {
                let d = self.port.devices();
                Ok(if d.is_empty() { "No client is enrolled.".to_string() } else { d.iter().map(|d| format!("{} (id {}, added by {}, last seen {}{}{}{})", d.name, d.id, d.by, d.last_seen, if d.active && d.online { ", online now" } else { "" }, if d.active { "" } else { ", revoked" }, self.port.signed_in_until(&d.id).filter(|_| d.active).map_or(String::new(), |u| format!(", signed in until {u}")))).collect::<Vec<_>>().join("\n") })
            }
            "client_discovery" => match self.port.discovery() {
                Some(v) => Ok(format!("The answer to a phone that looks for this computer is {}. It tells the product ({}), the version ({}), the name ({}) and the certificate fingerprint ({}), and whether client connections are on; no account, no address, no secret.", if v.on { "on" } else { "off" }, v.product, v.version, v.name, if v.fingerprint.is_empty() { "being made".to_string() } else { v.fingerprint })),
                None => Ok("This computer has no such answer to show yet.".into()),
            },
            "client_discovery_set" => {
                admin(self)?;
                let on = Args::parse(args_json)?.bool("on").ok_or("Say on: true or false.")?;
                let said = self.port.set_discovery(on)?;
                self.port.audit("settings.discovery", if on { "on" } else { "off" });
                Ok(said)
            }
            "client_device_permission" => {
                admin(self)?;
                let a = Args::parse(args_json)?;
                let (Some(id), Some(perm), Some(on)) = (a.str("id"), a.str("permission"), a.bool("on")) else { return Err("Say the client's id, the permission and on (true or false).".into()) };
                let devices = self.port.devices();
                let Some(d) = devices.iter().find(|d| d.active && (d.id == id.trim() || d.name.eq_ignore_ascii_case(id.trim()))) else { return Err(format!("There is no enrolled client {id}. The clients are {}.", devices.iter().filter(|d| d.active).map(|d| d.id.as_str()).collect::<Vec<_>>().join(", "))) };
                let perms = self.port.permissions(&d.id);
                let Some((i, p)) = perms.iter().enumerate().find(|(_, p)| p.name.eq_ignore_ascii_case(perm.trim())) else {
                    return Err(format!("There is no permission called {perm}. The permissions are {}.", perms.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ")));
                };
                if p.on == on {
                    return Ok(format!("{} already {} {}.", d.name, if on { "has" } else { "does not have" }, p.name));
                }
                let said = self.port.set_permission(&d.id, i, on)?;
                self.port.audit("settings.client_permission", &format!("{} {} {} {}", p.name, if on { "on" } else { "off" }, d.name, d.id));
                Ok(said)
            }
            "client_device_revoke" => {
                admin(self)?;
                let id = Args::parse(args_json)?.str("id").ok_or("Say the client's id (see client_devices).")?.trim().to_string();
                let Some(d) = self.port.devices().into_iter().find(|d| d.id == id || d.name.eq_ignore_ascii_case(&id)) else { return Err(format!("There is no enrolled client {id}.")) };
                let said = self.port.revoke(&d.id)?;
                self.port.audit("settings.client_revoke", &format!("{} {}", d.name, d.id));
                Ok(said)
            }
            "client_keep_days" => match self.port.keep_days() {
                Some(0) => Ok("Staying signed in is off: every device asks for the password.".into()),
                Some(n) => Ok(format!("A kept sign-in lasts {n} days from its last use (never more than 30 days after the password sign-in).")),
                None => Ok("This computer has no such setting yet.".into()),
            },
            "client_keep_days_set" => {
                admin(self)?;
                let days = Args::parse(args_json)?.num("days").ok_or("Say days: 0 (off), 1, 7, 14 or 30.")? as i64;
                if !crate::ports::KEEP_DAYS.contains(&days) {
                    return Err("Choose 0, 1, 7, 14 or 30 days.".into());
                }
                let said = self.port.set_keep_days(days)?;
                self.port.audit("settings.client_keep_days", &if days == 0 { "off".to_string() } else if days == 1 { "1 day".to_string() } else { format!("{days} days") });
                Ok(said)
            }
            "client_device_signout" => {
                admin(self)?;
                let a = Args::parse(args_json)?;
                if a.bool("all") == Some(true) {
                    let said = self.port.sign_out_all()?;
                    self.port.audit("settings.client_signout", "everywhere");
                    return Ok(said);
                }
                let id = a.str("id").ok_or("Say the client's id or name (see client_devices), or all: true for every client.")?.trim().to_string();
                let all = self.active_devices();
                // an id names one enrolment; a name names every enrolment of that name (one device, several sign-ins)
                let hit: Vec<_> = match all.iter().find(|d| d.id == id) {
                    Some(d) => vec![d.clone()],
                    None => all.iter().filter(|d| d.name.eq_ignore_ascii_case(&id)).cloned().collect(),
                };
                let Some(first) = hit.first() else { return Err(format!("There is no enrolled client {id}.")) };
                let kept: Vec<_> = hit.iter().filter(|d| self.port.signed_in_until(&d.id).is_some()).collect();
                if kept.is_empty() {
                    return Ok(format!("{} was not kept signed in: nothing to end.", first.name));
                }
                let mut said = String::new();
                for d in &kept {
                    said = self.port.sign_out_device(&d.id)?;
                }
                self.port.audit("settings.client_signout", &format!("{} {}", first.name, kept.iter().map(|d| d.id.as_str()).collect::<Vec<_>>().join(" ")));
                Ok(said)
            }
            "client_device_role" => Err("The role of a client only goes round on the page (viewer, listener, presenter, full), one audited step a press; the core's own tool of the same name sets the one you name.".into()),
            "remote_machines" => {
                let m = self.port.machines();
                Ok(if m.is_empty() { "No machine is saved.".to_string() } else { m.iter().map(|m| format!("{}: {} (token in the vault entry {}{})", m.name, m.url, m.token, if m.private_ca { ", private certificate authority" } else { "" })).collect::<Vec<_>>().join("\n") })
            }
            "remote_machine_remove" => {
                admin(self)?;
                let name = Args::parse(args_json)?.str("name").ok_or("Say the machine's name (see remote_machines).")?.trim().to_string();
                let said = self.port.forget_machine(&name)?;
                self.port.audit("flow.remote_machine", &format!("removed {name}"));
                Ok(said)
            }
            "remote_machine_add" => Err("A machine is saved with a form on the page (its address, the name of the vault entry and a certificate if it has one), so the core's own tool of the same name does it.".into()),
            "sftp_status" => {
                let t = self.port.sftp();
                let mut out = t.lines.clone();
                out.push(format!("Accounts allowed: {}. Password login: {}. Time limit: {}.", t.users.join(", "), if t.password_login { "on" } else { "off" }, t.expiry_words));
                out.extend(t.keys.iter().map(|(u, k)| format!("{u}: {} key{}{}", k.len(), if k.len() == 1 { "" } else { "s" }, if k.is_empty() { String::new() } else { format!(" ({})", k.join(", ")) })));
                if !t.host_fingerprint.is_empty() {
                    out.push(format!("Host key fingerprint: {}", t.host_fingerprint));
                }
                out.extend(t.problem.map(|p| format!("It cannot start: {p}")));
                Ok(out.join("\n"))
            }
            "sftp_set" => Err("Starting the SFTP server, allowing passwords and changing keys ask a question on the page first, so the core's own tool of the same name does it.".into()),
            "web_access_status" => {
                let w = self.port.web();
                Ok(format!("Remote access: {}. Port {}.{}{}", w.line, w.port, if w.urls.is_empty() || !(w.on || w.listening) { String::new() } else { format!(" Open {}.", w.urls.join(" or ")) }, if w.error.is_empty() { String::new() } else { format!(" {}", w.error) }))
            }
            "web_access_stop" => {
                admin(self)?;
                let port = self.port.web().port;
                match self.port.stop_web(false)? {
                    StopWeb::Done { say, detail } => {
                        self.port.audit("settings.web_access", &format!("off (port {port}, HTTPS)"));
                        self.port.audit("webaccess.stopped", &detail);
                        Ok(format!("{say} ({detail})"))
                    }
                    StopWeb::NeedsCard(card) => {
                        self.fr.ask(Act::WebStopYes, "Close remote access?", &card, "Close it", true);
                        Ok(format!("The question is on the screen and nothing is closed until the person answers Yes: {card}"))
                    }
                }
            }
            "remote_mode_status" => {
                let m = self.port.modes()?;
                let rows: Vec<String> = m.rows.iter().map(|r| format!("{} ({}): {}{}", r.label, r.name, if r.ready { "ready" } else { "not ready" }, if r.ready || r.reason.is_empty() { String::new() } else { format!(", {}", r.reason) })).collect();
                Ok(format!("{}. Machine default: {}. Your own choice: {}. Served now: {}. {}{}", m.experimental, m.machine_default, m.person.as_deref().unwrap_or("the machine default"), m.serving.as_deref().unwrap_or("nothing"), rows.join("; "), if m.last_fallback.is_empty() { String::new() } else { format!(" Last fallback: {}", m.last_fallback) }))
            }
            "remote_mode_set" => {
                let a = Args::parse(args_json)?;
                let mode = a.str("mode").ok_or("Say the mode: frame, pixel, browser or default.")?.trim().to_ascii_lowercase();
                // F-SDK-1848: only the two named scopes (no scope means `me`); any other word is refused, so a typo never changes a setting
                let machine = match a.str("scope").map(|s| s.trim().to_ascii_lowercase()) {
                    None => false,
                    Some(s) if s == "me" => false,
                    Some(s) if s == "machine" => true,
                    Some(s) => return Err(format!("The scope is `me` (your own sign-ins) or `machine` (the machine's default, administrators only), not `{s}`.")),
                };
                if machine {
                    admin(self)?;
                }
                self.port.set_mode(machine, &mode)
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn deep_links(&self) -> &'static [&'static str] {
        &[]
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.now_ms = cx.now_ms;
        // the dialog with the code is modal: it takes every key and tap, and Esc closes it before anything else
        if self.link_dialog.is_some() {
            match ev {
                UiEvent::Tick => self.link_tick(cx.now_ms),
                UiEvent::Key(k) => {
                    let r = self.link_dialog.as_mut().map(|d| d.key(*k));
                    if let Some(r) = r {
                        self.link_answer(r);
                    }
                    return Flow::Stay;
                }
                UiEvent::Action(a) if self.link_dialog.as_ref().is_some_and(|d| d.owns(*a)) => {
                    let r = self.link_dialog.as_mut().map(|d| d.action(*a));
                    if let Some(r) = r {
                        self.link_answer(r);
                    }
                    return Flow::Stay;
                }
                UiEvent::Pointer(_) | UiEvent::Gesture(_) | UiEvent::Wheel(_) | UiEvent::Text(_) | UiEvent::Action(_) => return Flow::Stay,
                _ => {}
            }
        }
        match self.fr.route(ev) {
            Got::Leave => return Flow::Back,
            Got::Act(a) | Got::Confirmed(a) => self.act(a),
            Got::Submitted(k, f) => self.submit(k, f),
            Got::Browse => self.fr.fail("Type the path: there is no file picker here."),
            Got::Key(k) => self.key(k),
            Got::Tick => {
                // a link that ran out is taken off the page
                if self.shown.as_ref().is_some_and(|l| l.minutes_left == 0) {
                    self.shown = None;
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
        let area = Rect::new(g, 0.0, (w - 2.0 * g).max(0.0), h);
        let mut sc = self.fr.begin();
        sc.draw(canvas, &th, &m, area, &mut |c, v| self.body(c, ink, v.w));
        self.fr.end(sc);
        self.fr.overlays(canvas, &th, &m);
        if let Some(d) = &self.link_dialog {
            d.run(cx.now_ms);
            d.draw(canvas, &th, &m, Rect::new(0.0, 0.0, w, h));
        }
        self.now_ms = cx.now_ms;
        if let Some(d) = &self.link_fading {
            d.run(cx.now_ms);
            if d.is_closed(&m) {
                self.link_fading = None;
            } else {
                d.draw_closing(canvas, &th, &m, Rect::new(0.0, 0.0, w, h));
            }
        }
    }
}

/// What a permission the core names is called on the page (a name the page does not know is shown as the core gives it).
fn perm_label(name: &str) -> String {
    match name {
        "audio.out" => "Hear this computer's sound",
        "clipboard.client" => "Send text to this computer's clipboard",
        "camera.view" => "Watch this computer's cameras",
        "client.camera.offer" => "Share the device's camera",
        "client.microphone.offer" => "Share the device's microphone",
        "files.transfer" => "Browse and send files",
        "files.write" => "Save files from the device",
        "clipboard.sync" => "Sync the clipboard",
        // the Mobile view (F-MOB-53): apps drawn on the device that ask this computer
        "mobile.view" => "Mobile view",
        "mobile.control" => "Mobile view: pause and stop work",
        "mobile.approve" => "Mobile view: answer approval cards",
        "mobile.watch" => "Mobile view: tell the device when an agent waits",
        other => other,
    }
    .to_string()
}

/// The code: dark modules on a light square with a quiet zone of four modules, in whole pixels so every edge stays sharp, as large as `max_side` and the
/// width allow. Returns the square it drew (and names it `QR code of the one-time link`).
fn draw_qr(c: &mut dyn Canvas, th: &iyakki_ui_sdk::theme::Theme, x: f32, y: f32, max_side: f32, q: &crate::ports::Qr) -> Rect {
    let (dark, light) = if luma(th.text) < luma(th.bg_top) { (th.text, th.bg_top) } else { (th.bg_top, th.text) };
    let cells = q.size as f32 + 2.0 * QUIET;
    let module = (max_side / cells).floor().max(1.0);
    let side = cells * module;
    let sq = Rect::new(x, y, side, side);
    c.rect(sq, light);
    // Each run of dark modules in a row is one rectangle, and it reaches a little into the next row and past its end (a tenth of a module): at a display
    // scale that is not a whole number, separate squares left light lines one pixel wide between dark modules, through the finder patterns too, and a
    // reader could not find the code (KI-4956, seen on a real screen). The overlap only ever covers what the neighbouring dark module covers, or a tenth
    // of a light one, which no reader minds.
    let lap = module * SEAM_LAP;
    for qy in 0..q.size {
        let dark_at = |qx: usize| q.bits.get(qy * q.size + qx).copied().unwrap_or(false);
        let mut qx = 0;
        while qx < q.size {
            if !dark_at(qx) {
                qx += 1;
                continue;
            }
            let start = qx;
            while qx < q.size && dark_at(qx) {
                qx += 1;
            }
            c.rect(Rect::new(x + (start as f32 + QUIET) * module, y + (qy as f32 + QUIET) * module, (qx - start) as f32 * module + lap, module + lap), dark);
        }
    }
    c.hit(sq, Hit::new(0, "QR code of the one-time link".to_string(), Role::Image));
    sq
}

/// A line of `text` cut into pieces that fit `w` (an address has no spaces, so it is cut anywhere).
fn pieces(c: &mut dyn Canvas, size: f32, style: TextStyle, text: &str, w: f32) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        let mut t = cur.clone();
        t.push(ch);
        if !cur.is_empty() && c.measure(size, &t, style) > w {
            out.push(std::mem::take(&mut cur));
        }
        cur.push(ch);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// The body of the link dialog; returns the height it used.
fn draw_link_body(c: &mut dyn Canvas, th: &iyakki_ui_sdk::theme::Theme, m: &iyakki_ui_sdk::size::Metrics, r: Rect, url: &str, qr: Option<&crate::ports::Qr>, minutes: u32, extra: &[String]) -> f32 {
    use iyakki_ui_sdk::chatview::wrap;
    let size = m.size(TypeRole::Small);
    let lead = m.leading(size);
    let gap = m.gap(Space::Sm);
    let mut y = r.y;
    let para = |c: &mut dyn Canvas, y: &mut f32, text: &str, color: [u8; 4], style: TextStyle| {
        for l in wrap(c, size, style, text, r.w) {
            c.text(r.x, *y, size, color, &l, style);
            *y += lead;
        }
        *y += gap / 2.0;
    };
    para(c, &mut y, &format!("One-time link, works once, {minutes} min left (scan or type it on the new device):"), th.text, TextStyle::Regular);
    if let Some(q) = qr {
        let cells = q.size as f32 + 2.0 * QUIET;
        let side = cells * (r.w.min(QR_MAX_SIDE) / cells).floor().max(1.0);
        let sq = draw_qr(c, th, r.x + ((r.w - side) / 2.0).max(0.0), y, r.w.min(QR_MAX_SIDE), q);
        y = sq.bottom() + gap;
    }
    for l in pieces(c, size, TextStyle::Mono, url, r.w) {
        c.text(r.x, y, size, th.ok, &l, TextStyle::Mono);
        y += lead;
    }
    y += gap / 2.0;
    for l in extra {
        para(c, &mut y, l, th.text, TextStyle::Regular);
    }
    para(c, &mut y, "Share this link only with the device you want to add.", th.muted, TextStyle::Regular);
    y - r.y
}
