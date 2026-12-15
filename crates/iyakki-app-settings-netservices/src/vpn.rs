//! Settings -> VPN as a `SettingsPanel` (deep link `tab:vpn`, administrators): import a WireGuard or OpenVPN profile the person already has (from a file or
//! from the clipboard), list the profiles, enable or disable one, choose its mode (all traffic, or only what the filters match), set the kill switch or the
//! fail-closed option, delete one (after asking). IYAKKI provides no VPN service and no server list. Keys and passwords go straight into the vault and are
//! never drawn: the clipboard text is read by the port and never shown, the file is read by path, a profile shows only its public side. The password of an
//! OpenVPN login is typed into a secret field and cleared as soon as the form closes.
//!
//! Keys: Up and Down choose, `i` import a file, `p` import the clipboard, `x` or Enter enable or disable, `m` mode and filters, `d` or Delete delete (asks),
//! `l` login of an OpenVPN profile, `r` retry, `h` the privileged helper on or off, Esc leaves.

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
use crate::connlog;
use iyakki_ui_sdk::cards::Tone as BadgeTone;
use crate::draw::{Ink, Tone};
use iyakki_settings_panel::cards::Ink as SInk;
use iyakki_settings_panel::rows::{self, Control, Group, Row as SRow};
use crate::kit::{Frame, Got, A_FORM};
use crate::ports::{LinkState, VpnPort, VpnRow, VpnSettings, VpnSource};
use iyakki_ui_sdk::toolargs::Args;
use crate::{AREA, GROUP};

/// The words the search finds the page by (the old `Tab::keywords`).
pub const KEYWORDS: &str = "vpn wireguard openvpn tunnel private network profile import conf ovpn kill switch full hybrid filter domain url split tunnel fail closed provider server endpoint";

/// How often the page looks at the profiles by itself (milliseconds).
const REFRESH_MS: u64 = 2000;
const MODES: [&str; 2] = ["FULL: everything goes through the VPN", "HYBRID: only what the filters match"];
const OFF_ON: [&str; 2] = ["Off", "On"];
const ON_OFF: [&str; 2] = ["On (matched destinations never go direct)", "Off"];
const NONE: &str = "Choose a VPN profile first.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    /// A control of the card at this index: it acts on THAT card.
    At(usize, Sub),
    /// "+ Add": open or close the choice of how to add a profile.
    Add,
    /// "Logs": show the connection logs of the profiles, or go back to the cards.
    Logs,
    ImportFile,
    ImportClip,
    Toggle,
    Mode,
    Delete,
    Login,
    Retry,
    Helper,
    /// F-SDK-6301: copy the shown (masked) lines of the chosen profile's log.
    CopyLog,
    /// F-SDK-6301: read the chosen profile's log again (after the core did not answer).
    LogAgain,
}

/// What a control of a card does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sub {
    Switch,
    Body,
    Menu,
    Mode,
    Login,
    Retry,
    Delete,
    CopyLog,
    LogAgain,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum FormKind {
    ImportFile,
    ImportClip,
    Mode(String),
    Login(String),
}

pub struct VpnPanel {
    port: Box<dyn VpnPort>,
    fr: Frame<Act, FormKind>,
    rows: Vec<VpnRow>,
    last: Option<u64>,
    deleting: Option<String>,
    /// The cards whose details are open (by id).
    expanded: Vec<String>,
    /// The card whose "\u{22ee}" menu is open.
    menu: Option<String>,
    add_open: bool,
    logs_open: bool,
}

