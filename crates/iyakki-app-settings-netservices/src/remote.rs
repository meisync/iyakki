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
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::toolargs::Args;

use crate::draw::{Ink, Tone};
use crate::kit::{Frame, Got, A_FORM};
use crate::ports::{Link, RemotePort};
use crate::{AREA, GROUP};

/// The words the search finds each page by (the old `Tab::keywords` of Remote access; the other sections had none of their own).
pub const KEYWORDS: &str = "remote access client connect connection web service serve browser https port fingerprint certificate address tablet phone another computer pixel stream share desktop sign in vnc rdp remote client mode frame screen picture my browser fallback experimental";
pub const KEYWORDS_CONNECT: &str = "connect a client experimental one-time link qr enrol device revoke permissions role viewer listener presenter phone window program remote access";
pub const KEYWORDS_MACHINES: &str = "machines for flows run on another iyakki remote machine vault entry token private ca flow step";
pub const KEYWORDS_MODE: &str = "remote client mode my browser frame screen picture pixel stream experimental my sign-ins fallback own choice machine default";
pub const KEYWORDS_SFTP: &str = "sftp file server ssh files accounts public key host key fingerprint password login time limit remote access";

const MAX_PERMS: usize = 5;
/// The words of the three modes and of "follow the machine default", in the order of the buttons.
pub const MODE_WORDS: [&str; 4] = ["frame", "pixel", "browser", "default"];
/// The quiet zone of a QR code, in modules.
const QUIET: f32 = 4.0;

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
    ConnRevoke,
    ConnPerms,
    ConnPerm(usize),
    ConnRole,
    Device(usize),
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
        RemotePanel { port, sections, id, title, keywords, fr: Frame::new(), shown: None, perms_of: None, dev: 0 }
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

    fn act(&mut self, a: Act) {
        if let Act::Device(i) = a {
            self.dev = i;
            return;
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
                let on = !self.port.web().on;
                let port = self.port.web().port;
                match self.port.set_web(on) {
                    Ok(m) => {
                        self.port.audit("settings.web_access", &format!("{} (port {port}, HTTPS)", if on { "on" } else { "off" }));
                        self.fr.ok(if on { format!("{m} {} Press e again to stop.", self.port.web().exposes) } else { m });
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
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
                    self.shown = Some(l);
                    self.fr.ok("A one-time link is on the page. It works once and stops after a few minutes.");
                }
                Err(e) => self.fr.fail(e),
            },
            Act::ConnRevoke => {
                let Some(d) = self.active_devices().get(self.dev).cloned() else { return self.fr.fail("There is no device with that number.") };
                match self.port.revoke(&d.id) {
                    Ok(m) => {
                        self.port.audit("settings.client_revoke", &format!("{} {}", d.name, d.id));
                        if self.perms_of.as_deref() == Some(d.id.as_str()) {
                            self.perms_of = None;
                        }
                        self.fr.ok(m);
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::ConnPerms => {
                if self.perms_of.is_some() {
                    self.perms_of = None;
                } else {
                    match self.active_devices().get(self.dev) {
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
            Act::Device(_) | Act::ModeMachine(_) | Act::ModePerson(_) => {}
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
            '1'..='5' if self.has(Section::Connect) && self.perms_of.is_some() => Act::ConnPerm(c as usize - '1' as usize),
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
        y = ink.section(c, 0.0, y, w, "Remote client mode (EXPERIMENTAL)");
        y = ink.para(c, 0.0, y, w, "How a browser on another computer shows this machine: the Frame (plain pages, the least data), the Screen picture (every app, the most data) or My browser (your own browser, tied to this machine by the IYAKKI connect program). Experimental and off by default: it is only reachable while Serve this desktop to browsers is on. When the mode asked for cannot be served, the browser says so and shows the screen picture.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        let st = match self.port.modes() {
            Ok(s) => s,
            Err(e) => return ink.para(c, 0.0, y, w, &format!("The remote client modes are not available: {e}"), TypeRole::Small, Tone::Bad, TextStyle::Regular),
        };
        let label = |n: &str| st.rows.iter().find(|r| r.name == n).map_or(n.to_string(), |r| r.label.clone());
        y = ink.para(c, 0.0, y, w, &format!("Machine default: {}", label(&st.machine_default)), TypeRole::Body, Tone::Text, TextStyle::Bold);
        y = ink.para(c, 0.0, y, w, &match &st.person {
            Some(p) => format!("Your own choice: {}", label(p)),
            None => "Your own choice: none, you follow the machine default".to_string(),
        }, TypeRole::Small, Tone::Text, TextStyle::Regular);
        y = ink.para(c, 0.0, y, w, &match &st.serving {
            Some(s) => format!("Served now: {}", label(s)),
            None => "Served now: nothing (see the reasons below)".to_string(),
        }, TypeRole::Small, if st.serving.is_some() { Tone::Good } else { Tone::Bad }, TextStyle::Regular);
        for r in &st.rows {
            if r.ready {
                y = ink.para(c, 0.0, y, w, &format!("{}: ready. {}", r.label, r.cost), TypeRole::Small, Tone::Muted, TextStyle::Regular);
            } else {
                y = ink.para(c, 0.0, y, w, &format!("{}: not ready ({}): {}", r.label, r.code, r.reason), TypeRole::Small, Tone::Warn, TextStyle::Regular);
            }
        }
        if !st.last_fallback.is_empty() {
            y = ink.para(c, 0.0, y, w, &format!("Last fallback: {}", st.last_fallback), TypeRole::Small, Tone::Warn, TextStyle::Regular);
        }
        let mut b = Vec::new();
        for (i, word) in MODE_WORDS.iter().enumerate() {
            let l = if i == 3 { "My sign-ins: the machine default".to_string() } else { format!("My sign-ins: {}", label(word)) };
            self.btn(&mut b, &l, Act::ModePerson(i), st.person.as_deref() == Some(*word) || (i == 3 && st.person.is_none()));
        }
        y = ink.buttons(c, 0.0, y, w, &b);
        if self.port.is_admin() {
            let mut b = Vec::new();
            for (i, word) in MODE_WORDS.iter().enumerate().take(3) {
                self.btn(&mut b, &format!("Machine default: {}", label(word)), Act::ModeMachine(i), st.machine_default == *word);
            }
            y = ink.buttons(c, 0.0, y, w, &b);
        }
        ink.para(c, 0.0, y, w, "v changes your own choice, V (administrators) the machine's default. Every change is written to the audit log with the old and the new mode.", TypeRole::Small, Tone::Muted, TextStyle::Regular)
    }

    fn btn(&mut self, b: &mut Vec<(String, u32, bool)>, label: &str, a: Act, primary: bool) {
        let id = self.fr.reg(a);
        b.push((label.to_string(), id, primary));
    }

    fn web_section(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, mut y: f32) -> f32 {
        let st = self.port.web();
        y = ink.section(c, 0.0, y, w, "Use this desktop from a browser");
        y = ink.para(c, 0.0, y, w, "Switch this on to open this desktop in a browser on another computer or tablet: it shows the same screen and takes keys, mouse and touch. Off by default; always encrypted (HTTPS), never plain HTTP.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        let tone = if st.listening { Tone::Warn } else if !st.error.is_empty() { Tone::Bad } else if st.on { Tone::Warn } else { Tone::Good };
        y = ink.para(c, 0.0, y, w, &format!("Remote access: {}", st.line), TypeRole::Body, tone, TextStyle::Bold);
        y = ink.para(c, 0.0, y, w, &format!("Port {} (HTTPS only){}", st.port, if st.on && !st.listening && st.error.is_empty() { ", opening" } else { "" }), TypeRole::Small, Tone::Muted, TextStyle::Regular);
        if !st.has_admin_password {
            y = ink.para(c, 0.0, y, w, "There is no administrator account with a password on this machine, so it cannot be switched on. Make one in Settings, Account.", TypeRole::Small, Tone::Bad, TextStyle::Regular);
        }
        let mut b = Vec::new();
        self.btn(&mut b, if st.on { "Stop serving this desktop" } else { "Serve this desktop to browsers" }, Act::WebToggle, !st.on);
        self.btn(&mut b, "Change port", Act::WebPort, false);
        y = ink.buttons(c, 0.0, y, w, &b);
        if st.on || st.listening {
            y = ink.para(c, 0.0, y, w, "Open one of these in the browser of the other computer", TypeRole::Body, Tone::Text, TextStyle::Bold);
            for u in &st.urls {
                y = ink.para(c, 0.0, y, w, u, TypeRole::Small, Tone::Good, TextStyle::Mono);
            }
            y = ink.para(c, 0.0, y, w, "The name ends in .local and works on most computers and phones on the same network; if yours cannot find it, use an address.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
            y = ink.para(c, 0.0, y, w, "Certificate fingerprint (SHA-256). The browser warns once, because the certificate is made by this machine; compare this with what it shows before you continue.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
            match &st.fingerprint {
                Some(fp) => {
                    let parts: Vec<&str> = fp.split(':').collect();
                    for chunk in parts.chunks(8) {
                        y = ink.para(c, 0.0, y, w, &chunk.join(":"), TypeRole::Small, Tone::Text, TextStyle::Mono);
                    }
                }
                None => y = ink.para(c, 0.0, y, w, "(the certificate is being made: look again in a moment)", TypeRole::Small, Tone::Muted, TextStyle::Regular),
            }
        }
        y
    }

    fn sftp_section(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, mut y: f32) -> f32 {
        let st = self.port.sftp();
        y = ink.section(c, 0.0, y, w, "SFTP file server");
        for (i, l) in st.lines.iter().take(2).enumerate() {
            y = ink.para(c, 0.0, y, w, l, TypeRole::Small, if i == 0 { Tone::Text } else { Tone::Muted }, TextStyle::Regular);
        }
        y = ink.para(c, 0.0, y, w, &format!("Stops by itself {}. Port {}.", st.expiry_words, st.port), TypeRole::Small, Tone::Muted, TextStyle::Regular);
        let mut b = Vec::new();
        self.btn(&mut b, if st.running { "Stop SFTP" } else { "Start SFTP" }, Act::SftpToggle, !st.running);
        for (label, a) in [("SFTP accounts", Act::SftpAccounts), ("SFTP password login", Act::SftpPassword), ("Add SFTP key", Act::SftpAddKey), ("Remove SFTP key", Act::SftpRemoveKey), ("SFTP time limit", Act::SftpExpiry), ("Copy host key fingerprint", Act::SftpCopy)] {
            self.btn(&mut b, label, a, false);
        }
        y = ink.buttons(c, 0.0, y, w, &b);
        if st.running {
            for a in &st.addresses {
                y = ink.para(c, 0.0, y, w, &format!("sftp -P {} NAME@{a}", st.port), TypeRole::Small, Tone::Good, TextStyle::Mono);
            }
        }
        for (user, fps) in &st.keys {
            let t = if fps.is_empty() { format!("{user}: no key yet (K adds one)") } else { format!("{user}: {} key{}", fps.len(), if fps.len() == 1 { "" } else { "s" }) };
            y = ink.para(c, 0.0, y, w, &t, TypeRole::Small, Tone::Muted, TextStyle::Regular);
            for fp in fps {
                y = ink.para(c, 0.0, y, w, fp, TypeRole::Small, Tone::Muted, TextStyle::Mono);
            }
        }
        if let (Some(p), false) = (&st.problem, st.running) {
            y = ink.para(c, 0.0, y, w, &format!("Not ready: {p}."), TypeRole::Small, Tone::Warn, TextStyle::Regular);
        }
        y = ink.para(c, 0.0, y, w, "Host key fingerprint: compare it with what your SFTP program shows the first time. C copies it.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        let main = if st.host_fingerprint.is_empty() { "(made when the server first starts)".to_string() } else { format!("{} (Ed25519)", st.host_fingerprint) };
        y = ink.para(c, 0.0, y, w, &main, TypeRole::Small, Tone::Text, TextStyle::Mono);
        if !st.host_fingerprint_rsa.is_empty() {
            y = ink.para(c, 0.0, y, w, &format!("{} (RSA, only for very old clients)", st.host_fingerprint_rsa), TypeRole::Small, Tone::Text, TextStyle::Mono);
        }
        if !st.host_fingerprint_ec.is_empty() {
            y = ink.para(c, 0.0, y, w, &format!("{} (ECDSA P-256, for clients that ask for it)", st.host_fingerprint_ec), TypeRole::Small, Tone::Text, TextStyle::Mono);
        }
        ink.para(c, 0.0, y, w, "Each account sees only what its own file rules allow. Starting asks first; it stops by itself after the time limit.", TypeRole::Small, Tone::Muted, TextStyle::Regular)
    }

    fn machines_section(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, mut y: f32) -> f32 {
        y = ink.section(c, 0.0, y, w, "Machines for flows");
        let list = self.port.machines();
        let mut b = Vec::new();
        self.btn(&mut b, "Add a machine for flows", Act::MachAdd, false);
        self.btn(&mut b, "Forget a machine", Act::MachForget, false);
        y = ink.buttons(c, 0.0, y, w, &b);
        if list.is_empty() {
            y = ink.para(c, 0.0, y, w, "No machine is saved. M adds one: a flow step \"Run on another IYAKKI\" names a saved machine, never an address.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        }
        for m in &list {
            y = ink.para(c, 0.0, y, w, &format!("{}  {}", m.name, m.url), TypeRole::Small, Tone::Text, TextStyle::Mono);
            y = ink.para(c, 0.0, y, w, &format!("sign-in token: vault entry {}{}", m.token, if m.private_ca { "  (private CA)" } else { "" }), TypeRole::Small, Tone::Muted, TextStyle::Regular);
        }
        ink.para(c, 0.0, y, w, &format!("Up to {} machines. Only the name of the vault entry is kept here, never the token. Everything else is decided over there: its sign-in, its flow permission, its approvals.", self.port.max_machines()), TypeRole::Small, Tone::Muted, TextStyle::Regular)
    }

    fn connect_section(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, mut y: f32) -> f32 {
        let on = self.port.connect_on();
        y = ink.section(c, 0.0, y, w, "Connect a client (EXPERIMENTAL)");
        y = ink.para(c, 0.0, y, w, "A browser page, a window program or a phone can show this desktop and send input. Off by default. A client is enrolled once with a one-time link, then proves itself with a key; the person still signs in with their password, and a lost device is revoked here.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        y = ink.para(c, 0.0, y, w, if on { "Client connections: on (experimental)" } else { "Client connections: off, the endpoint answers nothing" }, TypeRole::Small, if on { Tone::Warn } else { Tone::Good }, TextStyle::Bold);
        let mut b = Vec::new();
        self.btn(&mut b, if on { "Stop client connections" } else { "Connect a client (experimental)" }, Act::ConnToggle, !on);
        if on {
            self.btn(&mut b, "New one-time link", Act::ConnLink, true);
            self.btn(&mut b, "Revoke the chosen device", Act::ConnRevoke, false);
            self.btn(&mut b, if self.perms_of.is_some() { "Back to the devices" } else { "Device permissions" }, Act::ConnPerms, false);
        }
        y = ink.buttons(c, 0.0, y, w, &b);
        if !on {
            return ink.para(c, 0.0, y, w, "k switches it on. Nothing in this section is reachable while it is off.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        }
        if let Some(l) = self.shown.clone() {
            y = ink.para(c, 0.0, y, w, &format!("One-time link, works once, {} min left (scan or type it on the new device):", l.minutes_left), TypeRole::Small, Tone::Text, TextStyle::Regular);
            if let Some(q) = &l.qr {
                y = self.qr(c, ink, w, y, q);
            }
            y = ink.para(c, 0.0, y, w, &l.url, TypeRole::Small, Tone::Good, TextStyle::Mono);
            y = ink.para(c, 0.0, y, w, "Anyone who opens it in the next minutes can enrol a device, so show it only to the device you mean. The part after # never leaves the device that opens it.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        }
        let devices = self.port.devices();
        if devices.is_empty() {
            y = ink.para(c, 0.0, y, w, "No client is enrolled yet.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        }
        let mut n = 0;
        for d in &devices {
            if d.active {
                let id = self.fr.reg(Act::Device(n));
                y = ink.tap(c, 0.0, y, w, &format!("{}. {}   enrolled by {}, last seen {}", n + 1, d.name, d.by, d.last_seen), Tone::Text, id, Some(n == self.dev));
                n += 1;
            } else {
                y = ink.para(c, 0.0, y, w, &format!("   {}   revoked", d.name), TypeRole::Small, Tone::Muted, TextStyle::Regular);
            }
        }
        if let Some(id) = self.perms_of.clone() {
            let name = devices.iter().find(|d| d.id == id).map(|d| d.name.clone()).unwrap_or_default();
            let (role, what) = self.port.role(&id);
            y = ink.para(c, 0.0, y, w, &format!("Role of {name}: {role}, it {what}. Press r for the next role (it sets every switch of the role at once)."), TypeRole::Small, Tone::Text, TextStyle::Regular);
            let rid = self.fr.reg(Act::ConnRole);
            y = ink.tap(c, 0.0, y, w, "Next role", Tone::Text, rid, None);
            y = ink.para(c, 0.0, y, w, &format!("Permissions of {name} (tap one or press 1 to 5 to switch it, d to go back):"), TypeRole::Small, Tone::Text, TextStyle::Bold);
            let perms = self.port.permissions(&id);
            for (i, p) in perms.iter().enumerate().take(MAX_PERMS) {
                let pid = self.fr.reg(Act::ConnPerm(i));
                y = ink.tap(c, 0.0, y, w, &format!("{}. {}: {}   may {}", i + 1, p.name, if p.on { "on" } else { "off" }, p.what), if p.on { Tone::Warn } else { Tone::Muted }, pid, Some(p.on));
            }
            if perms.len() > MAX_PERMS {
                y = ink.para(c, 0.0, y, w, &format!("{} permissions not shown", perms.len() - MAX_PERMS), TypeRole::Small, Tone::Bad, TextStyle::Bold);
            }
            y = ink.para(c, 0.0, y, w, "On means allowed to ask. The clipboard and the device's camera and microphone still ask on this machine at every use; sound and cameras of the machine do not ask again once on. A change counts from the device's next request.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        }
        ink.para(c, 0.0, y, w, "k switches off, l makes a new one-time link, x revokes the chosen device, d sets what a device may ask for.", TypeRole::Small, Tone::Muted, TextStyle::Regular)
    }

    /// The QR code: dark modules on a light square with a QUIET zone, whole modules so every edge stays sharp.
    fn qr(&self, c: &mut dyn Canvas, ink: Ink, w: f32, y: f32, q: &crate::ports::Qr) -> f32 {
        let (dark, light) = if luma(ink.th.text) < luma(ink.th.bg_top) { (ink.th.text, ink.th.bg_top) } else { (ink.th.bg_top, ink.th.text) };

        let cells = q.size as f32 + 2.0 * QUIET;
        let module = (ink.m.min_target() / 2.0).min(w / cells).max(1.0).floor().max(1.0);
        let side = cells * module;
        c.rect(Rect::new(0.0, y, side, side), light);
        for qy in 0..q.size {
            for qx in 0..q.size {
                if q.bits.get(qy * q.size + qx).copied().unwrap_or(false) {
                    c.rect(Rect::new((qx as f32 + QUIET) * module, y + (qy as f32 + QUIET) * module, module, module), dark);
                }
            }
        }
        c.hit(Rect::new(0.0, y, side, side), Hit::new(0, "QR code of the one-time link".to_string(), Role::Image));
        y + side + ink.m.gap(Space::Sm)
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
            y = ink.section(c, 0.0, y, w, "What this exposes");
            y = ink.para(c, 0.0, y, w, &self.port.web().exposes, TypeRole::Small, Tone::Warn, TextStyle::Regular);
            y = ink.para(c, 0.0, y, w, "Turn it off when you are done. The firewall port is opened for the local networks only while it is on, and closed when it is off.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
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
                ToolSpec::new("client_device_revoke", "Revoke an enrolled client: it cannot connect again and its open session ends.", r#"{"type":"object","properties":{"id":{"type":"string"}},"required":["id"]}"#, true),
                ToolSpec::new("client_device_permission", "Switch one permission of an enrolled client on or off.", r#"{"type":"object","properties":{"id":{"type":"string"},"permission":{"type":"string"},"on":{"type":"boolean"}},"required":["id","permission","on"]}"#, true),
                ToolSpec::new("client_device_role", "Put an enrolled client on a role (viewer, listener, presenter, full).", r#"{"type":"object","properties":{"id":{"type":"string"},"role":{"type":"string"}},"required":["id","role"]}"#, true),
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
            "remote" | "clientmode" => vec![
                ToolSpec::new("remote_mode_status", "Show the remote client modes (frame, screen picture, my browser): which are ready and why not, the machine default, your own choice and the last fallback. Changes nothing.", none, false),
                ToolSpec::new("remote_mode_set", "Choose the remote client mode: mode frame, pixel, browser (or default for your own choice), scope me (your own sign-ins) or machine (the machine's default: administrators, on a card of its own).", r#"{"type":"object","properties":{"mode":{"type":"string"},"scope":{"type":"string"}},"required":["mode"]}"#, true),
            ],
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
                Ok(if d.is_empty() { "No client is enrolled.".to_string() } else { d.iter().map(|d| format!("{} (id {}, added by {}, last seen {}{})", d.name, d.id, d.by, d.last_seen, if d.active { "" } else { ", revoked" })).collect::<Vec<_>>().join("\n") })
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
            "remote_mode_status" => {
                let m = self.port.modes()?;
                let rows: Vec<String> = m.rows.iter().map(|r| format!("{} ({}): {}{}", r.label, r.name, if r.ready { "ready" } else { "not ready" }, if r.ready || r.reason.is_empty() { String::new() } else { format!(", {}", r.reason) })).collect();
                Ok(format!("{}. Machine default: {}. Your own choice: {}. Served now: {}. {}{}", m.experimental, m.machine_default, m.person.as_deref().unwrap_or("the machine default"), m.serving.as_deref().unwrap_or("nothing"), rows.join("; "), if m.last_fallback.is_empty() { String::new() } else { format!(" Last fallback: {}", m.last_fallback) }))
            }
            "remote_mode_set" => {
                let a = Args::parse(args_json)?;
                let mode = a.str("mode").ok_or("Say the mode: frame, pixel, browser or default.")?.trim().to_ascii_lowercase();
                let machine = a.str("scope").is_some_and(|s| s.trim().eq_ignore_ascii_case("machine"));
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

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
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
    }
}