impl VpnPanel {
    pub fn new(port: Box<dyn VpnPort>) -> VpnPanel {
        let rows = port.profiles();
        VpnPanel { port, fr: Frame::new(), rows, last: None, deleting: None, expanded: Vec::new(), menu: None, add_open: false, logs_open: false }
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

    /// The open form.
    pub fn form(&self) -> Option<&iyakki_ui_sdk::modalform::ModalForm> {
        self.fr.form_ref()
    }

    fn refresh(&mut self) {
        self.rows = self.port.profiles();
        self.fr.clamp_sel(self.rows.len());
    }

    fn row(&mut self) -> Option<VpnRow> {
        let r = self.rows.get(self.fr.sel).cloned();
        if r.is_none() {
            self.fr.fail(NONE);
        }
        r
    }

    fn admin(&mut self) -> bool {
        if self.port.is_admin() {
            return true;
        }
        self.fr.fail("Only an administrator can change the VPN.");
        false
    }

    fn act(&mut self, a: Act) {
        match a {
            Act::At(i, sub) => return self.at(i, sub),
            Act::Add => {
                self.menu = None;
                self.add_open = !self.add_open;
                return;
            }
            Act::Logs => {
                self.menu = None;
                self.add_open = false;
                self.logs_open = !self.logs_open;
                return;
            }
            _ => {}
        }
        // F-SDK-6301: the log only reads, so it is answered before the administrator check (the page itself is for administrators anyway)
        if matches!(a, Act::CopyLog | Act::LogAgain) {
            let Some(r) = self.row() else { return };
            let log = self.port.log(&r.id);
            if a == Act::CopyLog {
                let text = connlog::shown(log.as_deref().unwrap_or_default()).join("\n");
                self.port.copy(&text);
                return self.fr.ok(format!("Copied the last lines of the log of {}.", r.name));
            }
            let (ok, s) = connlog::reread_sentence(&log);
            return if ok { self.fr.ok(s) } else { self.fr.fail(s) };
        }
        if !self.admin() {
            return;
        }
        match a {
            Act::ImportFile => {
                self.add_open = false;
                let f = ModalForm::new(A_FORM, "Import a VPN profile from a file").text("Name", "", "for example: Office").path("Profile file (.conf or .ovpn)", "", "the file your VPN provider or your own server gave you");
                self.fr.open_form(f, FormKind::ImportFile);
            }
            Act::ImportClip => {
                self.add_open = false;
                if !self.port.can_paste() {
                    self.fr.fail("Copy the profile text first (the whole .conf or .ovpn), then paste it. Nothing is shown on screen.");
                } else {
                    self.fr.open_form(ModalForm::new(A_FORM, "Import the VPN profile on the clipboard").text("Name", "", "for example: Office"), FormKind::ImportClip);
                }
            }
            Act::Toggle => {
                let Some(r) = self.row() else { return };
                match self.port.set_enabled(&r.id, !r.enabled) {
                    Ok(Ok(m)) => self.fr.ok(m),
                    Ok(Err(m)) | Err(m) => self.fr.fail(m),
                }
                self.refresh();
            }
            Act::Mode => {
                let Some(r) = self.row() else { return };
                let f = ModalForm::new(A_FORM, &format!("Mode and filters: {}", r.name))
                    .choice("Mode", &MODES, usize::from(r.hybrid), "")
                    .choice("FULL: kill switch (blocks the internet outside the tunnel if it drops; your local network keeps working)", &OFF_ON, usize::from(r.kill_switch), "")
                    .choice("HYBRID: fail closed", &ON_OFF, usize::from(r.hybrid && !r.fail_closed), "")
                    .text("HYBRID: filters, separated by spaces or commas", &r.filters, "*.corp.example.com, https://example.org/app, 203.0.113.0/24, !public.corp.example.com");
                self.fr.open_form(f, FormKind::Mode(r.id));
            }
            Act::Delete => {
                let Some(r) = self.row() else { return };
                let msg = format!("Delete the VPN profile \u{201c}{}\u{201d}? It disconnects now, and the profile and its keys in your vault are removed. This cannot be undone.", r.name);
                self.deleting = Some(r.id);
                self.fr.ask(Act::Delete, "Delete this VPN profile?", &msg, "Delete", true);
            }
            Act::Login => match self.row() {
                Some(r) if r.needs_login => {
                    let f = ModalForm::new(A_FORM, &format!("Login for {}", r.name)).text("User name", "", "the user name of your VPN account").secret("Password", "kept in your vault, never shown");
                    self.fr.open_form(f, FormKind::Login(r.id));
                }
                Some(_) => self.fr.fail("This profile does not ask for a user name and password."),
                None => {}
            },
            Act::Retry => {
                let Some(r) = self.row() else { return };
                self.port.retry(&r.id);
                self.fr.ok(format!("Trying {} again.", r.name));
            }
            Act::Helper => match self.port.helper_on() {
                Some(on) => match self.port.set_helper(!on) {
                    Ok(m) => self.fr.ok(m),
                    Err(e) => self.fr.fail(e),
                },
                None => self.fr.fail("There is no privileged VPN helper on this system."),
            },
            Act::At(..) | Act::Add | Act::Logs | Act::CopyLog | Act::LogAgain => {}
        }
    }

    /// A control of card `i`: the card is the one the control belongs to, so the focus moves to it first and the old action runs on it.
    fn at(&mut self, i: usize, sub: Sub) {
        if i >= self.rows.len() {
            return;
        }
        self.fr.sel = i;
        let id = self.rows[i].id.clone();
        let was_menu = self.menu.take();
        match sub {
            Sub::Body => match self.expanded.iter().position(|e| *e == id) {
                Some(p) => {
                    self.expanded.remove(p);
                }
                None => self.expanded.push(id),
            },
            Sub::Menu => self.menu = if was_menu.as_deref() == Some(id.as_str()) { None } else { Some(id) },
            Sub::Switch => self.act(Act::Toggle),
            Sub::Mode => self.act(Act::Mode),
            Sub::Login => self.act(Act::Login),
            Sub::Retry => self.act(Act::Retry),
            Sub::Delete => self.act(Act::Delete),
            Sub::CopyLog => self.act(Act::CopyLog),
            Sub::LogAgain => self.act(Act::LogAgain),
        }
    }

    fn set_expanded(&mut self, open: bool) {
        let Some(id) = self.rows.get(self.fr.sel).map(|r| r.id.clone()) else { return };
        self.expanded.retain(|e| *e != id);
        if open {
            self.expanded.push(id);
        }
    }

    /// Esc closes the add choice, the menu or the logs first; only then it leaves the page.
    fn close_extras(&mut self) -> bool {
        let any = self.add_open || self.menu.is_some() || self.logs_open;
        self.add_open = false;
        self.menu = None;
        self.logs_open = false;
        any
    }

    fn submit(&mut self, kind: FormKind, mut form: ModalForm) {
        if !self.port.is_admin() {
            form.clear_secrets();
            return self.fr.fail("Only an administrator can change the VPN.");
        }
        let r = match &kind {
            FormKind::ImportFile => {
                let path = form.value(1);
                if path.trim().is_empty() {
                    Err("Choose the profile file: type its path.".to_string())
                } else {
                    self.port.import(&form.value(0), &VpnSource::File(path.trim().to_string()))
                }
            }
            FormKind::ImportClip => self.port.import(&form.value(0), &VpnSource::Clipboard),
            FormKind::Login(id) => {
                let r = self.port.set_credentials(id, form.value(0).trim(), &crate::ports::Secret::new(&form.raw(1)));
                form.clear_secrets();
                r
            }
            FormKind::Mode(id) => {
                let hybrid = form.choice_of(0) == 1;
                let v = VpnSettings { hybrid, kill_switch: form.choice_of(1) == 1, fail_closed: form.choice_of(2) == 0, filters: form.value(3) };
                self.port.set_settings(id, &v)
            }
        };
        match r {
            Ok(m) => self.fr.ok(m),
            Err(e) => self.fr.refuse(kind, form, &e),
        }
        self.refresh();
    }

    fn confirmed(&mut self) {
        let Some(id) = self.deleting.take() else { return };
        if !self.admin() {
            return;
        }
        match self.port.remove(&id) {
            Ok(done) => self.fr.ok(format!("Deleted {}.", done.join(", "))),
            Err(e) => self.fr.fail(e),
        }
        self.refresh();
    }

    fn card_spec(&mut self, i: usize, r: &VpnRow) -> CardSpec {
        let tone = match r.state {
            LinkState::Connected(_) => Tone::Good,
            LinkState::NeedsYou => Tone::Bad,
            LinkState::Connecting | LinkState::Retrying => Tone::Warn,
            _ => Tone::Text,
        };
        // the state is words with a sign, never a colour alone
        let sign = match r.state {
            LinkState::Connected(_) => "\u{25cf}",
            LinkState::NeedsYou => "!",
            LinkState::Connecting | LinkState::Retrying | LinkState::Starting => "\u{25d0}",
            LinkState::Disabled => "\u{25cb}",
        };
        let mut state = format!("{sign} {}", r.status_line);
        if !matches!(r.state, LinkState::Disabled) {
            state.push_str(&format!(" \u{b7} {}", r.endpoint));
        }
        if let Some(t) = &r.traffic {
            state.push_str(&format!(" \u{b7} {t}"));
        }
        if let Some(e) = &r.error {
            state.push_str(&format!(" \u{2014} {e}"));
        }
        let mut details = vec![(format!("Status: {}.", r.status_line), Tone::Text)];
        if let Some(e) = &r.error {
            details.push((e.clone(), if r.needs_you { Tone::Bad } else { Tone::Warn }));
        }
        if let Some(t) = &r.traffic {
            details.push((t.clone(), Tone::Muted));
        }
        details.push((format!("{} \u{b7} {}", r.endpoint, if r.routes_all { "profile routes all traffic" } else { "profile routes some networks" }), Tone::Muted));
        details.push((r.describe.clone(), Tone::Muted));
        let mode = if r.hybrid {
            format!(
                "{} filter rule{}{}. {}",
                r.filter_count,
                if r.filter_count == 1 { "" } else { "s" },
                if r.ignored_filters > 0 { format!(" ({} match whole addresses and only apply where IYAKKI sees the address, such as the Browser)", r.ignored_filters) } else { String::new() },
                if r.fail_closed { "Fail closed: matched destinations are never sent direct, even if the tunnel is down." } else { "Fail closed is off: if the tunnel is down matched destinations go direct." }
            )
        } else if r.kill_switch {
            "Kill switch on: if the tunnel drops, the internet outside it is blocked until it is back or you disable the profile. Your local network keeps working.".to_string()
        } else {
            "Kill switch off: if the tunnel drops, traffic goes out directly.".to_string()
        };
        details.push((mode, Tone::Muted));
        if r.guard {
            details.push(("The guard is on for this profile.".into(), Tone::Muted));
        }
        for n in &r.warnings {
            details.push((format!("Note: {n}."), Tone::Warn));
        }
        let reg = |s: &mut Self, sub: Sub| s.fr.reg(Act::At(i, sub));
        let (body, switch, menu) = (reg(self, Sub::Body), reg(self, Sub::Switch), reg(self, Sub::Menu));
        let mut buttons = Vec::new();
        let stopped = r.enabled && !matches!(r.state, LinkState::Connected(_));
        if r.needs_login {
            buttons.push(("Login".to_string(), reg(self, Sub::Login), true));
        }
        if stopped {
            buttons.push(("Retry".to_string(), reg(self, Sub::Retry), !r.needs_login));
        }
        buttons.push(("Mode and filters".to_string(), reg(self, Sub::Mode), false));
        let open = self.menu.as_deref() == Some(r.id.as_str());
        let menu_items = vec![("Delete".to_string(), reg(self, Sub::Delete), true), ("Copy log".to_string(), reg(self, Sub::CopyLog), false)];
        CardSpec {
            name: r.name.clone(),
            badges: vec![(r.kind.clone(), BadgeTone::Neutral), (if r.hybrid { "HYBRID" } else { "FULL" }.to_string(), BadgeTone::Accent)],
            state,
            tone,
            switch: Some((r.enabled, switch)),
            body,
            buttons,
            menu,
            menu_items,
            menu_open: open,
            expanded: self.expanded.contains(&r.id),
            focused: i == self.fr.sel.min(self.rows.len().saturating_sub(1)),
            details,
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        let rows = self.rows.clone();
        let mut y = ink.status(c, 0.0, 0.0, w, &self.fr.status_clone());
        if let Some(b) = self.port.busy() {
            y = ink.para(c, 0.0, y, w, &b, TypeRole::Body, Tone::Warn, TextStyle::Bold);
        }
        let (add, logs) = (self.fr.reg(Act::Add), self.fr.reg(Act::Logs));
        y = cards::header(ink, c, 0.0, y, w, add, logs, if self.logs_open { "Profiles" } else { "Logs" });
        if self.add_open {
            let b: Vec<(String, u32, bool)> = [("Import file", Act::ImportFile), ("Import clipboard", Act::ImportClip)].into_iter().map(|(l, a)| (l.to_string(), self.fr.reg(a), false)).collect();
            y = ink.buttons(c, 0.0, y, w, &b);
        }
        if rows.is_empty() {
            y = ink.para(c, 0.0, y, w, "No VPN profiles yet. Press + Add to import one.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        } else if self.logs_open {
            for (i, r) in rows.iter().enumerate() {
                y = ink.section(c, 0.0, y, w, &r.name);
                let (copy, again) = (self.fr.reg(Act::At(i, Sub::CopyLog)), self.fr.reg(Act::At(i, Sub::LogAgain)));
                y = connlog::draw(c, ink, y, w, &self.port.log(&r.id), copy, again);
            }
        } else {
            for (i, r) in rows.iter().enumerate() {
                let spec = self.card_spec(i, r);
                y = cards::draw(ink, c, 0.0, y, w, &spec);
            }
        }
        y += ink.m.gap(Space::Md);
        let helper = self.port.helper_on();
        let id = self.fr.reg(Act::Helper);
        let mut rows = match helper {
            Some(on) => vec![SRow::new("Privileged VPN helper", "It adds no protection until the VPN session runs without root.", Control::Switch(on), id)],
            None => vec![SRow::new("There is no privileged VPN helper on this system.", "", Control::Value(String::new()), 0)],
        };
        rows.push(SRow::new("Modes", "Full sends all traffic through the VPN; Hybrid only what your filters match. Set the kill switch per profile under Mode and filters.", Control::Value(String::new()), 0));
        rows.push(SRow::new("No VPN service", "IYAKKI provides none: import the profile your provider gave you. Keys stay in your vault.", Control::Value(String::new()), 0));
        rows::draw(SInk { th: ink.th, m: ink.m }, c, 0.0, y, w, &Group::new("VPN settings", rows))
    }
}

impl SettingsPanel for VpnPanel {
    fn id(&self) -> &'static str {
        "vpn"
    }
    fn title(&self) -> String {
        "VPN".into()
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
        Gate::ADMIN
    }
    fn port(&self) -> &'static str {
        "VpnPort"
    }
    fn summary(&self) -> Option<String> {
        let rows = self.port.profiles();
        let up = rows.iter().filter(|r| matches!(r.state, LinkState::Connected(_))).count();
        Some(format!("{} profile{}, {up} connected", rows.len(), if rows.len() == 1 { "" } else { "s" }))
    }
    fn take_open(&mut self) -> Option<Open> {
        self.fr.take_open()
    }
    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the three readings, and the changes that name their value: enable or disable a profile, switch the helper, import a profile from a file and
    /// delete one. The port audits each of them (as for the keys of the page), so the tool adds no second line; the administrator check is the page's.
    /// A profile that is enabled but cannot connect is an error with its reason, as on the page.
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let admin = |p: &Self| if p.port.is_admin() { Ok(()) } else { Err("Only an administrator can change the VPN.".to_string()) };
        match tool {
            "vpn_list" => {
                let rows = self.port.profiles();
                if rows.is_empty() {
                    return Ok("There are no VPN profiles.".into());
                }
                Ok(rows.iter().map(|r| format!("{} ({}, {}): {}{}", r.name, r.kind, r.describe, r.status_line, r.error.as_ref().map(|e| format!(" ({e})")).unwrap_or_default())).collect::<Vec<_>>().join("\n"))
            }
            "vpn_status" => {
                let rows = self.port.profiles();
                let up: Vec<String> = rows.iter().filter(|r| matches!(r.state, LinkState::Connected(_))).map(|r| format!("{} ({}{})", r.name, if r.hybrid { "hybrid" } else { "full" }, if r.kill_switch { ", kill switch on" } else { "" })).collect();
                Ok(if up.is_empty() { "No VPN is connected.".to_string() } else { format!("Connected: {}.", up.join(", ")) })
            }
            "vpn_helper_status" => Ok(match self.port.helper_on() {
                None => "This system has no privileged VPN helper.".to_string(),
                Some(on) => format!("The privileged VPN helper is {}.", if on { "on" } else { "off" }),
            }),
            "vpn_enable" | "vpn_disable" => {
                admin(self)?;
                let on = tool == "vpn_enable";
                let id = Args::parse(args_json)?.str("id").ok_or("Say the profile's id (see vpn_list).")?.to_string();
                if let Some(r) = self.port.profiles().iter().find(|r| r.id == id) {
                    if r.enabled == on {
                        return Ok(format!("{} is already {}.", r.name, if on { "enabled" } else { "disabled" }));
                    }
                }
                self.port.set_enabled(&id, on)?
            }
            "vpn_helper_set" => {
                admin(self)?;
                let on = Args::parse(args_json)?.bool("on").ok_or("Say on: true or false.")?;
                self.port.set_helper(on)
            }
            "vpn_add" => {
                admin(self)?;
                let a = Args::parse(args_json)?;
                let (Some(name), Some(path)) = (a.str("name"), a.str("path")) else { return Err("Say the name and the path of the profile file.".into()) };
                self.port.import(name, &VpnSource::File(path.to_string()))
            }
            "vpn_delete" => {
                admin(self)?;
                let id = Args::parse(args_json)?.str("id").ok_or("Say the profile's id (see vpn_list).")?.to_string();
                let gone = self.port.remove(&id)?;
                Ok(format!("Deleted {}.", gone.join(", ")))
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        let id = r#"{"type":"object","properties":{"id":{"type":"string"}},"required":["id"]}"#;
        let none = r#"{"type":"object","properties":{}}"#;
        vec![
            ToolSpec::new("vpn_list", "List the VPN profiles (Settings, VPN) with their state and mode; never a key. Changes nothing.", none, false),
            ToolSpec::new("vpn_status", "The state of the VPN: connected or not, the mode, the kill switch. Changes nothing.", none, false),
            ToolSpec::new("vpn_helper_status", "Whether the privileged VPN helper is on. Changes nothing.", none, false),
            ToolSpec::new("vpn_add", "Import a WireGuard or OpenVPN profile from a file the person names (it starts disabled).", r#"{"type":"object","properties":{"name":{"type":"string"},"path":{"type":"string"}},"required":["name","path"]}"#, true),
            ToolSpec::new("vpn_enable", "Enable a VPN profile: it connects now and after every sign-in.", id, true),
            ToolSpec::new("vpn_disable", "Disable a VPN profile: it disconnects and the profile is kept.", id, true),
            ToolSpec::new("vpn_delete", "Delete a VPN profile and its keys in the vault.", id, true),
            ToolSpec::new("vpn_helper_set", "Switch the privileged VPN helper on or off.", r#"{"type":"object","properties":{"on":{"type":"boolean"}},"required":["on"]}"#, true),
        ]
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        match self.fr.route(ev) {
            Got::Leave => return if self.close_extras() { Flow::Stay } else { Flow::Back },
            Got::Act(a) => self.act(a),
            Got::Confirmed(_) => self.confirmed(),
            Got::Submitted(k, f) => self.submit(k, f),
            Got::Browse => self.fr.fail("Type the path of the file: there is no file picker here."),
            Got::Tick => {
                if self.last.is_none_or(|t| cx.now_ms.saturating_sub(t) >= REFRESH_MS) {
                    self.last = Some(cx.now_ms);
                    self.port.tick();
                }
                self.refresh();
            }
            Got::Key(k) => {
                let len = self.rows.len();
                match k {
                    UiKey::Up => self.fr.move_sel(-1, len),
                    UiKey::Down => self.fr.move_sel(1, len),
                    UiKey::Enter | UiKey::Char(' ') => self.act(Act::Toggle),
                    UiKey::Right => self.set_expanded(true),
                    UiKey::Left => self.set_expanded(false),
                    UiKey::Delete => self.act(Act::Delete),
                    UiKey::Char(c) => match c {
                        'a' => self.act(Act::Add),
                        'L' => self.act(Act::Logs),
                        'i' => self.act(Act::ImportFile),
                        'p' => self.act(Act::ImportClip),
                        'x' => self.act(Act::Toggle),
                        'm' => self.act(Act::Mode),
                        'd' => self.act(Act::Delete),
                        'l' => self.act(Act::Login),
                        'r' => self.act(Act::Retry),
                        'h' => self.act(Act::Helper),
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
        self.refresh();
        let area = Rect::new(g, 0.0, (w - 2.0 * g).max(0.0), h);
        let mut sc = self.fr.begin();
        sc.draw(canvas, &th, &m, area, &mut |c, v| self.body(c, ink, v.w));
        self.fr.end(sc);
        self.fr.overlays(canvas, &th, &m);
    }
}
